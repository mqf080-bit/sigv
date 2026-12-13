//! `sigv-notify` — 344px Top-Right Notification Stack (`SURFACES.md §1.8`).
//!
//! Features:
//! - Up to 3 active cards stacked vertically with `10px` spacing and `1px --outline`
//! - Unified per-card `200ms / 155ms` `24px` right-edge slice enter/exit + smooth FLIP collapse
//!   (works identically for 1, 2, or 3 simultaneous notifications!)
//! - Hover-pause auto-dismiss countdown with live decaying `2px` bottom rail (Zero-Idle when hovered)
//! - Exact per-card `ext_background_effect_v1` blur rects tracking every sliding & collapsing card

use std::sync::Arc;
use std::time::{Duration, Instant};

use sigv_chroma::{PolarityTokens, Rgba8};
use sigv_config::{Material, Polarity, SigvConfig};
use sigv_motion::MotionSpec;
use sigv_render::atlas::FontRole;
use sigv_render::kit::apply_surface_chrome;
use sigv_render::layout::{Element, PaintCmd, WidgetId, canvas, col, row, spacer, square, text};
use sigv_render::tokens::{V2Metrics, V2Tokens};
use sigv_render::wayland::{
    CurtainEdge, LogicalMotionTransform, OverlayAnchor, OverlayLayer, OverlaySpec,
};
use sigv_render::{LogicalRect, PhysicalRect, SurfaceId};
use sigv_sys::notifications::{IncomingNotification, NotifyUrgency};

const NOTIFY_W: u32 = 344;
const CARD_EST_H: u32 = 96;
const CARD_GAP: u32 = 10;
const MAX_NOTIFY_CARDS: usize = 4;
const MAX_NOTIFY_H: u32 =
    (MAX_NOTIFY_CARDS as u32) * CARD_EST_H + (MAX_NOTIFY_CARDS as u32 - 1) * CARD_GAP;

#[derive(Debug, Clone)]
struct LiveCard {
    item: IncomingNotification,
    total_ms: u64,
    remaining_ms: u64,
    born_at: Instant,
    exiting_at: Option<Instant>,
    last_tick: Instant,
    hovered: bool,
}

impl LiveCard {
    fn is_exiting(&self) -> bool {
        self.exiting_at.is_some()
    }

    fn live_remaining_ms(&self, now: Instant) -> u64 {
        if self.exiting_at.is_some() {
            return 0;
        }
        if self.hovered {
            self.remaining_ms
        } else {
            let dt = now.saturating_duration_since(self.last_tick).as_millis() as u64;
            self.remaining_ms.saturating_sub(dt)
        }
    }

    /// Eased `0.0..=1.0` visibility factor covering both per-card entrance and per-card exit.
    fn visibility_progress(&self, motion: MotionSpec, now: Instant) -> f32 {
        if let Some(t0) = self.exiting_at {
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
        } else {
            let dur = motion.scaled_ms(motion.enter_ms);
            if dur <= 0.0 {
                return 1.0;
            }
            let elapsed = now.saturating_duration_since(self.born_at).as_secs_f32() * 1000.0;
            if elapsed >= dur {
                1.0
            } else {
                motion.enter_curve.sample((elapsed / dur).clamp(0.0, 1.0))
            }
        }
    }

    fn is_transitioning(&self, motion: MotionSpec, now: Instant) -> bool {
        if let Some(t0) = self.exiting_at {
            let dur = motion.scaled_ms(motion.exit_ms);
            now.saturating_duration_since(t0).as_secs_f32() * 1000.0 < dur
        } else {
            let dur = motion.scaled_ms(motion.enter_ms);
            now.saturating_duration_since(self.born_at).as_secs_f32() * 1000.0 < dur
        }
    }

    fn exit_finished(&self, motion: MotionSpec, now: Instant) -> bool {
        let Some(t0) = self.exiting_at else {
            return false;
        };
        let dur = motion.scaled_ms(motion.exit_ms);
        dur <= 0.0 || now.saturating_duration_since(t0).as_secs_f32() * 1000.0 >= dur
    }
}

/// Notification stack controller supporting D-Bus & CLI notifications with per-card enter/exit FLIP.
#[derive(Debug, Default)]
pub struct NotifyController {
    cards: Vec<LiveCard>,
}

impl NotifyController {
    pub fn is_mapped(&self) -> bool {
        !self.cards.is_empty()
    }

    pub fn active_count(&self) -> usize {
        self.cards.iter().filter(|c| !c.is_exiting()).count()
    }

    pub fn push(
        &mut self,
        item: IncomingNotification,
        default_dismiss_ms: u32,
        max_visible: u32,
        now: Instant,
    ) -> Vec<u32> {
        let timeout_ms = if item.expire_timeout_ms > 0 {
            item.expire_timeout_ms as u64
        } else if item.urgency == NotifyUrgency::Critical {
            10_000
        } else {
            u64::from(default_dismiss_ms.max(1500))
        };

        // Replace existing notification with same ID in-place if present
        if let Some(existing) = self.cards.iter_mut().find(|c| c.item.id == item.id) {
            existing.item = item;
            existing.total_ms = timeout_ms;
            existing.remaining_ms = timeout_ms;
            existing.born_at = now;
            existing.exiting_at = None;
            existing.last_tick = now;
            return Vec::new();
        }

        self.cards.insert(
            0,
            LiveCard {
                item,
                total_ms: timeout_ms,
                remaining_ms: timeout_ms,
                born_at: now,
                exiting_at: None,
                last_tick: now,
                hovered: false,
            },
        );

        // Transition excess oldest active cards into exit animation instead of hard-popping them.
        let max_vis = (max_visible as usize).clamp(1, 3);
        let mut live_seen = 0_usize;
        let mut evicted = Vec::new();
        for card in &mut self.cards {
            if !card.is_exiting() {
                live_seen += 1;
                if live_seen > max_vis {
                    card.exiting_at = Some(now);
                    card.hovered = false;
                    evicted.push(card.item.id);
                }
            }
        }
        // Keep the live + exiting stack strictly bounded under heavy notification bursts so
        // layout cost and surface geometry never bloat.
        while self.cards.len() > MAX_NOTIFY_CARDS {
            if let Some(pos) = self.cards.iter().rposition(|c| c.is_exiting()) {
                self.cards.remove(pos);
            } else if let Some(popped) = self.cards.pop() {
                evicted.push(popped.item.id);
            }
        }
        evicted
    }

    pub fn dismiss(&mut self, id: u32, now: Instant) -> bool {
        if let Some(card) = self
            .cards
            .iter_mut()
            .find(|c| c.item.id == id && !c.is_exiting())
        {
            card.exiting_at = Some(now);
            card.hovered = false;
            true
        } else {
            false
        }
    }

    pub fn clear_all_ids(&mut self, now: Instant) -> Vec<u32> {
        let mut cleared = Vec::new();
        for card in &mut self.cards {
            if !card.is_exiting() {
                card.exiting_at = Some(now);
                card.hovered = false;
                cleared.push(card.item.id);
            }
        }
        cleared
    }

    #[allow(dead_code)]
    pub fn clear_all(&mut self, now: Instant) -> bool {
        !self.clear_all_ids(now).is_empty()
    }

    /// Pause auto-dismiss countdown on whichever active notification card the pointer hovers.
    pub fn set_hovered_card(&mut self, card_id: Option<u32>, now: Instant) -> bool {
        let mut changed = false;
        for card in &mut self.cards {
            if card.is_exiting() {
                continue;
            }
            if !card.hovered {
                let dt = now.saturating_duration_since(card.last_tick).as_millis() as u64;
                card.remaining_ms = card.remaining_ms.saturating_sub(dt);
            }
            card.last_tick = now;
            let now_hovered = card_id == Some(card.item.id);
            if card.hovered != now_hovered {
                card.hovered = now_hovered;
                changed = true;
            }
        }
        changed
    }

    pub fn is_animating(&self, motion: MotionSpec, now: Instant) -> bool {
        // Keep compositor frame clock running during per-card enter/exit transitions
        // or while any active card's bottom countdown rail is unhovered and ticking down.
        self.cards.iter().any(|c| {
            c.is_transitioning(motion, now)
                || (!c.is_exiting() && !c.hovered && c.live_remaining_ms(now) > 0)
        })
    }

    pub fn tick_with_expired(&mut self, motion: MotionSpec, now: Instant) -> (bool, Vec<u32>) {
        let mut changed = false;
        let mut expired = Vec::new();

        for card in &mut self.cards {
            if card.is_exiting() {
                continue;
            }
            if !card.hovered {
                let dt = now.saturating_duration_since(card.last_tick).as_millis() as u64;
                card.remaining_ms = card.remaining_ms.saturating_sub(dt);
            }
            card.last_tick = now;
            if card.remaining_ms == 0 {
                card.exiting_at = Some(now);
                expired.push(card.item.id);
                changed = true;
            }
        }

        let before = self.cards.len();
        self.cards.retain(|c| !c.exit_finished(motion, now));
        if self.cards.len() != before {
            changed = true;
        }
        (changed, expired)
    }

    #[cfg(test)]
    pub fn tick(&mut self, motion: MotionSpec, now: Instant) -> bool {
        self.tick_with_expired(motion, now).0
    }

    pub fn next_deadline_ms(&self, now: Instant) -> Option<u64> {
        let mut min_rem: Option<u64> = None;
        for card in &self.cards {
            if card.is_exiting() || card.hovered {
                continue;
            }
            let rem = card.live_remaining_ms(now).max(1);
            min_rem = Some(min_rem.map_or(rem, |m| m.min(rem)));
        }
        min_rem
    }

    pub fn overlay_spec(
        &self,
        config: &SigvConfig,
        motion: MotionSpec,
        now: Instant,
    ) -> Option<OverlaySpec> {
        if self.cards.is_empty() {
            return None;
        }

        let mut blur_rects: Vec<(i32, i32, i32, i32)> = Vec::with_capacity(self.cards.len());
        let mut cursor_y = 0.0_f32;
        for card in &self.cards {
            let p = card.visibility_progress(motion, now);
            let live_h = ((CARD_EST_H as f32) * p).round() as i32;
            let slide_x = (24.0 * (1.0 - p)).round() as i32;
            let live_w = (NOTIFY_W as i32 - slide_x).max(0);
            if live_w > 0 && live_h > 0 {
                blur_rects.push((slide_x, cursor_y.round() as i32, live_w, live_h));
            }
            let gap_h = (CARD_GAP as f32) * p;
            cursor_y += (CARD_EST_H as f32) * p + gap_h;
        }

        let top_margin = if config.bar.edge == sigv_config::BarEdge::Top {
            V2Metrics::POPOVER_GAP_PX
        } else {
            V2Metrics::NOTIFY_MARGIN_PX
        };

        // Keep Wayland surface height fixed at MAX_NOTIFY_H with exact per-card blur/input rects
        // so bursts of notifications NEVER trigger Wayland resize or Vulkan swapchain reallocation.
        Some(OverlaySpec {
            id: SurfaceId::Notify,
            layer: OverlayLayer::Overlay,
            anchor: OverlayAnchor::TopRight,
            margin: (top_margin, V2Metrics::NOTIFY_MARGIN_PX, 0, 0),
            width: NOTIFY_W,
            height: MAX_NOTIFY_H,
            keyboard_exclusive: false,
            blur_enabled: config.theme.material == Material::Blur,
            blur_rects: blur_rects.clone(),
            input_rects: blur_rects,
            animating: self.is_animating(motion, now),
            relayout_while_animating: true,
            transform: LogicalMotionTransform {
                offset_x: 0.0,
                offset_y: 0.0,
                curtain_edge: CurtainEdge::None,
                clip_open: 1.0,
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
        let hover_sub = if dark {
            Rgba8::rgba(255, 255, 255, 16)
        } else {
            Rgba8::rgba(12, 16, 24, 16)
        };
        let track_col = if dark {
            Rgba8::rgba(255, 255, 255, 20)
        } else {
            Rgba8::rgba(12, 16, 24, 22)
        };

        // Manage per-card gap explicitly so collapsing exiting cards animate gap 10px -> 0px too.
        let mut stack = col().w(logical_w).h(logical_h);

        let total_cards = self.cards.len();
        for (idx, card) in self.cards.iter().enumerate() {
            let p = card.visibility_progress(motion, now);
            let accent = match card.item.urgency {
                NotifyUrgency::Critical => tokens.sig_tertiary,
                NotifyUrgency::Low => tokens.sig_secondary,
                NotifyUrgency::Normal => tokens.sig_vivid,
            };

            let live_rem = card.live_remaining_ms(now);
            let frac = if card.total_ms == 0 || card.is_exiting() {
                0.0
            } else {
                (live_rem as f32 / card.total_ms as f32).clamp(0.0, 1.0)
            };

            let status_tag = if card.is_exiting() {
                String::new()
            } else if card.hovered {
                "PAUSED".to_string()
            } else {
                let secs = live_rem.div_ceil(1000).max(1);
                let _ = Duration::from_millis(live_rem);
                format!("{secs}s")
            };

            let mut card_box = apply_surface_chrome(
                col()
                    .w(logical_w)
                    .h(CARD_EST_H as f32)
                    .id(WidgetId::NotifyCard(card.item.id)),
                &v2,
                V2Metrics::CORNER_TICK_PX,
                config.theme.outline_1px,
            );

            let meta_row = row()
                .full_w()
                .px(12.0)
                .py(7.0)
                .align_center()
                .gap(7.0)
                .children([
                    square(5.0, accent),
                    text(
                        card.item.app_name.to_uppercase(),
                        FontRole::Mono,
                        10.0,
                        tokens.text_secondary,
                    ),
                    spacer(),
                    text(status_tag, FontRole::Mono, 10.0, tokens.text_muted),
                    row()
                        .w(20.0)
                        .h(20.0)
                        .align_center()
                        .justify_center()
                        .hover_bg(hover_sub)
                        .id(WidgetId::NotifyDismiss(card.item.id))
                        .child(text("×", FontRole::Mono, 13.0, tokens.text_secondary)),
                ]);

            let body_preview = truncate_single_line(&card.item.body, 48);
            let content_col = col()
                .full_w()
                .px(12.0)
                .gap(3.0)
                .grow(1.0)
                .children([
                    text(
                        truncate_single_line(&card.item.summary, 38),
                        FontRole::SansMedium,
                        12.5,
                        tokens.text_primary,
                    ),
                    text(body_preview, FontRole::SansRegular, 11.5, tokens.text_muted),
                ]);

            let visible_actions: Vec<&(String, String)> = card
                .item
                .actions
                .iter()
                .filter(|(_, label)| !label.trim().is_empty())
                .take(2)
                .collect();
            let footer = if !visible_actions.is_empty() {
                let mut bar = row().full_w().px(12.0).py(4.0).align_center().gap(10.0);
                for (act_key, act_label) in visible_actions {
                    bar = bar.child(
                        row()
                            .hover_bg(hover_sub)
                            .px(4.0)
                            .id(WidgetId::NotifyAction(card.item.id, act_key.clone()))
                            .child(text(
                                format!("{act_label} →"),
                                FontRole::SansMedium,
                                11.0,
                                accent,
                            )),
                    );
                }
                bar
            } else {
                row().h(4.0)
            };

            let decay_rail = canvas(Arc::new(
                move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
                    let phys = rect.snap_physical(scale);
                    cmds.push(PaintCmd::SolidQuad {
                        rect: phys,
                        color: track_col,
                    });
                    let fill_w = ((phys.w as f32) * frac).round() as i32;
                    if fill_w > 0 {
                        cmds.push(PaintCmd::SolidQuad {
                            rect: PhysicalRect {
                                x: phys.x,
                                y: phys.y,
                                w: fill_w,
                                h: phys.h,
                            },
                            color: accent,
                        });
                    }
                },
            ))
            .w(logical_w)
            .h(2.0);

            card_box = card_box.children([meta_row, content_col, footer, decay_rail]);

            if p < 0.999 {
                let slot_h = ((CARD_EST_H as f32) * p).max(0.0);
                if slot_h > 0.5 {
                    let slide_x = (24.0 * (1.0 - p)).round();
                    let mut wrapper = row().w(logical_w).h(slot_h).clip().shrink(0.0);
                    if slide_x > 0.0 {
                        wrapper = wrapper.child(row().w(slide_x).shrink(0.0));
                    }
                    wrapper = wrapper.child(card_box.shrink(0.0));
                    stack = stack.child(wrapper);
                }
            } else {
                stack = stack.child(card_box.shrink(0.0));
            }

            if idx + 1 < total_cards {
                let gap_h = (CARD_GAP as f32) * p;
                if gap_h > 0.5 {
                    stack = stack.child(row().w(logical_w).h(gap_h).shrink(0.0));
                }
            }
        }

        stack
    }
}

fn truncate_single_line(s: &str, max_chars: usize) -> String {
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

    fn mk_note(id: u32, title: &str) -> IncomingNotification {
        IncomingNotification {
            id,
            app_name: "SIGV".into(),
            summary: title.into(),
            body: "body".into(),
            urgency: NotifyUrgency::Normal,
            actions: Vec::new(),
            expire_timeout_ms: 5000,
        }
    }

    #[test]
    fn multi_card_push_animates_every_new_card_and_tracks_blur_rects() {
        let mut ctrl = NotifyController::default();
        let cfg = SigvConfig::default();
        let motion = MotionSpec::default();
        let t0 = Instant::now();

        ctrl.push(mk_note(1, "First"), 5000, 3, t0);
        let t1 = t0 + Duration::from_millis(300);
        ctrl.tick(motion, t1);

        // Push second card while first is visible -> per-card animation must run!
        ctrl.push(mk_note(2, "Second"), 5000, 3, t1);
        let t_mid = t1 + Duration::from_millis(50);
        assert!(ctrl.is_animating(motion, t_mid));
        let spec = ctrl.overlay_spec(&cfg, motion, t_mid).expect("overlay spec");
        assert_eq!(spec.blur_rects.len(), 2);
        assert!(spec.blur_rects[0].0 > 0);
        assert!(spec.blur_rects[0].3 < CARD_EST_H as i32);
        assert!(spec.blur_rects[1].1 < (CARD_EST_H + CARD_GAP) as i32);
    }

    #[test]
    fn multi_card_single_dismiss_animates_exiting_card_and_flips_remaining() {
        let mut ctrl = NotifyController::default();
        let cfg = SigvConfig::default();
        let motion = MotionSpec::default();
        let t0 = Instant::now();

        ctrl.push(mk_note(1, "Bottom"), 5000, 3, t0);
        ctrl.push(mk_note(2, "Top"), 5000, 3, t0);
        let t_settled = t0 + Duration::from_millis(300);
        ctrl.tick(motion, t_settled);

        // Dismiss top card while bottom card stays live -> top card must animate out!
        assert!(ctrl.dismiss(2, t_settled));
        assert_eq!(ctrl.active_count(), 1);
        let t_exit_mid = t_settled + Duration::from_millis(60);
        assert!(ctrl.is_animating(motion, t_exit_mid));
        let spec = ctrl
            .overlay_spec(&cfg, motion, t_exit_mid)
            .expect("overlay spec");
        assert_eq!(spec.blur_rects.len(), 2);
        // Exiting top card slices right and collapses vertically
        assert!(spec.blur_rects[0].0 > 0);
        assert!(spec.blur_rects[0].3 < CARD_EST_H as i32);
        // Remaining bottom card smoothly glides upward (FLIP)
        assert!(spec.blur_rects[1].1 < (CARD_EST_H + CARD_GAP) as i32);

        // After 155ms exit finishes, exiting card is purged and bottom card settles at y=0
        let t_done = t_settled + Duration::from_millis(200);
        assert!(ctrl.tick(motion, t_done));
        let spec_after = ctrl.overlay_spec(&cfg, motion, t_done).expect("spec after");
        assert_eq!(spec_after.blur_rects.len(), 1);
        assert_eq!(spec_after.blur_rects[0].1, 0);
    }

    #[test]
    fn burst_notifications_stay_bounded_with_constant_surface_height() {
        let mut ctrl = NotifyController::default();
        let cfg = SigvConfig::default();
        let motion = MotionSpec::default();
        let t0 = Instant::now();

        for id in 1..=15 {
            ctrl.push(mk_note(id, &format!("Burst #{id}")), 5000, 3, t0);
        }
        assert!(ctrl.cards.len() <= MAX_NOTIFY_CARDS);
        assert_eq!(ctrl.active_count(), 3);
        let spec = ctrl.overlay_spec(&cfg, motion, t0).expect("spec");
        assert_eq!(spec.height, MAX_NOTIFY_H);
    }
}
