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
use sigv_config::{BarEdge, Material, Polarity, SigvConfig};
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
use sigv_sys::SystemSnapshot;
use sigv_sys::proc_metrics::CpuMemSampler;

const CTRL_W: u32 = 396;
const CTRL_H: u32 = 496;
const SAMPLE_INTERVAL_MS: u64 = 1000;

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

const ICON_BAT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="1.5" y="4" width="11.5" height="8"/>
  <rect x="13.5" y="6.2" width="1.5" height="3.6" fill="#ffffff" stroke="none"/>
  <rect x="3.5" y="6" width="6" height="4" fill="#ffffff" stroke="none"/>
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
    pub dnd_enabled: bool,
    pub performance_mode: bool,
    pub volume_pct: u32,
    pub muted: bool,
    pub brightness_pct: u32,
}

impl Default for ControlController {
    fn default() -> Self {
        let now = Instant::now();
        let (vol, muted) = sigv_sys::audio::read_audio_volume().unwrap_or((68, false));
        let bri = sigv_sys::audio::read_backlight_pct().unwrap_or(76);
        Self {
            phase: PanelPhase::Closed,
            phase_started: now,
            sampler: CpuMemSampler::default(),
            last_sampled: now,
            dnd_enabled: false,
            performance_mode: false,
            volume_pct: vol.min(100),
            muted,
            brightness_pct: bri.min(100),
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

    pub fn tick(&mut self, motion: MotionSpec, now: Instant) -> bool {
        let mut changed = false;
        match self.phase {
            PanelPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = PanelPhase::Open;
                    changed = true;
                }
            }
            PanelPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = PanelPhase::Closed;
                    changed = true;
                }
            }
            PanelPhase::Open => {
                if now.saturating_duration_since(self.last_sampled)
                    >= Duration::from_millis(SAMPLE_INTERVAL_MS)
                {
                    self.sampler.sample();
                    self.last_sampled = now;
                    changed = true;
                }
            }
            PanelPhase::Closed => {}
        }
        changed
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
        Some(OverlaySpec {
            id: SurfaceId::Control,
            layer: OverlayLayer::Overlay,
            anchor,
            margin,
            width: CTRL_W,
            height: CTRL_H,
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

        // 1. Header ("Control" + battery pill + lock / reload / power actions)
        let bat_pct = sys.battery.percentage.round() as u32;
        let bat_label = if sys.battery.charging {
            format!("+{bat_pct}%")
        } else {
            format!("{bat_pct}%")
        };
        let header = row().full_w().align_center().justify_between().children([
            text("Control", FontRole::SansLight, 27.0, tokens.text_primary),
            row().align_center().gap(8.0).children([
                row().align_center().gap(5.0).children([
                    svg_icon("ctrl-bat", ICON_BAT_SVG, 14.0, tokens.text_secondary),
                    text(bat_label, FontRole::Mono, 11.5, tokens.text_secondary),
                ]),
                row().w(1.0).h(14.0).bg(hair),
                row().align_center().gap(2.0).children([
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
                        .id(WidgetId::ControlPower(2))
                        .child(svg_icon("ctrl-reload", ICON_RELOAD_SVG, 13.5, tokens.text_muted)),
                    row()
                        .w(28.0)
                        .h(28.0)
                        .align_center()
                        .justify_center()
                        .hover_bg(ttint)
                        .id(WidgetId::ControlPower(1))
                        .child(svg_icon("ctrl-pwr", ICON_POWER_SVG, 13.5, tokens.sig_tertiary)),
                ]),
            ]),
        ]);

        // 2. C2 Bento Top Row: 1.56fr Wi-Fi Hero + 1fr Bluetooth
        let wifi_on = sys.network.wifi_enabled;
        let wifi_v = tokens.sig_vivid;
        let wifi_bars = canvas(Arc::new(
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
        .h(12.0);

        let wifi_tile = col()
            .grow(1.56)
            .h(76.0)
            .p(12.0)
            .justify_between()
            .bg(if wifi_on { tint } else { elev_sub })
            .hover_bg(if wifi_on { tint } else { zone_hi })
            .id(WidgetId::ControlToggle(0))
            .children([
                row().full_w().align_center().justify_between().children([
                    svg_icon(
                        "ctrl-wifi",
                        ICON_WIFI_SVG,
                        16.0,
                        if wifi_on { tokens.sig_vivid } else { tokens.text_muted },
                    ),
                    wifi_bars,
                ]),
                col().gap(1.0).children([
                    text(
                        "Wi-Fi",
                        if wifi_on { FontRole::SansMedium } else { FontRole::SansRegular },
                        13.0,
                        if wifi_on { tokens.text_primary } else { tokens.text_secondary },
                    ),
                    text(
                        &sys.network.label,
                        FontRole::SansRegular,
                        11.0,
                        if wifi_on { tokens.text_secondary } else { tokens.text_muted },
                    ),
                ]),
            ]);

        let bt_on = sys.bluetooth.powered;
        let bt_tile = col()
            .grow(1.0)
            .h(76.0)
            .p(12.0)
            .justify_between()
            .bg(if bt_on { tint } else { elev_sub })
            .hover_bg(if bt_on { tint } else { zone_hi })
            .id(WidgetId::ControlToggle(1))
            .children([
                row().full_w().align_center().justify_between().children([
                    svg_icon(
                        "ctrl-bt",
                        ICON_BT_SVG,
                        16.0,
                        if bt_on { tokens.sig_vivid } else { tokens.text_muted },
                    ),
                    if bt_on {
                        square(5.0, tokens.sig_vivid)
                    } else {
                        row().w(5.0).h(5.0)
                    },
                ]),
                col().gap(1.0).children([
                    text(
                        "Bluetooth",
                        if bt_on { FontRole::SansMedium } else { FontRole::SansRegular },
                        13.0,
                        if bt_on { tokens.text_primary } else { tokens.text_secondary },
                    ),
                    text(
                        if bt_on { sys.bluetooth.alias.as_str() } else { "Off" },
                        FontRole::SansRegular,
                        11.0,
                        if bt_on { tokens.text_secondary } else { tokens.text_muted },
                    ),
                ]),
            ]);

        let bento_top = row().full_w().gap(6.0).children([wifi_tile, bt_tile]);

        // 3. 4-Column Quick Toggles (DND, Dark/Light, Frosted/Matte, Perf)
        let mk_sq = |id: u8, icon_k: &str, svg: &'static str, lbl: &str, on: bool, alert: bool| {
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
            col()
                .grow(1.0)
                .h(58.0)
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
                        lbl,
                        if on || alert { FontRole::SansMedium } else { FontRole::SansRegular },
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
        };

        let bento_row4 = row().full_w().gap(6.0).children([
            mk_sq(2, "ctrl-dnd", ICON_DND_SVG, "DND", self.dnd_enabled, self.dnd_enabled),
            mk_sq(
                3,
                "ctrl-pol",
                ICON_THEME_SVG,
                if dark { "Dark" } else { "Light" },
                !dark,
                false,
            ),
            mk_sq(
                4,
                "ctrl-mat",
                ICON_BLUR_SVG,
                if config.theme.material == Material::Blur {
                    "Frosted"
                } else {
                    "Matte"
                },
                config.theme.material == Material::Blur,
                false,
            ),
            mk_sq(
                5,
                "ctrl-perf",
                ICON_PERF_SVG,
                if self.performance_mode { "Perf" } else { "Auto" },
                self.performance_mode,
                false,
            ),
        ]);

        // 4. Dual Full-Bleed 42px Recessed Draggable Meter Faders (1:1 Stage 2 `.mf`)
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
        let vol_fader = build_full_bleed_fader(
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
        );

        let bri_frac = (self.brightness_pct as f32 / 100.0).clamp(0.0, 1.0);
        let bri_fader = build_full_bleed_fader(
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
        );

        let top_zone = col()
            .full_w()
            .px(22.0)
            .py(18.0)
            .gap(10.0)
            .children([
                header,
                bento_top,
                bento_row4,
                col().full_w().gap(6.0).children([vol_fader, bri_fader]),
            ]);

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
