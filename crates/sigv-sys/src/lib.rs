//! SIGV system telemetry & bus domain models.
//!
//! M3 activates the live `org.freedesktop.Notifications` D-Bus daemon (`zbus 5` + `async-io`).
//! M4 wires MPRIS2, SNI Tray, NetworkManager, BlueZ, UPower, PipeWire FFT, and Zero-Poll `/proc`.

pub mod notifications;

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
            percentage: 100.0,
            charging: false,
            time_to_empty_secs: 0,
        }
    }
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
