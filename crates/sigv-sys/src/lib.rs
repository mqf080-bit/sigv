//! SIGV system telemetry & event-driven D-Bus domain models.
//!
//! M3 activates the live `org.freedesktop.Notifications` D-Bus daemon (`zbus 5` + `async-io`).
//! M4 wires MPRIS2, SNI Tray, NetworkManager, BlueZ, UPower, audio/backlight control, and
//! Zero-Poll `/proc` CPU/MEM sampling.

pub mod audio;
pub mod bus;
pub mod isolation;
pub mod notifications;
pub mod proc_metrics;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackStatus {
    Playing,
    Paused,
    #[default]
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MediaSnapshot {
    pub player: String,
    pub status: PlaybackStatus,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_url: Option<String>,
    pub position_us: u64,
    pub length_us: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatterySnapshot {
    pub percentage: f64,
    pub charging: bool,
    pub time_to_empty_secs: i64,
}

impl Default for BatterySnapshot {
    fn default() -> Self {
        Self {
            percentage: 82.0,
            charging: false,
            time_to_empty_secs: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkSnapshot {
    pub wifi_enabled: bool,
    pub connected: bool,
    pub primary_type: String,
    pub label: String,
}

impl Default for NetworkSnapshot {
    fn default() -> Self {
        Self {
            wifi_enabled: true,
            connected: true,
            primary_type: "802-11-wireless".into(),
            label: "Wi-Fi".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothSnapshot {
    pub powered: bool,
    pub alias: String,
}

impl Default for BluetoothSnapshot {
    fn default() -> Self {
        Self {
            powered: true,
            alias: "Ready".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayItem {
    pub id: String,
    pub label: String,
    pub active: bool,
}

/// Aggregated live snapshot of hardware, media, and tray state hydrated over D-Bus.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SystemSnapshot {
    pub media: MediaSnapshot,
    pub battery: BatterySnapshot,
    pub network: NetworkSnapshot,
    pub bluetooth: BluetoothSnapshot,
    pub tray_items: Vec<TrayItem>,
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
