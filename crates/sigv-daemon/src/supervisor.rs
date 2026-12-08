//! Supervised Python helper process manager with exponential backoff & circuit breaker.
//!
//! Spawns configured official panel helpers (`weather_openmeteo.py`, `agenda_local.py`) and
//! standalone desktop widget scripts inside the isolated `helpers/.venv` environment without
//! polling at rest (supervisor threads block inside `Child::wait()` and `Condvar::wait_timeout`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use sigv_config::{StandaloneWidgetConfig, WidgetsConfig};

const HEALTHY_UPTIME_RESET_SECS: u64 = 30;
const DEFAULT_BACKOFF_BASE_MS: u64 = 300;
const MAX_BACKOFF_MS: u64 = 30_000;

/// Compute bounded exponential backoff (`base * 2^(attempt - 1)`, capped at 30s).
pub fn compute_backoff_ms(base_ms: u64, attempt: u32) -> u64 {
    let shift = attempt.saturating_sub(1).min(8);
    base_ms
        .saturating_mul(1_u64 << shift)
        .clamp(1, MAX_BACKOFF_MS)
}

/// Pure crash/restart state machine with exponential backoff and circuit breaker.
#[derive(Debug, Clone)]
pub struct BackoffTracker {
    pub attempts: u32,
    pub total_restarts: u32,
    pub circuit_open: bool,
    pub max_attempts: u32,
    pub base_ms: u64,
}

impl BackoffTracker {
    pub fn new(max_attempts: u32, base_ms: u64) -> Self {
        Self {
            attempts: 0,
            total_restarts: 0,
            circuit_open: false,
            max_attempts: max_attempts.max(1),
            base_ms: base_ms.max(10),
        }
    }

    /// Record an unexpected helper exit after `uptime`.
    /// Returns `Some(delay)` to schedule a restart, or `None` once the circuit breaker opens.
    pub fn record_crash(&mut self, uptime: Duration) -> Option<Duration> {
        if uptime >= Duration::from_secs(HEALTHY_UPTIME_RESET_SECS) {
            self.attempts = 0;
        }
        self.attempts = self.attempts.saturating_add(1);
        if self.attempts >= self.max_attempts {
            self.circuit_open = true;
            return None;
        }
        self.total_restarts = self.total_restarts.saturating_add(1);
        Some(Duration::from_millis(compute_backoff_ms(
            self.base_ms,
            self.attempts,
        )))
    }
}

/// Resolved launch specification for a single supervised Python helper script.
#[derive(Debug, Clone)]
pub struct HelperLaunchSpec {
    pub id: String,
    pub slot: String,
    pub script: PathBuf,
}

/// Shared supervisor telemetry exposed through `DaemonMetrics`.
#[derive(Debug, Default, Clone)]
pub struct SupervisorTelemetry {
    pub restarts: BTreeMap<String, u32>,
    pub circuit_broken: BTreeSet<String>,
}

/// Callback invoked when a helper trips its crash circuit breaker.
pub type CircuitOpenCallback = Arc<dyn Fn(&str, u32) + Send + Sync>;

/// Resident supervisor managing child helper processes cleanly until daemon shutdown.
pub struct HelperSupervisor {
    stop_flag: Arc<AtomicBool>,
    stop_cv: Arc<(Mutex<bool>, Condvar)>,
    telemetry: Arc<Mutex<SupervisorTelemetry>>,
    active_pids: Arc<Mutex<BTreeMap<String, u32>>>,
    threads: Vec<thread::JoinHandle<()>>,
}

impl HelperSupervisor {
    pub fn start(
        cfg: &WidgetsConfig,
        runtime_dir: &Path,
        config_dir: &Path,
        on_circuit_open: CircuitOpenCallback,
    ) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_cv = Arc::new((Mutex::new(false), Condvar::new()));
        let telemetry = Arc::new(Mutex::new(SupervisorTelemetry::default()));
        let active_pids = Arc::new(Mutex::new(BTreeMap::new()));
        let mut threads = Vec::new();

        if !cfg.auto_start_helpers {
            return Self {
                stop_flag,
                stop_cv,
                telemetry,
                active_pids,
                threads,
            };
        }

        let helpers_dir = resolve_helpers_dir(&cfg.helpers_dir);
        let python_bin = resolve_python_bin(&cfg.python_bin, &helpers_dir);
        let specs = build_launch_specs(cfg, &helpers_dir);

        let base_ms = std::env::var("SIGV_HELPER_BACKOFF_MS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(DEFAULT_BACKOFF_BASE_MS);

        for spec in specs {
            if !spec.script.exists() {
                eprintln!(
                    "[sigv-supervisor] skipping missing helper '{}' ({})",
                    spec.id,
                    spec.script.display()
                );
                continue;
            }
            let stop_flag_t = Arc::clone(&stop_flag);
            let stop_cv_t = Arc::clone(&stop_cv);
            let tel_t = Arc::clone(&telemetry);
            let pids_t = Arc::clone(&active_pids);
            let cb_t = Arc::clone(&on_circuit_open);
            let py = python_bin.clone();
            let rt_dir = runtime_dir.to_path_buf();
            let cfg_dir = config_dir.to_path_buf();
            let max_attempts = cfg.max_restart_attempts;
            let weather_city = cfg.weather_city.clone();
            let weather_lat = cfg.weather_lat;
            let weather_lon = cfg.weather_lon;
            let agenda_ics_urls = cfg.agenda_ics_urls.join("\n");

            if let Ok(handle) = thread::Builder::new()
                .name(format!("sigv-sup-{}", spec.id))
                .spawn(move || {
                    let mut tracker = BackoffTracker::new(max_attempts, base_ms);
                    while !stop_flag_t.load(Ordering::Relaxed) {
                        let started = Instant::now();
                        let mut cmd = Command::new(&py);
                        cmd.arg(&spec.script)
                            .env("PYTHONUNBUFFERED", "1")
                            .env("SIGV_RUNTIME_DIR", &rt_dir)
                            .env("SIGV_CONFIG_DIR", &cfg_dir)
                            .env("SIGV_HELPER_ID", &spec.id)
                            .env("SIGV_HELPER_SLOT", &spec.slot)
                            .env("SIGV_WEATHER_CITY", &weather_city)
                            .env("SIGV_WEATHER_LAT", format!("{weather_lat:.4}"))
                            .env("SIGV_WEATHER_LON", format!("{weather_lon:.4}"))
                            .env("SIGV_AGENDA_ICS_URLS", &agenda_ics_urls)
                            .stdin(Stdio::null())
                            .stdout(Stdio::null())
                            .stderr(Stdio::inherit());

                        let mut child: Child = match cmd.spawn() {
                            Ok(c) => c,
                            Err(err) => {
                                eprintln!(
                                    "[sigv-supervisor] failed to spawn '{}': {err}",
                                    spec.id
                                );
                                if let Some(delay) = tracker.record_crash(Duration::ZERO) {
                                    record_restart(&tel_t, &spec.id, tracker.total_restarts);
                                    wait_or_stop(&stop_cv_t, delay);
                                    continue;
                                } else {
                                    mark_circuit_open(&tel_t, &spec.id, tracker.attempts, &cb_t);
                                    break;
                                }
                            }
                        };

                        if let Ok(mut pids) = pids_t.lock() {
                            pids.insert(spec.id.clone(), child.id());
                        }
                        let exit_status = child.wait();
                        if let Ok(mut pids) = pids_t.lock() {
                            pids.remove(&spec.id);
                        }

                        if stop_flag_t.load(Ordering::Relaxed) {
                            break;
                        }

                        let uptime = started.elapsed();
                        let clean = exit_status.as_ref().is_ok_and(|s| s.success());
                        if clean {
                            eprintln!(
                                "[sigv-supervisor] helper '{}' exited cleanly (code 0)",
                                spec.id
                            );
                            break;
                        }

                        let code = exit_status
                            .ok()
                            .and_then(|s| s.code())
                            .map_or_else(|| "signal".to_string(), |c| c.to_string());
                        match tracker.record_crash(uptime) {
                            Some(delay) => {
                                eprintln!(
                                    "[sigv-supervisor] helper '{}' crashed (exit={code}, attempt {}/{}); restarting in {}ms",
                                    spec.id,
                                    tracker.attempts,
                                    tracker.max_attempts,
                                    delay.as_millis()
                                );
                                record_restart(&tel_t, &spec.id, tracker.total_restarts);
                                wait_or_stop(&stop_cv_t, delay);
                            }
                            None => {
                                eprintln!(
                                    "[sigv-supervisor] helper '{}' tripped circuit breaker after {} crashes",
                                    spec.id, tracker.attempts
                                );
                                mark_circuit_open(&tel_t, &spec.id, tracker.attempts, &cb_t);
                                break;
                            }
                        }
                    }
                })
            {
                threads.push(handle);
            }
        }

        Self {
            stop_flag,
            stop_cv,
            telemetry,
            active_pids,
            threads,
        }
    }

    pub fn snapshot_telemetry(&self) -> SupervisorTelemetry {
        self.telemetry
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// Gracefully stop all supervisor loops and terminate any remaining helper subprocesses.
    pub fn shutdown(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Ok(mut stopped) = self.stop_cv.0.lock() {
            *stopped = true;
            self.stop_cv.1.notify_all();
        }
        // Give connected helpers a brief moment to exit cleanly on DaemonToHelper::Shutdown.
        let deadline = Instant::now() + Duration::from_millis(250);
        while Instant::now() < deadline {
            let empty = self
                .active_pids
                .lock()
                .map(|g| g.is_empty())
                .unwrap_or(true);
            if empty {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        // Reap any straggler processes that were not connected to widgets.sock.
        if let Ok(pids) = self.active_pids.lock() {
            for (id, &pid) in pids.iter() {
                eprintln!("[sigv-supervisor] terminating straggler helper '{id}' (pid {pid})");
                let _ = Command::new("kill")
                    .arg("-TERM")
                    .arg(pid.to_string())
                    .status();
            }
        }
        for handle in self.threads.drain(..) {
            let _ = handle.join();
        }
    }
}

impl Drop for HelperSupervisor {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn record_restart(tel: &Arc<Mutex<SupervisorTelemetry>>, id: &str, count: u32) {
    if let Ok(mut g) = tel.lock() {
        g.restarts.insert(id.to_string(), count);
    }
}

fn mark_circuit_open(
    tel: &Arc<Mutex<SupervisorTelemetry>>,
    id: &str,
    attempts: u32,
    cb: &CircuitOpenCallback,
) {
    if let Ok(mut g) = tel.lock() {
        g.circuit_broken.insert(id.to_string());
    }
    cb(id, attempts);
}

fn wait_or_stop(cv: &Arc<(Mutex<bool>, Condvar)>, delay: Duration) {
    if let Ok(guard) = cv.0.lock() {
        if *guard {
            return;
        }
        let _ = cv.1.wait_timeout(guard, delay);
    }
}

fn resolve_helpers_dir(configured: &Path) -> PathBuf {
    if configured.is_absolute() || configured.exists() {
        return configured.to_path_buf();
    }
    if let Ok(repo) = std::env::var("SIGV_REPO_ROOT") {
        let candidate = PathBuf::from(repo).join(configured);
        if candidate.exists() {
            return candidate;
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(root) = exe.parent().and_then(|p| p.parent()).and_then(|p| p.parent())
    {
        let candidate = root.join(configured);
        if candidate.exists() {
            return candidate;
        }
    }
    // Installed bundle layout: $XDG_DATA_HOME/sigv/helpers (default ~/.local/share/sigv/helpers).
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    if let Some(data_home) = data_home {
        let candidate = data_home.join("sigv").join(configured);
        if candidate.exists() {
            return candidate;
        }
    }
    for system_data in ["/usr/local/share/sigv", "/usr/share/sigv"] {
        let candidate = PathBuf::from(system_data).join(configured);
        if candidate.exists() {
            return candidate;
        }
    }
    configured.to_path_buf()
}

fn resolve_python_bin(configured: &Path, helpers_dir: &Path) -> PathBuf {
    if configured.exists() {
        return configured.to_path_buf();
    }
    if let Ok(repo) = std::env::var("SIGV_REPO_ROOT") {
        let candidate = PathBuf::from(repo).join(configured);
        if candidate.exists() {
            return candidate;
        }
    }
    let venv_py = helpers_dir.join(".venv/bin/python");
    if venv_py.exists() {
        return venv_py;
    }
    PathBuf::from("python3")
}

fn build_launch_specs(cfg: &WidgetsConfig, helpers_dir: &Path) -> Vec<HelperLaunchSpec> {
    let mut specs = Vec::new();
    for slot in &cfg.panel_slots {
        match slot.as_str() {
            "inbox.weather" => specs.push(HelperLaunchSpec {
                id: "weather-openmeteo".into(),
                slot: "inbox.weather".into(),
                script: helpers_dir.join("weather_openmeteo.py"),
            }),
            "inbox.agenda" => specs.push(HelperLaunchSpec {
                id: "agenda-local".into(),
                slot: "inbox.agenda".into(),
                script: helpers_dir.join("agenda_local.py"),
            }),
            _ => {}
        }
    }

    for w in &cfg.standalone {
        if !w.enabled {
            continue;
        }
        if let Some(script) = resolve_widget_script(w, helpers_dir) {
            specs.push(HelperLaunchSpec {
                id: w.id.clone(),
                slot: format!("widget:{}", w.id),
                script,
            });
        }
    }
    specs
}

fn resolve_widget_script(w: &StandaloneWidgetConfig, helpers_dir: &Path) -> Option<PathBuf> {
    if let Some(raw) = &w.script {
        let p = PathBuf::from(raw);
        return Some(if p.is_absolute() {
            p
        } else {
            helpers_dir.join(p)
        });
    }
    match w.provider.trim().to_ascii_lowercase().as_str() {
        "lyrics" => Some(helpers_dir.join("lyrics_widget.py")),
        "custom" | "template" => Some(helpers_dir.join("custom_widget_template.py")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exponential_backoff_doubles_and_trips_circuit_breaker() {
        let mut tracker = BackoffTracker::new(4, 100);
        assert_eq!(
            tracker.record_crash(Duration::from_millis(50)),
            Some(Duration::from_millis(100))
        );
        assert_eq!(
            tracker.record_crash(Duration::from_millis(50)),
            Some(Duration::from_millis(200))
        );
        assert_eq!(
            tracker.record_crash(Duration::from_millis(50)),
            Some(Duration::from_millis(400))
        );
        assert!(!tracker.circuit_open);
        assert_eq!(tracker.record_crash(Duration::from_millis(50)), None);
        assert!(tracker.circuit_open);
        assert_eq!(tracker.total_restarts, 3);
    }

    #[test]
    fn healthy_uptime_resets_crash_streak() {
        let mut tracker = BackoffTracker::new(3, 100);
        assert_eq!(
            tracker.record_crash(Duration::from_secs(1)),
            Some(Duration::from_millis(100))
        );
        assert_eq!(
            tracker.record_crash(Duration::from_secs(1)),
            Some(Duration::from_millis(200))
        );
        // After staying healthy for >= 30s, streak resets cleanly.
        assert_eq!(
            tracker.record_crash(Duration::from_secs(45)),
            Some(Duration::from_millis(100))
        );
        assert!(!tracker.circuit_open);
    }
}
