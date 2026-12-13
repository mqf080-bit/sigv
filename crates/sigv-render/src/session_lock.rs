//! Wayland `ext-session-lock-v1` per-output lock surface host structures.
//!
//! Enforces SIGV's strict Vulkan/Wayland drop invariant:
//! every `GpuSurface` (`wgpu::Surface`) MUST drop strictly before its backing
//! `ext_session_lock_surface_v1`, `wl_surface`, and `ext_session_lock_v1`.

use smithay_client_toolkit::session_lock::{SessionLock, SessionLockSurface};
use wayland_client::protocol::wl_output;
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_v1::WpFractionalScaleV1;
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;

use crate::gpu::GpuSurface;
use crate::layout::ComputedScene;

/// Per-output `ext_session_lock_surface_v1` render state with fractional-scale & viewport support.
pub struct LockSurfaceEntry {
    /// Drop GPU swapchain strictly BEFORE Wayland `SessionLockSurface`.
    pub gpu_surface: Option<GpuSurface>,
    pub lock_surface: SessionLockSurface,
    pub output: wl_output::WlOutput,
    pub output_id: u32,
    pub is_primary: bool,
    pub viewport: Option<WpViewport>,
    pub _frac_scale: Option<WpFractionalScaleV1>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f32,
    pub configured: bool,
    pub paint_dirty: bool,
    pub frame_callback_pending: bool,
    pub last_scene: Option<ComputedScene>,
}

impl Drop for LockSurfaceEntry {
    fn drop(&mut self) {
        self.gpu_surface.take();
        if let Some(vp) = self.viewport.take() {
            vp.destroy();
        }
    }
}

/// Active Wayland `ext-session-lock-v1` session covering every connected output.
pub struct ActiveSessionLock {
    /// Drop all per-output GPU/lock surfaces BEFORE `session_lock`.
    pub surfaces: Vec<LockSurfaceEntry>,
    pub session_lock: SessionLock,
    pub locked_ack: bool,
}

impl ActiveSessionLock {
    /// Unlock `ext-session-lock-v1` only when the compositor actually granted `locked`
    /// (preventing `invalid_unlock` Wayland protocol errors), then drop all per-output GPU
    /// swapchains strictly before their Wayland lock surfaces.
    pub fn unlock_and_teardown(mut self) {
        if self.locked_ack {
            self.session_lock.unlock();
        }
        self.surfaces.clear();
    }

    /// Tear down per-output lock surfaces after `ext_session_lock_v1.finished` without
    /// calling `unlock_and_destroy` (per protocol, `finished` requires `destroy` only).
    pub fn teardown_without_unlock(mut self) {
        self.surfaces.clear();
    }
}
