//! Lightweight PipeWire (`wpctl`) / PulseAudio (`pactl`) volume and sysfs backlight control.
//!
//! When running inside an isolated dev sandbox (`SIGV_ISOLATED=1`), host audio & backlight
//! hardware are never mutated so testing never blares host speakers or dims the host monitor.

use std::fs;
use std::path::Path;
use std::process::Command;

use crate::isolation::{HardwarePolicy, LiveDomain};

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

/// Set default audio sink volume percentage (`0..=120`) without touching host audio when isolated.
pub fn set_audio_volume_pct(pct: u32) {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Audio) {
        return;
    }
    let clamped = pct.min(120);
    let _ = Command::new("wpctl")
        .args([
            "set-volume",
            "@DEFAULT_AUDIO_SINK@",
            &format!("{clamped}%"),
        ])
        .status();
}

/// Set default audio sink mute state without touching host audio when isolated.
pub fn set_audio_muted(muted: bool) {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Audio) {
        return;
    }
    let _ = Command::new("wpctl")
        .args([
            "set-mute",
            "@DEFAULT_AUDIO_SINK@",
            if muted { "1" } else { "0" },
        ])
        .status();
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

/// Set default microphone source volume percentage (`0..=100`) without touching host audio when isolated.
pub fn set_mic_volume_pct(pct: u32) {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Audio) {
        return;
    }
    let clamped = pct.min(100);
    let _ = Command::new("wpctl")
        .args([
            "set-volume",
            "@DEFAULT_AUDIO_SOURCE@",
            &format!("{clamped}%"),
        ])
        .status();
}

/// Set default microphone source mute state without touching host audio when isolated.
pub fn set_mic_muted(muted: bool) {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Audio) {
        return;
    }
    let _ = Command::new("wpctl")
        .args([
            "set-mute",
            "@DEFAULT_AUDIO_SOURCE@",
            if muted { "1" } else { "0" },
        ])
        .status();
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

/// Apply display brightness percentage via `brightnessctl` fallback when the Backlight domain is live.
pub fn set_backlight_pct(pct: u32) {
    if !HardwarePolicy::from_env().is_live(LiveDomain::Backlight) {
        return;
    }
    let clamped = pct.clamp(5, 100);
    let _ = Command::new("brightnessctl")
        .args(["set", &format!("{clamped}%")])
        .status();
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
