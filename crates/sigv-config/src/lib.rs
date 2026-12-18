//! SIGV modular TOML configuration governance, leaf-node diffing, Niri KDL inspection,
//! and zero-poll Linux `inotify` hot-reload watching.

use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use inotify::{Inotify, WatchMask};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub mod distro_icons;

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
    /// Sync SIGV OKLCH palette & breeze/breeze-dark icon theme into `qt6ct` (isolated from KDE `kdeglobals`).
    #[serde(default = "default_true")]
    pub sync_qt6ct_theme: bool,
    /// Sync SIGV 0px OKLCH stylesheet into `wofi/sigv-style.css` and `sigv/palette.env` for utility pickers.
    #[serde(default = "default_true")]
    pub sync_wofi_theme: bool,
    pub wallpaper_backend: WallpaperBackend,
    pub wallpaper: Option<PathBuf>,
    /// Additional wallpaper library folders scanned by `sigv-settings` (defaults to `~/Pictures/Wallpapers`).
    #[serde(default)]
    pub wallpaper_dirs: Vec<PathBuf>,
    /// Emit a blurred copy of the built-in wallpaper on `sigv-backdrop`. Requires the
    /// `place-within-backdrop` layer rule in the Niri config; the daemon verifies that
    /// rule before mapping the extra background surface.
    #[serde(default = "default_true")]
    pub backdrop_blur: bool,
    /// Gaussian blur strength used for the backdrop copy (clamped at use time).
    #[serde(default = "default_backdrop_blur_sigma")]
    pub backdrop_blur_sigma: f32,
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
            sync_qt6ct_theme: true,
            sync_wofi_theme: true,
            wallpaper_backend: WallpaperBackend::Builtin,
            wallpaper: None,
            wallpaper_dirs: Vec::new(),
            backdrop_blur: true,
            backdrop_blur_sigma: default_backdrop_blur_sigma(),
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
            distro_mark: distro_icons::DEFAULT_MARK.into(),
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
    /// Supported IDs: `"wifi"`, `"bluetooth"`, `"dnd"`, `"theme"`, `"material"`, `"power_profile"`, `"mic_mute"`, `"caffeine"`, `"night_light"`.
    pub tiles: Vec<String>,
    /// Ordered recessed meter faders in `sigv-control` (`"volume"`, `"mic"`, `"brightness"`).
    pub sliders: Vec<String>,
    /// User-customized pinned apps in `sigv-launcher` (up to 4 desktop IDs or `"sigv-settings"`).
    /// `None` uses automatic installed-app defaults; `Some(list)` respects the exact user order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launcher_pinned_apps: Option<Vec<String>>,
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
                "night_light:2".into(),
            ],
            sliders: vec!["volume".into(), "brightness".into()],
            launcher_pinned_apps: None,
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

fn default_backdrop_blur_sigma() -> f32 {
    18.0
}

fn default_ics_refresh_mins() -> u32 {
    30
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
    /// Optional read-only cloud `.ics` subscription URLs (`https://`, `webcal://`, or `file://`).
    #[serde(default)]
    pub agenda_ics_urls: Vec<String>,
    /// Minimum refresh cadence (minutes) for cloud `.ics` feeds when Inbox/Dashboard opens.
    #[serde(default = "default_ics_refresh_mins")]
    pub agenda_ics_refresh_mins: u32,
    /// Automatically export OKLCH palette tokens to `$XDG_CONFIG_HOME/eww/sigv-tokens.scss`.
    #[serde(default = "default_true")]
    pub eww_bridge_enabled: bool,
    /// Optional custom `eww` config directory (defaults to `$XDG_CONFIG_HOME/eww` / `~/.config/eww`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eww_config_dir: Option<PathBuf>,
    /// Optional list of `eww` window names synced with SIGV occlusion / Dashboard / Lock state.
    #[serde(default)]
    pub eww_managed_windows: Vec<String>,
    /// Propagate occlusion auto-sleep, Dashboard, and Lock state variables to `eww`.
    #[serde(default = "default_true")]
    pub eww_sync_occlusion: bool,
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
            agenda_ics_urls: Vec::new(),
            agenda_ics_refresh_mins: default_ics_refresh_mins(),
            eww_bridge_enabled: true,
            eww_config_dir: None,
            eww_managed_windows: Vec::new(),
            eww_sync_occlusion: true,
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

fn default_lid_ac() -> String {
    "lock-screen-off".into()
}

fn default_lid_battery() -> String {
    "suspend".into()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PowerConfig {
    pub profile: String,
    pub charge_limit_enabled: bool,
    pub charge_limit_pct: u32,
    pub idle_dim_secs: u32,
    pub idle_lock_secs: u32,
    /// Suspend after this many seconds of inactivity (`0` disables). Locks first when
    /// `lock_on_sleep` is enabled.
    #[serde(default)]
    pub idle_suspend_secs: u32,
    #[serde(default = "default_true")]
    pub lock_on_sleep: bool,
    /// Lid close action on AC power: `"lock-screen-off"` (default) | `"suspend"` | `"ignore"`.
    #[serde(default = "default_lid_ac")]
    pub lid_action_ac: String,
    /// Lid close action on Battery: `"suspend"` (default) | `"lock-screen-off"` | `"ignore"`.
    #[serde(default = "default_lid_battery")]
    pub lid_action_battery: String,
    /// Delay lid-triggered suspend while MPRIS2 media is actively playing; suspend once finished.
    #[serde(default = "default_true")]
    pub defer_sleep_while_media: bool,
    /// Keep Awake / Caffeine toggle inhibiting automatic idle lock and automatic sleep.
    #[serde(default)]
    pub inhibit_idle_lock: bool,
}

impl Default for PowerConfig {
    fn default() -> Self {
        Self {
            profile: "balanced".into(),
            charge_limit_enabled: true,
            charge_limit_pct: 80,
            idle_dim_secs: 180,
            idle_lock_secs: 300,
            idle_suspend_secs: 0,
            lock_on_sleep: true,
            lid_action_ac: default_lid_ac(),
            lid_action_battery: default_lid_battery(),
            defer_sleep_while_media: true,
            inhibit_idle_lock: false,
        }
    }
}

/// Night Light automatic schedule (`nightlight.toml`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum NightLightSchedule {
    /// Master switch only: warm immediately when enabled.
    #[default]
    #[serde(rename = "manual", alias = "off")]
    Off,
    /// Fixed local wall-clock window (`start` → `end`, wrapping midnight).
    Time,
    /// Civil sunrise → sunset window at the Widgets weather location.
    Solar,
}

impl NightLightSchedule {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "manual",
            Self::Time => "time",
            Self::Solar => "solar",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "manual" => Some(Self::Off),
            "time" | "clock" => Some(Self::Time),
            "solar" | "sun" | "sunset" => Some(Self::Solar),
            _ => None,
        }
    }
}

/// `nightlight.toml`: warm display whitepoint, schedule and ease-in-out fade.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NightLightConfig {
    /// Master switch surfaced in `sigv-control` and Settings.
    pub enabled: bool,
    pub schedule: NightLightSchedule,
    /// Local wall-clock start (`"HH:MM"`) for `schedule = "time"`; windows wrap midnight.
    pub start: String,
    /// Local wall-clock end (`"HH:MM"`) for `schedule = "time"`.
    pub end: String,
    /// Night warmth in Kelvin (`2000..=6500`; lower is warmer).
    pub temperature: u16,
    /// Ease-in-out duration in minutes for sunrise/sunset and timed boundaries (`0` = instant).
    pub transition_minutes: u32,
    /// Ease-in-out duration in milliseconds for an explicit control-panel toggle.
    pub manual_fade_ms: u32,
}

impl Default for NightLightConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            schedule: NightLightSchedule::Off,
            start: "21:00".into(),
            end: "07:00".into(),
            temperature: 3500,
            transition_minutes: 30,
            manual_fade_ms: 1600,
        }
    }
}

impl NightLightConfig {
    pub fn temperature_kelvin(&self) -> u16 {
        self.temperature.clamp(2000, 6500)
    }

    pub fn transition_ms(&self) -> u64 {
        u64::from(self.transition_minutes) * 60_000
    }
}

/// Parse a local `"HH:MM"` clock into minutes since midnight.
pub fn parse_clock(raw: &str) -> Option<u32> {
    let (h, m) = raw.trim().split_once(':')?;
    let h: u32 = h.trim().parse().ok()?;
    let m: u32 = m.trim().parse().ok()?;
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// Format minutes since midnight as a zero-padded `"HH:MM"` clock.
pub fn format_clock(minutes: u32) -> String {
    let minutes = minutes % 1440;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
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
    pub nightlight: NightLightConfig,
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
    pub const MODULES: [&'static str; 8] = [
        "theme.toml",
        "bar.toml",
        "controls.toml",
        "motion.toml",
        "widgets.toml",
        "power.toml",
        "nightlight.toml",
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
        static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

        fs::create_dir_all(dir).map_err(|source| ConfigError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let encoded = toml::to_string_pretty(value)?;
        let target = dir.join(file);
        if fs::read_to_string(&target).ok().as_deref() == Some(encoded.as_str()) {
            return Ok(());
        }
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!(".{file}.tmp.{}.{seq}", std::process::id()));
        let write_res = (|| -> std::io::Result<()> {
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)?;
            f.write_all(encoded.as_bytes())?;
            f.sync_all()?;
            Ok(())
        })();
        if let Err(source) = write_res {
            let _ = fs::remove_file(&tmp);
            return Err(ConfigError::Io { path: tmp, source });
        }
        if let Err(source) = fs::rename(&tmp, &target) {
            let _ = fs::remove_file(&tmp);
            return Err(ConfigError::Io {
                path: target,
                source,
            });
        }
        Ok(())
    }

    /// Load all modular TOML files from a SIGV config directory (`$XDG_CONFIG_HOME/sigv`).
    /// Missing files and v1.0 files omitting v2 fields gracefully fall back to locked defaults.
    pub fn load_from_dir(dir: &Path) -> Result<Self, ConfigError> {
        let mut controls: ControlsConfig = Self::load_file(dir, "controls.toml")?;
        // One-time migration: give the control panel a Night Light toggle on the first run of
        // the Night Light release. `nightlight.toml` is the marker, so a user who later removes
        // the tile from Settings keeps it removed instead of having it silently re-added.
        let has_night_tile = controls
            .tiles
            .iter()
            .any(|raw| raw.trim().to_ascii_lowercase().starts_with("night_light"));
        if !has_night_tile
            && controls.tiles.len() < 16
            && !dir.join("nightlight.toml").exists()
        {
            controls.tiles.push("night_light:2".into());
        }
        Ok(Self {
            theme: Self::load_file(dir, "theme.toml")?,
            bar: Self::load_file(dir, "bar.toml")?,
            controls,
            motion: Self::load_file(dir, "motion.toml")?,
            widgets: Self::load_file(dir, "widgets.toml")?,
            power: Self::load_file(dir, "power.toml")?,
            nightlight: Self::load_file(dir, "nightlight.toml")?,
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
        Self::save_file_atomic(dir, "nightlight.toml", &self.nightlight)?;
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
        diff_section("nightlight.toml", &def.nightlight, &self.nightlight, &mut out);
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

    /// Whether the Niri config places a `sigv-backdrop` background surface into the
    /// overview backdrop. Scoped to a single top-level `layer-rule` block so an unrelated
    /// `place-within-backdrop` cannot accidentally enable the SIGV surface.
    pub fn has_sigv_backdrop_rule(src: &str) -> bool {
        let mut depth = 0i32;
        let mut in_rule = false;
        let mut has_namespace = false;
        let mut has_place = false;

        for line in scan_kdl_lines(src) {
            let raw = line.active.as_str();
            let code = line.structure.as_str();
            let trimmed = code.trim_start();
            if depth == 0
                && trimmed.starts_with("layer-rule")
                && trimmed["layer-rule".len()..].trim_start().starts_with('{')
            {
                in_rule = true;
                has_namespace = false;
                has_place = false;
            }
            if in_rule {
                if raw.contains("namespace=\"^sigv-backdrop$\"")
                    || raw.contains("namespace=r\"^sigv-backdrop$\"")
                    || raw.contains("namespace=\"sigv-backdrop\"")
                {
                    has_namespace = true;
                }
                if raw.contains("place-within-backdrop true") {
                    has_place = true;
                }
            }
            depth += code.matches('{').count() as i32 - code.matches('}').count() as i32;
            if in_rule && depth <= 0 {
                if has_namespace && has_place {
                    return true;
                }
                in_rule = false;
                depth = 0;
            }
        }
        false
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
        format_output_block_full(
            name,
            mode,
            scale,
            pos_x,
            pos_y,
            "normal",
            if vrr_on_demand { "on-demand" } else { "off" },
        )
    }

    /// Generate a full Niri `output` KDL block with transform and VRR mode (`off` | `on-demand` | `on`).
    pub fn format_output_block_full(
        name: &str,
        mode: &str,
        scale: f32,
        pos_x: i32,
        pos_y: i32,
        transform: &str,
        vrr_mode: &str,
    ) -> String {
        format_output_block_with_primary(name, mode, scale, pos_x, pos_y, transform, vrr_mode, false)
    }

    /// Generate a full Niri `output` KDL block with transform, VRR mode, and optional
    /// `focus-at-startup` primary marker.
    #[allow(clippy::too_many_arguments)]
    pub fn format_output_block_with_primary(
        name: &str,
        mode: &str,
        scale: f32,
        pos_x: i32,
        pos_y: i32,
        transform: &str,
        vrr_mode: &str,
        focus_at_startup: bool,
    ) -> String {
        format_output_block_with_options(
            name,
            mode,
            scale,
            pos_x,
            pos_y,
            transform,
            vrr_mode,
            focus_at_startup,
            None,
        )
    }

    /// Generate a full Niri `output` KDL block, emitting a verbatim `modeline ...` line instead
    /// of `mode "..."` when `custom_modeline` is `Some(...)`.
    #[allow(clippy::too_many_arguments)]
    pub fn format_output_block_with_options(
        name: &str,
        mode: &str,
        scale: f32,
        pos_x: i32,
        pos_y: i32,
        transform: &str,
        vrr_mode: &str,
        focus_at_startup: bool,
        custom_modeline: Option<&str>,
    ) -> String {
        let mode_line = if let Some(ml) = custom_modeline.map(str::trim).filter(|s| !s.is_empty()) {
            format!("    {ml}\n")
        } else if mode.contains('x') {
            format!("    mode \"{mode}\"\n")
        } else {
            String::new()
        };
        let xform_line = if matches!(transform, "90" | "180" | "270") {
            format!("    transform \"{transform}\"\n")
        } else {
            String::new()
        };
        let vrr_line = match vrr_mode {
            "on-demand" => "    variable-refresh-rate on-demand=true\n",
            "on" => "    variable-refresh-rate\n",
            _ => "",
        };
        let primary_line = if focus_at_startup {
            "    focus-at-startup\n"
        } else {
            ""
        };
        format!(
            "output \"{name}\" {{\n{mode_line}    scale {scale}\n{xform_line}    position x={pos_x} y={pos_y}\n{vrr_line}{primary_line}}}\n"
        )
    }

    /// Compute the canonical `"{w}x{h}@{hz:.2}"` mode string described by a Niri `modeline` line:
    /// `modeline <pclk_mhz> <hdisp> <hsync_start> <hsync_end> <htotal> <vdisp> <vsync_start> <vsync_end> <vtotal> ...`
    pub fn parse_modeline_mode(line: &str) -> Option<String> {
        let mut toks = line.split_whitespace();
        if toks.next()? != "modeline" {
            return None;
        }
        let pclk_mhz: f64 = toks.next()?.parse().ok()?;
        let hdisp: u32 = toks.next()?.parse().ok()?;
        let _hsync_start: u32 = toks.next()?.parse().ok()?;
        let _hsync_end: u32 = toks.next()?.parse().ok()?;
        let htotal: u32 = toks.next()?.parse().ok()?;
        let vdisp: u32 = toks.next()?.parse().ok()?;
        let _vsync_start: u32 = toks.next()?.parse().ok()?;
        let _vsync_end: u32 = toks.next()?.parse().ok()?;
        let vtotal: u32 = toks.next()?.parse().ok()?;
        if pclk_mhz <= 0.0 || hdisp == 0 || vdisp == 0 || htotal == 0 || vtotal == 0 {
            return None;
        }
        let hz = (pclk_mhz * 1_000_000.0) / (f64::from(htotal) * f64::from(vtotal));
        Some(format!("{hdisp}x{vdisp}@{hz:.2}"))
    }

    /// Collect the last active `modeline ...` directive inside each `output "<name>" { ... }`
    /// block in a Niri `config.kdl` file, ignoring comments and slashdashed blocks.
    pub fn read_custom_modelines_from_kdl(src: &str) -> std::collections::BTreeMap<String, String> {
        let mut out = std::collections::BTreeMap::new();
        let mut depth = 0i32;
        let mut cur_output: Option<String> = None;
        for line in scan_kdl_lines(src) {
            let raw = line.active.as_str();
            let code = line.structure.as_str();
            let trimmed = raw.trim();
            if depth == 0
                && trimmed.starts_with("output ")
                && let Some(q1) = trimmed.find('"')
                && let Some(q2_rel) = trimmed[q1 + 1..].find('"')
            {
                let name = &trimmed[q1 + 1..q1 + 1 + q2_rel];
                if !name.is_empty() {
                    cur_output = Some(name.to_string());
                }
            }
            if let Some(ref name) = cur_output
                && trimmed.starts_with("modeline ")
                && parse_modeline_mode(trimmed).is_some()
            {
                out.insert(name.clone(), trimmed.to_string());
            }
            depth += code.matches('{').count() as i32 - code.matches('}').count() as i32;
            if depth <= 0 {
                cur_output = None;
                depth = 0;
            }
        }
        out
    }

    /// Return the name of the first active `output "<name>" { ... focus-at-startup ... }`
    /// block in a Niri `config.kdl` file, ignoring comments and slashdashed blocks.
    pub fn read_primary_output_from_kdl(src: &str) -> Option<String> {
        let mut depth = 0i32;
        let mut cur_output: Option<String> = None;
        for line in scan_kdl_lines(src) {
            let raw = line.active.as_str();
            let code = line.structure.as_str();
            let trimmed = raw.trim();
            if depth == 0
                && trimmed.starts_with("output ")
                && let Some(q1) = trimmed.find('"')
                && let Some(q2_rel) = trimmed[q1 + 1..].find('"')
            {
                let name = &trimmed[q1 + 1..q1 + 1 + q2_rel];
                if !name.is_empty() {
                    cur_output = Some(name.to_string());
                }
            }
            if cur_output.is_some()
                && raw
                    .split_whitespace()
                    .any(|tok| tok == "focus-at-startup")
            {
                return cur_output;
            }
            depth += code.matches('{').count() as i32 - code.matches('}').count() as i32;
            if depth <= 0 {
                cur_output = None;
                depth = 0;
            }
        }
        None
    }

    /// Generate a Niri `input {}` KDL block managed by SIGV Settings.
    pub fn format_input_block(
        accel_profile: &str,
        accel_speed: f32,
        natural_scroll: bool,
        tap_to_click: bool,
    ) -> String {
        let prof = if accel_profile == "adaptive" {
            "adaptive"
        } else {
            "flat"
        };
        let speed = accel_speed.clamp(-1.0, 1.0);
        let tap_line = if tap_to_click { "        tap\n" } else { "" };
        let nat_line = if natural_scroll {
            "        natural-scroll\n"
        } else {
            ""
        };
        format!(
            "input {{\n    mouse {{\n        accel-profile \"{prof}\"\n        accel-speed {speed:.2}\n    }}\n    touchpad {{\n{tap_line}{nat_line}        scroll-factor 0.4\n        accel-profile \"{prof}\"\n        accel-speed {speed:.2}\n    }}\n}}\n"
        )
    }

    /// Replace or append a delimited `// >>> <marker> >>> ... // <<< <marker> <<<` block in KDL.
    pub fn upsert_managed_block(src: &str, marker: &str, body: &str) -> String {
        let begin = format!("// >>> {marker} >>>");
        let end = format!("// <<< {marker} <<<");
        let block = format!("{begin}\n{}{end}\n", body);
        if let Some(start_idx) = src.find(&begin)
            && let Some(end_rel) = src[start_idx..].find(&end)
        {
            let mut after_end = start_idx + end_rel + end.len();
            if src[after_end..].starts_with('\n') {
                after_end += 1;
            }
            let mut out = String::with_capacity(src.len() + block.len());
            out.push_str(&src[..start_idx]);
            out.push_str(&block);
            out.push_str(&src[after_end..]);
            return out;
        }
        let mut out = src.to_string();
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&block);
        out
    }

    /// Canonical SIGV input include line. Niri permits only one `input {}` node per
    /// file, but merges included nodes, so SIGV-owned input overrides live in their own
    /// file instead of being appended to the user's main config.
    pub const SIGV_INPUT_INCLUDE: &str = "include optional=true \"sigv-input.kdl\"";

    /// Remove a `// >>> <marker> >>> ... // <<< <marker> <<<` block.
    pub fn remove_managed_block(src: &str, marker: &str) -> String {
        let begin = format!("// >>> {marker} >>>");
        let end = format!("// <<< {marker} <<<");
        let Some(start) = src.find(&begin) else {
            return src.to_string();
        };
        let Some(rel_end) = src[start..].find(&end) else {
            return src.to_string();
        };
        let mut after = start + rel_end + end.len();
        if src[after..].starts_with('\n') {
            after += 1;
        }
        let mut out = String::with_capacity(src.len());
        out.push_str(&src[..start]);
        out.push_str(&src[after..]);
        out
    }

    /// Ensure the main Niri config includes `sigv-input.kdl`, and migrate away from the
    /// old invalid in-file `sigv-input` block. Recognizes both canonical and NiriMod-normalized
    /// forms (e.g. `include "sigv-input.kdl" optional=true`).
    pub fn ensure_input_include(src: &str) -> String {
        let src = remove_managed_block(src, "sigv-input");
        let already_present = scan_kdl_lines(&src).into_iter().any(|line| {
            let t = line.active.trim();
            is_include_for(t, "sigv-input.kdl")
        });
        if already_present {
            return src;
        }
        let mut out = src.trim_end().to_string();
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(SIGV_INPUT_INCLUDE);
        out.push('\n');
        out
    }

    /// Canonical SIGV theme include line (must be the last layout-affecting statement).
    pub const SIGV_THEME_INCLUDE: &str = "include optional=true \"sigv-theme.kdl\"";

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ThemeIncludeState {
        Missing,
        BeforeLayout,
        Ok,
        Duplicate,
    }

    /// Whether the generated theme include is present, unique, and after every top-level
    /// user/GUI `layout {}` block. Managed `output` blocks may follow it; SIGV input
    /// overrides are included from `sigv-input.kdl`.
    pub fn theme_include_state(src: &str) -> ThemeIncludeState {
        let includes = theme_include_ranges(src);
        if includes.is_empty() {
            return ThemeIncludeState::Missing;
        }
        if includes.len() > 1 {
            return ThemeIncludeState::Duplicate;
        }
        let layout_end = last_top_level_layout_end(src).unwrap_or(0);
        if includes[0].0 >= layout_end {
            ThemeIncludeState::Ok
        } else {
            ThemeIncludeState::BeforeLayout
        }
    }

    /// Idempotently move/add the SIGV theme include to the end of the file, leaving every
    /// other line untouched. Returns `(new_text, changed)`.
    pub fn ensure_theme_include(src: &str) -> (String, bool) {
        let state = theme_include_state(src);
        if state == ThemeIncludeState::Ok {
            return (src.to_string(), false);
        }
        let ranges = theme_include_ranges(src);
        let mut without = String::with_capacity(src.len() + 64);
        let mut cursor = 0;
        for (start, end) in ranges {
            without.push_str(&src[cursor..start]);
            cursor = end;
        }
        without.push_str(&src[cursor..]);
        let mut out = without.trim_end_matches(['\n', '\r', ' ']).to_string();
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(SIGV_THEME_INCLUDE);
        out.push('\n');
        (out, true)
    }

    fn is_include_for(active_trimmed: &str, filename: &str) -> bool {
        let Some(rest) = active_trimmed.strip_prefix("include") else {
            return false;
        };
        if !rest.starts_with(char::is_whitespace) {
            return false;
        }
        let quoted = format!("\"{filename}\"");
        let rel_quoted = format!("\"./{filename}\"");
        rest.contains(&quoted) || rest.contains(&rel_quoted)
    }

    fn theme_include_ranges(src: &str) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for line in scan_kdl_lines(src) {
            let t = line.active.trim();
            if is_include_for(t, "sigv-theme.kdl") {
                out.push((line.start, line.end));
            }
        }
        out
    }

    /// Byte offset just after the last top-level `layout { ... }` block.
    fn last_top_level_layout_end(src: &str) -> Option<usize> {
        let mut depth = 0i32;
        let mut in_layout = false;
        let mut last_end = None;
        for line in scan_kdl_lines(src) {
            let code = line.structure.as_str();
            let trimmed = code.trim_start();
            if depth == 0 && trimmed.starts_with("layout") {
                let after = &trimmed["layout".len()..];
                if after.trim_start().starts_with('{') {
                    in_layout = true;
                }
            }
            depth += code.matches('{').count() as i32 - code.matches('}').count() as i32;
            if in_layout && depth <= 0 {
                last_end = Some(line.end);
                in_layout = false;
                depth = 0;
            }
        }
        last_end
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum KdlStringKind {
        Quoted,
        Raw { hashes: usize },
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum SlashdashState {
        None,
        NodePending { seen_token: bool },
        InlineArg { started: bool },
        Block { depth: usize },
    }

    struct ScannedKdlLine {
        start: usize,
        end: usize,
        active: String,
        structure: String,
    }

    fn detect_raw_string_open(bytes: &[u8], i: usize) -> Option<(usize, usize)> {
        let prev_is_ident = i > 0
            && (bytes[i - 1].is_ascii_alphanumeric()
                || bytes[i - 1] == b'_'
                || bytes[i - 1] == b'-');
        if bytes[i] == b'r' && !prev_is_ident {
            let mut h = 0usize;
            while bytes.get(i + 1 + h) == Some(&b'#') {
                h += 1;
            }
            if bytes.get(i + 1 + h) == Some(&b'"') {
                return Some((2 + h, h));
            }
        } else if bytes[i] == b'#' && !prev_is_ident && !(i > 0 && bytes[i - 1] == b'#') {
            let mut h = 0usize;
            while bytes.get(i + h) == Some(&b'#') {
                h += 1;
            }
            if h >= 1 && bytes.get(i + h) == Some(&b'"') {
                return Some((1 + h, h));
            }
        }
        None
    }

    /// Scan KDL text line-by-line while accurately respecting quoted/raw strings
    /// (`"..."`, `r"..."`, `r#"..."#`, `#"..."#`), `//` comments outside strings,
    /// nested `/* ... */` block comments, and `/-` slashdash comments/blocks.
    fn scan_kdl_lines(src: &str) -> Vec<ScannedKdlLine> {
        let mut out = Vec::new();
        let mut block_comment_depth: usize = 0;
        let mut string_kind: Option<KdlStringKind> = None;
        let mut escaped = false;
        let mut slashdash = SlashdashState::None;
        let mut offset = 0usize;

        for raw_line in src.split_inclusive('\n') {
            let start = offset;
            let end = offset + raw_line.len();
            offset = end;

            let line = raw_line.trim_end_matches(['\r', '\n']);
            let bytes = line.as_bytes();
            let mut active = String::with_capacity(line.len());
            let mut structure = String::with_capacity(line.len());
            let mut i = 0usize;
            let mut line_has_code = false;

            while i < bytes.len() {
                // 1. Inside a string literal: comments and braces are literal text.
                if let Some(kind) = string_kind {
                    let emit = slashdash == SlashdashState::None;
                    match kind {
                        KdlStringKind::Quoted => {
                            let ch = line[i..].chars().next().unwrap_or('\0');
                            i += ch.len_utf8();
                            if emit {
                                active.push(ch);
                            }
                            if escaped {
                                escaped = false;
                            } else if ch == '\\' {
                                escaped = true;
                            } else if ch == '"' {
                                string_kind = None;
                                if emit {
                                    structure.push('"');
                                }
                            }
                        }
                        KdlStringKind::Raw { hashes } => {
                            if bytes[i] == b'"'
                                && bytes
                                    .get(i + 1..i + 1 + hashes)
                                    .is_some_and(|s| s.iter().all(|&b| b == b'#'))
                            {
                                let close_len = 1 + hashes;
                                if emit {
                                    active.push_str(&line[i..i + close_len]);
                                    structure.push('"');
                                }
                                i += close_len;
                                string_kind = None;
                            } else {
                                let ch = line[i..].chars().next().unwrap_or('\0');
                                i += ch.len_utf8();
                                if emit {
                                    active.push(ch);
                                }
                            }
                        }
                    }
                    continue;
                }

                // 2. Inside nested /* ... */ block comments.
                if block_comment_depth > 0 {
                    if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                        block_comment_depth += 1;
                        i += 2;
                    } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                        block_comment_depth -= 1;
                        i += 2;
                        if block_comment_depth == 0 && slashdash == SlashdashState::None {
                            active.push(' ');
                            structure.push(' ');
                        }
                    } else {
                        let ch = line[i..].chars().next().unwrap_or('\0');
                        i += ch.len_utf8();
                    }
                    continue;
                }

                // 3. Outside strings & block comments: check comment openers first.
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
                    break;
                }
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    block_comment_depth = 1;
                    i += 2;
                    continue;
                }

                // 4. Handle active slashdash suppression.
                match slashdash {
                    SlashdashState::None => {
                        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'-') {
                            slashdash = if !line_has_code {
                                SlashdashState::NodePending { seen_token: false }
                            } else {
                                SlashdashState::InlineArg { started: false }
                            };
                            i += 2;
                            continue;
                        }
                    }
                    SlashdashState::Block { depth } => {
                        if let Some((prefix_len, hashes)) = detect_raw_string_open(bytes, i) {
                            string_kind = Some(KdlStringKind::Raw { hashes });
                            i += prefix_len;
                            continue;
                        }
                        if bytes[i] == b'"' {
                            string_kind = Some(KdlStringKind::Quoted);
                            escaped = false;
                            i += 1;
                            continue;
                        }
                        if bytes[i] == b'{' {
                            slashdash = SlashdashState::Block { depth: depth + 1 };
                        } else if bytes[i] == b'}' {
                            slashdash = if depth <= 1 {
                                SlashdashState::None
                            } else {
                                SlashdashState::Block { depth: depth - 1 }
                            };
                        }
                        let ch = line[i..].chars().next().unwrap_or('\0');
                        i += ch.len_utf8();
                        continue;
                    }
                    SlashdashState::NodePending { seen_token } => {
                        if let Some((prefix_len, hashes)) = detect_raw_string_open(bytes, i) {
                            string_kind = Some(KdlStringKind::Raw { hashes });
                            slashdash = SlashdashState::NodePending { seen_token: true };
                            i += prefix_len;
                            continue;
                        }
                        if bytes[i] == b'"' {
                            string_kind = Some(KdlStringKind::Quoted);
                            escaped = false;
                            slashdash = SlashdashState::NodePending { seen_token: true };
                            i += 1;
                            continue;
                        }
                        if bytes[i] == b'{' {
                            slashdash = SlashdashState::Block { depth: 1 };
                            i += 1;
                            continue;
                        }
                        if bytes[i] == b';' {
                            slashdash = SlashdashState::None;
                            i += 1;
                            continue;
                        }
                        let ch = line[i..].chars().next().unwrap_or('\0');
                        if !ch.is_whitespace() && !seen_token {
                            slashdash = SlashdashState::NodePending { seen_token: true };
                        }
                        i += ch.len_utf8();
                        continue;
                    }
                    SlashdashState::InlineArg { started } => {
                        if let Some((prefix_len, hashes)) = detect_raw_string_open(bytes, i) {
                            string_kind = Some(KdlStringKind::Raw { hashes });
                            slashdash = SlashdashState::InlineArg { started: true };
                            i += prefix_len;
                            continue;
                        }
                        if bytes[i] == b'"' {
                            string_kind = Some(KdlStringKind::Quoted);
                            escaped = false;
                            slashdash = SlashdashState::InlineArg { started: true };
                            i += 1;
                            continue;
                        }
                        if bytes[i] == b'{' && !started {
                            slashdash = SlashdashState::Block { depth: 1 };
                            i += 1;
                            continue;
                        }
                        let ch = line[i..].chars().next().unwrap_or('\0');
                        if ch.is_whitespace() {
                            if started {
                                slashdash = SlashdashState::None;
                                active.push(ch);
                                structure.push(ch);
                            }
                            i += ch.len_utf8();
                            continue;
                        }
                        if started && matches!(bytes[i], b';' | b'{' | b'}') {
                            slashdash = SlashdashState::None;
                            // Fall through to process this delimiter normally.
                        } else {
                            slashdash = SlashdashState::InlineArg { started: true };
                            i += ch.len_utf8();
                            continue;
                        }
                    }
                }

                // 5. Active code outside comments/slashdash: check string openers.
                if let Some((prefix_len, hashes)) = detect_raw_string_open(bytes, i) {
                    active.push_str(&line[i..i + prefix_len]);
                    structure.push('"');
                    string_kind = Some(KdlStringKind::Raw { hashes });
                    line_has_code = true;
                    i += prefix_len;
                    continue;
                }
                if bytes[i] == b'"' {
                    active.push('"');
                    structure.push('"');
                    string_kind = Some(KdlStringKind::Quoted);
                    escaped = false;
                    line_has_code = true;
                    i += 1;
                    continue;
                }

                let ch = line[i..].chars().next().unwrap_or('\0');
                active.push(ch);
                structure.push(ch);
                if ch == ';' {
                    line_has_code = false;
                } else if !ch.is_whitespace() {
                    line_has_code = true;
                }
                i += ch.len_utf8();
            }

            // End-of-line transitions for single-line slashdash states (when not inside a string).
            if string_kind.is_none() {
                match slashdash {
                    SlashdashState::NodePending { seen_token: true }
                    | SlashdashState::InlineArg { started: true } => {
                        slashdash = SlashdashState::None;
                    }
                    _ => {}
                }
            }

            out.push(ScannedKdlLine {
                start,
                end,
                active,
                structure,
            });
        }

        out
    }

    /// Inspect raw `niri/config.kdl` text for SIGV integration readiness.
    pub fn inspect_niri_kdl(src: &str) -> NiriKdlHealth {
        let mut has_sigv_layer_rule = false;
        let mut has_blur_effect = false;
        let mut has_prefer_no_csd = false;
        let mut output_names = Vec::new();

        for scanned in scan_kdl_lines(src) {
            let line = scanned.active.trim();
            if line.is_empty() {
                continue;
            }
            if line.contains("namespace=\"^sigv-\"")
                || line.contains("namespace=r\"^sigv-\"")
                || line.contains("namespace=\"sigv-")
            {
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
                WatchMask::CLOSE_WRITE | WatchMask::MOVED_TO | WatchMask::DELETE,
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
            let events = match self.inotify.read_events_blocking(&mut self.buf) {
                Ok(ev) => ev,
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(ConfigError::Watch(err)),
            };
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
        assert!(cfg.theme.backdrop_blur);
        assert!((cfg.theme.backdrop_blur_sigma - 18.0).abs() < 1e-6);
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
        assert_eq!(cfg.power.idle_suspend_secs, 0);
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
    fn backdrop_rule_requires_namespace_and_place_in_same_block() {
        use niri_kdl::has_sigv_backdrop_rule;

        let good = r#"layer-rule {
    match namespace="^sigv-"
    background-effect {
        blur true
    }
}
layer-rule {
    match namespace="^sigv-backdrop$"
    place-within-backdrop true
}
"#;
        assert!(has_sigv_backdrop_rule(good));

        let separate = r#"layer-rule {
    match namespace="^sigv-backdrop$"
}
layer-rule {
    match namespace="^wallpaper$"
    place-within-backdrop true
}
"#;
        assert!(!has_sigv_backdrop_rule(separate));

        let commented = r#"// layer-rule {
//     match namespace="^sigv-backdrop$"
//     place-within-backdrop true
// }
"#;
        assert!(!has_sigv_backdrop_rule(commented));
    }

    #[test]
    fn theme_include_moves_after_last_top_level_layout() {
        use niri_kdl::{ThemeIncludeState, ensure_theme_include, theme_include_state};

        let missing = r#"layout {
    gaps 8
}
"#;
        assert_eq!(theme_include_state(missing), ThemeIncludeState::Missing);
        let (fixed, changed) = ensure_theme_include(missing);
        assert!(changed);
        assert!(fixed.trim_end().ends_with(niri_kdl::SIGV_THEME_INCLUDE));
        assert!(fixed.find("gaps 8").unwrap() < fixed.find("sigv-theme.kdl").unwrap());

        let before = r#"layout {
    gaps 8
}
include optional=true "sigv-theme.kdl"
layout {
    gaps 12
}
"#;
        assert_eq!(theme_include_state(before), ThemeIncludeState::BeforeLayout);
        let (fixed, changed) = ensure_theme_include(before);
        assert!(changed);
        assert_eq!(theme_include_state(&fixed), ThemeIncludeState::Ok);
        assert!(fixed.find("gaps 12").unwrap() < fixed.find("sigv-theme.kdl").unwrap());

        let after = r#"layout {
    gaps 12
}

include optional=true "sigv-theme.kdl"
"#;
        assert_eq!(theme_include_state(after), ThemeIncludeState::Ok);
        assert_eq!(ensure_theme_include(after), (after.to_string(), false));

        let nested = r#"layout {
    gaps 8
    window-rule {
        match app-id="my{app}"
        default-column-width { proportion 0.5; }
    }
}
include optional=true "sigv-theme.kdl"
"#;
        assert_eq!(theme_include_state(nested), ThemeIncludeState::Ok);

        let duplicate = r#"include optional=true "sigv-theme.kdl"
layout {
    gaps 4
}
include optional=true "sigv-theme.kdl"
"#;
        assert_eq!(theme_include_state(duplicate), ThemeIncludeState::Duplicate);
        let (fixed, changed) = ensure_theme_include(duplicate);
        assert!(changed);
        assert_eq!(fixed.matches("sigv-theme.kdl").count(), 1);
        assert_eq!(theme_include_state(&fixed), ThemeIncludeState::Ok);
    }

    #[test]
    fn theme_include_accepts_nirimod_normalized_output() {
        use niri_kdl::{ThemeIncludeState, ensure_theme_include, theme_include_state};

        // NiriMod writes the optional flag after the path and rewrites raw strings /
        // empty blocks. The include scanner must still recognize that as ordered and
        // must not churn the file on a no-op `sigv doctor --fix`.
        let src = r#"layout {
    gaps 12
    window-rule {
        match app-id=r"^foo$"
        default-column-width {
        }
    }
}
include "sigv-theme.kdl" optional=true
"#;
        assert_eq!(theme_include_state(src), ThemeIncludeState::Ok);
        assert_eq!(ensure_theme_include(src), (src.to_string(), false));

        let before = r#"include "sigv-theme.kdl" optional=true
layout {
    gaps 12
}
"#;
        assert_eq!(theme_include_state(before), ThemeIncludeState::BeforeLayout);
        let (fixed, changed) = ensure_theme_include(before);
        assert!(changed);
        assert_eq!(theme_include_state(&fixed), ThemeIncludeState::Ok);
        assert!(fixed.find("gaps 12").unwrap() < fixed.find("sigv-theme.kdl").unwrap());
    }

    #[test]
    fn night_light_defaults_and_clock_parsing() {
        let cfg = SigvConfig::default();
        assert!(!cfg.nightlight.enabled);
        assert_eq!(cfg.nightlight.schedule, NightLightSchedule::Off);
        assert_eq!(cfg.nightlight.temperature_kelvin(), 3500);
        assert_eq!(parse_clock("21:05"), Some(21 * 60 + 5));
        assert_eq!(parse_clock("7:5"), Some(7 * 60 + 5));
        assert_eq!(parse_clock("24:00"), None);
        assert_eq!(parse_clock("noon"), None);
        assert_eq!(format_clock(21 * 60 + 5), "21:05");
        assert_eq!(format_clock(1440), "00:00");
    }

    #[test]
    fn night_light_tile_migrates_once_and_respects_removal() {
        let dir = PathBuf::from(format!("/tmp/sigv-cfg-nightlight-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");
        fs::write(
            dir.join("controls.toml"),
            r#"tiles = ["wifi:2", "bluetooth:2", "dnd:1", "theme:1", "material:1", "power_profile:1"]
"#,
        )
        .expect("write controls");
        let loaded = SigvConfig::load_from_dir(&dir).expect("load v2.0 controls");
        assert_eq!(loaded.controls.tiles.last().map(String::as_str), Some("night_light:2"));
        loaded.save_to_dir(&dir).expect("save migrated config");
        let reloaded = SigvConfig::load_from_dir(&dir).expect("reload migrated config");
        assert_eq!(
            reloaded.controls.tiles.iter().filter(|t| t.starts_with("night_light")).count(),
            1,
            "migration must be idempotent"
        );
        // Once nightlight.toml exists it is the migration marker: a user who removes the tile
        // from Settings must keep it removed on the next load.
        fs::write(
            dir.join("controls.toml"),
            r#"tiles = ["wifi:2", "bluetooth:2", "dnd:1", "theme:1", "material:1", "power_profile:1"]
"#,
        )
        .expect("rewrite controls");
        let removed = SigvConfig::load_from_dir(&dir).expect("load user-removed grid");
        assert!(
            removed.controls.tiles.iter().all(|t| !t.starts_with("night_light")),
            "user removal must not be re-migrated"
        );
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

        let kdl1 = niri_kdl::upsert_managed_block(
            "prefer-no-csd\n",
            "sigv-input",
            &niri_kdl::format_input_block("flat", 0.0, true, true),
        );
        assert!(kdl1.contains("accel-profile \"flat\""));
        assert!(kdl1.contains("natural-scroll"));
        assert!(kdl1.contains("scroll-factor 0.4"));
        let kdl2 = niri_kdl::upsert_managed_block(
            &kdl1,
            "sigv-input",
            &niri_kdl::format_input_block("adaptive", 0.35, false, true),
        );
        assert!(kdl2.contains("accel-profile \"adaptive\""));
        assert!(!kdl2.contains("accel-profile \"flat\""));
        assert_eq!(kdl2.matches("// >>> sigv-input >>>").count(), 1);

        // Input overrides must live in a separate included file: Niri rejects a second
        // `input {}` node in the main config.
        let legacy = format!(
            "input {{\n    touchpad {{\n        tap\n    }}\n}}\n{}",
            niri_kdl::upsert_managed_block(
                "",
                "sigv-input",
                &niri_kdl::format_input_block("flat", 0.0, true, true)
            )
        );
        let migrated = niri_kdl::ensure_input_include(&legacy);
        assert!(!migrated.contains("// >>> sigv-input >>>"));
        assert_eq!(migrated.matches("input {").count(), 1);
        assert!(migrated.contains(niri_kdl::SIGV_INPUT_INCLUDE));
    }

    #[test]
    fn kdl_scanner_handles_urls_block_comments_slashdash_and_nirimod_input_include() {
        use niri_kdl::{
            ThemeIncludeState, ensure_input_include, has_sigv_backdrop_rule, inspect_niri_kdl,
            theme_include_state,
        };

        // 1. Block comments (including nested) and slashdash `/-` must hide commented rules/blocks.
        let hidden = r#"/*
layer-rule {
    /* nested */
    match namespace="^sigv-backdrop$"
    place-within-backdrop true
}
*/
/- layer-rule {
    match namespace="^sigv-backdrop$"
    place-within-backdrop true
}
/- prefer-no-csd
/- output "HDMI-A-1" {
    scale 1.0
}
/- include "sigv-theme.kdl"
"#;
        assert!(!has_sigv_backdrop_rule(hidden));
        let health = inspect_niri_kdl(hidden);
        assert!(!health.has_sigv_layer_rule);
        assert!(!health.has_blur_effect);
        assert!(!health.has_prefer_no_csd);
        assert!(health.output_names.is_empty());
        assert_eq!(theme_include_state(hidden), ThemeIncludeState::Missing);

        // 2. `//` inside string literals (e.g. URLs) must not truncate the line, and a slashdashed
        // layout block after the include must not make the theme include appear "before layout".
        let with_url_and_slashdash_layout = r#"spawn-at-startup "xdg-open" "https://example.com/a//b" // trailing comment
layout {
    gaps 8
}
include "sigv-theme.kdl" optional=true
/- layout {
    gaps 99
}
"#;
        assert_eq!(
            theme_include_state(with_url_and_slashdash_layout),
            ThemeIncludeState::Ok
        );

        // 3. `ensure_input_include` must recognize NiriMod-normalized form without duplicating,
        // yet must append when only a commented include exists.
        let nirimod_in = "prefer-no-csd\ninclude \"sigv-input.kdl\" optional=true\n";
        assert_eq!(ensure_input_include(nirimod_in), nirimod_in);

        let commented_in = "// include optional=true \"sigv-input.kdl\"\nprefer-no-csd\n";
        let fixed_in = ensure_input_include(commented_in);
        assert!(fixed_in.ends_with("include optional=true \"sigv-input.kdl\"\n"));

        // 4. Primary output (`focus-at-startup`) formatting and scanning.
        let kdl = format!(
            "{}{}",
            niri_kdl::format_output_block_with_primary(
                "HDMI-A-1",
                "1920x1080@60.00",
                1.0,
                1552,
                0,
                "normal",
                "off",
                false,
            ),
            niri_kdl::format_output_block_with_primary(
                "eDP-1",
                "2560x1600@120.00",
                1.65,
                0,
                0,
                "normal",
                "on-demand",
                true,
            )
        );
        assert_eq!(
            niri_kdl::read_primary_output_from_kdl(&kdl).as_deref(),
            Some("eDP-1")
        );
        let commented_primary = "// output \"HDMI-A-1\" { focus-at-startup }\n/- output \"DP-1\" {\n    focus-at-startup\n}\n";
        assert_eq!(niri_kdl::read_primary_output_from_kdl(commented_primary), None);

        // 5. Custom `modeline` parsing, KDL extraction, and block preservation.
        let ml = "modeline 587.52 2560 2608 2640 2720 1600 1603 1609 1800 \"-hsync\" \"-vsync\"";
        assert_eq!(
            niri_kdl::parse_modeline_mode(ml).as_deref(),
            Some("2560x1600@120.00")
        );
        let ml_kdl = format!(
            "output \"eDP-1\" {{\n    {ml}\n}}\n/- output \"HDMI-A-1\" {{\n    {ml}\n}}\n"
        );
        let found = niri_kdl::read_custom_modelines_from_kdl(&ml_kdl);
        assert_eq!(found.get("eDP-1").map(String::as_str), Some(ml));
        assert!(!found.contains_key("HDMI-A-1"));
        let emitted = niri_kdl::format_output_block_with_options(
            "eDP-1",
            "2560x1600@120.00",
            1.65,
            0,
            0,
            "normal",
            "on-demand",
            true,
            Some(ml),
        );
        assert!(emitted.contains(ml));
        assert!(!emitted.contains("mode \"2560x1600@120.00\""));
    }
}
