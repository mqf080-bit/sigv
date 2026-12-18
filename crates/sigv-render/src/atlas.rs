//! Shelf-packed GPU texture atlases and `cosmic-text` + `resvg` rasterization caches.

use std::collections::HashMap;
use std::sync::Arc;

use cosmic_text::{
    Attrs, Buffer, CacheKey, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent,
    Weight, Wrap,
};

pub const ATLAS_DIM: u32 = 2048;

/// UV rectangle + pixel metrics for an item packed inside a GPU atlas texture.
#[derive(Debug, Clone, Copy)]
pub struct AtlasRegion {
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
    pub width: u32,
    pub height: u32,
}

/// Simple zero-dependency shelf packer for 1024x1024 dynamic glyph and icon atlases.
pub struct ShelfPacker {
    width: u32,
    height: u32,
    cursor_x: u32,
    cursor_y: u32,
    shelf_h: u32,
}

impl ShelfPacker {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            cursor_x: 1,
            cursor_y: 1,
            shelf_h: 0,
        }
    }

    pub fn reset(&mut self) {
        self.cursor_x = 1;
        self.cursor_y = 1;
        self.shelf_h = 0;
    }

    /// Allocate a padded `(w, h)` slot, returning `(x, y, AtlasRegion)` or `None` when full.
    pub fn alloc(&mut self, w: u32, h: u32) -> Option<(u32, u32, AtlasRegion)> {
        if w == 0 || h == 0 || w + 2 > self.width || h + 2 > self.height {
            return None;
        }
        if self.cursor_x + w + 1 > self.width {
            self.cursor_x = 1;
            self.cursor_y += self.shelf_h + 1;
            self.shelf_h = 0;
        }
        if self.cursor_y + h + 1 > self.height {
            return None;
        }
        let x = self.cursor_x;
        let y = self.cursor_y;
        self.cursor_x += w + 1;
        self.shelf_h = self.shelf_h.max(h);

        let inv_w = 1.0 / (self.width as f32);
        let inv_h = 1.0 / (self.height as f32);
        let region = AtlasRegion {
            u0: (x as f32) * inv_w,
            v0: (y as f32) * inv_h,
            u1: ((x + w) as f32) * inv_w,
            v1: ((y + h) as f32) * inv_h,
            width: w,
            height: h,
        };
        Some((x, y, region))
    }
}

/// Pending upload rectangle to be flushed onto a `wgpu::Texture` before the render pass.
pub struct PendingUpload {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// Cached glyph placement inside either the R8 mask atlas or RGBA color atlas.
#[derive(Debug, Clone, Copy)]
pub struct CachedGlyph {
    pub is_color: bool,
    pub region: AtlasRegion,
    pub left: i32,
    pub top: i32,
}

/// SIGV locked font roles matching `design/LANGUAGE.md` and `design/LANGUAGE_V2.md §4`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontRole {
    /// `IBM Plex Sans` Regular 400 (body / UI labels).
    #[default]
    SansRegular,
    /// `IBM Plex Sans` ExtraLight 200 (architectural headers & large telemetry).
    SansLight,
    /// `IBM Plex Sans` Medium 500 (emphasized titles & active slots).
    SansMedium,
    /// `IBM Plex Mono` Medium 500 (tabular numerals, clocks, telemetry badges).
    Mono,
    /// `Symbols Nerd Font` (monochrome distro marks & technical glyphs).
    Symbols,
    /// v2 Preset `01` (Locked Default): `Noto Serif Display` Light 300 (Lock/Dashboard/Poster hero).
    DisplayEditorialSerif,
    /// v2 Preset `02`: `Source Serif 4 Display` ExtraLight 200.
    DisplayArchitecturalSerif,
    /// v2 Preset `03`: `IBM Plex Sans` ExtraLight 200 (v1.0 Leica continuity).
    DisplaySwissLight,
    /// v2 Preset `04`: `IBM Plex Sans Condensed` ExtraLight 200.
    DisplayIndustrialCond,
    /// v2 Preset `05`: `IBM Plex Mono` ExtraLight 200.
    DisplayPrecisionMono,
    /// v2 Preset `06`: `Oxanium` ExtraLight 200.
    DisplayNeoTech,
}

/// Curated 6-preset display clock font suite locked in `design/LANGUAGE_V2.md §4`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DisplayFontPreset {
    #[default]
    EditorialSerif,
    ArchitecturalSerif,
    SwissExtraLight,
    IndustrialCondensed,
    PrecisionMono,
    GeometricNeoTech,
}

impl DisplayFontPreset {
    pub fn parse_id(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "02" | "architectural" | "architectural-serif" | "source-serif" => {
                Self::ArchitecturalSerif
            }
            "03" | "swiss" | "swiss-extralight" | "sans" => Self::SwissExtraLight,
            "04" | "condensed" | "industrial" | "industrial-condensed" => {
                Self::IndustrialCondensed
            }
            "05" | "mono" | "precision-mono" => Self::PrecisionMono,
            "06" | "neotech" | "neo-tech" | "oxanium" | "geometric-neotech" => {
                Self::GeometricNeoTech
            }
            _ => Self::EditorialSerif,
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::EditorialSerif => "01",
            Self::ArchitecturalSerif => "02",
            Self::SwissExtraLight => "03",
            Self::IndustrialCondensed => "04",
            Self::PrecisionMono => "05",
            Self::GeometricNeoTech => "06",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::EditorialSerif => "Editorial Serif",
            Self::ArchitecturalSerif => "Architectural Serif",
            Self::SwissExtraLight => "Swiss ExtraLight",
            Self::IndustrialCondensed => "Industrial Condensed",
            Self::PrecisionMono => "Precision Mono",
            Self::GeometricNeoTech => "Geometric Neo-Tech",
        }
    }

    pub const fn font_role(self) -> FontRole {
        match self {
            Self::EditorialSerif => FontRole::DisplayEditorialSerif,
            Self::ArchitecturalSerif => FontRole::DisplayArchitecturalSerif,
            Self::SwissExtraLight => FontRole::DisplaySwissLight,
            Self::IndustrialCondensed => FontRole::DisplayIndustrialCond,
            Self::PrecisionMono => FontRole::DisplayPrecisionMono,
            Self::GeometricNeoTech => FontRole::DisplayNeoTech,
        }
    }
}

impl FontRole {
    pub fn attrs(self) -> Attrs<'static> {
        match self {
            Self::SansRegular => Attrs::new()
                .family(Family::Name("IBM Plex Sans"))
                .weight(Weight::NORMAL),
            Self::SansLight | Self::DisplaySwissLight => Attrs::new()
                .family(Family::Name("IBM Plex Sans"))
                .weight(Weight::EXTRA_LIGHT),
            Self::SansMedium => Attrs::new()
                .family(Family::Name("IBM Plex Sans"))
                .weight(Weight::MEDIUM),
            Self::Mono => Attrs::new()
                .family(Family::Name("IBM Plex Mono"))
                .weight(Weight::MEDIUM),
            Self::Symbols => Attrs::new()
                .family(Family::Name("Symbols Nerd Font"))
                .weight(Weight::NORMAL),
            Self::DisplayEditorialSerif => Attrs::new()
                .family(Family::Name("Noto Serif Display"))
                .weight(Weight::LIGHT),
            Self::DisplayArchitecturalSerif => Attrs::new()
                .family(Family::Name("Source Serif 4 Display"))
                .weight(Weight::EXTRA_LIGHT),
            Self::DisplayIndustrialCond => Attrs::new()
                .family(Family::Name("IBM Plex Sans Condensed"))
                .weight(Weight::EXTRA_LIGHT),
            Self::DisplayPrecisionMono => Attrs::new()
                .family(Family::Name("IBM Plex Mono"))
                .weight(Weight::EXTRA_LIGHT),
            Self::DisplayNeoTech => Attrs::new()
                .family(Family::Name("Oxanium"))
                .weight(Weight::EXTRA_LIGHT),
        }
    }
}

const MAX_SHAPED_TEXT_CACHE: usize = 1024;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ShapeCacheKey {
    content: String,
    role: FontRole,
    scale_milli: u32,
    px_size_bits: u32,
    px_line_bits: u32,
    max_w_px_ceil: Option<u32>,
}

/// CPU-side text shaping, swash glyph caching, and SVG icon rasterization manager.
pub struct TextAndAtlasEngine {
    pub font_system: FontSystem,
    swash_cache: SwashCache,
    mask_packer: ShelfPacker,
    color_packer: ShelfPacker,
    shape_cache: HashMap<ShapeCacheKey, (f32, f32, Arc<Buffer>)>,
    glyph_cache: HashMap<CacheKey, Option<CachedGlyph>>,
    icon_cache: HashMap<(String, u32), Option<AtlasRegion>>,
    image_cache: HashMap<(String, u32, u32), Option<AtlasRegion>>,
    pending_mask_uploads: Vec<PendingUpload>,
    pending_color_uploads: Vec<PendingUpload>,
    mask_cleared: bool,
    color_cleared: bool,
    mask_epoch: u64,
    color_epoch: u64,
}

impl Default for TextAndAtlasEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TextAndAtlasEngine {
    pub fn new() -> Self {
        Self {
            font_system: FontSystem::new(),
            swash_cache: SwashCache::new(),
            mask_packer: ShelfPacker::new(ATLAS_DIM, ATLAS_DIM),
            color_packer: ShelfPacker::new(ATLAS_DIM, ATLAS_DIM),
            shape_cache: HashMap::new(),
            glyph_cache: HashMap::new(),
            icon_cache: HashMap::new(),
            image_cache: HashMap::new(),
            pending_mask_uploads: Vec::new(),
            pending_color_uploads: Vec::new(),
            mask_cleared: false,
            color_cleared: false,
            mask_epoch: 0,
            color_epoch: 0,
        }
    }

    /// Monotonic `(mask_epoch, color_epoch)` incremented whenever an atlas resets mid-frame.
    pub fn atlas_epochs(&self) -> (u64, u64) {
        (self.mask_epoch, self.color_epoch)
    }

    fn reset_color_atlas(&mut self) {
        self.color_packer.reset();
        self.icon_cache.clear();
        self.image_cache.clear();
        self.glyph_cache
            .retain(|_, v| !matches!(v, Some(g) if g.is_color));
        self.pending_color_uploads.clear();
        self.color_cleared = true;
        self.color_epoch = self.color_epoch.wrapping_add(1);
    }

    fn reset_mask_atlas(&mut self) {
        self.mask_packer.reset();
        self.glyph_cache
            .retain(|_, v| matches!(v, Some(g) if g.is_color));
        self.pending_mask_uploads.clear();
        self.mask_cleared = true;
        self.mask_epoch = self.mask_epoch.wrapping_add(1);
    }

    /// Shape a text run into a cached `Arc<cosmic_text::Buffer>` sized at physical pixels (`scale`)
    /// and return `(logical_width, logical_height, shaped_buffer)`.
    pub fn shape_text(
        &mut self,
        content: &str,
        role: FontRole,
        font_size_logical: f32,
        line_height_logical: f32,
        max_width_logical: Option<f32>,
        scale: f32,
    ) -> (f32, f32, Arc<Buffer>) {
        let px_size = (font_size_logical * scale).max(6.0);
        let px_line = (line_height_logical * scale).max(px_size * 1.15);
        // Add a 0.5 physical-pixel slack when converting Taffy's resolved logical width back into
        // physical pixels so repeating IEEE-754 fractional scales (e.g. 1.2x, 1.3x, 1.4x) never
        // fall a few ULPs short of `max_line_w` and trigger spurious single-line wrapping.
        let max_w_px = max_width_logical.map(|w| (w * scale + 0.5).max(1.0));
        let key = ShapeCacheKey {
            content: content.to_string(),
            role,
            scale_milli: (scale * 1000.0).round() as u32,
            px_size_bits: (px_size * 10.0).round() as u32,
            px_line_bits: (px_line * 10.0).round() as u32,
            max_w_px_ceil: max_w_px.map(|w| w.ceil() as u32),
        };
        if let Some((w, h, buf)) = self.shape_cache.get(&key) {
            return (*w, *h, Arc::clone(buf));
        }

        let mut buffer = Buffer::new(&mut self.font_system, Metrics::new(px_size, px_line));
        buffer.set_wrap(&mut self.font_system, Wrap::WordOrGlyph);
        buffer.set_size(&mut self.font_system, max_w_px, None);
        buffer.set_text(&mut self.font_system, content, &role.attrs(), Shaping::Advanced);
        buffer.shape_until_scroll(&mut self.font_system, false);

        let mut max_line_w = 0.0_f32;
        let mut line_count = 0_usize;
        for run in buffer.layout_runs() {
            max_line_w = max_line_w.max(run.line_w);
            line_count += 1;
        }
        let logical_w = ((max_line_w + 0.5) / scale).ceil();
        let logical_h = ((line_count.max(1) as f32) * px_line / scale).ceil();
        let arc_buf = Arc::new(buffer);
        if self.shape_cache.len() >= MAX_SHAPED_TEXT_CACHE {
            self.shape_cache.clear();
        }
        self.shape_cache
            .insert(key, (logical_w, logical_h, Arc::clone(&arc_buf)));
        (logical_w, logical_h, arc_buf)
    }

    /// Look up or rasterize a glyph into the R8 mask atlas (or RGBA atlas for color glyphs).
    pub fn ensure_glyph(&mut self, cache_key: CacheKey) -> Option<CachedGlyph> {
        if let Some(cached) = self.glyph_cache.get(&cache_key) {
            return *cached;
        }

        let Some(img) = self.swash_cache.get_image(&mut self.font_system, cache_key).clone() else {
            self.glyph_cache.insert(cache_key, None);
            return None;
        };

        let w = img.placement.width;
        let h = img.placement.height;
        if w == 0 || h == 0 {
            self.glyph_cache.insert(cache_key, None);
            return None;
        }

        let is_color = matches!(img.content, SwashContent::Color);
        let entry = if is_color {
            let slot = self.color_packer.alloc(w, h).or_else(|| {
                self.reset_color_atlas();
                self.color_packer.alloc(w, h)
            })?;
            self.pending_color_uploads.push(PendingUpload {
                x: slot.0,
                y: slot.1,
                width: w,
                height: h,
                data: img.data,
            });
            CachedGlyph {
                is_color: true,
                region: slot.2,
                left: img.placement.left,
                top: img.placement.top,
            }
        } else {
            let mask_data = match img.content {
                SwashContent::Mask => img.data,
                SwashContent::SubpixelMask => img
                    .data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|px| ((u16::from(px[0]) + u16::from(px[1]) + u16::from(px[2])) / 3) as u8)
                    .collect(),
                SwashContent::Color => unreachable!(),
            };
            let slot = self.mask_packer.alloc(w, h).or_else(|| {
                self.reset_mask_atlas();
                self.mask_packer.alloc(w, h)
            })?;
            self.pending_mask_uploads.push(PendingUpload {
                x: slot.0,
                y: slot.1,
                width: w,
                height: h,
                data: mask_data,
            });
            CachedGlyph {
                is_color: false,
                region: slot.2,
                left: img.placement.left,
                top: img.placement.top,
            }
        };

        self.glyph_cache.insert(cache_key, Some(entry));
        Some(entry)
    }

    /// Rasterize an SVG icon via `resvg` once at exact physical pixel size and cache in RGBA atlas.
    pub fn ensure_svg_icon(&mut self, key: &str, svg_xml: &str, size_px: u32) -> Option<AtlasRegion> {
        let size_px = size_px.clamp(8, 128);
        let cache_key = (key.to_string(), size_px);
        if let Some(cached) = self.icon_cache.get(&cache_key) {
            return *cached;
        }

        let opt = resvg::usvg::Options::default();
        let tree = match resvg::usvg::Tree::from_str(svg_xml, &opt) {
            Ok(t) => t,
            Err(_) => {
                self.icon_cache.insert(cache_key, None);
                return None;
            }
        };

        let mut pixmap = resvg::tiny_skia::Pixmap::new(size_px, size_px)?;
        let tree_size = tree.size();
        let sx = (size_px as f32) / tree_size.width().max(1.0);
        let sy = (size_px as f32) / tree_size.height().max(1.0);
        let scale = sx.min(sy);
        let tx = ((size_px as f32) - tree_size.width() * scale) * 0.5;
        let ty = ((size_px as f32) - tree_size.height() * scale) * 0.5;
        let transform = resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(tx, ty);
        resvg::render(&tree, transform, &mut pixmap.as_mut());

        // tiny-skia produces premultiplied RGBA; un-premultiply so quad.wgsl can cleanly tint it.
        let mut rgba = pixmap.take();
        for px in rgba.as_chunks_mut::<4>().0 {
            let a = px[3];
            if a > 0 && a < 255 {
                let af = f32::from(a) / 255.0;
                px[0] = ((f32::from(px[0]) / af).min(255.0)) as u8;
                px[1] = ((f32::from(px[1]) / af).min(255.0)) as u8;
                px[2] = ((f32::from(px[2]) / af).min(255.0)) as u8;
            }
        }

        let slot = self.color_packer.alloc(size_px, size_px).or_else(|| {
            self.reset_color_atlas();
            self.color_packer.alloc(size_px, size_px)
        })?;

        self.pending_color_uploads.push(PendingUpload {
            x: slot.0,
            y: slot.1,
            width: size_px,
            height: size_px,
            data: rgba,
        });
        self.icon_cache.insert(cache_key, Some(slot.2));
        Some(slot.2)
    }

    /// Upload an arbitrary straight-RGBA8 bitmap (app icon or album artwork) into the RGBA atlas
    /// at exact physical pixel dimensions `(target_w, target_h)`. Resamples with premultiplied
    /// Lanczos3/CatmullRom whenever source != target so the Nearest atlas sampler stays 1:1 crisp
    /// across all fractional scales (`1.0x`, `1.2x`, `1.25x`, `1.5x`, `2.0x`).
    pub fn ensure_rgba_image(
        &mut self,
        key: &str,
        src_w: u32,
        src_h: u32,
        rgba: &[u8],
        target_w: u32,
        target_h: u32,
    ) -> Option<AtlasRegion> {
        if src_w == 0
            || src_h == 0
            || target_w == 0
            || target_h == 0
            || rgba.len() != (src_w * src_h * 4) as usize
        {
            return None;
        }
        // Pre-rasterized full-screen lock backdrops (`lock-wall:*`) are already aspect-cropped and
        // resized on the background wallpaper worker thread: upload directly at `(src_w, src_h)`
        // with zero main-thread CPU resampling or pixel loops.
        let max_slot = ATLAS_DIM.saturating_sub(4);
        let (upload_w, upload_h) = if key.starts_with("lock-wall:")
            && src_w <= max_slot
            && src_h <= max_slot
        {
            (src_w, src_h)
        } else if target_w > max_slot || target_h > max_slot {
            let scale = (max_slot as f64 / target_w as f64).min(max_slot as f64 / target_h as f64);
            (
                ((target_w as f64 * scale).floor() as u32).max(1),
                ((target_h as f64 * scale).floor() as u32).max(1),
            )
        } else {
            (target_w, target_h)
        };
        let cache_key = (key.to_string(), upload_w, upload_h);
        if let Some(cached) = self.image_cache.get(&cache_key) {
            return *cached;
        }

        let upload_bytes = if src_w == upload_w && src_h == upload_h {
            rgba.to_vec()
        } else {
            let mut premul = rgba.to_vec();
            for px in premul.as_chunks_mut::<4>().0 {
                let a = px[3];
                if a == 0 {
                    px[0] = 0;
                    px[1] = 0;
                    px[2] = 0;
                } else if a < 255 {
                    let af = f32::from(a) / 255.0;
                    px[0] = (f32::from(px[0]) * af).round() as u8;
                    px[1] = (f32::from(px[1]) * af).round() as u8;
                    px[2] = (f32::from(px[2]) * af).round() as u8;
                }
            }
            let src_img = image::RgbaImage::from_raw(src_w, src_h, premul)?;
            let filter = if upload_w < src_w || upload_h < src_h {
                image::imageops::FilterType::Lanczos3
            } else {
                image::imageops::FilterType::CatmullRom
            };
            let mut resized =
                image::imageops::resize(&src_img, upload_w, upload_h, filter).into_raw();
            for px in resized.as_chunks_mut::<4>().0 {
                let a = px[3];
                if a > 0 && a < 255 {
                    let af = f32::from(a) / 255.0;
                    px[0] = (f32::from(px[0]) / af).min(255.0).round() as u8;
                    px[1] = (f32::from(px[1]) / af).min(255.0).round() as u8;
                    px[2] = (f32::from(px[2]) / af).min(255.0).round() as u8;
                }
            }
            resized
        };

        let slot = self.color_packer.alloc(upload_w, upload_h).or_else(|| {
            self.reset_color_atlas();
            self.color_packer.alloc(upload_w, upload_h)
        })?;

        self.pending_color_uploads.push(PendingUpload {
            x: slot.0,
            y: slot.1,
            width: upload_w,
            height: upload_h,
            data: upload_bytes,
        });
        self.image_cache.insert(cache_key, Some(slot.2));
        Some(slot.2)
    }

    pub fn take_mask_uploads(&mut self) -> (bool, Vec<PendingUpload>) {
        let cleared = std::mem::take(&mut self.mask_cleared);
        (cleared, std::mem::take(&mut self.pending_mask_uploads))
    }

    pub fn take_color_uploads(&mut self) -> (bool, Vec<PendingUpload>) {
        let cleared = std::mem::take(&mut self.color_cleared);
        (cleared, std::mem::take(&mut self.pending_color_uploads))
    }
}
