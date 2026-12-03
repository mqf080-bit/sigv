//! Album cover artwork resolver for MPRIS2 players (Firefox, Elisa, VLC, mpv, Spotify, etc.).
//!
//! Handles percent-encoded `file://` URLs (`Lady%20Gaga`, UTF-8 CJK paths), KDE Elisa's
//! `image://cover/...` URIs, inline `data:image/...;base64,...`, sibling folder cover files,
//! and pure-Rust embedded artwork extraction from FLAC (`PICTURE`), MP3 (`ID3v2 APIC`), and
//! MP4/M4A (`covr`) audio containers.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use image::DynamicImage;
use sigv_render::wallpaper::decode_wallpaper_image;

const MAX_TAG_READ_BYTES: usize = 8 * 1024 * 1024;

/// Decode RFC 3986 percent-encoded bytes (`%20`, UTF-8 `%E4%B8%AD`, etc.) into a UTF-8 string.
pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Convert a `file://`, `file://localhost/`, `image://cover/...`, or absolute path string
/// into a decoded local `PathBuf`.
pub fn parse_local_media_url(url: &str) -> Option<PathBuf> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Strip KDE Elisa's Qt Quick image provider prefix (`image://cover/file:///...` or `image://cover//...`)
    let stripped_qml = trimmed
        .strip_prefix("image://cover/")
        .or_else(|| trimmed.strip_prefix("image://"))
        .unwrap_or(trimmed);

    let raw_path = if let Some(rest) = stripped_qml.strip_prefix("file://localhost/") {
        format!("/{rest}")
    } else if let Some(rest) = stripped_qml.strip_prefix("file://") {
        rest.to_string()
    } else if stripped_qml.starts_with('/') {
        stripped_qml.to_string()
    } else {
        return None;
    };

    // Strip any query/fragment suffixes (`?foo=bar` / `#1`)
    let clean = raw_path
        .split(['?', '#'])
        .next()
        .unwrap_or(&raw_path);
    let decoded = percent_decode(clean);
    if decoded.is_empty() {
        None
    } else {
        Some(PathBuf::from(decoded))
    }
}

/// Decode an inline `data:image/...;base64,<payload>` URI into raw image bytes.
pub fn decode_data_uri(url: &str) -> Option<Vec<u8>> {
    let rest = url.trim().strip_prefix("data:image/")?;
    let (meta, payload) = rest.split_once(',')?;
    if !meta.to_ascii_lowercase().contains(";base64") {
        return None;
    }
    decode_base64(payload)
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Resolve album cover artwork from MPRIS2 `mpris:artUrl` and/or `xesam:url`.
pub fn resolve_local_album_art(
    art_url: Option<&str>,
    track_url: Option<&str>,
) -> Option<DynamicImage> {
    // 1. Inline base64 data URI
    if let Some(u) = art_url
        && let Some(bytes) = decode_data_uri(u)
        && let Ok(img) = image::load_from_memory(&bytes)
    {
        return Some(img);
    }

    // 2. Direct image file from `mpris:artUrl` (percent-decoded, including Elisa `image://cover/...`)
    if let Some(u) = art_url
        && let Some(path) = parse_local_media_url(u)
        && path.is_file()
    {
        if let Ok(img) = decode_wallpaper_image(&path) {
            return Some(img);
        }
        // Elisa sometimes points `image://cover/` directly at the audio track file itself.
        if let Some(bytes) = extract_embedded_audio_cover(&path)
            && let Ok(img) = image::load_from_memory(&bytes)
        {
            return Some(img);
        }
        if let Some(sib) = find_sibling_cover(&path)
            && let Ok(img) = decode_wallpaper_image(&sib)
        {
            return Some(img);
        }
    }

    // 3. Embedded cover art or sibling folder artwork from `xesam:url`
    if let Some(tu) = track_url
        && let Some(audio_path) = parse_local_media_url(tu)
        && audio_path.is_file()
    {
        if let Some(bytes) = extract_embedded_audio_cover(&audio_path)
            && let Ok(img) = image::load_from_memory(&bytes)
        {
            return Some(img);
        }
        if let Some(sib) = find_sibling_cover(&audio_path)
            && let Ok(img) = decode_wallpaper_image(&sib)
        {
            return Some(img);
        }
    }

    None
}

/// Find standard album cover image files (`cover.jpg`, `folder.png`, `front.jpg`, etc.) next to an audio file.
fn find_sibling_cover(audio_path: &Path) -> Option<PathBuf> {
    let dir = audio_path.parent()?;
    let entries = fs::read_dir(dir).ok()?;
    let mut best: Option<(u8, PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if !matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp") {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let rank = match stem.as_str() {
            "cover" => 0,
            "front" => 1,
            "folder" => 2,
            "album" | "albumart" | "albumartsmall" => 3,
            "artwork" | "thumb" => 4,
            _ => continue,
        };
        if best.as_ref().is_none_or(|(r, _)| rank < *r) {
            best = Some((rank, path));
        }
    }
    best.map(|(_, p)| p)
}

/// Pure-Rust embedded cover extractor supporting FLAC (`PICTURE`), MP3 (`ID3v2 APIC`), and MP4/M4A (`covr`).
pub fn extract_embedded_audio_cover(path: &Path) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let mut buf = Vec::new();
    let _ = file
        .by_ref()
        .take(MAX_TAG_READ_BYTES as u64)
        .read_to_end(&mut buf)
        .ok()?;
    extract_cover_from_bytes(&buf)
}

pub fn extract_cover_from_bytes(buf: &[u8]) -> Option<Vec<u8>> {
    if buf.len() < 12 {
        return None;
    }
    if &buf[0..4] == b"fLaC" {
        return extract_flac_picture(buf);
    }
    if &buf[0..3] == b"ID3" {
        return extract_id3v2_apic(buf);
    }
    if &buf[4..8] == b"ftyp" {
        return extract_mp4_covr(buf);
    }
    None
}

fn extract_flac_picture(buf: &[u8]) -> Option<Vec<u8>> {
    let mut pos = 4_usize;
    while pos + 4 <= buf.len() {
        let header = buf[pos];
        let is_last = (header & 0x80) != 0;
        let block_type = header & 0x7f;
        let len = ((buf[pos + 1] as usize) << 16)
            | ((buf[pos + 2] as usize) << 8)
            | (buf[pos + 3] as usize);
        pos += 4;
        if pos + len > buf.len() {
            break;
        }
        if block_type == 6 {
            let block = &buf[pos..pos + len];
            if let Some(img) = parse_flac_picture_block(block) {
                return Some(img);
            }
        }
        pos += len;
        if is_last {
            break;
        }
    }
    None
}

fn read_be_u32(data: &[u8], off: usize) -> Option<usize> {
    let slice: [u8; 4] = data.get(off..off + 4)?.try_into().ok()?;
    Some(u32::from_be_bytes(slice) as usize)
}

fn parse_flac_picture_block(block: &[u8]) -> Option<Vec<u8>> {
    // Picture type (4) + MIME len (4) + MIME + desc len (4) + desc + w/h/depth/colors (16) + data len (4) + data
    let mut pos = 4;
    let mime_len = read_be_u32(block, pos)?;
    pos = pos.checked_add(4)?.checked_add(mime_len)?;
    let desc_len = read_be_u32(block, pos)?;
    pos = pos.checked_add(4)?.checked_add(desc_len)?;
    pos = pos.checked_add(16)?;
    let data_len = read_be_u32(block, pos)?;
    pos = pos.checked_add(4)?;
    let img = block.get(pos..pos.checked_add(data_len)?)?;
    (!img.is_empty()).then(|| img.to_vec())
}

fn syncsafe_u32(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 4 {
        return None;
    }
    Some(
        (((bytes[0] & 0x7f) as usize) << 21)
            | (((bytes[1] & 0x7f) as usize) << 14)
            | (((bytes[2] & 0x7f) as usize) << 7)
            | ((bytes[3] & 0x7f) as usize),
    )
}

fn extract_id3v2_apic(buf: &[u8]) -> Option<Vec<u8>> {
    if buf.len() < 10 || &buf[0..3] != b"ID3" {
        return None;
    }
    let version_major = buf[3];
    if !(3..=4).contains(&version_major) {
        return None;
    }
    let flags = buf[5];
    let tag_size = syncsafe_u32(&buf[6..10])?;
    let tag_end = (10 + tag_size).min(buf.len());
    let mut pos = 10;

    // Skip optional extended header
    if (flags & 0x40) != 0 && pos + 4 <= tag_end {
        let ext_len = if version_major == 4 {
            syncsafe_u32(&buf[pos..pos + 4]).unwrap_or(0)
        } else {
            read_be_u32(buf, pos).unwrap_or(0) + 4
        };
        pos = pos.saturating_add(ext_len);
    }

    while pos + 10 <= tag_end {
        let frame_id = &buf[pos..pos + 4];
        if frame_id == [0, 0, 0, 0] {
            break;
        }
        let frame_size = if version_major == 4 {
            syncsafe_u32(&buf[pos + 4..pos + 8])?
        } else {
            read_be_u32(buf, pos + 4)?
        };
        pos += 10;
        if frame_size == 0 || pos + frame_size > tag_end {
            break;
        }
        if frame_id == b"APIC"
            && let Some(img) = parse_id3_apic_payload(&buf[pos..pos + frame_size])
        {
            return Some(img);
        }
        pos += frame_size;
    }
    None
}

fn parse_id3_apic_payload(payload: &[u8]) -> Option<Vec<u8>> {
    if payload.len() < 4 {
        return None;
    }
    let encoding = payload[0];
    let mut pos = 1;
    // Null-terminated ASCII MIME string
    while pos < payload.len() && payload[pos] != 0 {
        pos += 1;
    }
    pos += 1; // skip null
    if pos >= payload.len() {
        return None;
    }
    pos += 1; // skip picture type byte
    // Null-terminated description (2-byte null for UTF-16 encodings 1 & 2)
    if encoding == 1 || encoding == 2 {
        while pos + 1 < payload.len() {
            if payload[pos] == 0 && payload[pos + 1] == 0 {
                pos += 2;
                break;
            }
            pos += 2;
        }
    } else {
        while pos < payload.len() && payload[pos] != 0 {
            pos += 1;
        }
        pos += 1;
    }
    let img = payload.get(pos..)?;
    (!img.is_empty()).then(|| img.to_vec())
}

fn extract_mp4_covr(buf: &[u8]) -> Option<Vec<u8>> {
    // Locate `covr` atom followed by `data` atom (skipping 8-byte `data` header + 8-byte type/locale)
    let mut pos = 0;
    while pos + 8 <= buf.len() {
        if &buf[pos + 4..pos + 8] == b"covr" {
            let covr_size = read_be_u32(buf, pos)?;
            if covr_size >= 24 && pos + covr_size <= buf.len() {
                let inner = &buf[pos + 8..pos + covr_size];
                if inner.len() >= 16 && &inner[4..8] == b"data" {
                    let data_size = read_be_u32(inner, 0)?;
                    if data_size > 16 && data_size <= inner.len() {
                        return Some(inner[16..data_size].to_vec());
                    }
                }
            }
        }
        pos += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_percent_encoded_and_elisa_cover_urls() {
        assert_eq!(
            parse_local_media_url("file:///home/lain/Music/Lady%20Gaga/Artpop/cover.jpg"),
            Some(PathBuf::from("/home/lain/Music/Lady Gaga/Artpop/cover.jpg"))
        );
        assert_eq!(
            parse_local_media_url("image://cover/file:///home/lain/Music/%E6%AD%8C/01.flac"),
            Some(PathBuf::from("/home/lain/Music/歌/01.flac"))
        );
    }

    #[test]
    fn extracts_flac_picture_and_id3v2_apic_embedded_covers() {
        let fake_png = b"\x89PNG\r\n\x1a\nFAKEIMG";

        // Synthetic FLAC stream with PICTURE block (type 6)
        let mut pic_block = Vec::new();
        pic_block.extend_from_slice(&3_u32.to_be_bytes()); // front cover
        pic_block.extend_from_slice(&9_u32.to_be_bytes());
        pic_block.extend_from_slice(b"image/png");
        pic_block.extend_from_slice(&0_u32.to_be_bytes()); // empty desc
        pic_block.extend_from_slice(&[0_u8; 16]); // w/h/depth/colors
        pic_block.extend_from_slice(&(fake_png.len() as u32).to_be_bytes());
        pic_block.extend_from_slice(fake_png);

        let mut flac = Vec::from(&b"fLaC"[..]);
        let blen = pic_block.len();
        flac.push(0x80 | 6); // last block + PICTURE
        flac.push(((blen >> 16) & 0xff) as u8);
        flac.push(((blen >> 8) & 0xff) as u8);
        flac.push((blen & 0xff) as u8);
        flac.extend_from_slice(&pic_block);
        assert_eq!(extract_cover_from_bytes(&flac).as_deref(), Some(&fake_png[..]));

        // Synthetic ID3v2.3 tag with APIC frame
        let mut apic = vec![0_u8]; // ISO-8859-1
        apic.extend_from_slice(b"image/png\0");
        apic.push(3); // front cover
        apic.push(0); // empty desc
        apic.extend_from_slice(fake_png);

        let frame_total = 10 + apic.len();
        let mut mp3 = Vec::from(&b"ID3"[..]);
        mp3.extend_from_slice(&[3, 0, 0]); // v2.3, no flags
        mp3.extend_from_slice(&[
            ((frame_total >> 21) & 0x7f) as u8,
            ((frame_total >> 14) & 0x7f) as u8,
            ((frame_total >> 7) & 0x7f) as u8,
            (frame_total & 0x7f) as u8,
        ]);
        mp3.extend_from_slice(b"APIC");
        mp3.extend_from_slice(&(apic.len() as u32).to_be_bytes());
        mp3.extend_from_slice(&[0, 0]);
        mp3.extend_from_slice(&apic);
        assert_eq!(extract_cover_from_bytes(&mp3).as_deref(), Some(&fake_png[..]));
    }

    #[test]
    fn decodes_inline_base64_data_uri() {
        let bytes = decode_data_uri("data:image/png;base64,SGVsbG8=").expect("decode b64");
        assert_eq!(bytes, b"Hello");
    }
}
