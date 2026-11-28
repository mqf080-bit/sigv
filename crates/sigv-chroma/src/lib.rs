//! SIGV dynamic 6-color OKLCH chroma extraction and WCAG AAA contrast solver.
//!
//! M0 defines the locked token schema compatible with Stage 1/2 `chroma-tokens.json`.
//! M1 implements the full 72-bin OKLCH wallpaper & album-art extractor.

use serde::{Deserialize, Serialize};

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

/// Linear or sRGB color triplet with alpha (`0..=255`).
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

    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }
}

/// Locked 6-color semantic surface & signal palette.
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
    /// Default Obsidian-Dark calibrated fallback palette.
    fn default() -> Self {
        Self {
            scheme: ChromaScheme::Vivid,
            sig_vivid: Rgba8::rgb(0x38, 0xbd, 0xf8),
            sig_soft: Rgba8::rgb(0x7d, 0xd3, 0xfc),
            sig_secondary: Rgba8::rgb(0xf5, 0x9e, 0x0b),
            sig_tertiary: Rgba8::rgb(0x34, 0xd3, 0x99),
            surface_base: Rgba8::rgba(0x10, 0x13, 0x18, 0xd4),
            surface_elevated: Rgba8::rgba(0x18, 0x1d, 0x24, 0xeb),
            outline: Rgba8::rgba(0xff, 0xff, 0xff, 0x1f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_formatting_works() {
        assert_eq!(Rgba8::rgb(0x38, 0xbd, 0xf8).to_hex(), "#38bdf8");
        assert_eq!(Rgba8::rgba(0x10, 0x13, 0x18, 0xd4).to_hex(), "#101318d4");
    }
}
