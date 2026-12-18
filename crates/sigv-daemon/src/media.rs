//! `sigv-media` — M1 Per-Track Independent Album Chroma + 32-Band FFT Visualizer + Linear
//! MPRIS2 Seekbar (`SURFACES.md §1.4`).
//!
//! 1:1 aligned with Stage 2 `surfaces.css` with a strict 1:1 square album sleeve:
//! - Full-bleed 388x388 strictly square cover artwork sleeve with floating top-left MPRIS2 badge
//!   & top-right 3-color Per-Track Album Chroma swatch overlay
//! - Edge-snapped 100%-width 32-band logarithmic FFT bars with gravity peak caps (strict 0Hz
//!   when Paused/Stopped or unmapped!)
//! - Linear seekbar + transport bar + Shuffle/Repeat quick toggles

use std::sync::Arc;
use std::sync::mpsc;
use std::time::Instant;

use sigv_chroma::{
    ChromaPolarity, ChromaScheme, ChromaTuning, ExtractionResult, PolarityTokens, Rgba8,
    extract_from_dynamic_image,
};
use sigv_config::{BarEdge, Material, Polarity, SigvConfig};
use sigv_motion::MotionSpec;
use sigv_render::atlas::FontRole;
use sigv_render::kit::apply_surface_chrome;
use sigv_render::layout::{
    Element, PaintCmd, WidgetId, canvas, col, row, square, svg_icon, text, text_lh,
};
use sigv_render::tokens::{V2Metrics, V2Tokens};
use sigv_render::wayland::{
    CurtainEdge, LogicalMotionTransform, OverlayAnchor, OverlayLayer, OverlaySpec,
};
use sigv_render::{LogicalRect, PhysicalRect, SurfaceId, snap_hairline_px};
use sigv_sys::{LoopStatus, MediaSnapshot, PlaybackStatus};

use crate::spectrum::LiveSpectrumCapture;

const MEDIA_W: u32 = 388;
const COVER_DIM: u32 = MEDIA_W;
/// Upper bound for cached square album art textures (`2x` HiDPI cover slot).
/// Smaller covers stay at native cropped resolution so `sigv-render` performs a single exact
/// physical-pixel resample without double-blurring (`640 -> 388 -> 485`).
const COVER_MAX_TEX_DIM: u32 = COVER_DIM * 2;
const MEDIA_H: u32 = COVER_DIM + 258;
const FFT_BANDS: usize = 32;

const ICON_PREV_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff">
  <rect x="2.5" y="3" width="2" height="10"/>
  <polygon points="13,3 5.5,8 13,13"/>
</svg>"##;

const ICON_NEXT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff">
  <rect x="11.5" y="3" width="2" height="10"/>
  <polygon points="3,3 10.5,8 3,13"/>
</svg>"##;

const ICON_PLAY_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff">
  <polygon points="4,2.5 13.5,8 4,13.5"/>
</svg>"##;

const ICON_PAUSE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff">
  <rect x="3.5" y="2.5" width="3" height="11"/>
  <rect x="9.5" y="2.5" width="3" height="11"/>
</svg>"##;

const ICON_SHUFFLE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <polyline points="2,4.5 6,4.5 10,11.5 14,11.5"/>
  <polyline points="2,11.5 6,11.5 10,4.5 14,4.5"/>
</svg>"##;

const ICON_REPEAT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <polyline points="12,3 14,5 12,7"/>
  <path d="M2,8 V5 H13.5"/>
  <polyline points="4,13 2,11 4,9"/>
  <path d="M14,8 V11 H2.5"/>
</svg>"##;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MediaPhase {
    Closed,
    Entering,
    Open,
    Exiting,
}

#[derive(Clone)]
struct CachedCover {
    art_url: String,
    extraction: ExtractionResult,
    square_dim: u32,
    rgba_square: Arc<Vec<u8>>,
}

struct ArtDecodeRequest {
    gen_id: u64,
    art_url: Option<String>,
    track_url: Option<String>,
}

struct ArtDecodeResult {
    gen_id: u64,
    cover: Option<CachedCover>,
}

/// Stateful controller for `sigv-media` and Per-Track Album Chroma isolation.
pub struct MediaController {
    phase: MediaPhase,
    phase_started: Instant,
    epoch: Instant,
    cached_cover: Option<CachedCover>,
    last_art_key: (Option<String>, Option<String>),
    art_gen: u64,
    art_req_tx: Option<mpsc::Sender<ArtDecodeRequest>>,
    art_res_rx: Option<mpsc::Receiver<ArtDecodeResult>>,
    spectrum: LiveSpectrumCapture,
    peaks: [f32; FFT_BANDS],
    last_fft_tick: Instant,
    local_seek_override: Option<f32>,
    pending_seek_us: Option<i64>,
    last_seek_cmd_at: Option<Instant>,
    last_position_seq: u64,
    last_position_instant: Instant,
    pub shuffle: bool,
    pub loop_status: LoopStatus,
}

impl Default for MediaController {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            phase: MediaPhase::Closed,
            phase_started: now,
            epoch: now,
            cached_cover: None,
            last_art_key: (None, None),
            art_gen: 0,
            art_req_tx: None,
            art_res_rx: None,
            spectrum: LiveSpectrumCapture::default(),
            peaks: [0.0; FFT_BANDS],
            last_fft_tick: now,
            local_seek_override: None,
            pending_seek_us: None,
            last_seek_cmd_at: None,
            last_position_seq: 0,
            last_position_instant: now,
            shuffle: false,
            loop_status: LoopStatus::None,
        }
    }
}

fn prepare_square_cover(img: &image::DynamicImage) -> Option<(u32, Vec<u8>)> {
    let side = img.width().min(img.height());
    if side == 0 {
        return None;
    }
    let crop_x = (img.width() - side) / 2;
    let crop_y = (img.height() - side) / 2;
    let cropped = img.crop_imm(crop_x, crop_y, side, side);
    let (dim, rgba) = if side > COVER_MAX_TEX_DIM {
        let resized = cropped
            .resize_exact(
                COVER_MAX_TEX_DIM,
                COVER_MAX_TEX_DIM,
                image::imageops::FilterType::Lanczos3,
            )
            .to_rgba8();
        (COVER_MAX_TEX_DIM, resized.into_raw())
    } else {
        (side, cropped.to_rgba8().into_raw())
    };
    Some((dim, rgba))
}

fn decode_cover_sync(
    art_opt: Option<&str>,
    track_opt: Option<&str>,
) -> Option<CachedCover> {
    let img = crate::art::resolve_local_album_art(art_opt, track_opt)?;
    let extraction = extract_from_dynamic_image(&img, ChromaTuning::default()).ok()?;
    let (square_dim, rgba_square) = prepare_square_cover(&img)?;
    let cache_id = art_opt
        .or(track_opt)
        .unwrap_or("embedded")
        .to_string();
    Some(CachedCover {
        art_url: cache_id,
        extraction,
        square_dim,
        rgba_square: Arc::new(rgba_square),
    })
}

impl MediaController {
    /// Enable off-thread album art decoding & OKLCH extraction so large cover files never stall
    /// the Wayland main thread. Headless/unit tests without this hook stay synchronous.
    pub fn enable_async_art(&mut self, wake_cb: Arc<dyn Fn() + Send + Sync>) {
        if self.art_req_tx.is_some() {
            return;
        }
        let (req_tx, req_rx) = mpsc::channel::<ArtDecodeRequest>();
        let (res_tx, res_rx) = mpsc::channel::<ArtDecodeResult>();
        if std::thread::Builder::new()
            .name("sigv-album-art".into())
            .spawn(move || {
                while let Ok(mut job) = req_rx.recv() {
                    // Coalesce rapid track skips so only the latest cover is decoded.
                    while let Ok(newer) = req_rx.try_recv() {
                        job = newer;
                    }
                    let cover = decode_cover_sync(
                        job.art_url.as_deref(),
                        job.track_url.as_deref(),
                    );
                    let _ = res_tx.send(ArtDecodeResult {
                        gen_id: job.gen_id,
                        cover,
                    });
                    wake_cb();
                }
            })
            .is_ok()
        {
            self.art_req_tx = Some(req_tx);
            self.art_res_rx = Some(res_rx);
        }
    }
    pub fn is_mapped(&self) -> bool {
        self.phase != MediaPhase::Closed
    }

    pub fn is_open_or_entering(&self) -> bool {
        matches!(self.phase, MediaPhase::Open | MediaPhase::Entering)
    }

    pub fn toggle(&mut self, motion: MotionSpec, now: Instant) {
        if self.is_open_or_entering() {
            self.close(motion, now);
        } else {
            self.open(motion, now);
        }
    }

    pub fn open(&mut self, motion: MotionSpec, now: Instant) {
        self.last_fft_tick = now;
        self.phase = if motion.enter_ms == 0 {
            MediaPhase::Open
        } else {
            MediaPhase::Entering
        };
        self.phase_started = now;
    }

    pub fn close(&mut self, motion: MotionSpec, now: Instant) {
        if self.phase == MediaPhase::Closed {
            return;
        }
        self.peaks = [0.0; FFT_BANDS];
        self.phase = if motion.exit_ms == 0 {
            MediaPhase::Closed
        } else {
            MediaPhase::Exiting
        };
        self.phase_started = now;
    }

    /// Apply an interactive seekbar scrub and return a throttled MPRIS2 target position in microseconds.
    pub fn scrub_seek(
        &mut self,
        frac: f32,
        media: &MediaSnapshot,
        now: Instant,
    ) -> Option<i64> {
        let clamped = frac.clamp(0.0, 1.0);
        self.local_seek_override = Some(clamped);
        if media.length_us == 0 {
            return None;
        }
        let pos_us = ((media.length_us as f64) * f64::from(clamped)).round().max(0.0) as i64;
        let should_send = self
            .last_seek_cmd_at
            .is_none_or(|t| now.saturating_duration_since(t).as_millis() >= 120);
        if should_send {
            self.last_seek_cmd_at = Some(now);
            self.pending_seek_us = None;
            Some(pos_us)
        } else {
            // Queue the final throttled drag position so fast drags never lose their release target.
            self.pending_seek_us = Some(pos_us);
            None
        }
    }

    /// Flush any throttled drag seek position once the 120ms debounce window elapses.
    pub fn take_pending_seek(&mut self, now: Instant) -> Option<i64> {
        if self.pending_seek_us.is_some()
            && self
                .last_seek_cmd_at
                .is_none_or(|t| now.saturating_duration_since(t).as_millis() >= 120)
        {
            self.last_seek_cmd_at = Some(now);
            self.pending_seek_us.take()
        } else {
            None
        }
    }

    /// One-shot timer deadline for flushing a throttled drag seek or settling `local_seek_override`.
    pub fn seek_deadline_ms(&self, now: Instant) -> Option<u64> {
        if self.pending_seek_us.is_some() {
            let elapsed = self
                .last_seek_cmd_at
                .map_or(120, |t| now.saturating_duration_since(t).as_millis() as u64);
            return Some(120_u64.saturating_sub(elapsed).max(16));
        }
        if self.local_seek_override.is_some() {
            let elapsed = self
                .last_seek_cmd_at
                .map_or(500, |t| now.saturating_duration_since(t).as_millis() as u64);
            return Some(500_u64.saturating_sub(elapsed).max(16));
        }
        None
    }

    /// Immediately release any optimistic local seek scrub override (e.g. on transport/player switch).
    pub fn clear_local_seek_override(&mut self) {
        self.local_seek_override = None;
        self.pending_seek_us = None;
        self.last_seek_cmd_at = None;
    }

    /// Interpolated playback position in microseconds (advances smoothly between the 2.5s
    /// live MPRIS2 sync ticks while Playing, but NEVER walks on its own when MPRIS lacks a
    /// live non-zero position or stops refreshing).
    pub fn effective_position_us(&self, media: &MediaSnapshot, now: Instant) -> u64 {
        if let Some(frac) = self.local_seek_override {
            return ((media.length_us as f64) * f64::from(frac)).round() as u64;
        }
        // Never fabricate forward motion when MPRIS did not report a real position (> 0),
        // when `Position` is missing, or when the player stopped advancing.
        if media.is_actively_playing()
            && !media.position_missing
            && !media.position_frozen
            && media.position_us > 0
        {
            // Cap local extrapolation to 4s of wall-clock time (live MPRIS syncs every 2.5s
            // while open) so a quiet/stale player can never walk across the whole track alone.
            const MAX_INTERPOLATION_WALL_US: f64 = 4_000_000.0;
            let elapsed_us = (now
                .saturating_duration_since(self.last_position_instant)
                .as_micros() as f64)
                .min(MAX_INTERPOLATION_WALL_US);
            let scaled_us = (elapsed_us * media.playback_rate()).round().max(0.0) as u64;
            let advanced = media.position_us.saturating_add(scaled_us);
            if media.length_us > 0 {
                advanced.min(media.length_us)
            } else {
                advanced
            }
        } else {
            media.position_us
        }
    }

    /// Current seek progress `0.0..=1.0`, honoring any active local scrub override.
    pub fn seek_fraction(&self, media: &MediaSnapshot) -> f32 {
        self.local_seek_override.unwrap_or_else(|| {
            if media.length_us > 0 {
                (self.effective_position_us(media, Instant::now()) as f64 / media.length_us as f64)
                    .clamp(0.0, 1.0) as f32
            } else {
                0.0
            }
        })
    }

    /// Return cached 1:1 square cover artwork `(key, width, height, rgba)` for `kit::pixel_aperture_artwork`.
    pub fn album_art_rgba(&self) -> Option<(String, u32, u32, Arc<Vec<u8>>)> {
        self.cached_cover.as_ref().map(|c| {
            (
                format!("album:{}#sq{}", c.art_url, c.square_dim),
                c.square_dim,
                c.square_dim,
                Arc::clone(&c.rgba_square),
            )
        })
    }

    /// Enable or stop real-time PipeWire monitor FFT capture (Zero-Idle when false).
    pub fn sync_live_spectrum(&mut self, active: bool) {
        self.spectrum.set_active(active);
    }

    fn current_fft_bands(&self, media: &MediaSnapshot, now: Instant) -> [f32; FFT_BANDS] {
        if !media.is_actively_playing() {
            return [0.0; FFT_BANDS];
        }
        if self.spectrum.is_active() {
            return self.spectrum.live_bands().unwrap_or([0.0; FFT_BANDS]);
        }
        // Offline / isolated mock fallback when host PipeWire audio domain is blocked.
        let t = now.saturating_duration_since(self.epoch).as_secs_f32();
        let mut levels = [0.0_f32; FFT_BANDS];
        for (i, lvl) in levels.iter_mut().enumerate() {
            *lvl = sample_band_level(i, t);
        }
        levels
    }

    /// Advance shared 32-band gravity peaks while an external FFT host (e.g. `sigv-dashboard`) is playing.
    pub fn advance_shared_fft(&mut self, media: &MediaSnapshot, now: Instant) {
        if media.is_actively_playing() {
            let dt = now
                .saturating_duration_since(self.last_fft_tick)
                .as_secs_f32()
                .min(0.1);
            let levels = self.current_fft_bands(media, now);
            for (i, peak) in self.peaks.iter_mut().enumerate() {
                let lvl = levels[i];
                if lvl >= *peak {
                    *peak = lvl;
                } else {
                    *peak = (*peak - dt * 1.45).max(lvl);
                }
            }
            self.last_fft_tick = now;
        } else {
            self.peaks = [0.0; FFT_BANDS];
        }
    }

    /// Sample current 32-band normalized levels & gravity peaks (flat zeros when paused/stopped).
    pub fn fft_levels_and_peaks(&self, media: &MediaSnapshot, now: Instant) -> ([f32; 32], [f32; 32]) {
        if !media.is_actively_playing() {
            return ([0.0; 32], [0.0; 32]);
        }
        let levels = self.current_fft_bands(media, now);
        let mut peaks = self.peaks;
        for i in 0..32 {
            peaks[i] = peaks[i].max(levels[i]);
        }
        (levels, peaks)
    }

    /// Synchronize Per-Track Album Chroma, cover artwork, and live playback position baseline.
    pub fn sync_album_art(&mut self, media: &MediaSnapshot) {
        let now = Instant::now();
        if let Some(rx) = &self.art_res_rx {
            while let Ok(res) = rx.try_recv() {
                if res.gen_id == self.art_gen {
                    self.cached_cover = res.cover;
                }
            }
        }
        if media.position_seq != self.last_position_seq {
            self.last_position_seq = media.position_seq;
            self.last_position_instant = now;
        }
        if self.local_seek_override.is_some()
            && self.pending_seek_us.is_none()
            && self
                .last_seek_cmd_at
                .is_none_or(|t| now.saturating_duration_since(t).as_millis() >= 500)
        {
            self.local_seek_override = None;
        }
        if !media.player.is_empty() {
            self.shuffle = media.shuffle;
            self.loop_status = media.loop_status;
        }

        let art_opt = media
            .art_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let track_opt = media
            .track_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let next_key = (art_opt.clone(), track_opt.clone());
        if next_key == self.last_art_key {
            return;
        }
        self.last_art_key = next_key;
        self.local_seek_override = None;
        self.art_gen = self.art_gen.wrapping_add(1);

        if art_opt.is_none() && track_opt.is_none() {
            self.cached_cover = None;
            return;
        }

        if let Some(tx) = &self.art_req_tx {
            let _ = tx.send(ArtDecodeRequest {
                gen_id: self.art_gen,
                art_url: art_opt,
                track_url: track_opt,
            });
            return;
        }

        self.cached_cover = decode_cover_sync(art_opt.as_deref(), track_opt.as_deref());
    }

    /// Resolve independent Per-Track Album Chroma tokens (isolated from wallpaper chroma!).
    pub fn album_tokens<'a>(
        &'a self,
        polarity: Polarity,
        fallback: &'a PolarityTokens,
    ) -> &'a PolarityTokens {
        let pol = match polarity {
            Polarity::Dark => ChromaPolarity::Dark,
            Polarity::Light => ChromaPolarity::Light,
        };
        self.cached_cover
            .as_ref()
            .map(|c| c.extraction.scheme(ChromaScheme::Vivid).for_polarity(pol))
            .unwrap_or(fallback)
    }

    pub fn is_animating(&self, media: &MediaSnapshot, motion: MotionSpec, now: Instant) -> bool {
        match self.phase {
            MediaPhase::Closed => false,
            MediaPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            MediaPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            // Strictly Zero-Idle when Paused, Stopped, or Stalled!
            MediaPhase::Open => media.is_actively_playing(),
        }
    }

    pub fn tick(&mut self, media: &MediaSnapshot, motion: MotionSpec, now: Instant) -> bool {
        let mut changed = false;
        if self.local_seek_override.is_some()
            && self.pending_seek_us.is_none()
            && self
                .last_seek_cmd_at
                .is_none_or(|t| now.saturating_duration_since(t).as_millis() >= 500)
        {
            self.local_seek_override = None;
            changed = true;
        }
        match self.phase {
            MediaPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = MediaPhase::Open;
                    changed = true;
                }
            }
            MediaPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = MediaPhase::Closed;
                    self.peaks = [0.0; FFT_BANDS];
                    changed = true;
                }
            }
            MediaPhase::Open => {
                if media.is_actively_playing() {
                    let dt = now
                        .saturating_duration_since(self.last_fft_tick)
                        .as_secs_f32()
                        .min(0.1);
                    let levels = self.current_fft_bands(media, now);
                    for (i, peak) in self.peaks.iter_mut().enumerate() {
                        let lvl = levels[i];
                        if lvl >= *peak {
                            *peak = lvl;
                        } else {
                            *peak = (*peak - dt * 1.45).max(lvl);
                        }
                    }
                    self.last_fft_tick = now;
                } else {
                    self.peaks = [0.0; FFT_BANDS];
                }
            }
            MediaPhase::Closed => {}
        }
        changed
    }

    pub fn overlay_spec(
        &self,
        config: &SigvConfig,
        media: &MediaSnapshot,
        motion: MotionSpec,
        now: Instant,
    ) -> Option<OverlaySpec> {
        if self.phase == MediaPhase::Closed {
            return None;
        }

        let gap = V2Metrics::POPOVER_GAP_PX;
        let (anchor, margin, curtain, shift_vec) = match config.bar.edge {
            BarEdge::Bottom => (
                OverlayAnchor::BottomCenter,
                (0, 0, gap, 0),
                CurtainEdge::Bottom,
                (0.0, 1.0),
            ),
            BarEdge::Top => (
                OverlayAnchor::TopCenter,
                (gap, 0, 0, 0),
                CurtainEdge::Top,
                (0.0, -1.0),
            ),
            BarEdge::Left => (
                OverlayAnchor::LeftCenter,
                (0, 0, 0, gap),
                CurtainEdge::Left,
                (-1.0, 0.0),
            ),
        };

        let progress = match self.phase {
            MediaPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if dur <= 0.0 {
                    1.0
                } else {
                    let t = (now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 / dur)
                        .clamp(0.0, 1.0);
                    motion.enter_curve.sample(t)
                }
            }
            MediaPhase::Open => 1.0,
            MediaPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                if dur <= 0.0 {
                    0.0
                } else {
                    let t = (now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 / dur)
                        .clamp(0.0, 1.0);
                    1.0 - motion.exit_curve.sample(t)
                }
            }
            MediaPhase::Closed => 0.0,
        };

        let rem = 1.0 - progress;
        Some(OverlaySpec {
            id: SurfaceId::Media,
            layer: OverlayLayer::Overlay,
            anchor,
            margin,
            width: MEDIA_W,
            height: MEDIA_H,
            keyboard_exclusive: false,
            blur_enabled: config.theme.material == Material::Blur,
            blur_rects: Vec::new(),
            input_rects: Vec::new(),
            animating: self.is_animating(media, motion, now),
            relayout_while_animating: self.phase == MediaPhase::Open
                && media.is_actively_playing(),
            transform: LogicalMotionTransform {
                offset_x: shift_vec.0 * motion.shift_px * rem,
                offset_y: shift_vec.1 * motion.shift_px * rem,
                curtain_edge: curtain,
                clip_open: progress,
                opacity: 1.0,
            },
            ime_cursor_rect: None,
        })
    }

    pub fn build_element(
        &self,
        config: &SigvConfig,
        wallpaper_tokens: &PolarityTokens,
        media: &MediaSnapshot,
        logical_w: f32,
        logical_h: f32,
        now: Instant,
    ) -> Element {
        let dark = config.theme.polarity == Polarity::Dark;
        let tokens = self.album_tokens(config.theme.polarity, wallpaper_tokens);
        let v2 = V2Tokens::from_polarity(
            tokens,
            config.theme.polarity,
            config.theme.material,
            config.theme.grain_opacity,
        );
        let elev_sub = if dark {
            Rgba8::rgba(255, 255, 255, 14)
        } else {
            Rgba8::rgba(12, 16, 24, 14)
        };
        let tint = if dark {
            tokens.sig_soft.with_alpha_f32(0.14)
        } else {
            tokens.sig_soft.with_alpha_f32(0.66)
        };
        let hair = tokens.border_hairline;

        // 1. Top 388x388 Strictly Square Full-Bleed Cover Artwork Sleeve with Floating Corner Badges
        let player_name = if !media.player_label.is_empty() {
            media.player_label.to_ascii_uppercase()
        } else {
            "MPRIS2".to_string()
        };
        let status_word = match media.status {
            PlaybackStatus::Playing => "PLAYING",
            PlaybackStatus::Paused => "PAUSED",
            PlaybackStatus::Stopped => "STOPPED",
        };
        let multi_players = media.players.len() > 1;
        let status_label = if multi_players {
            let active_idx = media
                .players
                .iter()
                .position(|p| p.bus_name == media.player)
                .unwrap_or(0);
            format!(
                "{player_name} · {status_word} · {}/{} ↻",
                active_idx + 1,
                media.players.len()
            )
        } else {
            format!("{player_name} · {status_word}")
        };
        let mut status_badge = row()
            .px(10.0)
            .py(4.0)
            .align_center()
            .gap(7.0)
            .bg(Rgba8::rgba(9, 10, 12, 184))
            .children([
                square(5.0, tokens.sig_vivid),
                text(status_label, FontRole::Mono, 9.5, Rgba8::rgb(242, 244, 248)),
            ]);
        if multi_players {
            status_badge = status_badge
                .hover_bg(Rgba8::rgba(28, 32, 42, 224))
                .id(WidgetId::Custom("media:next-player".into()));
        }

        let sleeve_side = logical_w;
        let mut sleeve = col()
            .w(sleeve_side)
            .h(sleeve_side)
            .shrink(0.0)
            .px(18.0)
            .py(16.0)
            .children([row().full_w().align_center().justify_between().children([
                status_badge,
                row()
                    .p(4.0)
                    .align_center()
                    .gap(3.0)
                    .bg(Rgba8::rgba(9, 10, 12, 166))
                    .children([
                        square(8.0, tokens.sig_vivid),
                        square(8.0, tokens.sig_secondary),
                        square(8.0, tokens.sig_tertiary),
                    ]),
            ])]);

        if let Some(cov) = &self.cached_cover {
            sleeve = sleeve.bg_image(
                format!("album:{}#sq{}", cov.art_url, cov.square_dim),
                cov.square_dim,
                cov.square_dim,
                Arc::clone(&cov.rgba_square),
            );
        } else {
            let c1 = tokens.sig_vivid.with_alpha_f32(0.32);
            let c2 = tokens.sig_secondary.with_alpha_f32(0.24);
            let c0 = tokens.surface_base;
            sleeve = sleeve.bg_canvas(Arc::new(
                move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
                    let phys = rect.snap_physical(scale);
                    cmds.push(PaintCmd::SolidQuad {
                        rect: phys,
                        color: c0,
                    });
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: phys.x + phys.w / 6,
                            y: phys.y + phys.h / 5,
                            w: (phys.w * 2) / 3,
                            h: phys.h / 2,
                        },
                        color: c1,
                    });
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: phys.x + phys.w / 4,
                            y: phys.y + phys.h / 2,
                            w: phys.w / 2,
                            h: phys.h / 3,
                        },
                        color: c2,
                    });
                },
            ));
        }

        // 2. Track Metadata
        let title = if media.title.is_empty() {
            "No Active Media"
        } else {
            &media.title
        };
        let artist = if media.artist.is_empty() {
            "Start a media player"
        } else {
            &media.artist
        };
        let album = if media.album.is_empty() {
            "SIGV Per-Track Album Chroma"
        } else {
            &media.album
        };

        // Cap metadata inside flex-grow region with explicit clipping so 2-line Latin/CJK titles
        // never push the bottom transport row outside the surface bounds.
        let meta_col = col()
            .full_w()
            .grow(1.0)
            .min_h(0.0)
            .gap(3.0)
            .clip()
            .children([
                text_lh(
                    truncate_display_width(title, 36.0),
                    FontRole::SansLight,
                    21.0,
                    26.0,
                    tokens.text_primary,
                ),
                text(
                    truncate_display_width(artist, 40.0),
                    FontRole::SansMedium,
                    12.5,
                    tokens.text_secondary,
                ),
                text(
                    truncate_display_width(album, 44.0),
                    FontRole::SansRegular,
                    10.5,
                    tokens.text_muted,
                ),
            ]);

        // 3. Layer 1: Edge-Snapped 100%-Width 32-Band FFT Visualizer + Gravity Peak Caps
        let is_playing = media.is_actively_playing();
        let fft_active = is_playing && config.controls.fft_enabled;
        let (levels, peaks) = if fft_active {
            self.fft_levels_and_peaks(media, now)
        } else {
            ([0.0; FFT_BANDS], [0.0; FFT_BANDS])
        };
        let bar_fill = tokens.sig_vivid.with_alpha_f32(if dark { 0.34 } else { 0.28 });
        let cap_col = if fft_active {
            tokens.sig_vivid
        } else {
            tokens.sig_vivid.with_alpha_f32(0.36)
        };
        let fft_viz = canvas(Arc::new(
            move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
                let phys = rect.snap_physical(scale);
                let step = phys.w as f32 / FFT_BANDS as f32;
                let gap = snap_hairline_px(2.0, scale) as f32;
                let cap_h = snap_hairline_px(2.0, scale);
                for (i, &peak) in peaks.iter().enumerate() {
                    let x0 = phys.x + (i as f32 * step).round() as i32;
                    let x1 = if i + 1 == FFT_BANDS {
                        phys.x + phys.w
                    } else {
                        phys.x + ((i as f32 + 1.0) * step - gap).round() as i32
                    };
                    let bw = (x1 - x0).max(1);
                    if fft_active {
                        let lvl = levels[i];
                        let bh = ((phys.h as f32) * lvl).round() as i32;
                        if bh > 0 {
                            cmds.push(PaintCmd::SolidQuad {
                                rect: PhysicalRect {
                                    x: x0,
                                    y: phys.y + phys.h - bh,
                                    w: bw,
                                    h: bh,
                                },
                                color: bar_fill,
                            });
                        }
                        let peak_h = ((phys.h as f32) * peak.max(lvl)).round() as i32;
                        let cap_y =
                            (phys.y + phys.h - peak_h - cap_h).clamp(phys.y, phys.y + phys.h - cap_h);
                        cmds.push(PaintCmd::SolidQuad {
                            rect: PhysicalRect {
                                x: x0,
                                y: cap_y,
                                w: bw,
                                h: cap_h,
                            },
                            color: cap_col,
                        });
                    } else {
                        cmds.push(PaintCmd::SolidQuad {
                            rect: PhysicalRect {
                                x: x0,
                                y: phys.y + phys.h - cap_h,
                                w: bw,
                                h: cap_h,
                            },
                            color: cap_col,
                        });
                    }
                }
            },
        ))
        .full_w()
        .h(28.0)
        .shrink(0.0);

        // 4. Layer 2: Dedicated Clean Linear MPRIS2 Seekbar
        let eff_pos_us = self.effective_position_us(media, now);
        let seek_frac = self.local_seek_override.unwrap_or_else(|| {
            if media.length_us > 0 {
                (eff_pos_us as f64 / media.length_us as f64).clamp(0.0, 1.0) as f32
            } else {
                0.0
            }
        });
        let sig_v = tokens.sig_vivid;
        let head_c = tokens.text_primary;
        let seekbar = canvas(Arc::new(
            move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
                let phys = rect.snap_physical(scale);
                let track_h = snap_hairline_px(2.0, scale);
                let cy = phys.y + (phys.h - track_h) / 2;
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: phys.x,
                        y: cy,
                        w: phys.w,
                        h: track_h,
                    },
                    color: hair,
                });
                let fill_w = ((phys.w as f32) * seek_frac).round() as i32;
                if fill_w > 0 {
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: phys.x,
                            y: cy,
                            w: fill_w,
                            h: track_h,
                        },
                        color: sig_v,
                    });
                }
                let head_w = snap_hairline_px(2.0, scale);
                let head_h = snap_hairline_px(10.0, scale);
                let hx = (phys.x + fill_w - head_w / 2).clamp(phys.x, phys.x + phys.w - head_w);
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: hx,
                        y: phys.y + (phys.h - head_h) / 2,
                        w: head_w,
                        h: head_h,
                    },
                    color: head_c,
                });
            },
        ))
        .full_w()
        .h(14.0)
        .id(WidgetId::MediaSeek);

        let cur_secs = (eff_pos_us as f64 / 1_000_000.0).round() as u64;
        let total_secs = media.length_us / 1_000_000;
        let cur_label = if media.position_missing && self.local_seek_override.is_none() {
            "--:--".to_string()
        } else {
            fmt_mm_ss(cur_secs)
        };
        let total_label = if total_secs == 0 && (cur_secs > 0 || media.position_missing) {
            "--:--".to_string()
        } else {
            fmt_mm_ss(total_secs)
        };
        let time_row = row().full_w().justify_between().children([
            text(cur_label, FontRole::Mono, 10.5, tokens.text_muted),
            text(total_label, FontRole::Mono, 10.5, tokens.text_muted),
        ]);

        // 5. Transport Bar (Prev | Solid Play/Pause | Next + Shuffle/Repeat toggles)
        let trans = row().full_w().align_center().justify_between().children([
            row().align_center().gap(6.0).children([
                row()
                    .w(38.0)
                    .h(40.0)
                    .align_center()
                    .justify_center()
                    .hover_bg(elev_sub)
                    .id(WidgetId::MediaTransport(0))
                    .child(svg_icon("mp-prev", ICON_PREV_SVG, 15.0, tokens.text_secondary)),
                row()
                    .w(52.0)
                    .h(40.0)
                    .align_center()
                    .justify_center()
                    .bg(tokens.sig_vivid)
                    .id(WidgetId::MediaTransport(1))
                    .child(svg_icon(
                        if is_playing { "mp-pause" } else { "mp-play" },
                        if is_playing { ICON_PAUSE_SVG } else { ICON_PLAY_SVG },
                        16.0,
                        tokens.on_vivid,
                    )),
                row()
                    .w(38.0)
                    .h(40.0)
                    .align_center()
                    .justify_center()
                    .hover_bg(elev_sub)
                    .id(WidgetId::MediaTransport(2))
                    .child(svg_icon("mp-next", ICON_NEXT_SVG, 15.0, tokens.text_secondary)),
            ]),
            row().align_center().gap(4.0).children([
                row()
                    .w(30.0)
                    .h(30.0)
                    .align_center()
                    .justify_center()
                    .bg(if self.shuffle { tint } else { Rgba8::rgba(0, 0, 0, 0) })
                    .hover_bg(elev_sub)
                    .id(WidgetId::MediaOption(0))
                    .child(svg_icon(
                        "mp-shuf",
                        ICON_SHUFFLE_SVG,
                        14.0,
                        if self.shuffle { tokens.sig_vivid } else { tokens.text_muted },
                    )),
                {
                    let loop_active = self.loop_status != LoopStatus::None;
                    let loop_col = if loop_active {
                        tokens.sig_vivid
                    } else {
                        tokens.text_muted
                    };
                    let mut rep_btn = row()
                        .w(if self.loop_status == LoopStatus::Track {
                            36.0
                        } else {
                            30.0
                        })
                        .h(30.0)
                        .align_center()
                        .justify_center()
                        .gap(2.0)
                        .bg(if loop_active {
                            tint
                        } else {
                            Rgba8::rgba(0, 0, 0, 0)
                        })
                        .hover_bg(elev_sub)
                        .id(WidgetId::MediaOption(1))
                        .child(svg_icon("mp-rep", ICON_REPEAT_SVG, 14.0, loop_col));
                    if self.loop_status == LoopStatus::Track {
                        rep_btn = rep_btn.child(text("1", FontRole::Mono, 9.5, tokens.sig_vivid));
                    }
                    rep_btn
                },
            ]),
        ]);

        let body = col()
            .full_w()
            .grow(1.0)
            .min_h(0.0)
            .px(22.0)
            .pt(14.0)
            .pb(16.0)
            .gap(8.0)
            .children([
                meta_col,
                fft_viz,
                col()
                    .full_w()
                    .gap(3.0)
                    .shrink(0.0)
                    .children([seekbar, time_row]),
                trans.shrink(0.0),
            ]);

        apply_surface_chrome(
            col()
                .w(logical_w)
                .h(logical_h)
                .children([sleeve, body]),
            &v2,
            V2Metrics::CORNER_TICK_PX,
            config.theme.outline_1px,
        )
    }
}

fn sample_band_level(band: usize, t: f32) -> f32 {
    let f = band as f32;
    let bass_weight = 1.0 - (f / FFT_BANDS as f32) * 0.42;
    let w1 = (t * (3.2 + f * 0.29) + f * 0.61).sin() * 0.5 + 0.5;
    let w2 = (t * (5.9 - f * 0.13) + f * 1.17).cos() * 0.5 + 0.5;
    let beat = (t * 2.15).sin().abs().powf(1.6) * 0.35 + 0.65;
    (w1 * 0.58 + w2 * 0.42) * bass_weight * beat
}

fn fmt_mm_ss(total_secs: u64) -> String {
    format!("{:02}:{:02}", total_secs / 60, total_secs % 60)
}

fn truncate_display_width(s: &str, max_units: f32) -> String {
    let mut used = 0.0_f32;
    let mut out = String::new();
    for ch in s.chars() {
        let w = if is_wide_glyph(ch) {
            1.75
        } else if ch.is_whitespace() {
            0.55
        } else if matches!(ch, 'i' | 'l' | 'I' | '!' | '|' | '.' | ',' | ':' | ';') {
            0.5
        } else {
            1.0
        };
        if used + w > max_units {
            out = out.trim_end().to_string();
            out.push('…');
            return out;
        }
        used += w;
        out.push(ch);
    }
    out
}

fn is_wide_glyph(ch: char) -> bool {
    let c = ch as u32;
    matches!(
        c,
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3040..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE6F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1FAFF
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_two_line_title_never_clips_bottom_transport_row() {
        let mut cfg = SigvConfig::default();
        cfg.theme.material = Material::Matte;
        let tokens = sigv_chroma::static_preset(sigv_chroma::ChromaScheme::Obsidian)
            .for_polarity(sigv_chroma::ChromaPolarity::Dark)
            .clone();
        let now = Instant::now();
        let settled = now + std::time::Duration::from_millis(300);
        let motion = MotionSpec::default();
        let mut ctrl = MediaController::default();
        ctrl.open(motion, now);
        let mut media_en = MediaSnapshot {
            player: "org.mpris.MediaPlayer2.firefox".into(),
            player_label: "Firefox".into(),
            status: PlaybackStatus::Paused,
            title: "How I Invented the Obama Algorithm".into(),
            artist: "Spu7Nix".into(),
            album: String::new(),
            art_url: None,
            length_us: 1_025_000_000,
            position_us: 1_000_000,
            ..Default::default()
        };
        ctrl.tick(&media_en, motion, settled);

        let mut engine = sigv_render::atlas::TextAndAtlasEngine::new();
        let el_en = ctrl.build_element(
            &cfg,
            &tokens,
            &media_en,
            MEDIA_W as f32,
            MEDIA_H as f32,
            settled,
        );
        let scene = sigv_render::layout::compute_scene(
            el_en,
            Some(MEDIA_W as f32),
            Some(MEDIA_H as f32),
            1.25,
            None,
            &mut engine,
        );
        let play_hit = scene
            .hits
            .iter()
            .find(|h| h.id == WidgetId::MediaTransport(1))
            .expect("play button hit rect");
        assert!(
            play_hit.rect.y + play_hit.rect.h <= MEDIA_H as f32 - 8.0,
            "play button clipped at bottom: {:?} vs MEDIA_H={MEDIA_H}",
            play_hit.rect
        );

        media_en.title = "【自然環境音】海の波音・波打ち際のちゃぷちゃぷ優しい水の音".into();
        media_en.artist = "Sound Art of Nature".into();
        let el_jp = ctrl.build_element(
            &cfg,
            &tokens,
            &media_en,
            MEDIA_W as f32,
            MEDIA_H as f32,
            settled,
        );
        let scene_jp = sigv_render::layout::compute_scene(
            el_jp,
            Some(MEDIA_W as f32),
            Some(MEDIA_H as f32),
            1.25,
            None,
            &mut engine,
        );
        let play_hit_jp = scene_jp
            .hits
            .iter()
            .find(|h| h.id == WidgetId::MediaTransport(1))
            .expect("jp play button hit rect");
        assert!(
            play_hit_jp.rect.y + play_hit_jp.rect.h <= MEDIA_H as f32 - 8.0,
            "jp play button clipped at bottom: {:?} vs MEDIA_H={MEDIA_H}",
            play_hit_jp.rect
        );

        if let Ok(mut renderer) = sigv_render::snapshot::OffscreenRenderer::new() {
            let mut m1 = media_en.clone();
            m1.title = "How I Invented the Obama Algorithm".into();
            m1.artist = "Spu7Nix".into();
            m1.players = vec![
                sigv_sys::MprisPlayerInfo {
                    bus_name: "org.mpris.MediaPlayer2.firefox".into(),
                    label: "Firefox".into(),
                    status: PlaybackStatus::Paused,
                },
                sigv_sys::MprisPlayerInfo {
                    bus_name: "org.mpris.MediaPlayer2.spotify".into(),
                    label: "Spotify".into(),
                    status: PlaybackStatus::Paused,
                },
            ];
            let c1 = ctrl.build_element(&cfg, &tokens, &m1, MEDIA_W as f32, MEDIA_H as f32, settled);
            ctrl.loop_status = LoopStatus::Track;
            ctrl.shuffle = true;
            let c2 = ctrl.build_element(&cfg, &tokens, &media_en, MEDIA_W as f32, MEDIA_H as f32, settled);
            let sheet = row()
                .w(836.0)
                .h(MEDIA_H as f32 + 40.0)
                .p(20.0)
                .gap(20.0)
                .children([c1, c2]);
            let out = std::path::PathBuf::from("/tmp/sigv-media-long-title-check.png");
            renderer
                .render_element_to_png(
                    sheet,
                    836,
                    MEDIA_H + 40,
                    1.25,
                    Rgba8::rgb(12, 14, 18),
                    sigv_render::layout::SceneInteraction::default(),
                    &out,
                )
                .expect("render media long-title png");
        }
    }

    #[test]
    fn seek_override_flushes_final_drag_and_clears_after_fast_position_seq() {
        let t0 = Instant::now();
        let mut ctrl = MediaController::default();
        let motion = MotionSpec::default();
        ctrl.open(motion, t0);
        let mut media = MediaSnapshot {
            player: "org.mpris.MediaPlayer2.zen".into(),
            status: PlaybackStatus::Playing,
            title: "Test Track".into(),
            position_us: 10_000_000,
            length_us: 100_000_000,
            position_seq: 1,
            ..Default::default()
        };

        // First scrub dispatches immediately; second drag within 120ms queues final target.
        assert_eq!(ctrl.scrub_seek(0.25, &media, t0), Some(25_000_000));
        assert_eq!(
            ctrl.scrub_seek(0.50, &media, t0 + std::time::Duration::from_millis(40)),
            None
        );
        assert!(ctrl.take_pending_seek(t0 + std::time::Duration::from_millis(80)).is_none());
        assert_eq!(
            ctrl.take_pending_seek(t0 + std::time::Duration::from_millis(130)),
            Some(50_000_000)
        );

        // Simulate a fast position_seq reply (< 500ms) followed by tick past 500ms: override must clear!
        media.position_us = 50_000_000;
        media.position_seq = 2;
        ctrl.sync_album_art(&media);
        assert!(ctrl.local_seek_override.is_some());
        let after_settle = t0 + std::time::Duration::from_millis(700);
        assert!(ctrl.tick(&media, motion, after_settle));
        assert!(ctrl.local_seek_override.is_none());
    }

    #[test]
    fn effective_position_respects_playback_rate_and_frozen_guard() {
        let mut ctrl = MediaController::default();
        let mut media = MediaSnapshot {
            player: "org.mpris.MediaPlayer2.zen".into(),
            status: PlaybackStatus::Playing,
            title: "Robotic Jellyfish".into(),
            position_us: 202_000_000,
            length_us: 1_694_000_000,
            position_seq: 1,
            rate_milli: 1500,
            ..Default::default()
        };
        ctrl.sync_album_art(&media);
        let base = ctrl.last_position_instant;

        // 1.5x speed over 4s advances by +6s.
        let pos_fast = ctrl.effective_position_us(&media, base + std::time::Duration::from_secs(4));
        assert_eq!(pos_fast, 208_000_000);

        // Long silence without fresh MPRIS updates is capped at 4s wall-clock (never runs
        // away for 30 minutes across the entire track).
        let pos_capped =
            ctrl.effective_position_us(&media, base + std::time::Duration::from_secs(600));
        assert_eq!(pos_capped, 208_000_000);

        // Missing or zero position NEVER walks forward on its own.
        let mut zero_media = media.clone();
        zero_media.position_us = 0;
        assert_eq!(
            ctrl.effective_position_us(&zero_media, base + std::time::Duration::from_secs(10)),
            0
        );
        let mut missing_media = media.clone();
        missing_media.position_missing = true;
        assert_eq!(
            ctrl.effective_position_us(&missing_media, base + std::time::Duration::from_secs(10)),
            202_000_000
        );

        // Frozen position stops extrapolating forward (no 03:22 -> 03:31 runaway drift).
        media.position_frozen = true;
        let pos_frozen =
            ctrl.effective_position_us(&media, base + std::time::Duration::from_secs(9));
        assert_eq!(pos_frozen, 202_000_000);

        // Rate stalled also stops extrapolating.
        media.position_frozen = false;
        media.rate_stalled = true;
        let pos_stalled =
            ctrl.effective_position_us(&media, base + std::time::Duration::from_secs(9));
        assert_eq!(pos_stalled, 202_000_000);
    }

    #[test]
    fn play_pause_icon_reflects_playback_even_when_fft_disabled() {
        let mut cfg = SigvConfig::default();
        cfg.theme.material = Material::Matte;
        cfg.controls.fft_enabled = false;
        let tokens = sigv_chroma::static_preset(sigv_chroma::ChromaScheme::Obsidian)
            .for_polarity(sigv_chroma::ChromaPolarity::Dark)
            .clone();
        let now = Instant::now();
        let motion = MotionSpec::default();
        let mut ctrl = MediaController::default();
        ctrl.open(motion, now);
        let media = MediaSnapshot {
            player: "org.mpris.MediaPlayer2.zen".into(),
            player_label: "Zen".into(),
            status: PlaybackStatus::Playing,
            title: "Test".into(),
            artist: "Artist".into(),
            position_us: 10_000_000,
            length_us: 120_000_000,
            ..Default::default()
        };

        let el = ctrl.build_element(&cfg, &tokens, &media, MEDIA_W as f32, MEDIA_H as f32, now);
        let mut engine = sigv_render::atlas::TextAndAtlasEngine::new();
        let scene = sigv_render::layout::compute_scene(
            el,
            Some(MEDIA_W as f32),
            Some(MEDIA_H as f32),
            1.0,
            None,
            &mut engine,
        );
        assert!(
            scene.commands.iter().any(|cmd| matches!(
                cmd,
                PaintCmd::SvgIcon { key, .. } if key == "mp-pause"
            )),
            "expected mp-pause icon while Playing even with fft_enabled=false"
        );
    }

    #[test]
    fn elapsed_time_stays_visible_when_mpris_length_is_zero() {
        let mut cfg = SigvConfig::default();
        cfg.theme.material = Material::Matte;
        let tokens = sigv_chroma::static_preset(sigv_chroma::ChromaScheme::Obsidian)
            .for_polarity(sigv_chroma::ChromaPolarity::Dark)
            .clone();
        let now = Instant::now();
        let motion = MotionSpec::default();
        let mut ctrl = MediaController::default();
        ctrl.open(motion, now);
        let media = MediaSnapshot {
            player: "org.mpris.MediaPlayer2.zen".into(),
            player_label: "Zen".into(),
            status: PlaybackStatus::Paused,
            title: "Gentle Whispering".into(),
            artist: "Seraph ASMR".into(),
            position_us: 782_000_000, // 13:02
            length_us: 0,
            ..Default::default()
        };

        let el = ctrl.build_element(&cfg, &tokens, &media, MEDIA_W as f32, MEDIA_H as f32, now);
        let mut engine = sigv_render::atlas::TextAndAtlasEngine::new();
        let scene = sigv_render::layout::compute_scene(
            el,
            Some(MEDIA_W as f32),
            Some(MEDIA_H as f32),
            1.0,
            None,
            &mut engine,
        );
        let texts: Vec<String> = scene
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                PaintCmd::TextRun { buffer, .. } => Some(
                    buffer
                        .lines
                        .iter()
                        .map(|l| l.text())
                        .collect::<Vec<_>>()
                        .join("\n"),
                ),
                _ => None,
            })
            .collect();
        assert!(
            texts.iter().any(|t| t == "13:02"),
            "expected elapsed time 13:02 even when mpris:length is 0; got {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "--:--"),
            "expected --:-- total duration placeholder when length is unknown; got {texts:?}"
        );
    }

    #[test]
    fn prepare_square_cover_preserves_hidpi_source_and_caps_huge_art() {
        // 1) Spotify 640x640 stays native 640x640 (no premature downscale to 388px).
        let spotify = image::DynamicImage::ImageRgba8(image::RgbaImage::new(640, 640));
        let (dim, bytes) = prepare_square_cover(&spotify).expect("spotify square");
        assert_eq!(dim, 640);
        assert_eq!(bytes.len(), (640 * 640 * 4) as usize);

        // 2) YouTube 336x188 center-crops to 188x188 without CPU pre-upscaling.
        let yt = image::DynamicImage::ImageRgba8(image::RgbaImage::new(336, 188));
        let (dim, bytes) = prepare_square_cover(&yt).expect("yt square");
        assert_eq!(dim, 188);
        assert_eq!(bytes.len(), (188 * 188 * 4) as usize);

        // 3) High-res 1400x1400 FLAC cover caps at 2x HiDPI (`COVER_MAX_TEX_DIM`).
        let flac = image::DynamicImage::ImageRgba8(image::RgbaImage::new(1400, 1400));
        let (dim, bytes) = prepare_square_cover(&flac).expect("flac square");
        assert_eq!(dim, COVER_MAX_TEX_DIM);
        assert_eq!(bytes.len(), (COVER_MAX_TEX_DIM * COVER_MAX_TEX_DIM * 4) as usize);
    }
}
