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

mod btpair;
mod state;
mod ui;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::thread;

use clap::Parser;
use sigv_config::{ConfigWatcher, config_dir, runtime_dir};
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

    let mut app = SettingsApp::load(cfg_dir, initial_domain, initial_inspector);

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
        let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(2)));
        let target = cli.domain.as_deref().unwrap_or("appearance");
        let _ = writeln!(stream, "{target}");
        let _ = stream.flush();
        return;
    }

    let watch_dir = app.config_dir.clone();
    let _ = fs::create_dir_all(runtime_dir());
    let _ = fs::remove_file(&sock_path);
    let (ext_tx, ext_rx) = xdg_channel::<String>();
    app.set_wakeup_sender(ext_tx.clone());
    if let Ok(mut watcher) = ConfigWatcher::new(&watch_dir) {
        let cfg_tx = ext_tx.clone();
        let _ = thread::Builder::new()
            .name("sigv-settings-cfg-watch".into())
            .spawn(move || {
                while watcher.wait_for_toml_change().is_ok() {
                    if cfg_tx.send("__config_changed".to_string()).is_err() {
                        break;
                    }
                }
            });
    }
    if let Ok(listener) = UnixListener::bind(&sock_path) {
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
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

        // Regression guard: auto-height columns using percentage widths used to inflate the
        // Appearance page to >15k px, pushing Section 02 far below the fold. Keep it near
        // the top of the scroll content at the default viewport size.
        app.domain = DomainId::Appearance;
        let mut engine = sigv_render::atlas::TextAndAtlasEngine::new();
        let scene = sigv_render::layout::compute_scene(
            app.build(1280.0, 800.0, 1.25, now),
            Some(1280.0),
            Some(800.0),
            1.25,
            None,
            &mut engine,
        );
        let pol_hit = scene
            .hits
            .iter()
            .find(|h| h.id == WidgetId::Custom("theme:pol:dark".into()))
            .expect("theme:pol:dark must exist in Appearance hit list");
        assert!(
            pol_hit.rect.y < 1200.0 && pol_hit.rect.h > 10.0,
            "Section 02 Polarity Mode pushed out of view: rect={:?} clip={:?}",
            pol_hit.rect,
            pol_hit.clip
        );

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
    fn bar_launcher_mark_persists_and_renders() {
        use sigv_config::distro_icons;

        let dir = temp_config_dir("bar-mark");
        let mut app = SettingsApp::load(dir.clone(), Some(DomainId::Surfaces), None);
        let now = Instant::now();

        assert_eq!(app.config.bar.distro_mark, distro_icons::DEFAULT_MARK);
        assert!(app.on_click(WidgetId::Custom("bar:mark:nixos".into()), now));
        assert_eq!(app.config.bar.distro_mark, "nixos");

        // Persist through the same atomic TOML path the live UI uses, then reload.
        let reloaded = SigvConfig::load_from_dir(&dir).expect("reload bar.toml");
        assert_eq!(reloaded.bar.distro_mark, "nixos");

        // Legacy / mockup ids canonicalize instead of creating duplicate TOML values.
        assert!(app.on_click(WidgetId::Custom("bar:mark:eos".into()), now));
        assert_eq!(app.config.bar.distro_mark, "endeavouros");
        assert!(app.on_click(WidgetId::Custom("bar:mark:not-a-distro".into()), now));
        assert_eq!(app.config.bar.distro_mark, distro_icons::DEFAULT_MARK);

        // The active chip must stay visible in the Surfaces viewport at the default size.
        assert!(app.on_click(WidgetId::Custom("bar:mark:nixos".into()), now));
        let root = app.build(1280.0, 800.0, 1.25, now);
        let mut engine = sigv_render::atlas::TextAndAtlasEngine::new();
        let scene = sigv_render::layout::compute_scene(
            app.build(1280.0, 800.0, 1.25, now),
            Some(1280.0),
            Some(800.0),
            1.25,
            None,
            &mut engine,
        );
        let chip = scene
            .hits
            .iter()
            .find(|h| h.id == WidgetId::Custom("bar:mark:nixos".into()))
            .expect("bar:mark:nixos must exist in the Surfaces hit list");
        assert!(
            chip.rect.w >= 29.0 && chip.rect.h >= 29.0 && chip.rect.y < 800.0,
            "launcher mark chip is clipped or undersized: rect={:?} clip={:?}",
            chip.rect,
            chip.clip
        );

        // Scrolling to the estimated bottom must land the final section at the viewport edge:
        // a short estimate would clip the Launcher Pins row, an inflated one would leave a gap.
        app.canvas_scroll = 10_000.0;
        let mut scroll_engine = sigv_render::atlas::TextAndAtlasEngine::new();
        let scrolled = sigv_render::layout::compute_scene(
            app.build(1280.0, 800.0, 1.25, now),
            Some(1280.0),
            Some(800.0),
            1.25,
            None,
            &mut scroll_engine,
        );
        let end = scrolled
            .hits
            .iter()
            .find(|h| h.id == WidgetId::Custom("surfaces:content-end".into()))
            .expect("surfaces:content-end anchor missing");
        let end_bottom = end.rect.y + end.rect.h;
        // With the 32px status banner and the 36px canvas bottom padding the last section
        // rests at ~732; without a banner it is ~764. Anything outside 720..=768 means the
        // estimate is short (content clipped) or inflated (dead space above the status bar).
        assert!(
            (720.0..=768.0).contains(&end_bottom),
            "Surfaces scroll estimate leaves the last section at y={end_bottom:.1} (expected 720..=768)"
        );
        app.canvas_scroll = 0.0;

        let mut renderer = match OffscreenRenderer::new() {
            Ok(r) => r,
            Err(SnapshotError::Gpu(_)) => {
                eprintln!("skipping bar_launcher_mark PNG: no GPU adapter available");
                let _ = std::fs::remove_dir_all(&dir);
                return;
            }
            Err(err) => panic!("unexpected OffscreenRenderer init error: {err}"),
        };
        let out = PathBuf::from("/tmp/sigv-s3-5-bar-launcher-mark.png");
        renderer
            .render_element_to_png(
                root,
                1280,
                800,
                1.25,
                Rgba8::rgb(12, 13, 15),
                SceneInteraction::default(),
                &out,
            )
            .expect("render bar launcher mark png");
        assert!(out.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn display_scale_persists_to_niri_kdl() {
        let root = temp_config_dir("scale-tmp");
        let niri = root.join("niri");
        std::fs::create_dir_all(&niri).expect("niri dir");
        std::fs::write(niri.join("config.kdl"), "layout {}\n").expect("seed kdl");
        let now = Instant::now();
        let mut app = SettingsApp::load(root.join("sigv"), Some(DomainId::Displays), None);
        // The scale action spawns `niri msg output ...`; keep tests off the live compositor.
        app.niri_bin = PathBuf::from("/bin/false");
        assert!(!app.displays.is_empty(), "Displays fallback must exist");
        assert!(app.on_click(WidgetId::Custom("disp:scale:1.5".into()), now));
        let kdl = std::fs::read_to_string(niri.join("config.kdl")).expect("read kdl");
        assert!(kdl.contains("scale 1.5"), "KDL missing scale: {kdl}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn display_vrr_persists_to_niri_kdl_and_survives_reload() {
        let root = temp_config_dir("vrr-kdl");
        let niri = root.join("niri");
        std::fs::create_dir_all(&niri).expect("niri dir");
        std::fs::write(niri.join("config.kdl"), "layout {}\n").expect("seed kdl");
        let now = Instant::now();
        let mut app = SettingsApp::load(root.join("sigv"), Some(DomainId::Displays), None);
        app.niri_bin = PathBuf::from("/bin/false");

        assert!(app.on_click(WidgetId::Custom("disp:vrr:on-demand".into()), now));
        let kdl = std::fs::read_to_string(niri.join("config.kdl")).expect("read kdl");
        assert!(
            kdl.contains("variable-refresh-rate on-demand=true"),
            "KDL missing on-demand VRR: {kdl}"
        );

        assert!(app.on_click(WidgetId::Custom("disp:vrr:on".into()), now));
        let kdl_on = std::fs::read_to_string(niri.join("config.kdl")).expect("read kdl");
        assert!(
            kdl_on.contains("    variable-refresh-rate\n"),
            "KDL missing always-on VRR: {kdl_on}"
        );

        // Reloading Settings must preserve persisted VRR mode instead of resetting to off.
        let reloaded = SettingsApp::load(root.join("sigv"), Some(DomainId::Displays), None);
        assert_eq!(reloaded.displays[0].vrr_mode, "on");

        assert!(app.on_click(WidgetId::Custom("disp:vrr:off".into()), now));
        let kdl_off = std::fs::read_to_string(niri.join("config.kdl")).expect("read kdl");
        assert!(
            !kdl_off.contains("variable-refresh-rate\n")
                || kdl_off.contains("variable-refresh-rate on-demand=true"),
            "selected output VRR off should drop its directive: {kdl_off}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn display_topology_drag_snaps_without_gap_and_primary_persists() {
        use crate::state::{
            DisplayOutputInfo, TopologyProjection, choose_primary_and_sort_displays,
        };

        // 1. Primary resolution must prefer (0,0) / eDP-* over alphabetical HDMI-A-1.
        let mut raw = vec![
            DisplayOutputInfo {
                name: "HDMI-A-1".into(),
                make_model: "Acer".into(),
                mode: "1920x1080@60.00".into(),
                available_modes: vec![],
                logical_w: 1920,
                logical_h: 1080,
                pos_x: 1552,
                pos_y: 0,
                scale: 1.0,
                transform: "normal".into(),
                vrr_mode: "off".into(),
                vrr_supported: false,
                primary: false,
                custom_modeline: None,
                custom_modeline_mode: None,
                use_custom_modeline: false,
            },
            DisplayOutputInfo {
                name: "eDP-1".into(),
                make_model: "Panel".into(),
                mode: "2560x1600@120.00".into(),
                available_modes: vec![],
                logical_w: 1552,
                logical_h: 970,
                pos_x: 0,
                pos_y: 0,
                scale: 1.65,
                transform: "normal".into(),
                vrr_mode: "on-demand".into(),
                vrr_supported: true,
                primary: false,
                custom_modeline: None,
                custom_modeline_mode: None,
                use_custom_modeline: false,
            },
        ];
        choose_primary_and_sort_displays(&mut raw, None);
        assert_eq!(raw[0].name, "eDP-1");
        assert!(raw[0].primary);
        assert!(!raw[1].primary);

        // 2. Explicit KDL `focus-at-startup` overrides default (0,0) preference.
        choose_primary_and_sort_displays(&mut raw, Some("HDMI-A-1"));
        assert_eq!(raw[0].name, "HDMI-A-1");
        assert!(raw[0].primary);

        // 3. Interactive 2D drag on `pad2d:displays_topology` moves DP-1 to the left of eDP-1,
        //    snaps flush with zero gap, normalizes Primary at (0,0), and writes KDL.
        let root = temp_config_dir("disp-drag");
        let niri = root.join("niri");
        std::fs::create_dir_all(&niri).expect("niri dir");
        std::fs::write(niri.join("config.kdl"), "layout {}\n").expect("seed kdl");
        let now = Instant::now();
        let mut app = SettingsApp::load(root.join("sigv"), Some(DomainId::Displays), None);
        app.niri_bin = PathBuf::from("/bin/false");
        assert_eq!(app.displays.len(), 2);
        let (cw, ch) = (760.0_f32, 212.0_f32);
        app.topo_canvas_size.set((cw, ch));
        let proj = TopologyProjection::from_displays(&app.displays, cw, ch);
        let (rx, ry, rw, rh) = proj.rect_for(&app.displays[1]);
        let start_fx = (rx + rw * 0.5) / cw;
        let start_fy = (ry + rh * 0.5) / ch;
        let pad = WidgetId::Custom("pad2d:displays_topology".into());
        assert!(app.on_drag_2d(pad.clone(), start_fx, start_fy, true, now));
        assert_eq!(app.selected_display, 1);

        // Drag far left of eDP-1 (0, 0).
        let (tx, ty) = proj.world_to_canvas(-1800.0, 40.0);
        let target_fx = (tx / cw).clamp(0.0, 1.0);
        let target_fy = (ty / ch).clamp(0.0, 1.0);
        assert!(app.on_drag_2d(pad.clone(), target_fx, target_fy, false, now));
        assert!(app.on_drag_end(pad, now));

        assert_eq!(app.displays[0].pos_x, 0);
        assert_eq!(app.displays[0].pos_y, 0);
        assert_eq!(
            app.displays[1].pos_x + app.displays[1].logical_w as i32,
            0,
            "dragged display must snap flush to left edge of primary: {:?}",
            app.displays[1]
        );

        // 4. Setting secondary as Primary writes `focus-at-startup` and normalizes new primary to (0,0).
        app.selected_display = 1;
        assert!(app.on_click(WidgetId::Custom("disp:set_primary".into()), now));
        assert!(app.displays[1].primary);
        assert_eq!((app.displays[1].pos_x, app.displays[1].pos_y), (0, 0));
        let kdl = std::fs::read_to_string(niri.join("config.kdl")).expect("read kdl");
        assert!(
            kdl.contains("focus-at-startup"),
            "KDL must include focus-at-startup for primary: {kdl}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn custom_kdl_modeline_is_preserved_across_settings_saves() {
        let ml = "modeline 587.52 2560 2608 2640 2720 1600 1603 1609 1800 \"-hsync\" \"-vsync\"";
        let root = temp_config_dir("disp-modeline");
        let niri = root.join("niri");
        std::fs::create_dir_all(&niri).expect("niri dir");
        std::fs::write(
            niri.join("config.kdl"),
            format!("output \"eDP-1\" {{\n    {ml}\n}}\n"),
        )
        .expect("seed kdl");

        let now = Instant::now();
        let mut app = SettingsApp::load(root.join("sigv"), Some(DomainId::Displays), None);
        app.niri_bin = PathBuf::from("/bin/false");
        assert_eq!(app.displays[0].name, "eDP-1");
        assert!(app.displays[0].use_custom_modeline);
        assert_eq!(app.displays[0].mode, "2560x1600@120.00");

        // Saving scale / Apply KDL must preserve the exact `modeline` instead of writing `mode`.
        assert!(app.on_click(WidgetId::Custom("disp:scale:1.65".into()), now));
        let kdl = std::fs::read_to_string(niri.join("config.kdl")).expect("read kdl");
        let managed = kdl
            .split("// >>> sigv-outputs >>>")
            .nth(1)
            .expect("managed sigv-outputs block");
        assert!(
            managed.contains(ml),
            "managed block must preserve custom modeline: {managed}"
        );
        assert!(
            !managed.contains("mode \"2560x1600@120.00\""),
            "managed block must NOT overwrite modeline with EDID mode: {managed}"
        );

        // Explicitly picking an EDID mode switches to `mode "..."`, and picking index 0 returns to modeline.
        assert!(app.on_click(WidgetId::Custom("disp:mode:1".into()), now));
        assert!(!app.displays[0].use_custom_modeline);
        let kdl_edid = std::fs::read_to_string(niri.join("config.kdl")).expect("read kdl");
        let managed_edid = kdl_edid
            .split("// >>> sigv-outputs >>>")
            .nth(1)
            .expect("managed block");
        assert!(managed_edid.contains("mode \"1920x1080@144.00\""));
        assert!(!managed_edid.contains(ml));

        assert!(app.on_click(WidgetId::Custom("disp:mode:0".into()), now));
        assert!(app.displays[0].use_custom_modeline);
        let kdl_back = std::fs::read_to_string(niri.join("config.kdl")).expect("read kdl");
        let managed_back = kdl_back
            .split("// >>> sigv-outputs >>>")
            .nth(1)
            .expect("managed block");
        assert!(managed_back.contains(ml));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn bt_pair_escape_cancels_and_does_not_hijack_other_domains() {
        use sigv_render::wayland::{Keysym, ShellKeyEvent};
        use crate::btpair::BtPairPrompt;
        use crate::state::BtPairUi;

        let now = Instant::now();
        let root = temp_config_dir("bt-esc");
        let mut app = SettingsApp::load(root.join("sigv"), Some(DomainId::Bluetooth), None);
        app.bt_pair = Some(BtPairUi {
            name: "HHKB".into(),
            prompt: BtPairPrompt::DisplayPasskey("123456".into()),
        });

        let esc = ShellKeyEvent {
            keysym: Keysym::Escape,
            utf8: None,
            ctrl: false,
            alt: false,
            shift: false,
        };
        assert!(app.on_key(esc, now));
        assert!(
            app.bt_pair.is_none(),
            "Escape on Bluetooth tab must cancel active bt_pair prompt"
        );

        // Switching away from Bluetooth must not let bt_pair swallow keys on another domain.
        app.bt_pair = Some(BtPairUi {
            name: "HHKB".into(),
            prompt: BtPairPrompt::Confirm("123456".into()),
        });
        app.domain = DomainId::Network;
        let y_key = ShellKeyEvent {
            keysym: Keysym::y,
            utf8: Some("y".into()),
            ctrl: false,
            alt: false,
            shift: false,
        };
        assert!(
            !app.on_key(y_key, now),
            "bt_pair must not hijack keystrokes while viewing another domain"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn input_apply_keeps_single_input_node_and_uses_include() {
        let root = temp_config_dir("input-include");
        let niri = root.join("niri");
        std::fs::create_dir_all(&niri).expect("niri dir");
        std::fs::write(
            niri.join("config.kdl"),
            "input {\n    touchpad {\n        tap\n    }\n}\n",
        )
        .expect("seed kdl");
        let now = Instant::now();
        let mut app = SettingsApp::load(root.join("sigv"), Some(DomainId::Input), None);
        app.niri_bin = PathBuf::from("/bin/false");
        app.input_sys.live = true;
        assert!(app.on_click(WidgetId::Custom("input:apply_kdl".into()), now));

        let main = std::fs::read_to_string(niri.join("config.kdl")).expect("read kdl");
        assert_eq!(main.matches("input {").count(), 1, "duplicate input node: {main}");
        assert!(main.contains(sigv_config::niri_kdl::SIGV_INPUT_INCLUDE));
        let included = std::fs::read_to_string(niri.join("sigv-input.kdl"))
            .expect("read included input file");
        assert!(included.contains("accel-profile \"flat\""));
        assert!(included.contains("scroll-factor 0.4"));
        assert!(included.contains("touchpad {"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn weather_location_persists_and_renders() {
        let dir = temp_config_dir("weather-location");
        let mut app = SettingsApp::load(dir.clone(), Some(DomainId::Widgets), None);
        let now = Instant::now();

        app.weather_city_input = "Madrid, ES".into();
        app.weather_lat_input = "40.4168".into();
        app.weather_lon_input = "-3.7038".into();
        assert!(app.on_click(WidgetId::Custom("widget:weather:apply".into()), now));
        assert_eq!(app.config.widgets.weather_city, "Madrid, ES");
        assert!((app.config.widgets.weather_lat - 40.4168).abs() < 0.0001);

        let reloaded = SigvConfig::load_from_dir(&dir).expect("reload widgets.toml");
        assert_eq!(reloaded.widgets.weather_city, "Madrid, ES");
        assert!((reloaded.widgets.weather_lon + 3.7038).abs() < 0.0001);

        // Scroll to the bottom so the new Section 04 is visible in the audit PNG.
        app.canvas_scroll = 10_000.0;
        let mut scroll_engine = sigv_render::atlas::TextAndAtlasEngine::new();
        let scrolled = sigv_render::layout::compute_scene(
            app.build(1280.0, 800.0, 1.25, now),
            Some(1280.0),
            Some(800.0),
            1.25,
            None,
            &mut scroll_engine,
        );
        let end = scrolled
            .hits
            .iter()
            .find(|h| h.id == WidgetId::Custom("widgets:content-end".into()))
            .expect("widgets:content-end anchor missing");
        let end_bottom = end.rect.y + end.rect.h;
        assert!(
            (720.0..=768.0).contains(&end_bottom),
            "Widgets scroll estimate leaves the last section at y={end_bottom:.1}"
        );
        let root = app.build(1280.0, 800.0, 1.25, now);
        let mut renderer = match OffscreenRenderer::new() {
            Ok(r) => r,
            Err(SnapshotError::Gpu(_)) => {
                eprintln!("skipping weather-location PNG: no GPU adapter available");
                let _ = std::fs::remove_dir_all(&dir);
                return;
            }
            Err(err) => panic!("unexpected OffscreenRenderer init error: {err}"),
        };
        let out = PathBuf::from("/tmp/sigv-s3-5-weather-location.png");
        renderer
            .render_element_to_png(
                root,
                1280,
                800,
                1.25,
                Rgba8::rgb(12, 13, 15),
                SceneInteraction::default(),
                &out,
            )
            .expect("render weather location png");
        assert!(out.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn night_light_settings_persist_and_render() {
        let dir = temp_config_dir("night-light");
        let mut app = SettingsApp::load(dir.clone(), Some(DomainId::Displays), None);
        let now = Instant::now();

        assert!(!app.config.nightlight.enabled);
        assert!(app.on_click(WidgetId::Custom("nightlight:enabled".into()), now));
        assert!(app.on_click(WidgetId::Custom("nightlight:schedule:time".into()), now));
        assert!(app.on_click(WidgetId::Custom("nightlight:start:-15".into()), now));
        assert!(app.on_click(WidgetId::Custom("nightlight:end:15".into()), now));
        assert!(app.on_click(WidgetId::Custom("nightlight:temp:3000".into()), now));
        assert!(app.on_click(WidgetId::Custom("nightlight:fade:15".into()), now));

        assert!(app.config.nightlight.enabled);
        assert_eq!(app.config.nightlight.start, "20:45");
        assert_eq!(app.config.nightlight.end, "07:15");
        assert_eq!(app.config.nightlight.temperature, 3000);
        assert_eq!(app.config.nightlight.transition_minutes, 15);

        let reloaded = SigvConfig::load_from_dir(&dir).expect("reload nightlight.toml");
        assert!(reloaded.nightlight.enabled);
        assert_eq!(reloaded.nightlight.temperature, 3000);
        assert_eq!(reloaded.nightlight.start, "20:45");

        // Scroll to the bottom so the Night Light section is visible in the audit PNG, and
        // verify the Displays page scroll estimate still lands exactly at the viewport edge.
        app.canvas_scroll = 10_000.0;
        let mut scroll_engine = sigv_render::atlas::TextAndAtlasEngine::new();
        let scrolled = sigv_render::layout::compute_scene(
            app.build(1280.0, 800.0, 1.25, now),
            Some(1280.0),
            Some(800.0),
            1.25,
            None,
            &mut scroll_engine,
        );
        let end = scrolled
            .hits
            .iter()
            .find(|h| h.id == WidgetId::Custom("displays:content-end".into()))
            .expect("displays:content-end anchor missing");
        let end_bottom = end.rect.y + end.rect.h;
        // Exact content height scrolls the zero-size sentinel just above the 36px bottom
        // padding (~699); anything above 768 means the last row is still clipped. Allow ~100px
        // lower margin so subtitle wrapping differences across system fallback fonts (e.g.
        // DejaVu vs IBM Plex Sans in headless CI) do not falsely fail while still catching
        // runaway overscroll.
        assert!(
            (600.0..=768.0).contains(&end_bottom),
            "Displays scroll estimate leaves the last section at y={end_bottom:.1}"
        );
        // The whole point of the last fix: the Persist Output row and its APPLY button must be
        // reachable at maximum scroll, not cut off under the footer.
        let apply = scrolled
            .hits
            .iter()
            .find(|h| h.id == WidgetId::Custom("disp:apply_kdl".into()))
            .expect("disp:apply_kdl anchor missing");
        assert!(
            apply.rect.y > 0.0 && apply.rect.y + apply.rect.h <= 800.0,
            "Persist Output APPLY button is clipped at max scroll: {:?}",
            apply.rect
        );

        let root_bottom = app.build(1280.0, 800.0, 1.25, now);
        let mut renderer = match OffscreenRenderer::new() {
            Ok(r) => r,
            Err(SnapshotError::Gpu(_)) => {
                eprintln!("skipping night-light PNG: no GPU adapter available");
                let _ = std::fs::remove_dir_all(&dir);
                return;
            }
            Err(err) => panic!("unexpected OffscreenRenderer init error: {err}"),
        };
        let bottom_out = PathBuf::from("/tmp/sigv-night-light-bottom.png");
        renderer
            .render_element_to_png(
                root_bottom,
                1280,
                800,
                1.25,
                Rgba8::rgb(12, 13, 15),
                SceneInteraction::default(),
                &bottom_out,
            )
            .expect("render night light bottom png");
        assert!(bottom_out.exists());

        // Frame the Night Light section fully under the sticky header for the audit PNG.
        app.canvas_scroll = 330.0;
        let root = app.build(1280.0, 800.0, 1.25, now);
        let out = PathBuf::from("/tmp/sigv-s4-night-light.png");
        renderer
            .render_element_to_png(
                root,
                1280,
                800,
                1.25,
                Rgba8::rgb(12, 13, 15),
                SceneInteraction::default(),
                &out,
            )
            .expect("render night light settings png");
        assert!(out.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn night_light_schedule_modes_fit_scroll_extent() {
        let dir = temp_config_dir("night-light-modes");
        let mut app = SettingsApp::load(dir.clone(), Some(DomainId::Displays), None);
        let now = Instant::now();
        for mode in ["manual", "solar", "time"] {
            assert!(app.on_click(
                WidgetId::Custom(format!("nightlight:schedule:{mode}")),
                now
            ));
            app.canvas_scroll = 10_000.0;
            let mut engine = sigv_render::atlas::TextAndAtlasEngine::new();
            let scene = sigv_render::layout::compute_scene(
                app.build(1280.0, 800.0, 1.25, now),
                Some(1280.0),
                Some(800.0),
                1.25,
                None,
                &mut engine,
            );
            let end = scene
                .hits
                .iter()
                .find(|h| h.id == WidgetId::Custom("displays:content-end".into()))
                .expect("displays:content-end anchor missing");
            let end_bottom = end.rect.y + end.rect.h;
            assert!(
                (600.0..=768.0).contains(&end_bottom),
                "Displays {mode} estimate leaves the last section at y={end_bottom:.1}"
            );
        }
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

    #[test]
    fn s2_part1_connectivity_and_audio_interactions() {
        use sigv_render::wayland::{Keysym, ShellKeyEvent};

        let dir = temp_config_dir("s2-part1");
        let now = Instant::now();
        let mut app = SettingsApp::load(dir.clone(), Some(DomainId::Appearance), None);
        app.inject_mock_backends();

        // 1) Network: clicking unsaved secured SSID opens passphrase prompt; typing + Enter connects.
        app.domain = DomainId::Network;
        assert!(app.on_click(WidgetId::Custom("net:connect:2".into()), now));
        assert_eq!(app.wifi_pass_ssid.as_deref(), Some("Cafe-Guest"));
        for ch in "secret99".chars() {
            assert!(app.on_key(
                ShellKeyEvent {
                    keysym: Keysym::a,
                    utf8: Some(ch.to_string()),
                    ctrl: false,
                    alt: false,
                    shift: false,
                },
                now,
            ));
        }
        assert_eq!(app.wifi_pass_input, "secret99");
        assert!(app.on_key(
            ShellKeyEvent {
                keysym: Keysym::Return,
                utf8: None,
                ctrl: false,
                alt: false,
                shift: false,
            },
            now,
        ));
        assert!(app.wifi_pass_ssid.is_none());
        assert!(
            app.net_state
                .wifi_list
                .iter()
                .any(|w| w.ssid == "Cafe-Guest" && w.active && w.saved)
        );
        // Toggle VPN profile 0 on.
        assert!(app.on_click(WidgetId::Custom("net:vpn:0".into()), now));
        assert!(app.net_state.vpns[0].active);

        // 2) Bluetooth: pair device 2 & switch A2DP codec to AAC (idx 1).
        app.domain = DomainId::Bluetooth;
        assert!(app.on_click(WidgetId::Custom("bt:dev:pair:2".into()), now));
        assert!(app.bt_state.devices[2].paired && app.bt_state.devices[2].connected);
        assert!(app.on_click(WidgetId::Custom("bt:codec:1".into()), now));
        assert!(app.bt_state.codec_profiles[1].active);
        assert_eq!(app.nav_telemetry(DomainId::Bluetooth), "AAC");

        // 3) Audio: switch output sink 1, input source 1, and mute mic.
        app.domain = DomainId::Audio;
        assert!(app.on_click(WidgetId::Custom("audio:sink:1".into()), now));
        assert!(app.audio_topo.sinks[1].is_default);
        assert_eq!(app.master_vol_pct, 55);
        assert!(app.on_click(WidgetId::Custom("audio:source:1".into()), now));
        assert!(app.audio_topo.sources[1].is_default);
        assert!(app.on_click(WidgetId::Custom("audio:mic_mute".into()), now));
        assert!(app.mic_muted);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bluetooth_pairing_prompt_renders() {
        let mut renderer = match OffscreenRenderer::new() {
            Ok(r) => r,
            Err(SnapshotError::Gpu(_)) => {
                eprintln!("skipping bluetooth_pairing_prompt_renders: no GPU adapter");
                return;
            }
            Err(err) => panic!("unexpected OffscreenRenderer init error: {err}"),
        };
        let dir = temp_config_dir("bt-pair-prompt");
        let mut app = SettingsApp::load(dir.clone(), Some(DomainId::Bluetooth), None);
        app.inject_mock_backends();
        app.bt_pair = Some(crate::state::BtPairUi {
            name: "Keychron K3".into(),
            prompt: crate::btpair::BtPairPrompt::Confirm("123456".into()),
        });
        let out = PathBuf::from("/tmp/sigv-bt-pair-confirm.png");
        renderer
            .render_element_to_png(
                app.build(1280.0, 800.0, 1.25, Instant::now()),
                1280,
                800,
                1.25,
                Rgba8::rgb(12, 13, 15),
                SceneInteraction::default(),
                &out,
            )
            .expect("render pairing confirm png");
        assert!(out.exists());

        app.bt_pair = Some(crate::state::BtPairUi {
            name: "Keychron K3".into(),
            prompt: crate::btpair::BtPairPrompt::Pin,
        });
        app.bt_pair_input = "4821".into();
        let out = PathBuf::from("/tmp/sigv-bt-pair-pin.png");
        renderer
            .render_element_to_png(
                app.build(1280.0, 800.0, 1.25, Instant::now()),
                1280,
                800,
                1.25,
                Rgba8::rgb(12, 13, 15),
                SceneInteraction::default(),
                &out,
            )
            .expect("render pairing pin png");
        assert!(out.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bluetooth_discovery_hides_unnamed_and_orders_paired_first() {
        let dir = temp_config_dir("bt-discovery-filter");
        let mut app = SettingsApp::load(dir.clone(), Some(DomainId::Appearance), None);
        app.inject_mock_backends();
        app.domain = DomainId::Bluetooth;

        // Mock order: connected headset, paired mouse, unpaired AirPods.
        let visible = app.bt_visible_devices();
        assert_eq!(visible.len(), 3);
        assert_eq!(visible[0].0, 0);
        assert_eq!(visible[1].0, 1);
        assert_eq!(visible[2].0, 2);

        app.bt_state
            .devices
            .push(sigv_sys::settings_sys::BtDevice {
                mac: "4D:46:6C:E3:0D:E4".into(),
                name: "4D-46-6C-E3-0D-E4".into(),
                paired: false,
                trusted: false,
                connected: false,
                battery_pct: None,
                class: None,
                icon: None,
            });
        assert_eq!(app.bt_unnamed_count(), 1);
        assert_eq!(app.bt_visible_devices().len(), 3);

        let now = Instant::now();
        assert!(app.on_click(WidgetId::Custom("bt:filter:unnamed".into()), now));
        assert_eq!(app.bt_visible_devices().len(), 4);
        assert!(app.on_click(WidgetId::Custom("bt:filter:unnamed".into()), now));
        assert_eq!(app.bt_visible_devices().len(), 3);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn s2_part1_visual_snapshots() {
        let mut renderer = match OffscreenRenderer::new() {
            Ok(r) => r,
            Err(SnapshotError::Gpu(_)) => {
                eprintln!("skipping s2_part1_visual_snapshots: no GPU adapter available");
                return;
            }
            Err(err) => panic!("unexpected OffscreenRenderer init error: {err}"),
        };
        let dir = temp_config_dir("s2-part1-snap");
        let now = Instant::now();
        let clear_dark = Rgba8::rgb(12, 13, 15);

        // 1) Network domain with inline passphrase prompt open
        let mut app_net = SettingsApp::load(dir.clone(), Some(DomainId::Appearance), None);
        app_net.inject_mock_backends();
        app_net.domain = DomainId::Network;
        app_net.wifi_pass_ssid = Some("Cafe-Guest".into());
        app_net.wifi_pass_input = "hunter22".into();
        let out_net = PathBuf::from("/tmp/sigv-s2-part1-network.png");
        renderer
            .render_element_to_png(
                app_net.build(1280.0, 800.0, 1.25, now),
                1280,
                800,
                1.25,
                clear_dark,
                SceneInteraction::default(),
                &out_net,
            )
            .expect("render s2-part1 network png");
        assert!(out_net.exists());

        // 2) Bluetooth domain with devices, battery badge, and PipeWire A2DP codecs
        let mut app_bt = SettingsApp::load(dir.clone(), Some(DomainId::Appearance), None);
        app_bt.inject_mock_backends();
        app_bt.domain = DomainId::Bluetooth;
        let out_bt = PathBuf::from("/tmp/sigv-s2-part1-bluetooth.png");
        renderer
            .render_element_to_png(
                app_bt.build(1280.0, 800.0, 1.25, now),
                1280,
                800,
                1.25,
                clear_dark,
                SceneInteraction::default(),
                &out_bt,
            )
            .expect("render s2-part1 bluetooth png");
        assert!(out_bt.exists());

        // 3) Audio domain with Master + Mic faders, Output Sinks, and Input Sources
        let mut app_audio = SettingsApp::load(dir.clone(), Some(DomainId::Appearance), None);
        app_audio.inject_mock_backends();
        app_audio.domain = DomainId::Audio;
        let out_audio = PathBuf::from("/tmp/sigv-s2-part1-audio.png");
        renderer
            .render_element_to_png(
                app_audio.build(1280.0, 800.0, 1.25, now),
                1280,
                800,
                1.25,
                clear_dark,
                SceneInteraction::default(),
                &out_audio,
            )
            .expect("render s2-part1 audio png");
        assert!(out_audio.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn s2_part2_motion_power_input_system_interactions() {
        let dir = temp_config_dir("s2-part2");
        let now = Instant::now();
        let mut app = SettingsApp::load(dir.clone(), Some(DomainId::Appearance), None);
        app.inject_mock_backends();

        // 1) Interactive Motion Bezier dragging strictly clamps y1, y2 in [0.0, 1.0] & saves on release
        app.domain = DomainId::Motion;
        assert!(app.on_drag_2d(
            WidgetId::Custom("pad2d:motion_bezier".into()),
            0.25,
            0.15,
            true,
            now,
        ));
        assert_eq!(app.config.motion.personality, "custom");
        assert!(
            (0.0..=1.0).contains(&app.config.motion.enter_bezier[1])
                && (0.0..=1.0).contains(&app.config.motion.enter_bezier[3])
        );
        assert!(app.on_drag_end(WidgetId::Custom("pad2d:motion_bezier".into()), now));
        assert!(app.on_click(WidgetId::Custom("motion:preview".into()), now));
        assert!(app.is_animating(now));

        // 2) Power profile, AC/Battery lid-sleep policy, Keep Awake, and 80% cap persist to power.toml
        app.domain = DomainId::Power;
        assert!(app.on_click(WidgetId::Custom("power:profile:performance".into()), now));
        assert_eq!(app.config.power.profile, "performance");
        assert!(app.on_click(WidgetId::Custom("power:inhibit".into()), now));
        assert!(app.config.power.inhibit_idle_lock);
        assert!(app.on_click(WidgetId::Custom("power:lid_ac:ignore".into()), now));
        assert_eq!(app.config.power.lid_action_ac, "ignore");
        assert!(app.on_click(WidgetId::Custom("power:defer_media".into()), now));
        assert!(!app.config.power.defer_sleep_while_media);
        assert!(app.on_click(WidgetId::Custom("power:lock_sleep".into()), now));
        assert!(!app.config.power.lock_on_sleep);
        assert!(app.on_click(WidgetId::Custom("power:suspend:30".into()), now));
        assert_eq!(app.config.power.idle_suspend_secs, 30);
        assert!(app.on_click(WidgetId::Custom("power:limit80".into()), now));
        assert!(!app.config.power.charge_limit_enabled);
        assert_eq!(app.config.power.charge_limit_pct, 100);

        // 3) Input & Fcitx5 IM toggle + Niri pointer speed
        app.domain = DomainId::Input;
        assert!(app.on_click(WidgetId::Custom("input:fcitx:toggle".into()), now));
        assert_eq!(app.input_sys.fcitx5_im_name, "pinyin");
        assert!(app.on_drag(WidgetId::Custom("fader:accel_speed".into()), 0.75, now));
        assert!((app.accel_speed - 0.5).abs() < 0.06);

        // 4) Expandable Default Apps selection in System domain
        app.domain = DomainId::System;
        assert_eq!(app.default_apps.slots.len(), 10);
        assert!(app.on_click(WidgetId::Custom("apps:toggle:0".into()), now));
        assert_eq!(app.expanded_app_slot, Some(0));
        assert!(app.on_click(WidgetId::Custom("apps:set:0:1".into()), now));
        assert_eq!(app.default_apps.slots[0].current_id, "chromium.desktop");
        assert_eq!(app.expanded_app_slot, None);

        let reloaded = SigvConfig::load_from_dir(&dir).expect("reload persisted s2-part2 config");
        assert_eq!(reloaded.motion.personality, "custom");
        assert_eq!(reloaded.power.profile, "performance");
        assert!(!reloaded.power.lock_on_sleep);
        assert_eq!(reloaded.power.idle_suspend_secs, 30);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn s2_part2_visual_snapshots() {
        let mut renderer = match OffscreenRenderer::new() {
            Ok(r) => r,
            Err(SnapshotError::Gpu(_)) => {
                eprintln!("skipping s2_part2_visual_snapshots: no GPU adapter available");
                return;
            }
            Err(err) => panic!("unexpected OffscreenRenderer init error: {err}"),
        };
        let dir = temp_config_dir("s2-part2-snap");
        let now = Instant::now();
        let clear_dark = Rgba8::rgb(12, 13, 15);

        for (dom, path) in [
            (DomainId::Displays, "/tmp/sigv-s2-part2-displays.png"),
            (DomainId::Motion, "/tmp/sigv-s2-part2-motion.png"),
            (DomainId::Power, "/tmp/sigv-s2-part2-power.png"),
            (DomainId::Input, "/tmp/sigv-s2-part2-input.png"),
            (DomainId::System, "/tmp/sigv-s2-part2-system.png"),
        ] {
            let mut app = SettingsApp::load(dir.clone(), Some(DomainId::Appearance), None);
            app.inject_mock_backends();
            app.domain = dom;
            if dom == DomainId::System {
                app.expanded_app_slot = Some(1);
            }
            let out = PathBuf::from(path);
            renderer
                .render_element_to_png(
                    app.build(1280.0, 800.0, 1.25, now),
                    1280,
                    800,
                    1.25,
                    clear_dark,
                    SceneInteraction::default(),
                    &out,
                )
                .expect("render s2-part2 png");
            assert!(out.exists());
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn s3_widgets_ics_and_eww_interactions_and_snapshot() {
        let dir = temp_config_dir("s3-widgets");
        let now = Instant::now();
        let mut app = SettingsApp::load(dir.clone(), Some(DomainId::Widgets), None);
        app.config.widgets.eww_config_dir = Some(dir.join("eww-test"));

        // Add read-only cloud `.ics` feed and change cadence
        app.ics_url_input = "webcal://calendar.icloud.com/example.ics".into();
        assert!(app.on_click(WidgetId::Custom("widget:ics:add".into()), now));
        assert_eq!(app.config.widgets.agenda_ics_urls.len(), 1);
        assert!(app.on_click(WidgetId::Custom("widget:ics:cadence:15".into()), now));
        assert_eq!(app.config.widgets.agenda_ics_refresh_mins, 15);

        // Install `eww` starter template cleanly inside isolated temp dir
        assert!(app.on_click(WidgetId::Custom("widget:eww:install_starter".into()), now));
        assert!(dir.join("eww-test/eww.yuck").is_file());
        assert!(dir.join("eww-test/eww.scss").is_file());
        assert!(
            app.config
                .widgets
                .eww_managed_windows
                .contains(&"sigv-eww-status".to_string())
        );

        let reloaded = SigvConfig::load_from_dir(&dir).expect("reload persisted s3 widgets.toml");
        assert_eq!(
            reloaded.widgets.agenda_ics_urls,
            vec!["webcal://calendar.icloud.com/example.ics".to_string()]
        );
        assert_eq!(reloaded.widgets.agenda_ics_refresh_mins, 15);
        assert!(
            reloaded
                .widgets
                .eww_managed_windows
                .contains(&"sigv-eww-status".to_string())
        );

        if let Ok(mut renderer) = OffscreenRenderer::new() {
            let clear_dark = Rgba8::rgb(12, 13, 15);
            let out_top = PathBuf::from("/tmp/sigv-s3-widgets-top.png");
            renderer
                .render_element_to_png(
                    app.build(1280.0, 800.0, 1.25, now),
                    1280,
                    800,
                    1.25,
                    clear_dark,
                    SceneInteraction::default(),
                    &out_top,
                )
                .expect("render s3 widgets top png");
            assert!(out_top.exists());

            app.canvas_scroll = 360.0;
            let out_bot = PathBuf::from("/tmp/sigv-s3-widgets-bottom.png");
            renderer
                .render_element_to_png(
                    app.build(1280.0, 800.0, 1.25, now),
                    1280,
                    800,
                    1.25,
                    clear_dark,
                    SceneInteraction::default(),
                    &out_bot,
                )
                .expect("render s3 widgets bottom png");
            assert!(out_bot.exists());
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
