//! Declarative `sigv-settings` v2 UI Builder (`SURFACES_V2.md §5`).
//!
//! Layout grammar:
//! - Airy 2-pane default (`216px` / `196px` Left Navigation Rail + centered `760px` hairline-row canvas)
//! - Closed-by-default `348px` / `316px` slide-out Right Contextual Inspector (`LIVE STAGE` / `CONFIG DIFF`)
//! - Strict `0px` quad-only geometry, cached `128x128` mineral film grain, `4px` corner micro-ticks,
//!   and locked `Concept 03 · Offset Wireframe Snap` on interactive controls.

use std::sync::Arc;
use std::time::Instant;

use sigv_chroma::Rgba8;
use sigv_config::{
    BarEdge, BarForm, Material, NightLightSchedule, Polarity, SigvConfig, WidgetStyle,
    distro_icons,
};
use sigv_motion::CubicBezier;
use sigv_render::atlas::{DisplayFontPreset, FontRole};
use sigv_render::kit::{
    apply_surface_chrome, hairline_row, push_dot_grid_16, push_outline_1px, recessed_fader_42,
    reg_triad, section_kicker, seg_rail, switch_0px,
};
use sigv_render::layout::{
    Element, PaintCmd, WidgetId, canvas, col, row, spacer, square, svg_icon, text, text_lh,
};
use sigv_render::tokens::{V2Metrics, V2Tokens};
use sigv_render::{PhysicalRect, snap_hairline_px};

use sigv_sys::settings_sys::{BtDevice, bt_device_is_unnamed};

use crate::btpair::BtPairPrompt;
use crate::state::{
    BtPairUi, DomainId, InspectorMode, NAV_GROUPS, SettingsApp, SnapGuide, WeatherField,
};

fn cid(s: impl Into<String>) -> WidgetId {
    WidgetId::Custom(s.into())
}

/// Build the complete declarative UI tree for `sigv-settings` v2.
pub fn build_settings_window(
    app: &SettingsApp,
    logical_w: f32,
    logical_h: f32,
    now: Instant,
) -> Element {
    // Settings is a standalone application window: render solid Matte base + mineral film grain.
    let v2 = V2Tokens::from_polarity(
        &app.tokens,
        app.config.theme.polarity,
        Material::Matte,
        app.config.theme.grain_opacity,
    );
    let compact = logical_w <= 1360.0;
    let rail_w = if compact { 196.0 } else { 216.0 };
    let insp_target_w = if compact { 316.0 } else { 348.0 };
    let insp_p = app.inspector_progress(now);
    let insp_w = (insp_target_w * insp_p).round();

    let left_rail = build_left_rail(app, &v2, rail_w);
    let center_pane = build_center_pane(app, &v2, logical_w - rail_w - insp_w, logical_h, now);

    let mut panes = row()
        .w(logical_w)
        .h(logical_h)
        .clip()
        .children([left_rail, center_pane]);

    if insp_w >= 4.0 {
        panes = panes.child(build_right_inspector(app, &v2, insp_w, insp_target_w));
    }

    apply_surface_chrome(panes, &v2, V2Metrics::CORNER_TICK_PX, true)
}

/* ---------------------------------------------------------------- Left Navigation Rail */

fn build_left_rail(app: &SettingsApp, v2: &V2Tokens, rail_w: f32) -> Element {
    let header = row()
        .full_w()
        .px(14.0)
        .pt(14.0)
        .pb(10.0)
        .align_center()
        .gap(8.0)
        .children([
            reg_triad(v2.sig_vivid),
            text("SETTINGS", FontRole::Mono, 11.0, v2.text_primary),
            spacer(),
            text("v2", FontRole::Mono, 9.5, v2.sig_vivid),
        ]);

    let search_border = if app.search_focused {
        v2.sig_vivid
    } else {
        v2.border_hairline
    };
    let search_label = if app.search_query.is_empty() {
        "Filter domains...".to_string()
    } else {
        app.search_query.clone()
    };
    let search_color = if app.search_query.is_empty() {
        v2.text_muted
    } else {
        v2.text_primary
    };
    let mut search_box = row()
        .full_w()
        .h(30.0)
        .px(9.0)
        .align_center()
        .gap(6.0)
        .bg(v2.surface_base_solid)
        .border_all(1.0, search_border)
        .id(cid("search:focus"))
        .children([
            text(search_label, FontRole::Mono, 10.0, search_color),
            spacer(),
        ]);
    if !app.search_query.is_empty() {
        search_box = search_box.child(
            row()
                .w(18.0)
                .h(18.0)
                .align_center()
                .justify_center()
                .hover_bg(v2.elev_sub)
                .id(cid("search:clear"))
                .child(text("×", FontRole::Mono, 11.0, v2.text_muted)),
        );
    } else {
        search_box = search_box.child(
            row()
                .px(4.0)
                .py(1.0)
                .border_all(1.0, v2.hair_soft)
                .child(text("Ctrl+K", FontRole::Mono, 8.5, v2.text_muted)),
        );
    }

    let search_wrap = row()
        .full_w()
        .px(12.0)
        .pb(10.0)
        .border_bottom(1.0, v2.hair_soft)
        .child(search_box);

    let filtered = app.filtered_domains();
    let mut nav_list = col().full_w().grow(1.0).min_h(0.0).py(8.0).clip();

    for group_name in NAV_GROUPS {
        let items: Vec<_> = filtered
            .iter()
            .copied()
            .filter(|d| d.group == group_name)
            .collect();
        if items.is_empty() {
            continue;
        }
        nav_list = nav_list.child(
            row()
                .full_w()
                .px(14.0)
                .pt(8.0)
                .pb(4.0)
                .child(text(group_name, FontRole::Mono, 8.5, v2.text_muted)),
        );
        for item in items {
            let active = item.id == app.domain;
            let telem = app.nav_telemetry(item.id);
            let mut nav_row = row()
                .full_w()
                .h(34.0)
                .px(14.0)
                .align_center()
                .gap(6.0)
                .bg(if active { v2.tint } else { Rgba8::rgba(0, 0, 0, 0) })
                .hover_bg(if active { v2.tint } else { v2.elev_sub })
                .id(cid(format!("nav:{}", item.key)))
                .children([
                    text(
                        item.name,
                        if active {
                            FontRole::SansMedium
                        } else {
                            FontRole::SansRegular
                        },
                        12.5,
                        if active { v2.text_primary } else { v2.text_secondary },
                    ),
                    spacer(),
                    text(
                        telem,
                        FontRole::Mono,
                        9.0,
                        if active { v2.sig_vivid } else { v2.text_muted },
                    ),
                ]);
            if active {
                let blade_col = v2.sig_vivid;
                nav_row = nav_row.bg_canvas(Arc::new(move |rect, scale, cmds| {
                    let phys = rect.snap_physical(scale);
                    let bw = snap_hairline_px(2.0, scale);
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: phys.x,
                            y: phys.y,
                            w: bw,
                            h: phys.h,
                        },
                        color: blade_col,
                    });
                }));
            }
            nav_list = nav_list.child(nav_row);
        }
    }

    let footer = row()
        .full_w()
        .px(14.0)
        .py(10.0)
        .align_center()
        .gap(7.0)
        .border_top(1.0, v2.hair_soft)
        .children([
            square(5.0, v2.sig_vivid),
            text(
                format!("NIRI 26.04 · {} TOML OK", SigvConfig::MODULES.len()),
                FontRole::Mono,
                9.0,
                v2.text_muted,
            ),
        ]);

    col()
        .w(rail_w)
        .full_h()
        .shrink(0.0)
        .bg(v2.zone_deep)
        .border_right(1.0, v2.hair_soft)
        .children([header, search_wrap, nav_list, footer])
}

/* ---------------------------------------------------------------- Center Airy Canvas */

fn build_center_pane(
    app: &SettingsApp,
    v2: &V2Tokens,
    pane_w: f32,
    pane_h: f32,
    now: Instant,
) -> Element {
    let meta = app.domain.meta();
    let diffs = app.modified_diffs();
    let mod_count = diffs.len();

    let inspect_active = app.inspector_open && app.inspector_mode == InspectorMode::LiveStage;
    let diff_active = app.inspector_open && app.inspector_mode == InspectorMode::ConfigDiff;

    let mut header_actions = row().align_center().gap(8.0).shrink(0.0);
    header_actions = header_actions.child(
        row()
            .h(26.0)
            .px(10.0)
            .align_center()
            .gap(5.0)
            .bg(if mod_count > 0 { v2.s_fill } else { v2.elev_sub })
            .border_all(
                1.0,
                if mod_count > 0 {
                    v2.sig_secondary
                } else {
                    v2.border_hairline
                },
            )
            .hover_bg(v2.tint)
            .id(cid("insp:diff"))
            .child(text(
                format!("Modified ({mod_count})"),
                FontRole::Mono,
                10.0,
                if mod_count > 0 {
                    v2.sig_secondary
                } else {
                    v2.text_muted
                },
            )),
    );
    header_actions = header_actions.child(header_toggle_btn(
        "Inspect",
        inspect_active,
        "insp:stage",
        v2,
    ));
    header_actions = header_actions.child(header_toggle_btn("Diff", diff_active, "insp:diff", v2));

    let sticky_header = row()
        .full_w()
        .px(32.0)
        .py(18.0)
        .align_center()
        .gap(16.0)
        .border_bottom(1.0, v2.hair_soft)
        .shrink(0.0)
        .children([
            col().grow(1.0).min_w(0.0).gap(3.0).children([
                text_lh(meta.name, FontRole::SansLight, 28.0, 31.0, v2.text_primary),
                text(
                    format!("{} · {}", meta.file, meta.subtitle),
                    FontRole::Mono,
                    10.0,
                    v2.text_muted,
                ),
            ]),
            header_actions,
        ]);

    // Centered single column (max-width 760px) surrounded by gallery negative space + 0px scrollbar
    let vp_h = (pane_h - 84.0 - if app.status_banner.is_some() { 32.0 } else { 0.0 }).max(240.0);
    app.viewport_h.set(vp_h);
    let content_h = app.estimated_content_height();
    let max_scroll = (content_h - vp_h).max(0.0);
    let cur_scroll = app.canvas_scroll.clamp(0.0, max_scroll);

    let col_w = (pane_w - 58.0).clamp(280.0, 760.0);
    let domain_body = build_domain_body(app, v2, col_w, now);

    // Apply clamped vertical scroll offset cleanly via negative top margin inside clipped viewport
    let scrollable = col()
        .w(col_w)
        .min_w(0.0)
        .pt(20.0)
        .pb(36.0)
        .gap(18.0)
        .margin_top(-cur_scroll)
        .child(domain_body);

    let scroll_body = row()
        .grow(1.0)
        .min_w(0.0)
        .full_h()
        .justify_center()
        .clip()
        .child(scrollable);

    let mut scroll_viewport = row()
        .full_w()
        .grow(1.0)
        .min_h(0.0)
        .clip()
        .child(scroll_body);

    if max_scroll > 1.0 {
        let thumb_ratio = (vp_h / content_h.max(vp_h)).clamp(0.10, 0.92);
        let scroll_frac = (cur_scroll / max_scroll).clamp(0.0, 1.0);
        let track_bg = v2.zone_deep;
        let track_border = v2.hair_soft;
        let thumb_col = v2.sig_vivid.with_alpha_f32(0.72);
        let scrollbar = canvas(Arc::new(move |rect, scale, cmds| {
            let phys = rect.snap_physical(scale);
            cmds.push(PaintCmd::SolidQuad {
                rect: phys,
                color: track_bg,
            });
            let bw = snap_hairline_px(1.0, scale);
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: phys.x,
                    y: phys.y,
                    w: bw,
                    h: phys.h,
                },
                color: track_border,
            });
            let pad = (4.0 * scale).round() as i32;
            let avail_h = (phys.h - 2 * pad).max(16);
            let thumb_h = ((avail_h as f32) * thumb_ratio).round().max(24.0) as i32;
            let travel = (avail_h - thumb_h).max(0);
            let thumb_y = phys.y + pad + ((travel as f32) * scroll_frac).round() as i32;
            let bar_w = (phys.w - bw * 2).max(2);
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: phys.x + bw + (phys.w - bw - bar_w) / 2,
                    y: thumb_y,
                    w: bar_w,
                    h: thumb_h,
                },
                color: thumb_col,
            });
        }))
        .w(8.0)
        .full_h()
        .shrink(0.0)
        .id(cid("pad2d:canvas_scrollbar"));
        scroll_viewport = scroll_viewport.child(scrollbar);
    }

    let mut root = col()
        .grow(1.0)
        .min_w(0.0)
        .h(pane_h)
        .children([sticky_header, scroll_viewport]);

    if let Some(msg) = &app.status_banner {
        root = root.child(
            row()
                .full_w()
                .px(32.0)
                .py(7.0)
                .align_center()
                .gap(8.0)
                .bg(v2.zone_deep)
                .border_top(1.0, v2.hair_soft)
                .children([
                    square(5.0, v2.sig_vivid),
                    text(msg, FontRole::Mono, 10.0, v2.text_secondary),
                    spacer(),
                    text(app.status_tag, FontRole::Mono, 9.0, v2.sig_vivid),
                ]),
        );
    }

    root
}

fn header_toggle_btn(label: &str, active: bool, action: &str, v2: &V2Tokens) -> Element {
    row()
        .h(26.0)
        .px(11.0)
        .align_center()
        .justify_center()
        .bg(if active { v2.sig_vivid } else { v2.elev_sub })
        .hover_bg(if active { v2.sig_vivid } else { v2.tint })
        .border_all(1.0, if active { v2.sig_vivid } else { v2.border_hairline })
        .id(cid(action))
        .child(text(
            label,
            FontRole::Mono,
            10.0,
            if active { v2.on_vivid } else { v2.text_primary },
        ))
}

/* ---------------------------------------------------------------- 11 Domain Canvases */

fn build_domain_body(app: &SettingsApp, v2: &V2Tokens, col_w: f32, now: Instant) -> Element {
    match app.domain {
        DomainId::Appearance => build_appearance_domain(app, v2, col_w),
        DomainId::Surfaces => build_surfaces_domain(app, v2),
        DomainId::Widgets => build_widgets_domain(app, v2),
        DomainId::Motion => build_motion_domain(app, v2, now),
        DomainId::Displays => build_displays_domain(app, v2, col_w),
        DomainId::Network => build_network_domain(app, v2),
        DomainId::Bluetooth => build_bluetooth_domain(app, v2),
        DomainId::Audio => build_audio_domain(app, v2),
        DomainId::Input => build_input_domain(app, v2),
        DomainId::Power => build_power_domain(app, v2),
        DomainId::System => build_system_domain(app, v2),
    }
}

fn build_appearance_domain(app: &SettingsApp, v2: &V2Tokens, col_w: f32) -> Element {
    // 1) Graphical Picker: Paginated 4x2 Wallpaper Gallery + 6-Color OKLCH Swatch Strip + Library Bar
    let total_walls = app.wallpapers.len();
    let per_page = 8usize;
    let total_pages = total_walls.div_ceil(per_page).max(1);
    let page = app.wall_page.min(total_pages - 1);
    let page_start = page * per_page;
    let page_end = (page_start + per_page).min(total_walls);

    let wall_btn = |label: &str, active: bool, action: &str| -> Element {
        row()
            .h(22.0)
            .px(8.0)
            .align_center()
            .bg(if active { v2.tint } else { v2.surface_base_solid })
            .hover_bg(v2.elev_sub)
            .border_all(1.0, if active { v2.sig_vivid } else { v2.border_hairline })
            .shrink(0.0)
            .id(cid(action))
            .child(
                text(
                    label,
                    FontRole::Mono,
                    9.0,
                    if active { v2.sig_vivid } else { v2.text_secondary },
                )
                .shrink(0.0),
            )
    };

    let wall_header = row()
        .full_w()
        .pb(8.0)
        .align_center()
        .gap(8.0)
        .border_bottom(1.0, v2.border_hairline)
        .children([
            text("01", FontRole::Mono, 10.0, v2.sig_vivid).shrink(0.0),
            text(
                format!("WALLPAPER & LIVE OKLCH CHROMA · {total_walls}"),
                FontRole::Mono,
                10.0,
                v2.text_primary,
            )
            .shrink(0.0),
            spacer(),
            wall_btn("+ FILE", false, "wall:pick_file"),
            wall_btn("+ FOLDER", app.wall_dir_editor_open, "wall:dir:toggle_add"),
            wall_btn("OPEN", false, "wall:open_folder"),
            wall_btn("REFRESH", false, "wall:refresh"),
        ]);

    let mut wall_section = col().full_w().gap(10.0).child(wall_header);

    if total_walls > 0 {
        let cols = 4usize;
        let gap = 8.0_f32;
        let tile_w = ((col_w - gap * (cols as f32 - 1.0)) / cols as f32).floor();
        let tile_h = (tile_w * 0.56).round().clamp(64.0, 96.0);
        for chunk in app.wallpapers[page_start..page_end].chunks(cols) {
            let mut r = row().full_w().gap(gap);
            for (local_i, thumb) in chunk.iter().enumerate() {
                let global_i = app
                    .wallpapers
                    .iter()
                    .position(|w| w.path == thumb.path)
                    .unwrap_or(page_start + local_i);
                let active = app.config.theme.wallpaper.as_ref() == Some(&thumb.path);
                let tile = col()
                    .w(tile_w)
                    .h(tile_h)
                    .border_all(1.0, if active { v2.sig_vivid } else { v2.border_hairline })
                    .clip()
                    .id(cid(format!("wall:{global_i}")))
                    .bg_image(
                        thumb.key.clone(),
                        thumb.width,
                        thumb.height,
                        Arc::clone(&thumb.rgba),
                    )
                    .children([
                        spacer(),
                        row()
                            .full_w()
                            .px(6.0)
                            .py(3.0)
                            .bg(Rgba8::rgba(8, 10, 14, 185))
                            .child(text(
                                &thumb.label,
                                FontRole::Mono,
                                8.5,
                                if active { v2.sig_vivid } else { Rgba8::rgb(240, 244, 250) },
                            )),
                    ]);
                r = r.child(tile);
            }
            wall_section = wall_section.child(r);
        }

        if total_pages > 1 {
            let pager = row()
                .full_w()
                .h(26.0)
                .align_center()
                .justify_between()
                .children([
                    wall_btn("‹ PREV", false, "wall:page:prev"),
                    text(
                        format!(
                            "PAGE {} / {}  ·  SHOWING {}-{} OF {}",
                            page + 1,
                            total_pages,
                            page_start + 1,
                            page_end,
                            total_walls
                        ),
                        FontRole::Mono,
                        9.0,
                        v2.text_muted,
                    ),
                    wall_btn("NEXT ›", false, "wall:page:next"),
                ]);
            wall_section = wall_section.child(pager);
        }
    }

    // 6-color OKLCH live token strip
    let swatches = [
        ("VIVID", v2.sig_vivid),
        ("SOFT", v2.sig_soft),
        ("SEC", v2.sig_secondary),
        ("TER", v2.sig_tertiary),
        ("BASE", v2.surface_base_solid),
        ("ELEV", v2.surface_elevated_solid),
    ];
    let mut sw_row = row().full_w().gap(6.0);
    for (label, col_rgba) in swatches {
        let luma = 0.2126 * f32::from(col_rgba.r)
            + 0.7152 * f32::from(col_rgba.g)
            + 0.0722 * f32::from(col_rgba.b);
        let fg = if luma > 138.0 {
            Rgba8::rgb(0x0d, 0x10, 0x16)
        } else {
            Rgba8::rgb(0xf6, 0xf8, 0xfc)
        };
        sw_row = sw_row.child(
            col()
                .grow(1.0)
                .basis(0.0)
                .px(7.0)
                .py(6.0)
                .gap(2.0)
                .bg(col_rgba)
                .border_all(1.0, v2.outline)
                .children([
                    text(label, FontRole::Mono, 8.5, fg),
                    text(
                        col_rgba.to_hex().to_uppercase(),
                        FontRole::Mono,
                        8.5,
                        fg.with_alpha_f32(0.84),
                    ),
                ]),
        );
    }
    wall_section = wall_section.child(sw_row);

    // Compact Wallpaper Folders bar (custom dirs + default ~/Pictures/Wallpapers)
    let default_user_dir = app.default_user_wallpaper_dir();
    let default_exists = default_user_dir.is_dir();
    let mut dir_chips = row().align_center().gap(6.0).shrink(0.0);
    if app.config.theme.wallpaper_dirs.is_empty() {
        if default_exists {
            dir_chips = dir_chips.child(text(
                "~/Pictures/Wallpapers",
                FontRole::Mono,
                9.5,
                v2.text_secondary,
            ));
        } else {
            dir_chips = dir_chips.child(wall_btn(
                "CREATE ~/Pictures/Wallpapers",
                true,
                "wall:create_default_dir",
            ));
        }
    } else {
        for (i, d) in app.config.theme.wallpaper_dirs.iter().take(3).enumerate() {
            let name = d
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("folder");
            dir_chips = dir_chips.child(
                row()
                    .h(22.0)
                    .px(7.0)
                    .align_center()
                    .gap(5.0)
                    .bg(v2.surface_base_solid)
                    .border_all(1.0, v2.border_hairline)
                    .hover_bg(v2.elev_sub)
                    .id(cid(format!("wall:dir:remove:{i}")))
                    .children([
                        text(truncate_chars(name, 16), FontRole::Mono, 9.0, v2.text_primary),
                        text("×", FontRole::Mono, 9.5, v2.sig_vivid),
                    ]),
            );
        }
    }
    wall_section = wall_section.child(hairline_row(
        "Wallpaper Library Folders",
        Some("Scans ~/Pictures/Wallpapers + custom folders (cached in ~/.cache/sigv/wall-thumbs)."),
        app.is_key_modified("theme.toml", "wallpaper_dirs"),
        dir_chips,
        v2,
    ));

    if app.wall_dir_editor_open {
        let input_text = if app.wall_dir_input.is_empty() {
            "Type folder path (e.g. ~/Pictures/Wallpapers) or click BROWSE...".to_string()
        } else {
            truncate_chars(&app.wall_dir_input, 54)
        };
        wall_section = wall_section.child(
            row()
                .full_w()
                .py(6.0)
                .gap(8.0)
                .align_center()
                .border_bottom(1.0, v2.hair_soft)
                .children([
                    row()
                        .grow(1.0)
                        .h(28.0)
                        .px(10.0)
                        .align_center()
                        .bg(v2.surface_base_solid)
                        .border_all(
                            1.0,
                            if app.wall_dir_focused {
                                v2.sig_vivid
                            } else {
                                v2.border_hairline
                            },
                        )
                        .id(cid("wall:dir:focus"))
                        .clip()
                        .child(text(
                            input_text,
                            FontRole::Mono,
                            10.0,
                            if app.wall_dir_input.is_empty() {
                                v2.text_muted
                            } else {
                                v2.text_primary
                            },
                        )),
                    wall_btn("BROWSE", false, "wall:dir:browse"),
                    wall_btn("ADD DIR", true, "wall:dir:add"),
                ]),
        );
    }

    // 2) Hairline-separated rows for Polarity, Material, Scheme, Grain, Font, Blur, Outline
    let scheme = app.config.theme.scheme.as_str();
    let grain = app.config.theme.grain_opacity;
    let font_id = app.config.theme.display_font.as_str();
    let blur_frac = (app.config.theme.blur_radius_px as f32 / 40.0).clamp(0.0, 1.0);

    let controls = col().full_w().children([
        section_kicker("02", "POLARITY, MATERIAL & TYPOGRAPHY", Some("THEME.TOML"), v2),
        hairline_row(
            "Polarity Mode",
            Some("First-class Dark matte-slate or Light gallery-paper contrast calibration."),
            app.is_key_modified("theme.toml", "polarity"),
            seg_rail(
                &[
                    ("Dark", app.config.theme.polarity == Polarity::Dark, cid("theme:pol:dark")),
                    ("Light", app.config.theme.polarity == Polarity::Light, cid("theme:pol:light")),
                ],
                v2,
            ),
            v2,
        ),
        hairline_row(
            "Compositor Surface Material",
            Some("Single-pass Wayland ext-background-effect blur or 100% opaque Matte Solid."),
            app.is_key_modified("theme.toml", "material"),
            seg_rail(
                &[
                    ("Blur", app.config.theme.material == Material::Blur, cid("theme:mat:blur")),
                    ("Matte", app.config.theme.material == Material::Matte, cid("theme:mat:matte")),
                ],
                v2,
            ),
            v2,
        ),
        hairline_row(
            "OKLCH Chroma Scheme",
            Some("Wallpaper-derived palette or static Obsidian / Chalk reference presets."),
            app.is_key_modified("theme.toml", "scheme"),
            seg_rail(
                &[
                    ("Viv", scheme == "vivid", cid("theme:scheme:vivid")),
                    ("Adj", scheme == "adjacent", cid("theme:scheme:adjacent")),
                    ("Ind", scheme == "industrial", cid("theme:scheme:industrial")),
                    ("Obs", scheme == "obsidian", cid("theme:scheme:obsidian")),
                    ("Chk", scheme == "chalk", cid("theme:scheme:chalk")),
                ],
                v2,
            ),
            v2,
        ),
        hairline_row(
            "Mineral Film Grain",
            Some("Static 128x128 R8 shader noise tile (0% Eco / 3.2% Standard / 6% Heavy)."),
            app.is_key_modified("theme.toml", "grain_opacity"),
            seg_rail(
                &[
                    ("0%", grain < 0.005, cid("theme:grain:0")),
                    ("3.2%", (grain - 0.032).abs() < 0.008, cid("theme:grain:3")),
                    ("6%", grain >= 0.050, cid("theme:grain:6")),
                ],
                v2,
            ),
            v2,
        ),
        hairline_row(
            "Display Clock Font Preset",
            Some("Shared by Dashboard, Clock Widget & Lock Screen."),
            app.is_key_modified("theme.toml", "display_font"),
            seg_rail(
                &[
                    ("01 Serif", font_id == "01", cid("theme:font:01")),
                    ("02 Arch", font_id == "02", cid("theme:font:02")),
                    ("03 Swiss", font_id == "03", cid("theme:font:03")),
                    ("05 Mono", font_id == "05", cid("theme:font:05")),
                ],
                v2,
            ),
            v2,
        ),
        hairline_row(
            "Polarity-Matched 1px Surface Outline",
            Some("Guards panel edges across bright snow glare and dark terminals."),
            app.is_key_modified("theme.toml", "outline_1px"),
            switch_0px(app.config.theme.outline_1px, cid("theme:outline"), v2),
            v2,
        ),
        row().full_w().pt(10.0).child(recessed_fader_42(
            "COMPOSITOR BLUR RADIUS",
            &format!("{}px", app.config.theme.blur_radius_px),
            blur_frac,
            cid("fader:blur_radius"),
            v2,
        )),
    ]);

    let eco_sec = col().full_w().children([
        section_kicker("03", "ECOSYSTEM SKINNING (DOLPHIN & UTILITIES)", Some("ISOLATED SYNC"), v2),
        hairline_row(
            "Sync Dolphin / Qt6 Theme (qt6ct)",
            Some("Writes qt6ct/colors/sigv.conf & breeze/breeze-dark icons; never edits KDE kdeglobals."),
            app.is_key_modified("theme.toml", "sync_qt6ct_theme"),
            switch_0px(app.config.theme.sync_qt6ct_theme, cid("theme:qt6ct"), v2),
            v2,
        ),
        hairline_row(
            "Sync Wofi & Utility Palette",
            Some("Exports 0px OKLCH wofi/sigv-style.css & palette.env for cliphist, emoji, and slurp."),
            app.is_key_modified("theme.toml", "sync_wofi_theme"),
            switch_0px(app.config.theme.sync_wofi_theme, cid("theme:wofi"), v2),
            v2,
        ),
        hairline_row(
            "Dolphin Open-With Service Cache",
            Some("Runs `XDG_MENU_PREFIX=plasma- kbuildsycoca6` to keep file associations intact under Niri."),
            false,
            wall_btn("REBUILD CACHE", false, "theme:rebuild_dolphin"),
            v2,
        ),
    ]);

    // Definite width instead of `full_w()`: taffy 0.7 mis-sizes auto-height columns
    // whose width is a percentage of another percentage-width column, using width-0
    // text measurements that inflate the page by thousands of pixels and push the
    // controls far below the fold.
    col()
        .w(col_w)
        .gap(20.0)
        .children([
            wall_section.shrink(0.0),
            controls.shrink(0.0),
            eco_sec.shrink(0.0),
        ])
}

fn build_surfaces_domain(app: &SettingsApp, v2: &V2Tokens) -> Element {
    let mark_icon = distro_icons::resolve(&app.config.bar.distro_mark);
    let mark_subtitle = format!(
        "Monochrome SVG · {} · 16px in the 42px start trigger.",
        mark_icon.name
    );

    // 6×2 icon rail: each chip is the real 16px bar glyph, drawn through the same SVG atlas.
    let mut mark_grid = col().gap(6.0).shrink(0.0);
    for chunk in distro_icons::DISTRO_ICONS.chunks(6) {
        let mut grid_row = row().gap(6.0).align_center().shrink(0.0);
        for icon in chunk {
            let active = icon.id == mark_icon.id;
            grid_row = grid_row.child(
                row()
                    .w(30.0)
                    .h(30.0)
                    .align_center()
                    .justify_center()
                    .bg(if active { v2.v_12 } else { v2.elev_sub })
                    .border_all(
                        1.0,
                        if active {
                            v2.sig_vivid
                        } else {
                            v2.border_hairline
                        },
                    )
                    .hover_bg(v2.tint)
                    .id(cid(format!("bar:mark:{}", icon.id)))
                    .child(svg_icon(
                        format!("distro:{}", icon.id),
                        icon.svg,
                        16.0,
                        if active {
                            v2.sig_vivid
                        } else {
                            v2.text_secondary
                        },
                    )),
            );
        }
        mark_grid = mark_grid.child(grid_row);
    }
    let mark_preview = row()
        .w(42.0)
        .h(42.0)
        .align_center()
        .justify_center()
        .bg(v2.v_12)
        .border_all(1.0, v2.sig_vivid)
        .shrink(0.0)
        .child(svg_icon(
            format!("distro:preview:{}", mark_icon.id),
            mark_icon.svg,
            22.0,
            v2.sig_vivid,
        ));
    let mark_ctrl = row()
        .align_center()
        .gap(10.0)
        .shrink(0.0)
        .children([mark_preview, mark_grid]);

    let bar_sec = col().full_w().children([
        section_kicker("01", "FLOATING SIGV-BAR", Some("BAR.TOML"), v2),
        hairline_row(
            "Floating Bar Form",
            Some("Form A unified rail (default) or Form B 3 independent floating islands."),
            app.is_key_modified("bar.toml", "form"),
            seg_rail(
                &[
                    ("Form A · Rail", app.config.bar.form == BarForm::Rail, cid("bar:form:rail")),
                    ("Form B · Tri", app.config.bar.form == BarForm::TriIsland, cid("bar:form:tri")),
                ],
                v2,
            ),
            v2,
        ),
        hairline_row(
            "Form B Hairline Bridge",
            Some("Optional 1px --v-28 hairline spanning behind detached Tri-Island gaps."),
            app.is_key_modified("bar.toml", "tri_bridge"),
            switch_0px(app.config.bar.tri_bridge, cid("bar:bridge"), v2),
            v2,
        ),
        hairline_row(
            "Screen Anchor Edge",
            Some("Detached floating margin 10px 14px (Bottom/Top) or Left 48px vertical."),
            app.is_key_modified("bar.toml", "edge"),
            seg_rail(
                &[
                    ("Bottom", app.config.bar.edge == BarEdge::Bottom, cid("bar:edge:bottom")),
                    ("Top", app.config.bar.edge == BarEdge::Top, cid("bar:edge:top")),
                    ("Left", app.config.bar.edge == BarEdge::Left, cid("bar:edge:left")),
                ],
                v2,
            ),
            v2,
        ),
        hairline_row(
            "Launcher Mark",
            Some(mark_subtitle.as_str()),
            app.is_key_modified("bar.toml", "distro_mark"),
            mark_ctrl,
            v2,
        ),
        {
            let mut tray_ctrl = row().align_center().gap(6.0);
            if app.config.bar.pinned_tray_items.is_empty() {
                tray_ctrl = tray_ctrl.child(text(
                    "ALL FOLDED IN ^",
                    FontRole::Mono,
                    9.5,
                    v2.text_muted,
                ));
            } else {
                for key in app.config.bar.pinned_tray_items.iter().take(4) {
                    tray_ctrl = tray_ctrl.child(
                        row()
                            .h(24.0)
                            .px(7.0)
                            .align_center()
                            .gap(5.0)
                            .bg(v2.surface_base_solid)
                            .border_all(1.0, v2.border_hairline)
                            .hover_bg(v2.elev_sub)
                            .id(cid(format!("bar:tray:unpin:{key}")))
                            .children([
                                text(key.clone(), FontRole::Mono, 9.5, v2.text_primary),
                                text("×", FontRole::Mono, 10.0, v2.sig_vivid),
                            ]),
                    );
                }
                tray_ctrl = tray_ctrl.child(
                    row()
                        .h(24.0)
                        .px(8.0)
                        .align_center()
                        .border_all(1.0, v2.border_hairline)
                        .hover_bg(v2.elev_sub)
                        .id(cid("bar:tray:clear"))
                        .child(text("FOLD ALL", FontRole::Mono, 9.0, v2.text_secondary)),
                );
            }
            hairline_row(
                "Pinned System Tray Apps",
                Some("New apps fold into ^ by default. Middle-click any icon or click Pin in ^ to toggle."),
                app.is_key_modified("bar.toml", "pinned_tray_items"),
                tray_ctrl,
                v2,
            )
        },
    ]);

    let lock_to = app.config.lock.inactivity_timeout_secs;
    let lock_sec = col().full_w().children([
        section_kicker("02", "TWO-STAGE LOCK SCREEN (SIGV-LOCK)", Some("LOCK.TOML"), v2),
        hairline_row(
            "Show Stage 1 Corner Micro-Widgets",
            Some("Display weather/battery top-right & pixel-aperture now-playing bottom-left."),
            app.is_key_modified("lock.toml", "stage1_micro_widgets"),
            switch_0px(app.config.lock.stage1_micro_widgets, cid("lock:micro"), v2),
            v2,
        ),
        hairline_row(
            "Stage 2 Inactivity Auto-Return",
            Some("Clears passphrase and returns to 0.0% GPU Stage 1 Ambient Rest."),
            app.is_key_modified("lock.toml", "inactivity_timeout_secs"),
            seg_rail(
                &[
                    ("8s", lock_to == 8, cid("lock:timeout:8")),
                    ("12s", lock_to == 12, cid("lock:timeout:12")),
                    ("20s", lock_to == 20, cid("lock:timeout:20")),
                ],
                v2,
            ),
            v2,
        ),
    ]);

    let tile_span = |k: &str| -> u8 {
        app.config
            .controls
            .tiles
            .iter()
            .find_map(|raw| {
                let t = raw.trim().to_ascii_lowercase();
                let (id, sp) = match t.split_once(':') {
                    Some((i, s)) => (i.trim(), s.trim().parse::<u8>().unwrap_or(1)),
                    None => (t.as_str(), 1),
                };
                (id == k).then_some(sp.clamp(1, 2))
            })
            .unwrap_or(0)
    };
    let has_mic_slider = app
        .config
        .controls
        .sliders
        .iter()
        .any(|s| s.eq_ignore_ascii_case("mic"));
    let tiles_modified = app.is_key_modified("controls.toml", "tiles");

    let mut ctrl_tiles_sec = col().full_w().child(section_kicker(
        "03",
        "CONTROL CENTER 4-UNIT GRID (SIGV-CONTROL)",
        Some("CONTROLS.TOML"),
        v2,
    ));
    for (key, title, desc) in [
        ("wifi", "Wi-Fi Tile", "Long-press or right-click to open Network settings."),
        ("bluetooth", "Bluetooth Tile", "Long-press or right-click to open Bluetooth settings."),
        ("dnd", "Do Not Disturb Tile", "Silences non-critical notification toasts."),
        ("theme", "Dark / Light Polarity Tile", "Long-press to open Appearance settings."),
        ("material", "Frosted / Matte Tile", "Toggles Niri compositor blur surface treatment."),
        ("power_profile", "Power Mode Tile", "Cycles Saver / Balanced / Performance profiles."),
        ("mic_mute", "Microphone Mute Tile", "Quick source mute toggle (grows panel upward)."),
        ("caffeine", "Keep Awake (Prevent Lock) Tile", "Inhibits auto-lock and sleep; long-press for Power."),
        ("night_light", "Night Light Tile", "Warm display toggle; long-press for Displays & schedule."),
    ] {
        let sp = tile_span(key);
        ctrl_tiles_sec = ctrl_tiles_sec.child(hairline_row(
            title,
            Some(desc),
            tiles_modified,
            seg_rail(
                &[
                    ("Off", sp == 0, cid(format!("ctrl:tile:{key}:0"))),
                    ("1×1", sp == 1, cid(format!("ctrl:tile:{key}:1"))),
                    ("2×1", sp == 2, cid(format!("ctrl:tile:{key}:2"))),
                ],
                v2,
            ),
            v2,
        ));
    }
    ctrl_tiles_sec = ctrl_tiles_sec.child(hairline_row(
        "Show Input (Mic) Fader",
        Some("Adds a 42px microphone gain fader; long-press any audio slider for Audio settings."),
        app.is_key_modified("controls.toml", "sliders"),
        switch_0px(has_mic_slider, cid("ctrl:slider:mic"), v2),
        v2,
    ));

    let mut launcher_pin_ctrl = row().align_center().gap(6.0);
    match &app.config.controls.launcher_pinned_apps {
        None => {
            launcher_pin_ctrl = launcher_pin_ctrl.child(text(
                "AUTO-DETECTED (EDIT IN LAUNCHER)",
                FontRole::Mono,
                9.5,
                v2.text_muted,
            ));
        }
        Some(list) if list.is_empty() => {
            launcher_pin_ctrl = launcher_pin_ctrl
                .child(text("NONE PINNED", FontRole::Mono, 9.5, v2.text_muted))
                .child(
                    row()
                        .h(24.0)
                        .px(8.0)
                        .align_center()
                        .border_all(1.0, v2.border_hairline)
                        .hover_bg(v2.elev_sub)
                        .id(cid("launcher:pin:reset"))
                        .child(text("RESTORE AUTO", FontRole::Mono, 9.0, v2.text_secondary)),
                );
        }
        Some(list) => {
            for key in list.iter().take(4) {
                let short = key.rsplit('.').next().unwrap_or(key);
                launcher_pin_ctrl = launcher_pin_ctrl.child(
                    row()
                        .h(24.0)
                        .px(7.0)
                        .align_center()
                        .gap(5.0)
                        .bg(v2.surface_base_solid)
                        .border_all(1.0, v2.border_hairline)
                        .hover_bg(v2.elev_sub)
                        .id(cid(format!("launcher:pin:remove:{key}")))
                        .children([
                            text(short.to_string(), FontRole::Mono, 9.5, v2.text_primary),
                            text("×", FontRole::Mono, 10.0, v2.sig_vivid),
                        ]),
                );
            }
            launcher_pin_ctrl = launcher_pin_ctrl.child(
                row()
                    .h(24.0)
                    .px(8.0)
                    .align_center()
                    .border_all(1.0, v2.border_hairline)
                    .hover_bg(v2.elev_sub)
                    .id(cid("launcher:pin:reset"))
                    .child(text("RESET AUTO", FontRole::Mono, 9.0, v2.text_secondary)),
            );
        }
    }
    let launcher_sec = col().full_w().children([
        section_kicker("04", "LAUNCHER PINNED APPS (SIGV-LAUNCHER)", Some("CONTROLS.TOML"), v2),
        hairline_row(
            "Pinned Quick-Launch Slots (Up to 4)",
            Some("Edit directly in Launcher via EDIT button, PIN on any row, Alt+P, or right-click."),
            app.is_key_modified("controls.toml", "launcher_pinned_apps"),
            launcher_pin_ctrl,
            v2,
        ),
        // Zero-size scroll-extent sentinel; never hit-tested, never hovered.
        col().w(0.0).h(0.0).id(cid("surfaces:content-end")),
    ]);

    col()
        .full_w()
        .gap(20.0)
        .children([bar_sec, lock_sec, ctrl_tiles_sec, launcher_sec])
}

fn build_widgets_domain(app: &SettingsApp, v2: &V2Tokens) -> Element {
    let native_sec = col().full_w().children([
        section_kicker("01", "CORNER-STAGGERED DESKTOP WIDGETS", Some("WIDGETS.TOML"), v2),
        hairline_row(
            "Surface Treatment",
            Some("Wireframe adaptive backing (default), 26px Frosted Blur, or 100% Matte Solid."),
            app.is_key_modified("widgets.toml", "style"),
            seg_rail(
                &[
                    ("Wireframe", app.config.widgets.style == WidgetStyle::Wireframe, cid("widget:style:wireframe")),
                    ("Frosted", app.config.widgets.style == WidgetStyle::Frosted, cid("widget:style:frosted")),
                    ("Matte", app.config.widgets.style == WidgetStyle::Matte, cid("widget:style:matte")),
                ],
                v2,
            ),
            v2,
        ),
        hairline_row(
            "Occlusion Auto-Sleep (Zero-Idle Guard)",
            Some("Dims to 0.42 opacity and pauses redraws when covered by windows or Dashboard."),
            app.is_key_modified("widgets.toml", "occluded_auto_sleep"),
            switch_0px(app.config.widgets.occluded_auto_sleep, cid("widget:occlusion"), v2),
            v2,
        ),
        hairline_row(
            "Top-Left · Poster Clock & Solar",
            Some("Monumental display font clock, live temperature, and sunrise/sunset daylight rail."),
            app.is_key_modified("widgets.toml", "builtin_clock"),
            switch_0px(app.config.widgets.builtin_clock, cid("widget:clock"), v2),
            v2,
        ),
        hairline_row(
            "Top-Right · Minimal Agenda & Telemetry",
            Some("Live .ics agenda schedule with compact 3-column CPU / MEM / BAT meter footer."),
            app.is_key_modified("widgets.toml", "builtin_agenda"),
            switch_0px(app.config.widgets.builtin_agenda, cid("widget:agenda"), v2),
            v2,
        ),
        hairline_row(
            "Bottom-Right · Pixel-Aperture Album Frame",
            Some("Independent Per-Track Album Chroma artwork; auto-hides when media is stopped."),
            app.is_key_modified("widgets.toml", "builtin_media"),
            switch_0px(app.config.widgets.builtin_media, cid("widget:media"), v2),
            v2,
        ),
    ]);

    // Section 02: Read-Only Cloud Calendar (.ics)
    let cadence = app.config.widgets.agenda_ics_refresh_mins;
    let ics_display = if app.ics_url_input.is_empty() {
        if app.ics_input_focused {
            "Type or Ctrl+V https:// / webcal:// .ics URL...".to_string()
        } else {
            "Click to add iCloud / Google / Nextcloud .ics URL...".to_string()
        }
    } else {
        truncate_chars(&app.ics_url_input, 54)
    };
    let ics_input_row = row()
        .full_w()
        .py(10.0)
        .gap(8.0)
        .align_center()
        .border_bottom(1.0, v2.hair_soft)
        .children([
            row()
                .grow(1.0)
                .h(30.0)
                .px(10.0)
                .align_center()
                .bg(v2.surface_base_solid)
                .border_all(
                    1.0,
                    if app.ics_input_focused {
                        v2.sig_vivid
                    } else {
                        v2.border_hairline
                    },
                )
                .id(cid("widget:ics:focus"))
                .clip()
                .child(text(
                    ics_display,
                    FontRole::Mono,
                    10.0,
                    if app.ics_url_input.is_empty() {
                        v2.text_muted
                    } else {
                        v2.text_primary
                    },
                )),
            row()
                .h(30.0)
                .px(9.0)
                .align_center()
                .bg(v2.surface_base_solid)
                .hover_bg(v2.elev_sub)
                .border_all(1.0, v2.border_hairline)
                .shrink(0.0)
                .id(cid("widget:ics:paste"))
                .child(text("PASTE", FontRole::Mono, 9.5, v2.text_secondary).shrink(0.0)),
            row()
                .h(30.0)
                .px(10.0)
                .align_center()
                .bg(v2.tint)
                .hover_bg(v2.sig_vivid)
                .border_all(1.0, v2.v_48)
                .shrink(0.0)
                .id(cid("widget:ics:add"))
                .child(text("ADD FEED", FontRole::Mono, 9.5, v2.sig_vivid).shrink(0.0)),
            row()
                .h(30.0)
                .px(9.0)
                .align_center()
                .bg(v2.surface_base_solid)
                .hover_bg(v2.elev_sub)
                .border_all(1.0, v2.border_hairline)
                .shrink(0.0)
                .id(cid("widget:ics:sync"))
                .child(text("SYNC", FontRole::Mono, 9.5, v2.text_secondary).shrink(0.0)),
        ]);

    let mut ics_sec = col().full_w().children([
        section_kicker("02", "READ-ONLY CLOUD CALENDAR (.ICS)", Some("ZERO-IDLE CACHE"), v2),
        ics_input_row,
        hairline_row(
            "Refresh Cadence (On Wake Only)",
            Some("Fetches conditional ETag updates only when Inbox or Dashboard opens."),
            app.is_key_modified("widgets.toml", "agenda_ics_refresh_mins"),
            seg_rail(
                &[
                    ("15m", cadence == 15, cid("widget:ics:cadence:15")),
                    ("30m", cadence == 30, cid("widget:ics:cadence:30")),
                    ("60m", cadence == 60, cid("widget:ics:cadence:60")),
                ],
                v2,
            ),
            v2,
        ),
    ]);
    if app.config.widgets.agenda_ics_urls.is_empty() {
        ics_sec = ics_sec.child(
            row()
                .full_w()
                .py(10.0)
                .border_bottom(1.0, v2.hair_soft)
                .child(text(
                    "No cloud .ics subscriptions configured. Agenda uses local agenda.json only.",
                    FontRole::Mono,
                    10.0,
                    v2.text_muted,
                )),
        );
    } else {
        for (idx, url) in app.config.widgets.agenda_ics_urls.iter().enumerate() {
            ics_sec = ics_sec.child(
                row()
                    .full_w()
                    .h(42.0)
                    .align_center()
                    .gap(10.0)
                    .border_bottom(1.0, v2.hair_soft)
                    .children([
                        square(4.0, v2.sig_secondary),
                        row().grow(1.0).clip().child(text(
                            truncate_chars(url, 64),
                            FontRole::Mono,
                            10.0,
                            v2.text_primary,
                        )),
                        row()
                            .h(24.0)
                            .px(8.0)
                            .align_center()
                            .bg(v2.surface_base_solid)
                            .hover_bg(v2.elev_sub)
                            .border_all(1.0, v2.border_hairline)
                            .shrink(0.0)
                            .id(cid(format!("widget:ics:remove:{idx}")))
                            .child(text("REMOVE ×", FontRole::Mono, 9.0, v2.sig_vivid).shrink(0.0)),
                    ]),
            );
        }
    }

    // Section 03: Hybrid SIGV <-> eww Widget Bridge
    let eww_dir_str = app.resolved_eww_dir().join("sigv-tokens.scss").display().to_string();
    let eww_badge = if app.eww_installed {
        "EWW INSTALLED"
    } else {
        "EWW NOT IN PATH"
    };
    let eww_win_display = if app.eww_win_input.is_empty() {
        "Add eww window name (e.g. sigv-eww-status)...".to_string()
    } else {
        app.eww_win_input.clone()
    };
    let mut managed_chips = row().align_center().gap(6.0);
    if app.config.widgets.eww_managed_windows.is_empty() {
        managed_chips = managed_chips.child(text(
            "NONE",
            FontRole::Mono,
            9.5,
            v2.text_muted,
        ));
    } else {
        for win in app.config.widgets.eww_managed_windows.iter().take(4) {
            managed_chips = managed_chips.child(
                row()
                    .h(24.0)
                    .px(7.0)
                    .align_center()
                    .gap(5.0)
                    .bg(v2.surface_base_solid)
                    .border_all(1.0, v2.border_hairline)
                    .hover_bg(v2.elev_sub)
                    .id(cid(format!("widget:eww:win:remove:{win}")))
                    .children([
                        text(win.clone(), FontRole::Mono, 9.5, v2.text_primary),
                        text("×", FontRole::Mono, 10.0, v2.sig_vivid),
                    ]),
            );
        }
    }

    let eww_sec = col().full_w().children([
        section_kicker("03", "HYBRID EWW WIDGET BRIDGE (OPTION A)", Some(eww_badge), v2),
        hairline_row(
            "Export OKLCH Tokens (sigv-tokens.scss)",
            Some(&format!("Auto-synced atomically to {}", truncate_chars(&eww_dir_str, 58))),
            app.is_key_modified("widgets.toml", "eww_bridge_enabled"),
            switch_0px(app.config.widgets.eww_bridge_enabled, cid("widget:eww:bridge"), v2),
            v2,
        ),
        hairline_row(
            "Sync Occlusion, Dashboard & Lock State",
            Some("Pushes sigv_occluded / sigv_polarity variables and auto-hides managed eww windows."),
            app.is_key_modified("widgets.toml", "eww_sync_occlusion"),
            switch_0px(app.config.widgets.eww_sync_occlusion, cid("widget:eww:occlusion"), v2),
            v2,
        ),
        hairline_row(
            "Managed eww Windows",
            Some("Windows automatically hidden while Dashboard or Lock Screen is active."),
            app.is_key_modified("widgets.toml", "eww_managed_windows"),
            managed_chips,
            v2,
        ),
        row()
            .full_w()
            .py(10.0)
            .gap(8.0)
            .align_center()
            .border_bottom(1.0, v2.hair_soft)
            .children([
                row()
                    .grow(1.0)
                    .h(30.0)
                    .px(10.0)
                    .align_center()
                    .bg(v2.surface_base_solid)
                    .border_all(
                        1.0,
                        if app.eww_win_focused {
                            v2.sig_vivid
                        } else {
                            v2.border_hairline
                        },
                    )
                    .id(cid("widget:eww:win:focus"))
                    .clip()
                    .child(text(
                        eww_win_display,
                        FontRole::Mono,
                        10.0,
                        if app.eww_win_input.is_empty() {
                            v2.text_muted
                        } else {
                            v2.text_primary
                        },
                    )),
                row()
                    .h(30.0)
                    .px(10.0)
                    .align_center()
                    .bg(v2.surface_base_solid)
                    .hover_bg(v2.elev_sub)
                    .border_all(1.0, v2.border_hairline)
                    .shrink(0.0)
                    .id(cid("widget:eww:win:add"))
                    .child(text("ADD WINDOW", FontRole::Mono, 9.5, v2.text_secondary).shrink(0.0)),
                row()
                    .h(30.0)
                    .px(10.0)
                    .align_center()
                    .bg(v2.tint)
                    .hover_bg(v2.sig_vivid)
                    .border_all(1.0, v2.v_48)
                    .shrink(0.0)
                    .id(cid("widget:eww:install_starter"))
                    .child(text("INSTALL STARTER", FontRole::Mono, 9.5, v2.sig_vivid).shrink(0.0)),
            ]),
    ]);

    let weather_modified = ["weather_city", "weather_lat", "weather_lon"]
        .iter()
        .any(|k| app.is_key_modified("widgets.toml", k));
    let weather_input = |value: String, field: WeatherField, width: f32| -> Element {
        let (field_id, focused) = match field {
            WeatherField::City => ("city", app.weather_focus == Some(WeatherField::City)),
            WeatherField::Lat => ("lat", app.weather_focus == Some(WeatherField::Lat)),
            WeatherField::Lon => ("lon", app.weather_focus == Some(WeatherField::Lon)),
        };
        row()
            .w(width)
            .h(28.0)
            .px(7.0)
            .align_center()
            .bg(v2.surface_base_solid)
            .border_all(
                1.0,
                if focused {
                    v2.sig_vivid
                } else {
                    v2.border_hairline
                },
            )
            .id(cid(format!("widget:weather:focus:{field_id}")))
            .clip()
            .child(text(
                value,
                FontRole::Mono,
                9.5,
                if focused {
                    v2.text_primary
                } else {
                    v2.text_secondary
                },
            ))
    };
    let weather_sec = col().full_w().children([
        section_kicker(
            "04",
            "WEATHER LOCATION & GEO-DETECT",
            Some("WIDGETS.TOML"),
            v2,
        ),
        hairline_row(
            "Weather Region",
            Some("City + FIND/DETECT; APPLY saves & refreshes."),
            weather_modified,
            row().align_center().gap(6.0).children([
                weather_input(app.weather_city_input.clone(), WeatherField::City, 116.0),
                weather_input(app.weather_lat_input.clone(), WeatherField::Lat, 62.0),
                weather_input(app.weather_lon_input.clone(), WeatherField::Lon, 62.0),
                action_chip("FIND", false, "widget:weather:geocode".into(), v2),
                action_chip("DETECT", false, "widget:weather:detect".into(), v2),
                action_chip("APPLY", true, "widget:weather:apply".into(), v2),
            ]),
            v2,
        ),
        // Zero-size scroll-extent sentinel; never hit-tested, never hovered.
        col().w(0.0).h(0.0).id(cid("widgets:content-end")),
    ]);

    col()
        .full_w()
        .gap(20.0)
        .children([native_sec, ics_sec, eww_sec, weather_sec])
}

fn build_motion_domain(app: &SettingsApp, v2: &V2Tokens, now: Instant) -> Element {
    let p = app.config.motion.personality.as_str();
    let spec = app.motion_spec();
    let active_curve = if app.motion_edit_exit {
        spec.exit_curve
    } else {
        spec.enter_curve
    };
    let active_ms = if app.motion_edit_exit {
        spec.exit_ms
    } else {
        spec.enter_ms
    };
    let title_str = if p.eq_ignore_ascii_case("custom") {
        "Custom Zero-Overshoot Curve"
    } else {
        spec.personality.display_name()
    };

    // Live caliper preview bar (glides smoothly along the active curve on "TEST CURVE", rests at 0% GPU)
    let preview_frac = app.motion_preview_progress(now).unwrap_or(0.0);
    let pv_vivid = v2.sig_vivid;
    let pv_track = v2.surface_base_solid;
    let pv_border = v2.border_hairline;
    let pv_fill = v2.v_fill;
    let preview_bar = canvas(Arc::new(move |rect, scale, cmds| {
        let phys = rect.snap_physical(scale);
        cmds.push(PaintCmd::SolidQuad {
            rect: phys,
            color: pv_track,
        });
        push_outline_1px(cmds, phys, scale, pv_border);
        let fill_w = ((phys.w as f32) * preview_frac).round() as i32;
        if fill_w > 0 {
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: phys.x,
                    y: phys.y,
                    w: fill_w,
                    h: phys.h,
                },
                color: pv_fill,
            });
        }
        let blade_w = snap_hairline_px(3.0, scale);
        let bx = phys.x + ((phys.w - blade_w).max(0) as f32 * preview_frac).round() as i32;
        cmds.push(PaintCmd::SolidQuad {
            rect: PhysicalRect {
                x: bx,
                y: phys.y,
                w: blade_w,
                h: phys.h,
            },
            color: pv_vivid,
        });
    }))
    .grow(1.0)
    .min_w(0.0)
    .h(24.0);

    // Interactive 184x184 Pure 0px Quad Cubic-Bezier Curve Editor
    let curve_box = row()
        .full_w()
        .p(16.0)
        .gap(20.0)
        .align_center()
        .bg(v2.zone_deep)
        .border_all(1.0, v2.hair_soft)
        .children([
            bezier_curve_canvas_interactive(
                active_curve,
                184.0,
                Some(app.active_bezier_handle),
                v2,
            )
            .id(cid("pad2d:motion_bezier")),
            col().grow(1.0).min_w(0.0).gap(10.0).children([
                row().full_w().align_center().gap(8.0).children([
                    text(title_str, FontRole::SansMedium, 15.0, v2.text_primary),
                    spacer(),
                    seg_rail(
                        &[
                            ("Enter", !app.motion_edit_exit, cid("motion:curve:enter")),
                            ("Exit", app.motion_edit_exit, cid("motion:curve:exit")),
                        ],
                        v2,
                    ),
                ]),
                text(
                    format!(
                        "{}  cubic-bezier({:.2}, {:.2}, {:.2}, {:.2}) · {}ms",
                        if app.motion_edit_exit { "EXIT " } else { "ENTER" },
                        active_curve.x1,
                        active_curve.y1,
                        active_curve.x2,
                        active_curve.y2,
                        active_ms
                    ),
                    FontRole::Mono,
                    10.0,
                    v2.sig_vivid,
                ),
                row().full_w().align_center().gap(8.0).children([
                    action_chip(
                        &format!("P1 ({:.2}, {:.2})", active_curve.x1, active_curve.y1),
                        app.active_bezier_handle == 1,
                        "motion:handle:p1".into(),
                        v2,
                    ),
                    action_chip(
                        &format!("P2 ({:.2}, {:.2})", active_curve.x2, active_curve.y2),
                        app.active_bezier_handle == 2,
                        "motion:handle:p2".into(),
                        v2,
                    ),
                    spacer(),
                    text("DRAG HANDLES ON CANVAS", FontRole::Mono, 8.5, v2.text_muted),
                ]),
                row().full_w().align_center().gap(8.0).children([
                    preview_bar,
                    action_chip("TEST CURVE", false, "motion:preview".into(), v2),
                ]),
                text(
                    "OVERSHOOT: 0.0% (LOCKED y1, y2 IN [0, 1])  ·  RESTING GPU: 0.0%",
                    FontRole::Mono,
                    9.0,
                    v2.text_muted,
                ),
            ]),
        ]);

    let enter_frac = (app.config.motion.enter_ms as f32 / 400.0).clamp(0.0, 1.0);
    let exit_frac = (app.config.motion.exit_ms as f32 / 320.0).clamp(0.0, 1.0);
    let shift_frac = (app.config.motion.shift_px / 32.0).clamp(0.0, 1.0);

    col().full_w().gap(12.0).children([
        section_kicker("01", "INTERACTIVE ZERO-OVERSHOOT BEZIER EDITOR", Some("MOTION.TOML"), v2),
        curve_box,
        section_kicker("02", "PRESETS & TIMING PARAMETERS", Some("LIVE HOT-RELOAD"), v2),
        hairline_row(
            "Active Curve Preset",
            Some("Drag P1/P2 above for a custom curve or snap back to a locked SIGV preset."),
            app.is_key_modified("motion.toml", "personality"),
            seg_rail(
                &[
                    ("Expo", p == "sigv-expo" || p == "expo", cid("motion:preset:sigv-expo")),
                    ("Tactical", p.starts_with("tactical"), cid("motion:preset:tactical")),
                    ("Sculpt", p.starts_with("sculptural"), cid("motion:preset:sculptural")),
                    ("Zero", p.starts_with("zero"), cid("motion:preset:zero")),
                ],
                v2,
            ),
            v2,
        ),
        recessed_fader_42(
            "ENTER TRANSITION DURATION",
            &format!("{}ms", app.config.motion.enter_ms),
            enter_frac,
            cid("fader:motion_enter_ms"),
            v2,
        ),
        recessed_fader_42(
            "EXIT TRANSITION DURATION",
            &format!("{}ms", app.config.motion.exit_ms),
            exit_frac,
            cid("fader:motion_exit_ms"),
            v2,
        ),
        recessed_fader_42(
            "CURTAIN SHIFT DISTANCE",
            &format!("{:.0}px", app.config.motion.shift_px),
            shift_frac,
            cid("fader:motion_shift_px"),
            v2,
        ),
        hairline_row(
            "Click Interaction Grammar",
            Some("Concept 03 · Offset Wireframe Snap (+3px ghost, 80ms flush snap, 155ms return)."),
            false,
            row()
                .px(10.0)
                .py(4.0)
                .bg(v2.v_fill)
                .border_all(1.0, v2.sig_vivid)
                .child(text("CONCEPT 03 LOCKED", FontRole::Mono, 9.5, v2.sig_vivid)),
            v2,
        ),
    ])
}

fn build_displays_domain(app: &SettingsApp, v2: &V2Tokens, col_w: f32) -> Element {
    const TOPO_H: f32 = 212.0;
    let canvas_w = col_w.max(320.0);
    app.topo_canvas_size.set((canvas_w, TOPO_H));
    let proj = app.topology_projection(canvas_w, TOPO_H);
    let dot_col = v2.dot_grid;
    let guide_col = v2.sig_vivid;
    let guides: Vec<SnapGuide> = app
        .display_drag
        .as_ref()
        .map(|d| d.snap_guides.clone())
        .unwrap_or_default();

    let mut topo_canvas = col()
        .full_w()
        .h(TOPO_H)
        .clip()
        .bg(v2.zone_deep)
        .border_all(1.0, v2.border_hairline)
        .id(cid("pad2d:displays_topology"))
        .bg_canvas(Arc::new(move |rect, scale, cmds| {
            push_dot_grid_16(cmds, rect, scale, dot_col);
            let phys = rect.snap_physical(scale);
            let line_t = snap_hairline_px(1.0, scale);
            for g in &guides {
                match *g {
                    SnapGuide::Vertical(wx) => {
                        let (cx, _) = proj.world_to_canvas(wx, 0.0);
                        let px = ((rect.x + cx) * scale).round() as i32;
                        if px >= phys.x && px < phys.x + phys.w {
                            cmds.push(PaintCmd::SolidQuad {
                                rect: PhysicalRect {
                                    x: px,
                                    y: phys.y,
                                    w: line_t,
                                    h: phys.h,
                                },
                                color: guide_col,
                            });
                        }
                    }
                    SnapGuide::Horizontal(wy) => {
                        let (_, cy) = proj.world_to_canvas(0.0, wy);
                        let py = ((rect.y + cy) * scale).round() as i32;
                        if py >= phys.y && py < phys.y + phys.h {
                            cmds.push(PaintCmd::SolidQuad {
                                rect: PhysicalRect {
                                    x: phys.x,
                                    y: py,
                                    w: phys.w,
                                    h: line_t,
                                },
                                color: guide_col,
                            });
                        }
                    }
                }
            }
        }));

    // Draw unselected displays first so the active/dragged monitor always renders on top.
    let mut draw_order: Vec<usize> = (0..app.displays.len()).collect();
    draw_order.sort_by_key(|&i| i == app.selected_display);
    for idx in draw_order {
        let d = &app.displays[idx];
        let active = idx == app.selected_display;
        let dragging = app
            .display_drag
            .as_ref()
            .is_some_and(|st| st.idx == idx && st.moved);
        let (rx, ry, rw, rh) = proj.rect_for(d);
        let compact_card = rw < 142.0 || rh < 88.0;
        let pad = if compact_card { 6.0 } else { 8.0 };

        let badge = if d.primary {
            row().align_center().gap(4.0).shrink(0.0).children([
                square(5.0, v2.sig_vivid),
                text("PRI", FontRole::Mono, 8.0, v2.sig_vivid).shrink(0.0),
            ])
        } else {
            text("SEC", FontRole::Mono, 8.0, v2.text_muted).shrink(0.0)
        };

        let mut card_children: Vec<Element> = vec![row()
            .full_w()
            .min_w(0.0)
            .align_center()
            .gap(4.0)
            .children([
                text(
                    &d.name,
                    FontRole::Mono,
                    if compact_card { 9.5 } else { 10.5 },
                    if active { v2.sig_vivid } else { v2.text_primary },
                )
                .shrink(0.0),
                spacer(),
                badge,
            ])];

        if !compact_card {
            card_children.push(
                text(&d.mode, FontRole::Mono, 8.5, v2.text_secondary).shrink(0.0),
            );
        }
        card_children.push(
            text(
                format!(
                    "{:.2}x · {},{}",
                    d.scale,
                    d.pos_x,
                    d.pos_y
                ),
                FontRole::Mono,
                8.0,
                if dragging { v2.sig_vivid } else { v2.text_muted },
            )
            .shrink(0.0),
        );
        card_children.push(spacer());
        card_children.push(
            row()
                .full_w()
                .h(3.0)
                .bg(if active { v2.sig_vivid } else { v2.hair_soft }),
        );

        let card = col()
            .abs_pos(rx, ry)
            .w(rw)
            .h(rh)
            .p(pad)
            .gap(2.0)
            .clip()
            .bg(if active {
                v2.tint
            } else {
                v2.surface_base_solid
            })
            .border_all(
                1.0,
                if active {
                    v2.sig_vivid
                } else {
                    v2.border_hairline
                },
            )
            .children(card_children);
        topo_canvas = topo_canvas.child(card);
    }

    let sel = app.displays.get(app.selected_display);
    let sel_scale = sel.map_or(1.0, |d| d.scale);
    let sel_vrr = sel.map_or("off", |d| d.vrr_mode.as_str());
    let sel_xform = sel.map_or("normal", |d| d.transform.as_str());
    let sel_mode = sel.map_or("", |d| d.mode.as_str());
    let sel_vrr_sup = sel.is_some_and(|d| d.vrr_supported);
    let sel_primary = sel.is_some_and(|d| d.primary);

    let sel_title = match sel {
        Some(d) if !d.make_model.is_empty() => format!("SELECTED OUTPUT · {} · {}", d.name, d.make_model),
        Some(d) => format!("SELECTED OUTPUT · {}", d.name),
        None => "SELECTED OUTPUT".into(),
    };
    let mut rows: Vec<Element> = vec![
        row()
            .full_w()
            .pb(6.0)
            .align_center()
            .gap(8.0)
            .border_bottom(1.0, v2.hair_soft)
            .children([
                text("01", FontRole::Mono, 9.5, v2.sig_vivid),
                text("MULTI-MONITOR BLUEPRINT TOPOLOGY", FontRole::Mono, 9.5, v2.text_primary),
                spacer(),
                text("NIRI/CONFIG.KDL", FontRole::Mono, 9.0, v2.text_muted),
                action_chip("REFRESH", false, "disp:refresh".into(), v2),
            ]),
        topo_canvas,
    ];

    if app.displays.len() > 1 {
        rows.push(
            row()
                .full_w()
                .align_center()
                .gap(8.0)
                .children([
                    text(
                        "Drag monitors to arrange · snaps flush with zero gap · click to select",
                        FontRole::Mono,
                        8.5,
                        v2.text_muted,
                    ),
                    spacer(),
                    action_chip("LEFT", false, "disp:pos:left".into(), v2),
                    action_chip("ABOVE", false, "disp:pos:above".into(), v2),
                    action_chip("RIGHT", false, "disp:pos:right".into(), v2),
                    action_chip("BELOW", false, "disp:pos:below".into(), v2),
                ]),
        );
    }

    rows.push(section_kicker("02", &sel_title, Some("LIVE IPC"), v2));

    if app.displays.len() > 1 {
        let primary_ctrl = if sel_primary {
            row()
                .h(24.0)
                .px(10.0)
                .align_center()
                .gap(6.0)
                .bg(v2.tint)
                .border_all(1.0, v2.sig_vivid)
                .shrink(0.0)
                .children([
                    square(5.0, v2.sig_vivid),
                    text("PRIMARY · (0,0)", FontRole::Mono, 9.5, v2.sig_vivid).shrink(0.0),
                ])
        } else {
            action_chip("SET AS PRIMARY", true, "disp:set_primary".into(), v2)
        };
        rows.push(hairline_row(
            "Primary Display",
            Some("Writes Niri `focus-at-startup`, anchors layout at (0,0), and hosts SIGV desktop widgets & lock prompt."),
            false,
            primary_ctrl,
            v2,
        ));
    }

    if let Some(d) = sel
        && !d.available_modes.is_empty()
    {
        let mode_labels: Vec<String> = d
            .available_modes
            .iter()
            .take(4)
            .map(|m| {
                if d.custom_modeline_mode.as_deref() == Some(m.as_str()) {
                    format!("{m}·ML")
                } else {
                    m.clone()
                }
            })
            .collect();
        let items: Vec<(&str, bool, WidgetId)> = d
            .available_modes
            .iter()
            .take(4)
            .enumerate()
            .map(|(mi, m)| {
                (
                    mode_labels[mi].as_str(),
                    m == sel_mode,
                    cid(format!("disp:mode:{mi}")),
                )
            })
            .collect();
        let mode_desc = if d.custom_modeline.is_some() {
            "Applies live via Niri; `·ML` preserves your custom KDL `modeline` verbatim."
        } else {
            "Applies live via `niri msg output <name> mode <WxH@Hz>`."
        };
        rows.push(hairline_row(
            "Resolution & Refresh Rate",
            Some(mode_desc),
            false,
            seg_rail(&items, v2),
            v2,
        ));
    }

    let scale_controls = col().align_end().gap(6.0).children([
        seg_rail(
            &[
                ("1.0x", (sel_scale - 1.0).abs() < 0.02, cid("disp:scale:1.0")),
                ("1.1x", (sel_scale - 1.1).abs() < 0.02, cid("disp:scale:1.1")),
                ("1.15x", (sel_scale - 1.15).abs() < 0.02, cid("disp:scale:1.15")),
                ("1.2x", (sel_scale - 1.2).abs() < 0.02, cid("disp:scale:1.2")),
                ("1.25x", (sel_scale - 1.25).abs() < 0.02, cid("disp:scale:1.25")),
            ],
            v2,
        ),
        row().align_center().gap(8.0).children([
            seg_rail(
                &[
                    ("1.33x", (sel_scale - 1.33).abs() < 0.02, cid("disp:scale:1.33")),
                    ("1.5x", (sel_scale - 1.5).abs() < 0.02, cid("disp:scale:1.5")),
                    ("1.6x", (sel_scale - 1.6).abs() < 0.02, cid("disp:scale:1.6")),
                    ("1.75x", (sel_scale - 1.75).abs() < 0.02, cid("disp:scale:1.75")),
                    ("2.0x", (sel_scale - 2.0).abs() < 0.02, cid("disp:scale:2.0")),
                ],
                v2,
            ),
            row()
                .align_center()
                .bg(v2.surface_base_solid)
                .border_all(1.0, v2.border_hairline)
                .shrink(0.0)
                .children([
                    row()
                        .h(26.0)
                        .px(8.0)
                        .align_center()
                        .hover_bg(v2.elev_sub)
                        .border_right(1.0, v2.hair_soft)
                        .id(cid("disp:scale_step:-0.05"))
                        .child(text("−", FontRole::Mono, 11.0, v2.text_primary).shrink(0.0)),
                    row()
                        .h(26.0)
                        .px(8.0)
                        .align_center()
                        .child(
                            text(format!("{sel_scale:.2}x"), FontRole::Mono, 10.0, v2.sig_vivid)
                                .shrink(0.0),
                        ),
                    row()
                        .h(26.0)
                        .px(8.0)
                        .align_center()
                        .hover_bg(v2.elev_sub)
                        .border_left(1.0, v2.hair_soft)
                        .id(cid("disp:scale_step:0.05"))
                        .child(text("+", FontRole::Mono, 11.0, v2.text_primary).shrink(0.0)),
                ]),
        ]),
    ]);

    rows.push(hairline_row(
        "Fractional Scale Factor",
        Some("Live Niri presets + ±0.05x step; scale is saved to Niri KDL automatically."),
        false,
        scale_controls,
        v2,
    ));

    rows.push(hairline_row(
        "Orientation / Transform",
        Some("Rotates output live via `niri msg output <name> transform`."),
        false,
        seg_rail(
            &[
                ("0°", sel_xform == "normal", cid("disp:transform:normal")),
                ("90°", sel_xform == "90", cid("disp:transform:90")),
                ("180°", sel_xform == "180", cid("disp:transform:180")),
                ("270°", sel_xform == "270", cid("disp:transform:270")),
            ],
            v2,
        ),
        v2,
    ));

    rows.push(hairline_row(
        "Variable Refresh Rate (VRR)",
        Some(if sel_vrr_sup {
            "Applies live via `niri msg output <name> vrr` (supported by display)."
        } else {
            "Applies live via `niri msg output <name> vrr` (output reports VRR unsupported)."
        }),
        false,
        seg_rail(
            &[
                ("Off", sel_vrr == "off", cid("disp:vrr:off")),
                ("On-Demand", sel_vrr == "on-demand", cid("disp:vrr:on-demand")),
                ("On", sel_vrr == "on", cid("disp:vrr:on")),
            ],
            v2,
        ),
        v2,
    ));

    let nl = &app.config.nightlight;
    let nl_modified = app.is_key_modified("nightlight.toml", "enabled");
    rows.push(section_kicker(
        "03",
        "NIGHT LIGHT · WLR-GAMMA-CONTROL",
        Some("NIGHTLIGHT.TOML"),
        v2,
    ));
    rows.push(hairline_row(
        "Night Light",
        Some("Warm display whitepoint with an ease-in-out fade; neutral 6500K when inactive."),
        nl_modified,
        switch_0px(nl.enabled, cid("nightlight:enabled"), v2),
        v2,
    ));
    rows.push(hairline_row(
        "Schedule",
        Some("Manual is immediate; Time wraps midnight; Sunrise/Sunset follows the Widgets weather location."),
        app.is_key_modified("nightlight.toml", "schedule"),
        seg_rail(
            &[
                ("Manual", nl.schedule == NightLightSchedule::Off, cid("nightlight:schedule:off")),
                ("Time", nl.schedule == NightLightSchedule::Time, cid("nightlight:schedule:time")),
                ("Sunrise/Sunset", nl.schedule == NightLightSchedule::Solar, cid("nightlight:schedule:solar")),
            ],
            v2,
        ),
        v2,
    ));
    if nl.schedule == NightLightSchedule::Time {
        let clock_row = |value: &str, start: bool| {
            let prefix = if start { "start" } else { "end" };
            row().align_center().gap(4.0).children([
                action_chip("−15", false, format!("nightlight:{prefix}:-15"), v2),
                text(value, FontRole::Mono, 11.0, v2.sig_vivid).shrink(0.0),
                action_chip("+15", false, format!("nightlight:{prefix}:15"), v2),
            ])
        };
        rows.push(hairline_row(
            "Start",
            Some("Local wall-clock time · 15-minute increments."),
            app.is_key_modified("nightlight.toml", "start"),
            clock_row(&nl.start, true),
            v2,
        ));
        rows.push(hairline_row(
            "End",
            Some("Windows that cross midnight (end < start) wrap cleanly."),
            app.is_key_modified("nightlight.toml", "end"),
            clock_row(&nl.end, false),
            v2,
        ));
    }
    if nl.schedule == NightLightSchedule::Solar {
        rows.push(hairline_row(
            "Solar Location",
            Some(&format!(
                "Uses Widgets §04 location · {} · {:.2}, {:.2}",
                app.config.widgets.weather_city,
                app.config.widgets.weather_lat,
                app.config.widgets.weather_lon
            )),
            false,
            action_chip("OPEN WIDGETS", false, "nav:widgets".into(), v2),
            v2,
        ));
    }
    rows.push(hairline_row(
        "Warmth",
        Some("Lower Kelvin is warmer; 6500K is neutral daylight."),
        app.is_key_modified("nightlight.toml", "temperature"),
        seg_rail(
            &[
                ("2700", nl.temperature == 2700, cid("nightlight:temp:2700")),
                ("3000", nl.temperature == 3000, cid("nightlight:temp:3000")),
                ("3500", nl.temperature == 3500, cid("nightlight:temp:3500")),
                ("4000", nl.temperature == 4000, cid("nightlight:temp:4000")),
                ("4500", nl.temperature == 4500, cid("nightlight:temp:4500")),
            ],
            v2,
        ),
        v2,
    ));
    rows.push(hairline_row(
        "Ease-in-out Fade",
        Some("Control tile toggles ease over 1.6s; scheduled boundaries use this longer fade."),
        app.is_key_modified("nightlight.toml", "transition_minutes"),
        seg_rail(
            &[
                ("Instant", nl.transition_minutes == 0, cid("nightlight:fade:0")),
                ("15m", nl.transition_minutes == 15, cid("nightlight:fade:15")),
                ("30m", nl.transition_minutes == 30, cid("nightlight:fade:30")),
                ("60m", nl.transition_minutes == 60, cid("nightlight:fade:60")),
            ],
            v2,
        ),
        v2,
    ));

    rows.push(row().full_w().pt(6.0).child(recessed_fader_42(
        "DISPLAY BACKLIGHT",
        &format!("{}%", app.brightness_pct),
        (app.brightness_pct as f32 / 100.0).clamp(0.0, 1.0),
        cid("fader:brightness"),
        v2,
    )));

    rows.push(hairline_row(
        "Persist Output Blocks to Niri KDL",
        Some("Upserts managed `// >>> sigv-outputs >>>` blocks in `~/.config/niri/config.kdl`. Scale auto-saves; use this for mode/transform/VRR/position."),
        false,
        action_chip("APPLY TO NIRI KDL", true, "disp:apply_kdl".into(), v2),
        v2,
    ));

    rows.push(col().w(0.0).h(0.0).id(cid("displays:content-end")));
    col().full_w().gap(12.0).children(rows)
}

fn action_chip(label: &str, primary: bool, action: String, v2: &V2Tokens) -> Element {
    row()
        .h(24.0)
        .px(9.0)
        .align_center()
        .justify_center()
        .shrink(0.0)
        .bg(if primary { v2.sig_vivid } else { v2.elev_sub })
        .hover_bg(if primary { v2.sig_vivid } else { v2.tint })
        .border_all(
            1.0,
            if primary {
                v2.sig_vivid
            } else {
                v2.border_hairline
            },
        )
        .id(cid(action))
        .child(text(
            label,
            FontRole::Mono,
            9.0,
            if primary {
                v2.on_vivid
            } else {
                v2.text_primary
            },
        ))
}

fn danger_chip(label: &str, action: String, v2: &V2Tokens) -> Element {
    row()
        .h(24.0)
        .px(8.0)
        .align_center()
        .justify_center()
        .shrink(0.0)
        .bg(v2.t_tint)
        .hover_bg(v2.sig_tertiary)
        .border_all(1.0, v2.sig_tertiary)
        .id(cid(action))
        .child(text(label, FontRole::Mono, 9.0, v2.sig_tertiary))
}

fn with_active_blade(el: Element, active: bool, v2: &V2Tokens) -> Element {
    if !active {
        return el;
    }
    let blade_col = v2.sig_vivid;
    el.bg_canvas(Arc::new(move |rect, scale, cmds| {
        let phys = rect.snap_physical(scale);
        let bw = snap_hairline_px(2.0, scale);
        cmds.push(PaintCmd::SolidQuad {
            rect: PhysicalRect {
                x: phys.x,
                y: phys.y,
                w: bw,
                h: phys.h,
            },
            color: blade_col,
        });
    }))
}

fn signal_bars_0px(signal_pct: u8, active: bool, v2: &V2Tokens) -> Element {
    let filled = match signal_pct {
        0..=15 => 1usize,
        16..=45 => 2,
        46..=72 => 3,
        _ => 4,
    };
    let on_col = if active { v2.sig_vivid } else { v2.text_primary };
    let off_col = v2.hair_soft;
    canvas(Arc::new(move |rect, scale, cmds| {
        let phys = rect.snap_physical(scale);
        let bar_w = snap_hairline_px(3.0, scale);
        let gap = snap_hairline_px(2.0, scale);
        let heights = [4.0_f32, 7.0, 10.0, 13.0];
        for (i, &h_log) in heights.iter().enumerate() {
            let bh = (h_log * scale).round().max(2.0) as i32;
            let bx = phys.x + (i as i32) * (bar_w + gap);
            let by = phys.y + phys.h - bh;
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: bx,
                    y: by,
                    w: bar_w,
                    h: bh,
                },
                color: if i < filled { on_col } else { off_col },
            });
        }
    }))
    .w(20.0)
    .h(14.0)
    .shrink(0.0)
}

fn build_network_domain(app: &SettingsApp, v2: &V2Tokens) -> Element {
    let mode_tag = if app.net_state.live {
        "NMCLI · LIVE"
    } else {
        "NMCLI · ISOLATED MOCK"
    };

    let radio_sec = col().full_w().children([
        section_kicker("01", "WIRELESS RADIO & INTERFACES", Some(mode_tag), v2),
        hairline_row(
            "Wi-Fi Radio",
            Some("Toggle wireless hardware radio or rescan nearby access points via nmcli."),
            false,
            row().align_center().gap(8.0).children([
                action_chip(
                    if app.net_scanning { "SCANNING..." } else { "SCAN WI-FI" },
                    false,
                    "net:scan".into(),
                    v2,
                ),
                switch_0px(app.net_state.wifi_enabled, cid("net:wifi"), v2),
            ]),
            v2,
        ),
        hairline_row(
            "Wired Ethernet Link",
            Some("Active NetworkManager 802-3-ethernet interface status."),
            false,
            {
                let connected = app.net_state.ethernet_status.starts_with("Connected");
                row()
                    .px(8.0)
                    .py(4.0)
                    .bg(if connected { v2.v_fill } else { v2.elev_sub })
                    .border_all(
                        1.0,
                        if connected {
                            v2.sig_vivid
                        } else {
                            v2.border_hairline
                        },
                    )
                    .child(text(
                        app.net_state.ethernet_status.to_uppercase(),
                        FontRole::Mono,
                        9.0,
                        if connected {
                            v2.sig_vivid
                        } else {
                            v2.text_muted
                        },
                    ))
            },
            v2,
        ),
    ]);

    let mut sections = vec![radio_sec];

    // Inline 0px passphrase prompt when connecting to an unsaved secured SSID
    if let Some(ssid) = &app.wifi_pass_ssid {
        let masked = if app.wifi_pass_input.is_empty() {
            "Type Wi-Fi passphrase and press Enter...".to_string()
        } else {
            "•".repeat(app.wifi_pass_input.chars().count())
        };
        let input_color = if app.wifi_pass_input.is_empty() {
            v2.text_muted
        } else {
            v2.text_primary
        };
        let pass_box = col()
            .full_w()
            .p(14.0)
            .gap(10.0)
            .bg(v2.zone_deep)
            .border_all(1.0, v2.sig_vivid)
            .children([
                row().full_w().align_center().children([
                    text(
                        format!("CONNECT TO SECURED NETWORK · {ssid}"),
                        FontRole::Mono,
                        9.5,
                        v2.sig_vivid,
                    ),
                    spacer(),
                    text("ESC CANCEL · ENTER SUBMIT", FontRole::Mono, 8.5, v2.text_muted),
                ]),
                row().full_w().align_center().gap(8.0).children([
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .h(30.0)
                        .px(10.0)
                        .align_center()
                        .gap(4.0)
                        .bg(v2.surface_base_solid)
                        .border_all(1.0, v2.sig_vivid)
                        .children([
                            text(masked, FontRole::Mono, 11.0, input_color),
                            row().w(2.0).h(13.0).bg(v2.sig_vivid),
                        ]),
                    action_chip("CONNECT", true, "net:pass:submit".into(), v2),
                    action_chip("CANCEL", false, "net:pass:cancel".into(), v2),
                ]),
            ]);
        sections.push(pass_box);
    }

    // Available & Saved Wi-Fi Access Points
    let wifi_count = format!("{} AP", app.net_state.wifi_list.len());
    let mut wifi_sec = col().full_w().child(section_kicker(
        "02",
        "WI-FI ACCESS POINTS",
        Some(&wifi_count),
        v2,
    ));

    if !app.net_state.wifi_enabled {
        wifi_sec = wifi_sec.child(
            row()
                .full_w()
                .py(14.0)
                .border_bottom(1.0, v2.hair_soft)
                .child(text(
                    "Wi-Fi radio is disabled. Enable Wi-Fi above to list access points.",
                    FontRole::Mono,
                    10.0,
                    v2.text_muted,
                )),
        );
    } else if app.net_state.wifi_list.is_empty() {
        wifi_sec = wifi_sec.child(
            row()
                .full_w()
                .py(14.0)
                .border_bottom(1.0, v2.hair_soft)
                .child(text(
                    "No Wi-Fi networks cached. Click SCAN WI-FI to discover nearby access points.",
                    FontRole::Mono,
                    10.0,
                    v2.text_muted,
                )),
        );
    } else {
        for (idx, wifi) in app.net_state.wifi_list.iter().take(10).enumerate() {
            let status_txt = if wifi.active {
                "CONNECTED"
            } else if wifi.saved {
                "SAVED"
            } else {
                "AVAILABLE"
            };
            let mut actions = row().align_center().gap(6.0).shrink(0.0);
            if wifi.active {
                actions = actions.child(action_chip(
                    "DISCONNECT",
                    false,
                    format!("net:disconnect:{idx}"),
                    v2,
                ));
                if wifi.saved {
                    actions = actions.child(danger_chip(
                        "FORGET",
                        format!("net:forget:{idx}"),
                        v2,
                    ));
                }
            } else {
                actions = actions.child(action_chip(
                    "CONNECT",
                    false,
                    format!("net:connect:{idx}"),
                    v2,
                ));
                if wifi.saved {
                    actions = actions.child(danger_chip(
                        "FORGET",
                        format!("net:forget:{idx}"),
                        v2,
                    ));
                }
            }

            let ap_row = with_active_blade(
                row()
                    .full_w()
                    .px(12.0)
                    .py(10.0)
                    .align_center()
                    .gap(12.0)
                    .bg(if wifi.active {
                        v2.tint
                    } else {
                        Rgba8::rgba(0, 0, 0, 0)
                    })
                    .border_bottom(1.0, v2.hair_soft)
                    .children([
                        signal_bars_0px(wifi.signal, wifi.active, v2),
                        col().grow(1.0).min_w(0.0).gap(2.0).children([
                            text(
                                &wifi.ssid,
                                if wifi.active {
                                    FontRole::SansMedium
                                } else {
                                    FontRole::SansRegular
                                },
                                12.5,
                                if wifi.active {
                                    v2.text_primary
                                } else {
                                    v2.text_secondary
                                },
                            ),
                            text(
                                format!("{}% · {} · {}", wifi.signal, wifi.security, status_txt),
                                FontRole::Mono,
                                9.0,
                                if wifi.active {
                                    v2.sig_vivid
                                } else {
                                    v2.text_muted
                                },
                            ),
                        ]),
                        actions,
                    ]),
                wifi.active,
                v2,
            );
            wifi_sec = wifi_sec.child(ap_row);
        }
    }
    sections.push(wifi_sec);

    // VPN & WireGuard profiles
    let vpn_tag = format!("{} PROFILES", app.net_state.vpns.len());
    let mut vpn_sec = col().full_w().child(section_kicker(
        "03",
        "VPN & WIREGUARD TUNNELS",
        Some(&vpn_tag),
        v2,
    ));
    if app.net_state.vpns.is_empty() {
        vpn_sec = vpn_sec.child(
            row()
                .full_w()
                .py(14.0)
                .border_bottom(1.0, v2.hair_soft)
                .child(text(
                    "No NetworkManager VPN or WireGuard profiles detected.",
                    FontRole::Mono,
                    10.0,
                    v2.text_muted,
                )),
        );
    } else {
        for (idx, vpn) in app.net_state.vpns.iter().enumerate() {
            vpn_sec = vpn_sec.child(hairline_row(
                &vpn.name,
                Some(&format!(
                    "{} · {}",
                    vpn.conn_type.to_uppercase(),
                    if vpn.active { "ACTIVE TUNNEL" } else { "INACTIVE" }
                )),
                vpn.active,
                switch_0px(vpn.active, cid(format!("net:vpn:{idx}")), v2),
                v2,
            ));
        }
    }
    sections.push(vpn_sec);

    col().full_w().gap(18.0).children(sections)
}

/// Coarse device class for the discovery list, so a wall of MAC addresses becomes
/// recognizable rows (`WATCH`, `TV`, `MOUSE`, ...). Name keywords win over Class of Device
/// because BlueZ often reports class 0 for BLE-only peripherals.
fn bt_kind_label(dev: &BtDevice) -> &'static str {
    if bt_device_is_unnamed(dev) {
        return "UNKNOWN";
    }
    let name = dev.name.to_ascii_lowercase();
    let has = |needle: &str| name.contains(needle);
    if has("keyboard") || has("kbd") {
        return "KEYBOARD";
    }
    if has("mouse") || has("trackball") || has("touchpad") {
        return "MOUSE";
    }
    if has("watch") || has("band") {
        return "WATCH";
    }
    if has("scale") {
        return "SCALE";
    }
    if has("buds") || has("airpods") || has("headphone") || has("headset") || has("earbud") {
        return "HEADSET";
    }
    if has("speaker") || has("soundbar") || has("sonos") {
        return "SPEAKER";
    }
    if has("tv") || has("bravia") {
        return "TV";
    }
    if has("phone") {
        return "PHONE";
    }
    if has("laptop") || has("notebook") || has("computer") || has("pc") {
        return "COMPUTER";
    }
    if let Some(icon) = dev.icon.as_deref() {
        match icon {
            "input-keyboard" => return "KEYBOARD",
            "input-mouse" => return "MOUSE",
            "input-gaming" => return "GAMEPAD",
            "input-tablet" => return "TABLET",
            "audio-headphones" | "audio-headset" => return "HEADSET",
            "audio-card" | "audio-speakers" => return "SPEAKER",
            "phone" | "smartphone" => return "PHONE",
            "computer" | "laptop" => return "COMPUTER",
            "watch" => return "WATCH",
            _ => {}
        }
    }
    if let Some(class) = dev.class {
        match (class >> 8) & 0x1f {
            0x01 => return "COMPUTER",
            0x02 => return "PHONE",
            0x04 => return "AUDIO",
            0x05 => {
                return match (class >> 2) & 0x3f {
                    0x10 => "KEYBOARD",
                    0x20 => "MOUSE",
                    0x30 => "KEYBOARD",
                    _ => "PERIPHERAL",
                };
            }
            0x07 => return "WEARABLE",
            _ => {}
        }
    }
    "DEVICE"
}

fn build_bt_pair_box(app: &SettingsApp, v2: &V2Tokens, pair: &BtPairUi) -> Element {
    let name = pair.name.clone();
    let (headline, hint) = match &pair.prompt {
        BtPairPrompt::Waiting => (
            format!("PAIRING · {name}"),
            "Waiting for the keyboard to request a passkey…".to_string(),
        ),
        BtPairPrompt::Pin => (
            format!("PAIR WITH {name} · ENTER PIN"),
            "Type the PIN requested by the keyboard, then press Enter.".to_string(),
        ),
        BtPairPrompt::Passkey => (
            format!("PAIR WITH {name} · ENTER PASSKEY"),
            "Type the six-digit passkey requested by the keyboard.".to_string(),
        ),
        BtPairPrompt::DisplayPasskey(_) => (
            format!("PAIR WITH {name} · PASSKEY"),
            "Type this code on the keyboard, then wait for pairing to finish.".to_string(),
        ),
        BtPairPrompt::Confirm(_) => (
            format!("PAIR WITH {name} · CONFIRM PASSKEY"),
            "Enter this code on the keyboard, then confirm pairing.".to_string(),
        ),
        BtPairPrompt::Authorize(service) => (
            format!("PAIR WITH {name} · AUTHORIZE"),
            format!("Allow the keyboard to use service {service}?"),
        ),
    };

    let mut panel = col()
        .full_w()
        .p(14.0)
        .gap(10.0)
        .bg(v2.zone_deep)
        .border_all(1.0, v2.sig_vivid)
        .child(
            row().full_w().align_center().children([
                text(headline, FontRole::Mono, 9.5, v2.sig_vivid),
                spacer(),
                text("ESC CANCEL", FontRole::Mono, 8.5, v2.text_muted),
            ]),
        )
        .child(text(hint, FontRole::Mono, 10.0, v2.text_secondary));

    match &pair.prompt {
        BtPairPrompt::Waiting => {
            panel = panel.child(
                row()
                    .full_w()
                    .align_center()
                    .gap(8.0)
                    .children([action_chip("CANCEL", false, "bt:pair:cancel".into(), v2)]),
            );
        }
        BtPairPrompt::Pin | BtPairPrompt::Passkey => {
            let placeholder = if app.bt_pair_input.is_empty() {
                "Type pairing code and press Enter..."
            } else {
                app.bt_pair_input.as_str()
            };
            let input_color = if app.bt_pair_input.is_empty() {
                v2.text_muted
            } else {
                v2.text_primary
            };
            panel = panel.child(row().full_w().align_center().gap(8.0).children([
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .h(30.0)
                    .px(10.0)
                    .align_center()
                    .gap(4.0)
                    .bg(v2.surface_base_solid)
                    .border_all(1.0, v2.sig_vivid)
                    .children([
                        text(placeholder, FontRole::Mono, 11.0, input_color),
                        row().w(2.0).h(13.0).bg(v2.sig_vivid),
                    ]),
                action_chip("SUBMIT", true, "bt:pair:submit".into(), v2),
                action_chip("CANCEL", false, "bt:pair:cancel".into(), v2),
            ]));
        }
        BtPairPrompt::DisplayPasskey(code) => {
            panel = panel.child(row().full_w().align_center().gap(10.0).children([
                text(code, FontRole::Mono, 24.0, v2.sig_vivid),
                spacer(),
                text("WAITING FOR KEYBOARD", FontRole::Mono, 8.5, v2.text_muted),
                action_chip("CANCEL", false, "bt:pair:cancel".into(), v2),
            ]));
        }
        BtPairPrompt::Confirm(code) => {
            panel = panel.child(row().full_w().align_center().gap(10.0).children([
                text(code, FontRole::Mono, 24.0, v2.sig_vivid),
                spacer(),
                action_chip("CONFIRM", true, "bt:pair:confirm".into(), v2),
                action_chip("REJECT", false, "bt:pair:deny".into(), v2),
            ]));
        }
        BtPairPrompt::Authorize(_) => {
            panel = panel.child(row().full_w().align_center().gap(8.0).children([
                spacer(),
                action_chip("ALLOW", true, "bt:pair:confirm".into(), v2),
                action_chip("DENY", false, "bt:pair:deny".into(), v2),
            ]));
        }
    }
    panel
}

fn build_bluetooth_domain(app: &SettingsApp, v2: &V2Tokens) -> Element {
    let mode_tag = if !app.bt_state.live {
        "BLUEZ · ISOLATED MOCK"
    } else if app.bt_state.daemon_reachable {
        "BLUEZ · LIVE"
    } else {
        "BLUEZ · DAEMON DOWN"
    };

    let adapter_sec = col().full_w().children([
        section_kicker("01", "BLUEZ ADAPTER & DISCOVERY", Some(mode_tag), v2),
        hairline_row(
            "Bluetooth Adapter Power",
            Some("Power host BlueZ controller on or off and run a 5-second device scan."),
            false,
            row().align_center().gap(8.0).children([
                action_chip(
                    if app.bt_scan_busy { "SCANNING..." } else { "SCAN 5S" },
                    false,
                    "bt:scan".into(),
                    v2,
                ),
                action_chip("REFRESH", false, "bt:refresh".into(), v2),
                switch_0px(app.bt_state.powered, cid("bt:power"), v2),
            ]),
            v2,
        ),
        hairline_row(
            "Adapter Discoverable Mode",
            Some("Temporarily advertise host over Bluetooth LE for incoming pairing."),
            false,
            switch_0px(app.bt_state.discoverable, cid("bt:discoverable"), v2),
            v2,
        ),
    ]);

    let total = app.bt_state.devices.len();
    let unnamed = app.bt_unnamed_count();
    let named = total.saturating_sub(unnamed);
    let dev_tag = if unnamed > 0 {
        format!("{total} DEVICES · {named} NAMED")
    } else {
        format!("{total} DEVICES")
    };
    let mut dev_sec = col().full_w().child(section_kicker(
        "02",
        "PAIRED & DISCOVERED PERIPHERALS",
        Some(&dev_tag),
        v2,
    ));

    let visible = app.bt_visible_devices();
    if total > 0 {
        let mut filters = row()
            .full_w()
            .px(12.0)
            .py(8.0)
            .align_center()
            .gap(6.0)
            .border_bottom(1.0, v2.hair_soft);
        let mut has_filter = false;
        if unnamed > 0 {
            let label = if app.bt_show_unnamed {
                format!("HIDE UNNAMED ({unnamed})")
            } else {
                format!("SHOW UNNAMED ({unnamed})")
            };
            filters = filters.child(action_chip(&label, false, "bt:filter:unnamed".into(), v2));
            has_filter = true;
        }
        if visible.len() > 10 || app.bt_show_all_devices {
            let label = if app.bt_show_all_devices {
                "TOP 10".to_string()
            } else {
                format!("SHOW ALL ({})", visible.len())
            };
            filters = filters.child(action_chip(&label, false, "bt:filter:all".into(), v2));
            has_filter = true;
        }
        if has_filter {
            filters = filters
                .child(spacer())
                .child(text(
                    "Pair only devices you recognize.",
                    FontRole::Mono,
                    9.0,
                    v2.text_muted,
                ));
            dev_sec = dev_sec.child(filters);
        }
    }

    if !app.bt_state.powered {
        let message = if app.bt_state.live && !app.bt_state.daemon_reachable {
            "BlueZ daemon (bluetoothd) is not running. Start it with: sudo systemctl enable --now bluetooth"
        } else if app.bt_scan_busy {
            "Querying the Bluetooth adapter via BlueZ…"
        } else {
            "Bluetooth adapter is powered off."
        };
        dev_sec = dev_sec.child(
            row()
                .full_w()
                .py(14.0)
                .border_bottom(1.0, v2.hair_soft)
                .child(text(message, FontRole::Mono, 10.0, v2.text_muted)),
        );
    } else if total == 0 {
        dev_sec = dev_sec.child(
            row()
                .full_w()
                .py(14.0)
                .border_bottom(1.0, v2.hair_soft)
                .child(text(
                    "No paired or discovered devices. Click SCAN 5S to search nearby peripherals.",
                    FontRole::Mono,
                    10.0,
                    v2.text_muted,
                )),
        );
    } else if visible.is_empty() {
        let message = format!(
            "No named devices nearby. {unnamed} unnamed device(s) are hidden — use SHOW UNNAMED."
        );
        dev_sec = dev_sec.child(
            row()
                .full_w()
                .py(14.0)
                .border_bottom(1.0, v2.hair_soft)
                .child(text(&message, FontRole::Mono, 10.0, v2.text_muted)),
        );
    } else {
        let shown = if app.bt_show_all_devices {
            visible.len()
        } else {
            visible.len().min(10)
        };
        for &(idx, dev) in visible.iter().take(shown) {
            let state_label = if dev.connected {
                "CONNECTED"
            } else if dev.paired {
                "PAIRED"
            } else {
                "DISCOVERED"
            };
            let kind = bt_kind_label(dev);
            let meta_line = match dev.battery_pct {
                Some(pct) => format!("{kind} · {} · {} · BAT {}%", dev.mac, state_label, pct),
                None => format!("{kind} · {} · {}", dev.mac, state_label),
            };
            let title = if bt_device_is_unnamed(dev) {
                "UNNAMED DEVICE"
            } else {
                dev.name.as_str()
            };

            let mut actions = row().align_center().gap(6.0).shrink(0.0);
            if dev.connected {
                actions = actions.child(action_chip(
                    "DISCONNECT",
                    false,
                    format!("bt:dev:disconnect:{idx}"),
                    v2,
                ));
                actions = actions.child(danger_chip(
                    "REMOVE",
                    format!("bt:dev:remove:{idx}"),
                    v2,
                ));
            } else if dev.paired {
                actions = actions.child(action_chip(
                    "CONNECT",
                    false,
                    format!("bt:dev:connect:{idx}"),
                    v2,
                ));
                actions = actions.child(danger_chip(
                    "REMOVE",
                    format!("bt:dev:remove:{idx}"),
                    v2,
                ));
            } else {
                actions = actions.child(action_chip(
                    "PAIR & CONNECT",
                    false,
                    format!("bt:dev:pair:{idx}"),
                    v2,
                ));
            }

            let dev_row = with_active_blade(
                row()
                    .full_w()
                    .px(12.0)
                    .py(10.0)
                    .align_center()
                    .gap(12.0)
                    .bg(if dev.connected {
                        v2.tint
                    } else {
                        Rgba8::rgba(0, 0, 0, 0)
                    })
                    .border_bottom(1.0, v2.hair_soft)
                    .children([
                        square(
                            6.0,
                            if dev.connected {
                                v2.sig_vivid
                            } else if dev.paired {
                                v2.text_secondary
                            } else {
                                v2.hair_soft
                            },
                        ),
                        col().grow(1.0).min_w(0.0).gap(2.0).children([
                            text(
                                title,
                                if dev.connected {
                                    FontRole::SansMedium
                                } else {
                                    FontRole::SansRegular
                                },
                                12.5,
                                if dev.connected {
                                    v2.text_primary
                                } else {
                                    v2.text_secondary
                                },
                            ),
                            text(
                                meta_line,
                                FontRole::Mono,
                                9.0,
                                if dev.connected {
                                    v2.sig_vivid
                                } else {
                                    v2.text_muted
                                },
                            ),
                        ]),
                        actions,
                    ]),
                dev.connected,
                v2,
            );
            dev_sec = dev_sec.child(dev_row);
        }
    }

    let mut codec_sec = col().full_w().child(section_kicker(
        "03",
        "PIPEWIRE A2DP AUDIO CODEC",
        Some("PACTL CARD"),
        v2,
    ));
    if app.bt_state.codec_profiles.is_empty() {
        codec_sec = codec_sec.child(
            row()
                .full_w()
                .py(14.0)
                .border_bottom(1.0, v2.hair_soft)
                .child(text(
                    "Connect a Bluetooth audio headset to switch PipeWire A2DP / HFP codec profiles.",
                    FontRole::Mono,
                    10.0,
                    v2.text_muted,
                )),
        );
    } else {
        let items: Vec<(&str, bool, WidgetId)> = app
            .bt_state
            .codec_profiles
            .iter()
            .enumerate()
            .map(|(idx, p)| (p.label.as_str(), p.active, cid(format!("bt:codec:{idx}"))))
            .collect();
        codec_sec = codec_sec.child(hairline_row(
            "Active Bluetooth Audio Profile",
            Some("Switches live PipeWire bluez_card codec profile via pactl set-card-profile."),
            false,
            seg_rail(&items, v2),
            v2,
        ));
    }

    let mut root = col().full_w().gap(18.0).child(adapter_sec);
    if let Some(pair) = &app.bt_pair {
        root = root.child(build_bt_pair_box(app, v2, pair));
    }
    root.child(dev_sec).child(codec_sec)
}

fn build_audio_domain(app: &SettingsApp, v2: &V2Tokens) -> Element {
    let mode_tag = if app.audio_topo.live {
        "PIPEWIRE · LIVE"
    } else {
        "PIPEWIRE · ISOLATED MOCK"
    };
    let over_frac = ((app.config.controls.overdrive_threshold_pct as f32 - 70.0) / 50.0).clamp(0.0, 1.0);

    let mute_btn = |muted: bool, action: &str| -> Element {
        row()
            .w(68.0)
            .h(42.0)
            .align_center()
            .justify_center()
            .shrink(0.0)
            .bg(if muted { v2.t_tint } else { v2.zone_deep })
            .hover_bg(if muted { v2.t_tint } else { v2.tint })
            .border_all(1.0, if muted { v2.sig_tertiary } else { v2.border_hairline })
            .id(cid(action))
            .child(text(
                if muted { "MUTED" } else { "MUTE" },
                FontRole::Mono,
                9.5,
                if muted {
                    v2.sig_tertiary
                } else {
                    v2.text_secondary
                },
            ))
    };

    let levels_sec = col().full_w().gap(10.0).children([
        section_kicker("01", "PIPEWIRE GAIN & MUTE CONSOLE", Some(mode_tag), v2),
        row().full_w().align_center().gap(8.0).children([
            row().grow(1.0).min_w(0.0).child(recessed_fader_42(
                "MASTER OUTPUT VOLUME",
                &if app.master_muted {
                    "MUTED".to_string()
                } else {
                    format!("{}%", app.master_vol_pct)
                },
                (app.master_vol_pct as f32 / 100.0).clamp(0.0, 1.0),
                cid("fader:master_vol"),
                v2,
            )),
            mute_btn(app.master_muted, "audio:mute"),
        ]),
        row().full_w().align_center().gap(8.0).children([
            row().grow(1.0).min_w(0.0).child(recessed_fader_42(
                "MICROPHONE INPUT GAIN",
                &if app.mic_muted {
                    "MUTED".to_string()
                } else {
                    format!("{}%", app.mic_vol_pct)
                },
                (app.mic_vol_pct as f32 / 100.0).clamp(0.0, 1.0),
                cid("fader:mic_vol"),
                v2,
            )),
            mute_btn(app.mic_muted, "audio:mic_mute"),
        ]),
    ]);

    // Output devices (Sinks)
    let sink_tag = format!("{} SINKS", app.audio_topo.sinks.len());
    let mut sinks_sec = col().full_w().child(
        row()
            .full_w()
            .pb(6.0)
            .align_center()
            .gap(8.0)
            .border_bottom(1.0, v2.hair_soft)
            .children([
                text("02", FontRole::Mono, 9.5, v2.sig_vivid),
                text("OUTPUT DEVICES (SINKS)", FontRole::Mono, 9.5, v2.text_primary),
                spacer(),
                text(&sink_tag, FontRole::Mono, 9.0, v2.text_muted),
                action_chip("REFRESH", false, "audio:refresh".into(), v2),
            ]),
    );
    if app.audio_topo.sinks.is_empty() {
        sinks_sec = sinks_sec.child(
            row()
                .full_w()
                .py(14.0)
                .border_bottom(1.0, v2.hair_soft)
                .child(text(
                    "No PipeWire output sinks found.",
                    FontRole::Mono,
                    10.0,
                    v2.text_muted,
                )),
        );
    } else {
        for (idx, sink) in app.audio_topo.sinks.iter().enumerate() {
            let status_txt = if sink.muted {
                format!("{}% · MUTED", sink.volume_pct)
            } else {
                format!("{}%", sink.volume_pct)
            };
            let sink_row = with_active_blade(
                row()
                    .full_w()
                    .px(12.0)
                    .py(10.0)
                    .align_center()
                    .gap(12.0)
                    .bg(if sink.is_default {
                        v2.tint
                    } else {
                        Rgba8::rgba(0, 0, 0, 0)
                    })
                    .hover_bg(if sink.is_default { v2.tint } else { v2.elev_sub })
                    .border_bottom(1.0, v2.hair_soft)
                    .id(cid(format!("audio:sink:{idx}")))
                    .children([
                        square(
                            6.0,
                            if sink.is_default {
                                v2.sig_vivid
                            } else {
                                v2.hair_soft
                            },
                        ),
                        col().grow(1.0).min_w(0.0).gap(2.0).children([
                            text(
                                &sink.description,
                                if sink.is_default {
                                    FontRole::SansMedium
                                } else {
                                    FontRole::SansRegular
                                },
                                12.5,
                                if sink.is_default {
                                    v2.text_primary
                                } else {
                                    v2.text_secondary
                                },
                            ),
                            text(&sink.name, FontRole::Mono, 8.5, v2.text_muted),
                        ]),
                        text(
                            status_txt,
                            FontRole::Mono,
                            9.5,
                            if sink.is_default {
                                v2.sig_vivid
                            } else {
                                v2.text_muted
                            },
                        ),
                        row()
                            .px(7.0)
                            .py(3.0)
                            .bg(if sink.is_default {
                                v2.v_fill
                            } else {
                                v2.elev_sub
                            })
                            .border_all(
                                1.0,
                                if sink.is_default {
                                    v2.sig_vivid
                                } else {
                                    v2.border_hairline
                                },
                            )
                            .child(text(
                                if sink.is_default { "DEFAULT" } else { "SELECT" },
                                FontRole::Mono,
                                8.5,
                                if sink.is_default {
                                    v2.sig_vivid
                                } else {
                                    v2.text_secondary
                                },
                            )),
                    ]),
                sink.is_default,
                v2,
            );
            sinks_sec = sinks_sec.child(sink_row);
        }
    }

    // Input devices (Sources)
    let src_tag = format!("{} SOURCES", app.audio_topo.sources.len());
    let mut sources_sec = col().full_w().child(section_kicker(
        "03",
        "INPUT DEVICES (MICROPHONES)",
        Some(&src_tag),
        v2,
    ));
    if app.audio_topo.sources.is_empty() {
        sources_sec = sources_sec.child(
            row()
                .full_w()
                .py(14.0)
                .border_bottom(1.0, v2.hair_soft)
                .child(text(
                    "No PipeWire input microphones found.",
                    FontRole::Mono,
                    10.0,
                    v2.text_muted,
                )),
        );
    } else {
        for (idx, src) in app.audio_topo.sources.iter().enumerate() {
            let status_txt = if src.muted {
                format!("{}% · MUTED", src.volume_pct)
            } else {
                format!("{}%", src.volume_pct)
            };
            let src_row = with_active_blade(
                row()
                    .full_w()
                    .px(12.0)
                    .py(10.0)
                    .align_center()
                    .gap(12.0)
                    .bg(if src.is_default {
                        v2.tint
                    } else {
                        Rgba8::rgba(0, 0, 0, 0)
                    })
                    .hover_bg(if src.is_default { v2.tint } else { v2.elev_sub })
                    .border_bottom(1.0, v2.hair_soft)
                    .id(cid(format!("audio:source:{idx}")))
                    .children([
                        square(
                            6.0,
                            if src.is_default {
                                v2.sig_vivid
                            } else {
                                v2.hair_soft
                            },
                        ),
                        col().grow(1.0).min_w(0.0).gap(2.0).children([
                            text(
                                &src.description,
                                if src.is_default {
                                    FontRole::SansMedium
                                } else {
                                    FontRole::SansRegular
                                },
                                12.5,
                                if src.is_default {
                                    v2.text_primary
                                } else {
                                    v2.text_secondary
                                },
                            ),
                            text(&src.name, FontRole::Mono, 8.5, v2.text_muted),
                        ]),
                        text(
                            status_txt,
                            FontRole::Mono,
                            9.5,
                            if src.is_default {
                                v2.sig_vivid
                            } else {
                                v2.text_muted
                            },
                        ),
                        row()
                            .px(7.0)
                            .py(3.0)
                            .bg(if src.is_default {
                                v2.v_fill
                            } else {
                                v2.elev_sub
                            })
                            .border_all(
                                1.0,
                                if src.is_default {
                                    v2.sig_vivid
                                } else {
                                    v2.border_hairline
                                },
                            )
                            .child(text(
                                if src.is_default { "DEFAULT" } else { "SELECT" },
                                FontRole::Mono,
                                8.5,
                                if src.is_default {
                                    v2.sig_vivid
                                } else {
                                    v2.text_secondary
                                },
                            )),
                    ]),
                src.is_default,
                v2,
            );
            sources_sec = sources_sec.child(src_row);
        }
    }

    let engine_sec = col().full_w().gap(10.0).children([
        section_kicker("04", "ACOUSTIC ENGINE & MEDIA VISUALS", Some("CONTROLS.TOML"), v2),
        recessed_fader_42(
            "OSD OVERDRIVE WARNING THRESHOLD",
            &format!("{}%", app.config.controls.overdrive_threshold_pct),
            over_frac,
            cid("fader:overdrive"),
            v2,
        ),
        hairline_row(
            "32-Band Media FFT Visualizer",
            Some("Zero-Idle logarithmic spectrum bars; flattens to 0Hz immediately on Pause."),
            app.is_key_modified("controls.toml", "fft_enabled"),
            switch_0px(app.config.controls.fft_enabled, cid("audio:fft"), v2),
            v2,
        ),
        hairline_row(
            "Per-Track Album Chroma Isolation",
            Some("Derives independent OKLCH accents for Media Pill, Media Card, and Album Widget."),
            app.is_key_modified("controls.toml", "per_track_album_chroma"),
            switch_0px(
                app.config.controls.per_track_album_chroma,
                cid("audio:album_chroma"),
                v2,
            ),
            v2,
        ),
        hairline_row(
            "RNNoise Voice Suppression",
            Some("PipeWire capture noise suppression filter-chain toggle."),
            false,
            switch_0px(app.noise_suppress, cid("audio:noise"), v2),
            v2,
        ),
    ]);

    col()
        .full_w()
        .gap(18.0)
        .children([levels_sec, sinks_sec, sources_sec, engine_sec])
}

fn build_input_domain(app: &SettingsApp, v2: &V2Tokens) -> Element {
    let mode_tag = if app.input_sys.live {
        "FCITX5 · LIVE"
    } else {
        "FCITX5 · ISOLATED MOCK"
    };
    let im_status = if !app.input_sys.fcitx5_running {
        "STOPPED".to_string()
    } else if app.input_sys.fcitx5_state == 2 {
        format!("ACTIVE · {}", app.input_sys.fcitx5_im_name.to_uppercase())
    } else {
        format!("IDLE · {}", app.input_sys.fcitx5_im_name.to_uppercase())
    };

    let ime_sec = col().full_w().children([
        row()
            .full_w()
            .pb(6.0)
            .align_center()
            .gap(8.0)
            .border_bottom(1.0, v2.hair_soft)
            .children([
                text("01", FontRole::Mono, 9.5, v2.sig_vivid),
                text("FCITX5 INPUT METHOD ENGINE", FontRole::Mono, 9.5, v2.text_primary),
                spacer(),
                text(mode_tag, FontRole::Mono, 9.0, v2.text_muted),
                action_chip("REFRESH", false, "input:refresh".into(), v2),
            ]),
        hairline_row(
            "Active Fcitx5 Engine",
            Some("Live fcitx5-remote status; toggle active IM or open Fcitx5 configuration tool."),
            false,
            row().align_center().gap(6.0).children([
                row()
                    .px(8.0)
                    .py(4.0)
                    .bg(if app.input_sys.fcitx5_state == 2 {
                        v2.v_fill
                    } else {
                        v2.elev_sub
                    })
                    .border_all(
                        1.0,
                        if app.input_sys.fcitx5_state == 2 {
                            v2.sig_vivid
                        } else {
                            v2.border_hairline
                        },
                    )
                    .child(text(
                        im_status,
                        FontRole::Mono,
                        9.0,
                        if app.input_sys.fcitx5_state == 2 {
                            v2.sig_vivid
                        } else {
                            v2.text_secondary
                        },
                    )),
                action_chip("TOGGLE IM", false, "input:fcitx:toggle".into(), v2),
                action_chip("CONFIGTOOL", false, "input:fcitx:config".into(), v2),
            ]),
            v2,
        ),
        hairline_row(
            "Launcher Wayland IME Protocol",
            Some("Native Wayland zwp_text_input_v3 with PreeditString & caret tracking."),
            false,
            row()
                .px(8.0)
                .py(3.0)
                .bg(v2.v_fill)
                .border_all(1.0, v2.sig_vivid)
                .child(text("TEXT-INPUT-V3 ACTIVE", FontRole::Mono, 9.0, v2.sig_vivid)),
            v2,
        ),
    ]);

    let speed_frac = ((app.accel_speed + 1.0) * 0.5).clamp(0.0, 1.0);
    let niri_sec = col().full_w().gap(10.0).children([
        section_kicker("02", "NIRI POINTER & TOUCHPAD", Some("NIRI/CONFIG.KDL"), v2),
        hairline_row(
            "Pointer Acceleration Profile",
            Some("Raw 1:1 linear precision (Flat) or adaptive velocity curve."),
            false,
            seg_rail(
                &[
                    ("Flat", app.accel_profile == "flat", cid("input:accel:flat")),
                    ("Adaptive", app.accel_profile == "adaptive", cid("input:accel:adaptive")),
                ],
                v2,
            ),
            v2,
        ),
        recessed_fader_42(
            "POINTER ACCEL SPEED",
            &format!("{:+.2}", app.accel_speed),
            speed_frac,
            cid("fader:accel_speed"),
            v2,
        ),
        hairline_row(
            "Touchpad Natural Scrolling",
            Some("Aligned with Niri horizontal column swipe ergonomics."),
            false,
            switch_0px(app.natural_scroll, cid("input:natural"), v2),
            v2,
        ),
        hairline_row(
            "Touchpad Tap-to-Click",
            Some("Enables libinput single-finger tap inside Niri `touchpad {}` block."),
            false,
            switch_0px(app.tap_to_click, cid("input:tap"), v2),
            v2,
        ),
        hairline_row(
            "Apply Managed Input Block to Niri",
            Some("Writes `sigv-input.kdl`, ensures its include in config.kdl, and reloads Niri."),
            false,
            action_chip("APPLY TO NIRI KDL", true, "input:apply_kdl".into(), v2),
            v2,
        ),
    ]);

    col().full_w().gap(18.0).children([ime_sec, niri_sec])
}

fn build_power_domain(app: &SettingsApp, v2: &V2Tokens) -> Element {
    let prof = app.config.power.profile.as_str();
    let dim = app.config.power.idle_dim_secs;
    let idle = app.config.power.idle_lock_secs;
    let susp = app.config.power.idle_suspend_secs;
    let lid_ac = app.config.power.lid_action_ac.as_str();
    let lid_bat = app.config.power.lid_action_battery.as_str();
    let mode_tag = if app.power_sys.live {
        "POWERPROFILESCTL · LIVE"
    } else {
        "POWERPROFILESCTL · ISOLATED MOCK"
    };

    let prof_sec = col().full_w().children([
        row()
            .full_w()
            .pb(6.0)
            .align_center()
            .gap(8.0)
            .border_bottom(1.0, v2.hair_soft)
            .children([
                text("01", FontRole::Mono, 9.5, v2.sig_vivid),
                text("POWER PROFILE & KEEP AWAKE", FontRole::Mono, 9.5, v2.text_primary),
                spacer(),
                text(mode_tag, FontRole::Mono, 9.0, v2.text_muted),
                action_chip("REFRESH", false, "power:refresh".into(), v2),
            ]),
        hairline_row(
            "Active Power Profile",
            Some("Coordinates CPU EPP governor and thermal envelope via powerprofilesctl."),
            app.is_key_modified("power.toml", "profile"),
            seg_rail(
                &[
                    ("Saver", prof == "power-saver", cid("power:profile:power-saver")),
                    ("Balanced", prof == "balanced", cid("power:profile:balanced")),
                    ("Perf", prof == "performance", cid("power:profile:performance")),
                ],
                v2,
            ),
            v2,
        ),
        hairline_row(
            "Keep Awake · Prevent Auto-Lock & Sleep",
            Some("Holds logind idle:sleep inhibitor and pauses automatic lock (also available as a sigv-control tile)."),
            app.is_key_modified("power.toml", "inhibit_idle_lock"),
            switch_0px(app.config.power.inhibit_idle_lock, cid("power:inhibit"), v2),
            v2,
        ),
    ]);

    let lid_sec = col().full_w().children([
        section_kicker("02", "LID CLOSE & MEDIA-AWARE SLEEP POLICY", Some("POWER.TOML"), v2),
        hairline_row(
            "On AC Power · Close Laptop Lid",
            Some("Default: Lock + Turn Off Screen while staying awake on wall power."),
            app.is_key_modified("power.toml", "lid_action_ac"),
            seg_rail(
                &[
                    ("Lock + Off", lid_ac == "lock-screen-off", cid("power:lid_ac:lock-screen-off")),
                    ("Suspend", lid_ac == "suspend", cid("power:lid_ac:suspend")),
                    ("Ignore", lid_ac == "ignore", cid("power:lid_ac:ignore")),
                ],
                v2,
            ),
            v2,
        ),
        hairline_row(
            "On Battery · Close Laptop Lid",
            Some("Lock + Turn Off Screen and enter sleep (respects media deferral below)."),
            app.is_key_modified("power.toml", "lid_action_battery"),
            seg_rail(
                &[
                    ("Suspend", lid_bat == "suspend", cid("power:lid_bat:suspend")),
                    ("Lock + Off", lid_bat == "lock-screen-off", cid("power:lid_bat:lock-screen-off")),
                    ("Ignore", lid_bat == "ignore", cid("power:lid_bat:ignore")),
                ],
                v2,
            ),
            v2,
        ),
        hairline_row(
            "Wait For Media To Finish Before Sleep",
            Some("When closing lid on battery during MPRIS2 playback, lock + screen off immediately and suspend once media stops."),
            app.is_key_modified("power.toml", "defer_sleep_while_media"),
            switch_0px(app.config.power.defer_sleep_while_media, cid("power:defer_media"), v2),
            v2,
        ),
    ]);

    let lock_sec = col().full_w().children([
        section_kicker("03", "IDLE & SLEEP AUTO-LOCK (SIGV-LOCK)", Some("POWER.TOML"), v2),
        hairline_row(
            "Lock Before Suspend / Lid Close",
            Some("Automatically engages ext-session-lock-v1 before displays power off or suspend."),
            app.is_key_modified("power.toml", "lock_on_sleep"),
            switch_0px(app.config.power.lock_on_sleep, cid("power:lock_sleep"), v2),
            v2,
        ),
        hairline_row(
            "Display Dim Inactivity Timeout",
            Some("Dims backlight after idle period prior to screen lock."),
            app.is_key_modified("power.toml", "idle_dim_secs"),
            seg_rail(
                &[
                    ("2m", dim == 120, cid("power:dim:120")),
                    ("3m", dim == 180, cid("power:dim:180")),
                    ("5m", dim == 300, cid("power:dim:300")),
                    ("Off", dim == 0, cid("power:dim:0")),
                ],
                v2,
            ),
            v2,
        ),
        hairline_row(
            "Auto-Lock Inactivity Timeout",
            Some("Engages ext-session-lock-v1 Stage 1 Ambient at 0.0% GPU rest."),
            app.is_key_modified("power.toml", "idle_lock_secs"),
            seg_rail(
                &[
                    ("3m", idle == 180, cid("power:idle:180")),
                    ("5m", idle == 300, cid("power:idle:300")),
                    ("10m", idle == 600, cid("power:idle:600")),
                    ("Off", idle == 0, cid("power:idle:0")),
                ],
                v2,
            ),
            v2,
        ),
        hairline_row(
            "Suspend After Lock Screen",
            Some("Suspends this long after entering the lock screen while the lid is open; lid-close actions take precedence."),
            app.is_key_modified("power.toml", "idle_suspend_secs"),
            seg_rail(
                &[
                    ("30s", susp == 30, cid("power:suspend:30")),
                    ("1m", susp == 60, cid("power:suspend:60")),
                    ("3m", susp == 180, cid("power:suspend:180")),
                    ("Off", susp == 0, cid("power:suspend:0")),
                ],
                v2,
            ),
            v2,
        ),
    ]);

    // Battery telemetry bar & hardware charge limit (gracefully shows BIOS-MANAGED when unsupported)
    let bat_pct = app.power_sys.battery_pct.unwrap_or(0);
    let bat_frac = (bat_pct as f32 / 100.0).clamp(0.0, 1.0);
    let bat_title = match (&app.power_sys.battery_name, app.power_sys.battery_pct) {
        (Some(name), Some(p)) => format!("{name} · {p}% · {}", app.power_sys.battery_status.to_uppercase()),
        _ => app.power_sys.battery_status.to_uppercase(),
    };
    let has_hw_cap = app.power_sys.charge_threshold_path.is_some();
    let limit_on = has_hw_cap && app.config.power.charge_limit_enabled;
    let bar_fill_col = v2.sig_vivid;
    let bar_bg_col = v2.surface_base_solid;
    let bar_border_col = v2.border_hairline;
    let bar_tick_col = v2.sig_tertiary;

    let bat_bar = canvas(Arc::new(move |rect, scale, cmds| {
        let phys = rect.snap_physical(scale);
        cmds.push(PaintCmd::SolidQuad {
            rect: phys,
            color: bar_bg_col,
        });
        push_outline_1px(cmds, phys, scale, bar_border_col);
        let fw = ((phys.w as f32) * bat_frac).round() as i32;
        if fw > 0 {
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: phys.x,
                    y: phys.y,
                    w: fw,
                    h: phys.h,
                },
                color: bar_fill_col.with_alpha_f32(0.35),
            });
            let edge_w = snap_hairline_px(2.0, scale);
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: (phys.x + fw - edge_w).max(phys.x),
                    y: phys.y,
                    w: edge_w,
                    h: phys.h,
                },
                color: bar_fill_col,
            });
        }
        if limit_on {
            let tx = phys.x + ((phys.w as f32) * 0.80).round() as i32;
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: tx,
                    y: phys.y,
                    w: snap_hairline_px(2.0, scale),
                    h: phys.h,
                },
                color: bar_tick_col,
            });
        }
    }))
    .full_w()
    .h(14.0);

    let cap_row = if has_hw_cap {
        let desc = match app.power_sys.charge_threshold_pct {
            Some(cur) => format!("Caps AC charge threshold at 80% via sysfs (hardware currently {cur}%)."),
            None => "Caps AC charge threshold at 80% via sysfs battery controller.".into(),
        };
        hairline_row(
            "80% Battery Conservation Limit",
            Some(&desc),
            app.is_key_modified("power.toml", "charge_limit_enabled"),
            switch_0px(app.config.power.charge_limit_enabled, cid("power:limit80"), v2),
            v2,
        )
    } else {
        hairline_row(
            "Battery Charge Threshold",
            Some("Kernel sysfs does not expose charge_control_end_threshold on this laptop; configure in BIOS/UEFI."),
            false,
            row()
                .px(8.0)
                .py(4.0)
                .bg(v2.elev_sub)
                .border_all(1.0, v2.border_hairline)
                .child(text("BIOS MANAGED", FontRole::Mono, 9.0, v2.text_muted)),
            v2,
        )
    };

    let bat_sec = col().full_w().gap(8.0).children([
        section_kicker("04", "BATTERY TELEMETRY & CHARGE CAP", Some(&bat_title), v2),
        bat_bar,
        cap_row,
    ]);

    col()
        .full_w()
        .gap(18.0)
        .children([prof_sec, lid_sec, lock_sec, bat_sec])
}

fn build_system_domain(app: &SettingsApp, v2: &V2Tokens) -> Element {
    let apps_tag = if app.default_apps.writable {
        "XDG-MIME · LIVE"
    } else if app.default_apps.live {
        "XDG-MIME · READ-ONLY SANDBOX"
    } else {
        "XDG-MIME · ISOLATED MOCK"
    };
    let mut apps_sec = col().full_w().child(
        row()
            .full_w()
            .pb(6.0)
            .align_center()
            .gap(8.0)
            .border_bottom(1.0, v2.hair_soft)
            .children([
                text("01", FontRole::Mono, 9.5, v2.sig_vivid),
                text("DEFAULT APPLICATIONS (10 CATEGORIES)", FontRole::Mono, 9.5, v2.text_primary),
                spacer(),
                text(apps_tag, FontRole::Mono, 9.0, v2.text_muted),
                action_chip("REFRESH", false, "apps:refresh".into(), v2),
            ]),
    );
    for (s_idx, slot) in app.default_apps.slots.iter().enumerate() {
        let expanded = app.expanded_app_slot == Some(s_idx);
        let subtitle = format!(
            "{} · {} ({} installed)",
            slot.mime,
            if slot.current_id.is_empty() { "unset" } else { slot.current_id.as_str() },
            slot.candidates.len()
        );
        let header_row = with_active_blade(
            row()
                .full_w()
                .px(12.0)
                .py(10.0)
                .align_center()
                .gap(12.0)
                .bg(if expanded { v2.tint } else { Rgba8::rgba(0, 0, 0, 0) })
                .hover_bg(if expanded { v2.tint } else { v2.elev_sub })
                .border_bottom(1.0, v2.hair_soft)
                .id(cid(format!("apps:toggle:{s_idx}")))
                .children([
                    col().grow(1.0).min_w(0.0).gap(2.0).children([
                        text(
                            slot.label,
                            if expanded {
                                FontRole::SansMedium
                            } else {
                                FontRole::SansRegular
                            },
                            12.5,
                            v2.text_primary,
                        ),
                        text(subtitle, FontRole::Mono, 8.5, v2.text_muted),
                    ]),
                    row()
                        .px(8.0)
                        .py(4.0)
                        .bg(v2.v_fill)
                        .border_all(1.0, v2.sig_vivid)
                        .child(text(&slot.current_name, FontRole::Mono, 9.5, v2.sig_vivid)),
                    text(
                        if expanded { "▴" } else { "▾" },
                        FontRole::Mono,
                        10.0,
                        v2.text_secondary,
                    ),
                ]),
            expanded,
            v2,
        );
        apps_sec = apps_sec.child(header_row);

        if expanded {
            let mut list_box = col()
                .full_w()
                .bg(v2.zone_deep)
                .border_bottom(1.0, v2.border_hairline);
            if slot.candidates.is_empty() {
                list_box = list_box.child(
                    row().full_w().px(18.0).py(10.0).child(text(
                        "No installed .desktop applications advertised support for this MIME type.",
                        FontRole::Mono,
                        9.5,
                        v2.text_muted,
                    )),
                );
            } else {
                for (c_idx, cand) in slot.candidates.iter().enumerate() {
                    let is_cur = cand.desktop_id == slot.current_id;
                    let item = with_active_blade(
                        row()
                            .full_w()
                            .px(18.0)
                            .py(8.0)
                            .align_center()
                            .gap(10.0)
                            .bg(if is_cur { v2.tint } else { Rgba8::rgba(0, 0, 0, 0) })
                            .hover_bg(if is_cur { v2.tint } else { v2.elev_sub })
                            .border_bottom(1.0, v2.hair_soft)
                            .id(cid(format!("apps:set:{s_idx}:{c_idx}")))
                            .children([
                                square(5.0, if is_cur { v2.sig_vivid } else { v2.hair_soft }),
                                text(
                                    &cand.name,
                                    if is_cur {
                                        FontRole::SansMedium
                                    } else {
                                        FontRole::SansRegular
                                    },
                                    12.0,
                                    if is_cur {
                                        v2.text_primary
                                    } else {
                                        v2.text_secondary
                                    },
                                ),
                                text(&cand.desktop_id, FontRole::Mono, 8.5, v2.text_muted),
                                spacer(),
                                text(
                                    if is_cur { "ACTIVE" } else { "SET DEFAULT" },
                                    FontRole::Mono,
                                    8.5,
                                    if is_cur { v2.sig_vivid } else { v2.text_secondary },
                                ),
                            ]),
                        is_cur,
                        v2,
                    );
                    list_box = list_box.child(item);
                }
            }
            apps_sec = apps_sec.child(list_box);
        }
    }

    let badge = |label: &str, ok: bool| -> Element {
        row()
            .px(8.0)
            .py(3.0)
            .bg(if ok { v2.v_fill } else { v2.t_tint })
            .border_all(1.0, if ok { v2.sig_vivid } else { v2.sig_tertiary })
            .child(text(
                label,
                FontRole::Mono,
                9.0,
                if ok { v2.sig_vivid } else { v2.sig_tertiary },
            ))
    };

    let diag_sec = col().full_w().children([
        section_kicker("02", "WAYLAND & NIRI 26.04 DIAGNOSTICS", Some("SYSTEM"), v2),
        hairline_row(
            "Niri Layer-Rule & Background Effect",
            Some("Checks `match namespace=\"^sigv-\"` + `blur true` + `prefer-no-csd` in KDL."),
            false,
            row().gap(6.0).children([
                badge("LAYER-RULE", app.niri_kdl_health.has_sigv_layer_rule),
                badge("BLUR", app.niri_kdl_health.has_blur_effect),
                badge("NO-CSD", app.niri_kdl_health.has_prefer_no_csd),
            ]),
            v2,
        ),
        hairline_row(
            "Modular TOML Config Directory",
            Some(&app.config_dir.to_string_lossy()),
            false,
            row()
                .h(26.0)
                .px(10.0)
                .align_center()
                .bg(v2.elev_sub)
                .hover_bg(v2.tint)
                .border_all(1.0, v2.border_hairline)
                .id(cid("sys:reload"))
                .child(text("Reload TOML", FontRole::Mono, 10.0, v2.text_primary)),
            v2,
        ),
        hairline_row(
            "Restore SIGV v2.0 Defaults",
            Some("Resets all 7 modular TOML files back to locked v2.0 defaults (preserves wallpaper)."),
            !app.modified_diffs().is_empty(),
            row()
                .h(26.0)
                .px(10.0)
                .align_center()
                .bg(v2.t_tint)
                .hover_bg(v2.sig_tertiary)
                .border_all(1.0, v2.sig_tertiary)
                .id(cid("sys:reset"))
                .child(text("Reset Defaults", FontRole::Mono, 10.0, v2.sig_tertiary)),
            v2,
        ),
    ]);

    col().full_w().gap(18.0).children([apps_sec, diag_sec])
}

/* ---------------------------------------------------------------- Slide-Out Right Inspector */

fn build_right_inspector(
    app: &SettingsApp,
    v2: &V2Tokens,
    visible_w: f32,
    inner_w: f32,
) -> Element {
    let stage_act = app.inspector_mode == InspectorMode::LiveStage;
    let diff_act = app.inspector_mode == InspectorMode::ConfigDiff;

    let head = row()
        .full_w()
        .px(14.0)
        .py(12.0)
        .align_center()
        .gap(6.0)
        .border_bottom(1.0, v2.hair_soft)
        .children([
            header_toggle_btn("LIVE STAGE", stage_act, "insp:tab_stage", v2),
            header_toggle_btn("CONFIG DIFF", diff_act, "insp:tab_diff", v2),
            spacer(),
            row()
                .w(26.0)
                .h(26.0)
                .align_center()
                .justify_center()
                .bg(v2.elev_sub)
                .hover_bg(v2.tint)
                .border_all(1.0, v2.border_hairline)
                .id(cid("insp:close"))
                .child(text("→|", FontRole::Mono, 9.5, v2.text_primary)),
        ]);

    let body = match app.inspector_mode {
        InspectorMode::LiveStage => build_inspector_live_stage(app, v2),
        InspectorMode::ConfigDiff => build_inspector_config_diff(app, v2),
    };

    let inner = col()
        .w(inner_w)
        .full_h()
        .bg(v2.zone_deep)
        .children([head, body]);

    row()
        .w(visible_w)
        .full_h()
        .shrink(0.0)
        .border_left(1.0, v2.hair_soft)
        .clip()
        .child(inner)
}

fn build_inspector_live_stage(app: &SettingsApp, v2: &V2Tokens) -> Element {
    let dom = app.domain.meta();
    let spec = app.motion_spec();
    let font_preset = DisplayFontPreset::parse_id(&app.config.theme.display_font);

    // Mini Desktop Preview Card (shows active wallpaper + Floating Bar Form A/B + Display Clock)
    let mut preview = col()
        .full_w()
        .h(146.0)
        .p(10.0)
        .border_all(1.0, v2.outline)
        .bg(v2.surface_base_solid)
        .clip();
    let active_wall = app
        .wallpapers
        .iter()
        .find(|w| app.config.theme.wallpaper.as_ref() == Some(&w.path))
        .or_else(|| app.wallpapers.first());
    let has_wall = active_wall.is_some();
    if let Some(wall) = active_wall {
        preview = preview.bg_image(
            wall.key.clone(),
            wall.width,
            wall.height,
            Arc::clone(&wall.rgba),
        );
        preview = preview.bg_canvas(Arc::new(|rect, scale, cmds| {
            cmds.push(PaintCmd::SolidQuad {
                rect: rect.snap_physical(scale),
                color: Rgba8::rgba(8, 10, 14, 105),
            });
        }));
    }
    let clock_col = if has_wall {
        Rgba8::rgb(0xf6, 0xf8, 0xfc)
    } else {
        v2.text_primary
    };
    let bar_label = match app.config.bar.form {
        BarForm::Rail => "FORM A · RAIL",
        BarForm::TriIsland => "FORM B · TRI",
    };
    preview = preview.children([
        row().full_w().justify_center().pt(14.0).child(text_lh(
            "18:30",
            font_preset.font_role(),
            36.0,
            36.0,
            clock_col,
        )),
        spacer(),
        row()
            .full_w()
            .h(24.0)
            .px(8.0)
            .align_center()
            .bg(v2.surface_base_solid.with_alpha_f32(0.86))
            .border_all(1.0, v2.outline)
            .children([
                square(4.0, v2.sig_vivid),
                row().w(6.0).h(1.0),
                text(bar_label, FontRole::Mono, 8.5, v2.text_primary),
                spacer(),
                text("18:30", FontRole::Mono, 8.5, v2.sig_vivid),
            ]),
    ]);

    let contrast_box = row().full_w().gap(8.0).children([
        col()
            .grow(1.0)
            .basis(0.0)
            .p(9.0)
            .gap(3.0)
            .bg(v2.surface_base_solid)
            .border_all(1.0, v2.hair_soft)
            .children([
                text("PRIMARY TEXT", FontRole::Mono, 8.5, v2.text_muted),
                text(
                    format!("{:.1}:1", app.tokens.contrast.text),
                    FontRole::Mono,
                    12.5,
                    v2.sig_vivid,
                ),
            ]),
        col()
            .grow(1.0)
            .basis(0.0)
            .p(9.0)
            .gap(3.0)
            .bg(v2.surface_base_solid)
            .border_all(1.0, v2.hair_soft)
            .children([
                text("VIVID ACCENT", FontRole::Mono, 8.5, v2.text_muted),
                text(
                    format!("{:.1}:1", app.tokens.contrast.vivid),
                    FontRole::Mono,
                    12.5,
                    v2.sig_vivid,
                ),
            ]),
    ]);

    col().full_w().grow(1.0).p(14.0).gap(12.0).children([
        row().full_w().children([
            text("LIVE CONTEXT STAGE", FontRole::Mono, 9.0, v2.text_muted),
            spacer(),
            text(dom.name.to_uppercase(), FontRole::Mono, 9.0, v2.sig_vivid),
        ]),
        preview,
        row().full_w().pt(4.0).children([
            text("ACTIVE MOTION CURVE", FontRole::Mono, 9.0, v2.text_muted),
            spacer(),
            text(
                format!("{}ms", spec.enter_ms),
                FontRole::Mono,
                9.0,
                v2.text_secondary,
            ),
        ]),
        row()
            .full_w()
            .py(10.0)
            .justify_center()
            .bg(v2.surface_base_solid)
            .border_all(1.0, v2.hair_soft)
            .child(bezier_curve_canvas(spec.enter_curve, 148.0, v2)),
        row().full_w().pt(2.0).children([
            text("WCAG WORST-CASE", FontRole::Mono, 9.0, v2.text_muted),
            spacer(),
            text("TONE-LOCKED", FontRole::Mono, 9.0, v2.sig_vivid),
        ]),
        contrast_box,
    ])
}

fn build_inspector_config_diff(app: &SettingsApp, v2: &V2Tokens) -> Element {
    let dom = app.domain.meta();
    let mod_keys = app.modified_keys();
    let is_kdl = matches!(app.domain, DomainId::Displays | DomainId::Input);

    let lines: Vec<(String, bool)> = if is_kdl {
        let d = app.displays.get(app.selected_display);
        let name = d.map_or("eDP-1", |o| o.name.as_str());
        let mode = d.map_or("1920x1080@144.000", |o| o.mode.as_str());
        let scale = d.map_or(1.0, |o| o.scale);
        let vrr = d.map_or("off", |o| o.vrr_mode.as_str());
        vec![
            (format!("// {}", dom.file), false),
            (format!("output \"{name}\" {{"), false),
            (format!("  mode \"{mode}\""), false),
            (format!("  scale {scale:.2}"), (scale - 1.0).abs() > 0.01),
            (
                match vrr {
                    "on-demand" => "  variable-refresh-rate on-demand=true".into(),
                    "on" => "  variable-refresh-rate".into(),
                    _ => "  // variable-refresh-rate off".into(),
                },
                vrr != "off",
            ),
            ("}".into(), false),
            ("input {".into(), false),
            (format!("  mouse {{ accel-profile \"{}\" }}", app.accel_profile), app.accel_profile != "flat"),
            (format!("  touchpad {{ {} }}", if app.natural_scroll { "natural-scroll" } else { "// off" }), !app.natural_scroll),
            ("}".into(), false),
        ]
    } else {
        vec![
            (format!("# {}", dom.file), false),
            ("# theme.toml".into(), false),
            (format!("polarity = \"{:?}\"", app.config.theme.polarity).to_lowercase(), mod_keys.contains("theme.toml::polarity")),
            (format!("material = \"{:?}\"", app.config.theme.material).to_lowercase(), mod_keys.contains("theme.toml::material")),
            (format!("scheme = \"{}\"", app.config.theme.scheme), mod_keys.contains("theme.toml::scheme")),
            (format!("grain_opacity = {:.3}", app.config.theme.grain_opacity), mod_keys.contains("theme.toml::grain_opacity")),
            (format!("display_font = \"{}\"", app.config.theme.display_font), mod_keys.contains("theme.toml::display_font")),
            (format!("blur_radius_px = {}", app.config.theme.blur_radius_px), mod_keys.contains("theme.toml::blur_radius_px")),
            ("# bar.toml & lock.toml".into(), false),
            (format!("bar.form = \"{:?}\"", app.config.bar.form), mod_keys.contains("bar.toml::form")),
            (format!("bar.tri_bridge = {}", app.config.bar.tri_bridge), mod_keys.contains("bar.toml::tri_bridge")),
            (format!("bar.edge = \"{:?}\"", app.config.bar.edge), mod_keys.contains("bar.toml::edge")),
            (format!("lock.stage1_micro = {}", app.config.lock.stage1_micro_widgets), mod_keys.contains("lock.toml::stage1_micro_widgets")),
            ("# widgets.toml & motion.toml".into(), false),
            (format!("widgets.style = \"{:?}\"", app.config.widgets.style), mod_keys.contains("widgets.toml::style")),
            (format!("widgets.occlusion = {}", app.config.widgets.occluded_auto_sleep), mod_keys.contains("widgets.toml::occluded_auto_sleep")),
            (format!("motion.personality = \"{}\"", app.config.motion.personality), mod_keys.contains("motion.toml::personality")),
            (
                format!(
                    "motion.enter_ms = {} · exit_ms = {}",
                    app.config.motion.enter_ms, app.config.motion.exit_ms
                ),
                mod_keys.contains("motion.toml::enter_ms") || mod_keys.contains("motion.toml::exit_ms"),
            ),
            (
                format!(
                    "motion.enter_bezier = [{:.2}, {:.2}, {:.2}, {:.2}]",
                    app.config.motion.enter_bezier[0],
                    app.config.motion.enter_bezier[1],
                    app.config.motion.enter_bezier[2],
                    app.config.motion.enter_bezier[3]
                ),
                mod_keys.contains("motion.toml::enter_bezier"),
            ),
            (format!("motion.shift_px = {:.0}", app.config.motion.shift_px), mod_keys.contains("motion.toml::shift_px")),
            (format!("power.profile = \"{}\"", app.config.power.profile), mod_keys.contains("power.toml::profile")),
        ]
    };

    let mut pre = col()
        .full_w()
        .grow(1.0)
        .py(8.0)
        .bg(v2.surface_base_solid)
        .border_all(1.0, v2.hair_soft)
        .clip();

    for (line, hl) in lines {
        let mut r = row()
            .full_w()
            .px(10.0)
            .py(3.0)
            .bg(if hl { v2.v_12 } else { Rgba8::rgba(0, 0, 0, 0) })
            .child(text(
                line,
                FontRole::Mono,
                9.5,
                if hl { v2.text_primary } else { v2.text_muted },
            ));
        if hl {
            let blade_col = v2.sig_vivid;
            r = r.bg_canvas(Arc::new(move |rect, scale, cmds| {
                let phys = rect.snap_physical(scale);
                let bw = snap_hairline_px(2.0, scale);
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: phys.x,
                        y: phys.y,
                        w: bw,
                        h: phys.h,
                    },
                    color: blade_col,
                });
            }));
        }
        pre = pre.child(r);
    }

    col().full_w().grow(1.0).p(14.0).gap(10.0).children([
        row().full_w().children([
            text("LIVE CONFIG DIFF", FontRole::Mono, 9.0, v2.text_muted),
            spacer(),
            text(
                format!("{} MODIFIED", app.modified_diffs().len()),
                FontRole::Mono,
                9.0,
                v2.sig_vivid,
            ),
        ]),
        pre,
    ])
}

/* ---------------------------------------------------------------- Pure 0px Cubic-Bezier Canvas */

fn bezier_curve_canvas(curve: CubicBezier, size_px: f32, v2: &V2Tokens) -> Element {
    bezier_curve_canvas_interactive(curve, size_px, None, v2)
}

fn bezier_curve_canvas_interactive(
    curve: CubicBezier,
    size_px: f32,
    active_handle: Option<u8>,
    v2: &V2Tokens,
) -> Element {
    let grid_col = v2.dot_grid;
    let border_col = v2.hair_soft;
    let accent = v2.sig_vivid;
    let handle_col = v2.sig_secondary;
    let diag_col = v2.tx_18;
    let lever_col = v2.sig_secondary.with_alpha_f32(0.55);
    let outline_col = v2.text_primary;

    canvas(Arc::new(move |rect, scale, cmds| {
        let phys = rect.snap_physical(scale);
        push_dot_grid_16(cmds, rect, scale, grid_col);
        push_outline_1px(cmds, phys, scale, border_col);

        let pad = (10.0 * scale).round() as i32;
        let x0 = phys.x + pad;
        let y0 = phys.y + pad;
        let w = (phys.w - 2 * pad).max(4);
        let h = (phys.h - 2 * pad).max(4);
        let dot = snap_hairline_px(2.0, scale);
        let thin = snap_hairline_px(1.0, scale);

        // Subtle linear reference diagonal
        for i in 0..=24 {
            let t = i as f32 / 24.0;
            let px = x0 + (w as f32 * t).round() as i32;
            let py = y0 + (h as f32 * (1.0 - t)).round() as i32;
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: px,
                    y: py,
                    w: thin,
                    h: thin,
                },
                color: diag_col,
            });
        }

        // Tangent control levers: (0,0)->P1 and (1,1)->P2
        let p0 = (x0, y0 + h);
        let p3 = (x0 + w, y0);
        let p1 = (
            x0 + (w as f32 * curve.x1.clamp(0.0, 1.0)).round() as i32,
            y0 + (h as f32 * (1.0 - curve.y1.clamp(0.0, 1.0))).round() as i32,
        );
        let p2 = (
            x0 + (w as f32 * curve.x2.clamp(0.0, 1.0)).round() as i32,
            y0 + (h as f32 * (1.0 - curve.y2.clamp(0.0, 1.0))).round() as i32,
        );
        for (a, b) in [(p0, p1), (p3, p2)] {
            let steps = ((a.0 - b.0).abs().max((a.1 - b.1).abs()) / 3).clamp(4, 64);
            for s in 0..=steps {
                let u = s as f32 / steps as f32;
                let lx = a.0 + ((b.0 - a.0) as f32 * u).round() as i32;
                let ly = a.1 + ((b.1 - a.1) as f32 * u).round() as i32;
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: lx,
                        y: ly,
                        w: thin,
                        h: thin,
                    },
                    color: lever_col,
                });
            }
        }

        // Sampled cubic-bezier curve (160 stepped 0px micro-quads for continuous steep rise)
        let mut prev: Option<(i32, i32)> = None;
        for i in 0..=160 {
            let t = i as f32 / 160.0;
            let y = curve.sample(t).clamp(0.0, 1.0);
            let px = x0 + (w as f32 * t).round() as i32;
            let py = y0 + (h as f32 * (1.0 - y)).round() as i32;
            if let Some((ox, oy)) = prev {
                let dy = (py - oy).abs();
                let dx = (px - ox).abs();
                let seg_w = dx.max(dot);
                let seg_h = dy.max(dot);
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: ox.min(px) - dot / 2,
                        y: oy.min(py) - dot / 2,
                        w: seg_w,
                        h: seg_h,
                    },
                    color: accent,
                });
            }
            prev = Some((px, py));
        }

        // Control point handles P1 & P2 (`8x8px` interactive architectural squares)
        let base_sz = if active_handle.is_some() { 8.0 } else { 6.0 };
        let hsz = ((base_sz * scale).round() as i32).max(5);
        for (idx, (px, py)) in [(1_u8, p1), (2_u8, p2)] {
            let is_act = active_handle == Some(idx);
            let hr = PhysicalRect {
                x: px - hsz / 2,
                y: py - hsz / 2,
                w: hsz,
                h: hsz,
            };
            cmds.push(PaintCmd::SolidQuad {
                rect: hr,
                color: if is_act { accent } else { handle_col },
            });
            if is_act {
                push_outline_1px(cmds, hr, scale, outline_col);
            }
        }
    }))
    .w(size_px)
    .h(size_px)
    .shrink(0.0)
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
