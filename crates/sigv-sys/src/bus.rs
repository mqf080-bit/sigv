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
use std::time::Duration;

use futures_lite::StreamExt;
use zbus::names::{BusName, InterfaceName};
use zbus::zvariant::{OwnedFd, OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream};

use crate::dbusmenu::{TrayMenuSnapshot, fetch_dbus_menu, trigger_dbus_menu_item};
use crate::isolation::{HardwarePolicy, LiveDomain};
use crate::sni::{
    activate_sni_item, maybe_host_sni_watcher, prune_vanished_sni_owner, read_all_sni_items,
};
use crate::{
    BluetoothSnapshot, LoopStatus, MediaSnapshot, MprisPlayerInfo, NetworkSnapshot,
    PlaybackStatus, PowerProfile, SystemPowerAction, SystemSnapshot,
};

/// Imperative hardware/media control command dispatched from UI clicks into the async D-Bus worker.
#[derive(Debug, Clone)]
pub enum SysCommand {
    MediaPlayPause,
    MediaNext,
    MediaPrevious,
    MediaSetPosition {
        position_us: i64,
    },
    MediaSetShuffle(bool),
    MediaSetLoopStatus(LoopStatus),
    MediaSelectPlayer(String),
    SetWifiEnabled(bool),
    SetBluetoothPowered(bool),
    SetBacklightPct(u32),
    SetPowerProfile(PowerProfile),
    SystemPower(SystemPowerAction),
    SystemSuspend,
    SetInhibitLock(bool),
    SetLidInhibit(bool),
    TrayActivate {
        service: String,
        object_path: String,
        x: i32,
        y: i32,
    },
    TraySecondaryActivate {
        service: String,
        object_path: String,
        x: i32,
        y: i32,
    },
    TrayMenuFetch {
        item_id: String,
        service: String,
        menu_path: String,
    },
    TrayMenuEvent {
        service: String,
        menu_path: String,
        menu_item_id: i32,
    },
    RefreshNetwork,
    RefreshBluetooth,
    RefreshAll,
}

#[derive(Debug, Clone, Copy, Default)]
struct RefreshMask {
    media: bool,
    tray: bool,
    battery: bool,
    network: bool,
    bluetooth: bool,
    power_profile: bool,
}

impl RefreshMask {
    const ALL: Self = Self {
        media: true,
        tray: true,
        battery: true,
        network: true,
        bluetooth: true,
        power_profile: true,
    };

    const fn any(self) -> bool {
        self.media
            || self.tray
            || self.battery
            || self.network
            || self.bluetooth
            || self.power_profile
    }

    fn merge(&mut self, other: Self) {
        self.media |= other.media;
        self.tray |= other.tray;
        self.battery |= other.battery;
        self.network |= other.network;
        self.bluetooth |= other.bluetooth;
        self.power_profile |= other.power_profile;
    }
}

const DBUS_METHOD_TIMEOUT: Duration = Duration::from_millis(1800);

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
    let cmd_tx_bg = cmd_tx.clone();
    let _ = thread::Builder::new()
        .name("sigv-dbus-sys".into())
        .spawn(move || {
            futures_lite::future::block_on(async move {
                run_bus_loop(snap_bg, cmd_tx_bg, cmd_rx, on_change).await;
            });
        });

    SystemBusClient { snapshot, cmd_tx }
}

struct BusRoutes {
    policy: HardwarePolicy,
    private_session: Connection,
    host_session: Option<Connection>,
    real_system: Option<Connection>,
    local_sni_watcher: Option<Arc<Mutex<Vec<String>>>>,
    preferred_player: Mutex<Option<String>>,
    idle_inhibit_fd: Mutex<Option<OwnedFd>>,
    lid_inhibit_fd: Mutex<Option<OwnedFd>>,
}

impl BusRoutes {
    fn session_for(&self, domain: LiveDomain) -> &Connection {
        if self.policy.is_live(domain)
            && let Some(host) = &self.host_session
        {
            host
        } else {
            &self.private_session
        }
    }

    fn hw_for(&self, domain: LiveDomain) -> &Connection {
        if self.policy.is_live(domain)
            && let Some(sys) = &self.real_system
        {
            sys
        } else {
            &self.private_session
        }
    }
}

async fn run_bus_loop(
    snapshot: Arc<Mutex<SystemSnapshot>>,
    cmd_tx: async_channel::Sender<SysCommand>,
    cmd_rx: async_channel::Receiver<SysCommand>,
    on_change: Arc<dyn Fn() + Send + Sync>,
) {
    let Ok(private_session) = (match zbus::connection::Builder::session() {
        Ok(b) => b.method_timeout(DBUS_METHOD_TIMEOUT).build().await,
        Err(err) => Err(err),
    }) else {
        eprintln!("[sigv-sys] session D-Bus unavailable; system telemetry idle");
        return;
    };

    let policy = HardwarePolicy::from_env();
    eprintln!("[sigv-sys] hardware policy: {}", policy.summary());

    let host_session = if policy.needs_host_session_bus()
        && let Some(addr) = policy.host_session_bus.as_deref()
    {
        match zbus::connection::Builder::address(addr) {
            Ok(b) => match b.method_timeout(DBUS_METHOD_TIMEOUT).build().await {
                Ok(c) => Some(c),
                Err(err) => {
                    eprintln!("[sigv-sys] host session bus connect failed ({err}); falling back to private bus");
                    None
                }
            },
            Err(err) => {
                eprintln!("[sigv-sys] invalid SIGV_HOST_SESSION_BUS ({err}); falling back to private bus");
                None
            }
        }
    } else {
        None
    };

    let real_system = if policy.needs_real_system_bus() {
        match zbus::connection::Builder::system() {
            Ok(b) => match b.method_timeout(DBUS_METHOD_TIMEOUT).build().await {
                Ok(c) => Some(c),
                Err(err) => {
                    eprintln!("[sigv-sys] system D-Bus unavailable ({err}); falling back to private bus");
                    None
                }
            },
            Err(err) => {
                eprintln!("[sigv-sys] system D-Bus builder failed ({err}); falling back to private bus");
                None
            }
        }
    } else {
        None
    };

    // Host built-in org.kde.StatusNotifierWatcher ONLY when no watcher owns the tray session bus
    // (standalone Niri / Arch VM). Under KDE or mock_bus, automatically yields as a passive host!
    let tray_bus_ref = if policy.is_live(LiveDomain::Tray)
        && let Some(hs) = &host_session
    {
        hs
    } else {
        &private_session
    };
    let sni_wake_tx = cmd_tx.clone();
    let local_sni_watcher = maybe_host_sni_watcher(
        tray_bus_ref,
        Arc::new(move || {
            let _ = sni_wake_tx.try_send(SysCommand::RefreshAll);
        }),
    )
    .await;

    let routes = BusRoutes {
        policy,
        private_session,
        host_session,
        real_system,
        local_sni_watcher,
        preferred_player: Mutex::new(None),
        idle_inhibit_fd: Mutex::new(None),
        lid_inhibit_fd: Mutex::new(None),
    };

    // Initial one-shot hydration of all system services
    let init_changed = refresh_masked(&routes, &snapshot, RefreshMask::ALL).await;
    if let Ok(mut guard) = snapshot.lock() {
        guard.hydrated = true;
    }
    if init_changed {
        on_change();
    }

    // Subscribe strictly to target signals on dedicated connection streams (NEVER self-replies!)
    let mut sess_stream = MessageStream::from(&routes.private_session);
    subscribe_session_signals(&routes.private_session).await;

    let mut host_sess_stream = if let Some(hs) = &routes.host_session {
        subscribe_session_signals(hs).await;
        Some(MessageStream::from(hs))
    } else {
        None
    };

    let mut hw_stream = if let Some(sys) = &routes.real_system {
        subscribe_system_signals(sys).await;
        Some(MessageStream::from(sys))
    } else {
        None
    };

    loop {
        // Prioritize user UI commands ahead of any queued D-Bus signal burst so toggle clicks
        // are never starved by rapid NetworkManager/BlueZ/tray signal floods.
        while let Ok(cmd) = cmd_rx.try_recv() {
            let (direct_changed, mask) =
                handle_command(&routes, &snapshot, &cmd_tx, cmd).await;
            let refreshed = if mask.any() {
                refresh_masked(&routes, &snapshot, mask).await
            } else {
                false
            };
            if direct_changed || refreshed {
                on_change();
            }
        }

        enum Wake {
            Cmd(SysCommand),
            Signal(zbus::Message),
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
                        Some(Ok(msg)) => Wake::Signal(msg),
                        Some(Err(_)) | None => Wake::Closed,
                    }
                },
                futures_lite::future::race(
                    async {
                        if let Some(s) = &mut host_sess_stream {
                            match s.next().await {
                                Some(Ok(msg)) => Wake::Signal(msg),
                                Some(Err(_)) | None => futures_lite::future::pending::<Wake>().await,
                            }
                        } else {
                            futures_lite::future::pending::<Wake>().await
                        }
                    },
                    async {
                        if let Some(s) = &mut hw_stream {
                            match s.next().await {
                                Some(Ok(msg)) => Wake::Signal(msg),
                                Some(Err(_)) | None => futures_lite::future::pending::<Wake>().await,
                            }
                        } else {
                            futures_lite::future::pending::<Wake>().await
                        }
                    },
                ),
            ),
        )
        .await;

        match wake {
            Wake::Closed => break,
            Wake::Cmd(cmd) => {
                let (direct_changed, mask) =
                    handle_command(&routes, &snapshot, &cmd_tx, cmd).await;
                let refreshed = if mask.any() {
                    refresh_masked(&routes, &snapshot, mask).await
                } else {
                    false
                };
                if direct_changed || refreshed {
                    on_change();
                }
            }
            Wake::Signal(msg) => {
                // CRITICAL: Ignore MethodReturn replies produced by our own queries to prevent
                // self-wakeup storms, and only refresh the exact domain(s) matching the signal.
                if let Some(store) = &routes.local_sni_watcher {
                    maybe_prune_from_signal(store, &msg);
                }
                let mut mask = classify_signal_mask(&msg);
                while let Some(Some(Ok(queued))) =
                    futures_lite::future::poll_once(sess_stream.next()).await
                {
                    if let Some(store) = &routes.local_sni_watcher {
                        maybe_prune_from_signal(store, &queued);
                    }
                    mask.merge(classify_signal_mask(&queued));
                }
                if let Some(s) = &mut host_sess_stream {
                    while let Some(Some(Ok(queued))) =
                        futures_lite::future::poll_once(s.next()).await
                    {
                        mask.merge(classify_signal_mask(&queued));
                    }
                }
                if let Some(s) = &mut hw_stream {
                    while let Some(Some(Ok(queued))) =
                        futures_lite::future::poll_once(s.next()).await
                    {
                        mask.merge(classify_signal_mask(&queued));
                    }
                }
                if mask.any() && refresh_masked(&routes, &snapshot, mask).await {
                    on_change();
                }
            }
        }
    }
}

fn classify_signal_mask(msg: &zbus::Message) -> RefreshMask {
    if msg.message_type() != zbus::message::Type::Signal {
        return RefreshMask::default();
    }
    let hdr = msg.header();
    let member = hdr.member().map(|m| m.as_str()).unwrap_or("");
    let path = hdr.path().map(|p| p.as_str()).unwrap_or("");
    let mut mask = RefreshMask::default();

    match member {
        "Seeked" => mask.media = true,
        // logind emits this immediately before suspend and again after resume.
        // Re-read every system domain on resume so stale UPower/lid/network state
        // cannot survive a suspend-resume cycle.
        "PrepareForSleep" => mask = RefreshMask::ALL,
        "StatusNotifierItemRegistered"
        | "StatusNotifierItemUnregistered"
        | "NewIcon"
        | "NewAttentionIcon"
        | "NewTitle"
        | "NewStatus"
        | "NewToolTip" => mask.tray = true,
        "StateChanged" => {
            if path.starts_with("/org/freedesktop/NetworkManager") {
                mask.network = true;
            }
        }
        "PropertiesChanged" => {
            if path.starts_with("/org/freedesktop/NetworkManager") {
                mask.network = true;
            } else if path.starts_with("/org/bluez") {
                mask.bluetooth = true;
            } else if path.starts_with("/org/freedesktop/UPower/PowerProfiles")
                || path.starts_with("/net/hadess/PowerProfiles")
            {
                mask.power_profile = true;
            } else if path.starts_with("/org/freedesktop/UPower") {
                mask.battery = true;
            } else if path.starts_with("/org/mpris/MediaPlayer2") {
                mask.media = true;
            } else if path.contains("StatusNotifier") || path.starts_with("/org/ayatana") {
                mask.tray = true;
            }
        }
        "NameOwnerChanged" => {
            if let Ok((name, _, _)) = msg.body().deserialize::<(String, String, String)>() {
                if name.starts_with("org.mpris.MediaPlayer2.") {
                    mask.media = true;
                } else if name.contains("StatusNotifier") || name.starts_with(':') {
                    mask.tray = true;
                }
            }
        }
        _ => {}
    }
    mask
}

async fn subscribe_system_signals(conn: &Connection) {
    for (sender, iface, member) in [
        (
            "org.freedesktop.NetworkManager",
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
        ),
        (
            "org.freedesktop.NetworkManager",
            "org.freedesktop.NetworkManager",
            "StateChanged",
        ),
        (
            "org.bluez",
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
        ),
        (
            "org.freedesktop.UPower",
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
        ),
        (
            "org.freedesktop.UPower.PowerProfiles",
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
        ),
        (
            "net.hadess.PowerProfiles",
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
        ),
        (
            "org.freedesktop.login1",
            "org.freedesktop.login1.Manager",
            "PrepareForSleep",
        ),
    ] {
        let _ = add_sender_signal_match(conn, sender, iface, member).await;
    }
}

async fn add_sender_signal_match(
    conn: &Connection,
    sender: &str,
    iface: &str,
    member: &str,
) -> zbus::Result<()> {
    let sender_name = BusName::try_from(sender)?;
    let iface_name = InterfaceName::try_from(iface)?;
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(sender_name)?
        .interface(iface_name)?
        .member(member)?
        .build();
    let proxy = zbus::fdo::DBusProxy::new(conn).await?;
    proxy.add_match_rule(rule).await?;
    Ok(())
}

fn maybe_prune_from_signal(store: &Arc<Mutex<Vec<String>>>, msg: &zbus::Message) {
    if msg.message_type() == zbus::message::Type::Signal
        && msg.header().member().map(|m| m.as_str()) == Some("NameOwnerChanged")
        && let Ok((name, _old_owner, new_owner)) =
            msg.body().deserialize::<(String, String, String)>()
        && new_owner.is_empty()
    {
        let _ = prune_vanished_sni_owner(store, &name);
    }
}

async fn subscribe_session_signals(conn: &Connection) {
    let _ = add_signal_match(conn, "org.freedesktop.DBus.Properties", "PropertiesChanged").await;
    let _ = add_signal_match(conn, "org.mpris.MediaPlayer2.Player", "Seeked").await;
    let _ = add_signal_match(
        conn,
        "org.kde.StatusNotifierWatcher",
        "StatusNotifierItemRegistered",
    )
    .await;
    let _ = add_signal_match(
        conn,
        "org.kde.StatusNotifierWatcher",
        "StatusNotifierItemUnregistered",
    )
    .await;
    for member in ["NewIcon", "NewAttentionIcon", "NewTitle", "NewStatus"] {
        let _ = add_signal_match(conn, "org.kde.StatusNotifierItem", member).await;
    }
    let _ = add_signal_match(conn, "org.freedesktop.DBus", "NameOwnerChanged").await;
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

fn schedule_delayed_cmd(
    cmd_tx: &async_channel::Sender<SysCommand>,
    delay_ms: u64,
    cmd: SysCommand,
) {
    let tx = cmd_tx.clone();
    let _ = thread::Builder::new()
        .name("sigv-dbus-reconcile".into())
        .spawn(move || {
            thread::sleep(Duration::from_millis(delay_ms));
            let _ = tx.try_send(cmd);
        });
}

async fn find_bluez_adapter_path(bt_bus: &Connection) -> String {
    if get_prop(
        bt_bus,
        "org.bluez",
        "/org/bluez/hci0",
        "org.bluez.Adapter1",
        "Powered",
    )
    .await
    .is_some()
    {
        return "/org/bluez/hci0".into();
    }
    if let Ok(reply) = bt_bus
        .call_method(
            Some("org.bluez"),
            "/",
            Some("org.freedesktop.DBus.ObjectManager"),
            "GetManagedObjects",
            &(),
        )
        .await
        && let Ok(objects) = reply.body().deserialize::<HashMap<
            OwnedObjectPath,
            HashMap<String, HashMap<String, OwnedValue>>,
        >>()
    {
        for (path, ifaces) in objects {
            if ifaces.contains_key("org.bluez.Adapter1") {
                return path.as_str().to_string();
            }
        }
    }
    "/org/bluez/hci0".into()
}

async fn handle_command(
    routes: &BusRoutes,
    snapshot: &Arc<Mutex<SystemSnapshot>>,
    cmd_tx: &async_channel::Sender<SysCommand>,
    cmd: SysCommand,
) -> (bool, RefreshMask) {
    let mut mask = RefreshMask::default();
    match cmd {
        SysCommand::MediaPlayPause | SysCommand::MediaNext | SysCommand::MediaPrevious => {
            let media_bus = routes.session_for(LiveDomain::Media);
            let player = snapshot
                .lock()
                .ok()
                .map(|g| g.media.player.clone())
                .unwrap_or_default();
            let target = if player.is_empty() {
                find_mpris_player(media_bus).await
            } else {
                Some(player)
            };
            if let Some(dest) = target {
                let method = match cmd {
                    SysCommand::MediaPlayPause => "PlayPause",
                    SysCommand::MediaNext => "Next",
                    SysCommand::MediaPrevious => "Previous",
                    _ => return (false, mask),
                };
                let _ = media_bus
                    .call_method(
                        Some(dest.as_str()),
                        "/org/mpris/MediaPlayer2",
                        Some("org.mpris.MediaPlayer2.Player"),
                        method,
                        &(),
                    )
                    .await;
            }
            mask.media = true;
        }
        SysCommand::MediaSetPosition { position_us } => {
            let media_bus = routes.session_for(LiveDomain::Media);
            let (player, track_id, cur_pos) = snapshot
                .lock()
                .ok()
                .map(|g| {
                    (
                        g.media.player.clone(),
                        g.media.track_id.clone(),
                        g.media.position_us as i64,
                    )
                })
                .unwrap_or_default();
            let target = if player.is_empty() {
                find_mpris_player(media_bus).await
            } else {
                Some(player)
            };
            if let Some(dest) = target {
                let clamped = position_us.max(0);
                let mut sought = false;
                if let Some(tid) = track_id
                    && let Ok(obj_path) = OwnedObjectPath::try_from(tid)
                {
                    sought = media_bus
                        .call_method(
                            Some(dest.as_str()),
                            "/org/mpris/MediaPlayer2",
                            Some("org.mpris.MediaPlayer2.Player"),
                            "SetPosition",
                            &(obj_path, clamped),
                        )
                        .await
                        .is_ok();
                }
                if !sought {
                    let delta = clamped - cur_pos;
                    let _ = media_bus
                        .call_method(
                            Some(dest.as_str()),
                            "/org/mpris/MediaPlayer2",
                            Some("org.mpris.MediaPlayer2.Player"),
                            "Seek",
                            &(delta,),
                        )
                        .await;
                }
            }
            mask.media = true;
        }
        SysCommand::MediaSetShuffle(shuffle) => {
            let media_bus = routes.session_for(LiveDomain::Media);
            let player = snapshot
                .lock()
                .ok()
                .map(|g| g.media.player.clone())
                .unwrap_or_default();
            if let Some(dest) = (!player.is_empty()).then_some(player) {
                let _ = media_bus
                    .call_method(
                        Some(dest.as_str()),
                        "/org/mpris/MediaPlayer2",
                        Some("org.freedesktop.DBus.Properties"),
                        "Set",
                        &(
                            "org.mpris.MediaPlayer2.Player",
                            "Shuffle",
                            Value::from(shuffle),
                        ),
                    )
                    .await;
            }
            mask.media = true;
        }
        SysCommand::MediaSetLoopStatus(loop_status) => {
            let media_bus = routes.session_for(LiveDomain::Media);
            let player = snapshot
                .lock()
                .ok()
                .map(|g| g.media.player.clone())
                .unwrap_or_default();
            if let Some(dest) = (!player.is_empty()).then_some(player) {
                let _ = media_bus
                    .call_method(
                        Some(dest.as_str()),
                        "/org/mpris/MediaPlayer2",
                        Some("org.freedesktop.DBus.Properties"),
                        "Set",
                        &(
                            "org.mpris.MediaPlayer2.Player",
                            "LoopStatus",
                            Value::from(loop_status.as_mpris_str()),
                        ),
                    )
                    .await;
            }
            mask.media = true;
        }
        SysCommand::MediaSelectPlayer(bus_name) => {
            if let Ok(mut pref) = routes.preferred_player.lock() {
                *pref = (!bus_name.is_empty()).then_some(bus_name);
            }
            mask.media = true;
        }
        SysCommand::SetWifiEnabled(enabled) => {
            let net_bus = routes.hw_for(LiveDomain::Net);
            let res = net_bus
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
            if let Err(err) = res {
                eprintln!("[sigv-sys] SetWifiEnabled({enabled}) D-Bus error: {err}");
                if routes.policy.is_live(LiveDomain::Net) {
                    let _ = crate::settings_sys::set_wifi_radio(enabled);
                }
            }
            // Optimistically apply the toggle immediately so the Control Center UI flips
            // instantaneously (clearing stale SSID on Off) and a second click always reverses
            // polarity even while kernel rfkill/NetworkManager finishes transitioning.
            if let Ok(mut guard) = snapshot.lock() {
                guard.network.wifi_enabled = enabled;
                if !enabled {
                    if guard.network.primary_type.contains("ethernet") && guard.network.connected {
                        guard.network.label = "Wired LAN".into();
                    } else {
                        guard.network.connected = false;
                        guard.network.label = "Off".into();
                    }
                } else if guard.network.label == "Off" || guard.network.label == "Disconnected" {
                    guard.network.label = "Connecting…".into();
                }
            }
            if routes.policy.is_live(LiveDomain::Net) {
                schedule_delayed_cmd(cmd_tx, 500, SysCommand::RefreshNetwork);
                if enabled {
                    schedule_delayed_cmd(cmd_tx, 2500, SysCommand::RefreshNetwork);
                }
                return (true, mask);
            }
            mask.network = true;
            return (true, mask);
        }
        SysCommand::SetBluetoothPowered(powered) => {
            let bt_bus = routes.hw_for(LiveDomain::Bt);
            let adapter_path = find_bluez_adapter_path(bt_bus).await;
            let res = bt_bus
                .call_method(
                    Some("org.bluez"),
                    adapter_path.as_str(),
                    Some("org.freedesktop.DBus.Properties"),
                    "Set",
                    &("org.bluez.Adapter1", "Powered", Value::from(powered)),
                )
                .await;
            if let Err(err) = res {
                eprintln!("[sigv-sys] SetBluetoothPowered({powered}) D-Bus error: {err}");
                if routes.policy.is_live(LiveDomain::Bt) {
                    let _ = crate::settings_sys::set_bt_powered(powered);
                }
            }
            if let Ok(mut guard) = snapshot.lock() {
                guard.bluetooth.powered = powered;
                if !powered {
                    guard.bluetooth.connected_devices.clear();
                }
                guard.bluetooth.alias = if !powered {
                    "Off".into()
                } else if guard.bluetooth.connected_devices.len() > 1 {
                    format!(
                        "{} +{}",
                        guard.bluetooth.connected_devices[0],
                        guard.bluetooth.connected_devices.len() - 1
                    )
                } else if let Some(first) = guard.bluetooth.connected_devices.first() {
                    first.clone()
                } else {
                    "Ready".into()
                };
            }
            if routes.policy.is_live(LiveDomain::Bt) {
                schedule_delayed_cmd(cmd_tx, 600, SysCommand::RefreshBluetooth);
                if powered {
                    schedule_delayed_cmd(cmd_tx, 2200, SysCommand::RefreshBluetooth);
                }
                return (true, mask);
            }
            mask.bluetooth = true;
            return (true, mask);
        }
        SysCommand::SetBacklightPct(pct) => {
            if !routes.policy.is_live(LiveDomain::Backlight) {
                return (false, mask);
            }
            let clamped = pct.clamp(1, 100);
            let mut applied = false;
            if let Some((dev, _, max_raw)) = crate::audio::find_backlight_device()
                && let Some(sys_bus) = &routes.real_system
            {
                let raw_val = ((f64::from(max_raw) * f64::from(clamped)) / 100.0)
                    .round()
                    .clamp(1.0, f64::from(max_raw)) as u32;
                applied = sys_bus
                    .call_method(
                        Some("org.freedesktop.login1"),
                        "/org/freedesktop/login1/session/auto",
                        Some("org.freedesktop.login1.Session"),
                        "SetBrightness",
                        &("backlight", dev.as_str(), raw_val),
                    )
                    .await
                    .is_ok();
            }
            if !applied {
                crate::audio::set_backlight_pct(clamped);
            }
        }
        SysCommand::SetPowerProfile(profile) => {
            if routes.policy.is_live(LiveDomain::Power) {
                let mut set_ok = false;
                if let Some(sys_bus) = &routes.real_system {
                    for (dest, path, iface) in [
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
                    ] {
                        if sys_bus
                            .call_method(
                                Some(dest),
                                path,
                                Some("org.freedesktop.DBus.Properties"),
                                "Set",
                                &(iface, "ActiveProfile", Value::from(profile.as_dbus_str())),
                            )
                            .await
                            .is_ok()
                        {
                            set_ok = true;
                            break;
                        }
                    }
                }
                if !set_ok {
                    let _ = std::process::Command::new("powerprofilesctl")
                        .args(["set", profile.as_dbus_str()])
                        .status();
                }
            }
            if let Ok(mut guard) = snapshot.lock()
                && guard.power_profile != profile
            {
                guard.power_profile = profile;
                return (true, mask);
            }
        }
        SysCommand::SystemPower(action) => {
            // Double guard: NEVER reboot or power off the host from an isolated dev sandbox.
            if !routes.policy.is_live(LiveDomain::Power)
                || std::env::var_os("SIGV_ISOLATED").is_some()
            {
                eprintln!("[sigv-sys] blocked {action:?} in isolated session");
                return (false, mask);
            }
            // Logout is normally intercepted by sigv-daemon and routed to the compositor's
            // Quit action. Keep TerminateSession only as a non-Niri fallback: with SDDM it
            // kills sddm-helper and SDDM leaves the greeter down.
            let method = match action {
                SystemPowerAction::Reboot => "Reboot",
                SystemPowerAction::PowerOff => "PowerOff",
                SystemPowerAction::Logout => "TerminateSession",
            };
            if let Some(sys_bus) = &routes.real_system {
                match action {
                    SystemPowerAction::Reboot | SystemPowerAction::PowerOff => {
                        let _ = sys_bus
                            .call_method(
                                Some("org.freedesktop.login1"),
                                "/org/freedesktop/login1",
                                Some("org.freedesktop.login1.Manager"),
                                method,
                                &(false,),
                            )
                            .await;
                    }
                    SystemPowerAction::Logout => {
                        let Ok(session) = std::env::var("XDG_SESSION_ID") else {
                            eprintln!("[sigv-sys] logout blocked: XDG_SESSION_ID is unset");
                            return (false, mask);
                        };
                        if session.trim().is_empty() {
                            eprintln!("[sigv-sys] logout blocked: XDG_SESSION_ID is empty");
                            return (false, mask);
                        }
                        let _ = sys_bus
                            .call_method(
                                Some("org.freedesktop.login1"),
                                "/org/freedesktop/login1",
                                Some("org.freedesktop.login1.Manager"),
                                method,
                                &(session.as_str(),),
                            )
                            .await;
                    }
                }
            }
        }
        SysCommand::SystemSuspend => {
            if !routes.policy.is_live(LiveDomain::Power)
                || std::env::var_os("SIGV_ISOLATED").is_some()
            {
                eprintln!("[sigv-sys] blocked SystemSuspend in isolated session");
                return (false, mask);
            }
            if let Some(sys_bus) = &routes.real_system {
                let _ = sys_bus
                    .call_method(
                        Some("org.freedesktop.login1"),
                        "/org/freedesktop/login1",
                        Some("org.freedesktop.login1.Manager"),
                        "Suspend",
                        &(false,),
                    )
                    .await;
            }
        }
        SysCommand::SetInhibitLock(enabled) => {
            if !routes.policy.is_live(LiveDomain::Power)
                || std::env::var_os("SIGV_ISOLATED").is_some()
            {
                return (false, mask);
            }
            if !enabled {
                if let Ok(mut guard) = routes.idle_inhibit_fd.lock() {
                    *guard = None;
                }
            } else if let Some(sys_bus) = &routes.real_system {
                let already = routes
                    .idle_inhibit_fd
                    .lock()
                    .ok()
                    .is_some_and(|g| g.is_some());
                if !already
                    && let Ok(reply) = sys_bus
                        .call_method(
                            Some("org.freedesktop.login1"),
                            "/org/freedesktop/login1",
                            Some("org.freedesktop.login1.Manager"),
                            "Inhibit",
                            &(
                                "idle:sleep",
                                "SIGV",
                                "Keep Awake (Prevent Auto-Lock)",
                                "block",
                            ),
                        )
                        .await
                    && let Ok(fd) = reply.body().deserialize::<OwnedFd>()
                    && let Ok(mut guard) = routes.idle_inhibit_fd.lock()
                {
                    *guard = Some(fd);
                }
            }
        }
        SysCommand::SetLidInhibit(enabled) => {
            if !routes.policy.is_live(LiveDomain::Power)
                || std::env::var_os("SIGV_ISOLATED").is_some()
            {
                return (false, mask);
            }
            if !enabled {
                if let Ok(mut guard) = routes.lid_inhibit_fd.lock() {
                    *guard = None;
                }
            } else if let Some(sys_bus) = &routes.real_system {
                let already = routes
                    .lid_inhibit_fd
                    .lock()
                    .ok()
                    .is_some_and(|g| g.is_some());
                if !already
                    && let Ok(reply) = sys_bus
                        .call_method(
                            Some("org.freedesktop.login1"),
                            "/org/freedesktop/login1",
                            Some("org.freedesktop.login1.Manager"),
                            "Inhibit",
                            &(
                                "handle-lid-switch",
                                "SIGV",
                                "SIGV AC/Battery & Media-Aware Lid Policy",
                                "block",
                            ),
                        )
                        .await
                    && let Ok(fd) = reply.body().deserialize::<OwnedFd>()
                    && let Ok(mut guard) = routes.lid_inhibit_fd.lock()
                {
                    *guard = Some(fd);
                }
            }
        }
        SysCommand::TrayActivate {
            service,
            object_path,
            x,
            y,
        } => {
            activate_sni_item(
                routes.session_for(LiveDomain::Tray),
                &service,
                &object_path,
                x,
                y,
                false,
            )
            .await;
            mask.tray = true;
        }
        SysCommand::TraySecondaryActivate {
            service,
            object_path,
            x,
            y,
        } => {
            activate_sni_item(
                routes.session_for(LiveDomain::Tray),
                &service,
                &object_path,
                x,
                y,
                true,
            )
            .await;
            mask.tray = true;
        }
        SysCommand::TrayMenuFetch {
            item_id,
            service,
            menu_path,
        } => {
            let entries = if menu_path.is_empty() {
                Vec::new()
            } else {
                fetch_dbus_menu(routes.session_for(LiveDomain::Tray), &service, &menu_path).await
            };
            if let Ok(mut guard) = snapshot.lock() {
                let next_rev = guard
                    .tray_menu
                    .as_ref()
                    .map_or(1, |m| m.revision.wrapping_add(1));
                guard.tray_menu = Some(TrayMenuSnapshot {
                    item_id,
                    service,
                    menu_path,
                    entries,
                    revision: next_rev,
                });
            }
            return (true, mask);
        }
        SysCommand::TrayMenuEvent {
            service,
            menu_path,
            menu_item_id,
        } => {
            trigger_dbus_menu_item(
                routes.session_for(LiveDomain::Tray),
                &service,
                &menu_path,
                menu_item_id,
            )
            .await;
            mask.tray = true;
        }
        SysCommand::RefreshNetwork => {
            mask.network = true;
        }
        SysCommand::RefreshBluetooth => {
            mask.bluetooth = true;
        }
        SysCommand::RefreshAll => {
            mask = RefreshMask::ALL;
        }
    }
    (false, mask)
}

async fn refresh_masked(
    routes: &BusRoutes,
    snapshot: &Arc<Mutex<SystemSnapshot>>,
    mask: RefreshMask,
) -> bool {
    let media = if mask.media {
        let preferred = routes
            .preferred_player
            .lock()
            .ok()
            .and_then(|g| g.clone());
        let prev_media = snapshot.lock().ok().map(|g| g.media.clone());
        read_mpris(
            routes.session_for(LiveDomain::Media),
            preferred.as_deref(),
            prev_media.as_ref(),
        )
        .await
    } else {
        None
    };
    let tray = if mask.tray {
        read_all_sni_items(
            routes.session_for(LiveDomain::Tray),
            routes.local_sni_watcher.as_ref(),
        )
        .await
    } else {
        None
    };
    let battery = if mask.battery {
        // A missing DisplayDevice (desktop / battery-less VM) must clear the previous
        // percentage, never keep a stale or fabricated value.
        Some(
            read_upower(
                routes.hw_for(LiveDomain::Battery),
                routes.policy.is_live(LiveDomain::Power),
            )
            .await
                .unwrap_or_else(crate::BatterySnapshot::absent),
        )
    } else {
        None
    };
    let network = if mask.network {
        read_network_manager(routes.hw_for(LiveDomain::Net)).await
    } else {
        None
    };
    let bluetooth = if mask.bluetooth {
        read_bluez(routes.hw_for(LiveDomain::Bt)).await
    } else {
        None
    };
    let power_profile = if mask.power_profile {
        read_power_profile(
            routes.hw_for(LiveDomain::Power),
            routes.policy.is_live(LiveDomain::Power),
        )
        .await
    } else {
        None
    };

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
        if let Some(pp) = power_profile {
            next.power_profile = pp;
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

fn clean_player_label(bus_name: &str, identity: Option<String>) -> String {
    if let Some(id) = identity {
        let t = id.trim();
        if !t.is_empty() {
            let short = t
                .strip_prefix("Mozilla ")
                .or_else(|| t.strip_suffix(" media player"))
                .unwrap_or(t);
            return short.trim().to_string();
        }
    }
    let tail = bus_name
        .strip_prefix("org.mpris.MediaPlayer2.")
        .unwrap_or(bus_name);
    let base = tail.split('.').next().unwrap_or(tail);
    let mut chars = base.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => "MPRIS2".into(),
    }
}

async fn list_mpris_bus_names(session: &Connection) -> Option<Vec<String>> {
    let proxy = zbus::fdo::DBusProxy::new(session).await.ok()?;
    let names = proxy.list_names().await.ok()?;
    let mut candidates: Vec<String> = names
        .into_iter()
        .map(|n| n.to_string())
        .filter(|s| s.starts_with("org.mpris.MediaPlayer2."))
        .collect();
    candidates.sort();
    Some(candidates)
}

async fn find_mpris_player(session: &Connection) -> Option<String> {
    list_mpris_bus_names(session).await?.into_iter().next()
}

async fn read_mpris(
    session: &Connection,
    preferred_player: Option<&str>,
    prev: Option<&MediaSnapshot>,
) -> Option<MediaSnapshot> {
    let bus_names = list_mpris_bus_names(session).await?;
    if bus_names.is_empty() {
        return Some(MediaSnapshot::default());
    }

    let path = "/org/mpris/MediaPlayer2";
    let root_iface = "org.mpris.MediaPlayer2";
    let iface = "org.mpris.MediaPlayer2.Player";

    let mut players: Vec<MprisPlayerInfo> = Vec::with_capacity(bus_names.len());
    for bus_name in &bus_names {
        let status_str = get_prop(session, bus_name, path, iface, "PlaybackStatus")
            .await
            .and_then(|v| String::try_from(v).ok())
            .unwrap_or_else(|| "Stopped".into());
        let status = match status_str.as_str() {
            "Playing" => PlaybackStatus::Playing,
            "Paused" => PlaybackStatus::Paused,
            _ => PlaybackStatus::Stopped,
        };
        let identity = get_prop(session, bus_name, path, root_iface, "Identity")
            .await
            .and_then(|v| String::try_from(v).ok());
        players.push(MprisPlayerInfo {
            bus_name: bus_name.clone(),
            label: clean_player_label(bus_name, identity),
            status,
        });
    }

    // Selection order: explicit user selection -> first Playing -> first Paused -> first available.
    let active_info = preferred_player
        .and_then(|pref| players.iter().find(|p| p.bus_name == pref))
        .or_else(|| players.iter().find(|p| p.status == PlaybackStatus::Playing))
        .or_else(|| players.iter().find(|p| p.status == PlaybackStatus::Paused))
        .or_else(|| players.first())?
        .clone();

    let player = active_info.bus_name.clone();
    let position_us = get_prop(session, &player, path, iface, "Position")
        .await
        .and_then(|v| i64::try_from(v).ok())
        .unwrap_or(0)
        .max(0) as u64;
    let shuffle = get_prop(session, &player, path, iface, "Shuffle")
        .await
        .and_then(|v| bool::try_from(v).ok())
        .unwrap_or(false);
    let loop_str = get_prop(session, &player, path, iface, "LoopStatus")
        .await
        .and_then(|v| String::try_from(v).ok())
        .unwrap_or_default();
    let loop_status = match loop_str.as_str() {
        "Track" => LoopStatus::Track,
        "Playlist" => LoopStatus::Playlist,
        _ => LoopStatus::None,
    };
    let can_seek = get_prop(session, &player, path, iface, "CanSeek")
        .await
        .and_then(|v| bool::try_from(v).ok())
        .unwrap_or(true);

    let mut snap = MediaSnapshot {
        player: player.clone(),
        player_label: active_info.label,
        status: active_info.status,
        position_us,
        shuffle,
        loop_status,
        can_seek,
        players,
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
        if let Some(v) = map.get("xesam:url")
            && let Ok(s) = String::try_from(v.try_clone().ok()?)
            && !s.is_empty()
        {
            snap.track_url = Some(s);
        }
        if let Some(v) = map.get("mpris:length") {
            let len = i64::try_from(v.try_clone().ok()?)
                .ok()
                .map(|x| x.max(0) as u64)
                .or_else(|| u64::try_from(v.try_clone().ok()?).ok())
                .unwrap_or(0);
            snap.length_us = len;
        }
        if let Some(v) = map.get("mpris:trackid")
            && let Ok(cloned) = v.try_clone()
        {
            snap.track_id = OwnedObjectPath::try_from(cloned.try_clone().ok()?)
                .map(|p| p.as_str().to_string())
                .or_else(|_| String::try_from(cloned))
                .ok()
                .filter(|s| !s.is_empty());
        }
    }

    // Only bump `position_seq` when playback state/position/track actually updated (Zero-Idle diff).
    snap.position_seq = match prev {
        Some(p)
            if p.player == snap.player
                && p.title == snap.title
                && p.status == snap.status
                && p.position_us == snap.position_us =>
        {
            p.position_seq
        }
        Some(p) => p.position_seq.wrapping_add(1),
        None => 1,
    };

    Some(snap)
}

async fn read_upower(hw_bus: &Connection, read_lid: bool) -> Option<crate::BatterySnapshot> {
    let dest = "org.freedesktop.UPower";
    let path = "/org/freedesktop/UPower/devices/DisplayDevice";
    let iface = "org.freedesktop.UPower.Device";

    let pct = get_prop(hw_bus, dest, path, iface, "Percentage")
        .await
        .and_then(|v| f64::try_from(v).ok())?;
    let present = get_prop(hw_bus, dest, path, iface, "IsPresent")
        .await
        .and_then(|v| bool::try_from(v).ok())
        .unwrap_or(true);
    let state = get_prop(hw_bus, dest, path, iface, "State")
        .await
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(2);
    let tte = get_prop(hw_bus, dest, path, iface, "TimeToEmpty")
        .await
        .and_then(|v| i64::try_from(v).ok())
        .unwrap_or(0);
    let charging = matches!(state, 1 | 4);
    let on_battery = get_prop(
        hw_bus,
        dest,
        "/org/freedesktop/UPower",
        "org.freedesktop.UPower",
        "OnBattery",
    )
    .await
    .and_then(|v| bool::try_from(v).ok())
    .unwrap_or(!charging);
    let lid_closed = if read_lid {
        get_prop(
            hw_bus,
            dest,
            "/org/freedesktop/UPower",
            "org.freedesktop.UPower",
            "LidIsClosed",
        )
        .await
        .and_then(|v| bool::try_from(v).ok())
        .unwrap_or(false)
    } else {
        // `battery` is a read-only passthrough; never let host lid events drive sleep policy.
        false
    };

    Some(crate::BatterySnapshot {
        present,
        percentage: if present { pct.clamp(0.0, 100.0) } else { 0.0 },
        charging,
        time_to_empty_secs: tte,
        on_battery,
        lid_closed,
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

    // Read real active SSID or connection ID from PrimaryConnection
    let primary_id = if let Some(val) = get_prop(hw_bus, dest, path, iface, "PrimaryConnection").await
        && let Ok(conn_path) = OwnedObjectPath::try_from(val)
        && conn_path.as_str() != "/"
    {
        get_prop(
            hw_bus,
            dest,
            conn_path.as_str(),
            "org.freedesktop.NetworkManager.Connection.Active",
            "Id",
        )
        .await
        .and_then(|v| String::try_from(v).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    } else {
        None
    };

    let connectivity = get_prop(hw_bus, dest, path, iface, "Connectivity")
        .await
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(4);
    let portal = connectivity == 2;
    let portal_uri = if portal {
        get_prop(hw_bus, dest, path, iface, "ConnectivityCheckUri")
            .await
            .and_then(|v| String::try_from(v).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    } else {
        None
    };

    let connected = state >= 50;
    // Never show a stale Wi-Fi SSID when the wireless radio is disabled.
    let label = if !wifi_enabled {
        if primary_type.contains("ethernet") && connected {
            "Wired LAN".into()
        } else {
            "Off".into()
        }
    } else if let Some(id) = primary_id {
        id
    } else if primary_type.contains("ethernet") && connected {
        "Wired LAN".into()
    } else if connected {
        "Connected".into()
    } else {
        "Disconnected".into()
    };

    Some(NetworkSnapshot {
        wifi_enabled,
        connected: connected && (wifi_enabled || primary_type.contains("ethernet")),
        primary_type,
        label,
        portal,
        portal_uri,
    })
}

async fn read_bluez(hw_bus: &Connection) -> Option<BluetoothSnapshot> {
    let dest = "org.bluez";
    let path = find_bluez_adapter_path(hw_bus).await;
    let iface = "org.bluez.Adapter1";

    let powered = get_prop(hw_bus, dest, &path, iface, "Powered")
        .await
        .and_then(|v| bool::try_from(v).ok())?;

    // Collect ALL actively connected BlueZ devices deterministically (sorted + deduplicated)
    // so multi-device setups never flap across randomized HashMap iteration order.
    let mut connected_devices: Vec<String> = Vec::new();
    if powered
        && let Ok(reply) = hw_bus
            .call_method(
                Some(dest),
                "/",
                Some("org.freedesktop.DBus.ObjectManager"),
                "GetManagedObjects",
                &(),
            )
            .await
        && let Ok(objects) = reply.body().deserialize::<HashMap<
            OwnedObjectPath,
            HashMap<String, HashMap<String, OwnedValue>>,
        >>()
    {
        for ifaces in objects.values() {
            if let Some(dev) = ifaces.get("org.bluez.Device1")
                && let Some(conn_val) = dev.get("Connected").and_then(|v| v.try_clone().ok())
                && bool::try_from(conn_val).unwrap_or(false)
            {
                let name = dev
                    .get("Alias")
                    .or_else(|| dev.get("Name"))
                    .and_then(|v| v.try_clone().ok())
                    .and_then(|v| String::try_from(v).ok())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                if let Some(n) = name {
                    connected_devices.push(n);
                }
            }
        }
    }
    connected_devices.sort();
    connected_devices.dedup();

    let alias = if !powered {
        "Off".into()
    } else if connected_devices.len() > 1 {
        format!("{} +{}", connected_devices[0], connected_devices.len() - 1)
    } else if let Some(dev_name) = connected_devices.first() {
        dev_name.clone()
    } else {
        get_prop(hw_bus, dest, &path, iface, "Alias")
            .await
            .and_then(|v| String::try_from(v).ok())
            .filter(|s| !s.is_empty() && s != "BlueZ")
            .unwrap_or_else(|| "Ready".into())
    };

    Some(BluetoothSnapshot {
        powered,
        alias,
        connected_devices: if powered { connected_devices } else { Vec::new() },
    })
}

async fn read_power_profile(hw_bus: &Connection, is_live: bool) -> Option<PowerProfile> {
    for (dest, path, iface) in [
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
    ] {
        if let Some(val) = get_prop(hw_bus, dest, path, iface, "ActiveProfile").await
            && let Ok(s) = String::try_from(val)
        {
            return Some(PowerProfile::parse(&s));
        }
    }
    if is_live
        && let Ok(out) = std::process::Command::new("powerprofilesctl")
            .arg("get")
            .output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout);
        return Some(PowerProfile::parse(&s));
    }
    None
}
