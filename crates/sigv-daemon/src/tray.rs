//! `sigv-tray` — T2 Minimal Horizontal SNI Icon Strip (`SURFACES.md §1.5`).
//!
//! Renders crisp 15px 1.5px-stroke geometric SVG icons inside 38x38px square cells with
//! active 4x2px `sig-vivid` bottom blades aligned directly above the bar's tray zone.

use std::time::Instant;

use sigv_chroma::{PolarityTokens, Rgba8};
use sigv_config::{BarEdge, Material, Polarity, SigvConfig};
use sigv_motion::MotionSpec;
use sigv_render::SurfaceId;
use sigv_render::atlas::FontRole;
use sigv_render::kit::apply_surface_chrome;
use sigv_render::layout::{Element, WidgetId, col, row, svg_icon, text};
use sigv_render::tokens::{V2Metrics, V2Tokens};
use sigv_render::wayland::{
    CurtainEdge, LogicalMotionTransform, OverlayAnchor, OverlayLayer, OverlaySpec,
};
use sigv_sys::TrayItem;

const TRAY_H: u32 = 46;

const ICON_IME_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="2" y="3.5" width="12" height="9"/>
  <line x1="4.5" y1="6.5" x2="6" y2="6.5"/>
  <line x1="7.5" y1="6.5" x2="9" y2="6.5"/>
  <line x1="10.5" y1="6.5" x2="11.5" y2="6.5"/>
  <line x1="5" y1="9.5" x2="11" y2="9.5"/>
</svg>"##;

const ICON_NET_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M2 6.5 L8 2.5 L14 6.5"/>
  <path d="M4.5 9.5 L8 7 L11.5 9.5"/>
  <rect x="7" y="11.5" width="2" height="2" fill="#ffffff" stroke="none"/>
</svg>"##;

const ICON_PROXY_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="2.5" y="2.5" width="11" height="11"/>
  <line x1="2.5" y1="8" x2="13.5" y2="8"/>
  <line x1="8" y1="2.5" x2="8" y2="13.5"/>
</svg>"##;

const ICON_SHIELD_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M8 2 L13 4 V8.5 L8 13.5 L3 8.5 V4 Z"/>
</svg>"##;

const ICON_BT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M5 4.5 L11.5 10.5 L8 13.5 V2.5 L11.5 5.5 L5 11.5"/>
</svg>"##;

const ICON_APP_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="2.5" y="2.5" width="4.5" height="4.5"/>
  <rect x="9" y="2.5" width="4.5" height="4.5"/>
  <rect x="2.5" y="9" width="4.5" height="4.5"/>
  <rect x="9" y="9" width="4.5" height="4.5"/>
</svg>"##;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TrayPhase {
    Closed,
    Entering,
    Open,
    Exiting,
}

#[derive(Debug)]
pub struct TrayController {
    phase: TrayPhase,
    phase_started: Instant,
    selected_id: Option<String>,
}

impl Default for TrayController {
    fn default() -> Self {
        Self {
            phase: TrayPhase::Closed,
            phase_started: Instant::now(),
            selected_id: None,
        }
    }
}

impl TrayController {
    pub fn is_mapped(&self) -> bool {
        self.phase != TrayPhase::Closed
    }

    pub fn is_open_or_entering(&self) -> bool {
        matches!(self.phase, TrayPhase::Open | TrayPhase::Entering)
    }

    pub fn toggle(&mut self, motion: MotionSpec, now: Instant) {
        if self.is_open_or_entering() {
            self.close(motion, now);
        } else {
            self.open(motion, now);
        }
    }

    pub fn open(&mut self, motion: MotionSpec, now: Instant) {
        self.phase = if motion.enter_ms == 0 {
            TrayPhase::Open
        } else {
            TrayPhase::Entering
        };
        self.phase_started = now;
    }

    pub fn close(&mut self, motion: MotionSpec, now: Instant) {
        if self.phase == TrayPhase::Closed {
            return;
        }
        self.phase = if motion.exit_ms == 0 {
            TrayPhase::Closed
        } else {
            TrayPhase::Exiting
        };
        self.phase_started = now;
    }

    pub fn activate_item(&mut self, id: String) {
        if self.selected_id.as_deref() == Some(id.as_str()) {
            self.selected_id = None;
        } else {
            self.selected_id = Some(id);
        }
    }

    pub fn is_animating(&self, motion: MotionSpec, now: Instant) -> bool {
        match self.phase {
            TrayPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            TrayPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            _ => false,
        }
    }

    pub fn tick(&mut self, motion: MotionSpec, now: Instant) -> bool {
        match self.phase {
            TrayPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = TrayPhase::Open;
                    return true;
                }
            }
            TrayPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = TrayPhase::Closed;
                    return true;
                }
            }
            _ => {}
        }
        false
    }

    pub fn overlay_spec(
        &self,
        config: &SigvConfig,
        items: &[TrayItem],
        motion: MotionSpec,
        now: Instant,
    ) -> Option<OverlaySpec> {
        if self.phase == TrayPhase::Closed {
            return None;
        }

        let count = items.len().clamp(1, 8) as u32;
        let width = (16 + count * 38 + count.saturating_sub(1) * 4).max(112);

        let gap = V2Metrics::POPOVER_GAP_PX;
        let (anchor, margin, curtain, shift_vec) = match config.bar.edge {
            BarEdge::Bottom => (
                OverlayAnchor::BottomRight,
                (0, 270, gap, 0),
                CurtainEdge::Bottom,
                (0.0, 1.0),
            ),
            BarEdge::Top => (
                OverlayAnchor::TopRight,
                (gap, 270, 0, 0),
                CurtainEdge::Top,
                (0.0, -1.0),
            ),
            BarEdge::Left => (
                OverlayAnchor::BottomLeft,
                (0, 0, 184, gap),
                CurtainEdge::Left,
                (-1.0, 0.0),
            ),
        };

        let progress = match self.phase {
            TrayPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if dur <= 0.0 {
                    1.0
                } else {
                    let t = (now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 / dur)
                        .clamp(0.0, 1.0);
                    motion.enter_curve.sample(t)
                }
            }
            TrayPhase::Open => 1.0,
            TrayPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                if dur <= 0.0 {
                    0.0
                } else {
                    let t = (now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 / dur)
                        .clamp(0.0, 1.0);
                    1.0 - motion.exit_curve.sample(t)
                }
            }
            TrayPhase::Closed => 0.0,
        };

        let rem = 1.0 - progress;
        Some(OverlaySpec {
            id: SurfaceId::Tray,
            layer: OverlayLayer::Overlay,
            anchor,
            margin,
            width,
            height: TRAY_H,
            keyboard_exclusive: false,
            blur_enabled: config.theme.material == Material::Blur,
            blur_rects: Vec::new(),
            input_rects: Vec::new(),
            animating: self.is_animating(motion, now),
            relayout_while_animating: false,
            transform: LogicalMotionTransform {
                offset_x: shift_vec.0 * (motion.shift_px * 0.7) * rem,
                offset_y: shift_vec.1 * (motion.shift_px * 0.7) * rem,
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
        items: &[TrayItem],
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
        let elev_sub = if dark {
            Rgba8::rgba(255, 255, 255, 14)
        } else {
            Rgba8::rgba(12, 16, 24, 14)
        };
        let tint = if dark {
            tokens.sig_soft.with_alpha_f32(0.12)
        } else {
            tokens.sig_soft.with_alpha_f32(0.66)
        };

        let mut strip = apply_surface_chrome(
            row()
                .w(logical_w)
                .h(logical_h)
                .px(8.0)
                .align_center()
                .justify_center()
                .gap(4.0),
            &v2,
            V2Metrics::CORNER_TICK_PX,
            config.theme.outline_1px,
        );

        if items.is_empty() {
            strip = strip.child(text("NO SNI", FontRole::Mono, 10.0, tokens.text_muted));
            return strip;
        }

        for item in items.iter().take(8) {
            let is_sel = self.selected_id.as_deref() == Some(item.id.as_str());
            let (icon_key, icon_svg) = tray_icon_for(&item.label);
            let icon_col = if is_sel {
                tokens.sig_vivid
            } else if item.active {
                tokens.text_primary
            } else {
                tokens.text_secondary
            };
            let mut btn = col()
                .w(38.0)
                .h(38.0)
                .align_center()
                .justify_center()
                .gap(4.0)
                .bg(if is_sel { tint } else { Rgba8::rgba(0, 0, 0, 0) })
                .hover_bg(if is_sel { tint } else { elev_sub })
                .id(WidgetId::TrayItem(item.id.clone()))
                .child(svg_icon(icon_key, icon_svg, 15.0, icon_col));
            if item.active {
                btn = btn.child(row().w(6.0).h(2.0).bg(tokens.sig_vivid));
            }
            strip = strip.child(btn);
        }

        strip
    }
}

fn tray_icon_for(label: &str) -> (&'static str, &'static str) {
    let low = label.to_ascii_lowercase();
    if low.contains("fcitx") || low.contains("ibus") || low.contains("ime") {
        ("tray-ime", ICON_IME_SVG)
    } else if low.contains("nm") || low.contains("net") || low.contains("wifi") {
        ("tray-net", ICON_NET_SVG)
    } else if low.contains("clash") || low.contains("v2ray") || low.contains("proxy") || low.contains("mihomo") {
        ("tray-proxy", ICON_PROXY_SVG)
    } else if low.contains("blue") || low.contains("bt") {
        ("tray-bt", ICON_BT_SVG)
    } else if low.contains("guard") || low.contains("vpn") || low.contains("shield") {
        ("tray-shield", ICON_SHIELD_SVG)
    } else {
        ("tray-app", ICON_APP_SVG)
    }
}
