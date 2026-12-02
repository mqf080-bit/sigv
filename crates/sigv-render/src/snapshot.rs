//! Headless offscreen `wgpu` PNG snapshot exporter for 1:1 Rust <-> `design/v2-lab/` verification.
//!
//! Renders any declarative SIGV `Element` tree through the exact production `quad.wgsl` pipeline
//! (including 128x128 static R8 mineral grain, `cosmic-text` shaping, `resvg` icons, and
//! `Concept 03 · Offset Wireframe Snap` states) without requiring a live Wayland compositor.

use std::path::Path;

use sigv_chroma::Rgba8;
use thiserror::Error;

use crate::atlas::TextAndAtlasEngine;
use crate::gpu::{FrameTransform, GpuContext, GpuError};
use crate::layout::{Element, SceneInteraction, compute_scene_interactive};

#[derive(Debug, Error)]
pub enum SnapshotError {
    #[error("GPU offscreen error: {0}")]
    Gpu(#[from] GpuError),
    #[error("PNG encoding error: {0}")]
    Image(#[from] image::ImageError),
    #[error("invalid pixel buffer dimensions")]
    InvalidBuffer,
}

/// Reusable headless snapshot renderer for batch visual self-checks.
pub struct OffscreenRenderer {
    gpu: GpuContext,
    text_engine: TextAndAtlasEngine,
}

impl OffscreenRenderer {
    pub fn new() -> Result<Self, SnapshotError> {
        Ok(Self {
            gpu: GpuContext::new_headless()?,
            text_engine: TextAndAtlasEngine::new(),
        })
    }

    /// Layout and render `root` to straight RGBA8 pixels at `(logical_w * scale, logical_h * scale)`.
    pub fn render_element_rgba(
        &mut self,
        root: Element,
        logical_w: u32,
        logical_h: u32,
        scale: f32,
        clear_bg: Rgba8,
        interaction: SceneInteraction<'_>,
    ) -> Result<(u32, u32, Vec<u8>), SnapshotError> {
        let phys_w = ((logical_w as f32) * scale).round().max(1.0) as u32;
        let phys_h = ((logical_h as f32) * scale).round().max(1.0) as u32;
        let scene = compute_scene_interactive(
            root,
            Some(logical_w as f32),
            Some(logical_h as f32),
            scale,
            interaction,
            &mut self.text_engine,
        );
        let rgba = self.gpu.render_commands_offscreen(
            phys_w,
            phys_h,
            &scene.commands,
            FrameTransform::default(),
            &mut self.text_engine,
            clear_bg,
        )?;
        Ok((phys_w, phys_h, rgba))
    }

    /// Render `root` and write a crisp PNG file directly to `path`.
    #[allow(clippy::too_many_arguments)]
    pub fn render_element_to_png(
        &mut self,
        root: Element,
        logical_w: u32,
        logical_h: u32,
        scale: f32,
        clear_bg: Rgba8,
        interaction: SceneInteraction<'_>,
        path: &Path,
    ) -> Result<(u32, u32), SnapshotError> {
        let (pw, ph, rgba) =
            self.render_element_rgba(root, logical_w, logical_h, scale, clear_bg, interaction)?;
        let img = image::RgbaImage::from_raw(pw, ph, rgba).ok_or(SnapshotError::InvalidBuffer)?;
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        img.save(path)?;
        Ok((pw, ph))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use sigv_chroma::{ChromaPolarity, ChromaScheme, Rgba8, static_preset};
    use sigv_config::{Material, Polarity};

    use super::*;
    use crate::atlas::{DisplayFontPreset, FontRole};
    use crate::kit::{
        crosshair_7px, hairline_row, morse_ticks, pixel_aperture_artwork, recessed_fader_42,
        reg_triad, section_kicker, seg_rail, surface_frame, switch_0px,
    };
    use crate::layout::{Concept3Snap, WidgetId, col, row, spacer, text};
    use crate::tokens::{V2Metrics, V2Tokens};

    fn procedural_cover_rgba(w: u32, h: u32) -> Arc<Vec<u8>> {
        let mut buf = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let idx = ((y * w + x) * 4) as usize;
                let nx = x as f32 / w as f32;
                let ny = y as f32 / h as f32;
                let band = if ((x / 16) + (y / 16)) % 2 == 0 { 24.0 } else { 0.0 };
                buf[idx] = (28.0 + nx * 135.0 + band).clamp(0.0, 255.0) as u8;
                buf[idx + 1] = (44.0 + (1.0 - ny) * 110.0).clamp(0.0, 255.0) as u8;
                buf[idx + 2] = (86.0 + (nx * ny) * 155.0).clamp(0.0, 255.0) as u8;
                buf[idx + 3] = 255;
            }
        }
        Arc::new(buf)
    }

    fn build_specimen(v2: &V2Tokens) -> Element {
        let cover = procedural_cover_rgba(128, 128);
        let hero_clock = col()
            .grow(1.0)
            .gap(8.0)
            .children([
                row()
                    .align_center()
                    .gap(8.0)
                    .children([
                        reg_triad(v2.sig_vivid),
                        text("SIGV // V2.0 SPECIMEN", FontRole::Mono, 10.5, v2.text_muted),
                        spacer(),
                        crosshair_7px(v2.crosshair_color()),
                    ]),
                text(
                    "22:14",
                    DisplayFontPreset::EditorialSerif.font_role(),
                    72.0,
                    v2.text_primary,
                ),
                row()
                    .align_center()
                    .gap(10.0)
                    .children([
                        text("WEDNESDAY · 02 DEC 2026", FontRole::Mono, 10.5, v2.sig_vivid),
                        morse_ticks(v2.sig_vivid),
                    ]),
                row()
                    .gap(10.0)
                    .margin_top(6.0)
                    .children([
                        row()
                            .h(32.0)
                            .px(14.0)
                            .align_center()
                            .bg(v2.surface_elevated)
                            .hover_bg(v2.tint)
                            .border_all(1.0, v2.border_hairline)
                            .id(WidgetId::Custom("c3-hover".into()))
                            .child(text("OFFSET SNAP", FontRole::Mono, 10.5, v2.text_primary)),
                        row()
                            .h(32.0)
                            .px(14.0)
                            .align_center()
                            .bg(v2.sig_vivid)
                            .hover_bg(v2.sig_vivid)
                            .id(WidgetId::Custom("c3-vivid".into()))
                            .child(text("VIVID ACTION", FontRole::Mono, 10.5, v2.on_vivid)),
                    ]),
            ]);

        let aperture = pixel_aperture_artwork(
            "specimen-cover",
            128,
            128,
            Some(cover),
            164.0,
            v2.sig_vivid,
            v2.sig_soft,
            true,
        );

        surface_frame(v2, V2Metrics::CORNER_TICK_PX)
            .w(680.0)
            .h(440.0)
            .p(20.0)
            .gap(14.0)
            .children([
                section_kicker("01", "KINETIC NEO-SWISS // PIXEL-APERTURE", Some("3.2% GRAIN · 0PX"), v2),
                row().full_w().align_center().gap(20.0).children([hero_clock, aperture]),
                col().full_w().children([
                    hairline_row(
                        "Floating Bar Form",
                        Some("bar.toml · form = \"rail\" | \"tri-island\""),
                        true,
                        seg_rail(
                            &[
                                ("FORM A", true, WidgetId::Custom("seg-a".into())),
                                ("FORM B", false, WidgetId::Custom("seg-b".into())),
                            ],
                            v2,
                        ),
                        v2,
                    ),
                    hairline_row(
                        "Mineral Film Grain",
                        Some("128x128 static R8 tile · zero idle cost"),
                        false,
                        switch_0px(true, WidgetId::Custom("sw-grain".into()), v2),
                        v2,
                    ),
                ]),
                recessed_fader_42("MASTER OUTPUT", "68%", 0.68, WidgetId::ControlSlider(0), v2),
            ])
    }

    #[test]
    fn renders_v2_specimen_dark_and_light_pngs() {
        let mut renderer = match OffscreenRenderer::new() {
            Ok(r) => r,
            Err(SnapshotError::Gpu(GpuError::NoAdapter)) => {
                eprintln!("[sigv-render] skipping offscreen PNG test (no GPU/software adapter)");
                return;
            }
            Err(err) => panic!("unexpected OffscreenRenderer init error: {err}"),
        };

        let preset = static_preset(ChromaScheme::Obsidian);
        let hover_id = WidgetId::Custom("c3-hover".into());
        let vivid_id = WidgetId::Custom("c3-vivid".into());

        for (pol, cpol, out_name) in [
            (Polarity::Dark, ChromaPolarity::Dark, "sigv-v2-specimen-dark.png"),
            (Polarity::Light, ChromaPolarity::Light, "sigv-v2-specimen-light.png"),
        ] {
            let v2 = V2Tokens::from_default_grain(
                preset.for_polarity(cpol),
                pol,
                Material::Matte,
            );
            let colors = v2.interaction_colors();
            let interaction = SceneInteraction {
                hovered: Some(&hover_id),
                hover_t: 1.0,
                pressed: Some(&vivid_id),
                snap: Some(Concept3Snap {
                    widget: &vivid_id,
                    snap_t: 0.65,
                    flash_t: 0.45,
                    held: true,
                }),
                accent: colors.0,
                text_primary: colors.1,
                on_vivid: colors.2,
                dark: colors.3,
                zero_motion: false,
            };

            let out_path = PathBuf::from("/tmp").join(out_name);
            let (pw, ph) = renderer
                .render_element_to_png(
                    build_specimen(&v2),
                    680,
                    440,
                    1.5,
                    Rgba8::rgba(0, 0, 0, 0),
                    interaction,
                    &out_path,
                )
                .expect("offscreen PNG export must succeed");
            assert_eq!((pw, ph), (1020, 660));
            let bytes = std::fs::read(&out_path).expect("PNG file should exist");
            assert!(bytes.len() > 2048, "PNG output unexpectedly tiny: {}", bytes.len());
        }
    }
}
