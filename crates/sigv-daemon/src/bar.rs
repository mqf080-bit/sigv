//! SIGV live `sigv-bar` surface builder 1:1 aligned with Stage 2 `surfaces.css` & `sim.js`:
//! - Bottom 38px (default) / Top 38px / Left 48px full mirror
//! - Start monochrome distro trigger (`padding: 0 18px`, `16px` Symbols Nerd Font)
//! - True `W4` Leica Vernier workspace scale with `140ms` wheel/touchpad debounce,
//!   clickable overflow step counters (`‹ N` / `N ›`), and smooth `160ms` `SIGV Expo`
//!   `ws-blade` & `ws-track` glide animation (zero-idle when settled)
//! - Focus identity (`app_name · truncated_title`)
//! - 3-zone End cluster (`IME + Tray fold` | `Wi-Fi · Volume · Battery` | `HH:MM + Day + 5x5 ■`)

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Local;
use sigv_chroma::{ChromaMaterial, ChromaScheme, PolarityTokens, Rgba8};
use sigv_config::{BarEdge, Material, Polarity, SigvConfig};
use sigv_ipc::{CompositorSnapshot, WorkspaceInfo};
use sigv_motion::MotionSpec;
use sigv_render::atlas::FontRole;
use sigv_render::layout::{
    Element, PaintCmd, WidgetId, canvas, col, row, spacer, square, svg_icon, text,
};
use sigv_render::{LogicalRect, PhysicalRect, snap_hairline_px};
use sigv_sys::{PlaybackStatus, SystemSnapshot};

const SIGV_MARK_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="2" y="2" width="12" height="12"/>
  <rect x="5" y="5" width="2" height="6" fill="#ffffff" stroke="none"/>
  <rect x="9" y="5" width="2" height="2" fill="#ffffff" stroke="none"/>
</svg>"##;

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

const ICON_BAT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="1.5" y="4" width="11.5" height="8"/>
  <rect x="13.5" y="6.2" width="1.5" height="3.6" fill="#ffffff" stroke="none"/>
  <rect x="3.5" y="6" width="6" height="4" fill="#ffffff" stroke="none"/>
</svg>"##;

const ICON_PROXY_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="2.5" y="2.5" width="11" height="11"/>
  <line x1="2.5" y1="8" x2="13.5" y2="8"/>
  <line x1="8" y1="2.5" x2="8" y2="13.5"/>
</svg>"##;

const ICON_SHIELD_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M8 2 L13 4 V8.5 L8 13.5 L3 8.5 V4 Z"/>
</svg>"##;

/// Stateful W4 Leica Vernier motion & wheel/touchpad debounce controller (`sim.js` parity).
#[derive(Debug)]
pub struct W4MotionState {
    last_focused_idx: Option<u8>,
    from_slot_offset: f32,
    to_slot_offset: f32,
    glide_started: Instant,
    gliding: bool,
    last_wheel_step: Instant,
    wheel_accum: f64,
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
        // Discrete mouse wheel gives +-1.0; smooth touchpad gives fractional deltas.
        self.wheel_accum += delta_y;
        if self.wheel_accum.abs() < 0.85 {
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

fn distro_glyph(mark: &str) -> Option<&'static str> {
    match mark.trim().to_ascii_lowercase().as_str() {
        "arch" => Some("\u{f303}"),
        "nixos" | "nix" => Some("\u{f313}"),
        "fedora" => Some("\u{f30a}"),
        "debian" => Some("\u{f306}"),
        "ubuntu" => Some("\u{f31b}"),
        "endeavour" => Some("\u{f322}"),
        "cachyos" | "gentoo" => Some("\u{f30d}"),
        "sigv" => None,
        _ => Some("\u{f303}"),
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

fn read_sysfs_battery_pct() -> Option<u32> {
    let ps_dir = Path::new("/sys/class/power_supply");
    let entries = fs::read_dir(ps_dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with("BAT")
            && let Ok(raw) = fs::read_to_string(entry.path().join("capacity"))
            && let Ok(pct) = raw.trim().parse::<u32>()
        {
            return Some(pct.min(100));
        }
    }
    None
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

/// Build the full declarative `sigv-bar` tree 1:1 aligned with Stage 2 `surfaces.css` + `sim.js`.
#[allow(clippy::too_many_arguments)]
pub fn build_sigv_bar(
    config: &SigvConfig,
    tokens: &PolarityTokens,
    album_tokens: &PolarityTokens,
    compositor: &CompositorSnapshot,
    sys: &SystemSnapshot,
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
    let dark = config.theme.polarity == Polarity::Dark;
    let material = match config.theme.material {
        Material::Blur => ChromaMaterial::Blur,
        Material::Matte => ChromaMaterial::Matte,
    };
    let palette = tokens.to_palette(ChromaScheme::Vivid, material);

    let tint = if dark {
        tokens.sig_soft.with_alpha_f32(0.095)
    } else {
        tokens.sig_soft.with_alpha_f32(0.66)
    };
    let elev_sub = if dark {
        Rgba8::rgba(255, 255, 255, 12)
    } else {
        Rgba8::rgba(12, 16, 24, 12)
    };
    let hair = tokens.border_hairline;

    let vertical = config.bar.edge == BarEdge::Left;
    let now_local = Local::now();

    let launcher_open = mapped_surfaces.contains("sigv-launcher");
    let control_open = mapped_surfaces.contains("sigv-control");
    let inbox_open = mapped_surfaces.contains("sigv-inbox");
    let tray_open = mapped_surfaces.contains("sigv-tray");
    let media_open = mapped_surfaces.contains("sigv-media");

    let mut root = if vertical {
        col().w(logical_w).h(logical_h).align_stretch()
    } else {
        row().w(logical_w).h(logical_h).align_stretch()
    };
    root = root.bg(palette.surface_base);

    if config.theme.outline_1px {
        root = match config.bar.edge {
            BarEdge::Bottom => root.border_top(1.0, tokens.outline),
            BarEdge::Top => root.border_bottom(1.0, tokens.outline),
            BarEdge::Left => root.border_right(1.0, tokens.outline),
        };
    }

    // 1. Start trigger (.b-start)
    let mark_color = if launcher_open {
        tokens.sig_vivid
    } else {
        tokens.text_primary
    };
    let mark_el = match distro_glyph(&config.bar.distro_mark) {
        Some(g) => text(g, FontRole::Symbols, 16.0, mark_color),
        None => svg_icon("sigv-mark", SIGV_MARK_SVG, 15.0, mark_color),
    };
    let mut start_btn = if vertical {
        col().w(logical_w).h(44.0).align_center().justify_center()
    } else {
        row().h(logical_h).px(18.0).align_center().justify_center()
    };
    start_btn = start_btn
        .hover_bg(elev_sub)
        .id(WidgetId::DistroMenu)
        .child(mark_el);
    if launcher_open {
        start_btn = start_btn.bg(tint);
        start_btn = match config.bar.edge {
            BarEdge::Bottom => start_btn.border_top(2.0, tokens.sig_vivid),
            BarEdge::Top => start_btn.border_bottom(2.0, tokens.sig_vivid),
            BarEdge::Left => start_btn.border_right(2.0, tokens.sig_vivid),
        };
    }

    // 2. W4 Sliding Leica Vernier Aperture with 160ms smooth blade glide + overflow step buttons
    let vernier = compute_vernier_window(&compositor.workspaces, config.bar.vernier_slots);
    let blade_slot_f = w4_motion.current_blade_slot_offset(motion, now);
    let blade_col = tokens.sig_vivid;

    let mut ws_wrap = if vertical {
        col()
            .w(logical_w)
            .py(8.0)
            .align_center()
            .gap(4.0)
            .id(WidgetId::WorkspaceRail)
    } else {
        row()
            .h(logical_h)
            .px(10.0)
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
                .w(22.0)
                .h(24.0)
                .align_center()
                .justify_center()
                .hover_bg(elev_sub)
                .id(WidgetId::WorkspaceStep(-1))
                .child(text(
                    ov_txt,
                    FontRole::Mono,
                    9.5,
                    if vernier.prev_has_occ {
                        tokens.text_primary
                    } else {
                        tokens.text_secondary
                    },
                )),
        );
    }

    // Sliding 2px Signal Blade indicator rail smoothly interpolating across active slot positions
    let is_gliding = w4_motion.is_gliding(motion, now);
    let slot_count = vernier.slots.len().max(1);
    let mut track = if vertical {
        col().align_center().gap(6.0)
    } else {
        row().align_center().gap(8.0)
    };

    for (pos, ws) in vernier.slots.iter().enumerate() {
        let active = ws.is_focused || ws.is_active;
        let occupied = ws.window_count > 0;
        let label = format!("{:02}", ws.idx);
        let dist = (blade_slot_f - pos as f32).abs();
        let glide_offset = if is_gliding {
            (blade_slot_f - pos as f32).clamp(-1.0, 1.0)
        } else {
            0.0
        };

        let slot = if vertical {
            if active {
                // Smoothly gliding 22x2px horizontal blade above active numeral
                let blade_canvas = canvas(Arc::new(move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
                    let phys = rect.snap_physical(scale);
                    let bw = snap_hairline_px(22.0, scale);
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
                }))
                .w(36.0)
                .h(3.0);

                col()
                    .w(36.0)
                    .h(28.0)
                    .align_center()
                    .justify_center()
                    .gap(3.0)
                    .hover_bg(elev_sub)
                    .id(WidgetId::WorkspaceSlot(ws.idx))
                    .children([
                        blade_canvas,
                        text(label, FontRole::Mono, 12.0, tokens.text_primary),
                    ])
            } else {
                let tick_w = if occupied { 12.0 } else { 6.0 };
                let tick_col = if occupied { tokens.text_secondary } else { hair };
                row()
                    .w(36.0)
                    .h(14.0)
                    .align_center()
                    .justify_center()
                    .hover_bg(elev_sub)
                    .id(WidgetId::WorkspaceSlot(ws.idx))
                    .child(row().w(tick_w).h(1.0).bg(tick_col))
            }
        } else if active {
            // Smoothly gliding 2x22px vertical sig-vivid Signal Blade + bold 12px Mono numeral
            let blade_canvas = canvas(Arc::new(move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
                let phys = rect.snap_physical(scale);
                let bw = snap_hairline_px(2.0, scale);
                let bh = snap_hairline_px(22.0, scale);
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
            }))
            .w(2.0)
            .h(24.0);

            let _ = (dist, slot_count);
            row()
                .w(34.0)
                .h(26.0)
                .align_center()
                .gap(6.0)
                .hover_bg(elev_sub)
                .id(WidgetId::WorkspaceSlot(ws.idx))
                .children([
                    blade_canvas,
                    text(label, FontRole::Mono, 12.0, tokens.text_primary),
                ])
        } else {
            let tick_h = if occupied { 12.0 } else { 6.0 };
            let tick_col = if occupied { tokens.text_secondary } else { hair };
            row()
                .w(14.0)
                .h(26.0)
                .align_center()
                .justify_center()
                .hover_bg(elev_sub)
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
                .w(22.0)
                .h(24.0)
                .align_center()
                .justify_center()
                .hover_bg(elev_sub)
                .id(WidgetId::WorkspaceStep(1))
                .child(text(
                    ov_txt,
                    FontRole::Mono,
                    9.5,
                    if vernier.next_has_occ {
                        tokens.text_primary
                    } else {
                        tokens.text_secondary
                    },
                )),
        );
    }

    let bat_pct = if sys.battery.percentage > 0.0 {
        sys.battery.percentage.round() as u32
    } else {
        read_sysfs_battery_pct().unwrap_or(82)
    };
    let tray_count = sys.tray_items.len();
    let has_media = !sys.media.title.is_empty();
    let media_playing = sys.media.status == PlaybackStatus::Playing;
    let media_frac = if sys.media.length_us > 0 {
        (sys.media.position_us as f64 / sys.media.length_us as f64).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let album_v = album_tokens.sig_vivid;
    let album_tint = if dark {
        album_tokens.sig_soft.with_alpha_f32(0.14)
    } else {
        album_tokens.sig_soft.with_alpha_f32(0.66)
    };
    let unread_color = if unread_count > 0 {
        tokens.sig_vivid
    } else {
        tokens.sig_vivid.with_alpha_f32(0.45)
    };

    if vertical {
        let ime_chip = row()
            .px(6.0)
            .py(2.0)
            .bg(elev_sub)
            .align_center()
            .justify_center()
            .child(text("EN", FontRole::SansMedium, 10.5, tokens.text_primary));

        let mut media_vert = col()
            .w(logical_w)
            .h(42.0)
            .align_center()
            .justify_center()
            .gap(4.0)
            .hover_bg(elev_sub)
            .id(WidgetId::MediaPill)
            .children([
                row().align_center().gap(2.0).children([
                    row().w(2.0).h(if media_playing { 8.0 } else { 3.0 }).bg(album_v),
                    row().w(2.0).h(if media_playing { 12.0 } else { 3.0 }).bg(album_v),
                    row().w(2.0).h(if media_playing { 6.0 } else { 3.0 }).bg(album_v),
                ]),
                row().w(22.0).h(2.0).bg(hair).child(
                    row().w((22.0 * media_frac).max(2.0)).h(2.0).bg(album_v),
                ),
            ]);
        if media_open {
            media_vert = media_vert.bg(album_tint).border_right(2.0, album_v);
        }

        let ctrl_col = col()
            .w(logical_w)
            .py(10.0)
            .align_center()
            .gap(10.0)
            .hover_bg(elev_sub)
            .id(WidgetId::StatusCluster)
            .children([
                svg_icon("wifi", ICON_WIFI_SVG, 15.0, tokens.text_secondary),
                svg_icon("vol", ICON_VOL_SVG, 15.0, tokens.text_secondary),
                svg_icon("bat", ICON_BAT_SVG, 15.0, tokens.text_secondary),
            ]);

        let hh = now_local.format("%H").to_string();
        let mm = now_local.format("%M").to_string();
        let day_num = now_local.format("%d").to_string();
        let clock_col = col()
            .w(logical_w)
            .py(12.0)
            .align_center()
            .gap(3.0)
            .hover_bg(elev_sub)
            .id(WidgetId::ClockTrigger)
            .children([
                text(hh, FontRole::Mono, 13.0, tokens.text_primary),
                text(mm, FontRole::Mono, 13.0, tokens.text_primary),
                text(day_num, FontRole::Mono, 10.5, tokens.text_muted),
                square(5.0, unread_color),
            ]);

        root = root.children([
            start_btn,
            ws_wrap,
            spacer(),
            media_vert,
            row().w(16.0).h(1.0).bg(hair),
            ime_chip,
            row().w(16.0).h(1.0).bg(hair),
            ctrl_col,
            row().w(16.0).h(1.0).bg(hair),
            clock_col,
        ]);
    } else {
        let app_name = clean_app_label(compositor.focused_window_app_id.as_deref());
        let win_title = compositor
            .focused_window_title
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(|t| truncate_chars(t, 36))
            .unwrap_or_else(|| "Desktop".to_string());

        let focus_el = row()
            .h(logical_h)
            .px(16.0)
            .align_center()
            .gap(8.0)
            .children([
                text(app_name, FontRole::SansMedium, 12.5, tokens.text_primary),
                text("·", FontRole::SansRegular, 12.0, tokens.text_muted),
                text(win_title, FontRole::SansRegular, 12.5, tokens.text_muted),
            ]);

        // Centered Media Capsule colored by independent Per-Track Album Chroma (Zero-Idle static EQ)
        let eq_col = if media_playing {
            album_v
        } else {
            album_v.with_alpha_f32(0.45)
        };
        let eq_bars = row().h(10.0).align_center().gap(2.0).children([
            row().w(2.0).h(if media_playing { 6.0 } else { 2.0 }).bg(eq_col),
            row().w(2.0).h(if media_playing { 10.0 } else { 2.0 }).bg(eq_col),
            row().w(2.0).h(if media_playing { 4.0 } else { 2.0 }).bg(eq_col),
            row().w(2.0).h(if media_playing { 8.0 } else { 2.0 }).bg(eq_col),
        ]);
        let media_label = if has_media {
            truncate_chars(&sys.media.title, 20)
        } else {
            "Media".to_string()
        };
        let media_artist = if !sys.media.artist.is_empty() {
            truncate_chars(&sys.media.artist, 14)
        } else {
            String::new()
        };
        let mut media_pill = row()
            .h(logical_h)
            .px(14.0)
            .align_center()
            .gap(9.0)
            .hover_bg(elev_sub)
            .id(WidgetId::MediaPill)
            .child(eq_bars)
            .child(text(media_label, FontRole::SansMedium, 12.0, tokens.text_primary));
        if !media_artist.is_empty() {
            media_pill = media_pill
                .child(text("·", FontRole::SansRegular, 11.5, tokens.text_muted))
                .child(text(media_artist, FontRole::SansRegular, 11.5, tokens.text_muted));
        }
        media_pill = media_pill.child(
            row()
                .w(44.0)
                .h(2.0)
                .bg(hair)
                .child(row().w((44.0 * media_frac).max(2.0)).h(2.0).bg(album_v)),
        );
        if media_open {
            media_pill = media_pill.bg(album_tint);
            media_pill = match config.bar.edge {
                BarEdge::Bottom => media_pill.border_top(2.0, album_v),
                BarEdge::Top => media_pill.border_bottom(2.0, album_v),
                BarEdge::Left => media_pill,
            };
        }

        let vsep = || row().w(1.0).h(12.0).bg(hair).shrink(0.0);

        let fold_glyph = if config.bar.edge == BarEdge::Top { "v" } else { "^" };
        let mut tray_zone = row()
            .h(logical_h)
            .px(12.0)
            .align_center()
            .gap(10.0)
            .hover_bg(elev_sub)
            .id(WidgetId::Custom("tray".into()))
            .children([
                row()
                    .px(6.0)
                    .py(2.0)
                    .bg(elev_sub)
                    .align_center()
                    .justify_center()
                    .child(text("EN", FontRole::SansMedium, 11.0, tokens.text_primary)),
                svg_icon("proxy", ICON_PROXY_SVG, 14.0, tokens.sig_secondary),
                svg_icon("shield", ICON_SHIELD_SVG, 14.0, tokens.text_secondary),
                text(
                    format!("{fold_glyph} {tray_count}"),
                    FontRole::Mono,
                    10.0,
                    if tray_open { tokens.sig_vivid } else { tokens.text_muted },
                ),
            ]);
        if tray_open {
            tray_zone = tray_zone.bg(tint);
            tray_zone = match config.bar.edge {
                BarEdge::Bottom => tray_zone.border_top(2.0, tokens.sig_vivid),
                BarEdge::Top => tray_zone.border_bottom(2.0, tokens.sig_vivid),
                BarEdge::Left => tray_zone,
            };
        }

        let vol_str = if muted {
            "MUTE".to_string()
        } else {
            format!("{volume_pct}")
        };
        let vol_col = if muted || volume_pct > config.controls.overdrive_threshold_pct {
            tokens.sig_tertiary
        } else {
            tokens.text_primary
        };
        let mut ctrl_zone = row()
            .h(logical_h)
            .px(14.0)
            .align_center()
            .gap(14.0)
            .hover_bg(elev_sub)
            .id(WidgetId::StatusCluster)
            .children([
                svg_icon(
                    "wifi",
                    ICON_WIFI_SVG,
                    15.0,
                    if sys.network.wifi_enabled {
                        tokens.text_secondary
                    } else {
                        tokens.text_muted
                    },
                ),
                row().align_center().gap(5.0).children([
                    svg_icon("vol", ICON_VOL_SVG, 15.0, tokens.text_secondary),
                    text(vol_str, FontRole::Mono, 12.0, vol_col),
                ]),
                row().align_center().gap(5.0).children([
                    svg_icon("bat", ICON_BAT_SVG, 15.0, tokens.text_secondary),
                    text(
                        if sys.battery.charging {
                            format!("+{bat_pct}%")
                        } else {
                            format!("{bat_pct}%")
                        },
                        FontRole::Mono,
                        12.0,
                        tokens.text_primary,
                    ),
                ]),
            ]);
        if control_open {
            ctrl_zone = ctrl_zone.bg(tint);
            ctrl_zone = match config.bar.edge {
                BarEdge::Bottom => ctrl_zone.border_top(2.0, tokens.sig_vivid),
                BarEdge::Top => ctrl_zone.border_bottom(2.0, tokens.sig_vivid),
                BarEdge::Left => ctrl_zone,
            };
        }

        let time_str = now_local.format("%H:%M").to_string();
        let date_str = now_local.format("%a %d").to_string();
        let mut clk_zone = row()
            .h(logical_h)
            .px(16.0)
            .align_center()
            .gap(10.0)
            .hover_bg(elev_sub)
            .id(WidgetId::ClockTrigger)
            .children([
                text(time_str, FontRole::Mono, 14.0, tokens.text_primary),
                text(date_str, FontRole::SansRegular, 11.5, tokens.text_muted),
                square(5.0, unread_color),
            ]);
        if inbox_open {
            clk_zone = clk_zone.bg(tint);
            clk_zone = match config.bar.edge {
                BarEdge::Bottom => clk_zone.border_top(2.0, tokens.sig_vivid),
                BarEdge::Top => clk_zone.border_bottom(2.0, tokens.sig_vivid),
                BarEdge::Left => clk_zone,
            };
        }

        // True 3-column symmetric flex layout (1fr | auto | 1fr) so `media_pill` locks to
        // pixel-exact screen center directly below `sigv-media` regardless of title/cluster width.
        let left_wing = row()
            .grow(1.0)
            .basis(0.0)
            .min_w(0.0)
            .h(logical_h)
            .align_center()
            .clip()
            .children([start_btn.shrink(0.0), ws_wrap.shrink(0.0), focus_el]);

        let right_wing = row()
            .grow(1.0)
            .basis(0.0)
            .h(logical_h)
            .align_center()
            .justify_end()
            .children([
                row().h(logical_h).align_center().shrink(0.0).child(vsep()),
                tray_zone.shrink(0.0),
                row().h(logical_h).align_center().shrink(0.0).child(vsep()),
                ctrl_zone.shrink(0.0),
                row().h(logical_h).align_center().shrink(0.0).child(vsep()),
                clk_zone.shrink(0.0),
            ]);

        root = root.children([left_wing, media_pill.shrink(0.0), right_wing]);
    }

    root
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(w4.consume_wheel_delta(1.0, t0), 1);
        // Within 140ms cooldown -> ignored
        assert_eq!(w4.consume_wheel_delta(1.0, t0 + Duration::from_millis(50)), 0);
        // After 140ms cooldown -> fires again
        assert_eq!(w4.consume_wheel_delta(-1.0, t0 + Duration::from_millis(160)), -1);
    }

    #[test]
    fn dynamic_workspace_append_keeps_blade_aligned_on_same_workspace() {
        let mut w4 = W4MotionState::default();
        let motion = MotionSpec::default();
        let t0 = Instant::now();

        // Focused on workspace 8 (last slot, pos = 4 inside 5-slot vernier [4..=8])
        let ws8 = mk_ws(8, 8);
        w4.observe_workspaces(&ws8, 5, motion, t0);
        assert!((w4.current_blade_slot_offset(motion, t0) - 4.0).abs() < 0.001);

        // Opening a window on workspace 8 causes Niri to append empty workspace 9,
        // shifting workspace 8 from pos = 4 to pos = 3 inside [5..=9] while focus stays on 8.
        let ws9 = mk_ws(9, 8);
        let t1 = t0 + Duration::from_millis(50);
        w4.observe_workspaces(&ws9, 5, motion, t1);
        assert!((w4.current_blade_slot_offset(motion, t1) - 3.0).abs() < 0.001);
        assert!(!w4.is_gliding(motion, t1));
    }

    #[test]
    fn horizontal_bar_centers_media_pill_at_exact_screen_midpoint() {
        let cfg = SigvConfig::default();
        let tokens = sigv_chroma::static_preset(ChromaScheme::Obsidian)
            .for_polarity(sigv_chroma::ChromaPolarity::Dark)
            .clone();
        let comp = CompositorSnapshot {
            backend_name: "mock".into(),
            workspaces: mk_ws(4, 1),
            focused_window_app_id: Some("kitty".into()),
            focused_window_title: Some("Very long window title that must never push the centered media pill off axis".into()),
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

        for bar_w in [1280.0_f32, 1920.0_f32] {
            let root = build_sigv_bar(
                &cfg, &tokens, &tokens, &comp, &sys, 68, false, &mapped, &w4, motion, 0, bar_w, 38.0,
                now,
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
                "media pill center {pill_center} != bar midpoint {} for width {bar_w}",
                bar_w * 0.5
            );
        }
    }
}
