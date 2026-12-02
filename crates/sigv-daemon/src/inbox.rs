//! `sigv-inbox` — Clock + Day/Night Weather Atmosphere + Smooth Shutter Week <-> Month Calendar +
//! Dynamically-Sized Notification History Feed (`SURFACES.md §1.3`).
//!
//! Architectural highlights:
//! - Uses a stable screen-capped Wayland surface (`max_h <= output_h - 76`) with dynamic
//!   `blur_rects` and click-through `input_rects` so expanding/collapsing the calendar or
//!   adding/clearing notifications NEVER resizes the Wayland swapchain -> ZERO flash!
//! - Smooth 200ms `SIGV Expo` Week <-> Month shutter animation (`88px <-> 226px`).
//! - Card height hugs the actual notification count cleanly while guaranteeing the top header
//!   NEVER overflows off-screen (with wheel scrolling for long notification histories).

use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Datelike, Local, NaiveDate, Timelike};
use serde::Deserialize;
use sigv_chroma::{PolarityTokens, Rgba8};
use sigv_config::{BarEdge, Material, Polarity, SigvConfig};
use sigv_motion::MotionSpec;
use sigv_render::atlas::FontRole;
use sigv_render::kit::apply_surface_chrome;
use sigv_render::layout::{
    Element, PaintCmd, WidgetId, canvas, col, row, spacer, square, svg_icon, text,
};
use sigv_render::tokens::{V2Metrics, V2Tokens};
use sigv_render::wayland::{
    CurtainEdge, LogicalMotionTransform, OverlayAnchor, OverlayLayer, OverlaySpec,
};
use sigv_render::{LogicalRect, PhysicalRect, SurfaceId, snap_hairline_px};
use sigv_sys::notifications::{IncomingNotification, NotifyUrgency};

const INBOX_W: u32 = 392;
const ATMO_H: f32 = 192.0;
const CAL_WEEK_H: f32 = 96.0;
const CAL_MONTH_H: f32 = 268.0;
const FEED_HEADER_H: f32 = 60.0;
const FEED_EMPTY_H: f32 = 42.0;
const FEED_ITEM_H: f32 = 66.0;
const MAX_HISTORY: usize = 32;

const ICON_SUN_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="5" y="5" width="6" height="6"/>
  <line x1="8" y1="1.5" x2="8" y2="3"/>
  <line x1="8" y1="13" x2="8" y2="14.5"/>
  <line x1="1.5" y1="8" x2="3" y2="8"/>
  <line x1="13" y1="8" x2="14.5" y2="8"/>
</svg>"##;

const ICON_MOON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M11.8 10.6 A4.6 4.6 0 1 1 6.4 3.2 A3.6 3.6 0 0 0 11.8 10.6 Z"/>
</svg>"##;

/// Live weather payload pushed by `helpers/weather_openmeteo.py` (`slot = "inbox.weather"`).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct WeatherData {
    pub temp_c: f32,
    pub cond: String,
    pub low_c: f32,
    pub high_c: f32,
    pub sunrise: String,
    pub sunset: String,
    pub sunrise_min: u32,
    pub sunset_min: u32,
    pub hourly_norm: Vec<f32>,
}

impl Default for WeatherData {
    fn default() -> Self {
        Self {
            temp_c: 14.0,
            cond: "Clear".into(),
            low_c: 11.0,
            high_c: 18.0,
            sunrise: "07:12".into(),
            sunset: "17:48".into(),
            sunrise_min: 7 * 60 + 12,
            sunset_min: 17 * 60 + 48,
            hourly_norm: vec![
                0.22, 0.18, 0.16, 0.26, 0.44, 0.68, 0.86, 0.98, 0.82, 0.62, 0.42, 0.28,
            ],
        }
    }
}

/// Scheduled calendar event pushed by `helpers/agenda_local.py` (`slot = "inbox.agenda"`).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct AgendaEvent {
    pub id: String,
    /// ISO date string `"YYYY-MM-DD"`.
    pub date: String,
    pub time: String,
    pub title: String,
    pub accent: String,
}

impl Default for AgendaEvent {
    fn default() -> Self {
        Self {
            id: String::new(),
            date: String::new(),
            time: "09:00".into(),
            title: "Focus block".into(),
            accent: "vivid".into(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
struct AgendaPayload {
    events: Vec<AgendaEvent>,
}

#[derive(Debug, Clone)]
pub struct ArchivedNotification {
    pub item: IncomingNotification,
    pub time_label: String,
    pub exiting_at: Option<Instant>,
    pub clicked: bool,
}

impl ArchivedNotification {
    fn is_exiting(&self) -> bool {
        self.exiting_at.is_some()
    }

    /// Eased `0.0..=1.0` visibility progress for click/dismiss right-edge slice + FLIP collapse.
    fn visibility_progress(&self, motion: MotionSpec, now: Instant) -> f32 {
        let Some(t0) = self.exiting_at else {
            return 1.0;
        };
        if now < t0 {
            return 1.0;
        }
        let dur = motion.scaled_ms(motion.exit_ms);
        if dur <= 0.0 {
            return 0.0;
        }
        let elapsed = now.saturating_duration_since(t0).as_secs_f32() * 1000.0;
        if elapsed >= dur {
            0.0
        } else {
            1.0 - motion.exit_curve.sample((elapsed / dur).clamp(0.0, 1.0))
        }
    }

    fn exit_finished(&self, motion: MotionSpec, now: Instant) -> bool {
        let Some(t0) = self.exiting_at else {
            return false;
        };
        if now < t0 {
            return false;
        }
        let dur = motion.scaled_ms(motion.exit_ms);
        dur <= 0.0 || now.saturating_duration_since(t0).as_secs_f32() * 1000.0 >= dur
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InboxPhase {
    Closed,
    Entering,
    Open,
    Exiting,
}

/// Stateful controller for `sigv-inbox` smooth calendar shutter, dynamic height, and history scroll.
#[derive(Debug)]
pub struct InboxController {
    phase: InboxPhase,
    phase_started: Instant,
    month_expanded: bool,
    cal_from: f32,
    cal_to: f32,
    cal_started: Instant,
    month_offset: i32,
    selected_day: Option<u32>,
    history: Vec<ArchivedNotification>,
    scroll_px: f32,
    output_logical_h: u32,
    weather: Option<WeatherData>,
    agenda: Vec<AgendaEvent>,
}

impl Default for InboxController {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            phase: InboxPhase::Closed,
            phase_started: now,
            month_expanded: false,
            cal_from: 0.0,
            cal_to: 0.0,
            cal_started: now,
            month_offset: 0,
            selected_day: None,
            history: Vec::new(),
            scroll_px: 0.0,
            output_logical_h: 900,
            weather: None,
            agenda: Vec::new(),
        }
    }
}

impl InboxController {
    pub fn is_mapped(&self) -> bool {
        self.phase != InboxPhase::Closed
    }

    pub fn is_open_or_entering(&self) -> bool {
        matches!(self.phase, InboxPhase::Open | InboxPhase::Entering)
    }

    /// Live weather data from `inbox.weather` helper (or crisp default baseline).
    pub fn weather_data(&self) -> WeatherData {
        self.weather.clone().unwrap_or_default()
    }

    /// Today's sorted agenda events from `inbox.agenda` helper (or empty if none scheduled).
    pub fn today_agenda(&self) -> Vec<AgendaEvent> {
        let today_iso = Local::now().format("%Y-%m-%d").to_string();
        let mut today: Vec<AgendaEvent> = self
            .agenda
            .iter()
            .filter(|ev| ev.date.is_empty() || ev.date == today_iso)
            .cloned()
            .collect();
        if today.is_empty() && !self.agenda.is_empty() {
            today = self.agenda.iter().take(3).cloned().collect();
        }
        today.sort_by(|a, b| a.time.cmp(&b.time));
        today
    }

    pub fn set_output_logical_height(&mut self, h: u32) {
        if h >= 480 {
            self.output_logical_h = h;
        }
    }

    pub fn toggle(&mut self, motion: MotionSpec, now: Instant) {
        if self.is_open_or_entering() {
            self.close(motion, now);
        } else {
            self.open(motion, now);
        }
    }

    pub fn open(&mut self, motion: MotionSpec, now: Instant) {
        self.phase = if motion.enter_ms == 0 {
            InboxPhase::Open
        } else {
            InboxPhase::Entering
        };
        self.phase_started = now;
    }

    pub fn close(&mut self, motion: MotionSpec, now: Instant) {
        if self.phase == InboxPhase::Closed {
            return;
        }
        self.phase = if motion.exit_ms == 0 {
            InboxPhase::Closed
        } else {
            InboxPhase::Exiting
        };
        self.phase_started = now;
    }

    pub fn archive_notification(&mut self, item: IncomingNotification) {
        let time_label = Local::now().format("%H:%M").to_string();
        if let Some(existing) = self.history.iter_mut().find(|n| n.item.id == item.id) {
            existing.item = item;
            existing.time_label = time_label;
            existing.exiting_at = None;
            existing.clicked = false;
            return;
        }
        self.history.insert(
            0,
            ArchivedNotification {
                item,
                time_label,
                exiting_at: None,
                clicked: false,
            },
        );
        if self.history.len() > MAX_HISTORY {
            self.history.truncate(MAX_HISTORY);
        }
        self.scroll_px = 0.0;
    }

    pub fn history_count(&self) -> usize {
        self.history.iter().filter(|n| !n.is_exiting()).count()
    }

    /// Trigger micro-staggered architectural shutter dismissal across visible archived notifications.
    pub fn clear_history(&mut self, motion: MotionSpec, now: Instant) -> bool {
        let active_any = self.history.iter().any(|n| !n.is_exiting());
        if !active_any {
            return false;
        }
        if motion.exit_ms == 0 {
            self.history.clear();
            self.scroll_px = 0.0;
            return true;
        }
        // Keep only the visible slice so clearing 32 items completes cleanly in <= 215ms.
        let first_idx = ((self.scroll_px / FEED_ITEM_H).floor() as usize).min(self.history.len());
        if first_idx > 0 {
            self.history.drain(0..first_idx);
        }
        self.history.truncate(8);
        self.scroll_px = 0.0;
        for (i, n) in self.history.iter_mut().enumerate() {
            if !n.is_exiting() {
                let delay = ((i as u32) * motion.stagger_ms).min(motion.stagger_cap_ms);
                n.exiting_at = Some(now + Duration::from_millis(u64::from(delay)));
            }
        }
        true
    }

    /// Click an archived notification: flash 2px Signal Blade for 45ms then smoothly slice out.
    pub fn click_history(&mut self, id: u32, motion: MotionSpec, now: Instant) -> bool {
        if let Some(entry) = self
            .history
            .iter_mut()
            .find(|n| n.item.id == id && !n.is_exiting())
        {
            if motion.exit_ms == 0 {
                self.history.retain(|n| n.item.id != id);
            } else {
                entry.clicked = true;
                entry.exiting_at = Some(now + Duration::from_millis(45));
            }
            true
        } else {
            false
        }
    }

    /// Dismiss a single archived notification with 155ms right-edge slice + FLIP collapse.
    pub fn dismiss_history(&mut self, id: u32, motion: MotionSpec, now: Instant) -> bool {
        if let Some(entry) = self
            .history
            .iter_mut()
            .find(|n| n.item.id == id && !n.is_exiting())
        {
            if motion.exit_ms == 0 {
                self.history.retain(|n| n.item.id != id);
            } else {
                entry.exiting_at = Some(now);
            }
            true
        } else {
            false
        }
    }

    fn is_items_animating(&self) -> bool {
        self.history.iter().any(|n| n.is_exiting())
    }

    fn total_list_height(&self, motion: MotionSpec, now: Instant) -> f32 {
        self.history
            .iter()
            .map(|n| FEED_ITEM_H * n.visibility_progress(motion, now))
            .sum()
    }

    fn max_scroll_px(&self, motion: MotionSpec, now: Instant) -> f32 {
        if self.history.is_empty() {
            return 0.0;
        }
        let (card_h, cal_h) = self.compute_card_height(motion, now);
        let avail_feed_h = (card_h - ATMO_H - cal_h - FEED_HEADER_H).max(FEED_EMPTY_H);
        let total_list_h = self.total_list_height(motion, now);
        (total_list_h - avail_feed_h).max(0.0)
    }

    pub fn scroll_feed(&mut self, delta_y: f64, motion: MotionSpec, now: Instant) -> bool {
        let max_px = self.max_scroll_px(motion, now);
        if max_px <= 0.5 {
            return false;
        }
        // Normalize discrete mouse wheel clicks (+-1..+-3) vs pixel-space touchpad/axis deltas.
        let step_px = if delta_y.abs() <= 3.0 {
            (delta_y as f32) * 44.0
        } else {
            (delta_y as f32) * 2.4
        };
        let next = (self.scroll_px + step_px).clamp(0.0, max_px);
        let changed = (next - self.scroll_px).abs() > 0.1;
        self.scroll_px = next;
        changed
    }

    pub fn toggle_calendar_mode(&mut self, motion: MotionSpec, now: Instant) {
        let cur = self.cal_progress(motion, now);
        self.month_expanded = !self.month_expanded;
        if !self.month_expanded {
            self.month_offset = 0;
        }
        self.cal_from = cur;
        self.cal_to = if self.month_expanded { 1.0 } else { 0.0 };
        self.cal_started = now;
    }

    pub fn shift_month(&mut self, delta: i8) {
        self.month_offset = (self.month_offset + i32::from(delta)).clamp(-24, 24);
        self.selected_day = None;
    }

    pub fn select_day(&mut self, day: u8) {
        self.selected_day = Some(u32::from(day));
    }

    /// Ingest live weather payload from `helpers/weather_openmeteo.py` (`slot = "inbox.weather"`).
    pub fn update_weather(&mut self, raw: &serde_json::Value) -> bool {
        let Ok(parsed) = serde_json::from_value::<WeatherData>(raw.clone()) else {
            return false;
        };
        self.weather = Some(parsed);
        true
    }

    /// Ingest live calendar events from `helpers/agenda_local.py` (`slot = "inbox.agenda"`).
    pub fn update_agenda(&mut self, raw: &serde_json::Value) -> bool {
        let Ok(parsed) = serde_json::from_value::<AgendaPayload>(raw.clone()) else {
            return false;
        };
        self.agenda = parsed.events;
        true
    }

    /// ISO `"YYYY-MM-DD"` date string for the currently selected calendar day (or today).
    pub fn selected_iso_date(&self) -> String {
        let today = Local::now().date_naive();
        let (y, m) = add_months(today.year(), today.month(), self.month_offset);
        let max_d = days_in_month(y, m);
        let d = self
            .selected_day
            .unwrap_or_else(|| {
                if self.month_offset == 0 {
                    today.day()
                } else {
                    1
                }
            })
            .clamp(1, max_d);
        format!("{y:04}-{m:02}-{d:02}")
    }

    fn has_event_on(&self, year: i32, month: u32, day: u32) -> bool {
        let key = format!("{year:04}-{month:02}-{day:02}");
        self.agenda.iter().any(|ev| ev.date == key)
    }

    fn events_for_date(&self, iso_date: &str) -> Vec<&AgendaEvent> {
        self.agenda
            .iter()
            .filter(|ev| ev.date == iso_date)
            .collect()
    }

    fn cal_progress(&self, motion: MotionSpec, now: Instant) -> f32 {
        if (self.cal_from - self.cal_to).abs() < 0.001 {
            return self.cal_to;
        }
        let raw_ms = if self.cal_to > self.cal_from {
            motion.enter_ms
        } else {
            motion.exit_ms
        };
        let dur = motion.scaled_ms(raw_ms);
        if dur <= 0.0 {
            return self.cal_to;
        }
        let elapsed = now.saturating_duration_since(self.cal_started).as_secs_f32() * 1000.0;
        if elapsed >= dur {
            return self.cal_to;
        }
        let t = (elapsed / dur).clamp(0.0, 1.0);
        let eased = if self.cal_to > self.cal_from {
            motion.enter_curve.sample(t)
        } else {
            motion.exit_curve.sample(t)
        };
        self.cal_from + (self.cal_to - self.cal_from) * eased
    }

    fn is_cal_animating(&self, motion: MotionSpec, now: Instant) -> bool {
        if (self.cal_from - self.cal_to).abs() < 0.001 {
            return false;
        }
        let raw_ms = if self.cal_to > self.cal_from {
            motion.enter_ms
        } else {
            motion.exit_ms
        };
        let dur = motion.scaled_ms(raw_ms);
        now.saturating_duration_since(self.cal_started).as_secs_f32() * 1000.0 < dur
    }

    /// Stable maximum Wayland surface height strictly bounded inside the monitor viewport.
    fn max_surface_height(&self) -> u32 {
        self.output_logical_h.saturating_sub(76).clamp(440, 740)
    }

    /// Dynamic visible card height hugging notification count without ever overflowing screen height.
    fn compute_card_height(&self, motion: MotionSpec, now: Instant) -> (f32, f32) {
        let cal_t = self.cal_progress(motion, now);
        let cal_h = CAL_WEEK_H + (CAL_MONTH_H - CAL_WEEK_H) * cal_t;
        let list_h = self.total_list_height(motion, now);
        let feed_body_h = if self.history.is_empty() {
            FEED_EMPTY_H
        } else {
            list_h.max(FEED_EMPTY_H) + 8.0
        };
        let desired = ATMO_H + cal_h + FEED_HEADER_H + feed_body_h;
        let max_h = self.max_surface_height() as f32;
        (desired.min(max_h), cal_h)
    }

    pub fn is_animating(&self, motion: MotionSpec, now: Instant) -> bool {
        if self.is_cal_animating(motion, now) || self.is_items_animating() {
            return true;
        }
        match self.phase {
            InboxPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            InboxPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            _ => false,
        }
    }

    pub fn tick(&mut self, motion: MotionSpec, now: Instant) -> bool {
        let mut changed = false;
        let before = self.history.len();
        self.history.retain(|n| !n.exit_finished(motion, now));
        if self.history.len() != before {
            let max_px = self.max_scroll_px(motion, now);
            self.scroll_px = self.scroll_px.clamp(0.0, max_px);
            changed = true;
        }
        if (self.cal_from - self.cal_to).abs() >= 0.001 && !self.is_cal_animating(motion, now) {
            self.cal_from = self.cal_to;
            changed = true;
        }
        match self.phase {
            InboxPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = InboxPhase::Open;
                    changed = true;
                }
            }
            InboxPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = InboxPhase::Closed;
                    changed = true;
                }
            }
            _ => {}
        }
        changed
    }

    pub fn overlay_spec(
        &self,
        config: &SigvConfig,
        motion: MotionSpec,
        now: Instant,
    ) -> Option<OverlaySpec> {
        if self.phase == InboxPhase::Closed {
            return None;
        }

        let surface_h = self.max_surface_height();
        let (card_h_f, _) = self.compute_card_height(motion, now);
        let card_h = (card_h_f.round() as i32).clamp(1, surface_h as i32);

        let gap = V2Metrics::POPOVER_GAP_PX;
        let lat = V2Metrics::SCREEN_EDGE_MARGIN_PX;
        let (anchor, margin, curtain, shift_vec, anchor_bottom) = match config.bar.edge {
            BarEdge::Bottom => (
                OverlayAnchor::BottomRight,
                (0, lat, gap, 0),
                CurtainEdge::Bottom,
                (0.0, 1.0),
                true,
            ),
            BarEdge::Top => (
                OverlayAnchor::TopRight,
                (gap, lat, 0, 0),
                CurtainEdge::Top,
                (0.0, -1.0),
                false,
            ),
            BarEdge::Left => (
                OverlayAnchor::BottomLeft,
                (0, 0, lat, gap),
                CurtainEdge::Left,
                (-1.0, 0.0),
                true,
            ),
        };

        let card_y = if anchor_bottom {
            (surface_h as i32 - card_h).max(0)
        } else {
            0
        };
        let active_rect = vec![(0, card_y, INBOX_W as i32, card_h)];

        let progress = match self.phase {
            InboxPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if dur <= 0.0 {
                    1.0
                } else {
                    let t = (now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 / dur)
                        .clamp(0.0, 1.0);
                    motion.enter_curve.sample(t)
                }
            }
            InboxPhase::Open => 1.0,
            InboxPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                if dur <= 0.0 {
                    0.0
                } else {
                    let t = (now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 / dur)
                        .clamp(0.0, 1.0);
                    1.0 - motion.exit_curve.sample(t)
                }
            }
            InboxPhase::Closed => 0.0,
        };

        let rem = 1.0 - progress;
        // Scale vertical curtain progress to the active card fraction so open/close sweeps
        // tightly across the visible card height rather than empty transparent space above it.
        let surface_clip_open = if progress >= 0.999 || curtain == CurtainEdge::Left {
            progress
        } else {
            ((card_h_f / surface_h.max(1) as f32) * progress).clamp(0.0, 1.0)
        };
        Some(OverlaySpec {
            id: SurfaceId::Inbox,
            layer: OverlayLayer::Overlay,
            anchor,
            margin,
            width: INBOX_W,
            height: surface_h,
            keyboard_exclusive: false,
            blur_enabled: config.theme.material == Material::Blur,
            blur_rects: active_rect.clone(),
            input_rects: active_rect,
            animating: self.is_animating(motion, now),
            relayout_while_animating: self.is_cal_animating(motion, now) || self.is_items_animating(),
            transform: LogicalMotionTransform {
                offset_x: shift_vec.0 * motion.shift_px * rem,
                offset_y: shift_vec.1 * motion.shift_px * rem,
                curtain_edge: curtain,
                clip_open: surface_clip_open,
                opacity: 1.0,
            },
            ime_cursor_rect: None,
        })
    }

    pub fn build_element(
        &self,
        config: &SigvConfig,
        tokens: &PolarityTokens,
        motion: MotionSpec,
        logical_w: f32,
        logical_h: f32,
        now: Instant,
    ) -> Element {
        let dark = config.theme.polarity == Polarity::Dark;
        let v2 = V2Tokens::from_polarity(
            tokens,
            config.theme.polarity,
            config.theme.material,
            config.theme.grain_opacity,
        );

        let tint = if dark {
            tokens.sig_soft.with_alpha_f32(0.11)
        } else {
            tokens.sig_soft.with_alpha_f32(0.66)
        };
        let elev_sub = if dark {
            Rgba8::rgba(255, 255, 255, 13)
        } else {
            Rgba8::rgba(12, 16, 24, 13)
        };
        let zone_hi = if dark {
            Rgba8::rgba(255, 255, 255, 8)
        } else {
            Rgba8::rgba(255, 255, 255, 42)
        };
        let zone_deep = if dark {
            Rgba8::rgba(0, 0, 0, 68)
        } else {
            Rgba8::rgba(12, 16, 24, 18)
        };
        let hair = tokens.border_hairline;

        let now_local = Local::now();
        let today = now_local.date_naive();
        let hour = now_local.hour();
        let mins_of_day = hour * 60 + now_local.minute();
        let wx_live = self.weather.clone().unwrap_or_default();
        let sunrise_m = wx_live.sunrise_min.clamp(180, 720);
        let sunset_m = wx_live.sunset_min.clamp(sunrise_m + 60, 1380);
        let is_day = mins_of_day >= sunrise_m && mins_of_day <= sunset_m;

        let (card_h, cal_h) = self.compute_card_height(motion, now);
        let cal_t = self.cal_progress(motion, now);

        // 1. Atmosphere Zone (1:1 Stage 2: Clock + Live Weather -> 12-Bar Histogram ABOVE Solar Rail)
        let time_str = now_local.format("%H:%M").to_string();
        let date_str = now_local.format("%A, %b %d").to_string();
        let day_frac = (mins_of_day as f32 / 1440.0).clamp(0.02, 0.98);
        let sr_frac = (sunrise_m as f32 / 1440.0).clamp(0.05, 0.48);
        let ss_frac = (sunset_m as f32 / 1440.0).clamp(sr_frac + 0.08, 0.95);
        let sun_col = if is_day {
            tokens.sig_vivid
        } else {
            tokens.sig_secondary
        };
        let day_span_col = tokens.text_muted.with_alpha_f32(0.65);
        let tick_col = tokens.text_muted;
        let daylight_mins = sunset_m.saturating_sub(sunrise_m);
        let solar_status = if is_day {
            format!("Daylight {}h {}m", daylight_mins / 60, daylight_mins % 60)
        } else if mins_of_day < sunrise_m {
            let rem = sunrise_m - mins_of_day;
            format!("Sunrise in {}h {}m", rem / 60, rem % 60)
        } else {
            format!("Night · {}", wx_live.cond)
        };

        let solar_rail = canvas(Arc::new(
            move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
                let phys = rect.snap_physical(scale);
                let line_h = snap_hairline_px(2.0, scale);
                let cy = phys.y + (phys.h - line_h) / 2;
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: phys.x,
                        y: cy,
                        w: phys.w,
                        h: line_h,
                    },
                    color: hair,
                });
                // Daylight span with 1x6px sunrise/sunset end ticks.
                let sx0 = phys.x + ((phys.w as f32) * sr_frac).round() as i32;
                let sx1 = phys.x + ((phys.w as f32) * ss_frac).round() as i32;
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: sx0,
                        y: cy,
                        w: (sx1 - sx0).max(1),
                        h: line_h,
                    },
                    color: day_span_col,
                });
                let tick_w = snap_hairline_px(1.0, scale);
                let tick_h = snap_hairline_px(6.0, scale);
                let tick_y = phys.y + (phys.h - tick_h) / 2;
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: sx0,
                        y: tick_y,
                        w: tick_w,
                        h: tick_h,
                    },
                    color: tick_col,
                });
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: (sx1 - tick_w).max(sx0),
                        y: tick_y,
                        w: tick_w,
                        h: tick_h,
                    },
                    color: tick_col,
                });
                // Current solar/lunar 6x6px registration square.
                let sq = snap_hairline_px(6.0, scale);
                let px = (phys.x + ((phys.w as f32) * day_frac).round() as i32 - sq / 2)
                    .clamp(phys.x, phys.x + phys.w - sq);
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: px,
                        y: phys.y + (phys.h - sq) / 2,
                        w: sq,
                        h: sq,
                    },
                    color: sun_col,
                });
            },
        ))
        .full_w()
        .h(10.0);

        let sig_v = tokens.sig_vivid;
        let sig_s = tokens.sig_secondary;
        let cur_bucket = ((hour / 2) as usize).min(11);
        let mut temps: [f32; 12] = [0.22, 0.18, 0.16, 0.26, 0.44, 0.68, 0.86, 0.98, 0.82, 0.62, 0.42, 0.28];
        if wx_live.hourly_norm.len() >= 12 {
            for (dst, &src) in temps.iter_mut().zip(wx_live.hourly_norm.iter().take(12)) {
                *dst = src.clamp(0.12, 1.0);
            }
        }
        let temp_val = if self.weather.is_some() {
            wx_live.temp_c.round() as i32
        } else {
            (11.0 + temps[cur_bucket] * 7.0).round() as i32
        };
        let wx_sub_label = format!(
            "{} · {}° / {}°",
            if is_day || self.weather.is_some() {
                wx_live.cond.as_str()
            } else {
                "Clear Night"
            },
            wx_live.low_c.round() as i32,
            wx_live.high_c.round() as i32,
        );
        let sr_label = format!("{} ↑", wx_live.sunrise);
        let ss_label = format!("↓ {}", wx_live.sunset);
        let wx_bars = canvas(Arc::new(
            move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
                let phys = rect.snap_physical(scale);
                let base_h = snap_hairline_px(1.0, scale);
                let pad_b = snap_hairline_px(2.0, scale);
                let plot_h = (phys.h - base_h - pad_b).max(4);
                let step = phys.w as f32 / 12.0;
                let gap = snap_hairline_px(4.0, scale) as f32;
                for (i, &frac) in temps.iter().enumerate() {
                    let x0 = phys.x + (i as f32 * step).round() as i32;
                    let x1 = if i == 11 {
                        phys.x + phys.w
                    } else {
                        phys.x + ((i as f32 + 1.0) * step - gap).round() as i32
                    };
                    let bw = (x1 - x0).max(2);
                    let bh = ((plot_h as f32) * frac).round().max(3.0) as i32;
                    let col = if i == cur_bucket {
                        sig_v
                    } else if frac >= 0.62 {
                        sig_s.with_alpha_f32(0.82)
                    } else {
                        hair
                    };
                    cmds.push(PaintCmd::SolidQuad {
                        rect: PhysicalRect {
                            x: x0,
                            y: phys.y + plot_h - bh,
                            w: bw,
                            h: bh,
                        },
                        color: col,
                    });
                }
                // Crisp 1px bottom baseline under the 12-bar temperature profile (.wx-bars).
                cmds.push(PaintCmd::SolidQuad {
                    rect: PhysicalRect {
                        x: phys.x,
                        y: phys.y + phys.h - base_h,
                        w: phys.w,
                        h: base_h,
                    },
                    color: hair,
                });
            },
        ))
        .full_w()
        .h(28.0);

        let atmo_zone = col()
            .full_w()
            .h(ATMO_H)
            .px(24.0)
            .py(18.0)
            .gap(12.0)
            .bg(zone_hi)
            .shrink(0.0)
            .children([
                row().full_w().align_center().justify_between().children([
                    col().gap(4.0).children([
                        text(time_str, FontRole::SansLight, 50.0, tokens.text_primary),
                        text(date_str, FontRole::SansRegular, 12.5, tokens.text_secondary),
                    ]),
                    col().align_center().gap(5.0).children([
                        row().align_center().gap(8.0).children([
                            svg_icon(
                                if is_day { "wx-sun" } else { "wx-moon" },
                                if is_day { ICON_SUN_SVG } else { ICON_MOON_SVG },
                                18.0,
                                sun_col,
                            ),
                            text(
                                format!("{temp_val}°"),
                                FontRole::SansLight,
                                36.0,
                                tokens.text_primary,
                            ),
                        ]),
                        text(wx_sub_label, FontRole::Mono, 10.0, sun_col),
                    ]),
                ]),
                col().full_w().gap(10.0).children([
                    wx_bars,
                    col().full_w().gap(4.0).children([
                        solar_rail,
                        row().full_w().justify_between().children([
                            text(sr_label, FontRole::Mono, 9.5, tokens.text_muted),
                            text(solar_status, FontRole::Mono, 9.5, tokens.text_muted),
                            text(ss_label, FontRole::Mono, 9.5, tokens.text_muted),
                        ]),
                    ]),
                ]),
            ]);

        // 2. Smooth-Shutter Expandable Calendar Bridge (Week <-> Month, 0 Flash!)
        let (view_year, view_month) = add_months(today.year(), today.month(), self.month_offset);
        let month_title = format!("{} {:04}", month_name(view_month), view_year);

        let mut cal_ctl = row().align_center().gap(4.0);
        if self.month_expanded {
            cal_ctl = cal_ctl.children([
                row()
                    .px(6.0)
                    .py(2.0)
                    .hover_bg(elev_sub)
                    .id(WidgetId::InboxCalMonthNav(-1))
                    .child(text("‹", FontRole::Mono, 12.0, tokens.text_secondary)),
                row()
                    .px(6.0)
                    .py(2.0)
                    .hover_bg(elev_sub)
                    .id(WidgetId::InboxCalMonthNav(1))
                    .child(text("›", FontRole::Mono, 12.0, tokens.text_secondary)),
            ]);
        }
        cal_ctl = cal_ctl.child(
            row()
                .px(6.0)
                .py(3.0)
                .hover_bg(elev_sub)
                .id(WidgetId::InboxCalToggle)
                .child(text(
                    if self.month_expanded { "WEEK ^" } else { "MONTH v" },
                    FontRole::Mono,
                    10.0,
                    tokens.text_secondary,
                )),
        );

        let cal_header = row()
            .full_w()
            .align_center()
            .justify_between()
            .children([
                text(month_title, FontRole::SansMedium, 11.5, tokens.text_secondary),
                cal_ctl,
            ]);

        let dow_labels = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
        let show_month_grid = self.month_expanded || cal_t > 0.05;
        let cal_body = if !show_month_grid {
            let days_from_mon = today.weekday().num_days_from_monday() as i64;
            let monday = today - chrono::Duration::days(days_from_mon);
            let mut week_row = row().full_w().gap(2.0);
            for i in 0..7_i64 {
                let d = monday + chrono::Duration::days(i);
                let is_today = d == today;
                let is_sel = !is_today && self.selected_day == Some(d.day());
                let has_ev = self.has_event_on(d.year(), d.month(), d.day());
                let bg = if is_today {
                    tokens.sig_vivid
                } else if is_sel {
                    tint
                } else {
                    Rgba8::rgba(0, 0, 0, 0)
                };
                let mut cell_col = col()
                    .grow(1.0)
                    .py(5.0)
                    .align_center()
                    .gap(2.0)
                    .bg(bg)
                    .hover_bg(if is_today { bg } else { elev_sub })
                    .id(WidgetId::InboxCalDay(d.day() as u8))
                    .children([
                        text(
                            dow_labels[i as usize],
                            FontRole::Mono,
                            9.0,
                            if is_today { tokens.on_vivid } else { tokens.text_muted },
                        ),
                        text(
                            format!("{:02}", d.day()),
                            if is_today || is_sel {
                                FontRole::SansMedium
                            } else {
                                FontRole::SansRegular
                            },
                            12.5,
                            if is_today {
                                tokens.on_vivid
                            } else if is_sel {
                                tokens.text_primary
                            } else {
                                tokens.text_secondary
                            },
                        ),
                    ]);
                if has_ev {
                    cell_col = cell_col.child(square(
                        3.0,
                        if is_today { tokens.on_vivid } else { tokens.sig_secondary },
                    ));
                }
                week_row = week_row.child(cell_col);
            }
            week_row
        } else {
            let mut dow_row = row().full_w().gap(2.0);
            for l in dow_labels {
                dow_row = dow_row.child(
                    row()
                        .grow(1.0)
                        .justify_center()
                        .child(text(l, FontRole::Mono, 9.0, tokens.text_muted)),
                );
            }
            let cells = build_month_cells(view_year, view_month);
            let mut grid = col().full_w().gap(2.0).child(dow_row);
            for week_slice in cells.chunks(7) {
                let mut wrow = row().full_w().gap(2.0);
                for &(day_num, in_month) in week_slice {
                    let is_today = in_month
                        && view_year == today.year()
                        && view_month == today.month()
                        && day_num == today.day();
                    let is_sel = in_month && !is_today && self.selected_day == Some(day_num);
                    let has_ev = in_month && self.has_event_on(view_year, view_month, day_num);
                    let bg = if is_today {
                        tokens.sig_vivid
                    } else if is_sel {
                        tint
                    } else {
                        Rgba8::rgba(0, 0, 0, 0)
                    };
                    let mut cell = col()
                        .grow(1.0)
                        .h(26.0)
                        .align_center()
                        .justify_center()
                        .gap(1.0)
                        .bg(bg)
                        .child(text(
                            format!("{day_num}"),
                            if is_today || is_sel {
                                FontRole::SansMedium
                            } else {
                                FontRole::SansRegular
                            },
                            11.5,
                            if is_today {
                                tokens.on_vivid
                            } else if !in_month {
                                tokens.text_muted.with_alpha_f32(0.42)
                            } else if is_sel {
                                tokens.text_primary
                            } else {
                                tokens.text_secondary
                            },
                        ));
                    if has_ev {
                        cell = cell.child(square(
                            3.0,
                            if is_today { tokens.on_vivid } else { tokens.sig_secondary },
                        ));
                    }
                    if in_month {
                        cell = cell
                            .hover_bg(if is_today { bg } else { elev_sub })
                            .id(WidgetId::InboxCalDay(day_num as u8));
                    }
                    wrow = wrow.child(cell);
                }
                grid = grid.child(wrow);
            }

            // Stage 2 `.cal-slot` live agenda summary for selected date + quick-add button.
            let sel_iso = self.selected_iso_date();
            let day_events = self.events_for_date(&sel_iso);
            let mut ev_strip = row().grow(1.0).min_w(0.0).align_center().gap(10.0).clip();
            if day_events.is_empty() {
                ev_strip = ev_strip.child(text(
                    format!("Free · no events on {sel_iso}"),
                    FontRole::Mono,
                    10.0,
                    tokens.text_muted,
                ));
            } else {
                for ev in day_events.iter().take(2) {
                    let ev_col = match ev.accent.as_str() {
                        "secondary" => tokens.sig_secondary,
                        "tertiary" => tokens.sig_tertiary,
                        _ => tokens.sig_vivid,
                    };
                    ev_strip = ev_strip.child(
                        row().align_center().gap(5.0).children([
                            square(4.0, ev_col),
                            text(&ev.time, FontRole::Mono, 10.0, tokens.text_primary),
                            text(
                                truncate(&ev.title, 18),
                                FontRole::SansRegular,
                                10.5,
                                tokens.text_secondary,
                            ),
                        ]),
                    );
                }
            }
            let cal_slot = row()
                .full_w()
                .h(26.0)
                .border_top(1.0, hair)
                .align_center()
                .justify_between()
                .gap(8.0)
                .children([
                    ev_strip,
                    row()
                        .w(20.0)
                        .h(20.0)
                        .align_center()
                        .justify_center()
                        .bg(elev_sub)
                        .hover_bg(tint)
                        .id(WidgetId::InboxCalAddQuick)
                        .shrink(0.0)
                        .child(text("+", FontRole::Mono, 12.0, tokens.text_primary)),
                ]);
            grid.gap(4.0).child(cal_slot)
        };

        let cal_zone = col()
            .full_w()
            .h(cal_h)
            .px(24.0)
            .py(12.0)
            .gap(8.0)
            .bg(zone_deep)
            .border_top(1.0, hair)
            .border_bottom(1.0, hair)
            .clip()
            .shrink(0.0)
            .children([cal_header, cal_body]);

        // 3. Dynamically-Sized Notification History Feed (Smooth pixel scroll + per-item slice/FLIP)
        let avail_feed_h = (card_h - ATMO_H - cal_h - FEED_HEADER_H).max(FEED_EMPTY_H);
        let total_list_h = self.total_list_height(motion, now);
        let max_scroll = (total_list_h - avail_feed_h).max(0.0);
        let eff_scroll = self.scroll_px.clamp(0.0, max_scroll);

        let count_hint = format!("Notifications ({})", self.history_count());
        let feed_hd = row().full_w().px(8.0).align_center().justify_between().children([
            text(count_hint, FontRole::SansLight, 17.0, tokens.text_primary),
            row()
                .px(6.0)
                .py(2.0)
                .hover_bg(elev_sub)
                .id(WidgetId::InboxClearAll)
                .child(text("Clear all", FontRole::Mono, 10.5, tokens.text_muted)),
        ]);

        let list_area = if self.history.is_empty() {
            col().full_w().grow(1.0).px(8.0).clip().child(
                row()
                    .full_w()
                    .py(10.0)
                    .child(text("All clear · no archived notifications", FontRole::Mono, 11.0, tokens.text_muted)),
            )
        } else {
            // Walk cumulative animated heights so exiting rows smoothly slice right & collapse
            // while lower rows FLIP-glide cleanly upward.
            let mut cursor_y = 0.0_f32;
            let mut first_top_offset: Option<f32> = None;
            let vis_bottom = eff_scroll + avail_feed_h + FEED_ITEM_H * 2.0;
            let mut visible_rows = Vec::new();

            for entry in &self.history {
                let p = entry.visibility_progress(motion, now);
                let item_h = FEED_ITEM_H * p;
                let next_y = cursor_y + item_h;
                if next_y <= eff_scroll {
                    cursor_y = next_y;
                    continue;
                }
                if cursor_y > vis_bottom {
                    break;
                }
                if first_top_offset.is_none() {
                    first_top_offset = Some((eff_scroll - cursor_y).max(0.0));
                }
                cursor_y = next_y;
                if item_h < 0.5 {
                    continue;
                }

                let accent = match entry.item.urgency {
                    NotifyUrgency::Critical => tokens.sig_tertiary,
                    NotifyUrgency::Low => tokens.sig_secondary,
                    NotifyUrgency::Normal => tokens.sig_vivid,
                };
                let mut item_box = col()
                    .full_w()
                    .h(FEED_ITEM_H)
                    .px(8.0)
                    .py(8.0)
                    .gap(2.0)
                    .border_bottom(1.0, hair)
                    .hover_bg(elev_sub)
                    .id(WidgetId::InboxItem(entry.item.id))
                    .shrink(0.0)
                    .children([
                        row().full_w().align_center().gap(6.0).children([
                            square(4.0, accent),
                            text(
                                entry.item.app_name.to_uppercase(),
                                FontRole::Mono,
                                9.5,
                                accent,
                            ),
                            spacer(),
                            text(&entry.time_label, FontRole::Mono, 9.5, tokens.text_muted),
                            row()
                                .w(18.0)
                                .h(18.0)
                                .align_center()
                                .justify_center()
                                .hover_bg(elev_sub)
                                .id(WidgetId::InboxDismissItem(entry.item.id))
                                .child(text("×", FontRole::Mono, 12.0, tokens.text_muted)),
                        ]),
                        text(
                            truncate(&entry.item.summary, 40),
                            FontRole::SansMedium,
                            12.5,
                            tokens.text_primary,
                        ),
                        text(
                            truncate(&entry.item.body, 52),
                            FontRole::SansRegular,
                            11.0,
                            tokens.text_muted,
                        ),
                    ]);
                if entry.clicked {
                    item_box = item_box.bg(tint).border_left(2.0, accent);
                }

                if p < 0.999 {
                    let slide_x = (24.0 * (1.0 - p)).round();
                    let mut wrapper = row().full_w().h(item_h).clip().shrink(0.0);
                    if slide_x > 0.0 {
                        wrapper = wrapper.child(row().w(slide_x).shrink(0.0));
                    }
                    wrapper = wrapper.child(item_box);
                    visible_rows.push(wrapper);
                } else {
                    visible_rows.push(item_box);
                }
            }

            let sub_offset = first_top_offset.unwrap_or(0.0);
            let inner_stack = col().full_w().margin_top(-sub_offset).children(visible_rows);
            let clipped_list = col()
                .grow(1.0)
                .min_w(0.0)
                .min_h(0.0)
                .full_h()
                .clip()
                .child(inner_stack);
            if max_scroll > 1.0 {
                let scroll_frac = (eff_scroll / max_scroll).clamp(0.0, 1.0);
                let visible_ratio = (avail_feed_h / total_list_h.max(1.0)).clamp(0.14, 1.0);
                let thumb_col = tokens.sig_vivid;
                let scrollbar = canvas(Arc::new(
                    move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
                        let phys = rect.snap_physical(scale);
                        let bar_w = snap_hairline_px(2.0, scale);
                        let bx = phys.x + phys.w - bar_w;
                        cmds.push(PaintCmd::SolidQuad {
                            rect: PhysicalRect {
                                x: bx,
                                y: phys.y,
                                w: bar_w,
                                h: phys.h,
                            },
                            color: hair,
                        });
                        let thumb_h = ((phys.h as f32) * visible_ratio).round().max(16.0) as i32;
                        let travel = (phys.h - thumb_h).max(0);
                        let ty = phys.y + ((travel as f32) * scroll_frac).round() as i32;
                        cmds.push(PaintCmd::SolidQuad {
                            rect: PhysicalRect {
                                x: bx,
                                y: ty,
                                w: bar_w,
                                h: thumb_h,
                            },
                            color: thumb_col,
                        });
                    },
                ))
                .w(6.0)
                .full_h()
                .shrink(0.0);

                row()
                    .full_w()
                    .grow(1.0)
                    .basis(0.0)
                    .min_h(0.0)
                    .gap(6.0)
                    .clip()
                    .children([clipped_list, scrollbar])
            } else {
                clipped_list
            }
        };

        let feed_zone = col()
            .full_w()
            .grow(1.0)
            .basis(0.0)
            .min_h(0.0)
            .px(16.0)
            .py(14.0)
            .gap(6.0)
            .clip()
            .children([feed_hd, list_area]);

        let card = apply_surface_chrome(
            col()
                .w(logical_w)
                .h(card_h)
                .clip()
                .shrink(0.0)
                .children([atmo_zone, cal_zone, feed_zone]),
            &v2,
            V2Metrics::CORNER_TICK_PX,
            config.theme.outline_1px,
        );

        // Anchor the dynamic card to bottom (Bottom/Left bar) or top (Top bar) inside the
        // fixed-size transparent Wayland layer so swapchain NEVER resizes or flashes!
        let anchor_bottom = config.bar.edge != BarEdge::Top;
        let mut root = col().w(logical_w).h(logical_h);
        if anchor_bottom {
            root = root.children([spacer(), card]);
        } else {
            root = root.children([card, spacer()]);
        }
        root
    }
}

fn add_months(year: i32, month: u32, offset: i32) -> (i32, u32) {
    let total = year * 12 + (month as i32 - 1) + offset;
    let ny = total.div_euclid(12);
    let nm = (total.rem_euclid(12) + 1) as u32;
    (ny, nm)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (ny, nm) = add_months(year, month, 1);
    let first = NaiveDate::from_ymd_opt(year, month, 1).expect("valid month start");
    let next = NaiveDate::from_ymd_opt(ny, nm, 1).expect("valid next month start");
    (next - first).num_days() as u32
}

fn build_month_cells(year: i32, month: u32) -> Vec<(u32, bool)> {
    let first = NaiveDate::from_ymd_opt(year, month, 1).expect("valid month");
    let lead = first.weekday().num_days_from_monday();
    let (py, pm) = add_months(year, month, -1);
    let prev_days = days_in_month(py, pm);
    let cur_days = days_in_month(year, month);

    let mut cells = Vec::with_capacity(42);
    for i in 0..lead {
        cells.push((prev_days - lead + 1 + i, false));
    }
    for d in 1..=cur_days {
        cells.push((d, true));
    }
    let mut tail = 1_u32;
    while cells.len() < 42 {
        cells.push((tail, false));
        tail += 1;
    }
    cells
}

fn month_name(m: u32) -> &'static str {
    match m {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "",
    }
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
    fn month_grid_builds_exact_42_cells() {
        let cells = build_month_cells(2026, 11);
        assert_eq!(cells.len(), 42);
        let in_month_count = cells.iter().filter(|&&(_, cur)| cur).count();
        assert_eq!(in_month_count, 30);
    }

    #[test]
    fn dynamic_inbox_height_hugs_content_and_caps_inside_screen() {
        let mut ctrl = InboxController::default();
        ctrl.set_output_logical_height(720);
        let motion = MotionSpec::default();
        let t0 = Instant::now();
        ctrl.open(motion, t0);

        let (h_empty, _) = ctrl.compute_card_height(motion, t0 + Duration::from_millis(250));
        assert!(h_empty < 400.0, "empty inbox should stay compact, got {h_empty}");

        for id in 1..=20 {
            ctrl.archive_notification(IncomingNotification {
                id,
                app_name: "SIGV".into(),
                summary: format!("Note {id}"),
                body: "body".into(),
                urgency: NotifyUrgency::Normal,
                actions: Vec::new(),
                expire_timeout_ms: -1,
            });
        }
        let (h_full, _) = ctrl.compute_card_height(motion, t0 + Duration::from_millis(250));
        assert!(h_full <= (720 - 76) as f32, "inbox exceeded viewport cap: {h_full}");

        // Smooth pixel scrolling advances and clamps cleanly within feed bounds
        assert!(ctrl.scroll_feed(1.0, motion, t0 + Duration::from_millis(250)));
        assert!(ctrl.scroll_px > 0.0);
        for _ in 0..40 {
            ctrl.scroll_feed(1.0, motion, t0 + Duration::from_millis(250));
        }
        assert!(!ctrl.scroll_feed(1.0, motion, t0 + Duration::from_millis(250)));
        assert!(ctrl.scroll_feed(-1.0, motion, t0 + Duration::from_millis(250)));

        // Toggling calendar starts smooth 200ms shutter animation
        let t1 = t0 + Duration::from_millis(300);
        ctrl.toggle_calendar_mode(motion, t1);
        assert!(ctrl.is_animating(motion, t1 + Duration::from_millis(50)));
        assert!(!ctrl.is_animating(motion, t1 + Duration::from_millis(260)));

        // Clicking an archived notification flashes & smoothly exits, then settles to Zero-Idle
        let t2 = t1 + Duration::from_millis(300);
        assert!(ctrl.click_history(20, motion, t2));
        assert!(ctrl.is_animating(motion, t2 + Duration::from_millis(80)));
        assert!(ctrl.tick(motion, t2 + Duration::from_millis(260)));
        assert!(!ctrl.is_animating(motion, t2 + Duration::from_millis(260)));
        assert_eq!(ctrl.history_count(), 19);

        // Staggered Clear All animates out visible rows and empties cleanly
        let t3 = t2 + Duration::from_millis(300);
        assert!(ctrl.clear_history(motion, t3));
        assert!(ctrl.is_animating(motion, t3 + Duration::from_millis(90)));
        assert!(ctrl.tick(motion, t3 + Duration::from_millis(300)));
        assert_eq!(ctrl.history_count(), 0);
        assert!(!ctrl.is_animating(motion, t3 + Duration::from_millis(300)));
    }

    #[test]
    fn ingests_live_weather_and_agenda_helper_payloads() {
        let mut ctrl = InboxController::default();
        assert!(ctrl.update_weather(&serde_json::json!({
            "temp_c": 19.4,
            "cond": "Partly Cloudy",
            "low_c": 12.0,
            "high_c": 22.0,
            "sunrise": "06:45",
            "sunset": "19:15",
            "sunrise_min": 405,
            "sunset_min": 1155,
            "hourly_norm": [0.2, 0.2, 0.3, 0.4, 0.6, 0.8, 0.95, 1.0, 0.85, 0.7, 0.5, 0.3]
        })));
        assert_eq!(ctrl.weather.as_ref().expect("wx").cond, "Partly Cloudy");

        let today_iso = ctrl.selected_iso_date();
        assert!(ctrl.update_agenda(&serde_json::json!({
            "events": [
                {"id": "ev-1", "date": today_iso, "time": "14:00", "title": "SIGV Review", "accent": "vivid"}
            ]
        })));
        assert_eq!(ctrl.events_for_date(&today_iso).len(), 1);
    }
}
