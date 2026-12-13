//! Lightweight PipeWire (`wpctl`) / PulseAudio (`pactl`) volume and sysfs backlight control.
//!
//! When running inside an isolated dev sandbox (`SIGV_ISOLATED=1`), host audio & backlight
//! hardware are never mutated so testing never blares host speakers or dims the host monitor.

use std::fs;
use std::path::Path;
use std::sync::{Condvar, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use crate::isolation::{HardwarePolicy, LiveDomain};
use crate::settings_sys::{run_cmd_stdout_timeout, run_status_timeout};

const AUDIO_CMD_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Default)]
struct PendingAudioOps {
    sink_vol: Option<u32>,
    sink_mute: Option<bool>,
    source_vol: Option<u32>,
    source_mute: Option<bool>,
    backlight_pct: Option<u32>,
}

struct AudioWorker {
    state: Mutex<PendingAudioOps>,
    cv: Condvar,
}

fn audio_worker() -> &'static AudioWorker {
    static WORKER: OnceLock<&'static AudioWorker> = OnceLock::new();
    WORKER.get_or_init(|| {
        let worker: &'static AudioWorker = Box::leak(Box::new(AudioWorker {
            state: Mutex::new(PendingAudioOps::default()),
            cv: Condvar::new(),
        }));
        let _ = thread::Builder::new()
            .name("sigv-audio-wpctl".into())
            .spawn(move || {
                // Reuse a single system D-Bus connection across backlight slider drags instead of
                // opening a fresh handshake on every pointer step.
                let mut sys_conn: Option<zbus::Connection> = None;
                loop {
                    let ops = {
                        let Ok(mut guard) = worker.state.lock() else {
                            break;
                        };
                        while guard.sink_vol.is_none()
                            && guard.sink_mute.is_none()
                            && guard.source_vol.is_none()
                            && guard.source_mute.is_none()
                            && guard.backlight_pct.is_none()
                        {
                            guard = match worker.cv.wait(guard) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                        std::mem::take(&mut *guard)
                    };
                    if let Some(muted) = ops.sink_mute {
                        let _ = run_status_timeout(
                            "wpctl",
                            &[
                                "set-mute",
                                "@DEFAULT_AUDIO_SINK@",
                                if muted { "1" } else { "0" },
                            ],
                            AUDIO_CMD_TIMEOUT,
                        );
                    }
                    if let Some(pct) = ops.sink_vol {
                        let clamped = pct.min(120);
                        let arg = format!("{clamped}%");
                        let _ = run_status_timeout(
                            "wpctl",
                            &["set-volume", "@DEFAULT_AUDIO_SINK@", &arg],
                            AUDIO_CMD_TIMEOUT,
                        );
                    }
                    if let Some(muted) = ops.source_mute {
                        let _ = run_status_timeout(
                            "wpctl",
                            &[
                                "set-mute",
                                "@DEFAULT_AUDIO_SOURCE@",
                                if muted { "1" } else { "0" },
                            ],
                            AUDIO_CMD_TIMEOUT,
                        );
                    }
                    if let Some(pct) = ops.source_vol {
                        let clamped = pct.min(100);
                        let arg = format!("{clamped}%");
                        let _ = run_status_timeout(
                            "wpctl",
                            &["set-volume", "@DEFAULT_AUDIO_SOURCE@", &arg],
                            AUDIO_CMD_TIMEOUT,
                        );
                    }
                    if let Some(pct) = ops.backlight_pct {
                        apply_backlight_sync(pct, &mut sys_conn);
                    }
                }
            });
        worker
    })
}

fn apply_backlight_sync(pct: u32, sys_conn: &mut Option<zbus::Connection>) {
    let clamped = pct.clamp(1, 100);
    if let Some((dev, _, max_raw)) = find_backlight_device() {
        let raw_val = ((f64::from(max_raw) * f64::from(clamped)) / 100.0)
            .round()
            .clamp(1.0, f64::from(max_raw)) as u32;
        let dbus_ok = futures_lite::future::block_on(async {
            for _attempt in 0..2 {
                if sys_conn.is_none() {
                    *sys_conn = zbus::Connection::system().await.ok();
                }
                let Some(conn) = sys_conn.as_ref() else {
                    return false;
                };
                if conn
                    .call_method(
                        Some("org.freedesktop.login1"),
                        "/org/freedesktop/login1/session/auto",
                        Some("org.freedesktop.login1.Session"),
                        "SetBrightness",
                        &("backlight", dev.as_str(), raw_val),
                    )
                    .await
                    .is_ok()
                {
                    return true;
                }
                // Drop stale connection and retry once on D-Bus reconnect.
                *sys_conn = None;
            }
            false
        });
        if dbus_ok {
            return;
        }
    }
    let arg = format!("{clamped}%");
    let _ = run_status_timeout("brightnessctl", &["set", &arg], AUDIO_CMD_TIMEOUT);
}

/// Read current default audio sink volume (`0..=150`) and mute state.
pub fn read_audio_volume() -> Option<(u32, bool)> {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Audio) {
        return None;
    }
    let text = run_cmd_stdout_timeout(
        "wpctl",
        &["get-volume", "@DEFAULT_AUDIO_SINK@"],
        AUDIO_CMD_TIMEOUT,
    )?;
    parse_wpctl_volume(&text)
}

/// Set default audio sink volume percentage (`0..=120`) asynchronously with latest-value coalescing
/// so rapid slider dragging never blocks the Wayland UI thread.
pub fn set_audio_volume_pct(pct: u32) {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Audio) {
        return;
    }
    let w = audio_worker();
    if let Ok(mut guard) = w.state.lock() {
        guard.sink_vol = Some(pct.min(120));
        w.cv.notify_one();
    }
}

/// Set default audio sink mute state asynchronously without blocking the Wayland UI thread.
pub fn set_audio_muted(muted: bool) {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Audio) {
        return;
    }
    let w = audio_worker();
    if let Ok(mut guard) = w.state.lock() {
        guard.sink_mute = Some(muted);
        w.cv.notify_one();
    }
}

/// Read current default microphone source volume (`0..=150`) and mute state.
pub fn read_mic_volume() -> Option<(u32, bool)> {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Audio) {
        return None;
    }
    let text = run_cmd_stdout_timeout(
        "wpctl",
        &["get-volume", "@DEFAULT_AUDIO_SOURCE@"],
        AUDIO_CMD_TIMEOUT,
    )?;
    parse_wpctl_volume(&text)
}

/// Set default microphone source volume percentage (`0..=100`) asynchronously with coalescing.
pub fn set_mic_volume_pct(pct: u32) {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Audio) {
        return;
    }
    let w = audio_worker();
    if let Ok(mut guard) = w.state.lock() {
        guard.source_vol = Some(pct.min(100));
        w.cv.notify_one();
    }
}

/// Set default microphone source mute state asynchronously without blocking the Wayland UI thread.
pub fn set_mic_muted(muted: bool) {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Audio) {
        return;
    }
    let w = audio_worker();
    if let Ok(mut guard) = w.state.lock() {
        guard.source_mute = Some(muted);
        w.cv.notify_one();
    }
}

/// Discover the primary sysfs backlight device `(name, current_raw, max_raw)`.
pub fn find_backlight_device() -> Option<(String, u32, u32)> {
    let dir = Path::new("/sys/class/backlight");
    let entries = fs::read_dir(dir).ok()?;
    let mut best: Option<(u8, String, u32, u32)> = None;
    for entry in entries.flatten() {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let cur = fs::read_to_string(p.join("brightness"))
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok());
        let max = fs::read_to_string(p.join("max_brightness"))
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok());
        if let (Some(c), Some(m)) = (cur, max)
            && m > 0
        {
            let rank = if name.starts_with("intel_backlight") || name.starts_with("amdgpu_bl") {
                0
            } else if name.contains("nvidia") || name.contains("edp") {
                1
            } else {
                2
            };
            if best.as_ref().is_none_or(|(r, _, _, _)| rank < *r) {
                best = Some((rank, name, c, m));
            }
        }
    }
    best.map(|(_, name, c, m)| (name, c, m))
}

/// Read current backlight percentage (`0..=100`) from `/sys/class/backlight/*`.
pub fn read_backlight_pct() -> Option<u32> {
    let (_, cur, max) = find_backlight_device()?;
    Some(((f64::from(cur) / f64::from(max)) * 100.0).round().clamp(0.0, 100.0) as u32)
}

/// Apply display brightness percentage asynchronously via `logind` D-Bus (`SetBrightness`)
/// with `brightnessctl` fallback when the Backlight domain is live.
pub fn set_backlight_pct(pct: u32) {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Backlight) {
        return;
    }
    let w = audio_worker();
    if let Ok(mut guard) = w.state.lock() {
        guard.backlight_pct = Some(pct.clamp(1, 100));
        w.cv.notify_one();
    }
}

/// Probe whether PipeWire/PulseAudio currently has at least one uncorked, unmuted audio playback stream.
/// Returns `None` when the Audio domain is isolated or `pactl` is unavailable.
pub fn has_active_audio_playback() -> Option<bool> {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Audio) {
        return None;
    }
    let out = crate::settings_sys::run_cmd_stdout_timeout(
        "pactl",
        &["list", "sink-inputs"],
        std::time::Duration::from_millis(1500),
    )?;
    Some(parse_pactl_sink_inputs_active(&out))
}

fn parse_pactl_sink_inputs_active(raw: &str) -> bool {
    let mut in_block = false;
    let mut corked = false;
    let mut muted = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("Sink Input #") {
            if in_block && !corked && !muted {
                return true;
            }
            in_block = true;
            corked = false;
            muted = false;
            continue;
        }
        if !in_block {
            continue;
        }
        if let Some(val) = trimmed.strip_prefix("Corked:") {
            corked = val.trim().eq_ignore_ascii_case("yes");
        } else if let Some(val) = trimmed.strip_prefix("Mute:") {
            muted = val.trim().eq_ignore_ascii_case("yes");
        }
    }
    in_block && !corked && !muted
}

fn parse_wpctl_volume(raw: &str) -> Option<(u32, bool)> {
    // Example: "Volume: 0.68" or "Volume: 0.68 [MUTED]"
    let muted = raw.contains("[MUTED]");
    let num_str = raw.split_whitespace().nth(1)?.replace(',', ".");
    let v = num_str.parse::<f32>().ok()?;
    Some(((v * 100.0).round().clamp(0.0, 150.0) as u32, muted))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wpctl_volume_output() {
        assert_eq!(parse_wpctl_volume("Volume: 0.68\n"), Some((68, false)));
        assert_eq!(parse_wpctl_volume("Volume: 0,68\n"), Some((68, false)));
        assert_eq!(
            parse_wpctl_volume("Volume: 1.05 [MUTED]\n"),
            Some((105, true))
        );
    }

    #[test]
    fn parses_pactl_sink_inputs_liveness() {
        assert!(!parse_pactl_sink_inputs_active(""));
        let corked_only = "\
Sink Input #42
\tDriver: PipeWire
\tCorked: yes
\tMute: no
";
        assert!(!parse_pactl_sink_inputs_active(corked_only));

        let muted_only = "\
Sink Input #43
\tCorked: no
\tMute: yes
";
        assert!(!parse_pactl_sink_inputs_active(muted_only));

        let playing = "\
Sink Input #42
\tCorked: yes
\tMute: no
Sink Input #44
\tCorked: no
\tMute: no
";
        assert!(parse_pactl_sink_inputs_active(playing));
    }
}
