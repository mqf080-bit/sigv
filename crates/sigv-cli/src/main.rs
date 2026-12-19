//! Fast zero-GPU CLI client (`sigv`) speaking JSON-Lines over `$SIGV_RUNTIME_DIR/cli.sock`
//! plus standalone offline tools (`sigv chroma`, `sigv motion`, `sigv config`).

mod doctor;
mod tools;
mod update;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::{Parser, Subcommand};
use sigv_chroma::{
    ChromaMaterial, ChromaPolarity, ChromaScheme, ChromaTuning, extract_from_path,
};
use sigv_config::{SigvConfig, config_dir, runtime_dir};
use sigv_ipc::{CLI_SOCKET_NAME, CliRequest, CliResponse};
use sigv_motion::{MotionEdge, MotionPersonality, MotionSpec};

#[derive(Debug, Parser)]
#[command(name = "sigv", version, about = "Control client and utility toolkit for SIGV")]
struct Args {
    /// Override SIGV runtime socket directory (defaults to $SIGV_RUNTIME_DIR).
    #[arg(long)]
    runtime_dir: Option<PathBuf>,

    /// Print raw JSON response.
    #[arg(long)]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check whether sigv-daemon is alive.
    Ping,
    /// Show daemon status and Zero-Idle metrics.
    Status,
    /// Alias for printing Zero-Idle render metrics.
    Metrics,
    /// Query current workspaces and focused window from active compositor backend.
    Workspaces,
    /// Toggle a layer surface (bar, control, inbox, media, tray, launcher, dashboard, osd, notify).
    Toggle { surface: String },
    /// Lock the active Wayland session via two-stage `sigv-lock`.
    Lock,
    /// Focus a workspace index via the active compositor backend.
    Workspace { idx: u8 },
    /// Live-update theme polarity, material, chroma scheme, wallpaper, grain, or clock font.
    Theme {
        #[command(subcommand)]
        action: ThemeAction,
    },
    /// Live-update floating sigv-bar placement, form (rail | tri-island), or bridge hairline.
    Bar {
        #[command(subcommand)]
        action: BarAction,
    },
    /// Live-update standalone desktop widget surface style (wireframe | frosted | matte | toggle).
    Widget {
        #[command(subcommand)]
        action: WidgetAction,
    },
    /// Trigger the 48px recessed OSD meter prism (vol | bri).
    Osd {
        #[command(subcommand)]
        action: OsdAction,
    },
    /// Send or clear desktop notifications on sigv-notify.
    Notify {
        #[command(subcommand)]
        action: NotifyAction,
    },
    /// Send a visibility/occlusion guard event to a connected Python helper.
    HelperVisibility {
        id: String,
        #[arg(long)]
        visible: bool,
        #[arg(long)]
        occluded: bool,
    },
    /// Send an interactive action or inspect connected Python helpers.
    Helper {
        #[command(subcommand)]
        action: HelperAction,
    },
    /// Reload SIGV configuration files.
    Reload,
    /// Gracefully stop sigv-daemon.
    Shutdown,
    /// Extract 6-color OKLCH chroma tokens from a wallpaper or album cover.
    Chroma {
        /// Path to PNG / JPEG / WebP image.
        image: PathBuf,
        /// Scheme name: vivid | adjacent | industrial | obsidian | chalk.
        #[arg(long, default_value = "vivid")]
        scheme: String,
        /// Polarity: dark | light.
        #[arg(long, default_value = "dark")]
        polarity: String,
        /// Material: blur | matte.
        #[arg(long, default_value = "blur")]
        material: String,
    },
    /// Export locked `sigv.motion-tokens/v1.0` JSON for a motion personality.
    MotionExport {
        /// Personality: expo | tactical | sculptural | zero.
        #[arg(long, default_value = "expo")]
        preset: String,
        /// Edge: bottom | top | left.
        #[arg(long, default_value = "bottom")]
        edge: String,
    },
    /// Show configuration leaf diffs against locked v1.0 defaults.
    ConfigDiff {
        /// Override config directory (defaults to $XDG_CONFIG_HOME/sigv).
        #[arg(long)]
        config_dir: Option<PathBuf>,
    },
    /// Diagnose the S4 Niri session (Wayland protocols, D-Bus, KDL include order, tools).
    Doctor {
        /// Back up config.kdl and move/add the SIGV theme include after the last layout block.
        #[arg(long)]
        fix: bool,
        /// Override config directory (defaults to $XDG_CONFIG_HOME/sigv).
        #[arg(long)]
        config_dir: Option<PathBuf>,
    },
    /// Check for and install the latest SIGV release from GitHub.
    Update {
        /// Only report the installed and latest versions; install nothing.
        #[arg(long)]
        check: bool,
        /// Reinstall even when the installed version already matches latest.
        #[arg(long, conflicts_with = "check")]
        force: bool,
        /// Install files without restarting the running sigv-daemon.
        #[arg(long)]
        no_restart: bool,
    },
    /// Run SIGV-skinned Wayland desktop utilities (clipboard, emoji, color, screenshot).
    Tool {
        #[command(subcommand)]
        action: tools::ToolAction,
    },
}

#[derive(Debug, Subcommand)]
enum ThemeAction {
    /// Set or toggle polarity (dark | light | toggle).
    Polarity { value: String },
    /// Set or toggle surface material (blur | matte | toggle).
    Material { value: String },
    /// Set chroma scheme (vivid | adjacent | industrial | obsidian | chalk).
    Scheme { value: String },
    /// Set wallpaper path (single-decode OKLCH + Layer::Background update).
    Wallpaper { path: PathBuf },
    /// Set mineral film grain opacity (eco | standard | heavy | <float 0.0..0.12>).
    Grain { value: String },
    /// Set monumental display clock font preset (01..06).
    Font { value: String },
}

#[derive(Debug, Subcommand)]
enum BarAction {
    /// Set bar edge placement (bottom | top | left).
    Edge { value: String },
    /// Set floating bar form (rail | tri-island | toggle).
    Form { value: String },
    /// Toggle optional 1px hairline bridge behind Form B Tri-Island gaps (on | off | toggle).
    Bridge { value: String },
}

#[derive(Debug, Subcommand)]
enum WidgetAction {
    /// Set standalone desktop widget surface style (wireframe | frosted | matte | toggle).
    Style { value: String },
}

#[derive(Debug, Subcommand)]
enum OsdAction {
    /// Show volume OSD (`0..=150`, `>90` triggers Overdrive alarm).
    Vol {
        value: u32,
        #[arg(long)]
        muted: bool,
    },
    /// Show display brightness OSD (`0..=100`).
    Bri { value: u32 },
    /// Raise the default sink by 5% (or `--step`) and show the volume OSD.
    VolUp {
        #[arg(long, default_value_t = 5)]
        step: u8,
    },
    /// Lower the default sink by 5% (or `--step`) and show the volume OSD.
    VolDown {
        #[arg(long, default_value_t = 5)]
        step: u8,
    },
    /// Toggle default sink mute and show the volume OSD.
    VolMute,
    /// Raise backlight by 5% (or `--step`) and show the brightness OSD.
    BriUp {
        #[arg(long, default_value_t = 5)]
        step: u8,
    },
    /// Lower backlight by 5% (or `--step`, never below 1%) and show the brightness OSD.
    BriDown {
        #[arg(long, default_value_t = 5)]
        step: u8,
    },
}

#[derive(Debug, Subcommand)]
enum NotifyAction {
    /// Push a notification card onto sigv-notify stack.
    Send {
        title: String,
        #[arg(default_value = "")]
        body: String,
        #[arg(long, default_value = "normal")]
        urgency: String,
        #[arg(long, default_value = "SIGV")]
        app: String,
    },
    /// Clear all active notification cards.
    Clear,
}

#[derive(Debug, Subcommand)]
enum HelperAction {
    /// List connected Python helpers, active widgets, and restart telemetry.
    List,
    /// Send an interactive action event to a connected Python helper.
    Action {
        id: String,
        action: String,
        #[arg(default_value = "")]
        arg: String,
    },
}

pub(crate) fn send_request_with_timeout(
    sock: &Path,
    req: &CliRequest,
    timeout: Duration,
) -> Result<CliResponse, String> {
    let mut stream = UnixStream::connect(sock)
        .map_err(|err| format!("failed to connect to {}: {err}", sock.display()))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let encoded = serde_json::to_string(req).map_err(|err| err.to_string())?;
    writeln!(stream, "{encoded}").map_err(|err| err.to_string())?;
    stream.flush().map_err(|err| err.to_string())?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|err| format!("failed to read daemon response: {err}"))?;
    serde_json::from_str::<CliResponse>(&line)
        .map_err(|err| format!("invalid response JSON: {err}"))
}

fn send_request(sock: &Path, req: &CliRequest) -> Result<CliResponse, String> {
    send_request_with_timeout(sock, req, Duration::from_secs(3))
}

fn parse_scheme(s: &str) -> ChromaScheme {
    match s.trim().to_ascii_lowercase().as_str() {
        "adjacent" => ChromaScheme::Adjacent,
        "industrial" => ChromaScheme::Industrial,
        "obsidian" => ChromaScheme::Obsidian,
        "chalk" => ChromaScheme::Chalk,
        _ => ChromaScheme::Vivid,
    }
}

fn main() {
    let args = Args::parse();

    // Standalone local commands that do not require a running daemon
    match &args.command {
        Command::Doctor { fix, config_dir } => {
            std::process::exit(doctor::run(*fix, config_dir.clone()));
        }
        Command::Update {
            check,
            force,
            no_restart,
        } => match update::run(*check, *force, *no_restart) {
            Ok(code) => std::process::exit(code),
            Err(err) => {
                eprintln!("error: {err}");
                std::process::exit(1);
            }
        },
        Command::Chroma {
            image,
            scheme,
            polarity,
            material,
        } => {
            let res = match extract_from_path(image, ChromaTuning::default()) {
                Ok(r) => r,
                Err(err) => {
                    eprintln!("error: {err}");
                    std::process::exit(1);
                }
            };
            let sc = parse_scheme(scheme);
            let pol = if polarity.eq_ignore_ascii_case("light") {
                ChromaPolarity::Light
            } else {
                ChromaPolarity::Dark
            };
            let mat = if material.eq_ignore_ascii_case("matte") {
                ChromaMaterial::Matte
            } else {
                ChromaMaterial::Blur
            };
            let file_name = image
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("image");
            if args.json {
                match res.export_tokens_json("CLI", file_name, sc, pol, mat) {
                    Ok(json) => println!("{json}"),
                    Err(err) => {
                        eprintln!("error: {err}");
                        std::process::exit(1);
                    }
                }
            } else {
                let t = res.scheme(sc).for_polarity(pol);
                println!(
                    "{} ({}x{}) decode={:.2}ms analysis={:.2}ms\n  scheme={} polarity={:?} material={:?}\n  sig-vivid={} sig-soft={} sig-secondary={} sig-tertiary={}\n  surface-base={} surface-elevated={} alpha-blur={:.3}\n  WCAG worst-blur: text={:.2} secondary={:.2} muted={:.2} vivid={:.2}",
                    file_name,
                    res.width,
                    res.height,
                    res.decode_ms,
                    res.analysis_ms,
                    sc.display_name(),
                    pol,
                    mat,
                    t.sig_vivid.to_hex(),
                    t.sig_soft.to_hex(),
                    t.sig_secondary.to_hex(),
                    t.sig_tertiary.to_hex(),
                    t.surface_base.to_hex(),
                    t.surface_elevated.to_hex(),
                    t.alpha_blur,
                    t.contrast.text,
                    t.contrast.secondary,
                    t.contrast.muted,
                    t.contrast.vivid,
                );
            }
            return;
        }
        Command::MotionExport { preset, edge } => {
            let p = match preset.trim().to_ascii_lowercase().as_str() {
                "tactical" => MotionPersonality::TacticalSnap,
                "sculptural" => MotionPersonality::SculpturalGlide,
                "zero" => MotionPersonality::ZeroMotion,
                _ => MotionPersonality::SigvExpo,
            };
            let e = match edge.trim().to_ascii_lowercase().as_str() {
                "top" => MotionEdge::Top,
                "left" => MotionEdge::Left,
                _ => MotionEdge::Bottom,
            };
            match MotionSpec::from_personality(p).export_tokens_json(e) {
                Ok(json) => println!("{json}"),
                Err(err) => {
                    eprintln!("error: {err}");
                    std::process::exit(1);
                }
            }
            return;
        }
        Command::ConfigDiff { config_dir: dir } => {
            let path = dir.clone().unwrap_or_else(config_dir);
            let cfg = match SigvConfig::load_from_dir(&path) {
                Ok(c) => c,
                Err(err) => {
                    eprintln!("error: {err}");
                    std::process::exit(1);
                }
            };
            let diffs = cfg.diff_from_defaults();
            if args.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&diffs).unwrap_or_else(|_| "[]".into())
                );
            } else if diffs.is_empty() {
                println!("Modified (0) — all settings match v1.0 defaults");
            } else {
                println!("Modified ({}):", diffs.len());
                for d in diffs {
                    println!(
                        "  {} :: {} : {} -> {}",
                        d.file, d.key, d.default_value, d.current_value
                    );
                }
            }
            return;
        }
        Command::Tool { action } => {
            let rt_dir = args.runtime_dir.clone().unwrap_or_else(runtime_dir);
            let sock = rt_dir.join(CLI_SOCKET_NAME);
            match tools::run_tool(action, &sock) {
                Ok(msg) => {
                    if !msg.is_empty() && msg != "cancelled" {
                        println!("{msg}");
                    }
                    return;
                }
                Err(err) => {
                    // Keybind-launched tools have no visible terminal; surface failures as a toast.
                    tools::notify_error(&sock, &err);
                    eprintln!("error: {err}");
                    std::process::exit(1);
                }
            }
        }
        _ => {}
    }

    let sock = args
        .runtime_dir
        .unwrap_or_else(runtime_dir)
        .join(CLI_SOCKET_NAME);

    let req = match args.command {
        Command::Ping => CliRequest::Ping,
        Command::Status => CliRequest::Status,
        Command::Metrics => CliRequest::Metrics,
        Command::Workspaces => CliRequest::Workspaces,
        Command::Toggle { surface } => CliRequest::Toggle { surface },
        Command::Lock => CliRequest::Lock,
        Command::Workspace { idx } => CliRequest::FocusWorkspace { idx },
        Command::Theme { action } => match action {
            ThemeAction::Polarity { value } => CliRequest::SetTheme {
                polarity: Some(value),
                material: None,
                scheme: None,
                wallpaper: None,
                grain: None,
                display_font: None,
            },
            ThemeAction::Material { value } => CliRequest::SetTheme {
                polarity: None,
                material: Some(value),
                scheme: None,
                wallpaper: None,
                grain: None,
                display_font: None,
            },
            ThemeAction::Scheme { value } => CliRequest::SetTheme {
                polarity: None,
                material: None,
                scheme: Some(value),
                wallpaper: None,
                grain: None,
                display_font: None,
            },
            ThemeAction::Wallpaper { path } => {
                let abs = path.canonicalize().unwrap_or(path);
                CliRequest::SetTheme {
                    polarity: None,
                    material: None,
                    scheme: None,
                    wallpaper: Some(abs.to_string_lossy().into_owned()),
                    grain: None,
                    display_font: None,
                }
            }
            ThemeAction::Grain { value } => CliRequest::SetTheme {
                polarity: None,
                material: None,
                scheme: None,
                wallpaper: None,
                grain: Some(value),
                display_font: None,
            },
            ThemeAction::Font { value } => CliRequest::SetTheme {
                polarity: None,
                material: None,
                scheme: None,
                wallpaper: None,
                grain: None,
                display_font: Some(value),
            },
        },
        Command::Bar { action } => match action {
            BarAction::Edge { value } => CliRequest::SetBarEdge { edge: value },
            BarAction::Form { value } => CliRequest::SetBarForm { form: value },
            BarAction::Bridge { value } => CliRequest::SetBarBridge { value },
        },
        Command::Widget { action } => match action {
            WidgetAction::Style { value } => CliRequest::SetWidgetStyle { style: value },
        },
        Command::Osd { action } => osd_action_to_request(action),
        Command::Notify { action } => match action {
            NotifyAction::Send {
                title,
                body,
                urgency,
                app,
            } => CliRequest::NotifySend {
                app,
                title,
                body,
                urgency,
            },
            NotifyAction::Clear => CliRequest::NotifyClear,
        },
        Command::HelperVisibility {
            id,
            visible,
            occluded,
        } => CliRequest::SetHelperVisibility {
            id,
            visible,
            occluded,
        },
        Command::Helper { action } => match action {
            HelperAction::List => CliRequest::HelperList,
            HelperAction::Action { id, action, arg } => CliRequest::HelperAction { id, action, arg },
        },
        Command::Reload => CliRequest::Reload,
        Command::Shutdown => CliRequest::Shutdown,
        Command::Chroma { .. }
        | Command::MotionExport { .. }
        | Command::ConfigDiff { .. }
        | Command::Doctor { .. }
        | Command::Update { .. }
        | Command::Tool { .. } => {
            unreachable!()
        }
    };

    match send_request(&sock, &req) {
        Ok(resp) => {
            if args.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&resp).unwrap_or_else(|_| "{}".into())
                );
            } else {
                match &resp {
                    CliResponse::Ok {
                        message,
                        metrics,
                        compositor,
                    } => {
                        println!("{message}");
                        if let Some(m) = metrics {
                            println!(
                                "backend={} headless={} frames={} wakeups={} active_anim={} mapped={:?} helpers={:?}",
                                m.backend,
                                m.headless,
                                m.frames_submitted,
                                m.wakeups,
                                m.active_animations,
                                m.mapped_surfaces,
                                m.registered_helpers
                            );
                        }
                        if let Some(c) = compositor {
                            println!(
                                "compositor={} workspaces={} focused_window={:?}",
                                c.backend_name,
                                c.workspaces.len(),
                                c.focused_window_title
                            );
                            for ws in &c.workspaces {
                                let mark = if ws.is_focused { "*" } else { " " };
                                println!(
                                    "  [{mark}] ws#{} output={} windows={}",
                                    ws.idx, ws.output, ws.window_count
                                );
                            }
                        }
                    }
                    CliResponse::Error { message } => {
                        eprintln!("error: {message}");
                        std::process::exit(1);
                    }
                }
            }
            if matches!(resp, CliResponse::Error { .. }) {
                std::process::exit(1);
            }
        }
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
    }
}

fn osd_action_to_request(action: OsdAction) -> CliRequest {
    match action {
        OsdAction::Vol { value, muted } => CliRequest::ShowOsd {
            kind: "volume".into(),
            value,
            muted,
        },
        OsdAction::Bri { value } => CliRequest::ShowOsd {
            kind: "brightness".into(),
            value: value.min(100),
            muted: false,
        },
        OsdAction::VolUp { step } => CliRequest::AdjustOsd {
            kind: "volume".into(),
            delta: i32::from(step.clamp(1, 50)),
            mute_toggle: false,
        },
        OsdAction::VolDown { step } => CliRequest::AdjustOsd {
            kind: "volume".into(),
            delta: -i32::from(step.clamp(1, 50)),
            mute_toggle: false,
        },
        OsdAction::VolMute => CliRequest::AdjustOsd {
            kind: "volume".into(),
            delta: 0,
            mute_toggle: true,
        },
        OsdAction::BriUp { step } => CliRequest::AdjustOsd {
            kind: "brightness".into(),
            delta: i32::from(step.clamp(1, 50)),
            mute_toggle: false,
        },
        OsdAction::BriDown { step } => CliRequest::AdjustOsd {
            kind: "brightness".into(),
            delta: -i32::from(step.clamp(1, 50)),
            mute_toggle: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osd_adjust_defaults_to_five_percent_and_honors_step_override() {
        let parse_osd = |argv: &[&str]| -> CliRequest {
            let cli = Args::try_parse_from(argv).expect("cli parse");
            match cli.command {
                Command::Osd { action } => osd_action_to_request(action),
                other => panic!("expected osd command, got {other:?}"),
            }
        };

        assert!(matches!(
            parse_osd(&["sigv", "osd", "vol-up"]),
            CliRequest::AdjustOsd {
                ref kind,
                delta: 5,
                mute_toggle: false
            } if kind == "volume"
        ));
        assert!(matches!(
            parse_osd(&["sigv", "osd", "vol-down"]),
            CliRequest::AdjustOsd {
                ref kind,
                delta: -5,
                mute_toggle: false
            } if kind == "volume"
        ));
        assert!(matches!(
            parse_osd(&["sigv", "osd", "bri-up"]),
            CliRequest::AdjustOsd {
                ref kind,
                delta: 5,
                mute_toggle: false
            } if kind == "brightness"
        ));
        assert!(matches!(
            parse_osd(&["sigv", "osd", "bri-down"]),
            CliRequest::AdjustOsd {
                ref kind,
                delta: -5,
                mute_toggle: false
            } if kind == "brightness"
        ));
        assert!(matches!(
            parse_osd(&["sigv", "osd", "vol-up", "--step", "2"]),
            CliRequest::AdjustOsd {
                ref kind,
                delta: 2,
                mute_toggle: false
            } if kind == "volume"
        ));
        assert!(matches!(
            parse_osd(&["sigv", "osd", "bri-down", "--step", "0"]),
            CliRequest::AdjustOsd {
                ref kind,
                delta: -1,
                mute_toggle: false
            } if kind == "brightness"
        ));
    }
}
