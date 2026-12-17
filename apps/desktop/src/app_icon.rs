//! The app's icon, which the person can switch in the settings. It shows on the window (and so the
//! taskbar while Keycove runs), in the tray and in the app; keycove.exe's own icon, which Explorer
//! and pinned shortcuts show, stays the default.

use gpui::{Image, ImageFormat};
use keycove_i18n::t;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};

pub struct AppIcon {
    /// The id kept in the settings, and the drawing's name in `design/app-icons`.
    pub id: &'static str,
    /// The .ico resource embedded by build.rs.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub resource: u16,
    /// A 128 px picture for the app itself.
    pub picture: &'static [u8],
}

static ALL: &[AppIcon] = include!(concat!(env!("OUT_DIR"), "/app_icons.rs"));

/// The one a fresh install has.
pub const DEFAULT: &str = "violet";

/// How they are offered: the default, the same drawing in the other accents, then the other designs.
const ORDER: [&str; 15] = [
    "violet", "blue", "cyan", "green", "amber", "orange", "pink", "red", "aurora", "night", "fold", "channel", "cove",
    "harbour", "mono",
];

pub fn all() -> impl Iterator<Item = &'static AppIcon> {
    ORDER.iter().filter_map(|id| find(id))
}

fn find(id: &str) -> Option<&'static AppIcon> {
    ALL.iter().find(|icon| icon.id == id)
}

/// The icon with this id; an unknown one is the default.
pub fn by_id(id: &str) -> &'static AppIcon {
    find(id).or_else(|| find(DEFAULT)).unwrap_or(&ALL[0])
}

static CURRENT: RwLock<&str> = RwLock::new(DEFAULT);

pub fn set(id: &str) {
    *CURRENT.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = by_id(id).id;
}

pub fn current() -> &'static AppIcon {
    by_id(&CURRENT.read().unwrap_or_else(|poisoned| poisoned.into_inner()))
}

/// The picture of an icon, decoded once.
pub fn picture(icon: &AppIcon) -> Arc<Image> {
    static PICTURES: OnceLock<HashMap<&'static str, Arc<Image>>> = OnceLock::new();
    PICTURES
        .get_or_init(|| {
            ALL.iter()
                .map(|icon| (icon.id, Arc::new(Image::from_bytes(ImageFormat::Png, icon.picture.to_vec()))))
                .collect()
        })
        .get(icon.id)
        .cloned()
        .expect("every icon has a picture")
}

pub fn label(id: &str) -> &'static str {
    match id {
        "violet" => t("Violet"),
        "blue" => t("Blue"),
        "cyan" => t("Cyan"),
        "green" => t("Green"),
        "amber" => t("Amber"),
        "orange" => t("Orange"),
        "pink" => t("Pink"),
        "red" => t("Red"),
        "aurora" => t("Aurora"),
        "night" => t("Night"),
        "fold" => t("Fold"),
        "channel" => t("Channel"),
        "cove" => t("Cove"),
        "harbour" => t("Harbour"),
        "mono" => t("Black and white"),
        _ => "Keycove",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_offered_icon_is_drawn_and_every_drawing_offered() {
        assert_eq!(all().count(), ALL.len());
        assert_eq!(all().next().unwrap().id, DEFAULT);
        assert_eq!(by_id("no-such-icon").id, DEFAULT);
    }
}
