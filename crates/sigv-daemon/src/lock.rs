//! `sigv-lock` — Two-Stage Wayland `ext-session-lock-v1` Lock Screen (`SURFACES_V2.md §2`).
//!
//! Architecture:
//! - **Stage 1 (Ambient / Rest)**: Zero input box, zero dialog, `0.0% GPU · 0 wakeups/s`.
//!   Upper-middle third monumental `display_font` clock (default `01 · Editorial Serif`),
//!   tracked mono date, optical wallpaper contrast guard (`meanY > 0.30` dark-ink inversion
//!   with protective linear veil), perimeter `▪ ▪ ■` & Morse marks, and optional sparse corner
//!   micro-widgets (`config.lock.stage1_micro_widgets`).
//! - **Stage 2 (Active Auth)**: Any key/click glides clock (`-42px`, `0.72x` over `200ms SIGV Expo`)
//!   and reveals the simplified `326x40px` floating hairline auth slot backed by a `+4px` `--v-48`
//!   ghost wireframe echo, `6x6px ■` passphrase squares, static `2x15px --v` Signal Blade caret,
//!   right-integrated `40x40px ->` submit button (`Concept 03`), and `12s` bottom countdown rail.
//! - **Non-Blocking Verification**: Runs `/usr/bin/unix_chkpwd <user> nonull` on a background
//!   worker thread (zero `unsafe`, never stalls Wayland `calloop`). Inside `SIGV_ISOLATED=1`
//!   nested dev sessions, `"sigv"` (or `$SIGV_LOCK_DEV_PASSWORD`) is also accepted for quick tests.
//! - **Feedback & Unlock**: Wrong passphrase triggers a crisp `220ms` horizontal mechanical shear
//!   with `--ter` border/wireframe/tint and `AUTHENTICATION FAILED`. Success unlocks `ext-session-lock-v1`
//!   and plays the 12-band `0px` Stepped Pixel-Shutter Dissolve (`320ms`, `18ms` stagger) over the
//!   live desktop before dropping its GPU surface to `0.0% GPU`.

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use chrono::{Datelike, Local, Timelike};
use sigv_chroma::{PolarityTokens, Rgba8};
use sigv_config::{Material, SigvConfig};
use sigv_motion::MotionSpec;
use sigv_render::atlas::{DisplayFontPreset, FontRole};
use sigv_render::kit::{
    morse_ticks, pixel_aperture_artwork, push_mineral_grain, push_offset_wireframe,
    push_outline_1px, reg_triad,
};
use sigv_render::layout::{
    Element, PaintCmd, WidgetId, canvas, col, row, spacer, square, svg_icon, text, text_lh,
};
use sigv_render::tokens::{V2Metrics, V2Tokens};
use sigv_render::wayland::{
    Keysym, LogicalMotionTransform, OverlayAnchor, OverlayLayer, OverlaySpec, ShellKeyEvent,
};
use sigv_render::{LogicalRect, PhysicalRect, SurfaceId, snap_hairline_px};
use sigv_sys::{PlaybackStatus, SystemSnapshot};

use crate::inbox::WeatherData;

const LOCK_ENTER_MS: u32 = 220;
const UNLOCK_FADE_MS: u32 = 180;
const SHEAR_DURATION_MS: f32 = 220.0;
const MAX_VISIBLE_SQUARES: usize = 24;

const ICON_ARROW_RIGHT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.6" stroke-linecap="square" stroke-linejoin="miter">
  <line x1="3" y1="8" x2="12.5" y2="8"/>
  <polyline points="8.5,4 12.5,8 8.5,12"/>
</svg>"##;

/// Live snapshot bundle passed to `LockController::build_element`.
pub struct LockRenderContext<'a> {
    pub config: &'a SigvConfig,
    pub tokens: &'a PolarityTokens,
    pub album_tokens: &'a PolarityTokens,
    pub album_art: Option<(String, u32, u32, Arc<Vec<u8>>)>,
    pub wallpaper_rgba: Option<(String, u32, u32, Arc<Vec<u8>>)>,
    pub wallpaper_mean_y: f64,
    pub sys: &'a SystemSnapshot,
    pub weather: WeatherData,
    pub username: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockStage {
    Unlocked,
    Stage1,
    Stage2,
    UnlockShutter,
}

#[derive(Debug, Clone, Copy)]
enum AuthWorkerResult {
    Success,
    Failed,
}

/// Stateful controller for Two-Stage `sigv-lock` (`ext-session-lock-v1`).
pub struct LockController {
    stage: LockStage,
    lock_entered_at: Instant,
    stage_changed_at: Instant,
    stage2_from_progress: f32,
    stage2_last_activity: Instant,
    passphrase: String,
    verifying: bool,
    auth_error: bool,
    shear_started_at: Option<Instant>,
    shutter_started_at: Option<Instant>,
    session_locked_ack: bool,
    use_overlay_fallback: bool,
    auth_rx: Option<mpsc::Receiver<(u64, AuthWorkerResult)>>,
    auth_gen: u64,
    auth_in_flight: Arc<AtomicBool>,
}

/// Safe-Rust zeroization of secret passphrase buffers (zero `unsafe`).
fn zeroize_string(s: &mut String) {
    let mut bytes = std::mem::take(s).into_bytes();
    bytes.fill(0);
    std::hint::black_box(&bytes);
}

impl Drop for LockController {
    fn drop(&mut self) {
        zeroize_string(&mut self.passphrase);
    }
}

impl std::fmt::Debug for LockController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LockController")
            .field("stage", &self.stage)
            .field("passphrase_len", &self.passphrase.len())
            .field("verifying", &self.verifying)
            .field("auth_error", &self.auth_error)
            .field("session_locked_ack", &self.session_locked_ack)
            .field("use_overlay_fallback", &self.use_overlay_fallback)
            .finish()
    }
}

impl Default for LockController {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            stage: LockStage::Unlocked,
            lock_entered_at: now,
            stage_changed_at: now,
            stage2_from_progress: 0.0,
            stage2_last_activity: now,
            passphrase: String::new(),
            verifying: false,
            auth_error: false,
            shear_started_at: None,
            shutter_started_at: None,
            session_locked_ack: false,
            use_overlay_fallback: false,
            auth_rx: None,
            auth_gen: 0,
            auth_in_flight: Arc::new(AtomicBool::new(false)),
        }
    }
}

/// Two-anchor piecewise-linear veil ramp used by the lock backdrop.
fn veil_alpha(u: f32, top: f32, mid: f32, bot: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    if u <= 0.52 {
        top + (mid - top) * (u / 0.52)
    } else {
        mid + (bot - mid) * ((u - 0.52) / 0.48)
    }
}

/// Ordered 1-LSB dither on a 4-row repeating Bayer-ish pattern. Keeping the pattern vertical
/// specifically targets the horizontal bands produced by stacked veil strips.
fn dither_rgba(base: Rgba8, alpha: f32, row: i32) -> Rgba8 {
    const THRESHOLDS: [f32; 4] = [0.125, 0.625, 0.375, 0.875];
    let v = alpha.clamp(0.0, 1.0) * 255.0;
    let floor_v = v.floor();
    let frac = v - floor_v;
    let bump = if frac > THRESHOLDS[(row & 3) as usize] {
        1.0
    } else {
        0.0
    };
    let a = (floor_v + bump).clamp(0.0, 255.0) as u8;
    Rgba8::rgba(base.r, base.g, base.b, a)
}

impl LockController {
    #[cfg(test)]
    pub fn stage(&self) -> LockStage {
        self.stage
    }

    pub fn is_active(&self) -> bool {
        self.stage != LockStage::Unlocked
    }

    /// Returns `true` while Wayland `ext-session-lock-v1` should remain locked.
    /// Immediately becomes `false` upon entering `UnlockShutter` so the live desktop is revealed
    /// underneath the parting 12-band stepped pixel shutter.
    pub fn wants_session_lock(&self) -> bool {
        !self.use_overlay_fallback && matches!(self.stage, LockStage::Stage1 | LockStage::Stage2)
    }

    pub fn is_mapped(&self) -> bool {
        self.stage != LockStage::Unlocked
    }

    /// Engage two-stage lock screen with a simple 220ms SIGV Expo entrance into Stage 1 Rest.
    pub fn lock(&mut self, now: Instant) {
        if self.stage != LockStage::Unlocked {
            return;
        }
        self.stage = LockStage::Stage1;
        self.lock_entered_at = now;
        self.stage_changed_at = now;
        self.stage2_from_progress = 0.0;
        self.stage2_last_activity = now;
        zeroize_string(&mut self.passphrase);
        self.verifying = false;
        self.auth_error = false;
        self.shear_started_at = None;
        self.shutter_started_at = None;
        self.session_locked_ack = false;
        self.use_overlay_fallback = false;
        self.auth_gen = self.auth_gen.wrapping_add(1);
        self.auth_rx = None;
    }

    /// Handle compositor `ext-session-lock-v1` `locked` / `finished` status events.
    pub fn on_session_lock_status(&mut self, locked: bool, finished: bool) {
        if locked && !self.session_locked_ack && self.stage == LockStage::Stage1 {
            // Re-anchor enter start to compositor lock ack so the 220ms entrance plays cleanly from t=0.
            self.lock_entered_at = Instant::now();
        }
        self.session_locked_ack = locked;
        if finished && matches!(self.stage, LockStage::Stage1 | LockStage::Stage2) {
            self.stage = LockStage::Unlocked;
            zeroize_string(&mut self.passphrase);
            self.verifying = false;
            self.auth_gen = self.auth_gen.wrapping_add(1);
            self.auth_rx = None;
        }
    }

    /// Fallback to full-screen `OverlayLayer::Overlay` when compositor lacks `ext-session-lock-v1`.
    pub fn on_session_lock_unavailable(&mut self) {
        self.use_overlay_fallback = true;
    }

    /// Transition from Stage 1 Ambient Rest -> Stage 2 Hairline Auth Slot.
    pub fn enter_stage2(&mut self, motion: MotionSpec, now: Instant) {
        if self.stage == LockStage::Stage2 {
            self.stage2_last_activity = now;
            return;
        }
        if self.stage != LockStage::Stage1 {
            return;
        }
        self.stage2_from_progress = self.stage2_progress(motion, now);
        self.stage = LockStage::Stage2;
        self.stage_changed_at = now;
        self.stage2_last_activity = now;
        self.auth_error = false;
        self.shear_started_at = None;
    }

    /// Return from Stage 2 back to quiet Stage 1 Ambient Rest (`0.0% GPU`), clearing passphrase.
    pub fn return_to_stage1(&mut self, motion: MotionSpec, now: Instant) {
        if self.stage != LockStage::Stage2 {
            return;
        }
        self.stage2_from_progress = self.stage2_progress(motion, now);
        self.stage = LockStage::Stage1;
        self.stage_changed_at = now;
        zeroize_string(&mut self.passphrase);
        self.verifying = false;
        self.auth_gen = self.auth_gen.wrapping_add(1);
        self.auth_rx = None;
        self.auth_error = false;
        self.shear_started_at = None;
    }

    /// Begin the 12-band `0px` Stepped Pixel-Shutter unlock dissolve immediately after auth success.
    pub fn begin_unlock_shutter(&mut self, motion: MotionSpec, now: Instant) {
        zeroize_string(&mut self.passphrase);
        self.verifying = false;
        self.auth_rx = None;
        self.auth_error = false;
        self.shear_started_at = None;
        if motion.enter_ms == 0 {
            self.stage = LockStage::Unlocked;
            self.shutter_started_at = None;
        } else {
            self.stage = LockStage::UnlockShutter;
            self.shutter_started_at = Some(now);
            self.stage_changed_at = now;
        }
    }

    /// Trigger wrong-password horizontal mechanical shear (`220ms`) and clear passphrase buffer.
    pub fn trigger_auth_failed(&mut self, now: Instant) {
        zeroize_string(&mut self.passphrase);
        self.verifying = false;
        self.auth_error = true;
        self.shear_started_at = Some(now);
        self.stage2_last_activity = now;
    }

    /// Submit current passphrase to a non-blocking verification worker thread.
    pub fn submit_passphrase(
        &mut self,
        username: String,
        wake_cb: Arc<dyn Fn() + Send + Sync>,
        now: Instant,
    ) -> bool {
        if self.stage != LockStage::Stage2 || self.verifying {
            return false;
        }
        if self.passphrase.is_empty() {
            self.trigger_auth_failed(now);
            return true;
        }
        if self.auth_in_flight.swap(true, Ordering::SeqCst) {
            return false;
        }
        self.verifying = true;
        self.auth_error = false;
        self.shear_started_at = None;
        self.stage2_last_activity = now;
        self.auth_gen = self.auth_gen.wrapping_add(1);
        let attempt_gen = self.auth_gen;

        let mut candidate = self.passphrase.clone();
        let (tx, rx) = mpsc::channel();
        self.auth_rx = Some(rx);
        let in_flight = Arc::clone(&self.auth_in_flight);

        let spawned = thread::Builder::new()
            .name("sigv-lock-auth".into())
            .spawn(move || {
                let ok = verify_user_password(&username, &candidate);
                zeroize_string(&mut candidate);
                let _ = tx.send((
                    attempt_gen,
                    if ok {
                        AuthWorkerResult::Success
                    } else {
                        AuthWorkerResult::Failed
                    },
                ));
                in_flight.store(false, Ordering::SeqCst);
                wake_cb();
            });
        if spawned.is_err() {
            self.auth_in_flight.store(false, Ordering::SeqCst);
            self.verifying = false;
            self.auth_rx = None;
            return false;
        }
        true
    }

    /// Handle keyboard events routed to `SurfaceId::Lock`.
    /// Returns `(changed, should_submit)`.
    pub fn on_key(
        &mut self,
        event: ShellKeyEvent,
        motion: MotionSpec,
        now: Instant,
    ) -> (bool, bool) {
        match self.stage {
            LockStage::Unlocked | LockStage::UnlockShutter => (false, false),
            LockStage::Stage1 => {
                // Any non-modifier key wakes Stage 2; printable characters are captured immediately.
                if is_modifier_only(event.keysym) {
                    return (false, false);
                }
                self.enter_stage2(motion, now);
                if let Some(txt) = event.utf8.as_deref()
                    && !event.ctrl
                    && !event.alt
                    && event.keysym != Keysym::Return
                    && event.keysym != Keysym::KP_Enter
                    && event.keysym != Keysym::Escape
                    && event.keysym != Keysym::space
                {
                    let clean: String = txt.chars().filter(|c| !c.is_control()).collect();
                    if !clean.is_empty() && self.passphrase.chars().count() < 128 {
                        self.passphrase.push_str(&clean);
                    }
                }
                (true, false)
            }
            LockStage::Stage2 => {
                if self.verifying {
                    if event.keysym == Keysym::Escape {
                        self.return_to_stage1(motion, now);
                        return (true, false);
                    }
                    return (false, false);
                }
                self.stage2_last_activity = now;
                match event.keysym {
                    Keysym::Escape => {
                        self.return_to_stage1(motion, now);
                        (true, false)
                    }
                    Keysym::Return | Keysym::KP_Enter => (true, true),
                    Keysym::BackSpace => {
                        if event.ctrl {
                            zeroize_string(&mut self.passphrase);
                        } else {
                            self.passphrase.pop();
                        }
                        self.auth_error = false;
                        (true, false)
                    }
                    Keysym::u if event.ctrl => {
                        zeroize_string(&mut self.passphrase);
                        self.auth_error = false;
                        (true, false)
                    }
                    _ => {
                        if !event.ctrl
                            && !event.alt
                            && let Some(txt) = event.utf8.as_deref()
                        {
                            let clean: String = txt.chars().filter(|c| !c.is_control()).collect();
                            if !clean.is_empty() && self.passphrase.chars().count() < 128 {
                                self.passphrase.push_str(&clean);
                                self.auth_error = false;
                                return (true, false);
                            }
                        }
                        (false, false)
                    }
                }
            }
        }
    }

    /// Handle pointer click on `LockCanvas` or `LockAuthSubmit`.
    /// Returns `(changed, should_submit)`.
    pub fn on_click(
        &mut self,
        widget: &WidgetId,
        motion: MotionSpec,
        now: Instant,
    ) -> (bool, bool) {
        match (self.stage, widget) {
            (LockStage::Stage1, _) => {
                self.enter_stage2(motion, now);
                (true, false)
            }
            (LockStage::Stage2, WidgetId::LockAuthSubmit) => (true, true),
            (LockStage::Stage2, _) => {
                self.stage2_last_activity = now;
                (false, false)
            }
            _ => (false, false),
        }
    }

    /// Advance Stage 1 <-> Stage 2 transitions, auth worker completion, 12s inactivity timeout,
    /// wrong-password shear, and 12-band unlock shutter.
    pub fn tick(&mut self, config: &SigvConfig, motion: MotionSpec, now: Instant) -> bool {
        let mut changed = false;

        // 1) Drain async password verification result (ignore stale cancelled generations)
        if let Some(rx) = &self.auth_rx
            && let Ok((attempt_gen, res)) = rx.try_recv()
        {
            self.auth_rx = None;
            if attempt_gen == self.auth_gen && self.stage == LockStage::Stage2 {
                match res {
                    AuthWorkerResult::Success => self.begin_unlock_shutter(motion, now),
                    AuthWorkerResult::Failed => self.trigger_auth_failed(now),
                }
                changed = true;
            }
        }

        // 2) Clear completed horizontal shear timestamp
        if let Some(t0) = self.shear_started_at {
            let dur = motion.scaled_ms(SHEAR_DURATION_MS as u32);
            if dur <= 1.0 || now.saturating_duration_since(t0).as_secs_f32() * 1000.0 >= dur {
                self.shear_started_at = None;
                changed = true;
            }
        }

        // 3) Stage 2 inactivity auto-return countdown -> Stage 1 (0.0% GPU)
        if self.stage == LockStage::Stage2 && !self.verifying {
            let timeout_s = config.lock.inactivity_timeout_secs.max(3) as f32;
            if now
                .saturating_duration_since(self.stage2_last_activity)
                .as_secs_f32()
                >= timeout_s
            {
                self.return_to_stage1(motion, now);
                changed = true;
            }
        }

        // 4) Finish 12-band stepped pixel-shutter dissolve -> Unlocked (0.0% GPU)
        if self.stage == LockStage::UnlockShutter {
            let total_ms = Self::shutter_total_ms(motion);
            let elapsed = self
                .shutter_started_at
                .map_or(total_ms, |t0| now.saturating_duration_since(t0).as_secs_f32() * 1000.0);
            if elapsed >= total_ms {
                self.stage = LockStage::Unlocked;
                self.shutter_started_at = None;
                changed = true;
            }
        }

        changed
    }

    pub fn is_animating(&self, motion: MotionSpec, now: Instant) -> bool {
        match self.stage {
            LockStage::Unlocked => false,
            LockStage::Stage1 => {
                // Initial 220ms enter-lock glide OR returning from Stage 2 -> Stage 1, then strictly 0Hz!
                let enter_dur = motion.scaled_ms(LOCK_ENTER_MS);
                let entering_lock = enter_dur > 1.0
                    && now
                        .saturating_duration_since(self.lock_entered_at)
                        .as_secs_f32()
                        * 1000.0
                        < enter_dur;
                if entering_lock {
                    return true;
                }
                if self.stage2_from_progress <= 0.001 {
                    return false;
                }
                let dur = motion.scaled_ms(motion.exit_ms);
                dur > 1.0
                    && now
                        .saturating_duration_since(self.stage_changed_at)
                        .as_secs_f32()
                        * 1000.0
                        < dur
            }
            LockStage::Stage2 => {
                // Only drive 60/120fps frame callbacks during the 200ms enter glide or 220ms
                // wrong-password horizontal shear; settled Stage 2 uses a lightweight 10Hz timer
                // for the 2px inactivity countdown rail so keystrokes stay instant with ~0% CPU.
                let enter_dur = motion.scaled_ms(motion.enter_ms);
                let entering = enter_dur > 1.0
                    && now
                        .saturating_duration_since(self.stage_changed_at)
                        .as_secs_f32()
                        * 1000.0
                        < enter_dur;
                let shearing = self.shear_started_at.is_some_and(|t0| {
                    let dur = motion.scaled_ms(SHEAR_DURATION_MS as u32);
                    dur > 1.0
                        && now.saturating_duration_since(t0).as_secs_f32() * 1000.0 < dur
                });
                entering || shearing
            }
            LockStage::UnlockShutter => {
                let total_ms = Self::shutter_total_ms(motion);
                self.shutter_started_at
                    .is_some_and(|t0| now.saturating_duration_since(t0).as_secs_f32() * 1000.0 < total_ms)
            }
        }
    }

    /// Optional one-shot deadline (drives lightweight 10Hz Stage-2 countdown rail & auto-return).
    pub fn next_deadline_ms(&self, config: &SigvConfig, motion: MotionSpec, now: Instant) -> Option<u64> {
        match self.stage {
            LockStage::Stage2 if !self.verifying => {
                let timeout_ms = config.lock.inactivity_timeout_secs.max(3) * 1000;
                let elapsed = now
                    .saturating_duration_since(self.stage2_last_activity)
                    .as_millis() as u64;
                let rem = timeout_ms.saturating_sub(elapsed);
                Some(rem.clamp(16, 100))
            }
            LockStage::UnlockShutter => {
                let total_ms = Self::shutter_total_ms(motion).ceil() as u64;
                let elapsed = self
                    .shutter_started_at
                    .map_or(total_ms, |t0| now.saturating_duration_since(t0).as_millis() as u64);
                Some(total_ms.saturating_sub(elapsed).max(16))
            }
            _ => None,
        }
    }

    /// Overlay spec for either:
    /// - `UnlockShutter`: full-screen transparent-backing 12-band stepped pixel shutter over live desktop
    /// - `use_overlay_fallback`: full-screen `OverlayLayer::Overlay` lock when compositor lacks `ext-session-lock-v1`
    pub fn overlay_spec(&self, motion: MotionSpec, now: Instant) -> Option<OverlaySpec> {
        let should_emit = match self.stage {
            LockStage::UnlockShutter => {
                let total_ms = Self::shutter_total_ms(motion);
                self.shutter_started_at
                    .is_some_and(|t0| now.saturating_duration_since(t0).as_secs_f32() * 1000.0 < total_ms)
            }
            LockStage::Stage1 | LockStage::Stage2 => self.use_overlay_fallback,
            LockStage::Unlocked => false,
        };
        if !should_emit {
            return None;
        }
        Some(OverlaySpec {
            id: SurfaceId::Lock,
            layer: OverlayLayer::Overlay,
            anchor: OverlayAnchor::FullScreen,
            margin: (0, 0, 0, 0),
            width: 0,
            height: 0,
            keyboard_exclusive: self.stage != LockStage::UnlockShutter,
            blur_enabled: false,
            blur_rects: Vec::new(),
            input_rects: Vec::new(),
            animating: self.is_animating(motion, now),
            relayout_while_animating: true,
            transform: LogicalMotionTransform::default(),
            ime_cursor_rect: None,
        })
    }

    /// Eased `0.0` (Stage 1) .. `1.0` (Stage 2) transition progress.
    fn stage2_progress(&self, motion: MotionSpec, now: Instant) -> f32 {
        match self.stage {
            LockStage::Stage2 => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if dur <= 1.0 {
                    1.0
                } else {
                    let t = (now
                        .saturating_duration_since(self.stage_changed_at)
                        .as_secs_f32()
                        * 1000.0
                        / dur)
                        .clamp(0.0, 1.0);
                    let eased = motion.enter_curve.sample(t);
                    self.stage2_from_progress + (1.0 - self.stage2_from_progress) * eased
                }
            }
            LockStage::Stage1 => {
                if self.stage2_from_progress <= 0.001 {
                    return 0.0;
                }
                let dur = motion.scaled_ms(motion.exit_ms);
                if dur <= 1.0 {
                    0.0
                } else {
                    let t = (now
                        .saturating_duration_since(self.stage_changed_at)
                        .as_secs_f32()
                        * 1000.0
                        / dur)
                        .clamp(0.0, 1.0);
                    let eased = motion.exit_curve.sample(t);
                    (self.stage2_from_progress * (1.0 - eased)).clamp(0.0, 1.0)
                }
            }
            _ => 0.0,
        }
    }

    /// Crisp linear piecewise horizontal mechanical shear (`0 -> -8 -> +7 -> -4 -> 0px`, zero bounce).
    fn shear_offset_px(&self, motion: MotionSpec, now: Instant) -> f32 {
        let Some(t0) = self.shear_started_at else {
            return 0.0;
        };
        let dur = motion.scaled_ms(SHEAR_DURATION_MS as u32);
        if dur <= 1.0 {
            return 0.0;
        }
        let u = (now.saturating_duration_since(t0).as_secs_f32() * 1000.0 / dur).clamp(0.0, 1.0);
        // Piecewise linear keyframes at 0.0, 0.25, 0.50, 0.75, 1.0
        if u < 0.25 {
            -8.0 * (u / 0.25)
        } else if u < 0.50 {
            -8.0 + 15.0 * ((u - 0.25) / 0.25)
        } else if u < 0.75 {
            7.0 - 11.0 * ((u - 0.50) / 0.25)
        } else {
            -4.0 * (1.0 - (u - 0.75) / 0.25)
        }
    }

    fn enter_progress(&self, motion: MotionSpec, now: Instant) -> f32 {
        let dur = motion.scaled_ms(LOCK_ENTER_MS);
        if dur <= 1.0 {
            return 1.0;
        }
        let u = (now
            .saturating_duration_since(self.lock_entered_at)
            .as_secs_f32()
            * 1000.0
            / dur)
            .clamp(0.0, 1.0);
        motion.enter_curve.sample(u)
    }

    fn shutter_total_ms(motion: MotionSpec) -> f32 {
        motion.scaled_ms(UNLOCK_FADE_MS)
    }

    /// Build the declarative UI tree for either Stage 1/Stage 2 lock surfaces or the simplified
    /// 180ms architectural veil unlock dissolve.
    pub fn build_element(
        &self,
        ctx: &LockRenderContext<'_>,
        is_primary: bool,
        motion: MotionSpec,
        logical_w: f32,
        logical_h: f32,
        now: Instant,
    ) -> Element {
        if self.stage == LockStage::UnlockShutter {
            return self.build_unlock_dissolve(ctx, motion, logical_w, logical_h, now);
        }

        let v2 = V2Tokens::from_polarity(
            ctx.tokens,
            ctx.config.theme.polarity,
            ctx.config.theme.material,
            ctx.config.theme.grain_opacity,
        );
        let enter_p = self.enter_progress(motion, now);
        let s2 = self.stage2_progress(motion, now);
        let dark_ink = ctx.wallpaper_mean_y > 0.30;
        let base_ink = if dark_ink {
            Rgba8::rgb(0x12, 0x16, 0x1e)
        } else {
            Rgba8::rgb(0xf6, 0xf8, 0xfc)
        };
        let ink = base_ink.with_alpha_f32(enter_p);
        let ink_sub = base_ink.with_alpha_f32(0.84 * enter_p);
        let ink_muted = base_ink.with_alpha_f32(0.68 * enter_p);
        let ink_border = base_ink.with_alpha_f32(0.24 * enter_p);

        // Background canvas: live wallpaper + Optical Wallpaper Contrast Guard linear veil
        let wall_bg = ctx.wallpaper_rgba.clone();
        let fallback_bg = v2.surface_base_solid;
        let backdrop_fn = Arc::new(move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
            let phys = rect.snap_physical(scale);
            if let Some((key, img_w, img_h, buf)) = &wall_bg {
                cmds.push(PaintCmd::RgbaImage {
                    rect: phys,
                    key: key.clone(),
                    width: *img_w,
                    height: *img_h,
                    rgba: Arc::clone(buf),
                });
            } else {
                cmds.push(PaintCmd::SolidQuad {
                    rect: phys,
                    color: fallback_bg,
                });
            }

            // Light wallpapers get a flat, more transparent paper wash: a vertical alpha
            // gradient over a near-white photo is where 8-bit banding is most visible, and a
            // uniform scrim has no spatial steps at all. Dark wallpapers keep the sculpted
            // top/mid/bottom vignette (banding is invisible there) with a fine dither.
            if dark_ink {
                let alpha = (0.28 + 0.08 * s2) * enter_p;
                cmds.push(PaintCmd::SolidQuad {
                    rect: phys,
                    color: Rgba8::rgb(246, 248, 252).with_alpha_f32(alpha),
                });
            } else {
                let base_rgb = Rgba8::rgb(6, 8, 12);
                let a_top = (0.34 + 0.14 * s2) * enter_p;
                let a_mid = (0.16 + 0.22 * s2) * enter_p;
                let a_bot = (0.30 + 0.16 * s2) * enter_p;
                let strips = (phys.h / 2).clamp(32, 768);
                for i in 0..strips {
                    let y0 = phys.y + (phys.h * i) / strips;
                    let y1 = phys.y + (phys.h * (i + 1)) / strips;
                    let u = (i as f32 + 0.5) / strips as f32;
                    let alpha = veil_alpha(u, a_top, a_mid, a_bot);
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: phys.x,
                            y: y0,
                            w: phys.w,
                            h: (y1 - y0).max(1),
                        },
                        color: dither_rgba(base_rgb, alpha, i),
                    });
                }
                cmds.push(PaintCmd::GrainQuad {
                    rect: phys,
                    color: Rgba8::rgb(8, 10, 14).with_alpha_f32(0.010),
                });
            }
        });

        // Perimeter registration header (▪ ▪ ■ top-left + Morse ticks top-right)
        let mut top_perimeter = row()
            .full_w()
            .px(28.0)
            .pt(22.0)
            .align_center()
            .children([reg_triad(v2.sig_vivid), spacer()]);

        if is_primary && ctx.config.lock.stage1_micro_widgets && s2 < 0.5 {
            let micro_alpha = (1.0 - s2 * 2.0).clamp(0.0, 1.0);
            let mut micro = row()
                .px(10.0)
                .py(4.0)
                .gap(10.0)
                .align_center()
                .border_all(1.0, ink_border.with_alpha_f32(0.24 * micro_alpha))
                .child(text(
                    format!("{:.0}° {}", ctx.weather.temp_c, ctx.weather.cond.to_uppercase()),
                    FontRole::Mono,
                    10.0,
                    ink_sub.with_alpha_f32(0.84 * micro_alpha),
                ));
            if ctx.sys.battery.present {
                let bat = ctx.sys.battery.percentage.round().clamp(0.0, 100.0) as u32;
                micro = micro.child(text(
                    format!("BAT {bat}%"),
                    FontRole::Mono,
                    10.0,
                    ink_muted.with_alpha_f32(0.72 * micro_alpha),
                ));
            }
            top_perimeter = top_perimeter.child(micro);
        } else {
            top_perimeter = top_perimeter.child(morse_ticks(v2.sig_vivid));
        }

        // Secondary monitors stay serene and clean (wallpaper + contrast scrim + perimeter marks).
        if !is_primary {
            return col()
                .w(logical_w)
                .h(logical_h)
                .bg_canvas(backdrop_fn)
                .id(WidgetId::LockCanvas)
                .clip()
                .children([
                    top_perimeter,
                    spacer(),
                    row()
                        .full_w()
                        .px(28.0)
                        .pb(22.0)
                        .align_center()
                        .children([morse_ticks(v2.sig_vivid), spacer()]),
                ]);
        }

        // Primary monitor: Monumental Upper-Middle-Third Clock (glides smoothly up & compacts in Stage 2)
        let now_dt = Local::now();
        let time_str = format!("{:02}:{:02}", now_dt.hour(), now_dt.minute());
        let date_str = format_lock_date(now_dt);
        let preset = DisplayFontPreset::parse_id(&ctx.config.lock.font_preset);

        let base_clock_px = (logical_w * 0.108).clamp(92.0, 148.0).round();
        // Quantize to two cached display clock sizes (Stage 1 rest vs Stage 2 compact) while
        // gliding `top_margin` smoothly so `swash`/`mask_atlas` never rasterizes intermediate sizes.
        let clock_px = if s2 < 0.5 {
            base_clock_px
        } else {
            (base_clock_px * 0.72).round()
        };
        let enter_glide_y = (1.0 - enter_p) * 14.0;
        let top_margin = ((logical_h * 0.095) - 42.0 * s2 + enter_glide_y).max(16.0);

        let clock_block = col()
            .full_w()
            .align_center()
            .pt(top_margin)
            .gap(8.0)
            .children([
                text(date_str, FontRole::Mono, 11.5, ink_sub),
                text_lh(
                    time_str,
                    preset.font_role(),
                    clock_px,
                    clock_px * 0.90,
                    ink,
                ),
            ]);

        // Stage 2 Simplified Hairline Auth Slot (zero bulky outer card!)
        let auth_block = if s2 > 0.02 {
            Some(self.build_stage2_auth_slot(
                ctx,
                &v2,
                ink,
                ink_muted,
                s2,
                motion,
                now,
            ))
        } else {
            None
        };

        // Quiet Bottom Stage 1 Wake Cue + Optional Lower-Left Pixel-Aperture Media Micro-Widget
        // Uses exact `1fr | auto | 1fr` symmetry so the wake cue stays dead-center even when micro-widgets are ON.
        let wake_alpha = ((1.0 - s2 * 1.8) * enter_p).clamp(0.0, 1.0);
        let left_slot_content = if ctx.config.lock.stage1_micro_widgets
            && wake_alpha > 0.05
            && ctx.sys.media.status != PlaybackStatus::Stopped
            && !ctx.sys.media.title.is_empty()
        {
            let (ak, aw, ah, abuf) = match &ctx.album_art {
                Some((k, w, h, b)) => (k.clone(), *w, *h, Some(Arc::clone(b))),
                None => ("lock-micro-art".into(), 1, 1, None),
            };
            row()
                .align_center()
                .gap(10.0)
                .px(8.0)
                .py(6.0)
                .border_all(1.0, ink_border.with_alpha_f32(0.24 * wake_alpha))
                .children([
                    pixel_aperture_artwork(
                        ak,
                        aw,
                        ah,
                        abuf,
                        36.0,
                        ctx.album_tokens.sig_vivid,
                        ctx.album_tokens.sig_soft,
                        false,
                    ),
                    col().gap(2.0).children([
                        text(
                            truncate(&ctx.sys.media.title, 20),
                            FontRole::SansMedium,
                            11.5,
                            ink.with_alpha_f32(wake_alpha),
                        ),
                        text(
                            truncate(&ctx.sys.media.artist, 22),
                            FontRole::Mono,
                            9.5,
                            ink_muted.with_alpha_f32(0.72 * wake_alpha),
                        ),
                    ]),
                ])
        } else {
            morse_ticks(v2.sig_vivid)
        };

        let left_wing = row()
            .grow(1.0)
            .basis(0.0)
            .min_w(0.0)
            .align_end()
            .child(left_slot_content);
        let right_wing = row().grow(1.0).basis(0.0).min_w(0.0);

        let mut bottom_bar = row()
            .full_w()
            .px(28.0)
            .pb(28.0)
            .align_end()
            .child(left_wing);

        if wake_alpha > 0.05 {
            bottom_bar = bottom_bar.child(
                row()
                    .px(14.0)
                    .py(6.0)
                    .shrink(0.0)
                    .align_center()
                    .justify_center()
                    .border_all(1.0, ink_border.with_alpha_f32(0.26 * wake_alpha))
                    .child(text(
                        "PRESS ANY KEY OR CLICK TO AUTHENTICATE",
                        FontRole::Mono,
                        10.0,
                        ink_sub.with_alpha_f32(0.84 * wake_alpha),
                    )),
            );
        }
        bottom_bar = bottom_bar.child(right_wing);

        let mut root = col()
            .w(logical_w)
            .h(logical_h)
            .bg_canvas(backdrop_fn)
            .id(WidgetId::LockCanvas)
            .clip()
            .children([top_perimeter, clock_block]);

        if let Some(auth) = auth_block {
            root = root.child(auth);
        }
        root = root.child(spacer()).child(bottom_bar);
        root
    }

    #[allow(clippy::too_many_arguments)]
    fn build_stage2_auth_slot(
        &self,
        ctx: &LockRenderContext<'_>,
        v2: &V2Tokens,
        ink: Rgba8,
        ink_muted: Rgba8,
        s2: f32,
        motion: MotionSpec,
        now: Instant,
    ) -> Element {
        let wrong = self.auth_error;
        let shear_x = self.shear_offset_px(motion, now);
        let slide_y = (1.0 - s2) * 14.0;
        let slot_w = 326.0_f32;

        // Quiet single-line identity above slot: `▪ USER` left, plain XKB layout right (no boxed pill)
        let ime_label = "EN";
        let user_row = row()
            .w(slot_w)
            .px(2.0)
            .align_center()
            .children([
                row().align_center().gap(7.0).children([
                    square(5.0, if wrong { v2.sig_tertiary } else { v2.sig_vivid }),
                    text(
                        ctx.username.to_uppercase(),
                        FontRole::Mono,
                        10.5,
                        ink.with_alpha_f32(0.88 * s2),
                    ),
                ]),
                spacer(),
                text(ime_label, FontRole::Mono, 10.0, ink_muted.with_alpha_f32(0.72 * s2)),
            ]);

        // Inactivity countdown rail remaining fraction (`1.0 -> 0.0`)
        let timeout_s = ctx.config.lock.inactivity_timeout_secs.max(3) as f32;
        let elapsed_s = now
            .saturating_duration_since(self.stage2_last_activity)
            .as_secs_f32();
        let rem_frac = if self.verifying {
            1.0
        } else {
            (1.0 - elapsed_s / timeout_s).clamp(0.0, 1.0)
        };

        let slot_bg = if wrong {
            let tint = v2.sig_tertiary;
            let base = if ctx.config.theme.material == Material::Matte {
                v2.surface_base_solid
            } else {
                v2.surface_base
            };
            blend_over(base, tint.with_alpha_f32(0.18))
        } else if ctx.config.theme.material == Material::Matte {
            v2.surface_base_solid
        } else {
            v2.surface_base
        };
        let slot_border = if wrong { v2.sig_tertiary } else { v2.outline };
        let wire_col = if wrong {
            v2.sig_tertiary.with_alpha_f32(0.85 * s2)
        } else {
            v2.v_48.with_alpha_f32(0.48 * s2)
        };
        let caret_col = if wrong { v2.sig_tertiary } else { v2.sig_vivid };
        let rail_bg = v2.hair_soft;
        let rail_fill = if wrong { v2.sig_tertiary } else { v2.sig_vivid };
        let v2_copy = *v2;

        // Passphrase squares (`6x6px ■`, `6px` gap) + static `2x15px --v` Signal Blade caret
        let pw_count = self.passphrase.chars().count().min(MAX_VISIBLE_SQUARES);
        let mut pw_inner = row()
            .grow(1.0)
            .h(40.0)
            .px(13.0)
            .align_center()
            .gap(6.0)
            .clip();
        if self.verifying {
            pw_inner = pw_inner.child(text(
                "VERIFYING…",
                FontRole::Mono,
                10.5,
                v2.sig_vivid,
            ));
        } else if pw_count == 0 {
            pw_inner = pw_inner.children([
                row().w(2.0).h(15.0).bg(caret_col).shrink(0.0),
                text(
                    "ENTER PASSPHRASE",
                    FontRole::Mono,
                    10.5,
                    v2.text_muted.with_alpha_f32(0.82 * s2),
                ),
            ]);
        } else {
            for _ in 0..pw_count {
                pw_inner = pw_inner.child(square(
                    V2Metrics::LOCK_GLYPH_PX,
                    v2.text_primary.with_alpha_f32(s2),
                ));
            }
            pw_inner = pw_inner.child(row().w(2.0).h(15.0).bg(caret_col).shrink(0.0));
        }

        let submit_btn = row()
            .w(40.0)
            .h(40.0)
            .shrink(0.0)
            .align_center()
            .justify_center()
            .border_left(1.0, v2.hair_soft)
            .hover_bg(v2.sig_vivid)
            .id(WidgetId::LockAuthSubmit)
            .child(svg_icon(
                "lock-submit-arrow",
                ICON_ARROW_RIGHT_SVG,
                15.0,
                v2.text_primary.with_alpha_f32(s2),
            ));

        // Single 40px-tall hairline bar with bottom 2px countdown rail
        let bar = row()
            .w(slot_w)
            .h(40.0)
            .bg(slot_bg.with_alpha_f32((f32::from(slot_bg.a) / 255.0) * s2))
            .border_all(1.0, slot_border.with_alpha_f32(s2))
            .bg_canvas(Arc::new(move |rect, scale, cmds| {
                let phys = rect.snap_physical(scale);
                push_mineral_grain(cmds, phys, &v2_copy);
            }))
            .fg_canvas(Arc::new(move |rect, scale, cmds| {
                let phys = rect.snap_physical(scale);
                let rh = snap_hairline_px(2.0, scale);
                let ry = phys.y + phys.h - rh;
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: phys.x,
                        y: ry,
                        w: phys.w,
                        h: rh,
                    },
                    color: rail_bg,
                });
                let fw = ((phys.w as f32) * rem_frac).round() as i32;
                if fw > 0 {
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: phys.x,
                            y: ry,
                            w: fw,
                            h: rh,
                        },
                        color: rail_fill,
                    });
                }
            }))
            .children([pw_inner, submit_btn]);

        // Frame padded `+4px` right/bottom so the passive `+4px` ghost wireframe echo never clips
        let slot_frame = row()
            .w(slot_w + 4.0)
            .h(44.0)
            .bg_canvas(Arc::new(move |rect, scale, cmds| {
                let body = LogicalRect::new(rect.x, rect.y, slot_w, 40.0).snap_physical(scale);
                push_offset_wireframe(
                    cmds,
                    body,
                    scale,
                    V2Metrics::WIRE_OFFSET_LOCK_PX,
                    V2Metrics::WIRE_OFFSET_LOCK_PX,
                    wire_col,
                );
            }))
            .child(bar);

        // Apply horizontal mechanical shear offset cleanly via left/right padding adjustment
        let shear_wrap = row()
            .w(slot_w + 32.0)
            .justify_center()
            .pl((16.0 + shear_x).max(0.0))
            .pr((16.0 - shear_x).max(0.0))
            .child(slot_frame);

        let mut cluster = col()
            .full_w()
            .align_center()
            .pt((14.0 + slide_y).max(0.0))
            .gap(8.0)
            .children([user_row, shear_wrap]);

        if wrong {
            cluster = cluster.child(text(
                "AUTHENTICATION FAILED",
                FontRole::Mono,
                10.0,
                v2.sig_tertiary,
            ));
        }

        cluster
    }

    /// Minimalist 180ms architectural veil dissolve over the newly unlocked desktop (2 quads total).
    fn build_unlock_dissolve(
        &self,
        ctx: &LockRenderContext<'_>,
        motion: MotionSpec,
        logical_w: f32,
        logical_h: f32,
        now: Instant,
    ) -> Element {
        let v2 = V2Tokens::from_polarity(
            ctx.tokens,
            ctx.config.theme.polarity,
            Material::Matte,
            ctx.config.theme.grain_opacity,
        );
        let elapsed_ms = self
            .shutter_started_at
            .map_or(0.0, |t0| now.saturating_duration_since(t0).as_secs_f32() * 1000.0);
        let dur = motion.scaled_ms(UNLOCK_FADE_MS).max(1.0);
        let u = (elapsed_ms / dur).clamp(0.0, 1.0);
        let rem = (1.0 - motion.exit_curve.sample(u)).clamp(0.0, 1.0);
        let veil_col = v2.surface_base_solid.with_alpha_f32(0.86 * rem);
        let blade_col = v2.sig_vivid.with_alpha_f32(0.75 * rem);

        canvas(Arc::new(move |rect, scale, cmds| {
            let phys = rect.snap_physical(scale);
            if rem <= 0.004 || phys.w <= 0 || phys.h <= 0 {
                return;
            }
            cmds.push(PaintCmd::SolidQuad {
                rect: phys,
                color: veil_col,
            });
            let bh = snap_hairline_px(2.0, scale);
            cmds.push(PaintCmd::SolidQuad {
                rect: PhysicalRect {
                    x: phys.x,
                    y: phys.y,
                    w: phys.w,
                    h: bh,
                },
                color: blade_col,
            });
            let _ = push_outline_1px;
        }))
        .w(logical_w)
        .h(logical_h)
    }
}

/// Verify Linux user credentials using the setuid PAM helper `/usr/bin/unix_chkpwd` (zero `unsafe`).
///
/// Inside an isolated dev sandbox (`SIGV_ISOLATED=1`), `"sigv"` or `$SIGV_LOCK_DEV_PASSWORD`
/// is also accepted immediately so developers can test the lock/unlock shutter smoothly in nested Niri
/// without typing their host login password. In real sessions (`SIGV_ISOLATED` unset), ONLY real
/// system `/usr/bin/unix_chkpwd` verification is permitted.
pub fn verify_user_password(username: &str, password: &str) -> bool {
    // Dev password shortcut is strictly compiled out of release builds (`--release`) so
    // setting `SIGV_ISOLATED=1` can never weaken production screen-lock authentication.
    #[cfg(debug_assertions)]
    if std::env::var_os("SIGV_ISOLATED").is_some() {
        let dev_pw = std::env::var("SIGV_LOCK_DEV_PASSWORD").unwrap_or_else(|_| "sigv".into());
        if password == dev_pw {
            return true;
        }
    }

    let helper = if std::path::Path::new("/usr/bin/unix_chkpwd").exists() {
        "/usr/bin/unix_chkpwd"
    } else if std::path::Path::new("/sbin/unix_chkpwd").exists() {
        "/sbin/unix_chkpwd"
    } else {
        return false;
    };

    let Ok(mut child) = Command::new(helper)
        .arg(username)
        .arg("nonull")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(password.as_bytes());
        let _ = stdin.write_all(&[0]);
        let _ = stdin.flush();
    }

    // Bound `unix_chkpwd` wait so a stalled PAM helper can never wedge lock authentication.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
                thread::sleep(Duration::from_millis(15));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn is_modifier_only(sym: Keysym) -> bool {
    matches!(
        sym,
        Keysym::Shift_L
            | Keysym::Shift_R
            | Keysym::Control_L
            | Keysym::Control_R
            | Keysym::Alt_L
            | Keysym::Alt_R
            | Keysym::Super_L
            | Keysym::Super_R
            | Keysym::Meta_L
            | Keysym::Meta_R
            | Keysym::Caps_Lock
            | Keysym::Num_Lock
    )
}

fn format_lock_date(dt: chrono::DateTime<Local>) -> String {
    let day_name = match dt.weekday() {
        chrono::Weekday::Mon => "MONDAY",
        chrono::Weekday::Tue => "TUESDAY",
        chrono::Weekday::Wed => "WEDNESDAY",
        chrono::Weekday::Thu => "THURSDAY",
        chrono::Weekday::Fri => "FRIDAY",
        chrono::Weekday::Sat => "SATURDAY",
        chrono::Weekday::Sun => "SUNDAY",
    };
    let month_name = match dt.month() {
        1 => "JAN",
        2 => "FEB",
        3 => "MAR",
        4 => "APR",
        5 => "MAY",
        6 => "JUN",
        7 => "JUL",
        8 => "AUG",
        9 => "SEP",
        10 => "OCT",
        11 => "NOV",
        _ => "DEC",
    };
    format!("{day_name} · {month_name} {:02}", dt.day())
}

fn blend_over(base: Rgba8, over: Rgba8) -> Rgba8 {
    let a = f32::from(over.a) / 255.0;
    let inv = 1.0 - a;
    Rgba8::rgba(
        (f32::from(over.r) * a + f32::from(base.r) * inv).round() as u8,
        (f32::from(over.g) * a + f32::from(base.g) * inv).round() as u8,
        (f32::from(over.b) * a + f32::from(base.b) * inv).round() as u8,
        base.a,
    )
}

fn truncate(s: &str, max_chars: usize) -> String {
    let clean = s.replace(['\r', '\n'], " ");
    let mut chars = clean.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn veil_ramp_is_continuous_and_dither_average_matches_alpha() {
        assert!((veil_alpha(0.0, 0.38, 0.20, 0.08) - 0.38).abs() < 1e-6);
        assert!((veil_alpha(0.52, 0.38, 0.20, 0.08) - 0.20).abs() < 1e-6);
        assert!((veil_alpha(1.0, 0.38, 0.20, 0.08) - 0.08).abs() < 1e-6);

        // Over one 4-row dither period the average alpha must stay within a fraction of one
        // 8-bit step; otherwise the veil would visibly darken or lighten.
        let base = Rgba8::rgb(246, 248, 252);
        for k in 0..100 {
            let alpha = k as f32 / 100.0;
            let avg: f32 = (0..4)
                .map(|row| f32::from(dither_rgba(base, alpha, row).a))
                .sum::<f32>()
                / 4.0;
            assert!(
                (avg - alpha * 255.0).abs() < 0.25,
                "alpha={alpha} average={avg}"
            );
        }
    }

    #[test]
    fn two_stage_lock_state_machine_transitions_and_zero_idle() {
        let mut lock = LockController::default();
        let cfg = SigvConfig::default();
        let motion = MotionSpec::default();
        let t0 = Instant::now();

        assert_eq!(lock.stage(), LockStage::Unlocked);
        assert!(!lock.wants_session_lock());

        // Lock enters Stage 1 with a brief 220ms enter-lock glide, then settles strictly to Zero-Idle!
        lock.lock(t0);
        assert_eq!(lock.stage(), LockStage::Stage1);
        assert!(lock.wants_session_lock());
        assert!(lock.is_animating(motion, t0));
        assert!(!lock.is_animating(motion, t0 + Duration::from_millis(260)));

        // Pressing a printable key immediately wakes Stage 2 and captures the character
        let (changed, submit) = lock.on_key(
            ShellKeyEvent {
                keysym: Keysym::s,
                utf8: Some("s".into()),
                ctrl: false,
                shift: false,
                alt: false,
            },
            motion,
            t0 + Duration::from_millis(300),
        );
        assert!(changed && !submit);
        assert_eq!(lock.stage(), LockStage::Stage2);
        assert_eq!(lock.passphrase, "s");

        // Pressing Esc clears passphrase and returns to Stage 1
        let (changed, _) = lock.on_key(
            ShellKeyEvent {
                keysym: Keysym::Escape,
                utf8: None,
                ctrl: false,
                shift: false,
                alt: false,
            },
            motion,
            t0 + Duration::from_millis(550),
        );
        assert!(changed);
        assert_eq!(lock.stage(), LockStage::Stage1);
        assert!(lock.passphrase.is_empty());
        // After exit transition settles (155ms), Stage 1 is strictly Zero-Idle again!
        assert!(!lock.is_animating(motion, t0 + Duration::from_millis(850)));

        // Re-enter Stage 2 -> wrong password shear -> simplified 180ms unlock dissolve -> Unlocked
        lock.enter_stage2(motion, t0 + Duration::from_millis(900));
        lock.trigger_auth_failed(t0 + Duration::from_millis(950));
        assert!(lock.auth_error);
        assert!(lock.shear_offset_px(motion, t0 + Duration::from_millis(1000)).abs() > 1.0);
        assert!(lock.tick(&cfg, motion, t0 + Duration::from_millis(1250)));
        assert_eq!(lock.shear_offset_px(motion, t0 + Duration::from_millis(1250)), 0.0);

        // Unlock dissolve releases ext-session-lock-v1 immediately and completes after 180ms
        lock.begin_unlock_shutter(motion, t0 + Duration::from_millis(1300));
        assert_eq!(lock.stage(), LockStage::UnlockShutter);
        assert!(!lock.wants_session_lock());
        assert!(lock.overlay_spec(motion, t0 + Duration::from_millis(1350)).is_some());
        assert!(lock.tick(&cfg, motion, t0 + Duration::from_millis(1550)));
        assert_eq!(lock.stage(), LockStage::Unlocked);
        assert!(lock.overlay_spec(motion, t0 + Duration::from_millis(1550)).is_none());
    }

    #[test]
    fn escape_during_verifying_cancels_attempt_and_ignores_stale_worker_result() {
        let motion = MotionSpec::default();
        let cfg = SigvConfig::default();
        let t0 = Instant::now();
        let mut lock = LockController::default();

        lock.lock(t0);
        lock.enter_stage2(motion, t0 + Duration::from_millis(250));
        lock.passphrase = "secret".into();
        let (_tx, rx) = mpsc::channel();
        lock.verifying = true;
        lock.auth_gen = 1;
        lock.auth_rx = Some(rx);

        // Pressing Esc while verifying cancels cleanly, zeroizes passphrase, and bumps auth_gen.
        let (changed, _) = lock.on_key(
            ShellKeyEvent {
                keysym: Keysym::Escape,
                utf8: None,
                ctrl: false,
                shift: false,
                alt: false,
            },
            motion,
            t0 + Duration::from_millis(300),
        );
        assert!(changed);
        assert!(!lock.verifying);
        assert!(lock.passphrase.is_empty());
        assert_eq!(lock.stage(), LockStage::Stage1);
        assert!(lock.auth_gen > 1);

        // Even if a stale result from attempt 1 arrives on a channel, it must not set auth_error.
        let (stale_tx, stale_rx) = mpsc::channel();
        let _ = stale_tx.send((1, AuthWorkerResult::Failed));
        lock.auth_rx = Some(stale_rx);
        assert!(!lock.tick(&cfg, motion, t0 + Duration::from_millis(600)));
        assert!(!lock.auth_error);
    }
}
