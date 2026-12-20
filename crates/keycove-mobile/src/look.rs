//! The look's maths for the phones (`keycove_core::look`): the accent's colours, the colour
//! clouds, the pictures that come with Keycove, the veil over a picture, what kind of picture a
//! file is, which item kinds are hidden, and taking another device's look.
//!
//! Colours come as `0xRRGGBB` (rounded as Android and the desktop showed them) and as unrounded
//! channels from 0 to 1 (as the iPhone drew them), so each phone keeps the exact colours it had.

use crate::cloud_sync::SyncLook;
use keycove_core::look::{self, Rgb, Wallpaper};
use keycove_core::ItemKind;

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct LookColor {
    /// `0xRRGGBB`.
    pub rgb: u32,
    /// The same, unrounded, 0 – 1.
    pub red: f64,
    pub green: f64,
    pub blue: f64,
}

impl From<Rgb> for LookColor {
    fn from(color: Rgb) -> Self {
        LookColor { rgb: color.hex(), red: color.r, green: color.g, blue: color.b }
    }
}

/// The accent and the colours made from it (see `keycove_core::look::Palette`).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LookPalette {
    pub accent: LookColor,
    /// Where the accent's gradient ends.
    pub accent_end: LookColor,
    /// Text and small icons in the accent.
    pub accent_text: LookColor,
    pub accent_hover: LookColor,
    pub accent_pressed: LookColor,
    /// The base of the clouds, from the top left.
    pub glow: LookColor,
    /// Filled areas (containers).
    pub container: LookColor,
}

/// The colours of an accent (an unknown id: the first accent's) on the dark or the light theme.
#[uniffi::export]
pub fn look_palette(accent_id: String, light: bool) -> LookPalette {
    let palette = look::palette(&accent_id, light);
    LookPalette {
        accent: palette.accent.into(),
        accent_end: palette.accent_end.into(),
        accent_text: palette.accent_text.into(),
        accent_hover: palette.accent_hover.into(),
        accent_pressed: palette.accent_pressed.into(),
        glow: palette.glow.into(),
        container: palette.container.into(),
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LookCloud {
    /// Centre as a fraction of the screen's width and height.
    pub x: f64,
    pub y: f64,
    /// Radius as a fraction of the screen's longer side.
    pub radius: f64,
    pub color: LookColor,
    /// Opacity at the centre.
    pub strength: f64,
}

/// The clouds of a backdrop ("violet", "aurora", …; an unknown one: the default's) for an accent;
/// none for "plain".
#[uniffi::export]
pub fn look_clouds(backdrop: String, accent_id: String) -> Vec<LookCloud> {
    look::clouds(&backdrop, &accent_id)
        .into_iter()
        .map(|cloud| LookCloud {
            x: cloud.x,
            y: cloud.y,
            radius: cloud.radius / look::CLOUD_WIDTH,
            color: cloud.color.into(),
            strength: cloud.strength,
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AccentChoice {
    pub id: String,
    pub color: LookColor,
}

/// The look's choices and defaults, as the settings show them.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LookChoices {
    pub accents: Vec<AccentChoice>,
    /// The colour clouds' ids.
    pub backdrops: Vec<String>,
    /// The pictures that come with Keycove, by id (`backgrounds/<id>.jpg`, see [`look_photo_file`]).
    pub photos: Vec<String>,
    pub default_accent: String,
    pub default_backdrop: String,
    /// The picture veil a fresh install starts with, in percent.
    pub default_dim: u8,
    /// The largest picture of one's own, in bytes.
    pub max_picture: u64,
    /// The prefix of one's own pictures' file names: `background-<ms>.<extension>`.
    pub custom_prefix: String,
}

#[uniffi::export]
pub fn look_choices() -> LookChoices {
    LookChoices {
        accents: look::ACCENTS
            .iter()
            .map(|(id, rgb)| AccentChoice { id: (*id).to_owned(), color: Rgb::from_hex(*rgb).into() })
            .collect(),
        backdrops: look::BACKDROPS.iter().map(|id| (*id).to_owned()).collect(),
        photos: look::PHOTOS.iter().map(|(id, _)| (*id).to_owned()).collect(),
        default_accent: look::DEFAULT_ACCENT.to_owned(),
        default_backdrop: look::DEFAULT_BACKDROP.to_owned(),
        default_dim: look::DEFAULT_DIM,
        max_picture: look::MAX_PICTURE,
        custom_prefix: look::CUSTOM_PICTURE_PREFIX.to_owned(),
    }
}

/// The file of a picture that comes with Keycove for the theme: `nebula.jpg`, `nebula-light.jpg`.
#[uniffi::export]
pub fn look_photo_file(id: String, light: bool) -> String {
    format!("{}.jpg", look::photo_file(&id, light))
}

/// A wallpaper setting, read as every app reads it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LookWallpaper {
    /// `clouds`, `photo` or `custom`.
    pub kind: String,
    /// The backdrop's id, the photo's id, or the custom picture's file name.
    pub name: String,
    /// The setting as it should be kept (unknown ids already replaced).
    pub id: String,
}

/// Reads a wallpaper setting ("violet", "photo:nebula", "custom:background-…jpg"): an unknown
/// photo or backdrop, or a custom name with a path in it, is the default clouds.
#[uniffi::export]
pub fn look_wallpaper(id: String) -> LookWallpaper {
    let wallpaper = look::parse_wallpaper(&id);
    let (kind, name) = match &wallpaper {
        Wallpaper::Clouds(id) => ("clouds", (*id).to_owned()),
        Wallpaper::Photo(id) => ("photo", (*id).to_owned()),
        Wallpaper::Custom(name) => ("custom", name.clone()),
    };
    LookWallpaper { kind: kind.to_owned(), name, id: wallpaper.id() }
}

/// Whether `name` is a file name with no folder in it (a picture's name from a setting).
#[uniffi::export]
pub fn is_plain_file_name(name: String) -> bool {
    look::is_plain_file_name(&name)
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct LookVeil {
    /// 0 black, 1 white.
    pub shade: f64,
    /// Opacity at the top and the bottom of a vertical gradient.
    pub top: f64,
    pub bottom: f64,
}

/// The veil over a background picture dimmed by `dim` percent; `None` at 0 (draw none). `own`:
/// the person's own picture (thicker on the light theme).
#[uniffi::export]
pub fn look_veil(dim: u8, light: bool, own: bool) -> Option<LookVeil> {
    look::veil(dim, light, own).map(|veil| LookVeil { shade: veil.shade, top: veil.top, bottom: veil.bottom })
}

/// The extension to keep a picture under ("png", "jpg", "webp", "bmp", "gif", "heic") by its first
/// bytes (64 are plenty), or `None` when it is no picture Keycove takes.
#[uniffi::export]
pub fn picture_extension(head: Vec<u8>) -> Option<String> {
    look::picture_kind(&head).map(|kind| kind.extension().to_owned())
}

/// The look to keep when taking over another device's (`LookHost::adopt`): unknown ids fall back
/// like the settings read them, a custom background stays without its picture, missing fields
/// keep this device's (`current`).
#[uniffi::export]
pub fn accept_remote_look(remote: SyncLook, current: SyncLook, picture_ready: bool) -> SyncLook {
    keycove_sync::look::accept_remote(&remote.into(), &current.into(), picture_ready).into()
}

// ---- Hidden kinds ----

/// The kinds hidden when the list was never set (`hidden` is `None`): the technical ones.
#[uniffi::export]
pub fn default_hidden_kinds() -> Vec<String> {
    look::default_hidden()
}

/// The settings switch: whether the technical kinds are hidden (every one of them is). `hidden`:
/// the synced list, `None` when never set.
#[uniffi::export]
pub fn technical_hidden(hidden: Option<Vec<String>>) -> bool {
    look::technical_hidden(hidden.as_deref())
}

/// Whether the kind `kind` (`server`, `ssh_key`, …) is left out of the category list and the add
/// menu. Filter per kind with this: a list may hide only some.
#[uniffi::export]
pub fn kind_hidden(hidden: Option<Vec<String>>, kind: String) -> bool {
    ItemKind::from_key(&kind).is_some_and(|kind| look::kind_hidden(hidden.as_deref(), kind))
}

/// The list to keep after the switch: the technical kinds all hidden or all shown, every other
/// entry kept as it was.
#[uniffi::export]
pub fn set_technical_hidden(hidden: Option<Vec<String>>, hide: bool) -> Vec<String> {
    look::set_technical_hidden(hidden.as_deref(), hide)
}
