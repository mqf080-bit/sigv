//! `sigv-osd` — 48px Recessed 3-Quad Meter Prism (`SURFACES.md §1.7`).
//!
//! Features:
//! - Pure 3-Quad recessed meter (slot + translucent wash fill + 2px vertical Signal Blade)
//! - `115ms` enter / `85ms` exit `SIGV Expo` Slide + Clip Curtain
//! - `95ms` value tracking interpolation (repeated key presses reset 1400ms timer with zero flicker)
//! - `>90%` `sig-tertiary` Overdrive alarm and `MUTE` state

use std::sync::Arc;
use std::time::{Duration, Instant};

use sigv_chroma::{PolarityTokens, Rgba8};
use sigv_config::{BarEdge, Material, Polarity, SigvConfig};
use sigv_motion::MotionSpec;
use sigv_render::atlas::FontRole;
use sigv_render::kit::apply_surface_chrome;
use sigv_render::layout::{Element, PaintCmd, canvas, row, spacer, svg_icon, text};
use sigv_render::tokens::{V2Metrics, V2Tokens};
use sigv_render::wayland::{
    CurtainEdge, LogicalMotionTransform, OverlayAnchor, OverlayLayer, OverlaySpec,
};
use sigv_render::{LogicalRect, PhysicalRect, SurfaceId, snap_hairline_px};

const OSD_W: u32 = 296;
const OSD_H: u32 = 48;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsdKind {
    Volume,
    Brightness,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OsdPhase {
    Hidden,
    Entering,
    Visible,
    Exiting,
}

/// Stateful controller driving `sigv-osd` lifecycle, 95ms tracking, and 1400ms auto-dismiss.
#[derive(Debug)]
pub struct OsdController {
    phase: OsdPhase,
    kind: OsdKind,
    muted: bool,
    from_val: f32,
    target_val: f32,
    phase_started: Instant,
    track_started: Instant,
    dismiss_at: Instant,
}

impl Default for OsdController {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            phase: OsdPhase::Hidden,
            kind: OsdKind::Volume,
            muted: false,
            from_val: 0.0,
            target_val: 0.0,
            phase_started: now,
            track_started: now,
            dismiss_at: now,
        }
    }
}

impl OsdController {
    pub fn is_mapped(&self) -> bool {
        self.phase != OsdPhase::Hidden
    }

    /// Trigger or update OSD without re-enter flicker if already visible.
    pub fn show(
        &mut self,
        kind: OsdKind,
        value_pct: u32,
        muted: bool,
        auto_dismiss_ms: u32,
        motion: MotionSpec,
        now: Instant,
    ) {
        let current = self.display_value(motion, now);
        self.kind = kind;
        self.muted = muted;
        self.from_val = if self.phase == OsdPhase::Hidden {
            value_pct as f32
        } else {
            current
        };
        self.target_val = value_pct as f32;
        self.track_started = now;
        self.dismiss_at = now + Duration::from_millis(u64::from(auto_dismiss_ms.max(400)));

        match self.phase {
            OsdPhase::Hidden | OsdPhase::Exiting => {
                self.phase = if motion.osd_in_ms == 0 {
                    OsdPhase::Visible
                } else {
                    OsdPhase::Entering
                };
                self.phase_started = now;
            }
            OsdPhase::Entering | OsdPhase::Visible => {
                // Keep live without restarting entrance animation (zero flicker on key repeat).
            }
        }
    }

    pub fn display_value(&self, motion: MotionSpec, now: Instant) -> f32 {
        let dur = motion.scaled_ms(motion.osd_track_ms);
        if dur <= 0.0 {
            return self.target_val;
        }
        let elapsed = now.saturating_duration_since(self.track_started).as_secs_f32() * 1000.0;
        let t = (elapsed / dur).clamp(0.0, 1.0);
        let eased = motion.enter_curve.sample(t);
        self.from_val + (self.target_val - self.from_val) * eased
    }

    pub fn is_animating(&self, motion: MotionSpec, now: Instant) -> bool {
        match self.phase {
            OsdPhase::Hidden => false,
            OsdPhase::Entering => {
                let dur = motion.scaled_ms(motion.osd_in_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            OsdPhase::Exiting => {
                let dur = motion.scaled_ms(motion.osd_out_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            OsdPhase::Visible => {
                let dur = motion.scaled_ms(motion.osd_track_ms);
                if dur <= 0.0 {
                    return false;
                }
                let elapsed = now.saturating_duration_since(self.track_started).as_secs_f32() * 1000.0;
                elapsed < dur
            }
        }
    }

    /// Advance phase transitions & auto-dismiss deadline; returns true if visual state changed.
    pub fn tick(&mut self, motion: MotionSpec, now: Instant) -> bool {
        let mut changed = false;
        match self.phase {
            OsdPhase::Hidden => {}
            OsdPhase::Entering => {
                let dur = motion.scaled_ms(motion.osd_in_ms);
                let elapsed = now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0;
                if elapsed >= dur {
                    self.phase = OsdPhase::Visible;
                    changed = true;
                }
            }
            OsdPhase::Visible => {
                if now >= self.dismiss_at {
                    if motion.osd_out_ms == 0 {
                        self.phase = OsdPhase::Hidden;
                    } else {
                        self.phase = OsdPhase::Exiting;
                        self.phase_started = now;
                    }
                    changed = true;
                }
            }
            OsdPhase::Exiting => {
                let dur = motion.scaled_ms(motion.osd_out_ms);
                let elapsed = now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0;
                if elapsed >= dur {
                    self.phase = OsdPhase::Hidden;
                    changed = true;
                }
            }
        }
        changed
    }

    pub fn next_deadline_ms(&self, now: Instant) -> Option<u64> {
        if self.phase == OsdPhase::Visible {
            let rem = self.dismiss_at.saturating_duration_since(now).as_millis() as u64;
            Some(rem.max(1))
        } else {
            None
        }
    }

    pub fn overlay_spec(&self, config: &SigvConfig, motion: MotionSpec, now: Instant) -> Option<OverlaySpec> {
        if self.phase == OsdPhase::Hidden {
            return None;
        }

        let gap = V2Metrics::POPOVER_GAP_PX;
        let edge_m = V2Metrics::SCREEN_EDGE_MARGIN_PX;
        let (anchor, margin, curtain, shift_vec) = match config.bar.edge {
            BarEdge::Bottom => (OverlayAnchor::BottomCenter, (0, 0, gap, 0), CurtainEdge::Bottom, (0.0, 1.0)),
            BarEdge::Top => (OverlayAnchor::TopCenter, (gap, 0, 0, 0), CurtainEdge::Top, (0.0, -1.0)),
            BarEdge::Left => (OverlayAnchor::BottomCenter, (0, 0, edge_m, 0), CurtainEdge::Bottom, (0.0, 1.0)),
        };

        let shift_px = (motion.shift_px * 0.72).round();
        let progress = match self.phase {
            OsdPhase::Entering => {
                let dur = motion.scaled_ms(motion.osd_in_ms);
                if dur <= 0.0 {
                    1.0
                } else {
                    let t = (now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 / dur)
                        .clamp(0.0, 1.0);
                    motion.enter_curve.sample(t)
                }
            }
            OsdPhase::Visible => 1.0,
            OsdPhase::Exiting => {
                let dur = motion.scaled_ms(motion.osd_out_ms);
                if dur <= 0.0 {
                    0.0
                } else {
                    let t = (now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 / dur)
                        .clamp(0.0, 1.0);
                    1.0 - motion.exit_curve.sample(t)
                }
            }
            OsdPhase::Hidden => 0.0,
        };

        let rem = 1.0 - progress;
        Some(OverlaySpec {
            id: SurfaceId::Osd,
            layer: OverlayLayer::Overlay,
            anchor,
            margin,
            width: OSD_W,
            height: OSD_H,
            keyboard_exclusive: false,
            blur_enabled: config.theme.material == Material::Blur,
            blur_rects: Vec::new(),
            input_rects: Vec::new(),
            animating: self.is_animating(motion, now),
            relayout_while_animating: true,
            transform: LogicalMotionTransform {
                offset_x: shift_vec.0 * shift_px * rem,
                offset_y: shift_vec.1 * shift_px * rem,
                curtain_edge: curtain,
                clip_open: progress,
                opacity: 1.0,
            },
            ime_cursor_rect: None,
        })
    }

    /// Build the pure 3-Quad recessed meter prism UI tree.
    pub fn build_element(
        &self,
        config: &SigvConfig,
        tokens: &PolarityTokens,
        motion: MotionSpec,
        logical_w: f32,
        logical_h: f32,
        now: Instant,
    ) -> Element {
        let dark = config.theme.polarity == Polarity::Dark;
        let v2 = V2Tokens::from_polarity(
            tokens,
            config.theme.polarity,
            config.theme.material,
            config.theme.grain_opacity,
        );

        let val = self.display_value(motion, now);
        let pct_int = self.target_val.round() as u32;
        let overdrive = !self.muted
            && self.kind == OsdKind::Volume
            && pct_int > config.controls.overdrive_threshold_pct;

        let (blade_col, fill_col, icon_key, icon_svg, label, readout) = if self.muted {
            (
                tokens.sig_tertiary,
                tokens.sig_tertiary.with_alpha_f32(if dark { 0.16 } else { 0.13 }),
                "osd-mute",
                ICON_MUTE_SVG,
                "Muted",
                "MUTE".to_string(),
            )
        } else if self.kind == OsdKind::Brightness {
            (
                tokens.sig_secondary,
                tokens.sig_secondary.with_alpha_f32(if dark { 0.22 } else { 0.17 }),
                "osd-bri",
                ICON_BRI_SVG,
                "Display",
                format!("{pct_int}%"),
            )
        } else if overdrive {
            (
                tokens.sig_tertiary,
                tokens.sig_tertiary.with_alpha_f32(if dark { 0.22 } else { 0.16 }),
                "osd-vol",
                ICON_VOL_SVG,
                "Overdrive",
                format!("{pct_int}%"),
            )
        } else {
            (
                tokens.sig_vivid,
                tokens.sig_vivid.with_alpha_f32(if dark { 0.24 } else { 0.18 }),
                "osd-vol",
                ICON_VOL_SVG,
                "Volume",
                format!("{pct_int}%"),
            )
        };

        let fill_frac = if self.muted {
            0.0
        } else {
            (val / 100.0).clamp(0.0, 1.0)
        };
        let tick_col = if dark {
            Rgba8::rgba(255, 255, 255, 24)
        } else {
            Rgba8::rgba(12, 16, 24, 28)
        };
        let recessed_bg = if dark {
            Rgba8::rgba(0, 0, 0, 62)
        } else {
            Rgba8::rgba(12, 16, 24, 16)
        };

        // Center isolated meter track (zero blade-text overlap, matching Stage 3 three-zone law!)
        let meter_canvas = canvas(Arc::new(move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
            let phys = rect.snap_physical(scale);
            // Quad 1: recessed trough background
            cmds.push(PaintCmd::SolidQuad {
                rect: phys,
                color: recessed_bg,
            });
            // Subtle bottom ruler ticks (every 20%)
            let tick_h = snap_hairline_px(4.0, scale);
            let tick_w = snap_hairline_px(1.0, scale);
            for step in 1..5 {
                let frac = (step as f32) * 0.2;
                let tx = phys.x + ((phys.w as f32) * frac).round() as i32;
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
            // Quad 2: translucent color wash fill
            let fill_w = ((phys.w as f32) * fill_frac).round() as i32;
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
            // Quad 3: 2px vertical Signal Blade
            let blade_w = snap_hairline_px(2.0, scale);
            let blade_x = (phys.x + fill_w - blade_w).max(phys.x);
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: blade_x,
                    y: phys.y,
                    w: blade_w,
                    h: phys.h,
                },
                color: blade_col,
            });
        }))
        .grow(1.0)
        .h(24.0);

        let root = apply_surface_chrome(
            row()
                .w(logical_w)
                .h(logical_h)
                .px(14.0)
                .align_center()
                .gap(12.0),
            &v2,
            V2Metrics::CORNER_TICK_PX,
            config.theme.outline_1px,
        );

        let head_col = if self.muted || overdrive {
            tokens.sig_tertiary
        } else {
            tokens.text_primary
        };

        root.children([
            row().w(86.0).align_center().gap(8.0).shrink(0.0).children([
                svg_icon(icon_key, icon_svg, 16.0, blade_col),
                text(label, FontRole::SansMedium, 12.0, head_col),
            ]),
            meter_canvas,
            row()
                .w(48.0)
                .align_center()
                .shrink(0.0)
                .children([
                    spacer(),
                    text(readout, FontRole::Mono, 15.0, head_col),
                ]),
        ])
    }
}
