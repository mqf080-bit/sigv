//! SIGV resident desktop shell daemon (`sigv-daemon`).
//!
//! Integrates:
//! - Resident `sigv-bar` (1:1 Stage 2 mockup + W4 wheel debounce & 160ms glide + Album Chroma pill)
//! - Static zero-GPU `wl_shm` `Layer::Background` wallpaper + single-decode async worker
//! - Lazy transient GPU overlays (`sigv-osd`, `sigv-notify`, `sigv-launcher` with Fcitx5 IME,
//!   `sigv-control`, `sigv-media`, `sigv-tray`, `sigv-inbox`)
//! - Native `org.freedesktop.Notifications` + event-driven system D-Bus (`zbus 5` + `async-io`)
//! - Live `NiriBackend` EventStream + `inotify` config hot-reload + JSON-Lines sockets

mod art;
mod bar;
mod control;
mod dashboard;
mod ecosystem_bridge;
mod eww_bridge;
mod files;
mod inbox;
mod launcher;
mod lock;
mod media;
mod nightlight;
mod notify;
mod osd;
mod spectrum;
mod supervisor;
mod tray;
mod weather_icons;
mod widgets;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use calloop::channel::{self, Sender};
use chrono::{Local, Timelike};
use clap::Parser;
use sigv_chroma::{
    ChromaPolarity, ChromaScheme, ChromaTuning, ExtractionResult, PolarityTokens,
    extract_from_dynamic_image, static_preset,
};
use sigv_config::{
    BarEdge, BarForm, ConfigWatcher, Material, Polarity, SigvConfig, WallpaperBackend, WidgetStyle,
    config_dir, niri_kdl, runtime_dir,
};
use sigv_ipc::{
    CLI_SOCKET_NAME, CliRequest, CliResponse, CompositorBackend, DaemonMetrics, DaemonToHelper,
    HelperToDaemon, MockCompositorBackend, NiriBackend, WIDGETS_SOCKET_NAME,
};
use sigv_motion::{CubicBezier, MotionPersonality, MotionSpec, RevealGrammar};
use sigv_render::SurfaceId;
use sigv_render::layout::{Element, WidgetId};
use sigv_render::text_input::PendingImeUpdate;
use sigv_render::wallpaper::{
    decode_wallpaper_image, rasterize_dynamic_image_blurred_xrgb8888,
    rasterize_dynamic_image_rgba8, rasterize_dynamic_image_xrgb8888,
};
use sigv_render::wayland::{
    BarGeometry, OverlaySpec, ReadyWallpaper, RenderTelemetry, ShellApp, ShellInteraction,
    ShellKeyEvent, WakeSignal, run_wayland_shell,
};
use sigv_sys::{
    BluetoothSnapshot, NetworkSnapshot, PlaybackStatus, PowerProfile, SystemPowerAction,
};
use sigv_sys::bus::{SysCommand, SystemBusClient, spawn_system_bus};
use sigv_sys::notifications::{
    IncomingNotification, NotificationBusEvent, NotificationCloseReason, NotificationEmitter,
    NotifyUrgency, spawn_notification_daemon,
};

use crate::bar::W4MotionState;
use crate::control::ControlController;
use crate::dashboard::{DashboardContext, DashboardController};
use crate::eww_bridge::EwwBridge;
use crate::inbox::InboxController;
use crate::launcher::{
    LauncherAction, LauncherController, copy_to_wayland_clipboard, spawn_detached_exec,
    spawn_open_path, spawn_sigv_command, spawn_sigv_in_terminal,
};
use crate::lock::{LockController, LockRenderContext};
use crate::media::MediaController;
use crate::nightlight::NightLightController;
use crate::notify::NotifyController;
use crate::osd::{OsdController, OsdKind};
use crate::supervisor::HelperSupervisor;
use crate::tray::TrayController;
use crate::widgets::{WidgetHostController, WidgetRenderContext};

#[derive(Debug, Parser)]
#[command(name = "sigv-daemon", about = "SIGV Wayland shell daemon for Niri 26.04+")]
struct Args {
    /// Use in-memory mock Niri backend instead of connecting to $NIRI_SOCKET.
    #[arg(long)]
    mock_niri: bool,

    /// Run without Wayland/GPU surfaces (for automated virtual harness & CI verification).
    #[arg(long)]
    headless: bool,

    /// Restrict active surfaces (comma-separated, e.g. bar,osd).
    #[arg(long, value_delimiter = ',')]
    only: Vec<String>,

    /// Override SIGV runtime socket directory (defaults to $SIGV_RUNTIME_DIR).
    #[arg(long)]
    runtime_dir: Option<PathBuf>,

    /// Override SIGV config directory (defaults to $XDG_CONFIG_HOME/sigv).
    #[arg(long)]
    config_dir: Option<PathBuf>,

    /// Disable automatic launching of configured Python helpers from widgets.toml.
    #[arg(long)]
    no_helpers: bool,
}

struct ConnectedHelper {
    slot: String,
    stream: UnixStream,
    last_payload: Option<serde_json::Value>,
}

struct WallpaperJob {
    generation: u64,
    path: PathBuf,
    tuning: ChromaTuning,
    raster_sizes: Vec<(u32, u32)>,
    /// `Some(sigma)` when the built-in blurred backdrop copy should be rasterized too.
    backdrop_sigma: Option<f32>,
}

struct DaemonState {
    config_dir: PathBuf,
    runtime_dir: PathBuf,
    config: SigvConfig,
    cached_extraction: Option<(PathBuf, ChromaTuning, ExtractionResult)>,
    tokens: PolarityTokens,
    theme_epoch: u64,
    ready_wallpapers: BTreeMap<(u32, u32), ReadyWallpaper>,
    backdrop_rule_ok: bool,
    primary_output_from_kdl: Option<String>,
    lock_wallpaper_rgba: Option<(String, u32, u32, Arc<Vec<u8>>)>,
    wallpaper_viewports_phys: Vec<(u32, u32)>,
    wallpaper_gen: Arc<AtomicU64>,
    wallpaper_tx: Option<mpsc::Sender<WallpaperJob>>,
    headless: bool,
    compositor: Box<dyn CompositorBackend>,
    sys_bus: SystemBusClient,
    telemetry: Arc<RenderTelemetry>,
    mapped_surfaces: BTreeSet<String>,
    w4_motion: W4MotionState,
    w4_motion_by_output: BTreeMap<String, W4MotionState>,
    active_bar_output: Option<String>,
    osd: OsdController,
    notify: NotifyController,
    notify_emitter: NotificationEmitter,
    launcher: LauncherController,
    dashboard: DashboardController,
    lock: LockController,
    username: String,
    control: ControlController,
    nightlight: NightLightController,
    media: MediaController,
    tray: TrayController,
    bar_scale: f32,
    inbox: InboxController,
    widgets: WidgetHostController,
    eww_bridge: EwwBridge,
    supervisor: Option<HelperSupervisor>,
    last_inbox_visible: bool,
    last_ws_occluded: Option<bool>,
    last_notified_net: Option<NetworkSnapshot>,
    last_notified_bt: Option<BluetoothSnapshot>,
    last_notified_power_profile: Option<PowerProfile>,
    last_lid_closed: Option<bool>,
    last_on_battery: Option<bool>,
    last_sleep_prepare_seq: u64,
    pending_sleep_release: bool,
    lock_frame_committed: bool,
    last_resume_seq: u64,
    pending_media_suspend: bool,
    media_defer: MediaDeferTracker,
    audio_live: bool,
    power_live: bool,
    next_media_sync_at: Option<Instant>,
    /// Deadline for the lock-screen suspend timeout; armed when the lock surface appears.
    lock_suspend_at: Option<Instant>,
    next_cli_notify_id: AtomicU32,
    helpers: BTreeMap<String, ConnectedHelper>,
    shutdown: Arc<AtomicBool>,
    wake_tx: Option<Sender<WakeSignal>>,
}

fn parse_scheme_name(name: &str) -> ChromaScheme {
    match name.trim().to_ascii_lowercase().as_str() {
        "adjacent" => ChromaScheme::Adjacent,
        "industrial" => ChromaScheme::Industrial,
        "obsidian" => ChromaScheme::Obsidian,
        "chalk" => ChromaScheme::Chalk,
        _ => ChromaScheme::Vivid,
    }
}

fn motion_spec_from_config(cfg: &SigvConfig) -> MotionSpec {
    let personality = match cfg.motion.personality.trim().to_ascii_lowercase().as_str() {
        "tactical" | "tactical-snap" => MotionPersonality::TacticalSnap,
        "sculptural" | "sculptural-glide" => MotionPersonality::SculpturalGlide,
        "zero" | "zero-motion" => MotionPersonality::ZeroMotion,
        _ => MotionPersonality::SigvExpo,
    };
    let mut spec = MotionSpec::from_personality(personality);
    let eb = cfg.motion.enter_bezier;
    let xb = cfg.motion.exit_bezier;
    spec.enter_curve = CubicBezier::clamped(eb[0], eb[1], eb[2], eb[3]);
    spec.exit_curve = CubicBezier::clamped(xb[0], xb[1], xb[2], xb[3]);
    spec.enter_ms = cfg.motion.enter_ms;
    spec.exit_ms = cfg.motion.exit_ms;
    spec.shift_px = cfg.motion.shift_px;
    spec.stagger_ms = cfg.motion.stagger_ms;
    spec.stagger_cap_ms = cfg.motion.stagger_cap_ms;
    spec.slow_scale = cfg.motion.slow_scale;
    spec.reveal = match cfg.motion.reveal.trim().to_ascii_lowercase().as_str() {
        "slide" | "slide-fade" => RevealGrammar::SlideFade,
        "blade" | "pure-clip" => RevealGrammar::PureClip,
        _ => RevealGrammar::Curtain,
    };
    spec
}

fn current_tuning(cfg: &SigvConfig) -> ChromaTuning {
    ChromaTuning {
        hue_shift_deg: cfg.theme.hue_shift_deg,
        chroma_ceiling: cfg.theme.chroma_ceiling,
    }
}

fn resolve_tokens_cached(
    cfg: &SigvConfig,
    cached: Option<&(PathBuf, ChromaTuning, ExtractionResult)>,
) -> PolarityTokens {
    let scheme = parse_scheme_name(&cfg.theme.scheme);
    let pol = match cfg.theme.polarity {
        Polarity::Dark => ChromaPolarity::Dark,
        Polarity::Light => ChromaPolarity::Light,
    };

    if matches!(scheme, ChromaScheme::Obsidian | ChromaScheme::Chalk) {
        return static_preset(scheme).for_polarity(pol).clone();
    }

    if let Some(wall) = &cfg.theme.wallpaper
        && let Some((c_path, c_tuning, res)) = cached
        && c_path == wall
        && *c_tuning == current_tuning(cfg)
    {
        return res.scheme(scheme).for_polarity(pol).clone();
    }

    static_preset(ChromaScheme::Obsidian)
        .for_polarity(pol)
        .clone()
}

fn apply_external_wallpaper_if_needed(cfg: &SigvConfig) {
    if cfg.theme.wallpaper_backend != WallpaperBackend::Awww {
        return;
    }
    let Some(path) = &cfg.theme.wallpaper else {
        return;
    };
    let path = path.clone();
    thread::spawn(move || {
        match std::process::Command::new("awww")
            .arg("img")
            .arg(&path)
            .status()
        {
            Ok(status) if status.success() => {
                eprintln!("[sigv-daemon] applied wallpaper via awww: {}", path.display());
            }
            Ok(status) => eprintln!("[sigv-daemon] awww img exited with {status}"),
            Err(err) => eprintln!("[sigv-daemon] failed to spawn awww img: {err}"),
        }
    });
}

fn resolve_sigv_idle_bin() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("sigv-idle");
        if sibling.is_file() {
            return sibling;
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let user_bin = PathBuf::from(home).join(".local/bin/sigv-idle");
        if user_bin.is_file() {
            return user_bin;
        }
    }
    PathBuf::from("sigv-idle")
}

/// Ask the running `sigv-idle` supervisor to reload `power.toml` without blocking the daemon loop.
fn reload_sigv_idle_async(config_dir: &Path, runtime_dir: &Path) {
    let power_toml = config_dir.join("power.toml");
    let rt_dir = runtime_dir.to_path_buf();
    let bin = resolve_sigv_idle_bin();
    let _ = thread::Builder::new()
        .name("sigv-idle-reload".into())
        .spawn(move || {
            let mut cmd = std::process::Command::new(&bin);
            cmd.arg("--reload")
                .env("SIGV_IDLE_CONFIG", &power_toml)
                .env("SIGV_RUNTIME_DIR", &rt_dir)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            match cmd.status() {
                Ok(status) if status.success() => {
                    eprintln!("[sigv-daemon] reloaded sigv-idle from {}", power_toml.display());
                }
                Ok(status) => {
                    eprintln!("[sigv-daemon] sigv-idle --reload exited with {status}");
                }
                Err(err) => {
                    eprintln!("[sigv-daemon] sigv-idle --reload skipped ({}): {err}", bin.display());
                }
            }
        });
}

fn is_real_wifi_ssid(label: &str) -> bool {
    let t = label.trim();
    !t.is_empty()
        && !matches!(
            t,
            "Off" | "Disconnected" | "Connecting…" | "Connected" | "Wi-Fi" | "Wired LAN"
        )
}

/// A captive Wi-Fi portal is announced only when NetworkManager transitions into
/// `NM_CONNECTIVITY_PORTAL`, so repeated PropertiesChanged signals do not open a tab
/// storm. An initial portal (daemon started while already behind a portal) opens once.
fn portal_login_needed(prev: Option<&NetworkSnapshot>, cur: &NetworkSnapshot) -> bool {
    cur.portal && prev.is_none_or(|p| !p.portal)
}

fn portal_login_uri(net: &NetworkSnapshot) -> &str {
    net.portal_uri
        .as_deref()
        .filter(|uri| !uri.trim().is_empty())
        .unwrap_or("http://ping.archlinux.org/nm-check.txt")
}

fn is_valid_portal_uri(uri: &str) -> bool {
    let t = uri.trim();
    let Some(rest) = t
        .strip_prefix("https://")
        .or_else(|| t.strip_prefix("http://"))
    else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() {
        return false;
    }
    !t.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Resolve the real Linux login username from process UID (`/proc/self/status` + `/etc/passwd`)
/// rather than trusting a spoofable/unset `$USER` environment variable.
fn resolve_real_username() -> String {
    if let Ok(status) = fs::read_to_string("/proc/self/status")
        && let Some(uid_str) = status
            .lines()
            .find_map(|l| l.strip_prefix("Uid:"))
            .and_then(|rest| rest.split_whitespace().next())
        && let Ok(passwd) = fs::read_to_string("/etc/passwd")
    {
        for line in passwd.lines() {
            let mut fields = line.split(':');
            let Some(name) = fields.next() else { continue };
            let _pw = fields.next();
            let Some(uid) = fields.next() else { continue };
            if uid == uid_str && !name.trim().is_empty() {
                return name.to_string();
            }
        }
    }
    if let Ok(out) = std::process::Command::new("id").arg("-un").output()
        && out.status.success()
    {
        let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !name.is_empty() {
            return name;
        }
    }
    std::env::var("USER").unwrap_or_else(|_| "user".into())
}

/// Open the NetworkManager connectivity-check URI with the desktop browser. Captive
/// portals normally intercept this HTTP request and serve the login page.
fn open_captive_portal(uri: &str) -> bool {
    if std::env::var_os("SIGV_ISOLATED").is_some() || !is_valid_portal_uri(uri) {
        return false;
    }
    let uri_owned = uri.trim().to_string();
    for (bin, arg) in [("xdg-open", None), ("gio", Some("open"))] {
        let mut cmd = std::process::Command::new(bin);
        if let Some(arg) = arg {
            cmd.arg(arg);
        }
        cmd.arg(&uri_owned)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if let Ok(mut child) = cmd.spawn() {
            let _ = thread::Builder::new()
                .name("sigv-portal-reaper".into())
                .spawn(move || {
                    let _ = child.wait();
                });
            return true;
        }
    }
    false
}

/// Diff two consecutive hydrated network/Bluetooth snapshots into user-facing toast notifications.
/// Returns empty on initial seed (`prev == None`) so daemon startup never spams notifications.
fn diff_connectivity_events(
    prev_net: Option<&NetworkSnapshot>,
    cur_net: &NetworkSnapshot,
    prev_bt: Option<&BluetoothSnapshot>,
    cur_bt: &BluetoothSnapshot,
) -> Vec<(&'static str, &'static str, String)> {
    let mut out = Vec::new();
    if let Some(prev) = prev_net
        && prev != cur_net
    {
        if prev.wifi_enabled && !cur_net.wifi_enabled {
            out.push((
                "SIGV · NETWORK",
                "Wi-Fi Off",
                "Wireless radio disabled".into(),
            ));
        } else if !prev.wifi_enabled && cur_net.wifi_enabled {
            let body = if cur_net.connected && is_real_wifi_ssid(&cur_net.label) {
                format!("Connected to {}", cur_net.label)
            } else {
                "Wireless radio enabled".into()
            };
            out.push(("SIGV · NETWORK", "Wi-Fi On", body));
        } else if cur_net.wifi_enabled {
            let prev_ssid = (prev.connected && is_real_wifi_ssid(&prev.label))
                .then_some(prev.label.as_str());
            let cur_ssid = (cur_net.connected && is_real_wifi_ssid(&cur_net.label))
                .then_some(cur_net.label.as_str());
            match (prev_ssid, cur_ssid) {
                (None, Some(ssid)) => {
                    out.push((
                        "SIGV · NETWORK",
                        "Wi-Fi Connected",
                        format!("Connected to {ssid}"),
                    ));
                }
                (Some(old), Some(ssid)) if old != ssid => {
                    out.push((
                        "SIGV · NETWORK",
                        "Wi-Fi Connected",
                        format!("Switched to {ssid}"),
                    ));
                }
                (Some(old), None) => {
                    out.push((
                        "SIGV · NETWORK",
                        "Wi-Fi Disconnected",
                        format!("Disconnected from {old}"),
                    ));
                }
                _ => {}
            }
        }
    }

    if let Some(prev) = prev_bt
        && prev != cur_bt
    {
        if prev.powered && !cur_bt.powered {
            out.push((
                "SIGV · BLUETOOTH",
                "Bluetooth Off",
                "Bluetooth adapter powered off".into(),
            ));
        } else if !prev.powered && cur_bt.powered {
            let body = if !cur_bt.connected_devices.is_empty() {
                format!("Connected to {}", cur_bt.connected_devices.join(", "))
            } else {
                "Bluetooth adapter ready".into()
            };
            out.push(("SIGV · BLUETOOTH", "Bluetooth On", body));
        } else if cur_bt.powered && prev.connected_devices != cur_bt.connected_devices {
            for dev in &cur_bt.connected_devices {
                if !prev.connected_devices.contains(dev) {
                    out.push(("SIGV · BLUETOOTH", "Bluetooth Connected", dev.clone()));
                }
            }
            for old in &prev.connected_devices {
                if !cur_bt.connected_devices.contains(old) {
                    out.push(("SIGV · BLUETOOTH", "Bluetooth Disconnected", old.clone()));
                }
            }
        }
    }
    out
}

#[derive(Debug, Default, Clone)]
struct MediaDeferTracker {
    next_probe_at: Option<Instant>,
    last_probe_seq: u64,
    last_track_key: (String, String),
    last_position_us: u64,
    stall_strikes: u8,
}

impl MediaDeferTracker {
    fn reset(&mut self) {
        self.next_probe_at = None;
        self.stall_strikes = 0;
    }

    fn arm(&mut self, media: &sigv_sys::MediaSnapshot, now: Instant) {
        self.last_probe_seq = media.probe_seq;
        self.last_track_key = (media.player.clone(), media.title.clone());
        self.last_position_us = media.position_us;
        self.stall_strikes = 0;
        self.next_probe_at = Some(now + Duration::from_secs(8));
    }

    /// Evaluate whether a deferred-sleep MPRIS player is genuinely still playing.
    /// Returns `false` when paused/stopped, stalled (`Rate <= 0.01`), corked/silent with no
    /// position progress, or frozen across two consecutive liveness probes.
    fn is_playback_still_alive(&mut self, media: &sigv_sys::MediaSnapshot) -> bool {
        if !media.is_actively_playing() {
            return false;
        }
        if media.probe_seq == self.last_probe_seq {
            return true;
        }
        self.last_probe_seq = media.probe_seq;
        let track_key = (media.player.clone(), media.title.clone());
        let track_changed = track_key != self.last_track_key;
        let pos_advanced = media.position_us > self.last_position_us;
        self.last_track_key = track_key;
        self.last_position_us = media.position_us;

        if media.audio_active == Some(false) && !track_changed && !pos_advanced {
            return false;
        }
        if track_changed || pos_advanced || media.audio_active == Some(true) {
            self.stall_strikes = 0;
            return true;
        }
        self.stall_strikes = self.stall_strikes.saturating_add(1);
        self.stall_strikes < 2
    }
}

fn spawn_reaped_cmd(bin: &'static str, args: &'static [&'static str]) {
    let _ = thread::Builder::new()
        .name("sigv-cmd-reaper".into())
        .spawn(move || {
            let _ = std::process::Command::new(bin)
                .args(args)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct LidPolicyDecision {
    lock_screen: bool,
    monitors_off: bool,
    monitors_on: bool,
    suspend_now: bool,
    next_pending_media_suspend: bool,
}

/// Pure AC/Battery lid-switch & media-deferred sleep state machine.
/// - AC (`!cur_on_battery`): follows `lid_action_ac` (default `"lock-screen-off"` -> lock + screen off, no sleep).
/// - Battery (`cur_on_battery`): follows `lid_action_battery` (default `"suspend"`). If `defer_sleep_while_media`
///   is enabled and MPRIS2 media is `Playing`, locks + turns off monitors and waits until media stops/pauses
///   before suspending.
/// - Unplugging AC while the lid is already closed (`prev_on_battery == Some(false) -> true`) immediately
///   re-evaluates `lid_action_battery` under the same media-deferral and `Keep Awake` rules.
/// - `inhibit_idle_lock` (`Keep Awake`) inhibits automatic suspend while active.
fn evaluate_lid_sleep_policy(
    prev_lid_closed: Option<bool>,
    cur_lid_closed: bool,
    prev_on_battery: Option<bool>,
    cur_on_battery: bool,
    media_playing: bool,
    pending_media_suspend: bool,
    cfg: &sigv_config::PowerConfig,
) -> LidPolicyDecision {
    let mut dec = LidPolicyDecision {
        next_pending_media_suspend: pending_media_suspend,
        ..Default::default()
    };

    let Some(prev_closed) = prev_lid_closed else {
        return dec;
    };

    // Lid opened: cancel any deferred sleep and wake displays.
    if prev_closed && !cur_lid_closed {
        dec.next_pending_media_suspend = false;
        dec.monitors_on = true;
        return dec;
    }

    // Lid just closed, OR AC power was unplugged while the lid is already closed:
    // evaluate the active AC/Battery lid policy (including media-deferred sleep).
    let lid_just_closed = !prev_closed && cur_lid_closed;
    let unplugged_while_closed =
        prev_closed && cur_lid_closed && prev_on_battery == Some(false) && cur_on_battery;
    if lid_just_closed || unplugged_while_closed {
        let action = if cur_on_battery {
            cfg.lid_action_battery.trim()
        } else {
            cfg.lid_action_ac.trim()
        };
        match action {
            "ignore" => {
                // Ignore means "do not lock or suspend", but closing the lid must still
                // blank the panel (also in the non-locked case).
                dec.monitors_off = true;
                dec.next_pending_media_suspend = false;
            }
            "lock-screen-off" => {
                dec.lock_screen = !cfg.inhibit_idle_lock || cfg.lock_on_sleep;
                dec.monitors_off = true;
                dec.next_pending_media_suspend = false;
            }
            _ => {
                // "suspend"
                dec.lock_screen = cfg.lock_on_sleep || !cfg.inhibit_idle_lock;
                dec.monitors_off = true;
                if cfg.inhibit_idle_lock {
                    dec.next_pending_media_suspend = false;
                } else if cfg.defer_sleep_while_media && media_playing {
                    dec.next_pending_media_suspend = true;
                } else {
                    dec.suspend_now = true;
                    dec.next_pending_media_suspend = false;
                }
            }
        }
        return dec;
    }

    // Lid remains closed while waiting for active media playback to finish.
    if cur_lid_closed && pending_media_suspend {
        if cfg.inhibit_idle_lock || (!cur_on_battery && cfg.lid_action_ac.trim() != "suspend") {
            dec.next_pending_media_suspend = false;
        } else if !media_playing {
            dec.next_pending_media_suspend = false;
            dec.suspend_now = true;
        }
    }

    dec
}

impl DaemonState {
    fn push_system_toast(&mut self, app_name: &str, summary: &str, body: String, now: Instant) {
        let id = 100_000 + self.next_cli_notify_id.fetch_add(1, Ordering::Relaxed);
        let max_vis = self.config.controls.notify_max_visible;
        let item = IncomingNotification {
            id,
            app_name: app_name.into(),
            summary: summary.into(),
            body,
            urgency: NotifyUrgency::Normal,
            actions: Vec::new(),
            expire_timeout_ms: 3200,
        };
        self.inbox.archive_notification(item.clone());
        if !self.control.dnd_enabled {
            self.notify.push(item, 3200, max_vis, now);
            self.sync_mapped_flags();
        }
    }

    fn sync_power_inhibitors(&self) {
        let need_lid_inhibit = self.config.power.lid_action_ac != "suspend"
            || self.config.power.lid_action_battery != "suspend"
            || self.config.power.defer_sleep_while_media
            || self.config.power.inhibit_idle_lock;
        self.sys_bus.send(SysCommand::SetLidInhibit(need_lid_inhibit));
        self.sys_bus
            .send(SysCommand::SetInhibitLock(self.config.power.inhibit_idle_lock));
        self.sys_bus
            .send(SysCommand::SetSleepDelayInhibit(self.config.power.lock_on_sleep));
    }

    fn observe_connectivity_notifications(&mut self, now: Instant) {
        let sys = self.sys_bus.snapshot();
        if !sys.hydrated {
            return;
        }
        let net_changed = self
            .last_notified_net
            .as_ref()
            .is_some_and(|prev| prev != &sys.network);
        let bt_changed = self
            .last_notified_bt
            .as_ref()
            .is_some_and(|prev| prev != &sys.bluetooth);
        let power_changed = self
            .last_notified_power_profile
            .is_some_and(|prev| prev != sys.power_profile);
        let portal_transition = portal_login_needed(self.last_notified_net.as_ref(), &sys.network);
        let events = diff_connectivity_events(
            self.last_notified_net.as_ref(),
            &sys.network,
            self.last_notified_bt.as_ref(),
            &sys.bluetooth,
        );
        self.last_notified_net = Some(sys.network.clone());
        self.last_notified_bt = Some(sys.bluetooth.clone());
        self.last_notified_power_profile = Some(sys.power_profile);
        if net_changed {
            self.notify_settings_hw_sync("network");
        }
        if bt_changed {
            self.notify_settings_hw_sync("bluetooth");
        }
        if power_changed {
            self.notify_settings_hw_sync("power");
        }
        for (app_name, summary, body) in events {
            self.push_system_toast(app_name, summary, body, now);
        }
        if portal_transition {
            let uri = portal_login_uri(&sys.network).to_string();
            // Never launch a browser window behind an active lock screen.
            let opened = !self.lock.is_active() && open_captive_portal(&uri);
            let body = if opened {
                format!("Opened captive portal login: {uri}")
            } else {
                format!("Open this URL to sign in: {uri}")
            };
            self.push_system_toast("SIGV · NETWORK", "Wi-Fi Login Required", body, now);
        }

        // Synchronous pre-sleep lock barrier (`logind PrepareForSleep(true)` with `sleep` delay FD):
        // engage the lock screen and hold the delay FD until the compositor grants `locked` AND the
        // first primary lock frame commits, eliminating any desktop flash on suspend/resume.
        if sys.sleep_prepare_seq != self.last_sleep_prepare_seq {
            self.last_sleep_prepare_seq = sys.sleep_prepare_seq;
            if self.config.power.lock_on_sleep {
                if self.lock.is_active() && self.lock_frame_committed {
                    self.pending_sleep_release = false;
                    self.sys_bus.send(SysCommand::ReleaseSleepDelay);
                } else {
                    self.pending_sleep_release = true;
                    if !self.lock.is_active() {
                        self.trigger_lock(now);
                    }
                }
            } else {
                self.pending_sleep_release = false;
                self.sys_bus.send(SysCommand::ReleaseSleepDelay);
            }
        }

        if sys.resume_seq != self.last_resume_seq {
            self.last_resume_seq = sys.resume_seq;
            self.pending_sleep_release = false;
            self.pending_media_suspend = false;
            self.media_defer.reset();
            // Give the user a fresh lock-screen suspend window after waking from sleep.
            self.lock_suspend_at = None;
            // Re-anchor lid state on resume if lid is already open so a stale pre-sleep
            // `last_lid_closed = Some(true)` can never block the next lid-close transition.
            if !sys.battery.lid_closed && self.last_lid_closed == Some(true) {
                self.last_lid_closed = Some(false);
                if std::env::var_os("SIGV_ISOLATED").is_none() {
                    spawn_reaped_cmd("niri", &["msg", "action", "power-on-monitors"]);
                }
            }
        }

        // Evaluate AC/Battery lid-switch & media-deferred sleep state machine.
        let media_playing = if self.pending_media_suspend {
            self.media_defer.is_playback_still_alive(&sys.media)
        } else {
            sys.media.is_actively_playing()
                && (!sys.media.title.trim().is_empty() || sys.media.length_us > 0)
        };
        let decision = evaluate_lid_sleep_policy(
            self.last_lid_closed,
            sys.battery.lid_closed,
            self.last_on_battery,
            sys.battery.on_battery,
            media_playing,
            self.pending_media_suspend,
            &self.config.power,
        );
        self.last_lid_closed = Some(sys.battery.lid_closed);
        self.last_on_battery = Some(sys.battery.on_battery);
        let was_pending = self.pending_media_suspend;
        self.pending_media_suspend = decision.next_pending_media_suspend;
        if !was_pending && self.pending_media_suspend {
            self.media_defer.arm(&sys.media, now);
        } else if !self.pending_media_suspend {
            self.media_defer.reset();
        }

        if decision.lock_screen && !self.lock.is_active() {
            self.trigger_lock(now);
        }
        if std::env::var_os("SIGV_ISOLATED").is_none() {
            // When suspending immediately, let `ext-session-lock-v1` commit its first lock frame
            // on the live output and let kernel suspend power off the panel instead of blanking
            // monitors beforehand (which stalls the lock frame callback and delays suspend 1.5s).
            if decision.monitors_off && !decision.suspend_now {
                spawn_reaped_cmd("niri", &["msg", "action", "power-off-monitors"]);
            } else if decision.monitors_on {
                spawn_reaped_cmd("niri", &["msg", "action", "power-on-monitors"]);
            }
        }
        if !was_pending && decision.next_pending_media_suspend {
            self.push_system_toast(
                "SIGV · POWER",
                "Sleep Deferred",
                "Waiting for media playback to finish before suspending".into(),
                now,
            );
        }
        if decision.suspend_now {
            self.sys_bus.send(SysCommand::SystemSuspend);
        }
    }
    fn notify_ui(&self, signal: WakeSignal) {
        if let Some(tx) = &self.wake_tx {
            let _ = tx.send(signal);
        }
    }

    /// Evaluate the Night Light schedule and wake the renderer only when the target changes.
    /// `manual` marks an explicit control-panel toggle so it uses the short ease-in-out fade.
    fn sync_night_light(&mut self, manual: bool) {
        if let Some(req) = self.nightlight.sync(
            &self.config.nightlight,
            &self.config.widgets,
            Local::now(),
            manual,
        ) {
            self.notify_ui(WakeSignal::NightLight {
                temperature: req.temperature,
                fade_ms: req.fade_ms,
            });
        }
    }

    fn motion_spec(&self) -> MotionSpec {
        motion_spec_from_config(&self.config)
    }

    fn wallpaper_mean_y(&self) -> f64 {
        self.cached_extraction
            .as_ref()
            .map_or(0.14, |(_, _, ext)| ext.mean_y)
    }

    fn trigger_lock(&mut self, now: Instant) {
        let motion = self.motion_spec();
        self.close_other_panels(None, motion, now);
        self.lock_frame_committed = false;
        self.lock.lock(now);
        self.lock_suspend_at = (self.config.power.idle_suspend_secs > 0).then(|| {
            now + Duration::from_secs(u64::from(self.config.power.idle_suspend_secs))
        });
        self.sync_mapped_flags();
        self.sync_helper_visibility();
    }

    fn submit_lock_passphrase(&mut self, now: Instant) -> bool {
        let wake_tx = self.wake_tx.clone();
        let wake_cb: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if let Some(tx) = &wake_tx {
                let _ = tx.send(WakeSignal::Redraw);
            }
        });
        let user = self.username.clone();
        self.lock.submit_passphrase(user, wake_cb, now)
    }

    fn sync_mapped_flags(&mut self) {
        let sync_one = |set: &mut BTreeSet<String>, id: SurfaceId, live: bool| {
            let ns = id.layer_namespace();
            if live {
                set.insert(ns);
            } else {
                set.remove(&ns);
            }
        };
        sync_one(&mut self.mapped_surfaces, SurfaceId::Osd, self.osd.is_mapped());
        sync_one(
            &mut self.mapped_surfaces,
            SurfaceId::Notify,
            self.notify.is_mapped(),
        );
        sync_one(
            &mut self.mapped_surfaces,
            SurfaceId::Launcher,
            self.launcher.is_mapped(),
        );
        sync_one(
            &mut self.mapped_surfaces,
            SurfaceId::Dashboard,
            self.dashboard.is_mapped(),
        );
        sync_one(
            &mut self.mapped_surfaces,
            SurfaceId::Lock,
            self.lock.is_mapped(),
        );
        sync_one(
            &mut self.mapped_surfaces,
            SurfaceId::Control,
            self.control.is_mapped(),
        );
        sync_one(
            &mut self.mapped_surfaces,
            SurfaceId::Media,
            self.media.is_mapped(),
        );
        sync_one(
            &mut self.mapped_surfaces,
            SurfaceId::Tray,
            self.tray.is_mapped(),
        );
        sync_one(
            &mut self.mapped_surfaces,
            SurfaceId::Inbox,
            self.inbox.is_mapped(),
        );
        self.mapped_surfaces
            .retain(|ns| !ns.starts_with("sigv-widget-"));
        for w_ns in self.widgets.mapped_namespaces() {
            self.mapped_surfaces.insert(w_ns);
        }
    }

    fn focused_workspace_has_windows(&self) -> bool {
        let comp = self.compositor.snapshot();
        comp.workspaces
            .iter()
            .find(|w| w.is_focused || w.is_active)
            .is_some_and(|w| w.window_count > 0)
    }

    /// Broadcast automatic visibility/occlusion sleep transitions to connected Python helpers.
    fn sync_helper_visibility(&mut self) {
        let occluded_by_desktop =
            self.focused_workspace_has_windows() || self.dashboard.is_open_or_entering();
        let ws_changed = self.last_ws_occluded != Some(occluded_by_desktop);
        if ws_changed {
            self.last_ws_occluded = Some(occluded_by_desktop);
        }
        self.eww_bridge.sync_occlusion(
            &self.config,
            &self.config_dir,
            &self.tokens,
            occluded_by_desktop,
            self.dashboard.is_open_or_entering(),
            self.lock.is_active(),
        );
        let widget_updates = self.widgets.sync_occlusion(occluded_by_desktop);
        for (hid, visible, occluded) in widget_updates {
            let _ = self.send_helper_message(
                &hid,
                &DaemonToHelper::Visibility {
                    id: hid.clone(),
                    visible,
                    occluded,
                },
            );
        }

        let inbox_vis = self.inbox.is_open_or_entering()
            || self.dashboard.is_open_or_entering()
            || self.widgets.needs_inbox_helpers();
        if inbox_vis != self.last_inbox_visible {
            self.last_inbox_visible = inbox_vis;
            let inbox_helpers: Vec<String> = self
                .helpers
                .iter()
                .filter(|(_, h)| h.slot.starts_with("inbox."))
                .map(|(id, _)| id.clone())
                .collect();
            for hid in inbox_helpers {
                let _ = self.send_helper_message(
                    &hid,
                    &DaemonToHelper::Visibility {
                        id: hid.clone(),
                        visible: inbox_vis,
                        occluded: !inbox_vis,
                    },
                );
            }
        }
    }

    fn notify_settings_hw_sync(&self, domain: &str) {
        let sock = self.runtime_dir.join("settings.sock");
        if !sock.exists() {
            return;
        }
        let msg = format!("__sync_hw:{domain}");
        let _ = thread::Builder::new()
            .name("sigv-settings-sync".into())
            .spawn(move || {
                if let Ok(mut stream) = UnixStream::connect(&sock) {
                    let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
                    let _ = writeln!(stream, "{msg}");
                    let _ = stream.flush();
                }
            });
    }

    fn open_settings_page(&mut self, domain: &str, motion: MotionSpec, now: Instant) {
        self.control.close(motion, now);
        self.sync_mapped_flags();

        let sock = self.runtime_dir.join("settings.sock");
        if let Ok(mut stream) = UnixStream::connect(&sock) {
            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
            let _ = writeln!(stream, "{domain}");
            let _ = stream.flush();
            return;
        }

        let bin = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("sigv-settings")))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| PathBuf::from("sigv-settings"));
        let mut cmd = std::process::Command::new(bin);
        cmd.arg("--page")
            .arg(domain)
            .arg("--config-dir")
            .arg(&self.config_dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if let Ok(mut child) = cmd.spawn() {
            let _ = thread::Builder::new()
                .name("sigv-settings-reaper".into())
                .spawn(move || {
                    let _ = child.wait();
                });
        }
    }

    /// Unified config reload pipeline shared by `ConfigWatcher`, `sigv reload`, and Launcher.
    fn apply_reloaded_config(&mut self, new_cfg: SigvConfig, force: bool) -> bool {
        if !force && self.config == new_cfg {
            return false;
        }
        let ics_changed = self.config.widgets.agenda_ics_urls != new_cfg.widgets.agenda_ics_urls
            || self.config.widgets.agenda_ics_refresh_mins
                != new_cfg.widgets.agenda_ics_refresh_mins;
        let idle_changed = self.config.power.idle_dim_secs != new_cfg.power.idle_dim_secs
            || self.config.power.idle_lock_secs != new_cfg.power.idle_lock_secs
            || self.config.power.lock_on_sleep != new_cfg.power.lock_on_sleep;
        self.config = new_cfg;
        let comp = self.compositor.snapshot();
        let pins = self.config.controls.launcher_pinned_apps.clone();
        self.launcher.sync_configured_pins(pins, &comp);
        let motion = self.motion_spec();
        let cfg_clone = self.config.clone();
        self.widgets
            .sync_from_config(&cfg_clone, motion, Instant::now());
        self.sync_mapped_flags();
        self.sync_theme_and_wallpaper();
        self.sync_helper_visibility();
        self.sync_power_inhibitors();
        self.sync_night_light(true);
        if ics_changed {
            let agenda_helpers: Vec<String> = self
                .helpers
                .iter()
                .filter(|(_, h)| h.slot == "inbox.agenda")
                .map(|(id, _)| id.clone())
                .collect();
            for hid in agenda_helpers {
                let _ = self.send_helper_message(
                    &hid,
                    &DaemonToHelper::Action {
                        id: hid.clone(),
                        action: "refresh".into(),
                        arg: String::new(),
                    },
                );
            }
        }
        if idle_changed && self.power_live {
            reload_sigv_idle_async(&self.config_dir, &self.runtime_dir);
        }
        apply_external_wallpaper_if_needed(&self.config);
        true
    }

    fn close_other_panels(&mut self, keep: Option<&SurfaceId>, motion: MotionSpec, now: Instant) {
        if keep != Some(&SurfaceId::Launcher) && self.launcher.is_open_or_entering() {
            self.launcher.close(motion, now);
        }
        if keep != Some(&SurfaceId::Dashboard) && self.dashboard.is_open_or_entering() {
            self.dashboard.close(motion, now);
        }
        if keep != Some(&SurfaceId::Control) && self.control.is_open_or_entering() {
            self.control.close(motion, now);
        }
        if keep != Some(&SurfaceId::Media) && self.media.is_open_or_entering() {
            self.media.close(motion, now);
        }
        if keep != Some(&SurfaceId::Tray) && self.tray.is_open_or_entering() {
            self.tray.close(motion, now);
        }
        if keep != Some(&SurfaceId::Inbox) && self.inbox.is_open_or_entering() {
            self.inbox.close(motion, now);
        }
    }

    fn active_animation_count(&self, now: Instant) -> u32 {
        let motion = self.motion_spec();
        let sys = self.sys_bus.snapshot();
        let mut count = 0_u32;
        if self.w4_motion.is_gliding(motion, now)
            || self
                .w4_motion_by_output
                .values()
                .any(|m| m.is_gliding(motion, now))
        {
            count += 1;
        }
        if self.osd.is_animating(motion, now) {
            count += 1;
        }
        if self.notify.is_animating(motion, now) {
            count += 1;
        }
        if self.launcher.is_animating(motion, now) {
            count += 1;
        }
        if self
            .dashboard
            .is_animating(sys.media.is_actively_playing(), motion, now)
        {
            count += 1;
        }
        if self.control.is_animating(motion, now) {
            count += 1;
        }
        if self.media.is_animating(&sys.media, motion, now) {
            count += 1;
        }
        if self.tray.is_animating(motion, now) {
            count += 1;
        }
        if self.inbox.is_animating(motion, now) {
            count += 1;
        }
        if self.widgets.is_animating(motion, now) {
            count += 1;
        }
        if self.lock.is_animating(motion, now) {
            count += 1;
        }
        count
    }

    fn sync_eww_theme(&mut self) {
        let occluded =
            self.focused_workspace_has_windows() || self.dashboard.is_open_or_entering();
        self.eww_bridge.sync_theme(
            &self.config,
            &self.config_dir,
            &self.tokens,
            occluded,
            self.dashboard.is_open_or_entering(),
            self.lock.is_active(),
        );
    }

    fn sync_theme_and_wallpaper(&mut self) {
        let backdrop_rule_ok = niri_backdrop_rule_present();
        if self.backdrop_rule_ok != backdrop_rule_ok {
            self.backdrop_rule_ok = backdrop_rule_ok;
            self.notify_ui(WakeSignal::Redraw);
        }
        let next_primary = niri_primary_output_from_kdl();
        if self.primary_output_from_kdl != next_primary {
            self.primary_output_from_kdl = next_primary;
            self.notify_ui(WakeSignal::Redraw);
        }
        self.tokens = resolve_tokens_cached(&self.config, self.cached_extraction.as_ref());
        self.theme_epoch = self.theme_epoch.wrapping_add(1);
        let sys_for_tray = self.sys_bus.snapshot();
        let dark_surface = self.config.theme.polarity == Polarity::Dark;
        self.tray.sync_icons(
            &sys_for_tray.tray_items,
            self.bar_scale,
            dark_surface,
            self.tokens.text_primary,
        );
        self.sync_eww_theme();
        ecosystem_bridge::sync_ecosystem_themes(&self.config, &self.config_dir, &self.tokens);

        let Some(wall_path) = self.config.theme.wallpaper.clone() else {
            self.ready_wallpapers.clear();
            return;
        };

        let tuning = current_tuning(&self.config);
        let need_chroma = self
            .cached_extraction
            .as_ref()
            .is_none_or(|(p, t, _)| *p != wall_path || *t != tuning);

        let builtin = !self.headless
            && self.config.theme.wallpaper_backend == WallpaperBackend::Builtin;
        let want_sizes: Vec<(u32, u32)> = if builtin {
            self.wallpaper_viewports_phys.clone()
        } else {
            Vec::new()
        };
        let backdrop_sigma = if builtin && self.config.theme.backdrop_blur {
            Some(self.config.theme.backdrop_blur_sigma.clamp(2.0, 64.0))
        } else {
            None
        };

        self.ready_wallpapers
            .retain(|sz, _| want_sizes.contains(sz));
        let need_raster = want_sizes.iter().any(|&(rw, rh)| {
            self.ready_wallpapers.get(&(rw, rh)).is_none_or(|r| {
                r.path != wall_path
                    || r.phys_w != rw
                    || r.phys_h != rh
                    || r.blur_sigma != backdrop_sigma
            })
        });

        if !need_chroma && !need_raster {
            return;
        }

        if let Some(tx) = &self.wallpaper_tx {
            let generation = self.wallpaper_gen.fetch_add(1, Ordering::SeqCst) + 1;
            let _ = tx.send(WallpaperJob {
                generation,
                path: wall_path,
                tuning,
                raster_sizes: want_sizes,
                backdrop_sigma,
            });
        }
    }

    fn observe_workspaces_all(&mut self, workspaces: &[sigv_ipc::WorkspaceInfo], now: Instant) {
        let slots = self.config.bar.vernier_slots;
        let motion = self.motion_spec();
        self.w4_motion
            .observe_workspaces(workspaces, slots, motion, now);

        let mut outputs: BTreeSet<String> = BTreeSet::new();
        for ws in workspaces {
            if !ws.output.is_empty() {
                outputs.insert(ws.output.clone());
            }
        }
        self.w4_motion_by_output
            .retain(|out, _| outputs.contains(out));
        for out in outputs {
            let scoped = bar::workspaces_for_output(workspaces, Some(&out));
            self.w4_motion_by_output
                .entry(out)
                .or_default()
                .observe_workspaces(&scoped, slots, motion, now);
        }
    }

    fn step_workspace(&mut self, output_name: Option<&str>, delta: i8, now: Instant) -> bool {
        let snap = self.compositor.snapshot();
        let scoped = bar::workspaces_for_output(&snap.workspaces, output_name);
        if scoped.is_empty() {
            return false;
        }
        let cur_pos = scoped
            .iter()
            .position(|w| w.is_focused || w.is_active)
            .unwrap_or(0);
        let next_pos = if delta > 0 {
            (cur_pos + 1).min(scoped.len() - 1)
        } else {
            cur_pos.saturating_sub(1)
        };
        if next_pos == cur_pos {
            return false;
        }
        let target = &scoped[next_pos];
        let _ = self.compositor.focus_workspace_id(target.id);
        let snap_after = self.compositor.snapshot();
        self.observe_workspaces_all(&snap_after.workspaces, now);
        true
    }

    fn execute_launcher_action(&mut self, action: LauncherAction) {
        match action {
            LauncherAction::SpawnDesktop(exec) => spawn_detached_exec(&exec),
            LauncherAction::OpenPath(path) => {
                if let Err(err) = spawn_open_path(&path) {
                    self.push_system_toast(
                        "SIGV · FILES",
                        "Open Failed",
                        format!("{}: {err}", path.display()),
                        Instant::now(),
                    );
                }
            }
            LauncherAction::FocusWindow(id) => {
                let _ = self.compositor.focus_window(id);
            }
            LauncherAction::NiriRawAction(val) => {
                if let Err(err) = self.compositor.send_raw_action(&val) {
                    self.push_system_toast(
                        "SIGV · NIRI",
                        "Action Failed",
                        err.to_string(),
                        Instant::now(),
                    );
                }
            }
            LauncherAction::ToggleDashboard => {
                let _ = self.toggle_surface("dashboard");
            }
            LauncherAction::ToggleSurface(name) => {
                if let Err(err) = self.toggle_surface(&name) {
                    self.push_system_toast(
                        "SIGV · COMMAND",
                        "Surface Toggle Failed",
                        err,
                        Instant::now(),
                    );
                }
            }
            LauncherAction::ToggleBarForm => {
                self.config.bar.form = match self.config.bar.form {
                    BarForm::Rail => BarForm::TriIsland,
                    BarForm::TriIsland => BarForm::Rail,
                };
                let _ = self.config.save_to_dir(&self.config_dir);
            }
            LauncherAction::CycleWidgetStyle => {
                self.config.widgets.style = match self.config.widgets.style {
                    WidgetStyle::Wireframe => WidgetStyle::Frosted,
                    WidgetStyle::Frosted => WidgetStyle::Matte,
                    WidgetStyle::Matte => WidgetStyle::Wireframe,
                };
                let _ = self.config.save_to_dir(&self.config_dir);
            }
            LauncherAction::LockSession => {
                self.trigger_lock(Instant::now());
            }
            LauncherAction::TogglePolarity => {
                self.config.theme.polarity = match self.config.theme.polarity {
                    Polarity::Dark => Polarity::Light,
                    Polarity::Light => Polarity::Dark,
                };
                self.sync_theme_and_wallpaper();
                let _ = self.config.save_to_dir(&self.config_dir);
            }
            LauncherAction::ToggleMaterial => {
                self.config.theme.material = match self.config.theme.material {
                    Material::Blur => Material::Matte,
                    Material::Matte => Material::Blur,
                };
                self.sync_theme_and_wallpaper();
                let _ = self.config.save_to_dir(&self.config_dir);
            }
            LauncherAction::SetBarEdge(edge) => {
                self.config.bar.edge = match edge.as_str() {
                    "top" => BarEdge::Top,
                    "left" => BarEdge::Left,
                    _ => BarEdge::Bottom,
                };
                let _ = self.config.save_to_dir(&self.config_dir);
            }
            LauncherAction::ReloadConfig => {
                if let Ok(cfg) = SigvConfig::load_from_dir(&self.config_dir) {
                    self.apply_reloaded_config(cfg, true);
                }
            }
            LauncherAction::CopyClipboard(value) => copy_to_wayland_clipboard(&value),
            LauncherAction::RunSigv(args) => {
                let command = format!("sigv {}", args.join(" "));
                if let Err(err) = spawn_sigv_command(&args, &self.runtime_dir, &self.config_dir) {
                    self.push_system_toast(
                        "SIGV · COMMAND",
                        "Command Failed",
                        format!("{command}: {err}"),
                        Instant::now(),
                    );
                }
            }
            LauncherAction::RunSigvTerminal(args) => {
                let command = format!("sigv {}", args.join(" "));
                let is_mutating_update = args.first().map(String::as_str) == Some("update")
                    && !args.iter().any(|a| a == "--check");
                if is_mutating_update && std::env::var_os("SIGV_ISOLATED").is_some() {
                    self.push_system_toast(
                        "SIGV · UPDATE",
                        "Blocked in Sandbox",
                        "Host self-update is disabled while SIGV_ISOLATED=1 is active.".into(),
                        Instant::now(),
                    );
                } else if let Err(err) =
                    spawn_sigv_in_terminal(&args, &self.runtime_dir, &self.config_dir)
                {
                    self.push_system_toast(
                        "SIGV · COMMAND",
                        "Terminal Unavailable",
                        format!("{command}: {err}"),
                        Instant::now(),
                    );
                }
            }
            LauncherAction::UpdatePinnedApps(pins) => {
                self.config.controls.launcher_pinned_apps = Some(pins);
                let _ = self.config.save_to_dir(&self.config_dir);
            }
            LauncherAction::None => {}
        }
    }

    fn metrics(&self) -> DaemonMetrics {
        let now = Instant::now();
        let (frames_submitted, wakeups) = self.telemetry.snapshot();
        let sup_tel = self
            .supervisor
            .as_ref()
            .map(HelperSupervisor::snapshot_telemetry)
            .unwrap_or_default();
        DaemonMetrics {
            backend: self.compositor.backend_name().to_string(),
            headless: self.headless,
            frames_submitted,
            wakeups,
            active_animations: self.active_animation_count(now),
            mapped_surfaces: self.mapped_surfaces.iter().cloned().collect(),
            registered_helpers: self.helpers.keys().cloned().collect(),
            active_widgets: self.widgets.active_widget_ids(),
            helper_restarts: sup_tel.restarts,
            circuit_broken_helpers: sup_tel.circuit_broken.into_iter().collect(),
        }
    }

    fn toggle_surface(&mut self, name: &str) -> Result<String, String> {
        let surface = SurfaceId::parse_name(name)
            .ok_or_else(|| format!("unknown surface '{name}'"))?;
        let now = Instant::now();
        let motion = self.motion_spec();

        match surface {
            SurfaceId::Launcher => {
                if !self.launcher.is_open_or_entering() {
                    self.close_other_panels(Some(&SurfaceId::Launcher), motion, now);
                }
                let comp = self.compositor.snapshot();
                self.launcher
                    .sync_configured_pins(self.config.controls.launcher_pinned_apps.clone(), &comp);
                self.launcher.toggle(&comp, motion, now);
                self.sync_mapped_flags();
                return Ok(if self.launcher.is_open_or_entering() {
                    "mapped sigv-launcher".into()
                } else {
                    "unmapped sigv-launcher".into()
                });
            }
            SurfaceId::Dashboard => {
                if !self.dashboard.is_open_or_entering() {
                    self.close_other_panels(Some(&SurfaceId::Dashboard), motion, now);
                    self.control.sample_telemetry_now(now);
                    let sys = self.sys_bus.snapshot();
                    self.media.sync_album_art(&sys.media);
                    self.next_media_sync_at = None;
                    self.sys_bus.send(SysCommand::RefreshMedia);
                }
                self.dashboard.toggle(motion, now);
                self.sync_mapped_flags();
                self.sync_helper_visibility();
                return Ok(if self.dashboard.is_open_or_entering() {
                    "mapped sigv-dashboard".into()
                } else {
                    "unmapped sigv-dashboard".into()
                });
            }
            SurfaceId::Control => {
                if !self.control.is_open_or_entering() {
                    self.close_other_panels(Some(&SurfaceId::Control), motion, now);
                    if let Some((vol, muted)) = sigv_sys::audio::read_audio_volume() {
                        self.control.volume_pct = vol.min(100);
                        self.control.muted = muted;
                    }
                    if let Some((mic, mic_muted)) = sigv_sys::audio::read_mic_volume() {
                        self.control.mic_pct = mic.min(100);
                        self.control.mic_muted = mic_muted;
                    }
                    if let Some(bri) = sigv_sys::audio::read_backlight_pct() {
                        self.control.brightness_pct = bri.clamp(1, 100);
                    }
                    self.sys_bus.send(SysCommand::RefreshHardware);
                }
                self.control.toggle(motion, now);
                self.sync_mapped_flags();
                return Ok(if self.control.is_open_or_entering() {
                    "mapped sigv-control".into()
                } else {
                    "unmapped sigv-control".into()
                });
            }
            SurfaceId::Media => {
                if !self.media.is_open_or_entering() {
                    self.close_other_panels(Some(&SurfaceId::Media), motion, now);
                    let sys = self.sys_bus.snapshot();
                    self.media.sync_album_art(&sys.media);
                    self.next_media_sync_at = None;
                    self.sys_bus.send(SysCommand::RefreshMedia);
                }
                self.media.toggle(motion, now);
                self.sync_mapped_flags();
                return Ok(if self.media.is_open_or_entering() {
                    "mapped sigv-media".into()
                } else {
                    "unmapped sigv-media".into()
                });
            }
            SurfaceId::Tray => {
                if !self.tray.is_open_or_entering() {
                    self.close_other_panels(Some(&SurfaceId::Tray), motion, now);
                }
                self.tray.toggle(motion, now);
                self.sync_mapped_flags();
                return Ok(if self.tray.is_open_or_entering() {
                    "mapped sigv-tray".into()
                } else {
                    "unmapped sigv-tray".into()
                });
            }
            SurfaceId::Inbox => {
                if !self.inbox.is_open_or_entering() {
                    self.close_other_panels(Some(&SurfaceId::Inbox), motion, now);
                }
                self.inbox.toggle(motion, now);
                self.sync_mapped_flags();
                self.sync_helper_visibility();
                return Ok(if self.inbox.is_open_or_entering() {
                    "mapped sigv-inbox".into()
                } else {
                    "unmapped sigv-inbox".into()
                });
            }
            SurfaceId::Lock => {
                if self.lock.is_active() {
                    self.lock.begin_unlock_shutter(motion, now);
                } else {
                    self.trigger_lock(now);
                }
                self.sync_mapped_flags();
                return Ok(if self.lock.is_active() {
                    "mapped sigv-lock".into()
                } else {
                    "unmapped sigv-lock".into()
                });
            }
            SurfaceId::Widget(widget_id) => {
                let ns = SurfaceId::Widget(widget_id.clone()).layer_namespace();
                let opened = self.widgets.toggle(&widget_id, &self.config, motion, now);
                self.sync_mapped_flags();
                self.sync_helper_visibility();
                return Ok(if opened {
                    format!("mapped {ns}")
                } else {
                    format!("unmapped {ns}")
                });
            }
            _ => {}
        }

        let ns = surface.layer_namespace();
        if self.mapped_surfaces.contains(&ns) {
            self.mapped_surfaces.remove(&ns);
            Ok(format!("unmapped {ns}"))
        } else {
            self.mapped_surfaces.insert(ns.clone());
            Ok(format!("mapped {ns}"))
        }
    }

    fn send_helper_message(&mut self, id: &str, msg: &DaemonToHelper) -> Result<(), String> {
        let helper = self
            .helpers
            .get_mut(id)
            .ok_or_else(|| format!("helper '{id}' is not registered"))?;
        let line = serde_json::to_string(msg).map_err(|e| e.to_string())?;
        writeln!(helper.stream, "{line}").map_err(|e| e.to_string())?;
        helper.stream.flush().map_err(|e| e.to_string())?;
        Ok(())
    }

    fn broadcast_shutdown(&mut self) {
        let line = serde_json::to_string(&DaemonToHelper::Shutdown).unwrap_or_default();
        for helper in self.helpers.values_mut() {
            let _ = writeln!(helper.stream, "{line}");
            let _ = helper.stream.flush();
        }
    }
}

/// Read the live Niri config and confirm the `sigv-backdrop` layer rule is present.
/// Without it, a second background surface would cover the sharp wallpaper, so the
/// daemon refuses to create the backdrop surface in that case.
fn read_niri_config_source() -> Option<String> {
    let path = std::env::var_os("NIRI_CONFIG")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .map(|p| p.join("niri/config.kdl"))
        })
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .map(|p| p.join(".config/niri/config.kdl"))
        });
    path.and_then(|p| fs::read_to_string(p).ok())
}

fn niri_backdrop_rule_present() -> bool {
    read_niri_config_source().is_some_and(|src| niri_kdl::has_sigv_backdrop_rule(&src))
}

fn niri_primary_output_from_kdl() -> Option<String> {
    read_niri_config_source().and_then(|src| niri_kdl::read_primary_output_from_kdl(&src))
}

fn spawn_wallpaper_worker(
    state: Arc<Mutex<DaemonState>>,
    gen_counter: Arc<AtomicU64>,
) -> mpsc::Sender<WallpaperJob> {
    let (tx, rx) = mpsc::channel::<WallpaperJob>();
    let _ = thread::Builder::new()
        .name("sigv-wallpaper-worker".into())
        .spawn(move || {
            for job in rx {
                if job.generation < gen_counter.load(Ordering::SeqCst) {
                    continue;
                }
                let t0 = Instant::now();
                let img = match decode_wallpaper_image(&job.path) {
                    Ok(i) => i,
                    Err(err) => {
                        eprintln!("[sigv-wallpaper] {err}");
                        continue;
                    }
                };
                if job.generation < gen_counter.load(Ordering::SeqCst) {
                    continue;
                }

                let extraction = extract_from_dynamic_image(&img, job.tuning).ok();
                let mut ready_walls: Vec<ReadyWallpaper> = Vec::with_capacity(job.raster_sizes.len());
                for &(w, h) in &job.raster_sizes {
                    if job.generation < gen_counter.load(Ordering::SeqCst) {
                        break;
                    }
                    if let Ok(bytes) = rasterize_dynamic_image_xrgb8888(&img, w, h) {
                        let blurred = job.backdrop_sigma.and_then(|sigma| {
                            rasterize_dynamic_image_blurred_xrgb8888(&img, w, h, sigma)
                                .map_err(|err| {
                                    eprintln!("[sigv-backdrop] {err}");
                                })
                                .ok()
                                .map(Arc::new)
                        });
                        ready_walls.push(ReadyWallpaper {
                            path: job.path.clone(),
                            phys_w: w,
                            phys_h: h,
                            xrgb8888: Arc::new(bytes),
                            blurred_xrgb8888: blurred,
                            blur_sigma: job.backdrop_sigma,
                        });
                    }
                }
                let lock_wall_rgba = {
                    let (lw, lh) = job
                        .raster_sizes
                        .iter()
                        .copied()
                        .max_by_key(|&(w, h)| u64::from(w) * u64::from(h))
                        .unwrap_or((1920, 1080));
                    let max_dim = 1920_u32;
                    let scale = (f64::from(max_dim) / f64::from(lw.max(1)))
                        .min(f64::from(max_dim) / f64::from(lh.max(1)))
                        .min(1.0);
                    let dst_w = ((f64::from(lw) * scale).round() as u32).max(1);
                    let dst_h = ((f64::from(lh) * scale).round() as u32).max(1);
                    rasterize_dynamic_image_rgba8(&img, dst_w, dst_h)
                        .ok()
                        .map(|bytes| {
                            (
                                format!("lock-wall:{}@{dst_w}x{dst_h}", job.path.display()),
                                dst_w,
                                dst_h,
                                Arc::new(bytes),
                            )
                        })
                };

                if job.generation < gen_counter.load(Ordering::SeqCst) {
                    continue;
                }

                let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
                if let Ok(mut guard) = state.lock() {
                    if let Some(ext) = extraction {
                        guard.cached_extraction = Some((job.path.clone(), job.tuning, ext));
                        guard.tokens =
                            resolve_tokens_cached(&guard.config, guard.cached_extraction.as_ref());
                        guard.theme_epoch = guard.theme_epoch.wrapping_add(1);
                        guard.sync_eww_theme();
                        ecosystem_bridge::sync_ecosystem_themes(
                            &guard.config,
                            &guard.config_dir,
                            &guard.tokens,
                        );
                    }
                    if !ready_walls.is_empty() {
                        for rw in ready_walls {
                            guard.ready_wallpapers.insert((rw.phys_w, rw.phys_h), rw);
                        }
                    }
                    if let Some(lrgba) = lock_wall_rgba {
                        guard.lock_wallpaper_rgba = Some(lrgba);
                    }
                    eprintln!(
                        "[sigv-wallpaper] decoded + extracted + rasterized {} ({} output size(s)) in {:.1}ms",
                        job.path.display(),
                        job.raster_sizes.len(),
                        elapsed_ms
                    );
                    guard.notify_ui(WakeSignal::Redraw);
                }
            }
        });
    tx
}

/// Clean session exit for SDDM: ask Niri to quit instead of terminating the logind session.
///
/// `loginctl terminate-session` kills the whole session scope, including `sddm-helper`.
/// SDDM then reports `Auth::ERROR_INTERNAL "Process crashed"` and does not restart the
/// greeter, leaving a black/blank VT. Quitting Niri lets `niri-session` and `sddm-helper`
/// exit successfully, so SDDM performs its normal display restart and shows the greeter.
fn compositor_quit_action() -> serde_json::Value {
    serde_json::json!({ "Quit": { "skip_confirmation": true } })
}

#[cfg(test)]
mod session_action_tests {
    use super::*;

    #[test]
    fn logout_quits_niri_without_confirmation() {
        assert_eq!(
            compositor_quit_action(),
            serde_json::json!({ "Quit": { "skip_confirmation": true } })
        );
    }
}

struct DaemonShellApp {
    state: Arc<Mutex<DaemonState>>,
    dirty_overlays: Vec<SurfaceId>,
}

impl ShellApp for DaemonShellApp {
    fn bar_geometry(&self) -> BarGeometry {
        let guard = self.state.lock().expect("state lock");
        BarGeometry {
            edge: guard.config.bar.edge,
            form: guard.config.bar.form,
            height_px: guard.config.bar.height_px,
            left_width_px: guard.config.bar.left_width_px,
            margin: BarGeometry::floating_margin(guard.config.bar.edge),
            blur_enabled: guard.config.theme.material == Material::Blur,
        }
    }

    fn bar_is_animating(&self) -> bool {
        let guard = self.state.lock().expect("state lock");
        let motion = guard.motion_spec();
        let now = Instant::now();
        guard.w4_motion.is_gliding(motion, now)
            || guard.w4_motion.is_marquee_scrolling(motion, now)
            || guard
                .w4_motion_by_output
                .values()
                .any(|m| m.is_gliding(motion, now) || m.is_marquee_scrolling(motion, now))
    }

    fn builtin_wallpaper_path(&self) -> Option<PathBuf> {
        let guard = self.state.lock().expect("state lock");
        if guard.config.theme.wallpaper_backend == WallpaperBackend::Builtin {
            guard.config.theme.wallpaper.clone()
        } else {
            None
        }
    }

    fn builtin_backdrop_path(&self) -> Option<PathBuf> {
        let guard = self.state.lock().expect("state lock");
        if guard.config.theme.wallpaper_backend == WallpaperBackend::Builtin
            && guard.config.theme.backdrop_blur
            && guard.backdrop_rule_ok
        {
            guard.config.theme.wallpaper.clone()
        } else {
            None
        }
    }

    fn on_wallpaper_viewports(&mut self, sizes: &[(u32, u32)]) {
        if let Ok(mut guard) = self.state.lock()
            && guard.wallpaper_viewports_phys.as_slice() != sizes
        {
            guard.wallpaper_viewports_phys = sizes.to_vec();
            // Invalidate any stale in-flight wallpaper decode job from a transient pre-configure
            // fractional scale event so an older dimension never overwrites settled viewports.
            guard.wallpaper_gen.fetch_add(1, Ordering::SeqCst);
            guard.sync_theme_and_wallpaper();
        }
    }

    fn on_output_logical_size(&mut self, logical_w: u32, logical_h: u32) {
        if let Ok(mut guard) = self.state.lock() {
            guard.inbox.set_output_logical_height(logical_h);
            guard.launcher.set_output_logical_size(logical_w, logical_h);
        }
    }

    fn on_primary_output_logical_size(&mut self, logical_w: u32, logical_h: u32) {
        if let Ok(mut guard) = self.state.lock() {
            guard.inbox.set_output_logical_height(logical_h);
            guard.launcher.set_output_logical_size(logical_w, logical_h);
            guard.widgets.set_output_logical_width(logical_w);
        }
    }

    fn primary_output_name(&self) -> Option<String> {
        self.state
            .lock()
            .ok()
            .and_then(|g| g.primary_output_from_kdl.clone())
    }

    fn on_outputs_changed(&mut self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.primary_output_from_kdl = niri_primary_output_from_kdl();
        }
    }

    fn set_active_bar_output(&mut self, output_name: Option<&str>) {
        if let Ok(mut guard) = self.state.lock() {
            guard.active_bar_output = output_name.map(str::to_string);
        }
    }

    fn on_surface_scale(&mut self, surface: &SurfaceId, scale: f32) {
        if matches!(surface, SurfaceId::Bar | SurfaceId::Launcher | SurfaceId::Tray)
            && let Ok(mut guard) = self.state.lock()
        {
            if matches!(surface, SurfaceId::Bar | SurfaceId::Tray) {
                guard.bar_scale = scale;
                let sys = guard.sys_bus.snapshot();
                let dark_surface = guard.config.theme.polarity == Polarity::Dark;
                let ink = guard.tokens.text_primary;
                guard.tray.sync_icons(&sys.tray_items, scale, dark_surface, ink);
            }
            if matches!(surface, SurfaceId::Bar | SurfaceId::Launcher) {
                let comp = guard.compositor.snapshot();
                guard.launcher.set_scale(scale, &comp);
            }
        }
    }

    fn ready_wallpaper_for(&self, phys_w: u32, phys_h: u32) -> Option<ReadyWallpaper> {
        self.state
            .lock()
            .ok()
            .and_then(|g| g.ready_wallpapers.get(&(phys_w, phys_h)).cloned())
    }

    fn build_bar(
        &self,
        output_name: Option<&str>,
        logical_w: f32,
        logical_h: f32,
        _scale: f32,
    ) -> Element {
        let now = Instant::now();
        let guard = self.state.lock().expect("state lock");
        let comp = guard.compositor.snapshot();
        let mut sys = guard.sys_bus.snapshot();
        sys.media.position_us = guard.media.effective_position_us(&sys.media, now);
        let motion = guard.motion_spec();
        let album_tokens = guard
            .media
            .album_tokens(guard.config.theme.polarity, &guard.tokens);
        let unread = guard.notify.active_count() + guard.inbox.history_count();
        let w4_motion = output_name
            .and_then(|out| guard.w4_motion_by_output.get(out))
            .unwrap_or(&guard.w4_motion);
        bar::build_sigv_bar_for_output(
            &guard.config,
            &guard.tokens,
            album_tokens,
            &comp,
            &sys,
            guard.tray.icon_map(),
            guard.control.volume_pct,
            guard.control.muted,
            &guard.mapped_surfaces,
            w4_motion,
            motion,
            unread,
            output_name,
            logical_w,
            logical_h,
            now,
        )
    }

    fn tick(&mut self, now: Instant) -> bool {
        let Ok(mut guard) = self.state.lock() else {
            return false;
        };
        let motion = guard.motion_spec();
        let comp = guard.compositor.snapshot();
        let sys = guard.sys_bus.snapshot();
        guard.observe_workspaces_all(&comp.workspaces, now);
        let bar_edge = guard.config.bar.edge;
        let media_playing = sys.media.is_actively_playing();
        guard.w4_motion.observe_media(
            &sys.media.title,
            &sys.media.artist,
            media_playing,
            bar_edge,
            now,
        );
        for m in guard.w4_motion_by_output.values_mut() {
            m.observe_media(
                &sys.media.title,
                &sys.media.artist,
                media_playing,
                bar_edge,
                now,
            );
        }
        guard.media.sync_album_art(&sys.media);
        if let Some(position_us) = guard.media.take_pending_seek(now) {
            guard
                .sys_bus
                .send(SysCommand::MediaSetPosition { position_us });
        }
        let want_live_fft = guard.config.controls.fft_enabled
            && media_playing
            && (guard.media.is_mapped() || guard.dashboard.is_mapped())
            && guard.audio_live;
        guard.media.sync_live_spectrum(want_live_fft);
        // Reconcile MPRIS state periodically ONLY while the media/dashboard panel is open and
        // reporting Playing (strictly 0Hz when closed or paused) so browsers like Zen/Firefox
        // cannot drift on in-browser seeks or delayed/dropped pause transitions.
        let media_panel_open =
            guard.media.is_open_or_entering() || guard.dashboard.is_open_or_entering();
        if media_panel_open && sys.media.status == PlaybackStatus::Playing {
            match guard.next_media_sync_at {
                None => {
                    guard.next_media_sync_at = Some(now + Duration::from_millis(2500));
                }
                Some(deadline) if now >= deadline => {
                    guard.next_media_sync_at = Some(now + Duration::from_millis(2500));
                    guard.sys_bus.send(SysCommand::RefreshMedia);
                }
                Some(_) => {}
            }
        } else {
            guard.next_media_sync_at = None;
        }
        let bar_scale = guard.bar_scale;
        let dark_surface = guard.config.theme.polarity == Polarity::Dark;
        let ink = guard.tokens.text_primary;
        guard
            .tray
            .sync_icons(&sys.tray_items, bar_scale, dark_surface, ink);

        let mut changed = false;
        changed |= guard.w4_motion.tick(motion, now);
        for m in guard.w4_motion_by_output.values_mut() {
            changed |= m.tick(motion, now);
        }
        changed |= guard.osd.tick(motion, now);
        let (notify_changed, expired_ids) = guard.notify.tick_with_expired(motion, now);
        changed |= notify_changed;
        for id in expired_ids {
            guard
                .notify_emitter
                .emit_closed(id, NotificationCloseReason::Expired);
        }
        changed |= guard.launcher.tick_file_search(&comp, now);
        changed |= guard.launcher.tick(motion, now);
        changed |= guard.dashboard.tick(motion, now);
        if guard.dashboard.is_open() {
            guard.media.advance_shared_fft(&sys.media, now);
            if !guard.control.is_open_or_entering()
                && guard.control.telemetry_deadline_ms(now) <= 55
            {
                guard.control.sample_telemetry_now(now);
                self.dirty_overlays.push(SurfaceId::Dashboard);
            }
        }
        if !guard.dashboard.is_open()
            && !guard.control.is_open_or_entering()
            && guard.widgets.needs_live_telemetry()
            && guard.control.telemetry_deadline_ms(now) <= 55
        {
            guard.control.sample_telemetry_now(now);
            // Zero-Idle: repaint only the agenda telemetry widget without waking `sigv-bar`.
            self.dirty_overlays.push(SurfaceId::Widget("agenda".into()));
        }
        let (ctrl_phase, ctrl_overlay) = guard.control.tick_split(motion, now);
        changed |= ctrl_phase;
        if ctrl_overlay {
            self.dirty_overlays.push(SurfaceId::Control);
        }
        changed |= guard.media.tick(&sys.media, motion, now);
        changed |= guard.tray.sync_menu(sys.tray_menu.as_ref());
        changed |= guard.tray.tick(motion, now);
        changed |= guard.inbox.tick(motion, now);
        changed |= guard.widgets.tick(motion, now);
        let cfg_clone = guard.config.clone();
        changed |= guard.lock.tick(&cfg_clone, motion, now);
        if guard.pending_media_suspend
            && guard
                .media_defer
                .next_probe_at
                .is_some_and(|deadline| now >= deadline)
        {
            guard.media_defer.next_probe_at = Some(now + Duration::from_secs(10));
            guard.sys_bus.send(SysCommand::ProbeMediaLiveness);
        }
        if guard.lock.is_active() {
            if sys.battery.lid_closed || guard.config.power.inhibit_idle_lock {
                guard.lock_suspend_at = None;
            } else if guard.lock_suspend_at.is_none() {
                let secs = guard.config.power.idle_suspend_secs;
                guard.lock_suspend_at = (secs > 0)
                    .then(|| now + Duration::from_secs(u64::from(secs)));
            }
            if guard
                .lock_suspend_at
                .is_some_and(|deadline| now >= deadline)
            {
                guard.lock_suspend_at = None;
                guard.sys_bus.send(SysCommand::SystemSuspend);
                changed = true;
            }
        } else {
            guard.lock_suspend_at = None;
        }
        guard.sync_mapped_flags();
        guard.sync_helper_visibility();
        guard.sync_night_light(false);
        changed
    }

    fn desired_overlays(&self, now: Instant) -> Vec<OverlaySpec> {
        let Ok(guard) = self.state.lock() else {
            return Vec::new();
        };
        let motion = guard.motion_spec();
        let sys = guard.sys_bus.snapshot();
        let mut out = Vec::new();
        if let Some(spec) = guard.osd.overlay_spec(&guard.config, motion, now) {
            out.push(spec);
        }
        if let Some(spec) = guard.notify.overlay_spec(&guard.config, motion, now) {
            out.push(spec);
        }
        if let Some(spec) = guard.launcher.overlay_spec(&guard.config, motion, now) {
            out.push(spec);
        }
        if let Some(spec) = guard.dashboard.overlay_spec(
            &guard.config,
            sys.media.is_actively_playing(),
            motion,
            now,
        ) {
            out.push(spec);
        }
        if let Some(spec) = guard.control.overlay_spec(&guard.config, motion, now) {
            out.push(spec);
        }
        if let Some(spec) = guard
            .media
            .overlay_spec(&guard.config, &sys.media, motion, now)
        {
            out.push(spec);
        }
        if let Some(spec) = guard
            .tray
            .overlay_spec(&guard.config, &sys.tray_items, motion, now)
        {
            out.push(spec);
        }
        if let Some(spec) = guard.inbox.overlay_spec(&guard.config, motion, now) {
            out.push(spec);
        }
        let media_active =
            sys.media.status != PlaybackStatus::Stopped && !sys.media.title.trim().is_empty();
        out.extend(
            guard
                .widgets
                .overlay_specs(&guard.config, media_active, motion, now),
        );
        if let Some(spec) = guard.lock.overlay_spec(motion, now) {
            out.push(spec);
        }
        out
    }

    fn build_overlay(
        &self,
        id: &SurfaceId,
        logical_w: f32,
        logical_h: f32,
        now: Instant,
    ) -> Option<Element> {
        let guard = self.state.lock().ok()?;
        let motion = guard.motion_spec();
        let sys = guard.sys_bus.snapshot();
        match id {
            SurfaceId::Osd => Some(guard.osd.build_element(
                &guard.config,
                &guard.tokens,
                motion,
                logical_w,
                logical_h,
                now,
            )),
            SurfaceId::Notify => Some(guard.notify.build_element(
                &guard.config,
                &guard.tokens,
                motion,
                logical_w,
                logical_h,
                now,
            )),
            SurfaceId::Launcher => Some(guard.launcher.build_element(
                &guard.config,
                &guard.tokens,
                motion,
                logical_w,
                logical_h,
                now,
            )),
            SurfaceId::Dashboard => {
                let comp = guard.compositor.snapshot();
                let album_tokens = guard
                    .media
                    .album_tokens(guard.config.theme.polarity, &guard.tokens);
                let (fft_levels, fft_peaks) = guard.media.fft_levels_and_peaks(&sys.media, now);
                let agenda = guard.inbox.today_agenda();
                let ctx = DashboardContext {
                    config: &guard.config,
                    tokens: &guard.tokens,
                    album_tokens,
                    album_art: guard.media.album_art_rgba(),
                    fft_levels,
                    fft_peaks,
                    seek_frac: guard.media.seek_fraction(&sys.media),
                    comp: &comp,
                    sys: &sys,
                    telemetry: guard.control.telemetry(),
                    weather: guard.inbox.weather_data(),
                    agenda: &agenda,
                    dnd_enabled: guard.control.dnd_enabled,
                    performance_mode: guard.control.performance_mode,
                    unread_count: guard.notify.active_count() + guard.inbox.history_count(),
                };
                Some(guard.dashboard.build_element(&ctx, logical_w, logical_h))
            }
            SurfaceId::Control => Some(guard.control.build_element(
                &guard.config,
                &guard.tokens,
                &sys,
                logical_w,
                logical_h,
            )),
            SurfaceId::Media => Some(guard.media.build_element(
                &guard.config,
                &guard.tokens,
                &sys.media,
                logical_w,
                logical_h,
                now,
            )),
            SurfaceId::Tray => Some(guard.tray.build_element(
                &guard.config,
                &guard.tokens,
                &sys.tray_items,
                logical_w,
                logical_h,
            )),
            SurfaceId::Inbox => Some(guard.inbox.build_element(
                &guard.config,
                &guard.tokens,
                motion,
                logical_w,
                logical_h,
                now,
            )),
            SurfaceId::Widget(widget_id) => {
                let album_tokens = guard
                    .media
                    .album_tokens(guard.config.theme.polarity, &guard.tokens);
                let agenda = guard.inbox.today_agenda();
                let ctx = WidgetRenderContext {
                    config: &guard.config,
                    tokens: &guard.tokens,
                    album_tokens,
                    album_art: guard.media.album_art_rgba(),
                    seek_frac: guard.media.seek_fraction(&sys.media),
                    sys: &sys,
                    telemetry: guard.control.telemetry(),
                    weather: guard.inbox.weather_data(),
                    agenda: &agenda,
                    wallpaper_mean_y: guard.wallpaper_mean_y(),
                };
                guard
                    .widgets
                    .build_element(widget_id, &ctx, logical_w, logical_h)
            }
            SurfaceId::Lock => {
                let album_tokens = guard
                    .media
                    .album_tokens(guard.config.theme.polarity, &guard.tokens);
                let ctx = LockRenderContext {
                    config: &guard.config,
                    tokens: &guard.tokens,
                    album_tokens,
                    album_art: guard.media.album_art_rgba(),
                    wallpaper_rgba: guard.lock_wallpaper_rgba.clone(),
                    wallpaper_mean_y: guard.wallpaper_mean_y(),
                    sys: &sys,
                    weather: guard.inbox.weather_data(),
                    username: &guard.username,
                };
                Some(
                    guard
                        .lock
                        .build_element(&ctx, true, motion, logical_w, logical_h, now),
                )
            }
            _ => None,
        }
    }

    fn take_dirty_overlays(&mut self) -> Vec<SurfaceId> {
        std::mem::take(&mut self.dirty_overlays)
    }

    fn next_deadline_ms(&self, now: Instant) -> Option<u64> {
        let guard = self.state.lock().ok()?;
        let motion = guard.motion_spec();
        let candidates = [
            guard.w4_motion.marquee_wake_ms(motion, now),
            guard.media.seek_deadline_ms(now),
            guard
                .next_media_sync_at
                .map(|deadline| deadline.saturating_duration_since(now).as_millis() as u64),
            guard.osd.next_deadline_ms(now),
            guard.notify.next_deadline_ms(now),
            guard.control.next_deadline_ms(now),
            guard
                .dashboard
                .is_open()
                .then(|| guard.control.telemetry_deadline_ms(now)),
            guard
                .widgets
                .needs_live_telemetry()
                .then(|| guard.control.telemetry_deadline_ms(now)),
            guard.lock.next_deadline_ms(&guard.config, motion, now),
            guard
                .lock_suspend_at
                .map(|deadline| deadline.saturating_duration_since(now).as_millis() as u64),
            guard
                .pending_media_suspend
                .then(|| guard.media_defer.next_probe_at)
                .flatten()
                .map(|deadline| deadline.saturating_duration_since(now).as_millis() as u64),
            guard.launcher.file_search_deadline_ms(now),
        ];
        candidates.into_iter().flatten().min()
    }

    fn on_interaction(&mut self, event: ShellInteraction) -> bool {
        let now = Instant::now();
        let Ok(mut guard) = self.state.lock() else {
            return false;
        };
        let motion = guard.motion_spec();

        match event {
            ShellInteraction::Hover { surface, widget } => {
                if surface == SurfaceId::Notify {
                    let hovered_id = match widget {
                        Some(WidgetId::NotifyCard(id))
                        | Some(WidgetId::NotifyDismiss(id))
                        | Some(WidgetId::NotifyAction(id, _)) => Some(id),
                        _ => None,
                    };
                    return guard.notify.set_hovered_card(hovered_id, now);
                }
                if surface == SurfaceId::Dashboard {
                    return guard.dashboard.set_hovered_widget(widget.as_ref());
                }
                false
            }
            ShellInteraction::Click { surface, widget } => match widget {
                WidgetId::WorkspaceSlot(idx) => {
                    if guard.launcher.is_open_or_entering() {
                        guard.launcher.close(motion, now);
                        guard.sync_mapped_flags();
                    }
                    let snap_before = guard.compositor.snapshot();
                    let active_out = guard.active_bar_output.clone();
                    let target_id = active_out
                        .as_deref()
                        .and_then(|out| {
                            snap_before
                                .workspaces
                                .iter()
                                .find(|w| w.output == out && w.idx == idx)
                        })
                        .map(|w| w.id);
                    if let Some(ws_id) = target_id {
                        let _ = guard.compositor.focus_workspace_id(ws_id);
                    } else {
                        let _ = guard.compositor.focus_workspace(idx);
                    }
                    let snap = guard.compositor.snapshot();
                    guard.observe_workspaces_all(&snap.workspaces, now);
                    true
                }
                WidgetId::WorkspaceStep(delta) => {
                    if guard.launcher.is_open_or_entering() {
                        guard.launcher.close(motion, now);
                        guard.sync_mapped_flags();
                    }
                    let active_out = guard.active_bar_output.clone();
                    guard.step_workspace(active_out.as_deref(), delta, now)
                }
                WidgetId::DistroMenu => {
                    let _ = guard.toggle_surface("launcher");
                    true
                }
                WidgetId::MediaPill => {
                    let _ = guard.toggle_surface("media");
                    true
                }
                WidgetId::StatusCluster => {
                    let _ = guard.toggle_surface("control");
                    true
                }
                WidgetId::ClockTrigger => {
                    let _ = guard.toggle_surface("inbox");
                    true
                }
                WidgetId::Custom(ref name) if name == "tray" => {
                    let _ = guard.toggle_surface("tray");
                    true
                }
                WidgetId::Custom(ref name) if name == "tray-pin-mode" => {
                    guard.tray.toggle_pin_edit_mode();
                    true
                }
                WidgetId::Custom(ref name) if name == "tray-menu:close" => {
                    guard.tray.close(motion, now);
                    guard.sync_mapped_flags();
                    true
                }
                WidgetId::Custom(ref name) if name == "tray-menu:back" => {
                    guard.tray.leave_submenu()
                }
                WidgetId::Custom(ref name) if name == "tray-menu:activate" => {
                    if let Some(menu) = guard.tray.context_menu().cloned()
                        && !menu.service.is_empty()
                    {
                        guard.sys_bus.send(SysCommand::TrayActivate {
                            service: menu.service,
                            object_path: menu.object_path,
                            x: 0,
                            y: 0,
                        });
                    }
                    guard.tray.close(motion, now);
                    guard.sync_mapped_flags();
                    true
                }
                WidgetId::Custom(ref name) if name == "tray-menu:pin" => {
                    if let Some(menu) = guard.tray.context_menu().cloned() {
                        let sys = guard.sys_bus.snapshot();
                        if let Some(item) = sys.tray_items.iter().find(|it| it.id == menu.item_id) {
                            let _ = crate::tray::toggle_tray_pin(&mut guard.config.bar, item);
                            let _ = guard.config.save_to_dir(&guard.config_dir);
                        }
                    }
                    guard.tray.close(motion, now);
                    guard.sync_mapped_flags();
                    true
                }
                WidgetId::Custom(ref name) if name.starts_with("tray-menu:sub:") => {
                    if let Some(id_str) = name.strip_prefix("tray-menu:sub:")
                        && let Ok(entry_id) = id_str.parse::<i32>()
                    {
                        guard.tray.enter_submenu(entry_id)
                    } else {
                        false
                    }
                }
                WidgetId::Custom(ref name) if name.starts_with("tray-menu:item:") => {
                    if let Some(id_str) = name.strip_prefix("tray-menu:item:")
                        && let Ok(menu_item_id) = id_str.parse::<i32>()
                        && let Some(menu) = guard.tray.context_menu().cloned()
                        && let Some(menu_path) = menu.menu_path
                    {
                        guard.sys_bus.send(SysCommand::TrayMenuEvent {
                            service: menu.service,
                            menu_path,
                            menu_item_id,
                        });
                    }
                    guard.tray.close(motion, now);
                    guard.sync_mapped_flags();
                    true
                }
                WidgetId::Custom(ref name) if name == "media:next-player" => {
                    let sys = guard.sys_bus.snapshot();
                    if sys.media.players.len() > 1 {
                        let cur_idx = sys
                            .media
                            .players
                            .iter()
                            .position(|p| p.bus_name == sys.media.player)
                            .unwrap_or(0);
                        let next_idx = (cur_idx + 1) % sys.media.players.len();
                        let next_bus = sys.media.players[next_idx].bus_name.clone();
                        guard.media.clear_local_seek_override();
                        guard.sys_bus.send(SysCommand::MediaSelectPlayer(next_bus));
                        true
                    } else {
                        false
                    }
                }
                WidgetId::Custom(ref name) if name == "ctrl:mic-mute" => {
                    guard.control.mic_muted = !guard.control.mic_muted;
                    sigv_sys::audio::set_mic_muted(guard.control.mic_muted);
                    true
                }
                WidgetId::Custom(ref name) if name == "ctrl:power-cancel" => {
                    guard.control.cancel_power()
                }
                WidgetId::Custom(ref name) if name == "ctrl:power-confirm" => {
                    if let Some(action) = guard.control.confirm_power() {
                        if action == SystemPowerAction::Logout {
                            // Never use logind TerminateSession here; see compositor_quit_action().
                            let _ = guard.compositor.send_raw_action(&compositor_quit_action());
                        } else {
                            guard.sys_bus.send(SysCommand::SystemPower(action));
                        }
                        guard.control.close(motion, now);
                        guard.sync_mapped_flags();
                        true
                    } else {
                        false
                    }
                }
                WidgetId::ControlToggle(id) => match id {
                    0 => {
                        let cur = guard.sys_bus.snapshot().network.wifi_enabled;
                        guard.sys_bus.send(SysCommand::SetWifiEnabled(!cur));
                        true
                    }
                    1 => {
                        let cur = guard.sys_bus.snapshot().bluetooth.powered;
                        guard.sys_bus.send(SysCommand::SetBluetoothPowered(!cur));
                        true
                    }
                    2 => {
                        guard.control.dnd_enabled = !guard.control.dnd_enabled;
                        true
                    }
                    3 => {
                        guard.execute_launcher_action(LauncherAction::TogglePolarity);
                        true
                    }
                    4 => {
                        guard.execute_launcher_action(LauncherAction::ToggleMaterial);
                        true
                    }
                    5 => {
                        let next = guard.sys_bus.snapshot().power_profile.next();
                        guard.control.performance_mode = next == PowerProfile::Performance;
                        guard.sys_bus.send(SysCommand::SetPowerProfile(next));
                        true
                    }
                    6 => {
                        guard.control.mic_muted = !guard.control.mic_muted;
                        sigv_sys::audio::set_mic_muted(guard.control.mic_muted);
                        true
                    }
                    7 => {
                        guard.config.power.inhibit_idle_lock =
                            !guard.config.power.inhibit_idle_lock;
                        let on = guard.config.power.inhibit_idle_lock;
                        let _ = guard.config.save_to_dir(&guard.config_dir);
                        guard.sync_power_inhibitors();
                        guard.push_system_toast(
                            "SIGV · POWER",
                            if on { "Keep Awake On" } else { "Keep Awake Off" },
                            if on {
                                "Auto-lock and automatic sleep inhibited".into()
                            } else {
                                "Normal idle lock & sleep policy restored".into()
                            },
                            now,
                        );
                        true
                    }
                    8 => {
                        let nl = &mut guard.config.nightlight;
                        nl.enabled = !nl.enabled;
                        let on = nl.enabled;
                        let temp = nl.temperature_kelvin();
                        let schedule = nl.schedule.as_str().to_string();
                        let _ = guard.config.save_to_dir(&guard.config_dir);
                        guard.sync_night_light(true);
                        guard.push_system_toast(
                            "SIGV · DISPLAY",
                            if on { "Night Light On" } else { "Night Light Off" },
                            if on {
                                format!("{temp}K · {schedule} schedule · ease-in-out")
                            } else {
                                "Neutral 6500K daylight restored".into()
                            },
                            now,
                        );
                        true
                    }
                    _ => false,
                },
                WidgetId::ControlMuteToggle => {
                    guard.control.muted = !guard.control.muted;
                    sigv_sys::audio::set_audio_muted(guard.control.muted);
                    true
                }
                WidgetId::ControlScheme(idx) => {
                    let name = match idx {
                        1 => "adjacent",
                        2 => "industrial",
                        3 => "obsidian",
                        4 => "chalk",
                        _ => "vivid",
                    };
                    guard.config.theme.scheme = name.into();
                    guard.sync_theme_and_wallpaper();
                    let _ = guard.config.save_to_dir(&guard.config_dir);
                    true
                }
                WidgetId::ControlPower(slot) => match slot {
                    0 => {
                        guard.trigger_lock(now);
                        true
                    }
                    1 => {
                        guard.control.arm_power(SystemPowerAction::Reboot, now);
                        true
                    }
                    2 => {
                        guard.control.arm_power(SystemPowerAction::PowerOff, now);
                        true
                    }
                    3 => {
                        guard.control.arm_power(SystemPowerAction::Logout, now);
                        true
                    }
                    _ => false,
                },
                WidgetId::MediaTransport(id) => {
                    guard.media.clear_local_seek_override();
                    match id {
                        0 => guard.sys_bus.send(SysCommand::MediaPrevious),
                        1 => guard.sys_bus.send(SysCommand::MediaPlayPause),
                        2 => guard.sys_bus.send(SysCommand::MediaNext),
                        _ => return false,
                    }
                    true
                }
                WidgetId::MediaOption(id) => match id {
                    0 => {
                        let next = !guard.media.shuffle;
                        guard.media.shuffle = next;
                        guard.sys_bus.send(SysCommand::MediaSetShuffle(next));
                        true
                    }
                    1 => {
                        let next = guard.media.loop_status.next();
                        guard.media.loop_status = next;
                        guard.sys_bus.send(SysCommand::MediaSetLoopStatus(next));
                        true
                    }
                    _ => false,
                },
                WidgetId::TrayItem(item_id) => {
                    let sys = guard.sys_bus.snapshot();
                    if surface == SurfaceId::Tray
                        && guard
                            .tray
                            .effective_pin_edit_mode(&sys.tray_items, &guard.config.bar)
                    {
                        if let Some(item) = sys.tray_items.iter().find(|it| it.id == item_id) {
                            let _ = crate::tray::toggle_tray_pin(&mut guard.config.bar, item);
                            let _ = guard.config.save_to_dir(&guard.config_dir);
                        }
                        return true;
                    }
                    let target = sys
                        .tray_items
                        .iter()
                        .find(|it| it.id == item_id)
                        .map(|it| (it.service.clone(), it.object_path.clone()))
                        .or_else(|| Some(sigv_sys::sni::parse_sni_service_and_path(&item_id)));
                    if let Some((service, object_path)) = target
                        && !service.is_empty()
                    {
                        guard.sys_bus.send(SysCommand::TrayActivate {
                            service,
                            object_path,
                            x: 0,
                            y: 0,
                        });
                    }
                    guard.tray.activate_item(item_id);
                    if surface == SurfaceId::Tray {
                        guard.tray.close(motion, now);
                        guard.sync_mapped_flags();
                    }
                    true
                }
                WidgetId::InboxCalToggle => {
                    guard.inbox.toggle_calendar_mode(motion, now);
                    true
                }
                WidgetId::InboxCalMonthNav(delta) => {
                    guard.inbox.shift_month(delta);
                    true
                }
                WidgetId::InboxCalDay(day) => {
                    guard.inbox.select_day(day);
                    true
                }
                WidgetId::InboxCalAddQuick => {
                    let iso = guard.inbox.selected_iso_date();
                    let agenda_helpers: Vec<String> = guard
                        .helpers
                        .iter()
                        .filter(|(_, h)| h.slot == "inbox.agenda")
                        .map(|(id, _)| id.clone())
                        .collect();
                    for hid in agenda_helpers {
                        let _ = guard.send_helper_message(
                            &hid,
                            &DaemonToHelper::Action {
                                id: hid.clone(),
                                action: "add_quick".into(),
                                arg: iso.clone(),
                            },
                        );
                    }
                    true
                }
                WidgetId::InboxClearAll => guard.inbox.clear_history(motion, now),
                WidgetId::InboxItem(id) => guard.inbox.click_history(id, motion, now),
                WidgetId::InboxDismissItem(id) => guard.inbox.dismiss_history(id, motion, now),
                WidgetId::WidgetAction(widget_id, action_id) => {
                    if let Some(hid) = guard.widgets.helper_id_for_widget(&widget_id) {
                        let _ = guard.send_helper_message(
                            &hid,
                            &DaemonToHelper::Action {
                                id: hid.clone(),
                                action: action_id,
                                arg: widget_id,
                            },
                        );
                        true
                    } else {
                        false
                    }
                }
                WidgetId::WidgetClose(widget_id) => {
                    let changed = guard.widgets.close(&widget_id, motion, now);
                    guard.sync_mapped_flags();
                    guard.sync_helper_visibility();
                    changed
                }
                WidgetId::WidgetMediaTransport(slot) => {
                    guard.media.clear_local_seek_override();
                    match slot {
                        0 => guard.sys_bus.send(SysCommand::MediaPrevious),
                        1 => guard.sys_bus.send(SysCommand::MediaPlayPause),
                        2 => guard.sys_bus.send(SysCommand::MediaNext),
                        _ => return false,
                    }
                    true
                }
                WidgetId::LockCanvas | WidgetId::LockAuthSubmit => {
                    let secs = guard.config.power.idle_suspend_secs;
                    if secs > 0 && !guard.config.power.inhibit_idle_lock {
                        guard.lock_suspend_at = Some(now + Duration::from_secs(u64::from(secs)));
                    }
                    let (mut changed, should_submit) = guard.lock.on_click(&widget, motion, now);
                    if should_submit {
                        changed |= guard.submit_lock_passphrase(now);
                    }
                    guard.sync_mapped_flags();
                    changed
                }
                WidgetId::NotifyDismiss(id) => {
                    let changed = guard.notify.dismiss(id, now);
                    if changed {
                        guard
                            .notify_emitter
                            .emit_closed(id, NotificationCloseReason::DismissedByUser);
                    }
                    guard.sync_mapped_flags();
                    changed
                }
                WidgetId::NotifyAction(id, act) => {
                    guard.notify_emitter.emit_action_invoked(id, act);
                    let changed = guard.notify.dismiss(id, now);
                    if changed {
                        guard
                            .notify_emitter
                            .emit_closed(id, NotificationCloseReason::DismissedByUser);
                    }
                    guard.sync_mapped_flags();
                    changed
                }
                WidgetId::LauncherTab(tab_idx) => {
                    let comp = guard.compositor.snapshot();
                    guard.launcher.set_tab(tab_idx, &comp, motion, now)
                }
                WidgetId::LauncherPin(idx) => {
                    let action = guard.launcher.activate_pin(idx, motion, now);
                    guard.execute_launcher_action(action);
                    guard.sync_mapped_flags();
                    true
                }
                WidgetId::LauncherPinJump(idx) => {
                    let action = guard.launcher.activate_pin_jump(idx, motion, now);
                    guard.execute_launcher_action(action);
                    guard.sync_mapped_flags();
                    true
                }
                WidgetId::LauncherPinEditToggle => guard.launcher.toggle_pin_edit_mode(),
                WidgetId::LauncherUnpin(idx) => {
                    let comp = guard.compositor.snapshot();
                    if let Some(pins) = guard.launcher.unpin_slot(idx, &comp) {
                        guard.execute_launcher_action(LauncherAction::UpdatePinnedApps(pins));
                    }
                    true
                }
                WidgetId::LauncherPinMove(idx, dir) => {
                    let comp = guard.compositor.snapshot();
                    if let Some(pins) = guard.launcher.move_pin_slot(idx, dir, &comp) {
                        guard.execute_launcher_action(LauncherAction::UpdatePinnedApps(pins));
                    }
                    true
                }
                WidgetId::LauncherTogglePin(idx) => {
                    let comp = guard.compositor.snapshot();
                    if let Some(pins) = guard.launcher.toggle_pin_for_entry(idx, &comp) {
                        guard.execute_launcher_action(LauncherAction::UpdatePinnedApps(pins));
                    }
                    true
                }
                WidgetId::LauncherCalcCopy => {
                    let action = guard.launcher.activate_calc_copy();
                    guard.execute_launcher_action(action);
                    true
                }
                WidgetId::LauncherItem(idx) => {
                    let action = guard.launcher.activate_index(idx, false, motion, now);
                    guard.execute_launcher_action(action);
                    guard.sync_mapped_flags();
                    true
                }
                WidgetId::LauncherItemJump(idx) => {
                    let action = guard.launcher.activate_entry_jump(idx, motion, now);
                    guard.execute_launcher_action(action);
                    guard.sync_mapped_flags();
                    true
                }
                WidgetId::DashboardDismiss => {
                    guard.dashboard.close(motion, now);
                    guard.sync_mapped_flags();
                    guard.sync_helper_visibility();
                    true
                }
                WidgetId::DashboardModule(_) => false,
                WidgetId::DashboardWorkspace(idx) => {
                    let _ = guard.compositor.focus_workspace(idx);
                    let snap = guard.compositor.snapshot();
                    guard.observe_workspaces_all(&snap.workspaces, now);
                    guard.dashboard.close(motion, now);
                    guard.sync_mapped_flags();
                    guard.sync_helper_visibility();
                    true
                }
                WidgetId::DashboardToggle(tid) => match tid {
                    0 => {
                        let cur = guard.sys_bus.snapshot().network.wifi_enabled;
                        guard.sys_bus.send(SysCommand::SetWifiEnabled(!cur));
                        true
                    }
                    1 => {
                        guard.execute_launcher_action(LauncherAction::TogglePolarity);
                        true
                    }
                    2 => {
                        guard.control.dnd_enabled = !guard.control.dnd_enabled;
                        true
                    }
                    3 => {
                        let next = guard.sys_bus.snapshot().power_profile.next();
                        guard.control.performance_mode = next == PowerProfile::Performance;
                        guard.sys_bus.send(SysCommand::SetPowerProfile(next));
                        true
                    }
                    _ => false,
                },
                WidgetId::DashboardOpenCalendar => {
                    guard.dashboard.close(motion, now);
                    let _ = guard.toggle_surface("inbox");
                    true
                }
                _ => false,
            },
            ShellInteraction::MiddleClick {
                surface,
                widget: WidgetId::TrayItem(item_id),
            } => {
                let sys = guard.sys_bus.snapshot();
                if let Some(item) = sys.tray_items.iter().find(|it| it.id == item_id) {
                    let _ = crate::tray::toggle_tray_pin(&mut guard.config.bar, item);
                    let _ = guard.config.save_to_dir(&guard.config_dir);
                    let (_, folded) =
                        crate::tray::partition_tray_items(&sys.tray_items, &guard.config.bar);
                    if surface == SurfaceId::Tray && folded.is_empty() {
                        guard.tray.close(motion, now);
                        guard.sync_mapped_flags();
                    }
                    true
                } else {
                    false
                }
            }
            ShellInteraction::MiddleClick {
                surface: SurfaceId::Launcher,
                widget: WidgetId::LauncherPin(idx),
            } => {
                let comp = guard.compositor.snapshot();
                if let Some(pins) = guard.launcher.unpin_slot(idx, &comp) {
                    guard.execute_launcher_action(LauncherAction::UpdatePinnedApps(pins));
                }
                true
            }
            ShellInteraction::MiddleClick { .. } => false,
            ShellInteraction::SecondaryClick {
                surface: SurfaceId::Launcher,
                widget: WidgetId::LauncherPin(idx),
            } => {
                let comp = guard.compositor.snapshot();
                if let Some(pins) = guard.launcher.unpin_slot(idx, &comp) {
                    guard.execute_launcher_action(LauncherAction::UpdatePinnedApps(pins));
                }
                true
            }
            ShellInteraction::SecondaryClick {
                surface: SurfaceId::Launcher,
                widget: WidgetId::LauncherItem(idx),
            } => {
                let comp = guard.compositor.snapshot();
                if let Some(pins) = guard.launcher.toggle_pin_for_entry(idx, &comp) {
                    guard.execute_launcher_action(LauncherAction::UpdatePinnedApps(pins));
                }
                true
            }
            ShellInteraction::SecondaryClick {
                surface: _,
                widget: WidgetId::TrayItem(item_id),
            } => {
                let sys = guard.sys_bus.snapshot();
                if let Some(item) = sys.tray_items.iter().find(|it| it.id == item_id).cloned() {
                    guard.close_other_panels(Some(&SurfaceId::Tray), motion, now);
                    guard.tray.open_context_menu(&item, motion, now);
                    guard.sync_mapped_flags();
                    if let Some(menu_path) = item.menu_path.filter(|p| !p.is_empty())
                        && !item.service.is_empty()
                    {
                        guard.sys_bus.send(SysCommand::TrayMenuFetch {
                            item_id: item.id,
                            service: item.service,
                            menu_path,
                        });
                    }
                    true
                } else {
                    false
                }
            }
            ShellInteraction::SecondaryClick {
                surface: SurfaceId::Control,
                widget,
            }
            | ShellInteraction::LongPress {
                surface: SurfaceId::Control,
                widget,
            } => {
                let page = match widget {
                    WidgetId::ControlToggle(0) => Some("network"),
                    WidgetId::ControlToggle(1) => Some("bluetooth"),
                    WidgetId::ControlToggle(3 | 4) => Some("appearance"),
                    WidgetId::ControlToggle(5 | 7) => Some("power"),
                    WidgetId::ControlToggle(8) => Some("displays"),
                    WidgetId::ControlToggle(6) | WidgetId::ControlSlider(0 | 2) => Some("audio"),
                    WidgetId::ControlSlider(1) => Some("displays"),
                    _ => None,
                };
                if let Some(domain) = page {
                    guard.open_settings_page(domain, motion, now);
                    true
                } else {
                    false
                }
            }
            ShellInteraction::SecondaryClick { .. } | ShellInteraction::LongPress { .. } => false,
            ShellInteraction::Drag {
                surface: _,
                widget,
                fraction_x,
            } => match widget {
                WidgetId::ControlSlider(0) => {
                    let pct = (fraction_x * 100.0).round().clamp(0.0, 100.0) as u32;
                    let mut changed = false;
                    if guard.control.muted {
                        guard.control.muted = false;
                        sigv_sys::audio::set_audio_muted(false);
                        changed = true;
                    }
                    if guard.control.volume_pct != pct {
                        guard.control.volume_pct = pct;
                        sigv_sys::audio::set_audio_volume_pct(pct);
                        changed = true;
                    }
                    changed
                }
                WidgetId::ControlSlider(1) => {
                    let pct = (fraction_x * 100.0).round().clamp(1.0, 100.0) as u32;
                    if guard.control.brightness_pct != pct {
                        guard.control.brightness_pct = pct;
                        guard.sys_bus.send(SysCommand::SetBacklightPct(pct));
                        true
                    } else {
                        false
                    }
                }
                WidgetId::ControlSlider(2) => {
                    let pct = (fraction_x * 100.0).round().clamp(0.0, 100.0) as u32;
                    let mut changed = false;
                    if guard.control.mic_muted {
                        guard.control.mic_muted = false;
                        sigv_sys::audio::set_mic_muted(false);
                        changed = true;
                    }
                    if guard.control.mic_pct != pct {
                        guard.control.mic_pct = pct;
                        sigv_sys::audio::set_mic_volume_pct(pct);
                        changed = true;
                    }
                    changed
                }
                WidgetId::MediaSeek | WidgetId::WidgetMediaSeek => {
                    let sys = guard.sys_bus.snapshot();
                    if let Some(position_us) = guard.media.scrub_seek(fraction_x, &sys.media, now) {
                        guard.sys_bus.send(SysCommand::MediaSetPosition { position_us });
                    }
                    true
                }
                _ => false,
            },
            ShellInteraction::Scroll {
                surface: SurfaceId::Bar,
                target:
                    Some(WidgetId::WorkspaceSlot(_) | WidgetId::WorkspaceRail | WidgetId::WorkspaceStep(_)),
                delta_y,
            } => {
                let step = guard.w4_motion.consume_wheel_delta(delta_y, now);
                if step != 0 {
                    let active_out = guard.active_bar_output.clone();
                    guard.step_workspace(active_out.as_deref(), step, now)
                } else {
                    false
                }
            }
            ShellInteraction::Scroll {
                surface: SurfaceId::Control,
                target: Some(WidgetId::ControlSlider(slot)),
                delta_y,
            } => {
                if (delta_y > 0.0 && guard.control.slider_scroll_accum < 0.0)
                    || (delta_y < 0.0 && guard.control.slider_scroll_accum > 0.0)
                {
                    guard.control.slider_scroll_accum = 0.0;
                }
                guard.control.slider_scroll_accum += delta_y;
                // 12px per 1% -> 1 discrete wheel click (48px) = +-4%; touchpad adjusts smoothly 1% at a time.
                let units = (-guard.control.slider_scroll_accum / 12.0).trunc() as i32;
                if units == 0 {
                    return false;
                }
                guard.control.slider_scroll_accum += f64::from(units) * 12.0;
                let step = units.clamp(-12, 12);
                if slot == 0 {
                    let next = (guard.control.volume_pct as i32 + step).clamp(0, 100) as u32;
                    if guard.control.muted {
                        guard.control.muted = false;
                        sigv_sys::audio::set_audio_muted(false);
                    }
                    guard.control.volume_pct = next;
                    sigv_sys::audio::set_audio_volume_pct(next);
                    true
                } else if slot == 2 {
                    let next = (guard.control.mic_pct as i32 + step).clamp(0, 100) as u32;
                    if guard.control.mic_muted {
                        guard.control.mic_muted = false;
                        sigv_sys::audio::set_mic_muted(false);
                    }
                    guard.control.mic_pct = next;
                    sigv_sys::audio::set_mic_volume_pct(next);
                    true
                } else {
                    let next = (guard.control.brightness_pct as i32 + step).clamp(1, 100) as u32;
                    guard.control.brightness_pct = next;
                    guard.sys_bus.send(SysCommand::SetBacklightPct(next));
                    true
                }
            }
            ShellInteraction::Scroll {
                surface: SurfaceId::Inbox,
                target: _,
                delta_y,
            } => guard.inbox.scroll_feed(delta_y, motion, now),
            ShellInteraction::Scroll {
                surface: SurfaceId::Launcher,
                target: _,
                delta_y,
            } => guard.launcher.scroll_list(delta_y),
            _ => false,
        }
    }

    fn on_key(&mut self, surface: &SurfaceId, event: ShellKeyEvent) -> bool {
        let now = Instant::now();
        let Ok(mut guard) = self.state.lock() else {
            return false;
        };
        let motion = guard.motion_spec();
        match surface {
            SurfaceId::Launcher => {
                let comp = guard.compositor.snapshot();
                let (changed, action) = guard.launcher.on_key(event, &comp, motion, now);
                if let Some(act) = action {
                    guard.execute_launcher_action(act);
                }
                guard.sync_mapped_flags();
                changed
            }
            SurfaceId::Dashboard => {
                let (changed, toggle_play) = guard.dashboard.on_key(event, motion, now);
                if toggle_play {
                    guard.media.clear_local_seek_override();
                    guard.sys_bus.send(SysCommand::MediaPlayPause);
                }
                guard.sync_mapped_flags();
                guard.sync_helper_visibility();
                changed
            }
            SurfaceId::Lock => {
                let secs = guard.config.power.idle_suspend_secs;
                if secs > 0 && !guard.config.power.inhibit_idle_lock {
                    guard.lock_suspend_at = Some(now + Duration::from_secs(u64::from(secs)));
                }
                let (mut changed, should_submit) = guard.lock.on_key(event, motion, now);
                if should_submit {
                    changed |= guard.submit_lock_passphrase(now);
                }
                guard.sync_mapped_flags();
                changed
            }
            SurfaceId::Tray => {
                let changed = guard.tray.on_key(event, motion, now);
                guard.sync_mapped_flags();
                changed
            }
            _ => false,
        }
    }

    fn on_ime_done(&mut self, pending: PendingImeUpdate) -> bool {
        let Ok(mut guard) = self.state.lock() else {
            return false;
        };
        let comp = guard.compositor.snapshot();
        guard.launcher.on_ime_done(pending, &comp)
    }

    fn on_tick_or_wake(&mut self) -> bool {
        let now = Instant::now();
        if let Ok(mut guard) = self.state.lock() {
            guard.observe_connectivity_notifications(now);
            guard.sync_night_light(false);
        }
        true
    }

    fn secs_until_next_clock_tick(&self) -> u64 {
        let sec = Local::now().second();
        u64::from(60_u32.saturating_sub(sec)).max(1)
    }

    fn theme_epoch(&self) -> u64 {
        self.state.lock().map_or(0, |g| g.theme_epoch)
    }

    fn lock_requested(&self) -> bool {
        self.state
            .lock()
            .is_ok_and(|g| g.lock.wants_session_lock())
    }

    fn lock_is_animating(&self, now: Instant) -> bool {
        let Ok(guard) = self.state.lock() else {
            return false;
        };
        let motion = guard.motion_spec();
        guard.lock.is_animating(motion, now)
    }

    fn build_lock_surface(
        &self,
        is_primary: bool,
        logical_w: f32,
        logical_h: f32,
        now: Instant,
    ) -> Option<Element> {
        let guard = self.state.lock().ok()?;
        let motion = guard.motion_spec();
        let sys = guard.sys_bus.snapshot();
        let album_tokens = guard
            .media
            .album_tokens(guard.config.theme.polarity, &guard.tokens);
        let ctx = LockRenderContext {
            config: &guard.config,
            tokens: &guard.tokens,
            album_tokens,
            album_art: guard.media.album_art_rgba(),
            wallpaper_rgba: guard.lock_wallpaper_rgba.clone(),
            wallpaper_mean_y: guard.wallpaper_mean_y(),
            sys: &sys,
            weather: guard.inbox.weather_data(),
            username: &guard.username,
        };
        Some(
            guard
                .lock
                .build_element(&ctx, is_primary, motion, logical_w, logical_h, now),
        )
    }

    fn on_session_lock_status(&mut self, locked: bool, finished: bool) {
        if let Ok(mut guard) = self.state.lock() {
            guard.lock.on_session_lock_status(locked, finished);
            if finished {
                guard.lock_frame_committed = false;
                if guard.pending_sleep_release {
                    guard.pending_sleep_release = false;
                    guard.sys_bus.send(SysCommand::ReleaseSleepDelay);
                }
            }
            guard.sync_mapped_flags();
        }
    }

    fn on_lock_frame_committed(&mut self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.lock_frame_committed = true;
            if guard.pending_sleep_release {
                guard.pending_sleep_release = false;
                guard.sys_bus.send(SysCommand::ReleaseSleepDelay);
            }
        }
    }

    fn on_session_lock_unavailable(&mut self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.lock.on_session_lock_unavailable();
            if guard.pending_sleep_release {
                guard.pending_sleep_release = false;
                guard.sys_bus.send(SysCommand::ReleaseSleepDelay);
            }
            guard.sync_mapped_flags();
        }
    }

    fn press_accent_color(&self, surface: &SurfaceId) -> sigv_chroma::Rgba8 {
        self.interaction_colors(surface).0
    }

    fn interaction_colors(
        &self,
        surface: &SurfaceId,
    ) -> (
        sigv_chroma::Rgba8,
        sigv_chroma::Rgba8,
        sigv_chroma::Rgba8,
        bool,
    ) {
        let Ok(guard) = self.state.lock() else {
            return (
                sigv_chroma::Rgba8::rgba(255, 255, 255, 255),
                sigv_chroma::Rgba8::rgb(0xf4, 0xf6, 0xfa),
                sigv_chroma::Rgba8::rgb(0x10, 0x14, 0x1c),
                true,
            );
        };
        let dark = guard.config.theme.polarity == Polarity::Dark;
        let is_album_surface = *surface == SurfaceId::Media
            || matches!(surface, SurfaceId::Widget(id) if id == "media");
        let tok = if is_album_surface {
            guard
                .media
                .album_tokens(guard.config.theme.polarity, &guard.tokens)
        } else {
            &guard.tokens
        };
        (tok.sig_vivid, tok.text_primary, tok.on_vivid, dark)
    }

    fn press_pulse_duration_ms(&self) -> f32 {
        let Ok(guard) = self.state.lock() else {
            return 180.0;
        };
        let motion = guard.motion_spec();
        if motion.enter_ms == 0 {
            0.0
        } else {
            motion.scaled_ms(180)
        }
    }

    fn should_exit(&self) -> bool {
        self.state
            .lock()
            .map(|g| g.shutdown.load(Ordering::Relaxed))
            .unwrap_or(true)
    }
}

fn cleanup_sockets(dir: &Path) {
    let _ = fs::remove_file(dir.join(CLI_SOCKET_NAME));
    let _ = fs::remove_file(dir.join(WIDGETS_SOCKET_NAME));
}

const MAX_HELPER_LINE_BYTES: usize = 65_536;

fn handle_helper_connection(stream: UnixStream, state: Arc<Mutex<DaemonState>>) {
    let Ok(write_half) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    let mut registered_id: Option<String> = None;
    let mut line = String::new();

    loop {
        line.clear();
        let Ok(read_bytes) = reader.read_line(&mut line) else {
            break;
        };
        if read_bytes == 0 {
            break;
        }
        if line.len() > MAX_HELPER_LINE_BYTES {
            eprintln!(
                "[sigv-daemon] ignoring oversized helper payload ({} bytes > {})",
                line.len(),
                MAX_HELPER_LINE_BYTES
            );
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<HelperToDaemon>(&line) else {
            eprintln!("[sigv-daemon] ignoring malformed helper JSONL: {line}");
            continue;
        };

        match msg {
            HelperToDaemon::Register {
                id,
                slot,
                capabilities: _,
            } => {
                if let Ok(mut guard) = state.lock()
                    && let Ok(stream_clone) = write_half.try_clone()
                {
                    if let Some(widget_id) = slot.strip_prefix("widget:") {
                        let cfg = guard.config.clone();
                        guard.widgets.bind_helper(widget_id, &id, &cfg);
                    }
                    guard.helpers.insert(
                        id.clone(),
                        ConnectedHelper {
                            slot: slot.clone(),
                            stream: stream_clone,
                            last_payload: None,
                        },
                    );
                    let _ = guard.send_helper_message(&id, &DaemonToHelper::Ack { id: id.clone() });

                    // Immediately synchronize current visibility/occlusion state for newly connected helpers.
                    if slot.starts_with("inbox.") {
                        let vis = guard.inbox.is_open_or_entering();
                        let _ = guard.send_helper_message(
                            &id,
                            &DaemonToHelper::Visibility {
                                id: id.clone(),
                                visible: vis,
                                occluded: !vis,
                            },
                        );
                    } else if let Some(widget_id) = slot.strip_prefix("widget:") {
                        let mapped = guard
                            .widgets
                            .active_widget_ids()
                            .iter()
                            .any(|w| w == widget_id);
                        let ws_occ = guard.config.widgets.occluded_auto_sleep
                            && (guard.focused_workspace_has_windows()
                                || guard.dashboard.is_open_or_entering());
                        let occluded = !mapped || ws_occ;
                        let _ = guard.send_helper_message(
                            &id,
                            &DaemonToHelper::Visibility {
                                id: id.clone(),
                                visible: mapped && !occluded,
                                occluded,
                            },
                        );
                    }
                    registered_id = Some(id);
                }
            }
            HelperToDaemon::Data { id, payload } => {
                if let Ok(mut guard) = state.lock() {
                    let slot = match guard.helpers.get_mut(&id) {
                        Some(helper) => {
                            helper.last_payload = Some(payload.clone());
                            helper.slot.clone()
                        }
                        None => continue,
                    };
                    let cfg = guard.config.clone();
                    let mut updated = false;
                    if slot == "inbox.weather" {
                        updated = guard.inbox.update_weather(&payload);
                    } else if slot == "inbox.agenda" {
                        updated = guard.inbox.update_agenda(&payload);
                    } else if let Some(widget_id) = slot.strip_prefix("widget:") {
                        updated = guard
                            .widgets
                            .update_from_helper(widget_id, &id, &payload, &cfg);
                    }
                    if updated || slot == "test.ping" {
                        guard.notify_ui(WakeSignal::Redraw);
                    }
                }
            }
            HelperToDaemon::Heartbeat { id: _ } => {}
        }
    }

    if let Some(id) = registered_id
        && let Ok(mut guard) = state.lock()
    {
        guard.helpers.remove(&id);
    }
}

fn handle_cli_connection(mut stream: UnixStream, state: Arc<Mutex<DaemonState>>) -> bool {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let Ok(read_half) = stream.try_clone() else {
        return false;
    };
    let mut reader = BufReader::new(read_half);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
        return false;
    }

    let mut should_shutdown = false;
    let response = match serde_json::from_str::<CliRequest>(&line) {
        Ok(req) => match state.lock() {
            Ok(mut guard) => match req {
                CliRequest::Ping => CliResponse::Ok {
                    message: "pong".into(),
                    metrics: None,
                    compositor: None,
                },
                CliRequest::Status | CliRequest::Metrics => CliResponse::Ok {
                    message: "ok".into(),
                    metrics: Some(guard.metrics()),
                    compositor: None,
                },
                CliRequest::Workspaces => CliResponse::Ok {
                    message: "ok".into(),
                    metrics: None,
                    compositor: Some(guard.compositor.snapshot()),
                },
                CliRequest::Toggle { surface } => match guard.toggle_surface(&surface) {
                    Ok(message) => {
                        guard.notify_ui(WakeSignal::Redraw);
                        CliResponse::Ok {
                            message,
                            metrics: Some(guard.metrics()),
                            compositor: None,
                        }
                    }
                    Err(message) => CliResponse::Error { message },
                },
                CliRequest::FocusWorkspace { idx } => match guard.compositor.focus_workspace(idx) {
                    Ok(()) => {
                        let now = Instant::now();
                        let snap = guard.compositor.snapshot();
                        let motion = guard.motion_spec();
                        let slots = guard.config.bar.vernier_slots;
                        guard
                            .w4_motion
                            .observe_workspaces(&snap.workspaces, slots, motion, now);
                        guard.notify_ui(WakeSignal::Redraw);
                        CliResponse::Ok {
                            message: format!("focused workspace {idx}"),
                            metrics: None,
                            compositor: Some(snap),
                        }
                    }
                    Err(err) => CliResponse::Error {
                        message: err.to_string(),
                    },
                },
                CliRequest::SetTheme {
                    polarity,
                    material,
                    scheme,
                    wallpaper,
                    grain,
                    display_font,
                } => {
                    if let Some(pol) = polarity {
                        guard.config.theme.polarity = match pol.trim().to_ascii_lowercase().as_str() {
                            "light" => Polarity::Light,
                            "dark" => Polarity::Dark,
                            "toggle" => match guard.config.theme.polarity {
                                Polarity::Dark => Polarity::Light,
                                Polarity::Light => Polarity::Dark,
                            },
                            _ => guard.config.theme.polarity,
                        };
                    }
                    if let Some(mat) = material {
                        guard.config.theme.material = match mat.trim().to_ascii_lowercase().as_str() {
                            "matte" => Material::Matte,
                            "blur" => Material::Blur,
                            "toggle" => match guard.config.theme.material {
                                Material::Blur => Material::Matte,
                                Material::Matte => Material::Blur,
                            },
                            _ => guard.config.theme.material,
                        };
                    }
                    if let Some(sc) = scheme {
                        guard.config.theme.scheme = sc.trim().to_ascii_lowercase();
                    }
                    if let Some(wall) = wallpaper {
                        guard.config.theme.wallpaper = if wall.trim().is_empty() {
                            None
                        } else {
                            Some(PathBuf::from(wall))
                        };
                    }
                    if let Some(gr) = grain {
                        let low = gr.trim().to_ascii_lowercase();
                        let parsed = match low.as_str() {
                            "eco" | "off" | "none" | "clean" => Some(0.0_f32),
                            "standard" | "default" | "std" => Some(0.032_f32),
                            "heavy" | "paper" => Some(0.060_f32),
                            other => {
                                if let Some(pct) = other.strip_suffix('%') {
                                    pct.trim().parse::<f32>().ok().map(|v| v / 100.0)
                                } else {
                                    other.parse::<f32>().ok()
                                }
                            }
                        };
                        if let Some(val) = parsed {
                            guard.config.theme.grain_opacity = val.clamp(0.0, 0.12);
                        }
                    }
                    if let Some(font) = display_font {
                        let preset = sigv_render::atlas::DisplayFontPreset::parse_id(&font);
                        guard.config.theme.display_font = preset.id().to_string();
                        guard.config.lock.font_preset = preset.id().to_string();
                    }
                    guard.sync_theme_and_wallpaper();
                    apply_external_wallpaper_if_needed(&guard.config);
                    let _ = guard.config.save_to_dir(&guard.config_dir);
                    guard.notify_ui(WakeSignal::Redraw);
                    CliResponse::Ok {
                        message: format!(
                            "theme updated (polarity={:?} material={:?} scheme={} grain={:.3} font={})",
                            guard.config.theme.polarity,
                            guard.config.theme.material,
                            guard.config.theme.scheme,
                            guard.config.theme.grain_opacity,
                            guard.config.theme.display_font
                        ),
                        metrics: None,
                        compositor: None,
                    }
                }
                CliRequest::SetBarEdge { edge } => {
                    let parsed = match edge.trim().to_ascii_lowercase().as_str() {
                        "top" => Some(BarEdge::Top),
                        "left" => Some(BarEdge::Left),
                        "bottom" => Some(BarEdge::Bottom),
                        _ => None,
                    };
                    if let Some(e) = parsed {
                        guard.config.bar.edge = e;
                        let _ = guard.config.save_to_dir(&guard.config_dir);
                        guard.notify_ui(WakeSignal::Redraw);
                        CliResponse::Ok {
                            message: format!("bar edge set to {e:?}"),
                            metrics: None,
                            compositor: None,
                        }
                    } else {
                        CliResponse::Error {
                            message: format!("invalid bar edge '{edge}' (expected bottom|top|left)"),
                        }
                    }
                }
                CliRequest::SetBarForm { form } => {
                    let parsed = match form.trim().to_ascii_lowercase().as_str() {
                        "rail" | "a" | "form-a" => Some(BarForm::Rail),
                        "tri-island" | "tri" | "b" | "form-b" => Some(BarForm::TriIsland),
                        "toggle" => Some(match guard.config.bar.form {
                            BarForm::Rail => BarForm::TriIsland,
                            BarForm::TriIsland => BarForm::Rail,
                        }),
                        _ => None,
                    };
                    if let Some(f) = parsed {
                        guard.config.bar.form = f;
                        let _ = guard.config.save_to_dir(&guard.config_dir);
                        guard.notify_ui(WakeSignal::Redraw);
                        CliResponse::Ok {
                            message: format!("bar form set to {f:?}"),
                            metrics: None,
                            compositor: None,
                        }
                    } else {
                        CliResponse::Error {
                            message: format!(
                                "invalid bar form '{form}' (expected rail|tri-island|toggle)"
                            ),
                        }
                    }
                }
                CliRequest::SetBarBridge { value } => {
                    let parsed = match value.trim().to_ascii_lowercase().as_str() {
                        "on" | "true" | "1" => Some(true),
                        "off" | "false" | "0" => Some(false),
                        "toggle" => Some(!guard.config.bar.tri_bridge),
                        _ => None,
                    };
                    if let Some(en) = parsed {
                        guard.config.bar.tri_bridge = en;
                        let _ = guard.config.save_to_dir(&guard.config_dir);
                        guard.notify_ui(WakeSignal::Redraw);
                        CliResponse::Ok {
                            message: format!("bar tri_bridge set to {en}"),
                            metrics: None,
                            compositor: None,
                        }
                    } else {
                        CliResponse::Error {
                            message: format!(
                                "invalid bar bridge '{value}' (expected on|off|toggle)"
                            ),
                        }
                    }
                }
                CliRequest::SetWidgetStyle { style } => {
                    let parsed = match style.trim().to_ascii_lowercase().as_str() {
                        "wireframe" | "wire" => Some(WidgetStyle::Wireframe),
                        "frosted" | "blur" => Some(WidgetStyle::Frosted),
                        "matte" | "solid" => Some(WidgetStyle::Matte),
                        "toggle" | "cycle" => Some(match guard.config.widgets.style {
                            WidgetStyle::Wireframe => WidgetStyle::Frosted,
                            WidgetStyle::Frosted => WidgetStyle::Matte,
                            WidgetStyle::Matte => WidgetStyle::Wireframe,
                        }),
                        _ => None,
                    };
                    if let Some(st) = parsed {
                        guard.config.widgets.style = st;
                        let _ = guard.config.save_to_dir(&guard.config_dir);
                        guard.notify_ui(WakeSignal::Redraw);
                        CliResponse::Ok {
                            message: format!("widget style set to {st:?}"),
                            metrics: None,
                            compositor: None,
                        }
                    } else {
                        CliResponse::Error {
                            message: format!(
                                "invalid widget style '{style}' (expected wireframe|frosted|matte|toggle)"
                            ),
                        }
                    }
                }
                CliRequest::Lock => {
                    guard.trigger_lock(Instant::now());
                    guard.notify_ui(WakeSignal::Redraw);
                    CliResponse::Ok {
                        message: "locked session via sigv-lock".into(),
                        metrics: Some(guard.metrics()),
                        compositor: None,
                    }
                }
                CliRequest::ShowOsd { kind, value, muted } => {
                    let osd_kind = if kind.eq_ignore_ascii_case("brightness")
                        || kind.eq_ignore_ascii_case("bri")
                    {
                        OsdKind::Brightness
                    } else {
                        OsdKind::Volume
                    };
                    let motion = guard.motion_spec();
                    let dismiss_ms = guard.config.controls.osd_auto_dismiss_ms;
                    let osd_value = match osd_kind {
                        OsdKind::Volume => value,
                        OsdKind::Brightness => {
                            let clamped = value.clamp(1, 100);
                            guard.control.brightness_pct = clamped;
                            clamped
                        }
                    };
                    if osd_kind == OsdKind::Volume {
                        guard.control.volume_pct = value.min(100);
                        guard.control.muted = muted;
                    }
                    guard.osd.show(
                        osd_kind,
                        osd_value,
                        muted,
                        dismiss_ms,
                        motion,
                        Instant::now(),
                    );
                    guard.sync_mapped_flags();
                    guard.notify_ui(WakeSignal::Redraw);
                    CliResponse::Ok {
                        message: format!("osd {:?} {}% (muted={})", osd_kind, osd_value, muted),
                        metrics: Some(guard.metrics()),
                        compositor: None,
                    }
                }
                CliRequest::AdjustOsd {
                    kind,
                    delta,
                    mute_toggle,
                } => {
                    let motion = guard.motion_spec();
                    let dismiss_ms = guard.config.controls.osd_auto_dismiss_ms;
                    let is_brightness = kind.eq_ignore_ascii_case("brightness")
                        || kind.eq_ignore_ascii_case("bri");
                    let (osd_kind, value, muted) = if is_brightness {
                        let current = sigv_sys::audio::read_backlight_pct()
                            .unwrap_or(guard.control.brightness_pct);
                        let target = (i64::from(current) + i64::from(delta)).clamp(1, 100) as u32;
                        guard.control.brightness_pct = target;
                        guard.sys_bus.send(SysCommand::SetBacklightPct(target));
                        (OsdKind::Brightness, target, false)
                    } else {
                        let (current, was_muted) = sigv_sys::audio::read_audio_volume().unwrap_or((
                            guard.control.volume_pct,
                            guard.control.muted,
                        ));
                        let (target, muted) = if mute_toggle {
                            let muted = !was_muted;
                            sigv_sys::audio::set_audio_muted(muted);
                            (current, muted)
                        } else {
                            let target =
                                (i64::from(current) + i64::from(delta)).clamp(0, 120) as u32;
                            sigv_sys::audio::set_audio_volume_pct(target);
                            if was_muted {
                                sigv_sys::audio::set_audio_muted(false);
                            }
                            (target, false)
                        };
                        guard.control.volume_pct = target.min(100);
                        guard.control.muted = muted;
                        (OsdKind::Volume, target, muted)
                    };
                    guard.osd.show(
                        osd_kind,
                        value,
                        muted,
                        dismiss_ms,
                        motion,
                        Instant::now(),
                    );
                    guard.sync_mapped_flags();
                    guard.notify_ui(WakeSignal::Redraw);
                    CliResponse::Ok {
                        message: format!("osd {:?} {}% (muted={})", osd_kind, value, muted),
                        metrics: Some(guard.metrics()),
                        compositor: None,
                    }
                }
                CliRequest::NotifySend {
                    app,
                    title,
                    body,
                    urgency,
                } => {
                    let urg = match urgency.trim().to_ascii_lowercase().as_str() {
                        "low" => NotifyUrgency::Low,
                        "critical" => NotifyUrgency::Critical,
                        _ => NotifyUrgency::Normal,
                    };
                    let id = guard.next_cli_notify_id.fetch_add(1, Ordering::Relaxed);
                    let dismiss_ms = guard.config.controls.notify_auto_dismiss_ms;
                    let max_vis = guard.config.controls.notify_max_visible;
                    let item = IncomingNotification {
                        id,
                        app_name: if app.trim().is_empty() {
                            "SIGV".into()
                        } else {
                            app
                        },
                        summary: title,
                        body,
                        urgency: urg,
                        actions: Vec::new(),
                        expire_timeout_ms: -1,
                    };
                    guard.inbox.archive_notification(item.clone());
                    if !guard.control.dnd_enabled || urg == NotifyUrgency::Critical {
                        guard.notify.push(item, dismiss_ms, max_vis, Instant::now());
                    }
                    guard.sync_mapped_flags();
                    guard.notify_ui(WakeSignal::Redraw);
                    CliResponse::Ok {
                        message: format!("notification #{id} queued"),
                        metrics: Some(guard.metrics()),
                        compositor: None,
                    }
                }
                CliRequest::NotifyClear => {
                    let cleared = guard.notify.clear_all_ids(Instant::now());
                    for id in cleared {
                        guard
                            .notify_emitter
                            .emit_closed(id, NotificationCloseReason::DismissedByUser);
                    }
                    guard.sync_mapped_flags();
                    guard.notify_ui(WakeSignal::Redraw);
                    CliResponse::Ok {
                        message: "notifications cleared".into(),
                        metrics: Some(guard.metrics()),
                        compositor: None,
                    }
                }
                CliRequest::SetHelperVisibility {
                    id,
                    visible,
                    occluded,
                } => match guard.send_helper_message(
                    &id,
                    &DaemonToHelper::Visibility {
                        id: id.clone(),
                        visible,
                        occluded,
                    },
                ) {
                    Ok(()) => CliResponse::Ok {
                        message: format!("visibility updated for {id}"),
                        metrics: None,
                        compositor: None,
                    },
                    Err(message) => CliResponse::Error { message },
                },
                CliRequest::HelperAction { id, action, arg } => match guard.send_helper_message(
                    &id,
                    &DaemonToHelper::Action {
                        id: id.clone(),
                        action: action.clone(),
                        arg,
                    },
                ) {
                    Ok(()) => CliResponse::Ok {
                        message: format!("sent action '{action}' to helper '{id}'"),
                        metrics: None,
                        compositor: None,
                    },
                    Err(message) => CliResponse::Error { message },
                },
                CliRequest::HelperList => CliResponse::Ok {
                    message: format!("{} helpers registered", guard.helpers.len()),
                    metrics: Some(guard.metrics()),
                    compositor: None,
                },
                CliRequest::RefreshHardware => {
                    guard.sys_bus.send(SysCommand::RefreshHardware);
                    CliResponse::Ok {
                        message: "hardware refresh queued".into(),
                        metrics: None,
                        compositor: None,
                    }
                }
                CliRequest::Reload => match SigvConfig::load_from_dir(&guard.config_dir) {
                    Ok(cfg) => {
                        guard.apply_reloaded_config(cfg, true);
                        guard.sys_bus.send(SysCommand::RefreshHardware);
                        guard.notify_ui(WakeSignal::Redraw);
                        CliResponse::Ok {
                            message: "config reloaded".into(),
                            metrics: None,
                            compositor: None,
                        }
                    }
                    Err(err) => CliResponse::Error {
                        message: err.to_string(),
                    },
                },
                CliRequest::Shutdown => {
                    guard.broadcast_shutdown();
                    guard.shutdown.store(true, Ordering::Relaxed);
                    guard.notify_ui(WakeSignal::Shutdown);
                    should_shutdown = true;
                    CliResponse::Ok {
                        message: "shutting down".into(),
                        metrics: Some(guard.metrics()),
                        compositor: None,
                    }
                }
            },
            Err(_) => CliResponse::Error {
                message: "daemon state lock poisoned".into(),
            },
        },
        Err(err) => CliResponse::Error {
            message: format!("invalid request: {err}"),
        },
    };

    if let Ok(encoded) = serde_json::to_string(&response) {
        let _ = writeln!(stream, "{encoded}");
        let _ = stream.flush();
    }
    should_shutdown
}

fn select_compositor_backend(
    mock_niri: bool,
    wake_cb: Option<Arc<dyn Fn() + Send + Sync>>,
) -> Box<dyn CompositorBackend> {
    if mock_niri {
        return Box::new(MockCompositorBackend::default());
    }
    match NiriBackend::connect_env_with_wake(wake_cb) {
        Ok(backend) => {
            eprintln!("[sigv-daemon] connected to live Niri IPC socket");
            Box::new(backend)
        }
        Err(err) => {
            eprintln!("[sigv-daemon] Niri IPC unavailable ({err}); falling back to mock-niri");
            Box::new(MockCompositorBackend::default())
        }
    }
}

fn main() {
    let args = Args::parse();
    let cfg_dir = args.config_dir.unwrap_or_else(config_dir);
    let rt_dir = args.runtime_dir.unwrap_or_else(runtime_dir);

    if let Err(err) = fs::create_dir_all(&rt_dir) {
        eprintln!(
            "[sigv-daemon] failed to create runtime dir {}: {err}",
            rt_dir.display()
        );
        std::process::exit(1);
    }

    let config = match SigvConfig::load_from_dir(&cfg_dir) {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("[sigv-daemon] config load error: {err} (falling back to defaults)");
            SigvConfig::default()
        }
    };
    let initial_tokens = resolve_tokens_cached(&config, None);

    let mut mapped_surfaces = BTreeSet::new();
    if args.only.is_empty() {
        mapped_surfaces.insert(SurfaceId::Bar.layer_namespace());
    } else {
        for item in &args.only {
            if let Some(surface) = SurfaceId::parse_name(item) {
                mapped_surfaces.insert(surface.layer_namespace());
            }
        }
    }

    let use_wayland = !args.headless && std::env::var("WAYLAND_DISPLAY").is_ok();
    if use_wayland {
        apply_external_wallpaper_if_needed(&config);
    }

    // Single-instance advisory lock prevents two daemon instances from racing on D-Bus,
    // Niri IPC, or unlinking each other's `cli.sock` / `widgets.sock` during rapid restarts.
    let lock_path = rt_dir.join("daemon.lock");
    let _daemon_lock_file = match fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
    {
        Ok(f) => {
            if let Err(err) = f.try_lock() {
                eprintln!(
                    "[sigv-daemon] another sigv-daemon instance already holds {} ({err}); exiting",
                    lock_path.display()
                );
                std::process::exit(1);
            }
            Some(f)
        }
        Err(err) => {
            eprintln!("[sigv-daemon] warning: could not open {}: {err}", lock_path.display());
            None
        }
    };

    let (wake_tx, wake_rx) = if use_wayland {
        let (tx, rx) = channel::channel::<WakeSignal>();
        (Some(tx), Some(rx))
    } else {
        (None, None)
    };

    let niri_wake_cb = wake_tx.as_ref().map(|tx| {
        let tx = tx.clone();
        Arc::new(move || {
            let _ = tx.send(WakeSignal::Redraw);
        }) as Arc<dyn Fn() + Send + Sync>
    });
    let compositor = select_compositor_backend(args.mock_niri, niri_wake_cb);

    let sys_wake_tx = wake_tx.clone();
    let sys_bus = spawn_system_bus(Arc::new(move || {
        if let Some(tx) = &sys_wake_tx {
            let _ = tx.send(WakeSignal::Redraw);
        }
    }));

    cleanup_sockets(&rt_dir);

    let cli_sock_path = rt_dir.join(CLI_SOCKET_NAME);
    let widgets_sock_path = rt_dir.join(WIDGETS_SOCKET_NAME);

    let cli_listener = UnixListener::bind(&cli_sock_path).unwrap_or_else(|err| {
        eprintln!("[sigv-daemon] bind {} failed: {err}", cli_sock_path.display());
        std::process::exit(1);
    });
    let widgets_listener = UnixListener::bind(&widgets_sock_path).unwrap_or_else(|err| {
        eprintln!(
            "[sigv-daemon] bind {} failed: {err}",
            widgets_sock_path.display()
        );
        std::process::exit(1);
    });

    let telemetry = Arc::new(RenderTelemetry::default());
    let shutdown = Arc::new(AtomicBool::new(false));
    let wallpaper_gen = Arc::new(AtomicU64::new(0));
    let mut launcher_controller = LauncherController::default();
    if let Some(tx) = wake_tx.as_ref() {
        let tx = tx.clone();
        launcher_controller.set_file_search_wake(Arc::new(move || {
            let _ = tx.send(WakeSignal::Redraw);
        }));
    }

    let state = Arc::new(Mutex::new(DaemonState {
        config_dir: cfg_dir.clone(),
        runtime_dir: rt_dir.clone(),
        config,
        cached_extraction: None,
        tokens: initial_tokens,
        theme_epoch: 1,
        ready_wallpapers: BTreeMap::new(),
        backdrop_rule_ok: false,
        primary_output_from_kdl: None,
        lock_wallpaper_rgba: None,
        wallpaper_viewports_phys: Vec::new(),
        wallpaper_gen: Arc::clone(&wallpaper_gen),
        wallpaper_tx: None,
        headless: !use_wayland,
        compositor,
        sys_bus,
        telemetry: Arc::clone(&telemetry),
        mapped_surfaces,
        w4_motion: W4MotionState::default(),
        w4_motion_by_output: BTreeMap::new(),
        active_bar_output: None,
        osd: OsdController::default(),
        notify: NotifyController::default(),
        notify_emitter: NotificationEmitter::default(),
        launcher: launcher_controller,
        dashboard: DashboardController::default(),
        lock: LockController::default(),
        username: resolve_real_username(),
        control: ControlController::default(),
        nightlight: NightLightController::default(),
        media: MediaController::default(),
        tray: TrayController::default(),
        bar_scale: 1.0,
        inbox: InboxController::default(),
        widgets: WidgetHostController::default(),
        eww_bridge: EwwBridge::default(),
        supervisor: None,
        last_inbox_visible: false,
        last_ws_occluded: None,
        last_notified_net: None,
        last_notified_bt: None,
        last_notified_power_profile: None,
        last_lid_closed: None,
        last_on_battery: None,
        last_sleep_prepare_seq: 0,
        pending_sleep_release: false,
        lock_frame_committed: false,
        last_resume_seq: 0,
        pending_media_suspend: false,
        media_defer: MediaDeferTracker::default(),
        audio_live: sigv_sys::isolation::HardwarePolicy::from_env()
            .is_live(sigv_sys::isolation::LiveDomain::Audio),
        power_live: sigv_sys::isolation::HardwarePolicy::from_env()
            .is_live(sigv_sys::isolation::LiveDomain::Power),
        next_media_sync_at: None,
        lock_suspend_at: None,
        next_cli_notify_id: AtomicU32::new(1),
        helpers: BTreeMap::new(),
        shutdown: Arc::clone(&shutdown),
        wake_tx,
    }));

    let wp_tx = spawn_wallpaper_worker(Arc::clone(&state), Arc::clone(&wallpaper_gen));
    if let Ok(mut guard) = state.lock() {
        guard.wallpaper_tx = Some(wp_tx);
        let art_wake_tx = guard.wake_tx.clone();
        guard.media.enable_async_art(Arc::new(move || {
            if let Some(tx) = &art_wake_tx {
                let _ = tx.send(WakeSignal::Redraw);
            }
        }));
        guard.sync_theme_and_wallpaper();
        guard.sync_power_inhibitors();
    }

    // Serve live org.freedesktop.Notifications D-Bus daemon (zero-poll async-io reactor)
    let notify_state = Arc::clone(&state);
    let notify_emitter = spawn_notification_daemon(Arc::new(move |ev| {
        if let Ok(mut guard) = notify_state.lock() {
            let now = Instant::now();
            match ev {
                NotificationBusEvent::Received(item) => {
                    let dismiss = guard.config.controls.notify_auto_dismiss_ms;
                    let max_vis = guard.config.controls.notify_max_visible;
                    let is_crit = item.urgency == NotifyUrgency::Critical;
                    guard.inbox.archive_notification(item.clone());
                    if !guard.control.dnd_enabled || is_crit {
                        let evicted = guard.notify.push(item, dismiss, max_vis, now);
                        for ev_id in evicted {
                            guard
                                .notify_emitter
                                .emit_closed(ev_id, NotificationCloseReason::Undefined);
                        }
                    }
                }
                NotificationBusEvent::Closed(id) => {
                    // `CloseNotification` already emitted `NotificationClosed(id, 3)` on D-Bus.
                    guard.notify.dismiss(id, now);
                }
            }
            guard.sync_mapped_flags();
            guard.notify_ui(WakeSignal::Redraw);
        }
    }));
    if let Ok(mut guard) = state.lock() {
        guard.notify_emitter = notify_emitter;
    }

    eprintln!(
        "[sigv-daemon] ready (wayland={}, config={}, runtime={})",
        use_wayland,
        cfg_dir.display(),
        rt_dir.display()
    );

    if let Ok(mut watcher) = ConfigWatcher::new(&cfg_dir) {
        let cfg_state = Arc::clone(&state);
        let watch_dir = cfg_dir.clone();
        let _ = thread::Builder::new()
            .name("sigv-config-watch".into())
            .spawn(move || {
                while let Ok(changed) = watcher.wait_for_toml_change() {
                    match SigvConfig::load_from_dir(&watch_dir) {
                        Ok(new_cfg) => {
                            if let Ok(mut guard) = cfg_state.lock()
                                && guard.apply_reloaded_config(new_cfg, false)
                            {
                                guard.notify_ui(WakeSignal::Redraw);
                                eprintln!("[sigv-daemon] hot-reloaded config ({changed:?})");
                            }
                        }
                        Err(err) => {
                            eprintln!(
                                "[sigv-daemon] ignored invalid hot-reload ({changed:?}): {err}"
                            );
                        }
                    }
                }
            });
    }

    let helper_state = Arc::clone(&state);
    thread::spawn(move || {
        for stream in widgets_listener.incoming().flatten() {
            let s = Arc::clone(&helper_state);
            thread::spawn(move || handle_helper_connection(stream, s));
        }
    });

    // Mount built-in corner-staggered desktop widgets and evaluate initial occlusion immediately.
    if let Ok(mut guard) = state.lock() {
        let now = Instant::now();
        let motion = guard.motion_spec();
        let cfg_clone = guard.config.clone();
        guard.control.sample_telemetry_now(now);
        let init_sys = guard.sys_bus.snapshot();
        let init_scale = guard.bar_scale;
        let init_dark = guard.config.theme.polarity == Polarity::Dark;
        let init_ink = guard.tokens.text_primary;
        guard
            .tray
            .sync_icons(&init_sys.tray_items, init_scale, init_dark, init_ink);
        guard.widgets.sync_from_config(&cfg_clone, motion, now);
        guard.sync_mapped_flags();
        guard.sync_helper_visibility();
    }

    // Launch supervised official & standalone Python helpers after widgets.sock is listening.
    if !args.no_helpers {
        let sup_state = Arc::clone(&state);
        let widgets_cfg = state
            .lock()
            .map(|g| g.config.widgets.clone())
            .unwrap_or_default();
        let on_circuit_open: supervisor::CircuitOpenCallback = Arc::new(move |hid, attempts| {
            if let Ok(mut guard) = sup_state.lock() {
                let id = guard.next_cli_notify_id.fetch_add(1, Ordering::Relaxed);
                let dismiss_ms = guard.config.controls.notify_auto_dismiss_ms;
                let max_vis = guard.config.controls.notify_max_visible;
                let item = IncomingNotification {
                    id,
                    app_name: "SIGV-SUPERVISOR".into(),
                    summary: format!("Helper Circuit Open: {hid}"),
                    body: format!("Crashed {attempts}x — auto-restart paused"),
                    urgency: NotifyUrgency::Critical,
                    actions: Vec::new(),
                    expire_timeout_ms: 8000,
                };
                guard.inbox.archive_notification(item.clone());
                guard.notify.push(item, dismiss_ms, max_vis, Instant::now());
                guard.sync_mapped_flags();
                guard.notify_ui(WakeSignal::Redraw);
            }
        });
        let sup = HelperSupervisor::start(&widgets_cfg, &rt_dir, &cfg_dir, on_circuit_open);
        if let Ok(mut guard) = state.lock() {
            guard.supervisor = Some(sup);
        }
    }

    if let Some(rx) = wake_rx {
        let cli_state = Arc::clone(&state);
        thread::spawn(move || {
            for stream in cli_listener.incoming().flatten() {
                if handle_cli_connection(stream, Arc::clone(&cli_state)) {
                    break;
                }
            }
        });

        let app = DaemonShellApp {
            state: Arc::clone(&state),
            dirty_overlays: Vec::new(),
        };
        if let Err(err) = run_wayland_shell(app, rx, telemetry) {
            eprintln!("[sigv-daemon] Wayland shell terminated with error: {err}");
        }
    } else {
        for stream in cli_listener.incoming().flatten() {
            if handle_cli_connection(stream, Arc::clone(&state)) {
                break;
            }
        }
    }

    // Ensure supervised Python helpers exit cleanly before removing runtime sockets.
    let mut sup_to_drop = None;
    if let Ok(mut guard) = state.lock() {
        guard.broadcast_shutdown();
        sup_to_drop = guard.supervisor.take();
    }
    if let Some(mut sup) = sup_to_drop {
        sup.shutdown();
    }
    if let Ok(guard) = state.lock() {
        cleanup_sockets(&guard.runtime_dir);
    }
    eprintln!("[sigv-daemon] exited cleanly");
}

#[cfg(test)]
mod v2_phase1_snapshots {
    use std::collections::BTreeSet;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use sigv_chroma::{ChromaPolarity, ChromaScheme, Rgba8, static_preset};
    use sigv_config::{BarForm, Material, Polarity, SigvConfig};
    use sigv_ipc::{CompositorSnapshot, WorkspaceInfo};
    use sigv_motion::MotionSpec;
    use sigv_render::atlas::FontRole;
    use sigv_render::gpu::GpuError;
    use sigv_render::layout::{Concept3Snap, SceneInteraction, WidgetId, col, row, text};
    use sigv_render::snapshot::{OffscreenRenderer, SnapshotError};
    use sigv_sys::notifications::{IncomingNotification, NotifyUrgency};
    use sigv_sys::{PlaybackStatus, SystemSnapshot, TrayItem};

    use crate::bar::{W4MotionState, build_sigv_bar};
    use crate::control::ControlController;
    use crate::inbox::InboxController;
    use crate::media::MediaController;
    use crate::notify::NotifyController;
    use crate::osd::{OsdController, OsdKind};
    use crate::tray::TrayController;

    fn sample_workspaces() -> Vec<WorkspaceInfo> {
        (1..=7)
            .map(|idx| WorkspaceInfo {
                id: u64::from(idx),
                idx,
                name: None,
                output: "eDP-1".into(),
                is_active: idx == 3,
                is_focused: idx == 3,
                window_count: if matches!(idx, 1 | 2 | 3 | 5 | 6) { 2 } else { 0 },
                active_window_id: None,
            })
            .collect()
    }

    #[test]
    fn renders_v2_phase1_floating_bars_and_aligned_popovers_pngs() {
        let mut renderer = match OffscreenRenderer::new() {
            Ok(r) => r,
            Err(SnapshotError::Gpu(GpuError::NoAdapter)) => {
                eprintln!("[sigv-daemon] skipping Phase 1 PNG snapshot test (no GPU adapter)");
                return;
            }
            Err(err) => panic!("unexpected OffscreenRenderer init error: {err}"),
        };

        let preset = static_preset(ChromaScheme::Obsidian);
        let alb_preset = static_preset(ChromaScheme::Industrial);
        let comp = CompositorSnapshot {
            backend_name: "niri".into(),
            workspaces: sample_workspaces(),
            windows: Vec::new(),
            focused_window_app_id: Some("zed".into()),
            focused_window_title: Some("crates/sigv-daemon/src/bar.rs".into()),
        };

        let mut sys_play = SystemSnapshot::default();
        sys_play.network.wifi_enabled = true;
        sys_play.network.label = "SIGV-5G".into();
        sys_play.bluetooth.powered = true;
        sys_play.bluetooth.alias = "WH-1000XM5".into();
        sys_play.battery.present = true;
        sys_play.battery.percentage = 88.0;
        sys_play.media.title = "AerAir — Boundless".into();
        sys_play.media.artist = "Motion Study · 2026".into();
        sys_play.media.album = "Kinetic Study".into();
        sys_play.media.status = PlaybackStatus::Playing;
        sys_play.media.length_us = 228_000_000;
        sys_play.media.position_us = 134_000_000;
        let mk_tray = |id: &str, label: &str, icon_name: Option<&str>, active: bool| TrayItem {
            id: id.into(),
            app_key: id.to_ascii_lowercase(),
            service: format!("org.sigv.mock.{id}"),
            object_path: "/StatusNotifierItem".into(),
            label: label.into(),
            icon_name: icon_name.map(str::to_string),
            icon_theme_path: None,
            icon_rgba: None,
            menu_path: None,
            active,
        };
        sys_play.tray_items = vec![
            mk_tray("fcitx5", "Fcitx5 IME", Some("fcitx"), true),
            mk_tray("nm", "NetworkManager", Some("network-wireless"), true),
            mk_tray("clash", "Clash Proxy", Some("network-vpn"), true),
            mk_tray("bt", "Bluetooth", Some("bluetooth"), false),
            mk_tray("shield", "WireGuard", Some("security-high"), true),
        ];

        let mut sys_idle = sys_play.clone();
        sys_idle.media.title.clear();
        sys_idle.media.artist.clear();
        sys_idle.media.status = PlaybackStatus::Stopped;

        let motion = MotionSpec::default();
        let w4 = W4MotionState::default();
        let now = Instant::now();
        let settled = now + Duration::from_millis(300);

        let mut bar_tray = TrayController::default();
        bar_tray.sync_icons(&sys_play.tray_items, 1.5, true, Rgba8::rgb(246, 248, 252));

        // 1. Floating Bar Showcase (Form A Rail, Form B Tri-Island Pure, Form B Bridge, Form B Idle)
        for (pol, cpol, bg, out_name) in [
            (Polarity::Dark, ChromaPolarity::Dark, Rgba8::rgb(16, 20, 28), "sigv-v2-phase1-bars-dark.png"),
            (Polarity::Light, ChromaPolarity::Light, Rgba8::rgb(218, 224, 232), "sigv-v2-phase1-bars-light.png"),
        ] {
            let tok = preset.for_polarity(cpol);
            let alb = alb_preset.for_polarity(cpol);
            let label_col = tok.text_muted;
            let bar_w = 1360.0_f32;

            let mk_cfg = |form: BarForm, bridge: bool| {
                let mut c = SigvConfig::default();
                c.theme.polarity = pol;
                c.theme.material = Material::Matte;
                c.bar.form = form;
                c.bar.tri_bridge = bridge;
                c.bar.pinned_tray_items = vec!["fcitx5".into(), "clash".into()];
                c
            };

            let mut mapped_ctrl = BTreeSet::new();
            mapped_ctrl.insert("sigv-control".to_string());
            let mut mapped_launcher = BTreeSet::new();
            mapped_launcher.insert("sigv-launcher".to_string());

            let sheet = col()
                .w(1400.0)
                .h(300.0)
                .p(20.0)
                .gap(16.0)
                .children([
                    col().gap(5.0).children([
                        text("01 // FORM A · UNIFIED FLOATING RAIL (DEFAULT · ACTIVE CONTROL BLADE)", FontRole::Mono, 10.0, label_col),
                        build_sigv_bar(&mk_cfg(BarForm::Rail, false), tok, alb, &comp, &sys_play, bar_tray.icon_map(), 68, false, &mapped_ctrl, &w4, motion, 2, bar_w, 38.0, settled),
                    ]),
                    col().gap(5.0).children([
                        text("02 // FORM B · TRI-ISLAND PURE FLOATING (PER-TRACK ALBUM CHROMA CENTER ISLAND)", FontRole::Mono, 10.0, label_col),
                        build_sigv_bar(&mk_cfg(BarForm::TriIsland, false), tok, alb, &comp, &sys_play, bar_tray.icon_map(), 68, false, &mapped_launcher, &w4, motion, 2, bar_w, 38.0, settled),
                    ]),
                    col().gap(5.0).children([
                        text("03 // FORM B · TRI-ISLAND WITH OPTIONAL 1PX --V-28 HAIRLINE BRIDGE", FontRole::Mono, 10.0, label_col),
                        build_sigv_bar(&mk_cfg(BarForm::TriIsland, true), tok, alb, &comp, &sys_play, bar_tray.icon_map(), 94, false, &BTreeSet::new(), &w4, motion, 0, bar_w, 38.0, settled),
                    ]),
                    col().gap(5.0).children([
                        text("04 // FORM B · MEDIA IDLE (CENTER ISLAND COMPLETELY UNMAPPED)", FontRole::Mono, 10.0, label_col),
                        build_sigv_bar(&mk_cfg(BarForm::TriIsland, false), tok, alb, &comp, &sys_idle, bar_tray.icon_map(), 68, true, &BTreeSet::new(), &w4, motion, 0, bar_w, 38.0, settled),
                    ]),
                ]);

            let hover_wid = WidgetId::StatusCluster;
            let inter = SceneInteraction {
                hovered: Some(&hover_wid),
                hover_t: 1.0,
                pressed: None,
                snap: None,
                accent: tok.sig_vivid,
                text_primary: tok.text_primary,
                on_vivid: tok.on_vivid,
                dark: pol == Polarity::Dark,
                zero_motion: false,
            };
            let out_path = PathBuf::from("/tmp").join(out_name);
            let (pw, ph) = renderer
                .render_element_to_png(sheet, 1400, 300, 1.5, bg, inter, &out_path)
                .expect("render bars png");
            assert_eq!((pw, ph), (2100, 450));
            assert!(out_path.exists());
        }

        // 2. Section 7 Aligned Popovers Showcase (Control + Media + Inbox + OSD + Tray + Notify)
        let mut ctrl = ControlController::default();
        ctrl.open(motion, now);
        ctrl.tick(motion, settled);

        let mut media = MediaController::default();
        media.open(motion, now);
        media.tick(&sys_play.media, motion, settled);

        let mut inbox = InboxController::default();
        inbox.open(motion, now);
        inbox.archive_notification(IncomingNotification {
            id: 1,
            app_name: "Niri".into(),
            summary: "SIGV v2 Phase 1 Aligned".into(),
            body: "Floating clearance 58px + 4px corner ticks + 3.2% grain".into(),
            urgency: NotifyUrgency::Normal,
            actions: Vec::new(),
            expire_timeout_ms: -1,
        });
        inbox.tick(motion, settled);

        let mut osd = OsdController::default();
        osd.show(OsdKind::Volume, 72, false, 1400, motion, now);
        osd.tick(motion, settled);

        let mut tray = TrayController::default();
        tray.sync_icons(&sys_play.tray_items, 1.5, true, Rgba8::rgb(246, 248, 252));
        tray.open(motion, now);
        tray.tick(motion, settled);

        let mut notify = NotifyController::default();
        notify.push(
            IncomingNotification {
                id: 10,
                app_name: "SIGV".into(),
                summary: "Phase 1 Visual Parity".into(),
                body: "Concept 03 + 3.2% mineral film grain active".into(),
                urgency: NotifyUrgency::Normal,
                actions: vec![("open".into(), "Inspect".into())],
                expire_timeout_ms: 5000,
            },
            5000,
            3,
            now,
        );
        notify.tick(motion, settled);

        for (pol, cpol, bg, out_name) in [
            (Polarity::Dark, ChromaPolarity::Dark, Rgba8::rgb(16, 20, 28), "sigv-v2-phase1-popovers-dark.png"),
            (Polarity::Light, ChromaPolarity::Light, Rgba8::rgb(218, 224, 232), "sigv-v2-phase1-popovers-light.png"),
        ] {
            let mut cfg = SigvConfig::default();
            cfg.theme.polarity = pol;
            cfg.theme.material = Material::Matte;
            cfg.bar.pinned_tray_items = vec!["fcitx5".into(), "clash".into()];
            let tok = preset.for_polarity(cpol);
            let alb = alb_preset.for_polarity(cpol);

            let right_stack = col().w(392.0).gap(14.0).children([
                osd.build_element(&cfg, tok, motion, 296.0, 48.0, settled),
                tray.build_element(&cfg, tok, &sys_play.tray_items, 178.0, 46.0),
                notify.build_element(&cfg, tok, motion, 344.0, 108.0, settled),
                inbox.build_element(&cfg, tok, motion, 392.0, 420.0, settled),
            ]);

            let grid = row()
                .w(1260.0)
                .h(680.0)
                .p(20.0)
                .gap(18.0)
                .children([
                    ctrl.build_element(&cfg, tok, &sys_play, 396.0, ctrl.computed_height(&cfg) as f32),
                    media.build_element(&cfg, alb, &sys_play.media, 388.0, 624.0, settled),
                    right_stack,
                ]);

            let press_wid = WidgetId::MediaTransport(1);
            let hover_wid = WidgetId::ControlToggle(0);
            let inter = SceneInteraction {
                hovered: Some(&hover_wid),
                hover_t: 1.0,
                pressed: Some(&press_wid),
                snap: Some(Concept3Snap {
                    widget: &press_wid,
                    snap_t: 0.75,
                    flash_t: 0.65,
                    held: true,
                }),
                accent: tok.sig_vivid,
                text_primary: tok.text_primary,
                on_vivid: tok.on_vivid,
                dark: pol == Polarity::Dark,
                zero_motion: false,
            };

            let out_path = PathBuf::from("/tmp").join(out_name);
            let (pw, ph) = renderer
                .render_element_to_png(grid, 1260, 680, 1.5, bg, inter, &out_path)
                .expect("render popovers png");
            assert_eq!((pw, ph), (1890, 1020));
            assert!(out_path.exists());
        }
    }
}

#[cfg(test)]
mod v2_phase2_snapshots {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use sigv_chroma::{ChromaPolarity, ChromaScheme, Rgba8, static_preset};
    use sigv_config::{Material, Polarity, SigvConfig};
    use sigv_ipc::{CompositorBackend, MockCompositorBackend};
    use sigv_motion::MotionSpec;
    use sigv_render::atlas::FontRole;
    use sigv_render::gpu::GpuError;
    use sigv_render::layout::{Concept3Snap, SceneInteraction, WidgetId, col, row, text};
    use sigv_render::snapshot::{OffscreenRenderer, SnapshotError};
    use sigv_sys::proc_metrics::TelemetrySnapshot;
    use sigv_sys::{PlaybackStatus, SystemSnapshot};

    use crate::dashboard::{DashboardContext, DashboardController};
    use crate::inbox::{AgendaEvent, WeatherData};
    use crate::launcher::{LauncherController, LauncherMode};

    fn synthetic_album_art(w: u32, h: u32) -> Arc<Vec<u8>> {
        let mut buf = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let fx = x as f32 / w as f32;
                let fy = y as f32 / h as f32;
                let diag = ((fx * 0.75 + fy * 0.55) * std::f32::consts::TAU).sin() * 0.5 + 0.5;
                let r = (24.0 + fx * 155.0 + diag * 38.0).clamp(0.0, 255.0) as u8;
                let g = (32.0 + fy * 112.0 + (1.0 - diag) * 44.0).clamp(0.0, 255.0) as u8;
                let b = (62.0 + (1.0 - fx) * 145.0 + diag * 32.0).clamp(0.0, 255.0) as u8;
                buf.extend_from_slice(&[r, g, b, 255]);
            }
        }
        Arc::new(buf)
    }

    #[test]
    fn renders_v2_phase2_launcher_and_dashboard_pngs() {
        let mut renderer = match OffscreenRenderer::new() {
            Ok(r) => r,
            Err(SnapshotError::Gpu(GpuError::NoAdapter)) => {
                eprintln!("[sigv-daemon] skipping Phase 2 PNG snapshot test (no GPU adapter)");
                return;
            }
            Err(err) => panic!("unexpected OffscreenRenderer init error: {err}"),
        };

        let preset = static_preset(ChromaScheme::Obsidian);
        let alb_preset = static_preset(ChromaScheme::Industrial);
        let comp = MockCompositorBackend::default().snapshot();
        let motion = MotionSpec::default();
        let now = Instant::now();
        let settled = now + Duration::from_millis(300);

        // 1. Launcher v2 2x2 Showcase (Apps Empty, Apps Filtered, Commands, Calculator)
        let mut lc_empty = LauncherController::default();
        lc_empty.set_scale(1.25, &comp);
        lc_empty.open(&comp, motion, now);
        lc_empty.tick(motion, settled);

        let mut lc_filter = LauncherController::default();
        lc_filter.set_scale(1.25, &comp);
        lc_filter.open(&comp, motion, now);
        lc_filter.set_test_state(LauncherMode::Apps, "zed", &comp);

        let mut lc_cmds = LauncherController::default();
        lc_cmds.open(&comp, motion, now);
        lc_cmds.set_test_state(LauncherMode::Commands, "", &comp);
        lc_cmds.select_test_index(6);

        let mut lc_calc_demo = LauncherController::default();
        lc_calc_demo.open(&comp, motion, now);
        lc_calc_demo.set_test_state(LauncherMode::Calculator, "", &comp);

        let mut lc_calc_active = LauncherController::default();
        lc_calc_active.open(&comp, motion, now);
        lc_calc_active.set_test_state(LauncherMode::Calculator, "1920 / 16 * 9", &comp);

        for (pol, cpol, bg, out_name) in [
            (
                Polarity::Dark,
                ChromaPolarity::Dark,
                Rgba8::rgb(14, 18, 25),
                "sigv-v2-phase2-launcher-dark.png",
            ),
            (
                Polarity::Light,
                ChromaPolarity::Light,
                Rgba8::rgb(218, 224, 232),
                "sigv-v2-phase2-launcher-light.png",
            ),
        ] {
            let mut cfg = SigvConfig::default();
            cfg.theme.polarity = pol;
            cfg.theme.material = Material::Matte;
            let tok = preset.for_polarity(cpol);
            let lbl = tok.text_muted;
            let lc_calc = if pol == Polarity::Dark {
                &lc_calc_demo
            } else {
                &lc_calc_active
            };

            let sheet = col()
                .w(1396.0)
                .h(956.0)
                .p(20.0)
                .gap(20.0)
                .children([
                    row().gap(24.0).children([
                        col().gap(6.0).children([
                            text(
                                "01 // APPS (/) EMPTY STATE · 4-COL PINS + CAPPED 3 NIRI ROWS + +5PX ECHO",
                                FontRole::Mono,
                                10.0,
                                lbl,
                            ),
                            lc_empty.build_element(&cfg, tok, motion, 666.0, 436.0, settled),
                        ]),
                        col().gap(6.0).children([
                            text(
                                "02 // APPS (/) FILTERED 'ZED' · 0MS STAGGER + FLUSH 2PX SIGNAL BLADE",
                                FontRole::Mono,
                                10.0,
                                lbl,
                            ),
                            lc_filter.build_element(&cfg, tok, motion, 666.0, 436.0, settled),
                        ]),
                    ]),
                    row().gap(24.0).children([
                        col().gap(6.0).children([
                            text(
                                "03 // COMMANDS (>) · NIRI IPC & SIGV V2 ACTIONS + KEYCAPS",
                                FontRole::Mono,
                                10.0,
                                lbl,
                            ),
                            lc_cmds.build_element(&cfg, tok, motion, 666.0, 436.0, settled),
                        ]),
                        col().gap(6.0).children([
                            text(
                                "04 // CALCULATOR (=) · 16X16 DOT GRID + 56PX EDITORIAL SERIF",
                                FontRole::Mono,
                                10.0,
                                lbl,
                            ),
                            lc_calc.build_element(&cfg, tok, motion, 666.0, 436.0, settled),
                        ]),
                    ]),
                ]);

            let hov_wid = if pol == Polarity::Dark {
                WidgetId::LauncherTab(1)
            } else {
                WidgetId::LauncherPin(1)
            };
            let press_copy = WidgetId::LauncherCalcCopy;
            let inter = SceneInteraction {
                hovered: Some(&hov_wid),
                hover_t: 1.0,
                pressed: Some(&press_copy),
                snap: Some(Concept3Snap {
                    widget: &press_copy,
                    snap_t: 0.75,
                    flash_t: 0.55,
                    held: true,
                }),
                accent: tok.sig_vivid,
                text_primary: tok.text_primary,
                on_vivid: tok.on_vivid,
                dark: pol == Polarity::Dark,
                zero_motion: false,
            };

            let out_path = PathBuf::from("/tmp").join(out_name);
            let (pw, ph) = renderer
                .render_element_to_png(sheet, 1396, 956, 1.25, bg, inter, &out_path)
                .expect("render launcher v2 png");
            assert!(pw > 1000 && ph > 800);
            assert!(out_path.exists());
        }

        // 2. Spatial Dashboard Showcase (Dark 1440x860, Light 1440x860, Compact 1280x800)
        let mut sys = SystemSnapshot::default();
        sys.network.wifi_enabled = true;
        sys.network.label = "Atlas 5G".into();
        sys.battery.present = true;
        sys.battery.percentage = 88.0;
        sys.media.title = "AerAir — Boundless".into();
        sys.media.artist = "Motion Study".into();
        sys.media.album = "2026".into();
        sys.media.status = PlaybackStatus::Playing;
        sys.media.length_us = 228_000_000;
        sys.media.position_us = 134_000_000;

        let telemetry = TelemetrySnapshot {
            cpu_pct: 22.0,
            cpu_history: vec![
                14.0, 18.0, 22.0, 19.0, 26.0, 31.0, 24.0, 18.0, 16.0, 20.0, 28.0, 35.0, 29.0,
                22.0, 18.0, 15.0, 19.0, 24.0, 21.0, 17.0, 16.0, 19.0, 24.0, 22.0,
            ],
            mem_used_gb: 7.1,
            mem_cached_gb: 3.4,
            mem_total_gb: 16.0,
            mem_used_pct: 44.4,
            mem_cached_pct: 21.2,
            load_avg_1m: 0.48,
        };

        let mut fft_levels = [0.0_f32; 32];
        let mut fft_peaks = [0.0_f32; 32];
        for i in 0..32 {
            let env = (1.0 - (i as f32) / 35.0).powf(0.65);
            let wave = 0.55 + 0.45 * ((i as f32) * 0.62 + 1.1).sin();
            fft_levels[i] = (env * wave * 0.92).clamp(0.12, 0.94);
            fft_peaks[i] = (fft_levels[i] + 0.08).min(0.96);
        }

        let agenda = vec![
            AgendaEvent {
                id: "1".into(),
                date: String::new(),
                time: "09:30".into(),
                title: "Niri IPC Vernier Audit".into(),
                accent: "muted".into(),
            },
            AgendaEvent {
                id: "2".into(),
                date: String::new(),
                time: "14:00".into(),
                title: "SIGV v2 Macro Surface Review".into(),
                accent: "vivid".into(),
            },
            AgendaEvent {
                id: "3".into(),
                date: String::new(),
                time: "19:00".into(),
                title: "wgpu Quad Pipeline Profiling".into(),
                accent: "muted".into(),
            },
        ];

        let art = synthetic_album_art(160, 160);
        let mut dash = DashboardController::default();
        dash.open(motion, now);
        dash.tick(motion, settled);
        dash.set_hovered_module(Some(1));

        for (pol, cpol, mat, w, h, bg, out_name) in [
            (
                Polarity::Dark,
                ChromaPolarity::Dark,
                Material::Blur,
                1440_u32,
                860_u32,
                Rgba8::rgb(26, 36, 52),
                "sigv-v2-phase2-dashboard-dark.png",
            ),
            (
                Polarity::Light,
                ChromaPolarity::Light,
                Material::Matte,
                1440_u32,
                860_u32,
                Rgba8::rgb(220, 226, 234),
                "sigv-v2-phase2-dashboard-light.png",
            ),
            (
                Polarity::Dark,
                ChromaPolarity::Dark,
                Material::Matte,
                1280_u32,
                800_u32,
                Rgba8::rgb(14, 18, 25),
                "sigv-v2-phase2-dashboard-1280.png",
            ),
        ] {
            let mut cfg = SigvConfig::default();
            cfg.theme.polarity = pol;
            cfg.theme.material = mat;
            let tok = preset.for_polarity(cpol);
            let alb = alb_preset.for_polarity(cpol);

            let ctx = DashboardContext {
                config: &cfg,
                tokens: tok,
                album_tokens: alb,
                album_art: Some(("test-dash-art".into(), 160, 160, Arc::clone(&art))),
                fft_levels,
                fft_peaks,
                seek_frac: 0.62,
                comp: &comp,
                sys: &sys,
                telemetry: &telemetry,
                weather: WeatherData::default(),
                agenda: &agenda,
                dnd_enabled: false,
                performance_mode: false,
                unread_count: 2,
            };

            let el = dash.build_element(&ctx, w as f32, h as f32);
            let hov_ws = WidgetId::DashboardWorkspace(2);
            let press_play = WidgetId::MediaTransport(1);
            let inter = SceneInteraction {
                hovered: Some(&hov_ws),
                hover_t: 1.0,
                pressed: Some(&press_play),
                snap: Some(Concept3Snap {
                    widget: &press_play,
                    snap_t: 0.80,
                    flash_t: 0.55,
                    held: true,
                }),
                accent: tok.sig_vivid,
                text_primary: tok.text_primary,
                on_vivid: tok.on_vivid,
                dark: pol == Polarity::Dark,
                zero_motion: false,
            };

            let out_path = PathBuf::from("/tmp").join(out_name);
            let (pw, ph) = renderer
                .render_element_to_png(el, w, h, 1.25, bg, inter, &out_path)
                .expect("render dashboard png");
            assert!(pw >= w && ph >= h);
            assert!(out_path.exists());
        }
    }

    #[test]
    fn fractional_scale_120_and_125_audit_renders_and_validates_all_surfaces() {
        use std::collections::BTreeSet;

        use sigv_config::BarForm;
        use sigv_render::atlas::TextAndAtlasEngine;
        use sigv_render::layout::{PaintCmd, compute_scene};
        use sigv_sys::TrayItem;
        use sigv_sys::notifications::{IncomingNotification, NotifyUrgency};

        use crate::bar::{W4MotionState, build_sigv_bar};
        use crate::control::ControlController;
        use crate::inbox::InboxController;
        use crate::media::MediaController;
        use crate::notify::NotifyController;
        use crate::osd::{OsdController, OsdKind};
        use crate::tray::TrayController;

        // 1. Verify ShapeCacheKey isolates colliding `font_size * scale` pairs (10@1.2 == 12@1.0, 12@1.25 == 15@1.0).
        let mut text_engine = TextAndAtlasEngine::new();
        let (w_12_at_10, _, _) = text_engine.shape_text("SIGV // DASHBOARD", FontRole::Mono, 12.0, 15.0, None, 1.0);
        let (w_10_at_12, _, _) = text_engine.shape_text("SIGV // DASHBOARD", FontRole::Mono, 10.0, 12.5, None, 1.2);
        assert!(
            w_10_at_12 < w_12_at_10,
            "10pt@1.2 logical width ({w_10_at_12}) must be smaller than 12pt@1.0 ({w_12_at_10})"
        );
        let (w_15_at_10, _, _) = text_engine.shape_text("COMMANDS", FontRole::Mono, 15.0, 18.0, None, 1.0);
        let (w_12_at_125, _, _) = text_engine.shape_text("COMMANDS", FontRole::Mono, 12.0, 14.4, None, 1.25);
        assert!(
            w_12_at_125 < w_15_at_10,
            "12pt@1.25 logical width ({w_12_at_125}) must be smaller than 15pt@1.0 ({w_15_at_10})"
        );

        let mut renderer = match OffscreenRenderer::new() {
            Ok(r) => r,
            Err(SnapshotError::Gpu(GpuError::NoAdapter)) => {
                eprintln!("[sigv-daemon] skipping 1.2/1.25 scale PNG audit (no GPU adapter)");
                return;
            }
            Err(err) => panic!("unexpected OffscreenRenderer init error: {err}"),
        };

        let preset = static_preset(ChromaScheme::Obsidian);
        let alb_preset = static_preset(ChromaScheme::Industrial);
        let tok = preset.for_polarity(ChromaPolarity::Dark);
        let alb = alb_preset.for_polarity(ChromaPolarity::Dark);
        let comp = MockCompositorBackend::default().snapshot();
        let motion = MotionSpec::default();
        let now = Instant::now();
        let settled = now + Duration::from_millis(300);

        let mut sys = SystemSnapshot::default();
        sys.network.wifi_enabled = true;
        sys.network.label = "SIGV-5G · 866M".into();
        sys.bluetooth.powered = true;
        sys.bluetooth.alias = "WH-1000XM5".into();
        sys.battery.present = true;
        sys.battery.percentage = 84.0;
        sys.media.title = "Aruarian Dance".into();
        sys.media.artist = "Nujabes".into();
        sys.media.album = "Samurai Champloo Music Record: Departure".into();
        sys.media.status = PlaybackStatus::Playing;
        sys.media.length_us = 250_000_000;
        sys.media.position_us = 42_000_000;
        let mock_cover = PathBuf::from("/tmp/sigv-mock-album-0.png");
        if mock_cover.exists() {
            sys.media.art_url = Some(format!("file://{}", mock_cover.display()));
        }
        let mk_tray = |id: &str, label: &str, icon_name: Option<&str>, active: bool| TrayItem {
            id: id.into(),
            app_key: id.to_ascii_lowercase(),
            service: format!("org.sigv.mock.{id}"),
            object_path: "/StatusNotifierItem".into(),
            label: label.into(),
            icon_name: icon_name.map(str::to_string),
            icon_theme_path: None,
            icon_rgba: None,
            menu_path: None,
            active,
        };
        sys.tray_items = vec![
            mk_tray("fcitx5", "Fcitx5", Some("fcitx"), true),
            mk_tray("nm", "Network", Some("network-wireless"), true),
            mk_tray("clash", "Proxy", Some("network-vpn"), true),
            mk_tray("bt", "BT", Some("bluetooth"), false),
        ];

        let mut media = MediaController::default();
        media.sync_album_art(&sys.media);
        media.open(motion, now);
        media.tick(&sys.media, motion, settled);

        let mut ctrl = ControlController::default();
        ctrl.open(motion, now);
        ctrl.tick(motion, settled);

        let mut inbox = InboxController::default();
        inbox.open(motion, now);
        inbox.archive_notification(IncomingNotification {
            id: 1,
            app_name: "Niri".into(),
            summary: "Fractional Scale Check".into(),
            body: "Verified under 1.2x (144/120) and 1.25x (150/120)".into(),
            urgency: NotifyUrgency::Normal,
            actions: Vec::new(),
            expire_timeout_ms: -1,
        });
        inbox.tick(motion, settled);

        let mut osd = OsdController::default();
        osd.show(OsdKind::Volume, 68, false, 1400, motion, now);
        osd.tick(motion, settled);

        let mut tray = TrayController::default();
        tray.sync_icons(&sys.tray_items, 1.25, true, Rgba8::rgb(246, 248, 252));
        tray.open(motion, now);
        tray.tick(motion, settled);

        let mut notify = NotifyController::default();
        notify.push(
            IncomingNotification {
                id: 2,
                app_name: "SIGV".into(),
                summary: "1.2x / 1.25x Fractional Audit".into(),
                body: "Edge-snapping & 1px hairlines verified".into(),
                urgency: NotifyUrgency::Normal,
                actions: vec![("open".into(), "Open".into())],
                expire_timeout_ms: 5000,
            },
            5000,
            3,
            now,
        );
        notify.tick(motion, settled);

        let mut lc_empty = LauncherController::default();
        lc_empty.open(&comp, motion, now);
        lc_empty.tick(motion, settled);
        let mut lc_cmds = LauncherController::default();
        lc_cmds.open(&comp, motion, now);
        lc_cmds.set_test_state(LauncherMode::Commands, "", &comp);
        lc_cmds.select_test_index(6);
        let mut lc_calc_demo = LauncherController::default();
        lc_calc_demo.open(&comp, motion, now);
        lc_calc_demo.set_test_state(LauncherMode::Calculator, "", &comp);
        let mut lc_calc_act = LauncherController::default();
        lc_calc_act.open(&comp, motion, now);
        lc_calc_act.set_test_state(LauncherMode::Calculator, "1920 / 16 * 9", &comp);

        let telemetry = TelemetrySnapshot {
            cpu_pct: 18.0,
            cpu_history: vec![
                12.0, 15.0, 18.0, 22.0, 28.0, 24.0, 19.0, 16.0, 14.0, 21.0, 26.0, 31.0, 25.0,
                18.0, 14.0, 16.0, 20.0, 22.0, 19.0, 15.0, 17.0, 21.0, 24.0, 18.0,
            ],
            mem_used_gb: 11.4,
            mem_cached_gb: 8.2,
            mem_total_gb: 31.1,
            mem_used_pct: 36.7,
            mem_cached_pct: 26.4,
            load_avg_1m: 0.92,
        };
        let agenda = vec![
            AgendaEvent {
                id: "1".into(),
                date: String::new(),
                time: "14:00".into(),
                title: "Fractional Scaling Review".into(),
                accent: "vivid".into(),
            },
            AgendaEvent {
                id: "2".into(),
                date: String::new(),
                time: "17:30".into(),
                title: "Phase 3 Widget & Lock Prep".into(),
                accent: "muted".into(),
            },
        ];
        let mut fft_levels = [0.0_f32; 32];
        let mut fft_peaks = [0.0_f32; 32];
        for i in 0..32 {
            fft_levels[i] = (0.18 + 0.65 * ((i as f32) * 0.45 + 0.4).sin().abs()).min(0.92);
            fft_peaks[i] = (fft_levels[i] + 0.08).min(0.96);
        }
        let mut dash = DashboardController::default();
        dash.open(motion, now);
        dash.tick(motion, settled);
        dash.set_hovered_module(Some(1));
        let w4 = W4MotionState::default();
        let bg = Rgba8::rgb(14, 18, 25);

        for (tag, frac_120, screen_w, screen_h) in [
            ("120", 144_u32, 1600_u32, 900_u32),  // 1920x1080 @ 1.2x
            ("125", 150_u32, 1536_u32, 864_u32),  // 1920x1080 @ 1.25x
        ] {
            let scale = frac_120 as f32 / 120.0;
            let mut cfg = SigvConfig::default();
            cfg.theme.polarity = Polarity::Dark;
            cfg.theme.material = Material::Matte;

            // Geometric invariant A: sigv-media album cover is strictly 1:1 square in physical pixels.
            let media_el = media.build_element(&cfg, tok, &sys.media, 388.0, 624.0, settled);
            let media_scene = compute_scene(media_el, Some(388.0), Some(624.0), scale, None, &mut text_engine);
            let cover_rects: Vec<_> = media_scene
                .commands
                .iter()
                .filter_map(|c| match c {
                    PaintCmd::RgbaImage { rect, key, .. } if key.starts_with("album:") => Some(*rect),
                    _ => None,
                })
                .collect();
            for r in &cover_rects {
                assert_eq!(
                    r.w, r.h,
                    "sigv-media cover must be strictly square at scale {scale}: got {}x{}",
                    r.w, r.h
                );
            }

            // Geometric invariant B: sigv-launcher +5px ghost wireframe stays inside physical swapchain,
            // and app icons rasterize natively at exact 1:1 target physical pixels (`26` @ 1.2x, `28` @ 1.25x).
            lc_empty.set_scale(scale, &comp);
            let expected_icon_px = (22.0 * scale).round() as u32;
            let lc_el = lc_empty.build_element(&cfg, tok, motion, 666.0, 436.0, settled);
            let lc_scene = compute_scene(lc_el, Some(666.0), Some(436.0), scale, None, &mut text_engine);
            let lc_pw = (666.0 * scale).round() as i32;
            let lc_ph = (436.0 * scale).round() as i32;
            for cmd in &lc_scene.commands {
                match cmd {
                    PaintCmd::SolidQuad { rect, .. } => {
                        assert!(
                            rect.x >= 0 && rect.y >= 0 && rect.x + rect.w <= lc_pw && rect.y + rect.h <= lc_ph,
                            "launcher quad out of bounds at scale {scale}: {:?} vs {}x{}",
                            rect,
                            lc_pw,
                            lc_ph
                        );
                    }
                    PaintCmd::RgbaImage { width, height, key, .. } if key.starts_with("app-icon:") => {
                        assert_eq!(
                            (*width, *height),
                            (expected_icon_px, expected_icon_px),
                            "launcher app icon must rasterize at exact physical {expected_icon_px}px for scale {scale}"
                        );
                    }
                    _ => {}
                }
            }

            let inter = SceneInteraction {
                hovered: None,
                hover_t: 0.0,
                pressed: None,
                snap: None,
                accent: tok.sig_vivid,
                text_primary: tok.text_primary,
                on_vivid: tok.on_vivid,
                dark: true,
                zero_motion: false,
            };

            // Snapshot 1: Floating Bars (Form A + Form B Pure + Form B Bridge) at exact 1080p logical width
            let bar_w = (screen_w - 28) as f32;
            let mut cfg_b = cfg.clone();
            cfg_b.bar.form = BarForm::TriIsland;
            let mut cfg_b_br = cfg_b.clone();
            cfg_b_br.bar.tri_bridge = true;
            let mut mapped_ctrl = BTreeSet::new();
            mapped_ctrl.insert("sigv-control".to_string());
            tray.sync_icons(&sys.tray_items, scale, true, Rgba8::rgb(246, 248, 252));
            let bars_sheet = col()
                .w(bar_w + 32.0)
                .h(190.0)
                .p(16.0)
                .gap(16.0)
                .children([
                    build_sigv_bar(&cfg, tok, alb, &comp, &sys, tray.icon_map(), 68, false, &mapped_ctrl, &w4, motion, 2, bar_w, 38.0, settled),
                    build_sigv_bar(&cfg_b, tok, alb, &comp, &sys, tray.icon_map(), 68, false, &BTreeSet::new(), &w4, motion, 2, bar_w, 38.0, settled),
                    build_sigv_bar(&cfg_b_br, tok, alb, &comp, &sys, tray.icon_map(), 68, false, &BTreeSet::new(), &w4, motion, 0, bar_w, 38.0, settled),
                ]);
            renderer
                .render_element_to_png(
                    bars_sheet,
                    screen_w - 28 + 32,
                    190,
                    scale,
                    bg,
                    inter,
                    &PathBuf::from(format!("/tmp/sigv-scale-{tag}-bars.png")),
                )
                .expect("render scale bars");

            // Snapshot 2: Launcher 2x2 (Apps Empty, Commands Scrolled, Calc Demo Gray, Calc Active Vivid)
            let launcher_sheet = col()
                .w(1380.0)
                .h(920.0)
                .p(16.0)
                .gap(16.0)
                .children([
                    row().gap(16.0).children([
                        lc_empty.build_element(&cfg, tok, motion, 666.0, 436.0, settled),
                        lc_cmds.build_element(&cfg, tok, motion, 666.0, 436.0, settled),
                    ]),
                    row().gap(16.0).children([
                        lc_calc_demo.build_element(&cfg, tok, motion, 666.0, 436.0, settled),
                        lc_calc_act.build_element(&cfg, tok, motion, 666.0, 436.0, settled),
                    ]),
                ]);
            renderer
                .render_element_to_png(
                    launcher_sheet,
                    1380,
                    920,
                    scale,
                    bg,
                    inter,
                    &PathBuf::from(format!("/tmp/sigv-scale-{tag}-launcher.png")),
                )
                .expect("render scale launcher");

            // Snapshot 3: Full-Screen Spatial Dashboard at exact 1920x1080 physical (1600x900@1.2 / 1536x864@1.25)
            let dash_ctx = DashboardContext {
                config: &cfg,
                tokens: tok,
                album_tokens: media.album_tokens(Polarity::Dark, alb),
                album_art: media
                    .album_art_rgba()
                    .or_else(|| Some(("syn-sq".into(), 160, 160, synthetic_album_art(160, 160)))),
                fft_levels,
                fft_peaks,
                seek_frac: 0.42,
                comp: &comp,
                sys: &sys,
                telemetry: &telemetry,
                weather: WeatherData::default(),
                agenda: &agenda,
                dnd_enabled: false,
                performance_mode: false,
                unread_count: 2,
            };
            let (dpw, dph) = renderer
                .render_element_to_png(
                    dash.build_element(&dash_ctx, screen_w as f32, screen_h as f32),
                    screen_w,
                    screen_h,
                    scale,
                    bg,
                    inter,
                    &PathBuf::from(format!("/tmp/sigv-scale-{tag}-dashboard.png")),
                )
                .expect("render scale dashboard");
            assert_eq!((dpw, dph), (1920, 1080));

            // Snapshot 4: All 6 Popovers (with real 388x388 square sigv-media cover)
            let right_stack = col().w(392.0).gap(14.0).children([
                osd.build_element(&cfg, tok, motion, 296.0, 48.0, settled),
                tray.build_element(&cfg, tok, &sys.tray_items, 200.0, 46.0),
                notify.build_element(&cfg, tok, motion, 344.0, 108.0, settled),
                inbox.build_element(&cfg, tok, motion, 392.0, 420.0, settled),
            ]);
            let pop_sheet = row()
                .w(1252.0)
                .h(688.0)
                .p(16.0)
                .gap(16.0)
                .children([
                    ctrl.build_element(&cfg, tok, &sys, 396.0, ctrl.computed_height(&cfg) as f32),
                    media.build_element(&cfg, tok, &sys.media, 388.0, 624.0, settled),
                    right_stack,
                ]);
            renderer
                .render_element_to_png(
                    pop_sheet,
                    1252,
                    688,
                    scale,
                    bg,
                    inter,
                    &PathBuf::from(format!("/tmp/sigv-scale-{tag}-popovers.png")),
                )
                .expect("render scale popovers");
        }
    }
}

#[cfg(test)]
mod v2_phase3_snapshots {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use sigv_chroma::{ChromaPolarity, ChromaScheme, Rgba8, static_preset};
    use sigv_config::{Polarity, SigvConfig, WidgetStyle};
    use sigv_motion::MotionSpec;
    use sigv_render::atlas::FontRole;
    use sigv_render::gpu::GpuError;
    use sigv_render::layout::{SceneInteraction, col, row, text};
    use sigv_render::snapshot::{OffscreenRenderer, SnapshotError};
    use sigv_render::wayland::{Keysym, ShellKeyEvent};
    use sigv_sys::proc_metrics::TelemetrySnapshot;
    use sigv_sys::{PlaybackStatus, SystemSnapshot};

    use crate::inbox::{AgendaEvent, WeatherData};
    use crate::lock::{LockController, LockRenderContext};
    use crate::widgets::{WidgetHostController, WidgetRenderContext};

    fn synth_gradient_backdrop(w: u32, h: u32, bright: bool) -> Arc<Vec<u8>> {
        let mut buf = vec![0_u8; (w * h * 4) as usize];
        for y in 0..h {
            let fy = y as f32 / h.max(1) as f32;
            for x in 0..w {
                let fx = x as f32 / w.max(1) as f32;
                let (r, g, b) = if bright {
                    (
                        (212.0 + 36.0 * (1.0 - fy) + 6.0 * fx).min(252.0) as u8,
                        (222.0 + 28.0 * (1.0 - fy)).min(252.0) as u8,
                        (236.0 + 16.0 * fy).min(254.0) as u8,
                    )
                } else {
                    (
                        (14.0 + 170.0 * (fy * fy * fy) + 18.0 * fx).min(235.0) as u8,
                        (22.0 + 78.0 * (fy * fy) + 12.0 * (1.0 - fx)).min(180.0) as u8,
                        (44.0 + 48.0 * (1.0 - fy)).min(150.0) as u8,
                    )
                };
                let idx = ((y * w + x) * 4) as usize;
                buf[idx] = r;
                buf[idx + 1] = g;
                buf[idx + 2] = b;
                buf[idx + 3] = 255;
            }
        }
        Arc::new(buf)
    }

    fn synth_album_cover(dim: u32) -> Arc<Vec<u8>> {
        let mut buf = vec![0_u8; (dim * dim * 4) as usize];
        for y in 0..dim {
            let fy = y as f32 / dim.max(1) as f32;
            for x in 0..dim {
                let fx = x as f32 / dim.max(1) as f32;
                let dx = fx - 0.52;
                let dy = fy - 0.48;
                let dist = (dx * dx + dy * dy).sqrt();
                let ring = ((dist - 0.28).abs() < 0.03) || ((dist - 0.40).abs() < 0.02);
                let idx = ((y * dim + x) * 4) as usize;
                if ring {
                    buf[idx] = 242;
                    buf[idx + 1] = 152;
                    buf[idx + 2] = 64;
                } else {
                    buf[idx] = (24.0 + 180.0 * (1.0 - dist).max(0.0)).min(235.0) as u8;
                    buf[idx + 1] = (40.0 + 88.0 * fx).min(180.0) as u8;
                    buf[idx + 2] = (54.0 + 62.0 * (1.0 - fy)).min(160.0) as u8;
                }
                buf[idx + 3] = 255;
            }
        }
        Arc::new(buf)
    }

    #[test]
    fn renders_light_lock_veil_audit_png() {
        let mut renderer = match OffscreenRenderer::new() {
            Ok(r) => r,
            Err(SnapshotError::Gpu(GpuError::NoAdapter)) => {
                eprintln!("[sigv-daemon] skipping light lock veil audit (no GPU adapter)");
                return;
            }
            Err(err) => panic!("unexpected OffscreenRenderer init error: {err}"),
        };
        let motion = MotionSpec::default();
        let now = Instant::now();
        let mut lock = LockController::default();
        lock.lock(now);
        let settled = now + Duration::from_millis(300);

        // Flat near-white wallpaper: any visible banding comes from the lock veil, not the image.
        let w = 640u32;
        let h = 360u32;
        let mut flat = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            flat.extend_from_slice(&[238, 241, 245, 255]);
        }
        let wall = Some(("lock-light-audit".into(), w, h, Arc::new(flat)));

        let cfg = SigvConfig::default();
        let preset = static_preset(ChromaScheme::Obsidian);
        let alb_preset = static_preset(ChromaScheme::Industrial);
        let tok = preset.for_polarity(ChromaPolarity::Dark);
        let alb = alb_preset.for_polarity(ChromaPolarity::Dark);
        let sys = SystemSnapshot::default();
        let ctx = LockRenderContext {
            config: &cfg,
            tokens: tok,
            album_tokens: alb,
            album_art: None,
            wallpaper_rgba: wall,
            wallpaper_mean_y: 0.65,
            sys: &sys,
            weather: WeatherData::default(),
            username: "lain",
        };
        let el = lock.build_element(&ctx, true, motion, 1920.0, 1080.0, settled);
        let out = PathBuf::from("/tmp/sigv-lock-light-audit.png");
        renderer
            .render_element_to_png(
                el,
                1920,
                1080,
                1.0,
                Rgba8::rgb(10, 12, 16),
                SceneInteraction::default(),
                &out,
            )
            .expect("render light lock veil audit png");
        assert!(out.exists());

        // A flat near-white wallpaper must stay flat under the light-paper wash: any row-to-row
        // change at a text-free column means the old strip gradient (or a new dither) crept back.
        let png = image::open(&out).expect("read light lock audit png").to_rgb8();
        let probe = *png.get_pixel(100, 500);
        for y in [8u32, 100, 250, 400, 600, 800, 1000, 1070] {
            assert_eq!(
                *png.get_pixel(100, y),
                probe,
                "light lock veil is not flat at y={y}"
            );
        }
    }

    #[test]
    fn renders_v2_phase3_widgets_and_two_stage_lock_pngs() {
        let mut renderer = match OffscreenRenderer::new() {
            Ok(r) => r,
            Err(SnapshotError::Gpu(GpuError::NoAdapter)) => {
                eprintln!("[sigv-daemon] skipping Phase 3 PNG snapshot test (no GPU adapter)");
                return;
            }
            Err(err) => panic!("unexpected OffscreenRenderer init error: {err}"),
        };

        let preset = static_preset(ChromaScheme::Obsidian);
        let alb_preset = static_preset(ChromaScheme::Industrial);
        let motion = MotionSpec::default();
        let now = Instant::now();

        let mut sys = SystemSnapshot::default();
        sys.battery.present = true;
        sys.battery.percentage = 78.0;
        sys.media.status = PlaybackStatus::Playing;
        sys.media.title = "Aruarian Dance".into();
        sys.media.artist = "Nujabes".into();
        sys.media.album = "Departure".into();
        sys.media.length_us = 250_000_000;
        sys.media.position_us = 94_000_000;

        let telemetry = TelemetrySnapshot {
            cpu_pct: 18.0,
            mem_used_gb: 11.4,
            mem_cached_gb: 6.2,
            mem_total_gb: 31.1,
            load_avg_1m: 0.82,
            ..Default::default()
        };
        let agenda = vec![
            AgendaEvent {
                id: "1".into(),
                date: "2026-12-02".into(),
                time: "14:00".into(),
                title: "Architecture Review".into(),
                accent: "vivid".into(),
            },
            AgendaEvent {
                id: "2".into(),
                date: "2026-12-02".into(),
                time: "16:30".into(),
                title: "Niri Lock Verification".into(),
                accent: "secondary".into(),
            },
            AgendaEvent {
                id: "3".into(),
                date: "2026-12-02".into(),
                time: "19:00".into(),
                title: "Design Freeze Sync".into(),
                accent: "vivid".into(),
            },
        ];
        let album_art = Some(("p3-alb".into(), 180, 180, synth_album_cover(180)));

        // 1. Corner-Staggered Desktop Widgets across Wireframe (Dark + Snow Glare), Frosted/Matte, Occluded @ 1.25x
        let mut host = WidgetHostController::default();
        let cfg_base = SigvConfig::default();
        host.sync_from_config(&cfg_base, motion, now);

        let build_widget_trio = |host_ref: &WidgetHostController,
                                 style: WidgetStyle,
                                 pol: Polarity,
                                 mean_y: f64,
                                 backdrop: Rgba8,
                                 heading: &str| {
            let mut c = SigvConfig::default();
            c.theme.polarity = pol;
            c.widgets.style = style;
            let cpol = if pol == Polarity::Dark {
                ChromaPolarity::Dark
            } else {
                ChromaPolarity::Light
            };
            let tok = preset.for_polarity(cpol);
            let alb = alb_preset.for_polarity(cpol);
            let ctx = WidgetRenderContext {
                config: &c,
                tokens: tok,
                album_tokens: alb,
                album_art: album_art.clone(),
                seek_frac: 0.38,
                sys: &sys,
                telemetry: &telemetry,
                weather: WeatherData::default(),
                agenda: &agenda,
                wallpaper_mean_y: mean_y,
            };
            let label_col = if mean_y > 0.30 {
                Rgba8::rgb(28, 34, 46)
            } else {
                Rgba8::rgb(198, 206, 222)
            };
            col()
                .full_w()
                .p(14.0)
                .gap(8.0)
                .bg(backdrop)
                .children([
                    text(heading, FontRole::Mono, 10.0, label_col),
                    row().gap(16.0).align_start().children([
                        host_ref.build_element("clock", &ctx, 326.0, 222.0).expect("clock"),
                        host_ref.build_element("agenda", &ctx, 304.0, 218.0).expect("agenda"),
                        host_ref.build_element("media", &ctx, 304.0, 276.0).expect("media"),
                    ]),
                ])
        };

        let mut host_occ = WidgetHostController::default();
        host_occ.sync_from_config(&cfg_base, motion, now);
        host_occ.sync_occlusion(true);

        let widgets_sheet = col()
            .w(1010.0)
            .h(1320.0)
            .p(12.0)
            .gap(12.0)
            .children([
                build_widget_trio(
                    &host,
                    WidgetStyle::Wireframe,
                    Polarity::Dark,
                    0.14,
                    Rgba8::rgb(18, 26, 44),
                    "01 // WIREFRAME DEFAULT (DARK WALLPAPER · meanY=0.14 · ZERO DEBUG CLUTTER)",
                ),
                build_widget_trio(
                    &host,
                    WidgetStyle::Wireframe,
                    Polarity::Light,
                    0.65,
                    Rgba8::rgb(224, 232, 242),
                    "02 // WIREFRAME SNOW GLARE GUARD (meanY=0.65 -> DARK INK + 0.72 PAPER BACKING)",
                ),
                build_widget_trio(
                    &host,
                    WidgetStyle::Matte,
                    Polarity::Dark,
                    0.14,
                    Rgba8::rgb(22, 30, 42),
                    "03 // MATTE SOLID SURFACE (100% OPAQUE BASE + 3.2% MINERAL GRAIN + 4PX TICKS)",
                ),
                build_widget_trio(
                    &host_occ,
                    WidgetStyle::Frosted,
                    Polarity::Dark,
                    0.14,
                    Rgba8::rgb(16, 20, 28),
                    "04 // OCCLUDED AUTO-SLEEP STATE (OCCLUDED · SLEEP BADGE ONLY WHEN COVERED)",
                ),
            ]);

        let tok_dark = preset.for_polarity(ChromaPolarity::Dark);
        let inter = SceneInteraction {
            hovered: None,
            hover_t: 0.0,
            pressed: None,
            snap: None,
            accent: tok_dark.sig_vivid,
            text_primary: tok_dark.text_primary,
            on_vivid: tok_dark.on_vivid,
            dark: true,
            zero_motion: false,
        };
        let widgets_png = PathBuf::from("/tmp/sigv-v2-phase3-widgets-styles.png");
        renderer
            .render_element_to_png(
                widgets_sheet,
                1010,
                1320,
                1.25,
                Rgba8::rgb(10, 13, 18),
                inter,
                &widgets_png,
            )
            .expect("render phase3 widgets png");
        assert!(widgets_png.exists());

        // 2. Two-Stage sigv-lock 2x2 Showcase (Stage 1 Dark, Stage 1 Snow Glare + Micro, Stage 2 Auth, Stage 2 Wrong Shear)
        let dark_wall = Some(("p3-wall-dark".into(), 640, 360, synth_gradient_backdrop(640, 360, false)));
        let bright_wall = Some(("p3-wall-bright".into(), 640, 360, synth_gradient_backdrop(640, 360, true)));
        let alb_dark = alb_preset.for_polarity(ChromaPolarity::Dark);

        let mut lock_s1 = LockController::default();
        lock_s1.lock(now);

        let mut cfg_micro = SigvConfig::default();
        cfg_micro.lock.stage1_micro_widgets = true;

        let mut lock_s2 = LockController::default();
        lock_s2.lock(now);
        let t_s2 = now + Duration::from_millis(50);
        for ch in ["s", "i", "g", "v", "2", "0"] {
            lock_s2.on_key(
                ShellKeyEvent {
                    keysym: Keysym::a,
                    utf8: Some(ch.into()),
                    ctrl: false,
                    shift: false,
                    alt: false,
                },
                motion,
                t_s2,
            );
        }
        let t_s2_settled = t_s2 + Duration::from_millis(2400);

        let mut lock_err = LockController::default();
        lock_err.lock(now);
        lock_err.enter_stage2(motion, now);
        let t_err_trigger = now + Duration::from_millis(300);
        lock_err.trigger_auth_failed(t_err_trigger);
        let t_err_mid = t_err_trigger + Duration::from_millis(55);

        let tile_w = 768.0_f32;
        let tile_h = 460.0_f32;
        let ctx_s1_dark = LockRenderContext {
            config: &cfg_base,
            tokens: tok_dark,
            album_tokens: alb_dark,
            album_art: album_art.clone(),
            wallpaper_rgba: dark_wall.clone(),
            wallpaper_mean_y: 0.14,
            sys: &sys,
            weather: WeatherData::default(),
            username: "lain",
        };
        let ctx_s1_bright = LockRenderContext {
            config: &cfg_micro,
            tokens: tok_dark,
            album_tokens: alb_dark,
            album_art: album_art.clone(),
            wallpaper_rgba: bright_wall,
            wallpaper_mean_y: 0.65,
            sys: &sys,
            weather: WeatherData::default(),
            username: "lain",
        };
        let t_s1_settled = now + Duration::from_millis(260);
        let lock_grid = col()
            .w(tile_w * 2.0 + 12.0)
            .h(tile_h * 2.0 + 12.0)
            .gap(12.0)
            .children([
                row().gap(12.0).children([
                    lock_s1.build_element(&ctx_s1_dark, true, motion, tile_w, tile_h, t_s1_settled),
                    lock_s1.build_element(&ctx_s1_bright, true, motion, tile_w, tile_h, t_s1_settled),
                ]),
                row().gap(12.0).children([
                    lock_s2.build_element(&ctx_s1_dark, true, motion, tile_w, tile_h, t_s2_settled),
                    lock_err.build_element(&ctx_s1_dark, true, motion, tile_w, tile_h, t_err_mid),
                ]),
            ]);

        let lock_png = PathBuf::from("/tmp/sigv-v2-phase3-lock-stages.png");
        renderer
            .render_element_to_png(
                lock_grid,
                (tile_w * 2.0 + 12.0) as u32,
                (tile_h * 2.0 + 12.0) as u32,
                1.25,
                Rgba8::rgb(10, 12, 16),
                inter,
                &lock_png,
            )
            .expect("render phase3 lock stages png");
        assert!(lock_png.exists());

        // 3. Simplified 180ms Architectural Veil Unlock Dissolve mid-frame (`t=80ms`)
        let mut lock_shutter = LockController::default();
        lock_shutter.lock(now);
        lock_shutter.begin_unlock_shutter(motion, now);
        let shutter_el = lock_shutter.build_element(
            &ctx_s1_dark,
            true,
            motion,
            960.0,
            540.0,
            now + Duration::from_millis(80),
        );
        let shutter_png = PathBuf::from("/tmp/sigv-v2-phase3-lock-shutter.png");
        renderer
            .render_element_to_png(
                shutter_el,
                960,
                540,
                1.25,
                Rgba8::rgb(34, 62, 108),
                inter,
                &shutter_png,
            )
            .expect("render phase3 lock shutter png");
        assert!(shutter_png.exists());
    }

    #[test]
    fn captive_portal_transition_opens_once_and_uses_fallback_uri() {
        use super::{NetworkSnapshot, portal_login_needed, portal_login_uri};

        let mut portal = NetworkSnapshot {
            wifi_enabled: true,
            connected: true,
            primary_type: "802-11-wireless".into(),
            label: "Hotel Wi-Fi".into(),
            portal: true,
            portal_uri: None,
        };
        assert!(portal_login_needed(None, &portal));
        assert_eq!(portal_login_uri(&portal), "http://ping.archlinux.org/nm-check.txt");
        assert!(!portal_login_needed(Some(&portal), &portal));

        portal.portal_uri = Some("http://portal.example/login".into());
        assert_eq!(portal_login_uri(&portal), "http://portal.example/login");
        portal.portal = false;
        assert!(!portal_login_needed(Some(&portal), &portal));
    }

    #[test]
    fn connectivity_notifications_cover_wifi_and_bluetooth_transitions() {
        use super::{BluetoothSnapshot, NetworkSnapshot, diff_connectivity_events};

        let net_on = NetworkSnapshot {
            wifi_enabled: true,
            connected: true,
            primary_type: "802-11-wireless".into(),
            label: "Studio-5G".into(),
            portal: false,
            portal_uri: None,
        };
        let bt_on = BluetoothSnapshot {
            powered: true,
            alias: "Ready".into(),
            connected_devices: Vec::new(),
        };

        // Initial seed emits zero notifications.
        assert!(diff_connectivity_events(None, &net_on, None, &bt_on).is_empty());

        // Wi-Fi Off -> On -> Connected -> Disconnected
        let net_off = NetworkSnapshot {
            wifi_enabled: false,
            connected: false,
            primary_type: String::new(),
            label: "Off".into(),
            portal: false,
            portal_uri: None,
        };
        let ev = diff_connectivity_events(Some(&net_on), &net_off, Some(&bt_on), &bt_on);
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].1, "Wi-Fi Off");

        let net_enabling = NetworkSnapshot {
            wifi_enabled: true,
            connected: false,
            primary_type: String::new(),
            label: "Connecting…".into(),
            portal: false,
            portal_uri: None,
        };
        let ev = diff_connectivity_events(Some(&net_off), &net_enabling, Some(&bt_on), &bt_on);
        assert_eq!(ev[0].1, "Wi-Fi On");

        let ev = diff_connectivity_events(Some(&net_enabling), &net_on, Some(&bt_on), &bt_on);
        assert_eq!(ev[0].1, "Wi-Fi Connected");
        assert!(ev[0].2.contains("Studio-5G"));

        let net_disc = NetworkSnapshot {
            wifi_enabled: true,
            connected: false,
            primary_type: String::new(),
            label: "Disconnected".into(),
            portal: false,
            portal_uri: None,
        };
        let ev = diff_connectivity_events(Some(&net_on), &net_disc, Some(&bt_on), &bt_on);
        assert_eq!(ev[0].1, "Wi-Fi Disconnected");
        assert!(ev[0].2.contains("Studio-5G"));

        // Bluetooth Multi-Device Connected -> Second Device Added -> Disconnected -> Adapter Off -> On
        let bt_conn = BluetoothSnapshot {
            powered: true,
            alias: "WH-1000XM5".into(),
            connected_devices: vec!["WH-1000XM5".into()],
        };
        let ev = diff_connectivity_events(Some(&net_on), &net_on, Some(&bt_on), &bt_conn);
        assert_eq!(ev[0].1, "Bluetooth Connected");
        assert_eq!(ev[0].2, "WH-1000XM5");

        let bt_two = BluetoothSnapshot {
            powered: true,
            alias: "MX Master 3S +1".into(),
            connected_devices: vec!["MX Master 3S".into(), "WH-1000XM5".into()],
        };
        let ev = diff_connectivity_events(Some(&net_on), &net_on, Some(&bt_conn), &bt_two);
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].1, "Bluetooth Connected");
        assert_eq!(ev[0].2, "MX Master 3S");

        // Unchanged multi-device snapshot must never emit duplicate notifications.
        assert!(diff_connectivity_events(Some(&net_on), &net_on, Some(&bt_two), &bt_two).is_empty());

        let ev = diff_connectivity_events(Some(&net_on), &net_on, Some(&bt_conn), &bt_on);
        assert_eq!(ev[0].1, "Bluetooth Disconnected");
        assert_eq!(ev[0].2, "WH-1000XM5");

        let bt_off = BluetoothSnapshot {
            powered: false,
            alias: "Off".into(),
            connected_devices: Vec::new(),
        };
        let ev = diff_connectivity_events(Some(&net_on), &net_on, Some(&bt_on), &bt_off);
        assert_eq!(ev[0].1, "Bluetooth Off");

        let ev = diff_connectivity_events(Some(&net_on), &net_on, Some(&bt_off), &bt_on);
        assert_eq!(ev[0].1, "Bluetooth On");
    }

    #[test]
    fn ac_battery_lid_sleep_policy_and_media_defer_work() {
        use super::evaluate_lid_sleep_policy;
        let cfg = sigv_config::PowerConfig::default();

        // 1) Plugged into AC: close lid -> lock + screen off, DO NOT sleep.
        let d_ac = evaluate_lid_sleep_policy(Some(false), true, Some(false), false, false, false, &cfg);
        assert!(d_ac.lock_screen && d_ac.monitors_off);
        assert!(!d_ac.suspend_now && !d_ac.next_pending_media_suspend);

        // 2) On Battery + media Playing: close lid -> lock + screen off, DEFER sleep!
        let d_bat_media =
            evaluate_lid_sleep_policy(Some(false), true, Some(true), true, true, false, &cfg);
        assert!(d_bat_media.lock_screen && d_bat_media.monitors_off);
        assert!(!d_bat_media.suspend_now);
        assert!(d_bat_media.next_pending_media_suspend);

        // 3) While still closed on Battery, media finishes -> suspend immediately!
        let d_bat_done =
            evaluate_lid_sleep_policy(Some(true), true, Some(true), true, false, true, &cfg);
        assert!(d_bat_done.suspend_now);
        assert!(!d_bat_done.next_pending_media_suspend);

        // 4) On Battery + no media -> lock + screen off + suspend immediately.
        let d_bat_idle =
            evaluate_lid_sleep_policy(Some(false), true, Some(true), true, false, false, &cfg);
        assert!(d_bat_idle.lock_screen && d_bat_idle.monitors_off && d_bat_idle.suspend_now);

        // 5) Lid opened while deferred -> cancel sleep & power monitors back on.
        let d_open = evaluate_lid_sleep_policy(Some(true), false, Some(true), true, true, true, &cfg);
        assert!(d_open.monitors_on && !d_open.suspend_now && !d_open.next_pending_media_suspend);

        // 6) Keep Awake (`inhibit_idle_lock = true`) blocks suspend even on battery.
        let mut cfg_awake = cfg.clone();
        cfg_awake.inhibit_idle_lock = true;
        let d_awake =
            evaluate_lid_sleep_policy(Some(false), true, Some(true), true, false, false, &cfg_awake);
        assert!(!d_awake.suspend_now && !d_awake.next_pending_media_suspend);

        // 7) Ignore means no lock and no suspend, but the panel still blanks on lid close.
        let mut cfg_ignore = cfg.clone();
        cfg_ignore.lid_action_battery = "ignore".into();
        let d_ignore = evaluate_lid_sleep_policy(
            Some(false),
            true,
            Some(true),
            true,
            false,
            false,
            &cfg_ignore,
        );
        assert!(d_ignore.monitors_off);
        assert!(!d_ignore.lock_screen && !d_ignore.suspend_now);
    }

    #[test]
    fn unplugging_ac_while_lid_already_closed_applies_battery_policy() {
        use super::evaluate_lid_sleep_policy;
        let cfg = sigv_config::PowerConfig::default();

        // 1) Lid already closed on AC (`lock-screen-off`), then AC unplugged with no media -> suspend!
        let d_unplug_idle =
            evaluate_lid_sleep_policy(Some(true), true, Some(false), true, false, false, &cfg);
        assert!(d_unplug_idle.lock_screen && d_unplug_idle.monitors_off);
        assert!(d_unplug_idle.suspend_now);
        assert!(!d_unplug_idle.next_pending_media_suspend);

        // 2) Lid already closed on AC (`ignore`), then AC unplugged with no media -> lock + suspend!
        let mut cfg_ac_ignore = cfg.clone();
        cfg_ac_ignore.lid_action_ac = "ignore".into();
        let d_ignore_unplug = evaluate_lid_sleep_policy(
            Some(true),
            true,
            Some(false),
            true,
            false,
            false,
            &cfg_ac_ignore,
        );
        assert!(d_ignore_unplug.lock_screen && d_ignore_unplug.monitors_off);
        assert!(d_ignore_unplug.suspend_now);

        // 3) Lid already closed on AC, then AC unplugged while media is Playing -> defer sleep until media stops!
        let d_unplug_media = evaluate_lid_sleep_policy(
            Some(true),
            true,
            Some(false),
            true,
            true,
            false,
            &cfg_ac_ignore,
        );
        assert!(d_unplug_media.lock_screen && d_unplug_media.monitors_off);
        assert!(!d_unplug_media.suspend_now);
        assert!(d_unplug_media.next_pending_media_suspend);

        // 3b) Plug AC back in while deferred -> cancel deferral.
        let d_replug = evaluate_lid_sleep_policy(
            Some(true),
            true,
            Some(true),
            false,
            true,
            true,
            &cfg_ac_ignore,
        );
        assert!(!d_replug.suspend_now && !d_replug.next_pending_media_suspend);

        // 3c) Unplug AC again after media finishes -> suspend immediately!
        let d_unplug_again = evaluate_lid_sleep_policy(
            Some(true),
            true,
            Some(false),
            true,
            false,
            false,
            &cfg_ac_ignore,
        );
        assert!(d_unplug_again.suspend_now && !d_unplug_again.next_pending_media_suspend);

        // 4) Lid already closed on AC + Keep Awake -> unplugging AC must NOT suspend.
        let mut cfg_awake = cfg.clone();
        cfg_awake.inhibit_idle_lock = true;
        let d_awake = evaluate_lid_sleep_policy(
            Some(true),
            true,
            Some(false),
            true,
            false,
            false,
            &cfg_awake,
        );
        assert!(!d_awake.suspend_now && !d_awake.next_pending_media_suspend);

        // 5) Lid already closed on AC (`ignore`), battery policy is `lock-screen-off` -> locks without suspend.
        let mut cfg_bat_lock = cfg_ac_ignore.clone();
        cfg_bat_lock.lid_action_battery = "lock-screen-off".into();
        let d_bat_lock = evaluate_lid_sleep_policy(
            Some(true),
            true,
            Some(false),
            true,
            false,
            false,
            &cfg_bat_lock,
        );
        assert!(d_bat_lock.lock_screen && d_bat_lock.monitors_off && !d_bat_lock.suspend_now);

        // 6) Daemon startup / hydration with lid already closed on battery must NOT spuriously suspend.
        let d_boot = evaluate_lid_sleep_policy(None, true, None, true, false, false, &cfg);
        assert!(!d_boot.suspend_now && !d_boot.lock_screen && !d_boot.monitors_off);
    }

    #[test]
    fn media_defer_tracker_suspends_on_stalled_or_corked_media_and_keeps_live_audio() {
        use super::MediaDeferTracker;

        let now = Instant::now();
        let mut tracker = MediaDeferTracker::default();
        let mut m = sigv_sys::MediaSnapshot {
            player: "org.mpris.MediaPlayer2.firefox.instance_1".into(),
            title: "Stuck Video".into(),
            status: PlaybackStatus::Playing,
            position_us: 12_000_000,
            length_us: 60_000_000,
            probe_seq: 1,
            ..Default::default()
        };
        tracker.arm(&m, now);
        assert!(tracker.is_playback_still_alive(&m));

        // Advancing position keeps deferred sleep alive.
        m.probe_seq = 2;
        m.position_us = 20_000_000;
        m.audio_active = Some(true);
        assert!(tracker.is_playback_still_alive(&m));

        // Corked/silent stream + frozen position immediately cancels deferral -> suspend!
        m.probe_seq = 3;
        m.audio_active = Some(false);
        assert!(!tracker.is_playback_still_alive(&m));

        // Rate == 0 (unplayable/buffering) immediately cancels deferral -> suspend!
        m.audio_active = None;
        m.rate_stalled = true;
        assert!(!tracker.is_playback_still_alive(&m));

        // Unknown audio state with frozen position cancels after 2 consecutive stalled probes.
        m.rate_stalled = false;
        tracker.arm(&m, now);
        m.probe_seq = 4;
        assert!(tracker.is_playback_still_alive(&m)); // strike 1
        m.probe_seq = 5;
        assert!(!tracker.is_playback_still_alive(&m)); // strike 2 -> suspend!
    }

    #[test]
    fn portal_uri_validation_allows_only_http_https() {
        use super::is_valid_portal_uri;

        assert!(is_valid_portal_uri("http://captive.apple.com/hotspot-detect.html"));
        assert!(is_valid_portal_uri("https://portal.example.org/login?next=1"));
        assert!(!is_valid_portal_uri("file:///etc/passwd"));
        assert!(!is_valid_portal_uri("javascript:alert(1)"));
        assert!(!is_valid_portal_uri("http://"));
        assert!(!is_valid_portal_uri("https://bad host/path"));
        assert!(!is_valid_portal_uri("https://bad\nhost/path"));
    }
}
