//! SIGV minimal 0px Instanced Quad rendering core, declarative `taffy` layout engine,
//! and Wayland `zwlr_layer_shell_v1` + `ext_background_effect_v1` + fractional-scale runtime.

pub mod atlas;
pub mod gamma;
pub mod gpu;
pub mod icons;
pub mod kit;
pub mod layout;
pub mod session_lock;
pub mod snapshot;
pub mod text_input;
pub mod tokens;
pub mod wallpaper;
pub mod wayland;
pub mod xdg_window;

use serde::{Deserialize, Serialize};
use sigv_config::BarEdge;

/// Locked `wlr-layer-shell` & `ext-session-lock-v1` surfaces plus extensible `sigv-widget-*` surfaces.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SurfaceId {
    Bar,
    Control,
    Inbox,
    Media,
    Tray,
    Launcher,
    Dashboard,
    Lock,
    Osd,
    Notify,
    Widget(String),
}

impl SurfaceId {
    /// Wayland `zwlr_layer_shell_v1` namespace matched by Niri `layer-rule` (`^sigv-`).
    pub fn layer_namespace(&self) -> String {
        match self {
            Self::Bar => "sigv-bar".into(),
            Self::Control => "sigv-control".into(),
            Self::Inbox => "sigv-inbox".into(),
            Self::Media => "sigv-media".into(),
            Self::Tray => "sigv-tray".into(),
            Self::Launcher => "sigv-launcher".into(),
            Self::Dashboard => "sigv-dashboard".into(),
            Self::Lock => "sigv-lock".into(),
            Self::Osd => "sigv-osd".into(),
            Self::Notify => "sigv-notify".into(),
            Self::Widget(name) => format!("sigv-widget-{name}"),
        }
    }

    pub fn parse_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "bar" | "sigv-bar" => Some(Self::Bar),
            "control" | "sigv-control" => Some(Self::Control),
            "inbox" | "sigv-inbox" => Some(Self::Inbox),
            "media" | "sigv-media" => Some(Self::Media),
            "tray" | "sigv-tray" => Some(Self::Tray),
            "launcher" | "sigv-launcher" => Some(Self::Launcher),
            "dashboard" | "sigv-dashboard" => Some(Self::Dashboard),
            "lock" | "sigv-lock" => Some(Self::Lock),
            "osd" | "sigv-osd" => Some(Self::Osd),
            "notify" | "sigv-notify" => Some(Self::Notify),
            other if other.starts_with("widget:") => {
                Some(Self::Widget(other.trim_start_matches("widget:").to_string()))
            }
            _ => None,
        }
    }
}

/// Unified edge mirroring parameters for Bottom / Top / Left 48px layouts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgeSpec {
    pub edge: BarEdge,
}

impl EdgeSpec {
    pub const fn new(edge: BarEdge) -> Self {
        Self { edge }
    }

    pub const fn is_vertical(self) -> bool {
        matches!(self.edge, BarEdge::Left)
    }

    /// Axial entrance shift vector `(dx, dy)` in logical pixels for `Slide + Clip Curtain`.
    pub const fn enter_shift_px(self) -> (f32, f32) {
        match self.edge {
            BarEdge::Bottom => (0.0, 14.0),
            BarEdge::Top => (0.0, -14.0),
            BarEdge::Left => (-14.0, 0.0),
        }
    }
}

/// Logical-pixel rectangle computed by `taffy`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LogicalRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Physical-pixel integer rectangle submitted to the 0px Instanced Quad GPU pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicalRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl LogicalRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// Edge-Snapping conversion to physical pixels: snaps both leading and trailing edges so
    /// adjacent 0px rectangles never exhibit 1px hairline gaps under 1.25x/1.5x fractional scaling.
    pub fn snap_physical(self, scale: f32) -> PhysicalRect {
        let x0 = (self.x * scale).round() as i32;
        let y0 = (self.y * scale).round() as i32;
        let x1 = ((self.x + self.w) * scale).round() as i32;
        let y1 = ((self.y + self.h) * scale).round() as i32;
        PhysicalRect {
            x: x0,
            y: y0,
            w: (x1 - x0).max(0),
            h: (y1 - y0).max(0),
        }
    }
}

/// Guarantee crisp minimum 1 physical pixel thickness for `1px --outline` and `2px` Signal Blade.
pub fn snap_hairline_px(logical_thickness: f32, scale: f32) -> i32 {
    ((logical_thickness * scale).round() as i32).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_snapping_eliminates_hairline_gaps_at_fractional_scales() {
        for scale in [1.0_f32, 1.2, 1.25, 1.5, 1.75, 2.0] {
            let left = LogicalRect::new(10.0, 0.0, 33.33, 38.0).snap_physical(scale);
            let right = LogicalRect::new(43.33, 0.0, 33.33, 38.0).snap_physical(scale);
            assert_eq!(left.x + left.w, right.x, "gap detected at scale {scale}");
        }
    }

    #[test]
    fn layer_namespaces_match_niri_rule_prefix() {
        assert_eq!(SurfaceId::Bar.layer_namespace(), "sigv-bar");
        assert_eq!(
            SurfaceId::Widget("weather".into()).layer_namespace(),
            "sigv-widget-weather"
        );
    }
}
