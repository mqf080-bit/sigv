//! `sigv-tray` — T2 Minimal Horizontal SNI Icon Strip (`SURFACES.md §1.5`).
//!
//! Renders crisp 15px 1.5px-stroke geometric SVG icons inside 38x38px square cells with
//! active 4x2px `sig-vivid` bottom blades aligned directly above the bar's tray zone.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use sigv_chroma::{PolarityTokens, Rgba8};
use sigv_config::{BarConfig, BarEdge, Material, Polarity, SigvConfig};
use sigv_motion::MotionSpec;
use sigv_render::SurfaceId;
use sigv_render::atlas::FontRole;
use sigv_render::icons::DesktopIconCache;
use sigv_render::kit::apply_surface_chrome;
use sigv_render::layout::{Element, WidgetId, col, rgba_image, row, svg_icon, text};
use sigv_render::tokens::{V2Metrics, V2Tokens};
use sigv_render::wayland::{
    CurtainEdge, LogicalMotionTransform, OverlayAnchor, OverlayLayer, OverlaySpec,
};
use sigv_sys::TrayItem;

/// Resolved raster icon map (`TrayItem::id -> (atlas_key, width, height, straight_rgba8)`).
pub type TrayIconMap = HashMap<String, (String, u32, u32, Arc<Vec<u8>>)>;

const TRAY_H: u32 = 46;

const ICON_IME_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="2" y="3.5" width="12" height="9"/>
  <line x1="4.5" y1="6.5" x2="6" y2="6.5"/>
  <line x1="7.5" y1="6.5" x2="9" y2="6.5"/>
  <line x1="10.5" y1="6.5" x2="11.5" y2="6.5"/>
  <line x1="5" y1="9.5" x2="11" y2="9.5"/>
</svg>"##;

const ICON_NET_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M2 6.5 L8 2.5 L14 6.5"/>
  <path d="M4.5 9.5 L8 7 L11.5 9.5"/>
  <rect x="7" y="11.5" width="2" height="2" fill="#ffffff" stroke="none"/>
</svg>"##;

const ICON_PROXY_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="2.5" y="2.5" width="11" height="11"/>
  <line x1="2.5" y1="8" x2="13.5" y2="8"/>
  <line x1="8" y1="2.5" x2="8" y2="13.5"/>
</svg>"##;

const ICON_SHIELD_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M8 2 L13 4 V8.5 L8 13.5 L3 8.5 V4 Z"/>
</svg>"##;

const ICON_BT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M5 4.5 L11.5 10.5 L8 13.5 V2.5 L11.5 5.5 L5 11.5"/>
</svg>"##;

const ICON_APP_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="2.5" y="2.5" width="4.5" height="4.5"/>
  <rect x="9" y="2.5" width="4.5" height="4.5"/>
  <rect x="2.5" y="9" width="4.5" height="4.5"/>
  <rect x="9" y="9" width="4.5" height="4.5"/>
</svg>"##;

const ICON_PIN_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M5 2.5 H11 V4.5 L10 5.5 V8.5 L12 10.5 H4 L6 8.5 V5.5 L5 4.5 Z"/>
  <line x1="8" y1="10.5" x2="8" y2="14"/>
</svg>"##;

fn matches_tray_key(item: &TrayItem, configured: &str) -> bool {
    let want = configured.trim().to_ascii_lowercase();
    if want.is_empty() {
        return false;
    }
    item.stable_key() == want
        || item.id.trim().to_ascii_lowercase() == want
        || item.label.trim().to_ascii_lowercase() == want
}

/// Partition live SNI tray items into mutually exclusive `(pinned_for_bar, folded_for_drawer)` lists,
/// omitting any items configured in `bar.hidden_tray_items`.
/// New/unconfigured apps default to `folded_for_drawer` so `sigv-bar` stays uncluttered.
pub fn partition_tray_items<'a>(
    items: &'a [TrayItem],
    bar_cfg: &BarConfig,
) -> (Vec<&'a TrayItem>, Vec<&'a TrayItem>) {
    let mut pinned: Vec<(usize, &'a TrayItem)> = Vec::new();
    let mut folded: Vec<&'a TrayItem> = Vec::new();

    for item in items {
        if bar_cfg
            .hidden_tray_items
            .iter()
            .any(|h| matches_tray_key(item, h))
        {
            continue;
        }
        if let Some(order) = bar_cfg
            .pinned_tray_items
            .iter()
            .position(|p| matches_tray_key(item, p))
        {
            pinned.push((order, item));
        } else {
            folded.push(item);
        }
    }

    pinned.sort_by_key(|(order, _)| *order);
    let pinned_items = pinned.into_iter().map(|(_, it)| it).collect();
    (pinned_items, folded)
}

/// Toggle `key` inside `bar.pinned_tray_items` (removing from `hidden_tray_items` if pinned).
/// Returns `true` if the item is now pinned on the bar, or `false` if unpinned to the drawer.
pub fn toggle_tray_pin(bar_cfg: &mut BarConfig, item: &TrayItem) -> bool {
    let key = item.stable_key();
    if key.is_empty() {
        return false;
    }
    if let Some(pos) = bar_cfg
        .pinned_tray_items
        .iter()
        .position(|p| matches_tray_key(item, p))
    {
        bar_cfg.pinned_tray_items.remove(pos);
        false
    } else {
        bar_cfg
            .hidden_tray_items
            .retain(|h| !matches_tray_key(item, h));
        bar_cfg.pinned_tray_items.push(key);
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TrayPhase {
    Closed,
    Entering,
    Open,
    Exiting,
}

#[derive(Debug)]
pub struct TrayController {
    phase: TrayPhase,
    phase_started: Instant,
    selected_id: Option<String>,
    pin_edit_mode: bool,
    icon_cache: DesktopIconCache,
    resolved_icons: TrayIconMap,
    last_sync_fingerprint: u64,
}

impl Default for TrayController {
    fn default() -> Self {
        Self {
            phase: TrayPhase::Closed,
            phase_started: Instant::now(),
            selected_id: None,
            pin_edit_mode: false,
            icon_cache: DesktopIconCache::new(),
            resolved_icons: HashMap::new(),
            last_sync_fingerprint: 0,
        }
    }
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn tray_sync_fingerprint(items: &[TrayItem], target_px: u32) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    };
    mix(&target_px.to_le_bytes());
    for item in items {
        mix(item.id.as_bytes());
        mix(item.label.as_bytes());
        if let Some(n) = &item.icon_name {
            mix(n.as_bytes());
        }
        if let Some(p) = &item.icon_theme_path {
            mix(p.as_bytes());
        }
        if let Some((w, h, rgba)) = &item.icon_rgba {
            mix(&w.to_le_bytes());
            mix(&h.to_le_bytes());
            mix(&(Arc::as_ptr(rgba) as usize).to_le_bytes());
            mix(&rgba.len().to_le_bytes());
        }
    }
    hash
}

impl TrayController {
    /// Lazily resolve freedesktop theme icons and SNI `IconPixmap` buffers for all active tray items.
    pub fn sync_icons(&mut self, items: &[TrayItem], scale: f32) {
        let target_px = (18.0 * scale.clamp(1.0, 2.0)).round() as u32;
        let fp = tray_sync_fingerprint(items, target_px);
        if fp == self.last_sync_fingerprint {
            return;
        }
        self.last_sync_fingerprint = fp;
        self.resolved_icons.clear();

        for item in items {
            // Prefer crisp theme/SVG icons via IconName + IconThemePath, falling back to raw SNI IconPixmap.
            if let Some(name) = item.icon_name.as_deref()
                && let Some(r) = self.icon_cache.resolve_with_extra_dir(
                    name,
                    item.icon_theme_path.as_deref(),
                    target_px,
                )
            {
                self.resolved_icons
                    .insert(item.id.clone(), (r.key, r.size, r.size, r.rgba));
                continue;
            }
            if let Some((w, h, rgba)) = &item.icon_rgba {
                let hash = fnv1a64(rgba);
                let key = format!("sni-pix:{}:{w}x{h}:{hash:016x}", item.id);
                self.resolved_icons
                    .insert(item.id.clone(), (key, *w, *h, Arc::clone(rgba)));
                continue;
            }
            if let Some(r) = self.icon_cache.resolve(&item.label, target_px) {
                self.resolved_icons
                    .insert(item.id.clone(), (r.key, r.size, r.size, r.rgba));
            }
        }
    }

    pub fn icon_map(&self) -> &TrayIconMap {
        &self.resolved_icons
    }
    pub fn is_mapped(&self) -> bool {
        self.phase != TrayPhase::Closed
    }

    pub fn is_open_or_entering(&self) -> bool {
        matches!(self.phase, TrayPhase::Open | TrayPhase::Entering)
    }

    pub fn toggle(&mut self, motion: MotionSpec, now: Instant) {
        if self.is_open_or_entering() {
            self.close(motion, now);
        } else {
            self.open(motion, now);
        }
    }

    pub fn open(&mut self, motion: MotionSpec, now: Instant) {
        self.phase = if motion.enter_ms == 0 {
            TrayPhase::Open
        } else {
            TrayPhase::Entering
        };
        self.phase_started = now;
    }

    pub fn close(&mut self, motion: MotionSpec, now: Instant) {
        self.pin_edit_mode = false;
        if self.phase == TrayPhase::Closed {
            return;
        }
        self.phase = if motion.exit_ms == 0 {
            TrayPhase::Closed
        } else {
            TrayPhase::Exiting
        };
        self.phase_started = now;
    }

    pub fn toggle_pin_edit_mode(&mut self) {
        self.pin_edit_mode = !self.pin_edit_mode;
    }

    /// Returns `true` when clicking a tray item inside `sigv-tray` should toggle Pin/Unpin instead
    /// of activating the app (either explicitly enabled or automatically when all items are pinned).
    pub fn effective_pin_edit_mode(&self, items: &[TrayItem], bar_cfg: &BarConfig) -> bool {
        if self.pin_edit_mode {
            return true;
        }
        let (pinned, folded) = partition_tray_items(items, bar_cfg);
        folded.is_empty() && !pinned.is_empty()
    }

    pub fn activate_item(&mut self, id: String) {
        if self.selected_id.as_deref() == Some(id.as_str()) {
            self.selected_id = None;
        } else {
            self.selected_id = Some(id);
        }
    }

    pub fn is_animating(&self, motion: MotionSpec, now: Instant) -> bool {
        match self.phase {
            TrayPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            TrayPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            _ => false,
        }
    }

    pub fn tick(&mut self, motion: MotionSpec, now: Instant) -> bool {
        match self.phase {
            TrayPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = TrayPhase::Open;
                    return true;
                }
            }
            TrayPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = TrayPhase::Closed;
                    return true;
                }
            }
            _ => {}
        }
        false
    }

    pub fn overlay_spec(
        &self,
        config: &SigvConfig,
        items: &[TrayItem],
        motion: MotionSpec,
        now: Instant,
    ) -> Option<OverlaySpec> {
        if self.phase == TrayPhase::Closed {
            return None;
        }

        let (pinned, folded) = partition_tray_items(items, &config.bar);
        let edit_mode = self.effective_pin_edit_mode(items, &config.bar);
        let width = if pinned.is_empty() && folded.is_empty() {
            112
        } else if edit_mode {
            let p_cnt = pinned.len().min(6) as u32;
            let f_cnt = folded.len().min(8) as u32;
            let total = p_cnt + f_cnt;
            let mid_sep = if p_cnt > 0 && f_cnt > 0 { 5 } else { 0 };
            (52 + total * 42 + mid_sep).max(112)
        } else {
            let f_cnt = folded.len().clamp(1, 8) as u32;
            (52 + f_cnt * 42).max(112)
        };

        let gap = V2Metrics::POPOVER_GAP_PX;
        let (anchor, margin, curtain, shift_vec) = match config.bar.edge {
            BarEdge::Bottom => (
                OverlayAnchor::BottomRight,
                (0, 270, gap, 0),
                CurtainEdge::Bottom,
                (0.0, 1.0),
            ),
            BarEdge::Top => (
                OverlayAnchor::TopRight,
                (gap, 270, 0, 0),
                CurtainEdge::Top,
                (0.0, -1.0),
            ),
            BarEdge::Left => (
                OverlayAnchor::BottomLeft,
                (0, 0, 184, gap),
                CurtainEdge::Left,
                (-1.0, 0.0),
            ),
        };

        let progress = match self.phase {
            TrayPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if dur <= 0.0 {
                    1.0
                } else {
                    let t = (now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 / dur)
                        .clamp(0.0, 1.0);
                    motion.enter_curve.sample(t)
                }
            }
            TrayPhase::Open => 1.0,
            TrayPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                if dur <= 0.0 {
                    0.0
                } else {
                    let t = (now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 / dur)
                        .clamp(0.0, 1.0);
                    1.0 - motion.exit_curve.sample(t)
                }
            }
            TrayPhase::Closed => 0.0,
        };

        let rem = 1.0 - progress;
        Some(OverlaySpec {
            id: SurfaceId::Tray,
            layer: OverlayLayer::Overlay,
            anchor,
            margin,
            width,
            height: TRAY_H,
            keyboard_exclusive: false,
            blur_enabled: config.theme.material == Material::Blur,
            blur_rects: Vec::new(),
            input_rects: Vec::new(),
            animating: self.is_animating(motion, now),
            relayout_while_animating: false,
            transform: LogicalMotionTransform {
                offset_x: shift_vec.0 * (motion.shift_px * 0.7) * rem,
                offset_y: shift_vec.1 * (motion.shift_px * 0.7) * rem,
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
        tokens: &PolarityTokens,
        items: &[TrayItem],
        logical_w: f32,
        logical_h: f32,
    ) -> Element {
        let dark = config.theme.polarity == Polarity::Dark;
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
            tokens.sig_soft.with_alpha_f32(0.12)
        } else {
            tokens.sig_soft.with_alpha_f32(0.66)
        };

        let mut strip = apply_surface_chrome(
            row()
                .w(logical_w)
                .h(logical_h)
                .px(8.0)
                .align_center()
                .justify_center()
                .gap(4.0),
            &v2,
            V2Metrics::CORNER_TICK_PX,
            config.theme.outline_1px,
        );

        let (pinned, folded) = partition_tray_items(items, &config.bar);
        let edit_mode = self.effective_pin_edit_mode(items, &config.bar);

        if pinned.is_empty() && folded.is_empty() {
            strip = strip.child(text("NO SNI", FontRole::Mono, 10.0, tokens.text_muted));
            return strip;
        }

        let build_cell = |item: &TrayItem, is_pinned_in_edit: Option<bool>| -> Element {
            let is_sel = self.selected_id.as_deref() == Some(item.id.as_str());
            let highlighted = is_pinned_in_edit.unwrap_or(is_sel);
            let icon_col = if highlighted {
                tokens.sig_vivid
            } else if item.active {
                tokens.text_primary
            } else {
                tokens.text_secondary
            };
            let icon_el = render_tray_icon(item, &self.resolved_icons, 18.0, icon_col);
            let mut btn = col()
                .w(38.0)
                .h(38.0)
                .align_center()
                .justify_center()
                .gap(4.0)
                .bg(if highlighted {
                    tint
                } else {
                    Rgba8::rgba(0, 0, 0, 0)
                })
                .hover_bg(if highlighted { tint } else { elev_sub })
                .shrink(0.0)
                .id(WidgetId::TrayItem(item.id.clone()));

            if let Some(is_pinned) = is_pinned_in_edit {
                // Pin Edit Mode: top 14x2px sig-vivid bar indicates pinned on Bar; muted bar indicates folded.
                let bar_col = if is_pinned {
                    tokens.sig_vivid
                } else {
                    v2.border_hairline
                };
                btn = btn
                    .child(row().w(14.0).h(2.0).bg(bar_col))
                    .child(icon_el);
            } else {
                btn = btn.child(icon_el);
                if item.active {
                    btn = btn.child(row().w(6.0).h(2.0).bg(tokens.sig_vivid));
                }
            }
            btn
        };

        if edit_mode {
            let p_slice = &pinned[..pinned.len().min(6)];
            let f_slice = &folded[..folded.len().min(8)];
            for item in p_slice {
                strip = strip.child(build_cell(item, Some(true)));
            }
            if !p_slice.is_empty() && !f_slice.is_empty() {
                strip = strip.child(row().w(1.0).h(22.0).bg(v2.border_hairline).shrink(0.0));
            }
            for item in f_slice {
                strip = strip.child(build_cell(item, Some(false)));
            }
        } else {
            for item in folded.iter().take(8) {
                strip = strip.child(build_cell(item, None));
            }
        }

        // Hairline separator + Pin Edit Mode toggle button (allows touchpad users to Pin/Unpin without middle-click)
        strip = strip.child(row().w(1.0).h(22.0).bg(v2.border_hairline).shrink(0.0));
        let pin_btn_col = if edit_mode {
            tokens.sig_vivid
        } else {
            tokens.text_muted
        };
        let mut pin_btn = col()
            .w(28.0)
            .h(38.0)
            .align_center()
            .justify_center()
            .gap(3.0)
            .bg(if edit_mode {
                tint
            } else {
                Rgba8::rgba(0, 0, 0, 0)
            })
            .hover_bg(if edit_mode { tint } else { elev_sub })
            .shrink(0.0)
            .id(WidgetId::Custom("tray-pin-mode".into()))
            .child(svg_icon("tray-pin", ICON_PIN_SVG, 13.0, pin_btn_col));
        if edit_mode {
            pin_btn = pin_btn.child(row().w(10.0).h(2.0).bg(tokens.sig_vivid));
        }
        strip = strip.child(pin_btn);

        strip
    }
}

/// Render a real rasterized SNI icon (`IconName` / `IconPixmap`), falling back to a crisp
/// geometric SVG glyph only when the app provides neither.
pub fn render_tray_icon(
    item: &TrayItem,
    icon_map: &TrayIconMap,
    size_px: f32,
    fallback_col: Rgba8,
) -> Element {
    if let Some((key, w, h, rgba)) = icon_map.get(&item.id) {
        return rgba_image(key.clone(), *w, *h, Arc::clone(rgba))
            .w(size_px)
            .h(size_px)
            .shrink(0.0);
    }
    if let Some((w, h, rgba)) = &item.icon_rgba {
        let hash = fnv1a64(rgba);
        let key = format!("sni-pix:{}:{w}x{h}:{hash:016x}", item.id);
        return rgba_image(key, *w, *h, Arc::clone(rgba))
            .w(size_px)
            .h(size_px)
            .shrink(0.0);
    }
    let (icon_key, icon_svg) = tray_icon_for(&item.label);
    svg_icon(icon_key, icon_svg, size_px.min(16.0), fallback_col)
}

fn tray_icon_for(label: &str) -> (&'static str, &'static str) {
    let low = label.to_ascii_lowercase();
    if low.contains("fcitx") || low.contains("ibus") || low.contains("ime") {
        ("tray-ime", ICON_IME_SVG)
    } else if low.contains("nm") || low.contains("net") || low.contains("wifi") {
        ("tray-net", ICON_NET_SVG)
    } else if low.contains("clash") || low.contains("v2ray") || low.contains("proxy") || low.contains("mihomo") {
        ("tray-proxy", ICON_PROXY_SVG)
    } else if low.contains("blue") || low.contains("bt") {
        ("tray-bt", ICON_BT_SVG)
    } else if low.contains("guard") || low.contains("vpn") || low.contains("shield") {
        ("tray-shield", ICON_SHIELD_SVG)
    } else {
        ("tray-app", ICON_APP_SVG)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(key: &str) -> TrayItem {
        TrayItem {
            id: format!(":1.100/{key}"),
            app_key: key.to_ascii_lowercase(),
            service: ":1.100".into(),
            object_path: "/StatusNotifierItem".into(),
            label: key.into(),
            icon_name: None,
            icon_theme_path: None,
            icon_rgba: None,
            menu_path: None,
            active: true,
        }
    }

    #[test]
    fn tray_partition_and_pin_toggle_are_mutually_exclusive() {
        let items = vec![mk("fcitx"), mk("blueman"), mk("clash"), mk("steam")];
        let mut cfg = BarConfig::default();

        // Default: all new items fold into the `^` drawer (zero pinned on Bar)
        let (pinned, folded) = partition_tray_items(&items, &cfg);
        assert!(pinned.is_empty());
        assert_eq!(folded.len(), 4);

        // Pinning "clash" then "fcitx" shows only those 2 on Bar in pin order, and only the other 2 in drawer
        assert!(toggle_tray_pin(&mut cfg, &items[2]));
        assert!(toggle_tray_pin(&mut cfg, &items[0]));
        let (pinned, folded) = partition_tray_items(&items, &cfg);
        assert_eq!(
            pinned.iter().map(|i| i.app_key.as_str()).collect::<Vec<_>>(),
            vec!["clash", "fcitx"]
        );
        assert_eq!(
            folded.iter().map(|i| i.app_key.as_str()).collect::<Vec<_>>(),
            vec!["blueman", "steam"]
        );

        // Unpinning "clash" moves it back into folded drawer
        assert!(!toggle_tray_pin(&mut cfg, &items[2]));
        let (pinned, folded) = partition_tray_items(&items, &cfg);
        assert_eq!(pinned.len(), 1);
        assert_eq!(folded.len(), 3);

        // Hidden item appears in neither Bar nor Drawer
        cfg.hidden_tray_items.push("steam".into());
        let (pinned, folded) = partition_tray_items(&items, &cfg);
        assert_eq!(pinned.len(), 1);
        assert_eq!(folded.len(), 2);
        assert!(!folded.iter().any(|i| i.app_key == "steam"));
    }
}
