//! Stateful controller for `sigv-settings` v2 (`SURFACES_V2.md §5`).
//!
//! Manages all 4 navigation groups & 11 configuration domains, `Ctrl+K` live domain search,
//! atomic modular TOML persistence (`inotify` hot-reload with `sigv-daemon`), live OKLCH chroma
//! previews, Niri output topology discovery, and the closed-by-default slide-out Right Inspector.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use sigv_chroma::{
    ChromaPolarity, ChromaScheme, ChromaTuning, ExtractionResult, PolarityTokens, Rgba8,
    extract_from_path, extract_from_rgba, static_preset,
};
use sigv_config::{
    BarEdge, BarForm, ConfigDiffEntry, Material, NightLightSchedule, Polarity, SigvConfig,
    WidgetStyle, distro_icons, format_clock, niri_kdl, parse_clock, runtime_dir,
};
use sigv_ipc::{CLI_SOCKET_NAME, CliRequest};
use sigv_motion::{CubicBezier, MotionPersonality, MotionSpec};
use sigv_render::atlas::DisplayFontPreset;
use sigv_render::layout::{Element, WidgetId};
use sigv_render::wallpaper::{decode_wallpaper_image, rasterize_dynamic_image_rgba8};
use sigv_render::wayland::{Keysym, ShellKeyEvent};
use sigv_render::xdg_window::{Sender as XdgSender, XdgWindowApp};
use crate::btpair::{BtPairPrompt, run_pairing_session};
use sigv_sys::settings_sys::{
    AudioTopology, BtDevice, BluetoothState, DefaultAppsState, InputSysState, NetworkState,
    PowerSysState, bt_device_action, bt_device_is_unnamed, bt_scan_burst_secs,
    connect_wifi_network, disconnect_wifi_network, forget_wifi_network, launch_fcitx5_configtool,
    query_audio_topology, query_bluetooth_state, query_default_apps, query_input_state,
    query_network_state, query_power_state, set_battery_charge_threshold, set_bt_card_profile,
    set_bt_discoverable, set_bt_powered, set_default_app_slot, set_default_audio_sink,
    set_default_audio_source, set_power_profile_sys, set_wifi_radio, toggle_fcitx5_im,
    toggle_vpn_connection,
};

use crate::ui::build_settings_window;

/// Notify a running `sigv-daemon` over `cli.sock` right after a hardware toggle completes so
/// Control Center & `sigv-bar` reflect the change immediately alongside System D-Bus signals.
fn notify_daemon_hardware_changed() {
    let sock = runtime_dir().join(CLI_SOCKET_NAME);
    if !sock.exists() {
        return;
    }
    if let Ok(mut stream) = UnixStream::connect(&sock) {
        let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
        if let Ok(encoded) = serde_json::to_string(&CliRequest::RefreshHardware) {
            let _ = writeln!(stream, "{encoded}");
            let _ = stream.flush();
        }
    }
}

/// All 11 locked configuration domains across the 4 navigation groups (`SURFACES_V2.md §5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DomainId {
    Network,
    Bluetooth,
    Audio,
    Displays,
    Input,
    Power,
    Appearance,
    Surfaces,
    Widgets,
    Motion,
    System,
}

#[derive(Debug, Clone, Copy)]
pub struct DomainMeta {
    pub id: DomainId,
    pub key: &'static str,
    pub group: &'static str,
    pub name: &'static str,
    pub file: &'static str,
    pub subtitle: &'static str,
    pub tags: &'static str,
}

pub const NAV_GROUPS: [&str; 4] = [
    "CONNECTIVITY & AUDIO",
    "HARDWARE & NIRI",
    "SIGV SHELL",
    "SYSTEM",
];

pub const ALL_DOMAINS: [DomainMeta; 11] = [
    DomainMeta {
        id: DomainId::Network,
        key: "network",
        group: "CONNECTIVITY & AUDIO",
        name: "Network",
        file: "~/.config/sigv/controls.toml",
        subtitle: "Wi-Fi Radio, Ethernet, Tailscale & Proxy Routing",
        tags: "wifi ethernet vpn tailscale wireguard dns proxy network",
    },
    DomainMeta {
        id: DomainId::Bluetooth,
        key: "bluetooth",
        group: "CONNECTIVITY & AUDIO",
        name: "Bluetooth",
        file: "~/.config/sigv/controls.toml",
        subtitle: "Adapter Power, Discovery & PipeWire Audio Codecs",
        tags: "bluetooth ldac aac sbc audio headphones",
    },
    DomainMeta {
        id: DomainId::Audio,
        key: "audio",
        group: "CONNECTIVITY & AUDIO",
        name: "Audio",
        file: "~/.config/sigv/controls.toml",
        subtitle: "PipeWire Output Fader, Overdrive Threshold & FFT",
        tags: "pipewire volume mic speaker overdrive fft audio",
    },
    DomainMeta {
        id: DomainId::Displays,
        key: "displays",
        group: "HARDWARE & NIRI",
        name: "Displays",
        file: "~/.config/niri/config.kdl · nightlight.toml",
        subtitle: "Multi-Monitor Blueprint, Fractional Scale, VRR & Night Light",
        tags: "monitor display resolution refresh vrr scale kdl output night light warm gamma",
    },
    DomainMeta {
        id: DomainId::Input,
        key: "input",
        group: "HARDWARE & NIRI",
        name: "Input & Keybinds",
        file: "~/.config/niri/config.kdl",
        subtitle: "Niri Pointer Profile, Touchpad & Fcitx5 IME Bindings",
        tags: "keyboard keybind fcitx5 ime touchpad accel pointer mouse",
    },
    DomainMeta {
        id: DomainId::Power,
        key: "power",
        group: "HARDWARE & NIRI",
        name: "Power & Thermal",
        file: "~/.config/sigv/power.toml",
        subtitle: "Power Profile, 80% Charge Conservation & Idle Lock",
        tags: "battery power conservation 80% thermal sleep suspend lock",
    },
    DomainMeta {
        id: DomainId::Appearance,
        key: "appearance",
        group: "SIGV SHELL",
        name: "Appearance",
        file: "~/.config/sigv/theme.toml",
        subtitle: "Wallpaper OKLCH Chroma, Polarity, Material & Mineral Grain",
        tags: "wallpaper oklch color theme dark light blur matte grain font serif",
    },
    DomainMeta {
        id: DomainId::Surfaces,
        key: "surfaces",
        group: "SIGV SHELL",
        name: "Surfaces",
        file: "~/.config/sigv/bar.toml · lock.toml",
        subtitle: "Floating Bar Form A/B, Two-Stage Lock, OSD & Notifications",
        tags: "bar floating rail island bridge lock screen osd notify inbox",
    },
    DomainMeta {
        id: DomainId::Widgets,
        key: "widgets",
        group: "SIGV SHELL",
        name: "Widgets",
        file: "~/.config/sigv/widgets.toml",
        subtitle: "Corner-Staggered Desktop Widgets & Occlusion Auto-Sleep",
        tags: "widget clock solar album agenda occlusion sleep wireframe python",
    },
    DomainMeta {
        id: DomainId::Motion,
        key: "motion",
        group: "SIGV SHELL",
        name: "Motion & Eco",
        file: "~/.config/sigv/motion.toml",
        subtitle: "Zero-Overshoot Cubic-Bezier Personality & Concept 03 Snap",
        tags: "motion bezier animation click wireframe snap expo zero idle",
    },
    DomainMeta {
        id: DomainId::System,
        key: "system",
        group: "SYSTEM",
        name: "System & Config",
        file: "~/.config/sigv/*.toml",
        subtitle: "Wayland Protocol Readiness, TOML Governance & Reset",
        tags: "niri wayland ext-background-effect ext-session-lock toml kdl reset",
    },
];

impl DomainId {
    pub fn parse(raw: &str) -> Option<Self> {
        let low = raw.trim().to_ascii_lowercase();
        ALL_DOMAINS
            .iter()
            .find(|d| d.key == low || d.name.to_ascii_lowercase() == low)
            .map(|d| d.id)
    }

    pub fn meta(self) -> &'static DomainMeta {
        ALL_DOMAINS
            .iter()
            .find(|d| d.id == self)
            .unwrap_or(&ALL_DOMAINS[6])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorMode {
    LiveStage,
    ConfigDiff,
}

#[derive(Debug, Clone)]
pub struct WallpaperThumb {
    pub path: PathBuf,
    pub label: String,
    pub key: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct DisplayOutputInfo {
    pub name: String,
    pub make_model: String,
    pub mode: String,
    pub available_modes: Vec<String>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub pos_x: i32,
    pub pos_y: i32,
    pub scale: f32,
    pub transform: String,
    pub vrr_mode: String,
    pub vrr_supported: bool,
    pub primary: bool,
    /// Verbatim `modeline ...` directive discovered in Niri's `config.kdl` for this output.
    pub custom_modeline: Option<String>,
    /// Canonical `WxH@Hz` label computed from `custom_modeline`, if present.
    pub custom_modeline_mode: Option<String>,
    /// When `true`, persist `custom_modeline` verbatim instead of `mode "..."`.
    pub use_custom_modeline: bool,
}

/// Proportional projection mapping Niri logical display coordinates into the Blueprint Topology canvas.
#[derive(Debug, Clone, Copy)]
pub struct TopologyProjection {
    pub world_cx: f32,
    pub world_cy: f32,
    pub scale: f32,
    pub canvas_w: f32,
    pub canvas_h: f32,
}

impl TopologyProjection {
    pub fn from_displays(displays: &[DisplayOutputInfo], canvas_w: f32, canvas_h: f32) -> Self {
        let cw = canvas_w.max(200.0);
        let ch = canvas_h.max(120.0);
        if displays.is_empty() {
            return Self {
                world_cx: 960.0,
                world_cy: 540.0,
                scale: 0.08,
                canvas_w: cw,
                canvas_h: ch,
            };
        }
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut max_dw = 1280.0_f32;
        let mut max_dh = 720.0_f32;
        for d in displays {
            let x0 = d.pos_x as f32;
            let y0 = d.pos_y as f32;
            let dw = (d.logical_w.max(320)) as f32;
            let dh = (d.logical_h.max(200)) as f32;
            min_x = min_x.min(x0);
            min_y = min_y.min(y0);
            max_x = max_x.max(x0 + dw);
            max_y = max_y.max(y0 + dh);
            max_dw = max_dw.max(dw);
            max_dh = max_dh.max(dh);
        }
        // Reserve generous margin around the current monitors so the user can drag a monitor
        // smoothly to the left, right, above, or below without hitting the canvas boundary.
        let pad_x = max_dw * 0.42;
        let pad_y = max_dh * 0.42;
        let span_w = ((max_x - min_x) + pad_x * 2.0).max(max_dw * 1.6);
        let span_h = ((max_y - min_y) + pad_y * 2.0).max(max_dh * 1.6);
        let inner_w = (cw - 24.0).max(120.0);
        let inner_h = (ch - 24.0).max(80.0);
        let scale = (inner_w / span_w).min(inner_h / span_h).clamp(0.015, 0.14);
        Self {
            world_cx: (min_x + max_x) * 0.5,
            world_cy: (min_y + max_y) * 0.5,
            scale,
            canvas_w: cw,
            canvas_h: ch,
        }
    }

    pub fn world_to_canvas(&self, wx: f32, wy: f32) -> (f32, f32) {
        (
            self.canvas_w * 0.5 + (wx - self.world_cx) * self.scale,
            self.canvas_h * 0.5 + (wy - self.world_cy) * self.scale,
        )
    }

    pub fn canvas_to_world(&self, cx: f32, cy: f32) -> (f32, f32) {
        (
            self.world_cx + (cx - self.canvas_w * 0.5) / self.scale,
            self.world_cy + (cy - self.canvas_h * 0.5) / self.scale,
        )
    }

    pub fn rect_for(&self, d: &DisplayOutputInfo) -> (f32, f32, f32, f32) {
        let (x, y) = self.world_to_canvas(d.pos_x as f32, d.pos_y as f32);
        let w = (d.logical_w.max(320) as f32 * self.scale).max(72.0);
        let h = (d.logical_h.max(200) as f32 * self.scale).max(46.0);
        (x, y, w, h)
    }
}

/// Active magnetic alignment guide drawn in world coordinates during a topology drag.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SnapGuide {
    Vertical(f32),
    Horizontal(f32),
}

/// Interactive drag state for the Multi-Monitor Blueprint Topology canvas.
#[derive(Debug, Clone)]
pub struct DisplayDragState {
    pub idx: usize,
    pub grab_offset_x: f32,
    pub grab_offset_y: f32,
    pub start_x: i32,
    pub start_y: i32,
    pub moved: bool,
    pub projection: TopologyProjection,
    pub snap_guides: Vec<SnapGuide>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherField {
    City,
    Lat,
    Lon,
}

enum AsyncBackendMsg {
    Network {
        state: NetworkState,
        banner: Option<String>,
        tag: &'static str,
    },
    Bluetooth {
        state: BluetoothState,
        banner: Option<String>,
        tag: &'static str,
    },
    Power {
        state: PowerSysState,
        banner: Option<String>,
        tag: &'static str,
    },
    WallpaperFilePicked(PathBuf),
    WallpaperDirPicked(PathBuf),
    WeatherLocation(Result<(String, f64, f64), String>),
    WeatherGeocode(Result<(String, f64, f64), String>),
    BluetoothPairPrompt {
        session: u64,
        prompt: BtPairPrompt,
    },
    BluetoothPairFinished {
        session: u64,
        state: BluetoothState,
        message: String,
        ok: bool,
    },
}

/// In-flight Bluetooth pairing prompt shown inline in the Bluetooth domain.
#[derive(Debug, Clone)]
pub struct BtPairUi {
    pub name: String,
    pub prompt: BtPairPrompt,
}

/// Complete live state powering the native Wayland `sigv-settings` v2 window.
pub struct SettingsApp {
    pub config_dir: PathBuf,
    pub(crate) niri_bin: PathBuf,
    pub config: SigvConfig,
    pub extraction: Option<ExtractionResult>,
    cached_extract_key: Option<(PathBuf, ChromaTuning)>,
    cached_diffs: Vec<ConfigDiffEntry>,
    cached_mod_keys: BTreeSet<String>,
    pub tokens: PolarityTokens,
    pub domain: DomainId,

    // Closed-by-Default slide-out Right Contextual Inspector
    pub inspector_open: bool,
    pub inspector_mode: InspectorMode,
    inspector_anim_from: f32,
    inspector_anim_started: Instant,

    // Left Rail `Ctrl+K` live filter
    pub search_focused: bool,
    pub search_query: String,

    // Canvas vertical scroll offset & viewport height tracking for accurate architectural scrollbar
    pub canvas_scroll: f32,
    pub viewport_h: Cell<f32>,

    // Async background worker wakeup channel (Zero-Idle calloop integration)
    wakeup_tx: Option<XdgSender<String>>,
    async_inbox: Arc<Mutex<Vec<AsyncBackendMsg>>>,

    // Live hardware / session controls
    pub audio_topo: AudioTopology,
    audio_loaded: bool,
    pub master_vol_pct: u32,
    pub master_muted: bool,
    pub mic_vol_pct: u32,
    pub mic_muted: bool,
    pub brightness_pct: u32,
    pub noise_suppress: bool,

    pub net_state: NetworkState,
    net_loaded: bool,
    pub net_scanning: bool,
    net_resync_pending: bool,
    pub wifi_pass_ssid: Option<String>,
    pub wifi_pass_input: String,

    pub bt_state: BluetoothState,
    bt_loaded: bool,
    pub bt_scan_busy: bool,
    bt_resync_pending: bool,
    /// Set when an async Bluetooth load is kicked off so the first successful read can
    /// follow up with the usual 5-second discovery burst (without re-arming on every scan).
    bt_autoscan_after_load: bool,
    /// Reveal nearby BLE devices that advertise no name (BlueZ aliases them to their MAC).
    pub bt_show_unnamed: bool,
    /// Lift the default `TOP 10` cap on the Bluetooth device list.
    pub bt_show_all_devices: bool,
    /// Active passkey/PIN pairing session (keyboard pairing), if any.
    pub bt_pair: Option<BtPairUi>,
    pub bt_pair_input: String,
    bt_pair_tx: Option<Sender<String>>,
    bt_pair_seq: u64,

    pub power_sys: PowerSysState,
    power_loaded: bool,

    pub input_sys: InputSysState,
    input_loaded: bool,
    pub accel_profile: String,
    pub accel_speed: f32,
    pub natural_scroll: bool,
    pub tap_to_click: bool,

    pub default_apps: DefaultAppsState,
    default_apps_loaded: bool,
    pub expanded_app_slot: Option<usize>,

    // S3: Read-only cloud `.ics` feeds & Hybrid `eww` bridge inputs
    pub ics_url_input: String,
    pub ics_input_focused: bool,
    pub eww_win_input: String,
    pub eww_win_focused: bool,
    pub eww_installed: bool,
    pub weather_city_input: String,
    pub weather_lat_input: String,
    pub weather_lon_input: String,
    pub weather_focus: Option<WeatherField>,

    // Interactive Motion Cubic-Bezier editor state (S2 Part 2)
    pub motion_edit_exit: bool,
    pub active_bezier_handle: u8,
    motion_preview_started: Option<Instant>,

    pub displays: Vec<DisplayOutputInfo>,
    pub selected_display: usize,
    pub topo_canvas_size: Cell<(f32, f32)>,
    pub display_drag: Option<DisplayDragState>,
    pub niri_kdl_health: niri_kdl::NiriKdlHealth,
    pub wallpapers: Vec<WallpaperThumb>,
    pub wall_page: usize,
    pub wall_dir_editor_open: bool,
    pub wall_dir_input: String,
    pub wall_dir_focused: bool,
    pub status_banner: Option<String>,
    pub status_tag: &'static str,
    pub should_close: bool,
}

impl SettingsApp {
    fn niri_command(&self) -> Command {
        Command::new(&self.niri_bin)
    }

    pub fn load(config_dir: PathBuf, initial_domain: Option<DomainId>, initial_inspector: Option<InspectorMode>) -> Self {
        let now = Instant::now();
        let config = SigvConfig::load_from_dir(&config_dir).unwrap_or_default();
        let wallpapers = discover_wallpapers(&config);
        let (cached_extract_key, extraction, tokens) =
            resolve_chroma_cached(&config, &wallpapers, None, None);
        let cached_diffs = config.diff_from_defaults();
        let cached_mod_keys = cached_diffs
            .iter()
            .map(|d| format!("{}::{}", d.file, d.key))
            .collect();
        let kdl_path = config_dir
            .parent()
            .unwrap_or(&config_dir)
            .join("niri/config.kdl");
        let displays = discover_displays(&kdl_path);
        let niri_kdl_health = inspect_local_niri_kdl();

        let inspector_open = initial_inspector.is_some();
        let inspector_mode = initial_inspector.unwrap_or(InspectorMode::LiveStage);
        let domain = initial_domain.unwrap_or(DomainId::Appearance);
        let brightness_pct = sigv_sys::audio::read_backlight_pct()
            .unwrap_or(72)
            .clamp(1, 100);
        let weather_city_input = config.widgets.weather_city.clone();
        let weather_lat_input = format!("{:.4}", config.widgets.weather_lat);
        let weather_lon_input = format!("{:.4}", config.widgets.weather_lon);

        let mut app = Self {
            config_dir,
            niri_bin: if cfg!(test) {
                PathBuf::from("/bin/false")
            } else {
                PathBuf::from("niri")
            },
            config,
            extraction,
            cached_extract_key,
            cached_diffs,
            cached_mod_keys,
            tokens,
            domain,
            inspector_open,
            inspector_mode,
            inspector_anim_from: if inspector_open { 1.0 } else { 0.0 },
            inspector_anim_started: now,
            search_focused: false,
            search_query: String::new(),
            canvas_scroll: 0.0,
            viewport_h: Cell::new(700.0),
            wakeup_tx: None,
            async_inbox: Arc::new(Mutex::new(Vec::new())),
            audio_topo: AudioTopology::default(),
            audio_loaded: false,
            master_vol_pct: 68,
            master_muted: false,
            mic_vol_pct: 80,
            mic_muted: false,
            brightness_pct,
            noise_suppress: true,
            net_state: NetworkState::default(),
            net_loaded: false,
            net_scanning: false,
            net_resync_pending: false,
            wifi_pass_ssid: None,
            wifi_pass_input: String::new(),
            bt_state: BluetoothState::default(),
            bt_loaded: false,
            bt_scan_busy: false,
            bt_resync_pending: false,
            bt_autoscan_after_load: false,
            bt_show_unnamed: false,
            bt_show_all_devices: false,
            bt_pair: None,
            bt_pair_input: String::new(),
            bt_pair_tx: None,
            bt_pair_seq: 0,
            power_sys: PowerSysState::default(),
            power_loaded: false,
            input_sys: InputSysState::default(),
            input_loaded: false,
            accel_profile: "flat".into(),
            accel_speed: 0.0,
            natural_scroll: true,
            tap_to_click: true,
            default_apps: DefaultAppsState::default(),
            default_apps_loaded: false,
            expanded_app_slot: None,
            ics_url_input: String::new(),
            ics_input_focused: false,
            eww_win_input: String::new(),
            eww_win_focused: false,
            eww_installed: binary_in_path("eww"),
            weather_city_input,
            weather_lat_input,
            weather_lon_input,
            weather_focus: None,
            motion_edit_exit: false,
            active_bezier_handle: 1,
            motion_preview_started: None,
            displays,
            selected_display: 0,
            topo_canvas_size: Cell::new((760.0, 212.0)),
            display_drag: None,
            niri_kdl_health,
            wallpapers,
            wall_page: 0,
            wall_dir_editor_open: false,
            wall_dir_input: String::new(),
            wall_dir_focused: false,
            status_banner: None,
            status_tag: "HOT-RELOAD SYNCED",
            should_close: false,
        };
        // Bluetooth hydration runs from `set_wakeup_sender` so the first probe can be
        // dispatched to a worker thread instead of blocking window creation.
        if domain != DomainId::Bluetooth {
            app.ensure_domain_hydrated(domain);
        }
        app
    }

    /// Attach the Wayland event-loop wakeup sender so blocking CLI queries (`nmcli --rescan`,
    /// `bluetoothctl --timeout 5 scan on`, etc.) run on worker threads without freezing the UI.
    pub fn set_wakeup_sender(&mut self, tx: XdgSender<String>) {
        self.wakeup_tx = Some(tx);
        self.ensure_domain_hydrated(self.domain);
        self.maybe_auto_scan_domain(self.domain);
    }

    /// Trigger a non-blocking background scan automatically when entering Network or Bluetooth
    /// in live GUI mode so nearby Wi-Fi APs and Bluetooth peripherals populate without extra clicks.
    pub fn maybe_auto_scan_domain(&mut self, domain: DomainId) {
        if self.wakeup_tx.is_none() {
            return;
        }
        match domain {
            DomainId::Network
                if self.net_state.live && self.net_state.wifi_enabled && !self.net_scanning =>
            {
                self.spawn_async_network("Scanning nearby Wi-Fi access points...", || {
                    let state = query_network_state(true);
                    let count = state.wifi_list.len();
                    (state, Some(format!("Found {count} Wi-Fi network(s)")), "LIVE HARDWARE")
                });
            }
            DomainId::Bluetooth
                if self.bt_state.live && self.bt_state.powered && !self.bt_scan_busy =>
            {
                self.spawn_async_bluetooth("Scanning Bluetooth devices (5s)...", || {
                    let _ = bt_scan_burst_secs(5);
                    let state = query_bluetooth_state();
                    let count = state.devices.len();
                    (
                        state,
                        Some(format!("Bluetooth scan complete · {count} device(s)")),
                        "LIVE HARDWARE",
                    )
                });
            }
            _ => {}
        }
    }

    pub fn ensure_domain_hydrated(&mut self, domain: DomainId) {
        match domain {
            DomainId::Audio if !self.audio_loaded => self.refresh_audio(),
            DomainId::Network if !self.net_loaded => self.refresh_network(false),
            DomainId::Bluetooth if !self.bt_loaded && !self.bt_scan_busy => {
                if self.wakeup_tx.is_some() {
                    self.bt_autoscan_after_load = true;
                }
                self.refresh_bluetooth();
            }
            DomainId::Power if !self.power_loaded => self.refresh_power(),
            DomainId::Input if !self.input_loaded => self.refresh_input(),
            DomainId::System if !self.default_apps_loaded => self.refresh_default_apps(),
            _ => {}
        }
    }

    pub fn refresh_audio(&mut self) {
        let topo = query_audio_topology();
        if let Some((vol, muted)) = sigv_sys::audio::read_audio_volume() {
            self.master_vol_pct = vol.min(120);
            self.master_muted = muted;
        } else if let Some(def) = topo.sinks.iter().find(|s| s.is_default).or(topo.sinks.first()) {
            self.master_vol_pct = def.volume_pct.min(120);
            self.master_muted = def.muted;
        }
        if let Some((vol, muted)) = sigv_sys::audio::read_mic_volume() {
            self.mic_vol_pct = vol.min(100);
            self.mic_muted = muted;
        } else if let Some(def) = topo
            .sources
            .iter()
            .find(|s| s.is_default)
            .or(topo.sources.first())
        {
            self.mic_vol_pct = def.volume_pct.min(100);
            self.mic_muted = def.muted;
        }
        self.audio_topo = topo;
        self.audio_loaded = true;
    }

    pub fn refresh_network(&mut self, rescan: bool) {
        if self.wakeup_tx.is_some() {
            self.spawn_async_network(
                if rescan {
                    "Scanning nearby Wi-Fi access points..."
                } else {
                    "Reading NetworkManager state..."
                },
                move || {
                    let state = query_network_state(rescan);
                    let count = state.wifi_list.len();
                    (
                        state,
                        Some(format!("Network state loaded · {count} AP(s)")),
                        "LIVE HARDWARE",
                    )
                },
            );
        } else {
            self.net_state = query_network_state(rescan);
            self.net_loaded = true;
            self.net_scanning = false;
        }
    }

    pub fn refresh_bluetooth(&mut self) {
        if self.wakeup_tx.is_some() {
            self.spawn_async_bluetooth("Reading Bluetooth adapter state...", || {
                let state = query_bluetooth_state();
                let count = state.devices.len();
                (
                    state,
                    Some(format!("Bluetooth state loaded · {count} device(s)")),
                    "LIVE HARDWARE",
                )
            });
        } else {
            self.bt_state = query_bluetooth_state();
            self.bt_loaded = true;
            self.bt_scan_busy = false;
        }
    }

    /// Number of discovered devices whose BlueZ name is just their address (unusable as a label).
    pub fn bt_unnamed_count(&self) -> usize {
        self.bt_state
            .devices
            .iter()
            .filter(|dev| bt_device_is_unnamed(dev))
            .count()
    }

    /// Devices in display order: connected, then paired, then named, then unnamed. Unnamed
    /// entries are hidden unless the user opts in. Indices stay tied to `bt_state.devices` so
    /// the `bt:dev:*` actions always target the row the user sees.
    fn start_bt_pairing(&mut self, mac: String, name: String) {
        let Some(wake) = self.wakeup_tx.clone() else {
            return;
        };
        self.cancel_bt_pairing_quietly();
        let session = self.bt_pair_seq;
        let (input_tx, input_rx) = mpsc::channel();
        self.bt_pair = Some(BtPairUi {
            name: name.clone(),
            prompt: BtPairPrompt::Waiting,
        });
        self.bt_pair_input.clear();
        self.bt_pair_tx = Some(input_tx);
        self.status_banner = Some(format!("Pairing {name}..."));
        self.status_tag = "PAIRING";
        let inbox = Arc::clone(&self.async_inbox);
        thread::spawn(move || {
            let notify_inbox = Arc::clone(&inbox);
            let notify_wake = wake.clone();
            let notify = move |prompt: BtPairPrompt| {
                if let Ok(mut q) = notify_inbox.lock() {
                    q.push(AsyncBackendMsg::BluetoothPairPrompt { session, prompt });
                }
                let _ = notify_wake.send("__async_inbox".to_string());
            };
            let mut outcome = run_pairing_session(&mac, &name, input_rx, notify);
            if outcome.ok {
                // Make trust/connect durable via native BlueZ D-Bus before refreshing.
                let trusted = bt_device_action(&mac, "trust");
                let connected = bt_device_action(&mac, "connect");
                match (trusted, connected) {
                    (true, true) => {}
                    (false, _) => {
                        outcome.message = format!("Paired {name} (warning: trust failed)");
                    }
                    (true, false) => {
                        outcome.message = format!("Paired & trusted {name} (connect pending)");
                    }
                }
            }
            notify_daemon_hardware_changed();
            let state = query_bluetooth_state();
            if let Ok(mut q) = inbox.lock() {
                q.push(AsyncBackendMsg::BluetoothPairFinished {
                    session,
                    state,
                    message: outcome.message,
                    ok: outcome.ok,
                });
            }
            let _ = wake.send("__async_inbox".to_string());
        });
    }

    fn cancel_bt_pairing_quietly(&mut self) {
        if let Some(tx) = self.bt_pair_tx.take() {
            let _ = tx.send("__cancel__".into());
        }
        self.bt_pair_seq = self.bt_pair_seq.wrapping_add(1);
        self.bt_pair = None;
        self.bt_pair_input.clear();
    }

    pub fn cancel_bt_pairing(&mut self) {
        if self.bt_pair.is_some() {
            self.cancel_bt_pairing_quietly();
            self.status_banner = Some("Cancelling Bluetooth pairing...".into());
            self.status_tag = "PAIRING";
        }
    }

    pub fn bt_visible_devices(&self) -> Vec<(usize, &BtDevice)> {
        let mut items: Vec<(usize, &BtDevice)> = self
            .bt_state
            .devices
            .iter()
            .enumerate()
            .filter(|(_, dev)| self.bt_show_unnamed || !bt_device_is_unnamed(dev))
            .collect();
        items.sort_by(|(_, a), (_, b)| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| b.paired.cmp(&a.paired))
                .then_with(|| bt_device_is_unnamed(a).cmp(&bt_device_is_unnamed(b)))
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });
        items
    }

    fn reload_config_from_disk(&mut self, notify_banner: bool) -> bool {
        let Ok(reloaded) = SigvConfig::load_from_dir(&self.config_dir) else {
            return false;
        };
        if !notify_banner && reloaded == self.config {
            return false;
        }
        self.config = reloaded;
        let (key, ext, tok) = resolve_chroma_cached(
            &self.config,
            &self.wallpapers,
            self.cached_extract_key.as_ref(),
            self.extraction.as_ref(),
        );
        self.cached_extract_key = key;
        self.extraction = ext;
        self.tokens = tok;
        self.cached_diffs = self.config.diff_from_defaults();
        self.cached_mod_keys = self
            .cached_diffs
            .iter()
            .map(|d| format!("{}::{}", d.file, d.key))
            .collect();
        if notify_banner {
            self.status_banner = Some("Reloaded modular TOML files from disk".into());
        }
        true
    }

    pub fn refresh_power(&mut self) {
        let p = query_power_state();
        if p.live && !p.active_profile.is_empty() {
            self.config.power.profile = p.active_profile.clone();
        }
        if p.live
            && let Some(pct) = p.charge_threshold_pct
        {
            self.config.power.charge_limit_enabled = pct <= 85;
            self.config.power.charge_limit_pct = pct;
        }
        self.power_sys = p;
        self.power_loaded = true;
    }

    pub fn refresh_input(&mut self) {
        self.input_sys = query_input_state();
        self.input_loaded = true;
    }

    pub fn refresh_default_apps(&mut self) {
        self.default_apps = query_default_apps();
        self.default_apps_loaded = true;
    }

    /// Eased `0.0..=1.0` progress for the live Motion curve caliper preview (`None` at rest).
    pub fn motion_preview_progress(&self, now: Instant) -> Option<f32> {
        let started = self.motion_preview_started?;
        let spec = self.motion_spec();
        let dur_ms = spec.scaled_ms(if self.motion_edit_exit {
            spec.exit_ms
        } else {
            spec.enter_ms
        });
        if dur_ms <= 1.0 {
            return Some(1.0);
        }
        let elapsed_ms = now.saturating_duration_since(started).as_secs_f32() * 1000.0;
        let u = (elapsed_ms / dur_ms).clamp(0.0, 1.0);
        let curve = if self.motion_edit_exit {
            spec.exit_curve
        } else {
            spec.enter_curve
        };
        Some(curve.sample(u).clamp(0.0, 1.0))
    }

    #[cfg(test)]
    pub fn inject_mock_backends(&mut self) {
        self.audio_topo = sigv_sys::settings_sys::mock_audio_topology();
        self.audio_loaded = true;
        self.master_vol_pct = 68;
        self.master_muted = false;
        self.mic_vol_pct = 80;
        self.mic_muted = false;
        self.net_state = sigv_sys::settings_sys::mock_network_state();
        self.net_loaded = true;
        self.bt_state = sigv_sys::settings_sys::mock_bluetooth_state();
        self.bt_loaded = true;
        self.power_sys = sigv_sys::settings_sys::mock_power_state();
        self.power_loaded = true;
        self.input_sys = sigv_sys::settings_sys::mock_input_state();
        self.input_loaded = true;
        self.default_apps = sigv_sys::settings_sys::mock_default_apps();
        self.default_apps_loaded = true;
    }

    fn spawn_async_network<F>(&mut self, busy_msg: &str, job: F)
    where
        F: FnOnce() -> (NetworkState, Option<String>, &'static str) + Send + 'static,
    {
        if let Some(tx) = self.wakeup_tx.clone() {
            self.net_scanning = true;
            self.status_banner = Some(busy_msg.to_string());
            self.status_tag = "WORKING";
            let inbox = Arc::clone(&self.async_inbox);
            thread::spawn(move || {
                let (state, banner, tag) = job();
                if let Ok(mut q) = inbox.lock() {
                    q.push(AsyncBackendMsg::Network { state, banner, tag });
                }
                let _ = tx.send("__async_inbox".to_string());
            });
        } else {
            let (state, banner, tag) = job();
            self.net_state = state;
            self.net_loaded = true;
            self.net_scanning = false;
            if let Some(b) = banner {
                self.status_banner = Some(b);
                self.status_tag = tag;
            }
        }
    }

    fn spawn_async_bluetooth<F>(&mut self, busy_msg: &str, job: F)
    where
        F: FnOnce() -> (BluetoothState, Option<String>, &'static str) + Send + 'static,
    {
        if let Some(tx) = self.wakeup_tx.clone() {
            self.bt_scan_busy = true;
            self.status_banner = Some(busy_msg.to_string());
            self.status_tag = "WORKING";
            let inbox = Arc::clone(&self.async_inbox);
            thread::spawn(move || {
                let (state, banner, tag) = job();
                if let Ok(mut q) = inbox.lock() {
                    q.push(AsyncBackendMsg::Bluetooth { state, banner, tag });
                }
                let _ = tx.send("__async_inbox".to_string());
            });
        } else {
            let (state, banner, tag) = job();
            self.bt_state = state;
            self.bt_loaded = true;
            self.bt_scan_busy = false;
            if let Some(b) = banner {
                self.status_banner = Some(b);
                self.status_tag = tag;
            }
        }
    }

    fn weather_input_mut(&mut self, field: WeatherField) -> &mut String {
        match field {
            WeatherField::City => &mut self.weather_city_input,
            WeatherField::Lat => &mut self.weather_lat_input,
            WeatherField::Lon => &mut self.weather_lon_input,
        }
    }

    fn spawn_weather_geocode(&mut self) {
        let raw = self.weather_city_input.trim();
        let query = raw
            .split(',')
            .next()
            .unwrap_or(raw)
            .trim()
            .chars()
            .take(64)
            .collect::<String>();
        if query.is_empty() {
            self.status_banner = Some("Enter a city name to search".into());
            self.status_tag = "GEOCODE";
            return;
        }
        self.status_banner = Some(format!("Searching Open-Meteo geocoder for '{query}'..."));
        self.status_tag = "GEOCODE";
        let inbox = Arc::clone(&self.async_inbox);
        let tx = self.wakeup_tx.clone();
        thread::spawn(move || {
            let result = geocode_weather_city(&query);
            if let Ok(mut q) = inbox.lock() {
                q.push(AsyncBackendMsg::WeatherGeocode(result));
            }
            if let Some(tx) = tx {
                let _ = tx.send("__async_inbox".to_string());
            }
        });
    }

    fn spawn_weather_detect(&mut self) {
        self.status_banner = Some("Detecting location via ipinfo.io...".into());
        self.status_tag = "GEOIP";
        let inbox = Arc::clone(&self.async_inbox);
        let tx = self.wakeup_tx.clone();
        thread::spawn(move || {
            let result = detect_weather_location();
            if let Ok(mut q) = inbox.lock() {
                q.push(AsyncBackendMsg::WeatherLocation(result));
            }
            if let Some(tx) = tx {
                let _ = tx.send("__async_inbox".to_string());
            }
        });
    }

    fn drain_async_inbox(&mut self) -> bool {
        let msgs: Vec<AsyncBackendMsg> = match self.async_inbox.lock() {
            Ok(mut q) => q.drain(..).collect(),
            Err(_) => return false,
        };
        if msgs.is_empty() {
            return false;
        }
        for msg in msgs {
            match msg {
                AsyncBackendMsg::Network { state, banner, tag } => {
                    self.net_state = state;
                    self.net_loaded = true;
                    self.net_scanning = false;
                    if let Some(b) = banner {
                        self.status_banner = Some(b);
                        self.status_tag = tag;
                    }
                    if self.net_resync_pending {
                        self.net_resync_pending = false;
                        if self.domain == DomainId::Network {
                            self.refresh_network(false);
                        } else {
                            self.net_loaded = false;
                        }
                    }
                }
                AsyncBackendMsg::BluetoothPairPrompt { session, prompt } => {
                    if session != self.bt_pair_seq {
                        continue;
                    }
                    let display_passkey = matches!(&prompt, BtPairPrompt::DisplayPasskey(_));
                    let name = self.bt_pair.as_mut().map(|pair| {
                        pair.prompt = prompt;
                        pair.name.clone()
                    });
                    if let Some(name) = name {
                        self.status_banner = Some(if display_passkey {
                            format!("Pairing {name} — type the passkey on the keyboard")
                        } else {
                            format!("Pairing {name} — response required")
                        });
                        self.status_tag = "PAIRING";
                    }
                }
                AsyncBackendMsg::BluetoothPairFinished { session, state, message, ok } => {
                    if session != self.bt_pair_seq {
                        continue;
                    }
                    self.bt_state = state;
                    self.bt_loaded = true;
                    self.bt_scan_busy = false;
                    self.bt_pair = None;
                    self.bt_pair_input.clear();
                    self.bt_pair_tx = None;
                    self.status_banner = Some(message);
                    self.status_tag = if ok { "LIVE HARDWARE" } else { "PAIRING FAILED" };
                }
                AsyncBackendMsg::Bluetooth { state, banner, tag } => {
                    self.bt_state = state;
                    self.bt_loaded = true;
                    self.bt_scan_busy = false;
                    if let Some(b) = banner {
                        self.status_banner = Some(b);
                        self.status_tag = tag;
                    }
                    if self.bt_resync_pending {
                        self.bt_resync_pending = false;
                        if self.domain == DomainId::Bluetooth {
                            self.refresh_bluetooth();
                        } else {
                            self.bt_loaded = false;
                        }
                    } else if self.bt_autoscan_after_load {
                        self.bt_autoscan_after_load = false;
                        if self.domain == DomainId::Bluetooth {
                            self.maybe_auto_scan_domain(DomainId::Bluetooth);
                        }
                    }
                }
                AsyncBackendMsg::Power { state, banner, tag } => {
                    if state.live
                        && let Some(pct) = state.charge_threshold_pct
                    {
                        self.config.power.charge_limit_enabled = pct <= 85;
                        self.config.power.charge_limit_pct = pct;
                    }
                    self.power_sys = state;
                    self.power_loaded = true;
                    if let Some(b) = banner {
                        self.status_banner = Some(b);
                        self.status_tag = tag;
                    }
                }
                AsyncBackendMsg::WallpaperFilePicked(path) => {
                    if path.is_file() {
                        self.config.theme.wallpaper = Some(path.clone());
                        if let Some(parent) = path.parent() {
                            let parent_buf = parent.to_path_buf();
                            if !self.config.theme.wallpaper_dirs.contains(&parent_buf) {
                                self.config.theme.wallpaper_dirs.push(parent_buf);
                            }
                        }
                        self.reload_wallpapers();
                        self.persist_and_refresh(format!(
                            "Selected wallpaper {}",
                            path.file_name().and_then(|s| s.to_str()).unwrap_or("image")
                        ));
                    }
                }
                AsyncBackendMsg::WeatherGeocode(result) => match result {
                    Ok((city, lat, lon)) => {
                        self.weather_city_input = city.clone();
                        self.weather_lat_input = format!("{lat:.4}");
                        self.weather_lon_input = format!("{lon:.4}");
                        self.weather_focus = None;
                        self.status_banner =
                            Some(format!("Found {city} ({lat:.4}, {lon:.4}) — review and APPLY"));
                        self.status_tag = "GEOCODE";
                    }
                    Err(err) => {
                        self.status_banner = Some(format!("City search failed: {err}"));
                        self.status_tag = "GEOCODE";
                    }
                },
                AsyncBackendMsg::WeatherLocation(result) => match result {
                    Ok((city, lat, lon)) => {
                        self.weather_city_input = city.clone();
                        self.weather_lat_input = format!("{lat:.4}");
                        self.weather_lon_input = format!("{lon:.4}");
                        self.weather_focus = None;
                        self.status_banner =
                            Some(format!("Detected {city} ({lat:.4}, {lon:.4}) — review and APPLY"));
                        self.status_tag = "GEOIP";
                    }
                    Err(err) => {
                        self.status_banner = Some(format!("Location detection failed: {err}"));
                        self.status_tag = "GEOIP";
                    }
                },
                AsyncBackendMsg::WallpaperDirPicked(dir) => {
                    if dir.is_dir() {
                        if !self.config.theme.wallpaper_dirs.contains(&dir) {
                            self.config.theme.wallpaper_dirs.push(dir.clone());
                        }
                        self.reload_wallpapers();
                        self.persist_and_refresh(format!("Added wallpaper folder {}", dir.display()));
                    }
                }
            }
        }
        true
    }

    pub fn reload_wallpapers(&mut self) {
        self.wallpapers = discover_wallpapers(&self.config);
        let max_page = self.wallpapers.len().saturating_sub(1) / 8;
        if self.wall_page > max_page {
            self.wall_page = max_page;
        }
    }

    fn spawn_file_dialog(&mut self, pick_dir: bool) {
        let Some(tx) = self.wakeup_tx.clone() else {
            return;
        };
        let inbox = Arc::clone(&self.async_inbox);
        let start_dir = self.primary_wallpaper_dir();
        let _ = std::thread::Builder::new()
            .name("sigv-wall-dialog".into())
            .spawn(move || {
                let chosen = run_native_picker_dialog(&start_dir, pick_dir);
                if let Some(path) = chosen
                    && let Ok(mut q) = inbox.lock()
                {
                    q.push(if pick_dir {
                        AsyncBackendMsg::WallpaperDirPicked(path)
                    } else {
                        AsyncBackendMsg::WallpaperFilePicked(path)
                    });
                    let _ = tx.send("__async_inbox".to_string());
                }
            });
    }

    pub fn default_user_wallpaper_dir(&self) -> PathBuf {
        std::env::var("HOME")
            .ok()
            .filter(|h| !h.is_empty())
            .map(|h| PathBuf::from(h).join("Pictures/Wallpapers"))
            .unwrap_or_else(|| PathBuf::from("Wallpapers"))
    }

    pub fn primary_wallpaper_dir(&self) -> PathBuf {
        for dir in &self.config.theme.wallpaper_dirs {
            if dir.is_dir() {
                return dir.clone();
            }
        }
        let user_default = self.default_user_wallpaper_dir();
        if user_default.is_dir() {
            return user_default;
        }
        if let Some(w) = self.wallpapers.first()
            && let Some(p) = w.path.parent()
        {
            return p.to_path_buf();
        }
        user_default
    }

    fn spawn_async_power<F>(&mut self, busy_msg: &str, job: F)
    where
        F: FnOnce() -> (PowerSysState, Option<String>, &'static str) + Send + 'static,
    {
        if let Some(tx) = self.wakeup_tx.clone() {
            self.status_banner = Some(busy_msg.to_string());
            self.status_tag = "WORKING";
            let inbox = Arc::clone(&self.async_inbox);
            thread::spawn(move || {
                let (state, banner, tag) = job();
                if let Ok(mut q) = inbox.lock() {
                    q.push(AsyncBackendMsg::Power { state, banner, tag });
                }
                let _ = tx.send("__async_inbox".to_string());
            });
        } else {
            let (state, banner, tag) = job();
            self.power_sys = state;
            self.power_loaded = true;
            if let Some(b) = banner {
                self.status_banner = Some(b);
                self.status_tag = tag;
            }
        }
    }

    pub fn motion_spec(&self) -> MotionSpec {
        let p = match self.config.motion.personality.trim().to_ascii_lowercase().as_str() {
            "tactical" | "tactical-snap" => MotionPersonality::TacticalSnap,
            "sculptural" | "sculptural-glide" => MotionPersonality::SculpturalGlide,
            "zero" | "zero-motion" => MotionPersonality::ZeroMotion,
            _ => MotionPersonality::SigvExpo,
        };
        let mut spec = MotionSpec::from_personality(p);
        let eb = self.config.motion.enter_bezier;
        let xb = self.config.motion.exit_bezier;
        spec.enter_curve = CubicBezier::clamped(eb[0], eb[1], eb[2], eb[3]);
        spec.exit_curve = CubicBezier::clamped(xb[0], xb[1], xb[2], xb[3]);
        spec.enter_ms = self.config.motion.enter_ms;
        spec.exit_ms = self.config.motion.exit_ms;
        spec.slow_scale = self.config.motion.slow_scale;
        spec
    }

    /// Eased `0.0` (collapsed) .. `1.0` (expanded) slide progress for the Right Contextual Inspector.
    pub fn inspector_progress(&self, now: Instant) -> f32 {
        let target = if self.inspector_open { 1.0 } else { 0.0 };
        let motion = self.motion_spec();
        let dur = motion.scaled_ms(if self.inspector_open {
            motion.enter_ms
        } else {
            motion.exit_ms
        });
        if dur <= 1.0 || (self.inspector_anim_from - target).abs() < 1e-4 {
            return target;
        }
        let elapsed = now
            .saturating_duration_since(self.inspector_anim_started)
            .as_secs_f32()
            * 1000.0;
        if elapsed >= dur {
            target
        } else {
            let u = (elapsed / dur).clamp(0.0, 1.0);
            let eased = if self.inspector_open {
                motion.enter_curve.sample(u)
            } else {
                motion.exit_curve.sample(u)
            };
            self.inspector_anim_from + (target - self.inspector_anim_from) * eased
        }
    }

    pub fn set_inspector(&mut self, open: bool, mode: InspectorMode, now: Instant) {
        self.inspector_mode = mode;
        if self.inspector_open != open {
            self.inspector_anim_from = self.inspector_progress(now);
            self.inspector_open = open;
            self.inspector_anim_started = now;
        }
    }

    pub fn toggle_inspector_mode(&mut self, mode: InspectorMode, now: Instant) {
        if self.inspector_open && self.inspector_mode == mode {
            self.set_inspector(false, mode, now);
        } else {
            self.set_inspector(true, mode, now);
        }
    }

    pub fn modified_diffs(&self) -> &[ConfigDiffEntry] {
        &self.cached_diffs
    }

    pub fn modified_keys(&self) -> &BTreeSet<String> {
        &self.cached_mod_keys
    }

    pub fn is_key_modified(&self, file: &str, key: &str) -> bool {
        self.cached_diffs
            .iter()
            .any(|d| d.file == file && d.key == key)
    }

    pub fn filtered_domains(&self) -> Vec<&'static DomainMeta> {
        let q = self.search_query.trim().to_ascii_lowercase();
        ALL_DOMAINS
            .iter()
            .filter(|d| {
                q.is_empty()
                    || d.name.to_ascii_lowercase().contains(&q)
                    || d.subtitle.to_ascii_lowercase().contains(&q)
                    || d.tags.contains(&q)
            })
            .collect()
    }

    /// Estimated vertical height of the active domain's scrollable canvas (for smooth scroll
    /// clamping and accurate architectural scrollbar thumb sizing).
    /// Resolve the active `eww` config directory while strictly respecting `SIGV_ISOLATED=1`.
    pub fn resolved_eww_dir(&self) -> PathBuf {
        if let Some(custom) = &self.config.widgets.eww_config_dir {
            return custom.clone();
        }
        if std::env::var_os("SIGV_ISOLATED").is_some() {
            return self
                .config_dir
                .parent()
                .unwrap_or(&self.config_dir)
                .join("eww");
        }
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
            && !xdg.trim().is_empty()
        {
            return PathBuf::from(xdg).join("eww");
        }
        if let Ok(home) = std::env::var("HOME")
            && !home.trim().is_empty()
        {
            return PathBuf::from(home).join(".config/eww");
        }
        self.config_dir
            .parent()
            .unwrap_or(&self.config_dir)
            .join("eww")
    }

    pub fn estimated_content_height(&self) -> f32 {
        match self.domain {
            DomainId::Appearance => {
                // Match the real scroll content: 106px per wallpaper row (96px tile + 10px gap),
                // plus header/swatches/folders (139), the controls + ecosystem sections (631),
                // and the scroll viewport's 20px top / 36px bottom padding.
                let visible_count = self.wallpapers.len().min(8);
                let rows = visible_count.div_ceil(4) as f32;
                let pager_h = if self.wallpapers.len() > 8 { 36.0 } else { 0.0 };
                let dir_ed_h = if self.wall_dir_editor_open { 50.0 } else { 0.0 };
                rows * 106.0 + pager_h + dir_ed_h + 826.0
            }
            // Measured at 1280x800 after the 6x2 launcher-mark rail landed in Section 01 and the
            // Night Light tile row joined the control-grid editor.
            DomainId::Surfaces => 1230.0,
            DomainId::Widgets => {
                let ics_h = (self.config.widgets.agenda_ics_urls.len() as f32) * 44.0;
                914.0 + ics_h
            }
            DomainId::Motion => 640.0,
            DomainId::Displays => {
                let modes_extra = self
                    .displays
                    .get(self.selected_display)
                    .map_or(0.0, |d| if !d.available_modes.is_empty() { 64.0 } else { 0.0 });
                let pos_extra = if self.displays.len() > 1 { 115.0 } else { 0.0 };
                // 24px safety covers subtitle re-wrapping on narrower settings windows
                // (e.g. the "Ease-in-out Fade" caption grows to two lines).
                let nightlight_extra = match self.config.nightlight.schedule {
                    NightLightSchedule::Time => 130.0,
                    NightLightSchedule::Solar => 65.0,
                    NightLightSchedule::Off => 0.0,
                };
                1067.0 + modes_extra + pos_extra + nightlight_extra
            }
            DomainId::Network => {
                let pass_h = if self.wifi_pass_ssid.is_some() { 112.0 } else { 0.0 };
                let aps_h = (self.net_state.wifi_list.len().min(10) as f32) * 56.0;
                let vpns_h = (self.net_state.vpns.len() as f32) * 56.0;
                300.0 + pass_h + aps_h + vpns_h
            }
            DomainId::Bluetooth => {
                let visible = self.bt_visible_devices().len();
                let pair_h = if self.bt_pair.is_some() { 132.0 } else { 0.0 };
                let shown = if self.bt_show_all_devices {
                    visible
                } else {
                    visible.min(10)
                };
                let filter_h = if self.bt_state.devices.is_empty() {
                    0.0
                } else {
                    40.0
                };
                320.0 + pair_h + filter_h + (shown as f32) * 56.0
            }
            DomainId::Audio => {
                let sinks_h = (self.audio_topo.sinks.len().max(1) as f32) * 56.0;
                let srcs_h = (self.audio_topo.sources.len().max(1) as f32) * 56.0;
                480.0 + sinks_h + srcs_h
            }
            DomainId::Input => 620.0,
            DomainId::Power => 760.0,
            DomainId::System => {
                let slots_h = (self.default_apps.slots.len() as f32) * 56.0;
                let exp_h = self
                    .expanded_app_slot
                    .and_then(|i| self.default_apps.slots.get(i))
                    .map_or(0.0, |s| (s.candidates.len().max(1) as f32) * 38.0 + 16.0);
                300.0 + slots_h + exp_h
            }
        }
    }

    pub fn max_canvas_scroll(&self) -> f32 {
        let vh = self.viewport_h.get().max(240.0);
        (self.estimated_content_height() - vh).max(0.0)
    }

    /// Quiet right-aligned live micro-telemetry string for the Left Navigation Rail.
    pub fn nav_telemetry(&self, id: DomainId) -> String {
        match id {
            DomainId::Network => {
                if !self.net_loaded {
                    "Wi-Fi".into()
                } else if !self.net_state.wifi_enabled {
                    "Off".into()
                } else if let Some(act) = self.net_state.wifi_list.iter().find(|w| w.active) {
                    let mut s: String = act.ssid.chars().take(10).collect();
                    if act.ssid.chars().count() > 10 {
                        s.push('…');
                    }
                    s
                } else if self.net_state.ethernet_status.starts_with("Connected") {
                    "Eth".into()
                } else {
                    "Ready".into()
                }
            }
            DomainId::Bluetooth => {
                if !self.bt_loaded {
                    "BlueZ".into()
                } else if !self.bt_state.powered {
                    "Off".into()
                } else if let Some(prof) = self.bt_state.codec_profiles.iter().find(|p| p.active) {
                    prof.label.clone()
                } else {
                    let conn = self.bt_state.devices.iter().filter(|d| d.connected).count();
                    if conn > 0 {
                        format!("{conn} conn")
                    } else {
                        "On".into()
                    }
                }
            }
            DomainId::Audio => {
                if self.master_muted {
                    "MUTE".into()
                } else {
                    format!("{}%", self.master_vol_pct)
                }
            }
            DomainId::Displays => {
                if let Some(d) = self.displays.get(self.selected_display) {
                    format!("{}× {:.2}x", self.displays.len(), d.scale)
                } else {
                    "1× 1.0x".into()
                }
            }
            DomainId::Input => self.accel_profile.clone(),
            DomainId::Power => {
                let p = self.config.power.profile.as_str();
                match p {
                    "power-saver" => "Saver".into(),
                    "performance" => "Perf".into(),
                    _ => "Bal".into(),
                }
            }
            DomainId::Appearance => format!(
                "{} · {}",
                if self.config.theme.polarity == Polarity::Dark {
                    "Dark"
                } else {
                    "Light"
                },
                if self.config.theme.material == Material::Blur {
                    "Blur"
                } else {
                    "Matte"
                }
            ),
            DomainId::Surfaces => match self.config.bar.form {
                BarForm::Rail => "Form A".into(),
                BarForm::TriIsland => "Form B".into(),
            },
            DomainId::Widgets => match self.config.widgets.style {
                WidgetStyle::Wireframe => "Wire".into(),
                WidgetStyle::Frosted => "Frost".into(),
                WidgetStyle::Matte => "Matte".into(),
            },
            DomainId::Motion => {
                if self.config.motion.personality.eq_ignore_ascii_case("custom") {
                    "Custom".into()
                } else {
                    self.motion_spec()
                        .personality
                        .display_name()
                        .split_whitespace()
                        .next()
                        .unwrap_or("Expo")
                        .into()
                }
            }
            DomainId::System => format!("{} mod", self.modified_diffs().len()),
        }
    }

    fn persist_and_refresh(&mut self, msg: impl Into<String>) {
        let (key, ext, tok) = resolve_chroma_cached(
            &self.config,
            &self.wallpapers,
            self.cached_extract_key.as_ref(),
            self.extraction.as_ref(),
        );
        self.cached_extract_key = key;
        self.extraction = ext;
        self.tokens = tok;
        self.cached_diffs = self.config.diff_from_defaults();
        self.cached_mod_keys = self
            .cached_diffs
            .iter()
            .map(|d| format!("{}::{}", d.file, d.key))
            .collect();
        match self.config.save_to_dir(&self.config_dir) {
            Ok(()) => {
                self.status_banner = Some(msg.into());
                self.status_tag = "HOT-RELOAD SYNCED";
            }
            Err(err) => {
                self.status_banner = Some(format!("Save error: {err}"));
                self.status_tag = "ERROR";
            }
        }
    }

    /// Niri config path derived from SIGV's config root (`<root>/sigv` → `<root>/niri/config.kdl`).
    /// Deriving it from `config_dir` keeps `--config-dir` / tests independent of the process env.
    fn niri_kdl_path(&self) -> PathBuf {
        self.config_dir
            .parent()
            .unwrap_or(&self.config_dir)
            .join("niri/config.kdl")
    }

    /// Return the active Blueprint Topology projection (frozen while a drag is in flight).
    pub fn topology_projection(&self, canvas_w: f32, canvas_h: f32) -> TopologyProjection {
        if let Some(drag) = &self.display_drag {
            drag.projection
        } else {
            TopologyProjection::from_displays(&self.displays, canvas_w, canvas_h)
        }
    }

    fn apply_all_display_positions(&self) {
        for d in &self.displays {
            let _ = self
                .niri_command()
                .args([
                    "msg",
                    "output",
                    &d.name,
                    "position",
                    "set",
                    &d.pos_x.to_string(),
                    &d.pos_y.to_string(),
                ])
                .spawn();
        }
    }

    /// Upsert all Niri output blocks into the managed `sigv-outputs` section. In an
    /// isolated sandbox this is only allowed inside the sandbox `XDG_CONFIG_HOME`.
    fn save_display_kdl(&mut self, reload: bool) -> Result<PathBuf, String> {
        let mut body = String::new();
        for d in &self.displays {
            let modeline = if d.use_custom_modeline {
                d.custom_modeline.as_deref()
            } else {
                None
            };
            body.push_str(&niri_kdl::format_output_block_with_options(
                &d.name,
                &d.mode,
                d.scale,
                d.pos_x,
                d.pos_y,
                &d.transform,
                &d.vrr_mode,
                d.primary,
                modeline,
            ));
        }
        let kdl_path = self.niri_kdl_path();
        if std::env::var("SIGV_ISOLATED").as_deref() == Ok("1") {
            let root = std::env::var("XDG_CONFIG_HOME").unwrap_or_default();
            let root = PathBuf::from(root);
            if root.as_os_str().is_empty() || !kdl_path.starts_with(&root) {
                return Err("isolated session: refusing to write outside XDG_CONFIG_HOME".into());
            }
        }
        let existing = std::fs::read_to_string(&kdl_path).unwrap_or_default();
        let updated = niri_kdl::upsert_managed_block(&existing, "sigv-outputs", &body);
        if let Some(parent) = kdl_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("create {}: {err}", parent.display()))?;
        }
        let tmp_path = kdl_path.with_extension(format!("kdl.sigv.{}.tmp", std::process::id()));
        std::fs::write(&tmp_path, updated)
            .map_err(|err| format!("write {}: {err}", tmp_path.display()))?;
        std::fs::rename(&tmp_path, &kdl_path)
            .map_err(|err| format!("rename {}: {err}", kdl_path.display()))?;
        if reload {
            let _ = self.niri_command()
                .args(["msg", "action", "load-config-file"])
                .status();
        }
        self.niri_kdl_health = inspect_local_niri_kdl();
        Ok(kdl_path)
    }

    fn handle_custom_action(&mut self, action: &str, now: Instant) -> bool {
        if let Some(key) = action.strip_prefix("nav:") {
            if let Some(dom) = DomainId::parse(key) {
                self.domain = dom;
                self.canvas_scroll = 0.0;
                self.search_focused = false;
                self.wifi_pass_ssid = None;
                self.wifi_pass_input.clear();
                self.ics_input_focused = false;
                self.eww_win_focused = false;
                self.wall_dir_focused = false;
                self.weather_focus = None;
                self.ensure_domain_hydrated(dom);
                self.maybe_auto_scan_domain(dom);
                return true;
            }
            return false;
        }
        if action == "search:focus" {
            self.weather_focus = None;
            self.search_focused = true;
            return true;
        }
        if action == "search:clear" {
            self.search_query.clear();
            self.search_focused = false;
            return true;
        }
        if action == "insp:stage" {
            self.toggle_inspector_mode(InspectorMode::LiveStage, now);
            return true;
        }
        if action == "insp:diff" {
            self.toggle_inspector_mode(InspectorMode::ConfigDiff, now);
            return true;
        }
        if action == "insp:tab_stage" {
            self.set_inspector(true, InspectorMode::LiveStage, now);
            return true;
        }
        if action == "insp:tab_diff" {
            self.set_inspector(true, InspectorMode::ConfigDiff, now);
            return true;
        }
        if action == "insp:close" {
            self.set_inspector(false, self.inspector_mode, now);
            return true;
        }

        // Appearance actions
        if action == "wall:page:prev" {
            self.wall_page = self.wall_page.saturating_sub(1);
            return true;
        }
        if action == "wall:page:next" {
            let max_page = self.wallpapers.len().saturating_sub(1) / 8;
            if self.wall_page < max_page {
                self.wall_page += 1;
            }
            return true;
        }
        if action == "wall:refresh" {
            self.reload_wallpapers();
            self.status_banner = Some(format!("Indexed {} wallpaper(s)", self.wallpapers.len()));
            self.status_tag = "WALLPAPERS";
            return true;
        }
        if action == "wall:open_folder" {
            let target = self.primary_wallpaper_dir();
            if !target.exists() {
                let _ = std::fs::create_dir_all(&target);
            }
            let opener = if binary_in_path("dolphin") {
                "dolphin"
            } else {
                "xdg-open"
            };
            let _ = Command::new(opener)
                .arg(&target)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
            self.status_banner = Some(format!("Opened {}", target.display()));
            self.status_tag = "DOLPHIN";
            return true;
        }
        if action == "wall:create_default_dir" {
            let target = self.default_user_wallpaper_dir();
            match std::fs::create_dir_all(&target) {
                Ok(_) => {
                    if !self.config.theme.wallpaper_dirs.contains(&target) {
                        self.config.theme.wallpaper_dirs.push(target.clone());
                    }
                    self.reload_wallpapers();
                    self.persist_and_refresh(format!("Created {}", target.display()));
                }
                Err(err) => {
                    self.status_banner = Some(format!("Could not create folder: {err}"));
                    self.status_tag = "ERROR";
                }
            }
            return true;
        }
        if action == "wall:pick_file" {
            if binary_in_path("kdialog") || binary_in_path("zenity") {
                self.spawn_file_dialog(false);
                self.status_banner = Some("Opening image picker dialog...".into());
                self.status_tag = "WALLPAPERS";
            } else {
                self.wall_dir_editor_open = true;
                self.wall_dir_focused = true;
                self.status_banner = Some("Enter a wallpaper directory path below".into());
                self.status_tag = "WALLPAPERS";
            }
            return true;
        }
        if action == "wall:dir:toggle_add" {
            self.wall_dir_editor_open = !self.wall_dir_editor_open;
            self.wall_dir_focused = self.wall_dir_editor_open;
            self.search_focused = false;
            self.ics_input_focused = false;
            self.eww_win_focused = false;
            return true;
        }
        if action == "wall:dir:browse" {
            if binary_in_path("kdialog") || binary_in_path("zenity") {
                self.spawn_file_dialog(true);
                self.status_banner = Some("Opening folder picker dialog...".into());
                self.status_tag = "WALLPAPERS";
            } else {
                self.wall_dir_focused = true;
                self.status_banner = Some("Type a directory path and click ADD DIR".into());
                self.status_tag = "WALLPAPERS";
            }
            return true;
        }
        if action == "wall:dir:focus" {
            self.search_focused = false;
            self.ics_input_focused = false;
            self.eww_win_focused = false;
            self.weather_focus = None;
            self.wall_dir_focused = true;
            return true;
        }
        if action == "wall:dir:add" {
            let expanded = expand_tilde_path(self.wall_dir_input.trim());
            if expanded.is_dir() {
                if !self.config.theme.wallpaper_dirs.contains(&expanded) {
                    self.config.theme.wallpaper_dirs.push(expanded.clone());
                }
                self.wall_dir_input.clear();
                self.wall_dir_focused = false;
                self.wall_dir_editor_open = false;
                self.reload_wallpapers();
                self.persist_and_refresh(format!(
                    "Added folder {} ({} wallpapers)",
                    expanded.display(),
                    self.wallpapers.len()
                ));
            } else {
                self.status_banner = Some(format!("Directory not found: {}", expanded.display()));
                self.status_tag = "INVALID PATH";
            }
            return true;
        }
        if let Some(idx_s) = action.strip_prefix("wall:dir:remove:")
            && let Ok(idx) = idx_s.parse::<usize>()
            && idx < self.config.theme.wallpaper_dirs.len()
        {
            self.config.theme.wallpaper_dirs.remove(idx);
            self.reload_wallpapers();
            self.persist_and_refresh("Removed wallpaper folder");
            return true;
        }
        if let Some(idx_str) = action.strip_prefix("wall:")
            && let Ok(idx) = idx_str.parse::<usize>()
            && let Some(w) = self.wallpapers.get(idx)
        {
            let label = w.label.clone();
            self.config.theme.wallpaper = Some(w.path.clone());
            self.persist_and_refresh(format!("Wallpaper set to {label}"));
            return true;
        }
        if action == "theme:qt6ct" {
            self.config.theme.sync_qt6ct_theme = !self.config.theme.sync_qt6ct_theme;
            self.persist_and_refresh("Toggled isolated Qt6/Dolphin qt6ct theme sync");
            return true;
        }
        if action == "theme:wofi" {
            self.config.theme.sync_wofi_theme = !self.config.theme.sync_wofi_theme;
            self.persist_and_refresh("Toggled 0px OKLCH wofi & utility palette sync");
            return true;
        }
        if action == "theme:rebuild_dolphin" {
            let _ = Command::new("kbuildsycoca6")
                .arg("--noincremental")
                .env("XDG_MENU_PREFIX", "plasma-")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
            self.status_banner = Some("Rebuilding Dolphin KDE service cache (XDG_MENU_PREFIX=plasma-)".into());
            self.status_tag = "DOLPHIN";
            return true;
        }
        if let Some(pol) = action.strip_prefix("theme:pol:") {
            self.config.theme.polarity = if pol == "light" {
                Polarity::Light
            } else {
                Polarity::Dark
            };
            self.persist_and_refresh("Updated theme.toml polarity");
            return true;
        }
        if let Some(mat) = action.strip_prefix("theme:mat:") {
            self.config.theme.material = if mat == "matte" {
                Material::Matte
            } else {
                Material::Blur
            };
            self.persist_and_refresh("Updated theme.toml material");
            return true;
        }
        if let Some(sc) = action.strip_prefix("theme:scheme:") {
            self.config.theme.scheme = sc.to_string();
            self.persist_and_refresh(format!("Chroma scheme set to {sc}"));
            return true;
        }
        if let Some(gr) = action.strip_prefix("theme:grain:") {
            self.config.theme.grain_opacity = match gr {
                "0" => 0.0,
                "6" => 0.060,
                _ => 0.032,
            };
            self.persist_and_refresh("Updated mineral grain level");
            return true;
        }
        if action == "theme:outline" {
            self.config.theme.outline_1px = !self.config.theme.outline_1px;
            self.persist_and_refresh("Toggled 1px polarity outline");
            return true;
        }
        if let Some(font) = action.strip_prefix("theme:font:") {
            let preset = DisplayFontPreset::parse_id(font);
            self.config.theme.display_font = preset.id().to_string();
            self.config.lock.font_preset = preset.id().to_string();
            self.persist_and_refresh(format!("Display font set to {}", preset.display_name()));
            return true;
        }

        // Surfaces actions (Floating Bar + Lock)
        if let Some(form) = action.strip_prefix("bar:form:") {
            self.config.bar.form = if form == "tri" {
                BarForm::TriIsland
            } else {
                BarForm::Rail
            };
            self.persist_and_refresh("Updated bar.toml floating form");
            return true;
        }
        if action == "bar:bridge" {
            self.config.bar.tri_bridge = !self.config.bar.tri_bridge;
            self.persist_and_refresh("Toggled Form B 1px hairline bridge");
            return true;
        }
        if let Some(edge) = action.strip_prefix("bar:edge:") {
            self.config.bar.edge = match edge {
                "top" => BarEdge::Top,
                "left" => BarEdge::Left,
                _ => BarEdge::Bottom,
            };
            self.persist_and_refresh("Updated bar.toml screen edge");
            return true;
        }
        if let Some(mark) = action.strip_prefix("bar:mark:") {
            let icon = distro_icons::resolve(mark);
            self.config.bar.distro_mark = icon.id.to_string();
            self.persist_and_refresh(format!("Launcher mark set to {}", icon.name));
            return true;
        }
        if let Some(key) = action.strip_prefix("bar:tray:unpin:") {
            self.config
                .bar
                .pinned_tray_items
                .retain(|k| !k.eq_ignore_ascii_case(key));
            self.persist_and_refresh(format!("Unpinned tray app '{key}' into ^ drawer"));
            return true;
        }
        if action == "bar:tray:clear" {
            self.config.bar.pinned_tray_items.clear();
            self.persist_and_refresh("Folded all tray apps back into ^ drawer");
            return true;
        }
        if let Some(key) = action.strip_prefix("launcher:pin:remove:") {
            if let Some(list) = &mut self.config.controls.launcher_pinned_apps {
                list.retain(|k| !k.eq_ignore_ascii_case(key));
            }
            self.persist_and_refresh(format!("Removed '{key}' from launcher pins"));
            return true;
        }
        if action == "launcher:pin:reset" {
            self.config.controls.launcher_pinned_apps = None;
            self.persist_and_refresh("Restored automatic launcher pinned apps");
            return true;
        }
        if action == "lock:micro" {
            self.config.lock.stage1_micro_widgets = !self.config.lock.stage1_micro_widgets;
            self.persist_and_refresh("Toggled lock.toml Stage 1 micro-widgets");
            return true;
        }
        if let Some(sec_s) = action.strip_prefix("lock:timeout:")
            && let Ok(sec) = sec_s.parse::<u64>()
        {
            self.config.lock.inactivity_timeout_secs = sec;
            self.persist_and_refresh(format!("Lock Stage 2 timeout set to {sec}s"));
            return true;
        }
        if action == "nightlight:enabled" {
            self.config.nightlight.enabled = !self.config.nightlight.enabled;
            let state = if self.config.nightlight.enabled {
                "on"
            } else {
                "off"
            };
            self.persist_and_refresh(format!("Night Light {state} · saved to nightlight.toml"));
            return true;
        }
        if let Some(schedule) = action.strip_prefix("nightlight:schedule:") {
            if let Some(mode) = NightLightSchedule::parse(schedule) {
                self.config.nightlight.schedule = mode;
                self.persist_and_refresh(format!(
                    "Night Light schedule: {}",
                    mode.as_str().to_ascii_uppercase()
                ));
            }
            return true;
        }
        if let Some(rest) = action.strip_prefix("nightlight:start:")
            && let Ok(delta) = rest.parse::<i32>()
        {
            let cur = parse_clock(&self.config.nightlight.start).unwrap_or(21 * 60);
            let next = (cur as i32 + delta).rem_euclid(24 * 60) as u32;
            self.config.nightlight.start = format_clock(next);
            self.persist_and_refresh(format!("Night Light starts at {}", self.config.nightlight.start));
            return true;
        }
        if let Some(rest) = action.strip_prefix("nightlight:end:")
            && let Ok(delta) = rest.parse::<i32>()
        {
            let cur = parse_clock(&self.config.nightlight.end).unwrap_or(7 * 60);
            let next = (cur as i32 + delta).rem_euclid(24 * 60) as u32;
            self.config.nightlight.end = format_clock(next);
            self.persist_and_refresh(format!("Night Light ends at {}", self.config.nightlight.end));
            return true;
        }
        if let Some(raw) = action.strip_prefix("nightlight:temp:")
            && let Ok(kelvin) = raw.parse::<u16>()
        {
            self.config.nightlight.temperature = kelvin.clamp(2000, 6500);
            self.persist_and_refresh(format!("Night Light warmth {}K", self.config.nightlight.temperature));
            return true;
        }
        if let Some(raw) = action.strip_prefix("nightlight:fade:")
            && let Ok(minutes) = raw.parse::<u32>()
        {
            self.config.nightlight.transition_minutes = minutes.min(24 * 60);
            self.persist_and_refresh(format!(
                "Night Light ease-in-out fade: {}",
                if minutes == 0 {
                    "instant".to_string()
                } else {
                    format!("{minutes}m")
                }
            ));
            return true;
        }
        if let Some(rest) = action.strip_prefix("ctrl:tile:")
            && let Some((key, span_s)) = rest.rsplit_once(':')
            && let Ok(span) = span_s.parse::<u8>()
        {
            let msg = {
                let list = &mut self.config.controls.tiles;
                let existing = list.iter().position(|raw| {
                    let id = raw.split(':').next().unwrap_or("").trim();
                    id.eq_ignore_ascii_case(key)
                });
                if span == 0 {
                    if let Some(pos) = existing
                        && list.len() > 1
                    {
                        list.remove(pos);
                    }
                } else {
                    let entry = format!("{key}:{}", span.clamp(1, 2));
                    if let Some(pos) = existing {
                        list[pos] = entry;
                    } else {
                        list.push(entry);
                    }
                }
                format!("Updated controls.toml 4-unit grid ({} tiles)", list.len())
            };
            self.persist_and_refresh(msg);
            return true;
        }
        if action == "ctrl:slider:mic" {
            let msg = {
                let sliders = &mut self.config.controls.sliders;
                if let Some(pos) = sliders.iter().position(|s| s.eq_ignore_ascii_case("mic")) {
                    sliders.remove(pos);
                    "Hid Input (Mic) fader in sigv-control".to_string()
                } else {
                    let insert_at = sliders
                        .iter()
                        .position(|s| s.eq_ignore_ascii_case("brightness"))
                        .unwrap_or(sliders.len());
                    sliders.insert(insert_at, "mic".into());
                    "Added Input (Mic) fader to sigv-control".to_string()
                }
            };
            self.persist_and_refresh(msg);
            return true;
        }

        // Desktop Widgets actions
        if let Some(st) = action.strip_prefix("widget:style:") {
            self.config.widgets.style = match st {
                "frosted" => WidgetStyle::Frosted,
                "matte" => WidgetStyle::Matte,
                _ => WidgetStyle::Wireframe,
            };
            self.persist_and_refresh("Updated widgets.toml surface style");
            return true;
        }
        if action == "widget:occlusion" {
            self.config.widgets.occluded_auto_sleep = !self.config.widgets.occluded_auto_sleep;
            self.persist_and_refresh("Toggled widget occlusion auto-sleep");
            return true;
        }
        if action == "widget:clock" {
            self.config.widgets.builtin_clock = !self.config.widgets.builtin_clock;
            self.persist_and_refresh("Toggled Poster Clock widget");
            return true;
        }
        if action == "widget:agenda" {
            self.config.widgets.builtin_agenda = !self.config.widgets.builtin_agenda;
            self.persist_and_refresh("Toggled Agenda & Telemetry widget");
            return true;
        }
        if action == "widget:media" {
            self.config.widgets.builtin_media = !self.config.widgets.builtin_media;
            self.persist_and_refresh("Toggled Pixel-Aperture Album widget");
            return true;
        }
        if action == "widget:ics:focus" {
            self.search_focused = false;
            self.eww_win_focused = false;
            self.weather_focus = None;
            self.ics_input_focused = true;
            return true;
        }
        if action == "widget:ics:paste" {
            self.search_focused = false;
            self.eww_win_focused = false;
            self.ics_input_focused = true;
            if let Some(pasted) = read_wayland_clipboard() {
                self.ics_url_input = pasted.trim().chars().take(240).collect();
                self.status_banner = Some("Pasted .ics subscription URL from clipboard".into());
                self.status_tag = "CALENDAR";
            } else {
                self.status_banner = Some("Clipboard empty or wl-paste unavailable".into());
                self.status_tag = "CALENDAR";
            }
            return true;
        }
        if action == "widget:ics:add" {
            let trimmed = self.ics_url_input.trim().to_string();
            let low = trimmed.to_ascii_lowercase();
            if !(low.starts_with("https://")
                || low.starts_with("http://")
                || low.starts_with("webcal://")
                || low.starts_with("webcals://")
                || low.starts_with("file://"))
            {
                self.status_banner =
                    Some("Enter a valid https://, webcal://, or file:// .ics URL".into());
                self.status_tag = "INVALID URL";
                return true;
            }
            if !self
                .config
                .widgets
                .agenda_ics_urls
                .iter()
                .any(|u| u == &trimmed)
            {
                self.config.widgets.agenda_ics_urls.push(trimmed);
            }
            self.ics_url_input.clear();
            self.ics_input_focused = false;
            self.persist_and_refresh("Added read-only cloud .ics calendar feed");
            return true;
        }
        if let Some(idx_s) = action.strip_prefix("widget:ics:remove:")
            && let Ok(idx) = idx_s.parse::<usize>()
            && idx < self.config.widgets.agenda_ics_urls.len()
        {
            self.config.widgets.agenda_ics_urls.remove(idx);
            self.persist_and_refresh("Removed .ics calendar subscription");
            return true;
        }
        if let Some(mins_s) = action.strip_prefix("widget:ics:cadence:")
            && let Ok(mins) = mins_s.parse::<u32>()
        {
            self.config.widgets.agenda_ics_refresh_mins = mins.clamp(5, 1440);
            self.persist_and_refresh(format!("Cloud .ics refresh cadence set to {mins}m"));
            return true;
        }
        if action == "widget:ics:sync" {
            trigger_agenda_helper_refresh();
            self.status_banner = Some("Triggered read-only cloud .ics agenda refresh".into());
            self.status_tag = "SYNCING";
            return true;
        }
        if action == "widget:eww:bridge" {
            self.config.widgets.eww_bridge_enabled = !self.config.widgets.eww_bridge_enabled;
            self.persist_and_refresh("Toggled SIGV <-> eww token bridge");
            return true;
        }
        if action == "widget:eww:occlusion" {
            self.config.widgets.eww_sync_occlusion = !self.config.widgets.eww_sync_occlusion;
            self.persist_and_refresh("Toggled eww occlusion & lock state sync");
            return true;
        }
        if action == "widget:eww:win:focus" {
            self.search_focused = false;
            self.ics_input_focused = false;
            self.weather_focus = None;
            self.eww_win_focused = true;
            return true;
        }
        if action == "widget:eww:win:add" {
            let trimmed = self.eww_win_input.trim().to_string();
            if trimmed.is_empty() {
                self.status_banner = Some("Enter an eww window name (e.g. sigv-eww-status)".into());
                self.status_tag = "EWW BRIDGE";
                return true;
            }
            if !self
                .config
                .widgets
                .eww_managed_windows
                .iter()
                .any(|w| w == &trimmed)
            {
                self.config.widgets.eww_managed_windows.push(trimmed.clone());
            }
            self.eww_win_input.clear();
            self.eww_win_focused = false;
            self.persist_and_refresh(format!("Added managed eww window '{trimmed}'"));
            return true;
        }
        if let Some(name) = action.strip_prefix("widget:eww:win:remove:") {
            self.config
                .widgets
                .eww_managed_windows
                .retain(|w| w != name);
            self.persist_and_refresh(format!("Removed managed eww window '{name}'"));
            return true;
        }
        if let Some(field) = action.strip_prefix("widget:weather:focus:") {
            self.search_focused = false;
            self.ics_input_focused = false;
            self.eww_win_focused = false;
            self.wall_dir_focused = false;
            self.weather_focus = match field {
                "lat" => Some(WeatherField::Lat),
                "lon" => Some(WeatherField::Lon),
                _ => Some(WeatherField::City),
            };
            return true;
        }
        if action == "widget:weather:detect" {
            self.spawn_weather_detect();
            return true;
        }
        if action == "widget:weather:geocode" {
            self.spawn_weather_geocode();
            return true;
        }
        if action == "widget:weather:apply" {
            let city = {
                let trimmed = self.weather_city_input.trim();
                if trimmed.is_empty() {
                    "Local".to_string()
                } else {
                    trimmed.chars().take(48).collect()
                }
            };
            let lat = self.weather_lat_input.trim().parse::<f64>();
            let lon = self.weather_lon_input.trim().parse::<f64>();
            let (Ok(lat), Ok(lon)) = (lat, lon) else {
                self.status_banner = Some("Weather latitude/longitude must be decimal numbers".into());
                self.status_tag = "ERROR";
                return true;
            };
            if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
                self.status_banner =
                    Some("Latitude must be -90..90 and longitude -180..180".into());
                self.status_tag = "ERROR";
                return true;
            }
            self.config.widgets.weather_city = city.clone();
            self.config.widgets.weather_lat = lat;
            self.config.widgets.weather_lon = lon;
            self.weather_city_input = city.clone();
            self.weather_lat_input = format!("{lat:.4}");
            self.weather_lon_input = format!("{lon:.4}");
            self.weather_focus = None;
            self.persist_and_refresh(format!(
                "Weather location set to {city} ({lat:.4}, {lon:.4})"
            ));
            trigger_weather_helper_refresh();
            return true;
        }
        if action == "widget:eww:install_starter" {
            let target_dir = self.resolved_eww_dir();
            match install_eww_starter_template(&target_dir) {
                Ok(msg) => {
                    if !self
                        .config
                        .widgets
                        .eww_managed_windows
                        .iter()
                        .any(|w| w == "sigv-eww-status")
                    {
                        self.config
                            .widgets
                            .eww_managed_windows
                            .push("sigv-eww-status".into());
                    }
                    self.persist_and_refresh(msg);
                }
                Err(err) => {
                    self.status_banner = Some(format!("Starter install failed: {err}"));
                    self.status_tag = "ERROR";
                }
            }
            return true;
        }

        // Motion actions
        if let Some(preset) = action.strip_prefix("motion:preset:") {
            let p = match preset {
                "tactical" => MotionPersonality::TacticalSnap,
                "sculptural" => MotionPersonality::SculpturalGlide,
                "zero" => MotionPersonality::ZeroMotion,
                _ => MotionPersonality::SigvExpo,
            };
            let spec = MotionSpec::from_personality(p);
            self.config.motion.personality = preset.to_string();
            self.config.motion.enter_bezier = [
                spec.enter_curve.x1,
                spec.enter_curve.y1,
                spec.enter_curve.x2,
                spec.enter_curve.y2,
            ];
            self.config.motion.exit_bezier = [
                spec.exit_curve.x1,
                spec.exit_curve.y1,
                spec.exit_curve.x2,
                spec.exit_curve.y2,
            ];
            self.config.motion.enter_ms = spec.enter_ms;
            self.config.motion.exit_ms = spec.exit_ms;
            self.config.motion.shift_px = spec.shift_px;
            self.persist_and_refresh(format!("Motion personality set to {}", p.display_name()));
            return true;
        }

        // Displays actions (Live Niri IPC + managed config.kdl persistence)
        if action == "disp:refresh" {
            let kdl_path = self.niri_kdl_path();
            self.displays = discover_displays(&kdl_path);
            self.display_drag = None;
            if self.selected_display >= self.displays.len() {
                self.selected_display = 0;
            }
            self.status_banner = Some(format!(
                "Refreshed Niri outputs ({} connected)",
                self.displays.len()
            ));
            self.status_tag = "NIRI IPC";
            return true;
        }
        if let Some(idx_s) = action.strip_prefix("disp:select:")
            && let Ok(idx) = idx_s.parse::<usize>()
            && idx < self.displays.len()
        {
            self.selected_display = idx;
            return true;
        }
        if let Some(m_idx_s) = action.strip_prefix("disp:mode:")
            && let Ok(m_idx) = m_idx_s.parse::<usize>()
            && let Some(d) = self.displays.get_mut(self.selected_display)
            && let Some(mode_str) = d.available_modes.get(m_idx).cloned()
        {
            d.mode = mode_str.clone();
            let picked_modeline = d.custom_modeline.is_some()
                && d.custom_modeline_mode.as_deref() == Some(mode_str.as_str());
            d.use_custom_modeline = picked_modeline;
            recompute_logical_dims(d);
            let name = d.name.clone();
            if !picked_modeline {
                let _ = self
                    .niri_command()
                    .args(["msg", "output", &name, "mode", &mode_str])
                    .spawn();
            }
            match self.save_display_kdl(picked_modeline) {
                Ok(path) => {
                    self.status_banner = Some(if picked_modeline {
                        format!(
                            "Applied {name} custom modeline ({mode_str}) · saved {}",
                            path.display()
                        )
                    } else {
                        format!("Requested {name} mode {mode_str} · saved {}", path.display())
                    });
                    self.status_tag = "NIRI KDL";
                }
                Err(err) => {
                    self.status_banner =
                        Some(format!("Requested {name} mode {mode_str}; KDL: {err}"));
                    self.status_tag = "ERROR";
                }
            }
            return true;
        }
        if let Some(sc_s) = action.strip_prefix("disp:scale:")
            && let Ok(sc) = sc_s.parse::<f32>()
        {
            let clamped = ((sc.clamp(0.75, 3.0) * 100.0).round()) / 100.0;
            let Some(d) = self.displays.get_mut(self.selected_display) else {
                return false;
            };
            d.scale = clamped;
            recompute_logical_dims(d);
            let name = d.name.clone();
            let _ = self.niri_command()
                .args(["msg", "output", &name, "scale", &format!("{clamped}")])
                .spawn();
            match self.save_display_kdl(false) {
                Ok(path) => {
                    self.status_banner = Some(format!(
                        "Requested {name} scale {clamped:.2}x · saved {}",
                        path.display()
                    ));
                    self.status_tag = "NIRI KDL";
                }
                Err(err) => {
                    self.status_banner =
                        Some(format!("Requested {name} scale {clamped:.2}x; KDL: {err}"));
                    self.status_tag = "ERROR";
                }
            }
            return true;
        }
        if let Some(step_s) = action.strip_prefix("disp:scale_step:")
            && let Ok(delta) = step_s.parse::<f32>()
        {
            let Some(d) = self.displays.get_mut(self.selected_display) else {
                return false;
            };
            let next = (((d.scale + delta).clamp(0.75, 3.0) * 20.0).round()) / 20.0;
            d.scale = next;
            recompute_logical_dims(d);
            let name = d.name.clone();
            let _ = self.niri_command()
                .args(["msg", "output", &name, "scale", &format!("{next:.2}")])
                .spawn();
            match self.save_display_kdl(false) {
                Ok(path) => {
                    self.status_banner = Some(format!(
                        "Requested {name} scale {next:.2}x · saved {}",
                        path.display()
                    ));
                    self.status_tag = "NIRI KDL";
                }
                Err(err) => {
                    self.status_banner =
                        Some(format!("Requested {name} scale {next:.2}x; KDL: {err}"));
                    self.status_tag = "ERROR";
                }
            }
            return true;
        }
        if let Some(xform) = action.strip_prefix("disp:transform:")
            && let Some(d) = self.displays.get_mut(self.selected_display)
        {
            d.transform = xform.to_string();
            recompute_logical_dims(d);
            let name = d.name.clone();
            let _ = self.niri_command()
                .args(["msg", "output", &name, "transform", xform])
                .spawn();
            match self.save_display_kdl(false) {
                Ok(path) => {
                    self.status_banner = Some(format!(
                        "Requested {name} transform {xform} · saved {}",
                        path.display()
                    ));
                    self.status_tag = "NIRI KDL";
                }
                Err(err) => {
                    self.status_banner =
                        Some(format!("Requested {name} transform {xform}; KDL: {err}"));
                    self.status_tag = "ERROR";
                }
            }
            return true;
        }
        if let Some(vrr) = action.strip_prefix("disp:vrr:")
            && let Some(d) = self.displays.get_mut(self.selected_display)
        {
            d.vrr_mode = vrr.to_string();
            let name = d.name.clone();
            let mut cmd = self.niri_command();
            match vrr {
                "on-demand" => {
                    cmd.args(["msg", "output", &name, "vrr", "on", "--on-demand"]);
                }
                "on" => {
                    cmd.args(["msg", "output", &name, "vrr", "on"]);
                }
                _ => {
                    cmd.args(["msg", "output", &name, "vrr", "off"]);
                }
            }
            let _ = cmd.spawn();
            match self.save_display_kdl(false) {
                Ok(path) => {
                    self.status_banner = Some(format!(
                        "Requested {name} VRR {vrr} · saved {}",
                        path.display()
                    ));
                    self.status_tag = "NIRI KDL";
                }
                Err(err) => {
                    self.status_banner =
                        Some(format!("Requested {name} VRR {vrr}; KDL: {err}"));
                    self.status_tag = "ERROR";
                }
            }
            return true;
        }
        if action == "disp:set_primary" && self.selected_display < self.displays.len() {
            let name = self.displays[self.selected_display].name.clone();
            for (i, d) in self.displays.iter_mut().enumerate() {
                d.primary = i == self.selected_display;
            }
            normalize_display_positions(&mut self.displays);
            self.apply_all_display_positions();
            match self.save_display_kdl(true) {
                Ok(path) => {
                    self.status_banner = Some(format!(
                        "Primary set to {name} (0,0 + focus-at-startup) · saved {}",
                        path.display()
                    ));
                    self.status_tag = "NIRI KDL";
                }
                Err(err) => {
                    self.status_banner =
                        Some(format!("Primary set to {name}; KDL: {err}"));
                    self.status_tag = "ERROR";
                }
            }
            return true;
        }
        if let Some(pos_dir) = action.strip_prefix("disp:pos:")
            && self.displays.len() > 1
            && self.selected_display < self.displays.len()
        {
            let primary_idx = self
                .displays
                .iter()
                .position(|d| d.primary)
                .unwrap_or(0);
            let anchor_idx = if self.selected_display == primary_idx {
                self.displays
                    .iter()
                    .enumerate()
                    .find(|(i, _)| *i != self.selected_display)
                    .map(|(i, _)| i)
                    .unwrap_or(0)
            } else {
                primary_idx
            };
            let (ax, ay, aw, ah) = {
                let a = &self.displays[anchor_idx];
                (a.pos_x, a.pos_y, a.logical_w as i32, a.logical_h as i32)
            };
            {
                let d = &mut self.displays[self.selected_display];
                let (nx, ny) = match pos_dir {
                    "left" => (ax - d.logical_w as i32, ay),
                    "right" => (ax + aw, ay),
                    "above" => (ax, ay - d.logical_h as i32),
                    "below" => (ax, ay + ah),
                    _ => (d.pos_x, d.pos_y),
                };
                d.pos_x = nx;
                d.pos_y = ny;
            }
            normalize_display_positions(&mut self.displays);
            self.apply_all_display_positions();
            let (name, nx, ny) = {
                let d = &self.displays[self.selected_display];
                (d.name.clone(), d.pos_x, d.pos_y)
            };
            match self.save_display_kdl(false) {
                Ok(path) => {
                    self.status_banner = Some(format!(
                        "Placed {name} at ({nx}, {ny}) · saved {}",
                        path.display()
                    ));
                    self.status_tag = "NIRI KDL";
                }
                Err(err) => {
                    self.status_banner =
                        Some(format!("Placed {name} at ({nx}, {ny}); KDL: {err}"));
                    self.status_tag = "ERROR";
                }
            }
            return true;
        }
        if action == "disp:apply_kdl" {
            match self.save_display_kdl(true) {
                Ok(path) => {
                    self.status_banner = Some(format!(
                        "Saved managed output blocks to {} & reloaded Niri",
                        path.display()
                    ));
                    self.status_tag = "NIRI KDL";
                }
                Err(err) => {
                    self.status_banner = Some(format!("Failed to write Niri KDL: {err}"));
                    self.status_tag = "ERROR";
                }
            }
            return true;
        }

        // Audio device & mute actions (S2 Part 1)
        if let Some(idx_s) = action.strip_prefix("audio:sink:")
            && let Ok(idx) = idx_s.parse::<usize>()
            && let Some(node) = self.audio_topo.sinks.get(idx).cloned()
        {
            if self.audio_topo.live {
                let ok = set_default_audio_sink(&node.name);
                self.refresh_audio();
                let applied = self
                    .audio_topo
                    .sinks
                    .iter()
                    .any(|s| s.name == node.name && s.is_default);
                if ok && applied {
                    self.status_banner = Some(format!("Switched output device to {}", node.description));
                    self.status_tag = "LIVE HARDWARE";
                } else {
                    self.status_banner = Some(format!(
                        "Cannot switch output to {} (device unavailable)",
                        node.description
                    ));
                    self.status_tag = "UNAVAILABLE";
                }
            } else {
                for (i, s) in self.audio_topo.sinks.iter_mut().enumerate() {
                    s.is_default = i == idx;
                }
                self.master_vol_pct = node.volume_pct.min(120);
                self.master_muted = node.muted;
                self.status_banner = Some(format!("Output set to {} (mock)", node.description));
                self.status_tag = "ISOLATED MOCK";
            }
            return true;
        }
        if let Some(idx_s) = action.strip_prefix("audio:source:")
            && let Ok(idx) = idx_s.parse::<usize>()
            && let Some(node) = self.audio_topo.sources.get(idx).cloned()
        {
            if self.audio_topo.live {
                let ok = set_default_audio_source(&node.name);
                self.refresh_audio();
                let applied = self
                    .audio_topo
                    .sources
                    .iter()
                    .any(|s| s.name == node.name && s.is_default);
                if ok && applied {
                    self.status_banner = Some(format!("Switched input device to {}", node.description));
                    self.status_tag = "LIVE HARDWARE";
                } else {
                    self.status_banner = Some(format!(
                        "Cannot switch input to {} (device unavailable)",
                        node.description
                    ));
                    self.status_tag = "UNAVAILABLE";
                }
            } else {
                for (i, s) in self.audio_topo.sources.iter_mut().enumerate() {
                    s.is_default = i == idx;
                }
                self.mic_vol_pct = node.volume_pct.min(100);
                self.mic_muted = node.muted;
                self.status_banner = Some(format!("Input set to {} (mock)", node.description));
                self.status_tag = "ISOLATED MOCK";
            }
            return true;
        }

        // Network actions (S2 Part 1)
        if let Some(idx_s) = action.strip_prefix("net:connect:")
            && let Ok(idx) = idx_s.parse::<usize>()
            && let Some(wifi) = self.net_state.wifi_list.get(idx).cloned()
        {
            if !wifi.saved && wifi.security != "OPEN" {
                self.wifi_pass_ssid = Some(wifi.ssid.clone());
                self.wifi_pass_input.clear();
                self.search_focused = false;
                self.status_banner = Some(format!("Enter Wi-Fi passphrase for {} and press Enter", wifi.ssid));
                self.status_tag = "PASSPHRASE";
                return true;
            }
            if self.net_state.live {
                let ssid = wifi.ssid.clone();
                self.spawn_async_network(&format!("Connecting to {ssid}..."), move || {
                    let msg = match connect_wifi_network(&ssid, None) {
                        Ok(m) => m,
                        Err(e) => format!("Wi-Fi error: {e}"),
                    };
                    notify_daemon_hardware_changed();
                    let state = query_network_state(false);
                    (state, Some(msg), "LIVE HARDWARE")
                });
            } else {
                for w in &mut self.net_state.wifi_list {
                    w.active = w.ssid == wifi.ssid;
                    if w.active {
                        w.saved = true;
                    }
                }
                self.status_banner = Some(format!("Connected to {} (mock)", wifi.ssid));
                self.status_tag = "ISOLATED MOCK";
            }
            return true;
        }
        if let Some(idx_s) = action.strip_prefix("net:disconnect:")
            && let Ok(idx) = idx_s.parse::<usize>()
            && let Some(wifi) = self.net_state.wifi_list.get(idx).cloned()
        {
            if self.net_state.live {
                let ssid = wifi.ssid.clone();
                self.spawn_async_network(&format!("Disconnecting {ssid}..."), move || {
                    let ok = disconnect_wifi_network(&ssid);
                    notify_daemon_hardware_changed();
                    let state = query_network_state(false);
                    let msg = if ok {
                        format!("Disconnected from {ssid}")
                    } else {
                        format!("Failed to disconnect {ssid}")
                    };
                    (state, Some(msg), "LIVE HARDWARE")
                });
            } else {
                if let Some(w) = self.net_state.wifi_list.get_mut(idx) {
                    w.active = false;
                }
                self.status_banner = Some(format!("Disconnected {} (mock)", wifi.ssid));
                self.status_tag = "ISOLATED MOCK";
            }
            return true;
        }
        if let Some(idx_s) = action.strip_prefix("net:forget:")
            && let Ok(idx) = idx_s.parse::<usize>()
            && let Some(wifi) = self.net_state.wifi_list.get(idx).cloned()
        {
            if self.net_state.live {
                let ssid = wifi.ssid.clone();
                self.spawn_async_network(&format!("Forgetting {ssid}..."), move || {
                    let ok = forget_wifi_network(&ssid);
                    notify_daemon_hardware_changed();
                    let state = query_network_state(false);
                    let msg = if ok {
                        format!("Forgot saved network {ssid}")
                    } else {
                        format!("Failed to forget {ssid}")
                    };
                    (state, Some(msg), "LIVE HARDWARE")
                });
            } else {
                if let Some(w) = self.net_state.wifi_list.get_mut(idx) {
                    w.active = false;
                    w.saved = false;
                }
                self.status_banner = Some(format!("Forgot {} (mock)", wifi.ssid));
                self.status_tag = "ISOLATED MOCK";
            }
            return true;
        }
        if let Some(idx_s) = action.strip_prefix("net:vpn:")
            && let Ok(idx) = idx_s.parse::<usize>()
            && let Some(vpn) = self.net_state.vpns.get(idx).cloned()
        {
            let activate = !vpn.active;
            if self.net_state.live {
                let name = vpn.name.clone();
                self.spawn_async_network(
                    &format!("{} VPN {name}...", if activate { "Starting" } else { "Stopping" }),
                    move || {
                        let ok = toggle_vpn_connection(&name, activate);
                        notify_daemon_hardware_changed();
                        let state = query_network_state(false);
                        let msg = if ok {
                            format!(
                                "VPN {name} {}",
                                if activate { "connected" } else { "disconnected" }
                            )
                        } else {
                            format!("Failed to toggle VPN {name}")
                        };
                        (state, Some(msg), "LIVE HARDWARE")
                    },
                );
            } else {
                if let Some(v) = self.net_state.vpns.get_mut(idx) {
                    v.active = activate;
                }
                self.status_banner = Some(format!(
                    "VPN {} {} (mock)",
                    vpn.name,
                    if activate { "up" } else { "down" }
                ));
                self.status_tag = "ISOLATED MOCK";
            }
            return true;
        }

        // Bluetooth pairing-code prompt actions
        if action == "bt:pair:cancel" {
            self.cancel_bt_pairing();
            return true;
        }
        if action == "bt:pair:submit" {
            let Some(tx) = self.bt_pair_tx.clone() else {
                return false;
            };
            let code = std::mem::take(&mut self.bt_pair_input);
            if code.trim().is_empty() {
                self.status_banner = Some("Enter the pairing code before submitting".into());
                self.status_tag = "PAIRING";
                return true;
            }
            if let Some(pair) = self.bt_pair.as_mut() {
                pair.prompt = BtPairPrompt::Waiting;
            }
            let _ = tx.send(code.trim().to_string());
            self.status_banner = Some("Pairing code sent; waiting for the keyboard...".into());
            self.status_tag = "PAIRING";
            return true;
        }
        if action == "bt:pair:confirm" || action == "bt:pair:deny" {
            let Some(tx) = self.bt_pair_tx.clone() else {
                return false;
            };
            let answer = if action == "bt:pair:confirm" { "yes" } else { "no" };
            if let Some(pair) = self.bt_pair.as_mut() {
                pair.prompt = BtPairPrompt::Waiting;
            }
            let _ = tx.send(answer.to_string());
            self.status_banner = Some(if action == "bt:pair:confirm" {
                "Passkey confirmed; finishing pairing...".into()
            } else {
                "Passkey rejected".into()
            });
            self.status_tag = "PAIRING";
            return true;
        }

        // Bluetooth discovery-list filters (named/unnamed, top-10 cap)
        if action == "bt:filter:unnamed" {
            self.bt_show_unnamed = !self.bt_show_unnamed;
            return true;
        }
        if action == "bt:filter:all" {
            self.bt_show_all_devices = !self.bt_show_all_devices;
            return true;
        }

        // Bluetooth actions (S2 Part 1)
        if let Some(rest) = action.strip_prefix("bt:dev:")
            && let Some((verb, idx_s)) = rest.split_once(':')
            && let Ok(idx) = idx_s.parse::<usize>()
            && let Some(dev) = self.bt_state.devices.get(idx).cloned()
        {
            if self.bt_state.live {
                if verb == "pair" {
                    if !self.bt_state.daemon_reachable {
                        self.status_banner = Some(
                            "BlueZ daemon is not reachable. Start bluetooth.service first.".into(),
                        );
                        self.status_tag = "PAIRING FAILED";
                        return true;
                    }
                    self.start_bt_pairing(dev.mac.clone(), dev.name.clone());
                    return true;
                }
                let verb_s = verb.to_string();
                let mac = dev.mac.clone();
                let name = dev.name.clone();
                self.spawn_async_bluetooth(&format!("Bluetooth {verb_s} {name}..."), move || {
                    let ok = if verb_s == "pair" {
                        let p = bt_device_action(&mac, "pair");
                        let _ = bt_device_action(&mac, "trust");
                        let _ = bt_device_action(&mac, "connect");
                        p
                    } else {
                        bt_device_action(&mac, &verb_s)
                    };
                    notify_daemon_hardware_changed();
                    let state = query_bluetooth_state();
                    let msg = if ok {
                        format!("Bluetooth {verb_s} succeeded for {name}")
                    } else {
                        format!("Bluetooth {verb_s} failed for {name}")
                    };
                    (state, Some(msg), "LIVE HARDWARE")
                });
            } else {
                match verb {
                    "connect" => {
                        if let Some(d) = self.bt_state.devices.get_mut(idx) {
                            d.connected = true;
                            d.paired = true;
                        }
                    }
                    "disconnect" => {
                        if let Some(d) = self.bt_state.devices.get_mut(idx) {
                            d.connected = false;
                        }
                    }
                    "pair" => {
                        if let Some(d) = self.bt_state.devices.get_mut(idx) {
                            d.paired = true;
                            d.trusted = true;
                            d.connected = true;
                        }
                    }
                    "remove" => {
                        self.bt_state.devices.remove(idx);
                    }
                    _ => {}
                }
                self.status_banner = Some(format!("Bluetooth {verb} {} (mock)", dev.name));
                self.status_tag = "ISOLATED MOCK";
            }
            return true;
        }
        if let Some(idx_s) = action.strip_prefix("bt:codec:")
            && let Ok(idx) = idx_s.parse::<usize>()
            && let Some(prof) = self.bt_state.codec_profiles.get(idx).cloned()
        {
            if self.bt_state.live {
                let label = prof.label.clone();
                self.spawn_async_bluetooth(
                    &format!("Switching A2DP codec to {label}..."),
                    move || {
                        let ok = set_bt_card_profile(&prof.card_name, &prof.profile_id);
                        notify_daemon_hardware_changed();
                        let state = query_bluetooth_state();
                        let msg = if ok {
                            format!("Switched Bluetooth A2DP codec to {label}")
                        } else {
                            format!("Failed to switch Bluetooth codec to {label}")
                        };
                        (state, Some(msg), "LIVE HARDWARE")
                    },
                );
            } else {
                for (i, p) in self.bt_state.codec_profiles.iter_mut().enumerate() {
                    p.active = i == idx;
                }
                self.status_banner = Some(format!("Bluetooth codec set to {} (mock)", prof.label));
                self.status_tag = "ISOLATED MOCK";
            }
            return true;
        }

        // Default Apps accordion & selection (`apps:toggle:<slot>` / `apps:set:<slot>:<cand>`)
        if let Some(idx_s) = action.strip_prefix("apps:toggle:")
            && let Ok(s_idx) = idx_s.parse::<usize>()
            && s_idx < self.default_apps.slots.len()
        {
            self.expanded_app_slot = if self.expanded_app_slot == Some(s_idx) {
                None
            } else {
                Some(s_idx)
            };
            return true;
        }
        if let Some(rest) = action.strip_prefix("apps:set:")
            && let Some((s_str, c_str)) = rest.split_once(':')
            && let (Ok(s_idx), Ok(c_idx)) = (s_str.parse::<usize>(), c_str.parse::<usize>())
            && let Some(slot) = self.default_apps.slots.get(s_idx).cloned()
            && let Some(cand) = slot.candidates.get(c_idx).cloned()
        {
            if self.default_apps.writable {
                let ok = set_default_app_slot(&cand.desktop_id, &slot);
                self.refresh_default_apps();
                self.expanded_app_slot = None;
                self.status_banner = Some(if ok {
                    format!("Default {} set to {}", slot.label, cand.name)
                } else {
                    format!("Failed to update default {}", slot.label)
                });
                self.status_tag = "XDG-MIME";
            } else {
                if let Some(st) = self.default_apps.slots.get_mut(s_idx) {
                    st.current_id = cand.desktop_id;
                    st.current_name = cand.name.clone();
                }
                self.expanded_app_slot = None;
                self.status_banner = Some(format!(
                    "Default {} previewed as {} (isolated sandbox)",
                    slot.label, cand.name
                ));
                self.status_tag = "ISOLATED READ-ONLY";
            }
            return true;
        }

        if let Some(act) = action.strip_prefix("power:lid_ac:") {
            self.config.power.lid_action_ac = act.to_string();
            self.persist_and_refresh(format!("AC lid-close policy set to {act}"));
            return true;
        }
        if let Some(act) = action.strip_prefix("power:lid_bat:") {
            self.config.power.lid_action_battery = act.to_string();
            self.persist_and_refresh(format!("Battery lid-close policy set to {act}"));
            return true;
        }

        // Connectivity / Audio / Input / Power / Motion / System toggles
        match action {
            "net:wifi" => {
                let next = !self.net_state.wifi_enabled;
                if !next {
                    self.wifi_pass_ssid = None;
                    self.wifi_pass_input.clear();
                }
                if self.net_state.live {
                    self.spawn_async_network(
                        if next { "Enabling Wi-Fi radio & scanning..." } else { "Disabling Wi-Fi radio..." },
                        move || {
                            let ok = set_wifi_radio(next);
                            notify_daemon_hardware_changed();
                            let state = query_network_state(next);
                            if next {
                                notify_daemon_hardware_changed();
                            }
                            let msg = if ok {
                                if next {
                                    format!("Wi-Fi radio enabled · {} AP(s)", state.wifi_list.len())
                                } else {
                                    "Wi-Fi radio disabled".into()
                                }
                            } else {
                                "Failed to toggle Wi-Fi radio".into()
                            };
                            (state, Some(msg), "LIVE HARDWARE")
                        },
                    );
                } else {
                    self.net_state.wifi_enabled = next;
                    self.status_banner = Some(format!(
                        "Wi-Fi radio {} (mock)",
                        if next { "enabled" } else { "disabled" }
                    ));
                    self.status_tag = "ISOLATED MOCK";
                }
                true
            }
            "net:scan" => {
                let live = self.net_state.live;
                self.spawn_async_network("Scanning nearby Wi-Fi access points...", move || {
                    let state = query_network_state(true);
                    let count = state.wifi_list.len();
                    let tag = if live { "LIVE HARDWARE" } else { "ISOLATED MOCK" };
                    (state, Some(format!("Found {count} Wi-Fi network(s)")), tag)
                });
                true
            }
            "net:pass:cancel" => {
                self.wifi_pass_ssid = None;
                self.wifi_pass_input.clear();
                self.status_banner = Some("Cancelled Wi-Fi passphrase prompt".into());
                self.status_tag = "NETWORK";
                true
            }
            "net:pass:submit" => {
                let Some(ssid) = self.wifi_pass_ssid.take() else {
                    return false;
                };
                let pw = std::mem::take(&mut self.wifi_pass_input);
                if pw.is_empty() {
                    self.wifi_pass_ssid = Some(ssid);
                    self.status_banner = Some("Enter a passphrase before connecting".into());
                    self.status_tag = "PASSPHRASE";
                    return true;
                }
                if self.net_state.live {
                    self.spawn_async_network(&format!("Authenticating with {ssid}..."), move || {
                        let msg = match connect_wifi_network(&ssid, Some(&pw)) {
                            Ok(m) => m,
                            Err(e) => format!("Wi-Fi auth failed: {e}"),
                        };
                        notify_daemon_hardware_changed();
                        let state = query_network_state(false);
                        (state, Some(msg), "LIVE HARDWARE")
                    });
                } else {
                    for w in &mut self.net_state.wifi_list {
                        w.active = w.ssid == ssid;
                        if w.active {
                            w.saved = true;
                        }
                    }
                    self.status_banner = Some(format!("Connected to {ssid} (mock)"));
                    self.status_tag = "ISOLATED MOCK";
                }
                true
            }
            "bt:power" => {
                let next = !self.bt_state.powered;
                if self.bt_state.live {
                    self.spawn_async_bluetooth(
                        if next { "Powering on Bluetooth & scanning..." } else { "Powering off Bluetooth..." },
                        move || {
                            let ok = set_bt_powered(next);
                            notify_daemon_hardware_changed();
                            if ok && next {
                                thread::sleep(std::time::Duration::from_millis(300));
                                let _ = bt_scan_burst_secs(4);
                                notify_daemon_hardware_changed();
                            }
                            let state = query_bluetooth_state();
                            let msg = if ok {
                                if next {
                                    format!("Bluetooth powered on · {} device(s)", state.devices.len())
                                } else {
                                    "Bluetooth adapter powered off".into()
                                }
                            } else {
                                "Failed to toggle Bluetooth power".into()
                            };
                            (state, Some(msg), "LIVE HARDWARE")
                        },
                    );
                } else {
                    self.bt_state.powered = next;
                    if !next {
                        self.bt_state.discoverable = false;
                    }
                    self.status_banner = Some(format!(
                        "Bluetooth {} (mock)",
                        if next { "on" } else { "off" }
                    ));
                    self.status_tag = "ISOLATED MOCK";
                }
                true
            }
            "bt:discoverable" => {
                let next = !self.bt_state.discoverable;
                if self.bt_state.live {
                    self.spawn_async_bluetooth(
                        if next {
                            "Enabling Bluetooth discoverable..."
                        } else {
                            "Disabling Bluetooth discoverable..."
                        },
                        move || {
                            let ok = set_bt_discoverable(next);
                            let state = query_bluetooth_state();
                            let msg = if ok {
                                format!(
                                    "Bluetooth discoverable {}",
                                    if next { "enabled" } else { "disabled" }
                                )
                            } else {
                                "Failed to toggle Bluetooth discoverable".into()
                            };
                            (state, Some(msg), "LIVE HARDWARE")
                        },
                    );
                } else {
                    self.bt_state.discoverable = next;
                    self.status_banner = Some(format!(
                        "Bluetooth discoverable {} (mock)",
                        if next { "on" } else { "off" }
                    ));
                    self.status_tag = "ISOLATED MOCK";
                }
                true
            }
            "bt:scan" => {
                let live = self.bt_state.live;
                self.spawn_async_bluetooth("Scanning Bluetooth devices (5s burst)...", move || {
                    if live {
                        let _ = bt_scan_burst_secs(5);
                    }
                    let state = query_bluetooth_state();
                    let count = state.devices.len();
                    let tag = if live { "LIVE HARDWARE" } else { "ISOLATED MOCK" };
                    (state, Some(format!("Bluetooth scan complete · {count} device(s)")), tag)
                });
                true
            }
            "bt:refresh" => {
                let async_refresh = self.wakeup_tx.is_some();
                self.refresh_bluetooth();
                if !async_refresh {
                    self.status_banner = Some(format!(
                        "Refreshed Bluetooth state ({} device(s))",
                        self.bt_state.devices.len()
                    ));
                    self.status_tag = if self.bt_state.live { "LIVE HARDWARE" } else { "ISOLATED MOCK" };
                }
                true
            }
            "audio:refresh" => {
                self.refresh_audio();
                self.status_banner = Some(format!(
                    "Refreshed PipeWire topology ({} out · {} in)",
                    self.audio_topo.sinks.len(),
                    self.audio_topo.sources.len()
                ));
                self.status_tag = if self.audio_topo.live { "LIVE HARDWARE" } else { "ISOLATED MOCK" };
                true
            }
            "audio:mute" => {
                self.master_muted = !self.master_muted;
                if self.audio_topo.live {
                    sigv_sys::audio::set_audio_muted(self.master_muted);
                }
                if let Some(s) = self.audio_topo.sinks.iter_mut().find(|s| s.is_default) {
                    s.muted = self.master_muted;
                }
                self.status_banner = Some(if self.master_muted {
                    "Muted default output device".into()
                } else {
                    "Unmuted default output device".into()
                });
                self.status_tag = if self.audio_topo.live { "LIVE HARDWARE" } else { "ISOLATED MOCK" };
                true
            }
            "audio:mic_mute" => {
                self.mic_muted = !self.mic_muted;
                if self.audio_topo.live {
                    sigv_sys::audio::set_mic_muted(self.mic_muted);
                }
                if let Some(s) = self.audio_topo.sources.iter_mut().find(|s| s.is_default) {
                    s.muted = self.mic_muted;
                }
                self.status_banner = Some(if self.mic_muted {
                    "Muted default microphone".into()
                } else {
                    "Unmuted default microphone".into()
                });
                self.status_tag = if self.audio_topo.live { "LIVE HARDWARE" } else { "ISOLATED MOCK" };
                true
            }
            "audio:noise" => {
                self.noise_suppress = !self.noise_suppress;
                true
            }
            "audio:fft" => {
                self.config.controls.fft_enabled = !self.config.controls.fft_enabled;
                self.persist_and_refresh("Toggled 32-band media FFT");
                true
            }
            "audio:album_chroma" => {
                self.config.controls.per_track_album_chroma =
                    !self.config.controls.per_track_album_chroma;
                self.persist_and_refresh("Toggled Per-Track Album Chroma");
                true
            }
            "motion:curve:enter" => {
                self.motion_edit_exit = false;
                true
            }
            "motion:curve:exit" => {
                self.motion_edit_exit = true;
                true
            }
            "motion:handle:p1" => {
                self.active_bezier_handle = 1;
                true
            }
            "motion:handle:p2" => {
                self.active_bezier_handle = 2;
                true
            }
            "motion:preview" => {
                self.motion_preview_started = Some(now);
                true
            }
            "input:accel:flat" | "input:accel:adaptive" => {
                self.accel_profile = action.trim_start_matches("input:accel:").to_string();
                self.status_banner = Some(format!(
                    "Pointer profile staged ({}) · click Apply to Niri KDL to save",
                    self.accel_profile
                ));
                self.status_tag = "NIRI KDL";
                true
            }
            "input:natural" => {
                self.natural_scroll = !self.natural_scroll;
                self.status_banner = Some(format!(
                    "Natural scrolling {} · click Apply to Niri KDL to save",
                    if self.natural_scroll { "enabled" } else { "disabled" }
                ));
                self.status_tag = "NIRI KDL";
                true
            }
            "input:tap" => {
                self.tap_to_click = !self.tap_to_click;
                self.status_banner = Some(format!(
                    "Touchpad tap-to-click {} · click Apply to Niri KDL to save",
                    if self.tap_to_click { "enabled" } else { "disabled" }
                ));
                self.status_tag = "NIRI KDL";
                true
            }
            "input:apply_kdl" => {
                let block = niri_kdl::format_input_block(
                    &self.accel_profile,
                    self.accel_speed,
                    self.natural_scroll,
                    self.tap_to_click,
                );
                if std::env::var("SIGV_ISOLATED").as_deref() == Ok("1") || !self.input_sys.live {
                    self.status_banner = Some("Staged Niri input {} KDL block (isolated mock)".into());
                    self.status_tag = "ISOLATED MOCK";
                    return true;
                }
                let kdl_path = self.niri_kdl_path();
                let input_path = kdl_path
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join("sigv-input.kdl");
                if let Some(parent) = input_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Err(err) = std::fs::write(&input_path, &block) {
                    self.status_banner =
                        Some(format!("Failed to write {}: {err}", input_path.display()));
                    self.status_tag = "ERROR";
                    return true;
                }
                // Niri accepts only one `input {}` node per file, but merges included
                // nodes. Keep SIGV-owned input overrides in their own included file.
                let existing = std::fs::read_to_string(&kdl_path).unwrap_or_default();
                let updated = niri_kdl::ensure_input_include(&existing);
                if updated != existing
                    && let Err(err) = std::fs::write(&kdl_path, updated)
                {
                    self.status_banner =
                        Some(format!("Failed to write {}: {err}", kdl_path.display()));
                    self.status_tag = "ERROR";
                    return true;
                }
                let _ = self.niri_command()
                    .args(["msg", "action", "load-config-file"])
                    .status();
                self.niri_kdl_health = inspect_local_niri_kdl();
                self.status_banner = Some(format!(
                    "Applied managed input to {} & reloaded Niri",
                    input_path.display()
                ));
                self.status_tag = "NIRI KDL";
                true
            }
            "input:fcitx:toggle" => {
                if self.input_sys.live {
                    let _ = toggle_fcitx5_im();
                    self.refresh_input();
                    self.status_banner = Some(format!(
                        "Fcitx5 active engine: {}",
                        self.input_sys.fcitx5_im_name
                    ));
                    self.status_tag = "FCITX5";
                } else {
                    self.input_sys.fcitx5_state = if self.input_sys.fcitx5_state == 2 { 1 } else { 2 };
                    self.input_sys.fcitx5_im_name = if self.input_sys.fcitx5_state == 2 {
                        "pinyin".into()
                    } else {
                        "keyboard-us".into()
                    };
                    self.status_banner = Some(format!(
                        "Fcitx5 switched to {} (mock)",
                        self.input_sys.fcitx5_im_name
                    ));
                    self.status_tag = "ISOLATED MOCK";
                }
                true
            }
            "input:fcitx:config" => {
                if launch_fcitx5_configtool() {
                    self.status_banner = Some("Launched fcitx5-configtool".into());
                    self.status_tag = "FCITX5";
                } else {
                    self.status_banner = Some("fcitx5-configtool not found in PATH".into());
                    self.status_tag = "UNAVAILABLE";
                }
                true
            }
            "input:refresh" => {
                self.refresh_input();
                self.status_banner = Some(format!(
                    "Refreshed Fcitx5 status ({})",
                    self.input_sys.fcitx5_im_name
                ));
                self.status_tag = if self.input_sys.live { "FCITX5" } else { "ISOLATED MOCK" };
                true
            }
            "power:refresh" => {
                self.refresh_power();
                self.status_banner = Some(format!(
                    "Refreshed power profile ({})",
                    self.power_sys.active_profile
                ));
                self.status_tag = if self.power_sys.live { "LIVE HARDWARE" } else { "ISOLATED MOCK" };
                true
            }
            "power:profile:power-saver"
            | "power:profile:balanced"
            | "power:profile:performance" => {
                let prof = action.trim_start_matches("power:profile:").to_string();
                self.config.power.profile = prof.clone();
                if self.power_sys.live {
                    let ok = set_power_profile_sys(&prof);
                    notify_daemon_hardware_changed();
                    self.refresh_power();
                    self.persist_and_refresh(if ok {
                        format!("Applied power profile {prof}")
                    } else {
                        format!("Saved {prof} to power.toml (powerprofilesctl unavailable)")
                    });
                } else {
                    self.power_sys.active_profile = prof.clone();
                    self.persist_and_refresh(format!("Updated power.toml profile to {prof}"));
                }
                true
            }
            "power:limit80" => {
                self.config.power.charge_limit_enabled = !self.config.power.charge_limit_enabled;
                let target_pct = if self.config.power.charge_limit_enabled { 80 } else { 100 };
                self.config.power.charge_limit_pct = target_pct;
                self.persist_and_refresh(format!(
                    "Battery conservation {} ({target_pct}%)",
                    if self.config.power.charge_limit_enabled { "enabled" } else { "disabled" }
                ));
                if let Some(path) = self.power_sys.charge_threshold_path.clone() {
                    if self.power_sys.live {
                        self.spawn_async_power(
                            &format!("Applying {target_pct}% battery charge threshold..."),
                            move || {
                                let msg = match set_battery_charge_threshold(&path, target_pct) {
                                    Ok(m) => m,
                                    Err(e) => e,
                                };
                                let state = query_power_state();
                                (state, Some(msg), "LIVE HARDWARE")
                            },
                        );
                    } else {
                        self.power_sys.charge_threshold_pct = Some(target_pct);
                    }
                }
                true
            }
            "power:inhibit" => {
                self.config.power.inhibit_idle_lock = !self.config.power.inhibit_idle_lock;
                let on = self.config.power.inhibit_idle_lock;
                self.persist_and_refresh(if on {
                    "Keep Awake enabled (auto-lock & sleep inhibited)"
                } else {
                    "Keep Awake disabled (auto-lock & sleep active)"
                });
                true
            }
            "power:defer_media" => {
                self.config.power.defer_sleep_while_media =
                    !self.config.power.defer_sleep_while_media;
                self.persist_and_refresh("Updated media-deferred sleep policy in power.toml");
                true
            }
            "power:lock_sleep" => {
                self.config.power.lock_on_sleep = !self.config.power.lock_on_sleep;
                self.persist_and_refresh("Updated power.toml sleep/lid auto-lock policy");
                true
            }
            "power:dim:120" | "power:dim:180" | "power:dim:300" | "power:dim:0" => {
                if let Ok(sec) = action.trim_start_matches("power:dim:").parse::<u32>() {
                    self.config.power.idle_dim_secs = sec;
                    self.persist_and_refresh("Updated power.toml display dim timeout");
                }
                true
            }
            "power:idle:180" | "power:idle:300" | "power:idle:600" | "power:idle:0" => {
                if let Ok(sec) = action.trim_start_matches("power:idle:").parse::<u32>() {
                    self.config.power.idle_lock_secs = sec;
                    self.persist_and_refresh("Updated power.toml idle lock timeout");
                }
                true
            }
            "power:suspend:30" | "power:suspend:60" | "power:suspend:180" | "power:suspend:0" => {
                if let Ok(sec) = action.trim_start_matches("power:suspend:").parse::<u32>() {
                    self.config.power.idle_suspend_secs = sec;
                    self.persist_and_refresh("Updated power.toml suspend timeout");
                }
                true
            }
            "apps:refresh" => {
                self.refresh_default_apps();
                self.status_banner = Some("Refreshed xdg-mime default handlers".into());
                self.status_tag = if self.default_apps.live { "XDG-MIME" } else { "ISOLATED MOCK" };
                true
            }
            "sys:reset" => {
                let keep_wall = self.config.theme.wallpaper.clone();
                self.config = SigvConfig::default();
                self.config.theme.wallpaper = keep_wall;
                self.persist_and_refresh("Restored SIGV v2.0 defaults");
                true
            }
            "sys:reload" => {
                self.reload_config_from_disk(true);
                true
            }
            _ => false,
        }
    }
}

impl XdgWindowApp for SettingsApp {
    fn build(&self, logical_w: f32, logical_h: f32, _scale: f32, now: Instant) -> Element {
        build_settings_window(self, logical_w, logical_h, now)
    }

    fn tick(&mut self, now: Instant) -> bool {
        let mut changed = false;
        let target = if self.inspector_open { 1.0 } else { 0.0 };
        let cur = self.inspector_progress(now);
        if (cur - target).abs() < 0.002 && (self.inspector_anim_from - target).abs() >= 0.002 {
            self.inspector_anim_from = target;
            changed = true;
        }
        if let Some(started) = self.motion_preview_started {
            let spec = self.motion_spec();
            let dur = spec.scaled_ms(if self.motion_edit_exit {
                spec.exit_ms
            } else {
                spec.enter_ms
            });
            let elapsed = now.saturating_duration_since(started).as_secs_f32() * 1000.0;
            if elapsed >= dur + 220.0 {
                self.motion_preview_started = None;
                changed = true;
            }
        }
        changed
    }

    fn is_animating(&self, now: Instant) -> bool {
        if let Some(started) = self.motion_preview_started {
            let spec = self.motion_spec();
            let dur = spec.scaled_ms(if self.motion_edit_exit {
                spec.exit_ms
            } else {
                spec.enter_ms
            });
            if now.saturating_duration_since(started).as_secs_f32() * 1000.0 < dur + 220.0 {
                return true;
            }
        }
        let target = if self.inspector_open { 1.0 } else { 0.0 };
        let motion = self.motion_spec();
        let dur = motion.scaled_ms(if self.inspector_open {
            motion.enter_ms
        } else {
            motion.exit_ms
        });
        if dur <= 1.0 || (self.inspector_anim_from - target).abs() < 1e-4 {
            return false;
        }
        now.saturating_duration_since(self.inspector_anim_started)
            .as_secs_f32()
            * 1000.0
            < dur
    }

    fn on_click(&mut self, widget: WidgetId, now: Instant) -> bool {
        if let WidgetId::Custom(action) = widget {
            return self.handle_custom_action(&action, now);
        }
        false
    }

    fn on_external_message(&mut self, msg: String, _now: Instant) -> bool {
        if msg == "__async_inbox" {
            return self.drain_async_inbox();
        }
        if msg == "__config_changed" {
            return self.reload_config_from_disk(false);
        }
        if let Some(domain_key) = msg.strip_prefix("__sync_hw:") {
            match domain_key {
                "network" => {
                    if self.domain == DomainId::Network {
                        if self.net_scanning {
                            self.net_resync_pending = true;
                            return false;
                        }
                        self.refresh_network(false);
                        return true;
                    }
                    self.net_loaded = false;
                    return false;
                }
                "bluetooth" => {
                    if self.domain == DomainId::Bluetooth {
                        if self.bt_scan_busy {
                            self.bt_resync_pending = true;
                            return false;
                        }
                        self.refresh_bluetooth();
                        return true;
                    }
                    self.bt_loaded = false;
                    return false;
                }
                "power" => {
                    if self.domain == DomainId::Power {
                        self.refresh_power();
                        return true;
                    }
                    self.power_loaded = false;
                    return false;
                }
                "audio" => {
                    if self.domain == DomainId::Audio {
                        self.refresh_audio();
                        return true;
                    }
                    self.audio_loaded = false;
                    return false;
                }
                _ => return false,
            }
        }
        if let Some(domain) = DomainId::parse(&msg) {
            self.domain = domain;
            self.canvas_scroll = 0.0;
            self.search_focused = false;
            self.wifi_pass_ssid = None;
            self.wifi_pass_input.clear();
            match domain {
                DomainId::Audio => self.refresh_audio(),
                DomainId::Network => {
                    self.refresh_network(false);
                    self.maybe_auto_scan_domain(domain);
                }
                DomainId::Bluetooth => {
                    if self.wakeup_tx.is_some() {
                        self.bt_autoscan_after_load = true;
                    }
                    self.refresh_bluetooth();
                    self.maybe_auto_scan_domain(domain);
                }
                DomainId::Power => self.refresh_power(),
                DomainId::Input => self.refresh_input(),
                DomainId::System => self.refresh_default_apps(),
                _ => {}
            }
            if !self.net_scanning && !self.bt_scan_busy {
                self.status_banner = Some(format!("Opened {} via control center", domain.meta().name));
                self.status_tag = "DEEP LINK";
            }
            return true;
        }
        false
    }

    fn on_drag(&mut self, widget: WidgetId, fraction_x: f32, _now: Instant) -> bool {
        let WidgetId::Custom(name) = widget else {
            return false;
        };
        let f = fraction_x.clamp(0.0, 1.0);
        match name.as_str() {
            "fader:blur_radius" => {
                let val = (f * 40.0).round() as u32;
                if self.config.theme.blur_radius_px != val {
                    self.config.theme.blur_radius_px = val;
                    self.persist_and_refresh(format!("Blur radius set to {val}px"));
                    return true;
                }
                false
            }
            "fader:master_vol" => {
                let val = (f * 100.0).round() as u32;
                if self.master_vol_pct != val {
                    self.master_vol_pct = val;
                    if self.audio_topo.live {
                        sigv_sys::audio::set_audio_volume_pct(val);
                    }
                    if let Some(s) = self.audio_topo.sinks.iter_mut().find(|s| s.is_default) {
                        s.volume_pct = val;
                    }
                    return true;
                }
                false
            }
            "fader:mic_vol" => {
                let val = (f * 100.0).round() as u32;
                if self.mic_vol_pct != val {
                    self.mic_vol_pct = val;
                    if self.audio_topo.live {
                        sigv_sys::audio::set_mic_volume_pct(val);
                    }
                    if let Some(s) = self.audio_topo.sources.iter_mut().find(|s| s.is_default) {
                        s.volume_pct = val;
                    }
                    return true;
                }
                false
            }
            "fader:brightness" => {
                let val = (1.0 + f * 99.0).round() as u32;
                if self.brightness_pct != val {
                    self.brightness_pct = val;
                    sigv_sys::audio::set_backlight_pct(val);
                    return true;
                }
                false
            }
            "fader:overdrive" => {
                let val = (70.0 + f * 50.0).round() as u32;
                if self.config.controls.overdrive_threshold_pct != val {
                    self.config.controls.overdrive_threshold_pct = val;
                    self.persist_and_refresh(format!("Overdrive warning threshold set to {val}%"));
                    return true;
                }
                false
            }
            "fader:motion_enter_ms" => {
                let val = ((f * 400.0) / 5.0).round() as u32 * 5;
                if self.config.motion.enter_ms != val {
                    self.config.motion.enter_ms = val;
                    self.config.motion.personality = "custom".into();
                    return true;
                }
                false
            }
            "fader:motion_exit_ms" => {
                let val = ((f * 320.0) / 5.0).round() as u32 * 5;
                if self.config.motion.exit_ms != val {
                    self.config.motion.exit_ms = val;
                    self.config.motion.personality = "custom".into();
                    return true;
                }
                false
            }
            "fader:motion_shift_px" => {
                let val = (f * 32.0).round();
                if (self.config.motion.shift_px - val).abs() >= 0.5 {
                    self.config.motion.shift_px = val;
                    self.config.motion.personality = "custom".into();
                    return true;
                }
                false
            }
            "fader:accel_speed" => {
                let val = (((f * 2.0 - 1.0) * 20.0).round() / 20.0).clamp(-1.0, 1.0);
                if (self.accel_speed - val).abs() >= 0.01 {
                    self.accel_speed = val;
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    fn on_drag_2d(
        &mut self,
        widget: WidgetId,
        fraction_x: f32,
        fraction_y: f32,
        is_press: bool,
        _now: Instant,
    ) -> bool {
        let WidgetId::Custom(name) = widget else {
            return false;
        };
        if name == "pad2d:canvas_scrollbar" {
            let max_s = self.max_canvas_scroll();
            if max_s <= 1.0 {
                return false;
            }
            let next = (fraction_y.clamp(0.0, 1.0) * max_s).clamp(0.0, max_s);
            if (next - self.canvas_scroll).abs() > 0.5 {
                self.canvas_scroll = next;
                return true;
            }
            return false;
        }
        if name == "pad2d:displays_topology" {
            if self.displays.is_empty() {
                return false;
            }
            let (cw, ch) = self.topo_canvas_size.get();
            let cx = fraction_x.clamp(0.0, 1.0) * cw;
            let cy = fraction_y.clamp(0.0, 1.0) * ch;
            if is_press {
                let proj = TopologyProjection::from_displays(&self.displays, cw, ch);
                // Prefer hitting the currently selected display on edge tie; otherwise check all.
                let mut hit_idx: Option<usize> = None;
                for i in (0..self.displays.len()).rev() {
                    let (rx, ry, rw, rh) = proj.rect_for(&self.displays[i]);
                    if cx >= rx && cx <= rx + rw && cy >= ry && cy <= ry + rh {
                        hit_idx = Some(i);
                        break;
                    }
                }
                let Some(idx) = hit_idx else {
                    self.display_drag = None;
                    return false;
                };
                self.selected_display = idx;
                let (wx, wy) = proj.canvas_to_world(cx, cy);
                let d = &self.displays[idx];
                self.display_drag = Some(DisplayDragState {
                    idx,
                    grab_offset_x: wx - d.pos_x as f32,
                    grab_offset_y: wy - d.pos_y as f32,
                    start_x: d.pos_x,
                    start_y: d.pos_y,
                    moved: false,
                    projection: proj,
                    snap_guides: Vec::new(),
                });
                return true;
            }
            let Some(drag) = self.display_drag.as_mut() else {
                return false;
            };
            let idx = drag.idx;
            if idx >= self.displays.len() || self.displays.len() <= 1 {
                return false;
            }
            let (wx, wy) = drag.projection.canvas_to_world(cx, cy);
            let raw_x = (wx - drag.grab_offset_x).round() as i32;
            let raw_y = (wy - drag.grab_offset_y).round() as i32;
            let (snapped_x, snapped_y, guides) =
                snap_display_candidate(&self.displays, idx, raw_x, raw_y);
            if (snapped_x - drag.start_x).abs() > 8 || (snapped_y - drag.start_y).abs() > 8 {
                drag.moved = true;
            }
            drag.snap_guides = guides;
            let d = &mut self.displays[idx];
            if d.pos_x != snapped_x || d.pos_y != snapped_y {
                d.pos_x = snapped_x;
                d.pos_y = snapped_y;
                return true;
            }
            return false;
        }
        if name != "pad2d:motion_bezier" {
            return false;
        }
        // Account for the 10px inner padding inside the 184x184 interactive Bezier canvas.
        let pad_frac = 10.0 / 184.0;
        let norm_x = ((fraction_x - pad_frac) / (1.0 - 2.0 * pad_frac)).clamp(0.0, 1.0);
        let norm_y = (1.0 - ((fraction_y - pad_frac) / (1.0 - 2.0 * pad_frac))).clamp(0.0, 1.0);
        // Round to 0.01 precision & strictly clamp y1, y2 in [0.0, 1.0] (0% overshoot invariant).
        let qx = (norm_x * 100.0).round() / 100.0;
        let qy = (norm_y * 100.0).round() / 100.0;

        let arr = if self.motion_edit_exit {
            &mut self.config.motion.exit_bezier
        } else {
            &mut self.config.motion.enter_bezier
        };
        if is_press {
            let d1 = (qx - arr[0]).hypot(qy - arr[1]);
            let d2 = (qx - arr[2]).hypot(qy - arr[3]);
            self.active_bezier_handle = if d1 <= d2 { 1 } else { 2 };
        }
        if self.active_bezier_handle == 1 {
            arr[0] = qx;
            arr[1] = qy;
        } else {
            arr[2] = qx;
            arr[3] = qy;
        }
        self.config.motion.personality = "custom".into();
        true
    }

    fn on_drag_end(&mut self, widget: WidgetId, _now: Instant) -> bool {
        let WidgetId::Custom(name) = widget else {
            return false;
        };
        match name.as_str() {
            "pad2d:displays_topology" => {
                let Some(drag) = self.display_drag.take() else {
                    return false;
                };
                if !drag.moved || self.displays.len() <= 1 || drag.idx >= self.displays.len() {
                    return true;
                }
                settle_display_adjacent(&mut self.displays, drag.idx);
                normalize_display_positions(&mut self.displays);
                self.apply_all_display_positions();
                let (name, nx, ny) = {
                    let d = &self.displays[drag.idx];
                    (d.name.clone(), d.pos_x, d.pos_y)
                };
                match self.save_display_kdl(false) {
                    Ok(path) => {
                        self.status_banner = Some(format!(
                            "Arranged {name} at ({nx}, {ny}) · saved {}",
                            path.display()
                        ));
                        self.status_tag = "NIRI KDL";
                    }
                    Err(err) => {
                        self.status_banner =
                            Some(format!("Arranged {name} at ({nx}, {ny}); KDL: {err}"));
                        self.status_tag = "ERROR";
                    }
                }
                true
            }
            "pad2d:motion_bezier"
            | "fader:motion_enter_ms"
            | "fader:motion_exit_ms"
            | "fader:motion_shift_px" => {
                let kind = if self.motion_edit_exit { "exit" } else { "enter" };
                let arr = if self.motion_edit_exit {
                    self.config.motion.exit_bezier
                } else {
                    self.config.motion.enter_bezier
                };
                self.persist_and_refresh(format!(
                    "Saved motion.toml ({kind} bezier [{:.2}, {:.2}, {:.2}, {:.2}])",
                    arr[0], arr[1], arr[2], arr[3]
                ));
                true
            }
            "fader:accel_speed" => {
                self.status_banner = Some(format!(
                    "Pointer speed staged ({:+.2}) · click Apply to Niri KDL to save",
                    self.accel_speed
                ));
                self.status_tag = "NIRI KDL";
                true
            }
            _ => false,
        }
    }

    fn on_scroll(&mut self, _target: Option<WidgetId>, delta_y: f64, _now: Instant) -> bool {
        // `delta_y` is pre-normalized into logical pixels (48px per wheel notch, 1:1 smooth touchpad).
        let max_s = self.max_canvas_scroll();
        if max_s <= 0.5 {
            return false;
        }
        let next = (self.canvas_scroll + delta_y as f32).clamp(0.0, max_s);
        if (next - self.canvas_scroll).abs() > 0.25 {
            self.canvas_scroll = next;
            true
        } else {
            false
        }
    }

    fn on_key(&mut self, event: ShellKeyEvent, now: Instant) -> bool {
        if event.ctrl && matches!(event.keysym, Keysym::k | Keysym::K) {
            self.search_focused = true;
            return true;
        }
        if event.ctrl && matches!(event.keysym, Keysym::q | Keysym::Q) {
            self.should_close = true;
            return true;
        }
        if event.keysym == Keysym::Escape {
            if self.domain == DomainId::Bluetooth
                && let Some(prompt) = self.bt_pair.as_ref().map(|pair| pair.prompt.clone())
            {
                match prompt {
                    BtPairPrompt::Confirm(_) | BtPairPrompt::Authorize(_) => {
                        let _ = self.handle_custom_action("bt:pair:deny", now);
                    }
                    _ => self.cancel_bt_pairing(),
                }
                return true;
            }
            if self.wifi_pass_ssid.is_some() {
                self.wifi_pass_ssid = None;
                self.wifi_pass_input.clear();
                return true;
            }
            if self.weather_focus.is_some() {
                self.weather_focus = None;
                return true;
            }
            if self.ics_input_focused || self.eww_win_focused || self.wall_dir_focused {
                self.ics_input_focused = false;
                self.eww_win_focused = false;
                self.wall_dir_focused = false;
                return true;
            }
            if self.search_focused || !self.search_query.is_empty() {
                self.search_query.clear();
                self.search_focused = false;
                return true;
            }
            if self.inspector_open {
                self.set_inspector(false, self.inspector_mode, now);
                return true;
            }
            return false;
        }
        if self.domain == DomainId::Bluetooth
            && let Some(prompt) = self.bt_pair.as_ref().map(|pair| pair.prompt.clone())
        {
            let numeric_only = matches!(prompt, BtPairPrompt::Passkey);
            match prompt {
                BtPairPrompt::Waiting => {
                    if event.keysym == Keysym::Escape {
                        self.cancel_bt_pairing();
                        return true;
                    }
                    return false;
                }
                BtPairPrompt::Pin | BtPairPrompt::Passkey => {
                    match event.keysym {
                        Keysym::Escape => {
                            self.cancel_bt_pairing();
                            return true;
                        }
                        Keysym::BackSpace => {
                            self.bt_pair_input.pop();
                            return true;
                        }
                        Keysym::Return | Keysym::KP_Enter => {
                            return self.handle_custom_action("bt:pair:submit", now);
                        }
                        _ => {
                            if !event.ctrl
                                && !event.alt
                                && let Some(txt) = event.utf8.as_deref()
                            {
                                let clean: String = txt
                                    .chars()
                                    .filter(|ch| {
                                        ch.is_ascii_digit()
                                            || (!numeric_only && ch.is_ascii_alphabetic())
                                    })
                                    .collect();
                                if !clean.is_empty()
                                    && self.bt_pair_input.chars().count() < 16
                                {
                                    self.bt_pair_input.push_str(&clean);
                                }
                                return true;
                            }
                        }
                    }
                    return true;
                }
                BtPairPrompt::DisplayPasskey(_) => {
                    if event.keysym == Keysym::Escape {
                        self.cancel_bt_pairing();
                    }
                    return true;
                }
                BtPairPrompt::Confirm(_) | BtPairPrompt::Authorize(_) => {
                    match event.keysym {
                        Keysym::Escape => {
                            let _ = self.handle_custom_action("bt:pair:deny", now);
                            return true;
                        }
                        Keysym::Return | Keysym::KP_Enter => {
                            let _ = self.handle_custom_action("bt:pair:confirm", now);
                            return true;
                        }
                        _ => {
                            if let Some(txt) = event.utf8.as_deref() {
                                if txt.eq_ignore_ascii_case("y") {
                                    let _ = self.handle_custom_action("bt:pair:confirm", now);
                                } else if txt.eq_ignore_ascii_case("n") {
                                    let _ = self.handle_custom_action("bt:pair:deny", now);
                                }
                            }
                            return true;
                        }
                    }
                }
            }
        }

        if self.wifi_pass_ssid.is_some() {
            match event.keysym {
                Keysym::BackSpace => {
                    self.wifi_pass_input.pop();
                    return true;
                }
                Keysym::Return | Keysym::KP_Enter => {
                    return self.handle_custom_action("net:pass:submit", now);
                }
                _ => {
                    if !event.ctrl
                        && !event.alt
                        && let Some(txt) = event.utf8.as_deref()
                    {
                        let clean: String = txt.chars().filter(|c| !c.is_control()).collect();
                        if !clean.is_empty() && self.wifi_pass_input.chars().count() < 64 {
                            self.wifi_pass_input.push_str(&clean);
                            return true;
                        }
                    }
                }
            }
            return false;
        }
        if let Some(field) = self.weather_focus {
            match event.keysym {
                Keysym::BackSpace => {
                    self.weather_input_mut(field).pop();
                    return true;
                }
                Keysym::Return | Keysym::KP_Enter => {
                    return self.handle_custom_action("widget:weather:apply", now);
                }
                Keysym::Escape => {
                    self.weather_focus = None;
                    return true;
                }
                _ => {
                    if !event.ctrl
                        && !event.alt
                        && let Some(txt) = event.utf8.as_deref()
                    {
                        let clean: String = if field == WeatherField::City {
                            txt.chars()
                                .filter(|c| !c.is_control())
                                .take(48)
                                .collect()
                        } else {
                            txt.chars()
                                .filter(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))
                                .take(16)
                                .collect()
                        };
                        if !clean.is_empty() {
                            let limit: usize = if field == WeatherField::City { 48 } else { 16 };
                            let input = self.weather_input_mut(field);
                            let room = limit.saturating_sub(input.chars().count());
                            if room > 0 {
                                let addition: String = clean.chars().take(room).collect();
                                if !addition.is_empty() {
                                    input.push_str(&addition);
                                    return true;
                                }
                            }
                        }
                    }
                }
            }
            return false;
        }
        if self.ics_input_focused {
            if event.ctrl && matches!(event.keysym, Keysym::v | Keysym::V) {
                return self.handle_custom_action("widget:ics:paste", now);
            }
            match event.keysym {
                Keysym::BackSpace => {
                    self.ics_url_input.pop();
                    return true;
                }
                Keysym::Return | Keysym::KP_Enter => {
                    return self.handle_custom_action("widget:ics:add", now);
                }
                _ => {
                    if !event.ctrl
                        && !event.alt
                        && let Some(txt) = event.utf8.as_deref()
                    {
                        let clean: String = txt.chars().filter(|c| !c.is_control()).collect();
                        if !clean.is_empty() && self.ics_url_input.chars().count() < 240 {
                            self.ics_url_input.push_str(&clean);
                            return true;
                        }
                    }
                }
            }
            return false;
        }
        if self.eww_win_focused {
            match event.keysym {
                Keysym::BackSpace => {
                    self.eww_win_input.pop();
                    return true;
                }
                Keysym::Return | Keysym::KP_Enter => {
                    return self.handle_custom_action("widget:eww:win:add", now);
                }
                _ => {
                    if !event.ctrl
                        && !event.alt
                        && let Some(txt) = event.utf8.as_deref()
                    {
                        let clean: String = txt
                            .chars()
                            .filter(|c| !c.is_control() && !c.is_whitespace())
                            .collect();
                        if !clean.is_empty() && self.eww_win_input.chars().count() < 48 {
                            self.eww_win_input.push_str(&clean);
                            return true;
                        }
                    }
                }
            }
            return false;
        }
        if self.wall_dir_focused {
            match event.keysym {
                Keysym::BackSpace => {
                    self.wall_dir_input.pop();
                    return true;
                }
                Keysym::Return | Keysym::KP_Enter => {
                    return self.handle_custom_action("wall:dir:add", now);
                }
                _ => {
                    if !event.ctrl
                        && !event.alt
                        && let Some(txt) = event.utf8.as_deref()
                    {
                        let clean: String = txt.chars().filter(|c| !c.is_control()).collect();
                        if !clean.is_empty() && self.wall_dir_input.chars().count() < 180 {
                            self.wall_dir_input.push_str(&clean);
                            return true;
                        }
                    }
                }
            }
            return false;
        }
        if self.search_focused {
            match event.keysym {
                Keysym::BackSpace => {
                    self.search_query.pop();
                    return true;
                }
                Keysym::Return | Keysym::KP_Enter => {
                    if let Some(first) = self.filtered_domains().first() {
                        let id = first.id;
                        self.domain = id;
                        self.canvas_scroll = 0.0;
                        self.ensure_domain_hydrated(id);
                        self.maybe_auto_scan_domain(id);
                    }
                    self.search_focused = false;
                    return true;
                }
                _ => {
                    if !event.ctrl
                        && !event.alt
                        && let Some(txt) = event.utf8.as_deref()
                    {
                        let clean: String = txt.chars().filter(|c| !c.is_control()).collect();
                        if !clean.is_empty() && self.search_query.len() < 32 {
                            self.search_query.push_str(&clean);
                            if let Some(first) = self.filtered_domains().first() {
                                let id = first.id;
                                self.domain = id;
                                self.canvas_scroll = 0.0;
                                self.ensure_domain_hydrated(id);
                            }
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    fn interaction_colors(&self) -> (Rgba8, Rgba8, Rgba8, bool) {
        let dark = self.config.theme.polarity == Polarity::Dark;
        (
            self.tokens.sig_vivid,
            self.tokens.text_primary,
            self.tokens.on_vivid,
            dark,
        )
    }

    fn interaction_motion_scale(&self) -> f32 {
        let m = self.motion_spec();
        if m.enter_ms == 0 {
            0.0
        } else {
            m.slow_scale
        }
    }

    fn should_exit(&self) -> bool {
        self.should_close
    }
}

fn resolve_chroma_cached(
    cfg: &SigvConfig,
    wallpapers: &[WallpaperThumb],
    prev_key: Option<&(PathBuf, ChromaTuning)>,
    prev_ext: Option<&ExtractionResult>,
) -> (Option<(PathBuf, ChromaTuning)>, Option<ExtractionResult>, PolarityTokens) {
    let scheme = match cfg.theme.scheme.trim().to_ascii_lowercase().as_str() {
        "adjacent" => ChromaScheme::Adjacent,
        "industrial" => ChromaScheme::Industrial,
        "obsidian" => ChromaScheme::Obsidian,
        "chalk" => ChromaScheme::Chalk,
        _ => ChromaScheme::Vivid,
    };
    let pol = match cfg.theme.polarity {
        Polarity::Dark => ChromaPolarity::Dark,
        Polarity::Light => ChromaPolarity::Light,
    };
    let tuning = ChromaTuning {
        hue_shift_deg: cfg.theme.hue_shift_deg,
        chroma_ceiling: cfg.theme.chroma_ceiling,
    };

    if let Some(path) = &cfg.theme.wallpaper
        && path.exists()
    {
        let desired_key = (path.clone(), tuning);
        let ext_opt = if prev_key == Some(&desired_key) && prev_ext.is_some() {
            prev_ext.cloned()
        } else if let Some(thumb) = wallpapers.iter().find(|w| &w.path == path) {
            // Fast path: extract OKLCH directly from the already-decoded 160x96 RGBA thumbnail
            // (~1ms instead of re-decoding a full 4K wallpaper on the UI thread!).
            extract_from_rgba(thumb.width, thumb.height, &thumb.rgba, tuning).ok()
        } else {
            extract_from_path(path, tuning).ok()
        };

        if let Some(ext) = ext_opt {
            let tok = if matches!(scheme, ChromaScheme::Obsidian | ChromaScheme::Chalk) {
                static_preset(scheme).for_polarity(pol).clone()
            } else {
                ext.scheme(scheme).for_polarity(pol).clone()
            };
            return (Some(desired_key), Some(ext), tok);
        }
    }
    let fallback = if matches!(scheme, ChromaScheme::Chalk) {
        static_preset(ChromaScheme::Chalk)
    } else {
        static_preset(ChromaScheme::Obsidian)
    };
    (None, None, fallback.for_polarity(pol).clone())
}

fn load_or_build_thumb_rgba(path: &Path, w: u32, h: u32) -> Option<Vec<u8>> {
    let expected = (w as usize) * (h as usize) * 4;
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    meta.len().hash(&mut hasher);
    mtime.hash(&mut hasher);
    w.hash(&mut hasher);
    h.hash(&mut hasher);
    let cache_dir = resolve_thumb_cache_dir();
    let cache_file = cache_dir.join(format!("{:016x}.rgba", hasher.finish()));

    if let Ok(bytes) = std::fs::read(&cache_file)
        && bytes.len() == expected
    {
        return Some(bytes);
    }

    let img = decode_wallpaper_image(path).ok()?;
    let rgba = rasterize_dynamic_image_rgba8(&img, w, h).ok()?;
    if rgba.len() == expected {
        let _ = std::fs::create_dir_all(&cache_dir);
        let _ = std::fs::write(&cache_file, &rgba);
    }
    Some(rgba)
}

fn resolve_thumb_cache_dir() -> PathBuf {
    if std::env::var_os("SIGV_ISOLATED").is_some() {
        return std::env::temp_dir().join("sigv-settings-thumbs");
    }
    if let Ok(xdg_cache) = std::env::var("XDG_CACHE_HOME")
        && !xdg_cache.trim().is_empty()
    {
        return PathBuf::from(xdg_cache).join("sigv/wall-thumbs");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return PathBuf::from(home).join(".cache/sigv/wall-thumbs");
    }
    std::env::temp_dir().join("sigv-settings-thumbs")
}

fn expand_tilde_path(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/")
        && let Ok(home) = std::env::var("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    if raw == "~"
        && let Ok(home) = std::env::var("HOME")
    {
        return PathBuf::from(home);
    }
    PathBuf::from(raw)
}

fn run_native_picker_dialog(start_dir: &Path, pick_dir: bool) -> Option<PathBuf> {
    let start_s = start_dir.display().to_string();
    if binary_in_path("kdialog") {
        let mut cmd = Command::new("kdialog");
        if pick_dir {
            cmd.args(["--getexistingdirectory", &start_s, "--title", "Select Wallpaper Folder"]);
        } else {
            cmd.args([
                "--getopenfilename",
                &start_s,
                "Images (*.png *.jpg *.jpeg *.webp)",
                "--title",
                "Select Wallpaper Image",
            ]);
        }
        let out = cmd.output().ok()?;
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
        return None;
    }
    if binary_in_path("zenity") {
        let mut cmd = Command::new("zenity");
        cmd.arg("--file-selection");
        if pick_dir {
            cmd.arg("--directory");
        } else {
            cmd.args(["--file-filter=Images | *.png *.jpg *.jpeg *.webp"]);
        }
        let out = cmd.output().ok()?;
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
    }
    None
}

fn discover_wallpapers(cfg: &SigvConfig) -> Vec<WallpaperThumb> {
    const MAX_WALLPAPERS: usize = 64;
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Some(p) = &cfg.theme.wallpaper
        && p.exists()
    {
        paths.push(p.clone());
    }

    // Priority order: user-configured `wallpaper_dirs` -> `~/Pictures/Wallpapers` -> repo fallback.
    let mut dirs: Vec<PathBuf> = Vec::new();
    for custom in &cfg.theme.wallpaper_dirs {
        let expanded = expand_tilde_path(&custom.display().to_string());
        if !dirs.contains(&expanded) {
            dirs.push(expanded);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let std_dir = PathBuf::from(&home).join("Pictures").join("Wallpapers");
        if !dirs.contains(&std_dir) {
            dirs.push(std_dir);
        }
    }
    if let Ok(repo) = std::env::var("SIGV_REPO_ROOT") {
        let p = PathBuf::from(repo).join("Wallpapers");
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for cand in [
            Some(cwd.join("Wallpapers")),
            cwd.parent().map(|p| p.join("Wallpapers")),
            cwd.parent().and_then(|p| p.parent()).map(|p| p.join("Wallpapers")),
        ]
        .into_iter()
        .flatten()
        {
            if !dirs.contains(&cand) {
                dirs.push(cand);
            }
        }
    }

    for dir in dirs {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            let mut found: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| {
                            matches!(
                                e.to_ascii_lowercase().as_str(),
                                "jpg" | "jpeg" | "png" | "webp"
                            )
                        })
                })
                .collect();
            found.sort();
            for p in found {
                if !paths.contains(&p) {
                    paths.push(p);
                }
                if paths.len() >= MAX_WALLPAPERS {
                    break;
                }
            }
        }
        if paths.len() >= MAX_WALLPAPERS {
            break;
        }
    }

    let mut out = Vec::new();
    for (idx, path) in paths.into_iter().take(MAX_WALLPAPERS).enumerate() {
        let Some(rgba) = load_or_build_thumb_rgba(&path, 160, 96) else {
            continue;
        };
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("wallpaper");
        let short_label = if stem.chars().count() > 14 {
            let head: String = stem.chars().take(10).collect();
            format!("W{:02} · {head}…", idx + 1)
        } else {
            format!("W{:02} · {stem}", idx + 1)
        };
        out.push(WallpaperThumb {
            key: format!("set-wall:{idx}:{}", path.display()),
            path,
            label: short_label,
            width: 160,
            height: 96,
            rgba: Arc::new(rgba),
        });
    }
    out
}

/// Parse persisted `variable-refresh-rate` directives per `output "<name>" { ... }` block
/// from Niri's `config.kdl` so `on-demand` (which reports `vrr_enabled: false` while idle)
/// and `on` survive reopening Settings and subsequent KDL saves.
fn read_persisted_vrr_modes(kdl_path: &Path) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    let Ok(raw) = std::fs::read_to_string(kdl_path) else {
        return map;
    };
    let mut current_output: Option<String> = None;
    let mut current_vrr = "off".to_string();
    let mut depth: i32 = 0;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with("/-") {
            continue;
        }
        if current_output.is_none() {
            if let Some(rest) = trimmed.strip_prefix("output ")
                && let Some(q1) = rest.find('"')
                && let Some(q2_rel) = rest[q1 + 1..].find('"')
            {
                let name = rest[q1 + 1..q1 + 1 + q2_rel].to_string();
                let opens = trimmed.matches('{').count() as i32;
                let closes = trimmed.matches('}').count() as i32;
                if opens > closes {
                    current_output = Some(name);
                    current_vrr = "off".to_string();
                    depth = opens - closes;
                }
            }
        } else {
            if trimmed.starts_with("variable-refresh-rate") {
                if trimmed.contains("on-demand=true") {
                    current_vrr = "on-demand".to_string();
                } else {
                    current_vrr = "on".to_string();
                }
            }
            depth += trimmed.matches('{').count() as i32;
            depth -= trimmed.matches('}').count() as i32;
            if depth <= 0 {
                if let Some(name) = current_output.take() {
                    map.insert(name, current_vrr.clone());
                }
                depth = 0;
            }
        }
    }
    map
}

fn discover_displays(kdl_path: &Path) -> Vec<DisplayOutputInfo> {
    let kdl_src = std::fs::read_to_string(kdl_path).unwrap_or_default();
    let persisted_vrr = read_persisted_vrr_modes(kdl_path);
    let kdl_modelines = niri_kdl::read_custom_modelines_from_kdl(&kdl_src);
    let kdl_primary = niri_kdl::read_primary_output_from_kdl(&kdl_src);
    if let Ok(out) = Command::new("niri").args(["msg", "--json", "outputs"]).output()
        && out.status.success()
        && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout)
        && let Some(map) = val.as_object()
    {
        let mut list = Vec::new();
        for (idx, (name, info)) in map.iter().enumerate() {
            let logical = info.get("logical");
            let lw = logical
                .and_then(|l| l.get("width"))
                .and_then(|v| v.as_u64())
                .unwrap_or(1920) as u32;
            let lh = logical
                .and_then(|l| l.get("height"))
                .and_then(|v| v.as_u64())
                .unwrap_or(1080) as u32;
            let pos_x = logical
                .and_then(|l| l.get("x"))
                .and_then(|v| v.as_i64())
                .unwrap_or(0) as i32;
            let pos_y = logical
                .and_then(|l| l.get("y"))
                .and_then(|v| v.as_i64())
                .unwrap_or(0) as i32;
            let scale = logical
                .and_then(|l| l.get("scale"))
                .and_then(|v| v.as_f64())
                .unwrap_or(1.0) as f32;
            let transform = logical
                .and_then(|l| l.get("transform"))
                .and_then(|v| v.as_str())
                .map(|s| match s {
                    "90" | "_90" => "90",
                    "180" | "_180" => "180",
                    "270" | "_270" => "270",
                    _ => "normal",
                })
                .unwrap_or("normal")
                .to_string();
            let vrr_supported = info
                .get("vrr_supported")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let vrr_enabled = info
                .get("vrr_enabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let vrr = match persisted_vrr.get(name).map(String::as_str) {
                Some("on-demand") => "on-demand".into(),
                Some("on") if vrr_enabled || vrr_supported => "on".into(),
                _ if vrr_enabled => "on-demand".into(),
                _ => "off".into(),
            };
            let make = info.get("make").and_then(|v| v.as_str()).unwrap_or("");
            let model = info.get("model").and_then(|v| v.as_str()).unwrap_or("");
            let make_model = format!("{make} {model}").trim().to_string();

            let mut available_modes: Vec<String> = Vec::new();
            let cur_mode_idx = info
                .get("current_mode")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let mut active_mode_str: Option<String> = None;
            if let Some(modes_arr) = info.get("modes").and_then(|v| v.as_array()) {
                for (mi, m) in modes_arr.iter().enumerate() {
                    let mw = m.get("width").and_then(|v| v.as_u64()).unwrap_or(0);
                    let mh = m.get("height").and_then(|v| v.as_u64()).unwrap_or(0);
                    let hz_milli = m.get("refresh_rate").and_then(|v| v.as_u64()).unwrap_or(60000);
                    if mw == 0 || mh == 0 {
                        continue;
                    }
                    let hz = hz_milli as f64 / 1000.0;
                    let fmt = format!("{mw}x{mh}@{hz:.2}");
                    if cur_mode_idx == Some(mi) {
                        active_mode_str = Some(fmt.clone());
                    }
                    if !available_modes.contains(&fmt) && available_modes.len() < 6 {
                        available_modes.push(fmt);
                    }
                }
            }
            let custom_modeline = kdl_modelines.get(name).cloned();
            let custom_modeline_mode = custom_modeline
                .as_deref()
                .and_then(niri_kdl::parse_modeline_mode);
            if let Some(ref ml_mode) = custom_modeline_mode
                && !available_modes.contains(ml_mode)
            {
                available_modes.insert(0, ml_mode.clone());
            }
            let use_custom_modeline = match (&custom_modeline_mode, &active_mode_str) {
                (Some(ml_mode), Some(act)) => act == ml_mode,
                // Niri reports `current_mode: null` when a custom `modeline` is active.
                (Some(_), None) => true,
                _ => false,
            };
            let mode = active_mode_str
                .or_else(|| custom_modeline_mode.clone())
                .unwrap_or_else(|| format!("{lw}x{lh}"));
            list.push(DisplayOutputInfo {
                name: name.clone(),
                make_model,
                mode,
                available_modes,
                logical_w: lw,
                logical_h: lh,
                pos_x,
                pos_y,
                scale,
                transform,
                vrr_mode: vrr,
                vrr_supported,
                primary: idx == 0,
                custom_modeline,
                custom_modeline_mode,
                use_custom_modeline,
            });
        }
        if !list.is_empty() {
            choose_primary_and_sort_displays(&mut list, kdl_primary.as_deref());
            return list;
        }
    }

    let edp_ml = kdl_modelines.get("eDP-1").cloned();
    let edp_ml_mode = edp_ml.as_deref().and_then(niri_kdl::parse_modeline_mode);
    let mut edp_modes = vec![
        "1920x1080@144.00".into(),
        "1920x1080@120.00".into(),
        "1920x1080@60.00".into(),
    ];
    if let Some(ref ml_mode) = edp_ml_mode
        && !edp_modes.contains(ml_mode)
    {
        edp_modes.insert(0, ml_mode.clone());
    }
    let edp_use_ml = edp_ml_mode.is_some();
    let edp_active_mode = edp_ml_mode
        .clone()
        .unwrap_or_else(|| "1920x1080@144.00".into());

    let mut fallback = vec![
        DisplayOutputInfo {
            name: "eDP-1".into(),
            make_model: "Built-in Panel".into(),
            mode: edp_active_mode,
            available_modes: edp_modes,
            logical_w: 1536,
            logical_h: 864,
            pos_x: 0,
            pos_y: 0,
            scale: 1.25,
            transform: "normal".into(),
            vrr_mode: persisted_vrr
                .get("eDP-1")
                .cloned()
                .unwrap_or_else(|| "on-demand".into()),
            vrr_supported: true,
            primary: true,
            custom_modeline: edp_ml,
            custom_modeline_mode: edp_ml_mode,
            use_custom_modeline: edp_use_ml,
        },
        DisplayOutputInfo {
            name: "DP-1".into(),
            make_model: "External Monitor".into(),
            mode: "2560x1440@165.00".into(),
            available_modes: vec![
                "2560x1440@165.00".into(),
                "2560x1440@120.00".into(),
                "2560x1440@60.00".into(),
            ],
            logical_w: 2560,
            logical_h: 1440,
            pos_x: 1536,
            pos_y: 0,
            scale: 1.0,
            transform: "normal".into(),
            vrr_mode: persisted_vrr
                .get("DP-1")
                .cloned()
                .unwrap_or_else(|| "on-demand".into()),
            vrr_supported: true,
            primary: false,
            custom_modeline: None,
            custom_modeline_mode: None,
            use_custom_modeline: false,
        },
    ];
    choose_primary_and_sort_displays(&mut fallback, kdl_primary.as_deref());
    fallback
}

/// Recompute a display's logical `(w, h)` from its `WxH@Hz` mode, scale factor, and rotation.
fn recompute_logical_dims(d: &mut DisplayOutputInfo) {
    let base = d.mode.split('@').next().unwrap_or("");
    let Some((ws, hs)) = base.split_once('x') else {
        return;
    };
    let (Ok(pw), Ok(ph)) = (ws.parse::<f32>(), hs.parse::<f32>()) else {
        return;
    };
    let sc = d.scale.max(0.5);
    let (lw, lh) = if matches!(d.transform.as_str(), "90" | "270") {
        ((ph / sc).round() as u32, (pw / sc).round() as u32)
    } else {
        ((pw / sc).round() as u32, (ph / sc).round() as u32)
    };
    d.logical_w = lw.max(320);
    d.logical_h = lh.max(200);
}

/// Pick the primary display deterministically (KDL `focus-at-startup` -> `(0,0)` / `eDP-*` ->
/// first `eDP-*` -> top-left output) and sort primary first, then left-to-right.
pub(crate) fn choose_primary_and_sort_displays(
    list: &mut [DisplayOutputInfo],
    kdl_primary: Option<&str>,
) {
    if list.is_empty() {
        return;
    }
    let primary_idx = kdl_primary
        .and_then(|name| list.iter().position(|d| d.name == name))
        .or_else(|| {
            list.iter()
                .position(|d| d.pos_x == 0 && d.pos_y == 0 && d.name.starts_with("eDP"))
        })
        .or_else(|| list.iter().position(|d| d.pos_x == 0 && d.pos_y == 0))
        .or_else(|| list.iter().position(|d| d.name.starts_with("eDP")))
        .or_else(|| {
            list.iter()
                .enumerate()
                .min_by_key(|(_, d)| (d.pos_x, d.pos_y, d.name.clone()))
                .map(|(i, _)| i)
        })
        .unwrap_or(0);
    for (i, d) in list.iter_mut().enumerate() {
        d.primary = i == primary_idx;
    }
    list.sort_by(|a, b| {
        (!a.primary)
            .cmp(&(!b.primary))
            .then_with(|| a.pos_x.cmp(&b.pos_x))
            .then_with(|| a.pos_y.cmp(&b.pos_y))
            .then_with(|| a.name.cmp(&b.name))
    });
}

/// Shift all display coordinates together so the Primary monitor is anchored at `(0, 0)`.
pub(crate) fn normalize_display_positions(displays: &mut [DisplayOutputInfo]) {
    if displays.is_empty() {
        return;
    }
    let p_idx = displays.iter().position(|d| d.primary).unwrap_or(0);
    let ox = displays[p_idx].pos_x;
    let oy = displays[p_idx].pos_y;
    if ox == 0 && oy == 0 {
        return;
    }
    for d in displays.iter_mut() {
        d.pos_x -= ox;
        d.pos_y -= oy;
    }
}

/// Magnetically snap a dragged display's candidate `(raw_x, raw_y)` to nearby edges/centers
/// of other displays within 80 logical pixels and return visual snap guide coordinates.
pub(crate) fn snap_display_candidate(
    displays: &[DisplayOutputInfo],
    drag_idx: usize,
    raw_x: i32,
    raw_y: i32,
) -> (i32, i32, Vec<SnapGuide>) {
    const THRESH: i32 = 80;
    let dw = displays[drag_idx].logical_w as i32;
    let dh = displays[drag_idx].logical_h as i32;

    let mut best_dx: Option<(i32, i32, f32)> = None; // (dist, snapped_x, guide_x)
    let mut best_dy: Option<(i32, i32, f32)> = None; // (dist, snapped_y, guide_y)

    for (i, o) in displays.iter().enumerate() {
        if i == drag_idx {
            continue;
        }
        let ox = o.pos_x;
        let oy = o.pos_y;
        let ow = o.logical_w as i32;
        let oh = o.logical_h as i32;

        let x_candidates = [
            (ox + ow, (ox + ow) as f32),           // flush right of o
            (ox - dw, ox as f32),                  // flush left of o
            (ox, ox as f32),                       // left-align
            (ox + ow - dw, (ox + ow) as f32),      // right-align
            (ox + (ow - dw) / 2, (ox + ow / 2) as f32), // center-x align
        ];
        for (cx, gx) in x_candidates {
            let dist = (raw_x - cx).abs();
            if dist <= THRESH && best_dx.is_none_or(|b| dist < b.0) {
                best_dx = Some((dist, cx, gx));
            }
        }

        let y_candidates = [
            (oy + oh, (oy + oh) as f32),           // flush below o
            (oy - dh, oy as f32),                  // flush above o
            (oy, oy as f32),                       // top-align
            (oy + oh - dh, (oy + oh) as f32),      // bottom-align
            (oy + (oh - dh) / 2, (oy + oh / 2) as f32), // center-y align
        ];
        for (cy, gy) in y_candidates {
            let dist = (raw_y - cy).abs();
            if dist <= THRESH && best_dy.is_none_or(|b| dist < b.0) {
                best_dy = Some((dist, cy, gy));
            }
        }
    }

    let mut guides = Vec::new();
    let final_x = match best_dx {
        Some((_, sx, gx)) => {
            guides.push(SnapGuide::Vertical(gx));
            sx
        }
        None => raw_x,
    };
    let final_y = match best_dy {
        Some((_, sy, gy)) => {
            guides.push(SnapGuide::Horizontal(gy));
            sy
        }
        None => raw_y,
    };
    (final_x, final_y, guides)
}

/// Ensure a released display touches its nearest neighbor flush with zero gap and zero overlap
/// so the Wayland pointer always crosses smoothly between screens.
pub(crate) fn settle_display_adjacent(displays: &mut [DisplayOutputInfo], drag_idx: usize) {
    if displays.len() <= 1 || drag_idx >= displays.len() {
        return;
    }
    let dx = displays[drag_idx].pos_x;
    let dy = displays[drag_idx].pos_y;
    let dw = displays[drag_idx].logical_w as i32;
    let dh = displays[drag_idx].logical_h as i32;

    let overlaps = |ax: i32, ay: i32, aw: i32, ah: i32, bx: i32, by: i32, bw: i32, bh: i32| {
        ax < bx + bw && ax + aw > bx && ay < by + bh && ay + ah > by
    };
    let touches_edge = |ax: i32, ay: i32, aw: i32, ah: i32, bx: i32, by: i32, bw: i32, bh: i32| {
        let touch_h = (ax + aw == bx || bx + bw == ax) && ay < by + bh && ay + ah > by;
        let touch_v = (ay + ah == by || by + bh == ay) && ax < bx + bw && ax + aw > bx;
        touch_h || touch_v
    };

    let any_overlap = displays
        .iter()
        .enumerate()
        .any(|(i, o)| i != drag_idx && overlaps(dx, dy, dw, dh, o.pos_x, o.pos_y, o.logical_w as i32, o.logical_h as i32));
    let any_touch = displays
        .iter()
        .enumerate()
        .any(|(i, o)| i != drag_idx && touches_edge(dx, dy, dw, dh, o.pos_x, o.pos_y, o.logical_w as i32, o.logical_h as i32));

    if !any_overlap && any_touch {
        return;
    }

    let mut best: Option<(i64, i32, i32)> = None;
    for (i, o) in displays.iter().enumerate() {
        if i == drag_idx {
            continue;
        }
        let ox = o.pos_x;
        let oy = o.pos_y;
        let ow = o.logical_w as i32;
        let oh = o.logical_h as i32;
        // Clamp orthogonal axis so the two screens share at least 20% of the smaller edge.
        let min_ov_y = (dh.min(oh) / 5).max(40);
        let min_ov_x = (dw.min(ow) / 5).max(40);
        let clamped_y = dy.clamp(oy - dh + min_ov_y, oy + oh - min_ov_y);
        let clamped_x = dx.clamp(ox - dw + min_ov_x, ox + ow - min_ov_x);

        let sides = [
            (ox - dw, clamped_y), // Left
            (ox + ow, clamped_y), // Right
            (clamped_x, oy - dh), // Above
            (clamped_x, oy + oh), // Below
        ];
        for (cx, cy) in sides {
            let collides = displays.iter().enumerate().any(|(j, other)| {
                j != drag_idx
                    && overlaps(
                        cx,
                        cy,
                        dw,
                        dh,
                        other.pos_x,
                        other.pos_y,
                        other.logical_w as i32,
                        other.logical_h as i32,
                    )
            });
            if collides {
                continue;
            }
            let dist_sq = i64::from(cx - dx).pow(2) + i64::from(cy - dy).pow(2);
            if best.is_none_or(|b| dist_sq < b.0) {
                best = Some((dist_sq, cx, cy));
            }
        }
    }

    if let Some((_, nx, ny)) = best {
        displays[drag_idx].pos_x = nx;
        displays[drag_idx].pos_y = ny;
    }
}

fn inspect_local_niri_kdl() -> niri_kdl::NiriKdlHealth {
    let candidates: Vec<PathBuf> = [
        std::env::var("XDG_CONFIG_HOME")
            .ok()
            .map(|d| PathBuf::from(d).join("niri/config.kdl")),
        std::env::var("HOME")
            .ok()
            .map(|h| PathBuf::from(h).join(".config/niri/config.kdl")),
        Some(Path::new("dev/niri-dev.kdl").to_path_buf()),
    ]
    .into_iter()
    .flatten()
    .collect();

    for path in candidates {
        if let Ok(src) = std::fs::read_to_string(&path) {
            return niri_kdl::inspect_niri_kdl(&src);
        }
    }
    niri_kdl::NiriKdlHealth {
        has_sigv_layer_rule: true,
        has_blur_effect: true,
        has_prefer_no_csd: true,
        output_names: vec!["eDP-1".into(), "DP-1".into()],
    }
}

fn binary_in_path(name: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| dir.join(name).is_file())
}

fn read_wayland_clipboard() -> Option<String> {
    let out = Command::new("wl-paste")
        .arg("-n")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn trigger_weather_helper_refresh() {
    let sigv_bin = std::env::var_os("SIGV_BIN")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|d| d.join("sigv")))
                .filter(|p| p.is_file())
        })
        .unwrap_or_else(|| PathBuf::from("sigv"));
    let _ = Command::new(sigv_bin)
        .args(["helper", "action", "weather-openmeteo", "refresh"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

fn geocode_weather_city(query: &str) -> Result<(String, f64, f64), String> {
    let out = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "4",
            "--get",
            "--data-urlencode",
            &format!("name={query}"),
            "--data",
            "count=1",
            "--data",
            "language=en",
            "--data",
            "format=json",
            "https://geocoding-api.open-meteo.com/v1/search",
        ])
        .output()
        .map_err(|err| format!("curl unavailable: {err}"))?;
    if !out.status.success() {
        return Err(format!("Open-Meteo geocoder returned {}", out.status));
    }
    parse_weather_geocode(&out.stdout)
}

fn parse_weather_geocode(bytes: &[u8]) -> Result<(String, f64, f64), String> {
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|err| format!("invalid geocoder JSON: {err}"))?;
    let first = value
        .get("results")
        .and_then(|v| v.as_array())
        .and_then(|v| v.first())
        .ok_or_else(|| "no matching city".to_string())?;
    let name = first
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "geocoder result has no name".to_string())?;
    let country = first
        .get("country_code")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let label = if country.is_empty() {
        name.to_string()
    } else {
        format!("{name}, {country}")
    };
    let lat = first
        .get("latitude")
        .and_then(|v| v.as_f64())
        .ok_or_else(|| "geocoder result has no latitude".to_string())?;
    let lon = first
        .get("longitude")
        .and_then(|v| v.as_f64())
        .ok_or_else(|| "geocoder result has no longitude".to_string())?;
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return Err("geocoder returned out-of-range coordinates".into());
    }
    Ok((label, lat, lon))
}

fn detect_weather_location() -> Result<(String, f64, f64), String> {
    let out = Command::new("curl")
        .args(["-fsSL", "--max-time", "4", "https://ipinfo.io/json"])
        .output()
        .map_err(|err| format!("curl unavailable: {err}"))?;
    if !out.status.success() {
        return Err(format!("ipinfo.io returned {}", out.status));
    }
    parse_weather_location(&out.stdout)
}

fn parse_weather_location(bytes: &[u8]) -> Result<(String, f64, f64), String> {
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|err| format!("invalid geolocation JSON: {err}"))?;
    let city = value
        .get("city")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Local");
    let country = value.get("country").and_then(|v| v.as_str()).unwrap_or("");
    let label = if country.is_empty() {
        city.to_string()
    } else {
        format!("{city}, {country}")
    };
    let loc = value
        .get("loc")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "geolocation response has no loc".to_string())?;
    let (lat_s, lon_s) = loc
        .split_once(',')
        .ok_or_else(|| "geolocation loc must be 'lat,lon'".to_string())?;
    let lat = lat_s
        .trim()
        .parse::<f64>()
        .map_err(|err| format!("invalid latitude: {err}"))?;
    let lon = lon_s
        .trim()
        .parse::<f64>()
        .map_err(|err| format!("invalid longitude: {err}"))?;
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return Err("geolocation returned out-of-range coordinates".into());
    }
    Ok((label, lat, lon))
}

fn trigger_agenda_helper_refresh() {
    let sigv_bin = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join("sigv")))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("sigv"));
    let _ = Command::new(sigv_bin)
        .args(["helper", "action", "agenda-local", "refresh"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

const EWW_STARTER_YUCK: &str = include_str!("../../../contrib/eww/eww.yuck");
const EWW_STARTER_SCSS: &str = include_str!("../../../contrib/eww/eww.scss");

fn install_eww_starter_template(target_dir: &Path) -> std::io::Result<String> {
    std::fs::create_dir_all(target_dir)?;
    let yuck_path = target_dir.join("eww.yuck");
    let scss_path = target_dir.join("eww.scss");
    let mut installed = Vec::new();
    if !yuck_path.exists() {
        std::fs::write(&yuck_path, EWW_STARTER_YUCK)?;
        installed.push("eww.yuck");
    }
    if !scss_path.exists() {
        std::fs::write(&scss_path, EWW_STARTER_SCSS)?;
        installed.push("eww.scss");
    }
    if installed.is_empty() {
        Ok(format!(
            "Existing eww config preserved in {}",
            target_dir.display()
        ))
    } else {
        Ok(format!(
            "Installed {} into {}",
            installed.join(" & "),
            target_dir.display()
        ))
    }
}

#[cfg(test)]
mod weather_location_tests {
    use super::{parse_weather_geocode, parse_weather_location};

    #[test]
    fn parses_open_meteo_geocode_result() {
        let raw = br#"{"results":[{"name":"Madrid","country_code":"ES","latitude":40.4168,"longitude":-3.7038}]}"#;
        let (city, lat, lon) = parse_weather_geocode(raw).expect("geocode payload");
        assert_eq!(city, "Madrid, ES");
        assert!((lat - 40.4168).abs() < 0.0001);
        assert!((lon + 3.7038).abs() < 0.0001);
        assert!(parse_weather_geocode(br#"{"results":[]}"#).is_err());
    }

    #[test]
    fn parses_ipinfo_city_and_coordinates() {
        let raw = br#"{"city":"Barcelona","country":"ES","loc":"41.4324,2.1655"}"#;
        let (city, lat, lon) = parse_weather_location(raw).expect("ipinfo payload");
        assert_eq!(city, "Barcelona, ES");
        assert!((lat - 41.4324).abs() < 0.0001);
        assert!((lon - 2.1655).abs() < 0.0001);
    }

    #[test]
    fn rejects_missing_or_out_of_range_coordinates() {
        assert!(parse_weather_location(br#"{"city":"X"}"#).is_err());
        assert!(parse_weather_location(br#"{"city":"X","loc":"91,0"}"#).is_err());
        assert!(parse_weather_location(br#"{"city":"X","loc":"0,181"}"#).is_err());
    }
}
