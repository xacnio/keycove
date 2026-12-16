//! Site icons: whatever arrives (from the browser or the site) is decoded, shrunk to at most
//! 64 px and stored as a fresh PNG in the login's sealed overview, so no file outside the vault
//! tells which sites it holds. Formats that can carry scripts (SVG) are never accepted.

use crate::theme::{self, px};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use gpui::prelude::*;
use gpui::{AnyElement, Image, ImageFormat, div, img, rgb};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

/// Longest side of a stored icon, in pixels.
const MAX_SIDE: u32 = 64;
/// Larger stored icons are refused; a 64 px PNG is usually a few kilobytes.
const MAX_STORED: usize = 24 * 1024;
/// The most the browser may send, base64.
const MAX_FROM_BROWSER: usize = 96 * 1024;

/// An icon sent by the extension (base64 of the image the browser shows for the page).
pub fn from_browser(icon: &str) -> Option<String> {
    if icon.is_empty() || icon.len() > MAX_FROM_BROWSER {
        return None;
    }
    normalize(&BASE64.decode(icon.trim()).ok()?)
}

/// Decodes an image (PNG, ICO, JPEG, GIF, BMP, WebP), shrinks it and encodes it as base64 PNG.
/// None for anything unreadable, tiny, or blank.
pub fn normalize(bytes: &[u8]) -> Option<String> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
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

/// How an icon sits in its tile.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    /// A see-through logo, inset on the dark tile.
    Inset,
    /// A dark see-through logo (GitHub, Apple, X), inset on a light tile so it shows.
    Light,
    /// A square icon with its own background: it fills the tile.
    Full,
}

impl Look {
    /// The name the extension's popup knows it by.
    pub fn key(self) -> &'static str {
        match self {
            Look::Inset => "",
            Look::Light => "light",
            Look::Full => "full",
        }
    }
}

/// A decoded icon ready to draw.
#[derive(Clone)]
struct Loaded {
    image: Arc<Image>,
    look: Look,
}

thread_local! {
    static LOADED: RefCell<HashMap<u64, Option<Loaded>>> = RefCell::new(HashMap::new());
}

fn load(icon: &str) -> Option<Loaded> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    icon.hash(&mut hasher);
    let key = hasher.finish();
    LOADED.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(loaded) = cache.get(&key) {
            return loaded.clone();
        }
        if cache.len() > 4096 {
            cache.clear();
        }
        let loaded = BASE64.decode(icon).ok().and_then(|bytes| {
            let look = look_of(&bytes)?;
            Some(Loaded {
                image: Arc::new(Image::from_bytes(ImageFormat::Png, bytes)),
                look,
            })
        });
        cache.insert(key, loaded.clone());
        loaded
    })
}

fn look_of(png: &[u8]) -> Option<Look> {
    let pixels = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.to_rgba8();
    let (mut weight, mut luminance, mut clear) = (0f32, 0f32, 0usize);
    for pixel in pixels.pixels() {
        let alpha = f32::from(pixel[3]) / 255.;
        if alpha < 0.5 {
            clear += 1;
        }
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(|channel| f32::from(channel) / 255.);
        luminance += alpha * (0.2126 * r + 0.7152 * g + 0.0722 * b);
        weight += alpha;
    }
    let count = (pixels.width() * pixels.height()) as usize;
    // Square and solid to the corners: an app-style icon with a background of its own.
    let solid = |x: u32, y: u32| pixels.get_pixel(x, y)[3] > 200;
    let (right, bottom) = (pixels.width() - 1, pixels.height() - 1);
    let square = pixels.width() == pixels.height();
    if square && clear * 50 < count && solid(0, 0) && solid(right, 0) && solid(0, bottom) && solid(right, bottom) {
        return Some(Look::Full);
    }
    let see_through = clear * 10 > count;
    Some(if see_through && weight > 0. && luminance / weight < 0.32 { Look::Light } else { Look::Inset })
}

/// How a stored icon is drawn (the extension's popup draws its own tile).
pub fn look(icon: &str) -> Option<Look> {
    load(icon).map(|loaded| loaded.look)
}

/// The icon in a rounded tile of `size`, or None when there is no usable icon.
pub fn tile(icon: &str, size: f32) -> Option<AnyElement> {
    let loaded = load(icon)?;
    let radius = px(size * 0.25);
    if loaded.look == Look::Full {
        return Some(img(loaded.image).size(px(size)).flex_shrink_0().rounded(radius).into_any_element());
    }
    Some(
        div()
            .size(px(size))
            .flex_shrink_0()
            .rounded(radius)
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(if loaded.look == Look::Light { 0xe4e4e7 } else { theme::PRESSED }))
            .child(img(loaded.image).size(px((size * 0.66).round())))
            .into_any_element(),
    )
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
    fn picks_the_tile_for_the_icon() {
        let dark = png(32, 32, |x, _| if x < 16 { [20, 20, 20, 255] } else { [0, 0, 0, 0] });
        assert_eq!(look_of(&dark), Some(Look::Light));
        let bright = png(32, 32, |x, _| if x < 16 { [250, 200, 40, 255] } else { [0, 0, 0, 0] });
        assert_eq!(look_of(&bright), Some(Look::Inset));
        let filled = png(32, 32, |x, _| if x < 16 { [20, 20, 20, 255] } else { [255, 255, 255, 255] });
        assert_eq!(look_of(&filled), Some(Look::Full));
        let round = png(32, 32, |x, y| {
            let (dx, dy) = (x as f32 - 15.5, y as f32 - 15.5);
            if dx * dx + dy * dy < 225. { [30, 30, 30, 255] } else { [0, 0, 0, 0] }
        });
        assert_eq!(look_of(&round), Some(Look::Light));
    }
}
