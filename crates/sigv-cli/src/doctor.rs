//! `sigv doctor` — S4 session diagnostics.
//!
//! Read-only by default; `--fix` only repairs the SIGV theme include position in
//! `~/.config/niri/config.kdl` after taking a backup. Never installs packages or mutates
//! the running session.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use sigv_config::{SigvConfig, config_dir, niri_kdl};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, QueueHandle};

pub fn run(fix: bool, config_dir_override: Option<PathBuf>) -> i32 {
    let cfg_dir = config_dir_override.unwrap_or_else(config_dir);
    let mut report = Report::default();
    report.section("SIGV Doctor · S4 session readiness");
    println!("  config dir: {}", cfg_dir.display());

    check_config(&mut report, &cfg_dir);
    check_wayland(&mut report);
    check_niri_kdl(&mut report, &cfg_dir, fix);
    check_dbus(&mut report);
    check_tools(&mut report);
    check_daemon(&mut report);

    println!();
    println!(
        "Summary: {} ok · {} warning(s) · {} error(s)",
        report.ok, report.warnings, report.errors
    );
    if report.errors > 0 {
        println!("Result: NEEDS ATTENTION");
        1
    } else {
        println!("Result: READY");
        0
    }
}

#[derive(Default)]
struct Report {
    ok: usize,
    warnings: usize,
    errors: usize,
}

impl Report {
    fn section(&self, title: &str) {
        println!("\n{title}");
        println!("{}", "─".repeat(title.chars().count().max(24)));
    }

    fn ok(&mut self, label: impl AsRef<str>, detail: impl AsRef<str>) {
        self.ok += 1;
        println!("[ OK ] {:<28} {}", label.as_ref(), detail.as_ref());
    }

    fn warn(&mut self, label: impl AsRef<str>, detail: impl AsRef<str>) {
        self.warnings += 1;
        println!("[WARN] {:<28} {}", label.as_ref(), detail.as_ref());
    }

    fn fail(&mut self, label: impl AsRef<str>, detail: impl AsRef<str>) {
        self.errors += 1;
        println!("[FAIL] {:<28} {}", label.as_ref(), detail.as_ref());
    }
}

fn check_config(report: &mut Report, cfg_dir: &Path) {
    report.section("Configuration");
    match SigvConfig::load_from_dir(cfg_dir) {
        Ok(cfg) => {
            report.ok("sigv TOML modules", format!("{} modules parsed", SigvConfig::MODULES.len()));
            if cfg.nightlight.enabled {
                report.ok(
                    "night light",
                    format!(
                        "{}K · {:?} schedule",
                        cfg.nightlight.temperature_kelvin(),
                        cfg.nightlight.schedule
                    ),
                );
            } else {
                report.warn("night light", "disabled (optional)");
            }
        }
        Err(err) => report.fail("sigv TOML modules", err.to_string()),
    }
}

fn check_wayland(report: &mut Report) {
    report.section("Wayland protocols");
    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        report.warn("Wayland session", "WAYLAND_DISPLAY is unset; skipped protocol probe");
        return;
    }
    let conn = match Connection::connect_to_env() {
        Ok(c) => c,
        Err(err) => {
            report.fail("Wayland connection", err.to_string());
            return;
        }
    };
    let globals = match registry_queue_init::<DoctorState>(&conn) {
        Ok((globals, _queue)) => globals,
        Err(err) => {
            report.fail("Wayland registry", err.to_string());
            return;
        }
    };
    let list = globals.contents().clone_list();
    report.ok("Wayland connection", format!("{} globals advertised", list.len()));
    let has = |name: &str| list.iter().any(|g| g.interface == name);

    for name in [
        "wl_compositor",
        "zwlr_layer_shell_v1",
        "ext_background_effect_manager_v1",
        "ext_session_lock_manager_v1",
        "wp_fractional_scale_manager_v1",
        "wp_viewporter",
    ] {
        if has(name) {
            report.ok(name, "present");
        } else {
            report.fail(name, "missing (required by SIGV surfaces)");
        }
    }
    for (name, reason) in [
        ("zwp_text_input_manager_v3", "IME preedit"),
        ("ext_idle_notifier_v1", "idle/lock policy"),
        ("zwlr_gamma_control_manager_v1", "night light"),
    ] {
        if has(name) {
            report.ok(name, "present");
        } else {
            report.warn(name, format!("missing ({reason} unavailable)"));
        }
    }
}

fn check_niri_kdl(report: &mut Report, cfg_dir: &Path, fix: bool) {
    report.section("Niri KDL");
    let niri = cfg_dir
        .parent()
        .unwrap_or(cfg_dir)
        .join("niri/config.kdl");
    if !niri.exists() {
        report.warn(
            "config.kdl",
            format!("missing at {} (fresh install or non-Niri session)", niri.display()),
        );
        return;
    }
    let src = match std::fs::read_to_string(&niri) {
        Ok(s) => s,
        Err(err) => {
            report.fail("config.kdl", format!("read {}: {err}", niri.display()));
            return;
        }
    };
    let state = niri_kdl::theme_include_state(&src);
    match state {
        niri_kdl::ThemeIncludeState::Ok => {
            report.ok("theme include", "sigv-theme.kdl is after the last top-level layout");
        }
        niri_kdl::ThemeIncludeState::Missing => {
            report.warn("theme include", "missing sigv-theme.kdl include");
        }
        niri_kdl::ThemeIncludeState::BeforeLayout => {
            report.warn("theme include", "include appears before a later layout block");
        }
        niri_kdl::ThemeIncludeState::Duplicate => {
            report.warn("theme include", "duplicate sigv-theme.kdl includes");
        }
    }

    if fix && state != niri_kdl::ThemeIncludeState::Ok {
        match backup_and_fix_include(&niri, &src) {
            Ok(backup) => {
                report.ok("theme include fix", format!("rewrote include; backup {}", backup.display()));
                let fixed = std::fs::read_to_string(&niri).unwrap_or_default();
                if niri_kdl::theme_include_state(&fixed) == niri_kdl::ThemeIncludeState::Ok {
                    report.ok("theme include", "now ordered correctly");
                } else {
                    report.fail("theme include", "fix did not produce the expected order");
                }
            }
            Err(err) => report.fail("theme include fix", err),
        }
    }

    let theme = niri.with_file_name("sigv-theme.kdl");
    if theme.exists() {
        report.ok("sigv-theme.kdl", theme.display().to_string());
    } else {
        report.warn(
            "sigv-theme.kdl",
            "not generated yet (start sigv-daemon to write colors)",
        );
    }

    let health = niri_kdl::inspect_niri_kdl(&src);
    if health.has_sigv_layer_rule {
        report.ok("layer-rule", "namespace=^sigv- blur rule present");
    } else {
        report.warn("layer-rule", "missing namespace=^sigv- blur rule");
    }
    if health.has_prefer_no_csd {
        report.ok("prefer-no-csd", "present");
    } else {
        report.warn("prefer-no-csd", "missing (CSD edges may appear)");
    }

    if let Some(output) = run_command("niri", &["validate", "-c", niri.to_string_lossy().as_ref()]) {
        if output.status.success() {
            report.ok("niri validate", "config is valid");
        } else {
            let err = String::from_utf8_lossy(&output.stderr);
            report.fail("niri validate", err.trim().lines().last().unwrap_or("invalid config"));
        }
    } else {
        report.warn("niri validate", "niri binary not found");
    }
}

fn backup_and_fix_include(path: &Path, src: &str) -> Result<PathBuf, String> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let backup = path.with_file_name(format!(
        "{}.sigv-backup-{stamp}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("config.kdl")
    ));
    std::fs::copy(path, &backup).map_err(|err| format!("backup {}: {err}", backup.display()))?;
    let (fixed, _) = niri_kdl::ensure_theme_include(src);
    std::fs::write(path, fixed).map_err(|err| format!("write {}: {err}", path.display()))?;
    Ok(backup)
}

fn check_dbus(report: &mut Report) {
    report.section("D-Bus services");
    let Some(user) = run_command("busctl", &["--user", "list", "--no-legend"]) else {
        report.warn("busctl", "not installed; D-Bus checks skipped");
        return;
    };
    let user_names = String::from_utf8_lossy(&user.stdout);
    for (name, required) in [
        ("org.freedesktop.Notifications", true),
        ("org.kde.StatusNotifierWatcher", true),
        ("org.freedesktop.portal.Desktop", false),
    ] {
        if user_names.contains(name) {
            report.ok(format!("user {name}"), "present");
        } else if required {
            report.warn(format!("user {name}"), "not owned (SIGV may own it after startup)");
        } else {
            report.warn(format!("user {name}"), "not running (optional)");
        }
    }

    let Some(system) = run_command("busctl", &["--system", "list", "--no-legend"]) else {
        return;
    };
    let system_names = String::from_utf8_lossy(&system.stdout);
    for (name, what) in [
        ("org.freedesktop.UPower", "battery/power"),
        ("org.bluez", "Bluetooth"),
        ("org.freedesktop.NetworkManager", "Network"),
    ] {
        if system_names.contains(name) {
            report.ok(format!("system {name}"), "present");
        } else {
            report.warn(format!("system {name}"), format!("{what} backend unavailable"));
        }
    }
}

fn check_tools(report: &mut Report) {
    report.section("Tools & helpers");
    for name in ["sigv-daemon", "sigv-settings"] {
        if which(name).is_some() {
            report.ok(name, "on PATH");
        } else {
            report.warn(name, "not on PATH (expected from the SIGV package)");
        }
    }
    for name in ["wofi", "cliphist", "wl-paste", "grim", "slurp", "swappy", "hyprpicker"] {
        if which(name).is_some() {
            report.ok(name, "present");
        } else {
            report.warn(name, "optional utility missing");
        }
    }
    if which("python3").is_some() {
        report.ok("python3", "present (weather/agenda helpers)");
    } else {
        report.warn("python3", "missing; Python helpers disabled");
    }
}

fn check_daemon(report: &mut Report) {
    report.section("Runtime");
    let rt = std::env::var_os("SIGV_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(sigv_config::runtime_dir);
    let sock = rt.join(sigv_ipc::CLI_SOCKET_NAME);
    if sock.exists() {
        report.ok("daemon socket", sock.display().to_string());
    } else {
        report.warn("daemon socket", format!("missing at {}; daemon not running", sock.display()));
    }
}

fn which(bin: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn run_command(bin: &str, args: &[&str]) -> Option<std::process::Output> {
    let out = Command::new(bin).args(args).output().ok()?;
    Some(out)
}

struct DoctorState;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for DoctorState {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
