//! Real system configuration backends for `sigv-settings` v2 (S2):
//! - **Audio**: PipeWire/PulseAudio sink & source enumeration and default switching (`pactl -f json` / `wpctl`)
//! - **Network**: `nmcli` Wi-Fi radio, scanning, passphrase connect, disconnect/forget, Ethernet, and VPNs
//! - **Bluetooth**: `bluetoothctl` adapter power, discovery, pair/trust/connect/remove, and PipeWire A2DP codecs
//!
//! Every hardware mutation and live host query strictly respects `HardwarePolicy` (`SIGV_ISOLATED` /
//! `SIGV_LIVE_DOMAINS`), returning deterministic mock snapshots when a domain is isolated.

use std::collections::{HashMap, HashSet};
use std::process::Command;

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::isolation::{HardwarePolicy, LiveDomain};

/* ---------------------------------------------------------------- Audio (PipeWire / pactl) */

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioNode {
    pub name: String,
    pub description: String,
    pub is_default: bool,
    pub volume_pct: u32,
    pub muted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AudioTopology {
    pub sinks: Vec<AudioNode>,
    pub sources: Vec<AudioNode>,
    pub live: bool,
}

fn run_cmd_stdout(bin: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(bin).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Deterministic mock PipeWire topology for isolated dev sandboxes and tests.
pub fn mock_audio_topology() -> AudioTopology {
    AudioTopology {
        sinks: vec![
            AudioNode {
                name: "alsa_output.pci-0000_00_1f.3.analog-stereo".into(),
                description: "Built-in Audio Analog Stereo".into(),
                is_default: true,
                volume_pct: 68,
                muted: false,
            },
            AudioNode {
                name: "bluez_output.AC_80_0A_11_22_33.1".into(),
                description: "WH-1000XM5 (LDAC)".into(),
                is_default: false,
                volume_pct: 55,
                muted: false,
            },
        ],
        sources: vec![
            AudioNode {
                name: "alsa_input.pci-0000_00_1f.3.digital-mic".into(),
                description: "Built-in Digital Microphone".into(),
                is_default: true,
                volume_pct: 80,
                muted: false,
            },
            AudioNode {
                name: "alsa_input.usb-Shure_MV7-00.mono-fallback".into(),
                description: "USB Studio Microphone".into(),
                is_default: false,
                volume_pct: 72,
                muted: false,
            },
        ],
        live: false,
    }
}

/// Query PipeWire default output sinks and input sources (excluding monitor sources).
pub fn query_audio_topology() -> AudioTopology {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Audio) {
        return mock_audio_topology();
    }

    let default_sink = run_cmd_stdout("pactl", &["get-default-sink"])
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let default_source = run_cmd_stdout("pactl", &["get-default-source"])
        .map(|s| s.trim().to_string())
        .unwrap_or_default();

    let sinks = run_cmd_stdout("pactl", &["-f", "json", "list", "sinks"])
        .map(|raw| parse_pactl_nodes_json(&raw, &default_sink, false))
        .unwrap_or_default();
    let sources = run_cmd_stdout("pactl", &["-f", "json", "list", "sources"])
        .map(|raw| parse_pactl_nodes_json(&raw, &default_source, true))
        .unwrap_or_default();

    AudioTopology {
        sinks,
        sources,
        live: true,
    }
}

pub fn set_default_audio_sink(name: &str) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Audio) || name.trim().is_empty() {
        return false;
    }
    Command::new("pactl")
        .args(["set-default-sink", name])
        .status()
        .is_ok_and(|s| s.success())
}

pub fn set_default_audio_source(name: &str) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Audio) || name.trim().is_empty() {
        return false;
    }
    Command::new("pactl")
        .args(["set-default-source", name])
        .status()
        .is_ok_and(|s| s.success())
}

fn is_monitor_source(item: &JsonValue, name: &str) -> bool {
    if name.ends_with(".monitor") {
        return true;
    }
    if item
        .get("monitor_of_sink")
        .and_then(JsonValue::as_str)
        .is_some_and(|s| !s.trim().is_empty())
    {
        return true;
    }
    false
}

fn has_selectable_port(item: &JsonValue) -> bool {
    let Some(ports) = item.get("ports").and_then(JsonValue::as_array) else {
        return true;
    };
    if ports.is_empty() {
        return true;
    }
    ports.iter().any(|p| {
        let avail = p
            .get("availability")
            .and_then(JsonValue::as_str)
            .unwrap_or("availability unknown");
        !avail.eq_ignore_ascii_case("not available")
    })
}

fn parse_pactl_nodes_json(raw: &str, default_name: &str, skip_monitors: bool) -> Vec<AudioNode> {
    let Ok(JsonValue::Array(arr)) = serde_json::from_str::<JsonValue>(raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        let Some(name) = item.get("name").and_then(JsonValue::as_str) else {
            continue;
        };
        if skip_monitors && is_monitor_source(&item, name) {
            continue;
        }
        let is_default = name == default_name;
        // Hide unplugged / unavailable hardware ports (e.g. disconnected HDMI/DP or empty 3.5mm
        // jack) that WirePlumber refuses to activate as default, unless currently default.
        if !is_default && !has_selectable_port(&item) {
            continue;
        }
        let desc = item
            .get("description")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(name)
            .to_string();
        let muted = item
            .get("mute")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let volume_pct = extract_pactl_volume_pct(&item).unwrap_or(100);
        out.push(AudioNode {
            name: name.to_string(),
            description: desc,
            is_default,
            volume_pct,
            muted,
        });
    }
    out
}

fn extract_pactl_volume_pct(node: &JsonValue) -> Option<u32> {
    let vol_obj = node.get("volume")?.as_object()?;
    for ch in vol_obj.values() {
        if let Some(pct_str) = ch.get("value_percent").and_then(JsonValue::as_str)
            && let Ok(n) = pct_str.trim().trim_end_matches('%').parse::<u32>()
        {
            return Some(n.min(150));
        }
    }
    None
}

/* ---------------------------------------------------------------- Network (nmcli) */

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiNetwork {
    pub ssid: String,
    pub bssid: String,
    pub signal: u8,
    pub security: String,
    pub active: bool,
    pub saved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VpnConnection {
    pub name: String,
    pub uuid: String,
    pub conn_type: String,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NetworkState {
    pub wifi_enabled: bool,
    pub ethernet_status: String,
    pub wifi_list: Vec<WifiNetwork>,
    pub vpns: Vec<VpnConnection>,
    pub live: bool,
}

/// Deterministic mock NetworkManager state for isolated dev sandboxes and tests.
pub fn mock_network_state() -> NetworkState {
    NetworkState {
        wifi_enabled: true,
        ethernet_status: "Unplugged".into(),
        wifi_list: vec![
            WifiNetwork {
                ssid: "HomeFiber-5G".into(),
                bssid: "AA:BB:CC:11:22:33".into(),
                signal: 92,
                security: "WPA3".into(),
                active: true,
                saved: true,
            },
            WifiNetwork {
                ssid: "Studio-Lab".into(),
                bssid: "AA:BB:CC:44:55:66".into(),
                signal: 68,
                security: "WPA2".into(),
                active: false,
                saved: true,
            },
            WifiNetwork {
                ssid: "Cafe-Guest".into(),
                bssid: "AA:BB:CC:77:88:99".into(),
                signal: 41,
                security: "WPA2".into(),
                active: false,
                saved: false,
            },
        ],
        vpns: vec![
            VpnConnection {
                name: "wg-home".into(),
                uuid: "mock-wg-01".into(),
                conn_type: "wireguard".into(),
                active: false,
            },
            VpnConnection {
                name: "tailscale0".into(),
                uuid: "mock-ts-01".into(),
                conn_type: "tun".into(),
                active: true,
            },
        ],
        live: false,
    }
}

/// Query NetworkManager Wi-Fi networks, Ethernet link status, and VPN/WireGuard profiles.
pub fn query_network_state(rescan: bool) -> NetworkState {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Net) {
        return mock_network_state();
    }

    let wifi_enabled = run_cmd_stdout("nmcli", &["radio", "wifi"])
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("enabled"));

    let conns_raw = run_cmd_stdout(
        "nmcli",
        &["-t", "-f", "NAME,UUID,TYPE,DEVICE", "connection", "show"],
    )
    .unwrap_or_default();
    let (saved_ssids, vpns, ethernet_status) = parse_nmcli_connections(&conns_raw);

    let rescan_arg = if rescan { "yes" } else { "no" };
    let wifi_raw = if wifi_enabled {
        run_cmd_stdout(
            "nmcli",
            &[
                "-t",
                "-f",
                "IN-USE,SSID,BSSID,SIGNAL,SECURITY",
                "device",
                "wifi",
                "list",
                "--rescan",
                rescan_arg,
            ],
        )
        .unwrap_or_default()
    } else {
        String::new()
    };
    let wifi_list = parse_nmcli_wifi_list(&wifi_raw, &saved_ssids);

    NetworkState {
        wifi_enabled,
        ethernet_status,
        wifi_list,
        vpns,
        live: true,
    }
}

pub fn set_wifi_radio(enabled: bool) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Net) {
        return false;
    }
    Command::new("nmcli")
        .args(["radio", "wifi", if enabled { "on" } else { "off" }])
        .status()
        .is_ok_and(|s| s.success())
}

pub fn connect_wifi_network(ssid: &str, password: Option<&str>) -> Result<String, String> {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Net) {
        return Ok(format!("Mock connected to {ssid} (isolated)"));
    }
    let mut cmd = Command::new("nmcli");
    if let Some(pw) = password.filter(|s| !s.is_empty()) {
        cmd.args(["device", "wifi", "connect", ssid, "password", pw]);
    } else {
        cmd.args(["device", "wifi", "connect", ssid]);
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(format!("Connected to {ssid}"))
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() {
            format!("Failed to connect to {ssid}")
        } else {
            err
        })
    }
}

pub fn disconnect_wifi_network(ssid: &str) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Net) {
        return false;
    }
    Command::new("nmcli")
        .args(["connection", "down", "id", ssid])
        .status()
        .is_ok_and(|s| s.success())
}

pub fn forget_wifi_network(ssid: &str) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Net) {
        return false;
    }
    Command::new("nmcli")
        .args(["connection", "delete", "id", ssid])
        .status()
        .is_ok_and(|s| s.success())
}

pub fn toggle_vpn_connection(name: &str, activate: bool) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Net) {
        return false;
    }
    let verb = if activate { "up" } else { "down" };
    Command::new("nmcli")
        .args(["connection", verb, "id", name])
        .status()
        .is_ok_and(|s| s.success())
}

/// Split an `nmcli -t` terse line where literal colons are backslash-escaped (`\:`).
fn split_nmcli_terse(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(next) = chars.next() {
                cur.push(next);
            }
        } else if ch == ':' {
            fields.push(cur);
            cur = String::new();
        } else {
            cur.push(ch);
        }
    }
    fields.push(cur);
    fields
}

fn parse_nmcli_connections(raw: &str) -> (HashSet<String>, Vec<VpnConnection>, String) {
    let mut saved_wifi = HashSet::new();
    let mut vpns = Vec::new();
    let mut eth_status = "Unplugged".to_string();

    for line in raw.lines() {
        let f = split_nmcli_terse(line);
        if f.len() < 4 {
            continue;
        }
        let (name, uuid, ctype, dev) = (&f[0], &f[1], &f[2], &f[3]);
        let active = !dev.trim().is_empty() && dev.trim() != "--";
        match ctype.as_str() {
            "802-11-wireless" => {
                saved_wifi.insert(name.clone());
            }
            "802-3-ethernet" => {
                if active {
                    eth_status = format!("Connected ({name})");
                }
            }
            "vpn" | "wireguard" | "tun" => {
                vpns.push(VpnConnection {
                    name: name.clone(),
                    uuid: uuid.clone(),
                    conn_type: ctype.clone(),
                    active,
                });
            }
            _ => {}
        }
    }
    (saved_wifi, vpns, eth_status)
}

fn parse_nmcli_wifi_list(raw: &str, saved_ssids: &HashSet<String>) -> Vec<WifiNetwork> {
    let mut by_ssid: HashMap<String, WifiNetwork> = HashMap::new();
    for line in raw.lines() {
        let f = split_nmcli_terse(line);
        if f.len() < 5 {
            continue;
        }
        let active = f[0].trim() == "*";
        let ssid = f[1].trim().to_string();
        if ssid.is_empty() || ssid == "--" {
            continue;
        }
        let bssid = f[2].trim().to_string();
        let signal = f[3].trim().parse::<u8>().unwrap_or(0).min(100);
        let sec_raw = f[4].trim();
        let security = if sec_raw.is_empty() || sec_raw == "--" {
            "OPEN".into()
        } else if sec_raw.contains("WPA3") {
            "WPA3".into()
        } else if sec_raw.contains("WPA2") {
            "WPA2".into()
        } else {
            sec_raw.split_whitespace().next().unwrap_or("SEC").into()
        };
        let saved = active || saved_ssids.contains(&ssid);

        let entry = WifiNetwork {
            ssid: ssid.clone(),
            bssid,
            signal,
            security,
            active,
            saved,
        };
        match by_ssid.get(&ssid) {
            Some(prev) if prev.active && !entry.active => {}
            Some(prev) if !entry.active && prev.signal >= entry.signal => {}
            _ => {
                by_ssid.insert(ssid, entry);
            }
        }
    }

    let mut list: Vec<WifiNetwork> = by_ssid.into_values().collect();
    list.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| b.saved.cmp(&a.saved))
            .then_with(|| b.signal.cmp(&a.signal))
            .then_with(|| a.ssid.cmp(&b.ssid))
    });
    list
}

/* ---------------------------------------------------------------- Bluetooth (bluetoothctl + pactl) */

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BtDevice {
    pub mac: String,
    pub name: String,
    pub paired: bool,
    pub trusted: bool,
    pub connected: bool,
    pub battery_pct: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BtCodecProfile {
    pub card_name: String,
    pub profile_id: String,
    pub label: String,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BluetoothState {
    pub powered: bool,
    pub discoverable: bool,
    pub scanning: bool,
    pub devices: Vec<BtDevice>,
    pub codec_profiles: Vec<BtCodecProfile>,
    pub live: bool,
}

/// Deterministic mock BlueZ & PipeWire codec state for isolated dev sandboxes and tests.
pub fn mock_bluetooth_state() -> BluetoothState {
    BluetoothState {
        powered: true,
        discoverable: false,
        scanning: false,
        devices: vec![
            BtDevice {
                mac: "AC:80:0A:11:22:33".into(),
                name: "WH-1000XM5".into(),
                paired: true,
                trusted: true,
                connected: true,
                battery_pct: Some(86),
            },
            BtDevice {
                mac: "E4:5F:01:AA:BB:CC".into(),
                name: "MX Master 3S".into(),
                paired: true,
                trusted: true,
                connected: false,
                battery_pct: None,
            },
            BtDevice {
                mac: "3C:22:FB:99:88:77".into(),
                name: "AirPods Pro".into(),
                paired: false,
                trusted: false,
                connected: false,
                battery_pct: None,
            },
        ],
        codec_profiles: vec![
            BtCodecProfile {
                card_name: "bluez_card.AC_80_0A_11_22_33".into(),
                profile_id: "a2dp-sink-ldac".into(),
                label: "LDAC".into(),
                active: true,
            },
            BtCodecProfile {
                card_name: "bluez_card.AC_80_0A_11_22_33".into(),
                profile_id: "a2dp-sink-aac".into(),
                label: "AAC".into(),
                active: false,
            },
            BtCodecProfile {
                card_name: "bluez_card.AC_80_0A_11_22_33".into(),
                profile_id: "a2dp-sink-sbc_xq".into(),
                label: "SBC-XQ".into(),
                active: false,
            },
            BtCodecProfile {
                card_name: "bluez_card.AC_80_0A_11_22_33".into(),
                profile_id: "headset-head-unit-msbc".into(),
                label: "HFP".into(),
                active: false,
            },
        ],
        live: false,
    }
}

/// Query BlueZ adapter state, paired/discovered devices, and active PipeWire Bluetooth codec profiles.
pub fn query_bluetooth_state() -> BluetoothState {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Bt) {
        return mock_bluetooth_state();
    }

    let show_raw = run_cmd_stdout("bluetoothctl", &["show"]).unwrap_or_default();
    let powered = parse_bt_bool_field(&show_raw, "Powered:").unwrap_or(false);
    let discoverable = parse_bt_bool_field(&show_raw, "Discoverable:").unwrap_or(false);
    let scanning = parse_bt_bool_field(&show_raw, "Discovering:").unwrap_or(false);

    let devs_raw = run_cmd_stdout("bluetoothctl", &["devices"]).unwrap_or_default();
    let mut devices = Vec::new();
    for line in devs_raw.lines() {
        let Some(rest) = line.trim().strip_prefix("Device ") else {
            continue;
        };
        let Some((mac, name)) = rest.split_once(' ') else {
            continue;
        };
        let info = run_cmd_stdout("bluetoothctl", &["info", mac]).unwrap_or_default();
        devices.push(parse_bt_device_info(mac, name.trim(), &info));
    }
    devices.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.paired.cmp(&a.paired))
            .then_with(|| a.name.cmp(&b.name))
    });

    let codec_profiles = if HardwarePolicy::from_env().is_live(LiveDomain::Audio) {
        run_cmd_stdout("pactl", &["-f", "json", "list", "cards"])
            .map(|raw| parse_pactl_bt_codecs_json(&raw))
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    BluetoothState {
        powered,
        discoverable,
        scanning,
        devices,
        codec_profiles,
        live: true,
    }
}

pub fn set_bt_powered(on: bool) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Bt) {
        return false;
    }
    Command::new("bluetoothctl")
        .args(["power", if on { "on" } else { "off" }])
        .status()
        .is_ok_and(|s| s.success())
}

pub fn set_bt_discoverable(on: bool) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Bt) {
        return false;
    }
    Command::new("bluetoothctl")
        .args(["discoverable", if on { "on" } else { "off" }])
        .status()
        .is_ok_and(|s| s.success())
}

pub fn bt_scan_burst_secs(secs: u32) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Bt) {
        return false;
    }
    let dur = secs.clamp(2, 10).to_string();
    Command::new("bluetoothctl")
        .args(["--timeout", &dur, "scan", "on"])
        .status()
        .is_ok_and(|s| s.success())
}

pub fn bt_device_action(mac: &str, action: &str) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Bt) || mac.trim().is_empty() {
        return false;
    }
    if !matches!(
        action,
        "connect" | "disconnect" | "pair" | "trust" | "remove"
    ) {
        return false;
    }
    Command::new("bluetoothctl")
        .args([action, mac])
        .status()
        .is_ok_and(|s| s.success())
}

pub fn set_bt_card_profile(card_name: &str, profile_id: &str) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Bt)
        || card_name.is_empty()
        || profile_id.is_empty()
    {
        return false;
    }
    Command::new("pactl")
        .args(["set-card-profile", card_name, profile_id])
        .status()
        .is_ok_and(|s| s.success())
}

fn parse_bt_bool_field(text: &str, prefix: &str) -> Option<bool> {
    for line in text.lines() {
        if let Some(rest) = line.trim().strip_prefix(prefix) {
            return Some(rest.trim().eq_ignore_ascii_case("yes"));
        }
    }
    None
}

fn parse_bt_device_info(mac: &str, fallback_name: &str, info: &str) -> BtDevice {
    let mut name = fallback_name.to_string();
    let mut paired = false;
    let mut trusted = false;
    let mut connected = false;
    let mut battery_pct = None;

    for line in info.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Alias:") {
            let trimmed = rest.trim();
            if !trimmed.is_empty() {
                name = trimmed.to_string();
            }
        } else if let Some(rest) = t.strip_prefix("Paired:") {
            paired = rest.trim().eq_ignore_ascii_case("yes");
        } else if let Some(rest) = t.strip_prefix("Trusted:") {
            trusted = rest.trim().eq_ignore_ascii_case("yes");
        } else if let Some(rest) = t.strip_prefix("Connected:") {
            connected = rest.trim().eq_ignore_ascii_case("yes");
        } else if let Some(rest) = t.strip_prefix("Battery Percentage:")
            && let Some(start) = rest.find('(')
            && let Some(end) = rest[start + 1..].find(')')
            && let Ok(pct) = rest[start + 1..start + 1 + end].trim().parse::<u8>()
        {
            battery_pct = Some(pct.min(100));
        }
    }

    BtDevice {
        mac: mac.to_string(),
        name,
        paired,
        trusted,
        connected,
        battery_pct,
    }
}

fn parse_pactl_bt_codecs_json(raw: &str) -> Vec<BtCodecProfile> {
    let Ok(JsonValue::Array(cards)) = serde_json::from_str::<JsonValue>(raw) else {
        return Vec::new();
    };
    for card in cards {
        let Some(card_name) = card.get("name").and_then(JsonValue::as_str) else {
            continue;
        };
        if !card_name.starts_with("bluez_card.") {
            continue;
        }
        let active_prof = card
            .get("active_profile")
            .and_then(JsonValue::as_str)
            .unwrap_or("");
        let Some(profiles) = card.get("profiles").and_then(JsonValue::as_object) else {
            continue;
        };
        let mut out = Vec::new();
        for (pid, pval) in profiles {
            if pid == "off" {
                continue;
            }
            if pval.get("available").and_then(JsonValue::as_bool) == Some(false) {
                continue;
            }
            let label = short_codec_label(pid);
            if !out.iter().any(|p: &BtCodecProfile| p.label == label) {
                out.push(BtCodecProfile {
                    card_name: card_name.to_string(),
                    profile_id: pid.clone(),
                    label,
                    active: pid == active_prof,
                });
            }
        }
        out.sort_by_key(|p| codec_sort_rank(&p.label));
        if !out.is_empty() {
            return out;
        }
    }
    Vec::new()
}

fn short_codec_label(profile_id: &str) -> String {
    let low = profile_id.to_ascii_lowercase();
    if low.contains("ldac") {
        "LDAC".into()
    } else if low.contains("aptx_hd") || low.contains("aptx-hd") {
        "aptX HD".into()
    } else if low.contains("aptx") {
        "aptX".into()
    } else if low.contains("aac") {
        "AAC".into()
    } else if low.contains("sbc_xq") || low.contains("sbc-xq") {
        "SBC-XQ".into()
    } else if low.contains("sbc") || low == "a2dp-sink" {
        "SBC".into()
    } else if low.contains("msbc") || low.contains("headset") || low.contains("hfp") {
        "HFP".into()
    } else {
        profile_id.to_string()
    }
}

fn codec_sort_rank(label: &str) -> u8 {
    match label {
        "LDAC" => 0,
        "aptX HD" => 1,
        "aptX" => 2,
        "AAC" => 3,
        "SBC-XQ" => 4,
        "SBC" => 5,
        "HFP" => 6,
        _ => 7,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nmcli_terse_wifi_and_connections() {
        let conns = "HomeFiber-5G:u1:802-11-wireless:wlan0\n\
                     wg-home:u2:wireguard:wg0\n\
                     Wired connection 1:u3:802-3-ethernet:enp2s0\n";
        let (saved, vpns, eth) = parse_nmcli_connections(conns);
        assert!(saved.contains("HomeFiber-5G"));
        assert_eq!(vpns.len(), 1);
        assert!(vpns[0].active);
        assert!(eth.contains("Connected"));

        let wifi_raw = "*:HomeFiber-5G:AA\\:BB\\:CC\\:11\\:22\\:33:88:WPA2 WPA3\n\
                        :HomeFiber-5G:AA\\:BB\\:CC\\:11\\:22\\:34:42:WPA2\n\
                        :Cafe\\:Guest:DD\\:EE\\:FF\\:00\\:11\\:22:61:WPA2\n";
        let list = parse_nmcli_wifi_list(wifi_raw, &saved);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].ssid, "HomeFiber-5G");
        assert!(list[0].active);
        assert_eq!(list[0].security, "WPA3");
        assert_eq!(list[1].ssid, "Cafe:Guest");
        assert!(!list[1].saved);
    }

    #[test]
    fn parses_pactl_nodes_and_bt_codecs_json() {
        let sources_json = r#"[
            {"name":"alsa_input.pci.Mic1","description":"Digital Microphone","monitor_source":"","mute":false,"volume":{"front-left":{"value_percent":"33%"}},"ports":[{"name":"[In] Mic1","availability":"availability unknown"}]},
            {"name":"alsa_input.pci.Headset","description":"Headset Mono Microphone","monitor_source":"","mute":false,"volume":{"front-left":{"value_percent":"100%"}},"ports":[{"name":"[In] Headset","availability":"not available"}]},
            {"name":"alsa_output.pci.monitor","description":"Monitor of Built-in","monitor_of_sink":"alsa_output.pci","mute":false,"volume":{"front-left":{"value_percent":"100%"}}}
        ]"#;
        let sources = parse_pactl_nodes_json(sources_json, "alsa_input.pci.Mic1", true);
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].description, "Digital Microphone");
        assert_eq!(sources[0].volume_pct, 33);
        assert!(sources[0].is_default);

        let sinks_json = r#"[
            {"name":"alsa_output.usb","description":"USB DAC","mute":false,"volume":{"front-left":{"value_percent":"35%"}},"ports":[{"name":"analog","availability":"availability unknown"}]},
            {"name":"alsa_output.hdmi1","description":"HDMI 1","mute":false,"volume":{"front-left":{"value_percent":"100%"}},"ports":[{"name":"[Out] HDMI1","availability":"not available"}]},
            {"name":"alsa_output.speaker","description":"Built-in Speaker","mute":false,"volume":{"front-left":{"value_percent":"52%"}},"ports":[{"name":"[Out] Speaker","availability":"available"}]}
        ]"#;
        let sinks = parse_pactl_nodes_json(sinks_json, "alsa_output.usb", false);
        assert_eq!(sinks.len(), 2);
        assert_eq!(sinks[0].name, "alsa_output.usb");
        assert_eq!(sinks[1].name, "alsa_output.speaker");

        let cards_json = r#"[{
            "name":"bluez_card.AA_BB",
            "active_profile":"a2dp-sink-ldac",
            "profiles":{
                "off":{"available":true},
                "a2dp-sink-ldac":{"available":true},
                "a2dp-sink-aac":{"available":true},
                "headset-head-unit-msbc":{"available":true}
            }
        }]"#;
        let codecs = parse_pactl_bt_codecs_json(cards_json);
        assert_eq!(codecs.len(), 3);
        assert_eq!(codecs[0].label, "LDAC");
        assert!(codecs[0].active);
    }

    #[test]
    fn parses_bluetoothctl_device_info_with_battery() {
        let info = "Device AC:80:0A:11:22:33\n\
                    \tAlias: WH-1000XM5\n\
                    \tPaired: yes\n\
                    \tTrusted: yes\n\
                    \tConnected: yes\n\
                    \tBattery Percentage: 0x56 (86)\n";
        let dev = parse_bt_device_info("AC:80:0A:11:22:33", "fallback", info);
        assert_eq!(dev.name, "WH-1000XM5");
        assert!(dev.paired && dev.trusted && dev.connected);
        assert_eq!(dev.battery_pct, Some(86));
    }
}
