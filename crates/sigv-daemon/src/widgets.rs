//! Extensible `sigv-widget-*` Wayland Layer-Shell Surface Host.
//!
//! Renders standalone Python helper widgets (`widget:<id>`) as crisp 0px architectural cards
//! with `SIGV Expo` `Slide + Clip Curtain` enter/exit animations, live 2px progress rails,
//! clickable helper actions (`DaemonToHelper::Action`), and automatic Zero-Idle occlusion sleep.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use serde::Deserialize;
use sigv_chroma::{ChromaMaterial, ChromaScheme, PolarityTokens, Rgba8};
use sigv_config::{Material, Polarity, SigvConfig, StandaloneWidgetConfig};
use sigv_motion::MotionSpec;
use sigv_render::atlas::FontRole;
use sigv_render::layout::{Element, PaintCmd, WidgetId, canvas, col, row, spacer, square, text};
use sigv_render::wayland::{
    CurtainEdge, LogicalMotionTransform, OverlayAnchor, OverlayLayer, OverlaySpec,
};
use sigv_render::{LogicalRect, PhysicalRect, SurfaceId};

#[derive(Debug, Clone, Deserialize)]
pub struct WidgetActionSpec {
    pub id: String,
    pub label: String,
}

/// Declarative JSON payload pushed by any standalone Python widget over `widgets.sock`.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct WidgetCardPayload {
    pub title: String,
    pub subtitle: String,
    pub lines: Vec<String>,
    pub badge: String,
    pub progress: Option<f32>,
    pub accent: String,
    pub actions: Vec<WidgetActionSpec>,
    pub anchor: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub margin: Option<[i32; 4]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WidgetPhase {
    Closed,
    Entering,
    Open,
    Exiting,
}

#[derive(Debug)]
struct WidgetSurfaceState {
    id: String,
    helper_id: Option<String>,
    phase: WidgetPhase,
    phase_started: Instant,
    payload: WidgetCardPayload,
    anchor: OverlayAnchor,
    margin: (i32, i32, i32, i32),
    width: u32,
    height: u32,
    occluded_auto_sleep: bool,
    currently_occluded: bool,
}

impl WidgetSurfaceState {
    fn from_defaults(id: String, cfg: Option<&StandaloneWidgetConfig>) -> Self {
        let now = Instant::now();
        let (anchor, margin, width, height, auto_sleep) = if let Some(c) = cfg {
            (
                parse_anchor(&c.anchor),
                (c.margin[0], c.margin[1], c.margin[2], c.margin[3]),
                c.width.clamp(180, 520),
                c.height.clamp(72, 360),
                c.occluded_auto_sleep,
            )
        } else {
            (OverlayAnchor::BottomLeft, (20, 20, 56, 20), 312, 126, true)
        };
        Self {
            id: id.clone(),
            helper_id: None,
            phase: WidgetPhase::Closed,
            phase_started: now,
            payload: WidgetCardPayload {
                title: id.to_uppercase(),
                subtitle: "Waiting for helper data…".into(),
                ..Default::default()
            },
            anchor,
            margin,
            width,
            height,
            occluded_auto_sleep: auto_sleep,
            currently_occluded: false,
        }
    }

    fn is_mapped(&self) -> bool {
        self.phase != WidgetPhase::Closed
    }

    fn is_open_or_entering(&self) -> bool {
        matches!(self.phase, WidgetPhase::Open | WidgetPhase::Entering)
    }

    fn open(&mut self, motion: MotionSpec, now: Instant) {
        self.phase = if motion.enter_ms == 0 {
            WidgetPhase::Open
        } else {
            WidgetPhase::Entering
        };
        self.phase_started = now;
    }

    fn close(&mut self, motion: MotionSpec, now: Instant) {
        if self.phase == WidgetPhase::Closed {
            return;
        }
        self.phase = if motion.exit_ms == 0 {
            WidgetPhase::Closed
        } else {
            WidgetPhase::Exiting
        };
        self.phase_started = now;
    }

    fn is_animating(&self, motion: MotionSpec, now: Instant) -> bool {
        match self.phase {
            WidgetPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            WidgetPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 < dur
            }
            _ => false,
        }
    }

    fn tick(&mut self, motion: MotionSpec, now: Instant) -> bool {
        match self.phase {
            WidgetPhase::Entering => {
                let dur = motion.scaled_ms(motion.enter_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = WidgetPhase::Open;
                    return true;
                }
            }
            WidgetPhase::Exiting => {
                let dur = motion.scaled_ms(motion.exit_ms);
                if now.saturating_duration_since(self.phase_started).as_secs_f32() * 1000.0 >= dur {
                    self.phase = WidgetPhase::Closed;
                    return true;
                }
            }
            _ => {}
        }
        false
    }
}

/// Manages all dynamic `sigv-widget-*` standalone surfaces & maps actions back to Python helpers.
#[derive(Debug, Default)]
pub struct WidgetHostController {
    widgets: BTreeMap<String, WidgetSurfaceState>,
}

impl WidgetHostController {
    /// Ensure configured standalone widgets exist (and auto-open enabled ones on startup).
    pub fn sync_from_config(&mut self, config: &SigvConfig, motion: MotionSpec, now: Instant) {
        for item in &config.widgets.standalone {
            let entry = self
                .widgets
                .entry(item.id.clone())
                .or_insert_with(|| WidgetSurfaceState::from_defaults(item.id.clone(), Some(item)));
            entry.anchor = parse_anchor(&item.anchor);
            entry.margin = (
                item.margin[0],
                item.margin[1],
                item.margin[2],
                item.margin[3],
            );
            entry.width = item.width.clamp(180, 520);
            entry.height = item.height.clamp(72, 360);
            entry.occluded_auto_sleep =
                item.occluded_auto_sleep && config.widgets.occluded_auto_sleep;
            if item.enabled && !entry.is_mapped() {
                entry.open(motion, now);
            }
        }
    }

    /// Register or update live data pushed by a Python helper bound to slot `widget:<id>`.
    pub fn update_from_helper(
        &mut self,
        widget_id: &str,
        helper_id: &str,
        raw_payload: &serde_json::Value,
        config: &SigvConfig,
    ) -> bool {
        let Ok(parsed) = serde_json::from_value::<WidgetCardPayload>(raw_payload.clone()) else {
            return false;
        };
        let cfg_entry = config
            .widgets
            .standalone
            .iter()
            .find(|w| w.id == widget_id);
        let state = self
            .widgets
            .entry(widget_id.to_string())
            .or_insert_with(|| WidgetSurfaceState::from_defaults(widget_id.to_string(), cfg_entry));
        state.helper_id = Some(helper_id.to_string());
        if let Some(a) = &parsed.anchor {
            state.anchor = parse_anchor(a);
        }
        if let Some(w) = parsed.width {
            state.width = w.clamp(180, 520);
        }
        if let Some(h) = parsed.height {
            state.height = h.clamp(72, 360);
        }
        if let Some(m) = parsed.margin {
            state.margin = (m[0], m[1], m[2], m[3]);
        }
        state.payload = parsed;
        true
    }

    /// Record a helper registration for `widget:<id>` so visibility events route cleanly.
    pub fn bind_helper(&mut self, widget_id: &str, helper_id: &str, config: &SigvConfig) {
        let cfg_entry = config
            .widgets
            .standalone
            .iter()
            .find(|w| w.id == widget_id);
        let state = self
            .widgets
            .entry(widget_id.to_string())
            .or_insert_with(|| WidgetSurfaceState::from_defaults(widget_id.to_string(), cfg_entry));
        state.helper_id = Some(helper_id.to_string());
    }

    pub fn helper_id_for_widget(&self, widget_id: &str) -> Option<String> {
        self.widgets
            .get(widget_id)
            .and_then(|w| w.helper_id.clone())
    }

    /// Toggle a standalone widget surface (`sigv toggle widget:<id>`).
    /// Returns `true` if now open/entering, `false` if exiting/closed.
    pub fn toggle(
        &mut self,
        widget_id: &str,
        config: &SigvConfig,
        motion: MotionSpec,
        now: Instant,
    ) -> bool {
        let cfg_entry = config
            .widgets
            .standalone
            .iter()
            .find(|w| w.id == widget_id);
        let state = self
            .widgets
            .entry(widget_id.to_string())
            .or_insert_with(|| WidgetSurfaceState::from_defaults(widget_id.to_string(), cfg_entry));
        if state.is_open_or_entering() {
            state.close(motion, now);
            false
        } else {
            state.open(motion, now);
            true
        }
    }

    pub fn close(&mut self, widget_id: &str, motion: MotionSpec, now: Instant) -> bool {
        if let Some(w) = self.widgets.get_mut(widget_id)
            && w.is_open_or_entering()
        {
            w.close(motion, now);
            return true;
        }
        false
    }

    /// Update workspace occlusion state for all widgets and return `(helper_id, visible, occluded)`
    /// visibility diffs that should be sent over `widgets.sock`.
    pub fn sync_occlusion(&mut self, focused_workspace_has_windows: bool) -> Vec<(String, bool, bool)> {
        let mut updates = Vec::new();
        for w in self.widgets.values_mut() {
            let mapped = w.is_open_or_entering();
            let occluded = if !mapped {
                true
            } else {
                w.occluded_auto_sleep && focused_workspace_has_windows
            };
            if w.currently_occluded != occluded {
                w.currently_occluded = occluded;
                if let Some(hid) = &w.helper_id {
                    updates.push((hid.clone(), mapped && !occluded, occluded));
                }
            }
        }
        updates
    }

    pub fn mapped_namespaces(&self) -> Vec<String> {
        self.widgets
            .values()
            .filter(|w| w.is_mapped())
            .map(|w| SurfaceId::Widget(w.id.clone()).layer_namespace())
            .collect()
    }

    pub fn active_widget_ids(&self) -> Vec<String> {
        self.widgets
            .values()
            .filter(|w| w.is_mapped())
            .map(|w| w.id.clone())
            .collect()
    }

    pub fn is_animating(&self, motion: MotionSpec, now: Instant) -> bool {
        self.widgets.values().any(|w| w.is_animating(motion, now))
    }

    pub fn tick(&mut self, motion: MotionSpec, now: Instant) -> bool {
        let mut changed = false;
        for w in self.widgets.values_mut() {
            changed |= w.tick(motion, now);
        }
        changed
    }

    pub fn overlay_specs(
        &self,
        config: &SigvConfig,
        motion: MotionSpec,
        now: Instant,
    ) -> Vec<OverlaySpec> {
        let mut out = Vec::new();
        for w in self.widgets.values() {
            if !w.is_mapped() {
                continue;
            }
            let progress = match w.phase {
                WidgetPhase::Entering => {
                    let dur = motion.scaled_ms(motion.enter_ms);
                    if dur <= 0.0 {
                        1.0
                    } else {
                        let t = (now.saturating_duration_since(w.phase_started).as_secs_f32()
                            * 1000.0
                            / dur)
                            .clamp(0.0, 1.0);
                        motion.enter_curve.sample(t)
                    }
                }
                WidgetPhase::Open => 1.0,
                WidgetPhase::Exiting => {
                    let dur = motion.scaled_ms(motion.exit_ms);
                    if dur <= 0.0 {
                        0.0
                    } else {
                        let t = (now.saturating_duration_since(w.phase_started).as_secs_f32()
                            * 1000.0
                            / dur)
                            .clamp(0.0, 1.0);
                        1.0 - motion.exit_curve.sample(t)
                    }
                }
                WidgetPhase::Closed => 0.0,
            };
            let rem = 1.0 - progress;
            let (curtain, shift_vec) = match w.anchor {
                OverlayAnchor::TopLeft | OverlayAnchor::TopRight | OverlayAnchor::TopCenter => {
                    (CurtainEdge::Top, (0.0, -1.0))
                }
                OverlayAnchor::LeftCenter => (CurtainEdge::Left, (-1.0, 0.0)),
                _ => (CurtainEdge::Bottom, (0.0, 1.0)),
            };
            out.push(OverlaySpec {
                id: SurfaceId::Widget(w.id.clone()),
                layer: OverlayLayer::Top,
                anchor: w.anchor,
                margin: w.margin,
                width: w.width,
                height: w.height,
                keyboard_exclusive: false,
                blur_enabled: config.theme.material == Material::Blur,
                blur_rects: Vec::new(),
                input_rects: Vec::new(),
                animating: w.is_animating(motion, now),
                relayout_while_animating: false,
                transform: LogicalMotionTransform {
                    offset_x: shift_vec.0 * motion.shift_px * rem,
                    offset_y: shift_vec.1 * motion.shift_px * rem,
                    curtain_edge: curtain,
                    clip_open: progress,
                    opacity: 1.0,
                },
                ime_cursor_rect: None,
            });
        }
        out
    }

    pub fn build_element(
        &self,
        widget_id: &str,
        config: &SigvConfig,
        tokens: &PolarityTokens,
        logical_w: f32,
        logical_h: f32,
    ) -> Option<Element> {
        let w = self.widgets.get(widget_id)?;
        let dark = config.theme.polarity == Polarity::Dark;
        let material = match config.theme.material {
            Material::Blur => ChromaMaterial::Blur,
            Material::Matte => ChromaMaterial::Matte,
        };
        let palette = tokens.to_palette(ChromaScheme::Vivid, material);
        let elev_sub = if dark {
            Rgba8::rgba(255, 255, 255, 14)
        } else {
            Rgba8::rgba(12, 16, 24, 14)
        };
        let hair = tokens.border_hairline;
        let accent = match w.payload.accent.trim().to_ascii_lowercase().as_str() {
            "secondary" => tokens.sig_secondary,
            "tertiary" => tokens.sig_tertiary,
            _ => tokens.sig_vivid,
        };

        let title_txt = if w.payload.title.trim().is_empty() {
            w.id.to_uppercase()
        } else {
            truncate(&w.payload.title, 28)
        };

        let mut hd = row().full_w().align_center().gap(7.0).children([
            square(5.0, accent),
            text(title_txt, FontRole::Mono, 10.0, accent),
            spacer(),
        ]);
        if !w.payload.badge.trim().is_empty() {
            hd = hd.child(
                row()
                    .px(5.0)
                    .py(1.0)
                    .bg(elev_sub)
                    .child(text(
                        truncate(&w.payload.badge, 10).to_uppercase(),
                        FontRole::Mono,
                        9.0,
                        tokens.text_secondary,
                    )),
            );
        }
        hd = hd.child(
            row()
                .w(18.0)
                .h(18.0)
                .align_center()
                .justify_center()
                .hover_bg(elev_sub)
                .id(WidgetId::WidgetClose(w.id.clone()))
                .child(text("×", FontRole::Mono, 12.0, tokens.text_muted)),
        );

        let mut body = col().full_w().grow(1.0).min_h(0.0).gap(3.0).clip();
        if !w.payload.subtitle.trim().is_empty() {
            body = body.child(text(
                truncate(&w.payload.subtitle, 42),
                FontRole::SansRegular,
                11.0,
                tokens.text_muted,
            ));
        }
        for (idx, line) in w.payload.lines.iter().take(3).enumerate() {
            let (role, size, col_t) = if idx == 0 {
                (FontRole::SansMedium, 13.0, tokens.text_primary)
            } else {
                (FontRole::SansRegular, 11.5, tokens.text_secondary)
            };
            body = body.child(text(truncate(line, 44), role, size, col_t));
        }

        let mut content = col()
            .grow(1.0)
            .full_h()
            .px(14.0)
            .py(10.0)
            .gap(6.0)
            .children([hd, body]);

        if let Some(frac_raw) = w.payload.progress {
            let frac = frac_raw.clamp(0.0, 1.0);
            let rail = canvas(Arc::new(
                move |rect: LogicalRect, scale: f32, cmds: &mut Vec<PaintCmd>| {
                    let phys = rect.snap_physical(scale);
                    cmds.push(PaintCmd::SolidQuad {
                        rect: phys,
                        color: hair,
                    });
                    let fw = ((phys.w as f32) * frac).round() as i32;
                    if fw > 0 {
                        cmds.push(PaintCmd::SolidQuad {
                            rect: PhysicalRect {
                                x: phys.x,
                                y: phys.y,
                                w: fw,
                                h: phys.h,
                            },
                            color: accent,
                        });
                    }
                },
            ))
            .full_w()
            .h(2.0);
            content = content.child(rail);
        }

        if !w.payload.actions.is_empty() {
            let mut act_row = row().full_w().align_center().gap(6.0);
            for act in w.payload.actions.iter().take(3) {
                act_row = act_row.child(
                    row()
                        .px(8.0)
                        .py(3.0)
                        .bg(elev_sub)
                        .hover_bg(tokens.sig_soft.with_alpha_f32(if dark { 0.16 } else { 0.55 }))
                        .id(WidgetId::WidgetAction(w.id.clone(), act.id.clone()))
                        .child(text(
                            truncate(&act.label, 14),
                            FontRole::Mono,
                            10.0,
                            tokens.text_primary,
                        )),
                );
            }
            content = content.child(act_row);
        }

        let mut root = row()
            .w(logical_w)
            .h(logical_h)
            .bg(palette.surface_base)
            .border_left(2.0, accent)
            .clip()
            .child(content);
        if config.theme.outline_1px {
            root = root
                .border_top(1.0, tokens.outline)
                .border_right(1.0, tokens.outline)
                .border_bottom(1.0, tokens.outline);
        }
        Some(root)
    }
}

fn parse_anchor(raw: &str) -> OverlayAnchor {
    match raw.trim().to_ascii_lowercase().as_str() {
        "top-left" => OverlayAnchor::TopLeft,
        "top-right" => OverlayAnchor::TopRight,
        "top-center" => OverlayAnchor::TopCenter,
        "bottom-right" => OverlayAnchor::BottomRight,
        "bottom-center" => OverlayAnchor::BottomCenter,
        "left-center" => OverlayAnchor::LeftCenter,
        "center" => OverlayAnchor::Center,
        _ => OverlayAnchor::BottomLeft,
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
    fn standalone_widget_toggles_updates_payload_and_respects_occlusion() {
        let mut host = WidgetHostController::default();
        let cfg = SigvConfig::default();
        let motion = MotionSpec::default();
        let t0 = Instant::now();

        assert!(host.update_from_helper(
            "lyrics",
            "lyrics-helper",
            &serde_json::json!({
                "title": "LYRICS · Aruarian Dance",
                "subtitle": "Nujabes",
                "lines": ["Instrumental melody", "Next: Horizon"],
                "progress": 0.45,
                "badge": "SYNC",
                "actions": [{"id": "next_line", "label": "Next"}]
            }),
            &cfg,
        ));
        assert_eq!(
            host.helper_id_for_widget("lyrics").as_deref(),
            Some("lyrics-helper")
        );

        assert!(host.toggle("lyrics", &cfg, motion, t0));
        assert_eq!(host.mapped_namespaces(), vec!["sigv-widget-lyrics"]);
        let specs = host.overlay_specs(&cfg, motion, t0 + Duration::from_millis(50));
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].id, SurfaceId::Widget("lyrics".into()));

        // Opening a window on the focused workspace triggers occlusion sleep event.
        let diffs = host.sync_occlusion(true);
        assert_eq!(diffs, vec![("lyrics-helper".into(), false, true)]);
        let diffs_resume = host.sync_occlusion(false);
        assert_eq!(diffs_resume, vec![("lyrics-helper".into(), true, false)]);

        // Toggle off transitions to exiting then closed.
        assert!(!host.toggle("lyrics", &cfg, motion, t0 + Duration::from_millis(250)));
        assert!(host.tick(motion, t0 + Duration::from_millis(500)));
        assert!(host.mapped_namespaces().is_empty());
    }
}
