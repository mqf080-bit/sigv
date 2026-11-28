//! `sigv-launcher` — 640px Two-Line Command Deck (`SURFACES.md §1.6`).
//!
//! Features:
//! - 4 Pivot modes (`Apps`, `Commands`, `Calculator`, `Files`) via `Tab` or `>` / `=` prefix
//! - Native Fcitx5 Chinese IME (`zwp_text_input_v3` preedit underline + caret cursor rect)
//! - Non-blinking static `2px sig-vivid` Signal Blade caret (strict Zero-Idle!)
//! - `.desktop` scanner indexing English + `Name[zh_CN]` + `Exec` + `Keywords`
//! - Safe recursive-descent arithmetic calculator (zero shell eval)

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use sigv_chroma::{ChromaMaterial, ChromaScheme, PolarityTokens, Rgba8};
use sigv_config::{Material, Polarity, SigvConfig};
use sigv_motion::MotionSpec;
use sigv_render::SurfaceId;
use sigv_render::atlas::FontRole;
use sigv_render::layout::{
    Element, WidgetId, blade_h, blade_v, col, row, spacer, square, svg_icon, text,
};
use sigv_render::text_input::{PendingImeUpdate, TextInputState};
use sigv_render::wayland::{
    CurtainEdge, LogicalMotionTransform, OverlayAnchor, OverlayLayer, OverlaySpec, ShellKeyEvent,
};

const LAUNCHER_W: u32 = 640;
/// Fixed launcher height across all 4 tabs so the top pivot/input header stays locked on screen
/// and switching tabs or typing never triggers a Wayland/wgpu swapchain resize.
const LAUNCHER_H: u32 = 468;

const ICON_SEARCH_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="2.5" y="2.5" width="8.5" height="8.5"/>
  <line x1="11" y1="11" x2="14" y2="14"/>
</svg>"##;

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
            Self::Apps => "Apps",
            Self::Commands => "Commands",
            Self::Calculator => "Calculator",
            Self::Files => "Files",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DesktopApp {
    pub name: String,
    pub zh_name: Option<String>,
    pub comment: String,
    pub exec: String,
    pub keywords: String,
}

#[derive(Debug, Clone)]
pub enum LauncherAction {
    SpawnDesktop(String),
    NiriRawAction(serde_json::Value),
    TogglePolarity,
    ToggleMaterial,
    SetBarEdge(String),
    ReloadConfig,
    None,
}

#[derive(Debug, Clone)]
struct LauncherEntry {
    badge: String,
    title: String,
    subtitle: String,
    hint: String,
    action: LauncherAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LauncherPhase {
    Closed,
    Entering,
    Open,
    Exiting,
}

pub struct LauncherController {
    phase: LauncherPhase,
    phase_started: Instant,
    mode: LauncherMode,
    input: TextInputState,
    selected: usize,
    apps_loaded: bool,
    apps: Vec<DesktopApp>,
    cached_entries: Vec<LauncherEntry>,
}

impl Default for LauncherController {
    fn default() -> Self {
        Self {
            phase: LauncherPhase::Closed,
            phase_started: Instant::now(),
            mode: LauncherMode::Apps,
            input: TextInputState::new(),
            selected: 0,
            apps_loaded: false,
            apps: Vec::new(),
            cached_entries: Vec::new(),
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

    pub fn toggle(&mut self, motion: MotionSpec, now: Instant) {
        if self.is_open_or_entering() {
            self.close(motion, now);
        } else {
            self.open(motion, now);
        }
    }

    pub fn open(&mut self, motion: MotionSpec, now: Instant) {
        if !self.apps_loaded {
            self.apps = scan_desktop_entries();
            self.apps_loaded = true;
        }
        self.input.clear();
        self.mode = LauncherMode::Apps;
        self.selected = 0;
        self.refresh_entries();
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
        self.phase = if motion.exit_ms == 0 {
            LauncherPhase::Closed
        } else {
            LauncherPhase::Exiting
        };
        self.phase_started = now;
    }

    pub fn is_animating(&self, motion: MotionSpec, now: Instant) -> bool {
        match self.phase {
            LauncherPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            LauncherPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            _ => false,
        }
    }

    pub fn tick(&mut self, motion: MotionSpec, now: Instant) -> bool {
        match self.phase {
            LauncherPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = LauncherPhase::Open;
                    return true;
                }
            }
            LauncherPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = LauncherPhase::Closed;
                    return true;
                }
            }
            _ => {}
        }
        false
    }

    fn effective_mode(&self) -> LauncherMode {
        let q = self.input.text();
        if q.starts_with('>') {
            LauncherMode::Commands
        } else if q.starts_with('=') {
            LauncherMode::Calculator
        } else {
            self.mode
        }
    }

    fn effective_query(&self) -> &str {
        let q = self.input.text();
        q.strip_prefix('>')
            .or_else(|| q.strip_prefix('='))
            .unwrap_or(q)
            .trim()
    }

    fn compute_entries(&self) -> Vec<LauncherEntry> {
        let mode = self.effective_mode();
        let query = self.effective_query();

        match mode {
            LauncherMode::Apps => {
                if query.is_empty() {
                    return default_pinned_bento(&self.apps);
                }
                let q_low = query.to_ascii_lowercase();
                let mut scored: Vec<(i32, &DesktopApp)> = self
                    .apps
                    .iter()
                    .filter_map(|app| {
                        let score = score_app(app, &q_low, query);
                        (score > 0).then_some((score, app))
                    })
                    .collect();
                scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
                scored
                    .into_iter()
                    .take(6)
                    .map(|(_, app)| {
                        let title = match &app.zh_name {
                            Some(zh) if zh != &app.name => format!("{} ({})", app.name, zh),
                            _ => app.name.clone(),
                        };
                        LauncherEntry {
                            badge: app_monogram(&app.name),
                            title,
                            subtitle: if app.comment.is_empty() {
                                app.exec.clone()
                            } else {
                                app.comment.clone()
                            },
                            hint: "↵ Open".into(),
                            action: LauncherAction::SpawnDesktop(app.exec.clone()),
                        }
                    })
                    .collect()
            }
            LauncherMode::Commands => {
                let all = builtin_commands();
                if query.is_empty() {
                    return all.into_iter().take(6).collect();
                }
                let q_low = query.to_ascii_lowercase();
                all.into_iter()
                    .filter(|c| {
                        c.title.to_ascii_lowercase().contains(&q_low)
                            || c.subtitle.to_ascii_lowercase().contains(&q_low)
                    })
                    .take(6)
                    .collect()
            }
            LauncherMode::Calculator => {
                if query.is_empty() {
                    return vec![LauncherEntry {
                        badge: "=".into(),
                        title: "Type an expression (e.g. (1920 * 1.25) / 2)".into(),
                        subtitle: "Supports + - * / % ^ parentheses, pi, e".into(),
                        hint: "CALC".into(),
                        action: LauncherAction::None,
                    }];
                }
                match eval_math(query) {
                    Ok(val) => {
                        let formatted = format_number(val);
                        let hex_note = if val.fract().abs() < 1e-9 && val >= 0.0 && val <= u64::MAX as f64 {
                            format!("HEX 0x{:X} · EXACT", val as u64)
                        } else {
                            "IEEE-754 F64".into()
                        };
                        vec![LauncherEntry {
                            badge: "=".into(),
                            title: formatted,
                            subtitle: format!("{query}  ·  {hex_note}"),
                            hint: "RESULT".into(),
                            action: LauncherAction::None,
                        }]
                    }
                    Err(msg) => vec![LauncherEntry {
                        badge: "!".into(),
                        title: msg,
                        subtitle: query.to_string(),
                        hint: "SYNTAX".into(),
                        action: LauncherAction::None,
                    }],
                }
            }
            LauncherMode::Files => {
                let home = std::env::var("HOME").unwrap_or_else(|_| "/home".into());
                let mut entries = Vec::new();
                if let Ok(rd) = fs::read_dir(&home) {
                    let q_low = query.to_ascii_lowercase();
                    let mut paths: Vec<PathBuf> = rd
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| {
                            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                            !name.starts_with('.')
                                && (q_low.is_empty() || name.to_ascii_lowercase().contains(&q_low))
                        })
                        .collect();
                    paths.sort();
                    for p in paths.into_iter().take(6) {
                        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
                        let is_dir = p.is_dir();
                        entries.push(LauncherEntry {
                            badge: if is_dir { "DR".into() } else { "FL".into() },
                            title: name,
                            subtitle: p.display().to_string(),
                            hint: "xdg-open".into(),
                            action: LauncherAction::SpawnDesktop(format!(
                                "xdg-open \"{}\"",
                                p.display()
                            )),
                        });
                    }
                }
                entries
            }
        }
    }

    fn refresh_entries(&mut self) {
        self.cached_entries = self.compute_entries();
        if self.cached_entries.is_empty() {
            self.selected = 0;
        } else if self.selected >= self.cached_entries.len() {
            self.selected = self.cached_entries.len() - 1;
        }
    }

    pub fn on_ime_done(&mut self, pending: PendingImeUpdate) -> bool {
        if !self.is_open_or_entering() {
            return false;
        }
        let changed = self.input.apply_ime_done(pending);
        if changed {
            self.selected = 0;
            self.refresh_entries();
        }
        changed
    }

    pub fn set_tab(&mut self, idx: u8) -> bool {
        self.mode = LauncherMode::from_idx(idx);
        self.selected = 0;
        self.refresh_entries();
        true
    }

    pub fn activate_index(&mut self, idx: usize, motion: MotionSpec, now: Instant) -> LauncherAction {
        if let Some(entry) = self.cached_entries.get(idx) {
            let action = entry.action.clone();
            if !matches!(action, LauncherAction::None) {
                self.close(motion, now);
            }
            action
        } else {
            LauncherAction::None
        }
    }

    /// Handle keyboard events when `sigv-launcher` has exclusive Wayland focus.
    /// Returns `(needs_redraw, optional_action)`.
    pub fn on_key(
        &mut self,
        event: ShellKeyEvent,
        motion: MotionSpec,
        now: Instant,
    ) -> (bool, Option<LauncherAction>) {
        if !self.is_open_or_entering() {
            return (false, None);
        }

        // Protect active Fcitx5 preedit from accidental Launcher navigation/launch!
        let preedit_active = self.input.has_active_preedit();
        let sym = event.keysym.raw();

        // Keysym constants from xkbcommon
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
                let act = self.activate_index(self.selected, motion, now);
                return (true, Some(act));
            }
            KEY_TAB if !preedit_active => {
                let next = ((self.mode as u8) + if event.shift { 3 } else { 1 }) % 4;
                self.mode = LauncherMode::from_idx(next);
                self.selected = 0;
                self.refresh_entries();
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
                    return (true, None);
                }
            }
            KEY_DOWN if !preedit_active => {
                let len = self.cached_entries.len();
                if len > 0 {
                    self.selected = (self.selected + 1) % len;
                    return (true, None);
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
                    self.refresh_entries();
                }
                return (changed, None);
            }
            KEY_DELETE if !preedit_active => {
                let changed = self.input.delete_forward();
                if changed {
                    self.selected = 0;
                    self.refresh_entries();
                }
                return (changed, None);
            }
            KEY_LEFT if !preedit_active => return (self.input.move_left(), None),
            KEY_RIGHT if !preedit_active => return (self.input.move_right(), None),
            KEY_HOME if !preedit_active => return (self.input.move_home(), None),
            KEY_END if !preedit_active => return (self.input.move_end(), None),
            _ => {}
        }

        if event.ctrl && !preedit_active {
            match event.utf8.as_deref() {
                Some("u") | Some("U") | Some("\u{15}") => {
                    let c = self.input.clear_to_start();
                    if c {
                        self.selected = 0;
                        self.refresh_entries();
                    }
                    return (c, None);
                }
                Some("w") | Some("W") | Some("\u{17}") => {
                    let c = self.input.delete_word_backward();
                    if c {
                        self.selected = 0;
                        self.refresh_entries();
                    }
                    return (c, None);
                }
                _ => return (false, None),
            }
        }

        // Normal printable UTF-8 character input (falls back to keysym char if xkb_compose yields None)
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
            self.input.insert_text(&utf8);
            self.selected = 0;
            self.refresh_entries();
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
                    let t = (now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 / dur)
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
                    let t = (now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 / dur)
                        .clamp(0.0, 1.0);
                    1.0 - motion.exit_curve.sample(t)
                }
            }
            LauncherPhase::Closed => 0.0,
        };

        // Approximate logical caret X for Fcitx5 candidate popup positioning right below input text
        let disp = self.input.display_string();
        let approx_text_w = (disp.chars().count() as i32 * 13).min(520);
        let ime_rect = (48 + approx_text_w, 52, 2, 26);

        let shift_px = (motion.shift_px * 0.65).round();
        Some(OverlaySpec {
            id: SurfaceId::Launcher,
            layer: OverlayLayer::Overlay,
            anchor: OverlayAnchor::TopCenter,
            margin: (148, 0, 0, 0),
            width: LAUNCHER_W,
            height: LAUNCHER_H,
            keyboard_exclusive: self.is_open_or_entering(),
            blur_enabled: config.theme.material == Material::Blur,
            blur_rects: Vec::new(),
            input_rects: Vec::new(),
            animating: self.is_animating(motion, now),
            relayout_while_animating: false,
            transform: LogicalMotionTransform {
                offset_x: 0.0,
                offset_y: -shift_px * (1.0 - progress),
                curtain_edge: CurtainEdge::Top,
                clip_open: progress,
                opacity: 1.0,
            },
            ime_cursor_rect: Some(ime_rect),
        })
    }

    pub fn build_element(
        &self,
        config: &SigvConfig,
        tokens: &PolarityTokens,
        logical_w: f32,
        logical_h: f32,
    ) -> Element {
        let dark = config.theme.polarity == Polarity::Dark;
        let material = match config.theme.material {
            Material::Blur => ChromaMaterial::Blur,
            Material::Matte => ChromaMaterial::Matte,
        };
        let palette = tokens.to_palette(ChromaScheme::Vivid, material);
        let tint = if dark {
            tokens.sig_soft.with_alpha_f32(0.095)
        } else {
            tokens.sig_soft.with_alpha_f32(0.66)
        };
        let elev_sub = if dark {
            Rgba8::rgba(255, 255, 255, 12)
        } else {
            Rgba8::rgba(12, 16, 24, 12)
        };
        let zone_deep = if dark {
            Rgba8::rgba(0, 0, 0, 72)
        } else {
            Rgba8::rgba(12, 16, 24, 16)
        };
        let hair_soft = if dark {
            Rgba8::rgba(255, 255, 255, 18)
        } else {
            Rgba8::rgba(12, 16, 22, 22)
        };

        let active_mode = self.effective_mode();
        let entries = &self.cached_entries;

        // 1. Top Mode Pivot Bar (Apps / Commands / Calculator / Files)
        let mut pivot = row()
            .full_w()
            .h(38.0)
            .px(16.0)
            .gap(18.0)
            .align_stretch()
            .border_bottom(1.0, hair_soft);

        for m in LauncherMode::ALL {
            let is_cur = m == active_mode;
            let mut tab = row()
                .h(38.0)
                .px(4.0)
                .align_center()
                .hover_bg(elev_sub)
                .id(WidgetId::LauncherTab(m as u8))
                .child(text(
                    m.label(),
                    if is_cur { FontRole::SansMedium } else { FontRole::SansRegular },
                    12.0,
                    if is_cur { tokens.text_primary } else { tokens.text_muted },
                ));
            if is_cur {
                tab = tab.border_bottom(2.0, tokens.sig_vivid);
            }
            pivot = pivot.child(tab);
        }
        pivot = pivot.child(spacer()).child(
            row().align_center().child(text(
                "TAB",
                FontRole::Mono,
                10.0,
                tokens.text_muted,
            )),
        );

        // 2. Wide Input Row with Preedit underline + Static 2px Signal Blade Caret (Zero-Idle!)
        let (before, preedit_opt, after) = self.input.display_parts();
        let is_empty = before.is_empty() && preedit_opt.is_none() && after.is_empty();

        let mut text_line = row().align_center().grow(1.0).clip();
        if is_empty {
            text_line = text_line.children([
                blade_v(22.0, tokens.sig_vivid),
                row().w(6.0),
                text(
                    "Search apps, > commands, = calculate…",
                    FontRole::SansLight,
                    20.0,
                    tokens.text_muted,
                ),
            ]);
        } else {
            if !before.is_empty() {
                text_line = text_line.child(text(
                    before,
                    FontRole::SansLight,
                    21.0,
                    tokens.text_primary,
                ));
            }
            if let Some(pre) = preedit_opt {
                // Fcitx5 uncommitted Pinyin preedit underlined with 1px sig-secondary
                text_line = text_line.child(
                    col()
                        .child(text(pre, FontRole::SansRegular, 21.0, tokens.sig_secondary))
                        .child(blade_h(16.0, tokens.sig_secondary)),
                );
            }
            // Static non-blinking 2px Signal Blade caret
            text_line = text_line.child(blade_v(22.0, tokens.sig_vivid));
            if !after.is_empty() {
                text_line = text_line.child(text(
                    after,
                    FontRole::SansLight,
                    21.0,
                    tokens.text_primary,
                ));
            }
        }

        let input_row = row()
            .full_w()
            .h(58.0)
            .px(18.0)
            .align_center()
            .gap(14.0)
            .border_bottom(1.0, hair_soft)
            .children([
                svg_icon("launcher-search", ICON_SEARCH_SVG, 16.0, tokens.sig_vivid),
                text_line,
            ]);

        // 3. Results Body (two-line 54px rows with flush-left 2px Signal Blade on selection)
        let mut body = col().full_w().py(6.0).grow(1.0);
        if entries.is_empty() {
            body = body.child(
                row()
                    .full_w()
                    .h(72.0)
                    .align_center()
                    .justify_center()
                    .child(text(
                        "No matching entries",
                        FontRole::Mono,
                        12.0,
                        tokens.text_muted,
                    )),
            );
        } else {
            let sel_clamped = self.selected.min(entries.len() - 1);
            for (idx, item) in entries.iter().enumerate() {
                let is_sel = idx == sel_clamped;
                let mut item_row = row()
                    .full_w()
                    .h(54.0)
                    .px(16.0)
                    .align_center()
                    .gap(12.0)
                    .hover_bg(elev_sub)
                    .id(WidgetId::LauncherItem(idx));
                if is_sel {
                    item_row = item_row.bg(tint).border_left(2.0, tokens.sig_vivid);
                }

                let badge_box = row()
                    .w(34.0)
                    .h(34.0)
                    .align_center()
                    .justify_center()
                    .bg(if is_sel { tokens.sig_vivid } else { elev_sub })
                    .shrink(0.0)
                    .child(text(
                        &item.badge,
                        FontRole::Mono,
                        11.0,
                        if is_sel {
                            tokens.on_vivid
                        } else {
                            tokens.text_secondary
                        },
                    ));

                let meta_col = col().grow(1.0).gap(2.0).clip().children([
                    text(&item.title, FontRole::SansMedium, 13.0, tokens.text_primary),
                    text(&item.subtitle, FontRole::SansRegular, 11.0, tokens.text_muted),
                ]);

                let hint_el = text(
                    &item.hint,
                    FontRole::Mono,
                    10.5,
                    if is_sel { tokens.sig_vivid } else { tokens.text_muted },
                );

                item_row = item_row.children([badge_box, meta_col, hint_el]);
                body = body.child(item_row);
            }
        }

        // 4. Bottom Shortcut Footer
        let footer = row()
            .full_w()
            .h(32.0)
            .px(16.0)
            .align_center()
            .gap(10.0)
            .bg(zone_deep)
            .border_top(1.0, hair_soft)
            .children([
                square(4.0, tokens.sig_vivid),
                text(
                    "↑↓ Select · ↵ Open · Tab Mode · Esc Close",
                    FontRole::Mono,
                    10.5,
                    tokens.text_muted,
                ),
                spacer(),
                text(
                    format!("{} MATCHES", entries.len()),
                    FontRole::Mono,
                    10.0,
                    tokens.text_secondary,
                ),
            ]);

        let mut root = col()
            .w(logical_w)
            .h(logical_h)
            .bg(palette.surface_base)
            .children([pivot, input_row, body, footer]);
        if config.theme.outline_1px {
            root = root.border_all(1.0, tokens.outline);
        }
        root
    }
}

/// Spawn a desktop application command detached from `sigv-daemon`.
pub fn spawn_detached_exec(raw_exec: &str) {
    // Strip standard freedesktop field codes (%u, %U, %f, %F, %i, %c, %k)
    let cleaned: Vec<&str> = raw_exec
        .split_whitespace()
        .filter(|tok| !matches!(*tok, "%u" | "%U" | "%f" | "%F" | "%i" | "%c" | "%k"))
        .collect();
    if cleaned.is_empty() {
        return;
    }
    let cmd_str = cleaned.join(" ");
    let _ = Command::new("sh")
        .arg("-c")
        .arg(format!("nohup {cmd_str} >/dev/null 2>&1 &"))
        .spawn();
}

/* ---------------------------------------------------------------- Desktop Scanner */

fn scan_desktop_entries() -> Vec<DesktopApp> {
    let mut dirs = vec![PathBuf::from("/usr/share/applications")];
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(PathBuf::from(home).join(".local/share/applications"));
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
            if let Some(app) = parse_desktop_file(&path) {
                out.push(app);
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out.dedup_by(|a, b| a.name == b.name);
    out
}

fn parse_desktop_file(path: &Path) -> Option<DesktopApp> {
    let raw = fs::read_to_string(path).ok()?;
    let mut in_main = false;
    let mut name = String::new();
    let mut zh_name = None;
    let mut comment = String::new();
    let mut exec = String::new();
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
            "Name[zh_CN]" | "Name[zh]" => zh_name = Some(v.to_string()),
            "Comment" => comment = v.to_string(),
            "Exec" => exec = v.to_string(),
            "Keywords" | "Keywords[zh_CN]" => {
                keywords.push(' ');
                keywords.push_str(v);
            }
            _ => {}
        }
    }

    if !is_app || no_display || name.is_empty() || exec.is_empty() {
        return None;
    }
    Some(DesktopApp {
        name,
        zh_name,
        comment,
        exec,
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
    if let Some(zh) = &app.zh_name
        && zh.contains(q_raw)
    {
        return 850;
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

fn app_monogram(name: &str) -> String {
    let mut chars = name.chars().filter(|c| c.is_alphanumeric());
    let first = chars.next().unwrap_or('S');
    let second = chars.next().unwrap_or('G');
    format!("{first}{second}").to_uppercase()
}

fn default_pinned_bento(apps: &[DesktopApp]) -> Vec<LauncherEntry> {
    let preferred = ["kitty", "alacritty", "konsole", "firefox", "chromium", "dolphin"];
    let mut picks = Vec::new();
    for needle in preferred {
        if let Some(app) = apps
            .iter()
            .find(|a| a.name.to_ascii_lowercase().contains(needle) || a.exec.contains(needle))
        {
            picks.push(LauncherEntry {
                badge: app_monogram(&app.name),
                title: app.name.clone(),
                subtitle: if app.comment.is_empty() {
                    app.exec.clone()
                } else {
                    app.comment.clone()
                },
                hint: "PINNED".into(),
                action: LauncherAction::SpawnDesktop(app.exec.clone()),
            });
        }
        if picks.len() >= 4 {
            break;
        }
    }
    if picks.is_empty() {
        picks.push(LauncherEntry {
            badge: "TM".into(),
            title: "Terminal".into(),
            subtitle: "Launch system terminal".into(),
            hint: "↵ Open".into(),
            action: LauncherAction::SpawnDesktop("konsole".into()),
        });
    }
    picks
}

fn builtin_commands() -> Vec<LauncherEntry> {
    vec![
        LauncherEntry {
            badge: "NR".into(),
            title: "Niri: Toggle Overview".into(),
            subtitle: "Zoom out all workspaces & scrolling columns".into(),
            hint: "NIRI IPC".into(),
            action: LauncherAction::NiriRawAction(serde_json::json!({"ToggleOverview": {}})),
        },
        LauncherEntry {
            badge: "NR".into(),
            title: "Niri: Maximize Column".into(),
            subtitle: "Toggle maximized width on active column".into(),
            hint: "NIRI IPC".into(),
            action: LauncherAction::NiriRawAction(serde_json::json!({"MaximizeColumn": {}})),
        },
        LauncherEntry {
            badge: "NR".into(),
            title: "Niri: Fullscreen Window".into(),
            subtitle: "Toggle fullscreen on focused window".into(),
            hint: "NIRI IPC".into(),
            action: LauncherAction::NiriRawAction(serde_json::json!({"FullscreenWindow": {}})),
        },
        LauncherEntry {
            badge: "SG".into(),
            title: "SIGV: Toggle Dark / Light Polarity".into(),
            subtitle: "Instant zero-decode dual polarity switch".into(),
            hint: "THEME".into(),
            action: LauncherAction::TogglePolarity,
        },
        LauncherEntry {
            badge: "SG".into(),
            title: "SIGV: Toggle Frosted Blur / Matte Solid".into(),
            subtitle: "Switch Niri ext-background-effect-v1 blur".into(),
            hint: "MATERIAL".into(),
            action: LauncherAction::ToggleMaterial,
        },
        LauncherEntry {
            badge: "SG".into(),
            title: "SIGV: Bar Edge -> Left 48px".into(),
            subtitle: "Mirror sigv-bar to left vertical rail".into(),
            hint: "EDGE".into(),
            action: LauncherAction::SetBarEdge("left".into()),
        },
        LauncherEntry {
            badge: "SG".into(),
            title: "SIGV: Bar Edge -> Bottom 38px".into(),
            subtitle: "Restore default bottom 38px bar".into(),
            hint: "EDGE".into(),
            action: LauncherAction::SetBarEdge("bottom".into()),
        },
        LauncherEntry {
            badge: "SG".into(),
            title: "SIGV: Reload Configuration".into(),
            subtitle: "Reload all modular TOML files".into(),
            hint: "CONFIG".into(),
            action: LauncherAction::ReloadConfig,
        },
    ]
}

/* ---------------------------------------------------------------- Safe Recursive Calculator */

/// Evaluate basic arithmetic safely without `eval` or shell invocation.
pub fn eval_math(expr: &str) -> Result<f64, String> {
    let mut parser = MathParser::new(expr);
    let val = parser.parse_expr()?;
    parser.skip_ws();
    if !parser.is_eof() {
        return Err(format!("Unexpected character '{}'", parser.peek().unwrap_or('?')));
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

        // Constants `pi` / `e`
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

    #[test]
    fn recursive_calculator_evaluates_safely() {
        assert_eq!(eval_math("(1920 * 1.25) / 2").unwrap(), 1200.0);
        assert_eq!(eval_math("2 ^ 10 - 24").unwrap(), 1000.0);
        assert!(eval_math("10 / 0").is_err());
        assert!(eval_math("((1+2)").is_err());
    }
}
