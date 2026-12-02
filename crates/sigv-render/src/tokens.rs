//! Single Source of Truth for SIGV v2.0 visual tokens and geometric metrics.
//!
//! Directly encodes the locked constants from `design/LANGUAGE_V2.md`,
//! `design/SURFACES_V2.md`, and `design/v2-lab/assets/{v2-core.css,v2-shell.js}`
//! so every Rust surface stays 1:1 aligned across Dark/Light x Blur/Matte.

use sigv_chroma::{PolarityTokens, Rgba8};
use sigv_config::{BarEdge, Material, Polarity};

/// Locked SIGV v2.0 spatial, ornamental, and motion constants (`LANGUAGE_V2.md`, `SURFACES_V2.md`).
pub struct V2Metrics;

impl V2Metrics {
    /// Floating horizontal bar height (`SURFACES_V2.md §1.1`).
    pub const BAR_HEIGHT_PX: u32 = 38;
    /// Floating vertical Left bar width (`SURFACES_V2.md §1.1`).
    pub const BAR_LEFT_WIDTH_PX: u32 = 48;
    /// Floating bar outer vertical margin (`10px` top/bottom).
    pub const BAR_MARGIN_V_PX: i32 = 10;
    /// Floating bar outer horizontal margin (`14px` left/right).
    pub const BAR_MARGIN_H_PX: i32 = 14;
    /// Minimum gap between Form B Tri-Island modules (`SURFACES_V2.md §1.2`).
    pub const BAR_TRI_MIN_GAP_PX: f32 = 14.0;
    /// Margin gap between an `exclusive_zone = 0` popover and the floating bar's reserved zone.
    ///
    /// In Smithay / Niri `wlr-layer-shell`, the floating bar's exclusive zone already reserves
    /// `BAR_MARGIN_V_PX + BAR_HEIGHT_PX = 48px` (horizontal) or `BAR_MARGIN_V_PX + BAR_LEFT_WIDTH_PX = 58px`
    /// (Left), so setting a popover's anchored edge margin to `POPOVER_GAP_PX = 10` yields exact
    /// `58px` / `68px` clearance from the screen edge (`SURFACES_V2.md §7`).
    pub const POPOVER_GAP_PX: i32 = 10;
    /// Total bottom/top screen-edge clearance (`10 + 38 + 10 = 58px`) for `exclusive_zone = -1` surfaces.
    pub const FLOAT_CLEARANCE_H_PX: i32 = 58;
    /// Total Left-bar screen-edge clearance (`10 + 48 + 10 = 68px`) for `exclusive_zone = -1` surfaces.
    pub const FLOAT_CLEARANCE_LEFT_PX: i32 = 68;
    /// Lateral screen edge margin matching Form A/B & Niri default gaps.
    pub const SCREEN_EDGE_MARGIN_PX: i32 = 14;
    /// Notification toast margin from outer screen corner.
    pub const NOTIFY_MARGIN_PX: i32 = 18;

    /// Standard surface diagonal corner L-bracket length (`4x4px`, `LANGUAGE_V2.md §3.3`).
    pub const CORNER_TICK_PX: f32 = 4.0;
    /// Launcher diagonal corner L-bracket length (`5x5px`, `SURFACES_V2.md §6`).
    pub const LAUNCHER_TICK_PX: f32 = 5.0;
    /// Intersection crosshair (`+`) arm span (`7x7px`).
    pub const CROSSHAIR_PX: f32 = 7.0;
    /// Standard registration square (`■`) side length (`5x5px`).
    pub const REG_SQUARE_PX: f32 = 5.0;
    /// Lock Stage 2 password square (`■`) side length (`6x6px`).
    pub const LOCK_GLYPH_PX: f32 = 6.0;

    /// Concept 03 ghost wireframe offset on standard buttons (`+3px, +3px`).
    pub const WIRE_OFFSET_STD_PX: f32 = 3.0;
    /// Concept 03 ghost wireframe offset on compact `<=24px` icon buttons (`+2px, +2px`).
    pub const WIRE_OFFSET_COMPACT_PX: f32 = 2.0;
    /// Passive ghost wireframe offset behind Lock Stage 2 auth slot (`+4px, +4px`).
    pub const WIRE_OFFSET_LOCK_PX: f32 = 4.0;
    /// Passive ghost wireframe offset behind Launcher v2 (`+5px, +5px`).
    pub const WIRE_OFFSET_LAUNCHER_PX: f32 = 5.0;

    /// Locked default mineral film grain opacity in Light mode (`3.2%`, `LANGUAGE_V2.md §3.2`).
    pub const GRAIN_DEFAULT_LIGHT: f32 = 0.032;
    /// Dark mode mineral film grain attenuation factor (`3.2% * 0.85 = 2.72%`).
    pub const GRAIN_DARK_FACTOR: f32 = 0.85;
    /// Heavy paper optional user preset (`6.0%`).
    pub const GRAIN_HEAVY_LIGHT: f32 = 0.060;

    /// Concept 03 hover ghost wireframe deploy duration (`155ms SIGV Expo Enter`).
    pub const C3_HOVER_MS: f32 = 155.0;
    /// Concept 03 mechanical press face snap duration (`80ms SIGV Expo Enter`).
    pub const C3_PRESS_SNAP_MS: f32 = 80.0;
    /// Concept 03 interior press micro-flash decay (`140ms SIGV Expo Exit`).
    pub const C3_PRESS_FLASH_MS: f32 = 140.0;
    /// Concept 03 mechanical release return duration (`155ms SIGV Expo Enter`).
    pub const C3_RELEASE_MS: f32 = 155.0;

    /// Single-pass compositor backdrop blur radius in logical pixels (`LANGUAGE_V2.md §2`).
    pub const BLUR_RADIUS_PX: u32 = 26;

    /// Popover clearance offset perpendicular to the active Floating Bar edge.
    pub const fn popover_clearance(edge: BarEdge) -> i32 {
        match edge {
            BarEdge::Bottom | BarEdge::Top => Self::FLOAT_CLEARANCE_H_PX,
            BarEdge::Left => Self::FLOAT_CLEARANCE_LEFT_PX,
        }
    }

    /// Adaptive contrast backing behind Wireframe-mode desktop widgets (`SURFACES_V2.md §3.2`).
    pub fn wireframe_widget_backing(wallpaper_mean_y: f64) -> Rgba8 {
        if wallpaper_mean_y > 0.30 {
            Rgba8::rgb(246, 248, 252).with_alpha_f32(0.72)
        } else {
            Rgba8::rgb(8, 11, 16).with_alpha_f32(0.46)
        }
    }
}

/// Complete resolved SIGV v2.0 color and material token bundle derived from `PolarityTokens`.
///
/// Mirrors `tokenVars()` in `chroma-live.js` plus the v2 translucent helpers in `v2-shell.js`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct V2Tokens {
    // Core 6 OKLCH tokens
    pub sig_vivid: Rgba8,
    pub sig_soft: Rgba8,
    pub sig_secondary: Rgba8,
    pub sig_tertiary: Rgba8,
    pub surface_base_solid: Rgba8,
    pub surface_elevated_solid: Rgba8,

    // Active material-resolved surface backgrounds (Frosted alpha vs 100% Matte Solid)
    pub surface_base: Rgba8,
    pub surface_elevated: Rgba8,

    // Typography & semantic ink
    pub text_primary: Rgba8,
    pub text_secondary: Rgba8,
    pub text_muted: Rgba8,
    pub on_vivid: Rgba8,

    // Borders & hairlines
    pub border_hairline: Rgba8,
    pub border_strong: Rgba8,
    pub hair_soft: Rgba8,
    pub outline: Rgba8,

    // Architectural tonal washes & zones
    pub elev_sub: Rgba8,
    pub zone_hi: Rgba8,
    pub zone_deep: Rgba8,
    pub dot_grid: Rgba8,
    pub tint: Rgba8,
    pub v_fill: Rgba8,
    pub s_fill: Rgba8,
    pub t_tint: Rgba8,

    // Locked v2 derived translucent accent & ink helpers (`LANGUAGE_V2.md §3.1`)
    pub v_12: Rgba8,
    pub v_28: Rgba8,
    pub v_48: Rgba8,
    pub tx_08: Rgba8,
    pub tx_18: Rgba8,

    // Mineral film grain shader color (`mode = 3` in `quad.wgsl`)
    pub grain_color: Rgba8,
    pub grain_opacity: f32,

    // Polarity & material flags
    pub dark: bool,
    pub blur_enabled: bool,
}

impl V2Tokens {
    /// Derive the complete v2 token set using the locked `3.2%` Light / `2.72%` Dark grain level.
    pub fn from_default_grain(
        tokens: &PolarityTokens,
        polarity: Polarity,
        material: Material,
    ) -> Self {
        Self::from_polarity(tokens, polarity, material, V2Metrics::GRAIN_DEFAULT_LIGHT)
    }

    /// Derive the complete v2 token set for an explicit `grain_level` (`0.000`, `0.032`, `0.060`).
    pub fn from_polarity(
        tokens: &PolarityTokens,
        polarity: Polarity,
        material: Material,
        grain_level: f32,
    ) -> Self {
        let dark = polarity == Polarity::Dark;
        let blur_enabled = material == Material::Blur;

        // Law 6 (`LANGUAGE_V2.md §2`): Matte Solid renders at 100% opaque surface-base
        // with zero wallpaper bleed; Frosted Blur uses worst-case WCAG alpha_blur.
        let base_alpha = if blur_enabled {
            tokens.alpha_blur
        } else {
            1.0
        };
        let elev_alpha = if blur_enabled {
            if dark { 0.68 } else { 0.76 }
        } else {
            1.0
        };

        let clamped_grain = grain_level.clamp(0.0, 0.12);
        let grain_opacity = if dark {
            clamped_grain * V2Metrics::GRAIN_DARK_FACTOR
        } else {
            clamped_grain
        };
        // Light mode darkens gallery paper via dark mineral ink; Dark mode lifts matte slate softly.
        let grain_color = if dark {
            Rgba8::rgb(255, 255, 255).with_alpha_f32(grain_opacity)
        } else {
            Rgba8::rgb(0, 0, 0).with_alpha_f32(grain_opacity)
        };

        let (hair_soft, elev_sub, zone_hi, zone_deep, dot_grid) = if dark {
            (
                Rgba8::rgb(255, 255, 255).with_alpha_f32(0.068),
                Rgba8::rgb(255, 255, 255).with_alpha_f32(0.045),
                Rgba8::rgb(255, 255, 255).with_alpha_f32(0.036),
                Rgba8::rgb(0, 0, 0).with_alpha_f32(0.28),
                Rgba8::rgb(255, 255, 255).with_alpha_f32(0.032),
            )
        } else {
            (
                Rgba8::rgb(12, 16, 22).with_alpha_f32(0.085),
                Rgba8::rgb(12, 16, 24).with_alpha_f32(0.045),
                Rgba8::rgb(12, 16, 24).with_alpha_f32(0.035),
                Rgba8::rgb(12, 16, 24).with_alpha_f32(0.060),
                Rgba8::rgb(12, 16, 24).with_alpha_f32(0.045),
            )
        };

        let tint = tokens.sig_soft.with_alpha_f32(if dark { 0.095 } else { 0.66 });
        let v_fill = tokens.sig_vivid.with_alpha_f32(if dark { 0.24 } else { 0.18 });
        let s_fill = tokens
            .sig_secondary
            .with_alpha_f32(if dark { 0.22 } else { 0.17 });
        let t_tint = tokens
            .sig_tertiary
            .with_alpha_f32(if dark { 0.16 } else { 0.12 });

        Self {
            sig_vivid: tokens.sig_vivid,
            sig_soft: tokens.sig_soft,
            sig_secondary: tokens.sig_secondary,
            sig_tertiary: tokens.sig_tertiary,
            surface_base_solid: tokens.surface_base.with_alpha_f32(1.0),
            surface_elevated_solid: tokens.surface_elevated.with_alpha_f32(1.0),
            surface_base: tokens.surface_base.with_alpha_f32(base_alpha),
            surface_elevated: tokens.surface_elevated.with_alpha_f32(elev_alpha),
            text_primary: tokens.text_primary,
            text_secondary: tokens.text_secondary,
            text_muted: tokens.text_muted,
            on_vivid: tokens.on_vivid,
            border_hairline: tokens.border_hairline,
            border_strong: tokens.border_strong,
            hair_soft,
            outline: tokens.outline,
            elev_sub,
            zone_hi,
            zone_deep,
            dot_grid,
            tint,
            v_fill,
            s_fill,
            t_tint,
            v_12: tokens.sig_vivid.with_alpha_f32(0.12),
            v_28: tokens.sig_vivid.with_alpha_f32(0.28),
            v_48: tokens.sig_vivid.with_alpha_f32(0.48),
            tx_08: tokens.text_primary.with_alpha_f32(0.08),
            tx_18: tokens.text_primary.with_alpha_f32(0.18),
            grain_color,
            grain_opacity,
            dark,
            blur_enabled,
        }
    }

    /// Standard corner micro-tick color (`--v` at `0.72` opacity per `SURFACES_V2.md §7`).
    pub fn corner_tick_color(&self) -> Rgba8 {
        self.sig_vivid.with_alpha_f32(0.72)
    }

    /// Standard intersection crosshair (`+`) color (`--v` at `0.65` opacity).
    pub fn crosshair_color(&self) -> Rgba8 {
        self.sig_vivid.with_alpha_f32(0.65)
    }

    /// Standard perimeter Morse dash color (`--v` at `0.42` opacity).
    pub fn morse_color(&self) -> Rgba8 {
        self.sig_vivid.with_alpha_f32(0.42)
    }

    /// Return `(accent, text_primary, on_vivid, is_dark)` tuple for `SceneInteraction`.
    pub fn interaction_colors(&self) -> (Rgba8, Rgba8, Rgba8, bool) {
        (self.sig_vivid, self.text_primary, self.on_vivid, self.dark)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sigv_chroma::{ChromaPolarity, ChromaScheme, static_preset};

    #[test]
    fn matte_solid_is_strictly_opaque_and_grain_matches_spec() {
        let preset = static_preset(ChromaScheme::Obsidian);
        let dark_matte = V2Tokens::from_default_grain(
            preset.for_polarity(ChromaPolarity::Dark),
            Polarity::Dark,
            Material::Matte,
        );
        let light_blur = V2Tokens::from_default_grain(
            preset.for_polarity(ChromaPolarity::Light),
            Polarity::Light,
            Material::Blur,
        );

        assert_eq!(dark_matte.surface_base.a, 255);
        assert_eq!(dark_matte.surface_elevated.a, 255);
        assert!(!dark_matte.blur_enabled);
        assert!((dark_matte.grain_opacity - 0.0272).abs() < 1e-5);

        assert!(light_blur.blur_enabled);
        assert!(light_blur.surface_base.a < 255);
        assert!((light_blur.grain_opacity - 0.032).abs() < 1e-5);
        assert_eq!(V2Metrics::popover_clearance(BarEdge::Bottom), 58);
        assert_eq!(V2Metrics::popover_clearance(BarEdge::Left), 68);
    }
}
