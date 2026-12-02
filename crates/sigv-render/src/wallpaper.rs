//! Static zero-GPU `wl_shm` cover-crop wallpaper rasterizer for `Layer::Background`.

use std::path::Path;

use image::imageops::FilterType;
use image::{DynamicImage, ImageReader};

/// Decode an image file by sniffing magic bytes (handles PNGs saved with `.jpg` extensions).
pub fn decode_wallpaper_image(path: &Path) -> Result<DynamicImage, String> {
    ImageReader::open(path)
        .map_err(|e| format!("open {}: {e}", path.display()))?
        .with_guessed_format()
        .map_err(|e| format!("sniff {}: {e}", path.display()))?
        .decode()
        .map_err(|e| format!("decode {}: {e}", path.display()))
}

/// Scale and center-crop an already-decoded `DynamicImage` into packed little-endian
/// `wl_shm::Format::Xrgb8888` (`[B, G, R, 0xFF]`) bytes for exact physical output dimensions.
pub fn rasterize_dynamic_image_xrgb8888(
    img: &DynamicImage,
    dst_w: u32,
    dst_h: u32,
) -> Result<Vec<u8>, String> {
    if dst_w == 0 || dst_h == 0 {
        return Err("target wallpaper dimensions must be non-zero".into());
    }

    let (src_w, src_h) = (img.width().max(1), img.height().max(1));
    // Crop the source aspect ratio BEFORE resizing so we never resize pixels outside the viewport.
    let dst_aspect = f64::from(dst_w) / f64::from(dst_h);
    let src_aspect = f64::from(src_w) / f64::from(src_h);
    let (crop_x, crop_y, crop_w, crop_h) = if src_aspect > dst_aspect {
        let cw = (f64::from(src_h) * dst_aspect).round().clamp(1.0, f64::from(src_w)) as u32;
        ((src_w - cw) / 2, 0, cw, src_h)
    } else {
        let ch = (f64::from(src_w) / dst_aspect).round().clamp(1.0, f64::from(src_h)) as u32;
        (0, (src_h - ch) / 2, src_w, ch)
    };

    let cropped = img.crop_imm(crop_x, crop_y, crop_w, crop_h);
    let rgb = cropped
        .resize_exact(dst_w, dst_h, FilterType::Triangle)
        .to_rgb8();

    let raw = rgb.as_raw();
    let mut out = vec![0_u8; (dst_w as usize) * (dst_h as usize) * 4];
    for (src_px, dst_px) in raw
        .as_chunks::<3>()
        .0
        .iter()
        .zip(out.as_chunks_mut::<4>().0.iter_mut())
    {
        // wl_shm::Format::Xrgb8888 on little-endian CPU: [B, G, R, 0xFF]
        dst_px[0] = src_px[2];
        dst_px[1] = src_px[1];
        dst_px[2] = src_px[0];
        dst_px[3] = 0xFF;
    }
    Ok(out)
}

/// Scale and center-crop an already-decoded `DynamicImage` into packed straight RGBA8 bytes
/// (`[R, G, B, 0xFF]`) for `sigv-lock` GPU wallpaper rendering.
pub fn rasterize_dynamic_image_rgba8(
    img: &DynamicImage,
    dst_w: u32,
    dst_h: u32,
) -> Result<Vec<u8>, String> {
    if dst_w == 0 || dst_h == 0 {
        return Err("target wallpaper dimensions must be non-zero".into());
    }
    let (src_w, src_h) = (img.width().max(1), img.height().max(1));
    let dst_aspect = f64::from(dst_w) / f64::from(dst_h);
    let src_aspect = f64::from(src_w) / f64::from(src_h);
    let (crop_x, crop_y, crop_w, crop_h) = if src_aspect > dst_aspect {
        let cw = (f64::from(src_h) * dst_aspect).round().clamp(1.0, f64::from(src_w)) as u32;
        ((src_w - cw) / 2, 0, cw, src_h)
    } else {
        let ch = (f64::from(src_w) / dst_aspect).round().clamp(1.0, f64::from(src_h)) as u32;
        (0, (src_h - ch) / 2, src_w, ch)
    };
    let cropped = img.crop_imm(crop_x, crop_y, crop_w, crop_h);
    Ok(cropped
        .resize_exact(dst_w, dst_h, FilterType::Triangle)
        .to_rgba8()
        .into_raw())
}

/// Convenience helper decoding from disk and rasterizing directly to `Xrgb8888`.
pub fn render_wallpaper_xrgb8888(path: &Path, dst_w: u32, dst_h: u32) -> Result<Vec<u8>, String> {
    let img = decode_wallpaper_image(path)?;
    rasterize_dynamic_image_xrgb8888(&img, dst_w, dst_h)
}
