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
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use futures_lite::StreamExt;
use zbus::names::{BusName, InterfaceName};
use zbus::zvariant::{OwnedFd, OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream};

use crate::dbusmenu::{TrayMenuEntry, TrayMenuSnapshot, fetch_dbus_menu, trigger_dbus_menu_item};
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
    SetSleepDelayInhibit(bool),
    ReleaseSleepDelay,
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
    RefreshBattery,
    RefreshHardware,
    RefreshMedia,
    ProbeMediaLiveness,
    RefreshAll,
}

#[derive(Debug, Clone, Copy, Default)]
struct RefreshMask {
    media: bool,
    tray: bool,
    battery: bool,
    lid: bool,
    network: bool,
    bluetooth: bool,
    power_profile: bool,
}

impl RefreshMask {
    const ALL: Self = Self {
        media: true,
        tray: true,
        battery: true,
        lid: true,
        network: true,
        bluetooth: true,
        power_profile: true,
    };

    const fn any(self) -> bool {
        self.media
            || self.tray
            || self.battery
            || self.lid
            || self.network
            || self.bluetooth
            || self.power_profile
    }

    fn merge(&mut self, other: Self) {
        self.media |= other.media;
        self.tray |= other.tray;
        self.battery |= other.battery;
        self.lid |= other.lid;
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
    sleep_delay_fd: Mutex<Option<OwnedFd>>,
    want_sleep_delay: Mutex<bool>,
    resume_grace_until: Mutex<Option<Instant>>,
    battery_retry_budget: Mutex<u8>,
    last_media_pos_check: Mutex<Option<(String, String, u64, Instant)>>,
    media_len_retry: Mutex<Option<(String, String, u8)>>,
}

impl BusRoutes {
    fn take_media_len_retry(
        &self,
        player: &str,
        title: &str,
        length_us: u64,
        status: PlaybackStatus,
    ) -> bool {
        let Ok(mut slot) = self.media_len_retry.lock() else {
            return false;
        };
        if status != PlaybackStatus::Playing || title.is_empty() || length_us > 0 {
            *slot = None;
            return false;
        }
        match slot.as_mut() {
            Some((p, t, attempts)) if p == player && t == title => {
                if *attempts < 2 {
                    *attempts += 1;
                    true
                } else {
                    false
                }
            }
            _ => {
                *slot = Some((player.to_string(), title.to_string(), 1));
                true
            }
        }
    }

    fn observe_media_position(&self, snap: &MediaSnapshot, now: Instant) -> bool {
        let Ok(mut slot) = self.last_media_pos_check.lock() else {
            return false;
        };
        detect_frozen_media_position(
            &mut slot,
            &snap.player,
            &snap.title,
            snap.status,
            snap.rate_stalled,
            snap.position_missing,
            snap.position_us,
            now,
        )
    }

    fn in_resume_grace(&self) -> bool {
        self.resume_grace_until
            .lock()
            .ok()
            .and_then(|g| *g)
            .is_some_and(|until| Instant::now() < until)
    }

    fn mark_resumed(&self) {
        if let Ok(mut g) = self.resume_grace_until.lock() {
            *g = Some(Instant::now() + Duration::from_secs(6));
        }
        if let Ok(mut b) = self.battery_retry_budget.lock() {
            *b = 3;
        }
    }

    fn take_battery_retry(&self) -> bool {
        if let Ok(mut b) = self.battery_retry_budget.lock()
            && *b > 0
        {
            *b -= 1;
            return true;
        }
        false
    }

    fn reset_battery_retry(&self) {
        if let Ok(mut b) = self.battery_retry_budget.lock() {
            *b = 2;
        }
    }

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

#[derive(Default)]
struct PendingSignals {
    mask: RefreshMask,
    going_to_sleep: bool,
    resumed: bool,
}

struct SignalDrainerSpec {
    label: &'static str,
    conn: Connection,
    subscribe_session: bool,
    subscribe_system: bool,
    local_sni_watcher: Option<Arc<Mutex<Vec<String>>>>,
    snapshot: Arc<Mutex<SystemSnapshot>>,
    pending: Arc<Mutex<PendingSignals>>,
    wake_tx: async_channel::Sender<()>,
    err_mask: RefreshMask,
}

fn spawn_signal_drainer(spec: SignalDrainerSpec) {
    let SignalDrainerSpec {
        label,
        conn,
        subscribe_session,
        subscribe_system,
        local_sni_watcher,
        snapshot,
        pending,
        wake_tx,
        err_mask,
    } = spec;
    let _ = thread::Builder::new()
        .name(format!("sigv-dbus-sig-{label}"))
        .spawn(move || {
            futures_lite::future::block_on(async move {
                // Subscribe BEFORE attaching MessageStream so AddMatch MethodReturn replies
                // never occupy the stream queue; after this point `conn` performs ZERO RPCs,
                // completely eliminating zbus's 64-slot MessageStream <-> call_method deadlock.
                if subscribe_session {
                    subscribe_session_signals(&conn).await;
                }
                if subscribe_system {
                    subscribe_system_signals(&conn).await;
                }
                let mut stream = MessageStream::from(&conn);
                while let Some(res) = stream.next().await {
                    if wake_tx.is_closed() {
                        break;
                    }
                    match res {
                        Ok(msg) => {
                            let going_to_sleep = is_prepare_for_sleep_start(&msg);
                            let resumed = is_prepare_for_sleep_resume(&msg);
                            let mask = classify_signal_for_sni(
                                local_sni_watcher.as_ref(),
                                &snapshot,
                                &msg,
                            );
                            if going_to_sleep || resumed || mask.any() {
                                if let Ok(mut p) = pending.lock() {
                                    p.mask.merge(mask);
                                    p.going_to_sleep |= going_to_sleep;
                                    p.resumed |= resumed;
                                }
                                let _ = wake_tx.try_send(());
                            }
                        }
                        Err(err) => {
                            eprintln!("[sigv-sys] {label} D-Bus signal stream error ({err})");
                            if let Ok(mut p) = pending.lock() {
                                p.mask.merge(err_mask);
                            }
                            let _ = wake_tx.try_send(());
                        }
                    }
                }
                eprintln!("[sigv-sys] {label} D-Bus signal stream closed");
            });
        });
}

async fn apply_pending_signals(
    routes: &BusRoutes,
    snapshot: &Arc<Mutex<SystemSnapshot>>,
    cmd_tx: &async_channel::Sender<SysCommand>,
    pending: &Arc<Mutex<PendingSignals>>,
    on_change: &Arc<dyn Fn() + Send + Sync>,
) {
    let batch = match pending.lock() {
        Ok(mut p) => std::mem::take(&mut *p),
        Err(_) => return,
    };
    let mut mask = batch.mask;
    if !batch.going_to_sleep && !batch.resumed && !mask.any() {
        return;
    }

    let mut sleep_notified = false;
    if batch.going_to_sleep && !batch.resumed {
        let holding_delay = routes
            .sleep_delay_fd
            .lock()
            .ok()
            .is_some_and(|g| g.is_some());
        if holding_delay {
            if let Ok(mut guard) = snapshot.lock() {
                guard.sleep_prepare_seq = guard.sleep_prepare_seq.wrapping_add(1);
            }
            sleep_notified = true;
            // Hard safety cap so suspend can never hang even if lock ack fails.
            schedule_delayed_cmd(cmd_tx, 1500, SysCommand::ReleaseSleepDelay);
        }
    }
    if batch.resumed {
        routes.mark_resumed();
        if let Ok(mut guard) = snapshot.lock() {
            guard.resume_seq = guard.resume_seq.wrapping_add(1);
        }
        mask = RefreshMask::ALL;
        // Re-arm the `sleep` delay inhibitor FD for the next suspend cycle.
        if routes.want_sleep_delay.lock().ok().is_some_and(|w| *w) {
            acquire_sleep_delay_inhibit(routes).await;
        }
        // Bounded one-shot reconciles after suspend resume so ACPI EC / UPower /
        // NetworkManager / BlueZ have time to finish waking without any idle polling.
        schedule_delayed_cmd(cmd_tx, 1200, SysCommand::RefreshAll);
        schedule_delayed_cmd(cmd_tx, 3500, SysCommand::RefreshAll);
    }
    let refreshed = if mask.any() {
        refresh_masked(routes, snapshot, cmd_tx, mask).await
    } else {
        false
    };
    if sleep_notified || batch.resumed || refreshed {
        on_change();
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
        sleep_delay_fd: Mutex::new(None),
        want_sleep_delay: Mutex::new(false),
        resume_grace_until: Mutex::new(None),
        battery_retry_budget: Mutex::new(2),
        last_media_pos_check: Mutex::new(None),
        media_len_retry: Mutex::new(None),
    };

    // Initial one-shot hydration of all system services
    let init_changed = refresh_masked(&routes, &snapshot, &cmd_tx, RefreshMask::ALL).await;
    if let Ok(mut guard) = snapshot.lock() {
        guard.hydrated = true;
    }
    if init_changed {
        on_change();
    }

    // Open dedicated signal-only D-Bus connections separate from the RPC connections in `routes`.
    // In zbus 5, MessageStream uses a 64-slot backpressured broadcast channel: sharing a
    // Connection between MessageStream and call_method causes socket_reader to freeze once
    // 64 signals queue (e.g. BLE RSSI / NM bursts), deadlocking every subsequent call_method!
    let pending_signals = Arc::new(Mutex::new(PendingSignals::default()));
    let (sig_wake_tx, sig_wake_rx) = async_channel::bounded::<()>(1);

    let sess_err_mask = RefreshMask {
        media: true,
        tray: true,
        ..RefreshMask::default()
    };
    if let Ok(b) = zbus::connection::Builder::session()
        && let Ok(conn) = b.method_timeout(DBUS_METHOD_TIMEOUT).build().await
    {
        spawn_signal_drainer(SignalDrainerSpec {
            label: "session",
            conn,
            subscribe_session: true,
            subscribe_system: routes.real_system.is_none(),
            local_sni_watcher: routes.local_sni_watcher.clone(),
            snapshot: Arc::clone(&snapshot),
            pending: Arc::clone(&pending_signals),
            wake_tx: sig_wake_tx.clone(),
            err_mask: if routes.real_system.is_none() {
                RefreshMask::ALL
            } else {
                sess_err_mask
            },
        });
    }

    if routes.host_session.is_some()
        && let Some(addr) = routes.policy.host_session_bus.as_deref()
        && let Ok(b) = zbus::connection::Builder::address(addr)
        && let Ok(conn) = b.method_timeout(DBUS_METHOD_TIMEOUT).build().await
    {
        spawn_signal_drainer(SignalDrainerSpec {
            label: "host-sess",
            conn,
            subscribe_session: true,
            subscribe_system: false,
            local_sni_watcher: routes.local_sni_watcher.clone(),
            snapshot: Arc::clone(&snapshot),
            pending: Arc::clone(&pending_signals),
            wake_tx: sig_wake_tx.clone(),
            err_mask: sess_err_mask,
        });
    }

    if routes.real_system.is_some() {
        match zbus::connection::Builder::system() {
            Ok(b) => match b.method_timeout(DBUS_METHOD_TIMEOUT).build().await {
                Ok(conn) => {
                    spawn_signal_drainer(SignalDrainerSpec {
                        label: "system",
                        conn,
                        subscribe_session: false,
                        subscribe_system: true,
                        local_sni_watcher: None,
                        snapshot: Arc::clone(&snapshot),
                        pending: Arc::clone(&pending_signals),
                        wake_tx: sig_wake_tx.clone(),
                        err_mask: RefreshMask::ALL,
                    });
                }
                Err(err) => {
                    eprintln!("[sigv-sys] system signal D-Bus connect failed: {err}");
                }
            },
            Err(err) => {
                eprintln!("[sigv-sys] system signal D-Bus builder failed: {err}");
            }
        }
    }

    let (tray_tx, tray_rx) = async_channel::bounded::<AsyncTrayResult>(16);
    let tray_menu_req_seq = Arc::new(AtomicU64::new(0));

    loop {
        // Apply any finished off-thread dbusmenu fetches/activations first.
        while let Ok(res) = tray_rx.try_recv() {
            match res {
                AsyncTrayResult::MenuFetched {
                    req_seq,
                    item_id,
                    service,
                    menu_path,
                    entries,
                } => {
                    if req_seq == tray_menu_req_seq.load(Ordering::Acquire) {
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
                        on_change();
                    }
                }
                AsyncTrayResult::RefreshTray => {
                    let tray_mask = RefreshMask {
                        tray: true,
                        ..RefreshMask::default()
                    };
                    if refresh_masked(&routes, &snapshot, &cmd_tx, tray_mask).await {
                        on_change();
                    }
                }
            }
        }

        // Prioritize user UI commands ahead of coalesced D-Bus signal sweeps.
        while let Ok(cmd) = cmd_rx.try_recv() {
            let (direct_changed, mask) =
                handle_command(&routes, &snapshot, &cmd_tx, &tray_tx, &tray_menu_req_seq, cmd)
                    .await;
            let refreshed = if mask.any() {
                refresh_masked(&routes, &snapshot, &cmd_tx, mask).await
            } else {
                false
            };
            if direct_changed || refreshed {
                on_change();
            }
        }

        // Drain any coalesced signal wakeups accumulated while handling commands.
        if sig_wake_rx.try_recv().is_ok() {
            apply_pending_signals(&routes, &snapshot, &cmd_tx, &pending_signals, &on_change).await;
        }

        enum Wake {
            Cmd(SysCommand),
            TrayAsync(AsyncTrayResult),
            Signals,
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
                    match tray_rx.recv().await {
                        Ok(r) => Wake::TrayAsync(r),
                        Err(_) => futures_lite::future::pending::<Wake>().await,
                    }
                },
                async {
                    match sig_wake_rx.recv().await {
                        Ok(()) => Wake::Signals,
                        Err(_) => futures_lite::future::pending::<Wake>().await,
                    }
                },
            ),
        )
        .await;

        match wake {
            Wake::Closed => break,
            Wake::TrayAsync(res) => match res {
                AsyncTrayResult::MenuFetched {
                    req_seq,
                    item_id,
                    service,
                    menu_path,
                    entries,
                } => {
                    if req_seq == tray_menu_req_seq.load(Ordering::Acquire) {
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
                        on_change();
                    }
                }
                AsyncTrayResult::RefreshTray => {
                    let tray_mask = RefreshMask {
                        tray: true,
                        ..RefreshMask::default()
                    };
                    if refresh_masked(&routes, &snapshot, &cmd_tx, tray_mask).await {
                        on_change();
                    }
                }
            },
            Wake::Cmd(cmd) => {
                let (direct_changed, mask) =
                    handle_command(&routes, &snapshot, &cmd_tx, &tray_tx, &tray_menu_req_seq, cmd)
                        .await;
                let refreshed = if mask.any() {
                    refresh_masked(&routes, &snapshot, &cmd_tx, mask).await
                } else {
                    false
                };
                if direct_changed || refreshed {
                    on_change();
                }
            }
            Wake::Signals => {
                apply_pending_signals(&routes, &snapshot, &cmd_tx, &pending_signals, &on_change)
                    .await;
            }
        }
    }
}

fn is_prepare_for_sleep_start(msg: &zbus::Message) -> bool {
    msg.message_type() == zbus::message::Type::Signal
        && msg.header().member().map(|m| m.as_str()) == Some("PrepareForSleep")
        && msg.body().deserialize::<bool>().ok() == Some(true)
}

fn is_prepare_for_sleep_resume(msg: &zbus::Message) -> bool {
    msg.message_type() == zbus::message::Type::Signal
        && msg.header().member().map(|m| m.as_str()) == Some("PrepareForSleep")
        && msg.body().deserialize::<bool>().ok() == Some(false)
}

async fn acquire_sleep_delay_inhibit(routes: &BusRoutes) {
    if !routes.policy.is_live(LiveDomain::Power) || std::env::var_os("SIGV_ISOLATED").is_some() {
        return;
    }
    let Some(sys_bus) = &routes.real_system else {
        return;
    };
    let already = routes
        .sleep_delay_fd
        .lock()
        .ok()
        .is_some_and(|g| g.is_some());
    if already {
        return;
    }
    if let Ok(reply) = sys_bus
        .call_method(
            Some("org.freedesktop.login1"),
            "/org/freedesktop/login1",
            Some("org.freedesktop.login1.Manager"),
            "Inhibit",
            &(
                "sleep",
                "SIGV",
                "Lock screen before system sleep",
                "delay",
            ),
        )
        .await
        && let Ok(fd) = reply.body().deserialize::<OwnedFd>()
        && let Ok(mut guard) = routes.sleep_delay_fd.lock()
    {
        *guard = Some(fd);
    }
}

/// Filter noisy BlueZ BLE beacon `PropertiesChanged` signals (`RSSI`, `TxPower`,
/// `ManufacturerData`, `ServiceData`, `Discovering`) so nearby BLE devices never wake the shell
/// unless `Powered`, `Connected`, `Alias`, or `Name` actually changes.
fn is_relevant_bluez_properties_changed(msg: &zbus::Message) -> bool {
    let Ok((_iface, changed, invalidated)) = msg
        .body()
        .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
    else {
        return true;
    };
    const RELEVANT: [&str; 4] = ["Powered", "Connected", "Alias", "Name"];
    changed.keys().any(|k| RELEVANT.contains(&k.as_str()))
        || invalidated.iter().any(|k| RELEVANT.contains(&k.as_str()))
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
        // logind emits `PrepareForSleep(true)` right before freezing and `PrepareForSleep(false)`
        // after waking. Only refresh on resume (`false`) so we never run a serial D-Bus sweep
        // across kernel freeze/thaw and mistaking a freeze timeout for an absent battery.
        "PrepareForSleep" => {
            if msg.body().deserialize::<bool>().ok() == Some(false) {
                mask = RefreshMask::ALL;
            }
        }
        "DeviceAdded" | "DeviceRemoved" => {
            if path.starts_with("/org/freedesktop/UPower") {
                mask.battery = true;
                mask.lid = true;
            }
        }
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
                // Ignore high-frequency AP signal strength beacon updates.
                if !path.starts_with("/org/freedesktop/NetworkManager/AccessPoint/") {
                    mask.network = true;
                }
            } else if path.starts_with("/org/bluez") {
                if is_relevant_bluez_properties_changed(msg) {
                    mask.bluetooth = true;
                }
            } else if path.starts_with("/org/freedesktop/UPower/PowerProfiles")
                || path.starts_with("/net/hadess/PowerProfiles")
            {
                mask.power_profile = true;
            } else if path.starts_with("/org/freedesktop/UPower") {
                mask.battery = true;
                mask.lid = true;
            } else if path.starts_with("/org/freedesktop/login1") {
                mask.lid = true;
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
                } else if name == "org.freedesktop.UPower" {
                    mask.battery = true;
                    mask.lid = true;
                } else if name == "org.freedesktop.login1" {
                    mask.lid = true;
                } else if name == "org.freedesktop.NetworkManager" {
                    mask.network = true;
                } else if name == "org.bluez" {
                    mask.bluetooth = true;
                } else if name == "org.freedesktop.UPower.PowerProfiles"
                    || name == "net.hadess.PowerProfiles"
                {
                    mask.power_profile = true;
                } else if name.contains("StatusNotifier") {
                    mask.tray = true;
                }
            }
        }
        _ => {}
    }
    mask
}

fn classify_signal_for_sni(
    local_sni_watcher: Option<&Arc<Mutex<Vec<String>>>>,
    snapshot: &Arc<Mutex<SystemSnapshot>>,
    msg: &zbus::Message,
) -> RefreshMask {
    let mut mask = classify_signal_mask(msg);
    if msg.message_type() == zbus::message::Type::Signal
        && msg.header().member().map(|m| m.as_str()) == Some("NameOwnerChanged")
        && let Ok((name, _old_owner, new_owner)) =
            msg.body().deserialize::<(String, String, String)>()
        && new_owner.is_empty()
    {
        let pruned_local = local_sni_watcher
            .is_some_and(|store| prune_vanished_sni_owner(store, &name));
        let tracked_tray = snapshot
            .lock()
            .ok()
            .is_some_and(|g| g.tray_items.iter().any(|it| it.service == name));
        if pruned_local || tracked_tray {
            mask.tray = true;
        }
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
            "org.freedesktop.UPower",
            "org.freedesktop.UPower",
            "DeviceAdded",
        ),
        (
            "org.freedesktop.UPower",
            "org.freedesktop.UPower",
            "DeviceRemoved",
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
        (
            "org.freedesktop.login1",
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
        ),
    ] {
        if let Err(err) = add_sender_signal_match(conn, sender, iface, member).await {
            eprintln!("[sigv-sys] system match ({sender}/{iface}.{member}) failed: {err}");
        }
    }
    // Redundant arg0-scoped PropertiesChanged rules guarantee delivery across service restarts
    // and dbus-broker sender resolution edge cases without letting unrelated system chatter in.
    for arg0 in [
        "org.freedesktop.NetworkManager",
        "org.freedesktop.NetworkManager.Device",
        "org.freedesktop.NetworkManager.Device.Wireless",
        "org.freedesktop.NetworkManager.Connection.Active",
        "org.bluez.Adapter1",
        "org.bluez.Device1",
        "org.freedesktop.UPower",
        "org.freedesktop.UPower.Device",
        "org.freedesktop.login1.Manager",
        "org.freedesktop.UPower.PowerProfiles",
        "net.hadess.PowerProfiles",
    ] {
        if let Err(err) = add_arg0_signal_match(
            conn,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            arg0,
        )
        .await
        {
            eprintln!("[sigv-sys] system arg0 match ({arg0}) failed: {err}");
        }
    }
    // Scope NameOwnerChanged strictly to the 6 system daemons we track so short-lived CLI
    // connections (`nmcli`, `bluetoothctl`, `busctl`) cannot flood the 64-slot MessageStream.
    for service in [
        "org.freedesktop.NetworkManager",
        "org.bluez",
        "org.freedesktop.UPower",
        "org.freedesktop.login1",
        "org.freedesktop.UPower.PowerProfiles",
        "net.hadess.PowerProfiles",
    ] {
        if let Err(err) = add_arg0_signal_match(
            conn,
            "org.freedesktop.DBus",
            "NameOwnerChanged",
            service,
        )
        .await
        {
            eprintln!("[sigv-sys] system NameOwnerChanged match ({service}) failed: {err}");
        }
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

async fn subscribe_session_signals(conn: &Connection) {
    // Match MPRIS2 & SNI `PropertiesChanged` narrowly so unrelated desktop/portal/GTK
    // session traffic cannot flood `sess_stream` and drop media playback transitions.
    let _ = add_path_signal_match(
        conn,
        "/org/mpris/MediaPlayer2",
        "org.freedesktop.DBus.Properties",
        "PropertiesChanged",
    )
    .await;
    for arg0 in [
        "org.mpris.MediaPlayer2.Player",
        "org.mpris.MediaPlayer2",
        "org.kde.StatusNotifierItem",
        "org.freedesktop.StatusNotifierItem",
        "org.ayatana.StatusNotifierItem",
    ] {
        let _ = add_arg0_signal_match(
            conn,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            arg0,
        )
        .await;
    }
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
    for member in ["NewIcon", "NewAttentionIcon", "NewTitle", "NewStatus", "NewToolTip"] {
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

async fn add_path_signal_match(
    conn: &Connection,
    path: &str,
    iface: &str,
    member: &str,
) -> zbus::Result<()> {
    let iface_name = InterfaceName::try_from(iface)?;
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .path(path)?
        .interface(iface_name)?
        .member(member)?
        .build();
    let proxy = zbus::fdo::DBusProxy::new(conn).await?;
    proxy.add_match_rule(rule).await?;
    Ok(())
}

async fn add_arg0_signal_match(
    conn: &Connection,
    iface: &str,
    member: &str,
    arg0: &str,
) -> zbus::Result<()> {
    let iface_name = InterfaceName::try_from(iface)?;
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(iface_name)?
        .member(member)?
        .arg(0, arg0)?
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

enum AsyncTrayResult {
    MenuFetched {
        req_seq: u64,
        item_id: String,
        service: String,
        menu_path: String,
        entries: Vec<TrayMenuEntry>,
    },
    RefreshTray,
}

async fn handle_command(
    routes: &BusRoutes,
    snapshot: &Arc<Mutex<SystemSnapshot>>,
    cmd_tx: &async_channel::Sender<SysCommand>,
    tray_tx: &async_channel::Sender<AsyncTrayResult>,
    tray_menu_req_seq: &Arc<AtomicU64>,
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
                // Browsers (Zen/Firefox/Chromium) process MPRIS transport commands asynchronously
                // across parent<->content IPC; schedule bounded one-shot reconciles so we never
                // stay stuck on the pre-action PlaybackStatus read at t=0ms.
                schedule_delayed_cmd(cmd_tx, 250, SysCommand::RefreshMedia);
                schedule_delayed_cmd(cmd_tx, 850, SysCommand::RefreshMedia);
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
                    let live_pos = get_mpris_position_us(media_bus, &dest)
                        .await
                        .map(|p| p as i64)
                        .unwrap_or(cur_pos);
                    let delta = clamped - live_pos;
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
                schedule_delayed_cmd(cmd_tx, 250, SysCommand::RefreshMedia);
                schedule_delayed_cmd(cmd_tx, 850, SysCommand::RefreshMedia);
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
                schedule_delayed_cmd(cmd_tx, 250, SysCommand::RefreshMedia);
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
                schedule_delayed_cmd(cmd_tx, 250, SysCommand::RefreshMedia);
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
                    // Never block `run_bus_loop` on a 10s+ `nmcli` subprocess fallback.
                    let tx = cmd_tx.clone();
                    let _ = thread::Builder::new()
                        .name("sigv-wifi-fallback".into())
                        .spawn(move || {
                            let _ = crate::settings_sys::set_wifi_radio(enabled);
                            let _ = tx.try_send(SysCommand::RefreshNetwork);
                        });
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
                    // Never block `run_bus_loop` on a 12s `bluetoothctl` subprocess fallback.
                    let tx = cmd_tx.clone();
                    let _ = thread::Builder::new()
                        .name("sigv-bt-fallback".into())
                        .spawn(move || {
                            let _ = crate::settings_sys::set_bt_powered(powered);
                            let _ = tx.try_send(SysCommand::RefreshBluetooth);
                        });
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
                    let _ = crate::settings_sys::set_power_profile_sys(profile.as_dbus_str());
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
            if let Some(sys_bus) = &routes.real_system
                && let Err(err) = sys_bus
                    .call_method(
                        Some("org.freedesktop.login1"),
                        "/org/freedesktop/login1",
                        Some("org.freedesktop.login1.Manager"),
                        "Suspend",
                        &(false,),
                    )
                    .await
            {
                eprintln!("[sigv-sys] login1 Suspend(false) failed: {err}");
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
        SysCommand::SetSleepDelayInhibit(enabled) => {
            if let Ok(mut w) = routes.want_sleep_delay.lock() {
                *w = enabled;
            }
            if !enabled {
                if let Ok(mut guard) = routes.sleep_delay_fd.lock() {
                    *guard = None;
                }
            } else {
                acquire_sleep_delay_inhibit(routes).await;
            }
        }
        SysCommand::ReleaseSleepDelay => {
            if let Ok(mut guard) = routes.sleep_delay_fd.lock() {
                *guard = None;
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
            let req_seq = tray_menu_req_seq.fetch_add(1, Ordering::AcqRel) + 1;
            if menu_path.is_empty() {
                if let Ok(mut guard) = snapshot.lock() {
                    let next_rev = guard
                        .tray_menu
                        .as_ref()
                        .map_or(1, |m| m.revision.wrapping_add(1));
                    guard.tray_menu = Some(TrayMenuSnapshot {
                        item_id,
                        service,
                        menu_path,
                        entries: Vec::new(),
                        revision: next_rev,
                    });
                }
                return (true, mask);
            }
            // Offload dbusmenu IPC off the serial bus loop so a slow or wedged third-party tray
            // app can never delay battery, lid, sleep-inhibit, or media signals.
            let conn = routes.session_for(LiveDomain::Tray).clone();
            let tx = tray_tx.clone();
            let _ = thread::Builder::new()
                .name("sigv-dbusmenu-fetch".into())
                .spawn(move || {
                    let entries =
                        futures_lite::future::block_on(fetch_dbus_menu(&conn, &service, &menu_path));
                    let _ = tx.try_send(AsyncTrayResult::MenuFetched {
                        req_seq,
                        item_id,
                        service,
                        menu_path,
                        entries,
                    });
                });
            return (false, mask);
        }
        SysCommand::TrayMenuEvent {
            service,
            menu_path,
            menu_item_id,
        } => {
            let conn = routes.session_for(LiveDomain::Tray).clone();
            let tx = tray_tx.clone();
            let _ = thread::Builder::new()
                .name("sigv-dbusmenu-event".into())
                .spawn(move || {
                    futures_lite::future::block_on(trigger_dbus_menu_item(
                        &conn,
                        &service,
                        &menu_path,
                        menu_item_id,
                    ));
                    let _ = tx.try_send(AsyncTrayResult::RefreshTray);
                });
        }
        SysCommand::RefreshNetwork => {
            mask.network = true;
        }
        SysCommand::RefreshBluetooth => {
            mask.bluetooth = true;
        }
        SysCommand::RefreshBattery => {
            mask.battery = true;
            mask.lid = true;
        }
        SysCommand::RefreshHardware => {
            mask.network = true;
            mask.bluetooth = true;
            mask.battery = true;
            mask.lid = true;
            mask.power_profile = true;
        }
        SysCommand::RefreshMedia => {
            mask.media = true;
        }
        SysCommand::ProbeMediaLiveness => {
            let preferred = routes
                .preferred_player
                .lock()
                .ok()
                .and_then(|g| g.clone());
            let prev_media = snapshot.lock().ok().map(|g| g.media.clone());
            let mut media = read_mpris(
                routes,
                routes.session_for(LiveDomain::Media),
                preferred.as_deref(),
                prev_media.as_ref(),
            )
            .await
            .unwrap_or_else(|| prev_media.unwrap_or_default());
            media.audio_active = if media.is_actively_playing() {
                crate::audio::has_active_audio_playback()
            } else {
                Some(false)
            };
            if let Ok(mut guard) = snapshot.lock() {
                media.probe_seq = guard.media.probe_seq.wrapping_add(1);
                guard.media = media;
            }
            return (true, mask);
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
    cmd_tx: &async_channel::Sender<SysCommand>,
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
            routes,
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
    let lid_read = if mask.lid || mask.battery {
        read_lid_closed(
            routes.hw_for(LiveDomain::Power),
            routes.policy.is_live(LiveDomain::Power),
            routes.real_system.is_some(),
        )
        .await
    } else {
        None
    };
    let battery_read = if mask.battery {
        Some(read_upower_battery(routes.hw_for(LiveDomain::Battery)).await)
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

    let mut schedule_bat_retry = false;
    let mut schedule_media_len_retry = false;
    let changed = if let Ok(mut guard) = snapshot.lock() {
        let mut next = guard.clone();
        if let Some(m) = media {
            schedule_media_len_retry =
                routes.take_media_len_retry(&m.player, &m.title, m.length_us, m.status);
            next.media = m;
        }
        if let Some(t) = tray {
            next.tray_items = t;
        }
        if let Some(bat_res) = battery_read {
            let (reconciled, want_retry) = reconcile_battery_snapshot(
                &guard.battery,
                bat_res,
                lid_read,
                routes.in_resume_grace(),
            );
            next.battery = reconciled;
            if want_retry {
                schedule_bat_retry = routes.take_battery_retry();
            } else if next.battery.present {
                routes.reset_battery_retry();
            }
        } else if let Some(closed) = lid_read {
            next.battery.lid_closed = closed;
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
            true
        } else {
            false
        }
    } else {
        false
    };

    if schedule_bat_retry {
        schedule_delayed_cmd(cmd_tx, 1500, SysCommand::RefreshBattery);
    }
    if schedule_media_len_retry {
        schedule_delayed_cmd(cmd_tx, 1200, SysCommand::RefreshMedia);
    }
    changed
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

fn owned_value_to_u64_us(v: &OwnedValue) -> Option<u64> {
    if let Ok(c) = v.try_clone()
        && let Ok(x) = i64::try_from(c)
    {
        return Some(x.max(0) as u64);
    }
    if let Ok(c) = v.try_clone()
        && let Ok(x) = u64::try_from(c)
    {
        return Some(x);
    }
    if let Ok(c) = v.try_clone()
        && let Ok(x) = i32::try_from(c)
    {
        return Some(x.max(0) as u64);
    }
    if let Ok(c) = v.try_clone()
        && let Ok(x) = u32::try_from(c)
    {
        return Some(u64::from(x));
    }
    if let Ok(c) = v.try_clone()
        && let Ok(x) = f64::try_from(c)
        && x.is_finite()
        && x >= 0.0
    {
        return Some(x.round() as u64);
    }
    None
}

fn preserve_known_track_length(snap: &mut MediaSnapshot, prev: Option<&MediaSnapshot>) {
    if snap.length_us > 0 || snap.title.is_empty() {
        return;
    }
    let Some(p) = prev else {
        return;
    };
    if p.length_us == 0
        || p.player != snap.player
        || p.title != snap.title
        || p.artist != snap.artist
    {
        return;
    }
    if let (Some(prev_tid), Some(cur_tid)) = (p.track_id.as_deref(), snap.track_id.as_deref())
        && prev_tid != cur_tid
    {
        return;
    }
    snap.length_us = p.length_us;
}

async fn get_mpris_position_us(session: &Connection, dest: &str) -> Option<u64> {
    let v = get_prop(
        session,
        dest,
        "/org/mpris/MediaPlayer2",
        "org.mpris.MediaPlayer2.Player",
        "Position",
    )
    .await?;
    owned_value_to_u64_us(&v)
}

#[allow(clippy::too_many_arguments)]
fn detect_frozen_media_position(
    slot: &mut Option<(String, String, u64, Instant)>,
    player: &str,
    title: &str,
    status: PlaybackStatus,
    rate_stalled: bool,
    position_missing: bool,
    position_us: u64,
    now: Instant,
) -> bool {
    if position_missing {
        *slot = None;
        return true;
    }
    if status != PlaybackStatus::Playing || rate_stalled {
        *slot = None;
        return false;
    }
    if let Some((prev_player, prev_title, prev_pos, since)) = slot.as_ref()
        && prev_player == player
        && prev_title == title
        && *prev_pos == position_us
    {
        return now.saturating_duration_since(*since) >= Duration::from_millis(1500);
    }
    *slot = Some((player.to_string(), title.to_string(), position_us, now));
    false
}

async fn read_mpris(
    routes: &BusRoutes,
    session: &Connection,
    preferred_player: Option<&str>,
    prev: Option<&MediaSnapshot>,
) -> Option<MediaSnapshot> {
    let bus_names = list_mpris_bus_names(session).await?;
    if bus_names.is_empty() {
        let empty = MediaSnapshot::default();
        routes.observe_media_position(&empty, Instant::now());
        return Some(empty);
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
    let raw_position_us = get_mpris_position_us(session, &player).await;
    let position_missing = raw_position_us.is_none();
    let position_us = raw_position_us.unwrap_or(0);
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
    let rate_val = get_prop(session, &player, path, iface, "Rate")
        .await
        .and_then(|v| f64::try_from(v).ok());
    let rate_stalled = rate_val.is_some_and(|r| !r.is_finite() || r <= 0.01);
    let rate_milli = match rate_val {
        Some(r) if r.is_finite() && r > 0.01 => (r.clamp(0.1, 8.0) * 1000.0).round() as u32,
        Some(_) => 0,
        None => 1000,
    };

    let mut snap = MediaSnapshot {
        player: player.clone(),
        player_label: active_info.label,
        status: active_info.status,
        position_us,
        shuffle,
        loop_status,
        can_seek,
        rate_stalled,
        rate_milli,
        position_missing,
        position_frozen: position_missing,
        audio_active: if active_info.status == PlaybackStatus::Playing && !rate_stalled {
            prev.and_then(|p| p.audio_active)
        } else {
            None
        },
        probe_seq: prev.map_or(0, |p| p.probe_seq),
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
            snap.length_us = owned_value_to_u64_us(v).unwrap_or(0);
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

    // Browsers (notably YouTube under Firefox/Zen) can transiently omit `mpris:length`
    // while seeking or re-buffering the exact same video; keep the known duration instead
    // of collapsing the seekbar back to `00:00`.
    preserve_known_track_length(&mut snap, prev);

    snap.position_frozen = routes.observe_media_position(&snap, Instant::now());

    // Only bump `position_seq` when playback state/position/track actually updated (Zero-Idle diff).
    snap.position_seq = match prev {
        Some(p)
            if p.player == snap.player
                && p.title == snap.title
                && p.status == snap.status
                && p.position_us == snap.position_us
                && p.length_us == snap.length_us
                && p.rate_stalled == snap.rate_stalled
                && p.position_missing == snap.position_missing
                && p.position_frozen == snap.position_frozen =>
        {
            p.position_seq
        }
        Some(p) => p.position_seq.wrapping_add(1),
        None => 1,
    };

    Some(snap)
}

#[derive(Debug, Clone, PartialEq)]
struct BatteryFields {
    percentage: f64,
    charging: bool,
    time_to_empty_secs: i64,
    time_to_full_secs: i64,
    on_battery: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum UpowerBatteryRead {
    Present(BatteryFields),
    Absent { on_battery: Option<bool> },
    TransientError,
}

fn is_dbus_missing_object_error(err: &zbus::Error) -> bool {
    if let zbus::Error::MethodError(name, _, _) = err {
        let s = name.as_str();
        matches!(
            s,
            "org.freedesktop.DBus.Error.UnknownObject"
                | "org.freedesktop.DBus.Error.UnknownInterface"
                | "org.freedesktop.DBus.Error.UnknownProperty"
        )
    } else {
        false
    }
}

fn parse_acpi_lid_state(raw: &str) -> Option<bool> {
    let val = raw
        .lines()
        .find_map(|l| l.split_once(':').map(|(_, v)| v.trim()))
        .unwrap_or_else(|| raw.trim());
    if val.eq_ignore_ascii_case("closed") {
        Some(true)
    } else if val.eq_ignore_ascii_case("open") {
        Some(false)
    } else {
        None
    }
}

fn read_acpi_lid_closed() -> Option<bool> {
    let entries = std::fs::read_dir("/proc/acpi/button/lid").ok()?;
    for entry in entries.flatten() {
        let state_path = entry.path().join("state");
        if let Ok(raw) = std::fs::read_to_string(state_path)
            && let Some(closed) = parse_acpi_lid_state(&raw)
        {
            return Some(closed);
        }
    }
    None
}

/// Read laptop lid switch state independently of UPower `DisplayDevice`.
/// Prefers kernel ACPI `/proc/acpi/button/lid/*/state` on live hosts (zero lag between UPower
/// and logind evdev updates), then falls back to `login1.LidClosed` and `UPower.LidIsClosed`.
/// Returns `None` on transient D-Bus error so callers preserve the previous state.
async fn read_lid_closed(
    hw_bus: &Connection,
    read_lid: bool,
    live_host_acpi: bool,
) -> Option<bool> {
    if !read_lid {
        // `battery` is a read-only passthrough; never let host lid events drive sleep policy.
        return Some(false);
    }
    if live_host_acpi
        && std::env::var_os("SIGV_ISOLATED").is_none()
        && let Some(closed) = read_acpi_lid_closed()
    {
        return Some(closed);
    }
    let login1 = get_prop(
        hw_bus,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
        "LidClosed",
    )
    .await
    .and_then(|v| bool::try_from(v).ok());
    let upower = get_prop(
        hw_bus,
        "org.freedesktop.UPower",
        "/org/freedesktop/UPower",
        "org.freedesktop.UPower",
        "LidIsClosed",
    )
    .await
    .and_then(|v| bool::try_from(v).ok());
    match (login1, upower) {
        (Some(a), Some(b)) => Some(a || b),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

async fn read_upower_battery(hw_bus: &Connection) -> UpowerBatteryRead {
    let dest = "org.freedesktop.UPower";
    let path = "/org/freedesktop/UPower/devices/DisplayDevice";
    let iface = "org.freedesktop.UPower.Device";

    let props_map: Option<HashMap<String, OwnedValue>> = match hw_bus
        .call_method(
            Some(dest),
            path,
            Some("org.freedesktop.DBus.Properties"),
            "GetAll",
            &(iface,),
        )
        .await
    {
        Ok(reply) => reply
            .body()
            .deserialize::<HashMap<String, OwnedValue>>()
            .ok(),
        Err(err) if is_dbus_missing_object_error(&err) => {
            let on_battery = get_prop(
                hw_bus,
                dest,
                "/org/freedesktop/UPower",
                "org.freedesktop.UPower",
                "OnBattery",
            )
            .await
            .and_then(|v| bool::try_from(v).ok());
            return UpowerBatteryRead::Absent { on_battery };
        }
        Err(_) => return UpowerBatteryRead::TransientError,
    };

    let Some(map) = props_map else {
        return UpowerBatteryRead::TransientError;
    };

    let get_f64 = |k: &str| {
        map.get(k)
            .and_then(|v| v.try_clone().ok())
            .and_then(|v| f64::try_from(v).ok())
    };
    let get_bool = |k: &str| {
        map.get(k)
            .and_then(|v| v.try_clone().ok())
            .and_then(|v| bool::try_from(v).ok())
    };
    let get_u32 = |k: &str| {
        map.get(k)
            .and_then(|v| v.try_clone().ok())
            .and_then(|v| u32::try_from(v).ok())
    };
    let get_i64 = |k: &str| {
        map.get(k)
            .and_then(|v| v.try_clone().ok())
            .and_then(|v| i64::try_from(v).ok())
    };

    let on_battery_prop = get_prop(
        hw_bus,
        dest,
        "/org/freedesktop/UPower",
        "org.freedesktop.UPower",
        "OnBattery",
    )
    .await
    .and_then(|v| bool::try_from(v).ok());

    let present = get_bool("IsPresent").unwrap_or(true);
    let dev_type = get_u32("Type");
    // UPower DisplayDevice reports `Type == 0` (Unknown) or `IsPresent == false` when no battery exists.
    if !present || dev_type == Some(0) {
        return UpowerBatteryRead::Absent {
            on_battery: on_battery_prop,
        };
    }

    let Some(pct) = get_f64("Percentage") else {
        return UpowerBatteryRead::TransientError;
    };
    let state = get_u32("State").unwrap_or(2);
    let tte = get_i64("TimeToEmpty").unwrap_or(0);
    let ttf = get_i64("TimeToFull").unwrap_or(0);
    let charging = matches!(state, 1 | 4);
    let on_battery = on_battery_prop.unwrap_or(!charging);

    UpowerBatteryRead::Present(BatteryFields {
        percentage: pct.clamp(0.0, 100.0),
        charging,
        time_to_empty_secs: tte,
        time_to_full_secs: ttf,
        on_battery,
    })
}

/// Pure reconciliation of battery + lid snapshots.
/// - Transient D-Bus errors NEVER erase a known battery or flip `on_battery` / `lid_closed`.
/// - During the post-resume grace window, a transient `Absent` reading while ACPI EC re-probes
///   preserves the previous battery reading and schedules a bounded retry.
/// - Outside resume grace (desktop / battery-less VM), `Absent` clears cleanly to `present = false`
///   while still updating `lid_closed` independently.
fn reconcile_battery_snapshot(
    prev: &crate::BatterySnapshot,
    bat_read: UpowerBatteryRead,
    lid_read: Option<bool>,
    in_resume_grace: bool,
) -> (crate::BatterySnapshot, bool) {
    let lid_closed = lid_read.unwrap_or(prev.lid_closed);
    match bat_read {
        UpowerBatteryRead::Present(f) => (
            crate::BatterySnapshot {
                present: true,
                percentage: f.percentage,
                charging: f.charging,
                time_to_empty_secs: f.time_to_empty_secs,
                time_to_full_secs: f.time_to_full_secs,
                on_battery: f.on_battery,
                lid_closed,
            },
            false,
        ),
        UpowerBatteryRead::Absent { on_battery } => {
            if prev.present && in_resume_grace {
                let mut kept = prev.clone();
                kept.lid_closed = lid_closed;
                if let Some(ob) = on_battery {
                    kept.on_battery = ob;
                }
                (kept, true)
            } else {
                (
                    crate::BatterySnapshot {
                        present: false,
                        percentage: 0.0,
                        charging: false,
                        time_to_empty_secs: 0,
                        time_to_full_secs: 0,
                        on_battery: on_battery.unwrap_or(false),
                        lid_closed,
                    },
                    false,
                )
            }
        }
        UpowerBatteryRead::TransientError => {
            let mut kept = prev.clone();
            kept.lid_closed = lid_closed;
            (kept, true)
        }
    }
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
    if powered {
        match hw_bus
            .call_method(
                Some(dest),
                "/",
                Some("org.freedesktop.DBus.ObjectManager"),
                "GetManagedObjects",
                &(),
            )
            .await
        {
            Ok(reply) => match reply.body().deserialize::<HashMap<
                OwnedObjectPath,
                HashMap<String, HashMap<String, OwnedValue>>,
            >>() {
                Ok(objects) => {
                    for ifaces in objects.values() {
                        if let Some(dev) = ifaces.get("org.bluez.Device1")
                            && let Some(conn_val) =
                                dev.get("Connected").and_then(|v| v.try_clone().ok())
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
                Err(err) => {
                    eprintln!("[sigv-sys] bluez GetManagedObjects deserialize error: {err}");
                }
            },
            Err(err) => {
                eprintln!("[sigv-sys] bluez GetManagedObjects call error: {err}");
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
        && let Some(s) = crate::settings_sys::run_cmd_stdout_timeout(
            "powerprofilesctl",
            &["get"],
            Duration::from_secs(2),
        )
    {
        return Some(PowerProfile::parse(&s));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BatterySnapshot;

    #[test]
    fn transient_upower_error_preserves_battery_and_still_updates_lid() {
        let prev = BatterySnapshot {
            present: true,
            percentage: 74.0,
            charging: false,
            time_to_empty_secs: 9000,
            time_to_full_secs: 0,
            on_battery: true,
            lid_closed: false,
        };
        let (next, retry) = reconcile_battery_snapshot(
            &prev,
            UpowerBatteryRead::TransientError,
            Some(true),
            false,
        );
        assert!(retry);
        assert!(next.present);
        assert_eq!(next.percentage, 74.0);
        assert!(next.on_battery);
        assert!(next.lid_closed, "lid state must still update even when DisplayDevice fails");
    }

    #[test]
    fn resume_grace_absorbs_transient_absent_and_clears_after_grace() {
        let prev = BatterySnapshot {
            present: true,
            percentage: 62.0,
            charging: false,
            time_to_empty_secs: 5400,
            time_to_full_secs: 0,
            on_battery: true,
            lid_closed: true,
        };
        // During resume grace, transient IsPresent=false keeps battery & requests retry while updating lid.
        let (during, retry) = reconcile_battery_snapshot(
            &prev,
            UpowerBatteryRead::Absent {
                on_battery: Some(true),
            },
            Some(false),
            true,
        );
        assert!(retry);
        assert!(during.present);
        assert_eq!(during.percentage, 62.0);
        assert!(during.on_battery);
        assert!(!during.lid_closed);

        // Outside resume grace (desktop / battery-less VM), Absent clears honestly to present=false.
        let (after, retry_after) = reconcile_battery_snapshot(
            &prev,
            UpowerBatteryRead::Absent {
                on_battery: Some(false),
            },
            Some(true),
            false,
        );
        assert!(!retry_after);
        assert!(!after.present);
        assert_eq!(after.percentage, 0.0);
        assert!(after.lid_closed);
    }

    #[test]
    fn prepare_for_sleep_only_triggers_refresh_on_resume_false() {
        let pre_sleep = zbus::Message::signal(
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            "PrepareForSleep",
        )
        .unwrap()
        .build(&(true,))
        .unwrap();
        assert!(!is_prepare_for_sleep_resume(&pre_sleep));
        assert!(!classify_signal_mask(&pre_sleep).any());

        let post_resume = zbus::Message::signal(
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            "PrepareForSleep",
        )
        .unwrap()
        .build(&(false,))
        .unwrap();
        assert!(is_prepare_for_sleep_resume(&post_resume));
        let mask = classify_signal_mask(&post_resume);
        assert!(mask.battery && mask.lid && mask.network && mask.bluetooth);
    }

    #[test]
    fn login1_properties_changed_marks_lid_independently() {
        let sig = zbus::Message::signal(
            "/org/freedesktop/login1",
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
        )
        .unwrap()
        .build(&("org.freedesktop.login1.Manager",))
        .unwrap();
        let mask = classify_signal_mask(&sig);
        assert!(mask.lid);
        assert!(!mask.battery);
    }

    #[test]
    fn ephemeral_unique_bus_name_does_not_trigger_tray_storm() {
        let ephemeral = zbus::Message::signal(
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameOwnerChanged",
        )
        .unwrap()
        .build(&(":1.4242", "", ":1.4242"))
        .unwrap();
        assert!(!classify_signal_mask(&ephemeral).any());

        let mpris = zbus::Message::signal(
            "/org/mpris/MediaPlayer2",
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
        )
        .unwrap()
        .build(&("org.mpris.MediaPlayer2.Player",))
        .unwrap();
        let mask = classify_signal_mask(&mpris);
        assert!(mask.media);
        assert!(!mask.tray);
    }

    #[test]
    fn detect_frozen_media_position_requires_elapsed_stall_and_guards_missing_or_zero() {
        let mut slot = None;
        let t0 = Instant::now();
        // Initial read is never frozen when position is present.
        assert!(!detect_frozen_media_position(
            &mut slot,
            "org.mpris.MediaPlayer2.zen",
            "Jellyfish",
            PlaybackStatus::Playing,
            false,
            false,
            202_000_000,
            t0,
        ));
        // Rapid back-to-back signal (< 1500ms) must not falsely trip frozen.
        assert!(!detect_frozen_media_position(
            &mut slot,
            "org.mpris.MediaPlayer2.zen",
            "Jellyfish",
            PlaybackStatus::Playing,
            false,
            false,
            202_000_000,
            t0 + Duration::from_millis(400),
        ));
        // Same position after >= 1500ms while still Playing -> frozen!
        assert!(detect_frozen_media_position(
            &mut slot,
            "org.mpris.MediaPlayer2.zen",
            "Jellyfish",
            PlaybackStatus::Playing,
            false,
            false,
            202_000_000,
            t0 + Duration::from_millis(1800),
        ));
        // Once position advances, immediately unfreezes.
        assert!(!detect_frozen_media_position(
            &mut slot,
            "org.mpris.MediaPlayer2.zen",
            "Jellyfish",
            PlaybackStatus::Playing,
            false,
            false,
            204_000_000,
            t0 + Duration::from_millis(2500),
        ));
        // Players stuck reporting Position=0 across >= 1500ms are marked frozen so the UI
        // never walks forward on its own without real data.
        assert!(!detect_frozen_media_position(
            &mut slot,
            "org.mpris.MediaPlayer2.mpv",
            "Stream",
            PlaybackStatus::Playing,
            false,
            false,
            0,
            t0 + Duration::from_secs(5),
        ));
        assert!(detect_frozen_media_position(
            &mut slot,
            "org.mpris.MediaPlayer2.mpv",
            "Stream",
            PlaybackStatus::Playing,
            false,
            false,
            0,
            t0 + Duration::from_secs(10),
        ));
        // Missing Position property is immediately frozen.
        assert!(detect_frozen_media_position(
            &mut slot,
            "org.mpris.MediaPlayer2.mpv",
            "Stream",
            PlaybackStatus::Playing,
            false,
            true,
            0,
            t0 + Duration::from_secs(11),
        ));
    }

    #[test]
    fn preserve_known_track_length_guards_same_track_but_clears_on_track_change() {
        let prev = MediaSnapshot {
            player: "org.mpris.MediaPlayer2.zen.instance1".into(),
            title: "Gentle Whispering".into(),
            artist: "Seraph ASMR".into(),
            length_us: 1_901_000_000,
            ..Default::default()
        };
        let mut same_track_missing_len = MediaSnapshot {
            player: "org.mpris.MediaPlayer2.zen.instance1".into(),
            title: "Gentle Whispering".into(),
            artist: "Seraph ASMR".into(),
            length_us: 0,
            ..Default::default()
        };
        preserve_known_track_length(&mut same_track_missing_len, Some(&prev));
        assert_eq!(same_track_missing_len.length_us, 1_901_000_000);

        let mut next_video = MediaSnapshot {
            player: "org.mpris.MediaPlayer2.zen.instance1".into(),
            title: "Different Video".into(),
            artist: "Seraph ASMR".into(),
            length_us: 0,
            ..Default::default()
        };
        preserve_known_track_length(&mut next_video, Some(&prev));
        assert_eq!(next_video.length_us, 0);
    }

    #[test]
    fn owned_value_to_u64_us_handles_all_dbus_numeric_types() {
        assert_eq!(owned_value_to_u64_us(&OwnedValue::from(1_901_000_000_i64)), Some(1_901_000_000));
        assert_eq!(owned_value_to_u64_us(&OwnedValue::from(1_901_000_000_u64)), Some(1_901_000_000));
        assert_eq!(owned_value_to_u64_us(&OwnedValue::from(-5_i64)), Some(0));
        assert_eq!(owned_value_to_u64_us(&OwnedValue::from(500_000_i32)), Some(500_000));
        assert_eq!(owned_value_to_u64_us(&OwnedValue::from(500_000_u32)), Some(500_000));
        assert_eq!(owned_value_to_u64_us(&OwnedValue::from(782_000_000.0_f64)), Some(782_000_000));
    }

    #[test]
    fn parse_acpi_lid_state_handles_open_and_closed() {
        assert_eq!(parse_acpi_lid_state("state:      closed\n"), Some(true));
        assert_eq!(parse_acpi_lid_state("state:      open\n"), Some(false));
        assert_eq!(parse_acpi_lid_state("state: unknown\n"), None);
        assert_eq!(parse_acpi_lid_state(""), None);
    }

    #[test]
    fn bluez_and_nm_signal_filters_ignore_high_frequency_rssi_and_ap_beacons() {
        let mut rssi_map: HashMap<&str, Value<'_>> = HashMap::new();
        rssi_map.insert("RSSI", Value::from(-62_i16));
        let empty_inv: Vec<&str> = Vec::new();
        let ble_rssi = zbus::Message::signal(
            "/org/bluez/hci0/dev_D3_97_E1_95_E6_AD",
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
        )
        .unwrap()
        .build(&("org.bluez.Device1", rssi_map, empty_inv.clone()))
        .unwrap();
        assert!(!classify_signal_mask(&ble_rssi).bluetooth);

        let mut conn_map: HashMap<&str, Value<'_>> = HashMap::new();
        conn_map.insert("Connected", Value::from(true));
        let ble_conn = zbus::Message::signal(
            "/org/bluez/hci0/dev_D3_97_E1_95_E6_AD",
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
        )
        .unwrap()
        .build(&("org.bluez.Device1", conn_map, empty_inv.clone()))
        .unwrap();
        assert!(classify_signal_mask(&ble_conn).bluetooth);

        let mut ap_map: HashMap<&str, Value<'_>> = HashMap::new();
        ap_map.insert("Strength", Value::from(72_u8));
        let nm_ap = zbus::Message::signal(
            "/org/freedesktop/NetworkManager/AccessPoint/42",
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
        )
        .unwrap()
        .build(&("org.freedesktop.NetworkManager.AccessPoint", ap_map, empty_inv.clone()))
        .unwrap();
        assert!(!classify_signal_mask(&nm_ap).network);

        let mut nm_map: HashMap<&str, Value<'_>> = HashMap::new();
        nm_map.insert("WirelessEnabled", Value::from(true));
        let nm_root = zbus::Message::signal(
            "/org/freedesktop/NetworkManager",
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
        )
        .unwrap()
        .build(&("org.freedesktop.NetworkManager", nm_map, empty_inv))
        .unwrap();
        assert!(classify_signal_mask(&nm_root).network);
    }

    #[test]
    fn separate_signal_drainer_keeps_rpc_connection_unblocked_under_signal_burst() {
        if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
            return;
        }
        futures_lite::future::block_on(async {
            let rpc_conn = zbus::connection::Builder::session()
                .unwrap()
                .method_timeout(Duration::from_millis(500))
                .build()
                .await
                .unwrap();
            let sig_conn = zbus::connection::Builder::session()
                .unwrap()
                .method_timeout(Duration::from_millis(500))
                .build()
                .await
                .unwrap();
            let pub_conn = zbus::connection::Builder::session()
                .unwrap()
                .name("org.sigv.TestSysService")
                .unwrap()
                .build()
                .await
                .unwrap();

            add_sender_signal_match(
                &sig_conn,
                "org.sigv.TestSysService",
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
            )
            .await
            .expect("add_sender_signal_match");

            let pending = Arc::new(Mutex::new(PendingSignals::default()));
            let snapshot = Arc::new(Mutex::new(SystemSnapshot::default()));
            let (wake_tx, wake_rx) = async_channel::bounded::<()>(1);
            spawn_signal_drainer(SignalDrainerSpec {
                label: "test",
                conn: sig_conn,
                subscribe_session: false,
                subscribe_system: false,
                local_sni_watcher: None,
                snapshot,
                pending: Arc::clone(&pending),
                wake_tx,
                err_mask: RefreshMask::ALL,
            });
            // Brief settle for drainer thread to attach MessageStream.
            std::thread::sleep(Duration::from_millis(30));

            // Burst 120 signals (> 64-slot MessageStream capacity) without waking the consumer.
            for i in 0..120u32 {
                let mut changed: HashMap<&str, Value<'_>> = HashMap::new();
                changed.insert("Powered", Value::from(i % 2 == 0));
                let invalidated: Vec<&str> = Vec::new();
                pub_conn
                    .emit_signal(
                        None::<&str>,
                        "/org/bluez/hci0",
                        "org.freedesktop.DBus.Properties",
                        "PropertiesChanged",
                        &("org.bluez.Adapter1", changed, invalidated),
                    )
                    .await
                    .unwrap();
            }

            // RPC on the dedicated RPC connection succeeds immediately without deadlock.
            let rpc_ok = rpc_conn
                .call_method(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    Some("org.freedesktop.DBus"),
                    "GetId",
                    &(),
                )
                .await
                .is_ok();
            assert!(rpc_ok, "RPC connection must never deadlock under signal bursts");

            let woke = crate::dbusmenu::timeout_future(Duration::from_secs(1), wake_rx.recv())
                .await
                .is_some();
            assert!(woke, "dedicated signal drainer must wake bus loop");
            let mask = pending.lock().unwrap().mask;
            assert!(mask.bluetooth, "bluetooth mask must be coalesced from burst");
        });
    }
}
