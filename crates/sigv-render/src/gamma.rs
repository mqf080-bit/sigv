//! `zwlr_gamma_control_v1` night-light color science.
//!
//! The whitepoint mapping ports wlsunset's CIE Illuminant-D / Planckian-locus blend
//! (ISC licensed), so SIGV reproduces the same warm look while remaining free to drive
//! the gamma ramp frame-by-frame with SIGV's zero-overshoot ease-in-out curve.

use std::fs::{File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicU64, Ordering};

/// Neutral daylight whitepoint used whenever Night Light is inactive.
pub const NEUTRAL_KELVIN: u16 = 6500;
/// Lowest user-selectable warmth.
pub const MIN_KELVIN: u16 = 2000;

/// Smoothstep ease-in-out (`0 → 0`, `1 → 1`, zero velocity at both ends).
pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Linear interpolation used by the fade clock.
pub fn lerp(from: f64, to: f64, t: f64) -> f64 {
    from + (to - from) * t
}

/// CIE xy whitepoint for a color temperature in Kelvin.
///
/// Exactly 6500K is D65 and intentionally returns a neutral `(1, 1, 1)`.
pub fn whitepoint(kelvin: u16) -> (f64, f64, f64) {
    let temp = i32::from(kelvin.clamp(MIN_KELVIN, 25_000));
    if temp == 6500 {
        return (1.0, 1.0, 1.0);
    }

    let (x, y) = if temp >= 25_000 {
        illuminant_d(25_000)
    } else if temp >= 4000 {
        illuminant_d(temp)
    } else if temp >= 2500 {
        // Subjectively blend daylight (bright/cold) into the Planckian locus (dim/warm).
        let (x1, y1) = illuminant_d(temp);
        let (x2, y2) = planckian_locus(temp);
        let factor = (4000.0 - f64::from(temp)) / 1500.0;
        let sine = ((std::f64::consts::PI * factor).cos() + 1.0) / 2.0;
        (x1 * sine + x2 * (1.0 - sine), y1 * sine + y2 * (1.0 - sine))
    } else {
        planckian_locus(temp.max(1667))
    };

    let z = 1.0 - x - y;
    let (r, g, b) = xyz_to_rgb(x, y, z);
    let max = r.max(g).max(b);
    if max <= f64::EPSILON {
        return (1.0, 1.0, 1.0);
    }
    (r / max, g / max, b / max)
}

fn illuminant_d(temp: i32) -> (f64, f64) {
    let t = f64::from(temp);
    let x = if (2500..=7000).contains(&temp) {
        0.244063 + 0.09911e3 / t + 2.9678e6 / t.powi(2) - 4.6070e9 / t.powi(3)
    } else {
        0.237040 + 0.24748e3 / t + 1.9018e6 / t.powi(2) - 2.0064e9 / t.powi(3)
    };
    let y = -3.0 * x * x + 2.870 * x - 0.275;
    (x, y)
}

fn planckian_locus(temp: i32) -> (f64, f64) {
    let t = f64::from(temp);
    if (1667..=4000).contains(&temp) {
        let x = -0.2661239e9 / t.powi(3) - 0.2343589e6 / t.powi(2) + 0.8776956e3 / t + 0.179910;
        let y = if temp <= 2222 {
            -1.1064814 * x.powi(3) - 1.34811020 * x.powi(2) + 2.18555832 * x - 0.20219683
        } else {
            -0.9549476 * x.powi(3) - 1.37418593 * x.powi(2) + 2.09137015 * x - 0.16748867
        };
        (x, y)
    } else {
        let x = -3.0258469e9 / t.powi(3) + 2.1070379e6 / t.powi(2) + 0.2226347e3 / t + 0.240390;
        let y = 3.0817580 * x.powi(3) - 5.87338670 * x.powi(2) + 3.75112997 * x - 0.37001483;
        (x, y)
    }
}

fn xyz_to_rgb(x: f64, y: f64, z: f64) -> (f64, f64, f64) {
    let clamp = |v: f64| v.clamp(0.0, 1.0);
    (
        clamp(3.2404542 * x - 1.5371385 * y - 0.4985314 * z).powf(1.0 / 2.2),
        clamp(-0.9692660 * x + 1.8760108 * y + 0.0415560 * z).powf(1.0 / 2.2),
        clamp(0.0556434 * x - 0.2040259 * y + 1.0572252 * z).powf(1.0 / 2.2),
    )
}

/// Serialize an RGB gamma ramp exactly as `zwlr_gamma_control_v1.set_gamma` expects:
/// `ramp_size` native-endian `u16` red values, then green, then blue.
pub fn gamma_table_bytes(ramp_size: u32, kelvin: u16) -> Vec<u8> {
    let size = ramp_size.max(1) as usize;
    let (wr, wg, wb) = whitepoint(kelvin);
    let mut out = Vec::with_capacity(size * 3 * 2);
    for channel in [wr, wg, wb] {
        for i in 0..size {
            let val = if size == 1 {
                1.0
            } else {
                i as f64 / (size - 1) as f64
            };
            let encoded = (65_535.0 * val * channel).round().clamp(0.0, 65_535.0) as u16;
            out.extend_from_slice(&encoded.to_ne_bytes());
        }
    }
    out
}

/// Anonymous (already-unlinked) file holding a gamma table.
///
/// `memfd_create` would need `unsafe`; an unlinked tmpfs file gives the compositor the
/// same stable fd without it. `Keep` the returned `File` until after the flush that
/// carried `set_gamma`, mirroring wlsunset's table lifetime.
pub fn anonymous_table_file(bytes: &[u8]) -> io::Result<File> {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let mut last_err = None;
    for base in ["/dev/shm", "/tmp"] {
        for _ in 0..8 {
            let seq = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = format!("{base}/.sigv-gamma-{}-{seq}", std::process::id());
            match OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut file) => {
                    // Unlink immediately: the open fd is all the compositor needs.
                    let _ = std::fs::remove_file(&path);
                    file.write_all(bytes)?;
                    file.seek(SeekFrom::Start(0))?;
                    return Ok(file);
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                    last_err = Some(err);
                    continue;
                }
                Err(err) => {
                    last_err = Some(err);
                    break;
                }
            }
        }
    }
    Err(last_err.unwrap_or_else(|| io::Error::other("no writable anonymous gamma table path")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_6500k_is_exactly_unity() {
        assert_eq!(whitepoint(6500), (1.0, 1.0, 1.0));
    }

    #[test]
    fn warm_whitepoint_biases_red_over_blue() {
        let (r, g, b) = whitepoint(2700);
        assert!(r > g && g > b, "expected r>g>b, got {r}/{g}/{b}");
        assert!((r - 1.0).abs() < 1e-9);
    }

    #[test]
    fn gamma_table_has_three_native_endian_planes() {
        let bytes = gamma_table_bytes(16, 3500);
        assert_eq!(bytes.len(), 16 * 3 * 2);
        let first = u16::from_ne_bytes([bytes[0], bytes[1]]);
        let last_red = u16::from_ne_bytes([bytes[30], bytes[31]]);
        assert_eq!(first, 0);
        assert_eq!(last_red, 65_535);
        // Blue plane's final entry must be dimmer than red at a warm temperature.
        let blue = u16::from_ne_bytes([bytes[94], bytes[95]]);
        assert!(blue < last_red, "blue={blue} red={last_red}");
    }

    #[test]
    fn ease_in_out_is_symmetric_and_slow_at_edges() {
        assert_eq!(ease_in_out(0.0), 0.0);
        assert_eq!(ease_in_out(0.5), 0.5);
        assert_eq!(ease_in_out(1.0), 1.0);
        assert!(ease_in_out(0.1) < 0.1);
        assert!((ease_in_out(0.1) - (1.0 - ease_in_out(0.9))).abs() < 1e-6);
    }
}
