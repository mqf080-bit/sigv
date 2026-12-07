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
use sigv_render::layout::{
    Element, WidgetId, col, rgba_image, row, spacer, square, svg_icon, text,
};
use sigv_render::tokens::{V2Metrics, V2Tokens};
use sigv_render::wayland::{
    CurtainEdge, Keysym, LogicalMotionTransform, OverlayAnchor, OverlayLayer, OverlaySpec,
    ShellKeyEvent,
};
use sigv_sys::{TrayItem, TrayMenuEntry, TrayMenuSnapshot};

/// Resolved raster icon map (`TrayItem::id -> (atlas_key, width, height, straight_rgba8)`).
pub type TrayIconMap = HashMap<String, (String, u32, u32, Arc<Vec<u8>>)>;

const TRAY_H: u32 = 46;
const MENU_W: u32 = 248;
const MENU_MAX_VISIBLE_ROWS: usize = 16;

/// Active `com.canonical.dbusmenu` popup menu state hosted inside `sigv-tray`.
#[derive(Debug, Clone)]
pub struct TrayContextMenu {
    pub item_id: String,
    pub item_label: String,
    pub service: String,
    pub object_path: String,
    pub menu_path: Option<String>,
    pub entries: Vec<TrayMenuEntry>,
    pub loading: bool,
    pub submenu_id: Option<i32>,
    pub last_revision: u64,
}

impl TrayContextMenu {
    fn active_entries(&self) -> &[TrayMenuEntry] {
        if let Some(sub_id) = self.submenu_id
            && let Some(parent) = self.entries.iter().find(|e| e.id == sub_id)
        {
            return &parent.children;
        }
        &self.entries
    }

    fn submenu_title(&self) -> Option<&str> {
        let sub_id = self.submenu_id?;
        self.entries
            .iter()
            .find(|e| e.id == sub_id)
            .map(|e| e.label.as_str())
    }

    fn computed_height(&self) -> u32 {
        let header_h: u32 = 33; // 32px header + 1px divider
        let rows = self.active_entries();
        let rows_h: u32 = if self.loading || rows.is_empty() {
            28
        } else {
            rows.iter()
                .take(MENU_MAX_VISIBLE_ROWS)
                .map(|e| if e.is_separator { 9_u32 } else { 28_u32 })
                .sum()
        };
        let footer_h: u32 = if self.submenu_id.is_none() { 31 } else { 0 };
        (10 + header_h + rows_h + footer_h).clamp(96, 520)
    }
}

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
    context_menu: Option<TrayContextMenu>,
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
            context_menu: None,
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

fn tray_sync_fingerprint(
    items: &[TrayItem],
    target_px: u32,
    dark_surface: bool,
    ink_color: Rgba8,
) -> u64 {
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
    mix(&[u8::from(dark_surface), ink_color.r, ink_color.g, ink_color.b]);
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

/// Adapt monochrome/symbolic tray icons so light glyphs never disappear on Light surfaces
/// and dark glyphs never disappear on Dark surfaces, while leaving full-color icons untouched.
pub(crate) fn adapt_monochrome_tray_icon(
    rgba: &Arc<Vec<u8>>,
    dark_surface: bool,
    ink: Rgba8,
) -> (bool, Arc<Vec<u8>>) {
    let mut weight_sum = 0.0_f64;
    let mut chroma_sum = 0.0_f64;
    let mut luma_sum = 0.0_f64;
    let mut visible_px = 0_u32;
    let mut chromatic_px = 0_u32;

    for &[r, g, b, a] in rgba.as_chunks::<4>().0 {
        if a < 24 {
            continue;
        }
        visible_px += 1;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let chroma = f64::from(max_c - min_c);
        if chroma > 36.0 {
            chromatic_px += 1;
        }
        let af = f64::from(a) / 255.0;
        let luma = (0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b)) / 255.0;
        weight_sum += af;
        chroma_sum += chroma * af;
        luma_sum += luma * af;
    }

    if visible_px == 0 || weight_sum <= 0.01 {
        return (false, Arc::clone(rgba));
    }

    let mean_chroma = chroma_sum / weight_sum;
    let chromatic_ratio = f64::from(chromatic_px) / f64::from(visible_px);
    if mean_chroma > 22.0 || chromatic_ratio >= 0.05 {
        return (false, Arc::clone(rgba));
    }

    let mean_luma = luma_sum / weight_sum;
    let needs_recolor = if dark_surface {
        mean_luma <= 0.42
    } else {
        mean_luma >= 0.58
    };
    if !needs_recolor {
        return (false, Arc::clone(rgba));
    }

    let mut out = Vec::with_capacity(rgba.len());
    for &[r, g, b, a] in rgba.as_chunks::<4>().0 {
        if a == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        let luma = (0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)) / 255.0;
        let shade = if dark_surface {
            (1.0 - luma * 0.45).clamp(0.55, 1.0)
        } else {
            (0.55 + luma * 0.45).clamp(0.55, 1.0)
        };
        let out_a = ((f32::from(a) * shade).round() as u32).min(255) as u8;
        out.extend_from_slice(&[ink.r, ink.g, ink.b, out_a]);
    }
    (true, Arc::new(out))
}

fn store_adapted_tray_icon(
    map: &mut TrayIconMap,
    item_id: &str,
    base_key: String,
    dims: (u32, u32),
    rgba: Arc<Vec<u8>>,
    dark_surface: bool,
    ink_color: Rgba8,
) {
    let (adapted, final_rgba) = adapt_monochrome_tray_icon(&rgba, dark_surface, ink_color);
    let final_key = if adapted {
        format!(
            "{base_key}:ink:{:02x}{:02x}{:02x}",
            ink_color.r, ink_color.g, ink_color.b
        )
    } else {
        base_key
    };
    map.insert(item_id.to_string(), (final_key, dims.0, dims.1, final_rgba));
}

impl TrayController {
    /// Lazily resolve freedesktop theme icons and SNI `IconPixmap` buffers for all active tray
    /// items, adapting monochrome icons to preserve contrast on both Dark and Light surfaces.
    pub fn sync_icons(
        &mut self,
        items: &[TrayItem],
        scale: f32,
        dark_surface: bool,
        ink_color: Rgba8,
    ) {
        let target_px = (18.0 * scale.clamp(1.0, 2.0)).round() as u32;
        let fp = tray_sync_fingerprint(items, target_px, dark_surface, ink_color);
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
                store_adapted_tray_icon(
                    &mut self.resolved_icons,
                    &item.id,
                    r.key,
                    (r.size, r.size),
                    r.rgba,
                    dark_surface,
                    ink_color,
                );
                continue;
            }
            if let Some((w, h, rgba)) = &item.icon_rgba {
                let hash = fnv1a64(rgba);
                let key = format!("sni-pix:{}:{w}x{h}:{hash:016x}", item.id);
                store_adapted_tray_icon(
                    &mut self.resolved_icons,
                    &item.id,
                    key,
                    (*w, *h),
                    Arc::clone(rgba),
                    dark_surface,
                    ink_color,
                );
                continue;
            }
            if let Some(r) = self.icon_cache.resolve(&item.label, target_px) {
                store_adapted_tray_icon(
                    &mut self.resolved_icons,
                    &item.id,
                    r.key,
                    (r.size, r.size),
                    r.rgba,
                    dark_surface,
                    ink_color,
                );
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
        self.context_menu = None;
        self.phase = if motion.enter_ms == 0 {
            TrayPhase::Open
        } else {
            TrayPhase::Entering
        };
        self.phase_started = now;
    }

    pub fn close(&mut self, motion: MotionSpec, now: Instant) {
        self.pin_edit_mode = false;
        self.context_menu = None;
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

    /// Open a native `0px` `com.canonical.dbusmenu` context menu for a specific SNI tray item.
    pub fn open_context_menu(&mut self, item: &TrayItem, motion: MotionSpec, now: Instant) {
        self.pin_edit_mode = false;
        self.selected_id = Some(item.id.clone());
        let has_menu = item.menu_path.as_deref().is_some_and(|p| !p.is_empty());
        self.context_menu = Some(TrayContextMenu {
            item_id: item.id.clone(),
            item_label: item.label.clone(),
            service: item.service.clone(),
            object_path: item.object_path.clone(),
            menu_path: item.menu_path.clone(),
            entries: Vec::new(),
            loading: has_menu,
            submenu_id: None,
            last_revision: 0,
        });
        if matches!(self.phase, TrayPhase::Closed | TrayPhase::Exiting) {
            self.phase = if motion.enter_ms == 0 {
                TrayPhase::Open
            } else {
                TrayPhase::Entering
            };
            self.phase_started = now;
        }
    }

    /// Hydrate the active context menu when an async `TrayMenuFetch` finishes on the D-Bus thread.
    pub fn sync_menu(&mut self, snap: Option<&TrayMenuSnapshot>) -> bool {
        let Some(menu) = &mut self.context_menu else {
            return false;
        };
        let Some(s) = snap else {
            return false;
        };
        if s.item_id != menu.item_id || s.revision == menu.last_revision {
            return false;
        }
        menu.entries = s.entries.clone();
        menu.loading = false;
        menu.last_revision = s.revision;
        true
    }

    pub fn context_menu(&self) -> Option<&TrayContextMenu> {
        self.context_menu.as_ref()
    }

    pub fn enter_submenu(&mut self, entry_id: i32) -> bool {
        let Some(menu) = &mut self.context_menu else {
            return false;
        };
        if menu
            .entries
            .iter()
            .any(|e| e.id == entry_id && !e.children.is_empty())
        {
            menu.submenu_id = Some(entry_id);
            true
        } else {
            false
        }
    }

    pub fn leave_submenu(&mut self) -> bool {
        let Some(menu) = &mut self.context_menu else {
            return false;
        };
        menu.submenu_id.take().is_some()
    }

    pub fn on_key(&mut self, ev: ShellKeyEvent, motion: MotionSpec, now: Instant) -> bool {
        if ev.keysym == Keysym::Escape {
            if self.leave_submenu() {
                return true;
            }
            self.close(motion, now);
            return true;
        }
        false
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

        let (width, height, keyboard_exclusive) = if let Some(menu) = &self.context_menu {
            (MENU_W, menu.computed_height(), true)
        } else {
            let (pinned, folded) = partition_tray_items(items, &config.bar);
            let edit_mode = self.effective_pin_edit_mode(items, &config.bar);
            let w = if pinned.is_empty() && folded.is_empty() {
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
            (w, TRAY_H, false)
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
            height,
            keyboard_exclusive,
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

        if let Some(menu) = &self.context_menu {
            return self.build_context_menu_element(
                config,
                tokens,
                &v2,
                items,
                menu,
                elev_sub,
                logical_w,
                logical_h,
            );
        }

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

    #[allow(clippy::too_many_arguments)]
    fn build_context_menu_element(
        &self,
        config: &SigvConfig,
        tokens: &PolarityTokens,
        v2: &V2Tokens,
        items: &[TrayItem],
        menu: &TrayContextMenu,
        elev_sub: Rgba8,
        logical_w: f32,
        logical_h: f32,
    ) -> Element {
        let target_item = items.iter().find(|it| it.id == menu.item_id);
        let is_pinned = target_item.is_some_and(|it| {
            config
                .bar
                .pinned_tray_items
                .iter()
                .any(|p| matches_tray_key(it, p))
        });

        let mut panel = col()
            .w(logical_w)
            .h(logical_h)
            .py(5.0)
            .clip();

        // Header row (app identity or submenu Back navigation)
        let header = if let Some(sub_title) = menu.submenu_title() {
            row()
                .full_w()
                .h(32.0)
                .px(12.0)
                .align_center()
                .gap(8.0)
                .hover_bg(elev_sub)
                .id(WidgetId::Custom("tray-menu:back".into()))
                .children([
                    text("‹", FontRole::Mono, 13.0, tokens.sig_vivid),
                    text(
                        truncate_menu_label(sub_title, 22),
                        FontRole::Mono,
                        10.5,
                        tokens.text_primary,
                    ),
                    spacer(),
                    text("BACK", FontRole::Mono, 9.0, tokens.text_muted),
                ])
        } else {
            let mut h = row()
                .full_w()
                .h(32.0)
                .px(12.0)
                .align_center()
                .gap(8.0);
            if let Some(it) = target_item {
                h = h.child(render_tray_icon(
                    it,
                    &self.resolved_icons,
                    14.0,
                    tokens.text_primary,
                ));
            }
            h.children([
                text(
                    truncate_menu_label(&menu.item_label, 20).to_ascii_uppercase(),
                    FontRole::Mono,
                    10.0,
                    tokens.text_secondary,
                ),
                spacer(),
                row()
                    .w(20.0)
                    .h(20.0)
                    .align_center()
                    .justify_center()
                    .hover_bg(elev_sub)
                    .id(WidgetId::Custom("tray-menu:close".into()))
                    .child(text("×", FontRole::Mono, 12.0, tokens.text_muted)),
            ])
        };

        panel = panel
            .child(header)
            .child(row().full_w().h(1.0).bg(v2.border_hairline).shrink(0.0));

        // Body rows
        let entries = menu.active_entries();
        if menu.loading {
            panel = panel.child(
                row()
                    .full_w()
                    .h(28.0)
                    .px(12.0)
                    .align_center()
                    .child(text("LOADING MENU…", FontRole::Mono, 10.0, tokens.text_muted)),
            );
        } else if entries.is_empty() {
            panel = panel.child(
                row()
                    .full_w()
                    .h(28.0)
                    .px(12.0)
                    .align_center()
                    .gap(8.0)
                    .hover_bg(elev_sub)
                    .id(WidgetId::Custom("tray-menu:activate".into()))
                    .children([
                        row().w(12.0).h(12.0).shrink(0.0),
                        text("Open / Activate", FontRole::SansRegular, 12.0, tokens.text_primary),
                    ]),
            );
        } else {
            for entry in entries.iter().take(MENU_MAX_VISIBLE_ROWS) {
                if entry.is_separator {
                    panel = panel.child(
                        row()
                            .full_w()
                            .h(9.0)
                            .px(10.0)
                            .align_center()
                            .shrink(0.0)
                            .child(row().full_w().h(1.0).bg(v2.border_hairline)),
                    );
                    continue;
                }

                let mut indicator = row()
                    .w(12.0)
                    .h(12.0)
                    .align_center()
                    .justify_center()
                    .shrink(0.0);
                if entry.toggle_type.is_some() || entry.toggle_state >= 0 {
                    let mut box_el = row()
                        .w(9.0)
                        .h(9.0)
                        .align_center()
                        .justify_center()
                        .border_all(
                            1.0,
                            if entry.toggle_state == 1 {
                                tokens.sig_vivid
                            } else {
                                v2.border_hairline
                            },
                        );
                    if entry.toggle_state == 1 {
                        box_el = box_el.child(square(5.0, tokens.sig_vivid));
                    }
                    indicator = indicator.child(box_el);
                }

                let label_col = if entry.enabled {
                    tokens.text_primary
                } else {
                    tokens.text_muted
                };
                let mut item_row = row()
                    .full_w()
                    .h(28.0)
                    .px(12.0)
                    .align_center()
                    .gap(8.0)
                    .shrink(0.0)
                    .children([
                        indicator,
                        text(
                            truncate_menu_label(&entry.label, 24),
                            FontRole::SansRegular,
                            12.0,
                            label_col,
                        ),
                        spacer(),
                    ]);
                if entry.has_submenu && !entry.children.is_empty() {
                    item_row = item_row.child(text("›", FontRole::Mono, 12.0, tokens.text_muted));
                    if entry.enabled {
                        item_row = item_row
                            .hover_bg(elev_sub)
                            .id(WidgetId::Custom(format!("tray-menu:sub:{}", entry.id)));
                    }
                } else if entry.enabled {
                    item_row = item_row
                        .hover_bg(elev_sub)
                        .id(WidgetId::Custom(format!("tray-menu:item:{}", entry.id)));
                }
                panel = panel.child(item_row);
            }
        }

        // SIGV Footer: Pin to Bar / Unpin to Drawer (always available at top-level)
        if menu.submenu_id.is_none() {
            let (pin_label, pin_col) = if is_pinned {
                ("Unpin to Drawer", tokens.text_secondary)
            } else {
                ("Pin to Bar", tokens.sig_vivid)
            };
            panel = panel
                .child(row().full_w().h(1.0).bg(v2.border_hairline).shrink(0.0))
                .child(
                    row()
                        .full_w()
                        .h(30.0)
                        .px(12.0)
                        .align_center()
                        .gap(8.0)
                        .hover_bg(elev_sub)
                        .shrink(0.0)
                        .id(WidgetId::Custom("tray-menu:pin".into()))
                        .children([
                            svg_icon("tray-menu-pin", ICON_PIN_SVG, 12.0, pin_col),
                            text(pin_label, FontRole::SansMedium, 11.5, pin_col),
                        ]),
                );
        }

        apply_surface_chrome(
            panel,
            v2,
            V2Metrics::CORNER_TICK_PX,
            config.theme.outline_1px,
        )
    }
}

fn truncate_menu_label(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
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
        let dark_surface = fallback_col.r > 128;
        let (adapted, final_rgba) = adapt_monochrome_tray_icon(rgba, dark_surface, fallback_col);
        let hash = fnv1a64(rgba);
        let key = if adapted {
            format!(
                "sni-pix:{}:{w}x{h}:{hash:016x}:ink:{:02x}{:02x}{:02x}",
                item.id, fallback_col.r, fallback_col.g, fallback_col.b
            )
        } else {
            format!("sni-pix:{}:{w}x{h}:{hash:016x}", item.id)
        };
        return rgba_image(key, *w, *h, final_rgba)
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

    #[test]
    fn renders_dbusmenu_popup_and_submenu_png() {
        let mut tray = TrayController::default();
        let item = TrayItem {
            id: ":1.42/StatusNotifierItem".into(),
            app_key: "fcitx".into(),
            service: ":1.42".into(),
            object_path: "/StatusNotifierItem".into(),
            label: "Fcitx5".into(),
            icon_name: Some("fcitx".into()),
            icon_theme_path: None,
            icon_rgba: None,
            menu_path: Some("/MenuBar".into()),
            active: true,
        };
        let items = vec![item.clone()];
        let motion = MotionSpec::default();
        let now = Instant::now();
        tray.sync_icons(&items, 1.25, true, Rgba8::rgb(246, 248, 252));
        tray.open_context_menu(&item, motion, now);
        assert!(tray.sync_menu(Some(&TrayMenuSnapshot {
            item_id: item.id.clone(),
            service: item.service.clone(),
            menu_path: "/MenuBar".into(),
            revision: 1,
            entries: vec![
                TrayMenuEntry {
                    id: 1,
                    label: "Keyboard - English (US)".into(),
                    enabled: true,
                    is_separator: false,
                    toggle_type: Some("radio".into()),
                    toggle_state: 1,
                    has_submenu: false,
                    children: Vec::new(),
                },
                TrayMenuEntry {
                    id: 2,
                    label: "Pinyin (中文)".into(),
                    enabled: true,
                    is_separator: false,
                    toggle_type: Some("radio".into()),
                    toggle_state: 0,
                    has_submenu: false,
                    children: Vec::new(),
                },
                TrayMenuEntry {
                    id: 3,
                    label: String::new(),
                    enabled: false,
                    is_separator: true,
                    toggle_type: None,
                    toggle_state: -1,
                    has_submenu: false,
                    children: Vec::new(),
                },
                TrayMenuEntry {
                    id: 4,
                    label: "Input Method Options".into(),
                    enabled: true,
                    is_separator: false,
                    toggle_type: None,
                    toggle_state: -1,
                    has_submenu: true,
                    children: vec![
                        TrayMenuEntry {
                            id: 41,
                            label: "Full Width Punctuation".into(),
                            enabled: true,
                            is_separator: false,
                            toggle_type: Some("checkmark".into()),
                            toggle_state: 1,
                            has_submenu: false,
                            children: Vec::new(),
                        },
                        TrayMenuEntry {
                            id: 42,
                            label: "Simplified Chinese".into(),
                            enabled: true,
                            is_separator: false,
                            toggle_type: Some("checkmark".into()),
                            toggle_state: 1,
                            has_submenu: false,
                            children: Vec::new(),
                        },
                    ],
                },
                TrayMenuEntry {
                    id: 5,
                    label: "Configure...".into(),
                    enabled: true,
                    is_separator: false,
                    toggle_type: None,
                    toggle_state: -1,
                    has_submenu: false,
                    children: Vec::new(),
                },
                TrayMenuEntry {
                    id: 6,
                    label: "Restart (Busy)".into(),
                    enabled: false,
                    is_separator: false,
                    toggle_type: None,
                    toggle_state: -1,
                    has_submenu: false,
                    children: Vec::new(),
                },
            ],
        })));

        let mut cfg = SigvConfig::default();
        cfg.theme.material = Material::Matte;
        let tokens = sigv_chroma::static_preset(sigv_chroma::ChromaScheme::Obsidian)
            .for_polarity(sigv_chroma::ChromaPolarity::Dark)
            .clone();
        let top_h = tray.context_menu().unwrap().computed_height() as f32;
        let top_el = tray.build_element(&cfg, &tokens, &items, MENU_W as f32, top_h);

        assert!(tray.enter_submenu(4));
        let sub_h = tray.context_menu().unwrap().computed_height() as f32;
        let sub_el = tray.build_element(&cfg, &tokens, &items, MENU_W as f32, sub_h);
        assert!(tray.leave_submenu());

        if let Ok(mut renderer) = sigv_render::snapshot::OffscreenRenderer::new() {
            let sheet = row()
                .w(540.0)
                .h(300.0)
                .p(20.0)
                .gap(20.0)
                .children([top_el, sub_el]);
            let out = std::path::PathBuf::from("/tmp/sigv-dbusmenu-check.png");
            renderer
                .render_element_to_png(
                    sheet,
                    540,
                    300,
                    1.25,
                    Rgba8::rgb(12, 14, 18),
                    sigv_render::layout::SceneInteraction::default(),
                    &out,
                )
                .expect("render dbusmenu png");
        }
    }

    #[test]
    fn monochrome_tray_icons_adapt_to_light_and_dark_surfaces_while_colorful_icons_stay_intact() {
        let dark_ink = Rgba8::rgb(0x12, 0x16, 0x1e);
        let light_ink = Rgba8::rgb(0xf6, 0xf8, 0xfc);

        // 1) Pure white monochrome glyph on Light surface -> recolored to dark ink.
        let white_mono = Arc::new([255_u8, 255, 255, 255].repeat(16));
        let (adapted_l, out_l) = adapt_monochrome_tray_icon(&white_mono, false, dark_ink);
        assert!(adapted_l);
        assert_eq!(&out_l[0..4], &[0x12, 0x16, 0x1e, 255]);
        // Same white monochrome glyph on Dark surface -> untouched.
        let (adapted_d, _) = adapt_monochrome_tray_icon(&white_mono, true, light_ink);
        assert!(!adapted_d);

        // 2) Pure black monochrome glyph on Dark surface -> recolored to light ink.
        let black_mono = Arc::new([18_u8, 20, 24, 255].repeat(16));
        let (adapted_bd, out_bd) = adapt_monochrome_tray_icon(&black_mono, true, light_ink);
        assert!(adapted_bd);
        assert_eq!(&out_bd[0..3], &[0xf6, 0xf8, 0xfc]);

        // 3) Colorful icon (e.g. mascot with red & yellow pixels) -> NEVER recolored.
        let mut colorful = Vec::with_capacity(16 * 4);
        for i in 0..16 {
            if i % 3 == 0 {
                colorful.extend_from_slice(&[235, 42, 38, 255]);
            } else if i % 3 == 1 {
                colorful.extend_from_slice(&[245, 200, 30, 255]);
            } else {
                colorful.extend_from_slice(&[20, 20, 22, 255]);
            }
        }
        let colorful_arc = Arc::new(colorful);
        let (adapted_col, out_col) = adapt_monochrome_tray_icon(&colorful_arc, false, dark_ink);
        assert!(!adapted_col);
        assert_eq!(out_col.as_slice(), colorful_arc.as_slice());

        // 4) Render Light-mode tray strip PNG with colorful + white-monochrome icons for visual check.
        let items = vec![
            TrayItem {
                id: "colorful-app".into(),
                app_key: "mascot".into(),
                service: ":1.1".into(),
                object_path: "/StatusNotifierItem".into(),
                label: "Mascot".into(),
                icon_name: None,
                icon_theme_path: None,
                icon_rgba: Some((4, 4, colorful_arc)),
                menu_path: None,
                active: true,
            },
            TrayItem {
                id: "mono-bt".into(),
                app_key: "bluetooth".into(),
                service: ":1.2".into(),
                object_path: "/StatusNotifierItem".into(),
                label: "Bluetooth".into(),
                icon_name: None,
                icon_theme_path: None,
                icon_rgba: Some((4, 4, white_mono)),
                menu_path: None,
                active: true,
            },
        ];
        let mut cfg = SigvConfig::default();
        cfg.theme.polarity = sigv_config::Polarity::Light;
        cfg.theme.material = Material::Matte;
        let light_tok = sigv_chroma::static_preset(sigv_chroma::ChromaScheme::Obsidian)
            .for_polarity(sigv_chroma::ChromaPolarity::Light)
            .clone();
        let mut tray = TrayController::default();
        tray.sync_icons(&items, 1.25, false, light_tok.text_primary);
        assert!(tray.icon_map().get("mono-bt").unwrap().0.contains(":ink:"));
        assert!(!tray.icon_map().get("colorful-app").unwrap().0.contains(":ink:"));
        tray.open(MotionSpec::default(), Instant::now());
        let el = tray.build_element(&cfg, &light_tok, &items, 200.0, 56.0);
        if let Ok(mut renderer) = sigv_render::snapshot::OffscreenRenderer::new() {
            let out = std::path::PathBuf::from("/tmp/sigv-light-tray-icons.png");
            renderer
                .render_element_to_png(
                    el,
                    200,
                    56,
                    1.25,
                    Rgba8::rgb(225, 230, 238),
                    sigv_render::layout::SceneInteraction::default(),
                    &out,
                )
                .expect("render light tray icons png");
        }
    }
}
