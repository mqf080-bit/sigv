//! Event-driven D-Bus integration (`zbus 5` + `async-io`, zero `tokio`) for SIGV M4:
//! - `org.mpris.MediaPlayer2.*` (track metadata, cover art URL, playback status, transport)
//! - `org.freedesktop.UPower` (battery percentage, charging state, time to empty)
//! - `org.freedesktop.NetworkManager` (Wi-Fi enabled toggle & connection type)
//! - `org.bluez` (Bluetooth adapter power & alias)
//! - `org.kde.StatusNotifierWatcher` (SNI tray items & registration signals)
//!
//! Automatically connects to the isolated private session bus when `SIGV_ISOLATED=1`
//! (matching `dev/mock-bus/mock_bus.py`), and uses standard system + session buses on real Linux.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;

use futures_lite::StreamExt;
use zbus::names::InterfaceName;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream};

use crate::{
    BluetoothSnapshot, MediaSnapshot, NetworkSnapshot, PlaybackStatus, SystemSnapshot, TrayItem,
};

/// Imperative hardware/media control command dispatched from UI clicks into the async D-Bus worker.
#[derive(Debug, Clone)]
pub enum SysCommand {
    MediaPlayPause,
    MediaNext,
    MediaPrevious,
    SetWifiEnabled(bool),
    SetBluetoothPowered(bool),
    RefreshAll,
}

/// Handle to the background event-driven D-Bus state synchronizer.
pub struct SystemBusClient {
    snapshot: Arc<Mutex<SystemSnapshot>>,
    cmd_tx: async_channel::Sender<SysCommand>,
}

impl SystemBusClient {
    pub fn snapshot(&self) -> SystemSnapshot {
        self.snapshot
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn send(&self, cmd: SysCommand) {
        let _ = self.cmd_tx.try_send(cmd);
    }
}

/// Spawn the background event-driven D-Bus monitor thread.
/// Calls `on_change` whenever any hardware, media, or tray property updates.
pub fn spawn_system_bus(on_change: Arc<dyn Fn() + Send + Sync>) -> SystemBusClient {
    let snapshot = Arc::new(Mutex::new(SystemSnapshot::default()));
    let (cmd_tx, cmd_rx) = async_channel::unbounded::<SysCommand>();

    let snap_bg = Arc::clone(&snapshot);
    let _ = thread::Builder::new()
        .name("sigv-dbus-sys".into())
        .spawn(move || {
            futures_lite::future::block_on(async move {
                run_bus_loop(snap_bg, cmd_rx, on_change).await;
            });
        });

    SystemBusClient { snapshot, cmd_tx }
}

async fn run_bus_loop(
    snapshot: Arc<Mutex<SystemSnapshot>>,
    cmd_rx: async_channel::Receiver<SysCommand>,
    on_change: Arc<dyn Fn() + Send + Sync>,
) {
    let Ok(session) = Connection::session().await else {
        eprintln!("[sigv-sys] session D-Bus unavailable; system telemetry idle");
        return;
    };

    let isolated = std::env::var("SIGV_ISOLATED").as_deref() == Ok("1");
    let hw_bus = if isolated {
        session.clone()
    } else {
        Connection::system().await.unwrap_or_else(|_| session.clone())
    };

    // Initial one-shot hydration of all system services
    if refresh_all(&session, &hw_bus, &snapshot).await {
        on_change();
    }

    // Subscribe strictly to target signals on a dedicated connection stream (NEVER self-replies!)
    let mut sess_stream = MessageStream::from(&session);
    let _ = add_signal_match(&session, "org.freedesktop.DBus.Properties", "PropertiesChanged").await;
    let _ = add_signal_match(
        &session,
        "org.kde.StatusNotifierWatcher",
        "StatusNotifierItemRegistered",
    )
    .await;
    let _ = add_signal_match(
        &session,
        "org.kde.StatusNotifierWatcher",
        "StatusNotifierItemUnregistered",
    )
    .await;
    let _ = add_signal_match(&session, "org.freedesktop.DBus", "NameOwnerChanged").await;

    let mut hw_stream = if !isolated {
        let _ = add_signal_match(&hw_bus, "org.freedesktop.DBus.Properties", "PropertiesChanged").await;
        Some(MessageStream::from(&hw_bus))
    } else {
        None
    };

    let is_relevant_signal = |msg: &zbus::Message| -> bool {
        if msg.message_type() != zbus::message::Type::Signal {
            return false;
        }
        let hdr = msg.header();
        let member = hdr.member().map(|m| m.as_str()).unwrap_or("");
        matches!(
            member,
            "PropertiesChanged"
                | "StatusNotifierItemRegistered"
                | "StatusNotifierItemUnregistered"
                | "NameOwnerChanged"
        )
    };

    loop {
        enum Wake {
            Cmd(SysCommand),
            SessionMsg(zbus::Message),
            HwMsg(zbus::Message),
            Closed,
        }

        let wake = futures_lite::future::race(
            async {
                match cmd_rx.recv().await {
                    Ok(c) => Wake::Cmd(c),
                    Err(_) => Wake::Closed,
                }
            },
            futures_lite::future::race(
                async {
                    match sess_stream.next().await {
                        Some(Ok(msg)) => Wake::SessionMsg(msg),
                        Some(Err(_)) => Wake::Closed,
                        None => Wake::Closed,
                    }
                },
                async {
                    if let Some(s) = &mut hw_stream {
                        match s.next().await {
                            Some(Ok(msg)) => Wake::HwMsg(msg),
                            Some(Err(_)) => Wake::Closed,
                            None => Wake::Closed,
                        }
                    } else {
                        futures_lite::future::pending::<Wake>().await
                    }
                },
            ),
        )
        .await;

        match wake {
            Wake::Closed => break,
            Wake::Cmd(cmd) => {
                handle_command(&session, &hw_bus, &snapshot, cmd).await;
                if refresh_all(&session, &hw_bus, &snapshot).await {
                    on_change();
                }
            }
            Wake::SessionMsg(msg) | Wake::HwMsg(msg) => {
                // CRITICAL: Ignore MethodReturn replies produced by our own refresh_all() queries
                // to prevent an infinite D-Bus self-wakeup storm!
                let mut should_refresh = is_relevant_signal(&msg);
                while let Some(Some(Ok(queued))) =
                    futures_lite::future::poll_once(sess_stream.next()).await
                {
                    should_refresh |= is_relevant_signal(&queued);
                }
                if let Some(s) = &mut hw_stream {
                    while let Some(Some(Ok(queued))) =
                        futures_lite::future::poll_once(s.next()).await
                    {
                        should_refresh |= is_relevant_signal(&queued);
                    }
                }
                if should_refresh && refresh_all(&session, &hw_bus, &snapshot).await {
                    on_change();
                }
            }
        }
    }
}

async fn add_signal_match(conn: &Connection, iface: &str, member: &str) -> zbus::Result<()> {
    let iface_name = InterfaceName::try_from(iface)?;
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(iface_name)?
        .member(member)?
        .build();
    let proxy = zbus::fdo::DBusProxy::new(conn).await?;
    proxy.add_match_rule(rule).await?;
    Ok(())
}

async fn handle_command(
    session: &Connection,
    hw_bus: &Connection,
    snapshot: &Arc<Mutex<SystemSnapshot>>,
    cmd: SysCommand,
) {
    match cmd {
        SysCommand::MediaPlayPause | SysCommand::MediaNext | SysCommand::MediaPrevious => {
            let player = snapshot
                .lock()
                .ok()
                .map(|g| g.media.player.clone())
                .unwrap_or_default();
            let target = if player.is_empty() {
                find_mpris_player(session).await
            } else {
                Some(player)
            };
            if let Some(dest) = target {
                let method = match cmd {
                    SysCommand::MediaPlayPause => "PlayPause",
                    SysCommand::MediaNext => "Next",
                    SysCommand::MediaPrevious => "Previous",
                    _ => return,
                };
                let _ = session
                    .call_method(
                        Some(dest.as_str()),
                        "/org/mpris/MediaPlayer2",
                        Some("org.mpris.MediaPlayer2.Player"),
                        method,
                        &(),
                    )
                    .await;
            }
        }
        SysCommand::SetWifiEnabled(enabled) => {
            let _ = hw_bus
                .call_method(
                    Some("org.freedesktop.NetworkManager"),
                    "/org/freedesktop/NetworkManager",
                    Some("org.freedesktop.DBus.Properties"),
                    "Set",
                    &(
                        "org.freedesktop.NetworkManager",
                        "WirelessEnabled",
                        Value::from(enabled),
                    ),
                )
                .await;
        }
        SysCommand::SetBluetoothPowered(powered) => {
            let _ = hw_bus
                .call_method(
                    Some("org.bluez"),
                    "/org/bluez/hci0",
                    Some("org.freedesktop.DBus.Properties"),
                    "Set",
                    &("org.bluez.Adapter1", "Powered", Value::from(powered)),
                )
                .await;
        }
        SysCommand::RefreshAll => {}
    }
}

async fn refresh_all(
    session: &Connection,
    hw_bus: &Connection,
    snapshot: &Arc<Mutex<SystemSnapshot>>,
) -> bool {
    let media = read_mpris(session).await;
    let tray = read_sni_tray(session).await;
    let battery = read_upower(hw_bus).await;
    let network = read_network_manager(hw_bus).await;
    let bluetooth = read_bluez(hw_bus).await;

    if let Ok(mut guard) = snapshot.lock() {
        let mut next = guard.clone();
        if let Some(m) = media {
            next.media = m;
        }
        if let Some(t) = tray {
            next.tray_items = t;
        }
        if let Some(b) = battery {
            next.battery = b;
        }
        if let Some(n) = network {
            next.network = n;
        }
        if let Some(bt) = bluetooth {
            next.bluetooth = bt;
        }
        if next != *guard {
            *guard = next;
            return true;
        }
    }
    false
}

async fn get_prop(
    conn: &Connection,
    dest: &str,
    path: &str,
    iface: &str,
    prop: &str,
) -> Option<OwnedValue> {
    let reply = conn
        .call_method(
            Some(dest),
            path,
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &(iface, prop),
        )
        .await
        .ok()?;
    reply.body().deserialize::<OwnedValue>().ok()
}

async fn find_mpris_player(session: &Connection) -> Option<String> {
    let proxy = zbus::fdo::DBusProxy::new(session).await.ok()?;
    let names = proxy.list_names().await.ok()?;
    let mut candidates: Vec<String> = names
        .into_iter()
        .map(|n| n.to_string())
        .filter(|s| s.starts_with("org.mpris.MediaPlayer2."))
        .collect();
    candidates.sort();
    candidates.into_iter().next()
}

async fn read_mpris(session: &Connection) -> Option<MediaSnapshot> {
    let player = find_mpris_player(session).await?;
    let path = "/org/mpris/MediaPlayer2";
    let iface = "org.mpris.MediaPlayer2.Player";

    let status_str = get_prop(session, &player, path, iface, "PlaybackStatus")
        .await
        .and_then(|v| String::try_from(v).ok())
        .unwrap_or_else(|| "Stopped".into());
    let status = match status_str.as_str() {
        "Playing" => PlaybackStatus::Playing,
        "Paused" => PlaybackStatus::Paused,
        _ => PlaybackStatus::Stopped,
    };

    let position_us = get_prop(session, &player, path, iface, "Position")
        .await
        .and_then(|v| i64::try_from(v).ok())
        .unwrap_or(0)
        .max(0) as u64;

    let mut snap = MediaSnapshot {
        player: player.clone(),
        status,
        position_us,
        ..Default::default()
    };

    if let Some(meta_val) = get_prop(session, &player, path, iface, "Metadata").await
        && let Ok(map) = HashMap::<String, OwnedValue>::try_from(meta_val)
    {
        if let Some(v) = map.get("xesam:title")
            && let Ok(s) = String::try_from(v.try_clone().ok()?)
        {
            snap.title = s;
        }
        if let Some(v) = map.get("xesam:album")
            && let Ok(s) = String::try_from(v.try_clone().ok()?)
        {
            snap.album = s;
        }
        if let Some(v) = map.get("xesam:artist")
            && let Ok(arr) = Vec::<String>::try_from(v.try_clone().ok()?)
        {
            snap.artist = arr.join(", ");
        }
        if let Some(v) = map.get("mpris:artUrl")
            && let Ok(s) = String::try_from(v.try_clone().ok()?)
            && !s.is_empty()
        {
            snap.art_url = Some(s);
        }
        if let Some(v) = map.get("mpris:length") {
            let len = i64::try_from(v.try_clone().ok()?)
                .ok()
                .map(|x| x.max(0) as u64)
                .or_else(|| u64::try_from(v.try_clone().ok()?).ok())
                .unwrap_or(0);
            snap.length_us = len;
        }
        if let Some(v) = map.get("mpris:trackid") {
            let _ = OwnedObjectPath::try_from(v.try_clone().ok()?);
        }
    }

    Some(snap)
}

async fn read_upower(hw_bus: &Connection) -> Option<crate::BatterySnapshot> {
    let dest = "org.freedesktop.UPower";
    let path = "/org/freedesktop/UPower/devices/DisplayDevice";
    let iface = "org.freedesktop.UPower.Device";

    let pct = get_prop(hw_bus, dest, path, iface, "Percentage")
        .await
        .and_then(|v| f64::try_from(v).ok())?;
    let state = get_prop(hw_bus, dest, path, iface, "State")
        .await
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(2);
    let tte = get_prop(hw_bus, dest, path, iface, "TimeToEmpty")
        .await
        .and_then(|v| i64::try_from(v).ok())
        .unwrap_or(0);

    Some(crate::BatterySnapshot {
        percentage: pct.clamp(0.0, 100.0),
        charging: matches!(state, 1 | 4),
        time_to_empty_secs: tte,
    })
}

async fn read_network_manager(hw_bus: &Connection) -> Option<NetworkSnapshot> {
    let dest = "org.freedesktop.NetworkManager";
    let path = "/org/freedesktop/NetworkManager";
    let iface = "org.freedesktop.NetworkManager";

    let wifi_enabled = get_prop(hw_bus, dest, path, iface, "WirelessEnabled")
        .await
        .and_then(|v| bool::try_from(v).ok())?;
    let state = get_prop(hw_bus, dest, path, iface, "State")
        .await
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(70);
    let primary_type = get_prop(hw_bus, dest, path, iface, "PrimaryConnectionType")
        .await
        .and_then(|v| String::try_from(v).ok())
        .unwrap_or_else(|| "802-11-wireless".into());

    let connected = state >= 50;
    let label = if !wifi_enabled {
        "Off".into()
    } else if primary_type.contains("ethernet") {
        "Wired LAN".into()
    } else if connected {
        "SIGV-5G · 866M".into()
    } else {
        "Disconnected".into()
    };

    Some(NetworkSnapshot {
        wifi_enabled,
        connected,
        primary_type,
        label,
    })
}

async fn read_bluez(hw_bus: &Connection) -> Option<BluetoothSnapshot> {
    let dest = "org.bluez";
    let path = "/org/bluez/hci0";
    let iface = "org.bluez.Adapter1";

    let powered = get_prop(hw_bus, dest, path, iface, "Powered")
        .await
        .and_then(|v| bool::try_from(v).ok())?;
    let alias = get_prop(hw_bus, dest, path, iface, "Alias")
        .await
        .and_then(|v| String::try_from(v).ok())
        .unwrap_or_else(|| "Bluetooth".into());

    Some(BluetoothSnapshot { powered, alias })
}

async fn read_sni_tray(session: &Connection) -> Option<Vec<TrayItem>> {
    let raw = get_prop(
        session,
        "org.kde.StatusNotifierWatcher",
        "/StatusNotifierWatcher",
        "org.kde.StatusNotifierWatcher",
        "RegisteredStatusNotifierItems",
    )
    .await?;
    let items = Vec::<String>::try_from(raw).ok()?;
    Some(
        items
            .into_iter()
            .map(|id| {
                let clean = id
                    .split('/')
                    .next()
                    .unwrap_or(&id)
                    .rsplit('.')
                    .next()
                    .unwrap_or(&id)
                    .to_string();
                TrayItem {
                    id,
                    label: clean,
                    active: true,
                }
            })
            .collect(),
    )
}
