//! Static zero-GPU `wl_shm` cover-crop wallpaper rasterizer for `Layer::Background`.

use std::path::Path;

use image::imageops::FilterType;
use image::{DynamicImage, ImageReader, RgbImage};

/// Decode an image file by sniffing magic bytes (handles PNGs saved with `.jpg` extensions).
pub fn decode_wallpaper_image(path: &Path) -> Result<DynamicImage, String> {
    ImageReader::open(path)
        .map_err(|e| format!("open {}: {e}", path.display()))?
        .with_guessed_format()
        .map_err(|e| format!("sniff {}: {e}", path.display()))?
        .decode()
        .map_err(|e| format!("decode {}: {e}", path.display()))
}

/// Center-crop to the destination aspect ratio, then resize to exact destination dimensions.
fn cover_crop_resize(img: &DynamicImage, dst_w: u32, dst_h: u32) -> Result<DynamicImage, String> {
    if dst_w == 0 || dst_h == 0 {
        return Err("target wallpaper dimensions must be non-zero".into());
    }

    let (src_w, src_h) = (img.width().max(1), img.height().max(1));
    // Crop the source aspect ratio BEFORE resizing so we never resize pixels outside the viewport.
    let dst_aspect = f64::from(dst_w) / f64::from(dst_h);
    let src_aspect = f64::from(src_w) / f64::from(src_h);
    let (crop_x, crop_y, crop_w, crop_h) = if src_aspect > dst_aspect {
        let cw = (f64::from(src_h) * dst_aspect)
            .round()
            .clamp(1.0, f64::from(src_w)) as u32;
        ((src_w - cw) / 2, 0, cw, src_h)
    } else {
        let ch = (f64::from(src_w) / dst_aspect)
            .round()
            .clamp(1.0, f64::from(src_h)) as u32;
        (0, (src_h - ch) / 2, src_w, ch)
    };

    let cropped = img.crop_imm(crop_x, crop_y, crop_w, crop_h);
    Ok(cropped.resize_exact(dst_w, dst_h, FilterType::Triangle))
}

fn rgb8_to_xrgb8888(rgb: &RgbImage) -> Vec<u8> {
    let raw = rgb.as_raw();
    let mut out = vec![0_u8; raw.len() / 3 * 4];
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
    out
}

/// Scale and center-crop an already-decoded `DynamicImage` into packed little-endian
/// `wl_shm::Format::Xrgb8888` (`[B, G, R, 0xFF]`) bytes for exact physical output dimensions.
pub fn rasterize_dynamic_image_xrgb8888(
    img: &DynamicImage,
    dst_w: u32,
    dst_h: u32,
) -> Result<Vec<u8>, String> {
    let resized = cover_crop_resize(img, dst_w, dst_h)?;
    Ok(rgb8_to_xrgb8888(&resized.to_rgb8()))
}

/// Rasterize a deliberately soft copy of the wallpaper for Niri's overview backdrop.
///
/// The blur is done at 1/4 resolution, then upscaled to the output size. That keeps the
/// CPU cost low even for 4K wallpapers while still producing a smooth, stable backdrop
/// behind the sharp workspaces.
pub fn rasterize_dynamic_image_blurred_xrgb8888(
    img: &DynamicImage,
    dst_w: u32,
    dst_h: u32,
    sigma: f32,
) -> Result<Vec<u8>, String> {
    if dst_w == 0 || dst_h == 0 {
        return Err("target wallpaper dimensions must be non-zero".into());
    }

    let small_w = (dst_w / 4).max(1);
    let small_h = (dst_h / 4).max(1);
    let sigma = sigma.clamp(0.0, 64.0);
    let small_sigma = (sigma / 4.0).max(0.1);

    let small = cover_crop_resize(img, small_w, small_h)?;
    let blurred = small.blur(small_sigma);
    let resized = blurred.resize_exact(dst_w, dst_h, FilterType::Triangle);
    Ok(rgb8_to_xrgb8888(&resized.to_rgb8()))
}

/// Scale and center-crop an already-decoded `DynamicImage` into packed straight RGBA8 bytes
/// (`[R, G, B, 0xFF]`) for `sigv-lock` GPU wallpaper rendering.
pub fn rasterize_dynamic_image_rgba8(
    img: &DynamicImage,
    dst_w: u32,
    dst_h: u32,
) -> Result<Vec<u8>, String> {
    let resized = cover_crop_resize(img, dst_w, dst_h)?;
    Ok(resized.to_rgba8().into_raw())
}

/// Convenience helper decoding from disk and rasterizing directly to `Xrgb8888`.
pub fn render_wallpaper_xrgb8888(path: &Path, dst_w: u32, dst_h: u32) -> Result<Vec<u8>, String> {
    let img = decode_wallpaper_image(path)?;
    rasterize_dynamic_image_xrgb8888(&img, dst_w, dst_h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    fn checkerboard() -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(96, 64, |x, y| {
            if (x / 8 + y / 8) % 2 == 0 {
                Rgb([240, 20, 20])
            } else {
                Rgb([20, 20, 240])
            }
        }))
    }

    #[test]
    fn blurred_backdrop_keeps_exact_xrgb_size_and_is_soft() {
        let img = checkerboard();
        let sharp = rasterize_dynamic_image_xrgb8888(&img, 48, 32).expect("sharp");
        let blurred = rasterize_dynamic_image_blurred_xrgb8888(&img, 48, 32, 18.0).expect("blur");
        assert_eq!(sharp.len(), 48 * 32 * 4);
        assert_eq!(blurred.len(), sharp.len());
        assert_ne!(sharp, blurred, "blur must change the checkerboard");
        assert_eq!(
            blurred.as_chunks::<4>().0.iter().map(|p| p[3]).max(),
            Some(255)
        );
    }
}
