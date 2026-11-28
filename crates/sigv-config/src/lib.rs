//! SIGV modular TOML + Niri KDL configuration governance.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("TOML parse error: {0}")]
    TomlParse(#[from] toml::de::Error),
    #[error("TOML serialize error: {0}")]
    TomlSerialize(#[from] toml::ser::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Polarity {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Material {
    #[default]
    Blur,
    Matte,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BarEdge {
    #[default]
    Bottom,
    Top,
    Left,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    pub polarity: Polarity,
    pub material: Material,
    pub outline_1px: bool,
    pub sync_portal_color_scheme: bool,
    pub wallpaper: Option<PathBuf>,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            polarity: Polarity::Dark,
            material: Material::Blur,
            outline_1px: true,
            sync_portal_color_scheme: true,
            wallpaper: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BarConfig {
    pub edge: BarEdge,
    pub height_px: u32,
    pub left_width_px: u32,
    pub vernier_slots: usize,
}

impl Default for BarConfig {
    fn default() -> Self {
        Self {
            edge: BarEdge::Bottom,
            height_px: 38,
            left_width_px: 48,
            vernier_slots: 5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SigvConfig {
    pub theme: ThemeConfig,
    pub bar: BarConfig,
}

impl SigvConfig {
    /// Load configuration from a SIGV config directory (`$XDG_CONFIG_HOME/sigv`).
    /// Missing files gracefully fall back to locked v1.0 defaults.
    pub fn load_from_dir(dir: &Path) -> Result<Self, ConfigError> {
        let mut cfg = Self::default();
        let theme_path = dir.join("theme.toml");
        if theme_path.exists() {
            let raw = fs::read_to_string(&theme_path).map_err(|source| ConfigError::Io {
                path: theme_path.clone(),
                source,
            })?;
            cfg.theme = toml::from_str(&raw)?;
        }
        let bar_path = dir.join("bar.toml");
        if bar_path.exists() {
            let raw = fs::read_to_string(&bar_path).map_err(|source| ConfigError::Io {
                path: bar_path.clone(),
                source,
            })?;
            cfg.bar = toml::from_str(&raw)?;
        }
        Ok(cfg)
    }

    pub fn to_theme_toml(&self) -> Result<String, ConfigError> {
        Ok(toml::to_string_pretty(&self.theme)?)
    }
}

/// Resolve SIGV configuration directory, honoring `XDG_CONFIG_HOME` for sandbox isolation.
pub fn config_dir() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("sigv");
    }
    if let Ok(home) = env::var("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home).join(".config").join("sigv");
    }
    PathBuf::from("/tmp/sigv-config")
}

/// Resolve SIGV runtime socket directory, honoring `SIGV_RUNTIME_DIR` first for dev sandboxes.
pub fn runtime_dir() -> PathBuf {
    if let Ok(custom) = env::var("SIGV_RUNTIME_DIR")
        && !custom.is_empty()
    {
        return PathBuf::from(custom);
    }
    if let Ok(xdg) = env::var("XDG_RUNTIME_DIR")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("sigv");
    }
    PathBuf::from("/tmp/sigv-runtime")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_matches_v1_locks() {
        let cfg = SigvConfig::default();
        assert_eq!(cfg.theme.polarity, Polarity::Dark);
        assert_eq!(cfg.theme.material, Material::Blur);
        assert!(cfg.theme.outline_1px);
        assert_eq!(cfg.bar.edge, BarEdge::Bottom);
        assert_eq!(cfg.bar.height_px, 38);
        assert_eq!(cfg.bar.left_width_px, 48);
        assert_eq!(cfg.bar.vernier_slots, 5);
    }

    #[test]
    fn theme_toml_round_trip() {
        let cfg = SigvConfig::default();
        let encoded = cfg.to_theme_toml().expect("serialize theme");
        let parsed: ThemeConfig = toml::from_str(&encoded).expect("deserialize theme");
        assert_eq!(parsed, cfg.theme);
    }
}
