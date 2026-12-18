//! SIGV v2.0 Detached Floating `sigv-bar` surface builder (`SURFACES_V2.md §1`).
//!
//! Supports both locked architectural forms across Bottom / Top / Left 48px:
//! - **Form A (Locked Default)**: Unified Floating Rail (`margin: 10px 14px`, `height: 38px`,
//!   full-perimeter `1px --outline`, `3.2%/2.72%` mineral film grain, `4x4px` diagonal corner
//!   micro-ticks, strict `1fr | auto | 1fr` screen-midpoint Media Capsule)
//! - **Form B (First-Class Toggle)**: Tri-Island Floating Bar (`min-gap: 14px`, 3 independent
//!   0px islands exposing live wallpaper with exact per-island blur & click-through input rects;
//!   Center Island completely unmaps when media is idle; optional `1px --v-28` bridge hairline)
//!
//! Preserves 100% of v1.0 runtime behavior: `W4` Leica Vernier `140ms` wheel debounce + `160ms`
//! `SIGV Expo` blade glide + dynamic workspace append re-anchoring + Per-Track Album Chroma.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Local;
use sigv_chroma::{PolarityTokens, Rgba8};
use sigv_config::{BarEdge, BarForm, SigvConfig};
use sigv_ipc::{CompositorSnapshot, WorkspaceInfo};
use sigv_motion::MotionSpec;
use sigv_render::atlas::FontRole;
use sigv_render::kit::apply_surface_chrome;
use sigv_render::layout::{
    Element, PaintCmd, WidgetId, canvas, col, row, square, svg_icon, text,
};
use sigv_render::tokens::{V2Metrics, V2Tokens};
use sigv_render::{LogicalRect, PhysicalRect, snap_hairline_px};
use sigv_sys::{PlaybackStatus, SystemSnapshot};

use crate::tray::{TrayIconMap, render_tray_icon};

const ICON_WIFI_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M2 6.5 L8 2.5 L14 6.5"/>
  <path d="M4.5 9.5 L8 7 L11.5 9.5"/>
  <rect x="7" y="11.5" width="2" height="2" fill="#ffffff" stroke="none"/>
</svg>"##;

const ICON_VOL_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M2.5 6 H5.5 L9.5 3 V13 L5.5 10 H2.5 Z"/>
  <line x1="12" y1="6" x2="12" y2="10"/>
  <line x1="14.2" y1="4.2" x2="14.2" y2="11.8"/>
</svg>"##;

const ICON_MUTE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M2.5 6 H5.5 L9.5 3 V13 L5.5 10 H2.5 Z"/>
  <line x1="11.5" y1="6" x2="14.5" y2="10"/>
  <line x1="14.5" y1="6" x2="11.5" y2="10"/>
</svg>"##;

const ICON_ETH_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="2" y="3" width="12" height="7"/>
  <line x1="8" y1="10" x2="8" y2="13"/>
  <line x1="4.5" y1="13" x2="11.5" y2="13"/>
</svg>"##;

/// Pure-Quad 0px dynamic battery indicator (zero SVG atlas churn, pixel-snapped at any scale).
/// Reflects exact `0..=100%` fill level, charging state (accented shell/fill + live terminal),
/// and low-battery warning (`<= 20%` while discharging).
pub(crate) fn dynamic_battery_icon(
    pct: u32,
    charging: bool,
    on_battery: bool,
    size_px: f32,
    v2: &V2Tokens,
) -> Element {
    let pct_clamped = pct.min(100);
    let low_alert = !charging && on_battery && pct_clamped <= 20;
    let (shell_col, fill_col, cap_col) = if charging {
        (v2.sig_vivid, v2.sig_vivid, v2.sig_vivid)
    } else if low_alert {
        (v2.sig_tertiary, v2.sig_tertiary, v2.sig_tertiary)
    } else if !on_battery {
        (v2.text_secondary, v2.text_secondary, v2.text_secondary)
    } else {
        (v2.text_secondary, v2.text_primary, v2.text_secondary)
    };

    canvas(Arc::new(move |rect, scale, cmds| {
        let phys = rect.snap_physical(scale);
        if phys.w < 6 || phys.h < 4 {
            return;
        }
        let stroke = snap_hairline_px(1.25, scale);
        let cap_w = snap_hairline_px(1.5, scale);
        let gap = (0.5 * scale).round() as i32;
        let body_h = (9.0 * scale).round().max((stroke * 4) as f32) as i32;
        let body_h = body_h.min(phys.h);
        let body_y = phys.y + (phys.h - body_h) / 2;
        let body_x = phys.x;
        let body_w = (phys.w - cap_w - gap).max(stroke * 4);

        // 0px rectangular outer shell (4 crisp axis-aligned quads)
        cmds.push(PaintCmd::SolidQuad {
            rect: PhysicalRect {
                x: body_x,
                y: body_y,
                w: body_w,
                h: stroke,
            },
            color: shell_col,
        });
        cmds.push(PaintCmd::SolidQuad {
            rect: PhysicalRect {
                x: body_x,
                y: body_y + body_h - stroke,
                w: body_w,
                h: stroke,
            },
            color: shell_col,
        });
        cmds.push(PaintCmd::SolidQuad {
            rect: PhysicalRect {
                x: body_x,
                y: body_y,
                w: stroke,
                h: body_h,
            },
            color: shell_col,
        });
        cmds.push(PaintCmd::SolidQuad {
            rect: PhysicalRect {
                x: body_x + body_w - stroke,
                y: body_y,
                w: stroke,
                h: body_h,
            },
            color: shell_col,
        });

        // Positive terminal cap
        let cap_h = ((body_h as f32) * 0.44).round().max(2.0) as i32;
        let cap_y = body_y + (body_h - cap_h) / 2;
        cmds.push(PaintCmd::SolidQuad {
            rect: PhysicalRect {
                x: body_x + body_w + gap,
                y: cap_y,
                w: cap_w,
                h: cap_h,
            },
            color: cap_col,
        });

        // Proportional internal charge fill
        let pad = snap_hairline_px(1.0, scale);
        let inset = stroke + pad;
        let inner_w = (body_w - inset * 2).max(0);
        let inner_h = (body_h - inset * 2).max(0);
        if inner_w > 0 && inner_h > 0 && pct_clamped > 0 {
            let fill_w = ((inner_w as f32) * (pct_clamped as f32 / 100.0))
                .round()
                .clamp(1.0, inner_w as f32) as i32;
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: body_x + inset,
                    y: body_y + inset,
                    w: fill_w,
                    h: inner_h,
                },
                color: fill_col,
            });
        }
    }))
    .w(size_px + 2.0)
    .h(size_px)
}

const MEDIA_TEXT_VIEWPORT_W: f32 = 248.0;
const MARQUEE_GAP_PX: f32 = 44.0;
const MARQUEE_HOLD_SECS: f32 = 2.0;
const MARQUEE_SPEED_PX_S: f32 = 34.0;

/// Stateful W4 Leica Vernier motion, wheel debounce, and long-track media marquee controller.
#[derive(Debug)]
pub struct W4MotionState {
    last_focused_idx: Option<u8>,
    from_slot_offset: f32,
    to_slot_offset: f32,
    glide_started: Instant,
    gliding: bool,
    last_wheel_step: Instant,
    wheel_accum: f64,
    // Seamless media pill marquee state (Zero-Idle when paused or short track)
    media_key: (String, String),
    media_started: Instant,
    media_content_w: f32,
    media_overflows: bool,
    media_playing: bool,
}

impl Default for W4MotionState {
    fn default() -> Self {
        let past = Instant::now()
            .checked_sub(Duration::from_secs(1))
            .unwrap_or_else(Instant::now);
        Self {
            last_focused_idx: None,
            from_slot_offset: 0.0,
            to_slot_offset: 0.0,
            glide_started: past,
            gliding: false,
            last_wheel_step: past,
            wheel_accum: 0.0,
            media_key: (String::new(), String::new()),
            media_started: past,
            media_content_w: 0.0,
            media_overflows: false,
            media_playing: false,
        }
    }
}

impl W4MotionState {
    /// Debounce mouse wheel & high-res touchpad scroll events into clean `±1` workspace steps.
    pub fn consume_wheel_delta(&mut self, delta_y: f64, now: Instant) -> i8 {
        const COOLDOWN_MS: u64 = 140;
        if now.saturating_duration_since(self.last_wheel_step) < Duration::from_millis(COOLDOWN_MS)
        {
            return 0;
        }
        if (delta_y > 0.0 && self.wheel_accum < 0.0) || (delta_y < 0.0 && self.wheel_accum > 0.0) {
            self.wheel_accum = 0.0;
        }
        // Wayland Axis dispatch normalizes discrete wheel clicks to +-48px and touchpad to 1:1 px.
        self.wheel_accum += delta_y;
        if self.wheel_accum.abs() < 36.0 {
            return 0;
        }
        let step = if self.wheel_accum > 0.0 { 1 } else { -1 };
        self.wheel_accum = 0.0;
        self.last_wheel_step = now;
        step
    }

    /// Observe workspace list changes and trigger a `160ms` `SIGV Expo` blade glide when focus moves.
    pub fn observe_workspaces(
        &mut self,
        workspaces: &[WorkspaceInfo],
        max_slots: usize,
        motion: MotionSpec,
        now: Instant,
    ) {
        let win = compute_vernier_window(workspaces, max_slots);
        let Some(pos) = win.slots.iter().position(|w| w.is_focused || w.is_active) else {
            return;
        };
        let focused_idx = win.slots[pos].idx;
        let target_offset = pos as f32;

        if let Some(prev_idx) = self.last_focused_idx {
            if prev_idx != focused_idx {
                let current_offset = self.current_blade_slot_offset(motion, now);
                self.from_slot_offset = current_offset;
                self.to_slot_offset = target_offset;
                self.glide_started = now;
                self.gliding = motion.blade_glide_ms > 0;
            } else if (self.to_slot_offset - target_offset).abs() > 0.001 {
                // Dynamic Niri workspace append/prune shifted the focused workspace's vernier slot
                // without changing focused_idx; re-anchor immediately so the blade stays aligned.
                self.from_slot_offset = target_offset;
                self.to_slot_offset = target_offset;
                self.gliding = false;
            }
        } else {
            self.from_slot_offset = target_offset;
            self.to_slot_offset = target_offset;
            self.gliding = false;
        }
        self.last_focused_idx = Some(focused_idx);
    }

    pub fn is_gliding(&self, motion: MotionSpec, now: Instant) -> bool {
        if !self.gliding || motion.blade_glide_ms == 0 {
            return false;
        }
        let dur = motion.scaled_ms(motion.blade_glide_ms);
        now.saturating_duration_since(self.glide_started).as_secs_f32() * 1000.0 < dur
    }

    pub fn tick(&mut self, motion: MotionSpec, now: Instant) -> bool {
        if self.gliding && !self.is_gliding(motion, now) {
            self.gliding = false;
            self.from_slot_offset = self.to_slot_offset;
            return true;
        }
        false
    }

    /// Interpolated slot index (`0.0..max_slots`) for smooth `ws-blade` horizontal/vertical glide.
    pub fn current_blade_slot_offset(&self, motion: MotionSpec, now: Instant) -> f32 {
        if !self.gliding || motion.blade_glide_ms == 0 {
            return self.to_slot_offset;
        }
        let dur = motion.scaled_ms(motion.blade_glide_ms);
        let t = (now.saturating_duration_since(self.glide_started).as_secs_f32() * 1000.0 / dur)
            .clamp(0.0, 1.0);
        let eased = motion.enter_curve.sample(t);
        self.from_slot_offset + (self.to_slot_offset - self.from_slot_offset) * eased
    }

    /// Track active media title/artist changes and compute whether the bar pill needs marquee scrolling.
    pub fn observe_media(
        &mut self,
        title: &str,
        artist: &str,
        playing: bool,
        edge: BarEdge,
        now: Instant,
    ) {
        let horizontal = edge != BarEdge::Left;
        let content_w = estimate_media_content_w(title, artist);
        let overflows = horizontal && content_w > MEDIA_TEXT_VIEWPORT_W;
        let key_changed = self.media_key.0 != title || self.media_key.1 != artist;
        let resumed = playing && !self.media_playing;
        if key_changed || resumed {
            self.media_key = (title.to_string(), artist.to_string());
            self.media_started = now;
        }
        self.media_content_w = content_w;
        self.media_overflows = overflows;
        self.media_playing = playing;
    }

    fn marquee_cycle_secs(&self) -> (f32, f32) {
        let unit_w = (self.media_content_w * 1.04).ceil();
        let cycle_px = (unit_w + MARQUEE_GAP_PX).max(1.0);
        let scroll_secs = cycle_px / MARQUEE_SPEED_PX_S;
        (MARQUEE_HOLD_SECS + scroll_secs, scroll_secs)
    }

    /// Current horizontal marquee offset (`0.0` during initial readable hold or when paused/short).
    pub fn marquee_offset_px(&self, motion: MotionSpec, now: Instant) -> f32 {
        if !self.media_overflows || !self.media_playing || motion.enter_ms == 0 {
            return 0.0;
        }
        let (period, _) = self.marquee_cycle_secs();
        let t = now.saturating_duration_since(self.media_started).as_secs_f32() % period;
        if t < MARQUEE_HOLD_SECS {
            0.0
        } else {
            (t - MARQUEE_HOLD_SECS) * MARQUEE_SPEED_PX_S
        }
    }

    /// `true` strictly while the bar media marquee is actively gliding (never during rest hold or pause).
    pub fn is_marquee_scrolling(&self, motion: MotionSpec, now: Instant) -> bool {
        if !self.media_overflows || !self.media_playing || motion.enter_ms == 0 {
            return false;
        }
        let (period, _) = self.marquee_cycle_secs();
        let t = now.saturating_duration_since(self.media_started).as_secs_f32() % period;
        t >= MARQUEE_HOLD_SECS
    }

    /// One-shot timer deadline to wake the bar smoothly right as the initial 2s readable hold ends.
    pub fn marquee_wake_ms(&self, motion: MotionSpec, now: Instant) -> Option<u64> {
        if !self.media_overflows || !self.media_playing || motion.enter_ms == 0 {
            return None;
        }
        let (period, _) = self.marquee_cycle_secs();
        let t = now.saturating_duration_since(self.media_started).as_secs_f32() % period;
        if t < MARQUEE_HOLD_SECS {
            let rem_ms = ((MARQUEE_HOLD_SECS - t) * 1000.0).ceil().max(16.0) as u64;
            Some(rem_ms)
        } else {
            None
        }
    }
}

fn is_wide_glyph(ch: char) -> bool {
    let c = ch as u32;
    matches!(
        c,
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE6F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x20000..=0x3FFFF
    )
}

fn estimate_label_px(s: &str, font_px: f32) -> f32 {
    let mut w = 0.0_f32;
    for ch in s.chars() {
        let factor = if is_wide_glyph(ch) {
            1.05
        } else if matches!(
            ch,
            'i' | 'l' | 't' | 'f' | 'j' | 'I' | '1' | '.' | ',' | ':' | ';' | '\'' | '!' | ' ' | '·'
        ) {
            0.38
        } else if ch.is_ascii_uppercase() {
            0.68
        } else {
            0.57
        };
        w += font_px * factor;
    }
    w
}

fn truncate_to_px(s: &str, font_px: f32, max_px: f32) -> String {
    let ellipsis_px = font_px * 0.85;
    let mut used = 0.0_f32;
    let mut out = String::new();
    for ch in s.chars() {
        let factor = if is_wide_glyph(ch) {
            1.05
        } else if matches!(
            ch,
            'i' | 'l' | 't' | 'f' | 'j' | 'I' | '1' | '.' | ',' | ':' | ';' | '\'' | '!' | ' ' | '·'
        ) {
            0.38
        } else if ch.is_ascii_uppercase() {
            0.68
        } else {
            0.57
        };
        let cw = font_px * factor;
        if used + cw > (max_px - ellipsis_px).max(font_px) {
            let trimmed = out.trim_end().to_string();
            return format!("{trimmed}…");
        }
        used += cw;
        out.push(ch);
    }
    out
}

fn estimate_media_content_w(title: &str, artist: &str) -> f32 {
    let title_str = if title.is_empty() { "Media" } else { title };
    let tw = estimate_label_px(title_str, 12.0);
    if artist.is_empty() {
        tw
    } else {
        tw + 14.0 + estimate_label_px(artist, 11.0)
    }
}

/// Sliding 5-slot vernier aperture window computed over dynamic Niri workspaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VernierWindow<'a> {
    pub slots: &'a [WorkspaceInfo],
    pub prev_hidden: usize,
    pub next_hidden: usize,
    pub prev_has_occ: bool,
    pub next_has_occ: bool,
}

/// Compute the locked `W4` fixed-width Sliding Vernier Aperture over an arbitrary workspace list.
pub fn compute_vernier_window(workspaces: &[WorkspaceInfo], max_slots: usize) -> VernierWindow<'_> {
    let max_slots = max_slots.max(1);
    if workspaces.len() <= max_slots {
        return VernierWindow {
            slots: workspaces,
            prev_hidden: 0,
            next_hidden: 0,
            prev_has_occ: false,
            next_has_occ: false,
        };
    }

    let focused_pos = workspaces
        .iter()
        .position(|w| w.is_focused || w.is_active)
        .unwrap_or(0);
    let half = max_slots / 2;
    let max_start = workspaces.len() - max_slots;
    let start = focused_pos.saturating_sub(half).min(max_start);
    let end = start + max_slots;

    let prev_has_occ = workspaces[..start].iter().any(|w| w.window_count > 0);
    let next_has_occ = workspaces[end..].iter().any(|w| w.window_count > 0);

    VernierWindow {
        slots: &workspaces[start..end],
        prev_hidden: start,
        next_hidden: workspaces.len() - end,
        prev_has_occ,
        next_has_occ,
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn clean_app_label(app_id: Option<&str>) -> String {
    let Some(raw) = app_id.filter(|s| !s.trim().is_empty()) else {
        return "Niri".to_string();
    };
    let tail = raw.rsplit('.').next().unwrap_or(raw);
    let mut chars = tail.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => "Niri".to_string(),
    }
}

/// Apply active trigger highlight (`--tint` wash + centered `24x2px` / `2x20px` Signal Blade
/// flush on the inner bar edge per `SURFACES_V2.md §1.3`).
fn apply_active_trigger(el: Element, edge: BarEdge, tint: Rgba8, blade_col: Rgba8) -> Element {
    el.bg(tint)
        .hover_bg(tint)
        .bg_canvas(Arc::new(move |rect, scale, cmds| {
        let phys = rect.snap_physical(scale);
        let blade = match edge {
            BarEdge::Bottom => {
                let bw = snap_hairline_px(24.0, scale).min(phys.w);
                let bh = snap_hairline_px(2.0, scale);
                PhysicalRect {
                    x: phys.x + (phys.w - bw) / 2,
                    y: phys.y + phys.h - bh,
                    w: bw,
                    h: bh,
                }
            }
            BarEdge::Top => {
                let bw = snap_hairline_px(24.0, scale).min(phys.w);
                let bh = snap_hairline_px(2.0, scale);
                PhysicalRect {
                    x: phys.x + (phys.w - bw) / 2,
                    y: phys.y,
                    w: bw,
                    h: bh,
                }
            }
            BarEdge::Left => {
                let bw = snap_hairline_px(2.0, scale);
                let bh = snap_hairline_px(20.0, scale).min(phys.h);
                PhysicalRect {
                    x: phys.x,
                    y: phys.y + (phys.h - bh) / 2,
                    w: bw,
                    h: bh,
                }
            }
        };
        if blade.w > 0 && blade.h > 0 {
            cmds.push(PaintCmd::SolidQuad {
                rect: blade,
                color: blade_col,
            });
        }
    }))
}

/// Filter a compositor workspace snapshot to a single Wayland output when known.
/// Falls back to the full list when `output_name` is `None` or has no matching workspaces
/// (e.g. headless `--mock-niri` tests).
pub fn workspaces_for_output(
    workspaces: &[WorkspaceInfo],
    output_name: Option<&str>,
) -> Vec<WorkspaceInfo> {
    if let Some(name) = output_name {
        let filtered: Vec<WorkspaceInfo> = workspaces
            .iter()
            .filter(|w| w.output == name)
            .cloned()
            .collect();
        if !filtered.is_empty() {
            return filtered;
        }
    }
    workspaces.to_vec()
}

/// Build the full declarative SIGV v2.0 Floating `sigv-bar` tree (Form A Rail or Form B Tri-Island).
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn build_sigv_bar(
    config: &SigvConfig,
    tokens: &PolarityTokens,
    album_tokens: &PolarityTokens,
    compositor: &CompositorSnapshot,
    sys: &SystemSnapshot,
    tray_icons: &TrayIconMap,
    volume_pct: u32,
    muted: bool,
    mapped_surfaces: &BTreeSet<String>,
    w4_motion: &W4MotionState,
    motion: MotionSpec,
    unread_count: usize,
    logical_w: f32,
    logical_h: f32,
    now: Instant,
) -> Element {
    build_sigv_bar_for_output(
        config,
        tokens,
        album_tokens,
        compositor,
        sys,
        tray_icons,
        volume_pct,
        muted,
        mapped_surfaces,
        w4_motion,
        motion,
        unread_count,
        None,
        logical_w,
        logical_h,
        now,
    )
}

/// Build `sigv-bar` scoped to a specific Wayland output (so multi-monitor setups show
/// independent per-output workspace strips and active windows).
#[allow(clippy::too_many_arguments)]
pub fn build_sigv_bar_for_output(
    config: &SigvConfig,
    tokens: &PolarityTokens,
    album_tokens: &PolarityTokens,
    compositor: &CompositorSnapshot,
    sys: &SystemSnapshot,
    tray_icons: &TrayIconMap,
    volume_pct: u32,
    muted: bool,
    mapped_surfaces: &BTreeSet<String>,
    w4_motion: &W4MotionState,
    motion: MotionSpec,
    unread_count: usize,
    output_name: Option<&str>,
    logical_w: f32,
    logical_h: f32,
    now: Instant,
) -> Element {
    let v2 = V2Tokens::from_polarity(
        tokens,
        config.theme.polarity,
        config.theme.material,
        config.theme.grain_opacity,
    );
    let alb_v2 = V2Tokens::from_polarity(
        album_tokens,
        config.theme.polarity,
        config.theme.material,
        config.theme.grain_opacity,
    );

    let vertical = config.bar.edge == BarEdge::Left;
    let is_tri = config.bar.form == BarForm::TriIsland;
    let now_local = Local::now();

    let launcher_open = mapped_surfaces.contains("sigv-launcher");
    let control_open = mapped_surfaces.contains("sigv-control");
    let inbox_open = mapped_surfaces.contains("sigv-inbox");
    let tray_open = mapped_surfaces.contains("sigv-tray");
    let media_open = mapped_surfaces.contains("sigv-media");

    let has_media = !sys.media.title.is_empty() && sys.media.status != PlaybackStatus::Stopped;
    let show_media = config.bar.show_media_pill && (has_media || media_open);
    let media_playing = sys.media.is_actively_playing();
    let media_frac = if sys.media.length_us > 0 {
        (sys.media.position_us as f64 / sys.media.length_us as f64).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let album_v = alb_v2.sig_vivid;
    let album_tint = if v2.dark {
        alb_v2.sig_soft.with_alpha_f32(0.14)
    } else {
        alb_v2.sig_soft.with_alpha_f32(0.66)
    };
    let unread_color = if unread_count > 0 {
        v2.sig_vivid
    } else {
        v2.sig_vivid.with_alpha_f32(0.45)
    };

    // 1. Start trigger (.fb-start)
    let mark_color = if launcher_open {
        v2.sig_vivid
    } else {
        v2.text_primary
    };
    let mark = sigv_config::distro_icons::resolve(&config.bar.distro_mark);
    let mark_el = svg_icon(format!("distro:{}", mark.id), mark.svg, 16.0, mark_color);
    let mut start_btn = if vertical {
        col().w(logical_w).h(42.0).align_center().justify_center()
    } else {
        row().h(logical_h).px(14.0).align_center().justify_center()
    };
    start_btn = start_btn
        .hover_bg(v2.elev_sub)
        .id(WidgetId::DistroMenu)
        .child(mark_el);
    if launcher_open {
        start_btn = apply_active_trigger(start_btn, config.bar.edge, v2.tint, v2.sig_vivid);
    }

    // 2. W4 Sliding Leica Vernier Aperture (160ms SIGV Expo blade glide + overflow step buttons)
    let bar_workspaces = workspaces_for_output(&compositor.workspaces, output_name);
    let output_is_focused = output_name.is_none() || bar_workspaces.iter().any(|w| w.is_focused);
    let vernier = compute_vernier_window(&bar_workspaces, config.bar.vernier_slots);
    let blade_slot_f = w4_motion.current_blade_slot_offset(motion, now);
    let blade_col = if output_is_focused {
        v2.sig_vivid
    } else {
        v2.sig_vivid.with_alpha_f32(0.42)
    };
    let active_ws_label_col = if output_is_focused {
        v2.text_primary
    } else {
        v2.text_secondary
    };

    let mut ws_wrap = if vertical {
        col()
            .w(logical_w)
            .py(6.0)
            .align_center()
            .gap(4.0)
            .id(WidgetId::WorkspaceRail)
    } else {
        row()
            .h(logical_h)
            .px(8.0)
            .align_center()
            .gap(4.0)
            .id(WidgetId::WorkspaceRail)
    };

    if vernier.prev_hidden > 0 {
        let ov_txt = if vertical {
            format!("^{}", vernier.prev_hidden)
        } else {
            format!("‹{}", vernier.prev_hidden)
        };
        ws_wrap = ws_wrap.child(
            row()
                .w(20.0)
                .h(24.0)
                .align_center()
                .justify_center()
                .hover_bg(v2.elev_sub)
                .id(WidgetId::WorkspaceStep(-1))
                .child(text(
                    ov_txt,
                    FontRole::Mono,
                    9.5,
                    if vernier.prev_has_occ {
                        v2.text_primary
                    } else {
                        v2.text_secondary
                    },
                )),
        );
    }

    let is_gliding = w4_motion.is_gliding(motion, now);
    let mut track = if vertical {
        col().align_center().gap(6.0)
    } else {
        row().align_center().gap(6.0)
    };

    for (pos, ws) in vernier.slots.iter().enumerate() {
        let active = ws.is_focused || ws.is_active;
        let occupied = ws.window_count > 0;
        let label = format!("{:02}", ws.idx);
        let glide_offset = if is_gliding {
            (blade_slot_f - pos as f32).clamp(-1.0, 1.0)
        } else {
            0.0
        };

        let slot = if vertical {
            if active {
                let blade_canvas = canvas(Arc::new(
                    move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
                        let phys = rect.snap_physical(scale);
                        let bw = snap_hairline_px(18.0, scale);
                        let bh = snap_hairline_px(2.0, scale);
                        let dy = (glide_offset * 10.0 * scale).round() as i32;
                        cmds.push(PaintCmd::SolidQuad {
                            rect: PhysicalRect {
                                x: phys.x + (phys.w - bw) / 2,
                                y: phys.y + dy,
                                w: bw,
                                h: bh,
                            },
                            color: blade_col,
                        });
                    },
                ))
                .w(36.0)
                .h(3.0);

                col()
                    .w(36.0)
                    .h(28.0)
                    .align_center()
                    .justify_center()
                    .gap(3.0)
                    .hover_bg(v2.elev_sub)
                    .id(WidgetId::WorkspaceSlot(ws.idx))
                    .children([
                        blade_canvas,
                        text(label, FontRole::Mono, 11.5, active_ws_label_col),
                    ])
            } else {
                let tick_w = if occupied { 12.0 } else { 6.0 };
                let tick_col = if occupied {
                    v2.text_secondary
                } else {
                    v2.border_hairline
                };
                row()
                    .w(36.0)
                    .h(14.0)
                    .align_center()
                    .justify_center()
                    .hover_bg(v2.elev_sub)
                    .id(WidgetId::WorkspaceSlot(ws.idx))
                    .child(row().w(tick_w).h(1.0).bg(tick_col))
            }
        } else if active {
            let blade_canvas = canvas(Arc::new(
                move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
                    let phys = rect.snap_physical(scale);
                    let bw = snap_hairline_px(2.0, scale);
                    let bh = snap_hairline_px(16.0, scale);
                    let dx = (glide_offset * 18.0 * scale).round() as i32;
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: phys.x + dx,
                            y: phys.y + (phys.h - bh) / 2,
                            w: bw,
                            h: bh,
                        },
                        color: blade_col,
                    });
                },
            ))
            .w(2.0)
            .h(22.0);

            row()
                .w(32.0)
                .h(26.0)
                .align_center()
                .gap(5.0)
                .hover_bg(v2.elev_sub)
                .id(WidgetId::WorkspaceSlot(ws.idx))
                .children([
                    blade_canvas,
                    text(label, FontRole::Mono, 11.5, active_ws_label_col),
                ])
        } else {
            let tick_h = if occupied { 12.0 } else { 6.0 };
            let tick_col = if occupied {
                v2.text_secondary
            } else {
                v2.border_hairline
            };
            row()
                .w(14.0)
                .h(26.0)
                .align_center()
                .justify_center()
                .hover_bg(v2.elev_sub)
                .id(WidgetId::WorkspaceSlot(ws.idx))
                .child(row().w(1.0).h(tick_h).bg(tick_col))
        };
        track = track.child(slot);
    }
    ws_wrap = ws_wrap.child(track);

    if vernier.next_hidden > 0 {
        let ov_txt = if vertical {
            format!("v{}", vernier.next_hidden)
        } else {
            format!("{}›", vernier.next_hidden)
        };
        ws_wrap = ws_wrap.child(
            row()
                .w(20.0)
                .h(24.0)
                .align_center()
                .justify_center()
                .hover_bg(v2.elev_sub)
                .id(WidgetId::WorkspaceStep(1))
                .child(text(
                    ov_txt,
                    FontRole::Mono,
                    9.5,
                    if vernier.next_has_occ {
                        v2.text_primary
                    } else {
                        v2.text_secondary
                    },
                )),
        );
    }

    let bat_pct = sys
        .battery
        .present
        .then(|| sys.battery.percentage.round().clamp(0.0, 100.0) as u32);
    let (pinned_tray, folded_tray) = crate::tray::partition_tray_items(&sys.tray_items, &config.bar);
    let tray_folded_count = folded_tray.len();
    let tray_visible_count = pinned_tray.len() + tray_folded_count;

    let vsep = || row().w(1.0).h(14.0).bg(v2.hair_soft).shrink(0.0);
    let hsep = || row().w(20.0).h(1.0).bg(v2.hair_soft).shrink(0.0);

    // Optional Form B Tri-Island 1px hairline bridge (`SURFACES_V2.md §1.2`)
    let apply_tri_bridge = |el: Element| -> Element {
        if !config.bar.tri_bridge {
            return el;
        }
        let bridge_col = v2.v_28;
        el.bg_canvas(Arc::new(move |rect, scale, cmds| {
            let phys = rect.snap_physical(scale);
            let t = snap_hairline_px(1.0, scale);
            let inset = (16.0 * scale).round() as i32;
            let bar_rect = if vertical {
                PhysicalRect {
                    x: phys.x + (phys.w - t) / 2,
                    y: phys.y + inset,
                    w: t,
                    h: (phys.h - inset * 2).max(0),
                }
            } else {
                PhysicalRect {
                    x: phys.x + inset,
                    y: phys.y + (phys.h - t) / 2,
                    w: (phys.w - inset * 2).max(0),
                    h: t,
                }
            };
            if bar_rect.w > 0 && bar_rect.h > 0 {
                cmds.push(PaintCmd::SolidQuad {
                    rect: bar_rect,
                    color: bridge_col,
                });
            }
        }))
    };

    if vertical {
        let mut tray_vert = row()
            .w(logical_w)
            .h(26.0)
            .align_center()
            .justify_center()
            .hover_bg(v2.elev_sub)
            .id(WidgetId::Custom("tray".into()))
            .child(text(
                if tray_folded_count > 0 {
                    format!("^{tray_folded_count}")
                } else {
                    "^".to_string()
                },
                FontRole::Mono,
                10.0,
                if tray_open { v2.sig_vivid } else { v2.text_muted },
            ));
        if tray_open {
            tray_vert = apply_active_trigger(tray_vert, config.bar.edge, v2.tint, v2.sig_vivid);
        }

        let eq_col = if media_playing {
            album_v
        } else {
            album_v.with_alpha_f32(0.45)
        };
        let prog_track = v2.hair_soft;
        let mut media_vert = col()
            .w(logical_w)
            .h(46.0)
            .align_center()
            .justify_center()
            .gap(4.0)
            .hover_bg(album_tint)
            .id(WidgetId::MediaPill)
            .bg_canvas(Arc::new(move |rect, scale, cmds| {
                let phys = rect.snap_physical(scale);
                let rw = snap_hairline_px(2.0, scale);
                let rx = phys.x + phys.w - rw;
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: rx,
                        y: phys.y,
                        w: rw,
                        h: phys.h,
                    },
                    color: prog_track,
                });
                let fh = ((phys.h as f32) * media_frac).round() as i32;
                if fh > 0 {
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: rx,
                            y: phys.y + phys.h - fh,
                            w: rw,
                            h: fh,
                        },
                        color: album_v,
                    });
                }
            }))
            .child(row().align_center().gap(2.0).children([
                row().w(2.0).h(if media_playing { 7.0 } else { 2.0 }).bg(eq_col),
                row().w(2.0).h(if media_playing { 12.0 } else { 2.0 }).bg(eq_col),
                row().w(2.0).h(if media_playing { 9.0 } else { 2.0 }).bg(eq_col),
            ]));
        if media_open {
            media_vert = apply_active_trigger(media_vert, config.bar.edge, album_tint, album_v);
        }

        let is_wired =
            sys.network.connected && sys.network.primary_type.contains("ethernet");
        let (net_icon_key, net_icon_svg, net_icon_col) = if is_wired {
            ("eth", ICON_ETH_SVG, v2.text_secondary)
        } else if sys.network.wifi_enabled && sys.network.connected {
            ("wifi", ICON_WIFI_SVG, v2.text_secondary)
        } else {
            ("wifi", ICON_WIFI_SVG, v2.text_muted)
        };
        let (vol_icon_key, vol_icon_svg, vol_icon_col) = if muted || volume_pct == 0 {
            ("vol-mute", ICON_MUTE_SVG, v2.sig_tertiary)
        } else {
            ("vol", ICON_VOL_SVG, v2.text_secondary)
        };
        let mut ctrl_col = col()
            .w(logical_w)
            .py(9.0)
            .align_center()
            .gap(9.0)
            .hover_bg(v2.elev_sub)
            .id(WidgetId::StatusCluster)
            .children([
                svg_icon(net_icon_key, net_icon_svg, 14.0, net_icon_col),
                svg_icon(vol_icon_key, vol_icon_svg, 14.0, vol_icon_col),
            ]);
        if let Some(pct) = bat_pct {
            ctrl_col = ctrl_col.child(dynamic_battery_icon(
                pct,
                sys.battery.charging,
                sys.battery.on_battery,
                14.0,
                &v2,
            ));
        }
        if control_open {
            ctrl_col = apply_active_trigger(ctrl_col, config.bar.edge, v2.tint, v2.sig_vivid);
        }

        let hh = now_local.format("%H").to_string();
        let mm = now_local.format("%M").to_string();
        let day_num = now_local.format("%d").to_string();
        let mut clock_col = col()
            .w(logical_w)
            .py(10.0)
            .align_center()
            .gap(3.0)
            .hover_bg(v2.elev_sub)
            .id(WidgetId::ClockTrigger)
            .children([
                text(hh, FontRole::Mono, 12.5, v2.text_primary),
                text(mm, FontRole::Mono, 12.5, v2.text_primary),
                text(day_num, FontRole::Mono, 10.0, v2.text_muted),
                square(4.0, unread_color),
            ]);
        if inbox_open {
            clock_col = apply_active_trigger(clock_col, config.bar.edge, v2.tint, v2.sig_vivid);
        }

        if is_tri {
            let top_island = apply_surface_chrome(
                col()
                    .w(logical_w)
                    .align_center()
                    .children([start_btn, hsep(), ws_wrap]),
                &v2,
                0.0,
                config.theme.outline_1px,
            )
            .surface_region();

            let bot_island = apply_surface_chrome(
                col().w(logical_w).align_center().children([
                    tray_vert,
                    hsep(),
                    ctrl_col,
                    hsep(),
                    clock_col,
                ]),
                &v2,
                0.0,
                config.theme.outline_1px,
            )
            .surface_region();

            let mut root = apply_tri_bridge(
                col().w(logical_w).h(logical_h).align_stretch().gap(12.0),
            );
            let top_zone = col()
                .grow(1.0)
                .basis(0.0)
                .min_h(0.0)
                .w(logical_w)
                .align_stretch()
                .child(top_island);
            let bot_zone = col()
                .grow(1.0)
                .basis(0.0)
                .min_h(0.0)
                .w(logical_w)
                .align_stretch()
                .justify_end()
                .child(bot_island);

            if show_media {
                let mid_island = apply_surface_chrome(
                    col().w(logical_w).align_center().child(media_vert),
                    &v2,
                    0.0,
                    config.theme.outline_1px,
                )
                .shrink(0.0)
                .surface_region();
                root = root.children([top_zone, mid_island, bot_zone]);
            } else {
                root = root.children([top_zone, bot_zone]);
            }
            return root;
        }

        let mut rail = apply_surface_chrome(
            col().w(logical_w).h(logical_h).align_center(),
            &v2,
            V2Metrics::CORNER_TICK_PX,
            config.theme.outline_1px,
        )
        .surface_region();
        let top_zone = col()
            .grow(1.0)
            .basis(0.0)
            .min_h(0.0)
            .w(logical_w)
            .align_center()
            .children([start_btn, hsep(), ws_wrap]);
        let bot_zone = col()
            .grow(1.0)
            .basis(0.0)
            .min_h(0.0)
            .w(logical_w)
            .align_center()
            .justify_end()
            .children([
                tray_vert,
                hsep(),
                ctrl_col,
                hsep(),
                clock_col,
            ]);
        if show_media {
            rail = rail.children([top_zone, media_vert.shrink(0.0), bot_zone]);
        } else {
            rail = rail.children([top_zone, bot_zone]);
        }
        return rail;
    }

    // Horizontal Floating Bar (Bottom / Top, 38px height)
    // Screen width <= 1360px corresponds to bar width <= 1332px after 2x14px outer margins.
    let compact_vp = logical_w <= 1340.0;
    let max_focus_w = if compact_vp { 188.0 } else { 252.0 };
    let (win_app_id, win_title_raw): (Option<&str>, Option<&str>) = if output_is_focused {
        (
            compositor.focused_window_app_id.as_deref(),
            compositor.focused_window_title.as_deref(),
        )
    } else {
        let active_ws = bar_workspaces.iter().find(|w| w.is_active);
        let output_win = active_ws.and_then(|ws| {
            ws.active_window_id
                .and_then(|wid| compositor.windows.iter().find(|w| w.id == wid))
                .or_else(|| {
                    compositor
                        .windows
                        .iter()
                        .find(|w| w.workspace_id == Some(ws.id))
                })
        });
        match output_win {
            Some(w) => (Some(w.app_id.as_str()), Some(w.title.as_str())),
            None => (None, None),
        }
    };
    let app_name = clean_app_label(win_app_id);
    let app_chars = app_name.chars().count();
    let max_title_chars = if compact_vp {
        22_usize.saturating_sub(app_chars).max(8)
    } else {
        34_usize.saturating_sub(app_chars).max(12)
    };
    let win_title = win_title_raw
        .filter(|t| !t.trim().is_empty())
        .map(|t| truncate_chars(t, max_title_chars))
        .unwrap_or_else(|| "Desktop".to_string());
    let app_label_col = if output_is_focused {
        v2.text_primary
    } else {
        v2.text_secondary
    };

    let focus_el = row()
        .h(logical_h)
        .px(12.0)
        .max_w(max_focus_w)
        .min_w(0.0)
        .align_center()
        .gap(7.0)
        .clip()
        .children([
            text(app_name, FontRole::SansMedium, 12.0, app_label_col).shrink(0.0),
            text(win_title, FontRole::SansRegular, 12.0, v2.text_muted).shrink(0.0),
        ]);

    // Center Per-Track Album Chroma Media Capsule (exact midpoint; 2px bottom progress rail)
    let eq_col = if media_playing {
        album_v
    } else {
        album_v.with_alpha_f32(0.45)
    };
    let eq_bars = row().h(12.0).align_center().gap(2.0).shrink(0.0).children([
        row().w(2.0).h(if media_playing { 7.0 } else { 2.0 }).bg(eq_col),
        row().w(2.0).h(if media_playing { 12.0 } else { 2.0 }).bg(eq_col),
        row().w(2.0).h(if media_playing { 9.0 } else { 2.0 }).bg(eq_col),
    ]);
    let media_title_raw = if !sys.media.title.is_empty() {
        sys.media.title.as_str()
    } else {
        "Media"
    };
    let media_artist_raw = sys.media.artist.as_str();
    let media_content_w = estimate_media_content_w(media_title_raw, media_artist_raw);
    let media_overflows = media_content_w > MEDIA_TEXT_VIEWPORT_W;
    let media_unit_w = (media_content_w * 1.04).ceil();
    let marquee_offset = w4_motion.marquee_offset_px(motion, now);
    let marquee_loop = media_overflows && media_playing && motion.enter_ms > 0;

    let build_track_unit = |fixed_w: Option<f32>| {
        let mut unit = row()
            .align_center()
            .gap(8.0)
            .shrink(0.0)
            .child(text(media_title_raw, FontRole::SansMedium, 12.0, v2.text_primary).shrink(0.0));
        if !media_artist_raw.is_empty() {
            unit = unit.child(
                text(media_artist_raw, FontRole::SansRegular, 11.0, v2.text_muted).shrink(0.0),
            );
        }
        if let Some(w) = fixed_w {
            unit = unit.w(w);
        }
        unit
    };

    let media_text_el = if marquee_loop {
        let strip = row()
            .align_center()
            .shrink(0.0)
            .margin_left(-marquee_offset)
            .child(build_track_unit(Some(media_unit_w)))
            .child(row().w(MARQUEE_GAP_PX).h(1.0).shrink(0.0))
            .child(build_track_unit(Some(media_unit_w)));
        row()
            .w(MEDIA_TEXT_VIEWPORT_W)
            .h(logical_h)
            .align_center()
            .clip()
            .shrink(0.0)
            .child(strip)
    } else if media_overflows {
        // When paused/resting with an overflowing title, ellipsize cleanly instead of hard-slicing glyphs.
        let mut paused_unit = row().align_center().gap(8.0).shrink(0.0);
        let max_title_px = if media_artist_raw.is_empty() {
            MEDIA_TEXT_VIEWPORT_W - 8.0
        } else {
            MEDIA_TEXT_VIEWPORT_W - 76.0
        };
        let title_el = text(
            truncate_to_px(media_title_raw, 12.0, max_title_px),
            FontRole::SansMedium,
            12.0,
            v2.text_primary,
        )
        .shrink(0.0);
        paused_unit = paused_unit.child(title_el);
        if !media_artist_raw.is_empty() {
            let title_est = estimate_label_px(
                &truncate_to_px(media_title_raw, 12.0, max_title_px),
                12.0,
            );
            let rem_px = (MEDIA_TEXT_VIEWPORT_W - title_est - 12.0).max(32.0);
            paused_unit = paused_unit.child(
                text(
                    truncate_to_px(media_artist_raw, 11.0, rem_px),
                    FontRole::SansRegular,
                    11.0,
                    v2.text_muted,
                )
                .shrink(0.0),
            );
        }
        row()
            .max_w(MEDIA_TEXT_VIEWPORT_W)
            .h(logical_h)
            .align_center()
            .clip()
            .shrink(0.0)
            .child(paused_unit)
    } else {
        build_track_unit(None)
    };

    let prog_track = v2.hair_soft;
    let mut media_pill = row()
        .h(logical_h)
        .min_w(224.0)
        .max_w(310.0)
        .px(14.0)
        .align_center()
        .justify_center()
        .gap(9.0)
        .clip()
        .hover_bg(album_tint)
        .id(WidgetId::MediaPill)
        .bg_canvas(Arc::new(move |rect, scale, cmds| {
            let phys = rect.snap_physical(scale);
            let ph = snap_hairline_px(2.0, scale);
            let py = phys.y + phys.h - ph;
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: phys.x,
                    y: py,
                    w: phys.w,
                    h: ph,
                },
                color: prog_track,
            });
            let fw = ((phys.w as f32) * media_frac).round() as i32;
            if fw > 0 {
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: phys.x,
                        y: py,
                        w: fw,
                        h: ph,
                    },
                    color: album_v,
                });
            }
        }))
        .child(eq_bars)
        .child(media_text_el);
    if media_open {
        media_pill = media_pill.bg(album_tint);
    }

    // Right Zone: Pinned SNI Tray Icons (Bar-only) + Folded Drawer Chevron + Hardware Cluster + Clock
    let fold_glyph = if config.bar.edge == BarEdge::Top {
        "v"
    } else {
        "^"
    };
    let inline_limit = if compact_vp { 5 } else { 6 };
    let bar_pinned = &pinned_tray[..pinned_tray.len().min(inline_limit)];
    let overflow_pinned = pinned_tray.len().saturating_sub(bar_pinned.len());
    let drawer_count = tray_folded_count + overflow_pinned;
    let show_tray_zone = tray_visible_count > 0 || tray_open;

    let mut tray_zone = row()
        .h(logical_h)
        .px(4.0)
        .align_center()
        .gap(2.0);

    for item in bar_pinned {
        let icon_el = render_tray_icon(
            item,
            tray_icons,
            16.0,
            if item.active {
                v2.text_primary
            } else {
                v2.text_secondary
            },
        );
        let mut item_btn = col()
            .w(26.0)
            .h(logical_h)
            .align_center()
            .justify_center()
            .gap(2.0)
            .hover_bg(v2.elev_sub)
            .shrink(0.0)
            .id(WidgetId::TrayItem(item.id.clone()))
            .child(icon_el);
        if item.active {
            item_btn = item_btn.child(row().w(4.0).h(2.0).bg(v2.sig_vivid));
        }
        tray_zone = tray_zone.child(item_btn);
    }

    if show_tray_zone {
        let chevron_label = if drawer_count > 0 {
            format!("{fold_glyph} {drawer_count}")
        } else {
            fold_glyph.to_string()
        };
        let mut tray_toggle = row()
            .h(logical_h)
            .px(6.0)
            .align_center()
            .justify_center()
            .hover_bg(v2.elev_sub)
            .shrink(0.0)
            .id(WidgetId::Custom("tray".into()))
            .child(text(
                chevron_label,
                FontRole::Mono,
                9.5,
                if tray_open { v2.sig_vivid } else { v2.text_muted },
            ));
        if tray_open {
            tray_toggle =
                apply_active_trigger(tray_toggle, config.bar.edge, v2.tint, v2.sig_vivid);
        }
        tray_zone = tray_zone.child(tray_toggle);
    }

    let vol_str = if muted {
        "MUTE".to_string()
    } else {
        format!("{volume_pct}%")
    };
    let vol_col = if muted || volume_pct > config.controls.overdrive_threshold_pct {
        v2.sig_tertiary
    } else {
        v2.text_primary
    };
    let is_wired = sys.network.connected && sys.network.primary_type.contains("ethernet");
    let (net_icon_key, net_icon_svg, net_icon_col) = if is_wired {
        ("eth", ICON_ETH_SVG, v2.text_secondary)
    } else if sys.network.wifi_enabled && sys.network.connected {
        ("wifi", ICON_WIFI_SVG, v2.text_secondary)
    } else {
        ("wifi", ICON_WIFI_SVG, v2.text_muted)
    };
    let (vol_icon_key, vol_icon_svg, vol_icon_col) = if muted || volume_pct == 0 {
        ("vol-mute", ICON_MUTE_SVG, v2.sig_tertiary)
    } else {
        ("vol", ICON_VOL_SVG, v2.text_secondary)
    };
    let mut ctrl_zone = row()
        .h(logical_h)
        .px(12.0)
        .align_center()
        .gap(12.0)
        .hover_bg(v2.elev_sub)
        .id(WidgetId::StatusCluster)
        .children([
            svg_icon(net_icon_key, net_icon_svg, 14.0, net_icon_col),
            row().align_center().gap(5.0).children([
                svg_icon(vol_icon_key, vol_icon_svg, 14.0, vol_icon_col),
                text(vol_str, FontRole::Mono, 11.5, vol_col),
            ]),
        ]);
    if let Some(pct) = bat_pct {
        let low_alert = !sys.battery.charging && sys.battery.on_battery && pct <= 20;
        let bat_text_col = if low_alert {
            v2.sig_tertiary
        } else {
            v2.text_primary
        };
        ctrl_zone = ctrl_zone.child(row().align_center().gap(5.0).children([
            dynamic_battery_icon(
                pct,
                sys.battery.charging,
                sys.battery.on_battery,
                14.0,
                &v2,
            ),
            text(
                if sys.battery.charging {
                    format!("+{pct}%")
                } else {
                    format!("{pct}%")
                },
                FontRole::Mono,
                11.5,
                bat_text_col,
            ),
        ]));
    }
    if control_open {
        ctrl_zone = apply_active_trigger(ctrl_zone, config.bar.edge, v2.tint, v2.sig_vivid);
    }

    let time_str = now_local.format("%H:%M").to_string();
    let date_str = now_local.format("%a %d").to_string();
    let mut clk_zone = row()
        .h(logical_h)
        .px(13.0)
        .align_center()
        .gap(9.0)
        .hover_bg(v2.elev_sub)
        .id(WidgetId::ClockTrigger)
        .children([
            text(time_str, FontRole::Mono, 13.0, v2.text_primary),
            text(date_str, FontRole::SansRegular, 11.0, v2.text_muted),
            square(4.0, unread_color),
        ]);
    if inbox_open {
        clk_zone = apply_active_trigger(clk_zone, config.bar.edge, v2.tint, v2.sig_vivid);
    }

    if is_tri {
        // Form B: 3 independent 0px floating islands (`1fr | auto | 1fr`, `min-gap: 14px`)
        let left_island = apply_surface_chrome(
            row()
                .h(logical_h)
                .align_center()
                .min_w(0.0)
                .clip()
                .children([
                    start_btn.shrink(0.0),
                    vsep(),
                    ws_wrap.shrink(0.0),
                    vsep(),
                    focus_el,
                ]),
            &v2,
            0.0,
            config.theme.outline_1px,
        )
        .surface_region();

        let mut right_row = row().h(logical_h).align_center().shrink(0.0);
        if show_tray_zone {
            right_row = right_row.children([tray_zone.shrink(0.0), vsep()]);
        }
        right_row = right_row.children([ctrl_zone.shrink(0.0), vsep(), clk_zone.shrink(0.0)]);
        let right_island = apply_surface_chrome(
            right_row,
            &v2,
            0.0,
            config.theme.outline_1px,
        )
        .surface_region();

        let left_wing = row()
            .grow(1.0)
            .basis(0.0)
            .min_w(0.0)
            .h(logical_h)
            .align_stretch()
            .child(left_island);

        let right_wing = row()
            .grow(1.0)
            .basis(0.0)
            .min_w(0.0)
            .h(logical_h)
            .align_stretch()
            .justify_end()
            .child(right_island);

        let mut root = apply_tri_bridge(
            row()
                .w(logical_w)
                .h(logical_h)
                .align_stretch()
                .gap(V2Metrics::BAR_TRI_MIN_GAP_PX),
        );
        if show_media {
            let center_island = apply_surface_chrome(
                row().h(logical_h).align_center().child(media_pill),
                &v2,
                0.0,
                config.theme.outline_1px,
            )
            .shrink(0.0)
            .surface_region();
            root = root.children([left_wing, center_island, right_wing]);
        } else {
            root = root.children([left_wing, right_wing]);
        }
        return root;
    }

    // Form A (Locked Default): Single Detached 0px Architectural Rail (`1fr | auto | 1fr`)
    let left_wing = row()
        .grow(1.0)
        .basis(0.0)
        .min_w(0.0)
        .h(logical_h)
        .align_center()
        .clip()
        .children([
            start_btn.shrink(0.0),
            vsep(),
            ws_wrap.shrink(0.0),
            vsep(),
            focus_el,
        ]);

    let mut right_wing = row()
        .grow(1.0)
        .basis(0.0)
        .min_w(0.0)
        .h(logical_h)
        .align_center()
        .justify_end();
    if show_tray_zone {
        right_wing = right_wing.children([tray_zone.shrink(0.0), vsep()]);
    }
    right_wing = right_wing.children([ctrl_zone.shrink(0.0), vsep(), clk_zone.shrink(0.0)]);

    let mut rail = apply_surface_chrome(
        row().w(logical_w).h(logical_h).align_stretch(),
        &v2,
        V2Metrics::CORNER_TICK_PX,
        config.theme.outline_1px,
    )
    .surface_region();

    if show_media {
        rail = rail.children([left_wing, media_pill.shrink(0.0), right_wing]);
    } else {
        rail = rail.children([left_wing, right_wing]);
    }
    rail
}

#[cfg(test)]
mod tests {
    use super::*;
    use sigv_chroma::{ChromaPolarity, ChromaScheme, static_preset};

    fn mk_ws(count: u8, focused: u8) -> Vec<WorkspaceInfo> {
        (1..=count)
            .map(|idx| WorkspaceInfo {
                id: u64::from(idx),
                idx,
                name: None,
                output: "eDP-1".into(),
                is_active: idx == focused,
                is_focused: idx == focused,
                window_count: 1,
                active_window_id: None,
            })
            .collect()
    }

    #[test]
    fn vernier_window_slides_over_nine_workspaces() {
        let ws = mk_ws(9, 1);
        let w1 = compute_vernier_window(&ws, 5);
        assert_eq!(w1.slots.iter().map(|w| w.idx).collect::<Vec<_>>(), vec![1, 2, 3, 4, 5]);
        assert_eq!(w1.prev_hidden, 0);
        assert_eq!(w1.next_hidden, 4);
        assert!(w1.next_has_occ);

        let ws_mid = mk_ws(9, 5);
        let w5 = compute_vernier_window(&ws_mid, 5);
        assert_eq!(w5.slots.iter().map(|w| w.idx).collect::<Vec<_>>(), vec![3, 4, 5, 6, 7]);
        assert_eq!(w5.prev_hidden, 2);
        assert_eq!(w5.next_hidden, 2);
        assert!(w5.prev_has_occ);
        assert!(w5.next_has_occ);
    }

    #[test]
    fn wheel_debounce_prevents_runaway_scrolling() {
        let mut w4 = W4MotionState::default();
        let t0 = Instant::now();
        assert_eq!(w4.consume_wheel_delta(48.0, t0), 1);
        assert_eq!(w4.consume_wheel_delta(48.0, t0 + Duration::from_millis(50)), 0);
        assert_eq!(w4.consume_wheel_delta(-48.0, t0 + Duration::from_millis(160)), -1);
    }

    #[test]
    fn dynamic_workspace_append_keeps_blade_aligned_on_same_workspace() {
        let mut w4 = W4MotionState::default();
        let motion = MotionSpec::default();
        let t0 = Instant::now();

        let ws8 = mk_ws(8, 8);
        w4.observe_workspaces(&ws8, 5, motion, t0);
        assert!((w4.current_blade_slot_offset(motion, t0) - 4.0).abs() < 0.001);

        let ws9 = mk_ws(9, 8);
        let t1 = t0 + Duration::from_millis(50);
        w4.observe_workspaces(&ws9, 5, motion, t1);
        assert!((w4.current_blade_slot_offset(motion, t1) - 3.0).abs() < 0.001);
        assert!(!w4.is_gliding(motion, t1));
    }

    #[test]
    fn horizontal_bar_centers_media_pill_in_both_form_a_and_form_b() {
        let tokens = static_preset(ChromaScheme::Obsidian)
            .for_polarity(ChromaPolarity::Dark)
            .clone();
        let comp = CompositorSnapshot {
            backend_name: "mock".into(),
            workspaces: mk_ws(4, 1),
            windows: Vec::new(),
            focused_window_app_id: Some("kitty".into()),
            focused_window_title: Some(
                "Very long window title that must never push the centered media pill off axis"
                    .into(),
            ),
        };
        let mut sys = SystemSnapshot::default();
        sys.media.title = "Aruarian Dance".into();
        sys.media.artist = "Nujabes".into();
        sys.media.status = PlaybackStatus::Playing;
        let mapped = BTreeSet::new();
        let w4 = W4MotionState::default();
        let motion = MotionSpec::default();
        let now = Instant::now();
        let mut engine = sigv_render::atlas::TextAndAtlasEngine::new();

        for form in [BarForm::Rail, BarForm::TriIsland] {
            let mut cfg = SigvConfig::default();
            cfg.bar.form = form;
            for bar_w in [1252.0_f32, 1892.0_f32] {
                let tray_icons = TrayIconMap::new();
                let root = build_sigv_bar(
                    &cfg, &tokens, &tokens, &comp, &sys, &tray_icons, 68, false, &mapped, &w4,
                    motion, 0, bar_w, 38.0, now,
                );
                let scene = sigv_render::layout::compute_scene(
                    root,
                    Some(bar_w),
                    Some(38.0),
                    1.0,
                    None,
                    &mut engine,
                );
                let pill = scene
                    .hits
                    .iter()
                    .find(|h| h.id == WidgetId::MediaPill)
                    .expect("media pill hit rect");
                let pill_center = pill.rect.x + pill.rect.w * 0.5;
                assert!(
                    (pill_center - bar_w * 0.5).abs() <= 1.0,
                    "{form:?}: media pill center {pill_center} != bar midpoint {} for width {bar_w}",
                    bar_w * 0.5
                );
                if form == BarForm::Rail {
                    assert_eq!(scene.surface_regions.len(), 1);
                } else {
                    assert_eq!(scene.surface_regions.len(), 3);
                    // Verify exposed live wallpaper gaps between islands (>= 14px)
                    let left = scene.surface_regions[0];
                    let mid = scene.surface_regions[1];
                    let right = scene.surface_regions[2];
                    assert!(mid.x - (left.x + left.w) >= 13.5);
                    assert!(right.x - (mid.x + mid.w) >= 13.5);
                }
            }
        }
    }

    #[test]
    fn form_b_unmaps_center_island_completely_when_media_idle() {
        let mut cfg = SigvConfig::default();
        cfg.bar.form = BarForm::TriIsland;
        let tokens = static_preset(ChromaScheme::Obsidian)
            .for_polarity(ChromaPolarity::Dark)
            .clone();
        let comp = CompositorSnapshot {
            backend_name: "mock".into(),
            workspaces: mk_ws(5, 2),
            windows: Vec::new(),
            focused_window_app_id: Some("zed".into()),
            focused_window_title: Some("bar.rs".into()),
        };
        let sys = SystemSnapshot::default(); // title empty, Stopped -> Idle
        let mapped = BTreeSet::new();
        let w4 = W4MotionState::default();
        let motion = MotionSpec::default();
        let mut engine = sigv_render::atlas::TextAndAtlasEngine::new();

        let tray_icons = TrayIconMap::new();
        let root = build_sigv_bar(
            &cfg,
            &tokens,
            &tokens,
            &comp,
            &sys,
            &tray_icons,
            68,
            false,
            &mapped,
            &w4,
            motion,
            0,
            1892.0,
            38.0,
            Instant::now(),
        );
        let scene = sigv_render::layout::compute_scene(
            root,
            Some(1892.0),
            Some(38.0),
            1.0,
            None,
            &mut engine,
        );
        assert_eq!(scene.surface_regions.len(), 2, "only Left & Right islands should map when media is idle");
        assert!(
            !scene.hits.iter().any(|h| h.id == WidgetId::MediaPill),
            "no empty MediaPill hit rect allowed when idle"
        );
    }

    #[test]
    fn long_cjk_media_scrolls_smoothly_and_stays_zero_idle_when_paused_or_short() {
        let mut w4 = W4MotionState::default();
        let motion = MotionSpec::default();
        let t0 = Instant::now();

        // Short track never scrolls (Zero-Idle)
        w4.observe_media("Aruarian Dance", "Nujabes", true, BarEdge::Bottom, t0);
        assert!(!w4.is_marquee_scrolling(motion, t0 + Duration::from_secs(3)));
        assert_eq!(w4.marquee_offset_px(motion, t0 + Duration::from_secs(3)), 0.0);
        assert!(w4.marquee_wake_ms(motion, t0).is_none());

        // Long CJK track rests for 2s hold with a one-shot wake timer, then scrolls smoothly
        let long_jp = "【自然環境音】海の波音・波打ち際のちゃぷちゃぷ優しい水の音";
        w4.observe_media(long_jp, "Sound Art of Nature", true, BarEdge::Bottom, t0);
        assert!(!w4.is_marquee_scrolling(motion, t0 + Duration::from_millis(500)));
        assert_eq!(w4.marquee_offset_px(motion, t0 + Duration::from_millis(500)), 0.0);
        assert!(w4.marquee_wake_ms(motion, t0 + Duration::from_millis(500)).is_some());

        let t_mid = t0 + Duration::from_millis(4500);
        assert!(w4.is_marquee_scrolling(motion, t_mid));
        assert!(w4.marquee_offset_px(motion, t_mid) > 60.0);

        // Render offscreen visual self-check PNG at hold (t=0) and mid-scroll (t=4.5s)
        if let Ok(mut renderer) = sigv_render::snapshot::OffscreenRenderer::new() {
            let cfg = SigvConfig::default();
            let tokens = sigv_chroma::static_preset(sigv_chroma::ChromaScheme::Obsidian)
                .for_polarity(sigv_chroma::ChromaPolarity::Dark)
                .clone();
            let comp = CompositorSnapshot {
                backend_name: "mock".into(),
                workspaces: mk_ws(5, 1),
                windows: Vec::new(),
                focused_window_app_id: Some("firefox".into()),
                focused_window_title: Some("YouTube".into()),
            };
            let mut sys = SystemSnapshot::default();
            sys.media.status = PlaybackStatus::Playing;
            sys.media.title = long_jp.into();
            sys.media.artist = "Sound Art of Nature".into();
            sys.media.position_us = 187_000_000;
            sys.media.length_us = 3_616_000_000;
            let mapped = BTreeSet::new();

            let tray_icons = TrayIconMap::new();
            let bar_hold = build_sigv_bar(
                &cfg, &tokens, &tokens, &comp, &sys, &tray_icons, 68, false, &mapped, &w4, motion,
                0, 1400.0, 38.0, t0,
            );
            let bar_mid = build_sigv_bar(
                &cfg, &tokens, &tokens, &comp, &sys, &tray_icons, 68, false, &mapped, &w4, motion,
                0, 1400.0, 38.0, t_mid,
            );
            let sheet = col().w(1440.0).h(120.0).p(20.0).gap(16.0).children([bar_hold, bar_mid]);
            let out = std::path::PathBuf::from("/tmp/sigv-bar-marquee-check.png");
            renderer
                .render_element_to_png(
                    sheet,
                    1440,
                    120,
                    1.25,
                    Rgba8::rgb(12, 14, 18),
                    sigv_render::layout::SceneInteraction::default(),
                    &out,
                )
                .expect("render bar marquee png");
        }

        // Pausing immediately halts scrolling back to Zero-Idle
        w4.observe_media(long_jp, "Sound Art of Nature", false, BarEdge::Bottom, t_mid);
        assert!(!w4.is_marquee_scrolling(motion, t_mid + Duration::from_secs(1)));
        assert!(w4.marquee_wake_ms(motion, t_mid + Duration::from_secs(1)).is_none());
    }

    #[test]
    fn dynamic_battery_icon_scales_fill_width_and_applies_semantic_colors() {
        let tokens = static_preset(ChromaScheme::Obsidian)
            .for_polarity(ChromaPolarity::Dark)
            .clone();
        let cfg = SigvConfig::default();
        let v2 = V2Tokens::from_polarity(
            &tokens,
            cfg.theme.polarity,
            cfg.theme.material,
            cfg.theme.grain_opacity,
        );
        let mut engine = sigv_render::atlas::TextAndAtlasEngine::new();
        let extract_fill = |pct: u32, charging: bool, on_battery: bool, engine: &mut sigv_render::atlas::TextAndAtlasEngine| {
            let el = dynamic_battery_icon(pct, charging, on_battery, 14.0, &v2);
            let scene = sigv_render::layout::compute_scene(el, Some(16.0), Some(14.0), 2.0, None, engine);
            let quads: Vec<(i32, Rgba8)> = scene
                .commands
                .iter()
                .filter_map(|cmd| match cmd {
                    PaintCmd::SolidQuad { rect, color } => Some((rect.w, *color)),
                    _ => None,
                })
                .collect();
            quads
        };

        let q0 = extract_fill(0, false, true, &mut engine);
        let q15 = extract_fill(15, false, true, &mut engine);
        let q50 = extract_fill(50, false, true, &mut engine);
        let q100 = extract_fill(100, false, true, &mut engine);
        let q_chg = extract_fill(60, true, false, &mut engine);

        assert_eq!(q0.len(), 5, "0% draws shell + cap only (no fill quad)");
        assert_eq!(q15.len(), 6);
        assert_eq!(q50.len(), 6);
        assert_eq!(q100.len(), 6);
        assert!(q15[5].0 < q50[5].0 && q50[5].0 < q100[5].0);
        assert_eq!(q15[5].1, v2.sig_tertiary, "low battery uses alert color");
        assert_eq!(q_chg[5].1, v2.sig_vivid, "charging uses vivid accent");
    }

    #[test]
    fn multi_output_bar_filters_workspaces_per_monitor() {
        let workspaces = vec![
            WorkspaceInfo {
                id: 1,
                idx: 1,
                name: None,
                output: "HDMI-A-1".into(),
                is_active: true,
                is_focused: false,
                window_count: 1,
                active_window_id: Some(10),
            },
            WorkspaceInfo {
                id: 2,
                idx: 2,
                name: None,
                output: "HDMI-A-1".into(),
                is_active: false,
                is_focused: false,
                window_count: 0,
                active_window_id: None,
            },
            WorkspaceInfo {
                id: 3,
                idx: 1,
                name: None,
                output: "eDP-1".into(),
                is_active: false,
                is_focused: false,
                window_count: 1,
                active_window_id: Some(20),
            },
            WorkspaceInfo {
                id: 4,
                idx: 2,
                name: None,
                output: "eDP-1".into(),
                is_active: true,
                is_focused: true,
                window_count: 1,
                active_window_id: Some(21),
            },
        ];

        let edp = workspaces_for_output(&workspaces, Some("eDP-1"));
        assert_eq!(edp.iter().map(|w| w.id).collect::<Vec<_>>(), vec![3, 4]);
        assert_eq!(edp.iter().filter(|w| w.is_active).count(), 1);

        let hdmi = workspaces_for_output(&workspaces, Some("HDMI-A-1"));
        assert_eq!(hdmi.iter().map(|w| w.id).collect::<Vec<_>>(), vec![1, 2]);
        assert_eq!(hdmi.iter().filter(|w| w.is_active).count(), 1);
    }
}
