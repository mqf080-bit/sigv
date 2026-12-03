//! SIGV on-demand Full Desktop Control Center (`sigv-settings` v2, `SURFACES_V2.md §5`).
//!
//! Native Wayland `xdg-shell` application rendered directly via `sigv-render` with:
//! - Airy 2-pane default (`216px`/`196px` 4-group, 11-domain Left Navigation Rail + `Ctrl+K`
//!   live filter + centered `760px` hairline-row canvas)
//! - Closed-by-default `348px`/`316px` slide-out Right Contextual Inspector (`LIVE STAGE` /
//!   `CONFIG DIFF`)
//! - Strict `0px` quad-only geometry, global `Concept 03 · Offset Wireframe Snap`, dual-polarity
//!   mineral film grain, crisp `1.2x`/`1.25x` fractional scaling, and atomic TOML persistence
//!   that triggers `sigv-daemon`'s `inotify` hot-reload.

mod state;
mod ui;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::thread;

use clap::Parser;
use sigv_config::{config_dir, runtime_dir};
use sigv_render::xdg_window::{XdgWindowConfig, channel as xdg_channel, run_xdg_window_with_channel};

use crate::state::{DomainId, InspectorMode, SettingsApp};

#[derive(Debug, Parser)]
#[command(name = "sigv-settings", about = "SIGV v2 Full Desktop Control Center")]
struct Cli {
    /// Override configuration directory (defaults to `$XDG_CONFIG_HOME/sigv`).
    #[arg(long)]
    config_dir: Option<PathBuf>,

    /// Open directly on a specific domain (e.g. network, bluetooth, audio, power, appearance, surfaces).
    #[arg(long, alias = "page")]
    domain: Option<String>,

    /// Open with the slide-out Right Contextual Inspector expanded (`stage` or `diff`).
    #[arg(long)]
    inspector: Option<String>,

    /// Print configuration status to stdout and exit without opening a Wayland window.
    #[arg(long)]
    print_status: bool,
}

fn parse_inspector_arg(raw: &str) -> Option<InspectorMode> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "stage" | "live" | "live-stage" | "preview" => Some(InspectorMode::LiveStage),
        "diff" | "config" | "config-diff" => Some(InspectorMode::ConfigDiff),
        _ => None,
    }
}

fn main() {
    let cli = Cli::parse();
    let cfg_dir = cli.config_dir.unwrap_or_else(config_dir);
    let initial_domain = cli.domain.as_deref().and_then(DomainId::parse);
    let initial_inspector = cli.inspector.as_deref().and_then(parse_inspector_arg);

    let app = SettingsApp::load(cfg_dir, initial_domain, initial_inspector);

    if cli.print_status || std::env::var_os("WAYLAND_DISPLAY").is_none() {
        let diffs = app.modified_diffs();
        let motion = app.motion_spec();
        println!(
            "sigv-settings v2\n  config_dir : {}\n  domain     : {} ({})\n  polarity   : {:?} ({:?})\n  bar        : {:?} · {:?}\n  sig_vivid  : {}\n  motion     : {:?} ({}ms / {}ms)\n  modified   : {} key(s)",
            app.config_dir.display(),
            app.domain.meta().name,
            app.domain.meta().key,
            app.config.theme.polarity,
            app.config.theme.material,
            app.config.bar.form,
            app.config.bar.edge,
            app.tokens.sig_vivid.to_hex(),
            motion.personality,
            motion.enter_ms,
            motion.exit_ms,
            diffs.len()
        );
        return;
    }

    // Single-instance check: if an existing `sigv-settings` instance is already listening on
    // `$SIGV_RUNTIME_DIR/settings.sock`, forward the requested domain and exit cleanly.
    let sock_path = runtime_dir().join("settings.sock");
    if let Ok(mut stream) = UnixStream::connect(&sock_path) {
        let target = cli.domain.as_deref().unwrap_or("appearance");
        let _ = writeln!(stream, "{target}");
        let _ = stream.flush();
        return;
    }

    let _ = fs::create_dir_all(runtime_dir());
    let _ = fs::remove_file(&sock_path);
    let (ext_tx, ext_rx) = xdg_channel::<String>();
    if let Ok(listener) = UnixListener::bind(&sock_path) {
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut line = String::new();
                let mut reader = BufReader::new(stream);
                if reader.read_line(&mut line).is_ok() {
                    let trimmed = line.trim().to_string();
                    if !trimmed.is_empty() {
                        let _ = ext_tx.send(trimmed);
                    }
                }
            }
        });
    }

    let win_cfg = XdgWindowConfig {
        title: "SIGV Settings".into(),
        app_id: "sigv-settings".into(),
        initial_w: 1280,
        initial_h: 800,
        min_w: 960,
        min_h: 640,
    };

    let res = run_xdg_window_with_channel(win_cfg, app, Some(ext_rx));
    let _ = fs::remove_file(&sock_path);
    if let Err(err) = res {
        eprintln!("sigv-settings: window exited with error: {err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Instant;

    use sigv_chroma::Rgba8;
    use sigv_config::{BarForm, Polarity, SigvConfig, WidgetStyle};
    use sigv_render::layout::{SceneInteraction, WidgetId};
    use sigv_render::snapshot::{OffscreenRenderer, SnapshotError};
    use sigv_render::xdg_window::XdgWindowApp;

    use crate::state::{ALL_DOMAINS, DomainId, InspectorMode, SettingsApp};

    fn temp_config_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "sigv-settings-test-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp config dir");
        dir
    }

    #[test]
    fn settings_ctrl_k_filter_and_all_domains_render() {
        let dir = temp_config_dir("domains");
        let mut app = SettingsApp::load(dir.clone(), Some(DomainId::Appearance), None);
        assert!(!app.inspector_open, "Inspector must be closed by default");

        // Verify live search filters down accurately.
        app.search_query = "bezier".into();
        let filtered = app.filtered_domains();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, DomainId::Motion);
        app.search_query.clear();
        assert_eq!(app.filtered_domains().len(), ALL_DOMAINS.len());

        // Verify all 11 domains build clean Element trees at 1280x800 and 1000x680.
        let now = Instant::now();
        for meta in ALL_DOMAINS {
            app.domain = meta.id;
            let tree = app.build(1280.0, 800.0, 1.25, now);
            assert!(
                !tree.children.is_empty(),
                "domain {:?} built empty UI tree",
                meta.id
            );
            let compact = app.build(1000.0, 680.0, 1.25, now);
            assert!(
                !compact.children.is_empty(),
                "compact domain {:?} built empty UI tree",
                meta.id
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_widget_clicks_persist_modular_toml_configs() {
        let dir = temp_config_dir("persist");
        let mut app = SettingsApp::load(dir.clone(), Some(DomainId::Surfaces), None);
        let now = Instant::now();

        assert!(app.on_click(WidgetId::Custom("bar:form:tri".into()), now));
        assert!(app.on_click(WidgetId::Custom("widget:style:frosted".into()), now));
        assert!(app.on_click(WidgetId::Custom("theme:pol:light".into()), now));
        assert!(app.on_click(WidgetId::Custom("insp:diff".into()), now));
        assert!(app.inspector_open);
        assert_eq!(app.inspector_mode, InspectorMode::ConfigDiff);

        // Reload from disk and verify hot-reload TOML files persisted cleanly.
        let reloaded = SigvConfig::load_from_dir(&dir).expect("reload persisted config");
        assert_eq!(reloaded.bar.form, BarForm::TriIsland);
        assert_eq!(reloaded.widgets.style, WidgetStyle::Frosted);
        assert_eq!(reloaded.theme.polarity, Polarity::Light);
        assert!(
            !reloaded.diff_from_defaults().is_empty(),
            "persisted config should produce non-empty diff"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn v2_phase4_snapshots() {
        let mut renderer = match OffscreenRenderer::new() {
            Ok(r) => r,
            Err(SnapshotError::Gpu(_)) => {
                eprintln!("skipping v2_phase4_snapshots: no GPU adapter available");
                return;
            }
            Err(err) => panic!("unexpected OffscreenRenderer init error: {err}"),
        };
        let dir = temp_config_dir("snap");
        let now = Instant::now();
        let clear_dark = Rgba8::rgb(12, 13, 15);
        let clear_light = Rgba8::rgb(245, 244, 241);

        // 1) Default airy 2-pane Dark (Appearance, Inspector CLOSED) at 1.25x fractional scale.
        let app_dark = SettingsApp::load(dir.clone(), Some(DomainId::Appearance), None);
        let root_dark = app_dark.build(1280.0, 800.0, 1.25, now);
        let out_dark = PathBuf::from("/tmp/sigv-v2-phase4-settings-2pane-dark.png");
        renderer
            .render_element_to_png(
                root_dark,
                1280,
                800,
                1.25,
                clear_dark,
                SceneInteraction::default(),
                &out_dark,
            )
            .expect("render settings 2-pane dark png");
        assert!(out_dark.exists());

        // 2) Default airy 2-pane Light (Appearance, Inspector CLOSED) at 1.25x fractional scale.
        let mut app_light = SettingsApp::load(dir.clone(), Some(DomainId::Appearance), None);
        assert!(app_light.on_click(WidgetId::Custom("theme:pol:light".into()), now));
        let root_light = app_light.build(1280.0, 800.0, 1.25, now);
        let out_light = PathBuf::from("/tmp/sigv-v2-phase4-settings-2pane-light.png");
        renderer
            .render_element_to_png(
                root_light,
                1280,
                800,
                1.25,
                clear_light,
                SceneInteraction::default(),
                &out_light,
            )
            .expect("render settings 2-pane light png");
        assert!(out_light.exists());

        // 3) Displays Blueprint Topology + Right Contextual Inspector OPEN in LIVE STAGE mode.
        let app_stage = SettingsApp::load(
            dir.clone(),
            Some(DomainId::Displays),
            Some(InspectorMode::LiveStage),
        );
        let root_stage = app_stage.build(1280.0, 800.0, 1.25, now);
        let out_stage = PathBuf::from("/tmp/sigv-v2-phase4-settings-inspector-stage.png");
        renderer
            .render_element_to_png(
                root_stage,
                1280,
                800,
                1.25,
                clear_dark,
                SceneInteraction::default(),
                &out_stage,
            )
            .expect("render settings inspector live stage png");
        assert!(out_stage.exists());

        // 4) Motion & Eco Bezier Curve + Right Contextual Inspector OPEN in CONFIG DIFF mode.
        let mut app_diff = SettingsApp::load(
            dir.clone(),
            Some(DomainId::Motion),
            Some(InspectorMode::ConfigDiff),
        );
        assert!(app_diff.on_click(WidgetId::Custom("theme:pol:dark".into()), now));
        assert!(app_diff.on_click(WidgetId::Custom("bar:form:tri".into()), now));
        assert!(app_diff.on_click(WidgetId::Custom("motion:preset:sculptural".into()), now));
        let root_diff = app_diff.build(1280.0, 800.0, 1.25, now);
        let out_diff = PathBuf::from("/tmp/sigv-v2-phase4-settings-inspector-diff.png");
        renderer
            .render_element_to_png(
                root_diff,
                1280,
                800,
                1.25,
                clear_dark,
                SceneInteraction::default(),
                &out_diff,
            )
            .expect("render settings inspector config diff png");
        assert!(out_diff.exists());

        // 5) Narrow half-tile Appearance scrolled to Section 02 (regression check for seg_rail clipping).
        let mut app_narrow = SettingsApp::load(dir.clone(), Some(DomainId::Appearance), None);
        app_narrow.canvas_scroll = 280.0;
        let root_narrow = app_narrow.build(820.0, 720.0, 1.2, now);
        let out_narrow = PathBuf::from("/tmp/sigv-v2-phase4-settings-narrow.png");
        renderer
            .render_element_to_png(
                root_narrow,
                820,
                720,
                1.2,
                clear_dark,
                SceneInteraction::default(),
                &out_narrow,
            )
            .expect("render settings narrow half-tile png");
        assert!(out_narrow.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
