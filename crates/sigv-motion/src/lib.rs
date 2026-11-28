//! SIGV Win8-inspired non-linear motion curves & Zero-Idle frame gate.
//!
//! Strictly enforces zero overshoot (`y1, y2 in [0.0, 1.0]`).

use serde::{Deserialize, Serialize};

/// Cubic-Bezier timing curve with hard zero-overshoot guarantees.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CubicBezier {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl CubicBezier {
    /// Construct a curve, clamping `x1, x2, y1, y2` into `[0.0, 1.0]` to forbid bounce.
    pub const fn clamped(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self {
            x1: x1.clamp(0.0, 1.0),
            y1: y1.clamp(0.0, 1.0),
            x2: x2.clamp(0.0, 1.0),
            y2: y2.clamp(0.0, 1.0),
        }
    }

    pub fn is_zero_overshoot(self) -> bool {
        (0.0..=1.0).contains(&self.y1) && (0.0..=1.0).contains(&self.y2)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum MotionPersonality {
    #[default]
    SigvExpo,
    CrispSnap,
    FluidCalm,
    ZeroMotion,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MotionSpec {
    pub personality: MotionPersonality,
    pub enter_curve: CubicBezier,
    pub enter_ms: u32,
    pub exit_curve: CubicBezier,
    pub exit_ms: u32,
    pub blade_glide_ms: u32,
    pub stagger_ms: u32,
    pub stagger_cap_ms: u32,
}

impl MotionSpec {
    /// Stage 2 locked `SIGV Expo` default profile.
    pub const fn sigv_expo() -> Self {
        Self {
            personality: MotionPersonality::SigvExpo,
            enter_curve: CubicBezier::clamped(0.08, 0.57, 0.27, 1.00),
            enter_ms: 200,
            exit_curve: CubicBezier::clamped(0.53, 0.00, 0.99, 0.36),
            exit_ms: 155,
            blade_glide_ms: 160,
            stagger_ms: 14,
            stagger_cap_ms: 60,
        }
    }

    pub const fn zero_motion() -> Self {
        Self {
            personality: MotionPersonality::ZeroMotion,
            enter_curve: CubicBezier::clamped(0.0, 0.0, 1.0, 1.0),
            enter_ms: 0,
            exit_curve: CubicBezier::clamped(0.0, 0.0, 1.0, 1.0),
            exit_ms: 0,
            blade_glide_ms: 0,
            stagger_ms: 0,
            stagger_cap_ms: 0,
        }
    }
}

impl Default for MotionSpec {
    fn default() -> Self {
        Self::sigv_expo()
    }
}

/// Tracks active animations & continuous visualizers to enforce Zero-Idle RC6 rest.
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
    fn sigv_expo_locks_zero_overshoot() {
        let spec = MotionSpec::sigv_expo();
        assert_eq!(spec.enter_ms, 200);
        assert_eq!(spec.exit_ms, 155);
        assert!(spec.enter_curve.is_zero_overshoot());
        assert!(spec.exit_curve.is_zero_overshoot());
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
