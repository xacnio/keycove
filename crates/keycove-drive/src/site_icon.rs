// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Icons are re-encoded as small PNGs inside the sealed overview, so no file outside the vault
//! reveals its sites. SVG (can carry scripts) is never accepted.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use std::io::Cursor;

pub const MAX_SIDE: u32 = 64;
/// A 64 px PNG is usually a few KB.
pub const MAX_STORED: usize = 24 * 1024;
/// Base64.
pub const MAX_FROM_BROWSER: usize = 96 * 1024;

/// Base64 of the image the browser shows for the page.
pub fn from_browser(icon: &str) -> Option<String> {
    if icon.is_empty() || icon.len() > MAX_FROM_BROWSER {
        return None;
    }
    normalize(&BASE64.decode(icon.trim()).ok()?)
}

/// Blocking.
pub fn fetch(url: &str) -> Option<String> {
    crate::favicon::fetch(url, normalize)
}

/// Blocking.
pub fn fetch_app_store(bundle_id: &str) -> Option<String> {
    crate::favicon::app_store(bundle_id, normalize)
}

/// PNG, ICO, JPEG, GIF, BMP or WebP to a shrunk base64 PNG. None if unreadable, tiny or blank.
pub fn normalize(bytes: &[u8]) -> Option<String> {
    let decoded = decode(bytes)?;
    if decoded.width() < 8 || decoded.height() < 8 {
        return None;
    }
    let decoded = if decoded.width() > MAX_SIDE || decoded.height() > MAX_SIDE {
        decoded.resize(MAX_SIDE, MAX_SIDE, image::imageops::FilterType::Lanczos3)
    } else {
        decoded
    };
    let pixels = decoded.to_rgba8();
    // Fully transparent or one flat colour: a placeholder, not a logo.
    let first = *pixels.pixels().next()?;
    if pixels.pixels().all(|pixel| pixel[3] == 0 || *pixel == first) {
        return None;
    }
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(pixels)
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .ok()?;
    (out.len() <= MAX_STORED).then(|| BASE64.encode(out))
}

/// Same on every platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconLook {
    Inset,
    /// Dark logo on transparency: light tile.
    Light,
    /// Square, solid to the corners: fills the tile.
    Full,
}

impl IconLook {
    /// `inset`, `light` or `full`.
    pub fn key(self) -> &'static str {
        match self {
            IconLook::Inset => "inset",
            IconLook::Light => "light",
            IconLook::Full => "full",
        }
    }
}

pub const SOLID_ALPHA: u8 = 240;

/// An animated WebP. Its decoder panics on a damaged frame, and an icon needs only one picture.
pub fn animated_webp(bytes: &[u8]) -> bool {
    const ANIMATION: u8 = 0x02;
    bytes.starts_with(b"RIFF")
        && bytes.get(8..12) == Some(b"WEBP")
        && (bytes.get(12..16) == Some(b"VP8X") && bytes.get(20).is_none_or(|flags| flags & ANIMATION != 0))
}

/// With limits, at its own size.
fn decode(bytes: &[u8]) -> Option<image::DynamicImage> {
    if animated_webp(bytes) {
        return None;
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().ok()
}

/// At native size. Full: square, all corners alpha >= [`SOLID_ALPHA`], < 2 % pixels below half
/// alpha. Light: > 10 % see-through and alpha-weighted luminance < 0.32. Otherwise inset.
pub fn look(image: &[u8]) -> Option<IconLook> {
    let pixels = decode(image)?.to_rgba8();
    let (width, height) = pixels.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let (mut weight, mut luminance, mut clear) = (0f64, 0f64, 0usize);
    for pixel in pixels.pixels() {
        let alpha = f64::from(pixel[3]) / 255.;
        if alpha < 0.5 {
            clear += 1;
        }
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(|channel| f64::from(channel) / 255.);
        luminance += alpha * (0.2126 * r + 0.7152 * g + 0.0722 * b);
        weight += alpha;
    }
    let count = (width * height) as usize;
    let solid = |x: u32, y: u32| pixels.get_pixel(x, y)[3] >= SOLID_ALPHA;
    let (right, bottom) = (width - 1, height - 1);
    if width == height && clear * 50 < count && solid(0, 0) && solid(right, 0) && solid(0, bottom) && solid(right, bottom) {
        return Some(IconLook::Full);
    }
    let see_through = clear * 10 > count;
    Some(if see_through && weight > 0. && luminance / weight < 0.32 { IconLook::Light } else { IconLook::Inset })
}

/// Base64 input.
pub fn look_of_stored(icon: &str) -> Option<IconLook> {
    look(&BASE64.decode(icon.trim()).ok()?)
}

/// PNG at most `side` px on the longer side, never enlarged. `None` if not an image or `side` is 0.
pub fn thumbnail(image: &[u8], side: u32) -> Option<Vec<u8>> {
    if side == 0 {
        return None;
    }
    let decoded = decode(image)?;
    let decoded = if decoded.width() > side || decoded.height() > side {
        decoded.resize(side, side, image::imageops::FilterType::Lanczos3)
    } else {
        decoded
    };
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(decoded.to_rgba8())
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .ok()?;
    Some(out)
}

/// Base64 input.
pub fn thumbnail_of_stored(icon: &str, side: u32) -> Option<Vec<u8>> {
    thumbnail(&BASE64.decode(icon.trim()).ok()?, side)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32, paint: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let image = image::RgbaImage::from_fn(width, height, |x, y| image::Rgba(paint(x, y)));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(image).write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    #[test]
    fn shrinks_and_reencodes() {
        let big = png(180, 180, |x, y| if (x / 20 + y / 20) % 2 == 0 { [255, 0, 0, 255] } else { [0, 0, 255, 255] });
        let stored = from_browser(&BASE64.encode(&big)).unwrap();
        let back = image::load_from_memory(&BASE64.decode(stored).unwrap()).unwrap();
        assert_eq!((back.width(), back.height()), (64, 64));
    }

    #[test]
    fn refuses_junk_blank_and_svg() {
        assert!(normalize(b"<svg xmlns='http://www.w3.org/2000/svg'/>").is_none());
        assert!(normalize(b"not an image").is_none());
        assert!(normalize(&png(32, 32, |_, _| [0, 0, 0, 0])).is_none());
        assert!(normalize(&png(32, 32, |_, _| [200, 200, 200, 255])).is_none());
        assert!(normalize(&png(4, 4, |x, _| [x as u8 * 60, 0, 0, 255])).is_none());
        assert!(from_browser("!!!").is_none());
    }

    #[test]
    fn an_animated_webp_never_reaches_the_decoder() {
        let webp = |flags: u8| {
            let mut bytes = b"RIFF\x16\0\0\0WEBPVP8X\x0a\0\0\0".to_vec();
            bytes.push(flags);
            bytes.extend_from_slice(&[0; 9]);
            bytes
        };
        assert!(animated_webp(&webp(0x02)) && animated_webp(&webp(0x12)));
        assert!(!animated_webp(&webp(0x10)) && !animated_webp(b"RIFF\x16\0\0\0WEBPVP8 ") && !animated_webp(b"\x89PNG"));
        assert_eq!(normalize(&webp(0x02)), None);
    }

    #[test]
    fn one_look_rule() {
        // One corner at 239 alpha is no longer solid.
        assert_eq!(look(&png(16, 16, |_, _| [20, 120, 220, 255])), Some(IconLook::Full));
        assert_eq!(look(&png(16, 16, |x, y| [20, 120, 220, if x == 0 && y == 0 { 239 } else { 255 }])), Some(IconLook::Inset));
        assert_eq!(look(&png(16, 16, |x, y| [20, 120, 220, if x == 0 && y == 0 { 240 } else { 255 }])), Some(IconLook::Full));
        // Dark logo on transparency: light tile. Faint pixels count little (alpha-weighted).
        let ring = |x: u32, y: u32| (4..12).contains(&x) && (4..12).contains(&y);
        assert_eq!(look(&png(16, 16, |x, y| if ring(x, y) { [10, 10, 10, 255] } else { [0, 0, 0, 0] })), Some(IconLook::Light));
        let white_logo = |x: u32, y: u32| if ring(x, y) { [250, 250, 250, 255] } else { [0, 0, 0, 20] };
        assert_eq!(look(&png(16, 16, white_logo)), Some(IconLook::Inset));
        // Not square: never fills.
        assert_eq!(look(&png(16, 12, |_, _| [20, 120, 220, 255])), Some(IconLook::Inset));
        assert_eq!(look(b"nope"), None);
        assert_eq!(look_of_stored(&BASE64.encode(png(8, 8, |_, _| [1, 2, 3, 255]))), Some(IconLook::Full));
        assert_eq!(IconLook::Light.key(), "light");
    }

    #[test]
    fn thumbnails_shrink_but_never_grow() {
        let small = thumbnail(&png(64, 32, |x, _| [x as u8, 0, 0, 255]), 48).unwrap();
        let back = image::load_from_memory(&small).unwrap();
        assert_eq!((back.width(), back.height()), (48, 24));
        let tiny = thumbnail(&png(16, 16, |x, _| [x as u8, 0, 0, 255]), 48).unwrap();
        assert_eq!(image::load_from_memory(&tiny).unwrap().width(), 16);
        assert!(thumbnail(b"junk", 48).is_none());
        assert!(thumbnail(&png(16, 16, |_, _| [0; 4]), 0).is_none());
    }
}
