//! SIGV modular TOML configuration governance, leaf-node diffing, Niri KDL inspection,
//! and zero-poll Linux `inotify` hot-reload watching.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use inotify::{Inotify, WatchMask};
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
    #[error("TOML parse error in {file}: {source}")]
    TomlParse {
        file: String,
        #[source]
        source: toml::de::Error,
    },
    #[error("TOML serialize error: {0}")]
    TomlSerialize(#[from] toml::ser::Error),
    #[error("inotify watcher error: {0}")]
    Watch(#[source] std::io::Error),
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
pub enum WallpaperBackend {
    /// Render static `Layer::Background` wallpaper natively inside `sigv-daemon` via `wl_shm`.
    #[default]
    Builtin,
    /// Delegate wallpaper rendering and transitions to external `awww img`.
    Awww,
    /// Do not render or set desktop wallpaper (chroma extraction only).
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BarEdge {
    #[default]
    Bottom,
    Top,
    Left,
}

/// Visual layout form of the detached floating `sigv-bar` (`SURFACES_V2.md §1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BarForm {
    /// Form A (Locked Default): single detached 0px floating rail (`1fr | auto | 1fr`).
    #[default]
    Rail,
    /// Form B (First-Class Toggle): 3 independent 0px floating islands exposing live wallpaper.
    TriIsland,
}

/// Surface material preset for standalone `sigv-widget-*` desktop widgets (`SURFACES_V2.md §3.2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum WidgetStyle {
    /// Locked default: lightweight 1px gallery wireframe with adaptive contrast backing.
    #[default]
    Wireframe,
    /// Single-pass 26px compositor backdrop blur.
    Frosted,
    /// 100% opaque `surface-base` Matte Solid.
    Matte,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    pub polarity: Polarity,
    pub material: Material,
    pub scheme: String,
    pub outline_1px: bool,
    pub blur_radius_px: u32,
    pub hue_shift_deg: f64,
    pub chroma_ceiling: f64,
    pub sync_portal_color_scheme: bool,
    pub wallpaper_backend: WallpaperBackend,
    pub wallpaper: Option<PathBuf>,
    /// Light-mode mineral film grain intensity (`0.000` Eco, `0.032` Standard, `0.060` Heavy).
    pub grain_opacity: f32,
    /// Locked 6-preset monumental display clock font ID (`"01"`..`"06"`, default `"01"`).
    pub display_font: String,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            polarity: Polarity::Dark,
            material: Material::Blur,
            scheme: "vivid".into(),
            outline_1px: true,
            blur_radius_px: 26,
            hue_shift_deg: 0.0,
            chroma_ceiling: 0.24,
            sync_portal_color_scheme: true,
            wallpaper_backend: WallpaperBackend::Builtin,
            wallpaper: None,
            grain_opacity: 0.032,
            display_font: "01".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BarConfig {
    pub edge: BarEdge,
    pub form: BarForm,
    /// Optional 1px `--v-28` hairline bridge behind Form B Tri-Island gaps (`false` = Pure default).
    pub tri_bridge: bool,
    pub height_px: u32,
    pub left_width_px: u32,
    pub vernier_slots: usize,
    pub distro_mark: String,
    pub show_media_pill: bool,
    /// Stable SNI application keys pinned directly on `sigv-bar` (all others fold into `sigv-tray`).
    pub pinned_tray_items: Vec<String>,
    /// Stable SNI application keys completely hidden from both `sigv-bar` and `sigv-tray`.
    pub hidden_tray_items: Vec<String>,
}

impl Default for BarConfig {
    fn default() -> Self {
        Self {
            edge: BarEdge::Bottom,
            form: BarForm::Rail,
            tri_bridge: false,
            height_px: 38,
            left_width_px: 48,
            vernier_slots: 5,
            distro_mark: "arch".into(),
            show_media_pill: true,
            pinned_tray_items: Vec::new(),
            hidden_tray_items: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ControlsConfig {
    pub zero_poll_when_closed: bool,
    pub overdrive_threshold_pct: u32,
    pub fft_enabled: bool,
    pub fft_bands: u32,
    pub per_track_album_chroma: bool,
    pub osd_auto_dismiss_ms: u32,
    pub notify_auto_dismiss_ms: u32,
    pub notify_max_visible: u32,
    pub inbox_default_month: bool,
    /// Ordered 4-unit architectural grid tiles in `sigv-control` (`"<id>:2"` for 2x1 Hero, `"<id>:1"` for 1x1 Toggle).
    /// Supported IDs: `"wifi"`, `"bluetooth"`, `"dnd"`, `"theme"`, `"material"`, `"power_profile"`, `"mic_mute"`.
    pub tiles: Vec<String>,
    /// Ordered recessed meter faders in `sigv-control` (`"volume"`, `"mic"`, `"brightness"`).
    pub sliders: Vec<String>,
}

impl Default for ControlsConfig {
    fn default() -> Self {
        Self {
            zero_poll_when_closed: true,
            overdrive_threshold_pct: 90,
            fft_enabled: true,
            fft_bands: 32,
            per_track_album_chroma: true,
            osd_auto_dismiss_ms: 1400,
            notify_auto_dismiss_ms: 5000,
            notify_max_visible: 3,
            inbox_default_month: false,
            tiles: vec![
                "wifi:2".into(),
                "bluetooth:2".into(),
                "dnd:1".into(),
                "theme:1".into(),
                "material:1".into(),
                "power_profile:1".into(),
            ],
            sliders: vec!["volume".into(), "brightness".into()],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MotionConfig {
    pub personality: String,
    pub enter_bezier: [f32; 4],
    pub exit_bezier: [f32; 4],
    pub enter_ms: u32,
    pub exit_ms: u32,
    pub shift_px: f32,
    pub reveal: String,
    pub stagger_ms: u32,
    pub stagger_cap_ms: u32,
    pub slow_scale: f32,
}

impl Default for MotionConfig {
    fn default() -> Self {
        Self {
            personality: "sigv-expo".into(),
            enter_bezier: [0.08, 0.57, 0.27, 1.00],
            exit_bezier: [0.53, 0.00, 0.99, 0.36],
            enter_ms: 200,
            exit_ms: 155,
            shift_px: 14.0,
            reveal: "curtain".into(),
            stagger_ms: 14,
            stagger_cap_ms: 60,
            slow_scale: 1.0,
        }
    }
}

fn default_widget_anchor() -> String {
    "bottom-left".into()
}

fn default_widget_margin() -> [i32; 4] {
    [20, 20, 56, 20]
}

fn default_widget_width() -> u32 {
    312
}

fn default_widget_height() -> u32 {
    126
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StandaloneWidgetConfig {
    pub id: String,
    pub enabled: bool,
    pub layer: String,
    pub provider: String,
    pub script: Option<String>,
    pub occluded_auto_sleep: bool,
    #[serde(default = "default_widget_anchor")]
    pub anchor: String,
    #[serde(default = "default_widget_margin")]
    pub margin: [i32; 4],
    #[serde(default = "default_widget_width")]
    pub width: u32,
    #[serde(default = "default_widget_height")]
    pub height: u32,
}

impl Default for StandaloneWidgetConfig {
    fn default() -> Self {
        Self {
            id: "custom".into(),
            enabled: false,
            layer: "bottom".into(),
            provider: "custom".into(),
            script: None,
            occluded_auto_sleep: true,
            anchor: default_widget_anchor(),
            margin: default_widget_margin(),
            width: default_widget_width(),
            height: default_widget_height(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetsConfig {
    /// Surface material preset for standalone desktop widgets (`wireframe` | `frosted` | `matte`).
    pub style: WidgetStyle,
    /// Enable built-in Top-Left Poster Clock & Solar desktop widget (`SURFACES_V2.md §3.1`).
    #[serde(default = "default_true")]
    pub builtin_clock: bool,
    /// Enable built-in Top-Right Minimal Agenda & Telemetry desktop widget (`SURFACES_V2.md §3.1`).
    #[serde(default = "default_true")]
    pub builtin_agenda: bool,
    /// Enable built-in Bottom-Right Pixel-Aperture Album Frame desktop widget (`SURFACES_V2.md §3.1`).
    #[serde(default = "default_true")]
    pub builtin_media: bool,
    pub python_bin: PathBuf,
    pub helpers_dir: PathBuf,
    #[serde(default = "default_true")]
    pub auto_start_helpers: bool,
    pub occluded_auto_sleep: bool,
    pub max_restart_attempts: u32,
    pub weather_city: String,
    pub weather_lat: f64,
    pub weather_lon: f64,
    pub panel_slots: Vec<String>,
    pub standalone: Vec<StandaloneWidgetConfig>,
}

impl Default for WidgetsConfig {
    fn default() -> Self {
        Self {
            style: WidgetStyle::Wireframe,
            builtin_clock: true,
            builtin_agenda: true,
            builtin_media: true,
            python_bin: PathBuf::from("helpers/.venv/bin/python"),
            helpers_dir: PathBuf::from("helpers"),
            auto_start_helpers: true,
            occluded_auto_sleep: true,
            max_restart_attempts: 5,
            weather_city: "Local".into(),
            weather_lat: 52.52,
            weather_lon: 13.405,
            panel_slots: vec!["inbox.weather".into(), "inbox.agenda".into()],
            standalone: Vec::new(),
        }
    }
}

/// Two-stage `sigv-lock` (`ext-session-lock-v1`) configuration (`SURFACES_V2.md §2`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LockConfig {
    /// Display clock font preset ID (`"01"`..`"06"`, locked default `"01"` Editorial Serif).
    pub font_preset: String,
    /// Optional sparse Stage 1 corner micro-widgets (`false` default for pure ambient rest).
    pub stage1_micro_widgets: bool,
    /// Stage 2 inactivity countdown before returning cleanly to Stage 1 (`12` seconds default).
    pub inactivity_timeout_secs: u64,
}

impl Default for LockConfig {
    fn default() -> Self {
        Self {
            font_preset: "01".into(),
            stage1_micro_widgets: false,
            inactivity_timeout_secs: 12,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PowerConfig {
    pub profile: String,
    pub charge_limit_enabled: bool,
    pub charge_limit_pct: u32,
    pub idle_dim_secs: u32,
    pub idle_lock_secs: u32,
}

impl Default for PowerConfig {
    fn default() -> Self {
        Self {
            profile: "balanced".into(),
            charge_limit_enabled: true,
            charge_limit_pct: 80,
            idle_dim_secs: 180,
            idle_lock_secs: 300,
        }
    }
}

/// Complete modular SIGV configuration split across modular TOML files under `$XDG_CONFIG_HOME/sigv/`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SigvConfig {
    pub theme: ThemeConfig,
    pub bar: BarConfig,
    pub controls: ControlsConfig,
    pub motion: MotionConfig,
    pub widgets: WidgetsConfig,
    pub power: PowerConfig,
    pub lock: LockConfig,
}

/// Leaf-level configuration modification record powering `Modified (N)` and `CONFIG DIFF`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigDiffEntry {
    pub file: String,
    pub key: String,
    pub default_value: String,
    pub current_value: String,
}

impl SigvConfig {
    pub const MODULES: [&'static str; 7] = [
        "theme.toml",
        "bar.toml",
        "controls.toml",
        "motion.toml",
        "widgets.toml",
        "power.toml",
        "lock.toml",
    ];

    fn load_file<T>(dir: &Path, file: &str) -> Result<T, ConfigError>
    where
        T: Default + for<'de> Deserialize<'de>,
    {
        let path = dir.join(file);
        if !path.exists() {
            return Ok(T::default());
        }
        let raw = fs::read_to_string(&path).map_err(|source| ConfigError::Io {
            path: path.clone(),
            source,
        })?;
        toml::from_str(&raw).map_err(|source| ConfigError::TomlParse {
            file: file.to_string(),
            source,
        })
    }

    fn save_file_atomic<T: Serialize>(dir: &Path, file: &str, value: &T) -> Result<(), ConfigError> {
        fs::create_dir_all(dir).map_err(|source| ConfigError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let encoded = toml::to_string_pretty(value)?;
        let target = dir.join(file);
        if fs::read_to_string(&target).ok().as_deref() == Some(encoded.as_str()) {
            return Ok(());
        }
        let tmp = dir.join(format!(".{file}.tmp"));
        fs::write(&tmp, encoded).map_err(|source| ConfigError::Io {
            path: tmp.clone(),
            source,
        })?;
        fs::rename(&tmp, &target).map_err(|source| ConfigError::Io {
            path: target,
            source,
        })
    }

    /// Load all modular TOML files from a SIGV config directory (`$XDG_CONFIG_HOME/sigv`).
    /// Missing files and v1.0 files omitting v2 fields gracefully fall back to locked defaults.
    pub fn load_from_dir(dir: &Path) -> Result<Self, ConfigError> {
        Ok(Self {
            theme: Self::load_file(dir, "theme.toml")?,
            bar: Self::load_file(dir, "bar.toml")?,
            controls: Self::load_file(dir, "controls.toml")?,
            motion: Self::load_file(dir, "motion.toml")?,
            widgets: Self::load_file(dir, "widgets.toml")?,
            power: Self::load_file(dir, "power.toml")?,
            lock: Self::load_file(dir, "lock.toml")?,
        })
    }

    /// Atomically persist all modular TOML files into `dir`.
    pub fn save_to_dir(&self, dir: &Path) -> Result<(), ConfigError> {
        Self::save_file_atomic(dir, "theme.toml", &self.theme)?;
        Self::save_file_atomic(dir, "bar.toml", &self.bar)?;
        Self::save_file_atomic(dir, "controls.toml", &self.controls)?;
        Self::save_file_atomic(dir, "motion.toml", &self.motion)?;
        Self::save_file_atomic(dir, "widgets.toml", &self.widgets)?;
        Self::save_file_atomic(dir, "power.toml", &self.power)?;
        Self::save_file_atomic(dir, "lock.toml", &self.lock)?;
        Ok(())
    }

    pub fn to_theme_toml(&self) -> Result<String, ConfigError> {
        Ok(toml::to_string_pretty(&self.theme)?)
    }

    /// Compute every leaf key modified away from the locked v2.0 defaults.
    pub fn diff_from_defaults(&self) -> Vec<ConfigDiffEntry> {
        let def = Self::default();
        let mut out = Vec::new();
        diff_section("theme.toml", &def.theme, &self.theme, &mut out);
        diff_section("bar.toml", &def.bar, &self.bar, &mut out);
        diff_section("controls.toml", &def.controls, &self.controls, &mut out);
        diff_section("motion.toml", &def.motion, &self.motion, &mut out);
        diff_section("widgets.toml", &def.widgets, &self.widgets, &mut out);
        diff_section("power.toml", &def.power, &self.power, &mut out);
        diff_section("lock.toml", &def.lock, &self.lock, &mut out);
        out
    }
}

fn diff_section<T: Serialize>(file: &str, default: &T, current: &T, out: &mut Vec<ConfigDiffEntry>) {
    let Ok(def_val) = toml::Value::try_from(default) else {
        return;
    };
    let Ok(cur_val) = toml::Value::try_from(current) else {
        return;
    };
    diff_value(file, "", &def_val, &cur_val, out);
}

fn diff_value(
    file: &str,
    prefix: &str,
    def: &toml::Value,
    cur: &toml::Value,
    out: &mut Vec<ConfigDiffEntry>,
) {
    if def == cur {
        return;
    }
    if let (toml::Value::Table(dt), toml::Value::Table(ct)) = (def, cur) {
        let mut keys: Vec<&String> = dt.keys().chain(ct.keys()).collect();
        keys.sort();
        keys.dedup();
        for key in keys {
            let full = if prefix.is_empty() {
                key.clone()
            } else {
                format!("{prefix}.{key}")
            };
            match (dt.get(key), ct.get(key)) {
                (Some(dv), Some(cv)) => diff_value(file, &full, dv, cv, out),
                (None, Some(cv)) => out.push(ConfigDiffEntry {
                    file: file.to_string(),
                    key: full,
                    default_value: "<unset>".into(),
                    current_value: cv.to_string(),
                }),
                (Some(dv), None) => out.push(ConfigDiffEntry {
                    file: file.to_string(),
                    key: full,
                    default_value: dv.to_string(),
                    current_value: "<unset>".into(),
                }),
                (None, None) => {}
            }
        }
    } else {
        out.push(ConfigDiffEntry {
            file: file.to_string(),
            key: prefix.to_string(),
            default_value: def.to_string(),
            current_value: cur.to_string(),
        });
    }
}

/// Niri `config.kdl` inspection & snippet generation helpers for `sigv-settings` and self-checks.
pub mod niri_kdl {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    pub struct NiriKdlHealth {
        pub has_sigv_layer_rule: bool,
        pub has_blur_effect: bool,
        pub has_prefer_no_csd: bool,
        pub output_names: Vec<String>,
    }

    /// Generate the canonical Niri 26.04 `layer-rule` snippet enabling `ext-background-effect-v1` blur.
    pub fn canonical_layer_rule_snippet(blur: bool) -> String {
        format!(
            "layer-rule {{\n    match namespace=\"^sigv-\"\n    background-effect {{\n        blur {}\n    }}\n}}\n",
            if blur { "true" } else { "false" }
        )
    }

    /// Generate a Niri `output` KDL block matching a display configuration.
    pub fn format_output_block(
        name: &str,
        mode: &str,
        scale: f32,
        pos_x: i32,
        pos_y: i32,
        vrr_on_demand: bool,
    ) -> String {
        let vrr_line = if vrr_on_demand {
            "    variable-refresh-rate on-demand=true\n"
        } else {
            ""
        };
        format!(
            "output \"{name}\" {{\n    mode \"{mode}\"\n    scale {scale}\n    position x={pos_x} y={pos_y}\n{vrr_line}}}\n"
        )
    }

    /// Inspect raw `niri/config.kdl` text for SIGV integration readiness.
    pub fn inspect_niri_kdl(src: &str) -> NiriKdlHealth {
        let mut has_sigv_layer_rule = false;
        let mut has_blur_effect = false;
        let mut has_prefer_no_csd = false;
        let mut output_names = Vec::new();

        for raw_line in src.lines() {
            let line = raw_line.split("//").next().unwrap_or("").trim();
            if line.is_empty() || line.starts_with("/-") {
                continue;
            }
            if line.contains("namespace=\"^sigv-\"") || line.contains("namespace=\"sigv-") {
                has_sigv_layer_rule = true;
            }
            if line.contains("blur true") {
                has_blur_effect = true;
            }
            if line == "prefer-no-csd" {
                has_prefer_no_csd = true;
            }
            if let Some(rest) = line.strip_prefix("output \"")
                && let Some(end) = rest.find('"')
            {
                output_names.push(rest[..end].to_string());
            }
        }

        NiriKdlHealth {
            has_sigv_layer_rule,
            has_blur_effect,
            has_prefer_no_csd,
            output_names,
        }
    }
}

/// Zero-poll Linux `inotify` watcher for `$XDG_CONFIG_HOME/sigv/*.toml`.
pub struct ConfigWatcher {
    inotify: Inotify,
    buf: Vec<u8>,
}

impl ConfigWatcher {
    /// Start watching `dir` for TOML modifications, creations, moves, or deletions.
    pub fn new(dir: &Path) -> Result<Self, ConfigError> {
        fs::create_dir_all(dir).map_err(|source| ConfigError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let inotify = Inotify::init().map_err(ConfigError::Watch)?;
        inotify
            .watches()
            .add(
                dir,
                WatchMask::CLOSE_WRITE | WatchMask::MOVED_TO | WatchMask::CREATE | WatchMask::DELETE,
            )
            .map_err(ConfigError::Watch)?;
        Ok(Self {
            inotify,
            buf: vec![0_u8; 4096],
        })
    }

    /// Block in the kernel until at least one `.toml` file changes in the watched directory.
    pub fn wait_for_toml_change(&mut self) -> Result<Vec<String>, ConfigError> {
        loop {
            let events = self
                .inotify
                .read_events_blocking(&mut self.buf)
                .map_err(ConfigError::Watch)?;
            let mut changed = Vec::new();
            for ev in events {
                if let Some(name) = ev.name.and_then(|n| n.to_str())
                    && name.ends_with(".toml")
                    && !name.starts_with('.')
                {
                    changed.push(name.to_string());
                }
            }
            if !changed.is_empty() {
                changed.sort();
                changed.dedup();
                return Ok(changed);
            }
        }
    }

    /// Non-blocking check returning any `.toml` filenames changed since the last poll.
    pub fn poll_toml_changes(&mut self) -> Result<Vec<String>, ConfigError> {
        let events = self
            .inotify
            .read_events(&mut self.buf)
            .map_err(ConfigError::Watch)?;
        let mut changed = Vec::new();
        for ev in events {
            if let Some(name) = ev.name.and_then(|n| n.to_str())
                && name.ends_with(".toml")
                && !name.starts_with('.')
            {
                changed.push(name.to_string());
            }
        }
        changed.sort();
        changed.dedup();
        Ok(changed)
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
    fn default_config_matches_v2_locks() {
        let cfg = SigvConfig::default();
        assert_eq!(cfg.theme.polarity, Polarity::Dark);
        assert_eq!(cfg.theme.material, Material::Blur);
        assert!(cfg.theme.outline_1px);
        assert!((cfg.theme.grain_opacity - 0.032).abs() < 1e-6);
        assert_eq!(cfg.theme.display_font, "01");
        assert_eq!(cfg.bar.edge, BarEdge::Bottom);
        assert_eq!(cfg.bar.form, BarForm::Rail);
        assert!(!cfg.bar.tri_bridge);
        assert_eq!(cfg.bar.height_px, 38);
        assert_eq!(cfg.bar.left_width_px, 48);
        assert_eq!(cfg.bar.vernier_slots, 5);
        assert_eq!(cfg.widgets.style, WidgetStyle::Wireframe);
        assert_eq!(cfg.lock.font_preset, "01");
        assert!(!cfg.lock.stage1_micro_widgets);
        assert_eq!(cfg.lock.inactivity_timeout_secs, 12);
        assert_eq!(cfg.motion.enter_ms, 200);
        assert_eq!(cfg.motion.exit_ms, 155);
        assert!(cfg.diff_from_defaults().is_empty());
    }

    #[test]
    fn loads_legacy_v1_toml_with_v2_defaults() {
        let dir = PathBuf::from(format!("/tmp/sigv-cfg-v1-compat-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");
        fs::write(
            dir.join("theme.toml"),
            "polarity = \"light\"\nmaterial = \"matte\"\nscheme = \"obsidian\"\n",
        )
        .expect("write theme");
        fs::write(dir.join("bar.toml"), "edge = \"top\"\nheight_px = 38\n").expect("write bar");

        let loaded = SigvConfig::load_from_dir(&dir).expect("load legacy v1 config");
        assert_eq!(loaded.theme.polarity, Polarity::Light);
        assert_eq!(loaded.theme.material, Material::Matte);
        assert!((loaded.theme.grain_opacity - 0.032).abs() < 1e-6);
        assert_eq!(loaded.theme.display_font, "01");
        assert_eq!(loaded.bar.edge, BarEdge::Top);
        assert_eq!(loaded.bar.form, BarForm::Rail);
        assert!(!loaded.bar.tri_bridge);
        assert_eq!(loaded.widgets.style, WidgetStyle::Wireframe);
        assert_eq!(loaded.lock.inactivity_timeout_secs, 12);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_save_load_diff_and_inotify_watch() {
        let dir = PathBuf::from(format!("/tmp/sigv-cfg-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");

        let mut watcher = ConfigWatcher::new(&dir).expect("init inotify");

        let mut cfg = SigvConfig::default();
        cfg.theme.polarity = Polarity::Light;
        cfg.bar.edge = BarEdge::Left;
        cfg.motion.enter_ms = 130;
        cfg.save_to_dir(&dir).expect("atomic save");

        let loaded = SigvConfig::load_from_dir(&dir).expect("reload");
        assert_eq!(loaded, cfg);

        let diffs = loaded.diff_from_defaults();
        assert_eq!(diffs.len(), 3);
        assert!(diffs.iter().any(|d| d.file == "theme.toml" && d.key == "polarity"));
        assert!(diffs.iter().any(|d| d.file == "bar.toml" && d.key == "edge"));
        assert!(diffs.iter().any(|d| d.file == "motion.toml" && d.key == "enter_ms"));

        let changed = watcher.poll_toml_changes().expect("poll inotify");
        assert!(changed.contains(&"theme.toml".to_string()));
        assert!(changed.contains(&"bar.toml".to_string()));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn niri_kdl_inspection_detects_sigv_blur_rule() {
        let sample = format!(
            "prefer-no-csd\n{}\n{}",
            niri_kdl::canonical_layer_rule_snippet(true),
            niri_kdl::format_output_block("eDP-1", "1920x1080@120.000", 1.25, 0, 0, true),
        );
        let health = niri_kdl::inspect_niri_kdl(&sample);
        assert!(health.has_sigv_layer_rule);
        assert!(health.has_blur_effect);
        assert!(health.has_prefer_no_csd);
        assert_eq!(health.output_names, vec!["eDP-1"]);
    }
}
