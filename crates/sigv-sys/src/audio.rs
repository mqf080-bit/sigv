//! Lightweight PipeWire (`wpctl`) / PulseAudio (`pactl`) volume and sysfs backlight control.
//!
//! When running inside an isolated dev sandbox (`SIGV_ISOLATED=1`), host audio & backlight
//! hardware are never mutated so testing never blares host speakers or dims the host monitor.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::{Condvar, Mutex, OnceLock};
use std::thread;

use crate::isolation::{HardwarePolicy, LiveDomain};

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
                        let _ = Command::new("wpctl")
                            .args([
                                "set-mute",
                                "@DEFAULT_AUDIO_SINK@",
                                if muted { "1" } else { "0" },
                            ])
                            .status();
                    }
                    if let Some(pct) = ops.sink_vol {
                        let clamped = pct.min(120);
                        let _ = Command::new("wpctl")
                            .args(["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{clamped}%")])
                            .status();
                    }
                    if let Some(muted) = ops.source_mute {
                        let _ = Command::new("wpctl")
                            .args([
                                "set-mute",
                                "@DEFAULT_AUDIO_SOURCE@",
                                if muted { "1" } else { "0" },
                            ])
                            .status();
                    }
                    if let Some(pct) = ops.source_vol {
                        let clamped = pct.min(100);
                        let _ = Command::new("wpctl")
                            .args(["set-volume", "@DEFAULT_AUDIO_SOURCE@", &format!("{clamped}%")])
                            .status();
                    }
                    if let Some(pct) = ops.backlight_pct {
                        apply_backlight_sync(pct);
                    }
                }
            });
        worker
    })
}

fn apply_backlight_sync(pct: u32) {
    let clamped = pct.clamp(5, 100);
    if let Some((dev, _, max_raw)) = find_backlight_device() {
        let raw_val = ((f64::from(max_raw) * f64::from(clamped)) / 100.0)
            .round()
            .clamp(1.0, f64::from(max_raw)) as u32;
        let dbus_ok = futures_lite::future::block_on(async {
            let conn = zbus::Connection::system().await.ok()?;
            conn.call_method(
                Some("org.freedesktop.login1"),
                "/org/freedesktop/login1/session/auto",
                Some("org.freedesktop.login1.Session"),
                "SetBrightness",
                &("backlight", dev.as_str(), raw_val),
            )
            .await
            .ok()
        })
        .is_some();
        if dbus_ok {
            return;
        }
    }
    let _ = Command::new("brightnessctl")
        .args(["set", &format!("{clamped}%")])
        .status();
}

/// Read current default audio sink volume (`0..=150`) and mute state.
pub fn read_audio_volume() -> Option<(u32, bool)> {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Audio) {
        return None;
    }
    let out = Command::new("wpctl")
        .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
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
    let out = Command::new("wpctl")
        .args(["get-volume", "@DEFAULT_AUDIO_SOURCE@"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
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
        guard.backlight_pct = Some(pct.clamp(5, 100));
        w.cv.notify_one();
    }
}

fn parse_wpctl_volume(raw: &str) -> Option<(u32, bool)> {
    // Example: "Volume: 0.68" or "Volume: 0.68 [MUTED]"
    let muted = raw.contains("[MUTED]");
    let num_str = raw.split_whitespace().nth(1)?;
    let v = num_str.parse::<f32>().ok()?;
    Some(((v * 100.0).round().clamp(0.0, 150.0) as u32, muted))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wpctl_volume_output() {
        assert_eq!(parse_wpctl_volume("Volume: 0.68\n"), Some((68, false)));
        assert_eq!(
            parse_wpctl_volume("Volume: 1.05 [MUTED]\n"),
            Some((105, true))
        );
    }
}
