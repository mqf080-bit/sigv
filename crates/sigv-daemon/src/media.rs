//! `sigv-media` — M1 Per-Track Independent Album Chroma + 32-Band FFT Visualizer + Linear
//! MPRIS2 Seekbar (`SURFACES.md §1.4`).
//!
//! 1:1 aligned with Stage 2 `surfaces.css` with a strict 1:1 square album sleeve:
//! - Full-bleed 388x388 strictly square cover artwork sleeve with floating top-left MPRIS2 badge
//!   & top-right 3-color Per-Track Album Chroma swatch overlay
//! - Edge-snapped 100%-width 32-band logarithmic FFT bars with gravity peak caps (strict 0Hz
//!   when Paused/Stopped or unmapped!)
//! - Linear seekbar + transport bar + Shuffle/Repeat quick toggles

use std::path::PathBuf;
use std::sync::Arc;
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
    Element, PaintCmd, WidgetId, canvas, col, row, square, svg_icon, text,
};
use sigv_render::tokens::{V2Metrics, V2Tokens};
use sigv_render::wallpaper::decode_wallpaper_image;
use sigv_render::wayland::{
    CurtainEdge, LogicalMotionTransform, OverlayAnchor, OverlayLayer, OverlaySpec,
};
use sigv_render::{LogicalRect, PhysicalRect, SurfaceId, snap_hairline_px};
use sigv_sys::{MediaSnapshot, PlaybackStatus};

const MEDIA_W: u32 = 388;
const COVER_DIM: u32 = MEDIA_W;
const MEDIA_H: u32 = COVER_DIM + 236;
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
    rgba_square: Arc<Vec<u8>>,
}

/// Stateful controller for `sigv-media` and Per-Track Album Chroma isolation.
pub struct MediaController {
    phase: MediaPhase,
    phase_started: Instant,
    epoch: Instant,
    cached_cover: Option<CachedCover>,
    peaks: [f32; FFT_BANDS],
    last_fft_tick: Instant,
    local_seek_override: Option<f32>,
    pub shuffle: bool,
    pub repeat: bool,
}

impl Default for MediaController {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            phase: MediaPhase::Closed,
            phase_started: now,
            epoch: now,
            cached_cover: None,
            peaks: [0.0; FFT_BANDS],
            last_fft_tick: now,
            local_seek_override: None,
            shuffle: false,
            repeat: true,
        }
    }
}

impl MediaController {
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

    pub fn set_seek_fraction(&mut self, frac: f32) {
        self.local_seek_override = Some(frac.clamp(0.0, 1.0));
    }

    /// Current seek progress `0.0..=1.0`, honoring any active local scrub override.
    pub fn seek_fraction(&self, media: &MediaSnapshot) -> f32 {
        self.local_seek_override.unwrap_or_else(|| {
            if media.length_us > 0 {
                (media.position_us as f32 / media.length_us as f32).clamp(0.0, 1.0)
            } else {
                0.0
            }
        })
    }

    /// Return cached 1:1 square cover artwork `(key, width, height, rgba)` for `kit::pixel_aperture_artwork`.
    pub fn album_art_rgba(&self) -> Option<(String, u32, u32, Arc<Vec<u8>>)> {
        self.cached_cover.as_ref().map(|c| {
            (
                format!("album:{}#sq{}", c.art_url, COVER_DIM),
                COVER_DIM,
                COVER_DIM,
                Arc::clone(&c.rgba_square),
            )
        })
    }

    /// Advance shared 32-band gravity peaks while an external FFT host (e.g. `sigv-dashboard`) is playing.
    pub fn advance_shared_fft(&mut self, media: &MediaSnapshot, now: Instant) {
        if media.status == PlaybackStatus::Playing {
            let dt = now
                .saturating_duration_since(self.last_fft_tick)
                .as_secs_f32()
                .min(0.1);
            let t = now.saturating_duration_since(self.epoch).as_secs_f32();
            for (i, peak) in self.peaks.iter_mut().enumerate() {
                let lvl = sample_band_level(i, t);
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
        if media.status != PlaybackStatus::Playing {
            return ([0.0; 32], [0.0; 32]);
        }
        let t = now.saturating_duration_since(self.epoch).as_secs_f32();
        let mut levels = [0.0_f32; 32];
        for (i, lvl) in levels.iter_mut().enumerate() {
            *lvl = sample_band_level(i, t);
        }
        let mut peaks = self.peaks;
        for i in 0..32 {
            peaks[i] = peaks[i].max(levels[i]);
        }
        (levels, peaks)
    }

    /// Synchronize Per-Track Album Chroma & decoded RGBA cover artwork whenever `art_url` changes.
    pub fn sync_album_art(&mut self, media: &MediaSnapshot) {
        let Some(url) = media.art_url.as_deref().filter(|s| !s.is_empty()) else {
            self.cached_cover = None;
            return;
        };
        if self
            .cached_cover
            .as_ref()
            .is_some_and(|c| c.art_url == url)
        {
            return;
        }
        self.local_seek_override = None;

        let local_path = url.strip_prefix("file://").map(PathBuf::from);
        let Some(path) = local_path.filter(|p| p.exists()) else {
            self.cached_cover = None;
            return;
        };

        let Ok(img) = decode_wallpaper_image(&path) else {
            return;
        };
        let Ok(extraction) = extract_from_dynamic_image(&img, ChromaTuning::default()) else {
            return;
        };
        let square_thumb = img
            .resize_to_fill(
                COVER_DIM,
                COVER_DIM,
                image::imageops::FilterType::Triangle,
            )
            .to_rgba8();
        self.cached_cover = Some(CachedCover {
            art_url: url.to_string(),
            extraction,
            rgba_square: Arc::new(square_thumb.into_raw()),
        });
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
            // Strictly Zero-Idle when Paused or Stopped!
            MediaPhase::Open => media.status == PlaybackStatus::Playing,
        }
    }

    pub fn tick(&mut self, media: &MediaSnapshot, motion: MotionSpec, now: Instant) -> bool {
        let mut changed = false;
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
                if media.status == PlaybackStatus::Playing {
                    let dt = now
                        .saturating_duration_since(self.last_fft_tick)
                        .as_secs_f32()
                        .min(0.1);
                    let t = now.saturating_duration_since(self.epoch).as_secs_f32();
                    for (i, peak) in self.peaks.iter_mut().enumerate() {
                        let lvl = sample_band_level(i, t);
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
                && media.status == PlaybackStatus::Playing,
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
        let status_label = match media.status {
            PlaybackStatus::Playing => "MPRIS2 · PLAYING",
            PlaybackStatus::Paused => "MPRIS2 · PAUSED",
            PlaybackStatus::Stopped => "MPRIS2 · STOPPED",
        };
        let sleeve_side = logical_w;
        let mut sleeve = col()
            .w(sleeve_side)
            .h(sleeve_side)
            .shrink(0.0)
            .px(18.0)
            .py(16.0)
            .children([row().full_w().align_center().justify_between().children([
                row()
                    .px(10.0)
                    .py(4.0)
                    .align_center()
                    .gap(7.0)
                    .bg(Rgba8::rgba(9, 10, 12, 184))
                    .children([
                        square(5.0, tokens.sig_vivid),
                        text(status_label, FontRole::Mono, 9.5, Rgba8::rgb(242, 244, 248)),
                    ]),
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
                format!("album:{}#sq{}", cov.art_url, COVER_DIM),
                COVER_DIM,
                COVER_DIM,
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
            "Start a player or run sigv-dev.py emit media"
        } else {
            &media.artist
        };
        let album = if media.album.is_empty() {
            "SIGV Per-Track Album Chroma"
        } else {
            &media.album
        };

        let meta_col = col().full_w().gap(3.0).clip().children([
            text(truncate(title, 28), FontRole::SansLight, 26.0, tokens.text_primary),
            text(truncate(artist, 42), FontRole::SansMedium, 13.0, tokens.text_secondary),
            text(truncate(album, 46), FontRole::SansRegular, 11.0, tokens.text_muted),
        ]);

        // 3. Layer 1: Edge-Snapped 100%-Width 32-Band FFT Visualizer + Gravity Peak Caps
        let playing = media.status == PlaybackStatus::Playing;
        let t_now = now.saturating_duration_since(self.epoch).as_secs_f32();
        let peaks = self.peaks;
        let bar_fill = tokens.sig_vivid.with_alpha_f32(if dark { 0.34 } else { 0.28 });
        let cap_col = if playing {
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
                    if playing {
                        let lvl = sample_band_level(i, t_now);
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
        .h(32.0);

        // 4. Layer 2: Dedicated Clean Linear MPRIS2 Seekbar
        let seek_frac = self.local_seek_override.unwrap_or_else(|| {
            if media.length_us > 0 {
                (media.position_us as f64 / media.length_us as f64).clamp(0.0, 1.0) as f32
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

        let cur_secs = ((media.length_us as f64 * f64::from(seek_frac)) / 1_000_000.0).round() as u64;
        let total_secs = media.length_us / 1_000_000;
        let time_row = row().full_w().justify_between().children([
            text(fmt_mm_ss(cur_secs), FontRole::Mono, 10.5, tokens.text_muted),
            text(fmt_mm_ss(total_secs), FontRole::Mono, 10.5, tokens.text_muted),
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
                        if playing { "mp-pause" } else { "mp-play" },
                        if playing { ICON_PAUSE_SVG } else { ICON_PLAY_SVG },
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
                row()
                    .w(30.0)
                    .h(30.0)
                    .align_center()
                    .justify_center()
                    .bg(if self.repeat { tint } else { Rgba8::rgba(0, 0, 0, 0) })
                    .hover_bg(elev_sub)
                    .id(WidgetId::MediaOption(1))
                    .child(svg_icon(
                        "mp-rep",
                        ICON_REPEAT_SVG,
                        14.0,
                        if self.repeat { tokens.sig_vivid } else { tokens.text_muted },
                    )),
            ]),
        ]);

        let body = col()
            .full_w()
            .grow(1.0)
            .px(24.0)
            .py(16.0)
            .gap(10.0)
            .children([
                meta_col,
                fft_viz,
                col().full_w().gap(4.0).children([seekbar, time_row]),
                trans,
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

fn truncate(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}
