//! Corner-staggered v2.0 Desktop Widgets (`SURFACES_V2.md §3`) & extensible
//! Python-helper `sigv-widget-*` Wayland Layer-Shell Host.
//!
//! Built-in v2.0 desktop widgets (mounted on `OverlayLayer::Bottom` so they sit strictly above
//! `Layer::Background` wallpaper and strictly below all tiled/floating Niri windows):
//! - `sigv-widget-clock`  (Top-Left):     Poster Clock (`display_font`) & Solar Daylight Rail
//! - `sigv-widget-agenda` (Top-Right):    Minimal `.ics` Agenda & 3-column CPU/MEM/BAT footer
//! - `sigv-widget-media`  (Bottom-Right): Pixel-Aperture Album Frame (Per-Track Album Chroma)
//!
//! Supports all 3 surface styles (`wireframe` default w/ adaptive contrast backing, `frosted`,
//! `matte`), Zero-Idle occlusion auto-sleep (`opacity: 0.42` + `OCCLUDED · SLEEP` only while
//! covered), and full backwards compatibility with Python helper widgets (`widget:lyrics`, etc.).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use chrono::{Datelike, Local, Timelike};
use serde::Deserialize;
use sigv_chroma::{PolarityTokens, Rgba8};
use sigv_config::{Material, Polarity, SigvConfig, StandaloneWidgetConfig, WidgetStyle};
use sigv_motion::MotionSpec;
use sigv_render::atlas::{DisplayFontPreset, FontRole};
use sigv_render::kit::{
    apply_surface_chrome, crosshair_7px, pixel_aperture_artwork, push_corner_ticks,
};
use sigv_render::layout::{
    Element, PaintCmd, WidgetId, canvas, col, row, spacer, square, svg_icon, text, text_lh,
};
use sigv_render::tokens::{V2Metrics, V2Tokens};
use sigv_render::wayland::{
    CurtainEdge, LogicalMotionTransform, OverlayAnchor, OverlayLayer, OverlaySpec,
};
use sigv_render::{LogicalRect, PhysicalRect, SurfaceId, snap_hairline_px};
use sigv_sys::proc_metrics::TelemetrySnapshot;
use sigv_sys::{PlaybackStatus, SystemSnapshot};

use crate::inbox::{AgendaEvent, WeatherData};
use crate::weather_icons;

const OCCLUSION_TRANSITION_MS: f32 = 180.0;
const OCCLUDED_OPACITY: f32 = 0.42;

const ICON_PREV_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff">
  <rect x="2.5" y="3" width="2" height="10"/>
  <polygon points="13,3 5.5,8 13,13"/>
</svg>"##;

const ICON_NEXT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff">
  <rect x="11.5" y="3" width="2" height="10"/>
  <polygon points="3,3 10.5,8 3,13"/>
</svg>"##;

const ICON_PLAY_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff">
  <polygon points="4,2.5 13.5,8 4,13.5"/>
</svg>"##;

const ICON_PAUSE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff">
  <rect x="3.5" y="2.5" width="3" height="11"/>
  <rect x="9.5" y="2.5" width="3" height="11"/>
</svg>"##;

/// Built-in v2 corner-staggered desktop widget identities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BuiltinKind {
    Clock,
    Agenda,
    Media,
}

impl BuiltinKind {
    fn from_id(id: &str) -> Option<Self> {
        match id {
            "clock" => Some(Self::Clock),
            "agenda" => Some(Self::Agenda),
            "media" => Some(Self::Media),
            _ => None,
        }
    }

    fn geometry(self, compact: bool) -> (OverlayAnchor, (i32, i32, i32, i32), u32, u32) {
        // Safe playfield (`18 22 66 22` + `6px` inset; `exclusive_zone = 0` already clears the
        // floating bar's reserved zone on Bottom, Top, and Left edges cleanly).
        match self {
            Self::Clock => (
                OverlayAnchor::TopLeft,
                (24, 0, 0, 28),
                if compact { 292 } else { 326 },
                if compact { 202 } else { 222 },
            ),
            Self::Agenda => (
                OverlayAnchor::TopRight,
                (24, 28, 0, 0),
                if compact { 274 } else { 304 },
                if compact { 206 } else { 218 },
            ),
            Self::Media => (
                OverlayAnchor::BottomRight,
                (0, 28, 24, 0),
                if compact { 274 } else { 304 },
                if compact { 252 } else { 276 },
            ),
        }
    }
}

/// Live data snapshot passed to built-in v2 desktop widget builders.
pub struct WidgetRenderContext<'a> {
    pub config: &'a SigvConfig,
    pub tokens: &'a PolarityTokens,
    pub album_tokens: &'a PolarityTokens,
    pub album_art: Option<(String, u32, u32, Arc<Vec<u8>>)>,
    pub seek_frac: f32,
    pub sys: &'a SystemSnapshot,
    pub telemetry: &'a TelemetrySnapshot,
    pub weather: WeatherData,
    pub agenda: &'a [AgendaEvent],
    pub wallpaper_mean_y: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WidgetActionSpec {
    pub id: String,
    pub label: String,
}

/// Declarative JSON payload pushed by any standalone Python widget over `widgets.sock`.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct WidgetCardPayload {
    pub title: String,
    pub subtitle: String,
    pub lines: Vec<String>,
    pub badge: String,
    pub progress: Option<f32>,
    pub accent: String,
    pub actions: Vec<WidgetActionSpec>,
    pub anchor: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub margin: Option<[i32; 4]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WidgetPhase {
    Closed,
    Entering,
    Open,
    Exiting,
}

#[derive(Debug)]
struct WidgetSurfaceState {
    id: String,
    builtin: Option<BuiltinKind>,
    helper_id: Option<String>,
    phase: WidgetPhase,
    phase_started: Instant,
    payload: WidgetCardPayload,
    layer: OverlayLayer,
    anchor: OverlayAnchor,
    margin: (i32, i32, i32, i32),
    width: u32,
    height: u32,
    occluded_auto_sleep: bool,
    currently_occluded: bool,
    occlusion_changed_at: Instant,
    occlusion_from_opacity: f32,
}

impl WidgetSurfaceState {
    fn new_builtin(kind: BuiltinKind, compact: bool, auto_sleep: bool) -> Self {
        let now = Instant::now();
        let (anchor, margin, width, height) = kind.geometry(compact);
        let id = match kind {
            BuiltinKind::Clock => "clock",
            BuiltinKind::Agenda => "agenda",
            BuiltinKind::Media => "media",
        };
        Self {
            id: id.to_string(),
            builtin: Some(kind),
            helper_id: None,
            phase: WidgetPhase::Closed,
            phase_started: now,
            payload: WidgetCardPayload::default(),
            layer: OverlayLayer::Bottom,
            anchor,
            margin,
            width,
            height,
            occluded_auto_sleep: auto_sleep,
            currently_occluded: false,
            occlusion_changed_at: now,
            occlusion_from_opacity: 1.0,
        }
    }

    fn from_defaults(id: String, cfg: Option<&StandaloneWidgetConfig>, compact: bool) -> Self {
        if let Some(kind) = BuiltinKind::from_id(&id) {
            let auto_sleep = cfg.is_none_or(|c| c.occluded_auto_sleep);
            return Self::new_builtin(kind, compact, auto_sleep);
        }
        let now = Instant::now();
        let (layer, anchor, margin, width, height, auto_sleep) = if let Some(c) = cfg {
            (
                parse_layer(&c.layer),
                parse_anchor(&c.anchor),
                (c.margin[0], c.margin[1], c.margin[2], c.margin[3]),
                c.width.clamp(180, 520),
                c.height.clamp(72, 360),
                c.occluded_auto_sleep,
            )
        } else {
            (
                OverlayLayer::Bottom,
                OverlayAnchor::BottomLeft,
                (20, 20, 24, 20),
                312,
                126,
                true,
            )
        };
        Self {
            id: id.clone(),
            builtin: None,
            helper_id: None,
            phase: WidgetPhase::Closed,
            phase_started: now,
            payload: WidgetCardPayload {
                title: id.to_uppercase(),
                subtitle: "Waiting for helper data…".into(),
                ..Default::default()
            },
            layer,
            anchor,
            margin,
            width,
            height,
            occluded_auto_sleep: auto_sleep,
            currently_occluded: false,
            occlusion_changed_at: now,
            occlusion_from_opacity: 1.0,
        }
    }

    fn is_mapped(&self) -> bool {
        self.phase != WidgetPhase::Closed
    }

    fn is_open_or_entering(&self) -> bool {
        matches!(self.phase, WidgetPhase::Open | WidgetPhase::Entering)
    }

    fn open(&mut self, motion: MotionSpec, now: Instant) {
        self.phase = if motion.enter_ms == 0 {
            WidgetPhase::Open
        } else {
            WidgetPhase::Entering
        };
        self.phase_started = now;
    }

    fn open_instant(&mut self, now: Instant) {
        self.phase = WidgetPhase::Open;
        self.phase_started = now;
    }

    fn close(&mut self, motion: MotionSpec, now: Instant) {
        if self.phase == WidgetPhase::Closed {
            return;
        }
        self.phase = if motion.exit_ms == 0 {
            WidgetPhase::Closed
        } else {
            WidgetPhase::Exiting
        };
        self.phase_started = now;
    }

    fn set_occluded(&mut self, occluded: bool, now: Instant) {
        if self.currently_occluded == occluded {
            return;
        }
        let cur = self.current_opacity(MotionSpec::default(), now);
        self.occlusion_from_opacity = cur;
        self.currently_occluded = occluded;
        self.occlusion_changed_at = now;
    }

    fn target_opacity(&self) -> f32 {
        if self.currently_occluded {
            OCCLUDED_OPACITY
        } else {
            1.0
        }
    }

    fn current_opacity(&self, motion: MotionSpec, now: Instant) -> f32 {
        let target = self.target_opacity();
        let dur = motion.scaled_ms(OCCLUSION_TRANSITION_MS as u32);
        if dur <= 1.0 || (self.occlusion_from_opacity - target).abs() < 0.002 {
            return target;
        }
        let elapsed = now
            .saturating_duration_since(self.occlusion_changed_at)
            .as_secs_f32()
            * 1000.0;
        if elapsed >= dur {
            target
        } else {
            let t = motion.enter_curve.sample((elapsed / dur).clamp(0.0, 1.0));
            self.occlusion_from_opacity + (target - self.occlusion_from_opacity) * t
        }
    }

    fn is_occlusion_animating(&self, motion: MotionSpec, now: Instant) -> bool {
        let target = self.target_opacity();
        let dur = motion.scaled_ms(OCCLUSION_TRANSITION_MS as u32);
        if dur <= 1.0 || (self.occlusion_from_opacity - target).abs() < 0.002 {
            return false;
        }
        now.saturating_duration_since(self.occlusion_changed_at)
            .as_secs_f32()
            * 1000.0
            < dur
    }

    fn is_animating(&self, motion: MotionSpec, now: Instant) -> bool {
        let phase_anim = match self.phase {
            WidgetPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                now.saturating_duration_since(self.phase_started)
                    .as_secs_f32()
                    * 1000.0
                    < dur
            }
            WidgetPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                now.saturating_duration_since(self.phase_started)
                    .as_secs_f32()
                    * 1000.0
                    < dur
            }
            _ => false,
        };
        phase_anim || (self.is_mapped() && self.is_occlusion_animating(motion, now))
    }

    fn tick(&mut self, motion: MotionSpec, now: Instant) -> bool {
        let mut changed = false;
        match self.phase {
            WidgetPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if now
                    .saturating_duration_since(self.phase_started)
                    .as_secs_f32()
                    * 1000.0
                    >= dur
                {
                    self.phase = WidgetPhase::Open;
                    changed = true;
                }
            }
            WidgetPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                if now
                    .saturating_duration_since(self.phase_started)
                    .as_secs_f32()
                    * 1000.0
                    >= dur
                {
                    self.phase = WidgetPhase::Closed;
                    changed = true;
                }
            }
            _ => {}
        }
        if self.is_mapped() && !self.is_occlusion_animating(motion, now) {
            let target = self.target_opacity();
            if (self.occlusion_from_opacity - target).abs() >= 0.002 {
                self.occlusion_from_opacity = target;
                changed = true;
            }
        }
        changed
    }
}

/// Manages both built-in v2 corner-staggered desktop widgets (`clock`, `agenda`, `media`)
/// and dynamic Python-helper standalone `sigv-widget-*` surfaces.
#[derive(Debug)]
pub struct WidgetHostController {
    widgets: BTreeMap<String, WidgetSurfaceState>,
    output_logical_w: u32,
}

impl Default for WidgetHostController {
    fn default() -> Self {
        Self {
            widgets: BTreeMap::new(),
            output_logical_w: 1920,
        }
    }
}

impl WidgetHostController {
    fn is_compact(&self) -> bool {
        self.output_logical_w <= 1360
    }

    /// Update active output logical width for responsive v2 widget sizing (`1920` vs `<=1360`).
    pub fn set_output_logical_width(&mut self, logical_w: u32) {
        if logical_w == 0 || logical_w == self.output_logical_w {
            return;
        }
        self.output_logical_w = logical_w;
        let compact = self.is_compact();
        for w in self.widgets.values_mut() {
            if let Some(kind) = w.builtin {
                let (anchor, margin, width, height) = kind.geometry(compact);
                w.anchor = anchor;
                w.margin = margin;
                w.width = width;
                w.height = height;
            }
        }
    }

    /// Ensure built-in v2 desktop widgets and configured standalone helper widgets match `config`.
    pub fn sync_from_config(&mut self, config: &SigvConfig, motion: MotionSpec, now: Instant) {
        let compact = self.is_compact();
        let auto_sleep = config.widgets.occluded_auto_sleep;

        // 1) Built-in corner-staggered v2 desktop widgets (instant open on startup -> Zero-Idle!).
        for (kind, enabled) in [
            (BuiltinKind::Clock, config.widgets.builtin_clock),
            (BuiltinKind::Agenda, config.widgets.builtin_agenda),
            (BuiltinKind::Media, config.widgets.builtin_media),
        ] {
            let id = match kind {
                BuiltinKind::Clock => "clock",
                BuiltinKind::Agenda => "agenda",
                BuiltinKind::Media => "media",
            };
            let entry = self
                .widgets
                .entry(id.to_string())
                .or_insert_with(|| WidgetSurfaceState::new_builtin(kind, compact, auto_sleep));
            let (anchor, margin, width, height) = kind.geometry(compact);
            entry.anchor = anchor;
            entry.margin = margin;
            entry.width = width;
            entry.height = height;
            entry.occluded_auto_sleep = auto_sleep;
            if enabled && !entry.is_mapped() {
                entry.open_instant(now);
            } else if !enabled && entry.is_open_or_entering() {
                entry.close(motion, now);
            }
        }

        // 2) User-configured Python helper standalone widgets.
        for item in &config.widgets.standalone {
            let entry = self
                .widgets
                .entry(item.id.clone())
                .or_insert_with(|| WidgetSurfaceState::from_defaults(item.id.clone(), Some(item), compact));
            entry.layer = parse_layer(&item.layer);
            entry.anchor = parse_anchor(&item.anchor);
            entry.margin = (
                item.margin[0],
                item.margin[1],
                item.margin[2],
                item.margin[3],
            );
            entry.width = item.width.clamp(180, 520);
            entry.height = item.height.clamp(72, 360);
            entry.occluded_auto_sleep =
                item.occluded_auto_sleep && config.widgets.occluded_auto_sleep;
            if item.enabled && !entry.is_mapped() {
                entry.open(motion, now);
            }
        }
    }

    /// Returns `true` when the Top-Right Agenda & Telemetry widget is mapped and NOT occluded.
    pub fn needs_live_telemetry(&self) -> bool {
        self.widgets
            .get("agenda")
            .is_some_and(|w| w.is_mapped() && !w.currently_occluded)
    }

    /// Returns `true` when any built-in widget that consumes `inbox.weather` or `inbox.agenda`
    /// is currently mapped and unobstructed on the desktop.
    pub fn needs_inbox_helpers(&self) -> bool {
        ["clock", "agenda"].iter().any(|id| {
            self.widgets
                .get(*id)
                .is_some_and(|w| w.is_mapped() && !w.currently_occluded)
        })
    }

    /// Register or update live data pushed by a Python helper bound to slot `widget:<id>`.
    pub fn update_from_helper(
        &mut self,
        widget_id: &str,
        helper_id: &str,
        raw_payload: &serde_json::Value,
        config: &SigvConfig,
    ) -> bool {
        let Ok(parsed) = serde_json::from_value::<WidgetCardPayload>(raw_payload.clone()) else {
            return false;
        };
        let cfg_entry = config
            .widgets
            .standalone
            .iter()
            .find(|w| w.id == widget_id);
        let compact = self.is_compact();
        let state = self
            .widgets
            .entry(widget_id.to_string())
            .or_insert_with(|| WidgetSurfaceState::from_defaults(widget_id.to_string(), cfg_entry, compact));
        state.helper_id = Some(helper_id.to_string());
        if let Some(a) = &parsed.anchor {
            state.anchor = parse_anchor(a);
        }
        if let Some(w) = parsed.width {
            state.width = w.clamp(180, 520);
        }
        if let Some(h) = parsed.height {
            state.height = h.clamp(72, 360);
        }
        if let Some(m) = parsed.margin {
            state.margin = (m[0], m[1], m[2], m[3]);
        }
        state.payload = parsed;
        true
    }

    /// Record a helper registration for `widget:<id>` so visibility events route cleanly.
    pub fn bind_helper(&mut self, widget_id: &str, helper_id: &str, config: &SigvConfig) {
        let cfg_entry = config
            .widgets
            .standalone
            .iter()
            .find(|w| w.id == widget_id);
        let compact = self.is_compact();
        let state = self
            .widgets
            .entry(widget_id.to_string())
            .or_insert_with(|| WidgetSurfaceState::from_defaults(widget_id.to_string(), cfg_entry, compact));
        state.helper_id = Some(helper_id.to_string());
    }

    pub fn helper_id_for_widget(&self, widget_id: &str) -> Option<String> {
        self.widgets
            .get(widget_id)
            .and_then(|w| w.helper_id.clone())
    }

    /// Toggle a standalone widget surface (`sigv toggle widget:<id>`).
    /// Returns `true` if now open/entering, `false` if exiting/closed.
    pub fn toggle(
        &mut self,
        widget_id: &str,
        config: &SigvConfig,
        motion: MotionSpec,
        now: Instant,
    ) -> bool {
        let cfg_entry = config
            .widgets
            .standalone
            .iter()
            .find(|w| w.id == widget_id);
        let compact = self.is_compact();
        let state = self
            .widgets
            .entry(widget_id.to_string())
            .or_insert_with(|| WidgetSurfaceState::from_defaults(widget_id.to_string(), cfg_entry, compact));
        if state.is_open_or_entering() {
            state.close(motion, now);
            false
        } else {
            state.open(motion, now);
            true
        }
    }

    pub fn close(&mut self, widget_id: &str, motion: MotionSpec, now: Instant) -> bool {
        if let Some(w) = self.widgets.get_mut(widget_id)
            && w.is_open_or_entering()
        {
            w.close(motion, now);
            return true;
        }
        false
    }

    /// Update workspace occlusion state for all widgets and return `(helper_id, visible, occluded)`
    /// visibility diffs that should be sent over `widgets.sock`.
    pub fn sync_occlusion(
        &mut self,
        focused_workspace_has_windows: bool,
    ) -> Vec<(String, bool, bool)> {
        let now = Instant::now();
        let mut updates = Vec::new();
        for w in self.widgets.values_mut() {
            let mapped = w.is_open_or_entering();
            let occluded = if !mapped {
                true
            } else {
                w.occluded_auto_sleep && focused_workspace_has_windows
            };
            if w.currently_occluded != occluded {
                w.set_occluded(occluded, now);
                if let Some(hid) = &w.helper_id {
                    updates.push((hid.clone(), mapped && !occluded, occluded));
                }
            }
        }
        updates
    }

    pub fn mapped_namespaces(&self) -> Vec<String> {
        self.widgets
            .values()
            .filter(|w| w.is_mapped())
            .map(|w| SurfaceId::Widget(w.id.clone()).layer_namespace())
            .collect()
    }

    pub fn active_widget_ids(&self) -> Vec<String> {
        self.widgets
            .values()
            .filter(|w| w.is_mapped())
            .map(|w| w.id.clone())
            .collect()
    }

    pub fn is_animating(&self, motion: MotionSpec, now: Instant) -> bool {
        self.widgets.values().any(|w| w.is_animating(motion, now))
    }

    pub fn tick(&mut self, motion: MotionSpec, now: Instant) -> bool {
        let mut changed = false;
        for w in self.widgets.values_mut() {
            changed |= w.tick(motion, now);
        }
        changed
    }

    pub fn overlay_specs(
        &self,
        config: &SigvConfig,
        media_active: bool,
        motion: MotionSpec,
        now: Instant,
    ) -> Vec<OverlaySpec> {
        let mut out = Vec::new();
        let blur_for_style = match config.widgets.style {
            WidgetStyle::Frosted => true,
            WidgetStyle::Wireframe | WidgetStyle::Matte => false,
        };
        for w in self.widgets.values() {
            if !w.is_mapped() {
                continue;
            }
            // Hide Pixel-Aperture Album Frame cleanly when no media player is active (zero empty card).
            if w.builtin == Some(BuiltinKind::Media) && !media_active {
                continue;
            }
            let progress = match w.phase {
                WidgetPhase::Entering => {
                    let dur = motion.scaled_ms(motion.enter_ms);
                    if dur <= 0.0 {
                        1.0
                    } else {
                        let t = (now
                            .saturating_duration_since(w.phase_started)
                            .as_secs_f32()
                            * 1000.0
                            / dur)
                            .clamp(0.0, 1.0);
                        motion.enter_curve.sample(t)
                    }
                }
                WidgetPhase::Open => 1.0,
                WidgetPhase::Exiting => {
                    let dur = motion.scaled_ms(motion.exit_ms);
                    if dur <= 0.0 {
                        0.0
                    } else {
                        let t = (now
                            .saturating_duration_since(w.phase_started)
                            .as_secs_f32()
                            * 1000.0
                            / dur)
                            .clamp(0.0, 1.0);
                        1.0 - motion.exit_curve.sample(t)
                    }
                }
                WidgetPhase::Closed => 0.0,
            };
            let rem = 1.0 - progress;
            let (curtain, shift_vec) = match w.anchor {
                OverlayAnchor::TopLeft | OverlayAnchor::TopRight | OverlayAnchor::TopCenter => {
                    (CurtainEdge::Top, (0.0, -1.0))
                }
                OverlayAnchor::LeftCenter => (CurtainEdge::Left, (-1.0, 0.0)),
                _ => (CurtainEdge::Bottom, (0.0, 1.0)),
            };
            let opacity = w.current_opacity(motion, now);
            out.push(OverlaySpec {
                id: SurfaceId::Widget(w.id.clone()),
                layer: w.layer,
                anchor: w.anchor,
                margin: w.margin,
                width: w.width,
                height: w.height,
                keyboard_exclusive: false,
                blur_enabled: if w.builtin.is_some() {
                    blur_for_style
                } else {
                    config.theme.material == Material::Blur
                },
                blur_rects: Vec::new(),
                input_rects: Vec::new(),
                animating: w.is_animating(motion, now),
                relayout_while_animating: false,
                transform: LogicalMotionTransform {
                    offset_x: shift_vec.0 * motion.shift_px * rem,
                    offset_y: shift_vec.1 * motion.shift_px * rem,
                    curtain_edge: curtain,
                    clip_open: progress,
                    opacity,
                },
                ime_cursor_rect: None,
            });
        }
        out
    }

    pub fn build_element(
        &self,
        widget_id: &str,
        ctx: &WidgetRenderContext<'_>,
        logical_w: f32,
        logical_h: f32,
    ) -> Option<Element> {
        let w = self.widgets.get(widget_id)?;
        match w.builtin {
            Some(BuiltinKind::Clock) => Some(build_poster_clock_widget(
                ctx,
                w.currently_occluded,
                logical_w,
                logical_h,
            )),
            Some(BuiltinKind::Agenda) => Some(build_agenda_telemetry_widget(
                ctx,
                w.currently_occluded,
                logical_w,
                logical_h,
            )),
            Some(BuiltinKind::Media) => Some(build_album_aperture_widget(
                ctx,
                w.currently_occluded,
                logical_w,
                logical_h,
            )),
            None => Some(build_helper_card_widget(
                w,
                ctx.config,
                ctx.tokens,
                logical_w,
                logical_h,
            )),
        }
    }
}

/* ---------------------------------------------------------------- Resolved Widget Palette */

struct WidgetPalette {
    bg: Rgba8,
    border: Rgba8,
    ink: Rgba8,
    ink_sub: Rgba8,
    ink_muted: Rgba8,
    hair: Rgba8,
    accent: Rgba8,
    secondary: Rgba8,
    tertiary: Rgba8,
    on_vivid: Rgba8,
    use_v2_chrome: Option<V2Tokens>,
}

fn resolve_widget_palette(
    config: &SigvConfig,
    tokens: &PolarityTokens,
    wallpaper_mean_y: f64,
    accent_override: Option<(&PolarityTokens,)>,
) -> WidgetPalette {
    let accent_tok = accent_override.map_or(tokens, |a| a.0);
    match config.widgets.style {
        WidgetStyle::Wireframe => {
            let is_light = config.theme.polarity == Polarity::Light;
            let (bg, ink, ink_sub, ink_muted, border, hair) = if is_light {
                // Airy translucent light paper backing matching Wireframe lightness while keeping dark ink readable.
                let alpha = if wallpaper_mean_y > 0.30 { 0.54 } else { 0.62 };
                (
                    tokens.surface_base.with_alpha_f32(alpha),
                    tokens.text_primary,
                    tokens.text_secondary,
                    tokens.text_muted,
                    Rgba8::rgb(14, 18, 26).with_alpha_f32(0.24),
                    Rgba8::rgb(14, 18, 26).with_alpha_f32(0.18),
                )
            } else {
                let alpha = if wallpaper_mean_y > 0.30 { 0.62 } else { 0.46 };
                (
                    Rgba8::rgb(8, 11, 16).with_alpha_f32(alpha),
                    Rgba8::rgb(0xf6, 0xf8, 0xfc),
                    Rgba8::rgb(0xf6, 0xf8, 0xfc).with_alpha_f32(0.78),
                    Rgba8::rgb(0xf6, 0xf8, 0xfc).with_alpha_f32(0.66),
                    Rgba8::rgb(255, 255, 255).with_alpha_f32(0.22),
                    Rgba8::rgb(255, 255, 255).with_alpha_f32(0.18),
                )
            };
            WidgetPalette {
                bg,
                border,
                ink,
                ink_sub,
                ink_muted,
                hair,
                accent: accent_tok.sig_vivid,
                secondary: accent_tok.sig_secondary,
                tertiary: tokens.sig_tertiary,
                on_vivid: accent_tok.on_vivid,
                use_v2_chrome: None,
            }
        }
        WidgetStyle::Frosted | WidgetStyle::Matte => {
            let mat = if config.widgets.style == WidgetStyle::Frosted {
                Material::Blur
            } else {
                Material::Matte
            };
            let v2 = V2Tokens::from_polarity(
                tokens,
                config.theme.polarity,
                mat,
                config.theme.grain_opacity,
            );
            WidgetPalette {
                bg: v2.surface_base,
                border: v2.outline,
                ink: v2.text_primary,
                ink_sub: v2.text_secondary,
                ink_muted: v2.text_muted,
                hair: v2.hair_soft,
                accent: accent_tok.sig_vivid,
                secondary: accent_tok.sig_secondary,
                tertiary: v2.sig_tertiary,
                on_vivid: accent_tok.on_vivid,
                use_v2_chrome: Some(v2),
            }
        }
    }
}

fn wrap_widget_shell(
    content: Element,
    pal: &WidgetPalette,
    logical_w: f32,
    logical_h: f32,
) -> Element {
    let base = content.w(logical_w).h(logical_h).clip();
    if let Some(v2) = pal.use_v2_chrome {
        let mut custom_v2 = v2;
        custom_v2.sig_vivid = pal.accent;
        apply_surface_chrome(base, &custom_v2, V2Metrics::CORNER_TICK_PX, true)
    } else {
        let tick_col = pal.accent.with_alpha_f32(0.76);
        base.bg(pal.bg)
            .border_all(1.0, pal.border)
            .fg_canvas(Arc::new(move |rect, scale, cmds| {
                let phys = rect.snap_physical(scale);
                push_corner_ticks(cmds, phys, scale, V2Metrics::CORNER_TICK_PX, tick_col);
            }))
    }
}

fn occluded_sleep_badge(tertiary: Rgba8) -> Element {
    row()
        .px(6.0)
        .py(1.0)
        .align_center()
        .gap(4.0)
        .border_all(1.0, tertiary)
        .shrink(0.0)
        .children([
            square(4.0, tertiary),
            text("OCCLUDED · SLEEP", FontRole::Mono, 8.5, tertiary),
        ])
}

/// Compute diurnal phase `(is_day, phase_progress)` from minutes-of-day (`0..1440`).
///
/// - Daytime (`sunrise <= now < sunset`): returns `(true, progress along sunrise -> sunset)`.
/// - Nighttime (`now >= sunset || now < sunrise`): returns `(false, progress along sunset -> next sunrise)`.
fn diurnal_phase(now_min: u32, sunrise_min: u32, sunset_min: u32) -> (bool, f32) {
    let sr = sunrise_min.min(1380);
    let ss = sunset_min.max(sr + 60).min(1439);
    if now_min >= sr && now_min < ss {
        let frac = ((now_min - sr) as f32 / (ss - sr).max(1) as f32).clamp(0.0, 1.0);
        (true, frac)
    } else {
        let night_total = (1440 - ss) + sr;
        let night_elapsed = if now_min >= ss {
            now_min - ss
        } else {
            (1440 - ss) + now_min
        };
        let frac = (night_elapsed as f32 / night_total.max(1) as f32).clamp(0.0, 1.0);
        (false, frac)
    }
}

/* ---------------------------------------------------------------- W1: Poster Clock & Solar/Night */

fn build_poster_clock_widget(
    ctx: &WidgetRenderContext<'_>,
    occluded: bool,
    logical_w: f32,
    logical_h: f32,
) -> Element {
    let pal = resolve_widget_palette(ctx.config, ctx.tokens, ctx.wallpaper_mean_y, None);
    let compact = logical_w <= 300.0;
    let now_dt = Local::now();
    let time_str = format!("{:02}:{:02}", now_dt.hour(), now_dt.minute());
    let weekday = match now_dt.weekday() {
        chrono::Weekday::Mon => "MON",
        chrono::Weekday::Tue => "TUE",
        chrono::Weekday::Wed => "WED",
        chrono::Weekday::Thu => "THU",
        chrono::Weekday::Fri => "FRI",
        chrono::Weekday::Sat => "SAT",
        chrono::Weekday::Sun => "SUN",
    };
    let month = match now_dt.month() {
        1 => "JAN",
        2 => "FEB",
        3 => "MAR",
        4 => "APR",
        5 => "MAY",
        6 => "JUN",
        7 => "JUL",
        8 => "AUG",
        9 => "SEP",
        10 => "OCT",
        11 => "NOV",
        _ => "DEC",
    };
    let date_str = format!("{weekday}, {month} {:02}", now_dt.day());
    let preset = DisplayFontPreset::parse_id(&ctx.config.theme.display_font);
    let now_min = now_dt.hour() * 60 + now_dt.minute();
    let (is_day, phase_frac) =
        diurnal_phase(now_min, ctx.weather.sunrise_min, ctx.weather.sunset_min);

    let kicker = if is_day {
        "LOCAL TIME // SOLAR"
    } else {
        "LOCAL TIME // NIGHT"
    };
    let phase_accent = if is_day { pal.accent } else { pal.secondary };

    let mut head = row().full_w().align_center().gap(8.0).children([
        text(kicker, FontRole::Mono, 9.5, pal.ink_muted),
        spacer(),
    ]);
    if occluded {
        head = head.child(occluded_sleep_badge(pal.tertiary));
    }
    head = head.child(crosshair_7px(phase_accent.with_alpha_f32(0.78)));

    let clock_sz = if compact { 58.0 } else { 68.0 };
    let clock_el = text_lh(
        time_str,
        preset.font_role(),
        clock_sz,
        clock_sz * 0.94,
        pal.ink,
    );

    let temp_str = format!("{:.0}°", ctx.weather.temp_c);
    let meta_row = row()
        .full_w()
        .pt(8.0)
        .align_center()
        .border_top(1.0, pal.hair)
        .children([
            text(date_str, FontRole::Mono, 10.5, pal.ink_sub),
            spacer(),
            row().align_center().gap(5.0).children([
                weather_icons::element(&ctx.weather.cond, is_day, 15.0, phase_accent),
                text_lh(temp_str, FontRole::SansLight, 23.0, 24.0, pal.ink),
            ]),
        ]);

    // Diurnal progress rail: sunrise -> sunset during SOLAR day, sunset -> sunrise during NIGHT.
    let track_col = pal.ink.with_alpha_f32(0.28);
    let bg_notch = pal.bg.with_alpha_f32(0.92);
    let solar_rail = canvas(Arc::new(move |rect, scale, cmds| {
        let phys = rect.snap_physical(scale);
        let t1 = snap_hairline_px(1.0, scale);
        let t2 = snap_hairline_px(2.0, scale);
        let cy = phys.y + phys.h / 2;
        cmds.push(PaintCmd::SolidQuad {
            rect: PhysicalRect {
                x: phys.x,
                y: cy,
                w: phys.w,
                h: t1,
            },
            color: track_col,
        });
        let fw = ((phys.w as f32) * phase_frac).round() as i32;
        if fw > 0 {
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: phys.x,
                    y: cy - t2 / 2,
                    w: fw,
                    h: t2,
                },
                color: phase_accent,
            });
        }
        let sq = ((6.0 * scale).round() as i32).max(4);
        let sx = (phys.x + fw - sq / 2).clamp(phys.x, (phys.x + phys.w - sq).max(phys.x));
        let sy = cy - sq / 2;
        cmds.push(PaintCmd::SolidQuad {
            rect: PhysicalRect {
                x: sx,
                y: sy,
                w: sq,
                h: sq,
            },
            color: phase_accent,
        });
        // During NIGHT phase, carve a crisp 0px inner lunar notch inside the marker square.
        if !is_day && sq >= 5 {
            let inner = (sq - 2 * t1).max(2);
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: sx + sq - inner - t1,
                    y: sy + t1,
                    w: inner,
                    h: inner,
                },
                color: bg_notch,
            });
        }
    }))
    .full_w()
    .h(10.0)
    .shrink(0.0);

    let (left_lbl, right_lbl) = if is_day {
        (
            format!("{} ↑", ctx.weather.sunrise),
            format!("↓ {}", ctx.weather.sunset),
        )
    } else {
        (
            format!("↓ {}", ctx.weather.sunset),
            format!("{} ↑", ctx.weather.sunrise),
        )
    };
    let solar_labels = row().full_w().align_center().children([
        text(left_lbl, FontRole::Mono, 9.5, pal.ink_muted),
        spacer(),
        text(right_lbl, FontRole::Mono, 9.5, pal.ink_muted),
    ]);

    let solar_block = col()
        .full_w()
        .gap(3.0)
        .children([solar_rail, solar_labels]);

    let body = col()
        .px(if compact { 16.0 } else { 20.0 })
        .py(if compact { 14.0 } else { 18.0 })
        .gap(if compact { 10.0 } else { 12.0 })
        .children([head, clock_el, spacer(), meta_row, solar_block]);

    wrap_widget_shell(body, &pal, logical_w, logical_h)
}

/* ---------------------------------------------------------------- W2: Minimal Agenda & Telemetry */

fn build_agenda_telemetry_widget(
    ctx: &WidgetRenderContext<'_>,
    occluded: bool,
    logical_w: f32,
    logical_h: f32,
) -> Element {
    let pal = resolve_widget_palette(ctx.config, ctx.tokens, ctx.wallpaper_mean_y, None);
    let compact = logical_w <= 284.0;

    let mut head = row().full_w().align_center().gap(7.0).children([
        square(5.0, pal.accent),
        text("TODAY // AGENDA", FontRole::Mono, 9.5, pal.ink_muted),
        spacer(),
    ]);
    if occluded {
        head = head.child(occluded_sleep_badge(pal.tertiary));
    }

    let mut list = col()
        .full_w()
        .grow(1.0)
        .border_top(1.0, pal.hair)
        .clip();
    if ctx.agenda.is_empty() {
        list = list.child(
            row()
                .full_w()
                .py(12.0)
                .align_center()
                .border_bottom(1.0, pal.hair)
                .child(text(
                    "No scheduled events today",
                    FontRole::Mono,
                    10.5,
                    pal.ink_muted,
                )),
        );
    } else {
        for (idx, ev) in ctx.agenda.iter().take(3).enumerate() {
            let is_next = idx == 0;
            let mut r = row()
                .full_w()
                .py(7.0)
                .pl(if is_next { 8.0 } else { 2.0 })
                .align_center()
                .gap(8.0)
                .border_bottom(1.0, pal.hair)
                .children([
                    text(
                        truncate(&ev.time, 5),
                        FontRole::Mono,
                        10.0,
                        if is_next { pal.accent } else { pal.ink_muted },
                    ),
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .clip()
                        .child(text(
                            truncate(&ev.title, if compact { 18 } else { 22 }),
                            FontRole::SansMedium,
                            12.0,
                            pal.ink,
                        )),
                ]);
            if is_next {
                r = r.child(text("NEXT", FontRole::Mono, 8.5, pal.accent));
                let blade_col = pal.accent;
                r = r.bg_canvas(Arc::new(move |rect, scale, cmds| {
                    let phys = rect.snap_physical(scale);
                    let bw = snap_hairline_px(2.0, scale);
                    let pad = ((5.0 * scale).round() as i32).min(phys.h / 4);
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: phys.x,
                            y: phys.y + pad,
                            w: bw,
                            h: (phys.h - 2 * pad).max(1),
                        },
                        color: blade_col,
                    });
                }));
            }
            list = list.child(r);
        }
    }

    let cpu_pct = ctx.telemetry.cpu_pct.round().clamp(0.0, 100.0) as u32;
    let mem_pct = if ctx.telemetry.mem_total_gb > 0.0 {
        ((ctx.telemetry.mem_used_gb / ctx.telemetry.mem_total_gb) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u32
    } else {
        0
    };
    let bat_pct = ctx
        .sys
        .battery
        .present
        .then(|| ctx.sys.battery.percentage.round().clamp(0.0, 100.0) as u32);

    let meter_item = |label: &str, pct: Option<u32>, bar_col: Rgba8| -> Element {
        let frac = pct.map_or(0.0, |p| (p as f32 / 100.0).clamp(0.0, 1.0));
        let pct_label = pct.map_or_else(|| "N/A".to_string(), |p| format!("{p}%"));
        let track_col = pal.ink.with_alpha_f32(0.20);
        col().grow(1.0).min_w(0.0).gap(4.0).children([
            row().full_w().align_center().children([
                text(label, FontRole::Mono, 9.0, pal.ink_muted),
                spacer(),
                text(pct_label, FontRole::Mono, 9.5, pal.ink_sub),
            ]),
            canvas(Arc::new(move |rect, scale, cmds| {
                let phys = rect.snap_physical(scale);
                cmds.push(PaintCmd::SolidQuad {
                    rect: phys,
                    color: track_col,
                });
                let fw = ((phys.w as f32) * frac).round() as i32;
                if fw > 0 {
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: phys.x,
                            y: phys.y,
                            w: fw,
                            h: phys.h,
                        },
                        color: bar_col,
                    });
                }
            }))
            .full_w()
            .h(2.0),
        ])
    };

    let telem_foot = row().full_w().gap(10.0).pt(2.0).children([
        meter_item("CPU", Some(cpu_pct), pal.accent),
        meter_item("MEM", Some(mem_pct), pal.secondary),
        meter_item("BAT", bat_pct, pal.accent),
    ]);

    let body = col()
        .px(if compact { 14.0 } else { 18.0 })
        .py(if compact { 12.0 } else { 15.0 })
        .gap(10.0)
        .children([head, list, telem_foot]);

    wrap_widget_shell(body, &pal, logical_w, logical_h)
}

/* ---------------------------------------------------------------- W3: Pixel-Aperture Album Frame */

fn build_album_aperture_widget(
    ctx: &WidgetRenderContext<'_>,
    occluded: bool,
    logical_w: f32,
    logical_h: f32,
) -> Element {
    let pal = resolve_widget_palette(
        ctx.config,
        ctx.tokens,
        ctx.wallpaper_mean_y,
        Some((ctx.album_tokens,)),
    );
    let compact = logical_w <= 284.0;
    let playing = ctx.sys.media.status == PlaybackStatus::Playing;

    let mut head = row().full_w().align_center().gap(6.0).children([
        text("NOW PLAYING", FontRole::Mono, 9.5, pal.ink_muted),
        spacer(),
    ]);
    if occluded {
        head = head.child(occluded_sleep_badge(pal.tertiary));
    } else {
        // 3-swatch Per-Track Album Chroma indicator
        head = head.child(
            row().align_center().gap(3.0).children([
                square(4.0, ctx.album_tokens.sig_vivid),
                square(4.0, ctx.album_tokens.sig_secondary),
                square(4.0, ctx.album_tokens.sig_soft),
            ]),
        );
    }

    let (art_key, art_w, art_h, art_buf) = match &ctx.album_art {
        Some((k, w, h, buf)) => (k.clone(), *w, *h, Some(Arc::clone(buf))),
        None => ("widget-album-empty".into(), 1, 1, None),
    };
    let art_dim = if compact { 126.0 } else { 146.0 };
    let stage = row()
        .full_w()
        .h(art_dim)
        .align_center()
        .justify_center()
        .child(pixel_aperture_artwork(
            art_key,
            art_w,
            art_h,
            art_buf,
            art_dim,
            ctx.album_tokens.sig_vivid,
            ctx.album_tokens.sig_soft,
            true,
        ));

    let title = if ctx.sys.media.title.trim().is_empty() {
        "No Active Track".to_string()
    } else {
        truncate(&ctx.sys.media.title, if compact { 16 } else { 19 })
    };
    let artist = if ctx.sys.media.artist.trim().is_empty() {
        "MPRIS2".to_string()
    } else {
        truncate(&ctx.sys.media.artist, if compact { 18 } else { 22 })
    };

    let btn_bg = pal.bg.with_alpha_f32(0.55);
    let btn_border = pal.ink.with_alpha_f32(0.28);
    let make_btn = |slot: u8, key: &str, svg: &'static str, primary: bool| -> Element {
        row()
            .w(24.0)
            .h(24.0)
            .shrink(0.0)
            .align_center()
            .justify_center()
            .bg(if primary { pal.accent } else { btn_bg })
            .hover_bg(if primary {
                pal.accent
            } else {
                pal.accent.with_alpha_f32(0.22)
            })
            .border_all(1.0, if primary { pal.accent } else { btn_border })
            .id(WidgetId::WidgetMediaTransport(slot))
            .child(svg_icon(
                key,
                svg,
                11.0,
                if primary { pal.on_vivid } else { pal.ink },
            ))
    };

    let controls = row().align_center().gap(6.0).shrink(0.0).children([
        make_btn(0, "dw-prev", ICON_PREV_SVG, false),
        make_btn(
            1,
            if playing { "dw-pause" } else { "dw-play" },
            if playing { ICON_PAUSE_SVG } else { ICON_PLAY_SVG },
            true,
        ),
        make_btn(2, "dw-next", ICON_NEXT_SVG, false),
    ]);

    let info_row = row().full_w().align_center().gap(8.0).children([
        col().grow(1.0).min_w(0.0).gap(2.0).clip().children([
            text(title, FontRole::SansMedium, 13.0, pal.ink),
            text(artist, FontRole::Mono, 9.5, pal.ink_muted),
        ]),
        controls,
    ]);

    let seek = ctx.seek_frac.clamp(0.0, 1.0);
    let track_col = pal.ink.with_alpha_f32(0.22);
    let accent_col = pal.accent;
    let prog_bar = canvas(Arc::new(move |rect, scale, cmds| {
        let phys = rect.snap_physical(scale);
        let rail_h = snap_hairline_px(2.0, scale);
        let cy = phys.y + (phys.h - rail_h) / 2;
        cmds.push(PaintCmd::SolidQuad {
            rect: PhysicalRect {
                x: phys.x,
                y: cy,
                w: phys.w,
                h: rail_h,
            },
            color: track_col,
        });
        let fw = ((phys.w as f32) * seek).round() as i32;
        if fw > 0 {
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: phys.x,
                    y: cy,
                    w: fw,
                    h: rail_h,
                },
                color: accent_col,
            });
        }
        let bw = snap_hairline_px(2.0, scale);
        let bh = ((8.0 * scale).round() as i32).max(rail_h + 2);
        let bx = (phys.x + fw - bw / 2).clamp(phys.x, (phys.x + phys.w - bw).max(phys.x));
        cmds.push(PaintCmd::SolidQuad {
            rect: PhysicalRect {
                x: bx,
                y: phys.y + (phys.h - bh) / 2,
                w: bw,
                h: bh,
            },
            color: accent_col,
        });
    }))
    .full_w()
    .h(10.0)
    .id(WidgetId::WidgetMediaSeek);

    let dur_us = ctx.sys.media.length_us.max(1);
    let pos_us = ((dur_us as f64) * f64::from(seek)).round() as u64;
    let times = row().full_w().align_center().children([
        text(format_mmss(pos_us), FontRole::Mono, 9.0, pal.ink_muted),
        spacer(),
        text(format_mmss(dur_us), FontRole::Mono, 9.0, pal.ink_muted),
    ]);

    let prog_wrap = col().full_w().gap(2.0).children([prog_bar, times]);

    let body = col()
        .px(if compact { 14.0 } else { 16.0 })
        .py(if compact { 11.0 } else { 13.0 })
        .gap(8.0)
        .children([head, stage, info_row, prog_wrap]);

    wrap_widget_shell(body, &pal, logical_w, logical_h)
}

/* ---------------------------------------------------------------- Generic Helper Widget Card */

fn build_helper_card_widget(
    w: &WidgetSurfaceState,
    config: &SigvConfig,
    tokens: &PolarityTokens,
    logical_w: f32,
    logical_h: f32,
) -> Element {
    let dark = config.theme.polarity == Polarity::Dark;
    let v2 = V2Tokens::from_polarity(
        tokens,
        config.theme.polarity,
        config.theme.material,
        config.theme.grain_opacity,
    );
    let accent = match w.payload.accent.trim().to_ascii_lowercase().as_str() {
        "secondary" => v2.sig_secondary,
        "tertiary" => v2.sig_tertiary,
        _ => v2.sig_vivid,
    };

    let title_txt = if w.payload.title.trim().is_empty() {
        w.id.to_uppercase()
    } else {
        truncate(&w.payload.title, 28)
    };

    let mut hd = row().full_w().align_center().gap(7.0).children([
        square(5.0, accent),
        text(title_txt, FontRole::Mono, 10.0, accent),
        spacer(),
    ]);
    if w.currently_occluded {
        hd = hd.child(occluded_sleep_badge(v2.sig_tertiary));
    } else if !w.payload.badge.trim().is_empty() {
        hd = hd.child(
            row()
                .px(5.0)
                .py(1.0)
                .bg(v2.elev_sub)
                .child(text(
                    truncate(&w.payload.badge, 10).to_uppercase(),
                    FontRole::Mono,
                    9.0,
                    v2.text_secondary,
                )),
        );
    }
    hd = hd.child(
        row()
            .w(18.0)
            .h(18.0)
            .align_center()
            .justify_center()
            .hover_bg(v2.elev_sub)
            .id(WidgetId::WidgetClose(w.id.clone()))
            .child(text("×", FontRole::Mono, 12.0, v2.text_muted)),
    );

    let mut body = col().full_w().grow(1.0).min_h(0.0).gap(3.0).clip();
    if !w.payload.subtitle.trim().is_empty() {
        body = body.child(text(
            truncate(&w.payload.subtitle, 42),
            FontRole::SansRegular,
            11.0,
            v2.text_muted,
        ));
    }
    for (idx, line) in w.payload.lines.iter().take(3).enumerate() {
        let (role, size, col_t) = if idx == 0 {
            (FontRole::SansMedium, 13.0, v2.text_primary)
        } else {
            (FontRole::SansRegular, 11.5, v2.text_secondary)
        };
        body = body.child(text(truncate(line, 44), role, size, col_t));
    }

    let mut content = col()
        .grow(1.0)
        .full_h()
        .px(14.0)
        .py(10.0)
        .gap(6.0)
        .children([hd, body]);

    if let Some(frac_raw) = w.payload.progress {
        let frac = frac_raw.clamp(0.0, 1.0);
        let hair = v2.border_hairline;
        let rail = canvas(Arc::new(
            move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
                let phys = rect.snap_physical(scale);
                cmds.push(PaintCmd::SolidQuad {
                    rect: phys,
                    color: hair,
                });
                let fw = ((phys.w as f32) * frac).round() as i32;
                if fw > 0 {
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: phys.x,
                            y: phys.y,
                            w: fw,
                            h: phys.h,
                        },
                        color: accent,
                    });
                }
            },
        ))
        .full_w()
        .h(2.0);
        content = content.child(rail);
    }

    if !w.payload.actions.is_empty() {
        let mut act_row = row().full_w().align_center().gap(6.0);
        for act in w.payload.actions.iter().take(3) {
            act_row = act_row.child(
                row()
                    .px(8.0)
                    .py(3.0)
                    .bg(v2.elev_sub)
                    .hover_bg(v2.sig_soft.with_alpha_f32(if dark { 0.16 } else { 0.55 }))
                    .id(WidgetId::WidgetAction(w.id.clone(), act.id.clone()))
                    .child(text(
                        truncate(&act.label, 14),
                        FontRole::Mono,
                        10.0,
                        v2.text_primary,
                    )),
            );
        }
        content = content.child(act_row);
    }

    let base = row()
        .w(logical_w)
        .h(logical_h)
        .border_left(2.0, accent)
        .clip()
        .child(content);
    apply_surface_chrome(base, &v2, V2Metrics::CORNER_TICK_PX, config.theme.outline_1px)
}

fn parse_layer(raw: &str) -> OverlayLayer {
    match raw.trim().to_ascii_lowercase().as_str() {
        "background" => OverlayLayer::Background,
        "top" => OverlayLayer::Top,
        "overlay" => OverlayLayer::Overlay,
        _ => OverlayLayer::Bottom,
    }
}

fn parse_anchor(raw: &str) -> OverlayAnchor {
    match raw.trim().to_ascii_lowercase().as_str() {
        "top-left" => OverlayAnchor::TopLeft,
        "top-right" => OverlayAnchor::TopRight,
        "top-center" => OverlayAnchor::TopCenter,
        "bottom-right" => OverlayAnchor::BottomRight,
        "bottom-center" => OverlayAnchor::BottomCenter,
        "left-center" => OverlayAnchor::LeftCenter,
        "center" => OverlayAnchor::Center,
        _ => OverlayAnchor::BottomLeft,
    }
}

fn format_mmss(us: u64) -> String {
    let total_secs = us / 1_000_000;
    let m = total_secs / 60;
    let s = total_secs % 60;
    format!("{m:02}:{s:02}")
}

fn truncate(s: &str, max_chars: usize) -> String {
    let clean = s.replace(['\r', '\n'], " ");
    let mut chars = clean.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sigv_chroma::{ChromaPolarity, ChromaScheme, static_preset};
    use std::time::Duration;

    #[test]
    fn standalone_widget_toggles_updates_payload_and_respects_occlusion() {
        let mut host = WidgetHostController::default();
        let cfg = SigvConfig::default();
        let motion = MotionSpec::default();
        let t0 = Instant::now();

        assert!(host.update_from_helper(
            "lyrics",
            "lyrics-helper",
            &serde_json::json!({
                "title": "LYRICS · Aruarian Dance",
                "subtitle": "Nujabes",
                "lines": ["Instrumental melody", "Next: Horizon"],
                "progress": 0.45,
                "badge": "SYNC",
                "actions": [{"id": "next_line", "label": "Next"}]
            }),
            &cfg,
        ));
        assert_eq!(
            host.helper_id_for_widget("lyrics").as_deref(),
            Some("lyrics-helper")
        );

        assert!(host.toggle("lyrics", &cfg, motion, t0));
        assert_eq!(host.mapped_namespaces(), vec!["sigv-widget-lyrics"]);
        let specs = host.overlay_specs(&cfg, true, motion, t0 + Duration::from_millis(50));
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].id, SurfaceId::Widget("lyrics".into()));

        // Opening a window on the focused workspace triggers occlusion sleep event.
        let diffs = host.sync_occlusion(true);
        assert_eq!(diffs, vec![("lyrics-helper".into(), false, true)]);
        let diffs_resume = host.sync_occlusion(false);
        assert_eq!(diffs_resume, vec![("lyrics-helper".into(), true, false)]);

        // Toggle off transitions to exiting then closed.
        assert!(!host.toggle("lyrics", &cfg, motion, t0 + Duration::from_millis(250)));
        assert!(host.tick(motion, t0 + Duration::from_millis(500)));
        assert!(host.mapped_namespaces().is_empty());
    }

    #[test]
    fn builtin_corner_staggered_widgets_mount_on_bottom_layer_and_sleep_when_occluded() {
        let mut host = WidgetHostController::default();
        let cfg = SigvConfig::default();
        let motion = MotionSpec::default();
        let t0 = Instant::now();

        host.sync_from_config(&cfg, motion, t0);
        let ns = host.mapped_namespaces();
        assert!(ns.contains(&"sigv-widget-clock".to_string()));
        assert!(ns.contains(&"sigv-widget-agenda".to_string()));
        assert!(ns.contains(&"sigv-widget-media".to_string()));

        let specs_active = host.overlay_specs(&cfg, true, motion, t0);
        assert_eq!(specs_active.len(), 3);
        assert!(specs_active.iter().all(|s| s.layer == OverlayLayer::Bottom));
        assert!(specs_active.iter().all(|s| !s.blur_enabled)); // Wireframe default

        // Media widget unmaps cleanly when no media player is active
        let specs_idle_media = host.overlay_specs(&cfg, false, motion, t0);
        assert_eq!(specs_idle_media.len(), 2);
        assert!(specs_idle_media
            .iter()
            .all(|s| s.id != SurfaceId::Widget("media".into())));

        // Occlusion puts desktop widgets into auto-sleep (`opacity -> 0.42`, zero telemetry).
        assert!(host.needs_live_telemetry());
        host.sync_occlusion(true);
        assert!(!host.needs_live_telemetry());

        // Verify all 3 built-in widgets build clean trees across Wireframe/Frosted/Matte.
        let preset = static_preset(ChromaScheme::Obsidian);
        let tokens = preset.for_polarity(ChromaPolarity::Dark);
        let sys = SystemSnapshot::default();
        let telem = TelemetrySnapshot::default();
        let agenda = vec![AgendaEvent {
            id: "1".into(),
            date: "2026-12-02".into(),
            time: "14:00".into(),
            title: "Architecture Review".into(),
            accent: "vivid".into(),
        }];
        for style in [WidgetStyle::Wireframe, WidgetStyle::Frosted, WidgetStyle::Matte] {
            let mut c = cfg.clone();
            c.widgets.style = style;
            let ctx = WidgetRenderContext {
                config: &c,
                tokens,
                album_tokens: tokens,
                album_art: None,
                seek_frac: 0.35,
                sys: &sys,
                telemetry: &telem,
                weather: WeatherData::default(),
                agenda: &agenda,
                wallpaper_mean_y: 0.14,
            };
            assert!(host.build_element("clock", &ctx, 326.0, 222.0).is_some());
            assert!(host.build_element("agenda", &ctx, 304.0, 218.0).is_some());
            assert!(host.build_element("media", &ctx, 304.0, 276.0).is_some());
        }

        // Verify diurnal SOLAR vs NIGHT phase computation across midday, evening, and pre-dawn.
        let (day_mid, day_frac) = diurnal_phase(12 * 60 + 30, 7 * 60 + 12, 17 * 60 + 48);
        assert!(day_mid && (day_frac - 0.5).abs() < 0.05);
        let (eve_day, eve_frac) = diurnal_phase(19 * 60 + 22, 7 * 60 + 12, 17 * 60 + 48);
        assert!(!eve_day && eve_frac > 0.05 && eve_frac < 0.25);
        let (dawn_day, dawn_frac) = diurnal_phase(5 * 60, 7 * 60 + 12, 17 * 60 + 48);
        assert!(!dawn_day && dawn_frac > 0.75 && dawn_frac < 0.95);
    }

    #[test]
    fn wireframe_widgets_follow_light_polarity_even_over_dark_wallpaper() {
        let mut cfg = SigvConfig::default();
        cfg.theme.polarity = Polarity::Light;
        cfg.widgets.style = WidgetStyle::Wireframe;
        let preset = static_preset(ChromaScheme::Obsidian);
        let light_tok = preset.for_polarity(ChromaPolarity::Light);

        // Even with a dark wallpaper (`wallpaper_mean_y = 0.12`), Light polarity must stay light.
        let pal = resolve_widget_palette(&cfg, light_tok, 0.12, None);
        assert!(pal.bg.r > 200 && pal.bg.g > 200 && pal.bg.b > 200, "bg={:?}", pal.bg);
        assert!(pal.ink.r < 60 && pal.ink.g < 60 && pal.ink.b < 60, "ink={:?}", pal.ink);

        if let Ok(mut renderer) = sigv_render::snapshot::OffscreenRenderer::new() {
            let mut host = WidgetHostController::default();
            host.sync_from_config(&cfg, MotionSpec::default(), Instant::now());
            let mut sys = SystemSnapshot::default();
            sys.media.title = "Integration and the fundamental theorem".into();
            sys.media.artist = "3Blue1Brown".into();
            sys.media.status = PlaybackStatus::Paused;
            let telem = TelemetrySnapshot::default();
            let agenda = vec![AgendaEvent {
                id: "1".into(),
                date: "2026-12-07".into(),
                time: "14:00".into(),
                title: "Architecture Review".into(),
                accent: "vivid".into(),
            }];
            let ctx = WidgetRenderContext {
                config: &cfg,
                tokens: light_tok,
                album_tokens: light_tok,
                album_art: None,
                seek_frac: 0.45,
                sys: &sys,
                telemetry: &telem,
                weather: WeatherData::default(),
                agenda: &agenda,
                wallpaper_mean_y: 0.12,
            };
            let sheet = row()
                .w(1040.0)
                .h(320.0)
                .p(20.0)
                .gap(20.0)
                .children([
                    host.build_element("clock", &ctx, 326.0, 222.0).unwrap(),
                    host.build_element("agenda", &ctx, 304.0, 218.0).unwrap(),
                    host.build_element("media", &ctx, 304.0, 276.0).unwrap(),
                ]);
            let out = std::path::PathBuf::from("/tmp/sigv-light-wireframe-widgets.png");
            renderer
                .render_element_to_png(
                    sheet,
                    1040,
                    320,
                    1.25,
                    Rgba8::rgb(26, 32, 48),
                    sigv_render::layout::SceneInteraction::default(),
                    &out,
                )
                .expect("render light wireframe widgets png");
        }
    }
}
