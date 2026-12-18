//! Wayland multi-surface `zwlr_layer_shell_v1` + `ext_background_effect_v1` +
//! `wp_fractional_scale_v1` + `wp_viewporter` + `zwp_text_input_v3` (Fcitx5 IME) +
//! zero-GPU `wl_shm` `Layer::Background` wallpaper host.
//!
//! Runs on `calloop` with strict Zero-Idle frame gating and lazy overlay VRAM lifecycles.

use std::collections::BTreeMap;
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use calloop::channel::{Channel, Event as ChannelEvent};
use calloop::timer::{TimeoutAction, Timer};
use calloop::{EventLoop, LoopHandle, LoopSignal, RegistrationToken};
use calloop_wayland_source::WaylandSource;
use sigv_config::{BarEdge, BarForm};
use smithay_client_toolkit::compositor::{
    CompositorHandler, CompositorState, FrameCallbackData, Region,
};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
pub use smithay_client_toolkit::seat::keyboard::Keysym;
use smithay_client_toolkit::seat::keyboard::{
    KeyEvent, KeyboardHandler, Keymap, Modifiers, RawModifiers,
};
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind, PointerHandler};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::session_lock::{
    SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface,
    SessionLockSurfaceConfigure,
};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
    LayerSurfaceConfigure,
};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{delegate_registry, registry_handlers};
use thiserror::Error;
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1,
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::ZwpTextInputManagerV3,
    zwp_text_input_v3::{self, ContentHint, ContentPurpose, ZwpTextInputV3},
};
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};
use wayland_protocols_wlr::gamma_control::v1::client::{
    zwlr_gamma_control_manager_v1::ZwlrGammaControlManagerV1,
    zwlr_gamma_control_v1::{self as gamma_control, ZwlrGammaControlV1},
};

use crate::atlas::TextAndAtlasEngine;
use crate::gpu::{FrameTransform, GpuContext, GpuError, GpuSurface};
use crate::layout::{
    ComputedScene, Concept3Snap, Element, SceneInteraction, WidgetId, compute_scene_interactive,
    supports_concept3_snap,
};
use crate::session_lock::{ActiveSessionLock, LockSurfaceEntry};
use crate::text_input::{PendingImeUpdate, PreeditState};
use crate::tokens::V2Metrics;
use crate::{LogicalRect, PhysicalRect, SurfaceId};
use sigv_chroma::Rgba8;
use sigv_motion::CubicBezier;

/// Pre-rasterized `Xrgb8888` wallpaper buffer prepared off the main Wayland thread.
#[derive(Clone)]
pub struct ReadyWallpaper {
    pub path: PathBuf,
    pub phys_w: u32,
    pub phys_h: u32,
    pub xrgb8888: Arc<Vec<u8>>,
    /// Optional soft copy for Niri's overview backdrop.
    pub blurred_xrgb8888: Option<Arc<Vec<u8>>>,
    /// Blur strength used for `blurred_xrgb8888`, so sigma changes invalidate the surface.
    pub blur_sigma: Option<f32>,
}

/// Shared atomic counters exposing honest GPU submission & wakeup counts to `sigv metrics`.
#[derive(Debug, Default)]
pub struct RenderTelemetry {
    pub frames_submitted: AtomicU64,
    pub wakeups: AtomicU64,
}

impl RenderTelemetry {
    pub fn record_frame(&self) {
        self.frames_submitted.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_wakeup(&self) {
        self.wakeups.fetch_add(1, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> (u64, u64) {
        (
            self.frames_submitted.load(Ordering::Relaxed),
            self.wakeups.load(Ordering::Relaxed),
        )
    }
}

/// Signal sent from background threads (IPC, D-Bus, inotify, Niri EventStream) to wake the UI loop.
#[derive(Debug, Clone, Copy)]
pub enum WakeSignal {
    Redraw,
    Shutdown,
    /// Fade every output to `temperature` Kelvin over `fade_ms` with the SIGV ease-in-out curve.
    NightLight { temperature: u16, fade_ms: u32 },
}

/// Active detached floating `sigv-bar` geometry, form, and blur material configuration (`SURFACES_V2.md §1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarGeometry {
    pub edge: BarEdge,
    pub form: BarForm,
    pub height_px: u32,
    pub left_width_px: u32,
    /// Outer floating margins `(top, right, bottom, left)` in logical pixels.
    pub margin: (i32, i32, i32, i32),
    pub blur_enabled: bool,
}

impl BarGeometry {
    /// Compute canonical SIGV v2.0 floating outer margins for `edge` (`10px` anchored / `14px` lateral).
    pub const fn floating_margin(edge: BarEdge) -> (i32, i32, i32, i32) {
        match edge {
            BarEdge::Bottom => (0, V2Metrics::BAR_MARGIN_H_PX, V2Metrics::BAR_MARGIN_V_PX, V2Metrics::BAR_MARGIN_H_PX),
            BarEdge::Top => (V2Metrics::BAR_MARGIN_V_PX, V2Metrics::BAR_MARGIN_H_PX, 0, V2Metrics::BAR_MARGIN_H_PX),
            BarEdge::Left => (V2Metrics::BAR_MARGIN_H_PX, 0, V2Metrics::BAR_MARGIN_H_PX, V2Metrics::BAR_MARGIN_V_PX),
        }
    }
}

/// Layer depth for lazy transient & desktop widget surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayLayer {
    Background,
    Bottom,
    Top,
    Overlay,
}

/// Anchor presets for transient layer surfaces (`sigv-osd`, `sigv-notify`, `sigv-launcher`, `sigv-dashboard`, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayAnchor {
    BottomCenter,
    BottomRight,
    BottomLeft,
    TopCenter,
    TopRight,
    TopLeft,
    LeftCenter,
    Center,
    FullScreen,
}

impl OverlayAnchor {
    fn to_wlr(self) -> Anchor {
        match self {
            Self::BottomCenter => Anchor::BOTTOM,
            Self::BottomRight => Anchor::BOTTOM | Anchor::RIGHT,
            Self::BottomLeft => Anchor::BOTTOM | Anchor::LEFT,
            Self::TopCenter => Anchor::TOP,
            Self::TopRight => Anchor::TOP | Anchor::RIGHT,
            Self::TopLeft => Anchor::TOP | Anchor::LEFT,
            Self::LeftCenter => Anchor::LEFT,
            Self::Center => Anchor::empty(),
            Self::FullScreen => Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
        }
    }
}

/// Direction from which a 90-degree GPU Scissor curtain wipes open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurtainEdge {
    None,
    Bottom,
    Top,
    Left,
    Right,
}

/// Logical-pixel animation transform applied per-frame without resizing the Wayland swapchain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LogicalMotionTransform {
    pub offset_x: f32,
    pub offset_y: f32,
    pub curtain_edge: CurtainEdge,
    pub clip_open: f32,
    pub opacity: f32,
}

impl Default for LogicalMotionTransform {
    fn default() -> Self {
        Self {
            offset_x: 0.0,
            offset_y: 0.0,
            curtain_edge: CurtainEdge::None,
            clip_open: 1.0,
            opacity: 1.0,
        }
    }
}

impl LogicalMotionTransform {
    /// Compute the active logical-pixel curtain rectangle `(x, y, w, h)` for Wayland blur clipping.
    /// Returns `None` when the curtain is fully open (`clip_open >= 0.999` or `CurtainEdge::None`).
    fn logical_curtain_rect(self, lw: i32, lh: i32) -> Option<(i32, i32, i32, i32)> {
        let p = self.clip_open.clamp(0.0, 1.0);
        if p >= 0.999 || self.curtain_edge == CurtainEdge::None {
            return None;
        }
        let open_h = ((lh as f32) * p).round() as i32;
        let open_w = ((lw as f32) * p).round() as i32;
        Some(match self.curtain_edge {
            CurtainEdge::Bottom => (0, (lh - open_h).max(0), lw, open_h),
            CurtainEdge::Top => (0, 0, lw, open_h),
            CurtainEdge::Left => (0, 0, open_w, lh),
            CurtainEdge::Right => ((lw - open_w).max(0), 0, open_w, lh),
            CurtainEdge::None => (0, 0, lw, lh),
        })
    }

    fn to_frame_transform(self, phys_w: u32, phys_h: u32, scale: f32) -> FrameTransform {
        let p = self.clip_open.clamp(0.0, 1.0);
        let pw = phys_w as i32;
        let ph = phys_h as i32;
        let curtain_clip = if p >= 0.999 || self.curtain_edge == CurtainEdge::None {
            None
        } else {
            let open_h = ((ph as f32) * p).round() as i32;
            let open_w = ((pw as f32) * p).round() as i32;
            Some(match self.curtain_edge {
                CurtainEdge::Bottom => PhysicalRect {
                    x: 0,
                    y: (ph - open_h).max(0),
                    w: pw,
                    h: open_h,
                },
                CurtainEdge::Top => PhysicalRect {
                    x: 0,
                    y: 0,
                    w: pw,
                    h: open_h,
                },
                CurtainEdge::Left => PhysicalRect {
                    x: 0,
                    y: 0,
                    w: open_w,
                    h: ph,
                },
                CurtainEdge::Right => PhysicalRect {
                    x: (pw - open_w).max(0),
                    y: 0,
                    w: open_w,
                    h: ph,
                },
                CurtainEdge::None => PhysicalRect {
                    x: 0,
                    y: 0,
                    w: pw,
                    h: ph,
                },
            })
        };

        FrameTransform {
            offset_x_px: (self.offset_x * scale).round(),
            offset_y_px: (self.offset_y * scale).round(),
            curtain_clip,
            opacity: self.opacity,
        }
    }
}

/// Desired placement & lifecycle specification for a lazy transient overlay surface.
#[derive(Debug, Clone, PartialEq)]
pub struct OverlaySpec {
    pub id: SurfaceId,
    pub layer: OverlayLayer,
    pub anchor: OverlayAnchor,
    /// Margins `(top, right, bottom, left)` in logical pixels.
    pub margin: (i32, i32, i32, i32),
    pub width: u32,
    pub height: u32,
    pub keyboard_exclusive: bool,
    pub blur_enabled: bool,
    /// Optional explicit logical blur rects `(x, y, w, h)`. When empty, blurs the full surface.
    pub blur_rects: Vec<(i32, i32, i32, i32)>,
    /// Optional explicit logical pointer input rects `(x, y, w, h)` for click-through padding.
    pub input_rects: Vec<(i32, i32, i32, i32)>,
    pub animating: bool,
    /// When `false`, pure transform/curtain animation frames reuse the cached `ComputedScene`
    /// without re-running `taffy` layout or `cosmic-text` shaping.
    pub relayout_while_animating: bool,
    pub transform: LogicalMotionTransform,
    /// Logical `(x, y, w, h)` caret rectangle for `zwp_text_input_v3::set_cursor_rectangle`.
    pub ime_cursor_rect: Option<(i32, i32, i32, i32)>,
}

/// Normalized pointer interaction routed from Wayland into `ShellApp`.
#[derive(Debug, Clone)]
pub enum ShellInteraction {
    Click {
        surface: SurfaceId,
        widget: WidgetId,
    },
    /// Right mouse button (`BTN_RIGHT`, `0x111`) press on a widget.
    SecondaryClick {
        surface: SurfaceId,
        widget: WidgetId,
    },
    /// Middle mouse button (`BTN_MIDDLE`, `0x112`) press on a widget.
    MiddleClick {
        surface: SurfaceId,
        widget: WidgetId,
    },
    /// Sustained primary press (`>= 420ms` without dragging) on a control tile or meter fader.
    LongPress {
        surface: SurfaceId,
        widget: WidgetId,
    },
    Drag {
        surface: SurfaceId,
        widget: WidgetId,
        fraction_x: f32,
    },
    Hover {
        surface: SurfaceId,
        widget: Option<WidgetId>,
    },
    Scroll {
        surface: SurfaceId,
        target: Option<WidgetId>,
        delta_y: f64,
    },
}

/// Normalized keyboard event routed from `wl_keyboard` (`xkbcommon`) into `ShellApp`.
#[derive(Debug, Clone)]
pub struct ShellKeyEvent {
    pub keysym: Keysym,
    pub utf8: Option<String>,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// Application state trait consumed by `WaylandShellHost`.
pub trait ShellApp {
    fn bar_geometry(&self) -> BarGeometry;
    fn bar_is_animating(&self) -> bool;
    /// Return `Some(path)` when SIGV should manage a built-in `Layer::Background` surface.
    fn builtin_wallpaper_path(&self) -> Option<PathBuf>;
    /// Return `Some(path)` when SIGV should manage the blurred `sigv-backdrop` background
    /// surface. This only takes effect when the Niri config places that namespace in the
    /// overview backdrop; otherwise it is left unmapped.
    fn builtin_backdrop_path(&self) -> Option<PathBuf> {
        None
    }
    /// Notify application of all active physical wallpaper viewport dimensions across outputs.
    fn on_wallpaper_viewports(&mut self, sizes: &[(u32, u32)]);
    /// Notify application of the active output's logical viewport dimensions `(w, h)`.
    fn on_output_logical_size(&mut self, _logical_w: u32, _logical_h: u32) {}
    /// Notify application of the primary output's logical viewport dimensions `(w, h)` (for desktop widgets).
    fn on_primary_output_logical_size(&mut self, logical_w: u32, logical_h: u32) {
        self.on_output_logical_size(logical_w, logical_h);
    }
    /// Optional preferred primary output name (e.g. from Niri `focus-at-startup`).
    fn primary_output_name(&self) -> Option<String> {
        None
    }
    /// Called when Wayland outputs change (hotplug or Niri `load-config-file`) so the app can
    /// re-read Niri KDL output flags (e.g. `focus-at-startup`) without polling.
    fn on_outputs_changed(&mut self) {}
    /// Record which bar output originated the upcoming pointer/scroll interaction.
    fn set_active_bar_output(&mut self, _output_name: Option<&str>) {}
    /// Notify application when a surface's Wayland fractional scale factor changes (e.g. 1.0 -> 1.2 / 1.25).
    fn on_surface_scale(&mut self, _surface: &SurfaceId, _scale: f32) {}
    fn ready_wallpaper_for(&self, phys_w: u32, phys_h: u32) -> Option<ReadyWallpaper>;
    fn build_bar(
        &self,
        output_name: Option<&str>,
        logical_w: f32,
        logical_h: f32,
        scale: f32,
    ) -> Element;

    /// Advance animation clocks & expire completed exit animations or auto-dismiss timers.
    /// Returns `true` if any surface needs a redraw or lifecycle update.
    fn tick(&mut self, now: Instant) -> bool;
    /// Return desired active transient overlays (omitting an ID destroys its GPU surface!).
    fn desired_overlays(&self, now: Instant) -> Vec<OverlaySpec>;
    /// Build the declarative UI tree for a mapped transient overlay surface.
    fn build_overlay(
        &self,
        id: &SurfaceId,
        logical_w: f32,
        logical_h: f32,
        now: Instant,
    ) -> Option<Element>;
    /// Optional milliseconds until next scheduled one-shot timer (OSD/Notify auto-dismiss).
    fn next_deadline_ms(&self, now: Instant) -> Option<u64>;
    /// Overlays that must repaint after `tick` even when resting on `Layer::Bottom`
    /// (e.g. the live agenda telemetry footer). Sleeps again as soon as it returns empty.
    fn take_dirty_overlays(&mut self) -> Vec<SurfaceId> {
        Vec::new()
    }

    fn on_interaction(&mut self, event: ShellInteraction) -> bool;
    fn on_key(&mut self, surface: &SurfaceId, event: ShellKeyEvent) -> bool;
    fn on_ime_done(&mut self, pending: PendingImeUpdate) -> bool;
    fn on_tick_or_wake(&mut self) -> bool;
    fn secs_until_next_clock_tick(&self) -> u64;
    /// Monotonic epoch bumped whenever global theme/config/widget-style changes, allowing
    /// resting occluded `Layer::Bottom` widgets to stay completely asleep across unrelated wakeups.
    fn theme_epoch(&self) -> u64 {
        0
    }

    /// Return `true` while `sigv-lock` should hold an active `ext-session-lock-v1` session.
    fn lock_requested(&self) -> bool {
        false
    }
    /// Return `true` while an active `ext-session-lock-v1` surface needs frame callbacks.
    fn lock_is_animating(&self, _now: Instant) -> bool {
        false
    }
    /// Build the declarative UI tree for a per-output `ext-session-lock-v1` surface.
    fn build_lock_surface(
        &self,
        _is_primary: bool,
        _logical_w: f32,
        _logical_h: f32,
        _now: Instant,
    ) -> Option<Element> {
        None
    }
    /// Notify application of compositor `ext-session-lock-v1` `locked` / `finished` transitions.
    fn on_session_lock_status(&mut self, _locked: bool, _finished: bool) {}
    /// Notify application once `ext-session-lock-v1` has both received `locked` ack and committed
    /// at least one primary lock frame (safe point to release a logind `sleep` delay inhibitor).
    fn on_lock_frame_committed(&mut self) {}
    /// Notify application when the compositor does not advertise `ext_session_lock_manager_v1`.
    fn on_session_lock_unavailable(&mut self) {}
    /// Return the active accent color (`sig-vivid` or Album Chroma) for button feedback.
    fn press_accent_color(&self, _surface: &SurfaceId) -> Rgba8 {
        Rgba8::rgba(255, 255, 255, 255)
    }
    /// Return `(accent, text_primary, on_vivid, is_dark)` for Concept 03 contrast inversion.
    fn interaction_colors(&self, surface: &SurfaceId) -> (Rgba8, Rgba8, Rgba8, bool) {
        (
            self.press_accent_color(surface),
            Rgba8::rgb(0xf4, 0xf6, 0xfa),
            Rgba8::rgb(0x10, 0x14, 0x1c),
            true,
        )
    }
    /// Scaled click duration in ms (`0.0` when `ZeroMotion` is active).
    fn press_pulse_duration_ms(&self) -> f32 {
        180.0
    }
    /// Normalized timing multiplier for Concept 03 (`0.0` when `ZeroMotion`, `1.0` default).
    fn interaction_motion_scale(&self) -> f32 {
        let dur = self.press_pulse_duration_ms();
        if dur <= 1.0 { 0.0 } else { dur / 180.0 }
    }
    fn should_exit(&self) -> bool;
}

#[derive(Debug, Error)]
pub enum WaylandError {
    #[error("failed to connect to Wayland compositor: {0}")]
    Connect(String),
    #[error("required Wayland global missing: {0}")]
    MissingGlobal(&'static str),
    #[error("GPU initialization failed: {0}")]
    Gpu(#[from] GpuError),
    #[error("calloop runtime error: {0}")]
    EventLoop(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ScaleTarget {
    Bar(u32),
    Wallpaper(u32),
    Backdrop(u32),
    Overlay(SurfaceId),
    Lock(u32),
}

/// Per-output floating `sigv-bar` layer surface.
struct BarSurface {
    output_name: Option<String>,
    gpu_surface: Option<GpuSurface>,
    layer: LayerSurface,
    bg_effect: Option<ExtBackgroundEffectSurfaceV1>,
    viewport: Option<WpViewport>,
    _frac_scale: Option<WpFractionalScaleV1>,
    logical_w: u32,
    logical_h: u32,
    scale: f32,
    configured: bool,
    dirty: bool,
    frame_callback_pending: bool,
    scene: Option<ComputedScene>,
    c3: Concept3Tracker,
    last_applied_blur: Option<Vec<(i32, i32, i32, i32)>>,
    last_applied_input: Option<Vec<(i32, i32, i32, i32)>>,
}

impl Drop for BarSurface {
    fn drop(&mut self) {
        // Strictly drop wgpu swapchain before Wayland LayerSurface to prevent use-after-free.
        self.gpu_surface.take();
        if let Some(effect) = self.bg_effect.take() {
            effect.destroy();
        }
        if let Some(vp) = self.viewport.take() {
            vp.destroy();
        }
    }
}

/// Static zero-GPU `Layer::Background` wallpaper surface backed by a single `wl_shm` buffer.
struct WallpaperSurface {
    layer: LayerSurface,
    viewport: Option<WpViewport>,
    _frac_scale: Option<WpFractionalScaleV1>,
    pool: Option<SlotPool>,
    logical_w: u32,
    logical_h: u32,
    scale: f32,
    configured: bool,
    rendered_path: Option<PathBuf>,
    rendered_phys: (u32, u32),
    rendered_logical: (u32, u32),
    rendered_sigma: Option<f32>,
}

impl Drop for WallpaperSurface {
    fn drop(&mut self) {
        if let Some(vp) = self.viewport.take() {
            vp.destroy();
        }
    }
}

/// Copy image bytes into a SlotPool canvas, tolerating the 64-byte slot padding.
fn copy_wallpaper_pixels(canvas: &mut [u8], bytes: &[u8]) -> bool {
    if bytes.len() > canvas.len() {
        return false;
    }
    canvas[..bytes.len()].copy_from_slice(bytes);
    true
}

impl WallpaperSurface {
    /// Commit the sharp or blurred wallpaper copy for this surface.
    ///
    /// Returns `Some((phys_w, phys_h))` when the app should (re)rasterize for the current
    /// viewport (missing/stale bytes); returns `None` when the surface is up to date.
    fn commit(
        &mut self,
        ready: Option<ReadyWallpaper>,
        blurred: bool,
        shm: &Shm,
        conn: &Connection,
    ) -> Option<(u32, u32)> {
        if !self.configured || self.logical_w == 0 || self.logical_h == 0 {
            return None;
        }

        let phys_w = ((self.logical_w as f32) * self.scale).round().max(1.0) as u32;
        let phys_h = ((self.logical_h as f32) * self.scale).round().max(1.0) as u32;
        let cur_logical = (self.logical_w, self.logical_h);

        let dims_match = ready
            .as_ref()
            .is_some_and(|r| r.phys_w == phys_w && r.phys_h == phys_h);
        let bytes = ready.as_ref().and_then(|r| {
            if blurred {
                r.blurred_xrgb8888.clone()
            } else {
                Some(r.xrgb8888.clone())
            }
        });
        let sigma = if blurred {
            ready.as_ref().and_then(|r| r.blur_sigma)
        } else {
            None
        };

        if !dims_match {
            self.adjust_viewport(cur_logical, conn);
            return Some((phys_w, phys_h));
        }

        let ready = ready?;
        let Some(bytes) = bytes else {
            self.adjust_viewport(cur_logical, conn);
            return None;
        };

        if self.rendered_path.as_ref() == Some(&ready.path)
            && self.rendered_phys == (ready.phys_w, ready.phys_h)
            && self.rendered_sigma == sigma
        {
            if self.rendered_logical != cur_logical {
                self.adjust_viewport(cur_logical, conn);
                self.rendered_logical = cur_logical;
            }
            return None;
        }

        let stride = (ready.phys_w * 4) as i32;
        let byte_len = bytes.len();
        let mut pool = match SlotPool::new(byte_len, shm) {
            Ok(p) => p,
            Err(err) => {
                eprintln!("[sigv-render] wallpaper shm pool error: {err}");
                return None;
            }
        };
        let Ok((buffer, canvas)) = pool.create_buffer(
            ready.phys_w as i32,
            ready.phys_h as i32,
            stride,
            wl_shm::Format::Xrgb8888,
        ) else {
            return None;
        };
        // SlotPool aligns the slot up to 64 bytes, so the writable canvas can be
        // slightly larger than the image. Copy only the image prefix; fractional
        // scales can produce odd strides (e.g. 1921x1080) where the padding is real.
        if !copy_wallpaper_pixels(canvas, &bytes) {
            eprintln!(
                "[sigv-render] wallpaper canvas too small: image={} canvas={}",
                bytes.len(),
                canvas.len()
            );
            return None;
        }

        if let Some(vp) = &self.viewport {
            vp.set_destination(self.logical_w as i32, self.logical_h as i32);
        } else {
            self.layer
                .wl_surface()
                .set_buffer_scale(self.scale.round().max(1.0) as i32);
        }

        let _ = buffer.attach_to(self.layer.wl_surface());
        self.layer
            .wl_surface()
            .damage_buffer(0, 0, ready.phys_w as i32, ready.phys_h as i32);
        self.layer.commit();

        self.pool = Some(pool);
        self.rendered_path = Some(ready.path.clone());
        self.rendered_phys = (ready.phys_w, ready.phys_h);
        self.rendered_logical = cur_logical;
        self.rendered_sigma = sigma;
        let _ = conn.flush();
        None
    }

    /// Keep an already-committed buffer glitch-free during a fractional-scale transition.
    fn adjust_viewport(&mut self, cur_logical: (u32, u32), conn: &Connection) {
        if self.rendered_phys.0 == 0
            || self.rendered_phys.1 == 0
            || self.rendered_logical == cur_logical
        {
            return;
        }
        if let Some(vp) = &self.viewport {
            vp.set_destination(self.logical_w as i32, self.logical_h as i32);
        } else {
            self.layer
                .wl_surface()
                .set_buffer_scale(self.scale.round().max(1.0) as i32);
        }
        self.layer.wl_surface().damage_buffer(
            0,
            0,
            self.rendered_phys.0 as i32,
            self.rendered_phys.1 as i32,
        );
        self.layer.commit();
        self.rendered_logical = cur_logical;
        let _ = conn.flush();
    }
}

/// Lazily created transient GPU layer surface (`sigv-osd`, `sigv-notify`, `sigv-launcher`, ...).
struct OverlaySurface {
    gpu_surface: Option<GpuSurface>,
    layer: LayerSurface,
    bg_effect: Option<ExtBackgroundEffectSurfaceV1>,
    viewport: Option<WpViewport>,
    _frac_scale: Option<WpFractionalScaleV1>,
    spec: OverlaySpec,
    logical_w: u32,
    logical_h: u32,
    scale: f32,
    configured: bool,
    layout_dirty: bool,
    paint_dirty: bool,
    frame_callback_pending: bool,
    last_scene: Option<ComputedScene>,
    c3: Concept3Tracker,
    last_ime_rect: Option<(i32, i32, i32, i32)>,
    last_applied_blur: Option<Vec<(i32, i32, i32, i32)>>,
    last_applied_input: Option<Vec<(i32, i32, i32, i32)>>,
    last_theme_epoch: u64,
}

impl Drop for OverlaySurface {
    fn drop(&mut self) {
        // Strictly drop wgpu swapchain before Wayland LayerSurface to prevent use-after-free.
        self.gpu_surface.take();
        if let Some(effect) = self.bg_effect.take() {
            effect.destroy();
        }
        if let Some(vp) = self.viewport.take() {
            vp.destroy();
        }
    }
}

struct HostState {
    // Drop GPU surfaces and wgpu context strictly BEFORE Wayland surfaces & Connection!
    active_lock: Option<ActiveSessionLock>,
    overlays: BTreeMap<SurfaceId, OverlaySurface>,
    bars: BTreeMap<u32, BarSurface>,
    gpu_ctx: GpuContext,

    wallpaper_surfaces: BTreeMap<u32, WallpaperSurface>,
    desired_wallpaper: Option<PathBuf>,
    backdrop_surfaces: BTreeMap<u32, WallpaperSurface>,
    desired_backdrop: Option<PathBuf>,
    last_reported_wall_sizes: Vec<(u32, u32)>,
    text_engine: TextAndAtlasEngine,

    // Wayland extensions
    bg_effect_manager: Option<ExtBackgroundEffectManagerV1>,
    frac_scale_manager: Option<WpFractionalScaleManagerV1>,
    viewporter: Option<WpViewporter>,
    text_input_manager: Option<ZwpTextInputManagerV3>,
    text_input: Option<ZwpTextInputV3>,
    ime_focused: bool,
    ime_pending: PendingImeUpdate,

    registry_state: RegistryState,
    compositor_state: CompositorState,
    layer_shell: LayerShell,
    session_lock_state: SessionLockState,
    shm: Shm,
    output_state: OutputState,
    seat_state: SeatState,
    pointer: Option<wl_pointer::WlPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    modifiers: Modifiers,
    focused_keyboard_surface: Option<SurfaceId>,
    qh: QueueHandle<Self>,
    loop_handle: LoopHandle<'static, Self>,
    loop_signal: LoopSignal,
    deadline_token: Option<RegistrationToken>,

    // Bar & multi-output state
    bar_geom: BarGeometry,
    default_scale: f32,
    dirty: bool,
    overlays_dirty: bool,
    lock_dirty: bool,
    overlay_target_output: Option<u32>,
    active_primary_output_id: Option<u32>,
    telemetry: Arc<RenderTelemetry>,
    pointer_pos: (f32, f32),
    active_drag: Option<(SurfaceId, WidgetId, LogicalRect)>,
    pending_long_press: Option<PendingLongPress>,
    next_long_press_id: u64,
    lock_c3: Concept3Tracker,
    app: Box<dyn ShellApp>,

    // Night Light: `zwlr_gamma_control_v1` output ramps + ease-in-out fade clock.
    gamma_manager: Option<ZwlrGammaControlManagerV1>,
    gamma_outputs: BTreeMap<u32, GammaOutput>,
    gamma_kelvin: f64,
    gamma_from: f64,
    gamma_to: f64,
    gamma_started: Instant,
    gamma_duration_ms: f32,
    gamma_step_ms: u64,
    gamma_timer: Option<RegistrationToken>,
    gamma_warned: bool,
    gamma_touched: bool,

    // Keep Wayland Connection last so wl_display outlives every Vulkan & Wayland proxy.
    conn: Connection,
}

struct GammaOutput {
    control: ZwlrGammaControlV1,
    ramp_size: u32,
    /// Keep the last sent table fd alive until the compositor consumed it.
    table: Option<std::fs::File>,
}

impl Drop for HostState {
    fn drop(&mut self) {
        for (_, out) in std::mem::take(&mut self.gamma_outputs) {
            out.control.destroy();
        }
        if let Some(lock) = self.active_lock.take() {
            lock.unlock_and_teardown();
        }
        self.overlays.clear();
        self.bars.clear();
        self.wallpaper_surfaces.clear();
        self.backdrop_surfaces.clear();
        if let Some(ti) = self.text_input.take() {
            ti.destroy();
        }
    }
}

const LONG_PRESS_MS: u64 = 420;
const LONG_PRESS_DRAG_PX: f32 = 4.0;

struct PendingLongPress {
    id: u64,
    token: Option<RegistrationToken>,
    surface: SurfaceId,
    widget: WidgetId,
    rect: LogicalRect,
    press_pos: (f32, f32),
    is_slider: bool,
}

fn supports_long_press(widget: &WidgetId) -> bool {
    matches!(widget, WidgetId::ControlToggle(_) | WidgetId::ControlSlider(_))
}

/// Per-surface Zero-Idle state machine for `Concept 03 · Offset Wireframe Snap` (`LANGUAGE_V2.md §5`).
struct Concept3Tracker {
    hovered: Option<WidgetId>,
    hover_started: Instant,
    hover_animating: bool,
    pressed: Option<WidgetId>,
    snap_widget: Option<WidgetId>,
    snap_from: f32,
    snap_target: f32,
    snap_started: Instant,
    snap_dur_ms: f32,
    flash_widget: Option<WidgetId>,
    flash_started: Instant,
}

impl Default for Concept3Tracker {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            hovered: None,
            hover_started: now,
            hover_animating: false,
            pressed: None,
            snap_widget: None,
            snap_from: 0.0,
            snap_target: 0.0,
            snap_started: now,
            snap_dur_ms: 0.0,
            flash_widget: None,
            flash_started: now,
        }
    }
}

struct Concept3Sample {
    hovered: Option<WidgetId>,
    hover_t: f32,
    pressed: Option<WidgetId>,
    snap_widget: Option<WidgetId>,
    snap_t: f32,
    flash_t: f32,
    held: bool,
    zero_motion: bool,
}

impl Concept3Sample {
    fn as_interaction<'a>(
        &'a self,
        colors: (Rgba8, Rgba8, Rgba8, bool),
    ) -> SceneInteraction<'a> {
        SceneInteraction {
            hovered: self.hovered.as_ref(),
            hover_t: self.hover_t,
            pressed: self.pressed.as_ref(),
            snap: self.snap_widget.as_ref().map(|w| Concept3Snap {
                widget: w,
                snap_t: self.snap_t,
                flash_t: self.flash_t,
                held: self.held,
            }),
            accent: colors.0,
            text_primary: colors.1,
            on_vivid: colors.2,
            dark: colors.3,
            zero_motion: self.zero_motion,
        }
    }
}

impl Concept3Tracker {
    fn eval_snap_now(&self, now: Instant) -> f32 {
        if self.snap_dur_ms <= 1.0 || (self.snap_from - self.snap_target).abs() < 1e-4 {
            return self.snap_target;
        }
        let elapsed = now
            .saturating_duration_since(self.snap_started)
            .as_secs_f32()
            * 1000.0;
        if elapsed >= self.snap_dur_ms {
            return self.snap_target;
        }
        let eased = CubicBezier::clamped(0.08, 0.57, 0.27, 1.00)
            .sample((elapsed / self.snap_dur_ms).clamp(0.0, 1.0));
        self.snap_from + (self.snap_target - self.snap_from) * eased
    }

    fn on_hover(&mut self, next: Option<WidgetId>, now: Instant, motion_scale: f32) -> bool {
        if next == self.hovered {
            return false;
        }
        self.hovered = next;
        self.hover_started = now;
        let c3_eligible = self.hovered.as_ref().is_some_and(supports_concept3_snap);
        self.hover_animating = c3_eligible && motion_scale > 0.01;
        true
    }

    fn on_press(&mut self, wid: WidgetId, now: Instant, motion_scale: f32) {
        if !supports_concept3_snap(&wid) {
            self.pressed = None;
            return;
        }
        self.pressed = Some(wid.clone());
        if motion_scale <= 0.01 {
            self.snap_widget = Some(wid);
            self.snap_from = 1.0;
            self.snap_target = 1.0;
            self.snap_dur_ms = 0.0;
            self.flash_widget = None;
            return;
        }
        let cur_snap = if self.snap_widget.as_ref() == Some(&wid) {
            self.eval_snap_now(now)
        } else {
            0.0
        };
        self.snap_widget = Some(wid.clone());
        self.snap_from = cur_snap;
        self.snap_target = 1.0;
        self.snap_started = now;
        self.snap_dur_ms = V2Metrics::C3_PRESS_SNAP_MS * motion_scale;
        self.flash_widget = Some(wid);
        self.flash_started = now;
    }

    fn on_release(&mut self, now: Instant, motion_scale: f32) -> bool {
        if self.pressed.take().is_none() {
            return false;
        }
        if motion_scale <= 0.01 {
            self.snap_widget = None;
            self.flash_widget = None;
            return true;
        }
        if self.snap_widget.is_some() {
            let cur_snap = self.eval_snap_now(now);
            self.snap_from = cur_snap;
            self.snap_target = 0.0;
            self.snap_started = now;
            self.snap_dur_ms = V2Metrics::C3_RELEASE_MS * motion_scale;
        }
        true
    }

    fn on_leave(&mut self, now: Instant, motion_scale: f32) -> bool {
        let c1 = self.hovered.take().is_some();
        self.hover_animating = false;
        let c2 = self.on_release(now, motion_scale);
        c1 || c2
    }

    /// Sample eased Concept 03 progress and return `(sample, still_animating, just_settled)`.
    fn sample(&mut self, now: Instant, motion_scale: f32) -> (Concept3Sample, bool, bool) {
        if motion_scale <= 0.01 {
            let had_active = self.hover_animating || self.flash_widget.is_some();
            self.hover_animating = false;
            self.flash_widget = None;
            if self.pressed.is_none() {
                self.snap_widget = None;
            }
            let held = self.pressed.is_some();
            return (
                Concept3Sample {
                    hovered: self.hovered.clone(),
                    hover_t: if self.hovered.is_some() { 1.0 } else { 0.0 },
                    pressed: self.pressed.clone(),
                    snap_widget: self.pressed.clone(),
                    snap_t: if held { 1.0 } else { 0.0 },
                    flash_t: 0.0,
                    held,
                    zero_motion: true,
                },
                false,
                had_active,
            );
        }

        let enter = CubicBezier::clamped(0.08, 0.57, 0.27, 1.00);
        let exit = CubicBezier::clamped(0.53, 0.00, 0.99, 0.36);
        let mut animating = false;
        let mut settled = false;

        let hover_t = if self.hover_animating && self.hovered.is_some() {
            let dur = (V2Metrics::C3_HOVER_MS * motion_scale).max(1.0);
            let elapsed = now
                .saturating_duration_since(self.hover_started)
                .as_secs_f32()
                * 1000.0;
            if elapsed >= dur {
                self.hover_animating = false;
                settled = true;
                1.0
            } else {
                animating = true;
                enter.sample((elapsed / dur).clamp(0.0, 1.0))
            }
        } else if self.hovered.is_some() {
            1.0
        } else {
            0.0
        };

        let mut snap_t = 0.0_f32;
        if self.snap_widget.is_some() {
            if self.snap_dur_ms <= 1.0 || (self.snap_from - self.snap_target).abs() < 1e-4 {
                snap_t = self.snap_target;
                if snap_t <= 0.001 && self.pressed.is_none() {
                    self.snap_widget = None;
                }
            } else {
                let elapsed = now
                    .saturating_duration_since(self.snap_started)
                    .as_secs_f32()
                    * 1000.0;
                if elapsed >= self.snap_dur_ms {
                    snap_t = self.snap_target;
                    self.snap_from = self.snap_target;
                    settled = true;
                    if snap_t <= 0.001 && self.pressed.is_none() {
                        self.snap_widget = None;
                    }
                } else {
                    animating = true;
                    let eased = enter.sample((elapsed / self.snap_dur_ms).clamp(0.0, 1.0));
                    snap_t = self.snap_from + (self.snap_target - self.snap_from) * eased;
                }
            }
        }

        let mut flash_t = 0.0_f32;
        if self.flash_widget.is_some() {
            let dur = (V2Metrics::C3_PRESS_FLASH_MS * motion_scale).max(1.0);
            let elapsed = now
                .saturating_duration_since(self.flash_started)
                .as_secs_f32()
                * 1000.0;
            if elapsed >= dur {
                self.flash_widget = None;
                settled = true;
            } else {
                animating = true;
                flash_t = (1.0 - exit.sample((elapsed / dur).clamp(0.0, 1.0))).clamp(0.0, 1.0);
            }
        }

        let effective_snap = self
            .snap_widget
            .clone()
            .or_else(|| self.flash_widget.clone());
        let held = self.pressed.is_some();

        (
            Concept3Sample {
                hovered: self.hovered.clone(),
                hover_t,
                pressed: self.pressed.clone(),
                snap_widget: effective_snap,
                snap_t,
                flash_t,
                held,
                zero_motion: false,
            },
            animating,
            settled,
        )
    }
}

impl HostState {
    fn surface_target_for_wl(&self, surface: &wl_surface::WlSurface) -> Option<(SurfaceId, Option<u32>)> {
        let id = surface.id();
        for (&oid, bar) in &self.bars {
            if bar.layer.wl_surface().id() == id {
                return Some((SurfaceId::Bar, Some(oid)));
            }
        }
        if let Some(lock) = &self.active_lock {
            for entry in &lock.surfaces {
                if entry.lock_surface.wl_surface().id() == id {
                    return Some((SurfaceId::Lock, Some(entry.output_id)));
                }
            }
        }
        for (sid, ov) in &self.overlays {
            if ov.layer.wl_surface().id() == id {
                return Some((sid.clone(), None));
            }
        }
        None
    }

    fn surface_id_for_wl(&self, surface: &wl_surface::WlSurface) -> Option<SurfaceId> {
        self.surface_target_for_wl(surface).map(|(sid, _)| sid)
    }

    /// Resolve the preferred primary `wl_output` using:
    /// 1) explicit name from `ShellApp::primary_output_name` (e.g. Niri `focus-at-startup`),
    /// 2) output positioned at logical `(0, 0)` (preferring `eDP-*` on tie),
    /// 3) built-in `eDP-*` panel,
    /// 4) first connected output.
    fn resolve_primary_output(&self) -> Option<wl_output::WlOutput> {
        let outputs: Vec<wl_output::WlOutput> = self.output_state.outputs().collect();
        if outputs.is_empty() {
            return None;
        }
        if let Some(wanted) = self.app.primary_output_name()
            && let Some(out) = outputs.iter().find(|o| {
                self.output_state
                    .info(o)
                    .and_then(|i| i.name)
                    .is_some_and(|n| n == wanted)
            })
        {
            return Some(out.clone());
        }
        if let Some(out) = outputs.iter().find(|o| {
            self.output_state.info(o).is_some_and(|i| {
                i.logical_position == Some((0, 0))
                    && i.name.as_deref().is_some_and(|n| n.starts_with("eDP"))
            })
        }) {
            return Some(out.clone());
        }
        if let Some(out) = outputs.iter().find(|o| {
            self.output_state
                .info(o)
                .is_some_and(|i| i.logical_position == Some((0, 0)))
        }) {
            return Some(out.clone());
        }
        if let Some(out) = outputs.iter().find(|o| {
            self.output_state
                .info(o)
                .and_then(|i| i.name)
                .is_some_and(|n| n.starts_with("eDP"))
        }) {
            return Some(out.clone());
        }
        outputs.into_iter().next()
    }

    fn output_by_id(&self, oid: u32) -> Option<wl_output::WlOutput> {
        self.output_state
            .outputs()
            .find(|o| o.id().protocol_id() == oid)
    }

    fn mark_all_bars_dirty(&mut self) {
        self.dirty = true;
        for bar in self.bars.values_mut() {
            bar.dirty = true;
        }
    }

    /// Ensure the active `ext-session-lock-v1` primary prompt follows the preferred primary output
    /// (e.g. reclaiming `eDP-1` when the laptop lid reopens after suspend).
    fn rebalance_lock_primary(&mut self) -> bool {
        let preferred_oid = self
            .resolve_primary_output()
            .map(|o| o.id().protocol_id());
        let Some(lock) = &mut self.active_lock else {
            return false;
        };
        if lock.surfaces.is_empty() {
            return false;
        }
        let target_oid = preferred_oid
            .filter(|pid| lock.surfaces.iter().any(|s| s.output_id == *pid))
            .unwrap_or(lock.surfaces[0].output_id);
        let mut changed = false;
        for entry in &mut lock.surfaces {
            let next = entry.output_id == target_oid;
            if entry.is_primary != next {
                entry.is_primary = next;
                entry.paint_dirty = true;
                changed = true;
            }
        }
        if changed {
            self.lock_dirty = true;
        }
        changed
    }

    fn create_lock_surface_entry(
        &self,
        session_lock: &SessionLock,
        output: wl_output::WlOutput,
        is_primary: bool,
        qh: &QueueHandle<Self>,
    ) -> LockSurfaceEntry {
        let output_id = output.id().protocol_id();
        let wl_surf = self.compositor_state.create_surface(qh);
        let viewport = self
            .viewporter
            .as_ref()
            .map(|vp| vp.get_viewport(&wl_surf, qh, ()));
        let frac_scale = self
            .frac_scale_manager
            .as_ref()
            .map(|mgr| mgr.get_fractional_scale(&wl_surf, qh, ScaleTarget::Lock(output_id)));
        let lock_surface = session_lock.create_lock_surface(wl_surf, &output, qh);
        let gpu_surface = match self
            .gpu_ctx
            .create_surface(&self.conn, lock_surface.wl_surface())
        {
            Ok(s) => Some(s),
            Err(err) => {
                eprintln!("[sigv-render] session-lock GPU surface error: {err}");
                None
            }
        };
        // CRITICAL (`ext-session-lock-v1`): NEVER call `wl_surface.commit()` before the first
        // `ext_session_lock_surface_v1.configure` + `ack_configure`, or the compositor terminates
        // the client with `commit_before_first_ack` / `null_buffer` and shows its red lock screen!

        LockSurfaceEntry {
            gpu_surface,
            lock_surface,
            output,
            output_id,
            is_primary,
            viewport,
            _frac_scale: frac_scale,
            logical_w: 0,
            logical_h: 0,
            scale: self.default_scale,
            configured: false,
            paint_dirty: true,
            frame_callback_pending: false,
            last_scene: None,
        }
    }

    fn sync_session_lock(&mut self, qh: &QueueHandle<Self>, now: Instant) {
        if self.app.lock_requested() {
            if self.active_lock.is_none() {
                match self.session_lock_state.lock(qh) {
                    Ok(session_lock) => {
                        let outputs: Vec<wl_output::WlOutput> =
                            self.output_state.outputs().collect();
                        let primary_oid = self
                            .resolve_primary_output()
                            .map(|o| o.id().protocol_id());
                        let mut surfaces = Vec::with_capacity(outputs.len());
                        for (idx, output) in outputs.into_iter().enumerate() {
                            let oid = output.id().protocol_id();
                            let is_primary = primary_oid.map_or(idx == 0, |pid| pid == oid);
                            surfaces.push(self.create_lock_surface_entry(
                                &session_lock,
                                output,
                                is_primary,
                                qh,
                            ));
                        }
                        self.active_lock = Some(ActiveSessionLock {
                            surfaces,
                            session_lock,
                            locked_ack: false,
                        });
                        self.lock_dirty = true;
                        eprintln!("[sigv-render] ext-session-lock-v1 lock requested");
                    }
                    Err(err) => {
                        eprintln!(
                            "[sigv-render] ext-session-lock-v1 unavailable ({err}); falling back to overlay"
                        );
                        self.app.on_session_lock_unavailable();
                    }
                }
            }
            self.render_lock_surfaces_if_dirty(qh, now);
        } else if let Some(lock) = self.active_lock.take() {
            lock.unlock_and_teardown();
            self.lock_c3 = Concept3Tracker::default();
            self.lock_dirty = false;
            self.dirty = true;
            self.overlays_dirty = true;
            if self.focused_keyboard_surface == Some(SurfaceId::Lock) {
                self.focused_keyboard_surface = None;
            }
            eprintln!("[sigv-render] ext-session-lock-v1 unlocked and released");
        }
    }

    fn render_lock_surfaces_if_dirty(&mut self, qh: &QueueHandle<Self>, now: Instant) {
        let Some(_) = self.active_lock.as_ref() else {
            return;
        };
        let motion_scale = self.app.interaction_motion_scale();
        let (c3_sample, c3_anim, c3_settled) = self.lock_c3.sample(now, motion_scale);
        let app_anim = self.app.lock_is_animating(now);
        let animating = app_anim || c3_anim;
        if c3_settled || self.overlays_dirty {
            self.lock_dirty = true;
        }
        let surface_count = self
            .active_lock
            .as_ref()
            .map_or(0, |l| l.surfaces.len());
        let colors = self.app.interaction_colors(&SurfaceId::Lock);

        let mut primary_committed_and_locked = false;
        for idx in 0..surface_count {
            let (configured, dirty, logical_w, logical_h, scale, is_primary, frame_pending) = {
                let Some(lock) = self.active_lock.as_ref() else {
                    return;
                };
                let entry = &lock.surfaces[idx];
                (
                    entry.configured,
                    entry.paint_dirty || self.lock_dirty || animating,
                    entry.logical_w,
                    entry.logical_h,
                    entry.scale,
                    entry.is_primary,
                    entry.frame_callback_pending,
                )
            };
            if !configured || !dirty || logical_w == 0 || logical_h == 0 || frame_pending {
                continue;
            }

            let Some(root) =
                self.app
                    .build_lock_surface(is_primary, logical_w as f32, logical_h as f32, now)
            else {
                continue;
            };
            let scene = compute_scene_interactive(
                root,
                Some(logical_w as f32),
                Some(logical_h as f32),
                scale,
                c3_sample.as_interaction(colors),
                &mut self.text_engine,
            );
            let Some(lock) = self.active_lock.as_mut() else {
                return;
            };
            let entry = &mut lock.surfaces[idx];
            let (phys_w, phys_h) = if let Some(vp) = &entry.viewport {
                vp.set_destination(logical_w as i32, logical_h as i32);
                (
                    ((logical_w as f32) * scale).round().max(1.0) as u32,
                    ((logical_h as f32) * scale).round().max(1.0) as u32,
                )
            } else {
                let int_scale = scale.round().max(1.0) as u32;
                entry
                    .lock_surface
                    .wl_surface()
                    .set_buffer_scale(int_scale as i32);
                (logical_w * int_scale, logical_h * int_scale)
            };
            if animating && is_primary {
                let wl_surf = entry.lock_surface.wl_surface();
                wl_surf.frame(qh, FrameCallbackData(wl_surf.clone()));
                entry.frame_callback_pending = true;
            }
            if let Some(gpu_surface) = &mut entry.gpu_surface {
                match self.gpu_ctx.render_commands(
                    gpu_surface,
                    phys_w,
                    phys_h,
                    &scene.commands,
                    FrameTransform::default(),
                    &mut self.text_engine,
                ) {
                    Ok(()) => {
                        self.telemetry.record_frame();
                        if is_primary && lock.locked_ack {
                            primary_committed_and_locked = true;
                        }
                    }
                    Err(err) => eprintln!("[sigv-render] session-lock render error: {err}"),
                }
            }
            entry.last_scene = Some(scene);
            entry.paint_dirty = false;
        }
        self.lock_dirty = false;
        if primary_committed_and_locked {
            let _ = self.conn.flush();
            self.app.on_lock_frame_committed();
        }
    }

    fn apply_bar_layer_geometry_for(
        compositor: &CompositorState,
        bar: &mut BarSurface,
        geom: BarGeometry,
    ) {
        let (anchor, req_w, req_h, excl) = match geom.edge {
            BarEdge::Bottom => (
                Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
                0,
                geom.height_px,
                geom.height_px as i32,
            ),
            BarEdge::Top => (
                Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
                0,
                geom.height_px,
                geom.height_px as i32,
            ),
            BarEdge::Left => (
                Anchor::LEFT | Anchor::TOP | Anchor::BOTTOM,
                geom.left_width_px,
                0,
                geom.left_width_px as i32,
            ),
        };
        let (mt, mr, mb, ml) = geom.margin;
        bar.layer.set_anchor(anchor);
        bar.layer.set_size(req_w, req_h);
        bar.layer.set_margin(mt, mr, mb, ml);
        // Smithay / Niri LayerMap adds the anchored margin to `exclusive_zone` (`10 + 38 = 48px`
        // horizontal, `10 + 48 = 58px` Left), keeping windows and popovers cleanly outside the bar.
        bar.layer.set_exclusive_zone(excl);
        bar.layer
            .set_keyboard_interactivity(KeyboardInteractivity::None);
        bar.last_applied_blur = None;
        bar.last_applied_input = None;
        Self::sync_bar_regions_for(compositor, bar, geom, &[]);
        bar.layer.commit();
        bar.dirty = true;
    }

    fn create_bar_surface(
        &self,
        output: &wl_output::WlOutput,
        qh: &QueueHandle<Self>,
    ) -> BarSurface {
        let output_id = output.id().protocol_id();
        let output_name = self.output_state.info(output).and_then(|i| i.name);
        let init_scale = self
            .output_state
            .info(output)
            .map(|i| i.scale_factor.max(1) as f32)
            .unwrap_or(self.default_scale);
        let wl_surface = self.compositor_state.create_surface(qh);
        let bg_effect = self
            .bg_effect_manager
            .as_ref()
            .map(|mgr| mgr.get_background_effect(&wl_surface, qh, ()));
        let frac_scale = self
            .frac_scale_manager
            .as_ref()
            .map(|mgr| mgr.get_fractional_scale(&wl_surface, qh, ScaleTarget::Bar(output_id)));
        let viewport = self
            .viewporter
            .as_ref()
            .map(|vp| vp.get_viewport(&wl_surface, qh, ()));
        let layer = self.layer_shell.create_layer_surface(
            qh,
            wl_surface,
            Layer::Top,
            Some("sigv-bar"),
            Some(output),
        );
        let gpu_surface = match self.gpu_ctx.create_surface(&self.conn, layer.wl_surface()) {
            Ok(s) => Some(s),
            Err(err) => {
                eprintln!("[sigv-render] bar GPU surface error on output {output_id}: {err}");
                None
            }
        };
        let mut bar = BarSurface {
            output_name,
            gpu_surface,
            layer,
            bg_effect,
            viewport,
            _frac_scale: frac_scale,
            logical_w: 0,
            logical_h: 0,
            scale: init_scale,
            configured: false,
            dirty: true,
            frame_callback_pending: false,
            scene: None,
            c3: Concept3Tracker::default(),
            last_applied_blur: None,
            last_applied_input: None,
        };
        Self::apply_bar_layer_geometry_for(&self.compositor_state, &mut bar, self.bar_geom);
        bar
    }

    fn sync_bars(&mut self, qh: &QueueHandle<Self>) {
        let outputs: Vec<wl_output::WlOutput> = self.output_state.outputs().collect();
        let live_ids: Vec<u32> = outputs.iter().map(|o| o.id().protocol_id()).collect();
        self.bars.retain(|oid, _| live_ids.contains(oid));

        for output in outputs {
            let oid = output.id().protocol_id();
            let info_name = self.output_state.info(&output).and_then(|i| i.name);
            if let Some(bar) = self.bars.get_mut(&oid) {
                if bar.output_name != info_name {
                    bar.output_name = info_name;
                    bar.dirty = true;
                }
            } else {
                let bar = self.create_bar_surface(&output, qh);
                self.bars.insert(oid, bar);
            }
        }
    }

    /// Synchronize exact per-island `ext_background_effect_v1` blur and click-through input
    /// regions for one `sigv-bar` surface (Form A unified rail vs Form B Tri-Island).
    fn sync_bar_regions_for(
        compositor: &CompositorState,
        bar: &mut BarSurface,
        bar_geom: BarGeometry,
        surface_regions: &[LogicalRect],
    ) {
        let mut rects: Vec<(i32, i32, i32, i32)> = surface_regions
            .iter()
            .filter_map(|r| {
                let x = r.x.round() as i32;
                let y = r.y.round() as i32;
                let w = ((r.x + r.w).round() as i32 - x).max(0);
                let h = ((r.y + r.h).round() as i32 - y).max(0);
                (w > 0 && h > 0).then_some((x, y, w, h))
            })
            .collect();
        if rects.is_empty() && bar.logical_w > 0 && bar.logical_h > 0 {
            rects.push((0, 0, bar.logical_w as i32, bar.logical_h as i32));
        }

        if let Some(effect) = &bar.bg_effect {
            let desired_blur = if bar_geom.blur_enabled {
                rects.clone()
            } else {
                Vec::new()
            };
            if bar.last_applied_blur.as_ref() != Some(&desired_blur)
                && let Ok(region) = Region::new(compositor)
            {
                // Always submit an explicit wl_region (empty when blur is off) so Niri
                // `layer-rule { blur true }` never blurs Matte mode or Form B transparent gaps.
                for &(x, y, w, h) in &desired_blur {
                    region.add(x, y, w, h);
                }
                effect.set_blur_region(Some(region.wl_region()));
                bar.last_applied_blur = Some(desired_blur);
            }
        }

        let desired_input = if bar_geom.form == BarForm::TriIsland && !rects.is_empty() {
            rects
        } else {
            Vec::new()
        };
        if bar.last_applied_input.as_ref() != Some(&desired_input) {
            if desired_input.is_empty() {
                bar.layer.wl_surface().set_input_region(None);
                bar.last_applied_input = Some(Vec::new());
            } else if let Ok(region) = Region::new(compositor) {
                for &(x, y, w, h) in &desired_input {
                    region.add(x, y, w, h);
                }
                bar.layer
                    .wl_surface()
                    .set_input_region(Some(region.wl_region()));
                bar.last_applied_input = Some(desired_input);
            }
        }
    }

    fn sync_overlay_blur(compositor: &CompositorState, ov: &mut OverlaySurface) {
        let Some(effect) = &ov.bg_effect else {
            return;
        };
        let lw = ov.logical_w as i32;
        let lh = ov.logical_h as i32;
        let mut desired: Vec<(i32, i32, i32, i32)> = Vec::new();

        if ov.spec.blur_enabled && lw > 0 && lh > 0 && ov.spec.transform.opacity >= 0.05 {
            // Intersect blur region with the active logical curtain clip & slide offset so
            // frosted glass tracks both 90-degree curtains and slide-fade reveals cleanly.
            let curtain = ov.spec.transform.logical_curtain_rect(lw, lh);
            let curtain_empty = matches!(curtain, Some((_, _, cw, ch)) if cw <= 0 || ch <= 0);
            if !curtain_empty {
                let intersect =
                    |a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)| -> (i32, i32, i32, i32) {
                        let x0 = a.0.max(b.0);
                        let y0 = a.1.max(b.1);
                        let x1 = (a.0 + a.2).min(b.0 + b.2);
                        let y1 = (a.1 + a.3).min(b.1 + b.3);
                        (x0, y0, (x1 - x0).max(0), (y1 - y0).max(0))
                    };
                let dx = ov.spec.transform.offset_x.round() as i32;
                let dy = ov.spec.transform.offset_y.round() as i32;
                let base_rects: Vec<(i32, i32, i32, i32)> = if !ov.spec.blur_rects.is_empty() {
                    ov.spec.blur_rects.clone()
                } else if let Some(sc) = ov.last_scene.as_ref()
                    && !sc.surface_regions.is_empty()
                {
                    sc.surface_regions
                        .iter()
                        .filter_map(|r| {
                            let x = r.x.round() as i32;
                            let y = r.y.round() as i32;
                            let w = ((r.x + r.w).round() as i32 - x).max(0);
                            let h = ((r.y + r.h).round() as i32 - y).max(0);
                            (w > 0 && h > 0).then_some((x, y, w, h))
                        })
                        .collect()
                } else {
                    vec![(0, 0, lw, lh)]
                };
                for &(x, y, w, h) in &base_rects {
                    let shifted = intersect((x + dx, y + dy, w, h), (0, 0, lw, lh));
                    let r = match curtain {
                        Some(c) => intersect(shifted, c),
                        None => shifted,
                    };
                    if r.2 > 0 && r.3 > 0 {
                        desired.push(r);
                    }
                }
            }
        }

        if ov.last_applied_blur.as_ref() == Some(&desired) {
            return;
        }
        // Submit an explicit wl_region (empty when blur is disabled or clipped to 0) so
        // Niri `layer-rule { blur true }` never blurs empty/matte pixels outside active cards.
        if let Ok(region) = Region::new(compositor) {
            for &(x, y, w, h) in &desired {
                region.add(x, y, w, h);
            }
            effect.set_blur_region(Some(region.wl_region()));
            ov.last_applied_blur = Some(desired);
        }
    }

    fn sync_overlay_input_region(compositor: &CompositorState, ov: &mut OverlaySurface) {
        if ov.last_applied_input.as_ref() == Some(&ov.spec.input_rects) {
            return;
        }
        if ov.spec.input_rects.is_empty() {
            ov.layer.wl_surface().set_input_region(None);
            ov.last_applied_input = Some(Vec::new());
            return;
        }
        if let Ok(region) = Region::new(compositor) {
            for &(x, y, w, h) in &ov.spec.input_rects {
                if w > 0 && h > 0 {
                    region.add(x, y, w, h);
                }
            }
            ov.layer.wl_surface().set_input_region(Some(region.wl_region()));
            ov.last_applied_input = Some(ov.spec.input_rects.clone());
        }
    }

    fn sync_wallpaper_surfaces(&mut self, qh: &QueueHandle<Self>) {
        let desired = self.app.builtin_wallpaper_path();
        if desired != self.desired_wallpaper {
            self.desired_wallpaper = desired.clone();
        }

        let Some(_path) = desired else {
            if !self.wallpaper_surfaces.is_empty() {
                self.wallpaper_surfaces.clear();
                self.report_wallpaper_viewports();
                let _ = self.conn.flush();
            }
            return;
        };

        let outputs: Vec<wl_output::WlOutput> = self.output_state.outputs().collect();
        let live_ids: Vec<u32> = outputs.iter().map(|o| o.id().protocol_id()).collect();
        self.wallpaper_surfaces.retain(|oid, _| live_ids.contains(oid));

        let mut created_any = false;
        for output in outputs {
            let oid = output.id().protocol_id();
            if self.wallpaper_surfaces.contains_key(&oid) {
                continue;
            }
            let init_scale = self
                .output_state
                .info(&output)
                .map(|i| i.scale_factor.max(1) as f32)
                .unwrap_or(self.default_scale);
            let wl_surf = self.compositor_state.create_surface(qh);
            let viewport = self
                .viewporter
                .as_ref()
                .map(|vp| vp.get_viewport(&wl_surf, qh, ()));
            let frac_scale = self
                .frac_scale_manager
                .as_ref()
                .map(|mgr| mgr.get_fractional_scale(&wl_surf, qh, ScaleTarget::Wallpaper(oid)));
            let layer = self.layer_shell.create_layer_surface(
                qh,
                wl_surf,
                Layer::Background,
                Some("sigv-wallpaper"),
                Some(&output),
            );
            layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            layer.set_size(0, 0);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.commit();

            self.wallpaper_surfaces.insert(
                oid,
                WallpaperSurface {
                    layer,
                    viewport,
                    _frac_scale: frac_scale,
                    pool: None,
                    logical_w: 0,
                    logical_h: 0,
                    scale: init_scale,
                    configured: false,
                    rendered_path: None,
                    rendered_phys: (0, 0),
                    rendered_logical: (0, 0),
                    rendered_sigma: None,
                },
            );
            created_any = true;
        }
        if created_any {
            let _ = self.conn.flush();
        }
        self.commit_ready_wallpapers_if_needed();
    }

    fn report_wallpaper_viewports(&mut self) {
        let mut sizes: Vec<(u32, u32)> = Vec::new();
        for ws in self
            .wallpaper_surfaces
            .values()
            .chain(self.backdrop_surfaces.values())
        {
            if ws.configured && ws.logical_w > 0 && ws.logical_h > 0 {
                let pw = ((ws.logical_w as f32) * ws.scale).round().max(1.0) as u32;
                let ph = ((ws.logical_h as f32) * ws.scale).round().max(1.0) as u32;
                if !sizes.contains(&(pw, ph)) {
                    sizes.push((pw, ph));
                }
            }
        }
        sizes.sort_unstable();
        if sizes != self.last_reported_wall_sizes {
            self.last_reported_wall_sizes = sizes.clone();
            self.app.on_wallpaper_viewports(&sizes);
        }
    }

    fn commit_ready_wallpapers_if_needed(&mut self) {
        let mut needs_viewport_report = false;
        let oids: Vec<u32> = self.wallpaper_surfaces.keys().copied().collect();
        for oid in oids {
            let Some(ws) = self.wallpaper_surfaces.get_mut(&oid) else {
                continue;
            };
            if !ws.configured || ws.logical_w == 0 || ws.logical_h == 0 {
                continue;
            }
            let pw = ((ws.logical_w as f32) * ws.scale).round().max(1.0) as u32;
            let ph = ((ws.logical_h as f32) * ws.scale).round().max(1.0) as u32;
            let ready = self.app.ready_wallpaper_for(pw, ph);
            if ws.commit(ready, false, &self.shm, &self.conn).is_some() {
                needs_viewport_report = true;
            }
        }
        if needs_viewport_report {
            self.report_wallpaper_viewports();
        }
    }

    fn sync_backdrop_surfaces(&mut self, qh: &QueueHandle<Self>) {
        let desired = self.app.builtin_backdrop_path();
        if desired != self.desired_backdrop {
            self.desired_backdrop = desired.clone();
        }

        let Some(_path) = desired else {
            if !self.backdrop_surfaces.is_empty() {
                self.backdrop_surfaces.clear();
                self.report_wallpaper_viewports();
                let _ = self.conn.flush();
            }
            return;
        };

        let outputs: Vec<wl_output::WlOutput> = self.output_state.outputs().collect();
        let live_ids: Vec<u32> = outputs.iter().map(|o| o.id().protocol_id()).collect();
        self.backdrop_surfaces.retain(|oid, _| live_ids.contains(oid));

        let mut created_any = false;
        for output in outputs {
            let oid = output.id().protocol_id();
            if self.backdrop_surfaces.contains_key(&oid) {
                continue;
            }
            let init_scale = self
                .output_state
                .info(&output)
                .map(|i| i.scale_factor.max(1) as f32)
                .unwrap_or(self.default_scale);
            let wl_surf = self.compositor_state.create_surface(qh);
            let viewport = self
                .viewporter
                .as_ref()
                .map(|vp| vp.get_viewport(&wl_surf, qh, ()));
            let frac_scale = self
                .frac_scale_manager
                .as_ref()
                .map(|mgr| mgr.get_fractional_scale(&wl_surf, qh, ScaleTarget::Backdrop(oid)));
            let layer = self.layer_shell.create_layer_surface(
                qh,
                wl_surf,
                Layer::Background,
                Some("sigv-backdrop"),
                Some(&output),
            );
            layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            layer.set_size(0, 0);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.commit();

            self.backdrop_surfaces.insert(
                oid,
                WallpaperSurface {
                    layer,
                    viewport,
                    _frac_scale: frac_scale,
                    pool: None,
                    logical_w: 0,
                    logical_h: 0,
                    scale: init_scale,
                    configured: false,
                    rendered_path: None,
                    rendered_phys: (0, 0),
                    rendered_logical: (0, 0),
                    rendered_sigma: None,
                },
            );
            created_any = true;
        }
        if created_any {
            let _ = self.conn.flush();
        }
        self.commit_ready_backdrops_if_needed();
    }

    fn commit_ready_backdrops_if_needed(&mut self) {
        let mut needs_viewport_report = false;
        let oids: Vec<u32> = self.backdrop_surfaces.keys().copied().collect();
        for oid in oids {
            let Some(ws) = self.backdrop_surfaces.get_mut(&oid) else {
                continue;
            };
            if !ws.configured || ws.logical_w == 0 || ws.logical_h == 0 {
                continue;
            }
            let pw = ((ws.logical_w as f32) * ws.scale).round().max(1.0) as u32;
            let ph = ((ws.logical_h as f32) * ws.scale).round().max(1.0) as u32;
            let ready = self.app.ready_wallpaper_for(pw, ph);
            if ws.commit(ready, true, &self.shm, &self.conn).is_some() {
                needs_viewport_report = true;
            }
        }
        if needs_viewport_report {
            self.report_wallpaper_viewports();
        }
    }

    fn sync_all_surfaces(&mut self, qh: &QueueHandle<Self>, now: Instant) {
        self.sync_session_lock(qh, now);
        // While `ext-session-lock-v1` is active, the compositor hides and stops consuming frames
        // from normal layer surfaces (`sigv-bar`, `sigv-widget-*`). Never submit Vulkan frames to
        // hidden swapchains here or `PresentMode::Fifo` will stall the main thread!
        if self.active_lock.is_some() {
            self.rearm_deadline_timer(qh, now);
            let _ = self.conn.flush();
            return;
        }
        self.sync_bars(qh);
        self.sync_wallpaper_surfaces(qh);
        self.sync_backdrop_surfaces(qh);

        let primary_output = self.resolve_primary_output();
        let primary_oid = primary_output.as_ref().map(|o| o.id().protocol_id());
        if primary_oid != self.active_primary_output_id {
            self.active_primary_output_id = primary_oid;
            // Re-anchor desktop widgets onto the newly resolved primary output.
            self.overlays.retain(|_, ov| ov.spec.layer != OverlayLayer::Bottom);
            if let Some(ref po) = primary_output
                && let Some(info) = self.output_state.info(po)
                && let Some((w, h)) = info.logical_size
                && w > 0
                && h > 0
            {
                self.app
                    .on_primary_output_logical_size(w as u32, h as u32);
            }
        }

        let desired_bar = self.app.bar_geometry();
        if desired_bar != self.bar_geom {
            let layer_geom_changed = desired_bar.edge != self.bar_geom.edge
                || desired_bar.height_px != self.bar_geom.height_px
                || desired_bar.left_width_px != self.bar_geom.left_width_px
                || desired_bar.margin != self.bar_geom.margin;
            self.bar_geom = desired_bar;
            if layer_geom_changed {
                let compositor = &self.compositor_state;
                for bar in self.bars.values_mut() {
                    Self::apply_bar_layer_geometry_for(compositor, bar, desired_bar);
                }
                self.dirty = true;
            } else {
                // Force fresh scene layout & atomic per-island blur/input region sync in render_bars_if_dirty.
                self.mark_all_bars_dirty();
            }
        }

        // Sync lazy transient overlays (create on demand, destroy immediately when absent).
        let cur_theme_epoch = self.app.theme_epoch();
        let desired_list = self.app.desired_overlays(now);
        let desired_ids: Vec<SurfaceId> = desired_list.iter().map(|s| s.id.clone()).collect();
        self.overlays.retain(|id, _| desired_ids.contains(id));

        let transient_target_out = self
            .overlay_target_output
            .and_then(|oid| self.output_by_id(oid));

        for spec in desired_list {
            if let Some(ov) = self.overlays.get_mut(&spec.id) {
                let geom_changed = ov.spec.width != spec.width
                    || ov.spec.height != spec.height
                    || ov.spec.anchor != spec.anchor
                    || ov.spec.margin != spec.margin
                    || ov.spec.keyboard_exclusive != spec.keyboard_exclusive;
                let blur_changed = ov.spec.blur_enabled != spec.blur_enabled
                    || ov.spec.blur_rects != spec.blur_rects
                    || ov.spec.input_rects != spec.input_rects;
                let transform_changed = ov.spec.transform != spec.transform;
                let ime_changed = ov.spec.ime_cursor_rect != spec.ime_cursor_rect;
                let theme_changed = ov.last_theme_epoch != cur_theme_epoch;
                // Ensure the exact final resting frame of any relayout animation (e.g. inbox
                // calendar collapse or item dismiss) is ALWAYS laid out before going Zero-Idle.
                let anim_settled = ov.spec.relayout_while_animating && !spec.animating;
                let occluded_bottom_sleep = spec.layer == OverlayLayer::Bottom
                    && spec.transform.opacity < 0.95
                    && !spec.animating
                    && ov.last_scene.is_some();
                ov.spec = spec;
                if geom_changed {
                    ov.layer.set_anchor(ov.spec.anchor.to_wlr());
                    ov.layer.set_size(ov.spec.width, ov.spec.height);
                    let (mt, mr, mb, ml) = ov.spec.margin;
                    ov.layer.set_margin(mt, mr, mb, ml);
                    ov.layer.set_exclusive_zone(if ov.spec.anchor == OverlayAnchor::FullScreen {
                        -1
                    } else {
                        0
                    });
                    ov.layer.set_keyboard_interactivity(if ov.spec.keyboard_exclusive {
                        KeyboardInteractivity::Exclusive
                    } else {
                        KeyboardInteractivity::None
                    });
                    ov.layer.commit();
                }
                if blur_changed {
                    Self::sync_overlay_blur(&self.compositor_state, ov);
                    Self::sync_overlay_input_region(&self.compositor_state, ov);
                }
                if geom_changed
                    || blur_changed
                    || ime_changed
                    || anim_settled
                    || theme_changed
                    || (self.overlays_dirty && !occluded_bottom_sleep)
                {
                    ov.layout_dirty = true;
                    ov.paint_dirty = true;
                    ov.last_theme_epoch = cur_theme_epoch;
                } else if transform_changed {
                    ov.paint_dirty = true;
                }
            } else {
                let wl_surf = self.compositor_state.create_surface(qh);
                let bg_effect = self
                    .bg_effect_manager
                    .as_ref()
                    .map(|mgr| mgr.get_background_effect(&wl_surf, qh, ()));
                let viewport = self
                    .viewporter
                    .as_ref()
                    .map(|vp| vp.get_viewport(&wl_surf, qh, ()));
                let frac_scale = self.frac_scale_manager.as_ref().map(|mgr| {
                    mgr.get_fractional_scale(&wl_surf, qh, ScaleTarget::Overlay(spec.id.clone()))
                });
                let wlr_layer = match spec.layer {
                    OverlayLayer::Background => Layer::Background,
                    OverlayLayer::Bottom => Layer::Bottom,
                    OverlayLayer::Top => Layer::Top,
                    OverlayLayer::Overlay => Layer::Overlay,
                };
                let target_output = if spec.layer == OverlayLayer::Bottom {
                    primary_output.as_ref()
                } else {
                    transient_target_out.as_ref()
                };
                let ns = spec.id.layer_namespace();
                let layer = self.layer_shell.create_layer_surface(
                    qh,
                    wl_surf,
                    wlr_layer,
                    Some(ns),
                    target_output,
                );
                layer.set_anchor(spec.anchor.to_wlr());
                layer.set_size(spec.width, spec.height);
                let (mt, mr, mb, ml) = spec.margin;
                layer.set_margin(mt, mr, mb, ml);
                layer.set_exclusive_zone(if spec.anchor == OverlayAnchor::FullScreen {
                    -1
                } else {
                    0
                });
                layer.set_keyboard_interactivity(if spec.keyboard_exclusive {
                    KeyboardInteractivity::Exclusive
                } else {
                    KeyboardInteractivity::None
                });

                let gpu_surface = match self.gpu_ctx.create_surface(&self.conn, layer.wl_surface()) {
                    Ok(s) => Some(s),
                    Err(err) => {
                        eprintln!("[sigv-render] lazy overlay GPU surface error: {err}");
                        None
                    }
                };
                layer.commit();

                let init_scale = target_output
                    .and_then(|o| self.bars.get(&o.id().protocol_id()))
                    .map(|b| b.scale)
                    .unwrap_or(self.default_scale);

                let ov = OverlaySurface {
                    gpu_surface,
                    layer,
                    bg_effect,
                    viewport,
                    _frac_scale: frac_scale,
                    logical_w: spec.width,
                    logical_h: spec.height,
                    scale: init_scale,
                    configured: false,
                    layout_dirty: true,
                    paint_dirty: true,
                    frame_callback_pending: false,
                    last_scene: None,
                    c3: Concept3Tracker::default(),
                    last_ime_rect: None,
                    last_applied_blur: None,
                    last_applied_input: None,
                    last_theme_epoch: cur_theme_epoch,
                    spec: spec.clone(),
                };
                self.overlays.insert(spec.id, ov);
            }
        }

        // Consume one-shot bar click target after spawning any requested popover.
        self.overlay_target_output = None;

        self.render_bars_if_dirty(qh);
        let overlay_ids: Vec<SurfaceId> = self.overlays.keys().cloned().collect();
        for sid in overlay_ids {
            self.render_overlay_if_dirty(&sid, qh, now);
        }
        self.overlays_dirty = false;
        self.rearm_deadline_timer(qh, now);
        let _ = self.conn.flush();
    }

    /// Lazily attach `zwlr_gamma_control_v1` to every live output ONLY when Night Light
    /// is active (avoiding exclusive-ownership conflicts with `wlsunset`/`gammastep` when off).
    fn gamma_attach_all_outputs(&mut self) {
        if self.gamma_manager.is_none() {
            return;
        }
        let qh = self.qh.clone();
        let outputs: Vec<wl_output::WlOutput> = self.output_state.outputs().collect();
        for out in outputs {
            self.setup_gamma_output(&out, &qh);
        }
    }

    /// Release all `zwlr_gamma_control_v1` controls so the compositor restores its neutral
    /// ramp and frees exclusive gamma ownership when Night Light is disabled.
    fn gamma_release_all(&mut self) {
        if self.gamma_outputs.is_empty() {
            return;
        }
        for (_, out) in std::mem::take(&mut self.gamma_outputs) {
            out.control.destroy();
        }
        self.gamma_touched = false;
        let _ = self.conn.flush();
    }

    /// Create a gamma controller for one output; the compositor replies with `gamma_size`
    /// asynchronously, after which the current table is applied immediately.
    fn setup_gamma_output(&mut self, output: &wl_output::WlOutput, qh: &QueueHandle<Self>) {
        let Some(manager) = self.gamma_manager.as_ref() else {
            return;
        };
        let id = output.id().protocol_id();
        if self.gamma_outputs.contains_key(&id) {
            return;
        }
        let control = manager.get_gamma_control(output, qh, id);
        self.gamma_outputs.insert(
            id,
            GammaOutput {
                control,
                ramp_size: 0,
                table: None,
            },
        );
    }

    /// Rebuild and send the gamma ramp for every output at the current Kelvin value.
    fn gamma_apply_current(&mut self) {
        let kelvin = self.gamma_kelvin.round().clamp(
            f64::from(crate::gamma::MIN_KELVIN),
            f64::from(crate::gamma::NEUTRAL_KELVIN),
        ) as u16;
        // Never claim exclusive gamma ownership while Night Light stays neutral.
        if !self.gamma_touched && kelvin >= crate::gamma::NEUTRAL_KELVIN {
            return;
        }
        if self.gamma_outputs.is_empty() {
            return;
        }
        self.gamma_touched = true;
        let mut failed = false;
        for out in self.gamma_outputs.values_mut() {
            if out.ramp_size == 0 {
                continue;
            }
            let bytes = crate::gamma::gamma_table_bytes(out.ramp_size, kelvin);
            match crate::gamma::anonymous_table_file(&bytes) {
                Ok(file) => {
                    out.control.set_gamma(file.as_fd());
                    out.table = Some(file);
                }
                Err(err) => {
                    failed = true;
                    if !self.gamma_warned {
                        eprintln!("[sigv-render] Night Light gamma table error: {err}");
                    }
                }
            }
        }
        if failed {
            self.gamma_warned = true;
        }
        let _ = self.conn.flush();
    }

    fn gamma_cancel_timer(&mut self) {
        if let Some(tok) = self.gamma_timer.take() {
            self.loop_handle.remove(tok);
        }
    }

    /// Start an ease-in-out fade from the current Kelvin value to `temperature`.
    fn gamma_animate(&mut self, temperature: u16, fade_ms: u32, now: Instant) {
        let target = f64::from(temperature.clamp(
            crate::gamma::MIN_KELVIN,
            crate::gamma::NEUTRAL_KELVIN,
        ));
        let neutral = f64::from(crate::gamma::NEUTRAL_KELVIN);
        self.gamma_cancel_timer();
        // If Night Light was never active and target is already neutral, do not touch gamma at all.
        if !self.gamma_touched && target >= neutral - 0.5 {
            self.gamma_kelvin = neutral;
            self.gamma_from = neutral;
            self.gamma_to = neutral;
            self.gamma_duration_ms = 0.0;
            return;
        }
        if target < neutral - 0.5 {
            self.gamma_touched = true;
            self.gamma_attach_all_outputs();
        }
        self.gamma_from = self.gamma_kelvin;
        self.gamma_to = target;
        self.gamma_started = now;
        self.gamma_duration_ms = fade_ms as f32;
        if fade_ms == 0 || (self.gamma_from - target).abs() < 0.5 {
            self.gamma_kelvin = target;
            if target >= neutral - 0.5 {
                self.gamma_release_all();
            } else {
                self.gamma_apply_current();
            }
            return;
        }
        // ~120 steps over the fade, bounded to 16ms..2s; long sunrise/sunset fades stay cheap.
        self.gamma_step_ms = ((fade_ms as f32 / 120.0).clamp(16.0, 2000.0)) as u64;
        self.gamma_apply_current();
        self.gamma_arm_timer();
    }

    fn gamma_arm_timer(&mut self) {
        if self.gamma_timer.is_some() {
            return;
        }
        let step = self.gamma_step_ms.max(16);
        if let Ok(tok) = self.loop_handle.insert_source(
            Timer::from_duration(Duration::from_millis(step)),
            move |_, _, st| {
                let now = Instant::now();
                st.gamma_step(now);
                if st.gamma_is_animating(now) {
                    TimeoutAction::ToDuration(Duration::from_millis(step))
                } else {
                    st.gamma_timer = None;
                    TimeoutAction::Drop
                }
            },
        ) {
            self.gamma_timer = Some(tok);
        } else {
            // If the loop refuses a timer, finish the fade immediately rather than freeze midway.
            self.gamma_kelvin = self.gamma_to;
            if self.gamma_to >= f64::from(crate::gamma::NEUTRAL_KELVIN) - 0.5 {
                self.gamma_release_all();
            } else {
                self.gamma_apply_current();
            }
        }
    }

    fn gamma_is_animating(&self, now: Instant) -> bool {
        self.gamma_duration_ms > 0.0
            && now.saturating_duration_since(self.gamma_started).as_secs_f32() * 1000.0
                < self.gamma_duration_ms
    }

    fn gamma_step(&mut self, now: Instant) {
        let elapsed_ms = now.saturating_duration_since(self.gamma_started).as_secs_f32() * 1000.0;
        let t = if self.gamma_duration_ms <= 0.0 {
            1.0
        } else {
            (elapsed_ms / self.gamma_duration_ms).clamp(0.0, 1.0)
        };
        let eased = f64::from(crate::gamma::ease_in_out(t));
        let next = crate::gamma::lerp(self.gamma_from, self.gamma_to, eased);
        let done = t >= 1.0;
        let target = if done { self.gamma_to } else { next };
        if done && target >= f64::from(crate::gamma::NEUTRAL_KELVIN) - 0.5 {
            self.gamma_kelvin = f64::from(crate::gamma::NEUTRAL_KELVIN);
            self.gamma_release_all();
        } else if (target - self.gamma_kelvin).abs() >= 0.05 || done {
            self.gamma_kelvin = target;
            self.gamma_apply_current();
        }
    }

    fn rearm_deadline_timer(&mut self, qh: &QueueHandle<Self>, now: Instant) {
        if let Some(tok) = self.deadline_token.take() {
            self.loop_handle.remove(tok);
        }
        let Some(ms) = self.app.next_deadline_ms(now) else {
            return;
        };
        let qh_dl = qh.clone();
        if let Ok(tok) = self.loop_handle.insert_source(
            Timer::from_duration(Duration::from_millis(ms.max(1))),
            move |_, _, st| {
                st.deadline_token = None;
                let now = Instant::now();
                if st.app.tick(now) {
                    if st.active_lock.is_some() {
                        st.lock_dirty = true;
                    } else {
                        st.mark_all_bars_dirty();
                        // Deadline ticks (e.g. Control 1Hz telemetry, OSD auto-hide, Notify fade)
                        // only need to repaint non-Bottom active overlays or animating widgets;
                        // resting/occluded Layer::Bottom widgets stay asleep unless explicitly
                        // requested (agenda telemetry is the only current exception).
                        for ov in st.overlays.values_mut() {
                            if ov.spec.layer != OverlayLayer::Bottom || ov.spec.animating {
                                ov.layout_dirty = true;
                                ov.paint_dirty = true;
                            }
                        }
                    }
                }
                for sid in st.app.take_dirty_overlays() {
                    if let Some(ov) = st.overlays.get_mut(&sid) {
                        ov.layout_dirty = true;
                        ov.paint_dirty = true;
                    }
                }
                st.sync_all_surfaces(&qh_dl, now);
                TimeoutAction::Drop
            },
        ) {
            self.deadline_token = Some(tok);
        }
    }

    fn render_bars_if_dirty(&mut self, qh: &QueueHandle<Self>) {
        let global_dirty = self.dirty;
        let oids: Vec<u32> = self.bars.keys().copied().collect();
        for oid in oids {
            if global_dirty
                && let Some(bar) = self.bars.get_mut(&oid)
            {
                bar.dirty = true;
            }
            self.render_single_bar_if_dirty(oid, qh);
        }
        self.dirty = false;
    }

    fn render_single_bar_if_dirty(&mut self, oid: u32, qh: &QueueHandle<Self>) {
        let now = Instant::now();
        let motion_scale = self.app.interaction_motion_scale();
        let app_anim = self.app.bar_is_animating();
        let (c3_sample, animating, logical_w, logical_h, scale, output_name) = {
            let Some(bar) = self.bars.get_mut(&oid) else {
                return;
            };
            let (c3_sample, c3_anim, c3_settled) = bar.c3.sample(now, motion_scale);
            let animating = app_anim || c3_anim;
            if c3_settled {
                bar.dirty = true;
            }
            if !bar.configured
                || (!bar.dirty && !animating)
                || bar.logical_w == 0
                || bar.logical_h == 0
                || bar.frame_callback_pending
            {
                return;
            }
            (
                c3_sample,
                animating,
                bar.logical_w,
                bar.logical_h,
                bar.scale,
                bar.output_name.clone(),
            )
        };

        let phys_w = ((logical_w as f32) * scale).round().max(1.0) as u32;
        let phys_h = ((logical_h as f32) * scale).round().max(1.0) as u32;

        let colors = self.app.interaction_colors(&SurfaceId::Bar);
        let root = self.app.build_bar(
            output_name.as_deref(),
            logical_w as f32,
            logical_h as f32,
            scale,
        );
        let scene = compute_scene_interactive(
            root,
            Some(logical_w as f32),
            Some(logical_h as f32),
            scale,
            c3_sample.as_interaction(colors),
            &mut self.text_engine,
        );

        let bar_geom = self.bar_geom;
        let Some(bar) = self.bars.get_mut(&oid) else {
            return;
        };
        if let Some(vp) = &bar.viewport {
            vp.set_destination(logical_w as i32, logical_h as i32);
        } else {
            bar.layer
                .wl_surface()
                .set_buffer_scale(scale.round().max(1.0) as i32);
        }
        // Sync per-island blur & click-through input regions right before Vulkan present so
        // they commit atomically on the exact same wl_surface frame with zero 1-frame lag.
        Self::sync_bar_regions_for(&self.compositor_state, bar, bar_geom, &scene.surface_regions);

        // Request next frame callback ONLY while bar animation (W4 glide or Concept 03) is active!
        if animating {
            let wl_surf = bar.layer.wl_surface();
            wl_surf.frame(qh, FrameCallbackData(wl_surf.clone()));
            bar.frame_callback_pending = true;
        }

        if let Some(gpu_surface) = &mut bar.gpu_surface {
            match self.gpu_ctx.render_commands(
                gpu_surface,
                phys_w,
                phys_h,
                &scene.commands,
                FrameTransform::default(),
                &mut self.text_engine,
            ) {
                Ok(()) => self.telemetry.record_frame(),
                Err(err) => eprintln!("[sigv-render] bar render error on output {oid}: {err}"),
            }
        }

        bar.scene = Some(scene);
        bar.dirty = false;
    }

    fn render_overlay_if_dirty(&mut self, id: &SurfaceId, qh: &QueueHandle<Self>, now: Instant) {
        let motion_scale = self.app.interaction_motion_scale();
        let (c3_sample, c3_anim, c3_settled) = {
            let Some(ov) = self.overlays.get_mut(id) else {
                return;
            };
            ov.c3.sample(now, motion_scale)
        };
        let Some(ov) = self.overlays.get_mut(id) else {
            return;
        };
        if c3_settled {
            ov.layout_dirty = true;
            ov.paint_dirty = true;
        }
        let animating = ov.spec.animating || c3_anim;
        if !ov.configured
            || (!ov.layout_dirty && !ov.paint_dirty && !animating)
            || ov.logical_w == 0
            || ov.logical_h == 0
            || ov.frame_callback_pending
        {
            return;
        }

        let logical_w = ov.logical_w;
        let logical_h = ov.logical_h;
        let scale = ov.scale;
        let transform = ov.spec.transform;
        let ime_rect = ov.spec.ime_cursor_rect;
        let need_layout = ov.last_scene.is_none()
            || ov.layout_dirty
            || c3_anim
            || (ov.spec.animating && ov.spec.relayout_while_animating);

        let new_scene = if need_layout {
            let colors = self.app.interaction_colors(id);
            let Some(root) = self
                .app
                .build_overlay(id, logical_w as f32, logical_h as f32, now)
            else {
                return;
            };
            Some(compute_scene_interactive(
                root,
                Some(logical_w as f32),
                Some(logical_h as f32),
                scale,
                c3_sample.as_interaction(colors),
                &mut self.text_engine,
            ))
        } else {
            None
        };

        let phys_w = ((logical_w as f32) * scale).round().max(1.0) as u32;
        let phys_h = ((logical_h as f32) * scale).round().max(1.0) as u32;
        let gpu_xform = transform.to_frame_transform(phys_w, phys_h, scale);

        let Some(ov) = self.overlays.get_mut(id) else {
            return;
        };
        if let Some(sc) = new_scene {
            ov.last_scene = Some(sc);
        }
        if ov.last_scene.is_none() {
            return;
        }

        if let Some(vp) = &ov.viewport {
            vp.set_destination(logical_w as i32, logical_h as i32);
        } else {
            ov.layer
                .wl_surface()
                .set_buffer_scale(scale.round().max(1.0) as i32);
        }
        Self::sync_overlay_blur(&self.compositor_state, ov);
        Self::sync_overlay_input_region(&self.compositor_state, ov);

        // Request next frame callback ONLY while this overlay's animation is active (Zero-Idle!).
        if animating {
            let wl_surf = ov.layer.wl_surface();
            wl_surf.frame(qh, FrameCallbackData(wl_surf.clone()));
            ov.frame_callback_pending = true;
        }

        let Some(scene) = ov.last_scene.as_ref() else {
            return;
        };
        if let Some(gpu_surface) = &mut ov.gpu_surface {
            match self.gpu_ctx.render_commands(
                gpu_surface,
                phys_w,
                phys_h,
                &scene.commands,
                gpu_xform,
                &mut self.text_engine,
            ) {
                Ok(()) => self.telemetry.record_frame(),
                Err(err) => eprintln!("[sigv-render] overlay {:?} render error: {err}", id),
            }
        }

        // Keep Fcitx5 candidate box locked beneath Launcher caret
        if self.ime_focused
            && let Some(rect) = ime_rect
            && ov.last_ime_rect != Some(rect)
            && let Some(ti) = &self.text_input
        {
            ti.set_cursor_rectangle(rect.0, rect.1, rect.2, rect.3);
            ti.commit();
            ov.last_ime_rect = Some(rect);
        }

        ov.layout_dirty = false;
        ov.paint_dirty = false;
    }

    fn handle_key_event(&mut self, event: KeyEvent) {
        let target_sid = if self.active_lock.is_some() {
            Some(SurfaceId::Lock)
        } else {
            self.focused_keyboard_surface.clone().or_else(|| {
                self.overlays
                    .iter()
                    .find(|(_, ov)| ov.spec.keyboard_exclusive)
                    .map(|(sid, _)| sid.clone())
            })
        };
        let Some(sid) = target_sid else {
            return;
        };
        if std::env::var_os("SIGV_DEBUG_KBD").is_some() {
            eprintln!(
                "[sigv-kbd] key surface={:?} sym=0x{:x} utf8={:?} mods=({},{},{})",
                sid,
                event.keysym.raw(),
                event.utf8,
                self.modifiers.ctrl,
                self.modifiers.shift,
                self.modifiers.alt,
            );
        }
        let key_ev = ShellKeyEvent {
            keysym: event.keysym,
            utf8: event.utf8,
            ctrl: self.modifiers.ctrl,
            shift: self.modifiers.shift,
            alt: self.modifiers.alt,
        };
        if self.app.on_key(&sid, key_ev) {
            if sid == SurfaceId::Lock && self.active_lock.is_some() {
                self.lock_dirty = true;
            } else if let Some(ov) = self.overlays.get_mut(&sid) {
                ov.layout_dirty = true;
                ov.paint_dirty = true;
                // Only refresh the bar if the key action could alter workspace/bar state,
                // never wake resting Layer::Bottom widgets on every Launcher keystroke.
                self.dirty = true;
            } else {
                self.dirty = true;
                self.overlays_dirty = true;
            }
            let qh = self.qh.clone();
            self.sync_all_surfaces(&qh, Instant::now());
        }
    }
}

/// Start the blocking event-driven Wayland shell host on the current thread.
pub fn run_wayland_shell<A: ShellApp + 'static>(
    app: A,
    wake_rx: Channel<WakeSignal>,
    telemetry: Arc<RenderTelemetry>,
) -> Result<(), WaylandError> {
    let conn = Connection::connect_to_env().map_err(|e| WaylandError::Connect(e.to_string()))?;
    let (globals, event_queue) =
        registry_queue_init::<HostState>(&conn).map_err(|e| WaylandError::Connect(e.to_string()))?;
    let qh = event_queue.handle();

    let compositor_state = CompositorState::bind(&globals, &qh)
        .map_err(|_| WaylandError::MissingGlobal("wl_compositor"))?;
    let layer_shell = LayerShell::bind(&globals, &qh)
        .map_err(|_| WaylandError::MissingGlobal("zwlr_layer_shell_v1"))?;
    let session_lock_state = SessionLockState::new(&globals, &qh);
    let shm = Shm::bind(&globals, &qh).map_err(|_| WaylandError::MissingGlobal("wl_shm"))?;
    let output_state = OutputState::new(&globals, &qh);
    let seat_state = SeatState::new(&globals, &qh);

    let bg_effect_manager = globals
        .bind::<ExtBackgroundEffectManagerV1, _, _>(&qh, 1..=1, ())
        .ok();
    let frac_scale_manager = globals
        .bind::<WpFractionalScaleManagerV1, _, _>(&qh, 1..=1, ())
        .ok();
    let viewporter = globals.bind::<WpViewporter, _, _>(&qh, 1..=1, ()).ok();
    let text_input_manager = globals
        .bind::<ZwpTextInputManagerV3, _, _>(&qh, 1..=1, ())
        .ok();
    let gamma_manager = globals
        .bind::<ZwlrGammaControlManagerV1, _, _>(&qh, 1..=1, ())
        .ok();

    let probe_surface = compositor_state.create_surface(&qh);
    let (gpu_ctx, probe_gpu_surface) = GpuContext::new(&conn, &probe_surface)?;
    drop(probe_gpu_surface);
    probe_surface.destroy();

    let mut event_loop: EventLoop<HostState> =
        EventLoop::try_new().map_err(|e| WaylandError::EventLoop(e.to_string()))?;
    let loop_handle = event_loop.handle();
    let loop_signal = event_loop.get_signal();

    let initial_geom = app.bar_geometry();
    let initial_clock_secs = app.secs_until_next_clock_tick().max(1);

    let mut state = HostState {
        conn: conn.clone(),
        registry_state: RegistryState::new(&globals),
        compositor_state,
        layer_shell,
        session_lock_state,
        shm,
        output_state,
        seat_state,
        pointer: None,
        keyboard: None,
        modifiers: Modifiers::default(),
        focused_keyboard_surface: None,
        qh: qh.clone(),
        loop_handle: loop_handle.clone(),
        loop_signal: loop_signal.clone(),
        deadline_token: None,
        bg_effect_manager,
        frac_scale_manager,
        viewporter,
        text_input_manager,
        text_input: None,
        ime_focused: false,
        ime_pending: PendingImeUpdate::default(),
        gpu_ctx,
        bars: BTreeMap::new(),
        wallpaper_surfaces: BTreeMap::new(),
        desired_wallpaper: None,
        backdrop_surfaces: BTreeMap::new(),
        desired_backdrop: None,
        last_reported_wall_sizes: Vec::new(),
        active_lock: None,
        overlays: BTreeMap::new(),
        text_engine: TextAndAtlasEngine::new(),
        bar_geom: initial_geom,
        default_scale: 1.0,
        dirty: false,
        overlays_dirty: true,
        lock_dirty: false,
        overlay_target_output: None,
        active_primary_output_id: None,
        telemetry,
        pointer_pos: (0.0, 0.0),
        active_drag: None,
        pending_long_press: None,
        next_long_press_id: 1,
        lock_c3: Concept3Tracker::default(),
        gamma_manager,
        gamma_outputs: BTreeMap::new(),
        gamma_kelvin: f64::from(crate::gamma::NEUTRAL_KELVIN),
        gamma_from: f64::from(crate::gamma::NEUTRAL_KELVIN),
        gamma_to: f64::from(crate::gamma::NEUTRAL_KELVIN),
        gamma_started: Instant::now(),
        gamma_duration_ms: 0.0,
        gamma_step_ms: 16,
        gamma_timer: None,
        gamma_warned: false,
        gamma_touched: false,
        app: Box::new(app),
    };

    state.sync_all_surfaces(&qh, Instant::now());
    eprintln!(
        "[sigv-render] Wayland shell initialized (blur={}, frac_scale={}, viewporter={}, text_input_v3={})",
        state.bg_effect_manager.is_some(),
        state.frac_scale_manager.is_some(),
        state.viewporter.is_some(),
        state.text_input_manager.is_some(),
    );
    eprintln!(
        "[sigv-render] Night Light gamma control: {}",
        if state.gamma_manager.is_some() {
            "wlr-gamma-control"
        } else {
            "unavailable (compositor has no zwlr_gamma_control_manager_v1)"
        }
    );

    let qh_wake = qh.clone();
    loop_handle
        .insert_source(wake_rx, move |ev, _, st| match ev {
            ChannelEvent::Msg(WakeSignal::Redraw) => {
                let now = Instant::now();
                st.overlay_target_output = None;
                st.app.tick(now);
                if st.app.on_tick_or_wake() {
                    st.mark_all_bars_dirty();
                    st.overlays_dirty = true;
                    st.lock_dirty = true;
                }
                st.sync_all_surfaces(&qh_wake, now);
                if st.app.should_exit() {
                    st.loop_signal.stop();
                }
            }
            ChannelEvent::Msg(WakeSignal::NightLight { temperature, fade_ms }) => {
                st.gamma_animate(temperature, fade_ms, Instant::now());
            }
            ChannelEvent::Msg(WakeSignal::Shutdown) | ChannelEvent::Closed => {
                st.loop_signal.stop();
            }
        })
        .map_err(|e| WaylandError::EventLoop(e.to_string()))?;

    // Push the persisted Night Light state into the freshly-created gamma output handles;
    // the channel message is queued here and consumed on the first loop iteration.
    let _ = state.app.on_tick_or_wake();

    // Minute-aligned single-shot clock timer (0 wakeups/s during the remaining 59 seconds)
    let qh_timer = qh.clone();
    loop_handle
        .insert_source(
            Timer::from_duration(Duration::from_secs(initial_clock_secs)),
            move |_, _, st| {
                let now = Instant::now();
                if st.app.on_tick_or_wake() {
                    st.dirty = true;
                    st.overlays_dirty = true;
                    st.lock_dirty = true;
                }
                st.sync_all_surfaces(&qh_timer, now);
                let next_secs = st.app.secs_until_next_clock_tick().max(1);
                TimeoutAction::ToDuration(Duration::from_secs(next_secs))
            },
        )
        .map_err(|e| WaylandError::EventLoop(e.to_string()))?;

    WaylandSource::new(conn, event_queue)
        .insert(loop_handle)
        .map_err(|e| WaylandError::EventLoop(e.to_string()))?;

    event_loop
        .run(None, &mut state, |st| {
            if st.app.should_exit() {
                st.loop_signal.stop();
            }
        })
        .map_err(|e| WaylandError::EventLoop(e.to_string()))?;

    Ok(())
}

/* ---------------------------------------------------------------- SCTK & Wayland Dispatch */

impl CompositorHandler for HostState {
    fn scale_factor_changed(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        let factor = (new_factor.max(1)) as f32;
        let surf_id = surface.id();
        if let Some((&oid, bar)) = self
            .bars
            .iter_mut()
            .find(|(_, b)| b.layer.wl_surface().id() == surf_id)
        {
            if bar._frac_scale.is_none() {
                bar.scale = factor;
                bar.dirty = true;
                self.default_scale = factor;
                self.app.on_surface_scale(&SurfaceId::Bar, factor);
                self.render_single_bar_if_dirty(oid, qh);
            }
        } else if let Some(ws) = self
            .wallpaper_surfaces
            .values_mut()
            .find(|w| w.layer.wl_surface().id() == surf_id)
            && ws._frac_scale.is_none()
        {
            ws.scale = factor;
            self.report_wallpaper_viewports();
            self.commit_ready_wallpapers_if_needed();
        } else if let Some(ws) = self
            .backdrop_surfaces
            .values_mut()
            .find(|w| w.layer.wl_surface().id() == surf_id)
            && ws._frac_scale.is_none()
        {
            ws.scale = factor;
            self.report_wallpaper_viewports();
            self.commit_ready_backdrops_if_needed();
        } else if let Some(lock) = &mut self.active_lock
            && let Some(entry) = lock
                .surfaces
                .iter_mut()
                .find(|e| e.lock_surface.wl_surface().id() == surf_id)
            && entry._frac_scale.is_none()
        {
            entry.scale = factor;
            entry.paint_dirty = true;
            self.render_lock_surfaces_if_dirty(qh, Instant::now());
        } else if let Some(sid) = self.surface_id_for_wl(surface)
            && let Some(ov) = self.overlays.get_mut(&sid)
            && ov._frac_scale.is_none()
        {
            ov.scale = factor;
            self.app.on_surface_scale(&sid, factor);
            ov.layout_dirty = true;
            ov.paint_dirty = true;
            self.render_overlay_if_dirty(&sid, qh, Instant::now());
        }
    }

    fn transform_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_transform: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
        let now = Instant::now();
        self.telemetry.record_wakeup();
        let surf_id = surface.id();
        if let Some(bar) = self
            .bars
            .values_mut()
            .find(|b| b.layer.wl_surface().id() == surf_id)
        {
            bar.frame_callback_pending = false;
            bar.dirty = true;
        } else if let Some(lock) = &mut self.active_lock
            && let Some(entry) = lock
                .surfaces
                .iter_mut()
                .find(|e| e.lock_surface.wl_surface().id() == surf_id)
        {
            entry.frame_callback_pending = false;
            entry.paint_dirty = true;
        } else if let Some(sid) = self.surface_id_for_wl(surface)
            && let Some(ov) = self.overlays.get_mut(&sid)
        {
            ov.frame_callback_pending = false;
            ov.paint_dirty = true;
        }
        if self.app.tick(now) {
            if self.active_lock.is_some() {
                self.lock_dirty = true;
            } else {
                if self.app.bar_is_animating() {
                    self.mark_all_bars_dirty();
                }
                for ov in self.overlays.values_mut() {
                    if ov.spec.layer != OverlayLayer::Bottom || ov.spec.animating {
                        ov.layout_dirty = true;
                        ov.paint_dirty = true;
                    }
                }
            }
        }
        self.sync_all_surfaces(qh, now);
    }

    fn surface_enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for HostState {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        if self.gamma_touched {
            self.setup_gamma_output(&output, qh);
        }
        let new_id = output.id().protocol_id();
        let primary_id = self
            .resolve_primary_output()
            .map(|o| o.id().protocol_id());
        if let Some(info) = self.output_state.info(&output)
            && let Some((w, h)) = info.logical_size
            && w > 0
            && h > 0
            && (primary_id == Some(new_id) || self.bars.is_empty())
        {
            self.app.on_primary_output_logical_size(w as u32, h as u32);
        }
        // Hotplug security: immediately cover newly connected monitors while session is locked.
        let already_covered = self
            .active_lock
            .as_ref()
            .is_some_and(|l| l.surfaces.iter().any(|s| s.output_id == new_id));
        if !already_covered
            && let Some(session_lock) = self.active_lock.as_ref().map(|l| l.session_lock.clone())
        {
            let is_primary = primary_id == Some(new_id)
                || self
                    .active_lock
                    .as_ref()
                    .is_none_or(|l| l.surfaces.is_empty());
            let entry = self.create_lock_surface_entry(&session_lock, output, is_primary, qh);
            if let Some(lock) = &mut self.active_lock {
                lock.surfaces.push(entry);
            }
            if self.rebalance_lock_primary() {
                self.render_lock_surfaces_if_dirty(qh, Instant::now());
            }
            let _ = self.conn.flush();
            return;
        }
        self.sync_all_surfaces(qh, Instant::now());
    }
    fn update_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        let oid = output.id().protocol_id();
        self.app.on_outputs_changed();
        let primary_id = self
            .resolve_primary_output()
            .map(|o| o.id().protocol_id());
        if let Some(info) = self.output_state.info(&output) {
            if let Some(bar) = self.bars.get_mut(&oid)
                && bar.output_name != info.name
            {
                bar.output_name = info.name.clone();
                bar.dirty = true;
            }
            if let Some((w, h)) = info.logical_size
                && w > 0
                && h > 0
                && primary_id == Some(oid)
            {
                self.app.on_primary_output_logical_size(w as u32, h as u32);
            }
        }
        self.rebalance_lock_primary();
        // Mode/transform/scale changes can invalidate an existing gamma ramp; reapply if warm.
        self.gamma_apply_current();
        self.sync_all_surfaces(qh, Instant::now());
    }
    fn output_destroyed(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        let dead_id = output.id().protocol_id();
        self.bars.remove(&dead_id);
        self.wallpaper_surfaces.remove(&dead_id);
        self.backdrop_surfaces.remove(&dead_id);
        if self.overlay_target_output == Some(dead_id) {
            self.overlay_target_output = None;
        }
        if let Some(out) = self.gamma_outputs.remove(&dead_id) {
            out.control.destroy();
        }
        if let Some(lock) = &mut self.active_lock {
            lock.surfaces.retain(|s| s.output_id != dead_id);
        }
        self.rebalance_lock_primary();
        self.report_wallpaper_viewports();
        if self.active_lock.is_some() {
            self.render_lock_surfaces_if_dirty(qh, Instant::now());
        }
        let _ = self.conn.flush();
    }
}

impl SessionLockHandler for HostState {
    fn locked(&mut self, _conn: &Connection, qh: &QueueHandle<Self>, _session_lock: SessionLock) {
        if let Some(lock) = &mut self.active_lock {
            lock.locked_ack = true;
        }
        self.app.on_session_lock_status(true, false);
        self.lock_dirty = true;
        self.sync_all_surfaces(qh, Instant::now());
    }

    fn finished(&mut self, _conn: &Connection, qh: &QueueHandle<Self>, _session_lock: SessionLock) {
        if let Some(lock) = self.active_lock.take() {
            // Protocol: after `finished`, client MUST destroy (never `unlock_and_destroy`).
            lock.teardown_without_unlock();
        }
        self.app.on_session_lock_status(false, true);
        self.sync_all_surfaces(qh, Instant::now());
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _serial: u32,
    ) {
        let wl_id = surface.wl_surface().id();
        if let Some(lock) = &mut self.active_lock
            && let Some(entry) = lock
                .surfaces
                .iter_mut()
                .find(|e| e.lock_surface.wl_surface().id() == wl_id)
        {
            if configure.new_size.0 > 0 {
                entry.logical_w = configure.new_size.0;
            }
            if configure.new_size.1 > 0 {
                entry.logical_h = configure.new_size.1;
            }
            entry.configured = true;
            entry.paint_dirty = true;
            self.render_lock_surfaces_if_dirty(qh, Instant::now());
            let _ = self.conn.flush();
        }
    }
}

impl ShmHandler for HostState {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl LayerShellHandler for HostState {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, layer: &LayerSurface) {
        let wl_id = layer.wl_surface().id();
        if let Some(&oid) = self
            .bars
            .iter()
            .find(|(_, b)| b.layer.wl_surface().id() == wl_id)
            .map(|(k, _)| k)
        {
            self.bars.remove(&oid);
        } else if let Some(&oid) = self
            .wallpaper_surfaces
            .iter()
            .find(|(_, w)| w.layer.wl_surface().id() == wl_id)
            .map(|(k, _)| k)
        {
            self.wallpaper_surfaces.remove(&oid);
            self.report_wallpaper_viewports();
        } else if let Some(&oid) = self
            .backdrop_surfaces
            .iter()
            .find(|(_, w)| w.layer.wl_surface().id() == wl_id)
            .map(|(k, _)| k)
        {
            self.backdrop_surfaces.remove(&oid);
            self.report_wallpaper_viewports();
        } else if let Some(sid) = self.surface_id_for_wl(layer.wl_surface()) {
            self.overlays.remove(&sid);
        }
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        let wl_id = layer.wl_surface().id();
        if let Some(&oid) = self
            .bars
            .iter()
            .find(|(_, b)| b.layer.wl_surface().id() == wl_id)
            .map(|(k, _)| k)
        {
            let w = if configure.new_size.0 > 0 {
                configure.new_size.0
            } else {
                self.bar_geom.left_width_px
            };
            let h = if configure.new_size.1 > 0 {
                configure.new_size.1
            } else {
                self.bar_geom.height_px
            };
            if let Some(bar) = self.bars.get_mut(&oid) {
                bar.logical_w = w;
                bar.logical_h = h;
                bar.configured = true;
                bar.dirty = true;
            }
            self.render_single_bar_if_dirty(oid, qh);
        } else if let Some((&oid, ws)) = self
            .wallpaper_surfaces
            .iter_mut()
            .find(|(_, w)| w.layer.wl_surface().id() == wl_id)
            && configure.new_size.0 > 0
            && configure.new_size.1 > 0
        {
            ws.logical_w = configure.new_size.0;
            ws.logical_h = configure.new_size.1;
            ws.configured = true;
            let (lw, lh) = (ws.logical_w, ws.logical_h);
            let is_primary = self
                .resolve_primary_output()
                .is_none_or(|o| o.id().protocol_id() == oid);
            if is_primary {
                self.app.on_primary_output_logical_size(lw, lh);
            }
            self.report_wallpaper_viewports();
            self.commit_ready_wallpapers_if_needed();
        } else if let Some(ws) = self
            .backdrop_surfaces
            .values_mut()
            .find(|w| w.layer.wl_surface().id() == wl_id)
            && configure.new_size.0 > 0
            && configure.new_size.1 > 0
        {
            ws.logical_w = configure.new_size.0;
            ws.logical_h = configure.new_size.1;
            ws.configured = true;
            self.report_wallpaper_viewports();
            self.commit_ready_backdrops_if_needed();
        } else if let Some(sid) = self.surface_id_for_wl(layer.wl_surface())
            && let Some(ov) = self.overlays.get_mut(&sid)
        {
            if configure.new_size.0 > 0 {
                ov.logical_w = configure.new_size.0;
            }
            if configure.new_size.1 > 0 {
                ov.logical_h = configure.new_size.1;
            }
            ov.configured = true;
            ov.layout_dirty = true;
            ov.paint_dirty = true;
            self.render_overlay_if_dirty(&sid, qh, Instant::now());
        }
    }
}

impl SeatHandler for HostState {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer
            && self.pointer.is_none()
            && let Ok(ptr) = self.seat_state.get_pointer(qh, &seat)
        {
            self.pointer = Some(ptr);
        }
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            match self.seat_state.get_keyboard_with_repeat(
                qh,
                &seat,
                None,
                self.loop_handle.clone(),
                Box::new(|st: &mut HostState, _kb, ev| {
                    st.handle_key_event(ev);
                }),
            ) {
                Ok(kb) => {
                    self.keyboard = Some(kb);
                }
                Err(err) => {
                    eprintln!("[sigv-kbd] failed to bind wl_keyboard: {err}");
                }
            }
            if self.text_input.is_none()
                && let Some(mgr) = &self.text_input_manager
            {
                self.text_input = Some(mgr.get_text_input(&seat, qh, ()));
            }
        }
    }

    fn remove_capability(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer
            && let Some(ptr) = self.pointer.take()
        {
            ptr.release();
        }
        if capability == Capability::Keyboard {
            if let Some(kb) = self.keyboard.take() {
                kb.release();
            }
            if let Some(ti) = self.text_input.take() {
                ti.destroy();
            }
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for HostState {
    fn update_keymap(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _keymap: Keymap<'_>,
    ) {
        eprintln!("[sigv-kbd] XKB keymap loaded");
    }

    fn enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _serial: u32,
        _raw: &[u32],
        _keysyms: &[Keysym],
    ) {
        self.focused_keyboard_surface = self.surface_id_for_wl(surface);
        self.modifiers = Modifiers::default();
        eprintln!("[sigv-kbd] enter surface={:?}", self.focused_keyboard_surface);
    }

    fn leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _surface: &wl_surface::WlSurface,
        _serial: u32,
    ) {
        self.focused_keyboard_surface = None;
        self.modifiers = Modifiers::default();
        eprintln!("[sigv-kbd] leave");
    }

    fn press_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        event: KeyEvent,
    ) {
        self.handle_key_event(event);
    }

    fn repeat_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        event: KeyEvent,
    ) {
        self.handle_key_event(event);
    }

    fn release_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        _event: KeyEvent,
    ) {
    }

    fn update_modifiers(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        modifiers: Modifiers,
        _raw_modifiers: RawModifiers,
        _layout: u32,
    ) {
        self.modifiers = modifiers;
    }
}

impl PointerHandler for HostState {
    fn pointer_frame(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        _pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        let mut needs_sync = false;
        for ev in events {
            let Some((sid, bar_oid)) = self.surface_target_for_wl(&ev.surface) else {
                continue;
            };
            let (x, y) = (ev.position.0 as f32, ev.position.1 as f32);
            self.pointer_pos = (x, y);

            let bar_out_name = if sid == SurfaceId::Bar {
                bar_oid
                    .and_then(|oid| self.bars.get(&oid))
                    .and_then(|b| b.output_name.clone())
            } else {
                None
            };
            if sid == SurfaceId::Bar {
                self.app.set_active_bar_output(bar_out_name.as_deref());
            }

            let hit_for = |state: &HostState,
                           s: &SurfaceId,
                           oid_opt: Option<u32>,
                           wl: &wl_surface::WlSurface,
                           px: f32,
                           py: f32|
             -> Option<(WidgetId, LogicalRect)> {
                if *s == SurfaceId::Bar {
                    oid_opt
                        .and_then(|oid| state.bars.get(&oid))
                        .and_then(|b| b.scene.as_ref())
                        .and_then(|sc| sc.hit_test_with_rect(px, py))
                        .map(|(w, r)| (w.clone(), r))
                } else if *s == SurfaceId::Lock
                    && let Some(lock) = &state.active_lock
                {
                    lock.surfaces
                        .iter()
                        .find(|e| e.lock_surface.wl_surface().id() == wl.id())
                        .and_then(|e| e.last_scene.as_ref())
                        .and_then(|sc| sc.hit_test_with_rect(px, py))
                        .map(|(w, r)| (w.clone(), r))
                } else {
                    state
                        .overlays
                        .get(s)
                        .and_then(|ov| ov.last_scene.as_ref())
                        .and_then(|sc| sc.hit_test_with_rect(px, py))
                        .map(|(w, r)| (w.clone(), r))
                }
            };

            match ev.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(lp) = self.pending_long_press.as_mut()
                        && lp.surface == sid
                    {
                        let dx = x - lp.press_pos.0;
                        let dy = y - lp.press_pos.1;
                        let moved = (dx * dx + dy * dy).sqrt();
                        if lp.is_slider {
                            if moved >= LONG_PRESS_DRAG_PX
                                && let Some(cancelled) = self.pending_long_press.take()
                            {
                                if let Some(tok) = cancelled.token {
                                    self.loop_handle.remove(tok);
                                }
                                let frac = ((x - cancelled.rect.x) / cancelled.rect.w.max(1.0))
                                    .clamp(0.0, 1.0);
                                self.active_drag = Some((
                                    cancelled.surface.clone(),
                                    cancelled.widget.clone(),
                                    cancelled.rect,
                                ));
                                if self.app.on_interaction(ShellInteraction::Drag {
                                    surface: cancelled.surface.clone(),
                                    widget: cancelled.widget,
                                    fraction_x: frac,
                                }) {
                                    self.dirty = true;
                                    if let Some(ov) = self.overlays.get_mut(&cancelled.surface) {
                                        ov.layout_dirty = true;
                                        ov.paint_dirty = true;
                                    }
                                    needs_sync = true;
                                }
                                continue;
                            }
                        } else {
                            // For non-slider tiles (Wi-Fi, Bluetooth, etc.): slight pointer jitter
                            // cancels the long-press timer but preserves Click on release as long
                            // as the cursor remains inside the tile rectangle.
                            let inside = x >= lp.rect.x
                                && x <= lp.rect.x + lp.rect.w
                                && y >= lp.rect.y
                                && y <= lp.rect.y + lp.rect.h;
                            if !inside {
                                if let Some(cancelled) = self.pending_long_press.take()
                                    && let Some(tok) = cancelled.token
                                {
                                    self.loop_handle.remove(tok);
                                }
                            } else if moved >= LONG_PRESS_DRAG_PX * 2.0
                                && let Some(tok) = lp.token.take()
                            {
                                self.loop_handle.remove(tok);
                            }
                        }
                    }
                    if let Some((drag_sid, drag_wid, drag_rect)) = self.active_drag.clone()
                        && drag_sid == sid
                    {
                        let frac = ((x - drag_rect.x) / drag_rect.w.max(1.0)).clamp(0.0, 1.0);
                        if self.app.on_interaction(ShellInteraction::Drag {
                            surface: sid.clone(),
                            widget: drag_wid,
                            fraction_x: frac,
                        }) {
                            self.dirty = true;
                            if let Some(ov) = self.overlays.get_mut(&sid) {
                                ov.layout_dirty = true;
                                ov.paint_dirty = true;
                            }
                            needs_sync = true;
                        }
                        continue;
                    }
                    let hit = hit_for(self, &sid, bar_oid, &ev.surface, x, y).map(|(w, _)| w);
                    let now = Instant::now();
                    let motion_scale = self.app.interaction_motion_scale();
                    let changed = if sid == SurfaceId::Bar {
                        if let Some(oid) = bar_oid
                            && let Some(bar) = self.bars.get_mut(&oid)
                            && bar.c3.on_hover(hit.clone(), now, motion_scale)
                        {
                            bar.dirty = true;
                            true
                        } else {
                            false
                        }
                    } else if sid == SurfaceId::Lock && self.active_lock.is_some() {
                        if self.lock_c3.on_hover(hit.clone(), now, motion_scale) {
                            self.lock_dirty = true;
                            true
                        } else {
                            false
                        }
                    } else if let Some(ov) = self.overlays.get_mut(&sid) {
                        if ov.c3.on_hover(hit.clone(), now, motion_scale) {
                            ov.layout_dirty = true;
                            ov.paint_dirty = true;
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    if changed {
                        let _ = self.app.on_interaction(ShellInteraction::Hover {
                            surface: sid,
                            widget: hit,
                        });
                        needs_sync = true;
                    }
                }
                PointerEventKind::Leave { .. } => {
                    self.active_drag = None;
                    if let Some(cancelled) = self.pending_long_press.take()
                        && let Some(tok) = cancelled.token
                    {
                        self.loop_handle.remove(tok);
                    }
                    let now = Instant::now();
                    let motion_scale = self.app.interaction_motion_scale();
                    let changed = if sid == SurfaceId::Bar {
                        if let Some(oid) = bar_oid
                            && let Some(bar) = self.bars.get_mut(&oid)
                            && bar.c3.on_leave(now, motion_scale)
                        {
                            bar.dirty = true;
                            true
                        } else {
                            false
                        }
                    } else if sid == SurfaceId::Lock && self.active_lock.is_some() {
                        if self.lock_c3.on_leave(now, motion_scale) {
                            self.lock_dirty = true;
                            true
                        } else {
                            false
                        }
                    } else if let Some(ov) = self.overlays.get_mut(&sid) {
                        if ov.c3.on_leave(now, motion_scale) {
                            ov.layout_dirty = true;
                            ov.paint_dirty = true;
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    if changed {
                        let _ = self.app.on_interaction(ShellInteraction::Hover {
                            surface: sid,
                            widget: None,
                        });
                        needs_sync = true;
                    }
                }
                PointerEventKind::Press { button: 0x110, .. } => {
                    if sid == SurfaceId::Lock
                        && let Some(clicked_oid) = bar_oid
                        && let Some(lock) = &mut self.active_lock
                        && lock
                            .surfaces
                            .iter()
                            .any(|e| e.output_id == clicked_oid && !e.is_primary)
                    {
                        for entry in &mut lock.surfaces {
                            let next = entry.output_id == clicked_oid;
                            if entry.is_primary != next {
                                entry.is_primary = next;
                                entry.paint_dirty = true;
                            }
                        }
                        self.lock_dirty = true;
                        needs_sync = true;
                    }
                    if let Some(prev) = self.pending_long_press.take()
                        && let Some(tok) = prev.token
                    {
                        self.loop_handle.remove(tok);
                    }
                    if let Some((widget, rect)) = hit_for(self, &sid, bar_oid, &ev.surface, x, y) {
                        let now = Instant::now();
                        let motion_scale = self.app.interaction_motion_scale();
                        let is_slider = matches!(
                            widget,
                            WidgetId::ControlSlider(_)
                                | WidgetId::MediaSeek
                                | WidgetId::WidgetMediaSeek
                        );
                        if supports_long_press(&widget) {
                            // Provide immediate Concept 03 tactile press feedback on tiles, while
                            // deferring Click/Drag-tap until release (< 420ms) so holding 420ms
                            // triggers LongPress without accidentally toggling Wi-Fi/BT or volume.
                            if !is_slider {
                                if let Some(ov) = self.overlays.get_mut(&sid) {
                                    ov.c3.on_press(widget.clone(), now, motion_scale);
                                    ov.layout_dirty = true;
                                    ov.paint_dirty = true;
                                }
                                needs_sync = true;
                            }
                            let lp_id = self.next_long_press_id;
                            self.next_long_press_id = self.next_long_press_id.wrapping_add(1);
                            let qh_lp = qh.clone();
                            if let Ok(token) = self.loop_handle.insert_source(
                                Timer::from_duration(Duration::from_millis(LONG_PRESS_MS)),
                                move |_, _, st| {
                                    if let Some(lp) = st.pending_long_press.take()
                                        && lp.id == lp_id
                                    {
                                        st.active_drag = None;
                                        if st.app.on_interaction(ShellInteraction::LongPress {
                                            surface: lp.surface,
                                            widget: lp.widget,
                                        }) {
                                            st.dirty = true;
                                            st.overlays_dirty = true;
                                            st.lock_dirty = true;
                                            st.sync_all_surfaces(&qh_lp, Instant::now());
                                        }
                                    }
                                    TimeoutAction::Drop
                                },
                            ) {
                                self.pending_long_press = Some(PendingLongPress {
                                    id: lp_id,
                                    token: Some(token),
                                    surface: sid,
                                    widget,
                                    rect,
                                    press_pos: (x, y),
                                    is_slider,
                                });
                            }
                        } else if is_slider {
                            let frac = ((x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
                            self.active_drag = Some((sid.clone(), widget.clone(), rect));
                            if self.app.on_interaction(ShellInteraction::Drag {
                                surface: sid.clone(),
                                widget,
                                fraction_x: frac,
                            }) {
                                self.dirty = true;
                                if let Some(ov) = self.overlays.get_mut(&sid) {
                                    ov.layout_dirty = true;
                                    ov.paint_dirty = true;
                                }
                                needs_sync = true;
                            }
                        } else {
                            // Locked Concept 03 · Offset Wireframe Snap (80ms snap + 140ms micro-flash).
                            if sid == SurfaceId::Bar {
                                if let Some(oid) = bar_oid {
                                    self.overlay_target_output = Some(oid);
                                    if let Some(out) = self.output_by_id(oid)
                                        && let Some(info) = self.output_state.info(&out)
                                        && let Some((lw, lh)) = info.logical_size
                                        && lw > 0
                                        && lh > 0
                                    {
                                        self.app.on_output_logical_size(lw as u32, lh as u32);
                                    }
                                    if let Some(bar) = self.bars.get_mut(&oid) {
                                        bar.c3.on_press(widget.clone(), now, motion_scale);
                                        bar.dirty = true;
                                    }
                                }
                            } else if sid == SurfaceId::Lock && self.active_lock.is_some() {
                                self.lock_c3.on_press(widget.clone(), now, motion_scale);
                                self.lock_dirty = true;
                            } else if let Some(ov) = self.overlays.get_mut(&sid) {
                                ov.c3.on_press(widget.clone(), now, motion_scale);
                                ov.layout_dirty = true;
                                ov.paint_dirty = true;
                            }
                            needs_sync = true;
                            if self
                                .app
                                .on_interaction(ShellInteraction::Click { surface: sid, widget })
                            {
                                self.mark_all_bars_dirty();
                                self.overlays_dirty = true;
                                self.lock_dirty = true;
                            }
                        }
                    }
                }
                PointerEventKind::Press { button: 0x111, .. } => {
                    if let Some((widget, _)) = hit_for(self, &sid, bar_oid, &ev.surface, x, y)
                        && self
                            .app
                            .on_interaction(ShellInteraction::SecondaryClick { surface: sid, widget })
                    {
                        self.mark_all_bars_dirty();
                        self.overlays_dirty = true;
                        self.lock_dirty = true;
                        needs_sync = true;
                    }
                }
                PointerEventKind::Press { button: 0x112, .. } => {
                    if let Some((widget, _)) = hit_for(self, &sid, bar_oid, &ev.surface, x, y)
                        && self
                            .app
                            .on_interaction(ShellInteraction::MiddleClick { surface: sid, widget })
                    {
                        self.mark_all_bars_dirty();
                        self.overlays_dirty = true;
                        self.lock_dirty = true;
                        needs_sync = true;
                    }
                }
                PointerEventKind::Release { button: 0x110, .. } => {
                    self.active_drag = None;
                    if let Some(lp) = self.pending_long_press.take() {
                        if let Some(tok) = lp.token {
                            self.loop_handle.remove(tok);
                        }
                        if lp.is_slider {
                            let frac =
                                ((x - lp.rect.x) / lp.rect.w.max(1.0)).clamp(0.0, 1.0);
                            if self.app.on_interaction(ShellInteraction::Drag {
                                surface: lp.surface.clone(),
                                widget: lp.widget,
                                fraction_x: frac,
                            }) {
                                self.dirty = true;
                                if let Some(ov) = self.overlays.get_mut(&lp.surface) {
                                    ov.layout_dirty = true;
                                    ov.paint_dirty = true;
                                }
                                needs_sync = true;
                            }
                        } else if self.app.on_interaction(ShellInteraction::Click {
                            surface: lp.surface,
                            widget: lp.widget,
                        }) {
                            self.dirty = true;
                            self.overlays_dirty = true;
                            self.lock_dirty = true;
                            needs_sync = true;
                        }
                    }
                    let now = Instant::now();
                    let motion_scale = self.app.interaction_motion_scale();
                    for bar in self.bars.values_mut() {
                        if bar.c3.on_release(now, motion_scale) {
                            bar.dirty = true;
                            needs_sync = true;
                        }
                    }
                    if self.lock_c3.on_release(now, motion_scale) {
                        self.lock_dirty = true;
                        needs_sync = true;
                    }
                    for ov in self.overlays.values_mut() {
                        if ov.c3.on_release(now, motion_scale) {
                            ov.layout_dirty = true;
                            ov.paint_dirty = true;
                            needs_sync = true;
                        }
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    // Normalize into logical pixels: 1 discrete mouse wheel detent = 48px,
                    // high-res wheel scales proportionally, and touchpad uses 2.2x responsive gain.
                    let delta = if vertical.discrete != 0 {
                        f64::from(vertical.discrete) * 48.0
                    } else if vertical.value120 != 0 {
                        (f64::from(vertical.value120) / 120.0) * 48.0
                    } else {
                        vertical.absolute * 2.2
                    };
                    if delta.abs() > 0.01 {
                        let target = hit_for(
                            self,
                            &sid,
                            bar_oid,
                            &ev.surface,
                            self.pointer_pos.0,
                            self.pointer_pos.1,
                        )
                        .map(|(w, _)| w);
                        if self.app.on_interaction(ShellInteraction::Scroll {
                            surface: sid.clone(),
                            target,
                            delta_y: delta,
                        }) {
                            self.mark_all_bars_dirty();
                            if let Some(ov) = self.overlays.get_mut(&sid) {
                                ov.layout_dirty = true;
                                ov.paint_dirty = true;
                            }
                            needs_sync = true;
                        }
                    }
                }
                _ => {}
            }
        }

        if needs_sync {
            self.sync_all_surfaces(qh, Instant::now());
        }
    }
}

delegate_registry!(HostState);

impl ProvidesRegistryState for HostState {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

smithay_client_toolkit::delegate_dispatch2!(HostState);

impl Dispatch<ExtBackgroundEffectManagerV1, ()> for HostState {
    fn event(
        _: &mut Self,
        _: &ExtBackgroundEffectManagerV1,
        _: <ExtBackgroundEffectManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtBackgroundEffectSurfaceV1, ()> for HostState {
    fn event(
        _: &mut Self,
        _: &ExtBackgroundEffectSurfaceV1,
        _: <ExtBackgroundEffectSurfaceV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrGammaControlManagerV1, ()> for HostState {
    fn event(
        _: &mut Self,
        _: &ZwlrGammaControlManagerV1,
        _: <ZwlrGammaControlManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrGammaControlV1, u32> for HostState {
    fn event(
        state: &mut Self,
        _: &ZwlrGammaControlV1,
        event: gamma_control::Event,
        output_id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            gamma_control::Event::GammaSize { size } => {
                if size == 0 {
                    // Output currently has no CRTC; keep the controller and retry on next size.
                    if let Some(out) = state.gamma_outputs.get_mut(output_id) {
                        out.ramp_size = 0;
                    }
                    return;
                }
                if let Some(out) = state.gamma_outputs.get_mut(output_id) {
                    out.ramp_size = size;
                }
                state.gamma_apply_current();
            }
            gamma_control::Event::Failed => {
                state.gamma_outputs.remove(output_id);
                if !state.gamma_warned {
                    eprintln!("[sigv-render] Night Light gamma control failed for output {output_id}");
                    state.gamma_warned = true;
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<WpFractionalScaleManagerV1, ()> for HostState {
    fn event(
        _: &mut Self,
        _: &WpFractionalScaleManagerV1,
        _: <WpFractionalScaleManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpFractionalScaleV1, ScaleTarget> for HostState {
    fn event(
        state: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        target: &ScaleTarget,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            let new_scale = (scale as f32 / 120.0).clamp(0.5, 4.0);
            match target {
                ScaleTarget::Bar(oid) => {
                    if let Some(bar) = state.bars.get_mut(oid)
                        && (new_scale - bar.scale).abs() > 0.001
                    {
                        bar.scale = new_scale;
                        bar.dirty = true;
                        state.default_scale = new_scale;
                        state.app.on_surface_scale(&SurfaceId::Bar, new_scale);
                        state.render_single_bar_if_dirty(*oid, qh);
                    }
                }
                ScaleTarget::Wallpaper(oid) => {
                    if let Some(ws) = state.wallpaper_surfaces.get_mut(oid)
                        && (new_scale - ws.scale).abs() > 0.001
                    {
                        ws.scale = new_scale;
                        state.report_wallpaper_viewports();
                        state.commit_ready_wallpapers_if_needed();
                    }
                }
                ScaleTarget::Backdrop(oid) => {
                    if let Some(ws) = state.backdrop_surfaces.get_mut(oid)
                        && (new_scale - ws.scale).abs() > 0.001
                    {
                        ws.scale = new_scale;
                        state.report_wallpaper_viewports();
                        state.commit_ready_backdrops_if_needed();
                    }
                }
                ScaleTarget::Overlay(sid) => {
                    if let Some(ov) = state.overlays.get_mut(sid)
                        && (new_scale - ov.scale).abs() > 0.001
                    {
                        ov.scale = new_scale;
                        state.app.on_surface_scale(sid, new_scale);
                        ov.layout_dirty = true;
                        ov.paint_dirty = true;
                        let sid_owned = sid.clone();
                        state.render_overlay_if_dirty(&sid_owned, qh, Instant::now());
                    }
                }
                ScaleTarget::Lock(output_id) => {
                    if let Some(lock) = &mut state.active_lock
                        && let Some(entry) = lock.surfaces.iter_mut().find(|e| e.output_id == *output_id)
                        && (new_scale - entry.scale).abs() > 0.001
                    {
                        entry.scale = new_scale;
                        entry.paint_dirty = true;
                        state.render_lock_surfaces_if_dirty(qh, Instant::now());
                    }
                }
            }
        }
    }
}

impl Dispatch<WpViewporter, ()> for HostState {
    fn event(
        _: &mut Self,
        _: &WpViewporter,
        _: <WpViewporter as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpViewport, ()> for HostState {
    fn event(
        _: &mut Self,
        _: &WpViewport,
        _: <WpViewport as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpTextInputManagerV3, ()> for HostState {
    fn event(
        _: &mut Self,
        _: &ZwpTextInputManagerV3,
        _: <ZwpTextInputManagerV3 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpTextInputV3, ()> for HostState {
    fn event(
        state: &mut Self,
        proxy: &ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            zwp_text_input_v3::Event::Enter { surface } => {
                if state.surface_id_for_wl(&surface) != Some(SurfaceId::Launcher) {
                    return;
                }
                state.ime_focused = true;
                state.ime_pending = PendingImeUpdate::default();
                proxy.enable();
                proxy.set_content_type(ContentHint::None, ContentPurpose::Normal);
                if let Some(ov) = state.overlays.get_mut(&SurfaceId::Launcher)
                    && let Some(rect) = ov.spec.ime_cursor_rect
                {
                    proxy.set_cursor_rectangle(rect.0, rect.1, rect.2, rect.3);
                    ov.last_ime_rect = Some(rect);
                }
                proxy.commit();
            }
            zwp_text_input_v3::Event::Leave { .. } => {
                state.ime_focused = false;
                state.ime_pending = PendingImeUpdate::default();
                proxy.disable();
                proxy.commit();
                if state.app.on_ime_done(PendingImeUpdate::default()) {
                    state.overlays_dirty = true;
                    state.sync_all_surfaces(qh, Instant::now());
                }
            }
            zwp_text_input_v3::Event::PreeditString {
                text,
                cursor_begin,
                cursor_end,
            } => {
                state.ime_pending.preedit_updated = true;
                state.ime_pending.preedit = text.map(|t| PreeditState {
                    text: t,
                    cursor_begin: cursor_begin.max(0) as usize,
                    cursor_end: cursor_end.max(0) as usize,
                });
            }
            zwp_text_input_v3::Event::CommitString { text } => {
                state.ime_pending.commit = text;
            }
            zwp_text_input_v3::Event::DeleteSurroundingText {
                before_length,
                after_length,
            } => {
                state.ime_pending.delete_before = before_length;
                state.ime_pending.delete_after = after_length;
            }
            zwp_text_input_v3::Event::Done { serial: _ } => {
                let pending = std::mem::take(&mut state.ime_pending);
                if state.app.on_ime_done(pending) {
                    state.overlays_dirty = true;
                    state.sync_all_surfaces(qh, Instant::now());
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod wallpaper_copy_tests {
    use super::copy_wallpaper_pixels;

    #[test]
    fn slot_padding_is_not_written_into() {
        // 1921x1080x4 = 8_298_720; SlotPool rounds the slot up to 8_298_752.
        let bytes = vec![0xAB; 8_298_720];
        let mut canvas = vec![0u8; 8_298_752];
        assert!(copy_wallpaper_pixels(&mut canvas, &bytes));
        assert_eq!(canvas[8_298_719], 0xAB);
        assert_eq!(&canvas[8_298_720..], &[0u8; 32]);
    }

    #[test]
    fn short_canvas_is_rejected_instead_of_panicking() {
        let bytes = vec![1u8; 64];
        let mut canvas = vec![0u8; 63];
        assert!(!copy_wallpaper_pixels(&mut canvas, &bytes));
    }
}
