//! Fast, lazy freedesktop `.desktop` icon theme resolver and RGBA8 rasterizer.
//!
//! Resolves SVG, PNG, WebP, and JPEG application icons across active user icon themes
//! (`Papirus`, `breeze`, `Adwaita`, `hicolor`, Flatpak exports, and `/usr/share/pixmaps`)
//! with O(1) memoization so Launcher & Settings stay zero-jank and Zero-Idle.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use image::imageops::FilterType;
use image::{GenericImageView, RgbaImage};

/// Pre-rasterized straight-alpha square RGBA8 icon ready for `layout::rgba_image`.
#[derive(Debug, Clone)]
pub struct RasterIcon {
    pub key: String,
    pub size: u32,
    pub rgba: Arc<Vec<u8>>,
}

/// Lazy memoizing freedesktop icon resolver & rasterizer.
#[derive(Debug, Default)]
pub struct DesktopIconCache {
    search_dirs: Option<Vec<PathBuf>>,
    cache: HashMap<(String, u32), Option<RasterIcon>>,
}

impl DesktopIconCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Resolve and rasterize `icon_name` (theme icon name or absolute path) to a square
    /// `size_px x size_px` straight-alpha RGBA8 buffer, memoizing both hits and misses.
    pub fn resolve(&mut self, icon_name: &str, size_px: u32) -> Option<RasterIcon> {
        let trimmed = icon_name.trim();
        if trimmed.is_empty() {
            return None;
        }
        let size_px = size_px.clamp(16, 128);
        let cache_key = (trimmed.to_string(), size_px);
        if let Some(hit) = self.cache.get(&cache_key) {
            return hit.clone();
        }

        let path = self.locate_icon_path(trimmed);
        let raster = path.and_then(|p| rasterize_icon_file(&p, size_px));
        self.cache.insert(cache_key, raster.clone());
        raster
    }

    /// Try multiple candidate icon names in priority order, returning the first resolved icon.
    pub fn resolve_any(&mut self, candidates: &[&str], size_px: u32) -> Option<RasterIcon> {
        for cand in candidates {
            if let Some(icon) = self.resolve(cand, size_px) {
                return Some(icon);
            }
        }
        None
    }

    /// Resolve an icon name checking an app-provided `IconThemePath` (SNI tray apps) before
    /// falling back to system icon themes.
    pub fn resolve_with_extra_dir(
        &mut self,
        icon_name: &str,
        extra_dir: Option<&str>,
        size_px: u32,
    ) -> Option<RasterIcon> {
        let trimmed = icon_name.trim();
        if trimmed.is_empty() {
            return None;
        }
        let size_px = size_px.clamp(16, 128);
        if let Some(dir_str) = extra_dir.map(str::trim).filter(|s| !s.is_empty()) {
            let cache_key = (format!("extra:{dir_str}:{trimmed}"), size_px);
            if let Some(hit) = self.cache.get(&cache_key) {
                if hit.is_some() {
                    return hit.clone();
                }
            } else {
                let found = locate_icon_in_extra_dir(Path::new(dir_str), trimmed)
                    .and_then(|p| rasterize_icon_file(&p, size_px));
                self.cache.insert(cache_key, found.clone());
                if found.is_some() {
                    return found;
                }
            }
        }
        self.resolve(trimmed, size_px)
    }

    fn ensure_dirs(&mut self) -> &[PathBuf] {
        self.search_dirs.get_or_insert_with(discover_icon_dirs)
    }

    fn locate_icon_path(&mut self, icon_name: &str) -> Option<PathBuf> {
        // 1. Direct absolute path (`Icon=/opt/foo/icon.png`)
        let direct = Path::new(icon_name);
        if direct.is_absolute() {
            return direct.is_file().then(|| direct.to_path_buf());
        }

        // Build clean ordered candidate stems (exact, extension-stripped, lowercase, reverse-DNS tail)
        let mut stems: Vec<String> = Vec::with_capacity(4);
        let push_unique = |list: &mut Vec<String>, s: String| {
            if !s.is_empty() && !list.iter().any(|existing| existing == &s) {
                list.push(s);
            }
        };

        let without_ext = strip_known_icon_ext(icon_name);
        push_unique(&mut stems, without_ext.to_string());
        let lower = without_ext.to_ascii_lowercase();
        push_unique(&mut stems, lower.clone());
        if let Some(tail) = without_ext.rsplit('.').next()
            && tail != without_ext
        {
            push_unique(&mut stems, tail.to_string());
            push_unique(&mut stems, tail.to_ascii_lowercase());
        }

        let dirs = self.ensure_dirs();
        for stem in &stems {
            for dir in dirs {
                for ext in ["svg", "png", "webp"] {
                    let cand = dir.join(format!("{stem}.{ext}"));
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
        }

        // Also check direct filename under `/usr/share/pixmaps` when `Icon=` included an extension.
        if icon_name.contains('.') {
            let pix = Path::new("/usr/share/pixmaps").join(icon_name);
            if pix.is_file() {
                return Some(pix);
            }
        }

        None
    }
}

fn locate_icon_in_extra_dir(base: &Path, icon_name: &str) -> Option<PathBuf> {
    if !base.is_dir() {
        return None;
    }
    let stem = strip_known_icon_ext(icon_name);
    let direct = base.join(icon_name);
    if direct.is_file() {
        return Some(direct);
    }
    for ext in ["svg", "png", "webp"] {
        let cand = base.join(format!("{stem}.{ext}"));
        if cand.is_file() {
            return Some(cand);
        }
    }
    // Check standard freedesktop icon subdirs inside custom IconThemePath (e.g. hicolor/scalable/apps)
    let subdirs = [
        "hicolor/scalable/status",
        "hicolor/scalable/apps",
        "hicolor/48x48/status",
        "hicolor/48x48/apps",
        "hicolor/32x32/status",
        "hicolor/32x32/apps",
        "hicolor/24x24/status",
        "hicolor/24x24/apps",
        "hicolor/22x22/status",
        "hicolor/22x22/apps",
        "scalable/status",
        "scalable/apps",
        "status",
        "apps",
    ];
    for sub in subdirs {
        let dir = base.join(sub);
        if !dir.is_dir() {
            continue;
        }
        for ext in ["svg", "png", "webp"] {
            let cand = dir.join(format!("{stem}.{ext}"));
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn strip_known_icon_ext(name: &str) -> &str {
    for ext in [".svg", ".png", ".webp", ".xpm", ".jpg", ".jpeg"] {
        if let Some(stripped) = name.strip_suffix(ext) {
            return stripped;
        }
    }
    name
}

/// Detect the user's preferred icon theme (read-only) from environment / GTK / KDE configs.
fn detect_user_icon_theme() -> Option<String> {
    if let Ok(env_theme) = std::env::var("GTK_ICON_THEME")
        && !env_theme.trim().is_empty()
    {
        return Some(env_theme.trim().to_string());
    }
    let home = std::env::var("HOME").ok()?;
    let gtk3 = PathBuf::from(&home).join(".config/gtk-3.0/settings.ini");
    if let Ok(raw) = fs::read_to_string(&gtk3) {
        for line in raw.lines() {
            if let Some((k, v)) = line.split_once('=')
                && k.trim() == "gtk-icon-theme-name"
                && !v.trim().is_empty()
            {
                return Some(v.trim().to_string());
            }
        }
    }
    let kde = PathBuf::from(&home).join(".config/kdeglobals");
    if let Ok(raw) = fs::read_to_string(&kde) {
        let mut in_icons = false;
        for line in raw.lines() {
            let t = line.trim();
            if t.starts_with('[') {
                in_icons = t == "[Icons]";
                continue;
            }
            if in_icons
                && let Some((k, v)) = t.split_once('=')
                && k.trim() == "Theme"
                && !v.trim().is_empty()
            {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

/// Pre-discover existing freedesktop icon directories once (~0.5ms, zero recursive directory walk).
fn discover_icon_dirs() -> Vec<PathBuf> {
    let mut themes: Vec<String> = Vec::new();
    let mut push_theme = |name: &str| {
        if !name.is_empty() && !themes.iter().any(|t| t == name) {
            themes.push(name.to_string());
        }
    };

    if let Some(user_theme) = detect_user_icon_theme() {
        push_theme(&user_theme);
    }
    for fallback in [
        "Papirus-Dark",
        "Papirus",
        "breeze-dark",
        "breeze",
        "Adwaita",
        "hicolor",
        "Qogir",
        "WhiteSur",
    ] {
        push_theme(fallback);
    }

    let mut bases: Vec<PathBuf> = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        let h = PathBuf::from(home);
        bases.push(h.join(".local/share/icons"));
        bases.push(h.join(".icons"));
        bases.push(h.join(".local/share/flatpak/exports/share/icons"));
    }
    bases.push(PathBuf::from("/usr/share/icons"));
    bases.push(PathBuf::from("/var/lib/flatpak/exports/share/icons"));

    // High-hit size/category pairs covering standard freedesktop (`48x48/apps`) and Breeze (`apps/48`).
    const SUBDIRS: &[&str] = &[
        "scalable/apps",
        "48x48/apps",
        "64x64/apps",
        "128x128/apps",
        "256x256/apps",
        "512x512/apps",
        "32x32/apps",
        "apps/48",
        "apps/64",
        "apps/scalable",
        "apps/32",
        "48x48/categories",
        "scalable/categories",
        "categories/32",
        "categories/48",
        "preferences/32",
        "preferences/48",
        "48x48/places",
        "scalable/places",
        "places/48",
        "places/32",
        "48x48/devices",
        "scalable/devices",
        "devices/48",
        "devices/32",
        "48x48/actions",
        "scalable/actions",
        "actions/32",
        "24x24/panel",
        "22x22/panel",
        "16x16/panel",
        "scalable/status",
        "status/24",
        "status/22",
        "status/32",
        "status/48",
        "status/16",
        "24x24/status",
        "22x22/status",
        "48x48/status",
        "16x16/status",
        "24x24/apps",
        "22x22/apps",
        "apps/24",
        "apps/22",
        "48x48/mimetypes",
        "scalable/mimetypes",
    ];

    let mut dirs = Vec::new();
    for theme in &themes {
        for base in &bases {
            let theme_root = base.join(theme);
            if !theme_root.is_dir() {
                continue;
            }
            for rel in SUBDIRS {
                let p = theme_root.join(rel);
                if p.is_dir() {
                    dirs.push(p);
                }
            }
        }
    }

    let pixmaps = PathBuf::from("/usr/share/pixmaps");
    if pixmaps.is_dir() {
        dirs.push(pixmaps);
    }
    let root_icons = PathBuf::from("/usr/share/icons");
    if root_icons.is_dir() {
        dirs.push(root_icons);
    }
    dirs
}

fn rasterize_icon_file(path: &Path, size_px: u32) -> Option<RasterIcon> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let rgba = if ext == "svg" || ext == "svgz" {
        rasterize_svg_file(path, size_px)?
    } else {
        rasterize_bitmap_file(path, size_px)?
    };

    Some(RasterIcon {
        key: format!("app-icon:{}@{size_px}", path.display()),
        size: size_px,
        rgba: Arc::new(rgba),
    })
}

fn rasterize_svg_file(path: &Path, size_px: u32) -> Option<Vec<u8>> {
    let bytes = fs::read(path).ok()?;
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(&bytes, &opt).ok()?;

    let mut pixmap = resvg::tiny_skia::Pixmap::new(size_px, size_px)?;
    let tree_size = tree.size();
    let sx = (size_px as f32) / tree_size.width().max(1.0);
    let sy = (size_px as f32) / tree_size.height().max(1.0);
    let scale = sx.min(sy);
    let tx = ((size_px as f32) - tree_size.width() * scale) * 0.5;
    let ty = ((size_px as f32) - tree_size.height() * scale) * 0.5;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(tx, ty);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // Un-premultiply tiny-skia RGBA so `quad.wgsl` mode=2 cleanly composites straight RGBA.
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
    Some(rgba)
}

fn rasterize_bitmap_file(path: &Path, size_px: u32) -> Option<Vec<u8>> {
    let img = image::open(path).ok()?;
    let (iw, ih) = img.dimensions();
    if iw == 0 || ih == 0 {
        return None;
    }

    // Compute exact aspect-preserving target dimensions inside `size_px x size_px`.
    let scale = (size_px as f32 / iw as f32).min(size_px as f32 / ih as f32);
    let tw = ((iw as f32) * scale).round().clamp(1.0, size_px as f32) as u32;
    let th = ((ih as f32) * scale).round().clamp(1.0, size_px as f32) as u32;

    // Premultiply RGB by alpha before Lanczos3 resampling so transparent icon borders never
    // bleed dark fringes, then un-premultiply back to straight RGBA8 for `quad.wgsl` mode=2.
    let mut src = img.to_rgba8();
    for px in src.as_mut().as_chunks_mut::<4>().0 {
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

    let mut fitted = if iw == tw && ih == th {
        src
    } else {
        image::imageops::resize(&src, tw, th, FilterType::Lanczos3)
    };
    for px in fitted.as_mut().as_chunks_mut::<4>().0 {
        let a = px[3];
        if a > 0 && a < 255 {
            let af = f32::from(a) / 255.0;
            px[0] = (f32::from(px[0]) / af).min(255.0).round() as u8;
            px[1] = (f32::from(px[1]) / af).min(255.0).round() as u8;
            px[2] = (f32::from(px[2]) / af).min(255.0).round() as u8;
        }
    }

    let (fw, fh) = fitted.dimensions();
    if fw == size_px && fh == size_px {
        return Some(fitted.into_raw());
    }
    let mut canvas = RgbaImage::new(size_px, size_px);
    let ox = (size_px.saturating_sub(fw)) / 2;
    let oy = (size_px.saturating_sub(fh)) / 2;
    image::imageops::overlay(&mut canvas, &fitted, i64::from(ox), i64::from(oy));
    Some(canvas.into_raw())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_and_rasterizes_installed_svg_or_png_icons_when_present() {
        let mut cache = DesktopIconCache::new();
        // Exercise lookup & negative caching cleanly even in minimal containers
        assert!(cache.resolve("nonexistent-sigv-icon-9999", 48).is_none());
        assert!(cache.resolve("nonexistent-sigv-icon-9999", 48).is_none());

        // On Linux desktop hosts with standard icon themes, verify crisp 48x48 RGBA output
        if let Some(icon) = cache.resolve_any(
            &[
                "preferences-system",
                "firefox",
                "Alacritty",
                "kitty",
                "utilities-terminal",
            ],
            48,
        ) {
            assert_eq!(icon.size, 48);
            assert_eq!(icon.rgba.len(), 48 * 48 * 4);
            // Must contain at least one non-transparent pixel
            assert!(icon.rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0));
        }
    }
}
