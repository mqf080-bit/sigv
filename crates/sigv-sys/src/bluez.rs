//! Native `zbus` BlueZ D-Bus client & `org.bluez.Agent1` interactive pairing agent.
//!
//! Replaces O(N) `bluetoothctl show/devices/info` subprocess loops and `stdbuf` + `bluetoothctl`
//! stdout/ANSI scraping with direct system D-Bus RPCs:
//! - Single `org.freedesktop.DBus.ObjectManager.GetManagedObjects()` snapshot (~2ms)
//! - Native `Adapter1` power/discoverable/discovery controls and `Device1` pair/trust/connect/remove
//! - Dedicated `org.bluez.Agent1` D-Bus object registered via `org.bluez.AgentManager1` on a
//!   short-lived RPC/server connection (never sharing a `MessageStream` backpressure channel)
//!
//! Every public entry point respects `HardwarePolicy` (`SIGV_ISOLATED` / `SIGV_LIVE_DOMAINS`).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use futures_lite::future;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, DBusError, connection, interface};

use crate::dbusmenu::timeout_future;
use crate::isolation::{HardwarePolicy, LiveDomain};
use crate::settings_sys::{BtDevice, is_valid_bt_mac};

pub const BLUEZ_DEST: &str = "org.bluez";
const OBJECT_MANAGER_IFACE: &str = "org.freedesktop.DBus.ObjectManager";
const PROPS_IFACE: &str = "org.freedesktop.DBus.Properties";
const ADAPTER_IFACE: &str = "org.bluez.Adapter1";
const DEVICE_IFACE: &str = "org.bluez.Device1";
const BATTERY_IFACE: &str = "org.bluez.Battery1";
const AGENT_MANAGER_IFACE: &str = "org.bluez.AgentManager1";
const AGENT_MANAGER_PATH: &str = "/org/bluez";

const QUERY_TIMEOUT: Duration = Duration::from_secs(4);
const MUTATION_TIMEOUT: Duration = Duration::from_secs(12);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);
const PAIR_TIMEOUT: Duration = Duration::from_secs(180);

pub type ManagedObjects =
    HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>;

/// What the native `org.bluez.Agent1` currently needs from the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BtPairPrompt {
    /// Session started, waiting for BlueZ to ask for a code.
    Waiting,
    /// The peer wants a numeric/alphanumeric PIN typed on the host (`RequestPinCode`).
    Pin,
    /// The peer wants a six-digit passkey typed on the host (`RequestPasskey`).
    Passkey,
    /// BlueZ displays a passkey/PIN that the user must type on the keyboard (`DisplayPasskey` / `DisplayPinCode`).
    DisplayPasskey(String),
    /// BlueZ shows a passkey that must match the value shown on the peer (`RequestConfirmation`).
    Confirm(String),
    /// The peer asks whether this host may pair or authorize a service (`RequestAuthorization` / `AuthorizeService`).
    Authorize(String),
}

/// Terminal outcome of an interactive BlueZ pairing session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BtPairOutcome {
    pub ok: bool,
    pub message: String,
}

/// Raw BlueZ adapter + peripheral snapshot returned by `GetManagedObjects`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BluezSnapshot {
    pub daemon_reachable: bool,
    pub powered: bool,
    pub discoverable: bool,
    pub scanning: bool,
    pub devices: Vec<BtDevice>,
}

/// BlueZ-standard `org.bluez.Error.*` replies returned by our `org.bluez.Agent1` implementation.
#[derive(DBusError, Debug)]
#[zbus(prefix = "org.bluez.Error")]
enum BluezAgentError {
    #[zbus(error)]
    ZBus(zbus::Error),
    Canceled(String),
    Rejected(String),
}

fn prop_bool(props: &HashMap<String, OwnedValue>, key: &str) -> Option<bool> {
    props
        .get(key)
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| bool::try_from(v).ok())
}

fn prop_string(props: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    props
        .get(key)
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| String::try_from(v).ok())
}

fn prop_u32(props: &HashMap<String, OwnedValue>, key: &str) -> Option<u32> {
    props
        .get(key)
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| u32::try_from(v).ok())
}

fn prop_u16(props: &HashMap<String, OwnedValue>, key: &str) -> Option<u16> {
    props
        .get(key)
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| u16::try_from(v).ok())
}

fn prop_u8(props: &HashMap<String, OwnedValue>, key: &str) -> Option<u8> {
    props
        .get(key)
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| u8::try_from(v).ok())
}

fn prop_object_path(props: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    props
        .get(key)
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| OwnedObjectPath::try_from(v).ok())
        .map(|p| p.to_string())
}

fn icon_from_ble_appearance(appearance: u16) -> Option<String> {
    // Bluetooth Assigned Numbers: GAP Appearance values (HID category 0x03C0..0x03DF, Audio 0x0840..).
    match appearance {
        0x03C1 => Some("input-keyboard".into()),
        0x03C2 => Some("input-mouse".into()),
        0x03C3 | 0x03C4 => Some("input-gaming".into()),
        0x03C5 | 0x03C6 => Some("input-tablet".into()),
        0x0841..=0x0844 => Some("audio-headphones".into()),
        0x00C0..=0x00FF => Some("watch".into()),
        _ => None,
    }
}

fn pick_preferred_adapter(objects: &ManagedObjects) -> Option<String> {
    let mut adapters: Vec<String> = objects
        .iter()
        .filter(|(_, ifaces)| ifaces.contains_key(ADAPTER_IFACE))
        .map(|(path, _)| path.to_string())
        .collect();
    adapters.sort();
    if adapters.iter().any(|p| p == "/org/bluez/hci0") {
        Some("/org/bluez/hci0".into())
    } else {
        adapters.into_iter().next()
    }
}

/// Pure decoder for BlueZ `org.freedesktop.DBus.ObjectManager.GetManagedObjects()`.
pub fn parse_managed_objects(objects: &ManagedObjects) -> BluezSnapshot {
    let adapter_path = pick_preferred_adapter(objects);
    let mut powered = false;
    let mut discoverable = false;
    let mut scanning = false;

    if let Some(ref apath) = adapter_path
        && let Some(ifaces) = objects.iter().find(|(p, _)| p.as_str() == apath).map(|(_, v)| v)
        && let Some(adapter) = ifaces.get(ADAPTER_IFACE)
    {
        powered = prop_bool(adapter, "Powered").unwrap_or(false);
        discoverable = prop_bool(adapter, "Discoverable").unwrap_or(false);
        scanning = prop_bool(adapter, "Discovering").unwrap_or(false);
    }

    let mut devices = Vec::new();
    for ifaces in objects.values() {
        let Some(dev) = ifaces.get(DEVICE_IFACE) else {
            continue;
        };
        if let Some(ref apath) = adapter_path
            && let Some(dev_adapter) = prop_object_path(dev, "Adapter")
            && dev_adapter != *apath
        {
            continue;
        }
        let Some(mac) = prop_string(dev, "Address")
            .map(|s| s.trim().to_ascii_uppercase())
            .filter(|s| is_valid_bt_mac(s))
        else {
            continue;
        };
        let name = prop_string(dev, "Alias")
            .filter(|s| !s.trim().is_empty())
            .or_else(|| prop_string(dev, "Name").filter(|s| !s.trim().is_empty()))
            .unwrap_or_else(|| mac.clone());
        let paired = prop_bool(dev, "Paired").unwrap_or(false);
        let trusted = prop_bool(dev, "Trusted").unwrap_or(false);
        let connected = prop_bool(dev, "Connected").unwrap_or(false);
        let class = prop_u32(dev, "Class").filter(|&c| c != 0);
        let icon = prop_string(dev, "Icon")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| prop_u16(dev, "Appearance").and_then(icon_from_ble_appearance));
        let battery_pct = ifaces
            .get(BATTERY_IFACE)
            .and_then(|bat| prop_u8(bat, "Percentage"))
            .map(|p| p.min(100));

        devices.push(BtDevice {
            mac,
            name,
            paired,
            trusted,
            connected,
            battery_pct,
            class,
            icon,
        });
    }

    devices.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.paired.cmp(&a.paired))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.mac.cmp(&b.mac))
    });

    BluezSnapshot {
        daemon_reachable: true,
        powered,
        discoverable,
        scanning,
        devices,
    }
}

async fn system_rpc_connection(timeout: Duration) -> Result<Connection, String> {
    let builder = connection::Builder::system()
        .map_err(|e| format!("system D-Bus unavailable: {e}"))?
        .method_timeout(timeout);
    timeout_future(timeout, builder.build())
        .await
        .ok_or_else(|| "system D-Bus connection timed out".to_string())?
        .map_err(|e| format!("system D-Bus connect failed: {e}"))
}

async fn get_managed_objects_on(
    conn: &Connection,
    dest: &str,
    timeout: Duration,
) -> Result<ManagedObjects, String> {
    let reply = timeout_future(
        timeout,
        conn.call_method(Some(dest), "/", Some(OBJECT_MANAGER_IFACE), "GetManagedObjects", &()),
    )
    .await
    .ok_or_else(|| "BlueZ GetManagedObjects timed out".to_string())?
    .map_err(|e| format!("BlueZ GetManagedObjects failed: {e}"))?;
    reply
        .body()
        .deserialize::<ManagedObjects>()
        .map_err(|e| format!("BlueZ GetManagedObjects decode failed: {e}"))
}

async fn resolve_adapter_and_device_on(
    conn: &Connection,
    dest: &str,
    mac: Option<&str>,
    timeout: Duration,
) -> Result<(String, Option<String>), String> {
    let objects = get_managed_objects_on(conn, dest, timeout).await?;
    let adapter = pick_preferred_adapter(&objects)
        .ok_or_else(|| "No Bluetooth adapter available".to_string())?;

    let Some(target_mac) = mac else {
        return Ok((adapter, None));
    };

    let mut fallback_any: Option<String> = None;
    for (path, ifaces) in &objects {
        let Some(dev) = ifaces.get(DEVICE_IFACE) else {
            continue;
        };
        let Some(addr) = prop_string(dev, "Address") else {
            continue;
        };
        if !addr.eq_ignore_ascii_case(target_mac) {
            continue;
        }
        let dev_adapter = prop_object_path(dev, "Adapter");
        if dev_adapter.as_deref() == Some(adapter.as_str()) || dev_adapter.is_none() {
            return Ok((adapter, Some(path.to_string())));
        }
        if fallback_any.is_none() {
            fallback_any = Some(path.to_string());
        }
    }

    Ok((adapter, fallback_any))
}

async fn query_snapshot_on(conn: &Connection, dest: &str, timeout: Duration) -> BluezSnapshot {
    match get_managed_objects_on(conn, dest, timeout).await {
        Ok(objects) => parse_managed_objects(&objects),
        Err(err) => {
            if std::env::var_os("SIGV_BT_DEBUG").is_some() {
                eprintln!("[sigv-sys/bluez] query failed: {err}");
            }
            BluezSnapshot {
                daemon_reachable: false,
                ..BluezSnapshot::default()
            }
        }
    }
}

async fn set_adapter_bool_on(
    conn: &Connection,
    dest: &str,
    prop: &str,
    value: bool,
    timeout: Duration,
) -> bool {
    let Ok((adapter, _)) = resolve_adapter_and_device_on(conn, dest, None, QUERY_TIMEOUT).await
    else {
        return false;
    };
    timeout_future(
        timeout,
        conn.call_method(
            Some(dest),
            adapter.as_str(),
            Some(PROPS_IFACE),
            "Set",
            &(ADAPTER_IFACE, prop, Value::from(value)),
        ),
    )
    .await
    .is_some_and(|res| res.is_ok())
}

async fn scan_burst_on(conn: &Connection, dest: &str, secs: u32) -> bool {
    let clamped = secs.clamp(2, 10);
    let Ok((adapter, _)) = resolve_adapter_and_device_on(conn, dest, None, QUERY_TIMEOUT).await
    else {
        return false;
    };
    let start_res = timeout_future(
        QUERY_TIMEOUT,
        conn.call_method(Some(dest), adapter.as_str(), Some(ADAPTER_IFACE), "StartDiscovery", &()),
    )
    .await;
    let started_by_us = match start_res {
        Some(Ok(_)) => true,
        Some(Err(err)) if err.to_string().contains("InProgress") => false,
        _ => return false,
    };

    // Wait out the scan window cleanly without blocking any other D-Bus connection.
    let (done_tx, done_rx) = async_channel::bounded::<()>(1);
    let sleep_dur = Duration::from_secs(u64::from(clamped));
    let _ = thread::Builder::new()
        .name("sigv-bt-scan-wait".into())
        .spawn(move || {
            thread::sleep(sleep_dur);
            let _ = done_tx.try_send(());
        });
    let _ = done_rx.recv().await;

    if started_by_us {
        let _ = timeout_future(
            QUERY_TIMEOUT,
            conn.call_method(Some(dest), adapter.as_str(), Some(ADAPTER_IFACE), "StopDiscovery", &()),
        )
        .await;
    }
    true
}

async fn device_action_on(
    conn: &Connection,
    dest: &str,
    mac: &str,
    action: &str,
    timeout: Duration,
) -> bool {
    if !is_valid_bt_mac(mac) {
        return false;
    }
    let Ok((adapter, dev_opt)) =
        resolve_adapter_and_device_on(conn, dest, Some(mac), QUERY_TIMEOUT).await
    else {
        return false;
    };
    let Some(dev_path) = dev_opt else {
        return false;
    };

    match action {
        "connect" => timeout_future(
            timeout,
            conn.call_method(Some(dest), dev_path.as_str(), Some(DEVICE_IFACE), "Connect", &()),
        )
        .await
        .is_some_and(|r| r.is_ok()),
        "disconnect" => timeout_future(
            timeout,
            conn.call_method(
                Some(dest),
                dev_path.as_str(),
                Some(DEVICE_IFACE),
                "Disconnect",
                &(),
            ),
        )
        .await
        .is_some_and(|r| r.is_ok()),
        "pair" => timeout_future(
            timeout,
            conn.call_method(Some(dest), dev_path.as_str(), Some(DEVICE_IFACE), "Pair", &()),
        )
        .await
        .is_some_and(|r| r.is_ok()),
        "trust" => timeout_future(
            timeout,
            conn.call_method(
                Some(dest),
                dev_path.as_str(),
                Some(PROPS_IFACE),
                "Set",
                &(DEVICE_IFACE, "Trusted", Value::from(true)),
            ),
        )
        .await
        .is_some_and(|r| r.is_ok()),
        "remove" => {
            let Ok(obj) = ObjectPath::try_from(dev_path.as_str()) else {
                return false;
            };
            timeout_future(
                timeout,
                conn.call_method(
                    Some(dest),
                    adapter.as_str(),
                    Some(ADAPTER_IFACE),
                    "RemoveDevice",
                    &(obj,),
                ),
            )
            .await
            .is_some_and(|r| r.is_ok())
        }
        _ => false,
    }
}

/// Query BlueZ adapter state and all peripherals via a single `GetManagedObjects()` D-Bus RPC.
pub fn query_bluez_snapshot() -> BluezSnapshot {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Bt) {
        return BluezSnapshot {
            daemon_reachable: true,
            ..BluezSnapshot::default()
        };
    }
    future::block_on(async {
        let Ok(conn) = system_rpc_connection(QUERY_TIMEOUT).await else {
            return BluezSnapshot {
                daemon_reachable: false,
                ..BluezSnapshot::default()
            };
        };
        query_snapshot_on(&conn, BLUEZ_DEST, QUERY_TIMEOUT).await
    })
}

pub fn set_adapter_powered(on: bool) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Bt) {
        return false;
    }
    future::block_on(async {
        let Ok(conn) = system_rpc_connection(MUTATION_TIMEOUT).await else {
            return false;
        };
        set_adapter_bool_on(&conn, BLUEZ_DEST, "Powered", on, MUTATION_TIMEOUT).await
    })
}

pub fn set_adapter_discoverable(on: bool) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Bt) {
        return false;
    }
    future::block_on(async {
        let Ok(conn) = system_rpc_connection(Duration::from_secs(6)).await else {
            return false;
        };
        set_adapter_bool_on(&conn, BLUEZ_DEST, "Discoverable", on, Duration::from_secs(6)).await
    })
}

pub fn run_discovery_burst(secs: u32) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Bt) {
        return false;
    }
    future::block_on(async {
        let Ok(conn) = system_rpc_connection(QUERY_TIMEOUT).await else {
            return false;
        };
        scan_burst_on(&conn, BLUEZ_DEST, secs).await
    })
}

pub fn run_device_action(mac: &str, action: &str) -> bool {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Bt) || !is_valid_bt_mac(mac) {
        return false;
    }
    let timeout = match action {
        "connect" | "pair" => CONNECT_TIMEOUT,
        _ => MUTATION_TIMEOUT,
    };
    future::block_on(async {
        let Ok(conn) = system_rpc_connection(timeout).await else {
            return false;
        };
        device_action_on(&conn, BLUEZ_DEST, mac, action, timeout).await
    })
}

/* ---------------------------------------------------------------- Native org.bluez.Agent1 */

struct AgentState {
    /// Object path of the device the user selected; every Agent1 callback must reference it.
    target_device: String,
    notify: Arc<dyn Fn(BtPairPrompt) + Send + Sync>,
    answer_rx: async_channel::Receiver<String>,
    bluez_cancel_tx: async_channel::Sender<()>,
    bluez_cancel_rx: async_channel::Receiver<()>,
    user_cancel_rx: async_channel::Receiver<()>,
    awaiting_input: AtomicBool,
    prompt_timeout: Duration,
}

impl AgentState {
    fn ensure_target_device(&self, device: &OwnedObjectPath) -> Result<(), BluezAgentError> {
        if device.as_str() == self.target_device {
            Ok(())
        } else {
            Err(BluezAgentError::Rejected(
                "Agent request for an unexpected device".into(),
            ))
        }
    }

    fn drain_stale_channels(&self) {
        while self.bluez_cancel_rx.try_recv().is_ok() {}
        while self.answer_rx.try_recv().is_ok() {}
    }

    async fn prompt_for_answer(&self, prompt: BtPairPrompt) -> Result<String, BluezAgentError> {
        self.drain_stale_channels();
        self.awaiting_input.store(true, Ordering::Release);
        (self.notify)(prompt);

        enum WaitOut {
            Answer(Result<String, async_channel::RecvError>),
            Canceled,
        }

        let wait_fut = async {
            let ans = async { WaitOut::Answer(self.answer_rx.recv().await) };
            let bz_cancel = async {
                let _ = self.bluez_cancel_rx.recv().await;
                WaitOut::Canceled
            };
            let usr_cancel = async {
                let _ = self.user_cancel_rx.recv().await;
                WaitOut::Canceled
            };
            future::or(ans, future::or(bz_cancel, usr_cancel)).await
        };

        let result = timeout_future(self.prompt_timeout, wait_fut).await;
        self.awaiting_input.store(false, Ordering::Release);

        match result {
            Some(WaitOut::Answer(Ok(ans))) => {
                let trimmed = ans.trim().to_string();
                if trimmed == "__cancel__" {
                    Err(BluezAgentError::Canceled("Cancelled by user".into()))
                } else {
                    Ok(trimmed)
                }
            }
            _ => Err(BluezAgentError::Canceled("Pairing cancelled or timed out".into())),
        }
    }

    async fn prompt_yes_no(&self, prompt: BtPairPrompt) -> Result<(), BluezAgentError> {
        let answer = self.prompt_for_answer(prompt).await?;
        match answer.to_ascii_lowercase().as_str() {
            "yes" | "y" | "ok" | "true" | "1" => Ok(()),
            _ => Err(BluezAgentError::Rejected("Rejected by user".into())),
        }
    }
}

struct BluezAgent {
    state: Arc<AgentState>,
}

#[interface(name = "org.bluez.Agent1")]
impl BluezAgent {
    async fn release(&self) {
        let _ = self.state.bluez_cancel_tx.try_send(());
    }

    async fn request_pin_code(&self, device: OwnedObjectPath) -> Result<String, BluezAgentError> {
        self.state.ensure_target_device(&device)?;
        let pin = self.state.prompt_for_answer(BtPairPrompt::Pin).await?;
        if pin.is_empty() || pin.len() > 16 {
            return Err(BluezAgentError::Rejected("Invalid PIN length".into()));
        }
        Ok(pin)
    }

    async fn display_pin_code(
        &self,
        device: OwnedObjectPath,
        pincode: String,
    ) -> Result<(), BluezAgentError> {
        self.state.ensure_target_device(&device)?;
        (self.state.notify)(BtPairPrompt::DisplayPasskey(pincode));
        Ok(())
    }

    async fn request_passkey(&self, device: OwnedObjectPath) -> Result<u32, BluezAgentError> {
        self.state.ensure_target_device(&device)?;
        let raw = self.state.prompt_for_answer(BtPairPrompt::Passkey).await?;
        let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
        let val = digits
            .parse::<u32>()
            .map_err(|_| BluezAgentError::Rejected("Passkey must be numeric".into()))?;
        if val > 999_999 {
            return Err(BluezAgentError::Rejected("Passkey out of range".into()));
        }
        Ok(val)
    }

    async fn display_passkey(
        &self,
        device: OwnedObjectPath,
        passkey: u32,
        _entered: u16,
    ) -> Result<(), BluezAgentError> {
        self.state.ensure_target_device(&device)?;
        (self.state.notify)(BtPairPrompt::DisplayPasskey(format!("{passkey:06}")));
        Ok(())
    }

    async fn request_confirmation(
        &self,
        device: OwnedObjectPath,
        passkey: u32,
    ) -> Result<(), BluezAgentError> {
        self.state.ensure_target_device(&device)?;
        self.state
            .prompt_yes_no(BtPairPrompt::Confirm(format!("{passkey:06}")))
            .await
    }

    async fn request_authorization(
        &self,
        device: OwnedObjectPath,
    ) -> Result<(), BluezAgentError> {
        self.state.ensure_target_device(&device)?;
        self.state
            .prompt_yes_no(BtPairPrompt::Authorize("pairing request".into()))
            .await
    }

    async fn authorize_service(
        &self,
        device: OwnedObjectPath,
        uuid: String,
    ) -> Result<(), BluezAgentError> {
        self.state.ensure_target_device(&device)?;
        self.state
            .prompt_yes_no(BtPairPrompt::Authorize(uuid))
            .await
    }

    async fn cancel(&self) {
        let _ = self.state.bluez_cancel_tx.try_send(());
    }
}

fn format_bluez_pair_error(err: &zbus::Error) -> String {
    let raw = err.to_string();
    for code in [
        "AuthenticationCanceled",
        "AuthenticationFailed",
        "AuthenticationRejected",
        "AuthenticationTimeout",
        "AlreadyExists",
        "InProgress",
        "ConnectionAttemptFailed",
        "DoesNotExist",
        "NotReady",
    ] {
        if raw.contains(code) {
            return format!("BlueZ: {code}");
        }
    }
    format!("BlueZ pairing failed: {raw}")
}

/// Core interactive pairing driver parameterized over any `zbus::Connection` and service name
/// (`org.bluez` in production, or a mock BlueZ service on `dbus-run-session` in tests).
pub async fn run_pairing_session_on<F>(
    conn: &Connection,
    dest: &str,
    mac: &str,
    name: &str,
    input_rx: Receiver<String>,
    notify: F,
    pair_timeout: Duration,
) -> BtPairOutcome
where
    F: Fn(BtPairPrompt) + Send + Sync + 'static,
{
    if !is_valid_bt_mac(mac) {
        return BtPairOutcome {
            ok: false,
            message: format!("Invalid Bluetooth address: {mac}"),
        };
    }

    let (_, dev_opt) = match resolve_adapter_and_device_on(conn, dest, Some(mac), QUERY_TIMEOUT)
        .await
    {
        Ok(res) => res,
        Err(err) => {
            return BtPairOutcome {
                ok: false,
                message: err,
            };
        }
    };
    let Some(dev_path) = dev_opt else {
        return BtPairOutcome {
            ok: false,
            message: format!("Bluetooth device {name} ({mac}) is not available — scan first"),
        };
    };

    static AGENT_SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = AGENT_SEQ.fetch_add(1, Ordering::Relaxed);
    let agent_path_str = format!("/org/sigv/bt_agent_{}_{seq}", std::process::id());
    let Ok(agent_obj_path) = ObjectPath::try_from(agent_path_str.as_str()) else {
        return BtPairOutcome {
            ok: false,
            message: "Invalid BlueZ agent object path".into(),
        };
    };

    let (answer_tx, answer_rx) = async_channel::bounded::<String>(8);
    let (bluez_cancel_tx, bluez_cancel_rx) = async_channel::bounded::<()>(4);
    let (user_cancel_tx, user_cancel_rx) = async_channel::bounded::<()>(2);

    let state = Arc::new(AgentState {
        target_device: dev_path.as_str().to_string(),
        notify: Arc::new(notify),
        answer_rx,
        bluez_cancel_tx,
        bluez_cancel_rx,
        user_cancel_rx: user_cancel_rx.clone(),
        awaiting_input: AtomicBool::new(false),
        prompt_timeout: pair_timeout,
    });

    if let Err(err) = conn
        .object_server()
        .at(agent_obj_path.clone(), BluezAgent { state: Arc::clone(&state) })
        .await
    {
        return BtPairOutcome {
            ok: false,
            message: format!("Failed to expose BlueZ Agent1: {err}"),
        };
    }

    let reg_res = timeout_future(
        QUERY_TIMEOUT,
        conn.call_method(
            Some(dest),
            AGENT_MANAGER_PATH,
            Some(AGENT_MANAGER_IFACE),
            "RegisterAgent",
            &(agent_obj_path.clone(), "KeyboardDisplay"),
        ),
    )
    .await;
    match reg_res {
        Some(Ok(_)) => {}
        Some(Err(err)) => {
            let _ = conn.object_server().remove::<BluezAgent, _>(&agent_obj_path).await;
            return BtPairOutcome {
                ok: false,
                message: format!("Failed to register BlueZ agent: {err}"),
            };
        }
        None => {
            let _ = conn.object_server().remove::<BluezAgent, _>(&agent_obj_path).await;
            return BtPairOutcome {
                ok: false,
                message: "Timed out registering BlueZ agent".into(),
            };
        }
    }

    // Do NOT call RequestDefaultAgent: BlueZ uses the agent registered by the application
    // that invokes Pair(), and claiming the system-wide default would route unrelated
    // (including remotely initiated) pairing requests into this settings window.

    // Bridge blocking UI mpsc::Receiver<String> into non-blocking async_channel without stalling
    // zbus's async executor (which must remain free to dispatch Agent1.* callbacks!).
    let stop_bridge = Arc::new(AtomicBool::new(false));
    let user_cancelled = Arc::new(AtomicBool::new(false));
    let bridge_stop = Arc::clone(&stop_bridge);
    let bridge_cancelled = Arc::clone(&user_cancelled);
    let bridge_state = Arc::clone(&state);
    let bridge_handle = thread::Builder::new()
        .name("sigv-bt-agent-in".into())
        .spawn(move || {
            let deadline = Instant::now() + pair_timeout + Duration::from_secs(2);
            let mut answered_once = false;
            while !bridge_stop.load(Ordering::Acquire) && Instant::now() < deadline {
                match input_rx.recv_timeout(Duration::from_millis(60)) {
                    Ok(msg) if msg == "__cancel__" => {
                        bridge_cancelled.store(true, Ordering::Release);
                        user_cancel_tx.close();
                        return;
                    }
                    Ok(msg) => {
                        if bridge_state.awaiting_input.load(Ordering::Acquire) {
                            answered_once = true;
                            let _ = answer_tx.try_send(msg);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => {
                        if !answered_once {
                            bridge_cancelled.store(true, Ordering::Release);
                            user_cancel_tx.close();
                            return;
                        }
                        // Caller already submitted an answer and dropped its sender; keep
                        // `user_cancel_tx` alive until pairing finishes so `Pair()` is not
                        // cancelled mid-flight.
                        while !bridge_stop.load(Ordering::Acquire) && Instant::now() < deadline {
                            thread::sleep(Duration::from_millis(25));
                        }
                        return;
                    }
                }
            }
            drop(user_cancel_tx);
        })
        .ok();

    enum PairRace {
        Finished(Result<zbus::Message, zbus::Error>),
        UserCancelled,
    }

    let pair_fut = async {
        PairRace::Finished(
            conn.call_method(Some(dest), dev_path.as_str(), Some(DEVICE_IFACE), "Pair", &())
                .await,
        )
    };
    let cancel_fut = async {
        let _ = user_cancel_rx.recv().await;
        PairRace::UserCancelled
    };

    let race_res = timeout_future(pair_timeout, future::or(pair_fut, cancel_fut)).await;

    let outcome = match race_res {
        Some(PairRace::Finished(Ok(_))) => BtPairOutcome {
            ok: true,
            message: format!("Paired {name}"),
        },
        Some(PairRace::Finished(Err(err))) => {
            if err.to_string().contains("AlreadyExists") {
                BtPairOutcome {
                    ok: true,
                    message: format!("Paired {name}"),
                }
            } else {
                BtPairOutcome {
                    ok: false,
                    message: format_bluez_pair_error(&err),
                }
            }
        }
        Some(PairRace::UserCancelled) => {
            let _ = timeout_future(
                Duration::from_secs(2),
                conn.call_method(
                    Some(dest),
                    dev_path.as_str(),
                    Some(DEVICE_IFACE),
                    "CancelPairing",
                    &(),
                ),
            )
            .await;
            BtPairOutcome {
                ok: false,
                message: format!("Pairing cancelled for {name}"),
            }
        }
        None => {
            let _ = timeout_future(
                Duration::from_secs(2),
                conn.call_method(
                    Some(dest),
                    dev_path.as_str(),
                    Some(DEVICE_IFACE),
                    "CancelPairing",
                    &(),
                ),
            )
            .await;
            BtPairOutcome {
                ok: false,
                message: format!("Pairing timed out for {name}"),
            }
        }
    };

    stop_bridge.store(true, Ordering::Release);
    if let Some(h) = bridge_handle {
        let _ = h.join();
    }

    let _ = timeout_future(
        Duration::from_secs(2),
        conn.call_method(
            Some(dest),
            AGENT_MANAGER_PATH,
            Some(AGENT_MANAGER_IFACE),
            "UnregisterAgent",
            &(agent_obj_path.clone(),),
        ),
    )
    .await;
    let _ = conn.object_server().remove::<BluezAgent, _>(&agent_obj_path).await;

    if std::env::var_os("SIGV_BT_DEBUG").is_some() {
        eprintln!(
            "[sigv-sys/bluez] pair mac={mac} name={name} ok={} cancelled={} msg={}",
            outcome.ok,
            user_cancelled.load(Ordering::Relaxed),
            outcome.message
        );
    }

    outcome
}

/// Run a full native `org.bluez.Agent1` pairing session against host BlueZ on the system bus.
pub fn run_pairing_session<F>(
    mac: &str,
    name: &str,
    input_rx: Receiver<String>,
    notify: F,
) -> BtPairOutcome
where
    F: Fn(BtPairPrompt) + Send + Sync + 'static,
{
    if !HardwarePolicy::from_env().is_live(LiveDomain::Bt) {
        return BtPairOutcome {
            ok: true,
            message: format!("Paired {name} (isolated mock)"),
        };
    }

    future::block_on(async {
        let conn = match system_rpc_connection(PAIR_TIMEOUT).await {
            Ok(c) => c,
            Err(err) => {
                return BtPairOutcome {
                    ok: false,
                    message: err,
                };
            }
        };
        run_pairing_session_on(&conn, BLUEZ_DEST, mac, name, input_rx, notify, PAIR_TIMEOUT).await
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, mpsc};

    #[test]
    fn parses_managed_objects_adapter_devices_battery_and_ble_appearance() {
        let mut objects: ManagedObjects = HashMap::new();

        let mut adapter_props: HashMap<String, OwnedValue> = HashMap::new();
        adapter_props.insert("Powered".into(), OwnedValue::from(true));
        adapter_props.insert("Discoverable".into(), OwnedValue::from(false));
        adapter_props.insert("Discovering".into(), OwnedValue::from(true));
        let mut adapter_ifaces = HashMap::new();
        adapter_ifaces.insert(ADAPTER_IFACE.to_string(), adapter_props);
        objects.insert(
            OwnedObjectPath::try_from("/org/bluez/hci0").unwrap(),
            adapter_ifaces,
        );

        let mut mouse_props: HashMap<String, OwnedValue> = HashMap::new();
        mouse_props.insert("Address".into(), OwnedValue::try_from(Value::from("D3:97:E1:95:E6:AD")).unwrap());
        mouse_props.insert("Alias".into(), OwnedValue::try_from(Value::from("LOGI M240")).unwrap());
        mouse_props.insert("Paired".into(), OwnedValue::from(true));
        mouse_props.insert("Trusted".into(), OwnedValue::from(true));
        mouse_props.insert("Connected".into(), OwnedValue::from(true));
        mouse_props.insert("Appearance".into(), OwnedValue::from(0x03C2_u16));
        mouse_props.insert(
            "Adapter".into(),
            OwnedValue::try_from(Value::from(ObjectPath::try_from("/org/bluez/hci0").unwrap()))
                .unwrap(),
        );
        let mut bat_props: HashMap<String, OwnedValue> = HashMap::new();
        bat_props.insert("Percentage".into(), OwnedValue::from(95_u8));
        let mut mouse_ifaces = HashMap::new();
        mouse_ifaces.insert(DEVICE_IFACE.to_string(), mouse_props);
        mouse_ifaces.insert(BATTERY_IFACE.to_string(), bat_props);
        objects.insert(
            OwnedObjectPath::try_from("/org/bluez/hci0/dev_D3_97_E1_95_E6_AD").unwrap(),
            mouse_ifaces,
        );

        let mut kbd_props: HashMap<String, OwnedValue> = HashMap::new();
        kbd_props.insert("Address".into(), OwnedValue::try_from(Value::from("D7:7E:D6:0A:E5:AA")).unwrap());
        kbd_props.insert("Name".into(), OwnedValue::try_from(Value::from("HP 350 Keyboard")).unwrap());
        kbd_props.insert("Paired".into(), OwnedValue::from(true));
        kbd_props.insert("Trusted".into(), OwnedValue::from(false));
        kbd_props.insert("Connected".into(), OwnedValue::from(false));
        kbd_props.insert("Class".into(), OwnedValue::from(0x002540_u32));
        kbd_props.insert("Icon".into(), OwnedValue::try_from(Value::from("input-keyboard")).unwrap());
        let mut kbd_ifaces = HashMap::new();
        kbd_ifaces.insert(DEVICE_IFACE.to_string(), kbd_props);
        objects.insert(
            OwnedObjectPath::try_from("/org/bluez/hci0/dev_D7_7E_D6_0A_E5_AA").unwrap(),
            kbd_ifaces,
        );

        let snap = parse_managed_objects(&objects);
        assert!(snap.daemon_reachable);
        assert!(snap.powered);
        assert!(!snap.discoverable);
        assert!(snap.scanning);
        assert_eq!(snap.devices.len(), 2);
        // Connected device sorts first.
        assert_eq!(snap.devices[0].name, "LOGI M240");
        assert_eq!(snap.devices[0].battery_pct, Some(95));
        assert_eq!(snap.devices[0].icon.as_deref(), Some("input-mouse"));
        assert_eq!(snap.devices[1].name, "HP 350 Keyboard");
        assert_eq!(snap.devices[1].class, Some(0x002540));
        assert_eq!(snap.devices[1].icon.as_deref(), Some("input-keyboard"));
    }

    #[derive(Clone, Copy)]
    enum MockPairMode {
        Confirm(u32),
        DisplayPasskey(u32),
        Pin,
        WaitCancel,
        WrongDevice,
    }

    struct MockBluezState {
        powered: bool,
        discoverable: bool,
        discovering: bool,
        paired: bool,
        trusted: bool,
        connected: bool,
        agent: Option<(String, OwnedObjectPath)>,
        pair_mode: MockPairMode,
        cancel_called: bool,
        unregistered: bool,
    }

    struct MockObjectManager {
        state: Arc<Mutex<MockBluezState>>,
    }

    #[interface(name = "org.freedesktop.DBus.ObjectManager")]
    impl MockObjectManager {
        fn get_managed_objects(&self) -> ManagedObjects {
            let st = self.state.lock().unwrap();
            let mut objects = ManagedObjects::new();

            let mut adapter = HashMap::new();
            adapter.insert("Powered".into(), OwnedValue::from(st.powered));
            adapter.insert("Discoverable".into(), OwnedValue::from(st.discoverable));
            adapter.insert("Discovering".into(), OwnedValue::from(st.discovering));
            let mut a_ifaces = HashMap::new();
            a_ifaces.insert(ADAPTER_IFACE.to_string(), adapter);
            objects.insert(OwnedObjectPath::try_from("/org/bluez/hci0").unwrap(), a_ifaces);

            let mut dev = HashMap::new();
            dev.insert("Address".into(), OwnedValue::try_from(Value::from("AA:BB:CC:DD:EE:FF")).unwrap());
            dev.insert("Alias".into(), OwnedValue::try_from(Value::from("Test Keyboard")).unwrap());
            dev.insert("Paired".into(), OwnedValue::from(st.paired));
            dev.insert("Trusted".into(), OwnedValue::from(st.trusted));
            dev.insert("Connected".into(), OwnedValue::from(st.connected));
            dev.insert("Icon".into(), OwnedValue::try_from(Value::from("input-keyboard")).unwrap());
            let mut d_ifaces = HashMap::new();
            d_ifaces.insert(DEVICE_IFACE.to_string(), dev);
            let mut bat = HashMap::new();
            bat.insert("Percentage".into(), OwnedValue::from(88_u8));
            d_ifaces.insert(BATTERY_IFACE.to_string(), bat);
            objects.insert(
                OwnedObjectPath::try_from("/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF").unwrap(),
                d_ifaces,
            );

            objects
        }
    }

    struct MockAgentManager {
        state: Arc<Mutex<MockBluezState>>,
    }

    #[interface(name = "org.bluez.AgentManager1")]
    impl MockAgentManager {
        fn register_agent(
            &self,
            #[zbus(header)] header: zbus::message::Header<'_>,
            agent: OwnedObjectPath,
            _capability: String,
        ) {
            let sender = header.sender().map(|s| s.to_string()).unwrap_or_default();
            self.state.lock().unwrap().agent = Some((sender, agent));
        }

        fn request_default_agent(&self, _agent: OwnedObjectPath) {}

        fn unregister_agent(&self, _agent: OwnedObjectPath) {
            let mut st = self.state.lock().unwrap();
            st.agent = None;
            st.unregistered = true;
        }
    }

    struct MockAdapter {
        state: Arc<Mutex<MockBluezState>>,
    }

    #[interface(name = "org.bluez.Adapter1")]
    impl MockAdapter {
        #[zbus(property)]
        fn powered(&self) -> bool {
            self.state.lock().unwrap().powered
        }

        #[zbus(property)]
        fn set_powered(&self, val: bool) {
            self.state.lock().unwrap().powered = val;
        }

        #[zbus(property)]
        fn discoverable(&self) -> bool {
            self.state.lock().unwrap().discoverable
        }

        #[zbus(property)]
        fn set_discoverable(&self, val: bool) {
            self.state.lock().unwrap().discoverable = val;
        }

        fn start_discovery(&self) {
            self.state.lock().unwrap().discovering = true;
        }

        fn stop_discovery(&self) {
            self.state.lock().unwrap().discovering = false;
        }
    }

    struct MockDevice {
        state: Arc<Mutex<MockBluezState>>,
        conn: Connection,
        cancel_notify: async_channel::Sender<()>,
        cancel_wait: async_channel::Receiver<()>,
    }

    #[interface(name = "org.bluez.Device1")]
    impl MockDevice {
        #[zbus(property)]
        fn trusted(&self) -> bool {
            self.state.lock().unwrap().trusted
        }

        #[zbus(property)]
        fn set_trusted(&self, val: bool) {
            self.state.lock().unwrap().trusted = val;
        }

        fn connect(&self) {
            self.state.lock().unwrap().connected = true;
        }

        fn disconnect(&self) {
            self.state.lock().unwrap().connected = false;
        }

        async fn cancel_pairing(&self) {
            self.state.lock().unwrap().cancel_called = true;
            let _ = self.cancel_notify.try_send(());
        }

        async fn pair(&self) -> zbus::fdo::Result<()> {
            let (agent, mode) = {
                let st = self.state.lock().unwrap();
                (st.agent.clone(), st.pair_mode)
            };
            let Some((agent_dest, agent_path)) = agent else {
                return Err(zbus::fdo::Error::Failed("No agent".into()));
            };
            let dev_path =
                OwnedObjectPath::try_from("/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF").unwrap();

            match mode {
                MockPairMode::Confirm(passkey) => {
                    self.conn
                        .call_method(
                            Some(agent_dest.as_str()),
                            agent_path.as_str(),
                            Some("org.bluez.Agent1"),
                            "RequestConfirmation",
                            &(dev_path, passkey),
                        )
                        .await
                        .map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
                    self.state.lock().unwrap().paired = true;
                    Ok(())
                }
                MockPairMode::DisplayPasskey(passkey) => {
                    self.conn
                        .call_method(
                            Some(agent_dest.as_str()),
                            agent_path.as_str(),
                            Some("org.bluez.Agent1"),
                            "DisplayPasskey",
                            &(dev_path, passkey, 0_u16),
                        )
                        .await
                        .map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
                    self.state.lock().unwrap().paired = true;
                    Ok(())
                }
                MockPairMode::Pin => {
                    let reply = self
                        .conn
                        .call_method(
                            Some(agent_dest.as_str()),
                            agent_path.as_str(),
                            Some("org.bluez.Agent1"),
                            "RequestPinCode",
                            &(dev_path,),
                        )
                        .await
                        .map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
                    let pin: String = reply
                        .body()
                        .deserialize()
                        .map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
                    if pin == "4821" {
                        self.state.lock().unwrap().paired = true;
                        Ok(())
                    } else {
                        Err(zbus::fdo::Error::Failed("AuthenticationFailed".into()))
                    }
                }
                MockPairMode::WaitCancel => {
                    let _ = self
                        .conn
                        .call_method(
                            Some(agent_dest.as_str()),
                            agent_path.as_str(),
                            Some("org.bluez.Agent1"),
                            "DisplayPasskey",
                            &(dev_path, 4821_u32, 0_u16),
                        )
                        .await;
                    let _ = self.cancel_wait.recv().await;
                    Err(zbus::fdo::Error::Failed("AuthenticationCanceled".into()))
                }
                MockPairMode::WrongDevice => {
                    let wrong =
                        OwnedObjectPath::try_from("/org/bluez/hci0/dev_11_22_33_44_55_66").unwrap();
                    let result = self
                        .conn
                        .call_method(
                            Some(agent_dest.as_str()),
                            agent_path.as_str(),
                            Some("org.bluez.Agent1"),
                            "RequestConfirmation",
                            &(wrong, 123456_u32),
                        )
                        .await;
                    if result.is_ok() {
                        return Err(zbus::fdo::Error::Failed(
                            "UnexpectedConfirmationAccepted".into(),
                        ));
                    }
                    Err(zbus::fdo::Error::Failed("AuthenticationRejected".into()))
                }
            }
        }
    }

    #[test]
    fn native_bluez_dbus_query_mutations_and_agent1_pairing_end_to_end() {
        let Ok(mock_conn) = future::block_on(connection::Builder::session().unwrap().build())
        else {
            eprintln!("[skip] session D-Bus unavailable in this environment");
            return;
        };
        let Ok(client_conn) = future::block_on(connection::Builder::session().unwrap().build())
        else {
            return;
        };

        let mock_dest = mock_conn
            .unique_name()
            .expect("mock unique bus name")
            .to_string();
        let state = Arc::new(Mutex::new(MockBluezState {
            powered: false,
            discoverable: false,
            discovering: false,
            paired: false,
            trusted: false,
            connected: false,
            agent: None,
            pair_mode: MockPairMode::Confirm(4821),
            cancel_called: false,
            unregistered: false,
        }));
        let (cancel_tx, cancel_rx) = async_channel::bounded::<()>(4);

        future::block_on(async {
            mock_conn
                .object_server()
                .at("/", MockObjectManager { state: Arc::clone(&state) })
                .await
                .unwrap();
            mock_conn
                .object_server()
                .at("/org/bluez", MockAgentManager { state: Arc::clone(&state) })
                .await
                .unwrap();
            mock_conn
                .object_server()
                .at("/org/bluez/hci0", MockAdapter { state: Arc::clone(&state) })
                .await
                .unwrap();
            mock_conn
                .object_server()
                .at(
                    "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF",
                    MockDevice {
                        state: Arc::clone(&state),
                        conn: mock_conn.clone(),
                        cancel_notify: cancel_tx,
                        cancel_wait: cancel_rx,
                    },
                )
                .await
                .unwrap();

            // 1. Single-RPC GetManagedObjects query + adapter power/discoverable mutations.
            let snap0 = query_snapshot_on(&client_conn, &mock_dest, Duration::from_secs(2)).await;
            assert!(snap0.daemon_reachable);
            assert!(!snap0.powered);
            assert_eq!(snap0.devices.len(), 1);
            assert_eq!(snap0.devices[0].battery_pct, Some(88));

            assert!(
                set_adapter_bool_on(&client_conn, &mock_dest, "Powered", true, Duration::from_secs(2))
                    .await
            );
            assert!(
                set_adapter_bool_on(
                    &client_conn,
                    &mock_dest,
                    "Discoverable",
                    true,
                    Duration::from_secs(2),
                )
                .await
            );
            let snap1 = query_snapshot_on(&client_conn, &mock_dest, Duration::from_secs(2)).await;
            assert!(snap1.powered && snap1.discoverable);

            // 2. RequestConfirmation with zero-padded 6-digit passkey (`004821`).
            let (prompt_tx, prompt_rx) = mpsc::channel();
            let (input_tx, input_rx) = mpsc::channel();
            let responder = thread::spawn(move || {
                let p = prompt_rx.recv_timeout(Duration::from_secs(3)).expect("confirm prompt");
                assert_eq!(p, BtPairPrompt::Confirm("004821".into()));
                input_tx.send("yes".into()).unwrap();
            });
            let outcome = run_pairing_session_on(
                &client_conn,
                &mock_dest,
                "AA:BB:CC:DD:EE:FF",
                "Test Keyboard",
                input_rx,
                move |p| {
                    let _ = prompt_tx.send(p);
                },
                Duration::from_secs(5),
            )
            .await;
            responder.join().unwrap();
            assert!(outcome.ok, "{}", outcome.message);
            assert!(state.lock().unwrap().paired);
            assert!(state.lock().unwrap().unregistered);

            // 3. DisplayPasskey completes without host input & zero-pads leading zeros.
            state.lock().unwrap().pair_mode = MockPairMode::DisplayPasskey(378185);
            let (prompt_tx, prompt_rx) = mpsc::channel();
            let (_input_tx, input_rx) = mpsc::channel();
            let outcome = run_pairing_session_on(
                &client_conn,
                &mock_dest,
                "AA:BB:CC:DD:EE:FF",
                "Test Keyboard",
                input_rx,
                move |p| {
                    let _ = prompt_tx.send(p);
                },
                Duration::from_secs(5),
            )
            .await;
            assert!(outcome.ok, "{}", outcome.message);
            assert_eq!(
                prompt_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
                BtPairPrompt::DisplayPasskey("378185".into())
            );

            // 4. RequestPinCode round-trip.
            state.lock().unwrap().pair_mode = MockPairMode::Pin;
            let (prompt_tx, prompt_rx) = mpsc::channel();
            let (input_tx, input_rx) = mpsc::channel();
            let pin_responder = thread::spawn(move || {
                let p = prompt_rx.recv_timeout(Duration::from_secs(3)).expect("pin prompt");
                assert_eq!(p, BtPairPrompt::Pin);
                input_tx.send("4821".into()).unwrap();
            });
            let outcome = run_pairing_session_on(
                &client_conn,
                &mock_dest,
                "AA:BB:CC:DD:EE:FF",
                "Test Keyboard",
                input_rx,
                move |p| {
                    let _ = prompt_tx.send(p);
                },
                Duration::from_secs(5),
            )
            .await;
            pin_responder.join().unwrap();
            assert!(outcome.ok, "{}", outcome.message);

            // 5. User cancel triggers CancelPairing cleanly without deadlock.
            state.lock().unwrap().pair_mode = MockPairMode::WaitCancel;
            state.lock().unwrap().cancel_called = false;
            let (prompt_tx, prompt_rx) = mpsc::channel();
            let (input_tx, input_rx) = mpsc::channel();
            let cancel_thread = thread::spawn(move || {
                let p = prompt_rx.recv_timeout(Duration::from_secs(3)).expect("display prompt");
                assert_eq!(p, BtPairPrompt::DisplayPasskey("004821".into()));
                input_tx.send("__cancel__".into()).unwrap();
            });
            let outcome = run_pairing_session_on(
                &client_conn,
                &mock_dest,
                "AA:BB:CC:DD:EE:FF",
                "Test Keyboard",
                input_rx,
                move |p| {
                    let _ = prompt_tx.send(p);
                },
                Duration::from_secs(5),
            )
            .await;
            cancel_thread.join().unwrap();
            assert!(!outcome.ok);
            assert!(outcome.message.contains("cancelled"));
            assert!(state.lock().unwrap().cancel_called);

            // 5b. Agent requests for a different device must be rejected without prompting.
            state.lock().unwrap().pair_mode = MockPairMode::WrongDevice;
            let (prompt_tx, prompt_rx) = mpsc::channel();
            let (_input_tx, input_rx) = mpsc::channel();
            let outcome = run_pairing_session_on(
                &client_conn,
                &mock_dest,
                "AA:BB:CC:DD:EE:FF",
                "Test Keyboard",
                input_rx,
                move |p| {
                    let _ = prompt_tx.send(p);
                },
                Duration::from_secs(5),
            )
            .await;
            assert!(!outcome.ok, "wrong-device agent request must fail pairing");
            assert!(
                prompt_rx.try_recv().is_err(),
                "agent must not prompt for a different device"
            );

            // 6. Trust + Connect actions over native D-Bus.
            assert!(
                device_action_on(
                    &client_conn,
                    &mock_dest,
                    "AA:BB:CC:DD:EE:FF",
                    "trust",
                    Duration::from_secs(2),
                )
                .await
            );
            assert!(
                device_action_on(
                    &client_conn,
                    &mock_dest,
                    "AA:BB:CC:DD:EE:FF",
                    "connect",
                    Duration::from_secs(2),
                )
                .await
            );
            let snap2 = query_snapshot_on(&client_conn, &mock_dest, Duration::from_secs(2)).await;
            assert!(snap2.devices[0].trusted && snap2.devices[0].connected);
        });
    }
}
