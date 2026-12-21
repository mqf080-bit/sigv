//! Real system configuration backends for `sigv-settings` v2 (S2):
//! - **Audio**: PipeWire/PulseAudio sink & source enumeration and default switching (`pactl -f json` / `wpctl`)
//! - **Network**: `nmcli` Wi-Fi radio, scanning, passphrase connect, disconnect/forget, Ethernet, and VPNs
//! - **Bluetooth**: native `zbus` BlueZ D-Bus (`GetManagedObjects`, `Adapter1`, `Device1`, `Agent1`) and PipeWire A2DP codecs
//!
//! Every hardware mutation and live host query strictly respects `HardwarePolicy` (`SIGV_ISOLATED` /
//! `SIGV_LIVE_DOMAINS`), returning deterministic mock snapshots when a domain is isolated.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use crate::isolation::{HardwarePolicy, LiveDomain};

/// Upper bound for a generic host query (`nmcli`, `pactl`, ...); rescan calls get the full
/// budget while still guaranteeing the caller eventually regains control.
const CMD_TIMEOUT: Duration = Duration::from_secs(15);

/// BlueZ CLI probes are expected to answer in well under a second. A short budget keeps a
/// wedged single-shot `bluetoothctl` (e.g. `org.bluez` activation failure) from freezing the
/// settings UI for the full generic timeout.
const BT_CMD_TIMEOUT: Duration = Duration::from_secs(4);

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

/// Wait for `child`, killing it once `timeout` elapses. `None` means the deadline was hit (or
/// the child could not be reaped) so callers never block on a stuck hardware CLI.
fn wait_with_deadline(child: &mut Child, timeout: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {}
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

pub(crate) fn run_cmd_stdout_timeout(bin: &str, args: &[&str], timeout: Duration) -> Option<String> {
    let mut child = Command::new(bin)
        .env("LC_ALL", "C")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // Drain the pipe on a worker so a chatty command cannot deadlock on a full stdout buffer
    // while the main thread is watching the deadline.
    let mut stdout = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let status = wait_with_deadline(&mut child, timeout)?;
    let bytes = reader.join().ok()?;
    if !status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn run_cmd_stdout(bin: &str, args: &[&str]) -> Option<String> {
    run_cmd_stdout_timeout(bin, args, CMD_TIMEOUT)
}

pub(crate) fn run_status_timeout(bin: &str, args: &[&str], timeout: Duration) -> bool {
    let Ok(mut child) = Command::new(bin)
        .env("LC_ALL", "C")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    wait_with_deadline(&mut child, timeout).is_some_and(|status| status.success())
}

fn run_cmd_output_timeout(bin: &str, args: &[&str], timeout: Duration) -> Result<Output, String> {
    let mut child = Command::new(bin)
        .env("LC_ALL", "C")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{bin} failed to start: {e}"))?;
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let out_reader = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut s) = stdout {
            let _ = s.read_to_end(&mut buf);
        }
        buf
    });
    let err_reader = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut s) = stderr {
            let _ = s.read_to_end(&mut buf);
        }
        buf
    });
    let Some(status) = wait_with_deadline(&mut child, timeout) else {
        let _ = out_reader.join();
        let _ = err_reader.join();
        return Err(format!("{bin} timed out after {}s", timeout.as_secs()));
    };
    Ok(Output {
        status,
        stdout: out_reader.join().unwrap_or_default(),
        stderr: err_reader.join().unwrap_or_default(),
    })
}

fn binary_in_path(bin: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| dir.join(bin).is_file())
}

fn spawn_detached_reaped(mut cmd: Command) -> bool {
    let Ok(mut child) = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let _ = thread::Builder::new()
        .name("sigv-sys-reaper".into())
        .spawn(move || {
            let _ = child.wait();
        });
    true
}

pub(crate) fn is_valid_bt_mac(mac: &str) -> bool {
    let parts: Vec<&str> = mac.split(':').collect();
    parts.len() == 6
        && parts
            .iter()
            .all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_hexdigit()))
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
    run_status_timeout("pactl", &["--", "set-default-sink", name], CMD_TIMEOUT)
}

pub fn set_default_audio_source(name: &str) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Audio) || name.trim().is_empty() {
        return false;
    }
    run_status_timeout("pactl", &["--", "set-default-source", name], CMD_TIMEOUT)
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
    run_status_timeout(
        "nmcli",
        &["-w", "10", "--", "radio", "wifi", if enabled { "on" } else { "off" }],
        CMD_TIMEOUT,
    )
}

/// Ephemeral `0600` `nmcli passwd-file` in the user's runtime directory that overwrites
/// its bytes with zeros and unlinks on drop so Wi-Fi PSKs never appear in `/proc/<pid>/cmdline`.
struct TempPasswdFile {
    path: PathBuf,
    len: usize,
}

impl TempPasswdFile {
    /// Resolve a private runtime directory. Never fall back to `/tmp`: a crash could leave the
    /// PSK on a disk-backed filesystem, and the runtime dir is tmpfs + user-private on systemd.
    fn create(key: &str, secret: &str) -> Result<Self, String> {
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| {
                "XDG_RUNTIME_DIR is not set; refusing to write a Wi-Fi PSK to a temporary file"
                    .to_string()
            })?;
        let meta = fs::metadata(&dir).map_err(|err| format!("cannot stat XDG_RUNTIME_DIR: {err}"))?;
        if !meta.is_dir() {
            return Err("XDG_RUNTIME_DIR is not a directory".into());
        }
        if meta.permissions().mode() & 0o077 != 0 {
            return Err("XDG_RUNTIME_DIR is accessible to other users".into());
        }
        Self::create_in_dir(&dir, key, secret)
    }

    fn create_in_dir(dir: &Path, key: &str, secret: &str) -> Result<Self, String> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("sigv-nm-psk-{}-{seq}.tmp", std::process::id()));
        let mut content = format!("{key}:{secret}\n");
        let len = content.len();
        let write_res = (|| -> std::io::Result<()> {
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)?;
            f.write_all(content.as_bytes())?;
            f.flush()?;
            Ok(())
        })();
        // Safe-Rust zeroization of secret copy in memory.
        let mut bytes = std::mem::take(&mut content).into_bytes();
        bytes.fill(0);
        std::hint::black_box(&bytes);
        if let Err(err) = write_res {
            let _ = fs::remove_file(&path);
            return Err(format!("failed to create ephemeral passwd-file: {err}"));
        }
        Ok(Self { path, len })
    }
}

impl Drop for TempPasswdFile {
    fn drop(&mut self) {
        if let Ok(mut f) = fs::OpenOptions::new().write(true).open(&self.path) {
            let zeros = vec![0u8; self.len.max(64)];
            let _ = f.write_all(&zeros);
            let _ = f.flush();
        }
        let _ = fs::remove_file(&self.path);
    }
}

/// Connect to a Wi-Fi SSID via NetworkManager's system D-Bus (`AddAndActivateConnection`),
/// keeping the passphrase strictly off process argv/env/disk and auto-selecting WPA3-SAE vs
/// WPA2-PSK from the scanned AP's RSN flags.
fn connect_wifi_dbus(ssid: &str, password: Option<&str>) -> Result<String, String> {
    const NM_DEST: &str = "org.freedesktop.NetworkManager";
    const NM_PATH: &str = "/org/freedesktop/NetworkManager";
    const NM_IFACE: &str = "org.freedesktop.NetworkManager";
    const NM_DEV_IFACE: &str = "org.freedesktop.NetworkManager.Device";
    const NM_WIFI_IFACE: &str = "org.freedesktop.NetworkManager.Device.Wireless";
    const NM_AP_IFACE: &str = "org.freedesktop.NetworkManager.AccessPoint";
    const NM_DEVICE_TYPE_WIFI: u32 = 2;
    const NM_AP_SEC_KEY_MGMT_PSK: u32 = 0x100;
    const NM_AP_SEC_KEY_MGMT_SAE: u32 = 0x400;

    futures_lite::future::block_on(async move {
        let conn = zbus::Connection::system()
            .await
            .map_err(|e| format!("system D-Bus unavailable: {e}"))?;

        let devices_reply = conn
            .call_method(Some(NM_DEST), NM_PATH, Some(NM_IFACE), "GetDevices", &())
            .await
            .map_err(|e| format!("NetworkManager GetDevices failed: {e}"))?;
        let devices: Vec<OwnedObjectPath> = devices_reply
            .body()
            .deserialize()
            .map_err(|e| format!("NetworkManager devices decode failed: {e}"))?;

        let mut wifi_dev: Option<OwnedObjectPath> = None;
        for dev in devices {
            if let Ok(reply) = conn
                .call_method(
                    Some(NM_DEST),
                    dev.as_str(),
                    Some("org.freedesktop.DBus.Properties"),
                    "Get",
                    &(NM_DEV_IFACE, "DeviceType"),
                )
                .await
                && let Ok(val) = reply.body().deserialize::<OwnedValue>()
                && u32::try_from(val).ok() == Some(NM_DEVICE_TYPE_WIFI)
            {
                wifi_dev = Some(dev);
                break;
            }
        }
        let Some(dev_path) = wifi_dev else {
            return Err("No Wi-Fi device found".into());
        };

        // Locate the strongest matching AccessPoint for `ssid` to read its RSN/WPA key-mgmt flags.
        let mut best_ap: Option<(u8, OwnedObjectPath, u32)> = None;
        if let Ok(reply) = conn
            .call_method(
                Some(NM_DEST),
                dev_path.as_str(),
                Some(NM_WIFI_IFACE),
                "GetAllAccessPoints",
                &(),
            )
            .await
            && let Ok(aps) = reply.body().deserialize::<Vec<OwnedObjectPath>>()
        {
            let target_bytes = ssid.as_bytes();
            for ap in aps {
                let Ok(props_reply) = conn
                    .call_method(
                        Some(NM_DEST),
                        ap.as_str(),
                        Some("org.freedesktop.DBus.Properties"),
                        "GetAll",
                        &(NM_AP_IFACE,),
                    )
                    .await
                else {
                    continue;
                };
                let Ok(props) = props_reply
                    .body()
                    .deserialize::<HashMap<String, OwnedValue>>()
                else {
                    continue;
                };
                let ap_ssid = props
                    .get("Ssid")
                    .and_then(|v| Vec::<u8>::try_from(v.clone()).ok())
                    .unwrap_or_default();
                if ap_ssid.as_slice() != target_bytes {
                    continue;
                }
                let strength = props
                    .get("Strength")
                    .and_then(|v| u8::try_from(v.clone()).ok())
                    .unwrap_or(0);
                let rsn_flags = props
                    .get("RsnFlags")
                    .and_then(|v| u32::try_from(v.clone()).ok())
                    .unwrap_or(0);
                if best_ap.as_ref().is_none_or(|(best_s, _, _)| strength >= *best_s) {
                    best_ap = Some((strength, ap, rsn_flags));
                }
            }
        }

        let (ap_path_str, rsn_flags) = match &best_ap {
            Some((_, p, rsn)) => (p.as_str(), *rsn),
            None => ("/", 0),
        };
        let specific_object = zbus::zvariant::ObjectPath::try_from(ap_path_str)
            .map_err(|e| format!("invalid AP path: {e}"))?;

        let mut settings: HashMap<&str, HashMap<&str, Value<'_>>> = HashMap::new();
        let mut conn_sec: HashMap<&str, Value<'_>> = HashMap::new();
        conn_sec.insert("id", Value::from(ssid));
        conn_sec.insert("type", Value::from("802-11-wireless"));
        settings.insert("connection", conn_sec);

        let mut wifi_sec: HashMap<&str, Value<'_>> = HashMap::new();
        wifi_sec.insert("ssid", Value::from(ssid.as_bytes().to_vec()));
        wifi_sec.insert("mode", Value::from("infrastructure"));
        settings.insert("802-11-wireless", wifi_sec);

        if let Some(pw) = password.filter(|s| !s.is_empty()) {
            let key_mgmt = if (rsn_flags & NM_AP_SEC_KEY_MGMT_SAE) != 0
                && (rsn_flags & NM_AP_SEC_KEY_MGMT_PSK) == 0
            {
                "sae"
            } else {
                "wpa-psk"
            };
            let mut wsec: HashMap<&str, Value<'_>> = HashMap::new();
            wsec.insert("key-mgmt", Value::from(key_mgmt));
            wsec.insert("psk", Value::from(pw));
            settings.insert("802-11-wireless-security", wsec);
        }

        let dev_obj = zbus::zvariant::ObjectPath::try_from(dev_path.as_str())
            .map_err(|e| format!("invalid device path: {e}"))?;
        conn.call_method(
            Some(NM_DEST),
            NM_PATH,
            Some(NM_IFACE),
            "AddAndActivateConnection",
            &(settings, dev_obj, specific_object),
        )
        .await
        .map_err(|e| format!("Failed to connect to {ssid}: {e}"))?;

        Ok(format!("Connected to {ssid}"))
    })
}

pub fn connect_wifi_network(ssid: &str, password: Option<&str>) -> Result<String, String> {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Net) {
        return Ok(format!("Mock connected to {ssid} (isolated)"));
    }
    if ssid.is_empty() || ssid.contains('\0') {
        return Err("Invalid Wi-Fi SSID".into());
    }

    // When a password is supplied (or SSID starts with `-`), use NetworkManager D-Bus first
    // so plaintext PSKs never appear in `/proc/<pid>/cmdline` and leading dashes cannot be
    // parsed as CLI flags.
    if let Some(pw) = password.filter(|s| !s.is_empty()) {
        if pw.contains('\n') || pw.contains('\r') || pw.contains('\0') {
            return Err("Invalid Wi-Fi password characters".into());
        }
        match connect_wifi_dbus(ssid, Some(pw)) {
            Ok(msg) => return Ok(msg),
            Err(dbus_err) => {
                // Fallback for an existing saved profile using a 0600 ephemeral `passwd-file`
                // (still never passing the PSK on argv).
                let Ok(pw_file) = TempPasswdFile::create("802-11-wireless-security.psk", pw) else {
                    return Err(dbus_err);
                };
                let pw_path = pw_file.path.to_string_lossy().into_owned();
                let out = run_cmd_output_timeout(
                    "nmcli",
                    &["-w", "20", "--", "connection", "up", "id", ssid, "passwd-file", &pw_path],
                    Duration::from_secs(25),
                );
                drop(pw_file);
                if let Ok(out) = out
                    && out.status.success()
                {
                    return Ok(format!("Connected to {ssid}"));
                }
                return Err(dbus_err);
            }
        }
    }

    if ssid.starts_with('-') {
        return connect_wifi_dbus(ssid, None);
    }

    let out = run_cmd_output_timeout(
        "nmcli",
        &["-w", "20", "--", "device", "wifi", "connect", ssid],
        Duration::from_secs(25),
    )?;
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
    if !HardwarePolicy::from_env().is_live(LiveDomain::Net) || ssid.is_empty() {
        return false;
    }
    run_status_timeout(
        "nmcli",
        &["-w", "15", "--", "connection", "down", "id", ssid],
        CMD_TIMEOUT,
    )
}

pub fn forget_wifi_network(ssid: &str) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Net) || ssid.is_empty() {
        return false;
    }
    run_status_timeout(
        "nmcli",
        &["-w", "15", "--", "connection", "delete", "id", ssid],
        CMD_TIMEOUT,
    )
}

pub fn toggle_vpn_connection(name: &str, activate: bool) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Net) || name.is_empty() {
        return false;
    }
    let verb = if activate { "up" } else { "down" };
    run_status_timeout(
        "nmcli",
        &["-w", "20", "--", "connection", verb, "id", name],
        Duration::from_secs(25),
    )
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

/* ---------------------------------------------------------------- Bluetooth (native BlueZ D-Bus + pactl) */

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BtDevice {
    pub mac: String,
    pub name: String,
    pub paired: bool,
    pub trusted: bool,
    pub connected: bool,
    pub battery_pct: Option<u8>,
    /// Bluetooth Class of Device (`org.bluez.Device1.Class`), used by the settings UI
    /// to label headphones/keyboards/wearables instead of showing bare MAC addresses.
    pub class: Option<u32>,
    /// Freedesktop / BlueZ icon hint (`org.bluez.Device1.Icon` or decoded BLE GAP `Appearance`),
    /// so BLE-only HID mice/keyboards without Classic `Class` are still accurately labeled.
    #[serde(default)]
    pub icon: Option<String>,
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
    /// `false` when `bluetoothctl` could not reach `org.bluez` (daemon down / activation
    /// broken). The UI uses this to explain the failure instead of pretending the radio is off.
    pub daemon_reachable: bool,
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
                class: Some(0x0024_0404),
                icon: Some("audio-headphones".into()),
            },
            BtDevice {
                mac: "E4:5F:01:AA:BB:CC".into(),
                name: "MX Master 3S".into(),
                paired: true,
                trusted: true,
                connected: false,
                battery_pct: None,
                class: Some(0x0000_0580),
                icon: Some("input-mouse".into()),
            },
            BtDevice {
                mac: "3C:22:FB:99:88:77".into(),
                name: "AirPods Pro".into(),
                paired: false,
                trusted: false,
                connected: false,
                battery_pct: None,
                class: Some(0x0024_0404),
                icon: Some("audio-headset".into()),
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
        daemon_reachable: true,
    }
}

/// Query BlueZ adapter state, paired/discovered devices (single `GetManagedObjects()` RPC),
/// and active PipeWire Bluetooth codec profiles.
pub fn query_bluetooth_state() -> BluetoothState {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Bt) {
        return mock_bluetooth_state();
    }

    let snap = crate::bluez::query_bluez_snapshot();

    let codec_profiles = if HardwarePolicy::from_env().is_live(LiveDomain::Audio) {
        run_cmd_stdout_timeout("pactl", &["-f", "json", "list", "cards"], BT_CMD_TIMEOUT)
            .map(|raw| parse_pactl_bt_codecs_json(&raw))
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    BluetoothState {
        powered: snap.powered,
        discoverable: snap.discoverable,
        scanning: snap.scanning,
        devices: snap.devices,
        codec_profiles,
        live: true,
        daemon_reachable: snap.daemon_reachable,
    }
}

pub fn set_bt_powered(on: bool) -> bool {
    crate::bluez::set_adapter_powered(on)
}

pub fn set_bt_discoverable(on: bool) -> bool {
    crate::bluez::set_adapter_discoverable(on)
}

pub fn bt_scan_burst_secs(secs: u32) -> bool {
    crate::bluez::run_discovery_burst(secs)
}

pub fn bt_device_action(mac: &str, action: &str) -> bool {
    crate::bluez::run_device_action(mac, action)
}

pub fn set_bt_card_profile(card_name: &str, profile_id: &str) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Bt)
        || card_name.is_empty()
        || profile_id.is_empty()
    {
        return false;
    }
    run_status_timeout(
        "pactl",
        &["--", "set-card-profile", card_name, profile_id],
        Duration::from_secs(8),
    )
}

/// BlueZ falls back to the address (or a dashed variant) when a device advertises no name,
/// which turns a room full of BLE beacons into a wall of MAC addresses. The settings UI
/// hides these by default and labels them explicitly when revealed.
pub fn bt_device_is_unnamed(dev: &BtDevice) -> bool {
    let name = dev.name.trim();
    if name.is_empty() {
        return true;
    }
    let norm = |raw: &str| -> String {
        raw.chars()
            .filter(|c| c.is_ascii_hexdigit())
            .map(|c| c.to_ascii_lowercase())
            .collect()
    };
    let name_key = norm(name);
    !name_key.is_empty() && name_key == norm(&dev.mac)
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

/* ---------------------------------------------------------------- Power & Battery (PowerProfiles D-Bus + powerprofilesctl fallback + sysfs) */

/// Well-known D-Bus `(destination, object_path, interface)` triples for power profiles,
/// preferring the current `UPower` name (served by `power-profiles-daemon` and `tuned-ppd`)
/// with fallback to the legacy `net.hadess` name.
pub(crate) const POWER_PROFILE_ENDPOINTS: &[(&str, &str, &str)] = &[
    (
        "org.freedesktop.UPower.PowerProfiles",
        "/org/freedesktop/UPower/PowerProfiles",
        "org.freedesktop.UPower.PowerProfiles",
    ),
    (
        "net.hadess.PowerProfiles",
        "/net/hadess/PowerProfiles",
        "net.hadess.PowerProfiles",
    ),
];

const POWER_DBUS_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PowerSysState {
    pub active_profile: String,
    pub available_profiles: Vec<String>,
    pub battery_name: Option<String>,
    pub battery_pct: Option<u32>,
    pub battery_status: String,
    pub charge_threshold_path: Option<String>,
    pub charge_threshold_pct: Option<u32>,
    pub live: bool,
}

/// Deterministic mock Power & Battery snapshot for isolated sandboxes and tests.
pub fn mock_power_state() -> PowerSysState {
    PowerSysState {
        active_profile: "balanced".into(),
        available_profiles: vec![
            "power-saver".into(),
            "balanced".into(),
            "performance".into(),
        ],
        battery_name: Some("BAT0".into()),
        battery_pct: Some(79),
        battery_status: "Not charging".into(),
        charge_threshold_path: Some("/sys/class/power_supply/BAT0/charge_control_end_threshold".into()),
        charge_threshold_pct: Some(80),
        live: false,
    }
}

/// Query active power profile (D-Bus `PowerProfiles` with `powerprofilesctl` fallback) and
/// sysfs battery charge conservation limit.
pub fn query_power_state() -> PowerSysState {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Power) {
        return mock_power_state();
    }

    let (dbus_active, dbus_available) = query_power_profiles_dbus();

    let active_profile = dbus_active
        .or_else(|| {
            run_cmd_stdout_timeout("powerprofilesctl", &["get"], POWER_DBUS_TIMEOUT)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "balanced".into());

    let available_profiles = if !dbus_available.is_empty() {
        dbus_available
    } else {
        run_cmd_stdout_timeout("powerprofilesctl", &["list"], POWER_DBUS_TIMEOUT)
            .map(|raw| parse_powerprofilesctl_list(&raw))
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| {
                vec![
                    "power-saver".into(),
                    "balanced".into(),
                    "performance".into(),
                ]
            })
    };

    let (battery_name, battery_pct, battery_status, charge_threshold_path, charge_threshold_pct) =
        inspect_sysfs_battery();

    PowerSysState {
        active_profile,
        available_profiles,
        battery_name,
        battery_pct,
        battery_status,
        charge_threshold_path,
        charge_threshold_pct,
        live: true,
    }
}

/// Set the system power profile via D-Bus `PowerProfiles` first, falling back to `powerprofilesctl`.
pub fn set_power_profile_sys(profile: &str) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Power) {
        return false;
    }
    if !matches!(profile, "power-saver" | "balanced" | "performance") {
        return false;
    }
    if set_power_profile_dbus(profile) {
        return true;
    }
    set_power_profile_cli_fallback(profile)
}

pub(crate) fn set_power_profile_cli_fallback(profile: &str) -> bool {
    if !matches!(profile, "power-saver" | "balanced" | "performance") {
        return false;
    }
    run_status_timeout("powerprofilesctl", &["set", profile], CMD_TIMEOUT)
}

fn query_power_profiles_dbus() -> (Option<String>, Vec<String>) {
    futures_lite::future::block_on(async {
        let Ok(builder) = zbus::connection::Builder::system() else {
            return (None, Vec::new());
        };
        let Ok(conn) = builder.method_timeout(POWER_DBUS_TIMEOUT).build().await else {
            return (None, Vec::new());
        };
        query_power_profiles_dbus_on_endpoints(&conn, POWER_PROFILE_ENDPOINTS).await
    })
}

fn set_power_profile_dbus(profile: &str) -> bool {
    futures_lite::future::block_on(async {
        let Ok(builder) = zbus::connection::Builder::system() else {
            return false;
        };
        let Ok(conn) = builder.method_timeout(POWER_DBUS_TIMEOUT).build().await else {
            return false;
        };
        set_power_profile_dbus_on_endpoints(&conn, POWER_PROFILE_ENDPOINTS, profile).await
    })
}

async fn query_power_profiles_dbus_on_endpoints(
    conn: &zbus::Connection,
    endpoints: &[(&str, &str, &str)],
) -> (Option<String>, Vec<String>) {
    let mut active: Option<String> = None;
    let mut available: Vec<String> = Vec::new();
    for &(dest, path, iface) in endpoints {
        if active.is_none()
            && let Ok(reply) = conn
                .call_method(
                    Some(dest),
                    path,
                    Some("org.freedesktop.DBus.Properties"),
                    "Get",
                    &(iface, "ActiveProfile"),
                )
                .await
            && let Ok(val) = reply.body().deserialize::<OwnedValue>()
            && let Ok(s) = String::try_from(val)
        {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                active = Some(trimmed.to_string());
            }
        }
        if available.is_empty()
            && let Ok(reply) = conn
                .call_method(
                    Some(dest),
                    path,
                    Some("org.freedesktop.DBus.Properties"),
                    "Get",
                    &(iface, "Profiles"),
                )
                .await
            && let Ok(val) = reply.body().deserialize::<OwnedValue>()
        {
            available = parse_dbus_power_profiles(val);
        }
        if active.is_some() && !available.is_empty() {
            break;
        }
    }
    (active, available)
}

async fn set_power_profile_dbus_on_endpoints(
    conn: &zbus::Connection,
    endpoints: &[(&str, &str, &str)],
    profile: &str,
) -> bool {
    for &(dest, path, iface) in endpoints {
        if conn
            .call_method(
                Some(dest),
                path,
                Some("org.freedesktop.DBus.Properties"),
                "Set",
                &(iface, "ActiveProfile", Value::from(profile)),
            )
            .await
            .is_ok()
        {
            return true;
        }
    }
    false
}

fn parse_dbus_power_profiles(val: OwnedValue) -> Vec<String> {
    let Ok(entries) = Vec::<HashMap<String, OwnedValue>>::try_from(val) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries {
        if let Some(prof_val) = entry.get("Profile")
            && let Ok(name) = String::try_from(prof_val.clone())
            && matches!(name.as_str(), "power-saver" | "balanced" | "performance")
            && !out.iter().any(|p| p == &name)
        {
            out.push(name);
        }
    }
    out
}

/// Validate that `path` is a strict, non-traversing sysfs battery charge-threshold file.
pub(crate) fn validate_battery_threshold_path(path: &str) -> Result<std::path::PathBuf, String> {
    use std::path::{Component, Path};

    let p = Path::new(path);
    if !p.is_absolute()
        || !path.starts_with("/sys/class/power_supply/")
        || p.components().any(|c| matches!(c, Component::ParentDir))
    {
        return Err("Invalid sysfs battery threshold path".into());
    }
    let file_name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if !matches!(
        file_name,
        "charge_control_end_threshold" | "charge_stop_threshold"
    ) {
        return Err("Invalid sysfs battery threshold filename".into());
    }
    let parent = p
        .parent()
        .ok_or_else(|| "Invalid sysfs battery threshold parent".to_string())?;
    let grand = parent
        .parent()
        .ok_or_else(|| "Invalid sysfs battery threshold hierarchy".to_string())?;
    if grand != Path::new("/sys/class/power_supply") {
        return Err("Invalid sysfs battery threshold depth".into());
    }
    let canonical = fs::canonicalize(p).map_err(|_| "Battery threshold path not found".to_string())?;
    if !canonical.starts_with("/sys/devices/") && !canonical.starts_with("/sys/class/power_supply/") {
        return Err("Sysfs battery threshold escapes /sys".into());
    }
    let canon_name = canonical.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if canon_name != file_name {
        return Err("Sysfs battery threshold target mismatch".into());
    }
    Ok(canonical)
}

/// Write a battery charge end threshold (`60..=100`) to sysfs (direct write, then `pkexec` fallback).
pub fn set_battery_charge_threshold(path: &str, pct: u32) -> Result<String, String> {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Power)
        || std::env::var_os("SIGV_ISOLATED").as_deref() == Some(std::ffi::OsStr::new("1"))
    {
        return Ok(format!("Battery charge limit set to {pct}% (isolated mock)"));
    }
    let canonical = validate_battery_threshold_path(path)?;
    let canon_str = canonical
        .to_str()
        .ok_or_else(|| "Non-UTF-8 sysfs battery threshold path".to_string())?;
    let val = pct.clamp(60, 100).to_string();
    if fs::write(&canonical, format!("{val}\n")).is_ok() {
        return Ok(format!("Applied hardware charge limit {val}%"));
    }
    let mut child = Command::new("pkexec")
        .env("LC_ALL", "C")
        .args(["tee", "--", canon_str])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("pkexec unavailable: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        let _ = writeln!(stdin, "{val}");
    }
    let mut stderr = child.stderr.take();
    let err_reader = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut s) = stderr {
            let _ = s.read_to_end(&mut buf);
        }
        buf
    });
    let Some(status) = wait_with_deadline(&mut child, Duration::from_secs(60)) else {
        return Err("Charge threshold authentication timed out".into());
    };
    let stderr_bytes = err_reader.join().unwrap_or_default();
    if status.success() {
        Ok(format!("Applied hardware charge limit {val}%"))
    } else {
        let err = String::from_utf8_lossy(&stderr_bytes).trim().to_string();
        Err(if err.is_empty() {
            "Charge threshold update cancelled or denied".into()
        } else {
            err
        })
    }
}

fn parse_powerprofilesctl_list(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim().trim_start_matches('*').trim();
        if let Some(name) = trimmed.strip_suffix(':')
            && matches!(name, "power-saver" | "balanced" | "performance")
            && !out.iter().any(|p| p == name)
        {
            out.push(name.to_string());
        }
    }
    out
}

fn inspect_sysfs_battery() -> (Option<String>, Option<u32>, String, Option<String>, Option<u32>) {
    let dir = Path::new("/sys/class/power_supply");
    let Ok(entries) = fs::read_dir(dir) else {
        return (None, None, "AC / No Battery".into(), None, None);
    };
    let mut names: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    names.sort();
    for p in names {
        let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !fname.starts_with("BAT") {
            continue;
        }
        let pct = fs::read_to_string(p.join("capacity"))
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .map(|v| v.min(100));
        let status = fs::read_to_string(p.join("status"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Unknown".into());
        let thresh_file = [
            "charge_control_end_threshold",
            "charge_stop_threshold",
        ]
        .iter()
        .map(|f| p.join(f))
        .find(|cand| cand.exists());
        let thresh_pct = thresh_file
            .as_ref()
            .and_then(|tf| fs::read_to_string(tf).ok())
            .and_then(|s| s.trim().parse::<u32>().ok());
        return (
            Some(fname.to_string()),
            pct,
            status,
            thresh_file.map(|tf| tf.to_string_lossy().into_owned()),
            thresh_pct,
        );
    }
    (None, None, "AC / No Battery".into(), None, None)
}

/* ---------------------------------------------------------------- Input & Fcitx5 IME */

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InputSysState {
    pub fcitx5_running: bool,
    pub fcitx5_state: u8, // 0 = stopped, 1 = inactive (EN), 2 = active (IME)
    pub fcitx5_im_name: String,
    pub configtool_available: bool,
    pub live: bool,
}

pub fn mock_input_state() -> InputSysState {
    InputSysState {
        fcitx5_running: true,
        fcitx5_state: 1,
        fcitx5_im_name: "keyboard-us".into(),
        configtool_available: true,
        live: false,
    }
}

pub fn query_input_state() -> InputSysState {
    let isolated = std::env::var("SIGV_ISOLATED").as_deref() == Ok("1");
    if isolated {
        return mock_input_state();
    }
    let state_num = run_cmd_stdout("fcitx5-remote", &[])
        .and_then(|s| s.trim().parse::<u8>().ok())
        .unwrap_or(0);
    let running = state_num > 0;
    let im_name = if running {
        run_cmd_stdout("fcitx5-remote", &["-n"])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "fcitx5".into())
    } else {
        "Not Running".into()
    };
    let configtool_available = binary_in_path("fcitx5-configtool");

    InputSysState {
        fcitx5_running: running,
        fcitx5_state: state_num,
        fcitx5_im_name: im_name,
        configtool_available,
        live: true,
    }
}

pub fn toggle_fcitx5_im() -> bool {
    if std::env::var("SIGV_ISOLATED").as_deref() == Ok("1") {
        return false;
    }
    run_status_timeout("fcitx5-remote", &["-t"], BT_CMD_TIMEOUT)
}

pub fn launch_fcitx5_configtool() -> bool {
    spawn_detached_reaped(Command::new("fcitx5-configtool"))
}

/* ---------------------------------------------------------------- Default Apps (xdg-mime + xdg-terminals) */

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopAppEntry {
    pub desktop_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultAppSlot {
    pub key: &'static str,
    pub label: &'static str,
    pub mime: &'static str,
    pub extra_mimes: &'static [&'static str],
    pub is_terminal: bool,
    pub current_id: String,
    pub current_name: String,
    pub candidates: Vec<DesktopAppEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DefaultAppsState {
    pub slots: Vec<DefaultAppSlot>,
    pub live: bool,
    pub writable: bool,
}

struct DefaultAppSpec {
    key: &'static str,
    label: &'static str,
    mime: &'static str,
    extra_mimes: &'static [&'static str],
    is_terminal: bool,
}

const DEFAULT_APP_SPECS: [DefaultAppSpec; 10] = [
    DefaultAppSpec {
        key: "browser",
        label: "Web Browser",
        mime: "x-scheme-handler/https",
        extra_mimes: &["x-scheme-handler/http", "text/html"],
        is_terminal: false,
    },
    DefaultAppSpec {
        key: "terminal",
        label: "Terminal Emulator",
        mime: "xdg-terminals.list",
        extra_mimes: &[],
        is_terminal: true,
    },
    DefaultAppSpec {
        key: "files",
        label: "File Manager",
        mime: "inode/directory",
        extra_mimes: &[],
        is_terminal: false,
    },
    DefaultAppSpec {
        key: "editor",
        label: "Text & Code Editor",
        mime: "text/plain",
        extra_mimes: &[],
        is_terminal: false,
    },
    DefaultAppSpec {
        key: "image",
        label: "Image Viewer",
        mime: "image/png",
        extra_mimes: &["image/jpeg", "image/webp"],
        is_terminal: false,
    },
    DefaultAppSpec {
        key: "audio",
        label: "Audio Player",
        mime: "audio/mpeg",
        extra_mimes: &["audio/flac", "audio/ogg"],
        is_terminal: false,
    },
    DefaultAppSpec {
        key: "video",
        label: "Video Player",
        mime: "video/mp4",
        extra_mimes: &["video/x-matroska", "video/webm"],
        is_terminal: false,
    },
    DefaultAppSpec {
        key: "pdf",
        label: "PDF / Document Reader",
        mime: "application/pdf",
        extra_mimes: &[],
        is_terminal: false,
    },
    DefaultAppSpec {
        key: "archive",
        label: "Archive Manager",
        mime: "application/zip",
        extra_mimes: &["application/x-tar", "application/gzip"],
        is_terminal: false,
    },
    DefaultAppSpec {
        key: "mail",
        label: "Email Client",
        mime: "x-scheme-handler/mailto",
        extra_mimes: &[],
        is_terminal: false,
    },
];

pub fn mock_default_apps() -> DefaultAppsState {
    let mk = |id: &str, name: &str| DesktopAppEntry {
        desktop_id: id.into(),
        name: name.into(),
    };
    DefaultAppsState {
        slots: vec![
            DefaultAppSlot {
                key: "browser",
                label: "Web Browser",
                mime: "x-scheme-handler/https",
                extra_mimes: &["x-scheme-handler/http", "text/html"],
                is_terminal: false,
                current_id: "firefox.desktop".into(),
                current_name: "Firefox".into(),
                candidates: vec![
                    mk("firefox.desktop", "Firefox"),
                    mk("chromium.desktop", "Chromium"),
                ],
            },
            DefaultAppSlot {
                key: "terminal",
                label: "Terminal Emulator",
                mime: "xdg-terminals.list",
                extra_mimes: &[],
                is_terminal: true,
                current_id: "kitty.desktop".into(),
                current_name: "kitty".into(),
                candidates: vec![
                    mk("kitty.desktop", "kitty"),
                    mk("foot.desktop", "Foot"),
                    mk("org.kde.konsole.desktop", "Konsole"),
                ],
            },
            DefaultAppSlot {
                key: "files",
                label: "File Manager",
                mime: "inode/directory",
                extra_mimes: &[],
                is_terminal: false,
                current_id: "org.kde.dolphin.desktop".into(),
                current_name: "Dolphin".into(),
                candidates: vec![
                    mk("org.kde.dolphin.desktop", "Dolphin"),
                    mk("thunar.desktop", "Thunar"),
                ],
            },
            DefaultAppSlot {
                key: "editor",
                label: "Text & Code Editor",
                mime: "text/plain",
                extra_mimes: &[],
                is_terminal: false,
                current_id: "org.kde.kate.desktop".into(),
                current_name: "Kate".into(),
                candidates: vec![
                    mk("org.kde.kate.desktop", "Kate"),
                    mk("code.desktop", "Visual Studio Code"),
                ],
            },
            DefaultAppSlot {
                key: "image",
                label: "Image Viewer",
                mime: "image/png",
                extra_mimes: &["image/jpeg", "image/webp"],
                is_terminal: false,
                current_id: "org.kde.gwenview.desktop".into(),
                current_name: "Gwenview".into(),
                candidates: vec![
                    mk("org.kde.gwenview.desktop", "Gwenview"),
                    mk("imv.desktop", "imv"),
                ],
            },
            DefaultAppSlot {
                key: "audio",
                label: "Audio Player",
                mime: "audio/mpeg",
                extra_mimes: &["audio/flac", "audio/ogg"],
                is_terminal: false,
                current_id: "org.kde.elisa.desktop".into(),
                current_name: "Elisa".into(),
                candidates: vec![
                    mk("org.kde.elisa.desktop", "Elisa"),
                    mk("mpv.desktop", "mpv"),
                ],
            },
            DefaultAppSlot {
                key: "video",
                label: "Video Player",
                mime: "video/mp4",
                extra_mimes: &["video/x-matroska", "video/webm"],
                is_terminal: false,
                current_id: "mpv.desktop".into(),
                current_name: "mpv".into(),
                candidates: vec![
                    mk("mpv.desktop", "mpv"),
                    mk("vlc.desktop", "VLC Media Player"),
                ],
            },
            DefaultAppSlot {
                key: "pdf",
                label: "PDF / Document Reader",
                mime: "application/pdf",
                extra_mimes: &[],
                is_terminal: false,
                current_id: "org.kde.okular.desktop".into(),
                current_name: "Okular".into(),
                candidates: vec![
                    mk("org.kde.okular.desktop", "Okular"),
                    mk("firefox.desktop", "Firefox"),
                ],
            },
            DefaultAppSlot {
                key: "archive",
                label: "Archive Manager",
                mime: "application/zip",
                extra_mimes: &["application/x-tar", "application/gzip"],
                is_terminal: false,
                current_id: "org.kde.ark.desktop".into(),
                current_name: "Ark".into(),
                candidates: vec![mk("org.kde.ark.desktop", "Ark")],
            },
            DefaultAppSlot {
                key: "mail",
                label: "Email Client",
                mime: "x-scheme-handler/mailto",
                extra_mimes: &[],
                is_terminal: false,
                current_id: String::new(),
                current_name: "Unset".into(),
                candidates: vec![mk("thunderbird.desktop", "Thunderbird")],
            },
        ],
        live: false,
        writable: false,
    }
}

struct ParsedDesktopInfo {
    id: String,
    name: String,
    mimes: Vec<String>,
    is_terminal: bool,
}

fn xdg_terminals_list_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("xdg-terminals.list"));
    }
    let home = std::env::var("HOME").ok()?;
    Some(PathBuf::from(home).join(".config/xdg-terminals.list"))
}

fn read_default_terminal_id() -> String {
    let paths: Vec<PathBuf> = [
        xdg_terminals_list_path(),
        std::env::var("HOME")
            .ok()
            .map(|h| PathBuf::from(h).join(".config/xdg-terminals.list")),
    ]
    .into_iter()
    .flatten()
    .collect();
    for p in paths {
        if let Ok(raw) = fs::read_to_string(p) {
            for line in raw.lines() {
                let t = line.trim();
                if !t.is_empty() && !t.starts_with('#') {
                    return t.to_string();
                }
            }
        }
    }
    String::new()
}

/// Query real installed `.desktop` handlers and current `xdg-mime` / `xdg-terminals.list` defaults.
/// Discovery is 100% read-only so real installed apps are visible even inside nested dev sandboxes;
/// mutations are guarded by `writable` when `SIGV_ISOLATED=1`.
pub fn query_default_apps() -> DefaultAppsState {
    let isolated = std::env::var("SIGV_ISOLATED").as_deref() == Ok("1");
    let catalog = scan_desktop_catalog();
    if catalog.is_empty() && isolated {
        return mock_default_apps();
    }
    let mut slots = Vec::with_capacity(DEFAULT_APP_SPECS.len());
    for spec in &DEFAULT_APP_SPECS {
        let mut candidates: Vec<DesktopAppEntry> = catalog
            .iter()
            .filter(|entry| {
                if spec.is_terminal {
                    entry.is_terminal
                } else {
                    entry.mimes.iter().any(|m| {
                        m == spec.mime || spec.extra_mimes.iter().any(|ex| ex == m)
                    })
                }
            })
            .map(|entry| DesktopAppEntry {
                desktop_id: entry.id.clone(),
                name: entry.name.clone(),
            })
            .collect();
        candidates.sort_by_key(|a| a.name.to_ascii_lowercase());
        candidates.dedup_by(|a, b| a.desktop_id == b.desktop_id);

        let current_id = if spec.is_terminal {
            let saved = read_default_terminal_id();
            if !saved.is_empty() {
                saved
            } else {
                candidates
                    .first()
                    .map(|c| c.desktop_id.clone())
                    .unwrap_or_default()
            }
        } else {
            run_cmd_stdout("xdg-mime", &["query", "default", spec.mime])
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };

        let current_name = candidates
            .iter()
            .find(|c| c.desktop_id == current_id)
            .map(|c| c.name.clone())
            .or_else(|| {
                catalog
                    .iter()
                    .find(|e| e.id == current_id)
                    .map(|e| e.name.clone())
            })
            .unwrap_or_else(|| {
                if current_id.is_empty() {
                    "Unset".into()
                } else {
                    current_id.trim_end_matches(".desktop").to_string()
                }
            });

        if !current_id.is_empty() && !candidates.iter().any(|c| c.desktop_id == current_id) {
            candidates.insert(
                0,
                DesktopAppEntry {
                    desktop_id: current_id.clone(),
                    name: current_name.clone(),
                },
            );
        }
        candidates.truncate(12);

        slots.push(DefaultAppSlot {
            key: spec.key,
            label: spec.label,
            mime: spec.mime,
            extra_mimes: spec.extra_mimes,
            is_terminal: spec.is_terminal,
            current_id,
            current_name,
            candidates,
        });
    }
    DefaultAppsState {
        slots,
        live: true,
        writable: !isolated,
    }
}

/// Apply a default application across all MIME types in a slot (or `xdg-terminals.list` for Terminal).
pub fn set_default_app_slot(desktop_id: &str, slot: &DefaultAppSlot) -> bool {
    if std::env::var("SIGV_ISOLATED").as_deref() == Ok("1")
        || desktop_id.trim().is_empty()
        || desktop_id.starts_with('-')
    {
        return false;
    }
    if slot.is_terminal {
        let Some(path) = xdg_terminals_list_path() else {
            return false;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        return fs::write(&path, format!("# Managed by SIGV Settings\n{desktop_id}\n")).is_ok();
    }
    let mut ok = run_status_timeout("xdg-mime", &["default", desktop_id, slot.mime], CMD_TIMEOUT);
    for extra in slot.extra_mimes {
        ok &= run_status_timeout("xdg-mime", &["default", desktop_id, extra], CMD_TIMEOUT);
    }
    if ok {
        // Keep Dolphin's KDE Service Cache synchronized with updated MIME defaults.
        let mut cmd = Command::new("kbuildsycoca6");
        cmd.arg("--noincremental")
            .env("LC_ALL", "C")
            .env("XDG_MENU_PREFIX", "plasma-");
        let _ = spawn_detached_reaped(cmd);
    }
    ok
}

fn scan_desktop_catalog() -> Vec<ParsedDesktopInfo> {
    let mut dirs = vec![
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
    ];
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(PathBuf::from(&home).join(".local/share/applications"));
        dirs.push(PathBuf::from(home).join(".local/share/flatpak/exports/share/applications"));
    }
    dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));

    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let Some(id) = path.file_name().and_then(|n| n.to_str()).map(String::from) else {
                continue;
            };
            if !seen.insert(id.clone()) {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            if let Some((name, mimes, is_terminal)) = parse_desktop_entry_info(&raw) {
                out.push(ParsedDesktopInfo {
                    id,
                    name,
                    mimes,
                    is_terminal,
                });
            }
        }
    }
    out
}

fn parse_desktop_entry_info(raw: &str) -> Option<(String, Vec<String>, bool)> {
    let mut in_main = false;
    let mut name: Option<String> = None;
    let mut mimes: Vec<String> = Vec::new();
    let mut is_terminal = false;
    let mut hidden = false;

    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            in_main = t == "[Desktop Entry]";
            continue;
        }
        if !in_main || t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(val) = t.strip_prefix("NoDisplay=") {
            if val.trim().eq_ignore_ascii_case("true") {
                hidden = true;
            }
        } else if let Some(val) = t.strip_prefix("Hidden=") {
            if val.trim().eq_ignore_ascii_case("true") {
                hidden = true;
            }
        } else if name.is_none()
            && let Some(val) = t.strip_prefix("Name=")
        {
            let cleaned = val.trim();
            if !cleaned.is_empty() {
                name = Some(cleaned.to_string());
            }
        } else if let Some(val) = t.strip_prefix("MimeType=") {
            for part in val.split(';') {
                let m = part.trim();
                if !m.is_empty() {
                    mimes.push(m.to_string());
                }
            }
        } else if let Some(val) = t.strip_prefix("Categories=")
            && val.split(';').any(|c| c.trim() == "TerminalEmulator")
        {
            is_terminal = true;
        }
    }

    if hidden || (mimes.is_empty() && !is_terminal) {
        return None;
    }
    Some((name?, mimes, is_terminal))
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
    fn treats_mac_aliases_as_unnamed_but_keeps_real_names() {
        let dashed = BtDevice {
            mac: "4D:46:6C:E3:0D:E4".into(),
            name: "4D-46-6C-E3-0D-E4".into(),
            paired: false,
            trusted: false,
            connected: false,
            battery_pct: None,
            class: None,
            icon: None,
        };
        assert!(bt_device_is_unnamed(&dashed));

        let named = BtDevice {
            name: "LOGI M240".into(),
            ..dashed.clone()
        };
        assert!(!bt_device_is_unnamed(&named));

        let empty = BtDevice {
            name: String::new(),
            ..dashed
        };
        assert!(bt_device_is_unnamed(&empty));
    }

    #[test]
    fn parses_powerprofilesctl_and_desktop_mime_entries() {
        let pplist = "  performance:\n    CpuDriver: intel_pstate\n* balanced:\n    CpuDriver: intel_pstate\n  power-saver:\n";
        let profs = parse_powerprofilesctl_list(pplist);
        assert_eq!(profs, vec!["performance", "balanced", "power-saver"]);

        let desktop = "[Desktop Entry]\nName=Firefox\nExec=firefox %u\nMimeType=text/html;x-scheme-handler/https;application/pdf;\n";
        let (name, mimes, is_term) = parse_desktop_entry_info(desktop).expect("valid desktop entry");
        assert_eq!(name, "Firefox");
        assert!(!is_term);
        assert!(mimes.contains(&"x-scheme-handler/https".to_string()));
        assert!(mimes.contains(&"application/pdf".to_string()));

        let term_desktop = "[Desktop Entry]\nName=kitty\nCategories=System;TerminalEmulator;\n";
        let (tname, _, term_flag) = parse_desktop_entry_info(term_desktop).expect("terminal entry");
        assert_eq!(tname, "kitty");
        assert!(term_flag);

        let hidden = "[Desktop Entry]\nName=Internal\nNoDisplay=true\nMimeType=image/png;\n";
        assert!(parse_desktop_entry_info(hidden).is_none());
    }

    #[test]
    fn power_profiles_dbus_queries_sets_and_falls_back_across_endpoints() {
        struct MockPowerProfiles {
            active: std::sync::Mutex<String>,
        }

        #[zbus::interface(name = "net.hadess.PowerProfiles")]
        impl MockPowerProfiles {
            #[zbus(property)]
            fn active_profile(&self) -> String {
                self.active.lock().unwrap().clone()
            }

            #[zbus(property)]
            fn set_active_profile(&self, value: String) {
                *self.active.lock().unwrap() = value;
            }

            #[zbus(property)]
            fn profiles(&self) -> Vec<HashMap<String, OwnedValue>> {
                ["power-saver", "balanced", "performance", "balanced", "custom"]
                    .into_iter()
                    .map(|p| {
                        let mut m = HashMap::new();
                        m.insert(
                            "Profile".to_string(),
                            OwnedValue::try_from(Value::from(p)).expect("profile value"),
                        );
                        m.insert(
                            "Driver".to_string(),
                            OwnedValue::try_from(Value::from("tuned")).expect("driver value"),
                        );
                        m
                    })
                    .collect()
            }
        }

        let service_name = format!("org.sigv.TestPowerProfiles.p{}", std::process::id());
        let obj_path = "/net/hadess/PowerProfiles";
        let iface_name = "net.hadess.PowerProfiles";

        let server_conn = match futures_lite::future::block_on(async {
            zbus::connection::Builder::session()
                .ok()?
                .name(service_name.as_str())
                .ok()?
                .serve_at(
                    obj_path,
                    MockPowerProfiles {
                        active: std::sync::Mutex::new("balanced".into()),
                    },
                )
                .ok()?
                .build()
                .await
                .ok()
        }) {
            Some(c) => c,
            None => {
                eprintln!("skipping D-Bus PowerProfiles test: session bus unavailable");
                return;
            }
        };

        let client_conn = futures_lite::future::block_on(async {
            zbus::connection::Builder::session()
                .expect("session builder")
                .method_timeout(POWER_DBUS_TIMEOUT)
                .build()
                .await
                .expect("client session connection")
        });

        let endpoints = [
            (
                "org.sigv.MissingPowerProfiles",
                "/org/freedesktop/UPower/PowerProfiles",
                "org.freedesktop.UPower.PowerProfiles",
            ),
            (service_name.as_str(), obj_path, iface_name),
        ];

        let (active, avail) = futures_lite::future::block_on(
            query_power_profiles_dbus_on_endpoints(&client_conn, &endpoints),
        );
        assert_eq!(active.as_deref(), Some("balanced"));
        assert_eq!(avail, vec!["power-saver", "balanced", "performance"]);

        let ok = futures_lite::future::block_on(set_power_profile_dbus_on_endpoints(
            &client_conn,
            &endpoints,
            "performance",
        ));
        assert!(ok, "set should fall back to second endpoint and succeed");

        let (after, _) = futures_lite::future::block_on(query_power_profiles_dbus_on_endpoints(
            &client_conn,
            &endpoints,
        ));
        assert_eq!(after.as_deref(), Some("performance"));
        drop(server_conn);
    }

    #[test]
    fn command_helpers_time_out_instead_of_hanging() {
        let start = Instant::now();
        let out = run_cmd_stdout_timeout("sh", &["-c", "sleep 5"], Duration::from_millis(150));
        assert!(out.is_none(), "hung child must be killed at the deadline");
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "helper returned only after {:?}",
            start.elapsed()
        );

        let ok = run_cmd_stdout_timeout("sh", &["-c", "printf hello"], Duration::from_secs(2));
        assert_eq!(ok.as_deref(), Some("hello"));
    }

    #[test]
    fn battery_threshold_path_validator_blocks_traversal_and_arbitrary_files() {
        assert!(validate_battery_threshold_path("/sys/class/power_supply/../../../etc/passwd").is_err());
        assert!(validate_battery_threshold_path("/sys/class/power_supply/BAT0/status").is_err());
        assert!(validate_battery_threshold_path("/sys/class/power_supply/BAT0/sub/charge_control_end_threshold").is_err());
        assert!(validate_battery_threshold_path("/etc/shadow").is_err());
        assert!(validate_battery_threshold_path("charge_control_end_threshold").is_err());
    }

    #[test]
    fn validates_bt_mac_and_temp_passwd_file_cleans_up() {
        use std::os::unix::fs::PermissionsExt;

        assert!(is_valid_bt_mac("AA:BB:CC:DD:EE:FF"));
        assert!(is_valid_bt_mac("01:23:45:67:89:ab"));
        assert!(!is_valid_bt_mac("--help"));
        assert!(!is_valid_bt_mac("AA:BB:CC:DD:EE"));
        assert!(!is_valid_bt_mac("GG:BB:CC:DD:EE:FF"));

        let dir = std::env::temp_dir().join(format!("sigv-psk-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create test runtime dir");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("chmod test dir");
        let f = TempPasswdFile::create_in_dir(&dir, "802-11-wireless-security.psk", "s3cr3t-pass")
            .expect("create ephemeral passwd file");
        let path = f.path.clone();
        let mode = fs::metadata(&path).expect("stat").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let raw = fs::read_to_string(&path).expect("read");
        assert_eq!(raw, "802-11-wireless-security.psk:s3cr3t-pass\n");
        drop(f);
        assert!(!path.exists(), "ephemeral passwd file must be unlinked on drop");
        let _ = fs::remove_dir_all(&dir);
    }
}
