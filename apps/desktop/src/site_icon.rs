//! Site icons: whatever arrives (from the browser or the site) is decoded, shrunk to at most
//! 64 px and stored as a fresh PNG in the login's sealed overview, so no file outside the vault
//! tells which sites it holds. Formats that can carry scripts (SVG) are never accepted.
//! The checks live in `keycove_drive::site_icon`; this draws the stored icons.

use crate::theme::{self, px};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use gpui::prelude::*;
use gpui::{AnyElement, Image, ImageFormat, div, img};
use crate::theme::rgb;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// Decoding, shrinking, the size limits and how an icon sits in its tile are shared with the
/// phones.
pub use keycove_drive::site_icon::{IconLook as Look, from_browser, normalize};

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
            let look = keycove_drive::site_icon::look(&bytes)?;
            Some(Loaded {
                image: Arc::new(Image::from_bytes(ImageFormat::Png, bytes)),
                look,
            })
        });
        cache.insert(key, loaded.clone());
        loaded
    })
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
