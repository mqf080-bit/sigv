//! SIGV dynamic 6-color OKLCH chroma extraction and WCAG AAA contrast solver.
//!
//! Faithful Rust implementation of the locked Stage 1/2 algorithm:
//! - Fast downsampling to <=192px analysis grid and 48x27 blurred backdrop grid
//! - Salience-weighted 72-bin OKLCH hue histogram with circular Gaussian smoothing
//! - Warm-neutral de-mudding and worst-case frosted blur background WCAG tone locking
//! - 3 dynamic wallpaper schemes (`VIVID`, `ADJACENT`, `INDUSTRIAL`) plus 2 static presets
//!   (`OBSIDIAN`, `CHALK`) and `sigv.chroma-tokens/v1.0` JSON export/import.

use std::f64::consts::PI;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;

use image::ImageReader;
use image::imageops::FilterType;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const CHROMA_TOKENS_SCHEMA: &str = "sigv.chroma-tokens/v1.0";

#[derive(Debug, Error)]
pub enum ChromaError {
    #[error("I/O error reading image: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to read or decode image: {0}")]
    Image(#[from] image::ImageError),
    #[error("image has zero dimensions ({0}x{1})")]
    EmptyImage(u32, u32),
    #[error("invalid RGBA buffer length: expected {expected}, got {actual}")]
    InvalidBuffer { expected: usize, actual: usize },
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ChromaPolarity {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ChromaMaterial {
    #[default]
    Blur,
    Matte,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ChromaScheme {
    #[default]
    Vivid,
    Adjacent,
    Industrial,
    Obsidian,
    Chalk,
}

impl ChromaScheme {
    pub const ALL: [Self; 5] = [
        Self::Vivid,
        Self::Adjacent,
        Self::Industrial,
        Self::Obsidian,
        Self::Chalk,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Vivid => "vivid",
            Self::Adjacent => "adjacent",
            Self::Industrial => "industrial",
            Self::Obsidian => "obsidian",
            Self::Chalk => "chalk",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Vivid => "VIVID",
            Self::Adjacent => "ADJACENT",
            Self::Industrial => "INDUSTRIAL",
            Self::Obsidian => "OBSIDIAN SIGNAL",
            Self::Chalk => "CHALK MONO",
        }
    }
}

/// 8-bit sRGB color with alpha (`0..=255`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba8 {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn from_srgb_f64(s: [f64; 3]) -> Self {
        Self::rgb(
            (s[0].clamp(0.0, 1.0) * 255.0).round() as u8,
            (s[1].clamp(0.0, 1.0) * 255.0).round() as u8,
            (s[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        )
    }

    pub fn with_alpha_f32(self, alpha: f32) -> Self {
        Self {
            r: self.r,
            g: self.g,
            b: self.b,
            a: (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
        }
    }

    pub fn to_srgb_f64(self) -> [f64; 3] {
        [
            f64::from(self.r) / 255.0,
            f64::from(self.g) / 255.0,
            f64::from(self.b) / 255.0,
        ]
    }

    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }

    pub fn from_hex(hex: &str) -> Option<Self> {
        let clean = hex.trim().trim_start_matches('#');
        match clean.len() {
            6 => {
                let r = u8::from_str_radix(&clean[0..2], 16).ok()?;
                let g = u8::from_str_radix(&clean[2..4], 16).ok()?;
                let b = u8::from_str_radix(&clean[4..6], 16).ok()?;
                Some(Self::rgb(r, g, b))
            }
            8 => {
                let r = u8::from_str_radix(&clean[0..2], 16).ok()?;
                let g = u8::from_str_radix(&clean[2..4], 16).ok()?;
                let b = u8::from_str_radix(&clean[4..6], 16).ok()?;
                let a = u8::from_str_radix(&clean[6..8], 16).ok()?;
                Some(Self::rgba(r, g, b, a))
            }
            _ => None,
        }
    }
}

/// Perceptual OKLCH coordinates (`L in [0,1]`, `C >= 0`, `H in [0,360)`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Oklch {
    #[serde(rename = "L")]
    pub l: f64,
    #[serde(rename = "C")]
    pub c: f64,
    #[serde(rename = "H")]
    pub h: f64,
}

/// Optional fine-tuning overrides exposed in `sigv-settings` Appearance workbench.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ChromaTuning {
    /// Hue rotation in degrees (`-180.0..=180.0`).
    pub hue_shift_deg: f64,
    /// Upper clamp for signal chroma (`0.04..=0.28`, default `0.24`).
    pub chroma_ceiling: f64,
}

impl Default for ChromaTuning {
    fn default() -> Self {
        Self {
            hue_shift_deg: 0.0,
            chroma_ceiling: 0.24,
        }
    }
}

/// Dominant salient hue peak extracted from the 72-bin OKLCH histogram.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HuePeak {
    pub h: f64,
    pub c: f64,
    pub l: f64,
    pub share: f64,
    pub score: f64,
    pub hex: String,
}

/// WCAG contrast ratios measured against the worst-case blurred wallpaper backdrop.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ContrastReport {
    pub text: f64,
    pub secondary: f64,
    pub muted: f64,
    pub vivid: f64,
    pub tertiary: f64,
    #[serde(rename = "onVivid")]
    pub on_vivid: f64,
}

/// Complete polarity-specific derived palette (6 core tokens + typography + edges + alphas).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PolarityTokens {
    pub sig_vivid: Rgba8,
    pub sig_soft: Rgba8,
    pub sig_secondary: Rgba8,
    pub sig_tertiary: Rgba8,
    pub surface_base: Rgba8,
    pub surface_elevated: Rgba8,
    pub text_primary: Rgba8,
    pub text_secondary: Rgba8,
    pub text_muted: Rgba8,
    pub border_hairline: Rgba8,
    pub border_strong: Rgba8,
    pub on_vivid: Rgba8,
    pub outline: Rgba8,
    pub alpha_blur: f32,
    pub alpha_matte: f32,
    pub contrast: ContrastReport,
}

/// Simplified 6-color + outline palette used directly by `sigv-render` and `sigv-settings`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChromaPalette {
    pub scheme: ChromaScheme,
    pub sig_vivid: Rgba8,
    pub sig_soft: Rgba8,
    pub sig_secondary: Rgba8,
    pub sig_tertiary: Rgba8,
    pub surface_base: Rgba8,
    pub surface_elevated: Rgba8,
    pub outline: Rgba8,
}

impl Default for ChromaPalette {
    fn default() -> Self {
        let obsidian = static_preset(ChromaScheme::Obsidian);
        obsidian.dark.to_palette(ChromaScheme::Obsidian, ChromaMaterial::Blur)
    }
}

impl PolarityTokens {
    /// Convert derived polarity tokens into a ready-to-render `ChromaPalette`.
    pub fn to_palette(&self, scheme: ChromaScheme, material: ChromaMaterial) -> ChromaPalette {
        let base_alpha = match material {
            ChromaMaterial::Blur => self.alpha_blur,
            ChromaMaterial::Matte => self.alpha_matte,
        };
        let elev_alpha = match material {
            ChromaMaterial::Blur => {
                if self.text_primary.r > 128 { 0.68 } else { 0.76 }
            }
            ChromaMaterial::Matte => 1.0,
        };
        ChromaPalette {
            scheme,
            sig_vivid: self.sig_vivid,
            sig_soft: self.sig_soft,
            sig_secondary: self.sig_secondary,
            sig_tertiary: self.sig_tertiary,
            surface_base: self.surface_base.with_alpha_f32(base_alpha),
            surface_elevated: self.surface_elevated.with_alpha_f32(elev_alpha),
            outline: self.outline,
        }
    }
}

/// Dual-polarity token set for a single scheme (`VIVID`, `ADJACENT`, `INDUSTRIAL`, `OBSIDIAN`, `CHALK`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchemeBundle {
    pub scheme: ChromaScheme,
    pub key: String,
    pub name: String,
    pub note: String,
    pub dark: PolarityTokens,
    pub light: PolarityTokens,
}

impl SchemeBundle {
    pub fn for_polarity(&self, polarity: ChromaPolarity) -> &PolarityTokens {
        match polarity {
            ChromaPolarity::Dark => &self.dark,
            ChromaPolarity::Light => &self.light,
        }
    }
}

/// Complete wallpaper or album-cover extraction result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtractionResult {
    pub width: u32,
    pub height: u32,
    pub decode_ms: f64,
    pub analysis_ms: f64,
    pub mean_y: f64,
    pub p95_y: f64,
    pub p05_y: f64,
    pub mean_hue: f64,
    pub mean_chroma: f64,
    pub peaks: Vec<HuePeak>,
    /// Always contains all 5 schemes in locked order: VIVID, ADJACENT, INDUSTRIAL, OBSIDIAN, CHALK.
    pub schemes: Vec<SchemeBundle>,
}

impl ExtractionResult {
    pub fn scheme(&self, scheme: ChromaScheme) -> &SchemeBundle {
        self.schemes
            .iter()
            .find(|s| s.scheme == scheme)
            .unwrap_or(&self.schemes[0])
    }

    /// Export a `sigv.chroma-tokens/v1.0` JSON document compatible with Stage 2 tooling.
    pub fn export_tokens_json(
        &self,
        source_label: &str,
        source_file: &str,
        scheme: ChromaScheme,
        polarity: ChromaPolarity,
        material: ChromaMaterial,
    ) -> Result<String, ChromaError> {
        let bundle = self.scheme(scheme);
        let t = bundle.for_polarity(polarity);
        let active_alpha = match material {
            ChromaMaterial::Blur => t.alpha_blur,
            ChromaMaterial::Matte => t.alpha_matte,
        };
        let doc = ChromaTokensExport {
            schema: CHROMA_TOKENS_SCHEMA.to_string(),
            source: ExportSource {
                label: source_label.to_string(),
                file: source_file.to_string(),
                resolution: [self.width, self.height],
                mean_luminance_y: self.mean_y,
                mean_hue_deg: self.mean_hue,
            },
            selection: ExportSelection {
                scheme_key: bundle.key.clone(),
                scheme_name: bundle.name.clone(),
                polarity,
                material,
            },
            palette_6: ExportPalette6 {
                sig_vivid: t.sig_vivid.to_hex(),
                sig_soft: t.sig_soft.to_hex(),
                sig_secondary: t.sig_secondary.to_hex(),
                sig_tertiary: t.sig_tertiary.to_hex(),
                surface_base: t.surface_base.to_hex(),
                surface_elevated: t.surface_elevated.to_hex(),
            },
            palette_oklch: ExportPaletteOklch {
                sig_vivid: rgba_to_oklch(t.sig_vivid),
                sig_soft: rgba_to_oklch(t.sig_soft),
                sig_secondary: rgba_to_oklch(t.sig_secondary),
                sig_tertiary: rgba_to_oklch(t.sig_tertiary),
                surface_base: rgba_to_oklch(t.surface_base),
                surface_elevated: rgba_to_oklch(t.surface_elevated),
            },
            typography_and_edges: ExportTypography {
                text_primary: t.text_primary.to_hex(),
                text_secondary: t.text_secondary.to_hex(),
                text_muted: t.text_muted.to_hex(),
                border_hairline: t.border_hairline.to_hex(),
                border_strong: t.border_strong.to_hex(),
                on_vivid: t.on_vivid.to_hex(),
            },
            compositor_surface: ExportCompositorSurface {
                alpha_blur: t.alpha_blur,
                alpha_matte: t.alpha_matte,
                active_alpha,
                backdrop_blur_radius_px: if material == ChromaMaterial::Blur { 26 } else { 0 },
                outline: t.outline.to_hex(),
            },
            wcag_contrast: t.contrast,
        };
        Ok(serde_json::to_string_pretty(&doc)?)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChromaTokensExport {
    pub schema: String,
    pub source: ExportSource,
    pub selection: ExportSelection,
    pub palette_6: ExportPalette6,
    pub palette_oklch: ExportPaletteOklch,
    pub typography_and_edges: ExportTypography,
    pub compositor_surface: ExportCompositorSurface,
    pub wcag_contrast: ContrastReport,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportSource {
    pub label: String,
    pub file: String,
    pub resolution: [u32; 2],
    pub mean_luminance_y: f64,
    pub mean_hue_deg: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportSelection {
    pub scheme_key: String,
    pub scheme_name: String,
    pub polarity: ChromaPolarity,
    pub material: ChromaMaterial,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportPalette6 {
    #[serde(rename = "sig-vivid")]
    pub sig_vivid: String,
    #[serde(rename = "sig-soft")]
    pub sig_soft: String,
    #[serde(rename = "sig-secondary")]
    pub sig_secondary: String,
    #[serde(rename = "sig-tertiary")]
    pub sig_tertiary: String,
    #[serde(rename = "surface-base")]
    pub surface_base: String,
    #[serde(rename = "surface-elevated")]
    pub surface_elevated: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportPaletteOklch {
    #[serde(rename = "sig-vivid")]
    pub sig_vivid: Oklch,
    #[serde(rename = "sig-soft")]
    pub sig_soft: Oklch,
    #[serde(rename = "sig-secondary")]
    pub sig_secondary: Oklch,
    #[serde(rename = "sig-tertiary")]
    pub sig_tertiary: Oklch,
    #[serde(rename = "surface-base")]
    pub surface_base: Oklch,
    #[serde(rename = "surface-elevated")]
    pub surface_elevated: Oklch,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportTypography {
    #[serde(rename = "text-primary")]
    pub text_primary: String,
    #[serde(rename = "text-secondary")]
    pub text_secondary: String,
    #[serde(rename = "text-muted")]
    pub text_muted: String,
    #[serde(rename = "border-hairline")]
    pub border_hairline: String,
    #[serde(rename = "border-strong")]
    pub border_strong: String,
    #[serde(rename = "on-vivid")]
    pub on_vivid: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportCompositorSurface {
    pub alpha_blur: f32,
    pub alpha_matte: f32,
    pub active_alpha: f32,
    pub backdrop_blur_radius_px: u32,
    pub outline: String,
}

/* ---------------------------------------------------------------- OKLCH Math */

#[inline]
fn srgb_to_lin(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn lin_to_srgb(c: f64) -> f64 {
    if c <= 0.0 {
        0.0
    } else if c >= 1.0 {
        1.0
    } else if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

#[inline]
fn lin_to_oklab(r: f64, g: f64, b: f64) -> [f64; 3] {
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b)
        .max(0.0)
        .cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b)
        .max(0.0)
        .cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b)
        .max(0.0)
        .cbrt();
    [
        0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    ]
}

#[inline]
fn oklab_to_lin(l_cap: f64, a: f64, b: f64) -> [f64; 3] {
    let l_ = l_cap + 0.396_337_777_4 * a + 0.215_803_757_3 * b;
    let m_ = l_cap - 0.105_561_345_8 * a - 0.063_854_172_8 * b;
    let s_ = l_cap - 0.089_484_177_5 * a - 1.291_485_548_0 * b;
    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;
    [
        4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
        -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
        -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
    ]
}

#[inline]
fn oklch_to_lin(l_cap: f64, c: f64, h: f64) -> [f64; 3] {
    let hr = h * PI / 180.0;
    oklab_to_lin(l_cap, c * hr.cos(), c * hr.sin())
}

#[inline]
fn in_gamut(lin: [f64; 3]) -> bool {
    const EPS: f64 = 1e-4;
    lin[0] >= -EPS
        && lin[0] <= 1.0 + EPS
        && lin[1] >= -EPS
        && lin[1] <= 1.0 + EPS
        && lin[2] >= -EPS
        && lin[2] <= 1.0 + EPS
}

fn gamut_map(l_cap: f64, c: f64, h: f64) -> (f64, f64, f64) {
    if in_gamut(oklch_to_lin(l_cap, c, h)) {
        return (l_cap, c, h);
    }
    let mut lo = 0.0;
    let mut hi = c;
    // 16 bisection iterations achieve <1.5e-5 chroma precision (well below 8-bit sRGB step).
    for _ in 0..16 {
        let mid = (lo + hi) * 0.5;
        if in_gamut(oklch_to_lin(l_cap, mid, h)) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (l_cap, lo, h)
}

fn lch_to_srgb(l_cap: f64, c: f64, h: f64) -> [f64; 3] {
    let (ml, mc, mh) = gamut_map(l_cap, c, h);
    let lin = oklch_to_lin(ml, mc, mh);
    [
        lin_to_srgb(lin[0].clamp(0.0, 1.0)).clamp(0.0, 1.0),
        lin_to_srgb(lin[1].clamp(0.0, 1.0)).clamp(0.0, 1.0),
        lin_to_srgb(lin[2].clamp(0.0, 1.0)).clamp(0.0, 1.0),
    ]
}

/// Convert an sRGB `Rgba8` color into rounded perceptual OKLCH coordinates.
pub fn rgba_to_oklch(c: Rgba8) -> Oklch {
    let s = c.to_srgb_f64();
    let [l, a, b] = lin_to_oklab(srgb_to_lin(s[0]), srgb_to_lin(s[1]), srgb_to_lin(s[2]));
    let chroma = a.hypot(b);
    let mut hue = b.atan2(a) * 180.0 / PI;
    if hue < 0.0 {
        hue += 360.0;
    }
    Oklch {
        l: round_dp(l, 4),
        c: round_dp(chroma, 4),
        h: round_dp(hue, 1),
    }
}

#[inline]
pub fn rel_lum_srgb(s: [f64; 3]) -> f64 {
    0.2126 * srgb_to_lin(s[0]) + 0.7152 * srgb_to_lin(s[1]) + 0.0722 * srgb_to_lin(s[2])
}

/// Compute WCAG 2.1 contrast ratio between two normalized sRGB colors.
#[inline]
pub fn contrast_srgb(s1: [f64; 3], s2: [f64; 3]) -> f64 {
    let mut a = rel_lum_srgb(s1);
    let mut b = rel_lum_srgb(s2);
    if a < b {
        std::mem::swap(&mut a, &mut b);
    }
    (a + 0.05) / (b + 0.05)
}

#[inline]
fn over_srgb(fg: [f64; 3], bg: [f64; 3], alpha: f64) -> [f64; 3] {
    [
        fg[0] * alpha + bg[0] * (1.0 - alpha),
        fg[1] * alpha + bg[1] * (1.0 - alpha),
        fg[2] * alpha + bg[2] * (1.0 - alpha),
    ]
}

#[inline]
fn mix_srgb(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [
        a[0] * (1.0 - t) + b[0] * t,
        a[1] * (1.0 - t) + b[1] * t,
        a[2] * (1.0 - t) + b[2] * t,
    ]
}

#[inline]
fn hue_dist(a: f64, b: f64) -> f64 {
    let d = (a - b).abs() % 360.0;
    d.min(360.0 - d)
}

#[inline]
fn wrap_hue(h: f64) -> f64 {
    let m = h % 360.0;
    if m < 0.0 { m + 360.0 } else { m }
}

#[inline]
fn round_dp(v: f64, dp: i32) -> f64 {
    let factor = 10_f64.powi(dp);
    (v * factor).round() / factor
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = (((sorted.len() - 1) as f64) * (p / 100.0)).floor() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

/* ---------------------------------------------------------------- Token Derivation */

struct SchemeSpec {
    scheme: ChromaScheme,
    note: &'static str,
    hv: f64,
    cv: f64,
    h2: f64,
    c2: f64,
    h3: f64,
    c3: f64,
    hs: f64,
    cs_dark: f64,
    cs_light: f64,
    neutral_c: f64,
}

/// Dampen warm-yellow/orange neutral tint chroma to prevent muddy dark/light surfaces.
fn neutral_chroma_for_hue(base_nc: f64, hue: f64) -> f64 {
    if (10.0..=125.0).contains(&hue) {
        base_nc * 0.42
    } else if hue > 125.0 && hue <= 165.0 {
        base_nc * 0.60
    } else {
        base_nc
    }
}

fn derive_polarity(
    spec: &SchemeSpec,
    polarity: ChromaPolarity,
    bright_backdrop: [f64; 3],
    dark_backdrop: [f64; 3],
) -> PolarityTokens {
    let hs = spec.hs;
    let nc = neutral_chroma_for_hue(spec.neutral_c, hs);
    let dark = polarity == ChromaPolarity::Dark;

    let (base, elev, worst, a_blur) = if dark {
        let base = lch_to_srgb(0.155, nc, hs);
        let elev = lch_to_srgb(0.215, nc * 1.35, hs);
        let worst = bright_backdrop;
        let a_blur = (0.79 + 0.08 * rel_lum_srgb(worst).powf(0.75)).clamp(0.79, 0.86);
        (base, elev, worst, a_blur)
    } else {
        let base = lch_to_srgb(0.968, nc * 0.55, hs);
        let elev = lch_to_srgb(0.926, nc * 0.90, hs);
        let worst = dark_backdrop;
        let a_blur = (0.83 + 0.07 * (1.0 - rel_lum_srgb(worst))).clamp(0.83, 0.90);
        (base, elev, worst, a_blur)
    };
    let a_matte = 0.985_f32;

    let eff_base = over_srgb(base, worst, a_blur);
    let eff_elev = over_srgb(elev, eff_base, a_blur);
    let worst_bg = |s: [f64; 3]| contrast_srgb(s, eff_base).min(contrast_srgb(s, eff_elev));

    let dir = if dark { 1.0 } else { -1.0 };
    let tone_lock = |h: f64, c: f64, l0: f64, target: f64| -> [f64; 3] {
        let mut l_val = l0;
        for _ in 0..220 {
            let s = lch_to_srgb(l_val, c, h);
            if worst_bg(s) >= target {
                return s;
            }
            l_val += 0.004 * dir;
            if l_val <= 0.04 || l_val >= 0.99 {
                break;
            }
        }
        lch_to_srgb(l_val.clamp(0.04, 0.99), c, h)
    };

    let (vivid, sec, ter, soft, tp, ts, tm) = if dark {
        (
            tone_lock(spec.hv, spec.cv, 0.67, 5.4),
            tone_lock(spec.h2, spec.c2, 0.70, 5.2),
            tone_lock(spec.h3, spec.c3, 0.68, 5.2),
            tone_lock(spec.hv, spec.cs_dark, 0.87, 9.0),
            tone_lock(hs, nc.min(0.004), 0.965, 13.0),
            tone_lock(hs, (nc * 1.2).min(0.007), 0.80, 7.0),
            tone_lock(hs, (nc * 1.4).min(0.009), 0.65, 4.7),
        )
    } else {
        (
            tone_lock(spec.hv, spec.cv, 0.53, 4.8),
            tone_lock(spec.h2, spec.c2, 0.52, 4.8),
            tone_lock(spec.h3, spec.c3, 0.52, 4.8),
            lch_to_srgb(0.915, spec.cs_light, spec.hv),
            tone_lock(hs, (nc * 1.2).min(0.006), 0.20, 13.0),
            tone_lock(hs, (nc * 1.4).min(0.010), 0.41, 7.0),
            tone_lock(hs, (nc * 1.5).min(0.012), 0.54, 4.7),
        )
    };

    let hair = mix_srgb(elev, tp, if dark { 0.16 } else { 0.15 });
    let strong = mix_srgb(elev, tp, if dark { 0.36 } else { 0.42 });
    let black = lch_to_srgb(0.14, 0.004, hs);
    let white = lch_to_srgb(0.99, 0.002, hs);
    let on_vivid = if contrast_srgb(black, vivid) >= contrast_srgb(white, vivid) {
        black
    } else {
        white
    };

    // Locked calibrated polarity-matched 1px outer border (`--outline`).
    let outline = if dark {
        Rgba8::rgba(255, 255, 255, 24) // ~0.092
    } else {
        Rgba8::rgba(14, 18, 26, 27) // ~0.105
    };

    PolarityTokens {
        sig_vivid: Rgba8::from_srgb_f64(vivid),
        sig_soft: Rgba8::from_srgb_f64(soft),
        sig_secondary: Rgba8::from_srgb_f64(sec),
        sig_tertiary: Rgba8::from_srgb_f64(ter),
        surface_base: Rgba8::from_srgb_f64(base),
        surface_elevated: Rgba8::from_srgb_f64(elev),
        text_primary: Rgba8::from_srgb_f64(tp),
        text_secondary: Rgba8::from_srgb_f64(ts),
        text_muted: Rgba8::from_srgb_f64(tm),
        border_hairline: Rgba8::from_srgb_f64(hair),
        border_strong: Rgba8::from_srgb_f64(strong),
        on_vivid: Rgba8::from_srgb_f64(on_vivid),
        outline,
        alpha_blur: round_dp(a_blur, 3) as f32,
        alpha_matte: a_matte,
        contrast: ContrastReport {
            text: round_dp(worst_bg(tp), 2),
            secondary: round_dp(worst_bg(ts), 2),
            muted: round_dp(worst_bg(tm), 2),
            vivid: round_dp(worst_bg(vivid), 2),
            tertiary: round_dp(worst_bg(ter), 2),
            on_vivid: round_dp(contrast_srgb(on_vivid, vivid), 2),
        },
    }
}

/// Derive (and cache) either static industrial preset (`OBSIDIAN` or `CHALK`) against worst-case
/// pure-white / pure-black backdrops.
pub fn static_preset(scheme: ChromaScheme) -> SchemeBundle {
    static OBSIDIAN: OnceLock<SchemeBundle> = OnceLock::new();
    static CHALK: OnceLock<SchemeBundle> = OnceLock::new();
    match scheme {
        ChromaScheme::Chalk => CHALK
            .get_or_init(|| build_static_preset(ChromaScheme::Chalk))
            .clone(),
        _ => OBSIDIAN
            .get_or_init(|| build_static_preset(ChromaScheme::Obsidian))
            .clone(),
    }
}

fn build_static_preset(scheme: ChromaScheme) -> SchemeBundle {
    let spec = match scheme {
        ChromaScheme::Chalk => SchemeSpec {
            scheme: ChromaScheme::Chalk,
            note: "Pure achromatic graphite + vermilion alarm",
            hv: 250.0,
            cv: 0.012,
            h2: 250.0,
            c2: 0.004,
            h3: 27.0,
            c3: 0.175,
            hs: 250.0,
            cs_dark: 0.004,
            cs_light: 0.006,
            neutral_c: 0.0,
        },
        _ => SchemeSpec {
            scheme: ChromaScheme::Obsidian,
            note: "Surgical cyan signal on cold obsidian",
            hv: 212.0,
            cv: 0.145,
            h2: 255.0,
            c2: 0.095,
            h3: 45.0,
            c3: 0.165,
            hs: 218.0,
            cs_dark: 0.024,
            cs_light: 0.036,
            neutral_c: 0.0085,
        },
    };
    let worst_bright = [0.98, 0.98, 0.98];
    let worst_dark = [0.02, 0.02, 0.02];
    SchemeBundle {
        scheme: spec.scheme,
        key: spec.scheme.key().to_string(),
        name: spec.scheme.display_name().to_string(),
        note: spec.note.to_string(),
        dark: derive_polarity(&spec, ChromaPolarity::Dark, worst_bright, worst_dark),
        light: derive_polarity(&spec, ChromaPolarity::Light, worst_bright, worst_dark),
    }
}

/* ---------------------------------------------------------------- Fast Image Analysis */

/// Fast bilinear/box downsampler producing an RGBA8 buffer of size `(dst_w, dst_h)`.
fn downsample_rgba(
    src_w: u32,
    src_h: u32,
    src_rgba: &[u8],
    dst_w: u32,
    dst_h: u32,
) -> Vec<u8> {
    if src_w == dst_w && src_h == dst_h {
        return src_rgba.to_vec();
    }
    let mut out = vec![0_u8; (dst_w as usize) * (dst_h as usize) * 4];
    let sx_step = (src_w as f64) / (dst_w as f64);
    let sy_step = (src_h as f64) / (dst_h as f64);

    // For large downscale factors, sample up to a 2x2 tap per destination pixel for O(dst) speed
    // while avoiding point-sampling aliasing.
    for dy in 0..dst_h {
        let y_start = (f64::from(dy) * sy_step) as u32;
        let y_mid = ((f64::from(dy) + 0.5) * sy_step) as u32;
        let y0 = y_start.min(src_h - 1) as usize;
        let y1 = y_mid.min(src_h - 1) as usize;

        for dx in 0..dst_w {
            let x_start = (f64::from(dx) * sx_step) as u32;
            let x_mid = ((f64::from(dx) + 0.5) * sx_step) as u32;
            let x0 = x_start.min(src_w - 1) as usize;
            let x1 = x_mid.min(src_w - 1) as usize;

            let i00 = (y0 * src_w as usize + x0) * 4;
            let i10 = (y0 * src_w as usize + x1) * 4;
            let i01 = (y1 * src_w as usize + x0) * 4;
            let i11 = (y1 * src_w as usize + x1) * 4;

            let dst_idx = (dy as usize * dst_w as usize + dx as usize) * 4;
            for ch in 0..4 {
                let sum = u32::from(src_rgba[i00 + ch])
                    + u32::from(src_rgba[i10 + ch])
                    + u32::from(src_rgba[i01 + ch])
                    + u32::from(src_rgba[i11 + ch]);
                out[dst_idx + ch] = ((sum + 2) >> 2) as u8;
            }
        }
    }
    out
}

/// Extract all 5 SIGV schemes directly from an in-memory RGBA8 image buffer.
pub fn extract_from_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
    tuning: ChromaTuning,
) -> Result<ExtractionResult, ChromaError> {
    if width == 0 || height == 0 {
        return Err(ChromaError::EmptyImage(width, height));
    }
    let expected = (width as usize) * (height as usize) * 4;
    if rgba.len() != expected {
        return Err(ChromaError::InvalidBuffer {
            expected,
            actual: rgba.len(),
        });
    }

    let t0 = Instant::now();

    // 1) Analysis grid (<= 192px wide)
    let sw = width.min(192);
    let sh = ((f64::from(sw) * f64::from(height)) / f64::from(width))
        .round()
        .clamp(1.0, 192.0) as u32;
    let small = downsample_rgba(width, height, rgba, sw, sh);

    let n = (sw as usize) * (sh as usize);
    let mut l_arr = vec![0.0_f64; n];
    let mut c_arr = vec![0.0_f64; n];
    let mut h_arr = vec![0.0_f64; n];
    let mut y_arr = vec![0.0_f64; n];
    let mut mask = vec![false; n];

    const NB: usize = 72;
    let mut hist = [0.0_f64; NB];
    let mut sum_y = 0.0;
    let mut sum_a = 0.0;
    let mut sum_b = 0.0;

    // Precompute exact 256-entry sRGB u8 -> linear LUT to avoid 60k+ powf() calls on opaque pixels.
    let mut srgb_lut = [0.0_f64; 256];
    for (idx, slot) in srgb_lut.iter_mut().enumerate() {
        *slot = srgb_to_lin(idx as f64 / 255.0);
    }

    for i in 0..n {
        let o = i * 4;
        let a_u8 = small[o + 3];
        let (lr, lg, lb) = if a_u8 == 255 {
            (
                srgb_lut[small[o] as usize],
                srgb_lut[small[o + 1] as usize],
                srgb_lut[small[o + 2] as usize],
            )
        } else {
            let alpha = f64::from(a_u8) / 255.0;
            let sr = (f64::from(small[o]) / 255.0) * alpha + 0.05 * (1.0 - alpha);
            let sg = (f64::from(small[o + 1]) / 255.0) * alpha + 0.06 * (1.0 - alpha);
            let sb = (f64::from(small[o + 2]) / 255.0) * alpha + 0.07 * (1.0 - alpha);
            (srgb_to_lin(sr), srgb_to_lin(sg), srgb_to_lin(sb))
        };

        let y = 0.2126 * lr + 0.7152 * lg + 0.0722 * lb;
        y_arr[i] = y;
        sum_y += y;

        let [l_val, a_val, b_val] = lin_to_oklab(lr, lg, lb);
        sum_a += a_val;
        sum_b += b_val;

        let c_val = a_val.hypot(b_val);
        let mut h_val = b_val.atan2(a_val) * 180.0 / PI;
        if h_val < 0.0 {
            h_val += 360.0;
        }

        l_arr[i] = l_val;
        c_arr[i] = c_val;
        h_arr[i] = h_val;

        if c_val > 0.035 && l_val > 0.16 && l_val < 0.97 {
            mask[i] = true;
            let weight = c_val.powf(1.65) * ((l_val - 0.14) / 0.30).clamp(0.15, 1.0);
            let bin = ((h_val / (360.0 / NB as f64)).floor() as usize) % NB;
            hist[bin] += weight;
        }
    }

    // 2) Worst-case blurred backdrop sample (48x27 derived directly from `small`)
    let blur_grid = downsample_rgba(sw, sh, &small, 48, 27);
    let bn = 48 * 27;
    let mut blur_samples = Vec::with_capacity(bn);
    for i in 0..bn {
        let o = i * 4;
        let alpha = f64::from(blur_grid[o + 3]) / 255.0;
        let sr = (f64::from(blur_grid[o]) / 255.0) * alpha + 0.05 * (1.0 - alpha);
        let sg = (f64::from(blur_grid[o + 1]) / 255.0) * alpha + 0.06 * (1.0 - alpha);
        let sb = (f64::from(blur_grid[o + 2]) / 255.0) * alpha + 0.07 * (1.0 - alpha);
        let s = [sr, sg, sb];
        blur_samples.push((rel_lum_srgb(s), s));
    }
    blur_samples.sort_by(|a, b| a.0.total_cmp(&b.0));
    let bright_backdrop = blur_samples[(bn * 95 / 100).min(bn - 1)].1;
    let dark_backdrop = blur_samples[bn * 5 / 100].1;

    // 3) Circular Gaussian smoothing over 72 hue bins
    let mut kernel = [0.0_f64; 13];
    for (idx, k) in kernel.iter_mut().enumerate() {
        let j = idx as f64 - 6.0;
        *k = (-0.5 * (j / 2.0).powi(2)).exp();
    }
    let mut sm = [0.0_f64; NB];
    let mut sm_max = 0.0_f64;
    for (i, slot) in sm.iter_mut().enumerate() {
        let mut acc = 0.0;
        for (k_idx, &kv) in kernel.iter().enumerate() {
            let j = k_idx as isize - 6;
            let b_idx = (i as isize + j).rem_euclid(NB as isize) as usize;
            acc += hist[b_idx] * kv;
        }
        *slot = acc;
        if acc > sm_max {
            sm_max = acc;
        }
    }

    // 4) Extract up to 4 salient hue peaks separated by >= 36 degrees
    let mut peaks: Vec<HuePeak> = Vec::new();
    if sm_max > 0.0 {
        let mut cand: Vec<usize> = (0..NB)
            .filter(|&i| {
                sm[i] > 0.0
                    && sm[i] >= sm[(i + NB - 1) % NB]
                    && sm[i] >= sm[(i + 1) % NB]
            })
            .collect();
        cand.sort_by(|&a, &b| sm[b].total_cmp(&sm[a]));

        for i in cand {
            if sm[i] < 0.05 * sm_max {
                break;
            }
            let hc = ((i as f64 + 0.5) * 360.0) / NB as f64;
            if !peaks.iter().all(|p| hue_dist(hc, p.h) >= 36.0) {
                continue;
            }

            let mut sin_sum = 0.0;
            let mut cos_sum = 0.0;
            let mut sel_c = Vec::new();
            let mut sel_l = Vec::new();
            for k in 0..n {
                if !mask[k] {
                    continue;
                }
                if hue_dist(h_arr[k], hc) < 22.0 {
                    let ws = c_arr[k] * l_arr[k].clamp(0.25, 1.0).powi(2);
                    let ang = h_arr[k] * PI / 180.0;
                    sin_sum += ang.sin() * ws;
                    cos_sum += ang.cos() * ws;
                    sel_c.push(c_arr[k]);
                    sel_l.push(l_arr[k]);
                }
            }
            if sel_c.is_empty() {
                continue;
            }
            sel_c.sort_by(f64::total_cmp);
            sel_l.sort_by(f64::total_cmp);
            let hm = wrap_hue(sin_sum.atan2(cos_sum) * 180.0 / PI);
            let p_c = percentile(&sel_c, 88.0);
            let p_l = percentile(&sel_l, 50.0);
            peaks.push(HuePeak {
                h: round_dp(hm, 1),
                c: round_dp(p_c, 4),
                l: round_dp(p_l, 3),
                share: round_dp(sel_c.len() as f64 / n as f64, 4),
                score: round_dp(sm[i] / sm_max, 3),
                hex: Rgba8::from_srgb_f64(lch_to_srgb(p_l.clamp(0.48, 0.78), p_c, hm)).to_hex(),
            });
            if peaks.len() >= 4 {
                break;
            }
        }
    }

    let mean_a = sum_a / n as f64;
    let mean_b = sum_b / n as f64;
    let mean_chroma = mean_a.hypot(mean_b);
    let mean_hue = if mean_chroma < 0.005 {
        212.0
    } else {
        wrap_hue(mean_b.atan2(mean_a) * 180.0 / PI)
    };

    y_arr.sort_by(f64::total_cmp);
    let mean_y = round_dp(sum_y / n as f64, 3);
    let p95_y = round_dp(percentile(&y_arr, 95.0), 3);
    let p05_y = round_dp(percentile(&y_arr, 5.0), 3);

    // 5) Build 3 dynamic schemes + 2 static presets
    let fallback_peak = HuePeak {
        h: mean_hue,
        c: 0.08,
        l: 0.55,
        share: 1.0,
        score: 1.0,
        hex: "#38bdf8".to_string(),
    };
    let active_peaks: Vec<&HuePeak> = if peaks.is_empty() {
        vec![&fallback_peak]
    } else {
        peaks.iter().collect()
    };

    let p1 = active_peaks
        .iter()
        .copied()
        .max_by(|a, b| {
            let sa = a.score * (0.55 + a.c.min(0.26) * 2.4);
            let sb = b.score * (0.55 + b.c.min(0.26) * 2.4);
            sa.total_cmp(&sb)
        })
        .unwrap_or(&fallback_peak);

    let p2 = active_peaks
        .iter()
        .copied()
        .filter(|p| !std::ptr::eq(*p, p1))
        .max_by(|a, b| a.score.total_cmp(&b.score));

    let p3 = active_peaks
        .iter()
        .copied()
        .filter(|p| {
            !std::ptr::eq(*p, p1)
                && p2.is_none_or(|q| !std::ptr::eq(*p, q))
                && hue_dist(p.h, p1.h) >= 42.0
                && p2.is_none_or(|q| hue_dist(p.h, q.h) >= 42.0)
        })
        .max_by(|a, b| a.score.total_cmp(&b.score));

    let shift = tuning.hue_shift_deg;
    let ceil = tuning.chroma_ceiling.clamp(0.04, 0.28);

    let h1 = wrap_hue(p1.h + shift);
    let h2 = wrap_hue(p2.map_or(p1.h + 42.0, |p| p.h) + shift);
    let mut h3 = wrap_hue(p3.map_or(p1.h + 175.0, |p| p.h) + shift);
    if hue_dist(h3, h1) < 42.0 || hue_dist(h3, h2) < 32.0 {
        h3 = wrap_hue(h1 + 165.0);
    }

    let c1 = (p1.c * 1.18).clamp(0.145, ceil);
    let c2 = p2.map_or(p1.c, |p| p.c).clamp(0.10, 0.175_f64.min(ceil));
    let adj_h = if p2.is_some() && hue_dist(h2, h1) >= 25.0 {
        h2
    } else {
        wrap_hue(h1 + 36.0)
    };

    let dynamic_specs = [
        SchemeSpec {
            scheme: ChromaScheme::Vivid,
            note: "Dominant hue at precision signal chroma",
            hv: h1,
            cv: c1,
            h2,
            c2: c2 * 0.88,
            h3,
            c3: 0.16_f64.min(ceil),
            hs: h1,
            cs_dark: 0.032,
            cs_light: 0.045,
            neutral_c: 0.0085,
        },
        SchemeSpec {
            scheme: ChromaScheme::Adjacent,
            note: "Secondary hue promoted, primary demoted",
            hv: adj_h,
            cv: (c2 * 1.22).clamp(0.13, 0.20_f64.min(ceil)),
            h2: h1,
            c2: c1 * 0.72,
            h3: if hue_dist(h3, h2) >= 42.0 {
                h3
            } else {
                wrap_hue(h2 + 155.0)
            },
            c3: 0.15_f64.min(ceil),
            hs: adj_h,
            cs_dark: 0.028,
            cs_light: 0.040,
            neutral_c: 0.0075,
        },
        SchemeSpec {
            scheme: ChromaScheme::Industrial,
            note: "Low-chroma steel accent + amber/red alarm",
            hv: h1,
            cv: 0.088_f64.min(ceil),
            h2: h1,
            c2: 0.038,
            h3: if hue_dist(h1, 68.0) > 48.0 {
                68.0
            } else {
                26.0
            },
            c3: 0.165_f64.min(ceil),
            hs: h1,
            cs_dark: 0.014,
            cs_light: 0.020,
            neutral_c: 0.003,
        },
    ];

    let mut schemes: Vec<SchemeBundle> = dynamic_specs
        .iter()
        .map(|sp| SchemeBundle {
            scheme: sp.scheme,
            key: sp.scheme.key().to_string(),
            name: sp.scheme.display_name().to_string(),
            note: sp.note.to_string(),
            dark: derive_polarity(sp, ChromaPolarity::Dark, bright_backdrop, dark_backdrop),
            light: derive_polarity(sp, ChromaPolarity::Light, bright_backdrop, dark_backdrop),
        })
        .collect();
    schemes.push(static_preset(ChromaScheme::Obsidian));
    schemes.push(static_preset(ChromaScheme::Chalk));

    let analysis_ms = t0.elapsed().as_secs_f64() * 1000.0;

    Ok(ExtractionResult {
        width,
        height,
        decode_ms: 0.0,
        analysis_ms: round_dp(analysis_ms, 3),
        mean_y,
        p95_y,
        p05_y,
        mean_hue: round_dp(mean_hue, 1),
        mean_chroma: round_dp(mean_chroma, 4),
        peaks,
        schemes,
    })
}

/// Extract all 5 SIGV OKLCH schemes directly from an already-decoded `image::DynamicImage`
/// (avoids decoding large wallpapers twice when also rendering `Layer::Background`).
pub fn extract_from_dynamic_image(
    img: &image::DynamicImage,
    tuning: ChromaTuning,
) -> Result<ExtractionResult, ChromaError> {
    let (w, h) = (img.width(), img.height());
    // Resize directly to the <=192px analysis grid in a single fast Triangle pass.
    let rgba_img = if w > 192 {
        let sw = 192_u32;
        let sh = ((f64::from(sw) * f64::from(h)) / f64::from(w))
            .round()
            .clamp(1.0, 192.0) as u32;
        img.resize_exact(sw, sh, FilterType::Triangle).to_rgba8()
    } else {
        img.to_rgba8()
    };

    let mut result = extract_from_rgba(
        rgba_img.width(),
        rgba_img.height(),
        rgba_img.as_raw(),
        tuning,
    )?;
    result.width = w;
    result.height = h;
    Ok(result)
}

/// Decode an image file (JPEG / PNG / WebP) by sniffing magic bytes so misnamed extensions
/// (e.g. PNG saved as `.jpg`) work reliably, then extract all 5 SIGV OKLCH schemes.
pub fn extract_from_path(
    path: &Path,
    tuning: ChromaTuning,
) -> Result<ExtractionResult, ChromaError> {
    let t_dec = Instant::now();
    let img = ImageReader::open(path)?.with_guessed_format()?.decode()?;
    let decode_ms = t_dec.elapsed().as_secs_f64() * 1000.0;

    let mut result = extract_from_dynamic_image(&img, tuning)?;
    result.decode_ms = round_dp(decode_ms, 3);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn hex_round_trip_and_oklch_conversion() {
        let c = Rgba8::rgb(0x38, 0xbd, 0xf8);
        assert_eq!(c.to_hex(), "#38bdf8");
        assert_eq!(Rgba8::from_hex("#38bdf8"), Some(c));
        let lch = rgba_to_oklch(c);
        assert!(lch.l > 0.65 && lch.l < 0.85);
        assert!(lch.h > 210.0 && lch.h < 245.0);
    }

    #[test]
    fn synthetic_4k_analysis_meets_wcag_aaa_and_speed_budget() {
        // Synthesize a 1920x1080 gradient + vivid ember accent block
        let w = 1920_u32;
        let h = 1080_u32;
        let mut buf = vec![0_u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let o = ((y * w + x) * 4) as usize;
                if x < w / 3 {
                    buf[o] = 225;
                    buf[o + 1] = 88;
                    buf[o + 2] = 32;
                } else {
                    buf[o] = 18;
                    buf[o + 1] = 28;
                    buf[o + 2] = 44;
                }
                buf[o + 3] = 255;
            }
        }
        let budget_ms = if cfg!(debug_assertions) { 60.0 } else { 10.0 };
        let res = extract_from_rgba(w, h, &buf, ChromaTuning::default()).expect("extract");
        assert_eq!(res.schemes.len(), 5);
        assert!(
            res.analysis_ms < budget_ms,
            "analysis took {}ms (budget < {budget_ms}ms)",
            res.analysis_ms
        );
        for sc in &res.schemes {
            assert!(sc.dark.contrast.text >= 7.0, "{} dark text contrast < 7", sc.name);
            assert!(sc.light.contrast.text >= 7.0, "{} light text contrast < 7", sc.name);
            assert!(sc.dark.contrast.vivid >= 5.0, "{} dark vivid contrast < 5", sc.name);
            assert!(sc.light.contrast.vivid >= 4.5, "{} light vivid contrast < 4.5", sc.name);
        }

        let json = res
            .export_tokens_json("TEST", "test.png", ChromaScheme::Vivid, ChromaPolarity::Dark, ChromaMaterial::Blur)
            .expect("export json");
        let parsed: ChromaTokensExport = serde_json::from_str(&json).expect("reparse");
        assert_eq!(parsed.schema, CHROMA_TOKENS_SCHEMA);
    }

    #[test]
    fn baseline_wallpapers_pass_wcag_aaa_when_vault_present() {
        let vault = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Wallpapers");
        if !vault.exists() {
            return;
        }
        let baselines = [
            "wallhaven-w55m8x.jpg",
            "MXBpbZp.png",
            "cornelius-dammrich-2003-mainshot-crop-hd-04.jpg",
            "pexels-denis-linine-214373-714258.jpg",
            "pexels-karnib-1198741.jpg",
            "qs-niri.jpg",
        ];
        let budget_ms = if cfg!(debug_assertions) { 60.0 } else { 10.0 };
        for file in baselines {
            let p = vault.join(file);
            if !p.exists() {
                continue;
            }
            let res = extract_from_path(&p, ChromaTuning::default())
                .unwrap_or_else(|e| panic!("failed extracting {file}: {e}"));
            assert!(
                res.analysis_ms < budget_ms,
                "{file}: analysis took {}ms (budget < {budget_ms}ms)",
                res.analysis_ms
            );
            for sc in &res.schemes {
                assert!(
                    sc.dark.contrast.text >= 12.0,
                    "{file} {} dark text contrast {}",
                    sc.name,
                    sc.dark.contrast.text
                );
                assert!(
                    sc.light.contrast.text >= 12.0,
                    "{file} {} light text contrast {}",
                    sc.name,
                    sc.light.contrast.text
                );
                assert!(
                    sc.dark.contrast.secondary >= 7.0,
                    "{file} {} dark secondary contrast {}",
                    sc.name,
                    sc.dark.contrast.secondary
                );
                assert!(
                    sc.light.contrast.secondary >= 7.0,
                    "{file} {} light secondary contrast {}",
                    sc.name,
                    sc.light.contrast.secondary
                );
            }
        }
    }
}
