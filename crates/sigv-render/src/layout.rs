//! Declarative `Element -> taffy -> PaintList / HitList` layout engine.
//!
//! Designed specifically for SIGV's 0px architectural UI:
//! - Ergonomic CSS Flexbox-like builders (`row`, `col`, `spacer`, `text`, `blade`, `square`, `svg_icon`)
//! - Single-pass `cosmic-text` measurement with shaped `Buffer` caching (never shapes twice)
//! - Fractional-scale Edge-Snapping (`px0 = round(x*s), px1 = round((x+w)*s)`) for zero hairline gaps
//! - Unified `PaintList` + `HitList` generation with clip-rect propagation

use std::sync::Arc;

use cosmic_text::Buffer;
use sigv_chroma::Rgba8;
use taffy::prelude::*;

use crate::atlas::{FontRole, TextAndAtlasEngine};
use crate::{LogicalRect, PhysicalRect, snap_hairline_px};

/// Stable interactive widget identifier attached to clickable/hoverable elements.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WidgetId {
    DistroMenu,
    WorkspaceSlot(u8),
    WorkspaceRail,
    WorkspaceStep(i8),
    MediaPill,
    StatusCluster,
    ClockTrigger,
    LauncherTab(u8),
    LauncherItem(usize),
    NotifyCard(u32),
    NotifyDismiss(u32),
    NotifyAction(u32, String),
    ControlToggle(u8),
    ControlSlider(u8),
    ControlMuteToggle,
    ControlScheme(u8),
    ControlPower(u8),
    MediaTransport(u8),
    MediaSeek,
    MediaOption(u8),
    MediaQueueItem(usize),
    TrayItem(String),
    InboxCalToggle,
    InboxCalMonthNav(i8),
    InboxCalDay(u8),
    InboxCalAddQuick,
    InboxClearAll,
    InboxItem(u32),
    InboxDismissItem(u32),
    WidgetAction(String, String),
    WidgetClose(String),
    Custom(String),
}

/// Optional custom canvas callback for high-frequency data visualizations (FFT, CPU/MEM bars,
/// recessed fader tick marks) that bypass `taffy` node overhead.
pub type CanvasPaintFn = Arc<dyn Fn(LogicalRect, f32, &mut Vec<PaintCmd>) + Send + Sync>;

/// Border widths in logical pixels (`top, right, bottom, left`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Borders {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
    pub color: Option<Rgba8>,
}

/// Leaf or container kind inside the declarative UI tree.
pub enum ElementKind {
    Container,
    Text {
        content: String,
        role: FontRole,
        font_size: f32,
        line_height: f32,
        color: Rgba8,
    },
    SvgIcon {
        key: String,
        svg: &'static str,
        size: f32,
        color: Rgba8,
    },
    RgbaImage {
        key: String,
        width: u32,
        height: u32,
        rgba: Arc<Vec<u8>>,
    },
    Canvas(CanvasPaintFn),
}

/// Declarative UI tree node translated into `taffy` layout on dirty refreshes.
pub struct Element {
    pub style: Style,
    pub bg: Option<Rgba8>,
    pub hover_bg: Option<Rgba8>,
    /// Optional full-bleed background canvas painted behind children (e.g. 42px faders, graticules).
    pub bg_canvas: Option<CanvasPaintFn>,
    /// Optional full-bleed RGBA8 background image painted behind children (e.g. album sleeve).
    pub bg_image: Option<(String, u32, u32, Arc<Vec<u8>>)>,
    pub borders: Borders,
    pub clip: bool,
    pub id: Option<WidgetId>,
    pub kind: ElementKind,
    pub children: Vec<Element>,
}

impl Element {
    fn container(direction: FlexDirection) -> Self {
        Self {
            style: Style {
                display: Display::Flex,
                flex_direction: direction,
                ..Default::default()
            },
            bg: None,
            hover_bg: None,
            bg_canvas: None,
            bg_image: None,
            borders: Borders::default(),
            clip: false,
            id: None,
            kind: ElementKind::Container,
            children: Vec::new(),
        }
    }

    pub fn w(mut self, px: f32) -> Self {
        self.style.size.width = length(px);
        self
    }

    pub fn h(mut self, px: f32) -> Self {
        self.style.size.height = length(px);
        self
    }

    pub fn min_w(mut self, px: f32) -> Self {
        self.style.min_size.width = length(px);
        self
    }

    pub fn min_h(mut self, px: f32) -> Self {
        self.style.min_size.height = length(px);
        self
    }

    pub fn full_w(mut self) -> Self {
        self.style.size.width = percent(1.0_f32);
        self
    }

    pub fn full_h(mut self) -> Self {
        self.style.size.height = percent(1.0_f32);
        self
    }

    pub fn grow(mut self, factor: f32) -> Self {
        self.style.flex_grow = factor;
        self
    }

    pub fn shrink(mut self, factor: f32) -> Self {
        self.style.flex_shrink = factor;
        self
    }

    pub fn basis(mut self, px: f32) -> Self {
        self.style.flex_basis = length(px);
        self
    }

    pub fn margin_top(mut self, px: f32) -> Self {
        self.style.margin.top = length(px);
        self
    }

    pub fn p(mut self, px: f32) -> Self {
        self.style.padding = Rect::length(px);
        self
    }

    pub fn px(mut self, px: f32) -> Self {
        self.style.padding.left = length(px);
        self.style.padding.right = length(px);
        self
    }

    pub fn py(mut self, px: f32) -> Self {
        self.style.padding.top = length(px);
        self.style.padding.bottom = length(px);
        self
    }

    pub fn gap(mut self, px: f32) -> Self {
        self.style.gap = Size::length(px);
        self
    }

    pub fn align_center(mut self) -> Self {
        self.style.align_items = Some(AlignItems::Center);
        self
    }

    pub fn align_stretch(mut self) -> Self {
        self.style.align_items = Some(AlignItems::Stretch);
        self
    }

    pub fn justify_center(mut self) -> Self {
        self.style.justify_content = Some(JustifyContent::Center);
        self
    }

    pub fn justify_between(mut self) -> Self {
        self.style.justify_content = Some(JustifyContent::SpaceBetween);
        self
    }

    pub fn justify_end(mut self) -> Self {
        self.style.justify_content = Some(JustifyContent::FlexEnd);
        self
    }

    pub fn bg(mut self, color: Rgba8) -> Self {
        self.bg = Some(color);
        self
    }

    pub fn hover_bg(mut self, color: Rgba8) -> Self {
        self.hover_bg = Some(color);
        self
    }

    pub fn bg_canvas(mut self, draw_fn: CanvasPaintFn) -> Self {
        self.bg_canvas = Some(draw_fn);
        self
    }

    pub fn bg_image(
        mut self,
        key: impl Into<String>,
        width: u32,
        height: u32,
        rgba: Arc<Vec<u8>>,
    ) -> Self {
        self.bg_image = Some((key.into(), width, height, rgba));
        self
    }

    pub fn border_top(mut self, width: f32, color: Rgba8) -> Self {
        self.borders.top = width;
        self.borders.color = Some(color);
        self
    }

    pub fn border_bottom(mut self, width: f32, color: Rgba8) -> Self {
        self.borders.bottom = width;
        self.borders.color = Some(color);
        self
    }

    pub fn border_left(mut self, width: f32, color: Rgba8) -> Self {
        self.borders.left = width;
        self.borders.color = Some(color);
        self
    }

    pub fn border_right(mut self, width: f32, color: Rgba8) -> Self {
        self.borders.right = width;
        self.borders.color = Some(color);
        self
    }

    pub fn border_all(mut self, width: f32, color: Rgba8) -> Self {
        self.borders = Borders {
            top: width,
            right: width,
            bottom: width,
            left: width,
            color: Some(color),
        };
        self
    }

    pub fn clip(mut self) -> Self {
        self.clip = true;
        self
    }

    pub fn id(mut self, id: WidgetId) -> Self {
        self.id = Some(id);
        self
    }

    pub fn child(mut self, el: Element) -> Self {
        self.children.push(el);
        self
    }

    pub fn children<I: IntoIterator<Item = Element>>(mut self, iter: I) -> Self {
        self.children.extend(iter);
        self
    }
}

/// Horizontal flex container.
pub fn row() -> Element {
    Element::container(FlexDirection::Row)
}

/// Vertical flex container.
pub fn col() -> Element {
    Element::container(FlexDirection::Column)
}

/// Flexible spacer pushing sibling groups apart (`flex_grow: 1`, `min_size: 0`).
pub fn spacer() -> Element {
    let mut el = Element::container(FlexDirection::Row);
    el.style.flex_grow = 1.0;
    el.style.flex_shrink = 1.0;
    el.style.min_size = Size::length(0.0_f32);
    el
}

/// Solid 0px registration square (`■`), SIGV's signature micro-indicator.
pub fn square(size_px: f32, color: Rgba8) -> Element {
    Element::container(FlexDirection::Row)
        .w(size_px)
        .h(size_px)
        .bg(color)
        .shrink(0.0)
}

/// Solid 2px vertical or horizontal Signal Blade.
pub fn blade_v(height_px: f32, color: Rgba8) -> Element {
    Element::container(FlexDirection::Row)
        .w(2.0)
        .h(height_px)
        .bg(color)
        .shrink(0.0)
}

pub fn blade_h(width_px: f32, color: Rgba8) -> Element {
    Element::container(FlexDirection::Row)
        .w(width_px)
        .h(2.0)
        .bg(color)
        .shrink(0.0)
}

/// Crisp text leaf measured once via `cosmic-text` and cached for painting.
pub fn text(content: impl Into<String>, role: FontRole, font_size: f32, color: Rgba8) -> Element {
    let style = Style {
        min_size: Size {
            width: length(0.0_f32),
            height: auto(),
        },
        ..Default::default()
    };
    Element {
        style,
        bg: None,
        hover_bg: None,
        bg_canvas: None,
        bg_image: None,
        borders: Borders::default(),
        clip: false,
        id: None,
        kind: ElementKind::Text {
            content: content.into(),
            role,
            font_size,
            line_height: (font_size * 1.25).ceil(),
            color,
        },
        children: Vec::new(),
    }
}

/// Crisp 1.5px SVG icon leaf rasterized once via `resvg`.
pub fn svg_icon(key: impl Into<String>, svg: &'static str, size: f32, color: Rgba8) -> Element {
    let style = Style {
        size: Size::length(size),
        flex_shrink: 0.0,
        ..Default::default()
    };
    Element {
        style,
        bg: None,
        hover_bg: None,
        bg_canvas: None,
        bg_image: None,
        borders: Borders::default(),
        clip: false,
        id: None,
        kind: ElementKind::SvgIcon {
            key: key.into(),
            svg,
            size,
            color,
        },
        children: Vec::new(),
    }
}

/// Custom canvas leaf for dense data graphics (FFT bars, CPU/MEM charts) outside `taffy`.
pub fn canvas(draw_fn: CanvasPaintFn) -> Element {
    Element {
        style: Style::default(),
        bg: None,
        hover_bg: None,
        bg_canvas: None,
        bg_image: None,
        borders: Borders::default(),
        clip: false,
        id: None,
        kind: ElementKind::Canvas(draw_fn),
        children: Vec::new(),
    }
}

/// Crisp pre-decoded RGBA8 image leaf (e.g. album artwork cover) uploaded to the RGBA atlas.
pub fn rgba_image(
    key: impl Into<String>,
    width: u32,
    height: u32,
    rgba: Arc<Vec<u8>>,
) -> Element {
    Element {
        style: Style::default(),
        bg: None,
        hover_bg: None,
        bg_canvas: None,
        bg_image: None,
        borders: Borders::default(),
        clip: false,
        id: None,
        kind: ElementKind::RgbaImage {
            key: key.into(),
            width,
            height,
            rgba,
        },
        children: Vec::new(),
    }
}

/* ---------------------------------------------------------------- PaintList & HitList */

/// Low-level GPU draw command emitted after `taffy` layout + Edge-Snapping.
pub enum PaintCmd {
    SolidQuad {
        rect: PhysicalRect,
        color: Rgba8,
    },
    TextRun {
        origin_x_px: f32,
        origin_y_px: f32,
        buffer: Arc<Buffer>,
        color: Rgba8,
    },
    SvgIcon {
        rect: PhysicalRect,
        key: String,
        svg: &'static str,
        color: Rgba8,
    },
    RgbaImage {
        rect: PhysicalRect,
        key: String,
        width: u32,
        height: u32,
        rgba: Arc<Vec<u8>>,
    },
    PushClip(PhysicalRect),
    PopClip,
}

/// Interactive hit-test region in logical coordinates.
#[derive(Debug, Clone)]
pub struct HitRegion {
    pub id: WidgetId,
    pub rect: LogicalRect,
    pub clip: Option<LogicalRect>,
}

/// Output of a single layout pass: ready-to-render `PaintCmd` stream + `HitRegion` list.
pub struct ComputedScene {
    pub content_width: f32,
    pub content_height: f32,
    pub commands: Vec<PaintCmd>,
    pub hits: Vec<HitRegion>,
}

impl ComputedScene {
    /// Perform reverse-paint-order hit-testing in logical coordinates.
    pub fn hit_test(&self, x: f32, y: f32) -> Option<&WidgetId> {
        self.hit_test_with_rect(x, y).map(|(id, _)| id)
    }

    /// Perform reverse-paint-order hit-testing returning both widget ID and its logical rect.
    pub fn hit_test_with_rect(&self, x: f32, y: f32) -> Option<(&WidgetId, LogicalRect)> {
        for region in self.hits.iter().rev() {
            if let Some(clip) = region.clip
                && !rect_contains(clip, x, y)
            {
                continue;
            }
            if rect_contains(region.rect, x, y) {
                return Some((&region.id, region.rect));
            }
        }
        None
    }
}

fn rect_contains(r: LogicalRect, x: f32, y: f32) -> bool {
    x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h
}

fn intersect_logical(a: LogicalRect, b: LogicalRect) -> LogicalRect {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = (a.x + a.w).min(b.x + b.w);
    let y1 = (a.y + a.h).min(b.y + b.h);
    LogicalRect::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
}

struct NodeCtx {
    el_idx: usize,
    shaped: Option<Arc<Buffer>>,
}

struct FlatNode {
    bg: Option<Rgba8>,
    hover_bg: Option<Rgba8>,
    bg_canvas: Option<CanvasPaintFn>,
    bg_image: Option<(String, u32, u32, Arc<Vec<u8>>)>,
    borders: Borders,
    clip: bool,
    id: Option<WidgetId>,
    kind: ElementKind,
    taffy_id: NodeId,
    children: Vec<usize>,
}

/// Active architectural shutter click animation state originating from cursor coordinates.
#[derive(Debug, Clone, Copy)]
pub struct ClickPulse<'a> {
    pub widget: &'a WidgetId,
    /// Linear normalized progress `0.0..=1.0` over the click animation duration.
    pub progress: f32,
    /// `SIGV Expo`-eased expansion factor `0.0..=1.0` for the 0px horizontal caliper sweep.
    pub eased: f32,
    /// Pointer logical X coordinate where the click originated.
    pub origin_x: f32,
}

/// Live pointer hover, active press detent, and cursor-origin shutter click animation state.
#[derive(Debug, Clone, Copy)]
pub struct SceneInteraction<'a> {
    pub hovered: Option<&'a WidgetId>,
    pub pressed: Option<&'a WidgetId>,
    pub pulse: Option<ClickPulse<'a>>,
    /// Active surface accent color (`sig-vivid` or per-track Album Chroma) for shutter blades.
    pub accent: Rgba8,
}

impl Default for SceneInteraction<'_> {
    fn default() -> Self {
        Self {
            hovered: None,
            pressed: None,
            pulse: None,
            accent: Rgba8::rgba(255, 255, 255, 255),
        }
    }
}

/// Flatten declarative `Element` tree into `TaffyTree`, run Flexbox layout with cached
/// `cosmic-text` measurement, snap physical edges, and emit `PaintList` + `HitList`.
pub fn compute_scene(
    root: Element,
    available_w: Option<f32>,
    available_h: Option<f32>,
    scale: f32,
    hovered: Option<&WidgetId>,
    text_engine: &mut TextAndAtlasEngine,
) -> ComputedScene {
    compute_scene_interactive(
        root,
        available_w,
        available_h,
        scale,
        SceneInteraction {
            hovered,
            ..Default::default()
        },
        text_engine,
    )
}

/// Flatten declarative `Element` tree with full hover + mechanical press detent + click pulse feedback.
pub fn compute_scene_interactive(
    root: Element,
    available_w: Option<f32>,
    available_h: Option<f32>,
    scale: f32,
    interaction: SceneInteraction<'_>,
    text_engine: &mut TextAndAtlasEngine,
) -> ComputedScene {
    let mut tree: TaffyTree<NodeCtx> = TaffyTree::new();
    // Disable Taffy's logical integer rounding so our fractional Edge-Snapping stays exact.
    tree.disable_rounding();

    let mut nodes: Vec<FlatNode> = Vec::new();
    let root_idx = build_taffy_recursive(root, &mut tree, &mut nodes);
    let root_taffy = nodes[root_idx].taffy_id;

    let avail = Size {
        width: available_w.map_or(AvailableSpace::MaxContent, AvailableSpace::Definite),
        height: available_h.map_or(AvailableSpace::MaxContent, AvailableSpace::Definite),
    };

    let _ = tree.compute_layout_with_measure(
        root_taffy,
        avail,
        |known_dims, avail_space, _node_id, ctx, _style| {
            let Some(ctx) = ctx else {
                return Size::ZERO;
            };
            match &nodes[ctx.el_idx].kind {
                ElementKind::Text {
                    content,
                    role,
                    font_size,
                    line_height,
                    ..
                } => {
                    let max_w = known_dims.width.or(match avail_space.width {
                        AvailableSpace::Definite(w) => Some(w),
                        _ => None,
                    });
                    let (w, h, buf) = text_engine.shape_text(
                        content,
                        *role,
                        *font_size,
                        *line_height,
                        max_w,
                        scale,
                    );
                    ctx.shaped = Some(buf);
                    Size {
                        width: known_dims.width.unwrap_or(w),
                        height: known_dims.height.unwrap_or(h),
                    }
                }
                ElementKind::SvgIcon { size, .. } => Size {
                    width: known_dims.width.unwrap_or(*size),
                    height: known_dims.height.unwrap_or(*size),
                },
                _ => Size {
                    width: known_dims.width.unwrap_or(0.0),
                    height: known_dims.height.unwrap_or(0.0),
                },
            }
        },
    );

    let root_layout = tree.layout(root_taffy).copied().unwrap_or_default();
    let mut commands = Vec::with_capacity(nodes.len() * 2);
    let mut hits = Vec::new();

    emit_recursive(
        root_idx,
        0.0,
        0.0,
        None,
        scale,
        interaction,
        &mut tree,
        &mut nodes,
        &mut commands,
        &mut hits,
    );

    ComputedScene {
        content_width: root_layout.size.width,
        content_height: root_layout.size.height,
        commands,
        hits,
    }
}

fn build_taffy_recursive(
    el: Element,
    tree: &mut TaffyTree<NodeCtx>,
    nodes: &mut Vec<FlatNode>,
) -> usize {
    let mut child_indices = Vec::with_capacity(el.children.len());
    let mut child_taffy_ids = Vec::with_capacity(el.children.len());

    for child in el.children {
        let c_idx = build_taffy_recursive(child, tree, nodes);
        child_taffy_ids.push(nodes[c_idx].taffy_id);
        child_indices.push(c_idx);
    }

    let el_idx = nodes.len();
    let taffy_id = if child_taffy_ids.is_empty() {
        tree.new_leaf_with_context(
            el.style,
            NodeCtx {
                el_idx,
                shaped: None,
            },
        )
        .expect("taffy leaf alloc")
    } else {
        let id = tree
            .new_with_children(el.style, &child_taffy_ids)
            .expect("taffy branch alloc");
        let _ = tree.set_node_context(
            id,
            Some(NodeCtx {
                el_idx,
                shaped: None,
            }),
        );
        id
    };

    nodes.push(FlatNode {
        bg: el.bg,
        hover_bg: el.hover_bg,
        bg_canvas: el.bg_canvas,
        bg_image: el.bg_image,
        borders: el.borders,
        clip: el.clip,
        id: el.id,
        kind: el.kind,
        taffy_id,
        children: child_indices,
    });
    el_idx
}

fn supports_press_detent(wid: &WidgetId) -> bool {
    !matches!(
        wid,
        WidgetId::ControlSlider(_)
            | WidgetId::MediaSeek
            | WidgetId::WorkspaceRail
            | WidgetId::NotifyCard(_)
    )
}

#[allow(clippy::too_many_arguments)]
fn emit_recursive(
    idx: usize,
    parent_x: f32,
    parent_y: f32,
    parent_clip: Option<LogicalRect>,
    scale: f32,
    interaction: SceneInteraction<'_>,
    tree: &mut TaffyTree<NodeCtx>,
    nodes: &mut [FlatNode],
    commands: &mut Vec<PaintCmd>,
    hits: &mut Vec<HitRegion>,
) {
    let taffy_id = nodes[idx].taffy_id;
    let layout = tree.layout(taffy_id).copied().unwrap_or_default();
    let rect = LogicalRect::new(
        parent_x + layout.location.x,
        parent_y + layout.location.y,
        layout.size.width,
        layout.size.height,
    );
    let phys = rect.snap_physical(scale);

    let is_hovered = nodes[idx]
        .id
        .as_ref()
        .is_some_and(|wid| interaction.hovered.is_some_and(|h| h == wid));
    let is_pressed = nodes[idx].id.as_ref().is_some_and(|wid| {
        supports_press_detent(wid) && interaction.pressed.is_some_and(|p| p == wid)
    });
    let active_pulse = nodes[idx].id.as_ref().and_then(|wid| {
        if !supports_press_detent(wid) {
            return None;
        }
        interaction.pulse.filter(|p| p.widget == wid)
    });

    if let Some(wid) = nodes[idx].id.clone() {
        hits.push(HitRegion {
            id: wid,
            rect,
            clip: parent_clip,
        });
    }

    let active_clip = if nodes[idx].clip {
        let next = match parent_clip {
            Some(pc) => intersect_logical(pc, rect),
            None => rect,
        };
        commands.push(PaintCmd::PushClip(next.snap_physical(scale)));
        Some(next)
    } else {
        parent_clip
    };

    if let Some(bg) = if is_hovered {
        nodes[idx].hover_bg.or(nodes[idx].bg)
    } else {
        nodes[idx].bg
    } && phys.w > 0
        && phys.h > 0
    {
        commands.push(PaintCmd::SolidQuad {
            rect: phys,
            color: bg,
        });
    }

    // Precision 0px Architectural Click Animation (Zero rubbery scale, zero circular ripple):
    // 1) Cursor-origin rectilinear caliper veil sweeping horizontally to button edges
    // 2) Crisp 2px accent shutter blade racing along the bottom perimeter
    // 3) Machined 1px perimeter hairline lock flashing around all four corners
    if (is_pressed || active_pulse.is_some()) && phys.w > 0 && phys.h > 0 {
        let base_bg = nodes[idx].bg;
        let already_vivid = base_bg.is_some_and(|c| {
            let max_c = c.r.max(c.g).max(c.b);
            let min_c = c.r.min(c.g).min(c.b);
            c.a > 200 && max_c.saturating_sub(min_c) > 55
        });
        let light_mode_hint = nodes[idx]
            .hover_bg
            .or(base_bg)
            .is_some_and(|c| c.r < 128 && c.g < 128 && c.b < 128 && c.a > 0 && c.a < 80);

        let blade_base = if already_vivid {
            Rgba8::rgba(255, 255, 255, 255)
        } else {
            interaction.accent
        };

        let (progress, eased, origin_x_px) = if let Some(p) = active_pulse {
            (
                p.progress.clamp(0.0, 1.0),
                p.eased.clamp(0.0, 1.0),
                (p.origin_x * scale).clamp(phys.x as f32, (phys.x + phys.w) as f32),
            )
        } else {
            (0.0, 1.0, phys.x as f32 + (phys.w as f32) * 0.5)
        };

        let fade = if is_pressed {
            (1.0 - progress).powf(1.5).max(0.55)
        } else {
            (1.0 - progress).powf(1.65)
        };
        let max_reach = (origin_x_px - phys.x as f32)
            .max((phys.x + phys.w) as f32 - origin_x_px)
            .max(1.0);
        let sweep_half = max_reach * (0.14 + 0.86 * eased);
        let sx0 = (origin_x_px - sweep_half).round().max(phys.x as f32) as i32;
        let sx1 = (origin_x_px + sweep_half)
            .round()
            .min((phys.x + phys.w) as f32) as i32;
        let sw = (sx1 - sx0).max(0);

        // Layer 1: Rectilinear caliper veil expanding from click x.
        if sw > 0 {
            let veil_col = if already_vivid {
                Rgba8::rgba(255, 255, 255, (fade * 52.0).round() as u8)
            } else if light_mode_hint {
                blade_base.with_alpha_f32((fade * 0.16).clamp(0.0, 1.0))
            } else {
                blade_base.with_alpha_f32((fade * 0.18).clamp(0.0, 1.0))
            };
            commands.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: sx0,
                    y: phys.y,
                    w: sw,
                    h: phys.h,
                },
                color: veil_col,
            });

            // Layer 2: Razor 2px Signal Blade shutter racing outward along bottom edge.
            let blade_h = snap_hairline_px(2.0, scale).min(phys.h);
            commands.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: sx0,
                    y: phys.y + phys.h - blade_h,
                    w: sw,
                    h: blade_h,
                },
                color: blade_base.with_alpha_f32((fade * 0.92).clamp(0.0, 1.0)),
            });
        }

        // Layer 3: Crisp 1px machined perimeter hairline flash locking the 0px frame.
        let frame_fade = if is_pressed {
            0.65
        } else if progress < 0.78 {
            (1.0 - progress / 0.78).powf(1.5)
        } else {
            0.0
        };
        if frame_fade > 0.02 && phys.w >= 4 && phys.h >= 4 {
            let t = snap_hairline_px(1.0, scale);
            let fcol = blade_base.with_alpha_f32((frame_fade * 0.44).clamp(0.0, 1.0));
            commands.push(PaintCmd::SolidQuad {
                rect: PhysicalRect { x: phys.x, y: phys.y, w: phys.w, h: t },
                color: fcol,
            });
            commands.push(PaintCmd::SolidQuad {
                rect: PhysicalRect { x: phys.x, y: phys.y + phys.h - t, w: phys.w, h: t },
                color: fcol,
            });
            commands.push(PaintCmd::SolidQuad {
                rect: PhysicalRect { x: phys.x, y: phys.y, w: t, h: phys.h },
                color: fcol,
            });
            commands.push(PaintCmd::SolidQuad {
                rect: PhysicalRect { x: phys.x + phys.w - t, y: phys.y, w: t, h: phys.h },
                color: fcol,
            });
        }
    }

    if let Some((key, width, height, rgba)) = &nodes[idx].bg_image
        && phys.w > 0
        && phys.h > 0
    {
        commands.push(PaintCmd::RgbaImage {
            rect: phys,
            key: key.clone(),
            width: *width,
            height: *height,
            rgba: Arc::clone(rgba),
        });
    }

    if let Some(draw_fn) = &nodes[idx].bg_canvas {
        draw_fn(rect, scale, commands);
    }

    // Crisp physical hairline borders
    if let Some(bcol) = nodes[idx].borders.color {
        let b = nodes[idx].borders;
        if b.top > 0.0 {
            let t = snap_hairline_px(b.top, scale);
            commands.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: phys.x,
                    y: phys.y,
                    w: phys.w,
                    h: t,
                },
                color: bcol,
            });
        }
        if b.bottom > 0.0 {
            let t = snap_hairline_px(b.bottom, scale);
            commands.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: phys.x,
                    y: phys.y + phys.h - t,
                    w: phys.w,
                    h: t,
                },
                color: bcol,
            });
        }
        if b.left > 0.0 {
            let t = snap_hairline_px(b.left, scale);
            commands.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: phys.x,
                    y: phys.y,
                    w: t,
                    h: phys.h,
                },
                color: bcol,
            });
        }
        if b.right > 0.0 {
            let t = snap_hairline_px(b.right, scale);
            commands.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: phys.x + phys.w - t,
                    y: phys.y,
                    w: t,
                    h: phys.h,
                },
                color: bcol,
            });
        }
    }

    match &nodes[idx].kind {
        ElementKind::Container => {}
        ElementKind::Text { color, .. } => {
            if let Some(ctx) = tree.get_node_context_mut(taffy_id)
                && let Some(buffer) = ctx.shaped.take()
            {
                commands.push(PaintCmd::TextRun {
                    origin_x_px: phys.x as f32,
                    origin_y_px: phys.y as f32,
                    buffer,
                    color: *color,
                });
            }
        }
        ElementKind::SvgIcon { key, svg, color, .. } => {
            commands.push(PaintCmd::SvgIcon {
                rect: phys,
                key: key.clone(),
                svg,
                color: *color,
            });
        }
        ElementKind::RgbaImage {
            key,
            width,
            height,
            rgba,
        } => {
            commands.push(PaintCmd::RgbaImage {
                rect: phys,
                key: key.clone(),
                width: *width,
                height: *height,
                rgba: Arc::clone(rgba),
            });
        }
        ElementKind::Canvas(draw_fn) => {
            draw_fn(rect, scale, commands);
        }
    }

    // Layer 4: Subtle 1px mechanical key detent while held or during initial impact peak (~54ms).
    let detent_dy = if is_pressed || active_pulse.is_some_and(|p| p.progress < 0.30) {
        1.0
    } else {
        0.0
    };
    let child_list = nodes[idx].children.clone();
    for c_idx in child_list {
        emit_recursive(
            c_idx,
            rect.x,
            rect.y + detent_dy,
            active_clip,
            scale,
            interaction,
            tree,
            nodes,
            commands,
            hits,
        );
    }

    if nodes[idx].clip {
        commands.push(PaintCmd::PopClip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_with_spacer_and_hit_testing_works() {
        let mut engine = TextAndAtlasEngine::new();
        let root = row()
            .w(1000.0)
            .h(38.0)
            .px(12.0)
            .align_center()
            .children([
                row()
                    .w(40.0)
                    .h(24.0)
                    .bg(Rgba8::rgb(0x38, 0xbd, 0xf8))
                    .id(WidgetId::WorkspaceSlot(1)),
                spacer(),
                row()
                    .w(80.0)
                    .h(24.0)
                    .bg(Rgba8::rgb(0xff, 0xff, 0xff))
                    .id(WidgetId::ClockTrigger),
            ]);

        let scene = compute_scene(root, Some(1000.0), Some(38.0), 1.5, None, &mut engine);
        assert_eq!(scene.content_width, 1000.0);
        assert_eq!(scene.content_height, 38.0);
        assert_eq!(scene.hit_test(20.0, 19.0), Some(&WidgetId::WorkspaceSlot(1)));
        assert_eq!(scene.hit_test(950.0, 19.0), Some(&WidgetId::ClockTrigger));
        assert_eq!(scene.hit_test(500.0, 19.0), None);
    }
}
