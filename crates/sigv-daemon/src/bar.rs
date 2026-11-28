//! SIGV live `sigv-bar` surface builder 1:1 aligned with Stage 2 `surfaces.css` & `SURFACES.md`:
//! - Bottom 38px (default) / Top 38px / Left 48px full mirror
//! - Start monochrome distro trigger (`padding: 0 18px`, `16px` Symbols Nerd Font)
//! - True `W4` Leica Vernier workspace scale (`2x22px` vertical `sig-vivid` blade + bold `01`
//!   with NO box fill, `1x12px` occupied tick, `1x6px` empty tick, 5-slot sliding aperture)
//! - Focus identity (`app_name · truncated_title`)
//! - 3-zone End cluster (`IME + Tray fold` | `Wi-Fi · Volume · Battery` | `HH:MM + Day + 5x5 ■`)

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use chrono::Local;
use sigv_chroma::{ChromaMaterial, ChromaScheme, PolarityTokens, Rgba8};
use sigv_config::{BarEdge, Material, Polarity, SigvConfig};
use sigv_ipc::{CompositorSnapshot, WorkspaceInfo};
use sigv_render::atlas::FontRole;
use sigv_render::layout::{
    Element, WidgetId, blade_h, blade_v, col, row, spacer, square, svg_icon, text,
};

/// Crisp 1.5px geometric SVG icons (strict 0px square caps & miter joins, white for runtime tinting).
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

/// Sliding 5-slot vernier aperture window computed over dynamic Niri workspaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VernierWindow<'a> {
    pub slots: &'a [WorkspaceInfo],
    pub prev_hidden: usize,
    pub next_hidden: usize,
}

/// Compute the locked `W4` fixed-width Sliding Vernier Aperture over an arbitrary workspace list.
pub fn compute_vernier_window(workspaces: &[WorkspaceInfo], max_slots: usize) -> VernierWindow<'_> {
    let max_slots = max_slots.max(1);
    if workspaces.len() <= max_slots {
        return VernierWindow {
            slots: workspaces,
            prev_hidden: 0,
            next_hidden: 0,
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

    VernierWindow {
        slots: &workspaces[start..end],
        prev_hidden: start,
        next_hidden: workspaces.len() - end,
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

/// Read live battery percentage from Linux sysfs if present (zero-poll on redraw), else fallback.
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

/// Build the full declarative `sigv-bar` tree 1:1 aligned with Stage 2 `surfaces.css`.
pub fn build_sigv_bar(
    config: &SigvConfig,
    tokens: &PolarityTokens,
    compositor: &CompositorSnapshot,
    mapped_surfaces: &BTreeSet<String>,
    logical_w: f32,
    logical_h: f32,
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
        Rgba8::rgba(255, 255, 255, 12) // ~0.045
    } else {
        Rgba8::rgba(12, 16, 24, 12) // ~0.045
    };
    let hair = tokens.border_hairline;

    let vertical = config.bar.edge == BarEdge::Left;
    let now = Local::now();

    let launcher_open = mapped_surfaces.contains("sigv-launcher");
    let control_open = mapped_surfaces.contains("sigv-control");
    let inbox_open = mapped_surfaces.contains("sigv-inbox");
    let tray_open = mapped_surfaces.contains("sigv-tray");

    // Root surface container (full edge, 0px corners, calibrated 1px --outline along desktop edge)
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

    // 1. Start trigger (.b-start: full bar height, padding 0 18px, 16px monochrome distro glyph)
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

    // 2. W4 Leica Vernier Aperture (2x22px blade + bold 01, 1x12px occupied tick, 1x6px empty tick)
    let vernier = compute_vernier_window(&compositor.workspaces, config.bar.vernier_slots);
    let mut ws_wrap = if vertical {
        col()
            .w(logical_w)
            .py(8.0)
            .align_center()
            .gap(6.0)
            .id(WidgetId::WorkspaceRail)
    } else {
        row()
            .h(logical_h)
            .px(10.0)
            .align_center()
            .gap(8.0)
            .id(WidgetId::WorkspaceRail)
    };

    if vernier.prev_hidden > 0 {
        let ov_txt = if vertical {
            format!("^{}", vernier.prev_hidden)
        } else {
            format!("‹{}", vernier.prev_hidden)
        };
        ws_wrap = ws_wrap.child(text(ov_txt, FontRole::Mono, 9.5, tokens.text_secondary));
    }

    for ws in vernier.slots {
        let active = ws.is_focused || ws.is_active;
        let occupied = ws.window_count > 0;
        let label = format!("{:02}", ws.idx);

        let slot = if vertical {
            if active {
                col()
                    .w(36.0)
                    .h(28.0)
                    .align_center()
                    .justify_center()
                    .gap(4.0)
                    .hover_bg(elev_sub)
                    .id(WidgetId::WorkspaceSlot(ws.idx))
                    .children([
                        blade_h(22.0, tokens.sig_vivid),
                        text(label, FontRole::Mono, 12.0, tokens.text_primary),
                    ])
            } else {
                let tick_w = if occupied { 12.0 } else { 6.0 };
                let tick_col = if occupied {
                    tokens.text_secondary
                } else {
                    hair
                };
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
            // Exact W4 horizontal active slot: 2x22px vertical sig-vivid blade + 6px gap + 12px Mono numeral
            row()
                .w(34.0)
                .h(26.0)
                .align_center()
                .gap(6.0)
                .hover_bg(elev_sub)
                .id(WidgetId::WorkspaceSlot(ws.idx))
                .children([
                    blade_v(22.0, tokens.sig_vivid),
                    text(label, FontRole::Mono, 12.0, tokens.text_primary),
                ])
        } else {
            // Exact W4 inactive ticks: 1x12px neutral tick (occupied) / 1x6px hairline tick (empty)
            let tick_h = if occupied { 12.0 } else { 6.0 };
            let tick_col = if occupied {
                tokens.text_secondary
            } else {
                hair
            };
            row()
                .w(14.0)
                .h(26.0)
                .align_center()
                .justify_center()
                .hover_bg(elev_sub)
                .id(WidgetId::WorkspaceSlot(ws.idx))
                .child(row().w(1.0).h(tick_h).bg(tick_col))
        };
        ws_wrap = ws_wrap.child(slot);
    }

    if vernier.next_hidden > 0 {
        let ov_txt = if vertical {
            format!("v{}", vernier.next_hidden)
        } else {
            format!("{}›", vernier.next_hidden)
        };
        ws_wrap = ws_wrap.child(text(ov_txt, FontRole::Mono, 9.5, tokens.text_secondary));
    }

    let bat_pct = read_sysfs_battery_pct().unwrap_or(82);

    if vertical {
        // Left 48px Vertical Rail Mirror
        let ime_chip = row()
            .px(6.0)
            .py(2.0)
            .bg(elev_sub)
            .align_center()
            .justify_center()
            .child(text("EN", FontRole::SansMedium, 10.5, tokens.text_primary));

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

        let hh = now.format("%H").to_string();
        let mm = now.format("%M").to_string();
        let day_num = now.format("%d").to_string();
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
                square(5.0, tokens.sig_vivid),
            ]);

        root = root.children([
            start_btn,
            ws_wrap,
            spacer(),
            ime_chip,
            row().w(16.0).h(1.0).bg(hair),
            ctrl_col,
            row().w(16.0).h(1.0).bg(hair),
            clock_col,
        ]);
    } else {
        // Horizontal Bottom / Top 38px Bar (1:1 Stage 2 surfaces.css proportions)
        let app_name = clean_app_label(compositor.focused_window_app_id.as_deref());
        let win_title = compositor
            .focused_window_title
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(|t| truncate_chars(t, 42))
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

        let vsep = || row().w(1.0).h(12.0).bg(hair).shrink(0.0);

        // End Zone 1: Tray & IME (.tray)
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
                    format!("{fold_glyph} 2"),
                    FontRole::Mono,
                    10.0,
                    if tray_open { tokens.sig_vivid } else { tokens.text_muted },
                ),
            ]);
        if tray_open {
            tray_zone = tray_zone.bg(tint);
        }

        // End Zone 2: Hardware Control Cluster (.b-ctrl: Wi-Fi + Volume + Battery)
        let mut ctrl_zone = row()
            .h(logical_h)
            .px(14.0)
            .align_center()
            .gap(14.0)
            .hover_bg(elev_sub)
            .id(WidgetId::StatusCluster)
            .children([
                svg_icon("wifi", ICON_WIFI_SVG, 15.0, tokens.text_secondary),
                row().align_center().gap(5.0).children([
                    svg_icon("vol", ICON_VOL_SVG, 15.0, tokens.text_secondary),
                    text("68", FontRole::Mono, 12.0, tokens.text_primary),
                ]),
                row().align_center().gap(5.0).children([
                    svg_icon("bat", ICON_BAT_SVG, 15.0, tokens.text_secondary),
                    text(format!("{bat_pct}%"), FontRole::Mono, 12.0, tokens.text_primary),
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

        // End Zone 3: Clock + Day + 5x5px Registration Square (.b-clk)
        let time_str = now.format("%H:%M").to_string();
        let date_str = now.format("%a %d").to_string();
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
                square(5.0, tokens.sig_vivid),
            ]);
        if inbox_open {
            clk_zone = clk_zone.bg(tint);
            clk_zone = match config.bar.edge {
                BarEdge::Bottom => clk_zone.border_top(2.0, tokens.sig_vivid),
                BarEdge::Top => clk_zone.border_bottom(2.0, tokens.sig_vivid),
                BarEdge::Left => clk_zone,
            };
        }

        root = root.children([
            start_btn,
            ws_wrap,
            focus_el,
            spacer(),
            row().h(logical_h).align_center().child(vsep()),
            tray_zone,
            row().h(logical_h).align_center().child(vsep()),
            ctrl_zone,
            row().h(logical_h).align_center().child(vsep()),
            clk_zone,
        ]);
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

        let ws_mid = mk_ws(9, 5);
        let w5 = compute_vernier_window(&ws_mid, 5);
        assert_eq!(w5.slots.iter().map(|w| w.idx).collect::<Vec<_>>(), vec![3, 4, 5, 6, 7]);
        assert_eq!(w5.prev_hidden, 2);
        assert_eq!(w5.next_hidden, 2);

        let ws_end = mk_ws(9, 9);
        let w9 = compute_vernier_window(&ws_end, 5);
        assert_eq!(w9.slots.iter().map(|w| w.idx).collect::<Vec<_>>(), vec![5, 6, 7, 8, 9]);
        assert_eq!(w9.prev_hidden, 4);
        assert_eq!(w9.next_hidden, 0);
    }
}
