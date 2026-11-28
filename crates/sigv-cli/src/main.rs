//! Fast zero-GPU CLI client (`sigv`) speaking JSON-Lines over `$SIGV_RUNTIME_DIR/cli.sock`.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use sigv_config::runtime_dir;
use sigv_ipc::{CLI_SOCKET_NAME, CliRequest, CliResponse};

#[derive(Debug, Parser)]
#[command(name = "sigv", about = "Control client for sigv-daemon")]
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
    /// Toggle a layer surface (bar, control, inbox, media, tray, launcher, osd, notify).
    Toggle { surface: String },
    /// Focus a workspace index via the active compositor backend.
    Workspace { idx: u8 },
    /// Send a visibility/occlusion guard event to a connected Python helper.
    HelperVisibility {
        id: String,
        #[arg(long)]
        visible: bool,
        #[arg(long)]
        occluded: bool,
    },
    /// Reload SIGV configuration files.
    Reload,
    /// Gracefully stop sigv-daemon.
    Shutdown,
}

fn send_request(sock: &Path, req: &CliRequest) -> Result<CliResponse, String> {
    let mut stream = UnixStream::connect(sock)
        .map_err(|err| format!("failed to connect to {}: {err}", sock.display()))?;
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

fn main() {
    let args = Args::parse();
    let sock = args
        .runtime_dir
        .unwrap_or_else(runtime_dir)
        .join(CLI_SOCKET_NAME);

    let req = match args.command {
        Command::Ping => CliRequest::Ping,
        Command::Status => CliRequest::Status,
        Command::Metrics => CliRequest::Metrics,
        Command::Toggle { surface } => CliRequest::Toggle { surface },
        Command::Workspace { idx } => CliRequest::FocusWorkspace { idx },
        Command::HelperVisibility {
            id,
            visible,
            occluded,
        } => CliRequest::SetHelperVisibility {
            id,
            visible,
            occluded,
        },
        Command::Reload => CliRequest::Reload,
        Command::Shutdown => CliRequest::Shutdown,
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
                    CliResponse::Ok { message, metrics } => {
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
