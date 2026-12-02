//! SIGV Win8-inspired non-linear motion engine, Bezier solver, and Zero-Idle frame gate.
//!
//! Faithfully implements the Stage 2 locked profiles (`SIGV Expo`, `Tactical Snap`,
//! `Sculptural Glide`, `Zero Motion`), strictly enforces zero overshoot (`y1, y2 in [0.0, 1.0]`),
//! and exports `sigv.motion-tokens/v1.0` JSON.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MOTION_TOKENS_SCHEMA: &str = "sigv.motion-tokens/v1.0";

/// Cubic-Bezier timing curve with hard zero-overshoot clamping (`y1, y2 in [0.0, 1.0]`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CubicBezier {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl CubicBezier {
    /// Construct a curve, clamping all control points into `[0.0, 1.0]` to forbid bounce.
    pub const fn clamped(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self {
            x1: x1.clamp(0.0, 1.0),
            y1: y1.clamp(0.0, 1.0),
            x2: x2.clamp(0.0, 1.0),
            y2: y2.clamp(0.0, 1.0),
        }
    }

    pub const fn as_array(self) -> [f32; 4] {
        [self.x1, self.y1, self.x2, self.y2]
    }

    pub fn is_zero_overshoot(self) -> bool {
        (0.0..=1.0).contains(&self.y1) && (0.0..=1.0).contains(&self.y2)
    }

    #[inline]
    fn sample_coord(a: f64, b: f64, u: f64) -> f64 {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * a + 3.0 * inv * u * u * b + u * u * u
    }

    #[inline]
    fn sample_deriv(a: f64, b: f64, u: f64) -> f64 {
        let inv = 1.0 - u;
        3.0 * inv * inv * a + 6.0 * inv * u * (b - a) + 3.0 * u * u * (1.0 - b)
    }

    /// Evaluate eased progress `y(x)` for normalized time `t in [0.0, 1.0]`.
    /// Uses Newton-Raphson refinement with guaranteed bisection fallback.
    pub fn sample(self, t: f32) -> f32 {
        if t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }
        let target_x = f64::from(t);
        let x1 = f64::from(self.x1.clamp(0.0, 1.0));
        let y1 = f64::from(self.y1.clamp(0.0, 1.0));
        let x2 = f64::from(self.x2.clamp(0.0, 1.0));
        let y2 = f64::from(self.y2.clamp(0.0, 1.0));

        // Fast path for linear curves
        if (x1 - y1).abs() < 1e-6 && (x2 - y2).abs() < 1e-6 {
            return t;
        }

        // Newton-Raphson iterations
        let mut u = target_x;
        let mut converged = false;
        for _ in 0..8 {
            let x_est = Self::sample_coord(x1, x2, u) - target_x;
            if x_est.abs() < 1e-6 {
                converged = true;
                break;
            }
            let dx = Self::sample_deriv(x1, x2, u);
            if dx.abs() < 1e-6 {
                break;
            }
            let next = u - x_est / dx;
            if !(0.0..=1.0).contains(&next) {
                break;
            }
            u = next;
        }

        // Guaranteed monotonic bisection fallback
        if !converged {
            let mut lo = 0.0;
            let mut hi = 1.0;
            u = target_x;
            for _ in 0..24 {
                let x_est = Self::sample_coord(x1, x2, u);
                if (x_est - target_x).abs() < 1e-6 {
                    break;
                }
                if x_est < target_x {
                    lo = u;
                } else {
                    hi = u;
                }
                u = (lo + hi) * 0.5;
            }
        }

        (Self::sample_coord(y1, y2, u) as f32).clamp(0.0, 1.0)
    }

    pub fn to_css(self) -> String {
        format!(
            "cubic-bezier({:.2}, {:.2}, {:.2}, {:.2})",
            self.x1, self.y1, self.x2, self.y2
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum MotionPersonality {
    #[default]
    SigvExpo,
    TacticalSnap,
    SculpturalGlide,
    ZeroMotion,
}

impl MotionPersonality {
    pub const fn preset_key(self) -> &'static str {
        match self {
            Self::SigvExpo => "expo",
            Self::TacticalSnap => "tactical",
            Self::SculpturalGlide => "sculptural",
            Self::ZeroMotion => "zero",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::SigvExpo => "SIGV Expo",
            Self::TacticalSnap => "Tactical Snap",
            Self::SculpturalGlide => "Sculptural Glide",
            Self::ZeroMotion => "Zero Motion",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum RevealGrammar {
    #[default]
    Curtain,
    SlideFade,
    PureClip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum MotionEdge {
    #[default]
    Bottom,
    Top,
    Left,
}

impl MotionEdge {
    /// Unit direction vector from open rest position toward the anchored bar edge.
    pub const fn axis_vector(self) -> (f32, f32) {
        match self {
            Self::Bottom => (0.0, 1.0),
            Self::Top => (0.0, -1.0),
            Self::Left => (-1.0, 0.0),
        }
    }
}

/// Complete Stage 2 locked motion specification.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MotionSpec {
    pub personality: MotionPersonality,
    pub enter_curve: CubicBezier,
    pub enter_ms: u32,
    pub exit_curve: CubicBezier,
    pub exit_ms: u32,
    pub shift_px: f32,
    pub reveal: RevealGrammar,
    pub blade_glide_ms: u32,
    pub stagger_ms: u32,
    pub stagger_cap_ms: u32,
    pub osd_in_ms: u32,
    pub osd_out_ms: u32,
    pub osd_track_ms: u32,
    /// Debug slow-motion multiplier (`1.0`, `0.5`, `0.25`; lower means slower).
    pub slow_scale: f32,
}

impl MotionSpec {
    pub const fn from_personality(p: MotionPersonality) -> Self {
        match p {
            MotionPersonality::SigvExpo => Self::sigv_expo(),
            MotionPersonality::TacticalSnap => Self::tactical_snap(),
            MotionPersonality::SculpturalGlide => Self::sculptural_glide(),
            MotionPersonality::ZeroMotion => Self::zero_motion(),
        }
    }

    /// Stage 2 locked `SIGV Expo` default profile.
    pub const fn sigv_expo() -> Self {
        Self {
            personality: MotionPersonality::SigvExpo,
            enter_curve: CubicBezier::clamped(0.08, 0.57, 0.27, 1.00),
            enter_ms: 200,
            exit_curve: CubicBezier::clamped(0.53, 0.00, 0.99, 0.36),
            exit_ms: 155,
            shift_px: 14.0,
            reveal: RevealGrammar::Curtain,
            blade_glide_ms: 160,
            stagger_ms: 14,
            stagger_cap_ms: 60,
            osd_in_ms: 115,
            osd_out_ms: 85,
            osd_track_ms: 95,
            slow_scale: 1.0,
        }
    }

    pub const fn tactical_snap() -> Self {
        Self {
            personality: MotionPersonality::TacticalSnap,
            enter_curve: CubicBezier::clamped(0.05, 0.95, 0.12, 1.00),
            enter_ms: 130,
            exit_curve: CubicBezier::clamped(0.45, 0.00, 0.95, 0.20),
            exit_ms: 80,
            shift_px: 10.0,
            reveal: RevealGrammar::Curtain,
            blade_glide_ms: 115,
            stagger_ms: 8,
            stagger_cap_ms: 60,
            osd_in_ms: 90,
            osd_out_ms: 65,
            osd_track_ms: 70,
            slow_scale: 1.0,
        }
    }

    pub const fn sculptural_glide() -> Self {
        Self {
            personality: MotionPersonality::SculpturalGlide,
            enter_curve: CubicBezier::clamped(0.10, 0.88, 0.20, 1.00),
            enter_ms: 260,
            exit_curve: CubicBezier::clamped(0.35, 0.00, 0.85, 0.25),
            exit_ms: 155,
            shift_px: 18.0,
            reveal: RevealGrammar::Curtain,
            blade_glide_ms: 200,
            stagger_ms: 18,
            stagger_cap_ms: 60,
            osd_in_ms: 145,
            osd_out_ms: 105,
            osd_track_ms: 115,
            slow_scale: 1.0,
        }
    }

    pub const fn zero_motion() -> Self {
        Self {
            personality: MotionPersonality::ZeroMotion,
            enter_curve: CubicBezier::clamped(0.0, 1.0, 0.0, 1.0),
            enter_ms: 0,
            exit_curve: CubicBezier::clamped(1.0, 0.0, 1.0, 0.0),
            exit_ms: 0,
            shift_px: 0.0,
            reveal: RevealGrammar::SlideFade,
            blade_glide_ms: 0,
            stagger_ms: 0,
            stagger_cap_ms: 0,
            osd_in_ms: 0,
            osd_out_ms: 0,
            osd_track_ms: 0,
            slow_scale: 1.0,
        }
    }

    /// Compute scaled duration in milliseconds honoring debug slow-motion (`slow_scale`).
    pub fn scaled_ms(self, base_ms: u32) -> f32 {
        if base_ms == 0 {
            return 0.0;
        }
        let scale = self.slow_scale.clamp(0.1, 4.0);
        (base_ms as f32) / scale
    }

    /// Compute capped micro-stagger delay for child `index` (strictly `<= stagger_cap_ms`).
    pub fn stagger_delay_ms(self, index: usize) -> u32 {
        if self.stagger_ms == 0 || self.stagger_cap_ms == 0 {
            return 0;
        }
        ((index as u32).saturating_mul(self.stagger_ms)).min(self.stagger_cap_ms)
    }

    /// Evaluate surface entrance or exit transform at `elapsed_ms` for a given bar edge.
    pub fn eval_surface_frame(
        self,
        edge: MotionEdge,
        entering: bool,
        elapsed_ms: f32,
    ) -> SurfaceMotionFrame {
        let dur = self.scaled_ms(if entering { self.enter_ms } else { self.exit_ms });
        let (progress, finished) = if dur <= 0.0 {
            (if entering { 1.0 } else { 0.0 }, true)
        } else {
            let raw_t = (elapsed_ms / dur).clamp(0.0, 1.0);
            let done = raw_t >= 1.0;
            let eased = if entering {
                self.enter_curve.sample(raw_t)
            } else {
                1.0 - self.exit_curve.sample(raw_t)
            };
            (eased, done)
        };

        let (vx, vy) = edge.axis_vector();
        let remaining = 1.0 - progress;
        let (dx, dy, clip_open, opacity) = match self.reveal {
            RevealGrammar::Curtain => (
                vx * self.shift_px * remaining,
                vy * self.shift_px * remaining,
                progress,
                1.0,
            ),
            RevealGrammar::SlideFade => (
                vx * self.shift_px * remaining,
                vy * self.shift_px * remaining,
                1.0,
                progress,
            ),
            RevealGrammar::PureClip => (0.0, 0.0, progress, 1.0),
        };

        SurfaceMotionFrame {
            progress,
            offset_x: dx,
            offset_y: dy,
            clip_open,
            opacity,
            finished,
        }
    }

    /// Export a `sigv.motion-tokens/v1.0` JSON string compatible with Stage 2 Motion Lab.
    pub fn export_tokens_json(self, edge: MotionEdge) -> Result<String, serde_json::Error> {
        let mut edge_axis_map = BTreeMap::new();
        edge_axis_map.insert("bottom", [0_i32, 1]);
        edge_axis_map.insert("top", [0, -1]);
        edge_axis_map.insert("left", [-1, 0]);

        let payload = serde_json::json!({
            "schema": MOTION_TOKENS_SCHEMA,
            "preset": self.personality.preset_key(),
            "active_bar_edge": edge,
            "global": {
                "border_radius_px": 0,
                "overshoot_allowed": false,
                "reveal_grammar": self.reveal,
                "enter_cubic_bezier": self.enter_curve.as_array(),
                "exit_cubic_bezier": self.exit_curve.as_array(),
                "enter_duration_ms": self.enter_ms,
                "exit_duration_ms": self.exit_ms,
                "axial_shift_px": self.shift_px,
                "stagger_step_ms": self.stagger_ms,
                "stagger_cap_ms": self.stagger_cap_ms,
                "edge_axis_map": edge_axis_map,
            },
            "surfaces": {
                "sigv-bar": {
                    "w4_vernier_blade_ms": self.blade_glide_ms,
                    "w4_vernier_curve": self.enter_curve.as_array(),
                },
                "sigv-osd": {
                    "enter_ms": self.osd_in_ms,
                    "exit_ms": self.osd_out_ms,
                    "value_track_ms": self.osd_track_ms,
                    "auto_dismiss_ms": 1400,
                    "overdrive_threshold_pct": 90,
                },
                "sigv-notify": {
                    "enter_ms": self.enter_ms,
                    "exit_ms": self.exit_ms,
                    "enter_axis": "right-edge",
                    "shift_px": 24,
                    "max_visible": 3,
                    "auto_dismiss_ms": 5000,
                    "pause_countdown_on_hover": true,
                }
            }
        });
        serde_json::to_string_pretty(&payload)
    }
}

impl Default for MotionSpec {
    fn default() -> Self {
        Self::sigv_expo()
    }
}

/// Evaluated per-frame geometric transform for a layer surface (zero swapchain resize).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceMotionFrame {
    /// Openness progress (`0.0` = closed, `1.0` = fully open).
    pub progress: f32,
    pub offset_x: f32,
    pub offset_y: f32,
    /// Fraction of surface revealed along the 90-degree GPU Scissor curtain (`0.0..=1.0`).
    pub clip_open: f32,
    pub opacity: f32,
    pub finished: bool,
}

/// Tracks active animations and continuous visualizers to enforce Zero-Idle RC6 rest.
#[derive(Debug, Default)]
pub struct ZeroIdleGate {
    active_animations: u32,
    active_visualizers: u32,
}

impl ZeroIdleGate {
    pub fn begin_animation(&mut self) {
        self.active_animations = self.active_animations.saturating_add(1);
    }

    pub fn end_animation(&mut self) {
        self.active_animations = self.active_animations.saturating_sub(1);
    }

    pub fn set_visualizer_active(&mut self, active: bool) {
        self.active_visualizers = if active { 1 } else { 0 };
    }

    pub fn active_count(&self) -> u32 {
        self.active_animations + self.active_visualizers
    }

    /// True when the renderer MUST NOT request `wl_surface::frame` or submit swapchain frames.
    pub fn is_idle(&self) -> bool {
        self.active_count() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_presets_enforce_zero_overshoot_and_monotonicity() {
        let profiles = [
            MotionSpec::sigv_expo(),
            MotionSpec::tactical_snap(),
            MotionSpec::sculptural_glide(),
            MotionSpec::zero_motion(),
        ];
        for spec in profiles {
            assert!(spec.enter_curve.is_zero_overshoot());
            assert!(spec.exit_curve.is_zero_overshoot());
            let mut prev = 0.0_f32;
            for step in 0..=100 {
                let t = step as f32 / 100.0;
                let y = spec.enter_curve.sample(t);
                assert!((0.0..=1.0).contains(&y), "overshoot detected: {y}");
                assert!(y + 1e-4 >= prev, "non-monotonic enter sample");
                prev = y;
            }
        }
    }

    #[test]
    fn sigv_expo_has_fast_ballistic_launch_and_caliper_deceleration() {
        let spec = MotionSpec::sigv_expo();
        // At 25% elapsed time, Win8 ballistic launch should already exceed 65% distance.
        let early = spec.enter_curve.sample(0.25);
        assert!(early > 0.65, "expected fast launch, got {early}");
        assert_eq!(spec.enter_curve.sample(0.0), 0.0);
        assert_eq!(spec.enter_curve.sample(1.0), 1.0);
    }

    #[test]
    fn micro_stagger_respects_60ms_cap_and_edge_mirroring() {
        let spec = MotionSpec::sigv_expo();
        assert_eq!(spec.stagger_delay_ms(0), 0);
        assert_eq!(spec.stagger_delay_ms(3), 42);
        assert_eq!(spec.stagger_delay_ms(10), 60);

        let f_bottom = spec.eval_surface_frame(MotionEdge::Bottom, true, 0.0);
        assert_eq!(f_bottom.offset_y, 14.0);
        assert_eq!(f_bottom.clip_open, 0.0);

        let f_top = spec.eval_surface_frame(MotionEdge::Top, true, 0.0);
        assert_eq!(f_top.offset_y, -14.0);

        let f_done = spec.eval_surface_frame(MotionEdge::Left, true, 200.0);
        assert!(f_done.finished);
        assert_eq!(f_done.offset_x, 0.0);
        assert_eq!(f_done.clip_open, 1.0);
    }

    #[test]
    fn motion_tokens_export_schema_matches_stage2() {
        let json = MotionSpec::sigv_expo()
            .export_tokens_json(MotionEdge::Bottom)
            .expect("export motion tokens");
        let v: serde_json::Value = serde_json::from_str(&json).expect("valid json");
        assert_eq!(v["schema"], MOTION_TOKENS_SCHEMA);
        assert_eq!(v["global"]["overshoot_allowed"], false);
        assert_eq!(v["global"]["enter_duration_ms"], 200);
        assert_eq!(v["global"]["exit_duration_ms"], 155);
    }

    #[test]
    fn zero_idle_gate_transitions() {
        let mut gate = ZeroIdleGate::default();
        assert!(gate.is_idle());
        gate.begin_animation();
        assert!(!gate.is_idle());
        gate.end_animation();
        assert!(gate.is_idle());
    }
}
