//! Wayland `zwlr_layer_shell_v1` + `ext_background_effect_v1` + `wp_fractional_scale_v1`
//! + `wp_viewporter` + zero-GPU `wl_shm` `Layer::Background` wallpaper host.
//!
//! Runs on `calloop` with strict Zero-Idle frame gating.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use calloop::channel::{Channel, Event as ChannelEvent};
use calloop::timer::{TimeoutAction, Timer};
use calloop::{EventLoop, LoopSignal};
use calloop_wayland_source::WaylandSource;
use sigv_config::BarEdge;
use sigv_motion::ZeroIdleGate;
use smithay_client_toolkit::compositor::{
    CompositorHandler, CompositorState, FrameCallbackData, Region,
};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind, PointerHandler};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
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
use wayland_client::protocol::{wl_output, wl_pointer, wl_seat, wl_shm, wl_surface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1,
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
};
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};

use crate::atlas::TextAndAtlasEngine;
use crate::gpu::{GpuContext, GpuError, GpuSurface};
use crate::layout::{ComputedScene, Element, WidgetId, compute_scene};

/// Pre-rasterized `Xrgb8888` wallpaper buffer prepared off the main Wayland thread.
#[derive(Clone)]
pub struct ReadyWallpaper {
    pub path: PathBuf,
    pub phys_w: u32,
    pub phys_h: u32,
    pub xrgb8888: Arc<Vec<u8>>,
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

/// Signal sent from background threads (IPC, inotify, Niri EventStream) to wake the Wayland loop.
#[derive(Debug, Clone, Copy)]
pub enum WakeSignal {
    Redraw,
    Shutdown,
}

/// Active `sigv-bar` geometry and blur material configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarGeometry {
    pub edge: BarEdge,
    pub height_px: u32,
    pub left_width_px: u32,
    pub blur_enabled: bool,
}

/// Pointer interaction routed from the Wayland seat back into the application state.
#[derive(Debug, Clone)]
pub enum ShellInteraction {
    Click(WidgetId),
    Scroll {
        target: Option<WidgetId>,
        delta_y: f64,
    },
}

/// Application state trait consumed by `WaylandShellHost`.
pub trait ShellApp {
    fn bar_geometry(&self) -> BarGeometry;
    /// Return `Some(path)` when SIGV should manage a built-in `Layer::Background` surface.
    fn builtin_wallpaper_path(&self) -> Option<PathBuf>;
    /// Notify the app of the wallpaper surface's physical pixel dimensions so background decoding
    /// rasterizes exact output dimensions without blocking the Wayland thread.
    fn on_wallpaper_viewport_size(&mut self, phys_w: u32, phys_h: u32);
    /// Return the latest ready-to-commit `Xrgb8888` wallpaper buffer prepared by the worker thread.
    fn ready_wallpaper(&self) -> Option<ReadyWallpaper>;
    fn build_bar(&self, logical_w: f32, logical_h: f32, scale: f32) -> Element;
    fn on_interaction(&mut self, event: ShellInteraction) -> bool;
    /// Called on wakeups and minute boundaries; return `true` if UI state changed.
    fn on_tick_or_wake(&mut self) -> bool;
    fn secs_until_next_clock_tick(&self) -> u64;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScaleTarget {
    Bar,
    Wallpaper,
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
}

impl Drop for WallpaperSurface {
    fn drop(&mut self) {
        if let Some(vp) = self.viewport.take() {
            vp.destroy();
        }
    }
}

struct HostState {
    conn: Connection,
    registry_state: RegistryState,
    compositor_state: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    output_state: OutputState,
    seat_state: SeatState,
    pointer: Option<wl_pointer::WlPointer>,
    loop_signal: LoopSignal,

    // Wayland extensions for sharp fractional scaling and Niri 26.04 native blur
    bg_effect_manager: Option<ExtBackgroundEffectManagerV1>,
    bg_effect_surface: Option<ExtBackgroundEffectSurfaceV1>,
    frac_scale_manager: Option<WpFractionalScaleManagerV1>,
    _bar_frac_scale: Option<WpFractionalScaleV1>,
    viewporter: Option<WpViewporter>,
    bar_viewport: Option<WpViewport>,

    // Backing GPU & bar surface state (strictly drop `gpu_surface` before `bar_layer`!)
    gpu_ctx: GpuContext,
    gpu_surface: Option<GpuSurface>,
    bar_layer: LayerSurface,
    wallpaper_surface: Option<WallpaperSurface>,
    desired_wallpaper: Option<PathBuf>,
    text_engine: TextAndAtlasEngine,

    // Logical / fractional geometry & interaction tracking
    bar_geom: BarGeometry,
    logical_w: u32,
    logical_h: u32,
    scale: f32,
    configured: bool,
    dirty: bool,
    frame_callback_pending: bool,
    idle_gate: ZeroIdleGate,
    telemetry: Arc<RenderTelemetry>,
    last_scene: Option<ComputedScene>,
    pointer_pos: (f32, f32),
    hovered: Option<WidgetId>,
    app: Box<dyn ShellApp>,
}

impl Drop for HostState {
    fn drop(&mut self) {
        // Ensure wgpu surface is dropped strictly before the Wayland LayerSurface & Connection.
        self.gpu_surface.take();
        self.wallpaper_surface.take();
        if let Some(effect) = self.bg_effect_surface.take() {
            effect.destroy();
        }
        if let Some(vp) = self.bar_viewport.take() {
            vp.destroy();
        }
    }
}

impl HostState {
    fn apply_bar_layer_geometry(&mut self, geom: BarGeometry) {
        self.bar_geom = geom;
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
        self.bar_layer.set_anchor(anchor);
        self.bar_layer.set_size(req_w, req_h);
        self.bar_layer.set_exclusive_zone(excl);
        self.bar_layer
            .set_keyboard_interactivity(KeyboardInteractivity::None);
        self.sync_blur_region();
        self.bar_layer.commit();
        self.dirty = true;
    }

    fn sync_blur_region(&self) {
        let Some(effect) = &self.bg_effect_surface else {
            return;
        };
        if self.bar_geom.blur_enabled && self.logical_w > 0 && self.logical_h > 0 {
            if let Ok(region) = Region::new(&self.compositor_state) {
                region.add(0, 0, self.logical_w as i32, self.logical_h as i32);
                effect.set_blur_region(Some(region.wl_region()));
            }
        } else {
            effect.set_blur_region(None);
        }
    }

    fn sync_wallpaper_surface(&mut self, qh: &QueueHandle<Self>) {
        let desired = self.app.builtin_wallpaper_path();
        if desired != self.desired_wallpaper {
            self.desired_wallpaper = desired.clone();
        }

        let Some(_path) = desired else {
            // Destroy built-in wallpaper immediately when switched to `awww` or `none`.
            self.wallpaper_surface.take();
            let _ = self.conn.flush();
            return;
        };

        if self.wallpaper_surface.is_none() {
            let wl_surf = self.compositor_state.create_surface(qh);
            let viewport = self
                .viewporter
                .as_ref()
                .map(|vp| vp.get_viewport(&wl_surf, qh, ()));
            let frac_scale = self
                .frac_scale_manager
                .as_ref()
                .map(|mgr| mgr.get_fractional_scale(&wl_surf, qh, ScaleTarget::Wallpaper));
            let layer = self.layer_shell.create_layer_surface(
                qh,
                wl_surf,
                Layer::Background,
                Some("sigv-wallpaper"),
                None,
            );
            layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            layer.set_size(0, 0);
            // Extend behind exclusive-zone panels so `ext-background-effect-v1` blurs the real wallpaper.
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.commit();

            self.wallpaper_surface = Some(WallpaperSurface {
                layer,
                viewport,
                _frac_scale: frac_scale,
                pool: None,
                logical_w: 0,
                logical_h: 0,
                scale: self.scale,
                configured: false,
                rendered_path: None,
                rendered_phys: (0, 0),
            });
            let _ = self.conn.flush();
        } else {
            self.commit_ready_wallpaper_if_needed();
        }
    }

    /// Commit a pre-rasterized `Xrgb8888` wallpaper buffer into `wl_shm` (zero main-thread decode).
    fn commit_ready_wallpaper_if_needed(&mut self) {
        let Some(ws) = &mut self.wallpaper_surface else {
            return;
        };
        if !ws.configured || ws.logical_w == 0 || ws.logical_h == 0 {
            return;
        }

        let phys_w = ((ws.logical_w as f32) * ws.scale).round().max(1.0) as u32;
        let phys_h = ((ws.logical_h as f32) * ws.scale).round().max(1.0) as u32;

        let Some(ready) = self.app.ready_wallpaper() else {
            self.app.on_wallpaper_viewport_size(phys_w, phys_h);
            return;
        };
        if ready.phys_w != phys_w || ready.phys_h != phys_h {
            self.app.on_wallpaper_viewport_size(phys_w, phys_h);
            return;
        }
        if ws.rendered_path.as_ref() == Some(&ready.path)
            && ws.rendered_phys == (ready.phys_w, ready.phys_h)
        {
            return;
        }

        let stride = (ready.phys_w * 4) as i32;
        let byte_len = ready.xrgb8888.len();
        let mut pool = match SlotPool::new(byte_len, &self.shm) {
            Ok(p) => p,
            Err(err) => {
                eprintln!("[sigv-render] wallpaper shm pool error: {err}");
                return;
            }
        };
        let Ok((buffer, canvas)) = pool.create_buffer(
            ready.phys_w as i32,
            ready.phys_h as i32,
            stride,
            wl_shm::Format::Xrgb8888,
        ) else {
            return;
        };
        canvas.copy_from_slice(&ready.xrgb8888);

        if let Some(vp) = &ws.viewport {
            vp.set_destination(ws.logical_w as i32, ws.logical_h as i32);
        } else {
            ws.layer
                .wl_surface()
                .set_buffer_scale(ws.scale.round().max(1.0) as i32);
        }

        let _ = buffer.attach_to(ws.layer.wl_surface());
        ws.layer
            .wl_surface()
            .damage_buffer(0, 0, ready.phys_w as i32, ready.phys_h as i32);
        ws.layer.commit();

        ws.pool = Some(pool);
        ws.rendered_path = Some(ready.path.clone());
        ws.rendered_phys = (ready.phys_w, ready.phys_h);
        let _ = self.conn.flush();
        eprintln!(
            "[sigv-render] committed static wl_shm wallpaper {} ({}x{} phys)",
            ready.path.display(),
            ready.phys_w,
            ready.phys_h
        );
    }

    fn sync_geometry_if_changed(&mut self, qh: &QueueHandle<Self>) {
        self.sync_wallpaper_surface(qh);
        let desired = self.app.bar_geometry();
        if desired != self.bar_geom {
            let edge_changed = desired.edge != self.bar_geom.edge
                || desired.height_px != self.bar_geom.height_px
                || desired.left_width_px != self.bar_geom.left_width_px;
            self.bar_geom = desired;
            if edge_changed {
                self.apply_bar_layer_geometry(desired);
            } else {
                self.sync_blur_region();
                self.dirty = true;
            }
        }
    }

    /// Render a single `sigv-bar` GPU frame ONLY when configured & dirty (Zero-Idle RC6 law).
    fn render_if_dirty(&mut self, qh: &QueueHandle<Self>) {
        if !self.configured || !self.dirty || self.logical_w == 0 || self.logical_h == 0 {
            return;
        }
        if self.frame_callback_pending {
            return;
        }

        let phys_w = ((self.logical_w as f32) * self.scale).round().max(1.0) as u32;
        let phys_h = ((self.logical_h as f32) * self.scale).round().max(1.0) as u32;

        if let Some(vp) = &self.bar_viewport {
            vp.set_destination(self.logical_w as i32, self.logical_h as i32);
        } else {
            self.bar_layer
                .wl_surface()
                .set_buffer_scale(self.scale.round().max(1.0) as i32);
        }
        self.sync_blur_region();

        let root = self
            .app
            .build_bar(self.logical_w as f32, self.logical_h as f32, self.scale);
        let scene = compute_scene(
            root,
            Some(self.logical_w as f32),
            Some(self.logical_h as f32),
            self.scale,
            self.hovered.as_ref(),
            &mut self.text_engine,
        );

        // Request next frame callback ONLY when animations/visualizers are active (Zero-Idle!).
        if !self.idle_gate.is_idle() {
            let wl_surf = self.bar_layer.wl_surface();
            wl_surf.frame(qh, FrameCallbackData(wl_surf.clone()));
            self.frame_callback_pending = true;
        }

        if let Some(gpu_surface) = &mut self.gpu_surface {
            match self.gpu_ctx.render_commands(
                gpu_surface,
                phys_w,
                phys_h,
                &scene.commands,
                &mut self.text_engine,
            ) {
                Ok(()) => {
                    self.telemetry.record_frame();
                }
                Err(err) => {
                    eprintln!("[sigv-render] frame render error: {err}");
                }
            }
        }

        self.last_scene = Some(scene);
        self.dirty = false;
        let _ = self.conn.flush();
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

    let wl_surface = compositor_state.create_surface(&qh);
    let bg_effect_surface = bg_effect_manager
        .as_ref()
        .map(|mgr| mgr.get_background_effect(&wl_surface, &qh, ()));
    let bar_frac_scale = frac_scale_manager
        .as_ref()
        .map(|mgr| mgr.get_fractional_scale(&wl_surface, &qh, ScaleTarget::Bar));
    let bar_viewport = viewporter
        .as_ref()
        .map(|vp| vp.get_viewport(&wl_surface, &qh, ()));

    let bar_layer = layer_shell.create_layer_surface(
        &qh,
        wl_surface,
        Layer::Top,
        Some("sigv-bar"),
        None,
    );

    let (gpu_ctx, gpu_surface) = GpuContext::new(&conn, bar_layer.wl_surface())?;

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
        shm,
        output_state,
        seat_state,
        pointer: None,
        loop_signal: loop_signal.clone(),
        bg_effect_manager,
        bg_effect_surface,
        frac_scale_manager,
        _bar_frac_scale: bar_frac_scale,
        viewporter,
        bar_viewport,
        gpu_ctx,
        gpu_surface: Some(gpu_surface),
        bar_layer,
        wallpaper_surface: None,
        desired_wallpaper: None,
        text_engine: TextAndAtlasEngine::new(),
        bar_geom: initial_geom,
        logical_w: 0,
        logical_h: 0,
        scale: 1.0,
        configured: false,
        dirty: false,
        frame_callback_pending: false,
        idle_gate: ZeroIdleGate::default(),
        telemetry,
        last_scene: None,
        pointer_pos: (0.0, 0.0),
        hovered: None,
        app: Box::new(app),
    };

    state.apply_bar_layer_geometry(initial_geom);
    state.sync_wallpaper_surface(&qh);
    eprintln!(
        "[sigv-render] Wayland layer-shell initialized (ext_background_effect={}, fractional_scale={}, viewporter={})",
        state.bg_effect_manager.is_some(),
        state.frac_scale_manager.is_some(),
        state.viewporter.is_some(),
    );

    let qh_wake = qh.clone();
    loop_handle
        .insert_source(wake_rx, move |ev, _, st| match ev {
            ChannelEvent::Msg(WakeSignal::Redraw) => {
                st.sync_geometry_if_changed(&qh_wake);
                if st.app.on_tick_or_wake() || st.dirty {
                    st.dirty = true;
                    st.render_if_dirty(&qh_wake);
                }
                if st.app.should_exit() {
                    st.loop_signal.stop();
                }
            }
            ChannelEvent::Msg(WakeSignal::Shutdown) | ChannelEvent::Closed => {
                st.loop_signal.stop();
            }
        })
        .map_err(|e| WaylandError::EventLoop(e.to_string()))?;

    // Minute-aligned single-shot clock timer (0 wakeups/s during the remaining 59 seconds)
    let qh_timer = qh.clone();
    loop_handle
        .insert_source(
            Timer::from_duration(Duration::from_secs(initial_clock_secs)),
            move |_, _, st| {
                if st.app.on_tick_or_wake() {
                    st.dirty = true;
                    st.render_if_dirty(&qh_timer);
                }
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
        if surface.id() == self.bar_layer.wl_surface().id() {
            if self._bar_frac_scale.is_none() {
                self.scale = factor;
                self.dirty = true;
                self.render_if_dirty(qh);
            }
        } else if let Some(ws) = &mut self.wallpaper_surface
            && surface.id() == ws.layer.wl_surface().id()
            && ws._frac_scale.is_none()
        {
            ws.scale = factor;
            let phys_w = ((ws.logical_w as f32) * ws.scale).round().max(1.0) as u32;
            let phys_h = ((ws.logical_h as f32) * ws.scale).round().max(1.0) as u32;
            self.app.on_wallpaper_viewport_size(phys_w, phys_h);
            self.commit_ready_wallpaper_if_needed();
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
        _surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
        self.frame_callback_pending = false;
        self.telemetry.record_wakeup();
        if self.dirty || !self.idle_gate.is_idle() {
            self.dirty = true;
            self.render_if_dirty(qh);
        }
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

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ShmHandler for HostState {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl LayerShellHandler for HostState {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, layer: &LayerSurface) {
        if layer.wl_surface().id() == self.bar_layer.wl_surface().id() {
            self.loop_signal.stop();
        } else {
            self.wallpaper_surface.take();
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
        if layer.wl_surface().id() == self.bar_layer.wl_surface().id() {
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

            self.logical_w = w;
            self.logical_h = h;
            self.configured = true;
            self.dirty = true;
            self.render_if_dirty(qh);
        } else if let Some(ws) = &mut self.wallpaper_surface
            && layer.wl_surface().id() == ws.layer.wl_surface().id()
            && configure.new_size.0 > 0
            && configure.new_size.1 > 0
        {
            ws.logical_w = configure.new_size.0;
            ws.logical_h = configure.new_size.1;
            ws.configured = true;
            let phys_w = ((ws.logical_w as f32) * ws.scale).round().max(1.0) as u32;
            let phys_h = ((ws.logical_h as f32) * ws.scale).round().max(1.0) as u32;
            self.app.on_wallpaper_viewport_size(phys_w, phys_h);
            self.commit_ready_wallpaper_if_needed();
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
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for HostState {
    fn pointer_frame(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        _pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        let mut needs_redraw = false;
        let bar_id = self.bar_layer.wl_surface().id();
        for ev in events {
            // Ignore pointer events targeting the background wallpaper surface.
            if ev.surface.id() != bar_id {
                continue;
            }
            let (x, y) = (ev.position.0 as f32, ev.position.1 as f32);
            self.pointer_pos = (x, y);
            match ev.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    let hit = self
                        .last_scene
                        .as_ref()
                        .and_then(|s| s.hit_test(x, y))
                        .cloned();
                    if hit != self.hovered {
                        self.hovered = hit;
                        needs_redraw = true;
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.hovered.take().is_some() {
                        needs_redraw = true;
                    }
                }
                PointerEventKind::Press { button: 0x110, .. } => {
                    if let Some(target) = self
                        .last_scene
                        .as_ref()
                        .and_then(|s| s.hit_test(x, y))
                        .cloned()
                        && self.app.on_interaction(ShellInteraction::Click(target))
                    {
                        needs_redraw = true;
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let delta = if vertical.discrete != 0 {
                        f64::from(vertical.discrete)
                    } else {
                        vertical.absolute
                    };
                    if delta.abs() > 0.01 {
                        let target = self
                            .last_scene
                            .as_ref()
                            .and_then(|s| s.hit_test(self.pointer_pos.0, self.pointer_pos.1))
                            .cloned();
                        if self.app.on_interaction(ShellInteraction::Scroll {
                            target,
                            delta_y: delta,
                        }) {
                            needs_redraw = true;
                        }
                    }
                }
                _ => {}
            }
        }

        if needs_redraw {
            self.sync_geometry_if_changed(qh);
            self.dirty = true;
            self.render_if_dirty(qh);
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
        _state: &mut Self,
        _proxy: &ExtBackgroundEffectManagerV1,
        _event: <ExtBackgroundEffectManagerV1 as wayland_client::Proxy>::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtBackgroundEffectSurfaceV1, ()> for HostState {
    fn event(
        _state: &mut Self,
        _proxy: &ExtBackgroundEffectSurfaceV1,
        _event: <ExtBackgroundEffectSurfaceV1 as wayland_client::Proxy>::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpFractionalScaleManagerV1, ()> for HostState {
    fn event(
        _state: &mut Self,
        _proxy: &WpFractionalScaleManagerV1,
        _event: <WpFractionalScaleManagerV1 as wayland_client::Proxy>::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpFractionalScaleV1, ScaleTarget> for HostState {
    fn event(
        state: &mut Self,
        _proxy: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        target: &ScaleTarget,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            let new_scale = (scale as f32 / 120.0).clamp(0.5, 4.0);
            match target {
                ScaleTarget::Bar => {
                    if (new_scale - state.scale).abs() > 0.001 {
                        state.scale = new_scale;
                        state.dirty = true;
                        state.render_if_dirty(qh);
                    }
                }
                ScaleTarget::Wallpaper => {
                    if let Some(ws) = &mut state.wallpaper_surface
                        && (new_scale - ws.scale).abs() > 0.001
                    {
                        ws.scale = new_scale;
                        let phys_w = ((ws.logical_w as f32) * ws.scale).round().max(1.0) as u32;
                        let phys_h = ((ws.logical_h as f32) * ws.scale).round().max(1.0) as u32;
                        state.app.on_wallpaper_viewport_size(phys_w, phys_h);
                        state.commit_ready_wallpaper_if_needed();
                    }
                }
            }
        }
    }
}

impl Dispatch<WpViewporter, ()> for HostState {
    fn event(
        _state: &mut Self,
        _proxy: &WpViewporter,
        _event: <WpViewporter as wayland_client::Proxy>::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpViewport, ()> for HostState {
    fn event(
        _state: &mut Self,
        _proxy: &WpViewport,
        _event: <WpViewport as wayland_client::Proxy>::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}
