//! SIGV resident desktop shell daemon (`sigv-daemon`).
//!
//! Runs the live Wayland `sigv-bar` + static zero-GPU `wl_shm` wallpaper surface with:
//! - Single-decode asynchronous background wallpaper worker (zero main-thread stalls, zero double-decode)
//! - Cached 5-scheme dual-polarity OKLCH extraction (instant <1ms Dark/Light/Blur/Matte/Scheme flips)
//! - Live `NiriBackend` EventStream + Linux `inotify` config hot-reload + JSON-Lines CLI/Helper sockets

mod bar;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use calloop::channel::{self, Sender};
use chrono::{Local, Timelike};
use clap::Parser;
use sigv_chroma::{
    ChromaPolarity, ChromaScheme, ChromaTuning, ExtractionResult, PolarityTokens,
    extract_from_dynamic_image, static_preset,
};
use sigv_config::{
    BarEdge, ConfigWatcher, Material, Polarity, SigvConfig, WallpaperBackend, config_dir,
    runtime_dir,
};
use sigv_ipc::{
    CLI_SOCKET_NAME, CliRequest, CliResponse, CompositorBackend, DaemonMetrics, DaemonToHelper,
    HelperToDaemon, MockCompositorBackend, NiriBackend, WIDGETS_SOCKET_NAME,
};
use sigv_motion::ZeroIdleGate;
use sigv_render::SurfaceId;
use sigv_render::layout::{Element, WidgetId};
use sigv_render::wallpaper::{decode_wallpaper_image, rasterize_dynamic_image_xrgb8888};
use sigv_render::wayland::{
    BarGeometry, ReadyWallpaper, RenderTelemetry, ShellApp, ShellInteraction, WakeSignal,
    run_wayland_shell,
};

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
    raster_size: Option<(u32, u32)>,
}

struct DaemonState {
    config_dir: PathBuf,
    runtime_dir: PathBuf,
    config: SigvConfig,
    /// Cached full 5-scheme dual-polarity extraction for the active wallpaper path.
    cached_extraction: Option<(PathBuf, ChromaTuning, ExtractionResult)>,
    tokens: PolarityTokens,
    /// Pre-rasterized `Xrgb8888` static wallpaper buffer ready for instant `wl_shm` commit.
    ready_wallpaper: Option<ReadyWallpaper>,
    wallpaper_viewport_phys: Option<(u32, u32)>,
    wallpaper_gen: Arc<AtomicU64>,
    wallpaper_tx: Option<mpsc::Sender<WallpaperJob>>,
    headless: bool,
    compositor: Box<dyn CompositorBackend>,
    idle_gate: ZeroIdleGate,
    telemetry: Arc<RenderTelemetry>,
    mapped_surfaces: BTreeSet<String>,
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

fn current_tuning(cfg: &SigvConfig) -> ChromaTuning {
    ChromaTuning {
        hue_shift_deg: cfg.theme.hue_shift_deg,
        chroma_ceiling: cfg.theme.chroma_ceiling,
    }
}

/// Resolve active polarity tokens immediately from cached extraction or static preset (<0.05ms).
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
            Ok(status) => {
                eprintln!("[sigv-daemon] awww img exited with {status}");
            }
            Err(err) => {
                eprintln!("[sigv-daemon] failed to spawn awww img: {err}");
            }
        }
    });
}

impl DaemonState {
    fn notify_ui(&self, signal: WakeSignal) {
        if let Some(tx) = &self.wake_tx {
            let _ = tx.send(signal);
        }
    }

    /// Recompute tokens instantly from cache and enqueue a single-decode background wallpaper
    /// job ONLY when the wallpaper path, tuning, or output physical dimensions actually changed.
    fn sync_theme_and_wallpaper(&mut self) {
        self.tokens = resolve_tokens_cached(&self.config, self.cached_extraction.as_ref());

        let Some(wall_path) = self.config.theme.wallpaper.clone() else {
            self.ready_wallpaper = None;
            return;
        };

        let tuning = current_tuning(&self.config);
        let need_chroma = self
            .cached_extraction
            .as_ref()
            .is_none_or(|(p, t, _)| *p != wall_path || *t != tuning);

        let want_raster = if !self.headless
            && self.config.theme.wallpaper_backend == WallpaperBackend::Builtin
        {
            self.wallpaper_viewport_phys
        } else {
            None
        };

        let need_raster = match want_raster {
            Some((rw, rh)) => self.ready_wallpaper.as_ref().is_none_or(|r| {
                r.path != wall_path || r.phys_w != rw || r.phys_h != rh
            }),
            None => false,
        };

        if !need_chroma && !need_raster {
            return;
        }

        if let Some(tx) = &self.wallpaper_tx {
            let generation = self.wallpaper_gen.fetch_add(1, Ordering::SeqCst) + 1;
            let _ = tx.send(WallpaperJob {
                generation,
                path: wall_path,
                tuning,
                raster_size: want_raster,
            });
        }
    }

    fn metrics(&self) -> DaemonMetrics {
        let (frames_submitted, wakeups) = self.telemetry.snapshot();
        DaemonMetrics {
            backend: self.compositor.backend_name().to_string(),
            headless: self.headless,
            frames_submitted,
            wakeups,
            active_animations: self.idle_gate.active_count(),
            mapped_surfaces: self.mapped_surfaces.iter().cloned().collect(),
            registered_helpers: self.helpers.keys().cloned().collect(),
        }
    }

    fn toggle_surface(&mut self, name: &str) -> Result<String, String> {
        let surface = SurfaceId::parse_name(name)
            .ok_or_else(|| format!("unknown surface '{name}'"))?;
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

/// Spawn the single-decode asynchronous wallpaper & OKLCH chroma worker thread.
fn spawn_wallpaper_worker(
    state: Arc<Mutex<DaemonState>>,
    gen_counter: Arc<AtomicU64>,
) -> mpsc::Sender<WallpaperJob> {
    let (tx, rx) = mpsc::channel::<WallpaperJob>();
    let _ = thread::Builder::new()
        .name("sigv-wallpaper-worker".into())
        .spawn(move || {
            for job in rx {
                // Skip superseded jobs immediately when user rapidly flips wallpapers.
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
                let ready_wall = job.raster_size.and_then(|(w, h)| {
                    rasterize_dynamic_image_xrgb8888(&img, w, h)
                        .map(|bytes| ReadyWallpaper {
                            path: job.path.clone(),
                            phys_w: w,
                            phys_h: h,
                            xrgb8888: Arc::new(bytes),
                        })
                        .ok()
                });

                if job.generation < gen_counter.load(Ordering::SeqCst) {
                    continue;
                }

                let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
                if let Ok(mut guard) = state.lock() {
                    if let Some(ext) = extraction {
                        guard.cached_extraction = Some((job.path.clone(), job.tuning, ext));
                        guard.tokens =
                            resolve_tokens_cached(&guard.config, guard.cached_extraction.as_ref());
                    }
                    if let Some(rw) = ready_wall {
                        guard.ready_wallpaper = Some(rw);
                    }
                    eprintln!(
                        "[sigv-wallpaper] decoded + extracted + rasterized {} in {:.1}ms",
                        job.path.display(),
                        elapsed_ms
                    );
                    guard.notify_ui(WakeSignal::Redraw);
                }
            }
        });
    tx
}

struct DaemonShellApp {
    state: Arc<Mutex<DaemonState>>,
    last_minute: u32,
}

impl ShellApp for DaemonShellApp {
    fn bar_geometry(&self) -> BarGeometry {
        let guard = self.state.lock().expect("state lock");
        BarGeometry {
            edge: guard.config.bar.edge,
            height_px: guard.config.bar.height_px,
            left_width_px: guard.config.bar.left_width_px,
            blur_enabled: guard.config.theme.material == Material::Blur,
        }
    }

    fn builtin_wallpaper_path(&self) -> Option<PathBuf> {
        let guard = self.state.lock().expect("state lock");
        if guard.config.theme.wallpaper_backend == WallpaperBackend::Builtin {
            guard.config.theme.wallpaper.clone()
        } else {
            None
        }
    }

    fn on_wallpaper_viewport_size(&mut self, phys_w: u32, phys_h: u32) {
        if let Ok(mut guard) = self.state.lock()
            && guard.wallpaper_viewport_phys != Some((phys_w, phys_h))
        {
            guard.wallpaper_viewport_phys = Some((phys_w, phys_h));
            guard.sync_theme_and_wallpaper();
        }
    }

    fn ready_wallpaper(&self) -> Option<ReadyWallpaper> {
        self.state
            .lock()
            .ok()
            .and_then(|g| g.ready_wallpaper.clone())
    }

    fn build_bar(&self, logical_w: f32, logical_h: f32, _scale: f32) -> Element {
        let guard = self.state.lock().expect("state lock");
        let comp = guard.compositor.snapshot();
        bar::build_sigv_bar(
            &guard.config,
            &guard.tokens,
            &comp,
            &guard.mapped_surfaces,
            logical_w,
            logical_h,
        )
    }

    fn on_interaction(&mut self, event: ShellInteraction) -> bool {
        let Ok(mut guard) = self.state.lock() else {
            return false;
        };
        match event {
            ShellInteraction::Click(WidgetId::WorkspaceSlot(idx)) => {
                let _ = guard.compositor.focus_workspace(idx);
                true
            }
            ShellInteraction::Scroll {
                target: Some(WidgetId::WorkspaceSlot(_) | WidgetId::WorkspaceRail),
                delta_y,
            } => {
                let snap = guard.compositor.snapshot();
                if snap.workspaces.is_empty() {
                    return false;
                }
                let cur_pos = snap
                    .workspaces
                    .iter()
                    .position(|w| w.is_focused || w.is_active)
                    .unwrap_or(0);
                let next_pos = if delta_y > 0.0 {
                    (cur_pos + 1).min(snap.workspaces.len() - 1)
                } else {
                    cur_pos.saturating_sub(1)
                };
                let target_idx = snap.workspaces[next_pos].idx;
                let _ = guard.compositor.focus_workspace(target_idx);
                true
            }
            ShellInteraction::Click(WidgetId::StatusCluster) => {
                let _ = guard.toggle_surface("control");
                true
            }
            ShellInteraction::Click(WidgetId::ClockTrigger) => {
                let _ = guard.toggle_surface("inbox");
                true
            }
            ShellInteraction::Click(WidgetId::DistroMenu) => {
                let _ = guard.toggle_surface("launcher");
                true
            }
            ShellInteraction::Click(WidgetId::Custom(ref name)) if name == "tray" => {
                let _ = guard.toggle_surface("tray");
                true
            }
            _ => false,
        }
    }

    fn on_tick_or_wake(&mut self) -> bool {
        let now_min = Local::now().minute();
        self.last_minute = now_min;
        true
    }

    fn secs_until_next_clock_tick(&self) -> u64 {
        let sec = Local::now().second();
        u64::from(60_u32.saturating_sub(sec)).max(1)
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

fn handle_helper_connection(stream: UnixStream, state: Arc<Mutex<DaemonState>>) {
    let Ok(write_half) = stream.try_clone() else {
        return;
    };
    let reader = BufReader::new(stream);
    let mut registered_id: Option<String> = None;

    for line in reader.lines() {
        let Ok(line) = line else { break };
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
                    guard.helpers.insert(
                        id.clone(),
                        ConnectedHelper {
                            slot,
                            stream: stream_clone,
                            last_payload: None,
                        },
                    );
                    let _ = guard.send_helper_message(&id, &DaemonToHelper::Ack { id: id.clone() });
                    registered_id = Some(id);
                }
            }
            HelperToDaemon::Data { id, payload } => {
                if let Ok(mut guard) = state.lock()
                    && let Some(helper) = guard.helpers.get_mut(&id)
                {
                    let _ = &helper.slot;
                    helper.last_payload = Some(payload);
                    guard.notify_ui(WakeSignal::Redraw);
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
                        guard.notify_ui(WakeSignal::Redraw);
                        CliResponse::Ok {
                            message: format!("focused workspace {idx}"),
                            metrics: None,
                            compositor: Some(guard.compositor.snapshot()),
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
                    guard.sync_theme_and_wallpaper();
                    apply_external_wallpaper_if_needed(&guard.config);
                    let _ = guard.config.save_to_dir(&guard.config_dir);
                    guard.notify_ui(WakeSignal::Redraw);
                    CliResponse::Ok {
                        message: format!(
                            "theme updated (polarity={:?} material={:?} scheme={})",
                            guard.config.theme.polarity,
                            guard.config.theme.material,
                            guard.config.theme.scheme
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
                CliRequest::Reload => match SigvConfig::load_from_dir(&guard.config_dir) {
                    Ok(cfg) => {
                        guard.config = cfg;
                        guard.sync_theme_and_wallpaper();
                        apply_external_wallpaper_if_needed(&guard.config);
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

    let state = Arc::new(Mutex::new(DaemonState {
        config_dir: cfg_dir.clone(),
        runtime_dir: rt_dir.clone(),
        config,
        cached_extraction: None,
        tokens: initial_tokens,
        ready_wallpaper: None,
        wallpaper_viewport_phys: None,
        wallpaper_gen: Arc::clone(&wallpaper_gen),
        wallpaper_tx: None,
        headless: !use_wayland,
        compositor,
        idle_gate: ZeroIdleGate::default(),
        telemetry: Arc::clone(&telemetry),
        mapped_surfaces,
        helpers: BTreeMap::new(),
        shutdown: Arc::clone(&shutdown),
        wake_tx,
    }));

    // Start single-decode async wallpaper + OKLCH chroma worker and enqueue initial load
    let wp_tx = spawn_wallpaper_worker(Arc::clone(&state), Arc::clone(&wallpaper_gen));
    if let Ok(mut guard) = state.lock() {
        guard.wallpaper_tx = Some(wp_tx);
        guard.sync_theme_and_wallpaper();
    }

    eprintln!(
        "[sigv-daemon] ready (wayland={}, config={}, runtime={})",
        use_wayland,
        cfg_dir.display(),
        rt_dir.display()
    );

    // Zero-poll Linux inotify config hot-reload thread
    if let Ok(mut watcher) = ConfigWatcher::new(&cfg_dir) {
        let cfg_state = Arc::clone(&state);
        let watch_dir = cfg_dir.clone();
        let _ = thread::Builder::new()
            .name("sigv-config-watch".into())
            .spawn(move || {
                while let Ok(changed) = watcher.wait_for_toml_change() {
                    match SigvConfig::load_from_dir(&watch_dir) {
                        Ok(new_cfg) => {
                            if let Ok(mut guard) = cfg_state.lock() {
                                // Avoid redundant reloads triggered by our own atomic save
                                if guard.config == new_cfg {
                                    continue;
                                }
                                guard.config = new_cfg;
                                guard.sync_theme_and_wallpaper();
                                apply_external_wallpaper_if_needed(&guard.config);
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
            last_minute: Local::now().minute(),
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

    if let Ok(guard) = state.lock() {
        cleanup_sockets(&guard.runtime_dir);
    }
    eprintln!("[sigv-daemon] exited cleanly");
}
