//! Granular hardware isolation policy for safe development & live-system pass-through.
//!
//! - In a normal native Niri / VM session (`SIGV_ISOLATED` unset or `"0"`), every hardware domain
//!   is live.
//! - In an isolated dev sandbox (`SIGV_ISOLATED=1`), all hardware domains default to isolated
//!   (mock/no-op) so host Wi-Fi, Bluetooth, audio, backlight, and KDE Plasma are never touched.
//! - Developers can selectively pass through specific host domains via `SIGV_LIVE_DOMAINS`, e.g.:
//!   `SIGV_ISOLATED=1 SIGV_LIVE_DOMAINS="audio,media,tray"`
//!   while keeping all unlisted domains (`net`, `bt`, `power`, `backlight`) strictly isolated.

use std::collections::BTreeSet;

/// Individual hardware or desktop-service integration domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LiveDomain {
    Audio,
    Backlight,
    Media,
    Tray,
    Net,
    Bt,
    Power,
    /// Read-only battery/UPower state; intentionally separate from `Power` (profile/sleep writes).
    Battery,
}

impl LiveDomain {
    pub const ALL: [Self; 8] = [
        Self::Audio,
        Self::Backlight,
        Self::Media,
        Self::Tray,
        Self::Net,
        Self::Bt,
        Self::Power,
        Self::Battery,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Backlight => "backlight",
            Self::Media => "media",
            Self::Tray => "tray",
            Self::Net => "net",
            Self::Bt => "bt",
            Self::Power => "power",
            Self::Battery => "battery",
        }
    }

    pub fn parse(token: &str) -> Option<Self> {
        match token.trim().to_ascii_lowercase().as_str() {
            "audio" | "pipewire" | "vol" | "volume" => Some(Self::Audio),
            "backlight" | "brightness" | "display" => Some(Self::Backlight),
            "media" | "mpris" | "mpris2" => Some(Self::Media),
            "tray" | "sni" => Some(Self::Tray),
            "net" | "network" | "wifi" => Some(Self::Net),
            "bt" | "bluetooth" | "bluez" => Some(Self::Bt),
            "power" | "upower" => Some(Self::Power),
            "battery" => Some(Self::Battery),
            _ => None,
        }
    }
}

/// Resolved runtime policy governing which hardware/D-Bus domains may access the real host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardwarePolicy {
    pub isolated_sandbox: bool,
    live_domains: BTreeSet<LiveDomain>,
    pub host_session_bus: Option<String>,
}

impl HardwarePolicy {
    /// Parse isolation policy directly from process environment variables:
    /// - `SIGV_ISOLATED`: `"1"` enables sandbox isolation (default off in real Niri sessions).
    /// - `SIGV_LIVE_DOMAINS`: comma-separated allowlist (or `"all"`) when `SIGV_ISOLATED=1`.
    /// - `SIGV_HOST_SESSION_BUS`: optional host `DBUS_SESSION_BUS_ADDRESS` captured before
    ///   `dbus-run-session` so live `media`/`tray` domains can read host MPRIS/SNI without
    ///   exposing `sigv-daemon`'s notification daemon on the host KDE bus.
    pub fn from_env() -> Self {
        let isolated = std::env::var("SIGV_ISOLATED").as_deref() == Ok("1");
        let raw_domains = std::env::var("SIGV_LIVE_DOMAINS").unwrap_or_default();
        let host_session_bus = std::env::var("SIGV_HOST_SESSION_BUS")
            .ok()
            .filter(|s| !s.trim().is_empty());
        Self::parse(isolated, &raw_domains, host_session_bus)
    }

    /// Deterministic pure parser for unit tests and CLI inspection.
    pub fn parse(
        isolated_sandbox: bool,
        raw_domains: &str,
        host_session_bus: Option<String>,
    ) -> Self {
        let mut live_domains = BTreeSet::new();
        if !isolated_sandbox {
            for d in LiveDomain::ALL {
                live_domains.insert(d);
            }
        } else {
            for part in raw_domains.split([',', ';', ' ']) {
                let tok = part.trim();
                if tok.is_empty() {
                    continue;
                }
                if tok.eq_ignore_ascii_case("all") {
                    for d in LiveDomain::ALL {
                        live_domains.insert(d);
                    }
                    break;
                }
                if let Some(d) = LiveDomain::parse(tok) {
                    live_domains.insert(d);
                    // `power` is the broader opt-in; battery read-only rides along so the
                    // displayed percentage is never left at the mock value.
                    if d == LiveDomain::Power {
                        live_domains.insert(LiveDomain::Battery);
                    }
                }
            }
        }
        Self {
            isolated_sandbox,
            live_domains,
            host_session_bus,
        }
    }

    /// Return `true` when `domain` is permitted to talk to real host hardware / services.
    pub fn is_live(&self, domain: LiveDomain) -> bool {
        self.live_domains.contains(&domain)
    }

    /// Return `true` if any system-bus domain (`net`, `bt`, `power`) is permitted on the real
    /// host system D-Bus.
    pub fn needs_real_system_bus(&self) -> bool {
        self.is_live(LiveDomain::Net)
            || self.is_live(LiveDomain::Bt)
            || self.is_live(LiveDomain::Power)
            || self.is_live(LiveDomain::Battery)
    }

    /// Return `true` if any session-bus domain (`media`, `tray`) should connect to the captured
    /// host session D-Bus while running inside an isolated `dbus-run-session`.
    pub fn needs_host_session_bus(&self) -> bool {
        self.isolated_sandbox
            && self.host_session_bus.is_some()
            && (self.is_live(LiveDomain::Media) || self.is_live(LiveDomain::Tray))
    }

    /// Human-readable summary for daemon startup logs and diagnostics.
    pub fn summary(&self) -> String {
        if !self.isolated_sandbox {
            return "mode=live (all domains)".into();
        }
        if self.live_domains.is_empty() {
            return "mode=isolated (all mocked)".into();
        }
        let live: Vec<&str> = self.live_domains.iter().map(|d| d.as_str()).collect();
        let iso: Vec<&str> = LiveDomain::ALL
            .iter()
            .filter(|d| !self.live_domains.contains(d))
            .map(|d| d.as_str())
            .collect();
        format!(
            "mode=hybrid live=[{}] isolated=[{}]",
            live.join(","),
            iso.join(",")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_session_enables_all_domains() {
        let p = HardwarePolicy::parse(false, "", None);
        for d in LiveDomain::ALL {
            assert!(p.is_live(d), "native session must enable {d:?}");
        }
        assert!(p.needs_real_system_bus());
        assert!(!p.needs_host_session_bus());
    }

    #[test]
    fn default_isolated_sandbox_blocks_all_host_domains() {
        let p = HardwarePolicy::parse(true, "", Some("unix:path=/run/user/1000/bus".into()));
        for d in LiveDomain::ALL {
            assert!(!p.is_live(d), "default sandbox must isolate {d:?}");
        }
        assert!(!p.needs_real_system_bus());
        assert!(!p.needs_host_session_bus());
    }

    #[test]
    fn granular_allowlist_passes_only_requested_domains() {
        let p = HardwarePolicy::parse(
            true,
            "audio, mpris, tray, unknown_foo",
            Some("unix:path=/run/user/1000/bus".into()),
        );
        assert!(p.is_live(LiveDomain::Audio));
        assert!(p.is_live(LiveDomain::Media));
        assert!(p.is_live(LiveDomain::Tray));
        assert!(!p.is_live(LiveDomain::Net));
        assert!(!p.is_live(LiveDomain::Bt));
        assert!(!p.is_live(LiveDomain::Power));
        assert!(!p.is_live(LiveDomain::Battery));
        assert!(!p.is_live(LiveDomain::Backlight));
        assert!(!p.needs_real_system_bus());
        assert!(p.needs_host_session_bus());
    }

    #[test]
    fn battery_domain_is_read_only_and_power_implies_it() {
        let battery = HardwarePolicy::parse(true, "battery", None);
        assert!(battery.is_live(LiveDomain::Battery));
        assert!(!battery.is_live(LiveDomain::Power));

        let power = HardwarePolicy::parse(true, "power", None);
        assert!(power.is_live(LiveDomain::Power));
        assert!(power.is_live(LiveDomain::Battery));
    }

    #[test]
    fn all_keyword_unlocks_all_domains_in_sandbox() {
        let p = HardwarePolicy::parse(true, "all", None);
        for d in LiveDomain::ALL {
            assert!(p.is_live(d));
        }
        assert!(p.needs_real_system_bus());
    }
}
