//! Native Wayland `xdg-shell` application window host powered by SIGV's `wgpu` 0px Quad Engine.
//!
//! Used by `sigv-settings` (and future desktop applets) to render crisp architectural UI with:
//! - Native `xdg_toplevel` (`prefer-no-csd` compatible under Niri 26.04+)
//! - Full `wp_fractional_scale_v1` + `wp_viewporter` 1:1 physical pixel snapping (`1.0x..2.0x`)
//! - Global `Concept 03 · Offset Wireframe Snap` hover/press/release physics
//! - Strict Zero-Idle frame gating (`0` frames/sec at rest) and Vulkan-before-Wayland drop order

use std::time::Instant;

pub use calloop::channel::{Channel, Sender, channel};
use calloop::channel::Event as ChannelEvent;
use calloop::{EventLoop, LoopHandle, LoopSignal};
use calloop_wayland_source::WaylandSource;
use sigv_chroma::Rgba8;
use sigv_motion::CubicBezier;
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, FrameCallbackData};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::keyboard::{
    KeyEvent, KeyboardHandler, Keymap, Keysym, Modifiers, RawModifiers,
};
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind, PointerHandler};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::xdg::XdgShell;
use smithay_client_toolkit::shell::xdg::window::{
    Window, WindowConfigure, WindowDecorations, WindowHandler,
};
use smithay_client_toolkit::{delegate_registry, registry_handlers};
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_surface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
};
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};

use crate::LogicalRect;
use crate::atlas::TextAndAtlasEngine;
use crate::gpu::{FrameTransform, GpuContext, GpuSurface};
use crate::layout::{
    ComputedScene, Concept3Snap, Element, SceneInteraction, WidgetId, compute_scene_interactive,
    supports_concept3_snap,
};
use crate::tokens::V2Metrics;
use crate::wayland::{ShellKeyEvent, WaylandError};

/// Configuration for launching a native `xdg-shell` SIGV application window.
#[derive(Debug, Clone)]
pub struct XdgWindowConfig {
    pub title: String,
    pub app_id: String,
    pub initial_w: u32,
    pub initial_h: u32,
    pub min_w: u32,
    pub min_h: u32,
}

/// Application state trait consumed by `run_xdg_window`.
pub trait XdgWindowApp {
    fn build(&self, logical_w: f32, logical_h: f32, scale: f32, now: Instant) -> Element;
    fn tick(&mut self, now: Instant) -> bool;
    fn is_animating(&self, now: Instant) -> bool;
    fn on_click(&mut self, widget: WidgetId, now: Instant) -> bool;
    fn on_drag(&mut self, widget: WidgetId, fraction_x: f32, now: Instant) -> bool;
    fn on_drag_2d(
        &mut self,
        _widget: WidgetId,
        _fraction_x: f32,
        _fraction_y: f32,
        _is_press: bool,
        _now: Instant,
    ) -> bool {
        false
    }
    fn on_drag_end(&mut self, _widget: WidgetId, _now: Instant) -> bool {
        false
    }
    fn on_scroll(&mut self, target: Option<WidgetId>, delta_y: f64, now: Instant) -> bool;
    fn on_key(&mut self, event: ShellKeyEvent, now: Instant) -> bool;
    fn interaction_colors(&self) -> (Rgba8, Rgba8, Rgba8, bool);
    fn interaction_motion_scale(&self) -> f32 {
        1.0
    }
    fn on_external_message(&mut self, _msg: String, _now: Instant) -> bool {
        false
    }
    fn should_exit(&self) -> bool {
        false
    }
}

struct XdgC3Tracker {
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

impl Default for XdgC3Tracker {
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

struct XdgC3Sample {
    hovered: Option<WidgetId>,
    hover_t: f32,
    pressed: Option<WidgetId>,
    snap_widget: Option<WidgetId>,
    snap_t: f32,
    flash_t: f32,
    held: bool,
    zero_motion: bool,
}

impl XdgC3Sample {
    fn as_interaction<'a>(&'a self, colors: (Rgba8, Rgba8, Rgba8, bool)) -> SceneInteraction<'a> {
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

impl XdgC3Tracker {
    fn eval_snap_now(&self, now: Instant) -> f32 {
        if self.snap_dur_ms <= 1.0 || (self.snap_from - self.snap_target).abs() < 1e-4 {
            return self.snap_target;
        }
        let elapsed = now.saturating_duration_since(self.snap_started).as_secs_f32() * 1000.0;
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
        let cur = if self.snap_widget.as_ref() == Some(&wid) {
            self.eval_snap_now(now)
        } else {
            0.0
        };
        self.snap_widget = Some(wid.clone());
        self.snap_from = cur;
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
            let cur = self.eval_snap_now(now);
            self.snap_from = cur;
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

    fn sample(&mut self, now: Instant, motion_scale: f32) -> (XdgC3Sample, bool, bool) {
        if motion_scale <= 0.01 {
            let had = self.hover_animating || self.flash_widget.is_some();
            self.hover_animating = false;
            self.flash_widget = None;
            if self.pressed.is_none() {
                self.snap_widget = None;
            }
            let held = self.pressed.is_some();
            return (
                XdgC3Sample {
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
                had,
            );
        }

        let enter = CubicBezier::clamped(0.08, 0.57, 0.27, 1.00);
        let exit = CubicBezier::clamped(0.53, 0.00, 0.99, 0.36);
        let mut animating = false;
        let mut settled = false;

        let hover_t = if self.hover_animating && self.hovered.is_some() {
            let dur = (V2Metrics::C3_HOVER_MS * motion_scale).max(1.0);
            let elapsed = now.saturating_duration_since(self.hover_started).as_secs_f32() * 1000.0;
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
                let elapsed = now.saturating_duration_since(self.snap_started).as_secs_f32() * 1000.0;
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
            let elapsed = now.saturating_duration_since(self.flash_started).as_secs_f32() * 1000.0;
            if elapsed >= dur {
                self.flash_widget = None;
                settled = true;
            } else {
                animating = true;
                flash_t = (1.0 - exit.sample((elapsed / dur).clamp(0.0, 1.0))).clamp(0.0, 1.0);
            }
        }

        let effective = self.snap_widget.clone().or_else(|| self.flash_widget.clone());
        let held = self.pressed.is_some();

        (
            XdgC3Sample {
                hovered: self.hovered.clone(),
                hover_t,
                pressed: self.pressed.clone(),
                snap_widget: effective,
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

struct XdgHostState {
    // Drop GPU swapchain and wgpu context strictly BEFORE Wayland Window & Connection!
    gpu_surface: Option<GpuSurface>,
    gpu_ctx: GpuContext,

    window: Window,
    viewport: Option<WpViewport>,
    _frac_scale: Option<WpFractionalScaleV1>,
    text_engine: TextAndAtlasEngine,

    registry_state: RegistryState,
    _compositor_state: CompositorState,
    output_state: OutputState,
    seat_state: SeatState,
    pointer: Option<wl_pointer::WlPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    modifiers: Modifiers,
    qh: QueueHandle<Self>,
    loop_handle: LoopHandle<'static, Self>,
    loop_signal: LoopSignal,

    logical_w: u32,
    logical_h: u32,
    scale: f32,
    configured: bool,
    dirty: bool,
    frame_callback_pending: bool,
    scene: Option<ComputedScene>,
    pointer_pos: (f32, f32),
    active_drag: Option<(WidgetId, LogicalRect)>,
    c3: XdgC3Tracker,
    app: Box<dyn XdgWindowApp>,

    // Keep Wayland Connection last so wl_display outlives every Vulkan & Wayland proxy.
    conn: Connection,
}

impl Drop for XdgHostState {
    fn drop(&mut self) {
        self.gpu_surface.take();
        if let Some(vp) = self.viewport.take() {
            vp.destroy();
        }
    }
}

impl XdgHostState {
    fn render_if_dirty(&mut self, qh: &QueueHandle<Self>) {
        let now = Instant::now();
        let motion_scale = self.app.interaction_motion_scale();
        let (c3_sample, c3_anim, c3_settled) = self.c3.sample(now, motion_scale);
        let animating = self.app.is_animating(now) || c3_anim;
        if c3_settled {
            self.dirty = true;
        }
        if !self.configured
            || (!self.dirty && !animating)
            || self.logical_w == 0
            || self.logical_h == 0
            || self.frame_callback_pending
        {
            return;
        }

        let (phys_w, phys_h) = if let Some(vp) = &self.viewport {
            vp.set_destination(self.logical_w as i32, self.logical_h as i32);
            (
                ((self.logical_w as f32) * self.scale).round().max(1.0) as u32,
                ((self.logical_h as f32) * self.scale).round().max(1.0) as u32,
            )
        } else {
            let int_scale = self.scale.round().max(1.0) as u32;
            self.window
                .wl_surface()
                .set_buffer_scale(int_scale as i32);
            (self.logical_w * int_scale, self.logical_h * int_scale)
        };

        let colors = self.app.interaction_colors();
        let root = self
            .app
            .build(self.logical_w as f32, self.logical_h as f32, self.scale, now);
        let scene = compute_scene_interactive(
            root,
            Some(self.logical_w as f32),
            Some(self.logical_h as f32),
            self.scale,
            c3_sample.as_interaction(colors),
            &mut self.text_engine,
        );

        if animating {
            let wl_surf = self.window.wl_surface();
            wl_surf.frame(qh, FrameCallbackData(wl_surf.clone()));
            self.frame_callback_pending = true;
        }

        if let Some(gpu_surface) = &mut self.gpu_surface
            && let Err(err) = self.gpu_ctx.render_commands(
                gpu_surface,
                phys_w,
                phys_h,
                &scene.commands,
                FrameTransform::default(),
                &mut self.text_engine,
            )
        {
            eprintln!("[sigv-xdg] render error: {err}");
        }

        self.scene = Some(scene);
        self.dirty = false;
        let _ = self.conn.flush();
    }

    fn handle_key(&mut self, event: KeyEvent) {
        let now = Instant::now();
        let key_ev = ShellKeyEvent {
            keysym: event.keysym,
            utf8: event.utf8,
            ctrl: self.modifiers.ctrl,
            shift: self.modifiers.shift,
            alt: self.modifiers.alt,
        };
        if self.app.on_key(key_ev, now) {
            self.dirty = true;
            let qh = self.qh.clone();
            self.render_if_dirty(&qh);
        }
        if self.app.should_exit() {
            self.loop_signal.stop();
        }
    }
}

/// Launch a blocking event-driven Wayland `xdg-shell` window on the current thread.
/// Run a native Wayland `xdg-shell` window with an optional event-driven external message channel.
pub fn run_xdg_window_with_channel<A: XdgWindowApp + 'static>(
    cfg: XdgWindowConfig,
    app: A,
    ext_rx: Option<Channel<String>>,
) -> Result<(), WaylandError> {
    let conn = Connection::connect_to_env().map_err(|e| WaylandError::Connect(e.to_string()))?;
    let (globals, event_queue) = registry_queue_init::<XdgHostState>(&conn)
        .map_err(|e| WaylandError::Connect(e.to_string()))?;
    let qh = event_queue.handle();

    let compositor_state = CompositorState::bind(&globals, &qh)
        .map_err(|_| WaylandError::MissingGlobal("wl_compositor"))?;
    let xdg_shell = XdgShell::bind(&globals, &qh)
        .map_err(|_| WaylandError::MissingGlobal("xdg_wm_base"))?;
    let output_state = OutputState::new(&globals, &qh);
    let seat_state = SeatState::new(&globals, &qh);

    let frac_scale_manager = globals
        .bind::<WpFractionalScaleManagerV1, _, _>(&qh, 1..=1, ())
        .ok();
    let viewporter = globals.bind::<WpViewporter, _, _>(&qh, 1..=1, ()).ok();

    let wl_surface = compositor_state.create_surface(&qh);
    let frac_scale = frac_scale_manager
        .as_ref()
        .map(|mgr| mgr.get_fractional_scale(&wl_surface, &qh, ()));
    let viewport = viewporter
        .as_ref()
        .map(|vp| vp.get_viewport(&wl_surface, &qh, ()));

    let window = xdg_shell.create_window(wl_surface, WindowDecorations::None, &qh);
    window.set_title(&cfg.title);
    window.set_app_id(&cfg.app_id);
    window.set_min_size(Some((cfg.min_w, cfg.min_h)));
    window.commit();

    let (gpu_ctx, gpu_surface) = GpuContext::new(&conn, window.wl_surface())?;

    let mut event_loop: EventLoop<XdgHostState> =
        EventLoop::try_new().map_err(|e| WaylandError::EventLoop(e.to_string()))?;
    let loop_handle = event_loop.handle();
    let loop_signal = event_loop.get_signal();

    let mut state = XdgHostState {
        gpu_surface: Some(gpu_surface),
        gpu_ctx,
        window,
        viewport,
        _frac_scale: frac_scale,
        text_engine: TextAndAtlasEngine::new(),
        registry_state: RegistryState::new(&globals),
        _compositor_state: compositor_state,
        output_state,
        seat_state,
        pointer: None,
        keyboard: None,
        modifiers: Modifiers::default(),
        qh: qh.clone(),
        loop_handle: loop_handle.clone(),
        loop_signal: loop_signal.clone(),
        logical_w: cfg.initial_w,
        logical_h: cfg.initial_h,
        scale: 1.0,
        configured: false,
        dirty: true,
        frame_callback_pending: false,
        scene: None,
        pointer_pos: (0.0, 0.0),
        active_drag: None,
        c3: XdgC3Tracker::default(),
        app: Box::new(app),
        conn: conn.clone(),
    };

    if let Some(rx) = ext_rx {
        let qh_ext = qh.clone();
        loop_handle
            .insert_source(rx, move |ev, _, st| {
                if let ChannelEvent::Msg(msg) = ev
                    && st.app.on_external_message(msg, Instant::now())
                {
                    st.dirty = true;
                    st.render_if_dirty(&qh_ext);
                }
            })
            .map_err(|e| WaylandError::EventLoop(e.to_string()))?;
    }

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

/// Run a native Wayland `xdg-shell` window without an external IPC channel.
pub fn run_xdg_window<A: XdgWindowApp + 'static>(
    cfg: XdgWindowConfig,
    app: A,
) -> Result<(), WaylandError> {
    run_xdg_window_with_channel(cfg, app, None)
}

impl WindowHandler for XdgHostState {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.loop_signal.stop();
    }

    fn configure(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        _: &Window,
        configure: WindowConfigure,
        _: u32,
    ) {
        if let Some(w) = configure.new_size.0 {
            self.logical_w = w.get();
        }
        if let Some(h) = configure.new_size.1 {
            self.logical_h = h.get();
        }
        self.configured = true;
        self.dirty = true;
        self.render_if_dirty(qh);
    }
}

impl CompositorHandler for XdgHostState {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        if self._frac_scale.is_none() {
            self.scale = new_factor.max(1) as f32;
            self.dirty = true;
            self.render_if_dirty(qh);
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
        let now = Instant::now();
        self.frame_callback_pending = false;
        self.dirty = true;
        let _ = self.app.tick(now);
        self.render_if_dirty(qh);
    }

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for XdgHostState {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl SeatHandler for XdgHostState {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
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
        if capability == Capability::Keyboard
            && self.keyboard.is_none()
            && let Ok(kb) = self.seat_state.get_keyboard_with_repeat(
                qh,
                &seat,
                None,
                self.loop_handle.clone(),
                Box::new(|st: &mut XdgHostState, _kb, ev| {
                    st.handle_key(ev);
                }),
            )
        {
            self.keyboard = Some(kb);
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer
            && let Some(ptr) = self.pointer.take()
        {
            ptr.release();
        }
        if capability == Capability::Keyboard
            && let Some(kb) = self.keyboard.take()
        {
            kb.release();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for XdgHostState {
    fn update_keymap(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: Keymap<'_>,
    ) {
    }
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        self.modifiers = Modifiers::default();
    }
    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
        self.modifiers = Modifiers::default();
    }
    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.handle_key(event);
    }
    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.handle_key(event);
    }
    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.modifiers = modifiers;
    }
}

fn is_fader_widget(wid: &WidgetId) -> bool {
    matches!(wid, WidgetId::Custom(s) if s.starts_with("fader:"))
}

fn is_2d_drag_widget(wid: &WidgetId) -> bool {
    matches!(wid, WidgetId::Custom(s) if s.starts_with("pad2d:"))
}

impl PointerHandler for XdgHostState {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        let mut needs_render = false;
        let now = Instant::now();
        let motion_scale = self.app.interaction_motion_scale();

        for ev in events {
            let (x, y) = (ev.position.0 as f32, ev.position.1 as f32);
            self.pointer_pos = (x, y);

            match ev.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some((drag_wid, drag_rect)) = self.active_drag.clone() {
                        let fx = ((x - drag_rect.x) / drag_rect.w.max(1.0)).clamp(0.0, 1.0);
                        let fy = ((y - drag_rect.y) / drag_rect.h.max(1.0)).clamp(0.0, 1.0);
                        let changed = if is_2d_drag_widget(&drag_wid) {
                            self.app.on_drag_2d(drag_wid, fx, fy, false, now)
                        } else {
                            self.app.on_drag(drag_wid, fx, now)
                        };
                        if changed {
                            self.dirty = true;
                            needs_render = true;
                        }
                        continue;
                    }
                    let hit = self
                        .scene
                        .as_ref()
                        .and_then(|sc| sc.hit_test(x, y))
                        .cloned();
                    if self.c3.on_hover(hit, now, motion_scale) {
                        self.dirty = true;
                        needs_render = true;
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some((drag_wid, _)) = self.active_drag.take()
                        && self.app.on_drag_end(drag_wid, now)
                    {
                        self.dirty = true;
                        needs_render = true;
                    }
                    if self.c3.on_leave(now, motion_scale) {
                        self.dirty = true;
                        needs_render = true;
                    }
                }
                PointerEventKind::Press { button: 0x110, .. } => {
                    let hit = self
                        .scene
                        .as_ref()
                        .and_then(|sc| sc.hit_test_with_rect(x, y))
                        .map(|(w, r)| (w.clone(), r));
                    if let Some((widget, rect)) = hit {
                        if is_2d_drag_widget(&widget) {
                            let fx = ((x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
                            let fy = ((y - rect.y) / rect.h.max(1.0)).clamp(0.0, 1.0);
                            self.active_drag = Some((widget.clone(), rect));
                            if self.app.on_drag_2d(widget, fx, fy, true, now) {
                                self.dirty = true;
                                needs_render = true;
                            }
                        } else if is_fader_widget(&widget) {
                            let frac = ((x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
                            self.active_drag = Some((widget.clone(), rect));
                            if self.app.on_drag(widget, frac, now) {
                                self.dirty = true;
                                needs_render = true;
                            }
                        } else {
                            self.c3.on_press(widget.clone(), now, motion_scale);
                            self.dirty = true;
                            needs_render = true;
                            let _ = self.app.on_click(widget, now);
                        }
                    }
                }
                PointerEventKind::Release { button: 0x110, .. } => {
                    if let Some((drag_wid, _)) = self.active_drag.take()
                        && self.app.on_drag_end(drag_wid, now)
                    {
                        self.dirty = true;
                        needs_render = true;
                    }
                    if self.c3.on_release(now, motion_scale) {
                        self.dirty = true;
                        needs_render = true;
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    // Normalize into logical pixels: 1 discrete mouse wheel detent = 48px,
                    // high-res wheel scales proportionally, and touchpad uses 2.4x responsive gain.
                    let delta = if vertical.discrete != 0 {
                        f64::from(vertical.discrete) * 48.0
                    } else if vertical.value120 != 0 {
                        (f64::from(vertical.value120) / 120.0) * 48.0
                    } else {
                        vertical.absolute * 2.4
                    };
                    if delta.abs() > 0.01 {
                        let target = self
                            .scene
                            .as_ref()
                            .and_then(|sc| sc.hit_test(self.pointer_pos.0, self.pointer_pos.1))
                            .cloned();
                        if self.app.on_scroll(target, delta, now) {
                            self.dirty = true;
                            needs_render = true;
                        }
                    }
                }
                _ => {}
            }
        }

        if needs_render {
            self.render_if_dirty(qh);
        }
        if self.app.should_exit() {
            self.loop_signal.stop();
        }
    }
}

delegate_registry!(XdgHostState);

impl ProvidesRegistryState for XdgHostState {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

smithay_client_toolkit::delegate_dispatch2!(XdgHostState);

impl Dispatch<WpFractionalScaleManagerV1, ()> for XdgHostState {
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

impl Dispatch<WpFractionalScaleV1, ()> for XdgHostState {
    fn event(
        state: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            let new_scale = (scale as f32 / 120.0).clamp(0.5, 4.0);
            if (new_scale - state.scale).abs() > 0.001 {
                state.scale = new_scale;
                state.dirty = true;
                state.render_if_dirty(qh);
            }
        }
    }
}

impl Dispatch<WpViewporter, ()> for XdgHostState {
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

impl Dispatch<WpViewport, ()> for XdgHostState {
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
