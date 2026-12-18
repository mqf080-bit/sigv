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
use crate::kit::{push_offset_wireframe, push_opposite_corner_ticks, push_outline_1px};
use crate::tokens::V2Metrics;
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
    LauncherPin(usize),
    LauncherPinJump(usize),
    LauncherPinEditToggle,
    LauncherUnpin(usize),
    LauncherPinMove(usize, i8),
    LauncherTogglePin(usize),
    LauncherItem(usize),
    LauncherItemJump(usize),
    LauncherCalcCopy,
    DashboardDismiss,
    DashboardModule(u8),
    DashboardWorkspace(u8),
    DashboardToggle(u8),
    DashboardOpenCalendar,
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
    WidgetMediaTransport(u8),
    WidgetMediaSeek,
    LockCanvas,
    LockAuthSubmit,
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
    /// Optional full-bleed background canvas painted behind children (e.g. grain, faders, graticules).
    pub bg_canvas: Option<CanvasPaintFn>,
    /// Optional full-bleed foreground canvas painted above children & borders (e.g. corner micro-ticks).
    pub fg_canvas: Option<CanvasPaintFn>,
    /// Optional full-bleed RGBA8 background image painted behind children (e.g. album sleeve).
    pub bg_image: Option<(String, u32, u32, Arc<Vec<u8>>)>,
    pub borders: Borders,
    pub clip: bool,
    /// When `true`, records this element's laid-out logical rect in `ComputedScene::surface_regions`
    /// for exact per-island `ext_background_effect_v1` blur & click-through `wl_region` sync.
    pub surface_region: bool,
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
            fg_canvas: None,
            bg_image: None,
            borders: Borders::default(),
            clip: false,
            surface_region: false,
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

    pub fn max_w(mut self, px: f32) -> Self {
        self.style.max_size.width = length(px);
        self
    }

    pub fn max_h(mut self, px: f32) -> Self {
        self.style.max_size.height = length(px);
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

    pub fn margin_left(mut self, px: f32) -> Self {
        self.style.margin.left = length(px);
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

    pub fn pt(mut self, px: f32) -> Self {
        self.style.padding.top = length(px);
        self
    }

    pub fn pb(mut self, px: f32) -> Self {
        self.style.padding.bottom = length(px);
        self
    }

    pub fn pl(mut self, px: f32) -> Self {
        self.style.padding.left = length(px);
        self
    }

    pub fn pr(mut self, px: f32) -> Self {
        self.style.padding.right = length(px);
        self
    }

    pub fn gap(mut self, px: f32) -> Self {
        self.style.gap = Size::length(px);
        self
    }

    pub fn align_start(mut self) -> Self {
        self.style.align_items = Some(AlignItems::FlexStart);
        self
    }

    pub fn align_center(mut self) -> Self {
        self.style.align_items = Some(AlignItems::Center);
        self
    }

    pub fn align_end(mut self) -> Self {
        self.style.align_items = Some(AlignItems::FlexEnd);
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

    pub fn fg_canvas(mut self, draw_fn: CanvasPaintFn) -> Self {
        self.fg_canvas = Some(draw_fn);
        self
    }

    pub fn surface_region(mut self) -> Self {
        self.surface_region = true;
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

    /// Position this element absolutely within its parent container at `(left, top)` logical px.
    pub fn abs_pos(mut self, left: f32, top: f32) -> Self {
        self.style.position = Position::Absolute;
        self.style.inset = Rect {
            left: length(left),
            top: length(top),
            right: auto(),
            bottom: auto(),
        };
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
    text_lh(content, role, font_size, (font_size * 1.25).ceil(), color)
}

/// Crisp text leaf with explicit logical `line_height` (e.g. tight `0.90`-`0.96` hero display numerals).
pub fn text_lh(
    content: impl Into<String>,
    role: FontRole,
    font_size: f32,
    line_height: f32,
    color: Rgba8,
) -> Element {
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
        fg_canvas: None,
        bg_image: None,
        borders: Borders::default(),
        clip: false,
        surface_region: false,
        id: None,
        kind: ElementKind::Text {
            content: content.into(),
            role,
            font_size,
            line_height: line_height.max(1.0),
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
        fg_canvas: None,
        bg_image: None,
        borders: Borders::default(),
        clip: false,
        surface_region: false,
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
        fg_canvas: None,
        bg_image: None,
        borders: Borders::default(),
        clip: false,
        surface_region: false,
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
        fg_canvas: None,
        bg_image: None,
        borders: Borders::default(),
        clip: false,
        surface_region: false,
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
    /// Static 128x128 screen-space R8 mineral film grain overlay (`LANGUAGE_V2.md §3.2`).
    GrainQuad {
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

/// Output of a single layout pass: ready-to-render `PaintCmd` stream + `HitRegion` list +
/// explicit logical `surface_regions` for per-island Wayland blur & click-through input masks.
pub struct ComputedScene {
    pub content_width: f32,
    pub content_height: f32,
    pub commands: Vec<PaintCmd>,
    pub hits: Vec<HitRegion>,
    pub surface_regions: Vec<LogicalRect>,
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
    fg_canvas: Option<CanvasPaintFn>,
    bg_image: Option<(String, u32, u32, Arc<Vec<u8>>)>,
    borders: Borders,
    clip: bool,
    surface_region: bool,
    id: Option<WidgetId>,
    kind: ElementKind,
    taffy_id: NodeId,
    children: Vec<usize>,
}

/// Active `Concept 03 · Offset Wireframe Snap` state for a pressed/releasing widget (`LANGUAGE_V2.md §5`).
#[derive(Debug, Clone, Copy)]
pub struct Concept3Snap<'a> {
    pub widget: &'a WidgetId,
    /// Eased button face translation into the ghost wireframe socket `0.0..=1.0`
    /// (`80ms SIGV Expo` on press, `155ms SIGV Expo` return on release).
    pub snap_t: f32,
    /// Decaying interior micro-flash intensity `0.0..=1.0` (`140ms SIGV Expo Exit`).
    pub flash_t: f32,
    /// True while the pointer is actively held down on this widget.
    pub held: bool,
}

/// Live pointer hover and locked `Concept 03 · Offset Wireframe Snap` interaction state.
#[derive(Debug, Clone, Copy)]
pub struct SceneInteraction<'a> {
    pub hovered: Option<&'a WidgetId>,
    /// Eased ghost wireframe deployment `0.0..=1.0` for `hovered` (`155ms SIGV Expo Enter`).
    pub hover_t: f32,
    pub pressed: Option<&'a WidgetId>,
    pub snap: Option<Concept3Snap<'a>>,
    /// Active surface accent color (`sig-vivid` or per-track Album Chroma).
    pub accent: Rgba8,
    /// Primary ink (`--tx`) used for ghost wireframe inversion on Vivid solid buttons.
    pub text_primary: Rgba8,
    /// High-contrast ink (`--onv`) used for micro-flash on Vivid solid buttons.
    pub on_vivid: Rgba8,
    /// Active polarity (`true` = Dark `0.22` flash alpha, `false` = Light `0.16` flash alpha).
    pub dark: bool,
    /// When `true` (`motion_preset = "zero"`), disables displacement and reduces feedback to `1px` border lock.
    pub zero_motion: bool,
}

impl Default for SceneInteraction<'_> {
    fn default() -> Self {
        Self {
            hovered: None,
            hover_t: 1.0,
            pressed: None,
            snap: None,
            accent: Rgba8::rgba(255, 255, 255, 255),
            text_primary: Rgba8::rgb(0xf4, 0xf6, 0xfa),
            on_vivid: Rgba8::rgb(0x10, 0x14, 0x1c),
            dark: true,
            zero_motion: false,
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
    let mut surface_regions = Vec::new();

    let root_bounds = (root_layout.size.width, root_layout.size.height);

    emit_recursive(
        root_idx,
        0.0,
        0.0,
        None,
        root_bounds,
        scale,
        interaction,
        &mut tree,
        &mut nodes,
        &mut commands,
        &mut hits,
        &mut surface_regions,
    );

    ComputedScene {
        content_width: root_layout.size.width,
        content_height: root_layout.size.height,
        commands,
        hits,
        surface_regions,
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
        fg_canvas: el.fg_canvas,
        bg_image: el.bg_image,
        borders: el.borders,
        clip: el.clip,
        surface_region: el.surface_region,
        id: el.id,
        kind: el.kind,
        taffy_id,
        children: child_indices,
    });
    el_idx
}

/// Returns `true` when `wid` should animate with locked `Concept 03 · Offset Wireframe Snap`.
/// Non-button containers (sliders, module hover zones, full-width rows, tabs) opt out cleanly.
pub fn supports_concept3_snap(wid: &WidgetId) -> bool {
    match wid {
        WidgetId::ControlSlider(_)
        | WidgetId::MediaSeek
        | WidgetId::WidgetMediaSeek
        | WidgetId::WorkspaceRail
        | WidgetId::NotifyCard(_)
        | WidgetId::DashboardModule(_)
        | WidgetId::DashboardDismiss
        | WidgetId::LauncherTab(_)
        | WidgetId::LauncherItem(_)
        | WidgetId::LockCanvas => false,
        WidgetId::Custom(name)
            if name.starts_with("fader:")
                || name.starts_with("nav:")
                || name.starts_with("search:")
                || name.starts_with("scroll:") =>
        {
            false
        }
        _ => true,
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_recursive(
    idx: usize,
    parent_x: f32,
    parent_y: f32,
    parent_clip: Option<LogicalRect>,
    root_bounds: (f32, f32),
    scale: f32,
    interaction: SceneInteraction<'_>,
    tree: &mut TaffyTree<NodeCtx>,
    nodes: &mut [FlatNode],
    commands: &mut Vec<PaintCmd>,
    hits: &mut Vec<HitRegion>,
    surface_regions: &mut Vec<LogicalRect>,
) {
    let taffy_id = nodes[idx].taffy_id;
    let layout = tree.layout(taffy_id).copied().unwrap_or_default();
    let rect = LogicalRect::new(
        parent_x + layout.location.x,
        parent_y + layout.location.y,
        layout.size.width,
        layout.size.height,
    );
    let rest_phys = rect.snap_physical(scale);

    if nodes[idx].surface_region && rect.w > 0.5 && rect.h > 0.5 {
        surface_regions.push(rect);
    }

    let is_hovered = nodes[idx]
        .id
        .as_ref()
        .is_some_and(|wid| interaction.hovered.is_some_and(|h| h == wid));
    let supports_c3 = nodes[idx]
        .id
        .as_ref()
        .is_some_and(supports_concept3_snap);
    let is_pressed = supports_c3
        && nodes[idx]
            .id
            .as_ref()
            .is_some_and(|wid| interaction.pressed.is_some_and(|p| p == wid));
    let active_snap = if supports_c3 {
        nodes[idx]
            .id
            .as_ref()
            .and_then(|wid| interaction.snap.filter(|s| s.widget == wid))
    } else {
        None
    };

    // Hit-test always anchors on the resting rect so rapid click/release never shifts out from under the cursor.
    if let Some(wid) = nodes[idx].id.clone() {
        hits.push(HitRegion {
            id: wid,
            rect,
            clip: parent_clip,
        });
    }

    // Concept 03 · Offset Wireframe Snap (`LANGUAGE_V2.md §5`):
    // - Hover (155ms SIGV Expo): 1px ghost wireframe deploys behind face (+3px std / +2px <=28px)
    // - Press (80ms snap / 140ms micro-flash): solid face + children lock flush into wireframe socket
    // - Release (155ms SIGV Expo): face glides back to (0, 0) with zero overshoot
    let raw_offset = if interaction.zero_motion || !supports_c3 {
        0.0
    } else if rect.w <= 28.0 && rect.h <= 28.0 {
        V2Metrics::WIRE_OFFSET_COMPACT_PX
    } else {
        V2Metrics::WIRE_OFFSET_STD_PX
    };
    let room_right = (root_bounds.0 - (rect.x + rect.w)).max(0.0);
    let room_bottom = (root_bounds.1 - (rect.y + rect.h)).max(0.0);
    // Clamp offset inside viewport bounds so flush full-height bar triggers never clip off-swapchain.
    let offset_x = raw_offset.min(room_right);
    let offset_y = raw_offset.min(room_bottom);

    let snap_t = active_snap
        .map(|s| s.snap_t.clamp(0.0, 1.0))
        .unwrap_or(if is_pressed { 1.0 } else { 0.0 });
    let flash_t = active_snap.map_or(0.0, |s| s.flash_t.clamp(0.0, 1.0));
    let held = is_pressed || active_snap.is_some_and(|s| s.held);
    let hover_t = if supports_c3 && is_hovered {
        interaction.hover_t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let wire_t = hover_t.max(snap_t);

    // Vivid Primary Button auto-contrast rule (`LANGUAGE_V2.md §5`):
    // When solid bg is high-saturation vivid, invert wireframe to `--tx` and micro-flash to `--onv`.
    let base_bg = nodes[idx].bg;
    let already_vivid = base_bg.is_some_and(|c| {
        let max_c = c.r.max(c.g).max(c.b);
        let min_c = c.r.min(c.g).min(c.b);
        c.a > 200 && max_c.saturating_sub(min_c) > 55
    });
    let wire_base = if already_vivid {
        interaction.text_primary
    } else {
        interaction.accent
    };

    // Step 1: Deploy 1px ghost wireframe + 5x5px opposite-corner ticks BEHIND the button face.
    if supports_c3
        && !interaction.zero_motion
        && wire_t > 0.01
        && (offset_x >= 1.0 || offset_y >= 1.0)
        && rest_phys.w >= 4
        && rest_phys.h >= 4
    {
        let wdx = offset_x * wire_t;
        let wdy = offset_y * wire_t;
        push_offset_wireframe(
            commands,
            rest_phys,
            scale,
            wdx,
            wdy,
            wire_base.with_alpha_f32(0.92 * wire_t),
        );
        let shifted_wire = PhysicalRect {
            x: rest_phys.x + (wdx * scale).round() as i32,
            y: rest_phys.y + (wdy * scale).round() as i32,
            w: rest_phys.w,
            h: rest_phys.h,
        };
        push_opposite_corner_ticks(
            commands,
            shifted_wire,
            scale,
            5.0,
            wire_base.with_alpha_f32(0.76 * wire_t),
        );
    }

    // Step 2: Mechanically translate button face & children into the wireframe socket on press.
    let face_dx = if interaction.zero_motion {
        0.0
    } else {
        offset_x * snap_t
    };
    let face_dy = if interaction.zero_motion {
        0.0
    } else {
        offset_y * snap_t
    };
    let face_rect = LogicalRect::new(rect.x + face_dx, rect.y + face_dy, rect.w, rect.h);
    let phys = face_rect.snap_physical(scale);

    let active_clip = if nodes[idx].clip {
        let next = match parent_clip {
            Some(pc) => intersect_logical(pc, face_rect),
            None => face_rect,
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
        draw_fn(face_rect, scale, commands);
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

    // Press border lock in `--v` (or `--tx` on Vivid buttons); also handles ZeroMotion feedback.
    if supports_c3 && (held || snap_t > 0.12) && phys.w >= 4 && phys.h >= 4 {
        let lock_alpha = if held { 0.92 } else { (snap_t * 0.92).clamp(0.0, 0.92) };
        push_outline_1px(commands, phys, scale, wire_base.with_alpha_f32(lock_alpha));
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
            draw_fn(face_rect, scale, commands);
        }
    }

    let child_list = nodes[idx].children.clone();
    for c_idx in child_list {
        emit_recursive(
            c_idx,
            face_rect.x,
            face_rect.y,
            active_clip,
            root_bounds,
            scale,
            interaction,
            tree,
            nodes,
            commands,
            hits,
            surface_regions,
        );
    }

    if let Some(draw_fn) = &nodes[idx].fg_canvas {
        draw_fn(face_rect, scale, commands);
    }

    // Step 3: Crisp interior press micro-flash quad decaying over 140ms SIGV Expo Exit.
    if supports_c3 && !interaction.zero_motion && flash_t > 0.01 && phys.w > 0 && phys.h > 0 {
        let flash_col = if already_vivid {
            interaction.on_vivid.with_alpha_f32(0.28 * flash_t)
        } else {
            let peak = if interaction.dark { 0.22 } else { 0.16 };
            interaction.accent.with_alpha_f32(peak * flash_t)
        };
        commands.push(PaintCmd::SolidQuad {
            rect: phys,
            color: flash_col,
        });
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

    #[test]
    fn single_line_labels_never_wrap_spuriously_at_fractional_scales() {
        let mut engine = TextAndAtlasEngine::new();
        for scale in [1.0_f32, 1.1, 1.2, 1.25, 1.3, 1.4, 1.5, 1.75, 2.0] {
            let root = row()
                .w(1200.0)
                .h(24.0)
                .align_center()
                .children([
                    row().align_center().gap(9.0).shrink(0.0).children([
                        square(4.0, Rgba8::rgb(255, 128, 0)),
                        text(
                            "SIGV // DASHBOARD",
                            FontRole::Mono,
                            10.0,
                            Rgba8::rgb(220, 224, 232),
                        )
                        .shrink(0.0),
                    ]),
                    spacer(),
                    text("ESC CLOSE", FontRole::Mono, 9.5, Rgba8::rgb(220, 224, 232)).shrink(0.0),
                ]);
            let scene = compute_scene(root, Some(1200.0), Some(24.0), scale, None, &mut engine);
            let mut text_runs = 0;
            for cmd in &scene.commands {
                if let PaintCmd::TextRun { buffer, .. } = cmd {
                    text_runs += 1;
                    assert_eq!(
                        buffer.layout_runs().count(),
                        1,
                        "spurious wrap detected at fractional scale {scale}"
                    );
                }
            }
            assert_eq!(text_runs, 2);
        }
    }
}
