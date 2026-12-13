//! Real-time Zero-Idle PipeWire audio spectrum analyzer (`32` logarithmic bands).
//!
//! Captures live system audio output via `parec -d @DEFAULT_MONITOR@` ONLY while media is
//! actively playing AND a visualizer surface (`sigv-media` or `sigv-dashboard`) is mapped.
//! The instant playback pauses or the surface closes, the capture subprocess is terminated
//! immediately so idle CPU/wakeups remain strictly zero.

use std::f32::consts::PI;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const SPECTRUM_BANDS: usize = 32;
const SAMPLE_RATE: f32 = 24_000.0;
const FFT_SIZE: usize = 512;
const HOP_SAMPLES: usize = 256;

#[derive(Debug, Clone)]
struct SharedSpectrum {
    bands: [f32; SPECTRUM_BANDS],
    has_live_pcm: bool,
}

impl Default for SharedSpectrum {
    fn default() -> Self {
        Self {
            bands: [0.0; SPECTRUM_BANDS],
            has_live_pcm: false,
        }
    }
}

/// On-demand live PipeWire monitor FFT capture handle.
pub struct LiveSpectrumCapture {
    active: bool,
    stop_flag: Arc<AtomicBool>,
    worker_exited: Arc<AtomicBool>,
    last_start_at: Option<Instant>,
    child_handle: Arc<Mutex<Option<Child>>>,
    shared: Arc<Mutex<SharedSpectrum>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Default for LiveSpectrumCapture {
    fn default() -> Self {
        Self {
            active: false,
            stop_flag: Arc::new(AtomicBool::new(false)),
            worker_exited: Arc::new(AtomicBool::new(false)),
            last_start_at: None,
            child_handle: Arc::new(Mutex::new(None)),
            shared: Arc::new(Mutex::new(SharedSpectrum::default())),
            worker: None,
        }
    }
}

impl Drop for LiveSpectrumCapture {
    fn drop(&mut self) {
        self.stop();
    }
}

impl LiveSpectrumCapture {
    /// Start or stop live PipeWire monitor capture on demand (Zero-Idle when inactive).
    pub fn set_active(&mut self, want_active: bool) {
        if want_active {
            if self.active {
                // If `parec` exited unexpectedly (e.g. PipeWire restart / sink change / suspend),
                // retry cleanly after a short cooldown instead of wedging on flat zeros forever.
                if self.worker_exited.load(Ordering::SeqCst)
                    && self
                        .last_start_at
                        .is_none_or(|t| t.elapsed() >= Duration::from_millis(1500))
                {
                    self.start();
                }
                return;
            }
            self.start();
        } else if self.active || self.worker.is_some() {
            self.stop();
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Return latest 32-band real FFT levels if live PCM capture is currently active & streaming.
    pub fn live_bands(&self) -> Option<[f32; SPECTRUM_BANDS]> {
        if !self.active || self.worker_exited.load(Ordering::SeqCst) {
            return None;
        }
        let guard = self.shared.lock().ok()?;
        guard.has_live_pcm.then_some(guard.bands)
    }

    fn start(&mut self) {
        self.stop();
        self.stop_flag.store(false, Ordering::SeqCst);
        self.worker_exited.store(false, Ordering::SeqCst);
        self.last_start_at = Some(Instant::now());
        if let Ok(mut g) = self.shared.lock() {
            g.bands = [0.0; SPECTRUM_BANDS];
            g.has_live_pcm = false;
        }

        let stop = Arc::clone(&self.stop_flag);
        let exited = Arc::clone(&self.worker_exited);
        let child_slot = Arc::clone(&self.child_handle);
        let shared = Arc::clone(&self.shared);

        if let Ok(handle) = thread::Builder::new()
            .name("sigv-spectrum-fft".into())
            .spawn(move || run_capture_loop(stop, exited, child_slot, shared))
        {
            self.worker = Some(handle);
            self.active = true;
        }
    }

    fn stop(&mut self) {
        self.active = false;
        self.stop_flag.store(true, Ordering::SeqCst);
        self.worker_exited.store(false, Ordering::SeqCst);
        if let Ok(mut slot) = self.child_handle.lock()
            && let Some(mut child) = slot.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        if let Ok(mut g) = self.shared.lock() {
            g.bands = [0.0; SPECTRUM_BANDS];
            g.has_live_pcm = false;
        }
    }
}

fn spawn_monitor_capture() -> Option<Child> {
    // `parec -d @DEFAULT_MONITOR@` works natively on PipeWire (`pipewire-pulse`) and
    // automatically follows default output sink switches (DAC <-> Speaker <-> Bluetooth).
    Command::new("parec")
        .args([
            "-d",
            "@DEFAULT_MONITOR@",
            "--format=s16le",
            "--channels=1",
            "--rate=24000",
            "--latency-msec=20",
            "-n",
            "sigv-spectrum",
            "--stream-name=SIGV Spectrum",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

fn run_capture_loop(
    stop: Arc<AtomicBool>,
    exited: Arc<AtomicBool>,
    child_slot: Arc<Mutex<Option<Child>>>,
    shared: Arc<Mutex<SharedSpectrum>>,
) {
    let Some(mut child) = spawn_monitor_capture() else {
        exited.store(true, Ordering::SeqCst);
        return;
    };
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        exited.store(true, Ordering::SeqCst);
        return;
    };
    if let Ok(mut slot) = child_slot.lock() {
        *slot = Some(child);
    }

    let hann = build_hann_window();
    let band_bins = build_log_band_bins();
    let mut ring = [0.0_f32; FFT_SIZE];
    let mut raw_buf = [0_u8; HOP_SAMPLES * 2];
    let mut smoothed = [0.0_f32; SPECTRUM_BANDS];
    let mut agc_ceiling_db = -18.0_f32;

    while !stop.load(Ordering::Relaxed) {
        if stdout.read_exact(&mut raw_buf).is_err() {
            break;
        }
        // Shift sliding window left by HOP_SAMPLES and append fresh mono PCM samples.
        ring.copy_within(HOP_SAMPLES..FFT_SIZE, 0);
        for (i, chunk) in raw_buf.as_chunks::<2>().0.iter().enumerate() {
            let sample = i16::from_le_bytes(*chunk);
            ring[FFT_SIZE - HOP_SAMPLES + i] = f32::from(sample) / 32768.0;
        }

        let raw_bands = compute_32_band_spectrum(&ring, &hann, &band_bins, &mut agc_ceiling_db);
        for i in 0..SPECTRUM_BANDS {
            let target = raw_bands[i];
            let coeff = if target >= smoothed[i] { 0.68 } else { 0.24 };
            smoothed[i] += (target - smoothed[i]) * coeff;
            if smoothed[i] < 0.008 {
                smoothed[i] = 0.0;
            }
        }

        if let Ok(mut g) = shared.lock() {
            g.bands = smoothed;
            g.has_live_pcm = true;
        }
    }

    if let Ok(mut slot) = child_slot.lock()
        && let Some(mut child) = slot.take()
    {
        let _ = child.kill();
        let _ = child.wait();
    }
    if let Ok(mut g) = shared.lock() {
        g.bands = [0.0; SPECTRUM_BANDS];
        g.has_live_pcm = false;
    }
    exited.store(true, Ordering::SeqCst);
}

fn build_hann_window() -> [f32; FFT_SIZE] {
    let mut w = [0.0_f32; FFT_SIZE];
    let denom = (FFT_SIZE - 1) as f32;
    for (i, slot) in w.iter_mut().enumerate() {
        *slot = 0.5 * (1.0 - (2.0 * PI * (i as f32) / denom).cos());
    }
    w
}

fn build_log_band_bins() -> [(usize, usize, f32); SPECTRUM_BANDS] {
    let min_hz = 45.0_f32;
    let max_hz = 11_200.0_f32;
    let bin_hz = SAMPLE_RATE / (FFT_SIZE as f32);
    let max_bin = FFT_SIZE / 2 - 1;
    let ratio = max_hz / min_hz;
    let mut out = [(1_usize, 1_usize, 1.0_f32); SPECTRUM_BANDS];

    for (b, slot) in out.iter_mut().enumerate() {
        let f0 = min_hz * ratio.powf(b as f32 / SPECTRUM_BANDS as f32);
        let f1 = min_hz * ratio.powf((b + 1) as f32 / SPECTRUM_BANDS as f32);
        let lo = ((f0 / bin_hz).floor() as usize).clamp(1, max_bin);
        let hi = ((f1 / bin_hz).ceil() as usize).clamp(lo, max_bin);
        // Gentle pink-noise tilt compensation so vocals and treble read cleanly alongside sub-bass.
        let tilt_gain = 1.0 + (b as f32 / SPECTRUM_BANDS as f32) * 1.35;
        *slot = (lo, hi, tilt_gain);
    }
    out
}

/// Pure safe Rust 512-point iterative radix-2 Cooley-Tukey FFT into 32 perceptual bands (`0.0..=1.0`).
pub(crate) fn compute_32_band_spectrum(
    pcm: &[f32; FFT_SIZE],
    hann: &[f32; FFT_SIZE],
    band_bins: &[(usize, usize, f32); SPECTRUM_BANDS],
    agc_ceiling_db: &mut f32,
) -> [f32; SPECTRUM_BANDS] {
    let mut re = [0.0_f32; FFT_SIZE];
    let mut im = [0.0_f32; FFT_SIZE];

    let mut energy = 0.0_f32;
    for i in 0..FFT_SIZE {
        let v = pcm[i] * hann[i];
        re[i] = v;
        energy += v * v;
    }
    // True silence drops cleanly to flat zero.
    let rms = (energy / FFT_SIZE as f32).sqrt();
    if rms < 0.0005 {
        return [0.0; SPECTRUM_BANDS];
    }

    // Bit-reversal permutation.
    let mut j = 0_usize;
    for i in 1..FFT_SIZE {
        let mut bit = FFT_SIZE >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    // Iterative radix-2 butterflies.
    let mut len = 2_usize;
    while len <= FFT_SIZE {
        let half = len >> 1;
        let ang = -2.0 * PI / (len as f32);
        let wlen_re = ang.cos();
        let wlen_im = ang.sin();
        let mut start = 0_usize;
        while start < FFT_SIZE {
            let mut w_re = 1.0_f32;
            let mut w_im = 0.0_f32;
            for k in 0..half {
                let u_re = re[start + k];
                let u_im = im[start + k];
                let v_re = re[start + k + half] * w_re - im[start + k + half] * w_im;
                let v_im = re[start + k + half] * w_im + im[start + k + half] * w_re;
                re[start + k] = u_re + v_re;
                im[start + k] = u_im + v_im;
                re[start + k + half] = u_re - v_re;
                im[start + k + half] = u_im - v_im;
                let next_re = w_re * wlen_re - w_im * wlen_im;
                w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
            }
            start += len;
        }
        len <<= 1;
    }

    let inv_n = 2.0 / (FFT_SIZE as f32);
    let mut band_db = [-96.0_f32; SPECTRUM_BANDS];
    let mut frame_peak_db = -96.0_f32;

    for (b, &(lo, hi, tilt_gain)) in band_bins.iter().enumerate() {
        let mut sum_sq = 0.0_f32;
        let mut peak_mag = 0.0_f32;
        let count = (hi - lo + 1) as f32;
        for k in lo..=hi {
            let mag = (re[k] * re[k] + im[k] * im[k]).sqrt() * inv_n;
            sum_sq += mag * mag;
            if mag > peak_mag {
                peak_mag = mag;
            }
        }
        let rms_band = (sum_sq / count).sqrt();
        // Blend RMS and peak so percussive transients pop without jittering.
        let combined = (rms_band * 0.55 + peak_mag * 0.45) * tilt_gain;
        let db = 20.0 * (combined + 1e-6).log10();
        band_db[b] = db;
        if db > frame_peak_db {
            frame_peak_db = db;
        }
    }

    // Smooth adaptive ceiling so both quiet and loud recordings use the vertical range well.
    let target_ceil = frame_peak_db.clamp(-40.0, -4.0);
    if target_ceil > *agc_ceiling_db {
        *agc_ceiling_db += (target_ceil - *agc_ceiling_db) * 0.18;
    } else {
        *agc_ceiling_db += (target_ceil - *agc_ceiling_db) * 0.015;
    }
    let floor_db = (*agc_ceiling_db - 44.0).max(-72.0);
    let span = (*agc_ceiling_db - floor_db).max(12.0);

    let mut out = [0.0_f32; SPECTRUM_BANDS];
    for i in 0..SPECTRUM_BANDS {
        let norm = ((band_db[i] - floor_db) / span).clamp(0.0, 1.0);
        // Gentle gamma curve keeps quiet noise floor clean and highlights rhythmic peaks.
        out[i] = norm.powf(1.25);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_detects_sine_wave_frequency_band_and_flattens_silence() {
        let hann = build_hann_window();
        let bins = build_log_band_bins();
        let mut agc = -18.0;

        // 1) Silence must produce all zeros.
        let silent = [0.0_f32; FFT_SIZE];
        let silent_out = compute_32_band_spectrum(&silent, &hann, &bins, &mut agc);
        assert!(silent_out.iter().all(|&v| v == 0.0));

        // 2) Pure 440 Hz tone must peak in the mid-low band (~10..15) and stay quiet at extremes.
        let mut tone_440 = [0.0_f32; FFT_SIZE];
        for (i, s) in tone_440.iter_mut().enumerate() {
            *s = 0.6 * (2.0 * PI * 440.0 * (i as f32) / SAMPLE_RATE).sin();
        }
        let spec_440 = compute_32_band_spectrum(&tone_440, &hann, &bins, &mut agc);
        let peak_440 = spec_440
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i)
            .unwrap();
        assert!((10..=15).contains(&peak_440), "440Hz peaked at band {peak_440}: {spec_440:?}");
        assert!(spec_440[peak_440] > 0.75);
        assert!(spec_440[0] < 0.15 && spec_440[31] < 0.15);

        // 3) Pure 4000 Hz tone must peak in a significantly higher band (~24..28).
        let mut tone_4k = [0.0_f32; FFT_SIZE];
        for (i, s) in tone_4k.iter_mut().enumerate() {
            *s = 0.6 * (2.0 * PI * 4000.0 * (i as f32) / SAMPLE_RATE).sin();
        }
        let spec_4k = compute_32_band_spectrum(&tone_4k, &hann, &bins, &mut agc);
        let peak_4k = spec_4k
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i)
            .unwrap();
        assert!(peak_4k > peak_440 + 8, "4kHz band {peak_4k} should be far above 440Hz band {peak_440}");
    }
}
