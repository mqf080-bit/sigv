//! SIGV resident desktop shell daemon (`sigv-daemon`).
//!
//! M0 establishes the runtime socket topology (`cli.sock` + `widgets.sock`), isolated config loading,
//! `--mock-niri` / `--headless` execution modes, and Zero-Idle metrics reporting.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

use clap::Parser;
use sigv_config::{SigvConfig, config_dir, runtime_dir};
use sigv_ipc::{
    CLI_SOCKET_NAME, CliRequest, CliResponse, CompositorBackend, DaemonMetrics, DaemonToHelper,
    HelperToDaemon, MockCompositorBackend, WIDGETS_SOCKET_NAME,
};
use sigv_motion::ZeroIdleGate;
use sigv_render::SurfaceId;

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

struct DaemonState {
    config_dir: PathBuf,
    runtime_dir: PathBuf,
    config: SigvConfig,
    headless: bool,
    compositor: Box<dyn CompositorBackend>,
    idle_gate: ZeroIdleGate,
    frames_submitted: u64,
    wakeups: u64,
    mapped_surfaces: BTreeSet<String>,
    helpers: BTreeMap<String, ConnectedHelper>,
}

impl DaemonState {
    fn metrics(&self) -> DaemonMetrics {
        DaemonMetrics {
            backend: self.compositor.backend_name().to_string(),
            headless: self.headless,
            frames_submitted: self.frames_submitted,
            wakeups: self.wakeups,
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
                },
                CliRequest::Status | CliRequest::Metrics => CliResponse::Ok {
                    message: "ok".into(),
                    metrics: Some(guard.metrics()),
                },
                CliRequest::Toggle { surface } => match guard.toggle_surface(&surface) {
                    Ok(message) => CliResponse::Ok {
                        message,
                        metrics: Some(guard.metrics()),
                    },
                    Err(message) => CliResponse::Error { message },
                },
                CliRequest::FocusWorkspace { idx } => match guard.compositor.focus_workspace(idx) {
                    Ok(()) => CliResponse::Ok {
                        message: format!("focused workspace {idx}"),
                        metrics: None,
                    },
                    Err(err) => CliResponse::Error {
                        message: err.to_string(),
                    },
                },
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
                    },
                    Err(message) => CliResponse::Error { message },
                },
                CliRequest::Reload => match SigvConfig::load_from_dir(&guard.config_dir) {
                    Ok(cfg) => {
                        guard.config = cfg;
                        CliResponse::Ok {
                            message: "config reloaded".into(),
                            metrics: None,
                        }
                    }
                    Err(err) => CliResponse::Error {
                        message: err.to_string(),
                    },
                },
                CliRequest::Shutdown => {
                    guard.broadcast_shutdown();
                    should_shutdown = true;
                    CliResponse::Ok {
                        message: "shutting down".into(),
                        metrics: Some(guard.metrics()),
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

fn main() {
    let args = Args::parse();
    let cfg_dir = args.config_dir.unwrap_or_else(config_dir);
    let rt_dir = args.runtime_dir.unwrap_or_else(runtime_dir);

    if let Err(err) = fs::create_dir_all(&rt_dir) {
        eprintln!("[sigv-daemon] failed to create runtime dir {}: {err}", rt_dir.display());
        std::process::exit(1);
    }

    let config = match SigvConfig::load_from_dir(&cfg_dir) {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("[sigv-daemon] config load error: {err} (falling back to defaults)");
            SigvConfig::default()
        }
    };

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

    // M0 uses MockCompositorBackend; M1 wires live NiriBackend when --mock-niri is false and $NIRI_SOCKET is set.
    let _use_mock = args.mock_niri || std::env::var("NIRI_SOCKET").is_err();
    let compositor: Box<dyn CompositorBackend> = Box::new(MockCompositorBackend::default());

    cleanup_sockets(&rt_dir);

    let cli_sock_path = rt_dir.join(CLI_SOCKET_NAME);
    let widgets_sock_path = rt_dir.join(WIDGETS_SOCKET_NAME);

    let cli_listener = UnixListener::bind(&cli_sock_path).unwrap_or_else(|err| {
        eprintln!("[sigv-daemon] bind {} failed: {err}", cli_sock_path.display());
        std::process::exit(1);
    });
    let widgets_listener = UnixListener::bind(&widgets_sock_path).unwrap_or_else(|err| {
        eprintln!("[sigv-daemon] bind {} failed: {err}", widgets_sock_path.display());
        std::process::exit(1);
    });

    let state = Arc::new(Mutex::new(DaemonState {
        config_dir: cfg_dir.clone(),
        runtime_dir: rt_dir.clone(),
        config,
        headless: args.headless,
        compositor,
        idle_gate: ZeroIdleGate::default(),
        frames_submitted: 0,
        wakeups: 0,
        mapped_surfaces,
        helpers: BTreeMap::new(),
    }));

    eprintln!(
        "[sigv-daemon] ready (headless={}, config={}, runtime={})",
        args.headless,
        cfg_dir.display(),
        rt_dir.display()
    );

    let helper_state = Arc::clone(&state);
    thread::spawn(move || {
        for stream in widgets_listener.incoming().flatten() {
            let s = Arc::clone(&helper_state);
            thread::spawn(move || handle_helper_connection(stream, s));
        }
    });

    for stream in cli_listener.incoming().flatten() {
        if handle_cli_connection(stream, Arc::clone(&state)) {
            break;
        }
    }

    if let Ok(guard) = state.lock() {
        cleanup_sockets(&guard.runtime_dir);
    }
    eprintln!("[sigv-daemon] exited cleanly");
}
