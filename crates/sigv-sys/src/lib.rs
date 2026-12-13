//! SIGV system telemetry & event-driven D-Bus domain models.
//!
//! M3 activates the live `org.freedesktop.Notifications` D-Bus daemon (`zbus 5` + `async-io`).
//! M4 wires MPRIS2, SNI Tray, NetworkManager, BlueZ, UPower, audio/backlight control, and
//! Zero-Poll `/proc` CPU/MEM sampling.

pub mod audio;
pub mod bluez;
pub mod bus;
pub mod dbusmenu;
pub mod isolation;
pub mod notifications;
pub mod proc_metrics;
pub mod settings_sys;
pub mod sni;

pub use dbusmenu::{TrayMenuEntry, TrayMenuSnapshot};

use std::sync::Arc;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackStatus {
    Playing,
    Paused,
    #[default]
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LoopStatus {
    #[default]
    None,
    Track,
    Playlist,
}

impl LoopStatus {
    pub const fn as_mpris_str(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Track => "Track",
            Self::Playlist => "Playlist",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::None => Self::Playlist,
            Self::Playlist => Self::Track,
            Self::Track => Self::None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MprisPlayerInfo {
    pub bus_name: String,
    pub label: String,
    pub status: PlaybackStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MediaSnapshot {
    pub player: String,
    #[serde(default)]
    pub player_label: String,
    pub status: PlaybackStatus,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_url: Option<String>,
    #[serde(default)]
    pub track_url: Option<String>,
    #[serde(default)]
    pub track_id: Option<String>,
    pub position_us: u64,
    pub length_us: u64,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default)]
    pub loop_status: LoopStatus,
    #[serde(default)]
    pub can_seek: bool,
    /// Monotonic counter incremented whenever `position_us` is freshly read from D-Bus.
    #[serde(default)]
    pub position_seq: u64,
    /// `true` when MPRIS2 explicitly reports `Rate <= 0.01` (stalled/buffering/unplayable).
    #[serde(default)]
    pub rate_stalled: bool,
    /// MPRIS2 playback speed scaled by 1000 (`1000` = `1.0x`, `1500` = `1.5x`, `0` = default/unset).
    #[serde(default)]
    pub rate_milli: u32,
    /// `true` when MPRIS2 failed to provide a readable `Position` property.
    #[serde(default)]
    pub position_missing: bool,
    /// `true` when a playing track's `Position` failed to advance across a live refresh
    /// (or when `Position` is missing/unavailable).
    #[serde(default)]
    pub position_frozen: bool,
    /// Result of an on-demand PipeWire audio liveness probe while lid-closed sleep is deferred.
    #[serde(default)]
    pub audio_active: Option<bool>,
    /// Monotonic counter incremented on every on-demand media liveness probe.
    #[serde(default)]
    pub probe_seq: u64,
    #[serde(default)]
    pub players: Vec<MprisPlayerInfo>,
}

impl MediaSnapshot {
    /// Returns `true` when MPRIS2 indicates an active, non-stalled playback session.
    pub fn is_actively_playing(&self) -> bool {
        self.status == PlaybackStatus::Playing && !self.rate_stalled
    }

    /// Effective playback speed multiplier (`0.0` when stalled, `1.0` when unspecified).
    pub fn playback_rate(&self) -> f64 {
        if self.rate_stalled {
            0.0
        } else if self.rate_milli == 0 {
            1.0
        } else {
            f64::from(self.rate_milli) / 1000.0
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatterySnapshot {
    /// `false` when UPower has no present battery (desktop / battery-less VM).
    #[serde(default)]
    pub present: bool,
    pub percentage: f64,
    pub charging: bool,
    pub time_to_empty_secs: i64,
    #[serde(default)]
    pub time_to_full_secs: i64,
    #[serde(default)]
    pub on_battery: bool,
    #[serde(default)]
    pub lid_closed: bool,
}

impl BatterySnapshot {
    /// Explicit "no battery present" state; renderers must not substitute a fake percentage.
    pub const fn absent() -> Self {
        Self {
            present: false,
            percentage: 0.0,
            charging: false,
            time_to_empty_secs: 0,
            time_to_full_secs: 0,
            on_battery: false,
            lid_closed: false,
        }
    }
}

impl Default for BatterySnapshot {
    fn default() -> Self {
        Self::absent()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkSnapshot {
    pub wifi_enabled: bool,
    pub connected: bool,
    pub primary_type: String,
    pub label: String,
    /// NetworkManager `Connectivity == 2` (NM_CONNECTIVITY_PORTAL).
    #[serde(default)]
    pub portal: bool,
    /// NetworkManager `ConnectivityCheckUri`; opening it normally reaches the login page.
    #[serde(default)]
    pub portal_uri: Option<String>,
}

impl Default for NetworkSnapshot {
    fn default() -> Self {
        Self {
            wifi_enabled: true,
            connected: true,
            primary_type: "802-11-wireless".into(),
            label: "Wi-Fi".into(),
            portal: false,
            portal_uri: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothSnapshot {
    pub powered: bool,
    pub alias: String,
    /// Sorted list of currently connected remote Bluetooth peripheral names.
    #[serde(default)]
    pub connected_devices: Vec<String>,
}

impl Default for BluetoothSnapshot {
    fn default() -> Self {
        Self {
            powered: true,
            alias: "Ready".into(),
            connected_devices: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayItem {
    /// Raw SNI registry identifier (`"service/object_path"` or bus name).
    pub id: String,
    /// Stable normalized application key (`SNI Id`, well-known service, or label) for pin persistence.
    #[serde(default)]
    pub app_key: String,
    /// D-Bus service name owning this SNI item.
    #[serde(default)]
    pub service: String,
    /// D-Bus object path exposing `org.kde.StatusNotifierItem`.
    #[serde(default)]
    pub object_path: String,
    /// Human-readable application title or cleaned ID.
    pub label: String,
    /// Freedesktop theme icon name (`IconName` / `AttentionIconName`).
    #[serde(default)]
    pub icon_name: Option<String>,
    /// Optional app-provided icon theme search directory (`IconThemePath`).
    #[serde(default)]
    pub icon_theme_path: Option<String>,
    /// Decoded straight-alpha RGBA8 pixmap from SNI `IconPixmap` (`(width, height, bytes)`).
    #[serde(skip)]
    pub icon_rgba: Option<(u32, u32, Arc<Vec<u8>>)>,
    /// Optional `com.canonical.dbusmenu` object path (`Menu`).
    #[serde(default)]
    pub menu_path: Option<String>,
    pub active: bool,
}

impl TrayItem {
    /// Return a stable normalized key for matching `bar.toml` pin/hide rules across restarts.
    pub fn stable_key(&self) -> String {
        let candidate = if !self.app_key.trim().is_empty() {
            self.app_key.as_str()
        } else if !self.service.trim().is_empty() && !self.service.starts_with(':') {
            self.service.as_str()
        } else if !self.label.trim().is_empty() {
            self.label.as_str()
        } else {
            self.id.as_str()
        };
        candidate.trim().to_ascii_lowercase()
    }
}

/// System power profile (`power-profiles-daemon` / `net.hadess.PowerProfiles`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum PowerProfile {
    PowerSaver,
    #[default]
    Balanced,
    Performance,
}

impl PowerProfile {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "power-saver" | "saver" | "low-power" => Self::PowerSaver,
            "performance" | "perf" => Self::Performance,
            _ => Self::Balanced,
        }
    }

    pub const fn as_dbus_str(self) -> &'static str {
        match self {
            Self::PowerSaver => "power-saver",
            Self::Balanced => "balanced",
            Self::Performance => "performance",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::PowerSaver => "Saver",
            Self::Balanced => "Balanced",
            Self::Performance => "Perf",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::PowerSaver => Self::Balanced,
            Self::Balanced => Self::Performance,
            Self::Performance => Self::PowerSaver,
        }
    }
}

/// System session/power action executed via `org.freedesktop.login1.Manager` (guarded by `LiveDomain::Power`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SystemPowerAction {
    Reboot,
    PowerOff,
    Logout,
}

/// Aggregated live snapshot of hardware, media, and tray state hydrated over D-Bus.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SystemSnapshot {
    pub hydrated: bool,
    /// Monotonic counter incremented on every `logind PrepareForSleep(true)` pre-sleep signal
    /// when a `sleep` `delay` inhibitor FD is held, so the daemon can lock before suspend.
    pub sleep_prepare_seq: u64,
    /// Monotonic counter incremented on every `logind PrepareForSleep(false)` resume event.
    pub resume_seq: u64,
    pub media: MediaSnapshot,
    pub battery: BatterySnapshot,
    pub network: NetworkSnapshot,
    pub bluetooth: BluetoothSnapshot,
    pub power_profile: PowerProfile,
    pub tray_items: Vec<TrayItem>,
    pub tray_menu: Option<TrayMenuSnapshot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum PortalColorScheme {
    #[default]
    PreferDark,
    PreferLight,
}

impl PortalColorScheme {
    /// `org.freedesktop.appearance.color-scheme` portal integer value.
    pub const fn portal_value(self) -> u32 {
        match self {
            Self::PreferDark => 1,
            Self::PreferLight => 2,
        }
    }
}
