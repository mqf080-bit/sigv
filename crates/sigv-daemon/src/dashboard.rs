//! `sigv-dashboard` — Spatial 12-Column Asymmetric Swiss Dashboard (`SURFACES_V2.md §4`).
//!
//! Invoked via `Mod+A` / `Mod+G` (`sigv toggle dashboard`):
//! - Full-viewport `OverlayLayer::Overlay` (`exclusive_zone = -1`, `keyboard_exclusive = true`)
//!   with calm translucent veil (`0.52` Dark / `0.62` Light) in both Blur and Matte modes
//!   (keeping the 5 module cards 100% opaque Matte in Matte mode)
//! - Strict 90% Deterministic 12-Column Swiss Order (`5 + 7` top row, `4 + 4 + 4` bottom row):
//!   0. Editorial Hero Header (`col-5`, user `display_font` default `01 · Editorial Serif`)
//!   1. Featured Media Stage (`col-7`, independent Per-Track Album Chroma, `kit::pixel_aperture_artwork`,
//!      32-band Zero-Idle logarithmic FFT flattened immediately on Pause/Unmap, `Concept 03` transport)
//!   2. System Telemetry Pulse (`col-4`, `16x16` dot-grid 24-bar CPU sparkline + 24-cell 3-state Memory matrix)
//!   3. Weather & Today's Agenda (`col-4`, live `inbox.weather` + 8-step hourly bars + 3 `.ics` rows + `Open Calendar ->`)
//!   4. Workspaces & Utility Nodes (`col-4`, 2x2 live Niri workspace jump cards + 4x1 quick toggles + status notes)
//! - 10% Poetic Rupture: perimeter `▪ ▪ ■` & Morse ticks, `4x4px` corner micro-ticks, `+` crosshairs,
//!   and faint `1px` orthogonal gutter connectors illuminating in `--v` on module hover.

use std::sync::Arc;
use std::time::Instant;

use chrono::{Datelike, Local, Timelike};
use sigv_chroma::{PolarityTokens, Rgba8};
use sigv_config::{BarForm, Material, Polarity, SigvConfig};
use sigv_ipc::CompositorSnapshot;
use sigv_motion::MotionSpec;
use sigv_render::atlas::{DisplayFontPreset, FontRole};
use sigv_render::kit::{
    apply_surface_chrome, crosshair_7px, morse_ticks, pixel_aperture_artwork, push_dot_grid_16,
    reg_triad,
};
use sigv_render::layout::{
    Element, PaintCmd, WidgetId, canvas, col, row, spacer, square, text, text_lh,
};
use sigv_render::tokens::{V2Metrics, V2Tokens};
use sigv_render::wayland::{
    CurtainEdge, LogicalMotionTransform, OverlayAnchor, OverlayLayer, OverlaySpec, ShellKeyEvent,
};
use sigv_render::{PhysicalRect, SurfaceId, snap_hairline_px};
use sigv_sys::proc_metrics::TelemetrySnapshot;
use sigv_sys::SystemSnapshot;

use crate::inbox::{AgendaEvent, WeatherData};
use crate::weather_icons;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DashPhase {
    Closed,
    Entering,
    Open,
    Exiting,
}

/// Live snapshot bundle passed to `DashboardController::build_element`.
pub struct DashboardContext<'a> {
    pub config: &'a SigvConfig,
    pub tokens: &'a PolarityTokens,
    pub album_tokens: &'a PolarityTokens,
    pub album_art: Option<(String, u32, u32, Arc<Vec<u8>>)>,
    pub fft_levels: [f32; 32],
    pub fft_peaks: [f32; 32],
    pub seek_frac: f32,
    pub comp: &'a CompositorSnapshot,
    pub sys: &'a SystemSnapshot,
    pub telemetry: &'a TelemetrySnapshot,
    pub weather: WeatherData,
    pub agenda: &'a [AgendaEvent],
    pub dnd_enabled: bool,
    pub performance_mode: bool,
    pub unread_count: usize,
}

/// Stateful controller for the full-viewport `sigv-dashboard` overlay.
#[derive(Debug)]
pub struct DashboardController {
    phase: DashPhase,
    phase_started: Instant,
    hovered_module: Option<u8>,
}

impl Default for DashboardController {
    fn default() -> Self {
        Self {
            phase: DashPhase::Closed,
            phase_started: Instant::now(),
            hovered_module: None,
        }
    }
}

impl DashboardController {
    pub fn is_mapped(&self) -> bool {
        self.phase != DashPhase::Closed
    }

    pub fn is_open_or_entering(&self) -> bool {
        matches!(self.phase, DashPhase::Open | DashPhase::Entering)
    }

    pub fn is_open(&self) -> bool {
        self.phase == DashPhase::Open
    }

    pub fn toggle(&mut self, motion: MotionSpec, now: Instant) {
        if self.is_open_or_entering() {
            self.close(motion, now);
        } else {
            self.open(motion, now);
        }
    }

    pub fn open(&mut self, motion: MotionSpec, now: Instant) {
        self.hovered_module = None;
        self.phase = if motion.enter_ms == 0 {
            DashPhase::Open
        } else {
            DashPhase::Entering
        };
        self.phase_started = now;
    }

    pub fn close(&mut self, motion: MotionSpec, now: Instant) {
        if self.phase == DashPhase::Closed {
            return;
        }
        self.hovered_module = None;
        self.phase = if motion.exit_ms == 0 {
            DashPhase::Closed
        } else {
            DashPhase::Exiting
        };
        self.phase_started = now;
    }

    /// Map any hovered widget inside `sigv-dashboard` back to its parent module index `0..=4`.
    pub fn module_for_widget(widget: Option<&WidgetId>) -> Option<u8> {
        match widget {
            Some(WidgetId::DashboardModule(m)) => Some(*m),
            Some(WidgetId::MediaTransport(_)) | Some(WidgetId::MediaSeek) => Some(1),
            Some(WidgetId::DashboardOpenCalendar) => Some(3),
            Some(WidgetId::DashboardWorkspace(_)) | Some(WidgetId::DashboardToggle(_)) => Some(4),
            _ => None,
        }
    }

    pub fn set_hovered_widget(&mut self, widget: Option<&WidgetId>) -> bool {
        let next = Self::module_for_widget(widget);
        if next != self.hovered_module {
            self.hovered_module = next;
            true
        } else {
            false
        }
    }

    #[cfg(test)]
    pub fn set_hovered_module(&mut self, module: Option<u8>) {
        self.hovered_module = module;
    }

    pub fn is_animating(&self, media_playing: bool, motion: MotionSpec, now: Instant) -> bool {
        match self.phase {
            DashPhase::Closed => false,
            DashPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            DashPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            // Strictly Zero-Idle at rest: animate ONLY when live audio FFT is playing.
            DashPhase::Open => media_playing,
        }
    }

    pub fn tick(&mut self, motion: MotionSpec, now: Instant) -> bool {
        match self.phase {
            DashPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = DashPhase::Open;
                    return true;
                }
            }
            DashPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = DashPhase::Closed;
                    self.hovered_module = None;
                    return true;
                }
            }
            _ => {}
        }
        false
    }

    /// Handle keyboard shortcuts while `sigv-dashboard` has exclusive Wayland focus.
    /// Returns `(needs_redraw, toggle_play_pause)`.
    pub fn on_key(&mut self, event: ShellKeyEvent, motion: MotionSpec, now: Instant) -> (bool, bool) {
        if !self.is_open_or_entering() {
            return (false, false);
        }
        const KEY_ESC: u32 = 0xff1b;
        const KEY_SPACE: u32 = 0x0020;
        match event.keysym.raw() {
            KEY_ESC => {
                self.close(motion, now);
                (true, false)
            }
            KEY_SPACE => (true, true),
            _ => (false, false),
        }
    }

    pub fn overlay_spec(
        &self,
        config: &SigvConfig,
        media_playing: bool,
        motion: MotionSpec,
        now: Instant,
    ) -> Option<OverlaySpec> {
        if self.phase == DashPhase::Closed {
            return None;
        }

        let progress = match self.phase {
            DashPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if dur <= 0.0 {
                    1.0
                } else {
                    let t = (now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0
                        / dur)
                        .clamp(0.0, 1.0);
                    motion.enter_curve.sample(t)
                }
            }
            DashPhase::Open => 1.0,
            DashPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                if dur <= 0.0 {
                    0.0
                } else {
                    let t = (now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0
                        / dur)
                        .clamp(0.0, 1.0);
                    1.0 - motion.exit_curve.sample(t)
                }
            }
            DashPhase::Closed => 0.0,
        };

        let shift_px = motion.shift_px.min(14.0);
        Some(OverlaySpec {
            id: SurfaceId::Dashboard,
            layer: OverlayLayer::Overlay,
            anchor: OverlayAnchor::FullScreen,
            margin: (0, 0, 0, 0),
            width: 0,
            height: 0,
            keyboard_exclusive: self.is_open_or_entering(),
            blur_enabled: config.theme.material == Material::Blur,
            // Empty `blur_rects` delegates automatically to the 5 `.surface_region()` module cards.
            blur_rects: Vec::new(),
            input_rects: Vec::new(),
            animating: self.is_animating(media_playing, motion, now),
            relayout_while_animating: self.phase == DashPhase::Open && media_playing,
            transform: LogicalMotionTransform {
                offset_x: 0.0,
                offset_y: shift_px * (1.0 - progress),
                curtain_edge: CurtainEdge::None,
                clip_open: 1.0,
                opacity: progress,
            },
            ime_cursor_rect: None,
        })
    }

    pub fn build_element(
        &self,
        ctx: &DashboardContext<'_>,
        logical_w: f32,
        logical_h: f32,
    ) -> Element {
        let v2 = V2Tokens::from_polarity(
            ctx.tokens,
            ctx.config.theme.polarity,
            ctx.config.theme.material,
            ctx.config.theme.grain_opacity,
        );
        let alb_v2 = V2Tokens::from_polarity(
            ctx.album_tokens,
            ctx.config.theme.polarity,
            ctx.config.theme.material,
            ctx.config.theme.grain_opacity,
        );

        let compact = logical_w <= 1360.0 || logical_h <= 840.0;
        let outer_x = if compact { 20.0 } else { 28.0 };
        let outer_y = if compact { 16.0 } else { 22.0 };
        let gap = if compact { 12.0 } else { 16.0 };
        let mod_px = if compact { 16.0 } else { 20.0 };
        let mod_py = if compact { 14.0 } else { 18.0 };

        let grid_w = (logical_w - outer_x * 2.0).clamp(720.0, 1480.0).floor();
        let col_unit = (grid_w - 11.0 * gap) / 12.0;
        let w_hero = (col_unit * 5.0 + gap * 4.0).round();
        let w_media = (grid_w - gap - w_hero).max(320.0);
        let w_col4_a = (col_unit * 4.0 + gap * 3.0).round();
        let w_col4_b = (col_unit * 4.0 + gap * 3.0).round();
        let w_col4_c = (grid_w - 2.0 * gap - w_col4_a - w_col4_b).max(200.0);

        let max_grid_h = (logical_h - outer_y * 2.0 - 78.0).max(420.0);
        let target_row_h: f32 = if compact { 268.0 } else { 300.0 };
        let row1_h = target_row_h.min(((max_grid_h - gap) * 0.50).floor());
        let row2_h = target_row_h.min((max_grid_h - gap - row1_h).floor());

        // Calm translucent veil so the desktop breathes behind the 5 Swiss-grid cards in both
        // Blur and Matte modes (the cards themselves remain 100% opaque Matte when blur is off).
        let alpha = if v2.dark { 0.52 } else { 0.62 };
        let veil_bg = v2.surface_base_solid.with_alpha_f32(alpha);

        // Top Perimeter Registration Frame
        let top_perim = row()
            .w(grid_w)
            .h(22.0)
            .shrink(0.0)
            .align_center()
            .children([
                row().align_center().gap(9.0).shrink(0.0).children([
                    reg_triad(v2.sig_vivid),
                    text("SIGV // DASHBOARD", FontRole::Mono, 10.0, v2.text_muted).shrink(0.0),
                ]),
                spacer(),
                morse_ticks(v2.sig_vivid),
                spacer(),
                text("ESC CLOSE", FontRole::Mono, 9.5, v2.text_muted).shrink(0.0),
            ]);

        // Quiet Bottom Registration Marks
        let bot_perim = row()
            .w(grid_w)
            .h(14.0)
            .shrink(0.0)
            .align_center()
            .justify_center()
            .child(morse_ticks(v2.sig_vivid));

        // Build all 5 deterministic Swiss grid modules
        let mod_hero = self.build_hero_module(ctx, &v2, w_hero, row1_h, mod_px, mod_py, compact);
        let mod_media =
            self.build_media_module(ctx, &v2, &alb_v2, w_media, row1_h, mod_px, mod_py, compact);
        let mod_telem =
            self.build_telemetry_module(ctx, &v2, w_col4_a, row2_h, mod_px, mod_py, compact);
        let mod_agenda =
            self.build_agenda_module(ctx, &v2, w_col4_b, row2_h, mod_px, mod_py, compact);
        let mod_util =
            self.build_util_module(ctx, &v2, w_col4_c, row2_h, mod_px, mod_py, compact);

        let row_top = row()
            .w(grid_w)
            .h(row1_h)
            .gap(gap)
            .shrink(0.0)
            .children([mod_hero, mod_media]);

        let row_bot = row()
            .w(grid_w)
            .h(row2_h)
            .gap(gap)
            .shrink(0.0)
            .children([mod_telem, mod_agenda, mod_util]);

        // 10% Poetic Rupture: 1px orthogonal gutter connectors illuminating in `--v` on hover
        let hov = self.hovered_module;
        let idle_line_col = v2.border_hairline.with_alpha_f32(0.80);
        let lit_line_col = v2.sig_vivid;
        let grid_shell = col()
            .w(grid_w)
            .gap(gap)
            .shrink(0.0)
            .bg_canvas(Arc::new(move |rect, scale, cmds| {
                let t_idle = snap_hairline_px(1.0, scale);
                let t_lit = snap_hairline_px(2.0, scale);

                let draw_h_link = |cmds: &mut Vec<PaintCmd>,
                                   x0_l: f32,
                                   x1_l: f32,
                                   y_l: f32,
                                   lit: bool| {
                    let px0 = ((rect.x + x0_l) * scale).round() as i32;
                    let px1 = ((rect.x + x1_l) * scale).round() as i32;
                    let th = if lit { t_lit } else { t_idle };
                    let py = ((rect.y + y_l) * scale).round() as i32 - th / 2;
                    if px1 > px0 {
                        cmds.push(PaintCmd::SolidQuad {
                            rect: PhysicalRect {
                                x: px0,
                                y: py,
                                w: px1 - px0,
                                h: th,
                            },
                            color: if lit { lit_line_col } else { idle_line_col },
                        });
                    }
                };

                let draw_v_link = |cmds: &mut Vec<PaintCmd>,
                                   x_l: f32,
                                   y0_l: f32,
                                   y1_l: f32,
                                   lit: bool| {
                    let py0 = ((rect.y + y0_l) * scale).round() as i32;
                    let py1 = ((rect.y + y1_l) * scale).round() as i32;
                    let tw = if lit { t_lit } else { t_idle };
                    let px = ((rect.x + x_l) * scale).round() as i32 - tw / 2;
                    if py1 > py0 {
                        cmds.push(PaintCmd::SolidQuad {
                            rect: PhysicalRect {
                                x: px,
                                y: py0,
                                w: tw,
                                h: py1 - py0,
                            },
                            color: if lit { lit_line_col } else { idle_line_col },
                        });
                    }
                };

                let is_lit = |a: u8, b: u8| hov == Some(a) || hov == Some(b);

                // Horizontal link: Hero (0) <-> Media (1)
                draw_h_link(cmds, w_hero, w_hero + gap, row1_h * 0.50, is_lit(0, 1));
                // Vertical links across row gutter
                draw_v_link(cmds, w_col4_a * 0.50, row1_h, row1_h + gap, is_lit(0, 2));
                draw_v_link(
                    cmds,
                    w_col4_a + gap + w_col4_b * 0.50,
                    row1_h,
                    row1_h + gap,
                    is_lit(1, 3),
                );
                draw_v_link(
                    cmds,
                    w_col4_a + gap + w_col4_b + gap + w_col4_c * 0.50,
                    row1_h,
                    row1_h + gap,
                    is_lit(1, 4),
                );
                // Horizontal links in Row 2: Telemetry (2) <-> Agenda (3) <-> Workspaces (4)
                let row2_mid_y = row1_h + gap + row2_h * 0.50;
                draw_h_link(cmds, w_col4_a, w_col4_a + gap, row2_mid_y, is_lit(2, 3));
                draw_h_link(
                    cmds,
                    w_col4_a + gap + w_col4_b,
                    w_col4_a + gap + w_col4_b + gap,
                    row2_mid_y,
                    is_lit(3, 4),
                );
            }))
            .children([row_top, row_bot]);

        let canvas_stack = col()
            .w(grid_w)
            .gap(gap)
            .shrink(0.0)
            .children([top_perim, grid_shell, bot_perim]);

        // Full-viewport backdrop container (`DashboardDismiss` catches clicks outside module cards)
        col()
            .w(logical_w)
            .h(logical_h)
            .px(outer_x)
            .py(outer_y)
            .align_center()
            .justify_center()
            .bg(veil_bg)
            .id(WidgetId::DashboardDismiss)
            .child(canvas_stack)
    }

    fn module_chrome(
        &self,
        module_idx: u8,
        el: Element,
        v2: &V2Tokens,
        outline_1px: bool,
    ) -> Element {
        let mut tokens = *v2;
        if self.hovered_module == Some(module_idx) {
            tokens.outline = v2.v_48;
        }
        apply_surface_chrome(
            el.surface_region().id(WidgetId::DashboardModule(module_idx)),
            &tokens,
            V2Metrics::CORNER_TICK_PX,
            outline_1px || self.hovered_module == Some(module_idx),
        )
    }

    fn module_header(&self, title: &str, right: &str, accent: Rgba8, v2: &V2Tokens) -> Element {
        row()
            .full_w()
            .pb(8.0)
            .shrink(0.0)
            .align_center()
            .border_bottom(1.0, v2.hair_soft)
            .children([
                row().align_center().gap(7.0).shrink(0.0).children([
                    square(4.0, accent),
                    text(title, FontRole::Mono, 10.0, v2.text_secondary).shrink(0.0),
                ]),
                spacer(),
                text(right, FontRole::Mono, 9.5, v2.text_muted).shrink(0.0),
            ])
    }

    /* ------------------------------------------------------------ Module 0: Editorial Hero Header */

    #[allow(clippy::too_many_arguments)]
    fn build_hero_module(
        &self,
        ctx: &DashboardContext<'_>,
        v2: &V2Tokens,
        w: f32,
        h: f32,
        px: f32,
        py: f32,
        compact: bool,
    ) -> Element {
        let now_local = Local::now();
        let weekday = now_local.format("%A").to_string().to_uppercase();
        let iso_week = now_local.iso_week().week();
        let year = now_local.year();
        let kicker = format!("{weekday} · WEEK {iso_week:02} · {year}");
        let clock_str = now_local.format("%H:%M").to_string();
        let day_str = now_local.format("%d %B").to_string();

        let display_role = DisplayFontPreset::parse_id(&ctx.config.theme.display_font).font_role();
        let clock_sz = if compact { 68.0 } else { 84.0 };
        let day_sz = if compact { 23.0 } else { 26.0 };

        let top_row = row().full_w().align_center().children([
            text(kicker, FontRole::Mono, 10.0, v2.text_muted).shrink(0.0),
            spacer(),
            crosshair_7px(v2.sig_vivid.with_alpha_f32(0.65)),
        ]);

        let center_copy = col().full_w().gap(6.0).children([
            top_row,
            text_lh(clock_str, display_role, clock_sz, clock_sz * 0.94, v2.text_primary)
                .shrink(0.0),
            text_lh(day_str, display_role, day_sz, day_sz * 1.10, v2.sig_vivid).shrink(0.0),
        ]);

        let session_footer = format_hero_session_line();
        let footer_bar = row()
            .full_w()
            .pt(12.0)
            .border_top(1.0, v2.hair_soft)
            .align_center()
            .children([
                text(
                    truncate_chars(&session_footer, if compact { 30 } else { 38 }),
                    FontRole::Mono,
                    9.5,
                    v2.text_secondary,
                )
                .shrink(0.0),
                spacer(),
                square(4.0, v2.sig_vivid),
            ]);

        let card = col()
            .w(w)
            .h(h)
            .px(px)
            .py(py)
            .shrink(0.0)
            .justify_between()
            .children([center_copy, footer_bar]);

        self.module_chrome(0, card, v2, ctx.config.theme.outline_1px)
    }

    /* ------------------------------------------------------------ Module 1: Featured Media Stage */

    #[allow(clippy::too_many_arguments)]
    fn build_media_module(
        &self,
        ctx: &DashboardContext<'_>,
        v2: &V2Tokens,
        alb_v2: &V2Tokens,
        w: f32,
        h: f32,
        px: f32,
        py: f32,
        compact: bool,
    ) -> Element {
        let media = &ctx.sys.media;
        let is_playing = media.is_actively_playing();
        let art_size = if compact { 134.0 } else { 158.0 };
        let body_gap = if compact { 14.0 } else { 20.0 };
        let right_w = (w - px * 2.0 - art_size - body_gap).max(160.0);
        let title_sz = if compact { 20.0 } else { 23.0 };
        let sub_sz = 10.0;
        let text_max_px = (right_w - 6.0).max(100.0);

        let title_str = if media.title.is_empty() {
            "No Active Player".to_string()
        } else {
            truncate_to_px(&media.title, title_sz, text_max_px)
        };
        let sub_str = if media.artist.is_empty() && media.album.is_empty() {
            "MPRIS2 · No Track".to_string()
        } else if media.album.is_empty() {
            truncate_to_px(&media.artist, sub_sz, text_max_px)
        } else {
            truncate_to_px(
                &format!("{} · {}", media.artist, media.album),
                sub_sz,
                text_max_px,
            )
        };

        let head = self.module_header(
            "NOW PLAYING",
            if is_playing {
                "PLAYING"
            } else if media.title.is_empty() {
                "IDLE"
            } else {
                "PAUSED"
            },
            alb_v2.sig_vivid,
            v2,
        );

        let artwork = match &ctx.album_art {
            Some((key, img_w, img_h, rgba)) => pixel_aperture_artwork(
                key.clone(),
                *img_w,
                *img_h,
                Some(Arc::clone(rgba)),
                art_size,
                alb_v2.sig_vivid,
                alb_v2.sig_soft,
                true,
            ),
            None => pixel_aperture_artwork(
                "dash-album-empty",
                1,
                1,
                None,
                art_size,
                alb_v2.sig_vivid,
                alb_v2.sig_soft,
                true,
            ),
        };

        // 32-Band 0px Logarithmic FFT with 2px solid peak caps (flattens to 2px static floor on Pause)
        let levels = ctx.fft_levels;
        let peaks = ctx.fft_peaks;
        let alb_vivid = alb_v2.sig_vivid;
        let fft_bar_fill = alb_vivid.with_alpha_f32(0.36);
        let fft_idle_bar = v2.border_hairline;
        let fft_idle_cap = v2.text_muted.with_alpha_f32(0.45);

        let fft_box = row()
            .full_w()
            .h(if compact { 42.0 } else { 48.0 })
            .shrink(0.0)
            .bg(v2.zone_deep)
            .border_all(1.0, v2.hair_soft)
            .child(
                canvas(Arc::new(move |rect, scale, cmds| {
                    let pad_x = 6.0_f32;
                    let pad_top = 4.0_f32;
                    let inner_x = rect.x + pad_x;
                    let inner_y = rect.y + pad_top;
                    let inner_w = (rect.w - pad_x * 2.0).max(32.0);
                    let inner_h = (rect.h - pad_top).max(6.0);
                    let gap_l = 2.0_f32;
                    let slot = (inner_w + gap_l) / 32.0;
                    let bar_w_l = (slot - gap_l).max(1.0);
                    let cap_h = snap_hairline_px(2.0, scale);
                    let bottom_y = ((inner_y + inner_h) * scale).round() as i32;

                    for i in 0..32 {
                        let bx0 = ((inner_x + i as f32 * slot) * scale).round() as i32;
                        let bx1 = ((inner_x + i as f32 * slot + bar_w_l) * scale).round() as i32;
                        let bw = (bx1 - bx0).max(1);
                        if !is_playing {
                            cmds.push(PaintCmd::SolidQuad {
                                rect: PhysicalRect {
                                    x: bx0,
                                    y: bottom_y - cap_h,
                                    w: bw,
                                    h: cap_h,
                                },
                                color: fft_idle_bar,
                            });
                            let top_t = snap_hairline_px(1.0, scale);
                            cmds.push(PaintCmd::SolidQuad {
                                rect: PhysicalRect {
                                    x: bx0,
                                    y: bottom_y - cap_h,
                                    w: bw,
                                    h: top_t,
                                },
                                color: fft_idle_cap,
                            });
                            continue;
                        }
                        let lvl = levels[i].clamp(0.08, 0.96);
                        let pk = peaks[i].clamp(lvl, 0.98);
                        let bh = ((inner_h * lvl) * scale).round().max(cap_h as f32) as i32;
                        cmds.push(PaintCmd::SolidQuad {
                            rect: PhysicalRect {
                                x: bx0,
                                y: bottom_y - bh,
                                w: bw,
                                h: bh,
                            },
                            color: fft_bar_fill,
                        });
                        let pk_h = ((inner_h * pk) * scale).round().max(cap_h as f32) as i32;
                        cmds.push(PaintCmd::SolidQuad {
                            rect: PhysicalRect {
                                x: bx0,
                                y: bottom_y - pk_h,
                                w: bw,
                                h: cap_h,
                            },
                            color: alb_vivid,
                        });
                    }
                }))
                .full_w()
                .full_h(),
            );

        // Draggable 2px Album Chroma progress rail
        let prog_frac = ctx.seek_frac.clamp(0.0, 1.0);
        let prog_track = v2.hair_soft;
        let seek_rail = row()
            .full_w()
            .h(12.0)
            .shrink(0.0)
            .align_center()
            .id(WidgetId::MediaSeek)
            .bg_canvas(Arc::new(move |rect, scale, cmds| {
                let phys = rect.snap_physical(scale);
                let track_h = snap_hairline_px(2.0, scale);
                let ty = phys.y + (phys.h - track_h) / 2;
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: phys.x,
                        y: ty,
                        w: phys.w,
                        h: track_h,
                    },
                    color: prog_track,
                });
                let fill_w = ((phys.w as f32) * prog_frac).round() as i32;
                if fill_w > 0 {
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: phys.x,
                            y: ty,
                            w: fill_w,
                            h: track_h,
                        },
                        color: alb_vivid,
                    });
                }
                let blade_w = snap_hairline_px(2.0, scale);
                let blade_h = snap_hairline_px(8.0, scale);
                let bx = (phys.x + fill_w - blade_w / 2)
                    .clamp(phys.x, phys.x + phys.w - blade_w);
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: bx,
                        y: phys.y + (phys.h - blade_h) / 2,
                        w: blade_w,
                        h: blade_h,
                    },
                    color: alb_vivid,
                });
            }));

        let cur_secs = ((media.length_us as f32 * prog_frac) / 1_000_000.0).round() as u64;
        let dur_secs = media.length_us / 1_000_000;
        let time_label = if dur_secs > 0 {
            format!("{} / {}", fmt_mm_ss(cur_secs), fmt_mm_ss(dur_secs))
        } else if media.position_us > 0 {
            format!("{} / --:--", fmt_mm_ss(media.position_us / 1_000_000))
        } else {
            "00:00 / 00:00".to_string()
        };

        let mk_transport = |label: &str, wid: WidgetId, primary: bool| {
            row()
                .h(28.0)
                .min_w(if primary { 58.0 } else { 44.0 })
                .px(10.0)
                .align_center()
                .justify_center()
                .shrink(0.0)
                .bg(if primary { alb_v2.sig_vivid } else { v2.zone_hi })
                .hover_bg(if primary { alb_v2.sig_vivid } else { v2.tint })
                .border_all(
                    1.0,
                    if primary {
                        alb_v2.sig_vivid
                    } else {
                        v2.border_hairline
                    },
                )
                .id(wid)
                .child(
                    text(
                        label,
                        FontRole::Mono,
                        10.0,
                        if primary {
                            alb_v2.on_vivid
                        } else {
                            v2.text_primary
                        },
                    )
                    .shrink(0.0),
                )
        };

        let foot_row = row().full_w().align_center().children([
            text(time_label, FontRole::Mono, 10.0, v2.text_muted).shrink(0.0),
            spacer(),
            row().align_center().gap(8.0).shrink(0.0).children([
                mk_transport("PREV", WidgetId::MediaTransport(0), false),
                mk_transport(
                    if is_playing { "PAUSE" } else { "PLAY" },
                    WidgetId::MediaTransport(1),
                    true,
                ),
                mk_transport("NEXT", WidgetId::MediaTransport(2), false),
            ]),
        ]);

        let right_col = col()
            .w(right_w)
            .min_w(0.0)
            .max_w(right_w)
            .grow(1.0)
            .shrink(1.0)
            .gap(if compact { 8.0 } else { 10.0 })
            .clip()
            .children([
                col()
                    .full_w()
                    .min_w(0.0)
                    .max_w(right_w)
                    .gap(2.0)
                    .clip()
                    .children([
                        text(title_str, FontRole::SansLight, title_sz, v2.text_primary)
                            .shrink(0.0),
                        text(sub_str, FontRole::Mono, sub_sz, v2.text_muted).shrink(0.0),
                    ]),
                fft_box,
                seek_rail,
                foot_row,
            ]);

        let body = row()
            .full_w()
            .min_w(0.0)
            .grow(1.0)
            .align_center()
            .gap(body_gap)
            .clip()
            .children([artwork, right_col]);

        let card = col()
            .w(w)
            .h(h)
            .px(px)
            .py(py)
            .gap(if compact { 10.0 } else { 12.0 })
            .shrink(0.0)
            .clip()
            .children([head, body]);

        // Use album_tokens border highlight on hover while preserving main surface material
        let mut chrome_v2 = *v2;
        chrome_v2.sig_vivid = alb_v2.sig_vivid;
        chrome_v2.v_48 = alb_v2.v_48;
        self.module_chrome(1, card, &chrome_v2, ctx.config.theme.outline_1px)
    }

    /* ------------------------------------------------------------ Module 2: System Telemetry Pulse */

    #[allow(clippy::too_many_arguments)]
    fn build_telemetry_module(
        &self,
        ctx: &DashboardContext<'_>,
        v2: &V2Tokens,
        w: f32,
        h: f32,
        px: f32,
        py: f32,
        compact: bool,
    ) -> Element {
        let head = self.module_header(
            "SYSTEM TELEMETRY",
            &format!("LOAD {:.2}", ctx.telemetry.load_avg_1m),
            v2.sig_vivid,
            v2,
        );

        let telem = ctx.telemetry;
        let cpu_pct = telem.cpu_pct.round().clamp(0.0, 100.0) as u32;
        let dot_col = v2.dot_grid;
        let spark_low = v2.text_muted.with_alpha_f32(0.45);
        let spark_mid = v2.sig_vivid.with_alpha_f32(0.88);
        let spark_hi = v2.sig_tertiary;
        let cpu_hist: Vec<f32> = if telem.cpu_history.len() == 24 {
            telem.cpu_history.clone()
        } else {
            let mut v = vec![0.0; 24];
            for (dst, src) in v.iter_mut().rev().zip(telem.cpu_history.iter().rev()) {
                *dst = *src;
            }
            v
        };

        let cpu_box = col()
            .full_w()
            .p(10.0)
            .gap(8.0)
            .shrink(0.0)
            .bg(v2.zone_deep)
            .border_all(1.0, v2.hair_soft)
            .bg_canvas(Arc::new(move |rect, scale, cmds| {
                push_dot_grid_16(cmds, rect, scale, dot_col);
            }))
            .children([
                row().full_w().align_end().children([
                    text_lh(format!("{cpu_pct}%"), FontRole::SansLight, 24.0, 24.0, v2.text_primary)
                        .shrink(0.0),
                    spacer(),
                    text("CPU · 24S", FontRole::Mono, 9.5, v2.text_muted).shrink(0.0),
                ]),
                canvas(Arc::new(move |rect, scale, cmds| {
                    let gap_l = 2.0_f32;
                    let slot = (rect.w + gap_l) / 24.0;
                    let bw_l = (slot - gap_l).max(1.0);
                    let bottom_y = ((rect.y + rect.h) * scale).round() as i32;
                    let min_h = snap_hairline_px(2.0, scale);
                    let scale_max = cpu_hist
                        .iter()
                        .copied()
                        .fold(50.0_f32, f32::max)
                        .clamp(50.0, 100.0);
                    for (i, &val) in cpu_hist.iter().enumerate() {
                        let norm = (val / scale_max).clamp(0.08, 1.0);
                        let bx0 = ((rect.x + i as f32 * slot) * scale).round() as i32;
                        let bx1 = ((rect.x + i as f32 * slot + bw_l) * scale).round() as i32;
                        let bh = ((rect.h * norm) * scale).round().max(min_h as f32) as i32;
                        let col = if val > 75.0 {
                            spark_hi
                        } else if val < 18.0 {
                            spark_low
                        } else {
                            spark_mid
                        };
                        cmds.push(PaintCmd::SolidQuad {
                            rect: PhysicalRect {
                                x: bx0,
                                y: bottom_y - bh,
                                w: (bx1 - bx0).max(1),
                                h: bh,
                            },
                            color: col,
                        });
                    }
                }))
                .full_w()
                .h(if compact { 32.0 } else { 38.0 })
                .shrink(0.0),
            ]);

        // 24-cell 3-state Memory matrix (used / page cache / free)
        let used_cells = ((telem.mem_used_pct / 100.0) * 24.0).round() as usize;
        let cache_cells = ((telem.mem_cached_pct / 100.0) * 24.0).round() as usize;
        let sec_col = v2.sig_secondary;
        let cache_col = v2.sig_secondary.with_alpha_f32(0.42);
        let free_col = v2.border_hairline.with_alpha_f32(0.45);
        let mem_pct = telem.mem_used_pct.round().clamp(0.0, 100.0) as u32;

        let mem_block = col().full_w().gap(6.0).shrink(0.0).children([
            row().full_w().align_center().children([
                text("MEMORY ALLOCATION", FontRole::Mono, 9.5, v2.text_secondary).shrink(0.0),
                spacer(),
                text(
                    format!(
                        "{:.1} / {:.1} GB ({}%)",
                        telem.mem_used_gb, telem.mem_total_gb, mem_pct
                    ),
                    FontRole::Mono,
                    9.5,
                    v2.text_muted,
                )
                .shrink(0.0),
            ]),
            canvas(Arc::new(move |rect, scale, cmds| {
                let gap_l = 2.0_f32;
                let slot = (rect.w + gap_l) / 24.0;
                let bw_l = (slot - gap_l).max(1.0);
                let bottom_y = ((rect.y + rect.h) * scale).round() as i32;
                for i in 0..24 {
                    let (h_l, col) = if i < used_cells {
                        (18.0_f32, sec_col)
                    } else if i < used_cells.saturating_add(cache_cells) {
                        (11.0_f32, cache_col)
                    } else {
                        (4.0_f32, free_col)
                    };
                    let bx0 = ((rect.x + i as f32 * slot) * scale).round() as i32;
                    let bx1 = ((rect.x + i as f32 * slot + bw_l) * scale).round() as i32;
                    let bh = (h_l * scale).round().max(1.0) as i32;
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: bx0,
                            y: bottom_y - bh,
                            w: (bx1 - bx0).max(1),
                            h: bh,
                        },
                        color: col,
                    });
                }
            }))
            .full_w()
            .h(18.0)
            .shrink(0.0),
        ]);

        let (bat_val, bat_sub) = format_battery_dashboard(&ctx.sys.battery);
        let bat_low = ctx.sys.battery.present
            && ctx.sys.battery.on_battery
            && !ctx.sys.battery.charging
            && ctx.sys.battery.percentage <= 20.0;
        let net_val = if ctx.sys.network.connected
            && ctx.sys.network.primary_type.contains("ethernet")
        {
            "Wired LAN".into()
        } else if ctx.sys.network.wifi_enabled && !ctx.sys.network.label.is_empty() {
            let ssid = ctx
                .sys
                .network
                .label
                .split(" · ")
                .next()
                .unwrap_or(&ctx.sys.network.label);
            truncate_chars(ssid, 12)
        } else if ctx.sys.network.wifi_enabled {
            "Wi-Fi On".into()
        } else {
            "Offline".into()
        };
        let cache_val = format!("{:.1} GB", telem.mem_cached_gb);

        let stat_cell = |k: &str, v: String, sub: Option<String>, sub_col: Rgba8| {
            let mut c = col().grow(1.0).basis(0.0).gap(2.0).clip().children([
                text(k, FontRole::Mono, 9.0, v2.text_muted).shrink(0.0),
                text(v, FontRole::Mono, 10.0, v2.text_primary).shrink(0.0),
            ]);
            if let Some(sub_txt) = sub {
                c = c.child(text(sub_txt, FontRole::Mono, 9.0, sub_col).shrink(0.0));
            }
            c
        };

        let bat_sub_col = if bat_low { v2.sig_tertiary } else { v2.text_muted };
        let footer_stats = row()
            .full_w()
            .pt(8.0)
            .border_top(1.0, v2.hair_soft)
            .gap(8.0)
            .shrink(0.0)
            .children([
                stat_cell("BATTERY", bat_val, bat_sub, bat_sub_col),
                stat_cell("NETWORK", net_val, None, v2.text_muted),
                stat_cell("PAGE CACHE", cache_val, None, v2.text_muted),
            ]);

        let card = col()
            .w(w)
            .h(h)
            .px(px)
            .py(py)
            .justify_between()
            .shrink(0.0)
            .children([head, cpu_box, mem_block, footer_stats]);

        self.module_chrome(2, card, v2, ctx.config.theme.outline_1px)
    }

    /* ------------------------------------------------------------ Module 3: Weather & Agenda */

    #[allow(clippy::too_many_arguments)]
    fn build_agenda_module(
        &self,
        ctx: &DashboardContext<'_>,
        v2: &V2Tokens,
        w: f32,
        h: f32,
        px: f32,
        py: f32,
        compact: bool,
    ) -> Element {
        let head = self.module_header("WEATHER & AGENDA", "", v2.sig_vivid, v2);

        let wx = &ctx.weather;
        let wx_now_min = Local::now().hour() * 60 + Local::now().minute();
        let wx_is_day = wx_now_min >= wx.sunrise_min && wx_now_min <= wx.sunset_min;
        let temp_str = format!("{}°C", wx.temp_c.round() as i32);
        let cond_str = format!(
            "{} · H {}° / L {}°",
            wx.cond.to_uppercase(),
            wx.high_c.round() as i32,
            wx.low_c.round() as i32
        );

        // Full 12-bucket 24-hour diurnal temperature profile (2h per bucket, matching sigv-inbox 1:1)
        let hourly: Vec<f32> = if wx.hourly_norm.len() >= 12 {
            wx.hourly_norm.iter().take(12).copied().collect()
        } else if !wx.hourly_norm.is_empty() {
            wx.hourly_norm.clone()
        } else {
            vec![0.22, 0.18, 0.16, 0.26, 0.44, 0.68, 0.86, 0.98, 0.82, 0.62, 0.42, 0.28]
        };
        let bar_count = hourly.len().max(1);
        let bar_norm_col = v2.border_hairline;
        let bar_now_col = v2.sig_vivid;
        let bar_warm_col = v2.sig_secondary;
        let now_slot = ((Local::now().hour() as usize * bar_count) / 24).min(bar_count - 1);

        let hourly_chart = canvas(Arc::new(move |rect, scale, cmds| {
            let gap_l = 3.0_f32;
            let slot = (rect.w + gap_l) / bar_count as f32;
            let bw_l = (slot - gap_l).max(2.0);
            let bottom_y = ((rect.y + rect.h) * scale).round() as i32;
            for (i, &val) in hourly.iter().enumerate() {
                let norm = val.clamp(0.16, 1.0);
                let bx0 = ((rect.x + i as f32 * slot) * scale).round() as i32;
                let bx1 = ((rect.x + i as f32 * slot + bw_l) * scale).round() as i32;
                let bh = ((rect.h * norm) * scale).round().max(2.0) as i32;
                let col = if i == now_slot {
                    bar_now_col
                } else if val >= 0.72 {
                    bar_warm_col
                } else {
                    bar_norm_col
                };
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: bx0,
                        y: bottom_y - bh,
                        w: (bx1 - bx0).max(1),
                        h: bh,
                    },
                    color: col,
                });
            }
        }))
        .w(if compact { 134.0 } else { 172.0 })
        .h(34.0)
        .shrink(0.0);

        let weather_row = row().full_w().align_center().gap(10.0).shrink(0.0).children([
            col().grow(1.0).gap(3.0).clip().children([
                row().align_center().gap(6.0).children([
                    weather_icons::element(&wx.cond, wx_is_day, 18.0, v2.sig_secondary),
                    text_lh(temp_str, FontRole::SansLight, 30.0, 30.0, v2.text_primary)
                        .shrink(0.0),
                ]),
                text(
                    truncate_chars(&cond_str, 24),
                    FontRole::Mono,
                    9.5,
                    v2.text_muted,
                )
                .shrink(0.0),
            ]),
            hourly_chart,
        ]);

        // 3 hairline .ics rows (highlight next upcoming event with 2px --v left Signal Blade).
        // Empty agenda stays honest: no fabricated demo events.
        let now_hhmm = Local::now().format("%H:%M").to_string();
        let items: &[AgendaEvent] = ctx.agenda;
        let next_idx = items
            .iter()
            .take(3)
            .position(|ev| ev.time >= now_hhmm)
            .unwrap_or_else(|| items.len().min(3).saturating_sub(1));

        let mut list = col()
            .full_w()
            .border_top(1.0, v2.hair_soft)
            .shrink(0.0);
        if items.is_empty() {
            list = list.child(
                row()
                    .full_w()
                    .h(if compact { 28.0 } else { 31.0 })
                    .pl(8.0)
                    .align_center()
                    .border_bottom(1.0, v2.hair_soft)
                    .child(text(
                        "NO EVENTS SCHEDULED",
                        FontRole::Mono,
                        10.0,
                        v2.text_muted,
                    )),
            );
        }
        for (idx, ev) in items.iter().take(3).enumerate() {
            let is_next = idx == next_idx;
            let tag = if is_next {
                "NEXT"
            } else if ev.time < now_hhmm {
                "DONE"
            } else {
                ".ICS"
            };
            let mut r = row()
                .full_w()
                .h(if compact { 28.0 } else { 31.0 })
                .pl(8.0)
                .align_center()
                .gap(8.0)
                .shrink(0.0)
                .border_bottom(1.0, v2.hair_soft)
                .children([
                    text(
                        &ev.time,
                        FontRole::Mono,
                        10.0,
                        if is_next { v2.sig_vivid } else { v2.text_muted },
                    )
                    .shrink(0.0),
                    row().grow(1.0).min_w(0.0).clip().child(
                        text(
                            truncate_to_px(
                                &ev.title,
                                11.5,
                                (w - px * 2.0 - 92.0).max(80.0),
                            ),
                            if is_next {
                                FontRole::SansMedium
                            } else {
                                FontRole::SansRegular
                            },
                            11.5,
                            v2.text_primary,
                        )
                        .shrink(0.0),
                    ),
                    text(
                        tag,
                        FontRole::Mono,
                        9.0,
                        if is_next { v2.sig_vivid } else { v2.text_muted },
                    )
                    .shrink(0.0),
                ]);
            if is_next {
                let blade_col = v2.sig_vivid;
                r = r.bg_canvas(Arc::new(move |rect, scale, cmds| {
                    let phys = rect.snap_physical(scale);
                    let bw = snap_hairline_px(2.0, scale);
                    let inset = (5.0 * scale).round() as i32;
                    let bh = (phys.h - inset * 2).max(2);
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: phys.x,
                            y: phys.y + inset,
                            w: bw,
                            h: bh,
                        },
                        color: blade_col,
                    });
                }));
            }
            list = list.child(r);
        }

        let now_dt = chrono::Local::now();
        let now_min = now_dt.hour() * 60 + now_dt.minute();
        let sr = wx.sunrise_min.min(1380);
        let ss = wx.sunset_min.max(sr + 60).min(1439);
        let is_day = now_min >= sr && now_min < ss;
        let solar_txt = if is_day {
            let daylight_min = ss.saturating_sub(sr);
            format!(
                "{} ↑ · SOLAR {}H {:02}M · ↓ {}",
                wx.sunrise,
                daylight_min / 60,
                daylight_min % 60,
                wx.sunset
            )
        } else {
            let night_min = (1440 - ss) + sr;
            format!(
                "↓ {} · NIGHT {}H {:02}M · {} ↑",
                wx.sunset,
                night_min / 60,
                night_min % 60,
                wx.sunrise
            )
        };

        let open_cal_btn = row()
            .h(24.0)
            .px(8.0)
            .align_center()
            .justify_center()
            .bg(v2.zone_hi)
            .hover_bg(v2.tint)
            .border_all(1.0, v2.border_hairline)
            .shrink(0.0)
            .id(WidgetId::DashboardOpenCalendar)
            .child(text("Open Calendar →", FontRole::Mono, 9.5, v2.text_primary).shrink(0.0));

        let foot = row().full_w().align_center().shrink(0.0).children([
            text(solar_txt, FontRole::Mono, 9.0, v2.text_muted).shrink(0.0),
            spacer(),
            open_cal_btn,
        ]);

        let card = col()
            .w(w)
            .h(h)
            .px(px)
            .py(py)
            .justify_between()
            .shrink(0.0)
            .children([head, weather_row, list, foot]);

        self.module_chrome(3, card, v2, ctx.config.theme.outline_1px)
    }

    /* ------------------------------------------------------------ Module 4: Workspaces & Utility */

    #[allow(clippy::too_many_arguments)]
    fn build_util_module(
        &self,
        ctx: &DashboardContext<'_>,
        v2: &V2Tokens,
        w: f32,
        h: f32,
        px: f32,
        py: f32,
        compact: bool,
    ) -> Element {
        let head = self.module_header("WORKSPACES", "NIRI", v2.sig_vivid, v2);

        // Select up to 4 priority workspaces on the focused output (focused + occupied, padded to 4)
        let focused_output = ctx
            .comp
            .workspaces
            .iter()
            .find(|w| w.is_focused)
            .map(|w| w.output.as_str());
        let scoped_ws: Vec<&sigv_ipc::WorkspaceInfo> = ctx
            .comp
            .workspaces
            .iter()
            .filter(|w| focused_output.is_none_or(|out| w.output == out))
            .collect();
        let mut ws_picks: Vec<(u8, bool, String)> = Vec::new();
        for ws in &scoped_ws {
            if ws.is_focused || ws.is_active || ws.window_count > 0 {
                let label = workspace_card_label(ws.idx, ws.name.as_deref(), &ctx.comp.windows);
                ws_picks.push((ws.idx, ws.is_focused || ws.is_active, label));
            }
            if ws_picks.len() >= 4 {
                break;
            }
        }
        for ws in &scoped_ws {
            if ws_picks.len() >= 4 {
                break;
            }
            if !ws_picks.iter().any(|(i, _, _)| *i == ws.idx) {
                let label = workspace_card_label(ws.idx, ws.name.as_deref(), &ctx.comp.windows);
                ws_picks.push((ws.idx, ws.is_focused || ws.is_active, label));
            }
        }
        while ws_picks.len() < 4 {
            let next_idx = (ws_picks.len() + 1) as u8;
            ws_picks.push((next_idx, false, "Empty".into()));
        }

        let ws_btn_text_max_px = ((w - px * 2.0 - 8.0) * 0.5 - 48.0).max(60.0);
        let mk_ws_btn = |idx: u8, active: bool, label: &str| {
            row()
                .grow(1.0)
                .basis(0.0)
                .min_w(0.0)
                .h(if compact { 34.0 } else { 38.0 })
                .px(10.0)
                .align_center()
                .gap(8.0)
                .clip()
                .bg(if active { v2.tint } else { v2.zone_hi })
                .hover_bg(v2.tint)
                .border_all(1.0, if active { v2.sig_vivid } else { v2.border_hairline })
                .id(WidgetId::DashboardWorkspace(idx))
                .children([
                    text(format!("{idx:02}"), FontRole::Mono, 10.5, v2.sig_vivid).shrink(0.0),
                    text(
                        truncate_to_px(label, 11.5, ws_btn_text_max_px),
                        FontRole::SansMedium,
                        11.5,
                        v2.text_primary,
                    )
                    .shrink(0.0),
                ])
        };

        let ws_grid = col().full_w().gap(8.0).shrink(0.0).children([
            row().full_w().gap(8.0).children([
                mk_ws_btn(ws_picks[0].0, ws_picks[0].1, &ws_picks[0].2),
                mk_ws_btn(ws_picks[1].0, ws_picks[1].1, &ws_picks[1].2),
            ]),
            row().full_w().gap(8.0).children([
                mk_ws_btn(ws_picks[2].0, ws_picks[2].1, &ws_picks[2].2),
                mk_ws_btn(ws_picks[3].0, ws_picks[3].1, &ws_picks[3].2),
            ]),
        ]);

        // 4x1 Quick Toggles (Wi-Fi / Light-Dark / DND / Perf-Bal)
        let toggle_defs: [(&str, bool, u8); 4] = [
            ("WI-FI", ctx.sys.network.wifi_enabled, 0),
            (
                if ctx.config.theme.polarity == Polarity::Light {
                    "LIGHT"
                } else {
                    "DARK"
                },
                ctx.config.theme.polarity == Polarity::Light,
                1,
            ),
            ("DND", ctx.dnd_enabled, 2),
            (
                if ctx.performance_mode { "PERF" } else { "BAL" },
                !ctx.performance_mode,
                3,
            ),
        ];

        let mut tog_row = row().full_w().gap(6.0).shrink(0.0);
        for (label, on, tid) in toggle_defs {
            tog_row = tog_row.child(
                row()
                    .grow(1.0)
                    .basis(0.0)
                    .h(28.0)
                    .align_center()
                    .justify_center()
                    .bg(if on { v2.tint } else { v2.zone_hi })
                    .hover_bg(v2.tint)
                    .border_all(1.0, if on { v2.sig_vivid } else { v2.border_hairline })
                    .id(WidgetId::DashboardToggle(tid))
                    .child(
                        text(
                            label,
                            FontRole::Mono,
                            9.5,
                            if on { v2.text_primary } else { v2.text_secondary },
                        )
                        .shrink(0.0),
                    ),
            );
        }

        // 2-line system status & scratch snapshot
        let bar_form_tag = match ctx.config.bar.form {
            BarForm::Rail => "RAIL A",
            BarForm::TriIsland => "TRI B",
        };
        let mat_tag = match ctx.config.theme.material {
            Material::Blur => "BLUR",
            Material::Matte => "MATTE",
        };
        let note_1 = format!(
            "BAR: {bar_form_tag} · {mat_tag} · GRAIN {:.1}%",
            ctx.config.theme.grain_opacity * 100.0
        );
        let note_2 = format!(
            "INBOX: {} UNREAD · {} WINDOWS LIVE",
            ctx.unread_count,
            ctx.comp.windows.len()
        );

        let notes = col()
            .full_w()
            .pt(8.0)
            .gap(5.0)
            .border_top(1.0, v2.hair_soft)
            .shrink(0.0)
            .clip()
            .children([
                row().align_center().gap(7.0).clip().children([
                    square(4.0, v2.sig_vivid),
                    text(
                        truncate_chars(&note_1, if compact { 34 } else { 42 }),
                        FontRole::Mono,
                        9.5,
                        v2.text_secondary,
                    )
                    .shrink(0.0),
                ]),
                row().align_center().gap(7.0).clip().children([
                    square(4.0, v2.sig_secondary),
                    text(
                        truncate_chars(&note_2, if compact { 34 } else { 42 }),
                        FontRole::Mono,
                        9.5,
                        v2.text_secondary,
                    )
                    .shrink(0.0),
                ]),
            ]);

        let card = col()
            .w(w)
            .h(h)
            .px(px)
            .py(py)
            .justify_between()
            .shrink(0.0)
            .children([head, ws_grid, tog_row, notes]);

        self.module_chrome(4, card, v2, ctx.config.theme.outline_1px)
    }
}

fn workspace_card_label(
    ws_idx: u8,
    ws_name: Option<&str>,
    windows: &[sigv_ipc::WindowInfo],
) -> String {
    if let Some(win) = windows.iter().find(|w| w.workspace_idx == Some(ws_idx)) {
        let app = win
            .app_id
            .rsplit('.')
            .next()
            .unwrap_or(&win.app_id)
            .trim();
        let cap_app = {
            let mut ch = app.chars();
            match ch.next() {
                Some(f) => format!("{}{}", f.to_uppercase(), ch.as_str()),
                None => String::new(),
            }
        };
        if !cap_app.is_empty() {
            return cap_app;
        }
        if !win.title.is_empty() {
            return win.title.clone();
        }
    }
    ws_name
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| "Empty".into())
}

fn fmt_mm_ss(total_secs: u64) -> String {
    format!("{:02}:{:02}", total_secs / 60, total_secs % 60)
}

fn format_eta_hm(secs: i64) -> Option<String> {
    if secs <= 0 {
        return None;
    }
    if secs < 60 {
        return Some("<1m".into());
    }
    let total_mins = (secs as u64 + 30) / 60;
    let hours = total_mins / 60;
    let mins = total_mins % 60;
    if hours > 0 && mins > 0 {
        Some(format!("{hours}h {mins:02}m"))
    } else if hours > 0 {
        Some(format!("{hours}h"))
    } else {
        Some(format!("{mins}m"))
    }
}

fn format_battery_dashboard(bat: &sigv_sys::BatterySnapshot) -> (String, Option<String>) {
    if !bat.present {
        return ("N/A".into(), None);
    }
    let pct = bat.percentage.round().clamp(0.0, 100.0) as u32;
    if bat.charging {
        let sub = if let Some(eta) = format_eta_hm(bat.time_to_full_secs) {
            format!("{eta} to full")
        } else if pct >= 99 {
            "Full".into()
        } else {
            "Estimating…".into()
        };
        (format!("{pct}% · CHG"), Some(sub))
    } else if !bat.on_battery {
        (format!("{pct}% · AC"), Some("Plugged in".into()))
    } else {
        let sub = if let Some(eta) = format_eta_hm(bat.time_to_empty_secs) {
            format!("{eta} left")
        } else {
            "Estimating…".into()
        };
        (format!("{pct}% · BAT"), Some(sub))
    }
}

fn format_hero_session_line() -> String {
    let uptime = std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|raw| raw.split_whitespace().next()?.parse::<f64>().ok())
        .map(|secs| {
            let total_mins = (secs.max(0.0) as u64) / 60;
            let days = total_mins / (24 * 60);
            let hours = (total_mins % (24 * 60)) / 60;
            let mins = total_mins % 60;
            if days > 0 {
                format!("UPTIME {days}D {hours:02}H")
            } else if hours > 0 {
                format!("UPTIME {hours}H {mins:02}M")
            } else {
                format!("UPTIME {mins}M")
            }
        });
    let host = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .ok()
        .map(|h| h.trim().to_ascii_uppercase())
        .filter(|h| !h.is_empty());

    match (uptime, host) {
        (Some(up), Some(h)) => format!("{up} · {h}"),
        (Some(up), None) => format!("{up} · NIRI WAYLAND"),
        (None, Some(h)) => format!("{h} · NIRI WAYLAND"),
        (None, None) => "NIRI WAYLAND".into(),
    }
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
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

fn truncate_to_px(s: &str, font_px: f32, max_px: f32) -> String {
    let ellipsis_px = font_px * 0.90;
    let budget = (max_px - ellipsis_px).max(font_px);
    let mut used = 0.0_f32;
    let mut out = String::new();
    for ch in s.chars() {
        let factor = if is_wide_glyph(ch) {
            1.08
        } else if matches!(
            ch,
            'i' | 'l' | 't' | 'f' | 'j' | 'I' | '1' | '.' | ',' | ':' | ';' | '\'' | '!' | ' ' | '·'
        ) {
            0.38
        } else if ch.is_ascii_uppercase() {
            0.70
        } else {
            0.58
        };
        let cw = font_px * factor;
        if used + cw > budget {
            let trimmed = out.trim_end();
            return format!("{trimmed}…");
        }
        used += cw;
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashboard_hover_maps_child_widgets_to_parent_modules() {
        assert_eq!(
            DashboardController::module_for_widget(Some(&WidgetId::MediaTransport(1))),
            Some(1)
        );
        assert_eq!(
            DashboardController::module_for_widget(Some(&WidgetId::DashboardOpenCalendar)),
            Some(3)
        );
        assert_eq!(
            DashboardController::module_for_widget(Some(&WidgetId::DashboardWorkspace(2))),
            Some(4)
        );
        assert_eq!(
            DashboardController::module_for_widget(Some(&WidgetId::DashboardDismiss)),
            None
        );
    }

    #[test]
    fn dashboard_overlay_spec_is_zero_idle_when_media_paused() {
        let mut dash = DashboardController::default();
        let motion = MotionSpec {
            enter_ms: 0,
            ..Default::default()
        };
        let now = Instant::now();
        dash.open(motion, now);
        assert!(dash.is_open());

        let paused_spec = dash
            .overlay_spec(&SigvConfig::default(), false, motion, now)
            .expect("dashboard spec");
        assert_eq!(paused_spec.anchor, OverlayAnchor::FullScreen);
        assert!(!paused_spec.animating);
        assert!(paused_spec.keyboard_exclusive);

        let playing_spec = dash
            .overlay_spec(&SigvConfig::default(), true, motion, now)
            .expect("dashboard spec");
        assert!(playing_spec.animating);
        assert!(playing_spec.relayout_while_animating);
    }

    #[test]
    fn battery_dashboard_formats_discharging_charging_ac_and_absent() {
        let absent = sigv_sys::BatterySnapshot::absent();
        assert_eq!(format_battery_dashboard(&absent), ("N/A".into(), None));

        let discharging = sigv_sys::BatterySnapshot {
            present: true,
            percentage: 82.4,
            charging: false,
            time_to_empty_secs: 4 * 3600 + 12 * 60,
            time_to_full_secs: 0,
            on_battery: true,
            lid_closed: false,
        };
        assert_eq!(
            format_battery_dashboard(&discharging),
            ("82% · BAT".into(), Some("4h 12m left".into()))
        );

        let discharging_est = sigv_sys::BatterySnapshot {
            time_to_empty_secs: 0,
            ..discharging.clone()
        };
        assert_eq!(
            format_battery_dashboard(&discharging_est),
            ("82% · BAT".into(), Some("Estimating…".into()))
        );

        let charging = sigv_sys::BatterySnapshot {
            present: true,
            percentage: 64.0,
            charging: true,
            time_to_empty_secs: 0,
            time_to_full_secs: 45 * 60,
            on_battery: false,
            lid_closed: false,
        };
        assert_eq!(
            format_battery_dashboard(&charging),
            ("64% · CHG".into(), Some("45m to full".into()))
        );

        let ac_cap = sigv_sys::BatterySnapshot {
            present: true,
            percentage: 80.0,
            charging: false,
            time_to_empty_secs: 0,
            time_to_full_secs: 0,
            on_battery: false,
            lid_closed: false,
        };
        assert_eq!(
            format_battery_dashboard(&ac_cap),
            ("80% · AC".into(), Some("Plugged in".into()))
        );
    }

    #[test]
    fn dashboard_media_cjk_title_keeps_transport_buttons_inside_card() {
        let cfg = SigvConfig::default();
        let tokens = sigv_chroma::static_preset(sigv_chroma::ChromaScheme::Obsidian)
            .for_polarity(sigv_chroma::ChromaPolarity::Dark)
            .clone();
        let comp = CompositorSnapshot::default();
        let mut sys = SystemSnapshot::default();
        sys.media.title =
            "AI提示词怎么写？xQc用AI做游戏，提示词写得越乱反而越好？_哔哩哔哩_bilibili".into();
        sys.media.artist = "哔哩哔哩超级长名字的创作者频道与副标题测试示例文本".into();
        sys.media.album = "超长中文专辑名称用于验证仪表盘媒体卡片绝对不会溢出屏幕边界".into();
        sys.media.status = sigv_sys::PlaybackStatus::Paused;
        sys.media.length_us = 172_000_000;
        sys.media.position_us = 93_000_000;

        let telemetry = TelemetrySnapshot::default();
        let ctx = DashboardContext {
            config: &cfg,
            tokens: &tokens,
            album_tokens: &tokens,
            comp: &comp,
            sys: &sys,
            telemetry: &telemetry,
            weather: WeatherData::default(),
            agenda: &[],
            album_art: None,
            fft_levels: [0.0; 32],
            fft_peaks: [0.0; 32],
            seek_frac: 0.54,
            unread_count: 0,
            dnd_enabled: false,
            performance_mode: false,
        };

        let dash = DashboardController::default();
        let mut engine = sigv_render::atlas::TextAndAtlasEngine::new();

        for (logical_w, logical_h) in [(1600.0_f32, 1000.0_f32), (1280.0_f32, 800.0_f32)] {
            let el = dash.build_element(&ctx, logical_w, logical_h);
            let scene = sigv_render::layout::compute_scene(
                el,
                Some(logical_w),
                Some(logical_h),
                1.25,
                None,
                &mut engine,
            );
            let card = scene
                .hits
                .iter()
                .find(|h| h.id == WidgetId::DashboardModule(1))
                .expect("media module card hit rect");
            assert!(
                card.rect.x >= 0.0 && card.rect.x + card.rect.w <= logical_w + 0.5,
                "media card overflowed viewport {logical_w}x{logical_h}: {:?}",
                card.rect
            );
            for wid in [
                WidgetId::MediaSeek,
                WidgetId::MediaTransport(0),
                WidgetId::MediaTransport(1),
                WidgetId::MediaTransport(2),
            ] {
                let hit = scene
                    .hits
                    .iter()
                    .find(|h| h.id == wid)
                    .unwrap_or_else(|| panic!("missing hit rect for {wid:?}"));
                assert!(
                    hit.rect.x >= card.rect.x - 0.5
                        && hit.rect.x + hit.rect.w <= card.rect.x + card.rect.w + 0.5
                        && hit.rect.y >= card.rect.y - 0.5
                        && hit.rect.y + hit.rect.h <= card.rect.y + card.rect.h + 0.5,
                    "widget {wid:?} escaped media card on {logical_w}x{logical_h}: hit={:?} card={:?}",
                    hit.rect,
                    card.rect
                );
            }
        }
    }

    #[test]
    fn matte_dashboard_keeps_translucent_backdrop_veil() {
        let mut config = SigvConfig::default();
        config.theme.material = Material::Matte;
        let tokens = sigv_chroma::static_preset(sigv_chroma::ChromaScheme::Obsidian)
            .for_polarity(sigv_chroma::ChromaPolarity::Dark)
            .clone();
        let comp = CompositorSnapshot::default();
        let sys = SystemSnapshot::default();
        let telemetry = TelemetrySnapshot::default();
        let ctx = DashboardContext {
            config: &config,
            tokens: &tokens,
            album_tokens: &tokens,
            comp: &comp,
            sys: &sys,
            telemetry: &telemetry,
            weather: WeatherData::default(),
            agenda: &[],
            album_art: None,
            fft_levels: [0.0; 32],
            fft_peaks: [0.0; 32],
            seek_frac: 0.0,
            unread_count: 0,
            dnd_enabled: false,
            performance_mode: false,
        };
        let dash = DashboardController::default();
        let root = dash.build_element(&ctx, 1600.0, 1000.0);
        let bg = root.bg.expect("dashboard root veil bg");
        assert!(
            bg.a < 200 && bg.a > 80,
            "Matte dashboard veil must stay translucent to reveal desktop behind cards, got alpha={}",
            bg.a
        );
    }
}
