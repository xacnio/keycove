//! Site icons: whatever arrives (from the browser or the site) is decoded, shrunk to at most
//! 64 px and stored as a fresh PNG in the login's sealed overview, so no file outside the vault
//! tells which sites it holds. Formats that can carry scripts (SVG) are never accepted.
//!
//! Which logins take an icon is `keycove_core::site_icons`.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use std::io::Cursor;

/// Longest side of a stored icon, in pixels.
pub const MAX_SIDE: u32 = 64;
/// Larger stored icons are refused; a 64 px PNG is usually a few kilobytes.
pub const MAX_STORED: usize = 24 * 1024;
/// The most the browser may send, base64.
pub const MAX_FROM_BROWSER: usize = 96 * 1024;

/// An icon sent by the extension (base64 of the image the browser shows for the page).
pub fn from_browser(icon: &str) -> Option<String> {
    if icon.is_empty() || icon.len() > MAX_FROM_BROWSER {
        return None;
    }
    normalize(&BASE64.decode(icon.trim()).ok()?)
}

/// Asks the site `url` is on for its icon (see [`crate::favicon`]) and returns it ready to
/// store. Blocks; run it off the UI thread.
pub fn fetch(url: &str) -> Option<String> {
    crate::favicon::fetch(url, normalize)
}

/// Asks the App Store for the icon of the iOS app `bundle_id` (see [`crate::favicon::app_store`])
/// and returns it ready to store. Blocks; run it off the UI thread.
pub fn fetch_app_store(bundle_id: &str) -> Option<String> {
    crate::favicon::app_store(bundle_id, normalize)
}

/// Decodes an image (PNG, ICO, JPEG, GIF, BMP, WebP), shrinks it and encodes it as base64 PNG.
/// None for anything unreadable, tiny, or blank.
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

/// How a site icon is drawn in its tile, the same on every platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconLook {
    /// Inset on the dark tile (the usual).
    Inset,
    /// A dark logo on a see-through background: on a light tile.
    Light,
    /// Square and solid to its corners (an app-style icon with its own background): fills the tile.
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

/// A corner pixel at least this opaque counts as solid.
pub const SOLID_ALPHA: u8 = 240;

/// Reads a small image (a stored icon) with limits, at its own size.
fn decode(bytes: &[u8]) -> Option<image::DynamicImage> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().ok()
}

/// How the icon is drawn, decided on the image at its own size (no rescaling): square, solid at
/// all four corners (alpha >= [`SOLID_ALPHA`]) and almost nothing see-through (under 2 % of the
/// pixels below half alpha) fills the tile; mostly see-through (over 10 %) and dark (alpha-weighted
/// luminance of the straight colours under 0.32) goes on a light tile; anything else is inset.
/// `None` for something that isn't an image.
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

/// [`look`] of a stored icon (base64, as the overview keeps it).
pub fn look_of_stored(icon: &str) -> Option<IconLook> {
    look(&BASE64.decode(icon.trim()).ok()?)
}

/// The image as a PNG no larger than `side` px on its longer side (never enlarged), for a watch.
/// `None` for something that isn't an image or a side of 0.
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

/// [`thumbnail`] of a stored icon (base64, as the overview keeps it).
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
    fn one_look_rule() {
        // Solid square: fills. One corner only 239 opaque: not solid any more.
        assert_eq!(look(&png(16, 16, |_, _| [20, 120, 220, 255])), Some(IconLook::Full));
        assert_eq!(look(&png(16, 16, |x, y| [20, 120, 220, if x == 0 && y == 0 { 239 } else { 255 }])), Some(IconLook::Inset));
        assert_eq!(look(&png(16, 16, |x, y| [20, 120, 220, if x == 0 && y == 0 { 240 } else { 255 }])), Some(IconLook::Full));
        // A dark logo on clear: light tile. Faint dark pixels don't count for much (alpha-weighted).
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
