//! `sigv-launcher` v2.0 — 660px Editorial Command Deck (`SURFACES_V2.md §6`).
//!
//! Features:
//! - 660px architectural command deck inside a 666px surface with `+5px, +5px` `1px --v-48`
//!   passive ghost wireframe echo, exact `660px` blur/input rects, `5x5px` diagonal corner
//!   brackets, `3.2%/2.72%` mineral film grain, and top-right `7px +` crosshair
//! - 4 Pivot modes (`Apps /`, `Commands >`, `Calculator =`, `Files ~`) via `Tab` (with 160ms
//!   Signal Blade underline glide) or prefix auto-switch
//! - Empty `Apps (/)` state: 4-col hairline Pinned Quick Launch (`Concept 03` snap) + capped 3
//!   active Niri rows (`WS XX · RUNNING`, zero half-row clipping)
//! - `Calculator (=)`: `16x16px` blueprint dot grid + monumental `56px` `Editorial Serif` result
//!   in `--v` + `HEX` / `BIN` + `↵ COPY` (`wl-copy`)
//! - 100% preservation of native Fcitx5 Chinese IME (`zwp_text_input_v3` preedit underline +
//!   caret cursor rect), static non-blinking `2px` Signal Blade caret, and `.desktop` indexing

use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sigv_chroma::PolarityTokens;
use sigv_config::{Material, SigvConfig};
use sigv_ipc::CompositorSnapshot;
use sigv_motion::MotionSpec;
use sigv_render::atlas::{DisplayFontPreset, FontRole};
use sigv_render::icons::{DesktopIconCache, RasterIcon};
use sigv_render::kit::{
    apply_surface_chrome, crosshair_7px, push_dot_grid_16, push_offset_wireframe, reg_triad,
};
use sigv_render::layout::{
    Element, PaintCmd, WidgetId, blade_h, blade_v, col, rgba_image, row, spacer, square, text,
    text_lh,
};
use sigv_render::text_input::{PendingImeUpdate, TextInputState};
use sigv_render::tokens::{V2Metrics, V2Tokens};
use sigv_render::wayland::{
    CurtainEdge, LogicalMotionTransform, OverlayAnchor, OverlayLayer, OverlaySpec, ShellKeyEvent,
};
use sigv_render::{PhysicalRect, SurfaceId, snap_hairline_px};

use crate::files::{
    FileCandidate, FileIndex, FileQueryHandle, FileScanHandle, FileSearchHits, FilesQuery,
    MAX_FILE_SEARCH_RESULTS, ScanOutcome, ScanPoll, fuzzy_text_score, is_explicit_path,
    list_directory_entries, parse_query, search_index_filtered, spawn_scan, spawn_search_query,
    term_requests_hidden,
};

/// Canonical launcher label shared by the pin, running-window rows, and commands.
const SIGV_SETTINGS_NAME: &str = "sigv-settings";

const LAUNCHER_DECK_W: u32 = 660;
/// Fixed deck height across all 4 modes so switching tabs or typing never triggers a Wayland
/// swapchain resize: `98px` header + `298px` body (exact fit for pins + 3 rows or 5 rows) + `34px` footer.
const LAUNCHER_DECK_H: u32 = 430;
/// Extra logical margin on right & bottom holding the `+5px, +5px` `1px` ghost wireframe echo.
const WIRE_PAD: u32 = 6;
const PIVOT_GLIDE_MS: f32 = 160.0;
const CALC_DEMO_EXPR: &str = "1920 / 16 * 9";
const LAUNCHER_ICON_LOGICAL_PX: f32 = 22.0;
const FILE_SEARCH_DEBOUNCE_MS: u64 = 180;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherMode {
    Apps = 0,
    Commands = 1,
    Calculator = 2,
    Files = 3,
}

impl LauncherMode {
    const ALL: [Self; 4] = [Self::Apps, Self::Commands, Self::Calculator, Self::Files];

    fn from_idx(i: u8) -> Self {
        match i % 4 {
            1 => Self::Commands,
            2 => Self::Calculator,
            3 => Self::Files,
            _ => Self::Apps,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Apps => "APPS",
            Self::Commands => "COMMANDS",
            Self::Calculator => "CALCULATOR",
            Self::Files => "FILES",
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Self::Apps => "/",
            Self::Commands => ">",
            Self::Calculator => "=",
            Self::Files => "~",
        }
    }

    fn placeholder(self) -> &'static str {
        match self {
            Self::Apps => "Search applications, workspaces...",
            Self::Commands => "Run Niri IPC or SIGV command...",
            Self::Calculator => "e.g. 1920 / 16 * 9",
            Self::Files => "Search Home files... (/path/...term)",
        }
    }

    fn tab_width_px(self) -> f32 {
        match self {
            Self::Apps => 48.0,
            Self::Commands => 74.0,
            Self::Calculator => 86.0,
            Self::Files => 54.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DesktopApp {
    pub desktop_id: String,
    pub name: String,
    pub localized_name: Option<String>,
    pub comment: String,
    pub exec: String,
    pub icon: Option<String>,
    pub wm_class: Option<String>,
    pub keywords: String,
}

#[derive(Debug, Clone)]
pub enum LauncherAction {
    SpawnDesktop(String),
    OpenPath(PathBuf),
    FocusWindow(u64),
    NiriRawAction(serde_json::Value),
    ToggleDashboard,
    ToggleSurface(String),
    ToggleBarForm,
    CycleWidgetStyle,
    LockSession,
    TogglePolarity,
    ToggleMaterial,
    SetBarEdge(String),
    ReloadConfig,
    CopyClipboard(String),
    RunSigv(Vec<String>),
    RunSigvTerminal(Vec<String>),
    UpdatePinnedApps(Vec<String>),
    None,
}

#[derive(Debug, Clone)]
struct LauncherPin {
    pin_id: String,
    glyph: String,
    icon: Option<RasterIcon>,
    name: String,
    ws_tag: Option<String>,
    action: LauncherAction,
    jump_action: Option<LauncherAction>,
}

#[derive(Debug, Clone)]
struct LauncherEntry {
    badge: String,
    icon: Option<RasterIcon>,
    icon_candidates: Vec<String>,
    icon_resolved: bool,
    pin_id: Option<String>,
    title: String,
    subtitle: String,
    ws_tag: Option<String>,
    keycap: Option<String>,
    action: LauncherAction,
    ctrl_action: Option<LauncherAction>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LauncherPhase {
    Closed,
    Entering,
    Open,
    Exiting,
}

/// Indexes above this entry count match off the Wayland UI thread so rapid typing
/// stays strictly non-blocking even on 250k-file trees.
const ASYNC_FILE_QUERY_THRESHOLD: usize = 10_000;

struct CachedFileHits {
    root: PathBuf,
    term: String,
    include_hidden: bool,
    hits: FileSearchHits,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum FilesSearchPhase {
    #[default]
    Idle,
    Pending,
    Scanning,
    MissingRoot(PathBuf),
    Failed {
        root: PathBuf,
        include_hidden: bool,
        message: String,
    },
}

struct PendingFileScan {
    deadline: Instant,
    root: PathBuf,
    include_hidden: bool,
}

pub struct LauncherController {
    phase: LauncherPhase,
    phase_started: Instant,
    mode: LauncherMode,
    pivot_from: f32,
    pivot_to: f32,
    pivot_started: Instant,
    pivot_animating: bool,
    input: TextInputState,
    selected: usize,
    scroll_offset: usize,
    wheel_accum: f64,
    apps_loaded: bool,
    refresh_apps_on_open: bool,
    apps: Vec<DesktopApp>,
    files_hidden: bool,
    files_index: Option<Arc<FileIndex>>,
    files_scan: Option<FileScanHandle>,
    files_pending: Option<PendingFileScan>,
    files_query: Option<FileQueryHandle>,
    files_cached_hits: Option<CachedFileHits>,
    files_phase: FilesSearchPhase,
    files_browse_dir: Option<PathBuf>,
    files_last_query: String,
    files_total_matches: usize,
    files_wake: Option<Arc<dyn Fn() + Send + Sync>>,
    icon_cache: DesktopIconCache,
    configured_pins: Option<Vec<String>>,
    pin_edit_mode: bool,
    pin_notice: Option<String>,
    cached_pins: Vec<LauncherPin>,
    cached_entries: Vec<LauncherEntry>,
    output_logical_w: u32,
    output_logical_h: u32,
    scale: f32,
    last_copied: Option<String>,
}

impl Default for LauncherController {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            phase: LauncherPhase::Closed,
            phase_started: now,
            mode: LauncherMode::Apps,
            pivot_from: 0.0,
            pivot_to: 0.0,
            pivot_started: now,
            pivot_animating: false,
            input: TextInputState::new(),
            selected: 0,
            scroll_offset: 0,
            wheel_accum: 0.0,
            apps_loaded: false,
            refresh_apps_on_open: true,
            apps: Vec::new(),
            files_hidden: false,
            files_index: None,
            files_scan: None,
            files_pending: None,
            files_query: None,
            files_cached_hits: None,
            files_phase: FilesSearchPhase::Idle,
            files_browse_dir: None,
            files_last_query: String::new(),
            files_total_matches: 0,
            files_wake: None,
            icon_cache: DesktopIconCache::new(),
            configured_pins: None,
            pin_edit_mode: false,
            pin_notice: None,
            cached_pins: Vec::new(),
            cached_entries: Vec::new(),
            output_logical_w: 1920,
            output_logical_h: 1080,
            scale: 1.0,
            last_copied: None,
        }
    }
}

impl LauncherController {
    pub fn is_mapped(&self) -> bool {
        self.phase != LauncherPhase::Closed
    }

    pub fn is_open_or_entering(&self) -> bool {
        matches!(self.phase, LauncherPhase::Open | LauncherPhase::Entering)
    }

    pub fn set_output_logical_size(&mut self, w: u32, h: u32) {
        if w >= 640 && h >= 480 {
            self.output_logical_w = w;
            self.output_logical_h = h;
        }
    }

    fn icon_raster_px(&self) -> u32 {
        ((LAUNCHER_ICON_LOGICAL_PX * self.scale).round() as u32).clamp(16, 96)
    }

    /// Update the Wayland fractional scale factor and re-rasterize visible app icons at exact
    /// 1:1 physical pixels (`22px` @ 1.0x, `26px` @ 1.2x, `28px` @ 1.25x, `33px` @ 1.5x).
    pub fn set_scale(&mut self, scale: f32, comp: &CompositorSnapshot) -> bool {
        let clamped = scale.clamp(0.5, 4.0);
        let prev_px = self.icon_raster_px();
        self.scale = clamped;
        let next_px = self.icon_raster_px();
        if next_px == prev_px {
            return false;
        }
        if !self.cached_pins.is_empty() {
            self.cached_pins = build_pinned_launch(
                &self.apps,
                comp,
                self.configured_pins.as_deref(),
                &mut self.icon_cache,
                next_px,
            );
        }
        for entry in &mut self.cached_entries {
            if !entry.icon_candidates.is_empty() {
                entry.icon = None;
                entry.icon_resolved = false;
            }
        }
        self.ensure_visible_icons();
        true
    }

    pub fn toggle(&mut self, comp: &CompositorSnapshot, motion: MotionSpec, now: Instant) {
        if self.is_open_or_entering() {
            self.close(motion, now);
        } else {
            self.open(comp, motion, now);
        }
    }

    pub fn open(&mut self, comp: &CompositorSnapshot, motion: MotionSpec, now: Instant) {
        // Rescan on every open so apps installed after the daemon started (or a
        // fresh .desktop file) appear without restarting the shell. The scan is
        // small and only runs on an explicit user action.
        if self.refresh_apps_on_open {
            self.apps = scan_desktop_entries();
            self.apps_loaded = true;
        }
        self.files_hidden = false;
        self.reset_file_search();
        self.files_last_query.clear();
        self.input.clear();
        self.mode = LauncherMode::Apps;
        self.pivot_from = 0.0;
        self.pivot_to = 0.0;
        self.pivot_animating = false;
        self.selected = 0;
        self.scroll_offset = 0;
        self.wheel_accum = 0.0;
        self.last_copied = None;
        self.pin_edit_mode = false;
        self.pin_notice = None;
        self.refresh_entries(comp);
        self.phase = if motion.enter_ms == 0 {
            LauncherPhase::Open
        } else {
            LauncherPhase::Entering
        };
        self.phase_started = now;
    }

    pub fn close(&mut self, motion: MotionSpec, now: Instant) {
        if self.phase == LauncherPhase::Closed {
            return;
        }
        self.reset_file_search();
        self.files_last_query.clear();
        self.pivot_animating = false;
        self.phase = if motion.exit_ms == 0 {
            LauncherPhase::Closed
        } else {
            LauncherPhase::Exiting
        };
        self.phase_started = now;
    }

    pub fn is_animating(&self, motion: MotionSpec, now: Instant) -> bool {
        let phase_anim = match self.phase {
            LauncherPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            LauncherPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            _ => false,
        };
        let pivot_anim = self.pivot_animating && {
            let dur = motion.scaled_ms(PIVOT_GLIDE_MS as u32);
            dur > 0.0
                && now.saturating_duration_since(self.pivot_started).as_secs_f32() * 1000.0 < dur
        };
        phase_anim || pivot_anim
    }

    pub fn tick(&mut self, motion: MotionSpec, now: Instant) -> bool {
        let mut changed = false;
        match self.phase {
            LauncherPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = LauncherPhase::Open;
                    changed = true;
                }
            }
            LauncherPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = LauncherPhase::Closed;
                    self.pivot_animating = false;
                    changed = true;
                }
            }
            _ => {}
        }
        if self.pivot_animating {
            let dur = motion.scaled_ms(PIVOT_GLIDE_MS as u32);
            if dur <= 0.0
                || now.saturating_duration_since(self.pivot_started).as_secs_f32() * 1000.0 >= dur
            {
                self.pivot_from = self.pivot_to;
                self.pivot_animating = false;
                changed = true;
            }
        }
        changed
    }

    /// Attach the daemon's redraw callback used when an on-demand file scan finishes.
    pub fn set_file_search_wake(&mut self, wake: Arc<dyn Fn() + Send + Sync>) {
        self.files_wake = Some(wake);
    }

    /// Deadline for the Files debounce timer. No deadline exists while the launcher is
    /// idle, and no filesystem walk runs until a query has settled for a short moment.
    pub fn file_search_deadline_ms(&self, now: Instant) -> Option<u64> {
        self.files_pending
            .as_ref()
            .map(|pending| pending.deadline.saturating_duration_since(now).as_millis() as u64)
    }

    fn reset_file_search(&mut self) {
        // Dropping the handles flips their cancellation flags and stops background workers
        // promptly. No thread, timer, or index survives Files mode.
        self.files_scan = None;
        self.files_index = None;
        self.files_pending = None;
        self.files_query = None;
        self.files_cached_hits = None;
        self.files_phase = FilesSearchPhase::Idle;
        self.files_browse_dir = None;
        self.files_total_matches = 0;
    }

    fn cancel_file_scan(&mut self) {
        self.files_scan = None;
        self.files_pending = None;
        self.files_query = None;
    }

    fn files_search_busy(&self) -> bool {
        matches!(
            &self.files_phase,
            FilesSearchPhase::Pending | FilesSearchPhase::Scanning
        )
    }

    fn files_effective_hidden(&self, query: &str) -> bool {
        // A leading dot on any search term component (including scoped queries like
        // `~/project/.../.env`) enables dot-directories; Ctrl+H toggles the same state
        // for the current launcher session without touching disk.
        self.files_hidden || files_query_requests_hidden(query)
    }

    fn sync_file_search(&mut self) -> Option<(PathBuf, FilesQuery)> {
        let query = self.effective_query().to_string();
        if !self.is_open_or_entering() || self.effective_mode() != LauncherMode::Files {
            if self.files_index.is_some()
                || self.files_scan.is_some()
                || self.files_pending.is_some()
                || !matches!(&self.files_phase, FilesSearchPhase::Idle)
            {
                self.reset_file_search();
            }
            self.files_last_query.clear();
            return None;
        }

        let query_changed = query != self.files_last_query;
        let now = Instant::now();
        let deadline = now + Duration::from_millis(FILE_SEARCH_DEBOUNCE_MS);
        let home = home_dir();
        let parsed = parse_query(&query, &home);
        match &parsed {
            FilesQuery::Recursive { root, term } => {
                self.files_browse_dir = None;
                let include_hidden = self.files_hidden || term_requests_hidden(term);
                if let FilesSearchPhase::Failed {
                    root: failed_root,
                    include_hidden: failed_hidden,
                    ..
                } = &self.files_phase
                    && failed_root == root
                    && *failed_hidden == include_hidden
                {
                    self.files_last_query = query;
                    return Some((home, parsed));
                }
                // A completed hidden index is a superset that also serves non-hidden queries
                // (filtered in `search_index_filtered`), avoiding a full re-scan on backspace.
                if !term.is_empty()
                    && self.files_index.as_ref().is_some_and(|index| {
                        index.root == *root && (index.include_hidden || !include_hidden)
                    })
                {
                    self.files_pending = None;
                    // A completed index is enough; an unnecessary in-flight scan for the
                    // same scope must not keep using CPU.
                    self.files_scan = None;
                    self.files_phase = FilesSearchPhase::Idle;
                } else if self.files_scan.as_ref().is_some_and(|scan| {
                    scan.root == *root && (scan.include_hidden || !include_hidden)
                }) {
                    self.files_pending = None;
                    self.files_phase = FilesSearchPhase::Scanning;
                } else if let Some(pending) = self.files_pending.as_mut()
                    && pending.root == *root
                    && pending.include_hidden == include_hidden
                {
                    if query_changed {
                        pending.deadline = deadline;
                    }
                    self.files_phase = FilesSearchPhase::Pending;
                } else {
                    self.reset_file_search();
                    self.files_pending = Some(PendingFileScan {
                        deadline,
                        root: root.clone(),
                        include_hidden,
                    });
                    self.files_phase = FilesSearchPhase::Pending;
                }
            }
            FilesQuery::Directory { dir, .. } => {
                if self.files_scan.is_some() || self.files_pending.is_some() {
                    self.cancel_file_scan();
                }
                self.files_browse_dir = Some(dir.clone());
                self.files_phase = FilesSearchPhase::Idle;
            }
            FilesQuery::MissingRoot { root } => {
                self.cancel_file_scan();
                self.files_browse_dir = None;
                self.files_phase = FilesSearchPhase::MissingRoot(root.clone());
            }
            FilesQuery::Direct { .. } | FilesQuery::RootOnly { .. } | FilesQuery::Empty => {
                if self.files_scan.is_some() || self.files_pending.is_some() {
                    self.cancel_file_scan();
                }
                self.files_browse_dir = None;
                self.files_phase = FilesSearchPhase::Idle;
            }
        }
        self.files_last_query = query;
        Some((home, parsed))
    }

    /// Poll the active scan, start a debounced scan, and recompute entries when new
    /// data arrives. Called on UI ticks/wakeups, never by a background timer.
    pub fn tick_file_search(&mut self, comp: &CompositorSnapshot, now: Instant) -> bool {
        if !self.is_open_or_entering() || self.effective_mode() != LauncherMode::Files {
            if self.files_scan.is_some()
                || self.files_index.is_some()
                || self.files_pending.is_some()
                || self.files_query.is_some()
            {
                self.reset_file_search();
                return true;
            }
            return false;
        }

        let mut changed = false;
        let query_hits = self
            .files_query
            .as_ref()
            .and_then(FileQueryHandle::poll);
        if let Some(hits) = query_hits {
            if let Some(handle) = self.files_query.take()
                && let Some(index) = self.files_index.as_ref()
            {
                self.files_cached_hits = Some(CachedFileHits {
                    root: index.root.clone(),
                    term: handle.term.clone(),
                    include_hidden: handle.include_hidden,
                    hits,
                });
            }
            self.refresh_entries(comp);
            changed = true;
        }

        let finished = self.files_scan.as_ref().and_then(|scan| match scan.poll() {
            ScanPoll::Pending => None,
            ScanPoll::Done(outcome) => Some((outcome, scan.root.clone(), scan.include_hidden)),
        });
        if let Some((outcome, root, include_hidden)) = finished {
            self.files_scan = None;
            match outcome {
                ScanOutcome::Ready(index) => {
                    if index.root == root && index.include_hidden == include_hidden {
                        self.files_index = Some(Arc::new(index));
                        self.files_query = None;
                        self.files_cached_hits = None;
                        self.files_phase = FilesSearchPhase::Idle;
                    }
                }
                ScanOutcome::Cancelled => {
                    self.files_phase = FilesSearchPhase::Idle;
                }
                ScanOutcome::Failed(message) => {
                    self.files_index = None;
                    self.files_query = None;
                    self.files_cached_hits = None;
                    self.files_phase = FilesSearchPhase::Failed {
                        root,
                        include_hidden,
                        message,
                    };
                }
            }
            self.refresh_entries(comp);
            changed = true;
        }

        if let Some(pending) = self.files_pending.as_ref()
            && now >= pending.deadline
        {
            let pending = self.files_pending.take().expect("pending file scan");
            let root = pending.root;
            let include_hidden = pending.include_hidden;
            match spawn_scan(root.clone(), include_hidden, self.files_wake.clone()) {
                Ok(handle) => {
                    self.files_scan = Some(handle);
                    self.files_phase = FilesSearchPhase::Scanning;
                }
                Err(message) => {
                    self.files_phase = FilesSearchPhase::Failed {
                        root,
                        include_hidden,
                        message,
                    };
                    self.refresh_entries(comp);
                }
            }
            changed = true;
        }
        changed
    }

    fn effective_mode(&self) -> LauncherMode {
        let q = self.input.text();
        // When the user explicitly selected the Files tab, keep Files mode so filenames
        // beginning with `>` or `=` do not hijack the active tab.
        if self.mode == LauncherMode::Files {
            return LauncherMode::Files;
        }
        if q.starts_with('>') {
            LauncherMode::Commands
        } else if q.starts_with('=') {
            LauncherMode::Calculator
        } else if q.starts_with('~') {
            LauncherMode::Files
        } else {
            self.mode
        }
    }

    fn effective_query(&self) -> &str {
        let q = self.input.text();
        let stripped = match self.effective_mode() {
            LauncherMode::Apps => q.strip_prefix('/').unwrap_or(q),
            LauncherMode::Commands => q.strip_prefix('>').unwrap_or(q),
            LauncherMode::Calculator => q.strip_prefix('=').unwrap_or(q),
            LauncherMode::Files => {
                // Keep explicit `~`, `~/...`, and `/...` intact when already on the Files
                // tab so bare `~` resolves directly to `$HOME`. Only strip a bare `~`
                // prefix used to jump into Files from another tab.
                if self.mode == LauncherMode::Files || q.starts_with("~/") {
                    q
                } else {
                    q.strip_prefix('~').unwrap_or(q)
                }
            }
        };
        stripped.trim()
    }

    fn pivot_position(&self, motion: MotionSpec, now: Instant) -> f32 {
        let target = self.effective_mode() as u8 as f32;
        if !self.pivot_animating {
            return target;
        }
        let dur = motion.scaled_ms(PIVOT_GLIDE_MS as u32);
        if dur <= 0.0 {
            return self.pivot_to;
        }
        let t = (now.saturating_duration_since(self.pivot_started).as_secs_f32() * 1000.0 / dur)
            .clamp(0.0, 1.0);
        let eased = motion.enter_curve.sample(t);
        self.pivot_from + (self.pivot_to - self.pivot_from) * eased
    }

    fn start_pivot_glide(&mut self, next: LauncherMode, motion: MotionSpec, now: Instant) {
        let cur = self.pivot_position(motion, now);
        let target = next as u8 as f32;
        self.mode = next;
        if (cur - target).abs() < 0.01 || motion.enter_ms == 0 {
            self.pivot_from = target;
            self.pivot_to = target;
            self.pivot_animating = false;
        } else {
            self.pivot_from = cur;
            self.pivot_to = target;
            self.pivot_started = now;
            self.pivot_animating = true;
        }
    }

    fn visible_rows(&self) -> usize {
        if self.effective_mode() == LauncherMode::Apps && self.effective_query().is_empty() {
            3
        } else {
            5
        }
    }

    fn ensure_visible_icons(&mut self) {
        let total = self.cached_entries.len();
        if total == 0 {
            return;
        }
        let icon_px = self.icon_raster_px();
        let vis = self.visible_rows();
        let start = self.scroll_offset.min(total.saturating_sub(1));
        let end = (start + vis).min(total);
        for entry in &mut self.cached_entries[start..end] {
            if !entry.icon_resolved {
                if !entry.icon_candidates.is_empty() {
                    let refs: Vec<&str> = entry.icon_candidates.iter().map(String::as_str).collect();
                    entry.icon = self.icon_cache.resolve_any(&refs, icon_px);
                }
                entry.icon_resolved = true;
            }
        }
    }

    fn sync_scroll_to_selection(&mut self) {
        let total = self.cached_entries.len();
        if total == 0 {
            self.selected = 0;
            self.scroll_offset = 0;
            return;
        }
        let vis = self.visible_rows();
        if self.selected >= total {
            self.selected = total - 1;
        }
        let max_scroll = total.saturating_sub(vis);
        if self.selected < self.scroll_offset {
            self.scroll_offset = self.selected;
        } else if self.selected >= self.scroll_offset + vis {
            self.scroll_offset = self.selected + 1 - vis;
        }
        self.scroll_offset = self.scroll_offset.min(max_scroll);
        self.ensure_visible_icons();
    }

    /// Scroll the launcher result viewport with mouse wheel or touchpad vertical delta.
    pub fn scroll_list(&mut self, delta_y: f64) -> bool {
        if !self.is_open_or_entering() || self.effective_mode() == LauncherMode::Calculator {
            return false;
        }
        let total = self.cached_entries.len();
        let vis = self.visible_rows();
        let max_scroll = total.saturating_sub(vis);
        if max_scroll == 0 || delta_y == 0.0 {
            return false;
        }
        // Reset residual accumulator immediately when the user reverses scroll direction.
        if (delta_y > 0.0 && self.wheel_accum < 0.0) || (delta_y < 0.0 && self.wheel_accum > 0.0) {
            self.wheel_accum = 0.0;
        }
        self.wheel_accum += delta_y;
        // 36px per launcher row step: 1 discrete mouse wheel notch (48px) steps 1 row cleanly
        // while smooth touchpad swipes feel snappy without overshooting.
        const ROW_SCROLL_PX: f64 = 36.0;
        let steps = (self.wheel_accum / ROW_SCROLL_PX).trunc() as isize;
        if steps == 0 {
            return false;
        }
        self.wheel_accum -= (steps as f64) * ROW_SCROLL_PX;
        let next_off = (self.scroll_offset as isize + steps).clamp(0, max_scroll as isize) as usize;
        if next_off == self.scroll_offset {
            return false;
        }
        self.scroll_offset = next_off;
        let vis_last = (self.scroll_offset + vis).min(total).saturating_sub(1);
        if self.selected < self.scroll_offset {
            self.selected = self.scroll_offset;
        } else if self.selected > vis_last {
            self.selected = vis_last;
        }
        self.ensure_visible_icons();
        true
    }

    pub fn sync_configured_pins(
        &mut self,
        pins: Option<Vec<String>>,
        comp: &CompositorSnapshot,
    ) {
        if self.configured_pins == pins {
            return;
        }
        self.configured_pins = pins;
        if self.apps_loaded {
            self.refresh_entries(comp);
        }
    }

    pub fn toggle_pin_edit_mode(&mut self) -> bool {
        self.pin_edit_mode = !self.pin_edit_mode;
        self.pin_notice = None;
        true
    }

    fn current_pin_ids(&self) -> Vec<String> {
        if let Some(cfg) = &self.configured_pins {
            cfg.iter().take(4).cloned().collect()
        } else {
            self.cached_pins
                .iter()
                .take(4)
                .map(|p| p.pin_id.clone())
                .collect()
        }
    }

    fn is_pin_id_pinned(&self, pin_id: &str) -> bool {
        self.cached_pins
            .iter()
            .any(|p| p.pin_id.eq_ignore_ascii_case(pin_id))
    }

    /// Pin or unpin the app represented by `cached_entries[entry_idx]`.
    /// Returns `Some(updated_pin_ids)` when the persistent pin list changed.
    pub fn toggle_pin_for_entry(
        &mut self,
        entry_idx: usize,
        comp: &CompositorSnapshot,
    ) -> Option<Vec<String>> {
        let pin_id = self.cached_entries.get(entry_idx)?.pin_id.clone()?;
        let mut ids = self.current_pin_ids();
        if let Some(pos) = ids.iter().position(|id| id.eq_ignore_ascii_case(&pin_id)) {
            ids.remove(pos);
            self.pin_notice = None;
        } else if ids.len() >= 4 {
            self.pin_notice = Some("MAX 4 PINS · UNPIN ONE FIRST".into());
            return None;
        } else {
            ids.push(pin_id);
            self.pin_notice = None;
        }
        self.configured_pins = Some(ids.clone());
        self.refresh_entries(comp);
        Some(ids)
    }

    /// Remove the pin at slot `pin_idx` from the launcher pinned bar.
    pub fn unpin_slot(
        &mut self,
        pin_idx: usize,
        comp: &CompositorSnapshot,
    ) -> Option<Vec<String>> {
        let mut ids = self.current_pin_ids();
        if pin_idx >= ids.len() {
            return None;
        }
        ids.remove(pin_idx);
        self.pin_notice = None;
        self.configured_pins = Some(ids.clone());
        self.refresh_entries(comp);
        Some(ids)
    }

    /// Reorder a pinned slot left (`dir < 0`) or right (`dir > 0`).
    pub fn move_pin_slot(
        &mut self,
        pin_idx: usize,
        dir: i8,
        comp: &CompositorSnapshot,
    ) -> Option<Vec<String>> {
        let mut ids = self.current_pin_ids();
        if pin_idx >= ids.len() || dir == 0 {
            return None;
        }
        let target = if dir < 0 {
            pin_idx.checked_sub(1)?
        } else {
            let next = pin_idx + 1;
            if next >= ids.len() {
                return None;
            }
            next
        };
        ids.swap(pin_idx, target);
        self.pin_notice = None;
        self.configured_pins = Some(ids.clone());
        self.refresh_entries(comp);
        Some(ids)
    }

    pub fn refresh_entries(&mut self, comp: &CompositorSnapshot) {
        let parsed_files = self.sync_file_search();
        if self.effective_mode() == LauncherMode::Apps {
            let icon_px = self.icon_raster_px();
            self.cached_pins = build_pinned_launch(
                &self.apps,
                comp,
                self.configured_pins.as_deref(),
                &mut self.icon_cache,
                icon_px,
            );
        }
        self.cached_entries = self.compute_entries(comp, parsed_files);
        self.sync_scroll_to_selection();
    }

    fn compute_entries(
        &mut self,
        comp: &CompositorSnapshot,
        parsed_files: Option<(PathBuf, FilesQuery)>,
    ) -> Vec<LauncherEntry> {
        let mode = self.effective_mode();
        let query = self.effective_query().to_string();

        match mode {
            LauncherMode::Apps => {
                let q_low = query.to_ascii_lowercase();
                if query.is_empty() {
                    // Empty Apps state (`SURFACES_V2.md §6`): 3 clean visible rows below the
                    // pinned bar, backed by all running Niri windows followed by all installed
                    // desktop apps so Up/Down/PgUp/PgDn and wheel scroll smoothly through all items.
                    let mut out: Vec<LauncherEntry> = Vec::with_capacity(comp.windows.len() + self.apps.len());
                    for w in &comp.windows {
                        let matched = find_app_for_window(&self.apps, &w.app_id);
                        let app_label = window_app_label(matched, &w.app_id);
                        let sub = if w.title.is_empty() {
                            w.app_id.clone()
                        } else {
                            w.title.clone()
                        };
                        let ws_tag = w
                            .workspace_idx
                            .map(|idx| format!("WS {idx:02} · RUNNING"))
                            .or_else(|| Some("RUNNING".into()));
                        let (action, jump_action) = window_launch_actions(matched, w.id);
                        let pin_id = window_pin_id(matched, &w.app_id);
                        out.push(LauncherEntry {
                            badge: app_monogram(&app_label),
                            icon: None,
                            icon_candidates: if w.app_id.eq_ignore_ascii_case("sigv-settings") {
                                Vec::new()
                            } else {
                                window_icon_candidates(matched, &w.app_id)
                            },
                            icon_resolved: false,
                            pin_id,
                            title: app_label,
                            subtitle: sub,
                            ws_tag,
                            keycap: None,
                            action,
                            ctrl_action: jump_action,
                        });
                    }

                    for app in &self.apps {
                        if out.iter().any(|e| e.title.eq_ignore_ascii_case(&app.name)) {
                            continue;
                        }
                        out.push(desktop_app_to_entry(app, None));
                    }
                    return out;
                }

                // Live typing: prioritize matching running Niri windows, then all scored `.desktop` apps
                let mut out = Vec::new();
                for w in &comp.windows {
                    let matched = find_app_for_window(&self.apps, &w.app_id);
                    let app_label = window_app_label(matched, &w.app_id);
                    if app_label.to_ascii_lowercase().contains(&q_low)
                        || w.app_id.to_ascii_lowercase().contains(&q_low)
                        || w.title.to_ascii_lowercase().contains(&q_low)
                    {
                        let ws_tag = w
                            .workspace_idx
                            .map(|idx| format!("WS {idx:02} · RUNNING"))
                            .or_else(|| Some("RUNNING".into()));
                        let (action, jump_action) = window_launch_actions(matched, w.id);
                        let pin_id = window_pin_id(matched, &w.app_id);
                        out.push(LauncherEntry {
                            badge: app_monogram(&app_label),
                            icon: None,
                            icon_candidates: if w.app_id.eq_ignore_ascii_case("sigv-settings") {
                                Vec::new()
                            } else {
                                window_icon_candidates(matched, &w.app_id)
                            },
                            icon_resolved: false,
                            pin_id,
                            title: app_label,
                            subtitle: if w.title.is_empty() {
                                w.app_id.clone()
                            } else {
                                w.title.clone()
                            },
                            ws_tag,
                            keycap: None,
                            action,
                            ctrl_action: jump_action,
                        });
                    }
                }

                let mut scored: Vec<(i32, usize)> = self
                    .apps
                    .iter()
                    .enumerate()
                    .filter_map(|(i, app)| {
                        let score = score_app(app, &q_low, &query);
                        (score > 0).then_some((score, i))
                    })
                    .collect();
                scored.sort_by(|a, b| {
                    b.0.cmp(&a.0)
                        .then_with(|| self.apps[a.1].name.cmp(&self.apps[b.1].name))
                });

                for (_, idx) in scored {
                    let app = &self.apps[idx];
                    if out
                        .iter()
                        .any(|e| e.title.eq_ignore_ascii_case(&app.name) && e.ws_tag.is_some())
                    {
                        continue;
                    }
                    out.push(desktop_app_to_entry(app, None));
                }
                out
            }
            LauncherMode::Commands => {
                let all = builtin_commands();
                if query.is_empty() {
                    return all;
                }
                let q_low = query.to_lowercase();
                let mut scored: Vec<(i64, usize)> = all
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, command)| {
                        score_command(command, &q_low).map(|score| (score, idx))
                    })
                    .collect();
                scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                scored
                    .into_iter()
                    .map(|(_, idx)| all[idx].clone())
                    .collect()
            }
            LauncherMode::Calculator => Vec::new(),
            LauncherMode::Files => {
                let (home, parsed) = parsed_files.unwrap_or_else(|| {
                    let home = home_dir();
                    let parsed = parse_query(&query, &home);
                    (home, parsed)
                });
                match parsed {
                    FilesQuery::Empty => {
                        let include_hidden = self.files_effective_hidden(&query);
                        let mut entries = curated_config_files();
                        entries.extend(home_top_level_entries(&home, include_hidden));
                        self.files_total_matches = entries.len();
                        entries
                    }
                    FilesQuery::Direct { path } | FilesQuery::RootOnly { path } => {
                        self.files_total_matches = 1;
                        vec![file_entry_for_path(&path, None)]
                    }
                    FilesQuery::Directory { dir, filter } => {
                        let include_hidden = self.files_hidden || filter.starts_with('.');
                        match list_directory_entries(
                            &dir,
                            &filter,
                            include_hidden,
                            MAX_FILE_SEARCH_RESULTS,
                        ) {
                            Ok(listing) => {
                                self.files_total_matches = listing.total_matches;
                                listing.entries.iter().map(file_candidate_entry).collect()
                            }
                            Err(message) => {
                                self.files_phase = FilesSearchPhase::Failed {
                                    root: dir,
                                    include_hidden,
                                    message,
                                };
                                self.files_total_matches = 0;
                                Vec::new()
                            }
                        }
                    }
                    FilesQuery::MissingRoot { .. } => {
                        self.files_total_matches = 0;
                        Vec::new()
                    }
                    FilesQuery::Recursive { root, term } => {
                        let include_hidden = self.files_hidden || term_requests_hidden(&term);
                        let mut entries = Vec::new();
                        if root == home && !term.is_empty() {
                            for entry in curated_config_files() {
                                if launcher_entry_matches(&entry, &term) {
                                    entries.push(entry);
                                }
                            }
                        }
                        let curated_len = entries.len();
                        let mut indexed_total = 0usize;
                        if let Some(index) = self.files_index.as_ref().cloned()
                            && index.root == root
                            && (index.include_hidden || !include_hidden)
                        {
                            let ready_hits: Option<&FileSearchHits> = if index.entries.len()
                                > ASYNC_FILE_QUERY_THRESHOLD
                            {
                                let cache_matches = self.files_cached_hits.as_ref().is_some_and(
                                    |cached| {
                                        cached.root == root
                                            && cached.term == term
                                            && cached.include_hidden == include_hidden
                                    },
                                );
                                if cache_matches {
                                    self.files_query = None;
                                    self.files_cached_hits.as_ref().map(|c| &c.hits)
                                } else {
                                    let job_matches = self.files_query.as_ref().is_some_and(
                                        |job| {
                                            job.term == term
                                                && job.include_hidden == include_hidden
                                        },
                                    );
                                    if !job_matches {
                                        // Drop previous query handle first so its worker cancels immediately.
                                        self.files_query = None;
                                        if let Ok(handle) = spawn_search_query(
                                            Arc::clone(&index),
                                            term.clone(),
                                            include_hidden,
                                            MAX_FILE_SEARCH_RESULTS,
                                            self.files_wake.clone(),
                                        ) {
                                            self.files_query = Some(handle);
                                        }
                                    }
                                    // Keep the previous file rows visible while the background
                                    // query computes, eliminating both input stall and list flicker.
                                    if !self.cached_entries.is_empty()
                                        && self.cached_entries.iter().all(|entry| {
                                            matches!(&entry.action, LauncherAction::OpenPath(_))
                                        })
                                    {
                                        return self.cached_entries.clone();
                                    }
                                    None
                                }
                            } else {
                                None
                            };

                            let sync_hits = if index.entries.len() <= ASYNC_FILE_QUERY_THRESHOLD {
                                Some(search_index_filtered(
                                    &index,
                                    &term,
                                    include_hidden,
                                    MAX_FILE_SEARCH_RESULTS,
                                ))
                            } else {
                                None
                            };

                            if let Some(hits) = ready_hits.or(sync_hits.as_ref()) {
                                indexed_total = hits.total_matches;
                                for &candidate_idx in &hits.indices {
                                    let candidate = &index.entries[candidate_idx];
                                    if entries[..curated_len].iter().any(|entry| {
                                        matches!(
                                            &entry.action,
                                            LauncherAction::OpenPath(path) if path == &candidate.path
                                        )
                                    }) {
                                        continue;
                                    }
                                    entries.push(file_candidate_entry(candidate));
                                }
                            }
                        }
                        self.files_total_matches = indexed_total.max(entries.len());
                        entries
                    }
                }
            }
        }
    }

    fn files_ghost_suffix(&self) -> Option<String> {
        if self.effective_mode() != LauncherMode::Files || self.files_browse_dir.is_none() {
            return None;
        }
        let raw = self.input.text();
        if raw.is_empty() || raw.ends_with(char::is_whitespace) {
            return None;
        }
        let entry = self.cached_entries.get(self.selected)?;
        let is_dir = entry.keycap.as_deref() == Some("DIR");
        let leaf = if raw.ends_with('/') {
            ""
        } else {
            let (_, tail) = raw.rsplit_once('/')?;
            tail
        };
        let rest = strip_prefix_case_insensitive(&entry.title, leaf)?;
        let suffix = if is_dir {
            format!("{rest}/")
        } else {
            rest.to_string()
        };
        (!suffix.is_empty()).then_some(suffix)
    }

    fn complete_selected_file_entry(&mut self, comp: &CompositorSnapshot) -> bool {
        let Some(entry) = self.cached_entries.get(self.selected) else {
            return false;
        };
        let LauncherAction::OpenPath(path) = &entry.action else {
            return false;
        };
        let is_dir = entry.keycap.as_deref() == Some("DIR");
        let home = home_dir();
        let prefer_tilde = self.input.text().starts_with('~') || self.input.text().is_empty();
        let next_input = if prefer_tilde && let Ok(rel) = path.strip_prefix(&home) {
            if is_dir {
                if rel.as_os_str().is_empty() {
                    "~/".to_string()
                } else {
                    format!("~/{}/", rel.display())
                }
            } else {
                format!("~/{}", rel.display())
            }
        } else {
            let raw = path.display().to_string();
            if is_dir {
                if raw == "/" {
                    "/".to_string()
                } else {
                    format!("{}/", raw.trim_end_matches('/'))
                }
            } else {
                raw
            }
        };
        if self.input.text() == next_input {
            return false;
        }
        self.mode = LauncherMode::Files;
        self.input.clear();
        self.input.insert_text(&next_input);
        self.selected = 0;
        self.scroll_offset = 0;
        self.wheel_accum = 0.0;
        self.last_copied = None;
        self.refresh_entries(comp);
        true
    }

    pub fn on_ime_done(&mut self, pending: PendingImeUpdate, comp: &CompositorSnapshot) -> bool {
        if !self.is_open_or_entering() {
            return false;
        }
        let changed = self.input.apply_ime_done(pending);
        if changed {
            self.selected = 0;
            self.scroll_offset = 0;
            self.wheel_accum = 0.0;
            self.refresh_entries(comp);
        }
        changed
    }

    pub fn set_tab(
        &mut self,
        idx: u8,
        comp: &CompositorSnapshot,
        motion: MotionSpec,
        now: Instant,
    ) -> bool {
        let next = LauncherMode::from_idx(idx);
        // Strip explicit mode prefixes when user manually switches tabs
        let raw = self.input.text().to_string();
        if raw.starts_with('>') || raw.starts_with('=') || raw.starts_with('~') {
            self.input.clear();
        }
        self.start_pivot_glide(next, motion, now);
        self.selected = 0;
        self.scroll_offset = 0;
        self.wheel_accum = 0.0;
        self.last_copied = None;
        self.pin_edit_mode = false;
        self.pin_notice = None;
        self.refresh_entries(comp);
        true
    }

    pub fn activate_pin(&mut self, idx: usize, motion: MotionSpec, now: Instant) -> LauncherAction {
        if self.pin_edit_mode {
            return LauncherAction::None;
        }
        if let Some(pin) = self.cached_pins.get(idx) {
            let act = pin.action.clone();
            if !matches!(act, LauncherAction::None) {
                self.close(motion, now);
            }
            act
        } else {
            LauncherAction::None
        }
    }

    /// Secondary pin action: jump to the already-running window instead of launching a new one.
    pub fn activate_pin_jump(
        &mut self,
        idx: usize,
        motion: MotionSpec,
        now: Instant,
    ) -> LauncherAction {
        if self.pin_edit_mode {
            return LauncherAction::None;
        }
        let Some(pin) = self.cached_pins.get(idx) else {
            return LauncherAction::None;
        };
        let Some(action @ LauncherAction::FocusWindow(_)) = pin.jump_action.clone() else {
            return LauncherAction::None;
        };
        self.close(motion, now);
        action
    }

    pub fn activate_calc_copy(&mut self) -> LauncherAction {
        let expr = self.effective_query();
        let eval_src = if expr.is_empty() { CALC_DEMO_EXPR } else { expr };
        if let Ok(val) = eval_math(eval_src) {
            let formatted = format_number(val);
            self.last_copied = Some(formatted.clone());
            LauncherAction::CopyClipboard(formatted)
        } else {
            LauncherAction::None
        }
    }

    pub fn activate_index(
        &mut self,
        idx: usize,
        ctrl: bool,
        motion: MotionSpec,
        now: Instant,
    ) -> LauncherAction {
        if self.effective_mode() == LauncherMode::Calculator {
            return self.activate_calc_copy();
        }
        if let Some(entry) = self.cached_entries.get(idx) {
            let action = if ctrl {
                entry.ctrl_action.clone().unwrap_or_else(|| entry.action.clone())
            } else {
                entry.action.clone()
            };
            if !matches!(action, LauncherAction::None) {
                self.close(motion, now);
            }
            action
        } else {
            LauncherAction::None
        }
    }

    /// Secondary entry action: jump to the already-running window instead of launching a new one.
    pub fn activate_entry_jump(
        &mut self,
        idx: usize,
        motion: MotionSpec,
        now: Instant,
    ) -> LauncherAction {
        let Some(entry) = self.cached_entries.get(idx) else {
            return LauncherAction::None;
        };
        let Some(action @ LauncherAction::FocusWindow(_)) = entry.ctrl_action.clone() else {
            return LauncherAction::None;
        };
        self.close(motion, now);
        action
    }

    /// Handle keyboard events when `sigv-launcher` has exclusive Wayland focus.
    /// Returns `(needs_redraw, optional_action)`.
    pub fn on_key(
        &mut self,
        event: ShellKeyEvent,
        comp: &CompositorSnapshot,
        motion: MotionSpec,
        now: Instant,
    ) -> (bool, Option<LauncherAction>) {
        if !self.is_open_or_entering() {
            return (false, None);
        }

        // Protect active Fcitx5 preedit from accidental Launcher navigation/launch.
        let preedit_active = self.input.has_active_preedit();
        let sym = event.keysym.raw();

        const KEY_ESC: u32 = 0xff1b;
        const KEY_RETURN: u32 = 0xff0d;
        const KEY_KP_ENTER: u32 = 0xff8d;
        const KEY_TAB: u32 = 0xff09;
        const KEY_BACKSPACE: u32 = 0xff08;
        const KEY_DELETE: u32 = 0xffff;
        const KEY_LEFT: u32 = 0xff51;
        const KEY_UP: u32 = 0xff52;
        const KEY_RIGHT: u32 = 0xff53;
        const KEY_DOWN: u32 = 0xff54;
        const KEY_PAGE_UP: u32 = 0xff55;
        const KEY_PAGE_DOWN: u32 = 0xff56;
        const KEY_HOME: u32 = 0xff50;
        const KEY_END: u32 = 0xff57;

        match sym {
            KEY_ESC => {
                if !preedit_active {
                    self.close(motion, now);
                    return (true, None);
                }
                return (false, None);
            }
            KEY_RETURN | KEY_KP_ENTER if !preedit_active => {
                if event.ctrl
                    && self.effective_mode() == LauncherMode::Files
                    && self.complete_selected_file_entry(comp)
                {
                    return (true, None);
                }
                let act = self.activate_index(self.selected, event.ctrl, motion, now);
                return (true, Some(act));
            }
            KEY_TAB if !preedit_active => {
                let cur_idx = self.effective_mode() as u8;
                let next = (cur_idx + if event.shift { 3 } else { 1 }) % 4;
                self.set_tab(next, comp, motion, now);
                return (true, None);
            }
            KEY_UP if !preedit_active => {
                let len = self.cached_entries.len();
                if len > 0 {
                    self.selected = if self.selected == 0 {
                        len - 1
                    } else {
                        self.selected - 1
                    };
                    self.sync_scroll_to_selection();
                    return (true, None);
                }
            }
            KEY_DOWN if !preedit_active => {
                let len = self.cached_entries.len();
                if len > 0 {
                    self.selected = (self.selected + 1) % len;
                    self.sync_scroll_to_selection();
                    return (true, None);
                }
            }
            KEY_PAGE_UP if !preedit_active => {
                let len = self.cached_entries.len();
                if len > 0 {
                    let prev = self.selected;
                    self.selected = self.selected.saturating_sub(self.visible_rows());
                    self.sync_scroll_to_selection();
                    return (self.selected != prev, None);
                }
            }
            KEY_PAGE_DOWN if !preedit_active => {
                let len = self.cached_entries.len();
                if len > 0 {
                    let prev = self.selected;
                    self.selected = (self.selected + self.visible_rows()).min(len - 1);
                    self.sync_scroll_to_selection();
                    return (self.selected != prev, None);
                }
            }
            KEY_BACKSPACE if !preedit_active => {
                let changed = if event.ctrl {
                    self.input.delete_word_backward()
                } else {
                    self.input.backspace()
                };
                if changed {
                    self.selected = 0;
                    self.scroll_offset = 0;
                    self.wheel_accum = 0.0;
                    self.last_copied = None;
                    self.refresh_entries(comp);
                }
                return (changed, None);
            }
            KEY_DELETE if !preedit_active => {
                let changed = self.input.delete_forward();
                if changed {
                    self.selected = 0;
                    self.scroll_offset = 0;
                    self.wheel_accum = 0.0;
                    self.last_copied = None;
                    self.refresh_entries(comp);
                }
                return (changed, None);
            }
            KEY_LEFT if !preedit_active => return (self.input.move_left(), None),
            KEY_RIGHT if !preedit_active => {
                if self.input.move_right() {
                    return (true, None);
                }
                if self.effective_mode() == LauncherMode::Files
                    && self.complete_selected_file_entry(comp)
                {
                    return (true, None);
                }
                return (false, None);
            }
            KEY_HOME if !preedit_active => {
                if self.input.text().is_empty() && !self.cached_entries.is_empty() {
                    let prev = self.selected;
                    self.selected = 0;
                    self.sync_scroll_to_selection();
                    return (self.selected != prev, None);
                }
                return (self.input.move_home(), None);
            }
            KEY_END if !preedit_active => {
                if self.input.text().is_empty() && !self.cached_entries.is_empty() {
                    let prev = self.selected;
                    self.selected = self.cached_entries.len() - 1;
                    self.sync_scroll_to_selection();
                    return (self.selected != prev, None);
                }
                return (self.input.move_end(), None);
            }
            _ => {}
        }

        if event.alt && !preedit_active {
            if matches!(sym, 0x0070 | 0x0050) && self.effective_mode() == LauncherMode::Apps {
                let updated = self.toggle_pin_for_entry(self.selected, comp);
                return (true, updated.map(LauncherAction::UpdatePinnedApps));
            }
            return (false, None);
        }

        if event.ctrl
            && !event.alt
            && !preedit_active
            && self.effective_mode() == LauncherMode::Files
            && (matches!(sym, 0x0068 | 0x0048)
                || matches!(event.utf8.as_deref(), Some("h") | Some("H")))
        {
            self.files_hidden = !self.files_hidden;
            self.reset_file_search();
            self.selected = 0;
            self.scroll_offset = 0;
            self.wheel_accum = 0.0;
            self.last_copied = None;
            self.refresh_entries(comp);
            return (true, None);
        }

        if event.ctrl && !preedit_active {
            match event.utf8.as_deref() {
                Some("n") | Some("N") | Some("\u{0e}") => {
                    let len = self.cached_entries.len();
                    if len > 0 {
                        self.selected = (self.selected + 1) % len;
                        self.sync_scroll_to_selection();
                        return (true, None);
                    }
                    return (false, None);
                }
                Some("p") | Some("P") | Some("\u{10}") => {
                    let len = self.cached_entries.len();
                    if len > 0 {
                        self.selected = if self.selected == 0 {
                            len - 1
                        } else {
                            self.selected - 1
                        };
                        self.sync_scroll_to_selection();
                        return (true, None);
                    }
                    return (false, None);
                }
                Some("u") | Some("U") | Some("\u{15}") => {
                    let c = self.input.clear_to_start();
                    if c {
                        self.selected = 0;
                        self.scroll_offset = 0;
                        self.wheel_accum = 0.0;
                        self.last_copied = None;
                        self.refresh_entries(comp);
                    }
                    return (c, None);
                }
                Some("w") | Some("W") | Some("\u{17}") => {
                    let c = self.input.delete_word_backward();
                    if c {
                        self.selected = 0;
                        self.scroll_offset = 0;
                        self.wheel_accum = 0.0;
                        self.last_copied = None;
                        self.refresh_entries(comp);
                    }
                    return (c, None);
                }
                _ => return (false, None),
            }
        }

        let candidate_utf8 = event
            .utf8
            .filter(|s| !s.is_empty() && !s.chars().all(char::is_control))
            .or_else(|| {
                event
                    .keysym
                    .key_char()
                    .filter(|c| !c.is_control())
                    .map(|c| c.to_string())
            });
        if !event.ctrl && !event.alt && !preedit_active && let Some(utf8) = candidate_utf8 {
            let prev_mode = self.effective_mode();
            self.input.insert_text(&utf8);
            let next_mode = self.effective_mode();
            if next_mode != prev_mode {
                self.start_pivot_glide(next_mode, motion, now);
            }
            self.selected = 0;
            self.scroll_offset = 0;
            self.wheel_accum = 0.0;
            self.last_copied = None;
            self.refresh_entries(comp);
            return (true, None);
        }

        (false, None)
    }

    pub fn overlay_spec(
        &self,
        config: &SigvConfig,
        motion: MotionSpec,
        now: Instant,
    ) -> Option<OverlaySpec> {
        if self.phase == LauncherPhase::Closed {
            return None;
        }

        let progress = match self.phase {
            LauncherPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if dur <= 0.0 {
                    1.0
                } else {
                    let t = (now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0
                        / dur)
                        .clamp(0.0, 1.0);
                    motion.enter_curve.sample(t)
                }
            }
            LauncherPhase::Open => 1.0,
            LauncherPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                if dur <= 0.0 {
                    0.0
                } else {
                    let t = (now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0
                        / dur)
                        .clamp(0.0, 1.0);
                    1.0 - motion.exit_curve.sample(t)
                }
            }
            LauncherPhase::Closed => 0.0,
        };

        let deck_w = LAUNCHER_DECK_W.min(self.output_logical_w.saturating_sub(32).max(360));
        let deck_h = LAUNCHER_DECK_H;
        let top_pct = if self.output_logical_w <= 1360 {
            0.075
        } else {
            0.105
        };
        let top_margin = ((self.output_logical_h as f32) * top_pct)
            .round()
            .clamp(44.0, 220.0) as i32;

        // Logical caret rect right beneath input text for Fcitx5 candidate popup positioning.
        let disp = self.input.display_string();
        let approx_text_w = (disp.chars().count() as i32 * 13).min((deck_w as i32) - 180);
        let ime_rect = (66 + approx_text_w, 54, 2, 28);

        let shift_px = motion.shift_px.min(14.0);
        let is_pivot_anim = self.pivot_animating;
        Some(OverlaySpec {
            id: SurfaceId::Launcher,
            layer: OverlayLayer::Overlay,
            anchor: OverlayAnchor::TopCenter,
            margin: (top_margin, 0, 0, 0),
            width: deck_w + WIRE_PAD,
            height: deck_h + WIRE_PAD,
            keyboard_exclusive: self.is_open_or_entering(),
            blur_enabled: config.theme.material == Material::Blur,
            // Exact 660px body blur & input rects so the +5px ghost wireframe strip stays crisp & click-through.
            blur_rects: vec![(0, 0, deck_w as i32, deck_h as i32)],
            input_rects: vec![(0, 0, deck_w as i32, deck_h as i32)],
            animating: self.is_animating(motion, now),
            relayout_while_animating: is_pivot_anim,
            // Smooth slide-fade reveal with zero persistent clip-path (`LANGUAGE_V2.md Law 6`).
            transform: LogicalMotionTransform {
                offset_x: 0.0,
                offset_y: shift_px * (1.0 - progress),
                curtain_edge: CurtainEdge::None,
                clip_open: 1.0,
                opacity: progress,
            },
            ime_cursor_rect: Some(ime_rect),
        })
    }

    #[cfg(test)]
    pub fn set_test_state(&mut self, mode: LauncherMode, query: &str, comp: &CompositorSnapshot) {
        self.apps_loaded = true;
        self.mode = mode;
        self.pivot_from = mode as u8 as f32;
        self.pivot_to = self.pivot_from;
        self.pivot_animating = false;
        self.input.clear();
        if !query.is_empty() {
            self.input.insert_text(query);
        }
        self.selected = 0;
        self.scroll_offset = 0;
        self.wheel_accum = 0.0;
        self.refresh_entries(comp);
    }

    #[cfg(test)]
    pub fn select_test_index(&mut self, idx: usize) {
        self.selected = idx;
        self.sync_scroll_to_selection();
    }

    pub fn build_element(
        &self,
        config: &SigvConfig,
        tokens: &PolarityTokens,
        motion: MotionSpec,
        logical_w: f32,
        logical_h: f32,
        now: Instant,
    ) -> Element {
        let v2 = V2Tokens::from_polarity(
            tokens,
            config.theme.polarity,
            config.theme.material,
            config.theme.grain_opacity,
        );

        let deck_w = (logical_w - WIRE_PAD as f32).max(320.0);
        let deck_h = (logical_h - WIRE_PAD as f32).max(260.0);
        let active_mode = self.effective_mode();
        let query = self.effective_query();
        let entries = &self.cached_entries;

        // 1. Header Top Zone: Pivot Mode Rail + Wide Editorial Search Row (`98px` total)
        let pivot_pos = self.pivot_position(motion, now);
        let blade_col = v2.sig_vivid;
        let tab_gap = 8.0_f32;
        let tab_origins: [f32; 4] = [
            0.0,
            LauncherMode::Apps.tab_width_px() + tab_gap,
            LauncherMode::Apps.tab_width_px() + LauncherMode::Commands.tab_width_px() + tab_gap * 2.0,
            LauncherMode::Apps.tab_width_px()
                + LauncherMode::Commands.tab_width_px()
                + LauncherMode::Calculator.tab_width_px()
                + tab_gap * 3.0,
        ];
        let tab_widths: [f32; 4] = [
            LauncherMode::Apps.tab_width_px(),
            LauncherMode::Commands.tab_width_px(),
            LauncherMode::Calculator.tab_width_px(),
            LauncherMode::Files.tab_width_px(),
        ];

        let mut mode_strip = row()
            .h(38.0)
            .gap(tab_gap)
            .align_stretch()
            .bg_canvas(Arc::new(move |rect, scale, cmds| {
                // Smooth 160ms SIGV Expo gliding 2px Signal Blade pivot underline
                let idx_lo = (pivot_pos.floor() as usize).min(3);
                let idx_hi = (pivot_pos.ceil() as usize).min(3);
                let frac = (pivot_pos - idx_lo as f32).clamp(0.0, 1.0);
                let bx = tab_origins[idx_lo] + (tab_origins[idx_hi] - tab_origins[idx_lo]) * frac;
                let bw = tab_widths[idx_lo] + (tab_widths[idx_hi] - tab_widths[idx_lo]) * frac;
                let phys = rect.snap_physical(scale);
                let bh = snap_hairline_px(2.0, scale);
                let px0 = ((rect.x + bx) * scale).round() as i32;
                let px1 = ((rect.x + bx + bw) * scale).round() as i32;
                if px1 > px0 && bh > 0 {
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: px0,
                            y: phys.y + phys.h - bh,
                            w: px1 - px0,
                            h: bh,
                        },
                        color: blade_col,
                    });
                }
            }));

        for m in LauncherMode::ALL {
            let is_cur = m == active_mode;
            let tab = row()
                .w(m.tab_width_px())
                .h(38.0)
                .align_center()
                .justify_center()
                .hover_bg(v2.elev_sub)
                .id(WidgetId::LauncherTab(m as u8))
                .child(
                    text(
                        m.label(),
                        FontRole::Mono,
                        10.5,
                        if is_cur { v2.text_primary } else { v2.text_muted },
                    )
                    .shrink(0.0),
                );
            mode_strip = mode_strip.child(tab);
        }

        let piv_bar = row()
            .full_w()
            .h(38.0)
            .px(24.0)
            .align_center()
            .border_bottom(1.0, v2.hair_soft)
            .children([
                mode_strip,
                spacer(),
                row().align_center().gap(10.0).shrink(0.0).children([
                    reg_triad(v2.sig_vivid),
                    text("TAB · MODE", FontRole::Mono, 9.5, v2.text_muted).shrink(0.0),
                    crosshair_7px(v2.sig_vivid.with_alpha_f32(0.65)),
                ]),
            ]);

        // Search Row (`60px`): Prefix box + wide ExtraLight input w/ IME preedit + hit count + ESC cap
        let pfx_box = row()
            .w(28.0)
            .h(28.0)
            .align_center()
            .justify_center()
            .bg(v2.tint)
            .border_all(1.0, v2.v_48)
            .shrink(0.0)
            .child(text(active_mode.prefix(), FontRole::Mono, 13.5, v2.sig_vivid).shrink(0.0));

        let (before, preedit_opt, after) = self.input.display_parts();
        let is_empty = before.is_empty() && preedit_opt.is_none() && after.is_empty();

        let mut text_line = row().align_center().grow(1.0).clip();
        if is_empty {
            text_line = text_line.children([
                blade_v(24.0, v2.sig_vivid),
                row().w(6.0).shrink(0.0),
                text(
                    active_mode.placeholder(),
                    FontRole::SansLight,
                    20.0,
                    v2.text_muted,
                )
                .shrink(0.0),
            ]);
        } else {
            if !before.is_empty() {
                text_line = text_line.child(
                    text(before, FontRole::SansLight, 24.0, v2.text_primary).shrink(0.0),
                );
            }
            if let Some(pre) = preedit_opt {
                // Fcitx5 uncommitted Pinyin preedit underlined with 2px sig-secondary
                text_line = text_line.child(
                    col()
                        .shrink(0.0)
                        .child(
                            text(pre, FontRole::SansRegular, 24.0, v2.sig_secondary).shrink(0.0),
                        )
                        .child(blade_h(18.0, v2.sig_secondary)),
                );
            }
            // Static non-blinking 2px Signal Blade caret (Zero-Idle!)
            text_line = text_line.child(blade_v(24.0, v2.sig_vivid));
            if !after.is_empty() {
                text_line = text_line.child(
                    text(after, FontRole::SansLight, 24.0, v2.text_primary).shrink(0.0),
                );
            } else if preedit_opt.is_none()
                && active_mode == LauncherMode::Files
                && let Some(ghost) = self.files_ghost_suffix()
            {
                // Fish-style inline completion preview accepted via `→` or `Ctrl+Enter`.
                text_line = text_line.child(
                    text(ghost, FontRole::SansLight, 24.0, v2.text_muted).shrink(0.0),
                );
            }
        }

        let hit_label = if active_mode == LauncherMode::Calculator {
            "PRECISION CALC".to_string()
        } else if active_mode == LauncherMode::Files && self.files_search_busy() {
            "SCANNING".to_string()
        } else if active_mode == LauncherMode::Files
            && matches!(&self.files_phase, FilesSearchPhase::MissingRoot(_))
        {
            "PATH NOT FOUND".to_string()
        } else if active_mode == LauncherMode::Files
            && matches!(&self.files_phase, FilesSearchPhase::Failed { .. })
        {
            "SEARCH FAILED".to_string()
        } else if active_mode == LauncherMode::Files && self.files_total_matches > entries.len() {
            format!("{}+ MATCHES", entries.len())
        } else if active_mode == LauncherMode::Files
            && self
                .files_index
                .as_ref()
                .is_some_and(|index| index.truncated)
        {
            if entries.is_empty() {
                "0 MATCHES".to_string()
            } else {
                format!("{}+ MATCHES", entries.len())
            }
        } else if entries.len() == 1 {
            "1 MATCH".to_string()
        } else {
            format!("{} MATCHES", entries.len())
        };
        let esc_cap = row()
            .px(6.0)
            .py(2.0)
            .bg(v2.zone_deep)
            .border_all(1.0, v2.border_hairline)
            .shrink(0.0)
            .child(text("ESC", FontRole::Mono, 9.5, v2.text_secondary).shrink(0.0));

        let search_row = row()
            .full_w()
            .h(60.0)
            .px(24.0)
            .align_center()
            .gap(14.0)
            .children([
                pfx_box,
                text_line,
                row().align_center().gap(8.0).shrink(0.0).children([
                    text(hit_label, FontRole::Mono, 10.0, v2.text_muted).shrink(0.0),
                    esc_cap,
                ]),
            ]);

        let header = col()
            .full_w()
            .h(98.0)
            .shrink(0.0)
            .bg(v2.zone_hi)
            .border_bottom(1.0, v2.hair_soft)
            .children([piv_bar, search_row]);

        // 2. Body Area (`298px` exact fit across all 4 modes; zero half-row clipping)
        let body = if active_mode == LauncherMode::Calculator {
            self.build_calculator_body(query, config, &v2)
        } else {
            self.build_list_body(active_mode, query, entries, &v2)
        };

        // 3. Architectural Footer Bar (`34px`)
        let foot_right = if active_mode == LauncherMode::Calculator {
            if let Some(copied) = &self.last_copied {
                format!("COPIED · {copied}")
            } else {
                "CALC".to_string()
            }
        } else if active_mode == LauncherMode::Files && self.files_effective_hidden(query) {
            "FILES · HIDDEN".to_string()
        } else {
            active_mode.label().to_string()
        };

        let footer_hint = match active_mode {
            LauncherMode::Apps => "↑↓ SELECT · ↵ OPEN · CTRL+↵ JUMP · ALT+P PIN · TAB MODE · ESC",
            LauncherMode::Commands => "↑↓ SELECT · ↵ RUN · TAB MODE · ESC",
            LauncherMode::Calculator => "↵ COPY RESULT · TAB MODE · ESC",
            LauncherMode::Files => "↑↓ SELECT · ↵ OPEN · → COMPLETE · CTRL+H HIDDEN · TAB · ESC",
        };
        let footer = row()
            .full_w()
            .h(34.0)
            .px(24.0)
            .shrink(0.0)
            .align_center()
            .gap(8.0)
            .bg(v2.zone_deep)
            .border_top(1.0, v2.hair_soft)
            .children([
                square(4.0, v2.sig_vivid),
                text(footer_hint, FontRole::Mono, 9.5, v2.text_muted).shrink(0.0),
                spacer(),
                text(
                    foot_right,
                    FontRole::Mono,
                    9.5,
                    if self.last_copied.is_some() {
                        v2.sig_vivid
                    } else {
                        v2.text_secondary
                    },
                )
                .shrink(0.0),
            ]);

        // Deck container (`660x430`): surface chrome + 5x5px diagonal corner brackets + mineral grain
        let deck = apply_surface_chrome(
            col()
                .w(deck_w)
                .h(deck_h)
                .shrink(0.0)
                .surface_region()
                .children([header, body, footer]),
            &v2,
            V2Metrics::LAUNCHER_TICK_PX,
            config.theme.outline_1px,
        );

        // Outer `666x436` transparent wrapper paints the passive `+5px, +5px` `1px --v-48` wireframe echo.
        let wire_col = v2.v_48;
        let wire_off = V2Metrics::WIRE_OFFSET_LAUNCHER_PX;
        let dw = deck_w;
        let dh = deck_h;
        col()
            .w(logical_w)
            .h(logical_h)
            .align_start()
            .bg_canvas(Arc::new(move |rect, scale, cmds| {
                let deck_phys = sigv_render::LogicalRect::new(rect.x, rect.y, dw, dh)
                    .snap_physical(scale);
                push_offset_wireframe(cmds, deck_phys, scale, wire_off, wire_off, wire_col);
            }))
            .child(deck)
    }

    fn build_calculator_body(&self, query: &str, config: &SigvConfig, v2: &V2Tokens) -> Element {
        let is_demo = query.is_empty();
        let expr = if is_demo {
            CALC_DEMO_EXPR
        } else {
            query
        };
        let eval_res = eval_math(expr);
        let (result_text, hex_str, bin_str, is_err) = match eval_res {
            Ok(val) => {
                let formatted = format_number(val);
                let int_ok = val.is_finite() && val.abs() <= (u64::MAX as f64);
                let int_val = val.trunc() as i64;
                let hex = if int_ok {
                    format!("0x{:X}", int_val as u64)
                } else {
                    "—".into()
                };
                let bin = if int_ok && (0..65_536).contains(&int_val) {
                    format!("0b{:b}", int_val as u32)
                } else {
                    "—".into()
                };
                (formatted, hex, bin, false)
            }
            Err(msg) => (msg, "—".into(), "—".into(), true),
        };

        let display_role = DisplayFontPreset::parse_id(&config.theme.display_font).font_role();
        let dot_col = v2.dot_grid;
        let result_col = if is_demo {
            v2.text_muted
        } else {
            v2.sig_vivid
        };
        let base_val_col = if is_demo {
            v2.text_muted
        } else {
            v2.text_primary
        };

        let copy_btn = row()
            .px(10.0)
            .py(6.0)
            .bg(if self.last_copied.is_some() {
                v2.sig_vivid
            } else if is_demo {
                v2.zone_hi
            } else {
                v2.tint
            })
            .hover_bg(v2.sig_vivid)
            .border_all(
                1.0,
                if is_demo && self.last_copied.is_none() {
                    v2.border_hairline
                } else {
                    v2.v_48
                },
            )
            .align_center()
            .justify_center()
            .shrink(0.0)
            .id(WidgetId::LauncherCalcCopy)
            .child(
                text(
                    if self.last_copied.is_some() {
                        "COPIED TO CLIPBOARD"
                    } else {
                        "↵ COPY TO CLIPBOARD"
                    },
                    FontRole::Mono,
                    10.0,
                    if self.last_copied.is_some() {
                        v2.on_vivid
                    } else if is_demo {
                        v2.text_muted
                    } else {
                        v2.text_primary
                    },
                )
                .shrink(0.0),
            );

        let meta_row = row()
            .full_w()
            .pt(14.0)
            .border_top(1.0, v2.hair_soft)
            .align_center()
            .gap(16.0)
            .children([
                col().grow(1.0).gap(3.0).children([
                    text("HEXADECIMAL", FontRole::Mono, 9.0, v2.text_muted),
                    text(hex_str, FontRole::Mono, 11.5, base_val_col),
                ]),
                col().grow(1.0).gap(3.0).children([
                    text("BINARY", FontRole::Mono, 9.0, v2.text_muted),
                    text(bin_str, FontRole::Mono, 11.5, base_val_col),
                ]),
                copy_btn,
            ]);

        let calc_panel = col()
            .full_w()
            .grow(1.0)
            .px(24.0)
            .py(22.0)
            .justify_between()
            .bg(v2.zone_deep)
            .border_all(1.0, v2.border_hairline)
            .bg_canvas(Arc::new(move |rect, scale, cmds| {
                push_dot_grid_16(cmds, rect, scale, dot_col);
            }))
            .children([
                col().gap(8.0).children([
                    text(format!("{expr} ="), FontRole::Mono, 11.0, v2.text_muted),
                    if is_err {
                        text(result_text, FontRole::Mono, 18.0, v2.sig_tertiary)
                    } else {
                        text_lh(result_text, display_role, 56.0, 56.0, result_col)
                    },
                ]),
                meta_row,
            ]);

        col()
            .full_w()
            .h(298.0)
            .shrink(0.0)
            .px(24.0)
            .py(14.0)
            .child(calc_panel)
    }

    fn build_list_body(
        &self,
        active_mode: LauncherMode,
        query: &str,
        entries: &[LauncherEntry],
        v2: &V2Tokens,
    ) -> Element {
        let mut body = col().full_w().h(298.0).shrink(0.0).clip();
        let show_pins = active_mode == LauncherMode::Apps && query.is_empty();

        let max_rows = if show_pins { 3 } else { 5 };
        let total = entries.len();
        let max_scroll = total.saturating_sub(max_rows);
        let scroll_off = self.scroll_offset.min(max_scroll);
        let end_idx = (scroll_off + max_rows).min(total);
        let sel_clamped = self.selected.min(total.saturating_sub(1));
        let scroll_counter = (total > max_rows).then(|| format!("{:02} / {:02}", sel_clamped + 1, total));

        if show_pins {
            // Section 1: 4-Col Hairline Pinned Quick Launch (editable in-place)
            let pin_count = self.cached_pins.len().min(4);
            let pin_hdr_sub = if let Some(msg) = &self.pin_notice {
                Some((msg.as_str(), v2.sig_vivid))
            } else if self.pin_edit_mode {
                Some(("CLICK × TO REMOVE · ‹ › REORDER · PIN BELOW", v2.text_secondary))
            } else {
                None
            };
            let edit_btn = row()
                .h(20.0)
                .px(8.0)
                .align_center()
                .justify_center()
                .bg(if self.pin_edit_mode {
                    v2.sig_vivid
                } else {
                    v2.zone_deep
                })
                .hover_bg(if self.pin_edit_mode {
                    v2.sig_vivid
                } else {
                    v2.tint
                })
                .border_all(
                    1.0,
                    if self.pin_edit_mode {
                        v2.sig_vivid
                    } else {
                        v2.border_hairline
                    },
                )
                .shrink(0.0)
                .id(WidgetId::LauncherPinEditToggle)
                .child(
                    text(
                        if self.pin_edit_mode { "DONE" } else { "EDIT" },
                        FontRole::Mono,
                        9.0,
                        if self.pin_edit_mode {
                            v2.on_vivid
                        } else {
                            v2.text_secondary
                        },
                    )
                    .shrink(0.0),
                );

            let mut pin_hdr = row()
                .full_w()
                .h(30.0)
                .px(24.0)
                .pt(4.0)
                .align_center()
                .gap(10.0)
                .shrink(0.0)
                .child(
                    text(
                        format!("PINNED · {pin_count}/4"),
                        FontRole::Mono,
                        9.5,
                        v2.text_muted,
                    )
                    .shrink(0.0),
                );
            if let Some((msg, col)) = pin_hdr_sub {
                pin_hdr = pin_hdr.child(text(msg, FontRole::Mono, 9.0, col).shrink(0.0));
            }
            pin_hdr = pin_hdr.child(spacer()).child(edit_btn);
            body = body.child(pin_hdr);

            let mut pin_row = row().full_w().h(76.0).px(24.0).pb(10.0).gap(8.0).shrink(0.0);
            if pin_count == 0 {
                pin_row = pin_row.child(
                    row()
                        .grow(1.0)
                        .h(66.0)
                        .px(16.0)
                        .align_center()
                        .justify_center()
                        .bg(v2.zone_deep)
                        .border_all(1.0, v2.border_hairline)
                        .child(
                            text(
                                "NO PINNED APPS · CLICK PIN ON ANY APP OR PRESS ALT+P",
                                FontRole::Mono,
                                9.5,
                                v2.text_muted,
                            )
                            .shrink(0.0),
                        ),
                );
            } else {
                for (idx, pin) in self.cached_pins.iter().take(4).enumerate() {
                    let is_first = idx == 0;
                    let pin_mark = if let Some(ic) = &pin.icon {
                        rgba_image(ic.key.clone(), ic.size, ic.size, Arc::clone(&ic.rgba))
                            .w(22.0)
                            .h(22.0)
                            .shrink(0.0)
                    } else {
                        text(
                            &pin.glyph,
                            FontRole::Mono,
                            11.0,
                            if is_first {
                                v2.sig_vivid
                            } else {
                                v2.text_secondary
                            },
                        )
                        .shrink(0.0)
                    };
                    let top_right = if self.pin_edit_mode {
                        let mut ctrls = row().align_center().gap(3.0).shrink(0.0);
                        if idx > 0 {
                            ctrls = ctrls.child(
                                row()
                                    .w(18.0)
                                    .h(18.0)
                                    .align_center()
                                    .justify_center()
                                    .bg(v2.zone_deep)
                                    .hover_bg(v2.tint)
                                    .border_all(1.0, v2.border_hairline)
                                    .id(WidgetId::LauncherPinMove(idx, -1))
                                    .child(text("<", FontRole::Mono, 9.5, v2.text_secondary).shrink(0.0)),
                            );
                        }
                        if idx + 1 < pin_count {
                            ctrls = ctrls.child(
                                row()
                                    .w(18.0)
                                    .h(18.0)
                                    .align_center()
                                    .justify_center()
                                    .bg(v2.zone_deep)
                                    .hover_bg(v2.tint)
                                    .border_all(1.0, v2.border_hairline)
                                    .id(WidgetId::LauncherPinMove(idx, 1))
                                    .child(text(">", FontRole::Mono, 9.5, v2.text_secondary).shrink(0.0)),
                            );
                        }
                        ctrls = ctrls.child(
                            row()
                                .w(18.0)
                                .h(18.0)
                                .align_center()
                                .justify_center()
                                .bg(v2.zone_deep)
                                .hover_bg(v2.sig_vivid)
                                .border_all(1.0, v2.v_48)
                                .id(WidgetId::LauncherUnpin(idx))
                                .child(text("×", FontRole::Mono, 10.5, v2.sig_vivid).shrink(0.0)),
                        );
                        ctrls
                    } else if pin.jump_action.is_some() {
                        let mut jump = row().align_center().gap(4.0).shrink(0.0);
                        if is_first {
                            jump = jump.child(square(4.0, v2.sig_vivid));
                        }
                        jump.child(
                            row()
                                .px(5.0)
                                .py(2.0)
                                .bg(v2.zone_deep)
                                .hover_bg(v2.tint)
                                .border_all(1.0, v2.v_48)
                                .id(WidgetId::LauncherPinJump(idx))
                                .shrink(0.0)
                                .child(
                                    text("JUMP", FontRole::Mono, 8.5, v2.sig_vivid)
                                        .shrink(0.0),
                                ),
                        )
                    } else if is_first {
                        row().align_center().child(square(4.0, v2.sig_vivid))
                    } else if let Some(ws) = &pin.ws_tag {
                        row()
                            .align_center()
                            .child(text(ws, FontRole::Mono, 9.0, v2.text_muted).shrink(0.0))
                    } else {
                        row().w(1.0).h(1.0)
                    };
                    let top = row()
                        .full_w()
                        .align_center()
                        .children([pin_mark, spacer(), top_right]);
                    let tile = col()
                        .grow(1.0)
                        .basis(0.0)
                        .h(66.0)
                        .px(12.0)
                        .py(10.0)
                        .justify_between()
                        .clip()
                        .bg(if is_first && !self.pin_edit_mode {
                            v2.tint
                        } else {
                            v2.zone_hi
                        })
                        .hover_bg(if self.pin_edit_mode { v2.zone_hi } else { v2.tint })
                        .border_all(
                            1.0,
                            if self.pin_edit_mode {
                                v2.v_48
                            } else if is_first {
                                v2.sig_vivid
                            } else {
                                v2.border_hairline
                            },
                        )
                        .id(WidgetId::LauncherPin(idx))
                        .children([
                            top,
                            text(
                                truncate_chars(&pin.name, 14),
                                FontRole::SansMedium,
                                12.5,
                                v2.text_primary,
                            )
                            .shrink(0.0),
                        ]);
                    pin_row = pin_row.child(tile);
                }
                if self.pin_edit_mode && pin_count < 4 {
                    for _ in pin_count..4 {
                        pin_row = pin_row.child(
                            col()
                                .grow(1.0)
                                .basis(0.0)
                                .h(66.0)
                                .px(10.0)
                                .align_center()
                                .justify_center()
                                .bg(v2.zone_deep)
                                .border_all(1.0, v2.hair_soft)
                                .child(
                                    text("+ SLOT", FontRole::Mono, 9.5, v2.text_muted).shrink(0.0),
                                ),
                        );
                    }
                }
            }
            body = body.child(pin_row);

            let visible_slice = &entries[scroll_off..end_idx];
            let running_vis = visible_slice.iter().filter(|e| e.ws_tag.is_some()).count();
            let sec_title = if running_vis > 0 && running_vis == visible_slice.len() {
                "RUNNING WINDOWS"
            } else if running_vis > 0 {
                "RUNNING & APPLICATIONS"
            } else {
                "APPLICATIONS"
            };
            let mut sec_hdr = row()
                .full_w()
                .h(30.0)
                .px(24.0)
                .align_center()
                .shrink(0.0)
                .child(text(sec_title, FontRole::Mono, 9.5, v2.text_muted).shrink(0.0));
            if let Some(cnt) = &scroll_counter {
                sec_hdr = sec_hdr
                    .child(spacer())
                    .child(text(cnt, FontRole::Mono, 9.5, v2.text_muted).shrink(0.0));
            }
            body = body.child(sec_hdr);
        } else {
            let sec_left = match active_mode {
                LauncherMode::Apps => format!("APPLICATIONS · \"{}\"", query.to_uppercase()),
                LauncherMode::Commands => "COMMANDS".to_string(),
                LauncherMode::Files => {
                    if let Some(dir) = &self.files_browse_dir {
                        format!("DIR · {}", truncate_chars(&dir.display().to_string(), 46))
                    } else {
                        "FILES".to_string()
                    }
                }
                LauncherMode::Calculator => String::new(),
            };
            let mut sec_hdr = row()
                .full_w()
                .h(28.0)
                .px(24.0)
                .align_center()
                .shrink(0.0)
                .child(text(sec_left, FontRole::Mono, 9.5, v2.text_muted).shrink(0.0));
            if let Some(cnt) = &scroll_counter {
                sec_hdr = sec_hdr
                    .child(spacer())
                    .child(text(cnt, FontRole::Mono, 9.5, v2.text_muted).shrink(0.0));
            }
            body = body.child(sec_hdr);
        }

        if entries.is_empty() {
            let empty_label = if active_mode == LauncherMode::Files {
                match &self.files_phase {
                    FilesSearchPhase::Pending | FilesSearchPhase::Scanning => {
                        "SCANNING FILES...".to_string()
                    }
                    FilesSearchPhase::MissingRoot(root) => {
                        format!("PATH NOT FOUND · {}", root.display())
                    }
                    FilesSearchPhase::Failed { message, .. } => {
                        format!("SEARCH FAILED · {message}")
                    }
                    FilesSearchPhase::Idle => {
                        if let Some(dir) = &self.files_browse_dir {
                            if query.ends_with('/') {
                                format!("EMPTY DIRECTORY · {}", dir.display())
                            } else {
                                format!("NO MATCHES IN {}", dir.display())
                            }
                        } else {
                            format!("NO MATCHES FOR \"{}\"", query.to_uppercase())
                        }
                    }
                }
            } else {
                format!("NO MATCHES FOR \"{}\"", query.to_uppercase())
            };
            return body.child(
                row()
                    .full_w()
                    .grow(1.0)
                    .align_center()
                    .justify_center()
                    .child(text(
                        truncate_chars(&empty_label, 84),
                        FontRole::Mono,
                        11.0,
                        v2.text_muted,
                    )),
            );
        }

        let mut list_box = col().full_w().h(max_rows as f32 * 54.0).shrink(0.0);
        if total > max_rows {
            let track_col = v2.hair_soft;
            let thumb_col = v2.v_48;
            list_box = list_box.bg_canvas(Arc::new(move |rect, scale, cmds| {
                let phys = rect.snap_physical(scale);
                let track_w = snap_hairline_px(2.0, scale).max(1);
                let pad_r = snap_hairline_px(4.0, scale);
                let pad_v = snap_hairline_px(4.0, scale);
                let track_h = (phys.h - pad_v * 2).max(1);
                let tx = phys.x + phys.w - track_w - pad_r;
                let ty = phys.y + pad_v;
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: tx,
                        y: ty,
                        w: track_w,
                        h: track_h,
                    },
                    color: track_col,
                });
                let min_thumb = snap_hairline_px(18.0, scale).min(track_h);
                let thumb_h = ((track_h as f32 * (max_rows as f32 / total as f32)).round() as i32)
                    .clamp(min_thumb, track_h);
                let travel = (track_h - thumb_h).max(0);
                let frac = if max_scroll > 0 {
                    scroll_off as f32 / max_scroll as f32
                } else {
                    0.0
                };
                let thumb_y = ty + ((travel as f32) * frac).round() as i32;
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: tx,
                        y: thumb_y,
                        w: track_w,
                        h: thumb_h,
                    },
                    color: thumb_col,
                });
            }));
        }

        for (vis_idx, item) in entries[scroll_off..end_idx].iter().enumerate() {
            let abs_idx = scroll_off + vis_idx;
            let is_sel = abs_idx == sel_clamped;
            let mut item_row = row()
                .full_w()
                .h(54.0)
                .px(24.0)
                .shrink(0.0)
                .align_center()
                .gap(13.0)
                .border_top(1.0, v2.hair_soft)
                .hover_bg(if is_sel { v2.tint } else { v2.elev_sub })
                .id(WidgetId::LauncherItem(abs_idx));
            if is_sel {
                let blade_col = v2.sig_vivid;
                item_row = item_row.bg(v2.tint).bg_canvas(Arc::new(move |rect, scale, cmds| {
                    let phys = rect.snap_physical(scale);
                    let bw = snap_hairline_px(2.0, scale).min(phys.w);
                    if bw > 0 && phys.h > 0 {
                        cmds.push(PaintCmd::SolidQuad {
                            rect: PhysicalRect {
                                x: phys.x,
                                y: phys.y,
                                w: bw,
                                h: phys.h,
                            },
                            color: blade_col,
                        });
                    }
                }));
            }

            let glyph_content = if let Some(ic) = &item.icon {
                rgba_image(ic.key.clone(), ic.size, ic.size, Arc::clone(&ic.rgba))
                    .w(22.0)
                    .h(22.0)
                    .shrink(0.0)
            } else {
                text(
                    &item.badge,
                    FontRole::Mono,
                    11.0,
                    if is_sel {
                        v2.sig_vivid
                    } else {
                        v2.text_secondary
                    },
                )
                .shrink(0.0)
            };
            let glyph_box = row()
                .w(30.0)
                .h(30.0)
                .align_center()
                .justify_center()
                .bg(v2.zone_deep)
                .border_all(1.0, if is_sel { v2.sig_vivid } else { v2.border_hairline })
                .shrink(0.0)
                .child(glyph_content);

            let meta_col = col().grow(1.0).gap(2.0).clip().children([
                text(
                    truncate_chars(&item.title, 44),
                    FontRole::SansMedium,
                    13.5,
                    v2.text_primary,
                )
                .shrink(0.0),
                text(
                    truncate_chars(&item.subtitle, 56),
                    FontRole::Mono,
                    10.0,
                    v2.text_muted,
                )
                .shrink(0.0),
            ]);

            let mut right_badges = row().align_center().gap(6.0).shrink(0.0);
            if active_mode == LauncherMode::Apps
                && let Some(pid) = &item.pin_id
            {
                let pinned = self.is_pin_id_pinned(pid);
                if pinned || is_sel || self.pin_edit_mode {
                    right_badges = right_badges.child(
                        row()
                            .px(6.0)
                            .py(2.0)
                            .bg(if pinned { v2.tint } else { v2.zone_deep })
                            .hover_bg(v2.tint)
                            .border_all(
                                1.0,
                                if pinned {
                                    v2.sig_vivid
                                } else {
                                    v2.border_hairline
                                },
                            )
                            .shrink(0.0)
                            .id(WidgetId::LauncherTogglePin(abs_idx))
                            .child(
                                text(
                                    if pinned { "PINNED" } else { "PIN" },
                                    FontRole::Mono,
                                    9.0,
                                    if pinned {
                                        v2.sig_vivid
                                    } else {
                                        v2.text_secondary
                                    },
                                )
                                .shrink(0.0),
                            ),
                    );
                }
            }
            if matches!(&item.ctrl_action, Some(LauncherAction::FocusWindow(_))) {
                right_badges = right_badges.child(
                    row()
                        .px(6.0)
                        .py(2.0)
                        .bg(v2.zone_deep)
                        .hover_bg(v2.tint)
                        .border_all(1.0, v2.v_48)
                        .shrink(0.0)
                        .id(WidgetId::LauncherItemJump(abs_idx))
                        .child(text("JUMP", FontRole::Mono, 9.0, v2.sig_vivid).shrink(0.0)),
                );
            }
            if let Some(ws) = &item.ws_tag {
                right_badges = right_badges.child(
                    row()
                        .px(6.0)
                        .py(2.0)
                        .border_all(1.0, v2.v_48)
                        .shrink(0.0)
                        .child(text(ws, FontRole::Mono, 9.5, v2.sig_vivid).shrink(0.0)),
                );
            }
            if let Some(kc) = &item.keycap {
                right_badges = right_badges.child(
                    row()
                        .px(6.0)
                        .py(2.0)
                        .bg(v2.zone_deep)
                        .border_all(1.0, v2.border_hairline)
                        .shrink(0.0)
                        .child(text(kc, FontRole::Mono, 9.5, v2.text_secondary).shrink(0.0)),
                );
            }
            if is_sel {
                let action_cap = match &item.action {
                    LauncherAction::FocusWindow(_) => "↵ Focus",
                    LauncherAction::SpawnDesktop(_) | LauncherAction::OpenPath(_) => "↵ Open",
                    _ => "↵ Run",
                };
                right_badges = right_badges.child(
                    row()
                        .px(6.0)
                        .py(2.0)
                        .bg(v2.zone_deep)
                        .border_all(1.0, v2.border_hairline)
                        .shrink(0.0)
                        .child(text(action_cap, FontRole::Mono, 9.5, v2.text_primary).shrink(0.0)),
                );
            }

            item_row = item_row.children([glyph_box, meta_col, right_badges]);
            list_box = list_box.child(item_row);
        }

        body.child(list_box)
    }
}

/// Tokenize a Freedesktop Desktop Entry `Exec=` string safely without invoking a shell.
///
/// Honors double quotes (with `\"`, `` \` ``, `\$`, `\\` unescaping), single quotes,
/// backslash escapes outside quotes, and strips Freedesktop field codes (`%u`, `%U`, `%f`,
/// `%F`, `%i`, `%c`, `%k`, `%d`, `%D`, `%n`, `%N`, `%v`, `%m`, unescaping `%%` -> `%`).
pub fn parse_desktop_exec(raw_exec: &str) -> Vec<String> {
    let mut raw_tokens: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut in_double = false;
    let mut in_single = false;
    let mut chars = raw_exec.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_double {
            match ch {
                '"' => in_double = false,
                '\\' => {
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                }
                _ => cur.push(ch),
            }
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                cur.push(ch);
            }
        } else {
            match ch {
                '"' => {
                    in_double = true;
                    in_token = true;
                }
                '\'' => {
                    in_single = true;
                    in_token = true;
                }
                '\\' => {
                    in_token = true;
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                }
                c if c.is_whitespace() => {
                    if in_token {
                        raw_tokens.push(std::mem::take(&mut cur));
                        in_token = false;
                    }
                }
                _ => {
                    in_token = true;
                    cur.push(ch);
                }
            }
        }
    }
    if in_token {
        raw_tokens.push(cur);
    }

    let mut out = Vec::with_capacity(raw_tokens.len());
    for tok in raw_tokens {
        if matches!(
            tok.as_str(),
            "%u" | "%U" | "%f" | "%F" | "%i" | "%c" | "%k" | "%d" | "%D" | "%n" | "%N" | "%v"
                | "%m"
        ) {
            continue;
        }
        // Strip embedded field codes inside compound args (e.g. `--url=%u`) and unescape `%%`.
        let mut cleaned = String::with_capacity(tok.len());
        let mut it = tok.chars().peekable();
        while let Some(ch) = it.next() {
            if ch == '%'
                && let Some(&next) = it.peek()
            {
                if next == '%' {
                    cleaned.push('%');
                    it.next();
                    continue;
                }
                if matches!(
                    next,
                    'u' | 'U' | 'f' | 'F' | 'i' | 'c' | 'k' | 'd' | 'D' | 'n' | 'N' | 'v' | 'm'
                ) {
                    it.next();
                    continue;
                }
            }
            cleaned.push(ch);
        }
        if !cleaned.is_empty() {
            out.push(cleaned);
        }
    }
    out
}

/// Spawn a desktop application command directly (no `sh -c` shell injection, reaped off-thread).
pub fn spawn_detached_exec(raw_exec: &str) {
    let tokens = parse_desktop_exec(raw_exec);
    if tokens.is_empty() {
        return;
    }

    // Handle standard desktop entries prefixed with `env KEY=VAL ... <bin> <args>`.
    let mut env_pairs: Vec<(String, String)> = Vec::new();
    let mut idx = 0_usize;
    if tokens[0] == "env" {
        idx = 1;
        while idx < tokens.len() {
            if let Some((k, v)) = tokens[idx].split_once('=')
                && !k.is_empty()
                && !k.starts_with('-')
            {
                env_pairs.push((k.to_string(), v.to_string()));
                idx += 1;
            } else {
                break;
            }
        }
    }
    if idx >= tokens.len() {
        return;
    }

    // Resolve sibling `sigv-settings` binary (or `$SIGV_SETTINGS_BIN`) so both dev builds
    // under `target/` and installed `/usr/bin/sigv-settings` launch identically.
    let bin = if tokens[idx] == "sigv-settings" {
        std::env::var_os("SIGV_SETTINGS_BIN")
            .map(PathBuf::from)
            .filter(|p| p.exists())
            .or_else(|| {
                std::env::current_exe()
                    .ok()
                    .and_then(|exe| exe.parent().map(|d| d.join("sigv-settings")))
                    .filter(|p| p.exists())
            })
            .unwrap_or_else(|| PathBuf::from("sigv-settings"))
    } else {
        PathBuf::from(&tokens[idx])
    };

    let mut cmd = Command::new(bin);
    cmd.args(&tokens[idx + 1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for (k, v) in env_pairs {
        cmd.env(k, v);
    }
    if let Ok(mut child) = cmd.spawn() {
        let _ = std::thread::Builder::new()
            .name("sigv-app-reaper".into())
            .spawn(move || {
                let _ = child.wait();
            });
    }
}

fn spawn_and_reap(mut cmd: Command) -> Result<(), String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|err| err.to_string())?;
    let _ = std::thread::Builder::new()
        .name("sigv-exec-reaper".into())
        .spawn(move || {
            let _ = child.wait();
        });
    Ok(())
}

pub fn spawn_open_path(path: &Path) -> Result<(), String> {
    let mut cmd = Command::new("xdg-open");
    cmd.arg(path);
    spawn_and_reap(cmd)
}

fn resolve_sigv_binary() -> PathBuf {
    if let Some(path) = std::env::var_os("SIGV_BIN")
        .map(PathBuf::from)
        .filter(|path| path.is_file())
    {
        return path;
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("sigv");
        if sibling.is_file() {
            return sibling;
        }
    }
    PathBuf::from("sigv")
}

fn build_sigv_argv(args: &[String], runtime_dir: &Path, config_dir: &Path) -> Vec<OsString> {
    let mut argv = Vec::with_capacity(args.len() + 4);
    argv.push(OsString::from("--runtime-dir"));
    argv.push(runtime_dir.as_os_str().to_os_string());
    for arg in args {
        argv.push(OsString::from(arg));
    }
    if args.first().map(String::as_str) == Some("doctor")
        && !args
            .iter()
            .any(|arg| arg == "--config-dir" || arg.starts_with("--config-dir="))
    {
        argv.push(OsString::from("--config-dir"));
        argv.push(config_dir.as_os_str().to_os_string());
    }
    argv
}

pub fn spawn_sigv_command(
    args: &[String],
    runtime_dir: &Path,
    config_dir: &Path,
) -> Result<(), String> {
    let mut cmd = Command::new(resolve_sigv_binary());
    cmd.args(build_sigv_argv(args, runtime_dir, config_dir))
        .env("SIGV_RUNTIME_DIR", runtime_dir);
    spawn_and_reap(cmd)
}

fn known_terminal_hold_args(program: &str) -> &'static [&'static str] {
    let base = Path::new(program)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(program);
    match base {
        "kitty" | "foot" => &["--hold"],
        "alacritty" | "konsole" => &["--hold", "-e"],
        "xterm" => &["-hold", "-e"],
        _ => &["-e"],
    }
}

fn terminal_candidates(env_terminal: Option<&str>) -> Vec<(String, &'static [&'static str])> {
    let mut out: Vec<(String, &'static [&'static str])> = Vec::new();
    if let Some(term) = env_terminal.map(str::trim).filter(|t| !t.is_empty()) {
        out.push((term.to_string(), known_terminal_hold_args(term)));
    }
    const DEFAULTS: &[(&str, &[&str])] = &[
        ("kitty", &["--hold"]),
        ("foot", &["--hold"]),
        ("alacritty", &["--hold", "-e"]),
        ("konsole", &["--hold", "-e"]),
        ("xterm", &["-hold", "-e"]),
    ];
    for (program, flags) in DEFAULTS {
        let already = out.iter().any(|(existing, _)| {
            Path::new(existing)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(existing)
                == *program
        });
        if !already {
            out.push(((*program).to_string(), flags));
        }
    }
    out
}

fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|meta| meta.is_file() && (meta.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

fn find_executable_in_path(program: &str) -> Option<PathBuf> {
    let path = Path::new(program);
    if path.components().count() > 1 {
        return is_executable_file(path).then(|| path.to_path_buf());
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(program);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Open a terminal that holds the window after `sigv <args>` exits, so update and
/// doctor output is readable after failures as well as successes. When `sigv-daemon`
/// runs under a systemd user unit (`INVOCATION_ID` set), launch the terminal inside
/// a separate transient user scope so `sigv update` restarting `sigv-daemon.service`
/// cannot terminate the updater terminal mid-flight.
pub fn spawn_sigv_in_terminal(
    args: &[String],
    runtime_dir: &Path,
    config_dir: &Path,
) -> Result<(), String> {
    let sigv = resolve_sigv_binary();
    let full_args = build_sigv_argv(args, runtime_dir, config_dir);
    let env_terminal = std::env::var("TERMINAL").ok();
    let candidates = terminal_candidates(env_terminal.as_deref());
    let detach_via_systemd = std::env::var_os("INVOCATION_ID").is_some()
        && find_executable_in_path("systemd-run").is_some();

    let mut last_error = None;
    for (program, args_prefix) in candidates {
        let Some(resolved_term) = find_executable_in_path(&program) else {
            continue;
        };
        if detach_via_systemd {
            let mut scoped = Command::new("systemd-run");
            scoped
                .args(["--user", "--scope", "--quiet", "--"])
                .arg(&resolved_term)
                .args(args_prefix)
                .arg(&sigv)
                .args(&full_args)
                .env("SIGV_RUNTIME_DIR", runtime_dir);
            if spawn_and_reap(scoped).is_ok() {
                return Ok(());
            }
        }
        let mut cmd = Command::new(&resolved_term);
        cmd.args(args_prefix)
            .arg(&sigv)
            .args(&full_args)
            .env("SIGV_RUNTIME_DIR", runtime_dir);
        match spawn_and_reap(cmd) {
            Ok(()) => return Ok(()),
            Err(err) => last_error = Some(format!("{program}: {err}")),
        }
    }
    Err(format!(
        "no supported terminal found ($TERMINAL, kitty, foot, alacritty, konsole, xterm){}",
        last_error.map(|err| format!("; {err}")).unwrap_or_default()
    ))
}

/// Copy a text result to the Wayland clipboard using `wl-copy` without blocking.
pub fn copy_to_wayland_clipboard(value: &str) {
    if let Ok(mut child) = Command::new("wl-copy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(value.as_bytes());
        }
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

/* ---------------------------------------------------------------- Desktop Scanner & Curated Lists */

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Default launcher activation for a running window.
///
/// Clicking/Enter on a running app must launch a new instance, not steal focus from the
/// existing window. The focus/jump action stays available as the secondary action (the
/// row's `JUMP` chip or `Ctrl+Enter`). A window with no matching `.desktop` entry cannot
/// be re-launched, so it falls back to focusing itself.
fn window_launch_actions(
    matched: Option<&DesktopApp>,
    window_id: u64,
) -> (LauncherAction, Option<LauncherAction>) {
    match matched {
        Some(app) => (
            LauncherAction::SpawnDesktop(app.exec.clone()),
            Some(LauncherAction::FocusWindow(window_id)),
        ),
        None => (LauncherAction::FocusWindow(window_id), None),
    }
}

/// Running-window display label; SIGV Settings keeps its canonical lowercase id so the
/// pinned tile, running row, and command palette all read `sigv-settings`.
fn window_app_label(matched: Option<&DesktopApp>, app_id: &str) -> String {
    if app_id.trim().eq_ignore_ascii_case("sigv-settings") {
        return SIGV_SETTINGS_NAME.into();
    }
    matched
        .map(|a| a.name.clone())
        .unwrap_or_else(|| display_app_id(app_id))
}

fn display_app_id(raw: &str) -> String {
    if raw.trim().eq_ignore_ascii_case("sigv-settings") {
        return SIGV_SETTINGS_NAME.into();
    }
    let base = raw.rsplit('.').next().unwrap_or(raw).trim();
    if base.is_empty() {
        return "Window".into();
    }
    let mut chars = base.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => "Window".into(),
    }
}

fn find_app_for_window<'a>(apps: &'a [DesktopApp], app_id: &str) -> Option<&'a DesktopApp> {
    let low = app_id.trim().to_ascii_lowercase();
    if low.is_empty() {
        return None;
    }
    let tail = low.rsplit('.').next().unwrap_or(&low);
    apps.iter()
        .find(|a| {
            a.desktop_id.eq_ignore_ascii_case(&low)
                || a.desktop_id.eq_ignore_ascii_case(tail)
                || a.wm_class
                    .as_deref()
                    .is_some_and(|w| w.eq_ignore_ascii_case(&low) || w.eq_ignore_ascii_case(tail))
        })
        .or_else(|| {
            apps.iter().find(|a| {
                a.name.to_ascii_lowercase().contains(tail)
                    || exec_binary_stem(&a.exec)
                        .is_some_and(|bin| bin.eq_ignore_ascii_case(tail))
            })
        })
}

fn exec_binary_stem(raw_exec: &str) -> Option<&str> {
    let first = raw_exec.split_whitespace().next()?;
    let trimmed = first.trim_matches('"');
    Path::new(trimmed).file_name().and_then(|s| s.to_str())
}

fn app_icon_candidates(app: &DesktopApp) -> Vec<String> {
    let mut cands = Vec::with_capacity(4);
    if let Some(ic) = app.icon.as_deref() {
        cands.push(ic.to_string());
    }
    if !app.desktop_id.is_empty() {
        cands.push(app.desktop_id.clone());
    }
    if let Some(bin) = exec_binary_stem(&app.exec) {
        cands.push(bin.to_string());
    }
    cands
}

fn window_icon_candidates(matched: Option<&DesktopApp>, app_id: &str) -> Vec<String> {
    let mut cands = matched.map(app_icon_candidates).unwrap_or_default();
    if !app_id.is_empty() {
        cands.push(app_id.to_string());
        let tail = app_id.rsplit('.').next().unwrap_or(app_id);
        if tail != app_id {
            cands.push(tail.to_string());
        }
    }
    cands
}

fn resolve_app_icon(
    cache: &mut DesktopIconCache,
    app: &DesktopApp,
    size_px: u32,
) -> Option<RasterIcon> {
    let cands = app_icon_candidates(app);
    let refs: Vec<&str> = cands.iter().map(String::as_str).collect();
    cache.resolve_any(&refs, size_px)
}

fn resolve_window_icon(
    cache: &mut DesktopIconCache,
    matched: Option<&DesktopApp>,
    app_id: &str,
    size_px: u32,
) -> Option<RasterIcon> {
    let cands = window_icon_candidates(matched, app_id);
    let refs: Vec<&str> = cands.iter().map(String::as_str).collect();
    cache.resolve_any(&refs, size_px)
}

fn window_pin_id(matched: Option<&DesktopApp>, app_id: &str) -> Option<String> {
    if let Some(app) = matched
        && !app.desktop_id.is_empty()
    {
        return Some(app.desktop_id.clone());
    }
    let trimmed = app_id.trim();
    if !trimmed.is_empty() {
        return Some(trimmed.to_string());
    }
    None
}

fn desktop_app_to_entry(app: &DesktopApp, ws_tag: Option<String>) -> LauncherEntry {
    let title = match &app.localized_name {
        Some(loc) if !loc.is_empty() && loc != &app.name => loc.clone(),
        _ => app.name.clone(),
    };
    let pin_id = if app.desktop_id.is_empty() {
        None
    } else {
        Some(app.desktop_id.clone())
    };
    LauncherEntry {
        badge: app_monogram(&title),
        icon: None,
        icon_candidates: app_icon_candidates(app),
        icon_resolved: false,
        pin_id,
        title,
        subtitle: if app.comment.is_empty() {
            app.exec.clone()
        } else {
            app.comment.clone()
        },
        ws_tag,
        keycap: None,
        action: LauncherAction::SpawnDesktop(app.exec.clone()),
        ctrl_action: Some(LauncherAction::SpawnDesktop(app.exec.clone())),
    }
}

/// Resolve active Freedesktop locale tags (most specific first) from `LC_ALL` -> `LC_MESSAGES`
/// -> `LANG`. Returns empty for `C`, `POSIX`, `en*`, or unset locales so canonical `Name` is used.
fn parse_desktop_locales(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    // Strip `.UTF-8` encoding and `@modifier` (keeping e.g. `zh_CN` or `de_DE`).
    let no_mod = raw.split('@').next().unwrap_or(raw);
    let base = no_mod.split('.').next().unwrap_or(no_mod);
    let lang = base.split('_').next().unwrap_or(base);
    if base.is_empty()
        || base.eq_ignore_ascii_case("C")
        || base.eq_ignore_ascii_case("POSIX")
        || lang.eq_ignore_ascii_case("en")
    {
        return Vec::new();
    }
    let mut tags = Vec::new();
    if base != lang {
        tags.push(base.to_string());
    }
    tags.push(lang.to_string());
    tags
}

fn active_desktop_locales() -> Vec<String> {
    let raw = std::env::var("LC_ALL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            std::env::var("LC_MESSAGES")
                .ok()
                .filter(|s| !s.trim().is_empty())
        })
        .or_else(|| std::env::var("LANG").ok().filter(|s| !s.trim().is_empty()));
    parse_desktop_locales(raw.as_deref())
}

fn scan_desktop_entries() -> Vec<DesktopApp> {
    let locales = active_desktop_locales();
    let mut dirs = vec![
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
    ];
    if let Ok(home) = std::env::var("HOME") {
        let h = PathBuf::from(home);
        dirs.push(h.join(".local/share/applications"));
        dirs.push(h.join(".local/share/flatpak/exports/share/applications"));
    }

    let mut out = Vec::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            if let Some(app) = parse_desktop_file(&path, &locales) {
                out.push(app);
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out.dedup_by(|a, b| a.name == b.name);
    out
}

fn locale_key_rank(key: &str, prefix: &str, locales: &[String]) -> Option<usize> {
    let rest = key.strip_prefix(prefix)?;
    let tag = rest.strip_prefix('[')?.strip_suffix(']')?;
    locales.iter().position(|loc| loc == tag)
}

fn parse_desktop_file(path: &Path, locales: &[String]) -> Option<DesktopApp> {
    let raw = fs::read_to_string(path).ok()?;
    let desktop_id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();
    let mut in_main = false;
    let mut name = String::new();
    let mut localized_name: Option<(usize, String)> = None;
    let mut comment = String::new();
    let mut localized_comment: Option<(usize, String)> = None;
    let mut exec = String::new();
    let mut icon = None;
    let mut wm_class = None;
    let mut keywords = String::new();
    let mut no_display = false;
    let mut is_app = false;

    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        if !in_main {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k {
            "Type" => is_app = v == "Application",
            "NoDisplay" | "Hidden" => {
                if v.eq_ignore_ascii_case("true") {
                    no_display = true;
                }
            }
            "Name" => name = v.to_string(),
            "Comment" => comment = v.to_string(),
            "Exec" => exec = v.to_string(),
            "Icon" if !v.trim().is_empty() => icon = Some(v.trim().to_string()),
            "StartupWMClass" if !v.trim().is_empty() => wm_class = Some(v.trim().to_string()),
            "Keywords" => {
                keywords.push(' ');
                keywords.push_str(v);
            }
            _ => {
                if let Some(rank) = locale_key_rank(k, "Name", locales)
                    && localized_name.as_ref().is_none_or(|(best, _)| rank < *best)
                {
                    localized_name = Some((rank, v.to_string()));
                } else if let Some(rank) = locale_key_rank(k, "Comment", locales)
                    && localized_comment
                        .as_ref()
                        .is_none_or(|(best, _)| rank < *best)
                {
                    localized_comment = Some((rank, v.to_string()));
                } else if locale_key_rank(k, "Keywords", locales).is_some() {
                    keywords.push(' ');
                    keywords.push_str(v);
                }
            }
        }
    }

    if !is_app || no_display || name.is_empty() || exec.is_empty() {
        return None;
    }
    Some(DesktopApp {
        desktop_id,
        name,
        localized_name: localized_name.map(|(_, val)| val),
        comment: localized_comment.map(|(_, val)| val).unwrap_or(comment),
        exec,
        icon,
        wm_class,
        keywords,
    })
}

fn score_app(app: &DesktopApp, q_low: &str, q_raw: &str) -> i32 {
    let name_low = app.name.to_ascii_lowercase();
    if name_low == q_low {
        return 1000;
    }
    if name_low.starts_with(q_low) {
        return 700;
    }
    if let Some(loc) = &app.localized_name {
        let loc_low = loc.to_lowercase();
        if loc_low == q_low || loc.contains(q_raw) || loc_low.contains(q_low) {
            return 850;
        }
    }
    if name_low.contains(q_low) {
        return 500;
    }
    if app.exec.to_ascii_lowercase().contains(q_low) {
        return 300;
    }
    if app.keywords.to_ascii_lowercase().contains(q_low) || app.keywords.contains(q_raw) {
        return 220;
    }
    if app.comment.to_ascii_lowercase().contains(q_low) {
        return 120;
    }
    0
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/home"))
}

fn strip_prefix_case_insensitive<'a>(target: &'a str, prefix: &str) -> Option<&'a str> {
    if prefix.is_empty() {
        return Some(target);
    }
    let mut t_iter = target.char_indices();
    for p_ch in prefix.chars() {
        let (_, t_ch) = t_iter.next()?;
        if !t_ch.to_lowercase().eq(p_ch.to_lowercase()) {
            return None;
        }
    }
    let rest_start = t_iter.next().map_or(target.len(), |(idx, _)| idx);
    Some(&target[rest_start..])
}

fn files_query_requests_hidden(query: &str) -> bool {
    if let Some(marker) = query.find("/...") {
        term_requests_hidden(&query[marker + 4..])
    } else if is_explicit_path(query) {
        query
            .rsplit_once('/')
            .map(|(_, leaf)| leaf.starts_with('.'))
            .unwrap_or(false)
    } else {
        term_requests_hidden(query)
    }
}

fn file_entry_for_path(path: &Path, subtitle: Option<String>) -> LauncherEntry {
    // Use `symlink_metadata` (`lstat`) so symlinks pointing into stalled FUSE/NFS/SSHFS
    // mounts never block the Wayland UI thread.
    let meta = fs::symlink_metadata(path).ok();
    let is_symlink = meta.as_ref().is_some_and(|m| m.file_type().is_symlink());
    let is_dir = meta.as_ref().is_some_and(|m| m.file_type().is_dir());
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.display().to_string());
    let keycap = if is_dir {
        Some("DIR".to_string())
    } else if is_symlink {
        Some("LINK".to_string())
    } else {
        meta.map(|m| format_file_size(m.len()))
    };
    let icon_candidates = if is_dir {
        vec!["folder".into(), "inode-directory".into()]
    } else {
        vec!["text-x-generic".into(), "application-x-generic".into()]
    };
    LauncherEntry {
        badge: "~".into(),
        icon: None,
        icon_candidates,
        icon_resolved: false,
        pin_id: None,
        title: name,
        subtitle: subtitle.unwrap_or_else(|| path.display().to_string()),
        ws_tag: None,
        keycap,
        action: LauncherAction::OpenPath(path.to_path_buf()),
        ctrl_action: None,
    }
}

fn file_candidate_entry(candidate: &FileCandidate) -> LauncherEntry {
    // Strictly zero-syscall on the Wayland UI thread: rely on file-type flags captured
    // by the background walk instead of calling `stat()` for every ranked hit.
    let name = candidate
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| candidate.path.display().to_string());
    let keycap = if candidate.is_dir {
        Some("DIR".to_string())
    } else if candidate.is_symlink {
        Some("LINK".to_string())
    } else {
        None
    };
    let icon_candidates = if candidate.is_dir {
        vec!["folder".into(), "inode-directory".into()]
    } else {
        vec!["text-x-generic".into(), "application-x-generic".into()]
    };
    LauncherEntry {
        badge: "~".into(),
        icon: None,
        icon_candidates,
        icon_resolved: false,
        pin_id: None,
        title: name,
        subtitle: candidate.path.display().to_string(),
        ws_tag: None,
        keycap,
        action: LauncherAction::OpenPath(candidate.path.clone()),
        ctrl_action: None,
    }
}

fn home_top_level_entries(home: &Path, include_hidden: bool) -> Vec<LauncherEntry> {
    let Ok(read_dir) = fs::read_dir(home) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = read_dir
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            include_hidden
                || !path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with('.'))
        })
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|path| file_entry_for_path(path, None))
        .collect()
}

fn launcher_entry_matches(entry: &LauncherEntry, term: &str) -> bool {
    let q_low = term.to_lowercase();
    let title = entry.title.to_lowercase();
    let subtitle = entry.subtitle.to_lowercase();
    title.contains(&q_low)
        || subtitle.contains(&q_low)
        || fuzzy_text_score(&title, &q_low).is_some()
}

fn score_command(command: &LauncherEntry, q_low: &str) -> Option<i64> {
    let title = command.title.to_lowercase();
    let subtitle = command.subtitle.to_lowercase();
    let keywords = command_keywords(&command.title).to_lowercase();
    [
        command_field_score(&title, q_low, 3000),
        command_field_score(&keywords, q_low, 1900),
        command_field_score(&subtitle, q_low, 600),
    ]
    .into_iter()
    .flatten()
    .max()
}

fn command_keywords(title: &str) -> &'static str {
    if let Some(idx) = title.strip_prefix("Focus Workspace ") {
        return match idx {
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => {
                "workspace desktop switch focus"
            }
            _ => "",
        };
    }
    match title {
        "Open sigv-settings" => "settings preferences configuration control center",
        "Toggle Spatial Dashboard" => "dashboard telemetry panel overview",
        "Switch Bar Form (Rail A <-> Tri-Island B)" => "bar rail island floating layout status",
        "Cycle Desktop Widget Style (Wireframe / Frosted / Matte)" => {
            "widget frosted matte wireframe desktop"
        }
        "Lock Session (Two-Stage sigv-lock)" => "lock screen security session",
        "Toggle Dark / Light Polarity" => "theme dark light polarity",
        "Toggle Frosted Blur / Matte Solid" => "blur matte material surface",
        "Niri Overview Mode" => "overview workspaces zoom out",
        "Consume Window into Column" => "niri column consume window layout",
        "Bar Edge -> Left 48px" => "bar left vertical edge rail",
        "Bar Edge -> Bottom 38px" => "bar bottom horizontal edge",
        "Reload SIGV Configuration" => "reload config toml refresh",
        "Check for SIGV Updates" => "update upgrade release latest version github check",
        "Update SIGV to Latest" => "update upgrade release latest version github install restart",
        "Run SIGV Doctor" => "doctor diagnose diagnostics health session",
        "Clipboard History" => "clipboard cliphist copy paste history",
        "Emoji Picker" => "emoji unicode smiley picker",
        "Pick Screen Color" => "color picker eyedropper hex screenshot",
        "Screenshot Region" => "screenshot capture region grim slurp",
        "Screenshot Screen" => "screenshot capture screen display",
        "Screenshot & Edit" => "screenshot capture edit swappy annotate",
        "Toggle Control Center" => "control center volume brightness wifi bluetooth network power",
        "Toggle Inbox" => "inbox notifications calendar agenda",
        "Toggle Media Panel" => "media music spotify mpris transport",
        "Toggle System Tray" => "system tray status notifier icons",
        "Close Focused Window" => "close window quit",
        "Toggle Window Fullscreen" => "fullscreen window maximize",
        "Toggle Column Maximized" => "maximize column window",
        "Toggle Window Floating" => "floating window tile",
        "Focus Previous Workspace" => "workspace previous up switch",
        "Focus Next Workspace" => "workspace next down switch",
        "Toggle Last Workspace" => "workspace last previous mru back toggle",
        "Power Off Monitors" => "monitor displays dpms power off screen",
        _ => "",
    }
}

fn command_field_score(text: &str, q_low: &str, base: i64) -> Option<i64> {
    if text == q_low {
        Some(base)
    } else if text.starts_with(q_low) {
        Some(base * 4 / 5)
    } else if let Some(position) = text.find(q_low) {
        Some((base * 3 / 5 - position.min(200) as i64).max(1))
    } else {
        fuzzy_text_score(text, q_low).map(|score| base / 4 + score.min(400))
    }
}

fn app_monogram(name: &str) -> String {
    let mut chars = name.chars().filter(|c| c.is_alphanumeric());
    let first = chars.next().unwrap_or('S');
    let second = chars.next().unwrap_or('G');
    format!("{first}{second}").to_uppercase()
}

fn resolve_single_pin(
    raw_id: &str,
    apps: &[DesktopApp],
    comp: &CompositorSnapshot,
    icon_cache: &mut DesktopIconCache,
    icon_px: u32,
) -> Option<LauncherPin> {
    let id = raw_id.trim();
    if id.is_empty() {
        return None;
    }
    if id.eq_ignore_ascii_case("sigv-settings") {
        let running = comp
            .windows
            .iter()
            .find(|w| w.app_id.eq_ignore_ascii_case("sigv-settings"));
        return Some(LauncherPin {
            pin_id: "sigv-settings".into(),
            glyph: "SI".into(),
            icon: None,
            name: SIGV_SETTINGS_NAME.into(),
            ws_tag: running.and_then(|w| w.workspace_idx.map(|i| format!("WS {i:02}"))),
            action: LauncherAction::SpawnDesktop("sigv-settings".into()),
            jump_action: running.map(|w| LauncherAction::FocusWindow(w.id)),
        });
    }

    let low = id.to_ascii_lowercase();
    let app = apps
        .iter()
        .find(|a| a.desktop_id.eq_ignore_ascii_case(id))
        .or_else(|| find_app_for_window(apps, id))
        .or_else(|| {
            apps.iter().find(|a| {
                a.name.to_ascii_lowercase().contains(&low)
                    || a.exec.to_ascii_lowercase().contains(&low)
            })
        });

    if let Some(app) = app {
        let running = comp.windows.iter().find(|w| {
            let win_low = w.app_id.to_ascii_lowercase();
            let tail = win_low.rsplit('.').next().unwrap_or(&win_low);
            let app_id_low = app.desktop_id.to_ascii_lowercase();
            let app_tail = app_id_low.rsplit('.').next().unwrap_or(&app_id_low);
            win_low == app_id_low
                || tail == app_tail
                || app
                    .wm_class
                    .as_deref()
                    .is_some_and(|wm| wm.eq_ignore_ascii_case(&w.app_id) || wm.eq_ignore_ascii_case(tail))
                || exec_binary_stem(&app.exec)
                    .is_some_and(|bin| bin.eq_ignore_ascii_case(tail))
        });
        let icon = if let Some(win) = running {
            resolve_window_icon(icon_cache, Some(app), &win.app_id, icon_px)
        } else {
            resolve_app_icon(icon_cache, app, icon_px)
        };
        let pin_id = if app.desktop_id.is_empty() {
            id.to_string()
        } else {
            app.desktop_id.clone()
        };
        return Some(LauncherPin {
            pin_id,
            glyph: app_monogram(&app.name),
            icon,
            name: app.name.clone(),
            ws_tag: running.and_then(|w| w.workspace_idx.map(|i| format!("WS {i:02}"))),
            action: LauncherAction::SpawnDesktop(app.exec.clone()),
            jump_action: running.map(|w| LauncherAction::FocusWindow(w.id)),
        });
    }

    let running = comp
        .windows
        .iter()
        .find(|w| w.app_id.to_ascii_lowercase().contains(&low));
    let label = display_app_id(id);
    let icon = running
        .and_then(|w| resolve_window_icon(icon_cache, None, &w.app_id, icon_px))
        .or_else(|| icon_cache.resolve(&low, icon_px));
    Some(LauncherPin {
        pin_id: id.to_string(),
        glyph: app_monogram(&label),
        icon,
        name: label,
        ws_tag: running.and_then(|w| w.workspace_idx.map(|i| format!("WS {i:02}"))),
        action: LauncherAction::SpawnDesktop(id.to_string()),
        jump_action: running.map(|w| LauncherAction::FocusWindow(w.id)),
    })
}

fn build_pinned_launch(
    apps: &[DesktopApp],
    comp: &CompositorSnapshot,
    configured_pins: Option<&[String]>,
    icon_cache: &mut DesktopIconCache,
    icon_px: u32,
) -> Vec<LauncherPin> {
    if let Some(custom) = configured_pins {
        let mut pins = Vec::new();
        for raw_id in custom.iter().take(4) {
            if let Some(pin) = resolve_single_pin(raw_id, apps, comp, icon_cache, icon_px)
                && !pins
                    .iter()
                    .any(|p: &LauncherPin| p.pin_id.eq_ignore_ascii_case(&pin.pin_id))
            {
                pins.push(pin);
            }
        }
        return pins;
    }

    let preferred: &[(&str, &str, &str)] = &[
        ("zed", "Zed", "ZD"),
        ("foot", "Foot", "FT"),
        ("kitty", "Kitty", "KT"),
        ("alacritty", "Alacritty", "AL"),
        ("konsole", "Konsole", "KN"),
        ("firefox", "Firefox", "FX"),
        ("chromium", "Chromium", "CR"),
        ("dolphin", "Dolphin", "DL"),
    ];

    let mut pins = Vec::new();
    for &(needle, short_name, glyph) in preferred {
        if pins.len() >= 3 {
            break;
        }
        let running = comp
            .windows
            .iter()
            .find(|w| w.app_id.to_ascii_lowercase().contains(needle));
        if let Some(win) = running {
            let matched = find_app_for_window(apps, &win.app_id);
            let icon = resolve_window_icon(icon_cache, matched, &win.app_id, icon_px)
                .or_else(|| icon_cache.resolve(needle, icon_px));
            let pin_id = matched
                .map(|a| a.desktop_id.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| needle.into());
            let (action, jump_action) = window_launch_actions(matched, win.id);
            pins.push(LauncherPin {
                pin_id,
                glyph: glyph.into(),
                icon,
                name: short_name.into(),
                ws_tag: win.workspace_idx.map(|i| format!("WS {i:02}")),
                action,
                jump_action,
            });
            continue;
        }
        if let Some(app) = apps
            .iter()
            .find(|a| a.name.to_ascii_lowercase().contains(needle) || a.exec.contains(needle))
        {
            let icon = resolve_app_icon(icon_cache, app, icon_px)
                .or_else(|| icon_cache.resolve(needle, icon_px));
            let pin_id = if app.desktop_id.is_empty() {
                needle.into()
            } else {
                app.desktop_id.clone()
            };
            pins.push(LauncherPin {
                pin_id,
                glyph: glyph.into(),
                icon,
                name: short_name.into(),
                ws_tag: None,
                action: LauncherAction::SpawnDesktop(app.exec.clone()),
                jump_action: None,
            });
        }
    }

    // Pad gracefully if running in minimal test/headless environment
    let defaults = [
        ("ZD", "Zed", "zed"),
        ("FT", "Foot", "foot"),
        ("FX", "Firefox", "firefox"),
    ];
    for (glyph, name, cmd) in defaults {
        if pins.len() >= 3 {
            break;
        }
        if !pins.iter().any(|p| p.name == name) {
            let icon = icon_cache.resolve(cmd, icon_px);
            pins.push(LauncherPin {
                pin_id: cmd.into(),
                glyph: glyph.into(),
                icon,
                name: name.into(),
                ws_tag: None,
                action: LauncherAction::SpawnDesktop(cmd.into()),
                jump_action: None,
            });
        }
    }

    // 4th pin is always SIGV Settings v2 in auto-default mode
    pins.push(LauncherPin {
        pin_id: "sigv-settings".into(),
        glyph: "SI".into(),
        icon: None,
        name: SIGV_SETTINGS_NAME.into(),
        ws_tag: None,
        action: LauncherAction::SpawnDesktop("sigv-settings".into()),
        jump_action: None,
    });
    pins
}

fn command_entry(
    title: impl Into<String>,
    subtitle: impl Into<String>,
    keycap: Option<&str>,
    action: LauncherAction,
) -> LauncherEntry {
    LauncherEntry {
        badge: ">".into(),
        icon: None,
        icon_candidates: Vec::new(),
        icon_resolved: true,
        pin_id: None,
        title: title.into(),
        subtitle: subtitle.into(),
        ws_tag: None,
        keycap: keycap.map(ToOwned::to_owned),
        action,
        ctrl_action: None,
    }
}

fn builtin_commands() -> Vec<LauncherEntry> {
    let mut commands = vec![
        LauncherEntry {
            badge: ">".into(),
            icon: None,
            icon_candidates: Vec::new(),
            icon_resolved: true,
            pin_id: None,
            title: format!("Open {SIGV_SETTINGS_NAME}"),
            subtitle: "sigv-settings · 11-Domain Architectural Control Center".into(),
            ws_tag: None,
            keycap: Some("Mod+I".into()),
            action: LauncherAction::SpawnDesktop("sigv-settings".into()),
            ctrl_action: None,
        },
        LauncherEntry {
            badge: ">".into(),
            icon: None,
            icon_candidates: Vec::new(),
            icon_resolved: true,
            pin_id: None,
            title: "Toggle Spatial Dashboard".into(),
            subtitle: "sigv toggle dashboard · 12-Col Swiss Overlay".into(),
            ws_tag: None,
            keycap: Some("Mod+A".into()),
            action: LauncherAction::ToggleDashboard,
            ctrl_action: None,
        },
        LauncherEntry {
            badge: ">".into(),
            icon: None,
            icon_candidates: Vec::new(),
            icon_resolved: true,
            pin_id: None,
            title: "Switch Bar Form (Rail A <-> Tri-Island B)".into(),
            subtitle: "sigv bar form toggle · 38px floating".into(),
            ws_tag: None,
            keycap: Some("Mod+B".into()),
            action: LauncherAction::ToggleBarForm,
            ctrl_action: None,
        },
        LauncherEntry {
            badge: ">".into(),
            icon: None,
            icon_candidates: Vec::new(),
            icon_resolved: true,
            pin_id: None,
            title: "Cycle Desktop Widget Style (Wireframe / Frosted / Matte)".into(),
            subtitle: "sigv widget style toggle · Layer::Bottom corner widgets".into(),
            ws_tag: None,
            keycap: Some("Mod+Shift+W".into()),
            action: LauncherAction::CycleWidgetStyle,
            ctrl_action: None,
        },
        LauncherEntry {
            badge: ">".into(),
            icon: None,
            icon_candidates: Vec::new(),
            icon_resolved: true,
            pin_id: None,
            title: "Lock Session (Two-Stage sigv-lock)".into(),
            subtitle: "sigv lock · ext-session-lock-v1".into(),
            ws_tag: None,
            keycap: Some("Mod+Shift+L".into()),
            action: LauncherAction::LockSession,
            ctrl_action: None,
        },
        LauncherEntry {
            badge: ">".into(),
            icon: None,
            icon_candidates: Vec::new(),
            icon_resolved: true,
            pin_id: None,
            title: "Toggle Dark / Light Polarity".into(),
            subtitle: "Instant zero-decode dual polarity calibration".into(),
            ws_tag: None,
            keycap: Some("THEME".into()),
            action: LauncherAction::TogglePolarity,
            ctrl_action: None,
        },
        LauncherEntry {
            badge: ">".into(),
            icon: None,
            icon_candidates: Vec::new(),
            icon_resolved: true,
            pin_id: None,
            title: "Toggle Frosted Blur / Matte Solid".into(),
            subtitle: "Switch Niri ext-background-effect-v1 surface material".into(),
            ws_tag: None,
            keycap: Some("MAT".into()),
            action: LauncherAction::ToggleMaterial,
            ctrl_action: None,
        },
        LauncherEntry {
            badge: ">".into(),
            icon: None,
            icon_candidates: Vec::new(),
            icon_resolved: true,
            pin_id: None,
            title: "Niri Overview Mode".into(),
            subtitle: "niri msg action toggle-overview".into(),
            ws_tag: None,
            keycap: Some("Mod+O".into()),
            action: LauncherAction::NiriRawAction(serde_json::json!({"ToggleOverview": {}})),
            ctrl_action: None,
        },
        LauncherEntry {
            badge: ">".into(),
            icon: None,
            icon_candidates: Vec::new(),
            icon_resolved: true,
            pin_id: None,
            title: "Consume Window into Column".into(),
            subtitle: "niri msg action consume-window-into-column".into(),
            ws_tag: None,
            keycap: Some("Mod+,".into()),
            action: LauncherAction::NiriRawAction(
                serde_json::json!({"ConsumeWindowIntoColumn": {}}),
            ),
            ctrl_action: None,
        },
        LauncherEntry {
            badge: ">".into(),
            icon: None,
            icon_candidates: Vec::new(),
            icon_resolved: true,
            pin_id: None,
            title: "Bar Edge -> Left 48px".into(),
            subtitle: "Mirror floating sigv-bar to left vertical rail".into(),
            ws_tag: None,
            keycap: Some("EDGE".into()),
            action: LauncherAction::SetBarEdge("left".into()),
            ctrl_action: None,
        },
        LauncherEntry {
            badge: ">".into(),
            icon: None,
            icon_candidates: Vec::new(),
            icon_resolved: true,
            pin_id: None,
            title: "Bar Edge -> Bottom 38px".into(),
            subtitle: "Restore default bottom floating bar".into(),
            ws_tag: None,
            keycap: Some("EDGE".into()),
            action: LauncherAction::SetBarEdge("bottom".into()),
            ctrl_action: None,
        },
        LauncherEntry {
            badge: ">".into(),
            icon: None,
            icon_candidates: Vec::new(),
            icon_resolved: true,
            pin_id: None,
            title: "Reload SIGV Configuration".into(),
            subtitle: "Reload all modular ~/.config/sigv/*.toml files".into(),
            ws_tag: None,
            keycap: Some("TOML".into()),
            action: LauncherAction::ReloadConfig,
            ctrl_action: None,
        },
    ];

    commands.extend([
        command_entry(
            "Check for SIGV Updates",
            "sigv update --check · compare the installed version with GitHub Latest",
            Some("CHK"),
            LauncherAction::RunSigvTerminal(vec!["update".into(), "--check".into()]),
        ),
        command_entry(
            "Update SIGV to Latest",
            "download · verify sha256 · install · restart sigv-daemon",
            Some("UPD"),
            LauncherAction::RunSigvTerminal(vec!["update".into()]),
        ),
        command_entry(
            "Run SIGV Doctor",
            "sigv doctor · session, Wayland, D-Bus, socket and KDL checks",
            Some("DOC"),
            LauncherAction::RunSigvTerminal(vec!["doctor".into()]),
        ),
        command_entry(
            "Clipboard History",
            "sigv tool clipboard · cliphist + SIGV-skinned wofi picker",
            Some("Mod+V"),
            LauncherAction::RunSigv(vec!["tool".into(), "clipboard".into()]),
        ),
        command_entry(
            "Emoji Picker",
            "sigv tool emoji · Unicode picker",
            Some("Mod+."),
            LauncherAction::RunSigv(vec!["tool".into(), "emoji".into()]),
        ),
        command_entry(
            "Pick Screen Color",
            "sigv tool color · native Niri eyedropper",
            Some("Mod+Shift+C"),
            LauncherAction::RunSigv(vec!["tool".into(), "color".into()]),
        ),
        command_entry(
            "Screenshot Region",
            "sigv tool screenshot region · grim + slurp",
            Some("Mod+S"),
            LauncherAction::RunSigv(vec!["tool".into(), "screenshot".into(), "region".into()]),
        ),
        command_entry(
            "Screenshot Screen",
            "sigv tool screenshot screen · focused output",
            Some("Mod+Shift+S"),
            LauncherAction::RunSigv(vec!["tool".into(), "screenshot".into(), "screen".into()]),
        ),
        command_entry(
            "Screenshot & Edit",
            "sigv tool screenshot edit · capture then open swappy",
            Some("Mod+Ctrl+S"),
            LauncherAction::RunSigv(vec!["tool".into(), "screenshot".into(), "edit".into()]),
        ),
        command_entry(
            "Toggle Control Center",
            "sigv toggle control · volume, brightness, Wi-Fi, Bluetooth, power",
            Some("Mod+C"),
            LauncherAction::ToggleSurface("control".into()),
        ),
        command_entry(
            "Toggle Inbox",
            "sigv toggle inbox · notifications and agenda",
            Some("Mod+N"),
            LauncherAction::ToggleSurface("inbox".into()),
        ),
        command_entry(
            "Toggle Media Panel",
            "sigv toggle media · MPRIS now playing and transport",
            Some("Mod+Shift+M"),
            LauncherAction::ToggleSurface("media".into()),
        ),
        command_entry(
            "Toggle System Tray",
            "sigv toggle tray · status notifier popup",
            None,
            LauncherAction::ToggleSurface("tray".into()),
        ),
        command_entry(
            "Close Focused Window",
            "niri msg action close-window",
            Some("Mod+Q"),
            LauncherAction::NiriRawAction(serde_json::json!({"CloseWindow": {}})),
        ),
        command_entry(
            "Toggle Window Fullscreen",
            "niri msg action fullscreen-window",
            Some("Mod+Shift+F"),
            LauncherAction::NiriRawAction(serde_json::json!({"FullscreenWindow": {}})),
        ),
        command_entry(
            "Toggle Column Maximized",
            "niri msg action maximize-column",
            Some("Mod+F"),
            LauncherAction::NiriRawAction(serde_json::json!({"MaximizeColumn": {}})),
        ),
        command_entry(
            "Toggle Window Floating",
            "niri msg action toggle-window-floating",
            Some("Mod+Alt+V"),
            LauncherAction::NiriRawAction(serde_json::json!({"ToggleWindowFloating": {}})),
        ),
        command_entry(
            "Focus Previous Workspace",
            "niri msg action focus-workspace-up",
            Some("Mod+Page_Up"),
            LauncherAction::NiriRawAction(serde_json::json!({"FocusWorkspaceUp": {}})),
        ),
        command_entry(
            "Focus Next Workspace",
            "niri msg action focus-workspace-down",
            Some("Mod+Page_Down"),
            LauncherAction::NiriRawAction(serde_json::json!({"FocusWorkspaceDown": {}})),
        ),
        command_entry(
            "Toggle Last Workspace",
            "niri msg action focus-workspace-previous",
            None,
            LauncherAction::NiriRawAction(serde_json::json!({"FocusWorkspacePrevious": {}})),
        ),
        command_entry(
            "Power Off Monitors",
            "niri msg action power-off-monitors · any input wakes them",
            Some("Mod+Shift+P"),
            LauncherAction::NiriRawAction(serde_json::json!({"PowerOffMonitors": {}})),
        ),
    ]);

    for idx in 1..=9_u8 {
        let keycap = format!("Mod+{idx}");
        commands.push(command_entry(
            format!("Focus Workspace {idx}"),
            format!("niri msg action focus-workspace {idx}"),
            Some(&keycap),
            LauncherAction::NiriRawAction(serde_json::json!({
                "FocusWorkspace": { "reference": { "Index": idx } }
            })),
        ));
    }
    commands
}

fn curated_config_files() -> Vec<LauncherEntry> {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home".into());
    let cfg_root = sigv_config::config_dir();
    let candidates = [
        (
            "theme.toml",
            cfg_root.join("theme.toml"),
            "OKLCH Chroma, Polarity & Mineral Grain",
        ),
        (
            "bar.toml",
            cfg_root.join("bar.toml"),
            "Floating Form A/B & W4 Vernier",
        ),
        (
            "config.kdl",
            PathBuf::from(&home).join(".config/niri/config.kdl"),
            "Niri 26.04 Outputs, Blur & Keybinds",
        ),
    ];
    let mut out = Vec::new();
    for (name, path, desc) in candidates {
        let size = path.metadata().ok().map(|m| m.len()).unwrap_or(0);
        out.push(LauncherEntry {
            badge: "~".into(),
            icon: None,
            icon_candidates: vec!["text-x-generic".into(), "application-x-generic".into()],
            icon_resolved: false,
            pin_id: None,
            title: name.into(),
            subtitle: format!("{} · {}", path.display(), desc),
            ws_tag: None,
            keycap: Some(if size > 0 {
                format_file_size(size)
            } else {
                "CFG".into()
            }),
            action: LauncherAction::OpenPath(path),
            ctrl_action: None,
        });
    }
    out
}

fn format_file_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

/* ---------------------------------------------------------------- Safe Recursive Calculator */

/// Evaluate basic arithmetic safely without `eval` or shell invocation.
pub fn eval_math(expr: &str) -> Result<f64, String> {
    let mut parser = MathParser::new(expr);
    let val = parser.parse_expr()?;
    parser.skip_ws();
    if !parser.is_eof() {
        return Err(format!(
            "Unexpected character '{}'",
            parser.peek().unwrap_or('?')
        ));
    }
    if !val.is_finite() {
        return Err("Math overflow or division by zero".into());
    }
    Ok(val)
}

fn format_number(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 && v.abs() < 1e15 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

struct MathParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> MathParser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            bytes: src.as_bytes(),
            pos: 0,
        }
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn peek(&self) -> Option<char> {
        self.bytes.get(self.pos).map(|&b| b as char)
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if c.is_ascii_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn parse_expr(&mut self) -> Result<f64, String> {
        let mut lhs = self.parse_term()?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some('+') => {
                    self.pos += 1;
                    lhs += self.parse_term()?;
                }
                Some('-') => {
                    self.pos += 1;
                    lhs -= self.parse_term()?;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_term(&mut self) -> Result<f64, String> {
        let mut lhs = self.parse_power()?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some('*') => {
                    self.pos += 1;
                    lhs *= self.parse_power()?;
                }
                Some('/') => {
                    self.pos += 1;
                    let rhs = self.parse_power()?;
                    if rhs == 0.0 {
                        return Err("Division by zero".into());
                    }
                    lhs /= rhs;
                }
                Some('%') => {
                    self.pos += 1;
                    let rhs = self.parse_power()?;
                    if rhs == 0.0 {
                        return Err("Modulo by zero".into());
                    }
                    lhs %= rhs;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_power(&mut self) -> Result<f64, String> {
        let base = self.parse_unary()?;
        self.skip_ws();
        if self.peek() == Some('^') {
            self.pos += 1;
            let exp = self.parse_power()?;
            return Ok(base.powf(exp));
        }
        Ok(base)
    }

    fn parse_unary(&mut self) -> Result<f64, String> {
        self.skip_ws();
        match self.peek() {
            Some('+') => {
                self.pos += 1;
                self.parse_unary()
            }
            Some('-') => {
                self.pos += 1;
                Ok(-self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<f64, String> {
        self.skip_ws();
        if self.peek() == Some('(') {
            self.pos += 1;
            let val = self.parse_expr()?;
            self.skip_ws();
            if self.peek() != Some(')') {
                return Err("Missing closing ')'".into());
            }
            self.pos += 1;
            return Ok(val);
        }

        let rest = std::str::from_utf8(&self.bytes[self.pos..]).unwrap_or("");
        if rest.starts_with("pi") || rest.starts_with("PI") {
            self.pos += 2;
            return Ok(std::f64::consts::PI);
        }
        if rest.starts_with('e') && !rest.as_bytes().get(1).is_some_and(u8::is_ascii_alphanumeric) {
            self.pos += 1;
            return Ok(std::f64::consts::E);
        }

        let start = self.pos;
        let mut saw_dot = false;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                self.pos += 1;
            } else if c == '.' && !saw_dot {
                saw_dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err("Expected number or '('".into());
        }
        let token = std::str::from_utf8(&self.bytes[start..self.pos]).unwrap_or("");
        token
            .parse::<f64>()
            .map_err(|_| format!("Invalid number '{token}'"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sigv_ipc::{CompositorBackend, MockCompositorBackend};

    #[test]
    fn recursive_calculator_evaluates_safely() {
        assert_eq!(eval_math("(1920 * 1.25) / 2").unwrap(), 1200.0);
        assert_eq!(eval_math("1920 / 16 * 9").unwrap(), 1080.0);
        assert_eq!(eval_math("2 ^ 10 - 24").unwrap(), 1000.0);
        assert!(eval_math("10 / 0").is_err());
        assert!(eval_math("((1+2)").is_err());
    }

    #[test]
    fn launcher_v2_empty_apps_shows_three_visible_rows_and_four_pins_with_full_scrolling() {
        let comp = MockCompositorBackend::default().snapshot();
        let mut lc = LauncherController::default();
        lc.open(&comp, MotionSpec::default(), Instant::now());
        assert_eq!(lc.cached_pins.len(), 4);
        let settings_pin = lc
            .cached_pins
            .iter()
            .find(|p| p.pin_id == "sigv-settings")
            .expect("settings pin");
        assert_eq!(settings_pin.name, "sigv-settings");
        assert_eq!(settings_pin.glyph, "SI");
        assert!(
            settings_pin.icon.is_none(),
            "Settings pin must use the SI monogram, not a host KDE icon"
        );
        assert_eq!(lc.visible_rows(), 3);
        assert!(lc.cached_entries.len() >= comp.windows.len());
        assert!(
            lc.cached_entries[0]
                .ws_tag
                .as_deref()
                .is_some_and(|s| s.contains("RUNNING"))
        );

        let spec = lc
            .overlay_spec(&SigvConfig::default(), MotionSpec::default(), Instant::now())
            .expect("launcher spec");
        assert_eq!(spec.width, 666);
        assert_eq!(spec.height, 436);
        assert_eq!(spec.blur_rects, vec![(0, 0, 660, 430)]);
        assert_eq!(spec.input_rects, vec![(0, 0, 660, 430)]);
    }

    #[test]
    fn launcher_v2_scrolls_beyond_visible_viewport_with_keys_and_wheel() {
        use sigv_render::wayland::Keysym;

        let comp = MockCompositorBackend::default().snapshot();
        let motion = MotionSpec::default();
        let now = Instant::now();
        let mut lc = LauncherController::default();
        lc.open(&comp, motion, now);
        lc.set_tab(LauncherMode::Commands as u8, &comp, motion, now);

        // The palette has many commands now; the viewport displays five rows.
        let command_count = builtin_commands().len();
        assert_eq!(lc.cached_entries.len(), command_count);
        assert!(command_count > 5);
        assert_eq!(lc.visible_rows(), 5);
        assert_eq!(lc.selected, 0);
        assert_eq!(lc.scroll_offset, 0);

        let down_ev = ShellKeyEvent {
            keysym: Keysym::new(0xff54),
            utf8: None,
            ctrl: false,
            alt: false,
            shift: false,
        };
        let up_ev = ShellKeyEvent {
            keysym: Keysym::new(0xff52),
            utf8: None,
            ctrl: false,
            alt: false,
            shift: false,
        };

        // Press Down 6 times: reaches index 6, pushing viewport scroll_offset to 2 (rows 2..7).
        for _ in 0..6 {
            let (changed, _) = lc.on_key(down_ev.clone(), &comp, motion, now);
            assert!(changed);
        }
        assert_eq!(lc.selected, 6);
        assert_eq!(lc.scroll_offset, 2);

        // Wheel scroll down (48px per discrete detent) until hitting max_scroll (`total - visible_rows`).
        let total = lc.cached_entries.len();
        let max_scroll = total - lc.visible_rows();
        while lc.scroll_offset < max_scroll {
            assert!(lc.scroll_list(48.0));
        }
        assert_eq!(lc.scroll_offset, max_scroll);
        assert!(!lc.scroll_list(48.0));

        // Smooth touchpad micro-deltas (e.g. 2.5px each) must accumulate cleanly instead of jumping a row per event.
        let mut moved_up = 0usize;
        for _ in 0..15 {
            if lc.scroll_list(-2.5) {
                moved_up += 1;
            }
        }
        assert_eq!(moved_up, 1, "37.5px of smooth touchpad swipe should scroll exactly 1 row");

        // Wrap around from index 0 with Up jumps to bottom entry & max scroll.
        lc.select_test_index(0);
        assert_eq!(lc.scroll_offset, 0);
        let (changed, _) = lc.on_key(up_ev, &comp, motion, now);
        assert!(changed);
        assert_eq!(lc.selected, total - 1);
        assert_eq!(lc.scroll_offset, max_scroll);
    }

    #[test]
    fn launcher_pins_support_edit_unpin_reorder_and_max_four_cap() {
        let comp = MockCompositorBackend::default().snapshot();
        let motion = MotionSpec::default();
        let now = Instant::now();
        let mut lc = LauncherController {
            apps_loaded: true,
            refresh_apps_on_open: false,
            apps: vec![
                DesktopApp {
                    desktop_id: "firefox".into(),
                    name: "Firefox".into(),
                    localized_name: None,
                    comment: "Web Browser".into(),
                    exec: "firefox".into(),
                    icon: None,
                    wm_class: Some("firefox".into()),
                    keywords: String::new(),
                },
                DesktopApp {
                    desktop_id: "kitty".into(),
                    name: "Kitty".into(),
                    localized_name: None,
                    comment: "Terminal".into(),
                    exec: "kitty".into(),
                    icon: None,
                    wm_class: Some("kitty".into()),
                    keywords: String::new(),
                },
                DesktopApp {
                    desktop_id: "org.kde.dolphin".into(),
                    name: "Dolphin".into(),
                    localized_name: None,
                    comment: "Files".into(),
                    exec: "dolphin".into(),
                    icon: None,
                    wm_class: Some("dolphin".into()),
                    keywords: String::new(),
                },
                DesktopApp {
                    desktop_id: "gimp".into(),
                    name: "GIMP".into(),
                    localized_name: None,
                    comment: "Image Editor".into(),
                    exec: "gimp".into(),
                    icon: None,
                    wm_class: Some("gimp".into()),
                    keywords: String::new(),
                },
                DesktopApp {
                    desktop_id: "mpv".into(),
                    name: "mpv".into(),
                    localized_name: None,
                    comment: "Media Player".into(),
                    exec: "mpv".into(),
                    icon: None,
                    wm_class: Some("mpv".into()),
                    keywords: String::new(),
                },
            ],
            ..Default::default()
        };
        lc.sync_configured_pins(Some(vec!["firefox".into(), "kitty".into()]), &comp);
        lc.open(&comp, motion, now);
        assert_eq!(lc.cached_pins.len(), 2);
        assert_eq!(lc.cached_pins[0].pin_id, "firefox");
        assert_eq!(lc.cached_pins[1].pin_id, "kitty");

        // Reorder slot 1 -> left swaps Kitty to slot 0.
        let moved = lc.move_pin_slot(1, -1, &comp).expect("reordered");
        assert_eq!(moved, vec!["kitty".to_string(), "firefox".to_string()]);
        assert_eq!(lc.cached_pins[0].pin_id, "kitty");

        // Pin Dolphin and GIMP via entry toggle until hitting cap of 4.
        let dolphin_idx = lc
            .cached_entries
            .iter()
            .position(|e| e.pin_id.as_deref() == Some("org.kde.dolphin"))
            .expect("dolphin entry");
        let after_dolphin = lc.toggle_pin_for_entry(dolphin_idx, &comp).expect("pinned dolphin");
        assert_eq!(after_dolphin.len(), 3);

        let gimp_idx = lc
            .cached_entries
            .iter()
            .position(|e| e.pin_id.as_deref() == Some("gimp"))
            .expect("gimp entry");
        let after_gimp = lc.toggle_pin_for_entry(gimp_idx, &comp).expect("pinned gimp");
        assert_eq!(after_gimp.len(), 4);

        // Attempting to pin a 5th app sets a clear max-4 notice without dropping existing pins.
        let mpv_idx = lc
            .cached_entries
            .iter()
            .position(|e| e.pin_id.as_deref() == Some("mpv"))
            .expect("mpv entry");
        assert!(lc.toggle_pin_for_entry(mpv_idx, &comp).is_none());
        assert!(lc.pin_notice.as_deref().is_some_and(|s| s.contains("MAX 4")));

        // Unpinning slot 0 frees space and allows pinning mpv cleanly.
        let after_unpin = lc.unpin_slot(0, &comp).expect("unpinned slot 0");
        assert_eq!(after_unpin.len(), 3);
        let mpv_idx = lc
            .cached_entries
            .iter()
            .position(|e| e.pin_id.as_deref() == Some("mpv"))
            .expect("mpv entry");
        let after_mpv = lc.toggle_pin_for_entry(mpv_idx, &comp).expect("pinned mpv");
        assert_eq!(after_mpv.len(), 4);
        assert!(after_mpv.contains(&"mpv".to_string()));
    }

    #[test]
    fn running_apps_open_new_window_and_keep_jump_as_secondary_action() {
        let comp = MockCompositorBackend::default().snapshot();
        let motion = MotionSpec::default();
        let now = Instant::now();
        let mut lc = LauncherController {
            apps_loaded: true,
            refresh_apps_on_open: false,
            apps: vec![DesktopApp {
                desktop_id: "zed".into(),
                name: "Zed".into(),
                localized_name: None,
                comment: "Code Editor".into(),
                exec: "zed --new-window".into(),
                icon: None,
                wm_class: Some("zed".into()),
                keywords: String::new(),
            }],
            ..Default::default()
        };
        lc.sync_configured_pins(Some(vec!["zed".into()]), &comp);
        lc.refresh_entries(&comp);

        let idx = lc
            .cached_entries
            .iter()
            .position(|e| e.title.eq_ignore_ascii_case("Zed"))
            .expect("running Zed entry");

        // Enter/click launches a new instance instead of focusing the existing window.
        assert!(matches!(
            &lc.cached_entries[idx].action,
            LauncherAction::SpawnDesktop(exec) if exec == "zed --new-window"
        ));
        // Ctrl+Enter and the JUMP chip keep the focus action available.
        assert!(matches!(
            lc.cached_entries[idx].ctrl_action,
            Some(LauncherAction::FocusWindow(101))
        ));
        assert!(matches!(
            lc.activate_index(idx, false, motion, now),
            LauncherAction::SpawnDesktop(exec) if exec == "zed --new-window"
        ));
        assert!(matches!(
            lc.activate_entry_jump(idx, motion, now),
            LauncherAction::FocusWindow(101)
        ));

        // Pinned running apps follow the same default/JUMP split.
        let pin = lc.cached_pins.first().expect("Zed pin");
        assert!(matches!(
            &pin.action,
            LauncherAction::SpawnDesktop(exec) if exec == "zed --new-window"
        ));
        assert!(matches!(
            pin.jump_action,
            Some(LauncherAction::FocusWindow(101))
        ));
        assert!(matches!(
            lc.activate_pin(0, motion, now),
            LauncherAction::SpawnDesktop(exec) if exec == "zed --new-window"
        ));
        assert!(matches!(
            lc.activate_pin_jump(0, motion, now),
            LauncherAction::FocusWindow(101)
        ));
    }

    #[test]
    fn parses_freedesktop_exec_quotes_escapes_env_and_field_codes() {
        assert_eq!(
            parse_desktop_exec("env GTK_THEME=Adwaita \"/opt/My App/bin/app\" --flag 'a b' %U"),
            vec!["env", "GTK_THEME=Adwaita", "/opt/My App/bin/app", "--flag", "a b"]
        );
        assert_eq!(
            parse_desktop_exec("firefox --name \"Hello \\\"World\\\"\" %% %u %F"),
            vec!["firefox", "--name", "Hello \"World\"", "%"]
        );
        // Shell metacharacters stay literal argv tokens instead of executing in `/bin/sh`.
        assert_eq!(
            parse_desktop_exec("kitty -e echo $(id);rm -rf /"),
            vec!["kitty", "-e", "echo", "$(id);rm", "-rf", "/"]
        );
    }

    fn files_temp_tree(tag: &str) -> PathBuf {
        use std::time::{SystemTime, UNIX_EPOCH};

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "sigv-launcher-files-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn files_mode_preserves_explicit_path_syntax() {
        let comp = MockCompositorBackend::default().snapshot();
        let motion = MotionSpec::default();
        let now = Instant::now();
        let mut lc = LauncherController::default();
        lc.open(&comp, motion, now);
        lc.set_tab(LauncherMode::Files as u8, &comp, motion, now);

        lc.input.insert_text("/mnt/data/Project/...laun");
        assert_eq!(lc.effective_query(), "/mnt/data/Project/...laun");
        lc.input.clear();
        lc.input.insert_text("~/Project/...term");
        assert_eq!(lc.effective_query(), "~/Project/...term");
        lc.input.clear();
        lc.input.insert_text("~/Project");
        assert_eq!(lc.effective_query(), "~/Project");
        lc.input.clear();
        lc.input.insert_text("theme");
        assert_eq!(lc.effective_query(), "theme");
    }

    #[test]
    fn files_mode_direct_path_returns_one_openable_entry() {
        let root = files_temp_tree("direct");
        let file = root.join("note.txt");
        fs::write(&file, b"note").unwrap();

        let comp = MockCompositorBackend::default().snapshot();
        let motion = MotionSpec::default();
        let now = Instant::now();
        let mut lc = LauncherController::default();
        lc.open(&comp, motion, now);
        lc.set_tab(LauncherMode::Files as u8, &comp, motion, now);
        lc.input.insert_text(&file.display().to_string());
        lc.refresh_entries(&comp);

        assert_eq!(lc.cached_entries.len(), 1);
        assert!(matches!(
            &lc.cached_entries[0].action,
            LauncherAction::OpenPath(path) if path == &file
        ));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn files_mode_recursive_path_search_is_async_and_debounced() {
        let root = files_temp_tree("search");
        fs::create_dir_all(root.join("nested")).unwrap();
        let target = root.join("nested/needle.rs");
        fs::write(&target, b"needle").unwrap();

        let comp = MockCompositorBackend::default().snapshot();
        let motion = MotionSpec::default();
        let now = Instant::now();
        let mut lc = LauncherController::default();
        lc.open(&comp, motion, now);
        lc.set_tab(LauncherMode::Files as u8, &comp, motion, now);
        lc.input
            .insert_text(&format!("{}/...needle", root.display()));
        lc.refresh_entries(&comp);
        assert!(lc.files_pending.is_some());
        assert!(lc.files_scan.is_none());

        std::thread::sleep(Duration::from_millis(FILE_SEARCH_DEBOUNCE_MS + 40));
        lc.tick_file_search(&comp, Instant::now());
        assert!(lc.files_scan.is_some());

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut found = false;
        while Instant::now() < deadline {
            lc.tick_file_search(&comp, Instant::now());
            if lc.cached_entries.iter().any(
                |entry| matches!(&entry.action, LauncherAction::OpenPath(path) if path == &target),
            ) {
                found = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(found, "recursive file hit did not arrive");
        assert!(
            lc.files_index
                .as_ref()
                .is_some_and(|index| index.root == root)
        );
        lc.close(motion, Instant::now());
        assert!(lc.files_index.is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn commands_use_keyword_aliases_and_fuzzy_matching() {
        assert!(
            builtin_commands()
                .iter()
                .all(|command| !command_keywords(&command.title).is_empty()),
            "every built-in command should have at least one search alias"
        );
        let comp = MockCompositorBackend::default().snapshot();
        let motion = MotionSpec::default();
        let now = Instant::now();
        let mut lc = LauncherController::default();
        lc.open(&comp, motion, now);
        lc.set_tab(LauncherMode::Commands as u8, &comp, motion, now);
        lc.input.insert_text("cliphist");
        lc.refresh_entries(&comp);
        assert_eq!(
            lc.cached_entries.first().map(|entry| entry.title.as_str()),
            Some("Clipboard History")
        );

        lc.input.clear();
        lc.input.insert_text("updte");
        lc.refresh_entries(&comp);
        assert!(
            lc.cached_entries
                .iter()
                .any(|entry| entry.title == "Update SIGV to Latest"),
            "fuzzy command search must find the update action"
        );
    }

    #[test]
    fn files_mode_ctrl_h_toggles_hidden_scan() {
        use sigv_render::wayland::Keysym;

        let comp = MockCompositorBackend::default().snapshot();
        let motion = MotionSpec::default();
        let now = Instant::now();
        let mut lc = LauncherController::default();
        lc.open(&comp, motion, now);
        lc.set_tab(LauncherMode::Files as u8, &comp, motion, now);
        lc.input.insert_text("config");
        lc.refresh_entries(&comp);
        assert!(matches!(
            lc.files_pending.as_ref(),
            Some(pending) if !pending.include_hidden
        ));

        let ctrl_h = ShellKeyEvent {
            keysym: Keysym::new(0x0068),
            utf8: Some("h".into()),
            ctrl: true,
            alt: false,
            shift: false,
        };
        let (changed, action) = lc.on_key(ctrl_h, &comp, motion, now);
        assert!(changed);
        assert!(action.is_none());
        assert!(lc.files_hidden);
        assert!(matches!(
            lc.files_pending.as_ref(),
            Some(pending) if pending.include_hidden
        ));
        assert_eq!(lc.files_phase, FilesSearchPhase::Pending);
    }

    #[test]
    fn files_mode_scoped_hidden_query_and_superset_index_reuse() {
        let root = files_temp_tree("scoped-hidden");
        fs::write(root.join(".env"), b"SECRET=1").unwrap();
        fs::write(root.join("visible.txt"), b"ok").unwrap();

        let comp = MockCompositorBackend::default().snapshot();
        let motion = MotionSpec::default();
        let now = Instant::now();
        let mut lc = LauncherController::default();
        lc.open(&comp, motion, now);
        lc.set_tab(LauncherMode::Files as u8, &comp, motion, now);
        lc.input
            .insert_text(&format!("{}/.../.env", root.display()));
        lc.refresh_entries(&comp);
        assert!(matches!(
            lc.files_pending.as_ref(),
            Some(pending) if pending.root == root && pending.include_hidden
        ));

        std::thread::sleep(Duration::from_millis(FILE_SEARCH_DEBOUNCE_MS + 40));
        lc.tick_file_search(&comp, Instant::now());
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline && lc.files_index.is_none() {
            lc.tick_file_search(&comp, Instant::now());
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(lc.files_index.as_ref().is_some_and(|i| i.include_hidden));
        assert!(lc.cached_entries.iter().any(|e| e.title == ".env"));

        // Switching to a non-dot term under the same root reuses the superset index
        // without spawning a new scan and filters out hidden items.
        lc.input.clear();
        lc.input.insert_text(&format!("{}/...env", root.display()));
        lc.refresh_entries(&comp);
        assert!(lc.files_pending.is_none());
        assert!(lc.files_scan.is_none());
        assert!(!lc.cached_entries.iter().any(|e| e.title == ".env"));

        lc.input.clear();
        lc.input
            .insert_text(&format!("{}/...visible", root.display()));
        lc.refresh_entries(&comp);
        assert!(lc.cached_entries.iter().any(|e| e.title == "visible.txt"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn files_mode_explicit_tab_keeps_tilde_and_prefix_chars() {
        let comp = MockCompositorBackend::default().snapshot();
        let motion = MotionSpec::default();
        let now = Instant::now();
        let mut lc = LauncherController::default();
        lc.open(&comp, motion, now);

        // From Apps, `~` switches into Files and strips the mode-switch prefix.
        lc.input.insert_text("~theme");
        assert_eq!(lc.effective_mode(), LauncherMode::Files);
        assert_eq!(lc.effective_query(), "theme");

        // On the explicit Files tab, bare `~`, `>foo`, and `=bar` stay in Files mode.
        lc.set_tab(LauncherMode::Files as u8, &comp, motion, now);
        lc.input.insert_text("~");
        assert_eq!(lc.effective_mode(), LauncherMode::Files);
        assert_eq!(lc.effective_query(), "~");

        lc.input.clear();
        lc.input.insert_text(">draft");
        assert_eq!(lc.effective_mode(), LauncherMode::Files);
        assert_eq!(lc.effective_query(), ">draft");

        lc.input.clear();
        lc.input.insert_text("=budget");
        assert_eq!(lc.effective_mode(), LauncherMode::Files);
        assert_eq!(lc.effective_query(), "=budget");
    }

    #[test]
    fn files_entries_handle_symlinks_without_following() {
        let root = files_temp_tree("symlink");
        let link = root.join("dangling-mount-link");
        std::os::unix::fs::symlink(root.join("nonexistent-target"), &link).unwrap();

        let direct = file_entry_for_path(&link, None);
        assert_eq!(direct.keycap.as_deref(), Some("LINK"));

        let cand = FileCandidate {
            path: link.clone(),
            rel_lower: "dangling-mount-link".into(),
            is_dir: false,
            is_symlink: true,
            is_hidden: false,
            depth: 1,
        };
        let entry = file_candidate_entry(&cand);
        assert_eq!(entry.keycap.as_deref(), Some("LINK"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn commands_workspace_actions_and_keycaps_match_session_kdl() {
        let cmds = builtin_commands();
        let prev = cmds
            .iter()
            .find(|c| c.title == "Focus Previous Workspace")
            .expect("Focus Previous Workspace");
        assert_eq!(prev.keycap.as_deref(), Some("Mod+Page_Up"));
        assert!(matches!(
            &prev.action,
            LauncherAction::NiriRawAction(val) if val.get("FocusWorkspaceUp").is_some()
        ));

        let last = cmds
            .iter()
            .find(|c| c.title == "Toggle Last Workspace")
            .expect("Toggle Last Workspace");
        assert!(matches!(
            &last.action,
            LauncherAction::NiriRawAction(val) if val.get("FocusWorkspacePrevious").is_some()
        ));

        let widget = cmds
            .iter()
            .find(|c| c.title.starts_with("Cycle Desktop Widget Style"))
            .expect("Cycle Desktop Widget Style");
        assert_eq!(widget.keycap.as_deref(), Some("Mod+Shift+W"));
    }

    #[test]
    fn sigv_argv_and_terminal_candidates_respect_dirs_and_env() {
        let rt = Path::new("/tmp/custom-rt");
        let cfg = Path::new("/tmp/custom-cfg");
        let doc = build_sigv_argv(&["doctor".into()], rt, cfg);
        assert_eq!(
            doc,
            vec![
                OsString::from("--runtime-dir"),
                OsString::from("/tmp/custom-rt"),
                OsString::from("doctor"),
                OsString::from("--config-dir"),
                OsString::from("/tmp/custom-cfg"),
            ]
        );
        let upd = build_sigv_argv(&["update".into(), "--check".into()], rt, cfg);
        assert_eq!(
            upd,
            vec![
                OsString::from("--runtime-dir"),
                OsString::from("/tmp/custom-rt"),
                OsString::from("update"),
                OsString::from("--check"),
            ]
        );

        let terms = terminal_candidates(Some("/usr/bin/foot"));
        assert_eq!(terms[0].0, "/usr/bin/foot");
        assert_eq!(terms[0].1, &["--hold"]);
        assert_eq!(
            terms
                .iter()
                .filter(|(p, _)| p.ends_with("foot"))
                .count(),
            1
        );
    }

    #[test]
    fn files_mode_non_recursive_directory_filter_and_drill_down() {
        use sigv_render::wayland::Keysym;

        let root = files_temp_tree("dir-nav");
        let data_dir = root.join("data");
        fs::create_dir_all(&data_dir).unwrap();
        fs::write(data_dir.join("inside.rs"), b"fn main() {}").unwrap();
        fs::write(root.join("other.txt"), b"other").unwrap();
        fs::write(root.join(".hidden"), b"dot").unwrap();

        let comp = MockCompositorBackend::default().snapshot();
        let motion = MotionSpec::default();
        let now = Instant::now();
        let mut lc = LauncherController::default();
        lc.open(&comp, motion, now);
        lc.set_tab(LauncherMode::Files as u8, &comp, motion, now);

        // Typing `<root>/dat` filters `<root>` one level deep (no background scan).
        lc.input.insert_text(&format!("{}/dat", root.display()));
        lc.refresh_entries(&comp);
        assert!(lc.files_pending.is_none());
        assert!(lc.files_scan.is_none());
        assert_eq!(lc.files_browse_dir.as_deref(), Some(root.as_path()));
        assert_eq!(lc.cached_entries.len(), 1);
        assert_eq!(lc.cached_entries[0].title, "data");
        assert_eq!(lc.cached_entries[0].keycap.as_deref(), Some("DIR"));

        // Pressing Right arrow at end of input drills into `<root>/data/`.
        let right_key = ShellKeyEvent {
            keysym: Keysym::new(0xff53),
            utf8: None,
            ctrl: false,
            alt: false,
            shift: false,
        };
        let (changed, action) = lc.on_key(right_key, &comp, motion, now);
        assert!(changed);
        assert!(action.is_none());
        assert_eq!(lc.input.text(), format!("{}/", data_dir.display()));
        assert_eq!(lc.files_browse_dir.as_deref(), Some(data_dir.as_path()));
        assert_eq!(lc.cached_entries.len(), 1);
        assert_eq!(lc.cached_entries[0].title, "inside.rs");

        // Dot prefix on final segment shows hidden entries in that directory automatically.
        lc.input.clear();
        lc.input.insert_text(&format!("{}/.hid", root.display()));
        lc.refresh_entries(&comp);
        assert!(lc.files_effective_hidden(lc.effective_query()));
        assert_eq!(lc.cached_entries.len(), 1);
        assert_eq!(lc.cached_entries[0].title, ".hidden");

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn files_mode_inline_ghost_and_completion_cover_dirs_files_and_fuzzy_matches() {
        use sigv_render::wayland::Keysym;

        let root = files_temp_tree("ghost");
        let baidu = root.join("BaiduNetdiskDownload");
        let blender = root.join("Blender_assets");
        let steam = root.join("SteamLibrary");
        let notes = root.join("Notes.md");
        fs::create_dir_all(&baidu).unwrap();
        fs::create_dir_all(&blender).unwrap();
        fs::create_dir_all(&steam).unwrap();
        fs::write(&notes, b"hello").unwrap();

        let comp = MockCompositorBackend::default().snapshot();
        let motion = MotionSpec::default();
        let now = Instant::now();
        let mut lc = LauncherController::default();
        lc.open(&comp, motion, now);
        lc.set_tab(LauncherMode::Files as u8, &comp, motion, now);

        // Case-insensitive prefix match shows Fish-style ghost suffix with trailing `/`.
        // Noisy mid-word match `SteamLibrary` is filtered out, while boundary acronym `Blender_assets` stays.
        lc.input.insert_text(&format!("{}/ba", root.display()));
        lc.refresh_entries(&comp);
        assert_eq!(lc.cached_entries[0].title, "BaiduNetdiskDownload");
        assert!(
            !lc.cached_entries
                .iter()
                .any(|e| e.title == "SteamLibrary")
        );
        assert_eq!(
            lc.files_ghost_suffix().as_deref(),
            Some("iduNetdiskDownload/")
        );

        // Selecting a boundary fuzzy match (`Blender_assets` for `ba`) hides ghost text, while `→` still completes it.
        let blender_idx = lc
            .cached_entries
            .iter()
            .position(|e| e.title == "Blender_assets")
            .expect("Blender_assets boundary fuzzy hit");
        lc.selected = blender_idx;
        assert_eq!(lc.files_ghost_suffix(), None);

        let right_key = ShellKeyEvent {
            keysym: Keysym::new(0xff53),
            utf8: None,
            ctrl: false,
            alt: false,
            shift: false,
        };
        let (changed, action) = lc.on_key(right_key.clone(), &comp, motion, now);
        assert!(changed);
        assert!(action.is_none());
        assert_eq!(lc.input.text(), format!("{}/", blender.display()));

        // File prefix match shows ghost suffix without `/` and completes to exact file path.
        lc.input.clear();
        lc.input.insert_text(&format!("{}/not", root.display()));
        lc.refresh_entries(&comp);
        assert_eq!(lc.cached_entries[0].title, "Notes.md");
        assert_eq!(lc.files_ghost_suffix().as_deref(), Some("es.md"));

        let (changed, action) = lc.on_key(right_key.clone(), &comp, motion, now);
        assert!(changed);
        assert!(action.is_none());
        assert_eq!(lc.input.text(), notes.display().to_string());
        assert_eq!(lc.files_ghost_suffix(), None);

        // Pressing `→` again on the already-complete file is a no-op.
        let (changed, _) = lc.on_key(right_key, &comp, motion, now);
        assert!(!changed);

        // UTF-8 case-insensitive prefix stripping stays char-boundary safe.
        assert_eq!(
            strip_prefix_case_insensitive("Café_Notes", "café"),
            Some("_Notes")
        );

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn large_file_index_matches_asynchronously_without_blocking_ui() {
        let root = files_temp_tree("async-query");
        let target = root.join("sub/needle_file.rs");
        let mut entries = Vec::with_capacity(ASYNC_FILE_QUERY_THRESHOLD + 64);
        for i in 0..ASYNC_FILE_QUERY_THRESHOLD + 63 {
            let rel = format!("dir{}/item_{i}.txt", i / 200);
            entries.push(FileCandidate {
                path: root.join(&rel),
                rel_lower: rel,
                is_dir: false,
                is_symlink: false,
                is_hidden: false,
                depth: 2,
            });
        }
        entries.push(FileCandidate {
            path: target.clone(),
            rel_lower: "sub/needle_file.rs".into(),
            is_dir: false,
            is_symlink: false,
            is_hidden: false,
            depth: 2,
        });

        let comp = MockCompositorBackend::default().snapshot();
        let motion = MotionSpec::default();
        let now = Instant::now();
        let mut lc = LauncherController::default();
        lc.open(&comp, motion, now);
        lc.set_tab(LauncherMode::Files as u8, &comp, motion, now);
        lc.files_index = Some(Arc::new(FileIndex {
            root: root.clone(),
            include_hidden: false,
            entries,
            truncated: false,
        }));

        lc.input
            .insert_text(&format!("{}/...needle", root.display()));
        lc.refresh_entries(&comp);
        assert!(
            lc.files_query.is_some(),
            "queries over large indexes must run asynchronously"
        );

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut found = false;
        while Instant::now() < deadline {
            lc.tick_file_search(&comp, Instant::now());
            if lc
                .cached_entries
                .iter()
                .any(|e| matches!(&e.action, LauncherAction::OpenPath(p) if p == &target))
            {
                found = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(found, "async query over large index did not deliver hits");
        assert!(lc.files_query.is_none());

        // Closing launcher drops the Arc<FileIndex>, cached hits, and any query handle.
        lc.close(motion, Instant::now());
        assert!(lc.files_index.is_none());
        assert!(lc.files_cached_hits.is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn desktop_entries_follow_active_locale_without_hardcoded_translations() {
        let root = files_temp_tree("desktop-locale");
        let desktop = root.join("elisa.desktop");
        fs::write(
            &desktop,
            "[Desktop Entry]\nType=Application\nName=Elisa\nName[de]=Elisa Musikspieler\nName[zh_CN]=Elisa Music Localized\nComment=Play music\nComment[de]=Musik abspielen\nExec=elisa\n",
        )
        .unwrap();

        // English / C / unset locales never pull non-English localized titles.
        assert!(parse_desktop_locales(Some("en_US.UTF-8")).is_empty());
        assert!(parse_desktop_locales(Some("C.UTF-8")).is_empty());
        assert!(parse_desktop_locales(None).is_empty());
        let en_app = parse_desktop_file(&desktop, &parse_desktop_locales(Some("en_US.UTF-8")))
            .expect("en app");
        assert_eq!(en_app.localized_name, None);
        assert_eq!(desktop_app_to_entry(&en_app, None).title, "Elisa");
        assert_eq!(en_app.comment, "Play music");

        // Non-English locales resolve exact match first, falling back to language tag.
        let de_locales = parse_desktop_locales(Some("de_DE.UTF-8"));
        assert_eq!(de_locales, vec!["de_DE".to_string(), "de".to_string()]);
        let de_app = parse_desktop_file(&desktop, &de_locales).expect("de app");
        assert_eq!(de_app.localized_name.as_deref(), Some("Elisa Musikspieler"));
        assert_eq!(
            desktop_app_to_entry(&de_app, None).title,
            "Elisa Musikspieler"
        );
        assert_eq!(de_app.comment, "Musik abspielen");
        let _ = fs::remove_dir_all(root);
    }
}
