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
use sigv_config::{BarEdge, BarForm, Material, Polarity, WidgetStyle};
use sigv_motion::CubicBezier;
use sigv_render::atlas::{DisplayFontPreset, FontRole};
use sigv_render::kit::{
    apply_surface_chrome, hairline_row, push_dot_grid_16, push_outline_1px, recessed_fader_42,
    reg_triad, section_kicker, seg_rail, switch_0px,
};
use sigv_render::layout::{
    Element, PaintCmd, WidgetId, canvas, col, row, spacer, square, text, text_lh,
};
use sigv_render::tokens::{V2Metrics, V2Tokens};
use sigv_render::{PhysicalRect, snap_hairline_px};

use crate::state::{DomainId, InspectorMode, NAV_GROUPS, SettingsApp};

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
    let center_pane = build_center_pane(app, &v2, logical_w - rail_w - insp_w, logical_h);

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
            text("NIRI 26.04 · 7 TOML OK", FontRole::Mono, 9.0, v2.text_muted),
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

fn build_center_pane(app: &SettingsApp, v2: &V2Tokens, pane_w: f32, pane_h: f32) -> Element {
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

    // Centered single column (max-width 760px) surrounded by gallery negative space
    let col_w = (pane_w - 48.0).clamp(280.0, 760.0);
    let domain_body = build_domain_body(app, v2, col_w);

    // Apply clamped vertical scroll offset cleanly via negative top margin inside clipped viewport
    let scrollable = col()
        .w(col_w)
        .min_w(0.0)
        .pt(20.0)
        .pb(36.0)
        .gap(18.0)
        .margin_top(-app.canvas_scroll)
        .child(domain_body);

    let scroll_viewport = row()
        .full_w()
        .grow(1.0)
        .min_h(0.0)
        .justify_center()
        .clip()
        .child(scrollable);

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

fn build_domain_body(app: &SettingsApp, v2: &V2Tokens, col_w: f32) -> Element {
    match app.domain {
        DomainId::Appearance => build_appearance_domain(app, v2, col_w),
        DomainId::Surfaces => build_surfaces_domain(app, v2),
        DomainId::Widgets => build_widgets_domain(app, v2),
        DomainId::Motion => build_motion_domain(app, v2),
        DomainId::Displays => build_displays_domain(app, v2),
        DomainId::Network => build_network_domain(app, v2),
        DomainId::Bluetooth => build_bluetooth_domain(app, v2),
        DomainId::Audio => build_audio_domain(app, v2),
        DomainId::Input => build_input_domain(app, v2),
        DomainId::Power => build_power_domain(app, v2),
        DomainId::System => build_system_domain(app, v2),
    }
}

fn build_appearance_domain(app: &SettingsApp, v2: &V2Tokens, col_w: f32) -> Element {
    // 1) Graphical Picker: Wallpaper Gallery + 6-Color OKLCH Swatch Strip
    let mut wall_section = col().full_w().gap(10.0).child(section_kicker(
        "01",
        "WALLPAPER & LIVE OKLCH CHROMA",
        Some("THEME.TOML"),
        v2,
    ));

    if !app.wallpapers.is_empty() {
        let cols = 4usize;
        let gap = 8.0_f32;
        let tile_w = ((col_w - gap * (cols as f32 - 1.0)) / cols as f32).floor();
        let tile_h = (tile_w * 0.56).round().clamp(64.0, 96.0);
        for chunk in app.wallpapers.chunks(cols) {
            let mut r = row().full_w().gap(gap);
            for (local_i, thumb) in chunk.iter().enumerate() {
                let global_i = app
                    .wallpapers
                    .iter()
                    .position(|w| w.path == thumb.path)
                    .unwrap_or(local_i);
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

    col().full_w().gap(20.0).children([wall_section, controls])
}

fn build_surfaces_domain(app: &SettingsApp, v2: &V2Tokens) -> Element {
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

    col()
        .full_w()
        .gap(20.0)
        .children([bar_sec, lock_sec, ctrl_tiles_sec])
}

fn build_widgets_domain(app: &SettingsApp, v2: &V2Tokens) -> Element {
    col().full_w().children([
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
    ])
}

fn build_motion_domain(app: &SettingsApp, v2: &V2Tokens) -> Element {
    let p = app.config.motion.personality.as_str();
    let spec = app.motion_spec();

    // Graphical Picker: Pure 0px Quad Cubic-Bezier Curve Inspector
    let curve_box = row()
        .full_w()
        .p(16.0)
        .gap(20.0)
        .align_center()
        .bg(v2.zone_deep)
        .border_all(1.0, v2.hair_soft)
        .children([
            bezier_curve_canvas(spec.enter_curve, 156.0, v2),
            col().grow(1.0).gap(8.0).children([
                text(
                    spec.personality.display_name(),
                    FontRole::SansMedium,
                    15.0,
                    v2.text_primary,
                ),
                text(
                    format!(
                        "ENTER  cubic-bezier({:.2}, {:.2}, {:.2}, {:.2}) · {}ms",
                        spec.enter_curve.x1,
                        spec.enter_curve.y1,
                        spec.enter_curve.x2,
                        spec.enter_curve.y2,
                        spec.enter_ms
                    ),
                    FontRole::Mono,
                    10.0,
                    v2.sig_vivid,
                ),
                text(
                    format!(
                        "EXIT   cubic-bezier({:.2}, {:.2}, {:.2}, {:.2}) · {}ms",
                        spec.exit_curve.x1,
                        spec.exit_curve.y1,
                        spec.exit_curve.x2,
                        spec.exit_curve.y2,
                        spec.exit_ms
                    ),
                    FontRole::Mono,
                    10.0,
                    v2.text_secondary,
                ),
                text(
                    "OVERSHOOT: 0.0% (LOCKED)  ·  RESTING GPU: 0.0%",
                    FontRole::Mono,
                    9.5,
                    v2.text_muted,
                ),
            ]),
        ]);

    col().full_w().gap(12.0).children([
        section_kicker("01", "ZERO-OVERSHOOT MOTION PERSONALITY", Some("MOTION.TOML"), v2),
        curve_box,
        hairline_row(
            "Active Curve Preset",
            Some("All control points locked y1, y2 in [0, 1] for crisp caliper deceleration."),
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

fn build_displays_domain(app: &SettingsApp, v2: &V2Tokens) -> Element {
    let dot_col = v2.dot_grid;
    let mut mon_row = row()
        .full_w()
        .h(168.0)
        .px(20.0)
        .align_center()
        .justify_center()
        .gap(18.0)
        .bg(v2.zone_deep)
        .border_all(1.0, v2.border_hairline)
        .bg_canvas(Arc::new(move |rect, scale, cmds| {
            push_dot_grid_16(cmds, rect, scale, dot_col);
        }));

    for (idx, d) in app.displays.iter().enumerate() {
        let active = idx == app.selected_display;
        let w = if d.logical_w >= 2400 { 220.0 } else { 176.0 };
        let h = if d.logical_h >= 1400 { 122.0 } else { 104.0 };
        let card = col()
            .w(w)
            .h(h)
            .p(10.0)
            .gap(4.0)
            .bg(if active { v2.tint } else { v2.surface_base_solid })
            .border_all(1.0, if active { v2.sig_vivid } else { v2.border_hairline })
            .id(cid(format!("disp:select:{idx}")))
            .children([
                row().full_w().align_center().children([
                    text(
                        &d.name,
                        FontRole::Mono,
                        10.5,
                        if active { v2.sig_vivid } else { v2.text_primary },
                    ),
                    spacer(),
                    if d.primary {
                        square(5.0, v2.sig_vivid)
                    } else {
                        text("SEC", FontRole::Mono, 8.5, v2.text_muted)
                    },
                ]),
                text(&d.mode, FontRole::Mono, 9.5, v2.text_secondary),
                text(
                    format!("SCALE {:.2}x · VRR {}", d.scale, d.vrr_mode.to_uppercase()),
                    FontRole::Mono,
                    8.5,
                    v2.text_muted,
                ),
                spacer(),
                // Bottom Floating Bar indicator inside blueprint monitor
                row().full_w().h(3.0).bg(if active { v2.sig_vivid } else { v2.hair_soft }),
            ]);
        mon_row = mon_row.child(card);
    }

    let sel = app.displays.get(app.selected_display);
    let sel_name = sel.map_or("Output", |d| d.name.as_str());
    let sel_scale = sel.map_or(1.0, |d| d.scale);
    let sel_vrr = sel.map_or("off", |d| d.vrr_mode.as_str());

    col().full_w().gap(12.0).children([
        section_kicker("01", "MULTI-MONITOR BLUEPRINT TOPOLOGY", Some("NIRI/CONFIG.KDL"), v2),
        mon_row,
        section_kicker("02", &format!("SELECTED OUTPUT · {sel_name}"), Some("LIVE IPC"), v2),
        hairline_row(
            "Fractional Scale Factor",
            Some("Applies live via `niri msg output <name> scale` with pixel-snapped hairlines."),
            false,
            seg_rail(
                &[
                    ("1.0x", (sel_scale - 1.0).abs() < 0.04, cid("disp:scale:1.0")),
                    ("1.2x", (sel_scale - 1.2).abs() < 0.04, cid("disp:scale:1.2")),
                    ("1.25x", (sel_scale - 1.25).abs() < 0.04, cid("disp:scale:1.25")),
                    ("1.5x", (sel_scale - 1.5).abs() < 0.04, cid("disp:scale:1.5")),
                ],
                v2,
            ),
            v2,
        ),
        hairline_row(
            "Variable Refresh Rate (VRR)",
            Some("Niri `variable-refresh-rate` policy written to output KDL snippet."),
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
        ),
        row().full_w().pt(6.0).child(recessed_fader_42(
            "DISPLAY BACKLIGHT",
            &format!("{}%", app.brightness_pct),
            (app.brightness_pct as f32 / 100.0).clamp(0.0, 1.0),
            cid("fader:brightness"),
            v2,
        )),
    ])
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

fn build_bluetooth_domain(app: &SettingsApp, v2: &V2Tokens) -> Element {
    let mode_tag = if app.bt_state.live {
        "BLUEZ · LIVE"
    } else {
        "BLUEZ · ISOLATED MOCK"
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

    let dev_tag = format!("{} DEVICES", app.bt_state.devices.len());
    let mut dev_sec = col().full_w().child(section_kicker(
        "02",
        "PAIRED & DISCOVERED PERIPHERALS",
        Some(&dev_tag),
        v2,
    ));

    if !app.bt_state.powered {
        dev_sec = dev_sec.child(
            row()
                .full_w()
                .py(14.0)
                .border_bottom(1.0, v2.hair_soft)
                .child(text(
                    "Bluetooth adapter is powered off.",
                    FontRole::Mono,
                    10.0,
                    v2.text_muted,
                )),
        );
    } else if app.bt_state.devices.is_empty() {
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
    } else {
        for (idx, dev) in app.bt_state.devices.iter().take(10).enumerate() {
            let state_label = if dev.connected {
                "CONNECTED"
            } else if dev.paired {
                "PAIRED"
            } else {
                "DISCOVERED"
            };
            let meta_line = match dev.battery_pct {
                Some(pct) => format!("{} · {} · BAT {}%", dev.mac, state_label, pct),
                None => format!("{} · {}", dev.mac, state_label),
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
                                &dev.name,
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

    col()
        .full_w()
        .gap(18.0)
        .children([adapter_sec, dev_sec, codec_sec])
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
    col().full_w().children([
        section_kicker("01", "POINTER, TOUCHPAD & FCITX5 IME", Some("NIRI INPUT"), v2),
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
        hairline_row(
            "Touchpad Natural Scrolling",
            Some("Aligned with Niri horizontal column swipe ergonomics."),
            false,
            switch_0px(app.natural_scroll, cid("input:natural"), v2),
            v2,
        ),
        hairline_row(
            "Launcher Fcitx5 IME Protocol",
            Some("Native Wayland zwp_text_input_v3 with PreeditString & caret tracking."),
            false,
            row()
                .px(8.0)
                .py(3.0)
                .bg(v2.elev_sub)
                .border_all(1.0, v2.border_hairline)
                .child(text("TEXT-INPUT-V3 ACTIVE", FontRole::Mono, 9.0, v2.sig_vivid)),
            v2,
        ),
    ])
}

fn build_power_domain(app: &SettingsApp, v2: &V2Tokens) -> Element {
    let prof = app.config.power.profile.as_str();
    let idle = app.config.power.idle_lock_secs;
    col().full_w().children([
        section_kicker("01", "POWER PROFILE & CONSERVATION", Some("POWER.TOML"), v2),
        hairline_row(
            "Active Power Profile",
            Some("Coordinates CPU EPP governor and thermal envelope."),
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
            "80% Battery Conservation Limit",
            Some("Caps AC charge threshold at 80% to preserve Li-Ion cycle longevity."),
            app.is_key_modified("power.toml", "charge_limit_enabled"),
            switch_0px(app.config.power.charge_limit_enabled, cid("power:limit80"), v2),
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
    ])
}

fn build_system_domain(app: &SettingsApp, v2: &V2Tokens) -> Element {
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

    col().full_w().children([
        section_kicker("01", "WAYLAND & NIRI 26.04 DIAGNOSTICS", Some("SYSTEM"), v2),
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
    ])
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
            (format!("  variable-refresh-rate \"{vrr}\""), vrr != "off"),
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
    let grid_col = v2.dot_grid;
    let border_col = v2.hair_soft;
    let accent = v2.sig_vivid;
    let handle_col = v2.sig_secondary;
    let diag_col = v2.tx_18;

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

        // Subtle linear reference diagonal
        for i in 0..=24 {
            let t = i as f32 / 24.0;
            let px = x0 + (w as f32 * t).round() as i32;
            let py = y0 + (h as f32 * (1.0 - t)).round() as i32;
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: px,
                    y: py,
                    w: snap_hairline_px(1.0, scale),
                    h: snap_hairline_px(1.0, scale),
                },
                color: diag_col,
            });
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

        // Control point handles P1 & P2 (`6x6px` architectural squares)
        let hsz = ((6.0 * scale).round() as i32).max(4);
        for (cx, cy) in [(curve.x1, curve.y1), (curve.x2, curve.y2)] {
            let px = x0 + (w as f32 * cx.clamp(0.0, 1.0)).round() as i32;
            let py = y0 + (h as f32 * (1.0 - cy.clamp(0.0, 1.0))).round() as i32;
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: px - hsz / 2,
                    y: py - hsz / 2,
                    w: hsz,
                    h: hsz,
                },
                color: handle_col,
            });
        }
    }))
    .w(size_px)
    .h(size_px)
    .shrink(0.0)
}
