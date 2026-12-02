//! SIGV v2.0 Architectural UI Primitives & Ornamental Kit.
//!
//! All components decompose strictly into 0px axis-aligned quads (`LANGUAGE_V2.md §2–§3`):
//! - `surface_frame`: base panel with `1px --outline`, cached 128x128 mineral grain, and `4px`/`5px` corner micro-ticks
//! - Low-level quad emitters: `push_mineral_grain`, `push_corner_ticks`, `push_offset_wireframe`, `push_outline_1px`, `push_dot_grid_16`
//! - Editorial & registration marks: `crosshair_7px`, `reg_triad`, `morse_ticks`, `section_kicker`
//! - Native v2 operational controls: `hairline_row`, `switch_0px`, `seg_rail`, `recessed_fader_42`
//! - Poetic rupture hero artwork: `pixel_aperture_artwork` (fractured 0px pixel-clusters + 4x4 Bayer rim)

use std::sync::Arc;

use sigv_chroma::Rgba8;

use crate::atlas::FontRole;
use crate::layout::{Element, PaintCmd, WidgetId, canvas, col, row, spacer, square, text};
use crate::tokens::{V2Metrics, V2Tokens};
use crate::{LogicalRect, PhysicalRect, snap_hairline_px};

/* ---------------------------------------------------------------- Low-Level Quad Emitters */

/// Emit a single screen-space `128x128` R8 mineral film grain quad covering `phys`.
pub fn push_mineral_grain(cmds: &mut Vec<PaintCmd>, phys: PhysicalRect, v2: &V2Tokens) {
    if v2.grain_color.a == 0 || phys.w <= 0 || phys.h <= 0 {
        return;
    }
    cmds.push(PaintCmd::GrainQuad {
        rect: phys,
        color: v2.grain_color,
    });
}

/// Emit crisp `1px` perimeter outline (4 axis-aligned quads) around `phys`.
pub fn push_outline_1px(cmds: &mut Vec<PaintCmd>, phys: PhysicalRect, scale: f32, color: Rgba8) {
    if color.a == 0 || phys.w < 2 || phys.h < 2 {
        return;
    }
    let t = snap_hairline_px(1.0, scale).min(phys.w).min(phys.h);
    cmds.push(PaintCmd::SolidQuad {
        rect: PhysicalRect {
            x: phys.x,
            y: phys.y,
            w: phys.w,
            h: t,
        },
        color,
    });
    cmds.push(PaintCmd::SolidQuad {
        rect: PhysicalRect {
            x: phys.x,
            y: phys.y + phys.h - t,
            w: phys.w,
            h: t,
        },
        color,
    });
    cmds.push(PaintCmd::SolidQuad {
        rect: PhysicalRect {
            x: phys.x,
            y: phys.y + t,
            w: t,
            h: (phys.h - 2 * t).max(0),
        },
        color,
    });
    cmds.push(PaintCmd::SolidQuad {
        rect: PhysicalRect {
            x: phys.x + phys.w - t,
            y: phys.y + t,
            w: t,
            h: (phys.h - 2 * t).max(0),
        },
        color,
    });
}

/// Emit diagonal outer corner L-brackets at top-left & bottom-right (`4 quads`, `LANGUAGE_V2.md §3.3`).
pub fn push_corner_ticks(
    cmds: &mut Vec<PaintCmd>,
    phys: PhysicalRect,
    scale: f32,
    size_logical: f32,
    color: Rgba8,
) {
    if color.a == 0 || size_logical <= 0.0 || phys.w < 4 || phys.h < 4 {
        return;
    }
    let t = snap_hairline_px(1.0, scale);
    let len = ((size_logical * scale).round() as i32)
        .max(t + 1)
        .min(phys.w)
        .min(phys.h);

    // Top-left L-bracket
    cmds.push(PaintCmd::SolidQuad {
        rect: PhysicalRect {
            x: phys.x,
            y: phys.y,
            w: len,
            h: t,
        },
        color,
    });
    cmds.push(PaintCmd::SolidQuad {
        rect: PhysicalRect {
            x: phys.x,
            y: phys.y + t,
            w: t,
            h: (len - t).max(0),
        },
        color,
    });

    // Bottom-right L-bracket
    cmds.push(PaintCmd::SolidQuad {
        rect: PhysicalRect {
            x: phys.x + phys.w - len,
            y: phys.y + phys.h - t,
            w: len,
            h: t,
        },
        color,
    });
    cmds.push(PaintCmd::SolidQuad {
        rect: PhysicalRect {
            x: phys.x + phys.w - t,
            y: phys.y + phys.h - len,
            w: t,
            h: (len - t).max(0),
        },
        color,
    });
}

/// Emit opposite-corner L-brackets at top-right & bottom-left (`4 quads`), used by Concept 03 hover.
pub fn push_opposite_corner_ticks(
    cmds: &mut Vec<PaintCmd>,
    phys: PhysicalRect,
    scale: f32,
    size_logical: f32,
    color: Rgba8,
) {
    if color.a == 0 || size_logical <= 0.0 || phys.w < 4 || phys.h < 4 {
        return;
    }
    let t = snap_hairline_px(1.0, scale);
    let len = ((size_logical * scale).round() as i32)
        .max(t + 1)
        .min(phys.w)
        .min(phys.h);

    // Top-right L-bracket
    cmds.push(PaintCmd::SolidQuad {
        rect: PhysicalRect {
            x: phys.x + phys.w - len,
            y: phys.y,
            w: len,
            h: t,
        },
        color,
    });
    cmds.push(PaintCmd::SolidQuad {
        rect: PhysicalRect {
            x: phys.x + phys.w - t,
            y: phys.y + t,
            w: t,
            h: (len - t).max(0),
        },
        color,
    });

    // Bottom-left L-bracket
    cmds.push(PaintCmd::SolidQuad {
        rect: PhysicalRect {
            x: phys.x,
            y: phys.y + phys.h - t,
            w: len,
            h: t,
        },
        color,
    });
    cmds.push(PaintCmd::SolidQuad {
        rect: PhysicalRect {
            x: phys.x,
            y: phys.y + phys.h - len,
            w: t,
            h: (len - t).max(0),
        },
        color,
    });
}

/// Emit a `1px` ghost wireframe perimeter offset by `(offset_x, offset_y)` logical pixels (`4 quads`).
pub fn push_offset_wireframe(
    cmds: &mut Vec<PaintCmd>,
    phys: PhysicalRect,
    scale: f32,
    offset_x: f32,
    offset_y: f32,
    color: Rgba8,
) {
    if color.a == 0 || phys.w < 2 || phys.h < 2 {
        return;
    }
    let dx = (offset_x * scale).round() as i32;
    let dy = (offset_y * scale).round() as i32;
    let shifted = PhysicalRect {
        x: phys.x + dx,
        y: phys.y + dy,
        w: phys.w,
        h: phys.h,
    };
    push_outline_1px(cmds, shifted, scale, color);
}

/// Emit a crisp `16x16px` orthogonal architectural blueprint grid (`--dot-grid`).
pub fn push_dot_grid_16(cmds: &mut Vec<PaintCmd>, rect: LogicalRect, scale: f32, color: Rgba8) {
    if color.a == 0 || rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let phys = rect.snap_physical(scale);
    let t = snap_hairline_px(1.0, scale);
    let step = 16.0_f32;
    let mut lx = step;
    while lx < rect.w {
        let px = ((rect.x + lx) * scale).round() as i32;
        if px >= phys.x && px + t <= phys.x + phys.w {
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: px,
                    y: phys.y,
                    w: t,
                    h: phys.h,
                },
                color,
            });
        }
        lx += step;
    }
    let mut ly = step;
    while ly < rect.h {
        let py = ((rect.y + ly) * scale).round() as i32;
        if py >= phys.y && py + t <= phys.y + phys.h {
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: phys.x,
                    y: py,
                    w: phys.w,
                    h: t,
                },
                color,
            });
        }
        ly += step;
    }
}

/* ---------------------------------------------------------------- Surface Frame & Marks */

/// Apply standard SIGV v2.0 surface chrome onto any container (`row()` or `col()`):
/// material fill (`surface_base`), optional `1px --outline`, cached `128x128` mineral grain,
/// and crisp foreground diagonal corner micro-ticks (`4px` standard / `5px` launcher).
pub fn apply_surface_chrome(
    el: Element,
    v2: &V2Tokens,
    corner_tick_px: f32,
    outline_1px: bool,
) -> Element {
    let tokens_copy = *v2;
    let tick_color = v2.corner_tick_color();
    let mut framed = el.bg(v2.surface_base).bg_canvas(Arc::new(move |rect, scale, cmds| {
        let phys = rect.snap_physical(scale);
        push_mineral_grain(cmds, phys, &tokens_copy);
    }));
    if outline_1px {
        framed = framed.border_all(1.0, v2.outline);
    }
    if corner_tick_px > 0.0 {
        framed = framed.fg_canvas(Arc::new(move |rect, scale, cmds| {
            let phys = rect.snap_physical(scale);
            push_corner_ticks(cmds, phys, scale, corner_tick_px, tick_color);
        }));
    }
    framed
}

/// Base SIGV v2.0 vertical surface container pre-equipped with material background, `1px --outline`,
/// cached `128x128` mineral film grain, and diagonal corner micro-ticks (`4px` standard / `5px` launcher).
pub fn surface_frame(v2: &V2Tokens, corner_tick_px: f32) -> Element {
    apply_surface_chrome(col(), v2, corner_tick_px, true)
}

/// Crisp `7x7px` (`7x1` + `1x7`) intersection crosshair (`+`) in `--v` (`2 quads`, `LANGUAGE_V2.md §3.3`).
pub fn crosshair_7px(color: Rgba8) -> Element {
    let size = V2Metrics::CROSSHAIR_PX;
    canvas(Arc::new(move |rect, scale, cmds| {
        let phys = rect.snap_physical(scale);
        let t = snap_hairline_px(1.0, scale);
        let cx = phys.x + (phys.w - t) / 2;
        let cy = phys.y + (phys.h - t) / 2;
        cmds.push(PaintCmd::SolidQuad {
            rect: PhysicalRect {
                x: phys.x,
                y: cy,
                w: phys.w,
                h: t,
            },
            color,
        });
        cmds.push(PaintCmd::SolidQuad {
            rect: PhysicalRect {
                x: cx,
                y: phys.y,
                w: t,
                h: phys.h,
            },
            color,
        });
    }))
    .w(size)
    .h(size)
    .shrink(0.0)
}

/// Registration triad (`▪ ▪ ■`): three `5x5px` squares with stepped opacities `0.28 / 0.58 / 1.00`.
pub fn reg_triad(accent: Rgba8) -> Element {
    let s = V2Metrics::REG_SQUARE_PX;
    row().align_center().gap(3.0).shrink(0.0).children([
        square(s, accent.with_alpha_f32(0.28)),
        square(s, accent.with_alpha_f32(0.58)),
        square(s, accent),
    ])
}

/// Perimeter Morse ticks: `2px`-tall horizontal dashes (`4 / 9 / 14px`, `4px` gap, `0.42` opacity).
pub fn morse_ticks(accent: Rgba8) -> Element {
    let col_morse = accent.with_alpha_f32(0.42);
    row().align_center().gap(4.0).shrink(0.0).children([
        row().w(4.0).h(2.0).bg(col_morse).shrink(0.0),
        row().w(9.0).h(2.0).bg(col_morse).shrink(0.0),
        row().w(14.0).h(2.0).bg(col_morse).shrink(0.0),
    ])
}

/// Swiss editorial section header spine (`01 // SECTION TITLE` + `1px` bottom hairline).
pub fn section_kicker(idx: &str, title: &str, right_meta: Option<&str>, v2: &V2Tokens) -> Element {
    let mut header = row()
        .full_w()
        .align_center()
        .gap(10.0)
        .py(8.0)
        .border_bottom(1.0, v2.border_hairline)
        .children([
            text(idx, FontRole::Mono, 10.5, v2.sig_vivid),
            text(title, FontRole::Mono, 11.5, v2.text_primary),
            spacer(),
        ]);
    if let Some(meta) = right_meta {
        header = header.child(text(meta, FontRole::Mono, 10.0, v2.text_muted));
    }
    header
}

/* ---------------------------------------------------------------- Native v2 Controls */

/// Clean `1px` hairline-separated row for Settings v2 & compact lists (`SURFACES_V2.md §5`).
/// Shows an optional left `2px` `--sec` indicator bar when modified.
pub fn hairline_row(
    title: &str,
    subtitle: Option<&str>,
    modified: bool,
    control: Element,
    v2: &V2Tokens,
) -> Element {
    let mut labels = col().grow(1.0).min_w(0.0).gap(2.0).child(text(
        title,
        FontRole::SansRegular,
        13.0,
        v2.text_primary,
    ));
    if let Some(sub) = subtitle {
        labels = labels.child(text(sub, FontRole::Mono, 10.5, v2.text_muted));
    }

    let mut r = row()
        .full_w()
        .min_h(48.0)
        .px(12.0)
        .py(10.0)
        .align_center()
        .gap(16.0)
        .shrink(0.0)
        .border_bottom(1.0, v2.hair_soft)
        .children([labels, control]);
    if modified {
        let mod_col = v2.sig_secondary;
        r = r.bg_canvas(Arc::new(move |rect, scale, cmds| {
            let phys = rect.snap_physical(scale);
            let bw = snap_hairline_px(2.0, scale).min(phys.w);
            if bw > 0 && phys.h > 0 {
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: phys.x,
                        y: phys.y,
                        w: bw,
                        h: phys.h,
                    },
                    color: mod_col,
                });
            }
        }));
    }
    r
}

/// Native `0px` square toggle switch (`38x20px`, `.sw0` in `design/v2-lab/`).
pub fn switch_0px(on: bool, id: WidgetId, v2: &V2Tokens) -> Element {
    let track_bg = if on { v2.v_fill } else { v2.elev_sub };
    let border_col = if on { v2.sig_vivid } else { v2.border_hairline };
    let thumb_col = if on { v2.sig_vivid } else { v2.text_muted };

    let mut track = row()
        .w(38.0)
        .h(20.0)
        .px(3.0)
        .align_center()
        .bg(track_bg)
        .hover_bg(v2.tint)
        .border_all(1.0, border_col)
        .shrink(0.0)
        .id(id);
    if on {
        track = track.justify_end();
    }
    track.child(square(12.0, thumb_col))
}

/// Native `0px` segmented rail (`.seg0` in `design/v2-lab/`).
pub fn seg_rail(items: &[(&str, bool, WidgetId)], v2: &V2Tokens) -> Element {
    let mut rail = row()
        .align_center()
        .bg(v2.elev_sub)
        .border_all(1.0, v2.border_hairline)
        .shrink(0.0);
    for (idx, &(label, active, ref wid)) in items.iter().enumerate() {
        let bg = if active { v2.sig_vivid } else { v2.elev_sub };
        let fg = if active { v2.on_vivid } else { v2.text_secondary };
        let mut btn = row()
            .h(26.0)
            .px(9.0)
            .align_center()
            .justify_center()
            .bg(bg)
            .hover_bg(if active { v2.sig_vivid } else { v2.tint })
            .id(wid.clone())
            .child(text(label, FontRole::Mono, 10.5, fg).shrink(0.0));
        if idx > 0 {
            btn = btn.border_left(1.0, v2.hair_soft);
        }
        rail = rail.child(btn);
    }
    rail
}

/// Three-zone `42px` full-bleed recessed meter fader (zero blade/text collision).
pub fn recessed_fader_42(
    label: &str,
    value_text: &str,
    fraction: f32,
    id: WidgetId,
    v2: &V2Tokens,
) -> Element {
    let clamped = fraction.clamp(0.0, 1.0);
    let fill_col = v2.v_fill;
    let blade_col = v2.sig_vivid;
    let tick_col = v2.hair_soft;

    row()
        .full_w()
        .h(42.0)
        .min_h(42.0)
        .shrink(0.0)
        .px(12.0)
        .align_center()
        .bg(v2.zone_deep)
        .border_all(1.0, v2.border_hairline)
        .id(id)
        .bg_canvas(Arc::new(move |rect, scale, cmds| {
            let phys = rect.snap_physical(scale);
            let fill_w = ((phys.w as f32) * clamped).round() as i32;
            if fill_w > 0 {
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: phys.x,
                        y: phys.y,
                        w: fill_w,
                        h: phys.h,
                    },
                    color: fill_col,
                });
            }
            // Calibrated quarter-step architectural tick marks along top edge
            let t = snap_hairline_px(1.0, scale);
            let tick_h = snap_hairline_px(4.0, scale);
            for step in 1..4 {
                let tx = phys.x + ((phys.w as f32) * (step as f32 * 0.25)).round() as i32;
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: tx,
                        y: phys.y,
                        w: t,
                        h: tick_h,
                    },
                    color: tick_col,
                });
            }
            // Razor 2px Signal Blade at active value position
            let blade_w = snap_hairline_px(2.0, scale);
            let bx = (phys.x + fill_w - blade_w).clamp(phys.x, phys.x + phys.w - blade_w);
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: bx,
                    y: phys.y,
                    w: blade_w,
                    h: phys.h,
                },
                color: blade_col,
            });
        }))
        .children([
            text(label, FontRole::Mono, 10.5, v2.text_secondary),
            spacer(),
            text(value_text, FontRole::Mono, 11.5, v2.text_primary),
        ])
}

/* ---------------------------------------------------------------- Pixel-Aperture Artwork */

#[derive(Clone, Copy)]
enum ClusterKind {
    Image,
    Vivid(f32),
    Soft(f32),
}

/// Deterministic 0px pixel-cluster extrusions locked from `design/v2-lab/assets/v2-round2.js`
/// (canonical `180x180` logical coordinate space).
const APERTURE_CLUSTERS: &[(f32, f32, f32, ClusterKind)] = &[
    (138.0, 26.0, 12.0, ClusterKind::Image),
    (148.0, 40.0, 10.0, ClusterKind::Image),
    (134.0, 50.0, 14.0, ClusterKind::Image),
    (154.0, 60.0, 7.0, ClusterKind::Vivid(0.84)),
    (144.0, 74.0, 11.0, ClusterKind::Image),
    (158.0, 80.0, 6.0, ClusterKind::Soft(0.72)),
    (138.0, 94.0, 12.0, ClusterKind::Image),
    (152.0, 100.0, 6.0, ClusterKind::Vivid(0.65)),
    (164.0, 48.0, 4.0, ClusterKind::Vivid(0.60)),
    (100.0, 12.0, 10.0, ClusterKind::Image),
    (116.0, 10.0, 7.0, ClusterKind::Vivid(0.78)),
    (16.0, 124.0, 10.0, ClusterKind::Soft(0.56)),
    (28.0, 142.0, 10.0, ClusterKind::Image),
];

/// Exact alpha-clean scanline strips of the `[22..144, 22..144]` core crop after carving
/// the 4 locked `W2_NOTCHES` (`(22,22,12)`, `(34,22,8)`, `(124,126,14)`, `(22,132,10)`).
const CORE_CARVED_STRIPS: &[(f32, f32, f32, f32)] = &[
    (42.0, 22.0, 102.0, 8.0),
    (34.0, 30.0, 110.0, 4.0),
    (22.0, 34.0, 122.0, 92.0),
    (22.0, 126.0, 102.0, 6.0),
    (138.0, 126.0, 6.0, 6.0),
    (32.0, 132.0, 92.0, 8.0),
    (138.0, 132.0, 6.0, 8.0),
    (32.0, 140.0, 112.0, 2.0),
    (22.0, 142.0, 122.0, 2.0),
];

const BAYER_4X4: [[u8; 4]; 4] = [
    [0, 8, 2, 10],
    [12, 4, 14, 6],
    [3, 11, 1, 9],
    [15, 7, 13, 5],
];

/// Poetic rupture Pixel-Aperture hero artwork widget (`LANGUAGE_V2.md §3.4`).
///
/// Renders alpha-clean carved `0px` corner notches, 13 extruded pixel clusters, twin offset
/// `1px` wireframes, and an optional `4x4` ordered Bayer `3x3px` halftone rim.
#[allow(clippy::too_many_arguments)]
pub fn pixel_aperture_artwork(
    key: impl Into<String>,
    img_w: u32,
    img_h: u32,
    rgba: Option<Arc<Vec<u8>>>,
    size_px: f32,
    accent: Rgba8,
    soft: Rgba8,
    bayer_edge: bool,
) -> Element {
    let key_owned = key.into();
    canvas(Arc::new(move |rect, scale, cmds| {
        let ratio = (rect.w.min(rect.h) / 180.0).max(0.1);
        let map_rect = |cx: f32, cy: f32, cw: f32, ch: f32| -> PhysicalRect {
            LogicalRect::new(
                rect.x + cx * ratio,
                rect.y + cy * ratio,
                cw * ratio,
                ch * ratio,
            )
            .snap_physical(scale)
        };
        let full_phys = map_rect(0.0, 0.0, 180.0, 180.0);

        let draw_artwork_clipped = |cmds: &mut Vec<PaintCmd>, clip_phys: PhysicalRect| {
            if clip_phys.w <= 0 || clip_phys.h <= 0 {
                return;
            }
            if let Some(buf) = &rgba {
                cmds.push(PaintCmd::PushClip(clip_phys));
                cmds.push(PaintCmd::RgbaImage {
                    rect: full_phys,
                    key: key_owned.clone(),
                    width: img_w,
                    height: img_h,
                    rgba: Arc::clone(buf),
                });
                cmds.push(PaintCmd::PopClip);
            } else {
                cmds.push(PaintCmd::SolidQuad {
                    rect: clip_phys,
                    color: soft.with_alpha_f32(0.85),
                });
            }
        };

        // 1) Secondary upper-left & lower-right offset 1px wireframes behind artwork
        push_outline_1px(
            cmds,
            map_rect(10.0, 10.0, 96.0, 96.0),
            scale,
            accent.with_alpha_f32(0.46),
        );
        push_outline_1px(
            cmds,
            map_rect(72.0, 74.0, 96.0, 94.0),
            scale,
            accent.with_alpha_f32(0.65),
        );

        // 2) Core crop with 4 carved corner notches (100% alpha-clean over blur/wallpaper)
        for &(sx, sy, sw, sh) in CORE_CARVED_STRIPS {
            draw_artwork_clipped(cmds, map_rect(sx, sy, sw, sh));
        }

        // 3) 13 deterministic 0px extruded pixel clusters
        for &(cx, cy, cs, kind) in APERTURE_CLUSTERS {
            let p = map_rect(cx, cy, cs, cs);
            match kind {
                ClusterKind::Image => draw_artwork_clipped(cmds, p),
                ClusterKind::Vivid(a) => cmds.push(PaintCmd::SolidQuad {
                    rect: p,
                    color: accent.with_alpha_f32(a),
                }),
                ClusterKind::Soft(a) => cmds.push(PaintCmd::SolidQuad {
                    rect: p,
                    color: soft.with_alpha_f32(a),
                }),
            }
        }

        // 4) Optional 4x4 ordered Bayer halftone rim (3x3px step across right 25-30% edge)
        if bayer_edge {
            let bayer_col = accent.with_alpha_f32(0.24);
            let step = 3.0_f32;
            let mut y = 22.0_f32;
            let mut row_i = 0usize;
            while y < 144.0 {
                let mut x = 104.0_f32;
                let mut col_i = 0usize;
                while x < 144.0 {
                    let ramp = (x - 104.0) / 40.0;
                    let th = (f32::from(BAYER_4X4[row_i & 3][col_i & 3]) + 0.5) / 16.0;
                    if ramp > th {
                        cmds.push(PaintCmd::SolidQuad {
                            rect: map_rect(x, y, step, step),
                            color: bayer_col,
                        });
                    }
                    x += step;
                    col_i += 1;
                }
                y += step;
                row_i += 1;
            }
        }

        // 5) Crisp 1px primary aperture wireframe framing the core crop
        push_outline_1px(cmds, map_rect(22.0, 22.0, 122.0, 122.0), scale, accent);
    }))
    .w(size_px)
    .h(size_px)
    .shrink(0.0)
}
