// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Theme colours, backdrops, bundled pictures and hidden kinds for the phones (`keycove_core::look`).
//! Colours come as rounded `0xRRGGBB` (Android, desktop) and unrounded 0–1 channels (iOS).

use crate::cloud_sync::SyncLook;
use keycove_core::look::{self, Rgb, Wallpaper};
use keycove_core::ItemKind;

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct LookColor {
    /// `0xRRGGBB`.
    pub rgb: u32,
    /// Unrounded, 0–1.
    pub red: f64,
    pub green: f64,
    pub blue: f64,
}

impl From<Rgb> for LookColor {
    fn from(color: Rgb) -> Self {
        LookColor { rgb: color.hex(), red: color.r, green: color.g, blue: color.b }
    }
}

/// Accent palette (`keycove_core::look::Palette`).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LookPalette {
    pub accent: LookColor,
    pub accent_end: LookColor,
    pub accent_text: LookColor,
    pub accent_hover: LookColor,
    pub accent_pressed: LookColor,
    /// Base of the clouds, from the top left.
    pub glow: LookColor,
    /// Filled areas (containers).
    pub container: LookColor,
}

/// Accent palette for the dark or light theme; unknown ids use the first accent.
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
    /// Fraction of screen width and height.
    pub x: f64,
    pub y: f64,
    /// Fraction of the screen's longer side.
    pub radius: f64,
    pub color: LookColor,
    /// Opacity at the centre.
    pub strength: f64,
}

/// Clouds of a backdrop for an accent (unknown ids: the default); none for "plain".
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

/// Look options and defaults for the settings.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LookChoices {
    pub accents: Vec<AccentChoice>,
    pub backdrops: Vec<String>,
    /// Bundled picture ids (`backgrounds/<id>.jpg`, see [`look_photo_file`]).
    pub photos: Vec<String>,
    pub default_accent: String,
    pub default_backdrop: String,
    /// Percent.
    pub default_dim: u8,
    /// Max custom picture size in bytes.
    pub max_picture: u64,
    /// Custom picture file name prefix: `background-<ms>.<extension>`.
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

/// Bundled picture file for the theme: `nebula.jpg`, `nebula-light.jpg`.
#[uniffi::export]
pub fn look_photo_file(id: String, light: bool) -> String {
    format!("{}.jpg", look::photo_file(&id, light))
}

/// A parsed wallpaper setting.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LookWallpaper {
    /// `clouds`, `photo` or `custom`.
    pub kind: String,
    /// Backdrop id, photo id, or custom file name.
    pub name: String,
    /// Normalized setting to store (unknown ids replaced).
    pub id: String,
}

/// Parses "violet", "photo:nebula", "custom:background-…jpg". Unknown ids and custom names with a
/// path fall back to the default clouds.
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

/// Whether `name` is a bare file name (no path).
#[uniffi::export]
pub fn is_plain_file_name(name: String) -> bool {
    look::is_plain_file_name(&name)
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct LookVeil {
    /// 0 black, 1 white.
    pub shade: f64,
    /// Opacity at the top and bottom of a vertical gradient.
    pub top: f64,
    pub bottom: f64,
}

/// Veil over a picture dimmed by `dim` percent; `None` at 0. `own`: a custom picture (thicker on
/// the light theme).
#[uniffi::export]
pub fn look_veil(dim: u8, light: bool, own: bool) -> Option<LookVeil> {
    look::veil(dim, light, own).map(|veil| LookVeil { shade: veil.shade, top: veil.top, bottom: veil.bottom })
}

/// Extension for a picture ("png", "jpg", "webp", "bmp", "gif", "heic") from its first bytes (64
/// suffice); `None` if unsupported.
#[uniffi::export]
pub fn picture_extension(head: Vec<u8>) -> Option<String> {
    look::picture_kind(&head).map(|kind| kind.extension().to_owned())
}

/// Look to keep when adopting another device's: unknown ids fall back, a custom background stays
/// without its picture, missing fields keep `current`.
#[uniffi::export]
pub fn accept_remote_look(remote: SyncLook, current: SyncLook, picture_ready: bool) -> SyncLook {
    keycove_sync::look::accept_remote(&remote.into(), &current.into(), picture_ready).into()
}

/// Default hidden kinds when never set: the technical ones.
#[uniffi::export]
pub fn default_hidden_kinds() -> Vec<String> {
    look::default_hidden()
}

/// Settings switch: all technical kinds hidden. `hidden` is `None` when never set.
#[uniffi::export]
pub fn technical_hidden(hidden: Option<Vec<String>>) -> bool {
    look::technical_hidden(hidden.as_deref())
}

/// Whether `kind` is hidden from the category list and add menu. Check per kind: a list may hide
/// only some.
#[uniffi::export]
pub fn kind_hidden(hidden: Option<Vec<String>>, kind: String) -> bool {
    ItemKind::from_key(&kind).is_some_and(|kind| look::kind_hidden(hidden.as_deref(), kind))
}

/// The list after the switch: all technical kinds hidden or shown, other entries kept.
#[uniffi::export]
pub fn set_technical_hidden(hidden: Option<Vec<String>>, hide: bool) -> Vec<String> {
    look::set_technical_hidden(hidden.as_deref(), hide)
}
