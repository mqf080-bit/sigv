//! `sigv-control` — C2 Architectural Bento + Full-Bleed 42px Recessed Meter Faders +
//! Zero-Poll CPU/MEM 16x16 Graticule Oscilloscope (`SURFACES.md §1.2`).
//!
//! 1:1 aligned with Stage 2 `surfaces.css`:
//! - Tight vertical packing (zero empty dead space)
//! - Full-bleed 42px draggable & wheel-scrollable recessed meter faders
//! - Full-panel 16x16px orthogonal graticule behind CPU/MEM telemetry (Zero-Poll 1Hz when open)
//! - 6-color OKLCH swatch tiles + live scheme switch footer

use std::sync::Arc;
use std::time::{Duration, Instant};

use sigv_chroma::{PolarityTokens, Rgba8};
use sigv_config::{BarEdge, Material, NightLightSchedule, Polarity, SigvConfig};
use sigv_motion::MotionSpec;
use sigv_render::atlas::FontRole;
use sigv_render::kit::apply_surface_chrome;
use sigv_render::layout::{
    Element, PaintCmd, WidgetId, canvas, col, row, spacer, square, svg_icon, text,
};
use sigv_render::tokens::{V2Metrics, V2Tokens};
use sigv_render::wayland::{
    CurtainEdge, LogicalMotionTransform, OverlayAnchor, OverlayLayer, OverlaySpec,
};
use sigv_render::{LogicalRect, PhysicalRect, SurfaceId, snap_hairline_px};
use sigv_sys::proc_metrics::CpuMemSampler;
use sigv_sys::{PowerProfile, SystemPowerAction, SystemSnapshot};

const CTRL_W: u32 = 396;
const HERO_ROW_H: u32 = 74;
const TOGGLE_ROW_H: u32 = 58;
const GRID_UNITS_PER_ROW: u8 = 4;
const SAMPLE_INTERVAL_MS: u64 = 1000;
const POWER_CONFIRM_SECS: u64 = 5;

const ICON_MIC_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="6" y="2" width="4" height="7"/>
  <path d="M3.5 7.5 V9 A4.5 4.5 0 0 0 12.5 9 V7.5"/>
  <line x1="8" y1="13.5" x2="8" y2="15"/>
</svg>"##;

const ICON_MIC_MUTE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="6" y="2" width="4" height="7"/>
  <line x1="2.5" y1="2.5" x2="13.5" y2="13.5"/>
  <line x1="8" y1="13.5" x2="8" y2="15"/>
</svg>"##;

const ICON_CAFFEINE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="2.5" y="5" width="8.5" height="7"/>
  <path d="M11 6.5 H13.5 V10 H11"/>
  <line x1="5" y1="2" x2="5" y2="3.5"/>
  <line x1="8" y1="2" x2="8" y2="3.5"/>
  <line x1="2" y1="14" x2="12" y2="14"/>
</svg>"##;

const ICON_NIGHT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M12.8 9.6 A5.6 5.6 0 0 1 6.4 3.2 A5.2 5.2 0 1 0 12.8 9.6 Z"/>
  <rect x="12" y="2.6" width="1.4" height="1.4" fill="#ffffff" stroke="none"/>
</svg>"##;

/// Compact state label for the 2x1 Night Light tile.
fn night_light_sub(config: &SigvConfig) -> String {
    let nl = &config.nightlight;
    if !nl.enabled {
        return "Off".into();
    }
    match nl.schedule {
        NightLightSchedule::Off => format!("Warm {}K", nl.temperature_kelvin()),
        NightLightSchedule::Time => format!("{}–{}", nl.start, nl.end),
        NightLightSchedule::Solar => "Sunset → Sunrise".into(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TileKind {
    Wifi,
    Bluetooth,
    Dnd,
    Theme,
    Material,
    PowerProfile,
    MicMute,
    Caffeine,
    NightLight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TileSpec {
    kind: TileKind,
    span: u8, // 1 = 1x1 toggle, 2 = 2x1 hero
}

fn parse_tile_spec(raw: &str) -> Option<TileSpec> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return None;
    }
    let (id_part, span_part) = match trimmed.split_once(':') {
        Some((id, sp)) => (id.trim(), sp.trim().parse::<u8>().ok()),
        None => (trimmed.as_str(), None),
    };
    let (kind, default_span) = match id_part {
        "wifi" => (TileKind::Wifi, 2),
        "bluetooth" | "bt" => (TileKind::Bluetooth, 2),
        "dnd" => (TileKind::Dnd, 1),
        "theme" | "polarity" => (TileKind::Theme, 1),
        "material" | "blur" => (TileKind::Material, 1),
        "power_profile" | "power" | "perf" => (TileKind::PowerProfile, 1),
        "mic_mute" | "mic" => (TileKind::MicMute, 1),
        "caffeine" | "keep_awake" | "inhibit" | "inhibit_lock" => (TileKind::Caffeine, 1),
        "night_light" | "nightlight" | "night" => (TileKind::NightLight, 1),
        _ => return None,
    };
    let span = span_part.unwrap_or(default_span).clamp(1, 2);
    Some(TileSpec { kind, span })
}

/// Pack ordered tiles greedily into 4-unit rows (`2x1` Hero + `1x1` Toggle can freely mix on any row).
fn pack_tile_rows(raw_tiles: &[String]) -> Vec<Vec<TileSpec>> {
    let mut specs: Vec<TileSpec> = raw_tiles
        .iter()
        .filter_map(|s| parse_tile_spec(s))
        .take(16)
        .collect();
    if specs.is_empty() {
        specs = vec![
            TileSpec { kind: TileKind::Wifi, span: 2 },
            TileSpec { kind: TileKind::Bluetooth, span: 2 },
            TileSpec { kind: TileKind::Dnd, span: 1 },
            TileSpec { kind: TileKind::Theme, span: 1 },
            TileSpec { kind: TileKind::Material, span: 1 },
            TileSpec { kind: TileKind::PowerProfile, span: 1 },
            TileSpec { kind: TileKind::NightLight, span: 2 },
        ];
    }

    let mut rows: Vec<Vec<TileSpec>> = Vec::new();
    let mut cur: Vec<TileSpec> = Vec::new();
    let mut used: u8 = 0;

    for tile in specs {
        if used + tile.span > GRID_UNITS_PER_ROW && !cur.is_empty() {
            rows.push(cur);
            cur = Vec::new();
            used = 0;
        }
        used += tile.span;
        cur.push(tile);
    }
    if !cur.is_empty() {
        rows.push(cur);
    }
    rows
}

fn row_height_px(row_tiles: &[TileSpec]) -> u32 {
    if row_tiles.iter().any(|t| t.span >= 2) {
        HERO_ROW_H
    } else {
        TOGGLE_ROW_H
    }
}

fn resolve_sliders(raw: &[String]) -> Vec<&'static str> {
    let mut out = Vec::new();
    for s in raw {
        let key = match s.trim().to_ascii_lowercase().as_str() {
            "volume" | "output" => "volume",
            "mic" | "input" => "mic",
            "brightness" | "display" => "brightness",
            _ => continue,
        };
        if !out.contains(&key) {
            out.push(key);
        }
    }
    if out.is_empty() {
        out.push("volume");
        out.push("brightness");
    }
    out
}

const ICON_WIFI_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M2 6.5 L8 2.5 L14 6.5"/>
  <path d="M4.5 9.5 L8 7 L11.5 9.5"/>
  <rect x="7" y="11.5" width="2" height="2" fill="#ffffff" stroke="none"/>
</svg>"##;

const ICON_BT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M5 4.5 L11.5 10.5 L8 13.5 V2.5 L11.5 5.5 L5 11.5"/>
</svg>"##;

const ICON_DND_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M11.5 10.5 A4.5 4.5 0 1 1 6.5 3.5 A3.5 3.5 0 0 0 11.5 10.5 Z"/>
</svg>"##;

const ICON_THEME_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="2.5" y="2.5" width="11" height="11"/>
  <rect x="8" y="3" width="5" height="10" fill="#ffffff" stroke="none"/>
</svg>"##;

const ICON_BLUR_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="2.5" y="2.5" width="11" height="11"/>
  <line x1="2.5" y1="8" x2="13.5" y2="8"/>
  <line x1="8" y1="2.5" x2="8" y2="13.5"/>
</svg>"##;

const ICON_PERF_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M9.5 2 L4 9 H8 L6.5 14 L12 7 H8 Z"/>
</svg>"##;

const ICON_VOL_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M2.5 6 H5.5 L9.5 3 V13 L5.5 10 H2.5 Z"/>
  <line x1="12" y1="6" x2="12" y2="10"/>
  <line x1="14.2" y1="4.2" x2="14.2" y2="11.8"/>
</svg>"##;

const ICON_MUTE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M2.5 6 H5.5 L9.5 3 V13 L5.5 10 H2.5 Z"/>
  <line x1="11.5" y1="6" x2="14.5" y2="10"/>
  <line x1="14.5" y1="6" x2="11.5" y2="10"/>
</svg>"##;

const ICON_BRI_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="5" y="5" width="6" height="6"/>
  <line x1="8" y1="1.5" x2="8" y2="3"/>
  <line x1="8" y1="13" x2="8" y2="14.5"/>
  <line x1="1.5" y1="8" x2="3" y2="8"/>
  <line x1="13" y1="8" x2="14.5" y2="8"/>
</svg>"##;

const ICON_LOCK_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="3.5" y="7" width="9" height="6.5"/>
  <path d="M5.5 7 V4.8 A2.5 2.5 0 0 1 10.5 4.8 V7"/>
</svg>"##;

const ICON_RELOAD_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M12.5 5.5 A5 5 0 1 0 13 8"/>
  <path d="M10.5 5.5 H13 V3"/>
</svg>"##;

const ICON_POWER_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <line x1="8" y1="2" x2="8" y2="8"/>
  <path d="M4.5 4.5 A5 5 0 1 0 11.5 4.5"/>
</svg>"##;

const ICON_LOGOUT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M6 3 H3 V13 H6"/>
  <path d="M9 5 L12 8 L9 11"/>
  <line x1="5.5" y1="8" x2="12" y2="8"/>
</svg>"##;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PanelPhase {
    Closed,
    Entering,
    Open,
    Exiting,
}

/// Stateful controller for `sigv-control` owning Zero-Poll `/proc` sampling and quick toggles.
#[derive(Debug)]
pub struct ControlController {
    phase: PanelPhase,
    phase_started: Instant,
    sampler: CpuMemSampler,
    last_sampled: Instant,
    armed_power: Option<(SystemPowerAction, Instant)>,
    pub dnd_enabled: bool,
    pub performance_mode: bool,
    pub volume_pct: u32,
    pub muted: bool,
    pub mic_pct: u32,
    pub mic_muted: bool,
    pub brightness_pct: u32,
    pub slider_scroll_accum: f64,
}

impl Default for ControlController {
    fn default() -> Self {
        let now = Instant::now();
        let (vol, muted) = sigv_sys::audio::read_audio_volume().unwrap_or((68, false));
        let (mic, mic_muted) = sigv_sys::audio::read_mic_volume().unwrap_or((80, false));
        let bri = sigv_sys::audio::read_backlight_pct().unwrap_or(76);
        Self {
            phase: PanelPhase::Closed,
            phase_started: now,
            sampler: CpuMemSampler::default(),
            last_sampled: now,
            armed_power: None,
            dnd_enabled: false,
            performance_mode: false,
            volume_pct: vol.min(100),
            muted,
            mic_pct: mic.min(100),
            mic_muted,
            brightness_pct: bri.clamp(1, 100),
            slider_scroll_accum: 0.0,
        }
    }
}

impl ControlController {
    pub fn is_mapped(&self) -> bool {
        self.phase != PanelPhase::Closed
    }

    pub fn is_open_or_entering(&self) -> bool {
        matches!(self.phase, PanelPhase::Open | PanelPhase::Entering)
    }

    pub fn toggle(&mut self, motion: MotionSpec, now: Instant) {
        if self.is_open_or_entering() {
            self.close(motion, now);
        } else {
            self.open(motion, now);
        }
    }

    pub fn open(&mut self, motion: MotionSpec, now: Instant) {
        self.sampler.sample();
        self.last_sampled = now;
        self.phase = if motion.enter_ms == 0 {
            PanelPhase::Open
        } else {
            PanelPhase::Entering
        };
        self.phase_started = now;
    }

    pub fn close(&mut self, motion: MotionSpec, now: Instant) {
        self.armed_power = None;
        if self.phase == PanelPhase::Closed {
            return;
        }
        self.phase = if motion.exit_ms == 0 {
            PanelPhase::Closed
        } else {
            PanelPhase::Exiting
        };
        self.phase_started = now;
    }

    pub fn arm_power(&mut self, action: SystemPowerAction, now: Instant) {
        self.armed_power = Some((action, now));
    }

    pub fn cancel_power(&mut self) -> bool {
        self.armed_power.take().is_some()
    }

    pub fn confirm_power(&mut self) -> Option<SystemPowerAction> {
        self.armed_power.take().map(|(a, _)| a)
    }

    pub fn is_animating(&self, motion: MotionSpec, now: Instant) -> bool {
        match self.phase {
            PanelPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            PanelPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            _ => false,
        }
    }

    #[cfg(test)]
    pub fn tick(&mut self, motion: MotionSpec, now: Instant) -> bool {
        let (phase_changed, overlay_changed) = self.tick_split(motion, now);
        phase_changed || overlay_changed
    }

    /// Split `tick` into `(phase_changed, overlay_only_changed)` so 1Hz `/proc` telemetry
    /// repaints only `sigv-control` without waking `sigv-bar`.
    pub fn tick_split(&mut self, motion: MotionSpec, now: Instant) -> (bool, bool) {
        let mut phase_changed = false;
        let mut overlay_changed = false;
        match self.phase {
            PanelPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = PanelPhase::Open;
                    phase_changed = true;
                }
            }
            PanelPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = PanelPhase::Closed;
                    phase_changed = true;
                }
            }
            PanelPhase::Open => {
                if let Some((_, armed_at)) = self.armed_power
                    && now.saturating_duration_since(armed_at)
                        >= Duration::from_secs(POWER_CONFIRM_SECS)
                {
                    self.armed_power = None;
                    overlay_changed = true;
                }
                if now.saturating_duration_since(self.last_sampled)
                    >= Duration::from_millis(SAMPLE_INTERVAL_MS)
                {
                    self.sampler.sample();
                    self.last_sampled = now;
                    overlay_changed = true;
                }
            }
            PanelPhase::Closed => {}
        }
        (phase_changed, overlay_changed)
    }

    /// Latest sampled `/proc` CPU and memory snapshot shared with `sigv-dashboard`.
    pub fn telemetry(&self) -> &sigv_sys::proc_metrics::TelemetrySnapshot {
        self.sampler.snapshot()
    }

    /// Take an immediate Zero-Poll `/proc` sample on demand (e.g. when `sigv-dashboard` opens or ticks 1Hz).
    pub fn sample_telemetry_now(&mut self, now: Instant) {
        self.sampler.sample();
        self.last_sampled = now;
    }

    /// Milliseconds remaining until the next 1Hz telemetry sample when an external consumer is open.
    pub fn telemetry_deadline_ms(&self, now: Instant) -> u64 {
        let elapsed = now.saturating_duration_since(self.last_sampled).as_millis() as u64;
        SAMPLE_INTERVAL_MS.saturating_sub(elapsed).max(50)
    }

    /// Zero-Poll timer: returns `Some(ms)` ONLY while `sigv-control` is open, `None` when closed!
    pub fn next_deadline_ms(&self, now: Instant) -> Option<u64> {
        if self.phase != PanelPhase::Open {
            return None;
        }
        Some(self.telemetry_deadline_ms(now))
    }

    /// Compute dynamic panel height from packed 4-unit tile rows, sliders, and power confirm state.
    /// Anchored to the bottom bar so extra rows grow cleanly upward.
    pub fn computed_height(&self, config: &SigvConfig) -> u32 {
        let rows = pack_tile_rows(&config.controls.tiles);
        let tiles_h: u32 = rows.iter().map(|r| row_height_px(r)).sum::<u32>()
            + (rows.len().saturating_sub(1) as u32) * 6;
        let sliders = resolve_sliders(&config.controls.sliders);
        let sliders_h: u32 = (sliders.len() as u32) * 42
            + (sliders.len().saturating_sub(1) as u32) * 6;
        let confirm_h: u32 = if self.armed_power.is_some() { 40 } else { 0 };
        // Header (36) + top padding & section gaps (56) + telemetry perf_zone (134) + footer (42) = 268
        (268 + tiles_h + sliders_h + confirm_h).clamp(380, 740)
    }

    pub fn overlay_spec(
        &self,
        config: &SigvConfig,
        motion: MotionSpec,
        now: Instant,
    ) -> Option<OverlaySpec> {
        if self.phase == PanelPhase::Closed {
            return None;
        }

        let gap = V2Metrics::POPOVER_GAP_PX;
        let lat = V2Metrics::SCREEN_EDGE_MARGIN_PX;
        let (anchor, margin, curtain, shift_vec) = match config.bar.edge {
            BarEdge::Bottom => (
                OverlayAnchor::BottomRight,
                (0, lat, gap, 0),
                CurtainEdge::Bottom,
                (0.0, 1.0),
            ),
            BarEdge::Top => (
                OverlayAnchor::TopRight,
                (gap, lat, 0, 0),
                CurtainEdge::Top,
                (0.0, -1.0),
            ),
            BarEdge::Left => (
                OverlayAnchor::BottomLeft,
                (0, 0, lat, gap),
                CurtainEdge::Left,
                (-1.0, 0.0),
            ),
        };

        let progress = match self.phase {
            PanelPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if dur <= 0.0 {
                    1.0
                } else {
                    let t = (now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 / dur)
                        .clamp(0.0, 1.0);
                    motion.enter_curve.sample(t)
                }
            }
            PanelPhase::Open => 1.0,
            PanelPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                if dur <= 0.0 {
                    0.0
                } else {
                    let t = (now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 / dur)
                        .clamp(0.0, 1.0);
                    1.0 - motion.exit_curve.sample(t)
                }
            }
            PanelPhase::Closed => 0.0,
        };

        let rem = 1.0 - progress;
        let height = self.computed_height(config);
        Some(OverlaySpec {
            id: SurfaceId::Control,
            layer: OverlayLayer::Overlay,
            anchor,
            margin,
            width: CTRL_W,
            height,
            keyboard_exclusive: false,
            blur_enabled: config.theme.material == Material::Blur,
            blur_rects: Vec::new(),
            input_rects: Vec::new(),
            animating: self.is_animating(motion, now),
            relayout_while_animating: false,
            transform: LogicalMotionTransform {
                offset_x: shift_vec.0 * motion.shift_px * rem,
                offset_y: shift_vec.1 * motion.shift_px * rem,
                curtain_edge: curtain,
                clip_open: progress,
                opacity: 1.0,
            },
            ime_cursor_rect: None,
        })
    }

    pub fn build_element(
        &self,
        config: &SigvConfig,
        tokens: &PolarityTokens,
        sys: &SystemSnapshot,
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

        let tint = if dark {
            tokens.sig_soft.with_alpha_f32(0.11)
        } else {
            tokens.sig_soft.with_alpha_f32(0.66)
        };
        let ttint = tokens.sig_tertiary.with_alpha_f32(if dark { 0.18 } else { 0.14 });
        let elev_sub = if dark {
            Rgba8::rgba(255, 255, 255, 13)
        } else {
            Rgba8::rgba(12, 16, 24, 13)
        };
        let zone_hi = if dark {
            Rgba8::rgba(255, 255, 255, 8)
        } else {
            Rgba8::rgba(255, 255, 255, 42)
        };
        let zone_deep = if dark {
            Rgba8::rgba(0, 0, 0, 68)
        } else {
            Rgba8::rgba(12, 16, 24, 18)
        };
        let hair = tokens.border_hairline;
        let grid_col = if dark {
            Rgba8::rgba(255, 255, 255, 10)
        } else {
            Rgba8::rgba(12, 16, 24, 13)
        };

        // 1. Header ("Control" + optional battery pill + lock / reload / logout / power actions)
        let mut header_right = row().align_center().gap(8.0);
        if sys.battery.present {
            let bat_pct = sys.battery.percentage.round().clamp(0.0, 100.0) as u32;
            let bat_label = if sys.battery.charging {
                format!("+{bat_pct}%")
            } else {
                format!("{bat_pct}%")
            };
            let bat_text_col = if !sys.battery.charging && sys.battery.on_battery && bat_pct <= 20 {
                v2.sig_tertiary
            } else {
                tokens.text_secondary
            };
            header_right = header_right.children([
                row().align_center().gap(5.0).children([
                    crate::bar::dynamic_battery_icon(
                        bat_pct,
                        sys.battery.charging,
                        sys.battery.on_battery,
                        14.0,
                        &v2,
                    ),
                    text(bat_label, FontRole::Mono, 11.5, bat_text_col),
                ]),
                row().w(1.0).h(14.0).bg(hair),
            ]);
        }
        header_right = header_right.child(row().align_center().gap(2.0).children([
            row()
                .w(28.0)
                .h(28.0)
                .align_center()
                .justify_center()
                .hover_bg(elev_sub)
                .id(WidgetId::ControlPower(0))
                .child(svg_icon("ctrl-lock", ICON_LOCK_SVG, 13.5, tokens.text_muted)),
            row()
                .w(28.0)
                .h(28.0)
                .align_center()
                .justify_center()
                .hover_bg(elev_sub)
                .id(WidgetId::ControlPower(1))
                .child(svg_icon("ctrl-reload", ICON_RELOAD_SVG, 13.5, tokens.text_muted)),
            row()
                .w(28.0)
                .h(28.0)
                .align_center()
                .justify_center()
                .hover_bg(elev_sub)
                .id(WidgetId::ControlPower(3))
                .child(svg_icon("ctrl-logout", ICON_LOGOUT_SVG, 13.5, tokens.text_muted)),
            row()
                .w(28.0)
                .h(28.0)
                .align_center()
                .justify_center()
                .hover_bg(ttint)
                .id(WidgetId::ControlPower(2))
                .child(svg_icon("ctrl-pwr", ICON_POWER_SVG, 13.5, tokens.sig_tertiary)),
        ]));
        let header = row()
            .full_w()
            .align_center()
            .justify_between()
            .children([text("Control", FontRole::SansLight, 27.0, tokens.text_primary), header_right]);

        // 2. Upward-Growing 4-Unit Architectural Tile Grid (`2x1` Hero + `1x1` Toggle, arbitrary mixing)
        let wifi_on = sys.network.wifi_enabled;
        let bt_on = sys.bluetooth.powered;
        let pprof = sys.power_profile;
        let perf_active = pprof != PowerProfile::Balanced;

        let tile_gap = 6.0_f32;
        let grid_inner_w = (logical_w - 44.0).max(160.0);
        let unit_w = (grid_inner_w - 3.0 * tile_gap) / 4.0;

        let night_sub = night_light_sub(config);
        let build_tile = |spec: TileSpec, row_h: f32| -> Element {
            let night_sub = night_sub.as_str();
            let (id, icon_k, svg, title, sub, short_lbl, on, alert) = match spec.kind {
                TileKind::Wifi => (
                    0_u8,
                    "ctrl-wifi",
                    ICON_WIFI_SVG,
                    "Wi-Fi",
                    if wifi_on { sys.network.label.as_str() } else { "Off" },
                    "Wi-Fi",
                    wifi_on,
                    false,
                ),
                TileKind::Bluetooth => (
                    1_u8,
                    "ctrl-bt",
                    ICON_BT_SVG,
                    "Bluetooth",
                    if bt_on { sys.bluetooth.alias.as_str() } else { "Off" },
                    "BT",
                    bt_on,
                    false,
                ),
                TileKind::Dnd => (
                    2_u8,
                    "ctrl-dnd",
                    ICON_DND_SVG,
                    "Do Not Disturb",
                    if self.dnd_enabled { "Silenced" } else { "Allow All" },
                    "DND",
                    self.dnd_enabled,
                    self.dnd_enabled,
                ),
                TileKind::Theme => (
                    3_u8,
                    "ctrl-pol",
                    ICON_THEME_SVG,
                    "Polarity",
                    if dark { "Dark Mode" } else { "Light Mode" },
                    if dark { "Dark" } else { "Light" },
                    !dark,
                    false,
                ),
                TileKind::Material => (
                    4_u8,
                    "ctrl-mat",
                    ICON_BLUR_SVG,
                    "Surface",
                    if config.theme.material == Material::Blur {
                        "Frosted Blur"
                    } else {
                        "Matte Solid"
                    },
                    if config.theme.material == Material::Blur {
                        "Frosted"
                    } else {
                        "Matte"
                    },
                    config.theme.material == Material::Blur,
                    false,
                ),
                TileKind::PowerProfile => (
                    5_u8,
                    "ctrl-perf",
                    ICON_PERF_SVG,
                    "Power Mode",
                    pprof.short_label(),
                    pprof.short_label(),
                    perf_active,
                    pprof == PowerProfile::Performance,
                ),
                TileKind::MicMute => (
                    6_u8,
                    if self.mic_muted { "ctrl-mic-m" } else { "ctrl-mic" },
                    if self.mic_muted {
                        ICON_MIC_MUTE_SVG
                    } else {
                        ICON_MIC_SVG
                    },
                    "Microphone",
                    if self.mic_muted { "Muted" } else { "Live Input" },
                    if self.mic_muted { "Muted" } else { "Mic" },
                    self.mic_muted,
                    self.mic_muted,
                ),
                TileKind::Caffeine => (
                    7_u8,
                    "ctrl-caff",
                    ICON_CAFFEINE_SVG,
                    "Keep Awake",
                    if config.power.inhibit_idle_lock {
                        "Lock Inhibited"
                    } else {
                        "Auto-Lock On"
                    },
                    if config.power.inhibit_idle_lock {
                        "Awake"
                    } else {
                        "Idle"
                    },
                    config.power.inhibit_idle_lock,
                    false,
                ),
                TileKind::NightLight => (
                    8_u8,
                    "ctrl-night",
                    ICON_NIGHT_SVG,
                    "Night Light",
                    night_sub,
                    "Night",
                    config.nightlight.enabled,
                    false,
                ),
            };

            let bg = if alert {
                ttint
            } else if on {
                tint
            } else {
                elev_sub
            };
            let accent = if alert {
                tokens.sig_tertiary
            } else if on {
                tokens.sig_vivid
            } else {
                tokens.text_muted
            };

            if spec.span >= 2 {
                // 2x1 Hero Tile
                let badge: Element = if spec.kind == TileKind::Wifi {
                    let wifi_v = tokens.sig_vivid;
                    canvas(Arc::new(
                        move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
                            let phys = rect.snap_physical(scale);
                            let bw = snap_hairline_px(2.5, scale);
                            let gap = snap_hairline_px(2.0, scale);
                            for (i, h_frac) in [0.35_f32, 0.55, 0.78, 1.0].iter().enumerate() {
                                let bh = ((phys.h as f32) * h_frac).round().max(2.0) as i32;
                                let bx = phys.x + (i as i32) * (bw + gap);
                                cmds.push(PaintCmd::SolidQuad {
                                    rect: PhysicalRect {
                                        x: bx,
                                        y: phys.y + phys.h - bh,
                                        w: bw,
                                        h: bh,
                                    },
                                    color: if wifi_on { wifi_v } else { hair },
                                });
                            }
                        },
                    ))
                    .w(20.0)
                    .h(12.0)
                } else if on || alert {
                    square(5.0, accent)
                } else {
                    row().w(5.0).h(5.0)
                };

                let w_2x1 = unit_w * 2.0 + tile_gap;
                col()
                    .w(w_2x1)
                    .shrink(0.0)
                    .h(row_h)
                    .p(12.0)
                    .justify_between()
                    .bg(bg)
                    .hover_bg(if on || alert { bg } else { zone_hi })
                    .id(WidgetId::ControlToggle(id))
                    .children([
                        row().full_w().align_center().justify_between().children([
                            svg_icon(icon_k, svg, 16.0, accent),
                            badge,
                        ]),
                        col().gap(1.0).clip().children([
                            text(
                                title,
                                if on || alert {
                                    FontRole::SansMedium
                                } else {
                                    FontRole::SansRegular
                                },
                                13.0,
                                if alert {
                                    tokens.sig_tertiary
                                } else if on {
                                    tokens.text_primary
                                } else {
                                    tokens.text_secondary
                                },
                            ),
                            text(
                                sub,
                                FontRole::SansRegular,
                                11.0,
                                if on {
                                    tokens.text_secondary
                                } else {
                                    tokens.text_muted
                                },
                            ),
                        ]),
                    ])
            } else {
                // 1x1 Toggle Tile (strictly 1 column wide; stretches vertically only if paired on a 2x1 row)
                col()
                    .w(unit_w)
                    .shrink(0.0)
                    .h(row_h)
                    .p(8.0)
                    .align_center()
                    .justify_center()
                    .gap(5.0)
                    .bg(bg)
                    .hover_bg(if on || alert { bg } else { zone_hi })
                    .id(WidgetId::ControlToggle(id))
                    .children([
                        svg_icon(icon_k, svg, 15.0, accent),
                        text(
                            short_lbl,
                            if on || alert {
                                FontRole::SansMedium
                            } else {
                                FontRole::SansRegular
                            },
                            10.5,
                            if alert {
                                tokens.sig_tertiary
                            } else if on {
                                tokens.text_primary
                            } else {
                                tokens.text_secondary
                            },
                        ),
                    ])
            }
        };

        let packed_rows = pack_tile_rows(&config.controls.tiles);
        let mut tiles_grid = col().full_w().gap(6.0);
        for row_specs in packed_rows {
            let rh = row_height_px(&row_specs) as f32;
            let mut row_el = row().full_w().gap(6.0);
            for spec in row_specs {
                row_el = row_el.child(build_tile(spec, rh));
            }
            tiles_grid = tiles_grid.child(row_el);
        }

        // 3. Configurable Full-Bleed 42px Recessed Meter Faders (`volume`, optional `mic`, `brightness`)
        let vol_over = !self.muted && self.volume_pct > config.controls.overdrive_threshold_pct;
        let vol_blade = if self.muted || vol_over {
            tokens.sig_tertiary
        } else {
            tokens.sig_vivid
        };
        let vol_fill = if self.muted || vol_over {
            ttint
        } else {
            tokens.sig_vivid.with_alpha_f32(if dark { 0.24 } else { 0.18 })
        };
        let vol_frac = if self.muted {
            0.0
        } else {
            (self.volume_pct as f32 / 100.0).clamp(0.0, 1.0)
        };

        let mut sliders_col = col().full_w().gap(6.0);
        for slider_key in resolve_sliders(&config.controls.sliders) {
            let fader = match slider_key {
                "mic" => {
                    let mic_blade = if self.mic_muted {
                        tokens.sig_tertiary
                    } else {
                        tokens.sig_vivid
                    };
                    let mic_fill = if self.mic_muted {
                        ttint
                    } else {
                        tokens.sig_vivid.with_alpha_f32(if dark { 0.20 } else { 0.16 })
                    };
                    let mic_frac = if self.mic_muted {
                        0.0
                    } else {
                        (self.mic_pct as f32 / 100.0).clamp(0.0, 1.0)
                    };
                    build_full_bleed_fader(
                        WidgetId::ControlSlider(2),
                        Some(WidgetId::Custom("ctrl:mic-mute".into())),
                        if self.mic_muted {
                            "ctrl-mic-mute"
                        } else {
                            "ctrl-mic"
                        },
                        if self.mic_muted {
                            ICON_MIC_MUTE_SVG
                        } else {
                            ICON_MIC_SVG
                        },
                        if self.mic_muted { "Mic Muted" } else { "Input" },
                        if self.mic_muted {
                            "MUTE".into()
                        } else {
                            format!("{}%", self.mic_pct)
                        },
                        mic_frac,
                        self.mic_muted,
                        mic_blade,
                        mic_fill,
                        if self.mic_muted { ttint } else { zone_deep },
                        hair,
                        if self.mic_muted {
                            tokens.sig_tertiary
                        } else {
                            tokens.text_primary
                        },
                        tokens.text_secondary,
                    )
                }
                "brightness" => {
                    let bri_frac = (self.brightness_pct as f32 / 100.0).clamp(0.0, 1.0);
                    build_full_bleed_fader(
                        WidgetId::ControlSlider(1),
                        None,
                        "ctrl-bri",
                        ICON_BRI_SVG,
                        "Display",
                        format!("{}%", self.brightness_pct),
                        bri_frac,
                        false,
                        tokens.sig_secondary,
                        tokens.sig_secondary.with_alpha_f32(if dark { 0.22 } else { 0.16 }),
                        zone_deep,
                        hair,
                        tokens.text_primary,
                        tokens.text_secondary,
                    )
                }
                _ => build_full_bleed_fader(
                    WidgetId::ControlSlider(0),
                    Some(WidgetId::ControlMuteToggle),
                    if self.muted { "ctrl-mute" } else { "ctrl-vol" },
                    if self.muted { ICON_MUTE_SVG } else { ICON_VOL_SVG },
                    if self.muted {
                        "Muted"
                    } else if vol_over {
                        "Overdrive"
                    } else {
                        "Output"
                    },
                    if self.muted {
                        "MUTE".into()
                    } else {
                        format!("{}%", self.volume_pct)
                    },
                    vol_frac,
                    self.muted,
                    vol_blade,
                    vol_fill,
                    if self.muted { ttint } else { zone_deep },
                    hair,
                    if self.muted || vol_over {
                        tokens.sig_tertiary
                    } else {
                        tokens.text_primary
                    },
                    tokens.text_secondary,
                ),
            };
            sliders_col = sliders_col.child(fader);
        }

        let mut top_zone = col()
            .full_w()
            .px(22.0)
            .py(18.0)
            .gap(10.0)
            .child(header);
        if let Some((action, _)) = self.armed_power {
            let prompt = match action {
                SystemPowerAction::Reboot => "CONFIRM REBOOT?",
                SystemPowerAction::PowerOff => "CONFIRM POWER OFF?",
                SystemPowerAction::Logout => "CONFIRM LOG OUT?",
            };
            let confirm_bar = row()
                .full_w()
                .h(30.0)
                .px(10.0)
                .align_center()
                .justify_between()
                .bg(ttint)
                .border_all(1.0, tokens.sig_tertiary)
                .children([
                    text(prompt, FontRole::Mono, 10.0, tokens.sig_tertiary),
                    row().align_center().gap(6.0).children([
                        row()
                            .h(22.0)
                            .px(8.0)
                            .align_center()
                            .hover_bg(elev_sub)
                            .id(WidgetId::Custom("ctrl:power-cancel".into()))
                            .child(text("CANCEL", FontRole::Mono, 9.5, tokens.text_secondary)),
                        row()
                            .h(22.0)
                            .px(8.0)
                            .align_center()
                            .bg(tokens.sig_tertiary)
                            .id(WidgetId::Custom("ctrl:power-confirm".into()))
                            .child(text("CONFIRM", FontRole::Mono, 9.5, tokens.on_vivid)),
                    ]),
                ]);
            top_zone = top_zone.child(confirm_bar);
        }
        top_zone = top_zone.children([tiles_grid, sliders_col]);

        // 5. Zero-Poll Performance Monitor (Full-Panel 16x16 Graticule + Live CPU & MEM)
        let tel = self.sampler.snapshot().clone();
        let cpu_hist = tel.cpu_history.clone();
        let sig_v = tokens.sig_vivid;
        let sig_s = tokens.sig_secondary;
        let sig_t = tokens.sig_tertiary;

        let cpu_spark = canvas(Arc::new(
            move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
                let phys = rect.snap_physical(scale);
                let n = cpu_hist.len().max(1);
                let step = phys.w as f32 / n as f32;
                let gap = snap_hairline_px(2.0, scale) as f32;
                for (i, &pct) in cpu_hist.iter().enumerate() {
                    let x0 = phys.x + (i as f32 * step).round() as i32;
                    let x1 = phys.x + ((i as f32 + 1.0) * step - gap).round() as i32;
                    let bw = (x1 - x0).max(1);
                    let frac = (pct / 100.0).clamp(0.08, 1.0);
                    let bh = ((phys.h as f32) * frac).round().max(2.0) as i32;
                    let col = if pct >= 80.0 {
                        sig_t
                    } else if pct >= 30.0 {
                        sig_v
                    } else if pct >= 2.0 {
                        sig_v.with_alpha_f32(0.58)
                    } else {
                        hair
                    };
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: x0,
                            y: phys.y + phys.h - bh,
                            w: bw,
                            h: bh,
                        },
                        color: col,
                    });
                }
            },
        ))
        .full_w()
        .h(32.0);

        let used_frac = tel.mem_used_pct / 100.0;
        let cache_frac = tel.mem_cached_pct / 100.0;
        let mem_alloc = canvas(Arc::new(
            move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
                let phys = rect.snap_physical(scale);
                let slots = 18_usize;
                let used_slots = ((slots as f32) * used_frac).round() as usize;
                let cache_slots = ((slots as f32) * cache_frac).round() as usize;
                let step = phys.w as f32 / slots as f32;
                let gap = snap_hairline_px(2.0, scale) as f32;
                for i in 0..slots {
                    let x0 = phys.x + (i as f32 * step).round() as i32;
                    let x1 = phys.x + ((i as f32 + 1.0) * step - gap).round() as i32;
                    let bw = (x1 - x0).max(1);
                    let (bh_frac, col) = if i < used_slots {
                        (0.74_f32, sig_s)
                    } else if i < used_slots + cache_slots {
                        (0.52_f32, sig_s.with_alpha_f32(0.36))
                    } else {
                        (0.40_f32, hair)
                    };
                    let bh = ((phys.h as f32) * bh_frac).round().max(2.0) as i32;
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: x0,
                            y: phys.y + phys.h - bh,
                            w: bw,
                            h: bh,
                        },
                        color: col,
                    });
                }
            },
        ))
        .full_w()
        .h(32.0);

        let perf_zone = row()
            .full_w()
            .px(22.0)
            .py(15.0)
            .gap(18.0)
            .bg(zone_hi)
            .bg_canvas(Arc::new(move |rect, scale, cmds| {
                draw_graticule(rect.snap_physical(scale), scale, grid_col, cmds);
            }))
            .border_top(1.0, hair)
            .children([
                col().grow(1.0).gap(6.0).children([
                    row().full_w().align_center().justify_between().children([
                        text("CPU", FontRole::Mono, 10.0, tokens.text_muted),
                        text(
                            format!("{:.0}%", tel.cpu_pct),
                            FontRole::SansLight,
                            21.0,
                            tokens.text_primary,
                        ),
                    ]),
                    cpu_spark,
                    row().full_w().justify_between().children([
                        text("24S", FontRole::Mono, 9.5, tokens.text_muted),
                        text(
                            format!("LD {:.2}", tel.load_avg_1m),
                            FontRole::Mono,
                            9.5,
                            tokens.text_muted,
                        ),
                    ]),
                ]),
                col().grow(1.0).gap(6.0).children([
                    row().full_w().align_center().justify_between().children([
                        text("MEM", FontRole::Mono, 10.0, tokens.text_muted),
                        text(
                            format!("{:.1}G", tel.mem_used_gb),
                            FontRole::SansLight,
                            21.0,
                            tokens.text_primary,
                        ),
                    ]),
                    mem_alloc,
                    row().full_w().justify_between().children([
                        text(
                            format!("CACHE {:.1}G", tel.mem_cached_gb),
                            FontRole::Mono,
                            9.5,
                            tokens.text_muted,
                        ),
                        text(
                            format!("{:.0}G", tel.mem_total_gb),
                            FontRole::Mono,
                            9.5,
                            tokens.text_muted,
                        ),
                    ]),
                ]),
            ]);

        // 6. Footer: 6-color live OKLCH swatches + Scheme Switcher
        let swatch_colors = [
            tokens.sig_vivid,
            tokens.sig_secondary,
            tokens.sig_tertiary,
            tokens.sig_soft,
            tokens.surface_base,
            tokens.text_primary,
        ];
        let mut swatches = row().align_center().gap(3.0);
        for c in swatch_colors {
            swatches = swatches.child(row().w(13.0).h(7.0).bg(c).border_all(1.0, hair));
        }

        let cur_scheme = config.theme.scheme.trim().to_ascii_lowercase();
        let scheme_defs: [(u8, &str, &str); 5] = [
            (0, "vivid", "Viv"),
            (1, "adjacent", "Adj"),
            (2, "industrial", "Ind"),
            (3, "obsidian", "Obs"),
            (4, "chalk", "Chk"),
        ];
        let mut scheme_row = row().align_center().gap(10.0);
        for (idx, key, label) in scheme_defs {
            let is_on = cur_scheme == key;
            let mut btn = row()
                .py(2.0)
                .px(2.0)
                .hover_bg(elev_sub)
                .id(WidgetId::ControlScheme(idx))
                .child(text(
                    label,
                    if is_on { FontRole::SansMedium } else { FontRole::SansRegular },
                    10.5,
                    if is_on { tokens.text_primary } else { tokens.text_muted },
                ));
            if is_on {
                btn = btn.border_bottom(2.0, tokens.sig_vivid);
            }
            scheme_row = scheme_row.child(btn);
        }

        let footer = row()
            .full_w()
            .px(22.0)
            .py(12.0)
            .align_center()
            .justify_between()
            .bg(zone_deep)
            .border_top(1.0, hair)
            .children([swatches, scheme_row]);

        apply_surface_chrome(
            col()
                .w(logical_w)
                .h(logical_h)
                .children([top_zone, spacer(), perf_zone, footer]),
            &v2,
            V2Metrics::CORNER_TICK_PX,
            config.theme.outline_1px,
        )
    }
}

fn draw_graticule(phys: PhysicalRect, scale: f32, col: Rgba8, cmds: &mut Vec<PaintCmd>) {
    let step = ((16.0 * scale).round() as i32).max(8);
    let line_t = snap_hairline_px(1.0, scale);
    let mut x = phys.x + step;
    while x < phys.x + phys.w {
        cmds.push(PaintCmd::SolidQuad {
            rect: PhysicalRect {
                x,
                y: phys.y,
                w: line_t,
                h: phys.h,
            },
            color: col,
        });
        x += step;
    }
    let mut y = phys.y + step;
    while y < phys.y + phys.h {
        cmds.push(PaintCmd::SolidQuad {
            rect: PhysicalRect {
                x: phys.x,
                y,
                w: phys.w,
                h: line_t,
            },
            color: col,
        });
        y += step;
    }
}

/// Full-bleed 42px recessed meter fader matching Stage 2 `surfaces.css .mf` 1:1.
#[allow(clippy::too_many_arguments)]
fn build_full_bleed_fader(
    slider_id: WidgetId,
    mute_id: Option<WidgetId>,
    icon_key: &str,
    icon_svg: &'static str,
    label: &str,
    value_text: String,
    frac: f32,
    is_muted: bool,
    blade_col: Rgba8,
    fill_col: Rgba8,
    bg_col: Rgba8,
    tick_col: Rgba8,
    head_col: Rgba8,
    sub_col: Rgba8,
) -> Element {
    let mut icon_btn = row()
        .w(24.0)
        .h(24.0)
        .align_center()
        .justify_center()
        .shrink(0.0)
        .child(svg_icon(icon_key, icon_svg, 15.0, head_col));
    if let Some(mid) = mute_id {
        icon_btn = icon_btn.id(mid);
    }

    row()
        .full_w()
        .h(42.0)
        .px(14.0)
        .align_center()
        .justify_between()
        .bg(bg_col)
        .bg_canvas(Arc::new(
            move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
                let phys = rect.snap_physical(scale);
                let fill_w = if is_muted {
                    0
                } else {
                    ((phys.w as f32) * frac).round() as i32
                };
                if fill_w > 0 {
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: phys.x,
                            y: phys.y,
                            w: fill_w,
                            h: phys.h,
                        },
                        color: fill_col,
                    });
                }
                // Crisp 2px vertical Signal Blade (left edge when muted, fill edge otherwise)
                let blade_w = snap_hairline_px(2.0, scale);
                let blade_x = if is_muted {
                    phys.x
                } else {
                    (phys.x + fill_w - blade_w).max(phys.x)
                };
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: blade_x,
                        y: phys.y,
                        w: blade_w,
                        h: phys.h,
                    },
                    color: blade_col,
                });
                // Subtle bottom ruler ticks (20/40/60/80%)
                let tick_h = snap_hairline_px(4.0, scale);
                let tick_w = snap_hairline_px(1.0, scale);
                for step in 1..5 {
                    let tx = phys.x + ((phys.w as f32) * (step as f32) * 0.2).round() as i32;
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: tx,
                            y: phys.y + phys.h - tick_h,
                            w: tick_w,
                            h: tick_h,
                        },
                        color: tick_col,
                    });
                }
            },
        ))
        .id(slider_id)
        .children([
            row().align_center().gap(8.0).children([
                icon_btn,
                text(label, FontRole::SansRegular, 11.5, if is_muted { head_col } else { sub_col }),
            ]),
            text(
                value_text,
                if is_muted { FontRole::Mono } else { FontRole::SansLight },
                if is_muted { 11.5 } else { 20.0 },
                head_col,
            ),
        ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_night_light_tile_and_reports_warm_state() {
        let now = Instant::now();
        let settled = now + Duration::from_millis(300);
        let motion = MotionSpec::default();
        let tokens = sigv_chroma::static_preset(sigv_chroma::ChromaScheme::Obsidian)
            .for_polarity(sigv_chroma::ChromaPolarity::Dark)
            .clone();
        let sys = SystemSnapshot::default();
        let mut ctrl = ControlController::default();
        ctrl.open(motion, now);
        ctrl.tick(motion, settled);

        let mut cfg = SigvConfig::default();
        assert!(cfg.controls.tiles.iter().any(|t| t.starts_with("night_light")));
        cfg.nightlight.enabled = true;
        cfg.nightlight.schedule = NightLightSchedule::Time;
        cfg.nightlight.start = "21:00".into();
        cfg.nightlight.end = "07:00".into();
        let h = ctrl.computed_height(&cfg);
        let el = ctrl.build_element(&cfg, &tokens, &sys, CTRL_W as f32, h as f32);

        let mut engine = sigv_render::atlas::TextAndAtlasEngine::new();
        let scene = sigv_render::layout::compute_scene(
            el,
            Some(CTRL_W as f32),
            Some(h as f32),
            1.25,
            None,
            &mut engine,
        );
        assert!(
            scene
                .hits
                .iter()
                .any(|hit| hit.id == WidgetId::ControlToggle(8)),
            "Night Light tile must be hit-testable"
        );

        if let Ok(mut renderer) = sigv_render::snapshot::OffscreenRenderer::new() {
            let el = ctrl.build_element(&cfg, &tokens, &sys, CTRL_W as f32, h as f32);
            let out = std::path::PathBuf::from("/tmp/sigv-control-night-light.png");
            renderer
                .render_element_to_png(
                    el,
                    CTRL_W,
                    h,
                    1.25,
                    Rgba8::rgb(12, 14, 18),
                    sigv_render::layout::SceneInteraction::default(),
                    &out,
                )
                .expect("render night light control png");
            assert!(out.exists());
        }
    }

    #[test]
    fn renders_editable_tiles_and_power_confirm_guard_png() {
        let now = Instant::now();
        let settled = now + Duration::from_millis(300);
        let motion = MotionSpec::default();
        let tokens = sigv_chroma::static_preset(sigv_chroma::ChromaScheme::Obsidian)
            .for_polarity(sigv_chroma::ChromaPolarity::Dark)
            .clone();

        let mut sys = SystemSnapshot::default();
        sys.network.label = "HomeFiber-5G".into();
        sys.bluetooth.alias = "WH-1000XM5".into();
        sys.power_profile = PowerProfile::Performance;

        let mut ctrl = ControlController::default();
        ctrl.open(motion, now);
        ctrl.tick(motion, settled);

        // Armed PowerOff state grows height cleanly and confirms once
        let base_h = ctrl.computed_height(&SigvConfig::default());
        assert_eq!(base_h, 576);
        ctrl.arm_power(SystemPowerAction::PowerOff, settled);
        let armed_spec = ctrl
            .overlay_spec(&SigvConfig::default(), motion, settled)
            .expect("armed spec");
        assert_eq!(armed_spec.height, base_h + 40);

        let mut cfg_default = SigvConfig::default();
        cfg_default.theme.material = Material::Matte;
        let el_armed = ctrl.build_element(
            &cfg_default,
            &tokens,
            &sys,
            CTRL_W as f32,
            armed_spec.height as f32,
        );
        assert_eq!(ctrl.confirm_power(), Some(SystemPowerAction::PowerOff));
        assert_eq!(ctrl.confirm_power(), None);

        // Upward-growing 3-row mixed 4-unit grid (2+1+1, 2+2, 1+1) + 3rd Mic fader
        let mut cfg_custom = cfg_default.clone();
        cfg_custom.controls.tiles = vec![
            "wifi:2".into(),
            "dnd:1".into(),
            "theme:1".into(),
            "bluetooth:2".into(),
            "power_profile:2".into(),
            "material:1".into(),
            "mic_mute:1".into(),
        ];
        cfg_custom.controls.sliders = vec!["volume".into(), "mic".into(), "brightness".into()];
        let grown_h = ctrl.computed_height(&cfg_custom);
        assert!(grown_h > base_h + 40, "expected upward growth: {grown_h} vs {base_h}");
        let el_custom =
            ctrl.build_element(&cfg_custom, &tokens, &sys, CTRL_W as f32, grown_h as f32);

        if let Ok(mut renderer) = sigv_render::snapshot::OffscreenRenderer::new() {
            let canvas_h = grown_h.max(armed_spec.height) + 40;
            let sheet = row()
                .w(852.0)
                .h(canvas_h as f32)
                .p(20.0)
                .gap(20.0)
                .children([el_armed, el_custom]);
            let out = std::path::PathBuf::from("/tmp/sigv-control-s1-check.png");
            renderer
                .render_element_to_png(
                    sheet,
                    852,
                    canvas_h,
                    1.25,
                    Rgba8::rgb(12, 14, 18),
                    sigv_render::layout::SceneInteraction::default(),
                    &out,
                )
                .expect("render control s1 png");
        }
    }
}
