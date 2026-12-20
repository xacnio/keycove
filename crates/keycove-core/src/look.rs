//! The look's maths, the same on every platform: the accents and the colours made from them, the
//! colour clouds behind the screens, the pictures that come with Keycove, the veil over a picture,
//! what kind of picture a file is, and which item kinds are hidden from the lists.
//!
//! Each app used to keep its own copy of these tables and sums (the desktop's `theme.rs`,
//! Android's `Look.kt`, iOS's `Look.swift`); they agreed, and this is that one copy. The colours
//! are worked out in `f64` the way the iPhone did (it draws them unrounded); [`Rgb::hex`] rounds
//! them to 8 bits a channel as the desktop and Android did, which gives the same `0xRRGGBB` each
//! of them showed for every accent (pinned in the tests).
//!
//! What stays with each app: how the clouds are drawn (the desktop paints blurred discs, a touch
//! softer on the light theme; the phones radial gradients) and the light theme's fixed palette.

use crate::ItemKind;

/// The accents to choose from: (settings id, colour), in the order the settings show them.
pub const ACCENTS: [(&str, u32); 8] = [
    ("indigo", 0x7262ff),
    ("blue", 0x3b82f6),
    ("cyan", 0x06b6d4),
    ("green", 0x22c55e),
    ("amber", 0xf59e0b),
    ("orange", 0xf97316),
    ("pink", 0xec4899),
    ("red", 0xef4444),
];

/// The accent a fresh install starts with (also what an unknown id shows as).
pub const DEFAULT_ACCENT: &str = "indigo";

/// The colour clouds' ids, in the order the settings show them. The first is the default.
pub const BACKDROPS: [&str; 6] = ["violet", "aurora", "ocean", "sunset", "forest", "plain"];

/// The background a fresh install starts with.
pub const DEFAULT_BACKDROP: &str = "violet";

/// The pictures that come with Keycove: (settings id and file name without `.jpg`, label). Each
/// has a light version, `<id>-light.jpg`, for the light theme ([`photo_file`]).
pub const PHOTOS: [(&str, &str); 4] = [("nebula", "Nebula"), ("ocean", "Deep sea"), ("dusk", "Dusk"), ("aurora", "Northern lights")];

/// The veil a picture always had before its strength could be set, in percent.
pub const DEFAULT_DIM: u8 = 50;

/// The largest picture of one's own Keycove takes (the same as a synced one may be).
pub const MAX_PICTURE: u64 = 25 * 1024 * 1024;

/// The prefix of the person's own pictures' file names (`background-<ms>.<extension>`).
pub const CUSTOM_PICTURE_PREFIX: &str = "background-";

/// An accent id this build knows: `id` itself, or the first accent for an unknown one (from a
/// newer app, or damaged), as the desktop always did.
pub fn known_accent(id: &str) -> &'static str {
    ACCENTS.iter().find(|(known, _)| *known == id).map_or(ACCENTS[0].0, |(known, _)| known)
}

/// The accent's colour, `0xRRGGBB`; the first accent's for an unknown id.
pub fn accent_rgb(id: &str) -> u32 {
    ACCENTS.iter().find(|(known, _)| *known == id).map_or(ACCENTS[0].1, |(_, color)| *color)
}

/// A backdrop id this build knows: `id` itself, or the default for an unknown one.
pub fn known_backdrop(id: &str) -> &'static str {
    BACKDROPS.iter().find(|known| **known == id).copied().unwrap_or(DEFAULT_BACKDROP)
}

/// A colour with channels from 0 to 1, unrounded.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgb {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

impl Rgb {
    pub fn from_hex(rgb: u32) -> Rgb {
        let channel = |shift: u32| f64::from((rgb >> shift) & 0xff) / 255.;
        Rgb { r: channel(16), g: channel(8), b: channel(0) }
    }

    /// `0xRRGGBB`, each channel rounded to 8 bits.
    pub fn hex(self) -> u32 {
        let channel = |value: f64| (value.clamp(0., 1.) * 255.).round() as u32;
        channel(self.r) << 16 | channel(self.g) << 8 | channel(self.b)
    }
}

/// Hue (degrees, 0–360), saturation and lightness (0–1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsl {
    pub h: f64,
    pub s: f64,
    pub l: f64,
}

impl Hsl {
    pub fn of(color: Rgb) -> Hsl {
        let Rgb { r, g, b } = color;
        let high = r.max(g).max(b);
        let low = r.min(g).min(b);
        let l = (high + low) / 2.;
        let delta = high - low;
        if delta == 0. {
            return Hsl { h: 0., s: 0., l };
        }
        let s = delta / (1. - (2. * l - 1.).abs());
        let mut h = if high == r {
            60. * ((g - b) / delta % 6.)
        } else if high == g {
            60. * ((b - r) / delta + 2.)
        } else {
            60. * ((r - g) / delta + 4.)
        };
        if h < 0. {
            h += 360.;
        }
        Hsl { h, s, l }
    }

    pub fn rgb(self) -> Rgb {
        let Hsl { h, s, l } = self;
        let c = (1. - (2. * l - 1.).abs()) * s;
        let x = c * (1. - ((h / 60.) % 2. - 1.).abs());
        let m = l - c / 2.;
        let (r, g, b) = match h {
            h if h < 60. => (c, x, 0.),
            h if h < 120. => (x, c, 0.),
            h if h < 180. => (0., c, x),
            h if h < 240. => (0., x, c),
            h if h < 300. => (x, 0., c),
            _ => (c, 0., x),
        };
        Rgb { r: r + m, g: g + m, b: b + m }
    }
}

/// A colour moved round the wheel by `hue` turns (0.07 = about 25°), its saturation by
/// `saturation` and its lightness to `lightness(l)`, kept within range: the desktop's `shifted`.
pub fn shift(color: u32, hue: f64, saturation: f64, lightness: impl Fn(f64) -> f64) -> Rgb {
    let mut hsl = Hsl::of(Rgb::from_hex(color));
    hsl.h = (hsl.h + hue * 360.).rem_euclid(360.);
    hsl.s = (hsl.s + saturation).clamp(0., 1.);
    hsl.l = lightness(hsl.l).clamp(0., 1.);
    hsl.rgb()
}

/// The accent and the colours made from it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub accent: Rgb,
    /// Where the accent's gradient ends: a little further round the wheel.
    pub accent_end: Rgb,
    /// Text and small icons in the accent: light enough to read on the dark theme, dark enough
    /// on the light one.
    pub accent_text: Rgb,
    /// Under the pointer, and pressed (the desktop's buttons).
    pub accent_hover: Rgb,
    pub accent_pressed: Rgb,
    /// The base of the clouds, from the top left: the accent greyed and dark (pale on the light
    /// theme). The desktop's window tint behind the clouds.
    pub glow: Rgb,
    /// A deeper (on the light theme paler) accent for filled areas.
    pub container: Rgb,
}

/// The colours of the accent `accent_id` (the first accent for an unknown one) on the dark or the
/// light theme.
pub fn palette(accent_id: &str, light: bool) -> Palette {
    let base = accent_rgb(accent_id);
    let shifted = |hue: f64, saturation: f64, lightness: &dyn Fn(f64) -> f64| shift(base, hue, saturation, lightness);
    Palette {
        accent: Rgb::from_hex(base),
        accent_end: shifted(0.07, 0., &|l| l),
        accent_text: if light { shifted(0., 0.05, &|l| l.min(0.42)) } else { shifted(0., 0., &|l| l.max(0.8)) },
        accent_hover: shifted(0., 0., &|l| l + 0.05),
        accent_pressed: shifted(0., 0., &|l| l - 0.06),
        glow: if light { shifted(0., -0.12, &|_| 0.89) } else { shifted(0., -0.4, &|_| 0.12) },
        container: if light { shifted(0., -0.15, &|_| 0.9) } else { shifted(0., -0.25, &|_| 0.2) },
    }
}

/// One cloud of colour behind the screens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cloud {
    /// Centre as a fraction of the window's width and height.
    pub x: f64,
    pub y: f64,
    /// Radius in pixels over a window 1100 pixels wide (the desktop's); the phones divide by
    /// [`CLOUD_WIDTH`] for a fraction of the longer side.
    pub radius: f64,
    pub color: Rgb,
    /// Opacity at the centre.
    pub strength: f64,
}

/// The window width the clouds' radii are measured against.
pub const CLOUD_WIDTH: f64 = 1100.;

/// The clouds of the backdrop `backdrop` (an unknown id: the default's) for the accent
/// `accent_id`. None for "plain". Their colours are the same on both themes.
pub fn clouds(backdrop: &str, accent_id: &str) -> Vec<Cloud> {
    let base = accent_rgb(accent_id);
    let accent = Rgb::from_hex(base);
    let end = shift(base, 0.07, 0., |l| l);
    let hex = Rgb::from_hex;
    let cloud = |x: f64, y: f64, radius: f64, color: Rgb, strength: f64| Cloud { x, y, radius, color, strength };
    match known_backdrop(backdrop) {
        // The accent and its violet end only, as the app icon has them.
        "violet" => vec![
            cloud(0.2, 0.0, 540., accent, 0.40),
            cloud(0.85, 0.12, 460., end, 0.30),
            cloud(0.95, 1.0, 520., shift(base, 0.04, 0., |l| l * 0.8), 0.16),
            cloud(0.0, 0.92, 420., shift(base, -0.06, 0., |l| l * 0.85), 0.20),
        ],
        // The accent's own colours.
        "aurora" => vec![
            cloud(0.22, 0.0, 520., accent, 0.42),
            cloud(0.72, 0.28, 420., end, 0.22),
            cloud(0.98, 1.0, 560., hex(0x22c6e8), 0.18),
            cloud(0.0, 0.9, 420., shift(base, -0.08, 0., |l| l), 0.22),
        ],
        "ocean" => vec![
            cloud(0.2, 0.0, 520., hex(0x2563eb), 0.40),
            cloud(0.75, 0.3, 440., hex(0x06b6d4), 0.24),
            cloud(0.98, 1.0, 560., hex(0x14b8a6), 0.22),
            cloud(0.0, 0.9, 420., hex(0x3b82f6), 0.22),
        ],
        "sunset" => vec![
            cloud(0.2, 0.0, 520., hex(0xf97316), 0.30),
            cloud(0.75, 0.25, 440., hex(0xec4899), 0.28),
            cloud(0.98, 1.0, 560., hex(0xa855f7), 0.26),
            cloud(0.0, 0.9, 420., hex(0xf43f5e), 0.18),
        ],
        "forest" => vec![
            cloud(0.2, 0.0, 520., hex(0x10b981), 0.32),
            cloud(0.75, 0.3, 440., hex(0x84cc16), 0.16),
            cloud(0.98, 1.0, 560., hex(0x0ea5e9), 0.20),
            cloud(0.0, 0.9, 420., hex(0x22c55e), 0.18),
        ],
        _ => Vec::new(),
    }
}

/// The file name (without `.jpg`) of one of [`PHOTOS`] for the theme: the light theme has its own
/// version of each, as a white veil over a dark picture only turns it grey.
pub fn photo_file(id: &str, light: bool) -> String {
    if light { format!("{id}-light") } else { id.to_owned() }
}

/// What lies behind the screens, as the settings keep it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wallpaper {
    /// One of [`BACKDROPS`].
    Clouds(&'static str),
    /// One of [`PHOTOS`], by id.
    Photo(&'static str),
    /// A picture the person chose, by its file name in the profile's backgrounds folder.
    Custom(String),
}

impl Wallpaper {
    /// "violet", "photo:nebula", "custom:background-…jpg": as the settings keep it.
    pub fn id(&self) -> String {
        match self {
            Wallpaper::Clouds(id) => (*id).to_owned(),
            Wallpaper::Photo(id) => format!("photo:{id}"),
            Wallpaper::Custom(name) => format!("custom:{name}"),
        }
    }
}

/// Reads a wallpaper setting. A photo this build doesn't have, a custom name with a path in it,
/// and any unknown id become the default clouds.
pub fn parse_wallpaper(id: &str) -> Wallpaper {
    if let Some(name) = id.strip_prefix("photo:")
        && let Some((known, _)) = PHOTOS.iter().find(|(known, _)| *known == name)
    {
        return Wallpaper::Photo(known);
    }
    if let Some(name) = id.strip_prefix("custom:").filter(|name| is_plain_file_name(name)) {
        return Wallpaper::Custom(name.to_owned());
    }
    Wallpaper::Clouds(known_backdrop(id))
}

/// A file name with no folder in it, so a setting (or a synced look) can never point outside
/// the backgrounds folder.
pub fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\', ':']) && name != "." && name != ".."
}

/// The veil over a background picture, so text reads over it: a vertical gradient of black (dark
/// theme) or white (light theme), a little thicker at the bottom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Veil {
    /// 0 black, 1 white.
    pub shade: f64,
    /// Opacity at the top and the bottom.
    pub top: f64,
    pub bottom: f64,
}

/// The veil for a picture dimmed by `dim` percent; none at 0. On the light theme it is white:
/// Keycove's own pictures have light versions and need little of it, but one of the person's own
/// (`own`) may be dark, so it starts thicker (dark text needs a light ground).
pub fn veil(dim: u8, light: bool, own: bool) -> Option<Veil> {
    if dim == 0 {
        return None;
    }
    let dim = f64::from(dim.min(100)) / 100.;
    Some(if light && own {
        Veil { shade: 1., top: 0.45 + dim * 0.48, bottom: (0.5 + dim * 0.48).min(0.97) }
    } else if light {
        Veil { shade: 1., top: dim * 0.7, bottom: (dim * 0.9).min(1.) }
    } else {
        Veil { shade: 0., top: dim * 0.84, bottom: (dim * 1.16).min(1.) }
    })
}

/// What kind of picture a file is, by its first bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PictureKind {
    Png,
    Jpeg,
    Webp,
    Bmp,
    Gif,
    /// HEIF/HEIC, as iPhones take photos. The phones show it; the desktop can't decode it.
    Heic,
}

impl PictureKind {
    /// The extension its file is kept under.
    pub fn extension(self) -> &'static str {
        match self {
            PictureKind::Png => "png",
            PictureKind::Jpeg => "jpg",
            PictureKind::Webp => "webp",
            PictureKind::Bmp => "bmp",
            PictureKind::Gif => "gif",
            PictureKind::Heic => "heic",
        }
    }
}

/// The kind of picture `bytes` hold, or `None` when they are no picture Keycove takes.
pub fn picture_kind(bytes: &[u8]) -> Option<PictureKind> {
    const HEIF_BRANDS: [&[u8; 4]; 8] = [b"heic", b"heix", b"heim", b"heis", b"hevc", b"hevx", b"hevm", b"hevs"];
    let starts = |magic: &[u8]| bytes.starts_with(magic);
    if starts(&[0x89, b'P', b'N', b'G']) {
        Some(PictureKind::Png)
    } else if starts(&[0xff, 0xd8, 0xff]) {
        Some(PictureKind::Jpeg)
    } else if starts(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some(PictureKind::Webp)
    } else if starts(b"BM") {
        Some(PictureKind::Bmp)
    } else if starts(b"GIF8") {
        Some(PictureKind::Gif)
    } else if bytes.get(4..8) == Some(b"ftyp") {
        // The `ftyp` box: its major brand, then its compatible ones. A general HEIF (`mif1`)
        // counts when it says it is HEIC too; AVIF (also HEIF) doesn't.
        let size = bytes.get(..4).map_or(0, |size| u32::from_be_bytes([size[0], size[1], size[2], size[3]]) as usize);
        let end = size.clamp(16, 64).min(bytes.len());
        let major = bytes.get(8..12)?;
        let compatible = bytes.get(16..end).unwrap_or_default();
        let heif = |brand: &[u8]| HEIF_BRANDS.iter().any(|known| known.as_slice() == brand);
        let general = major == b"mif1" || major == b"msf1";
        (heif(major) || (general && compatible.as_chunks::<4>().0.iter().any(|brand| heif(brand)))).then_some(PictureKind::Heic)
    } else {
        None
    }
}

// ---- Hidden kinds ----

/// The id an item kind has in a hidden-kinds list: [`ItemKind::key`].
pub fn kind_id(kind: ItemKind) -> &'static str {
    kind.key()
}

/// The item kind a hidden-kinds entry names. Besides [`ItemKind::key`] it reads the desktop's
/// sidebar id for the authenticator ("otp"); other sidebar ids ("fav", "generator", …) are no
/// kind.
pub fn kind_of_id(id: &str) -> Option<ItemKind> {
    match id.trim() {
        "otp" => Some(ItemKind::Authenticator),
        other => ItemKind::from_key(other),
    }
}

/// The list a device that never set one uses: the technical kinds, hidden so most people never
/// see them.
pub fn default_hidden() -> Vec<String> {
    crate::kinds::TECHNICAL.iter().map(|kind| kind_id(*kind).to_owned()).collect()
}

/// Whether `kind` is hidden from the category list, the sidebar and the add menu. `hidden` is the
/// synced list; `None` (never set) hides the technical kinds.
pub fn kind_hidden(hidden: Option<&[String]>, kind: ItemKind) -> bool {
    match hidden {
        Some(list) => list.iter().any(|id| kind_of_id(id) == Some(kind)),
        None => crate::kinds::TECHNICAL.contains(&kind),
    }
}

/// The one switch the settings show: the technical kinds are hidden when every one of them is.
/// (The desktop's rule; a list with only some of them hidden shows the switch on, and hides just
/// those.)
pub fn technical_hidden(hidden: Option<&[String]>) -> bool {
    crate::kinds::TECHNICAL.iter().all(|kind| kind_hidden(hidden, *kind))
}

/// The list after the switch: every technical kind hidden or shown, every other entry (another
/// kind, a sidebar id from the desktop, one from a newer app) kept as it was. Starts from the
/// default when the list was never set.
pub fn set_technical_hidden(hidden: Option<&[String]>, hide: bool) -> Vec<String> {
    let mut list: Vec<String> = hidden.map_or_else(default_hidden, <[String]>::to_vec);
    list.retain(|id| !kind_of_id(id).is_some_and(|kind| crate::kinds::TECHNICAL.contains(&kind)));
    if hide {
        list.extend(default_hidden());
    }
    list
}

/// The kinds of `kinds` that are not hidden, in their order: what a list or the add menu shows.
pub fn shown_kinds(hidden: Option<&[String]>, kinds: &[ItemKind]) -> Vec<ItemKind> {
    kinds.iter().copied().filter(|kind| !kind_hidden(hidden, *kind)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the desktop (GPUI's f32 HSL, rounded) and Android (`ColorUtils`, f32, `Math.round`)
    /// showed before the move, worked out with their own sums: they agreed on every one. Per
    /// accent: end, text (dark), text (light), hover, pressed, glow (dark), glow (light),
    /// container (dark), container (light), the violet backdrop's third and fourth clouds, the
    /// aurora's fourth.
    const REFERENCE: [(&str, [u32; 12]); 8] = [
        ("indigo", [0xb462ff, 0xa399ff, 0x1600d6, 0x897cff, 0x5743ff, 0x100c31, 0xcfcafc, 0x150d59, 0xd4d0fb, 0x691bff, 0x2d63ff, 0x629dff]),
        ("blue", [0x433bf6, 0x9dc1fb, 0x0452d2, 0x5392f7, 0x1e6ff5, 0x0f1b2e, 0xcddef9, 0x112b55, 0xd2e1f9, 0x0b2ae9, 0x0fb8f4, 0x3bdcf6]),
        ("cyan", [0x065fd4, 0x9ceefc, 0x01b7d6, 0x07cbed, 0x059cb6, 0x0e2a2f, 0xccf3fa, 0x104c56, 0xd1f4fa, 0x056aaa, 0x05b48f, 0x06d48f]),
        ("green", [0x22c5a2, 0xa8f0c3, 0x1abc56, 0x27da69, 0x1dab52, 0x15281c, 0xd3f3df, 0x1c4a2d, 0xd7f4e2, 0x1b9e6a, 0x1da71e, 0x34c522]),
        ("amber", [0xeaf50b, 0xfbd89d, 0xd38603, 0xf6a823, 0xd98b09, 0x2f230f, 0xf9e9cc, 0x553c11, 0xf9ebd2, 0xc5ac08, 0xd13e09, 0xf52e0b]),
        ("orange", [0xf9d216, 0xfcc39c, 0xd65800, 0xfa822f, 0xea6406, 0x2f1c0e, 0xfadfcc, 0x572d0f, 0xfae2d1, 0xd38b05, 0xe11106, 0xf91626]),
        ("pink", [0xec4854, 0xf5a3cb, 0xc70f6a, 0xee5fa6, 0xe92c8a, 0x2b121e, 0xf6d0e3, 0x501633, 0xf6d5e5, 0xdf174a, 0xe81eca, 0xec48e8]),
        ("red", [0xef8c44, 0xf7a1a1, 0xcb0c0c, 0xf15b5b, 0xed2828, 0x2c1111, 0xf7cfcf, 0x511515, 0xf7d4d4, 0xe24513, 0xeb1a65, 0xef4496]),
    ];

    #[test]
    fn the_colours_are_the_ones_each_app_showed() {
        for (id, expected) in REFERENCE {
            let (dark, light) = (palette(id, false), palette(id, true));
            let violet = clouds("violet", id);
            let aurora = clouds("aurora", id);
            let got = [
                dark.accent_end.hex(),
                dark.accent_text.hex(),
                light.accent_text.hex(),
                dark.accent_hover.hex(),
                dark.accent_pressed.hex(),
                dark.glow.hex(),
                light.glow.hex(),
                dark.container.hex(),
                light.container.hex(),
                violet[2].color.hex(),
                violet[3].color.hex(),
                aurora[3].color.hex(),
            ];
            assert_eq!(got, expected, "{id}");
            assert_eq!(dark.accent.hex(), accent_rgb(id));
            // The theme changes text, glow and container only.
            assert_eq!((light.accent_end, light.accent_hover, light.accent_pressed), (dark.accent_end, dark.accent_hover, dark.accent_pressed));
            assert_eq!(violet[1].color, dark.accent_end);
        }
        // An unknown accent is the first one.
        assert_eq!(palette("rose", false), palette("indigo", false));
        // Unrounded, as the iPhone draws them: the accent exactly.
        assert_eq!(palette("indigo", false).accent, Rgb { r: 114. / 255., g: 98. / 255., b: 1. });
    }

    #[test]
    fn clouds_follow_the_accent() {
        let violet = clouds("violet", "indigo");
        assert_eq!(violet.len(), 4);
        assert_eq!(violet[0], Cloud { x: 0.2, y: 0., radius: 540., color: Rgb::from_hex(0x7262ff), strength: 0.40 });
        assert_eq!(clouds("aurora", "green")[2].color.hex(), 0x22c6e8);
        assert_eq!(clouds("ocean", "red")[0], Cloud { x: 0.2, y: 0., radius: 520., color: Rgb::from_hex(0x2563eb), strength: 0.40 });
        assert_eq!(clouds("forest", "red")[3].strength, 0.18);
        assert!(clouds("plain", "indigo").is_empty());
        // Unknown backdrops are the default.
        assert_eq!(clouds("nebula", "indigo"), violet);
    }

    #[test]
    fn reads_wallpapers_as_the_desktop_did() {
        assert_eq!(parse_wallpaper("violet"), Wallpaper::Clouds("violet"));
        assert_eq!(parse_wallpaper("forest"), Wallpaper::Clouds("forest"));
        assert_eq!(parse_wallpaper("photo:nebula"), Wallpaper::Photo("nebula"));
        assert_eq!(parse_wallpaper("photo:mars"), Wallpaper::Clouds("violet"));
        assert_eq!(parse_wallpaper("custom:background-1.jpg"), Wallpaper::Custom("background-1.jpg".into()));
        assert_eq!(parse_wallpaper("custom:../x.jpg"), Wallpaper::Clouds("violet"));
        assert_eq!(parse_wallpaper("custom:"), Wallpaper::Clouds("violet"));
        assert_eq!(parse_wallpaper(""), Wallpaper::Clouds("violet"));
        for id in ["aurora", "photo:dusk", "custom:background-5.png"] {
            assert_eq!(parse_wallpaper(id).id(), id);
        }
        assert_eq!(photo_file("ocean", true), "ocean-light");
        assert_eq!(photo_file("ocean", false), "ocean");
    }

    #[test]
    fn veils_as_every_app_drew_them() {
        assert_eq!(veil(0, false, false), None);
        assert_eq!(veil(0, true, true), None);
        let dark = veil(50, false, false).unwrap();
        assert_eq!((dark.shade, dark.top, dark.bottom), (0., 0.42, 0.58));
        let full = veil(100, false, true).unwrap();
        assert_eq!((full.top, full.bottom), (0.84, 1.));
        let light = veil(50, true, false).unwrap();
        assert_eq!((light.shade, light.top, light.bottom), (1., 0.35, 0.45));
        let own = veil(100, true, true).unwrap();
        assert!((own.top - 0.93).abs() < 1e-9 && own.bottom == 0.97);
    }

    #[test]
    fn tells_pictures_by_their_bytes() {
        assert_eq!(picture_kind(&[0x89, b'P', b'N', b'G', 0x0d]), Some(PictureKind::Png));
        assert_eq!(picture_kind(&[0xff, 0xd8, 0xff, 0xe0]), Some(PictureKind::Jpeg));
        assert_eq!(picture_kind(b"RIFF\x10\0\0\0WEBPVP8 "), Some(PictureKind::Webp));
        assert_eq!(picture_kind(b"RIFF\x10\0\0\0WAVEfmt "), None);
        assert_eq!(picture_kind(b"BM\0\0"), Some(PictureKind::Bmp));
        assert_eq!(picture_kind(b"GIF89a"), Some(PictureKind::Gif));
        assert_eq!(picture_kind(b"\0\0\0\x18ftypheic\0\0\0\0mif1heic"), Some(PictureKind::Heic));
        assert_eq!(picture_kind(b"\0\0\0\x18ftypmif1\0\0\0\0mif1heic"), Some(PictureKind::Heic));
        assert_eq!(picture_kind(b"\0\0\0\x1cftypavif\0\0\0\0avifmif1miaf"), None);
        assert_eq!(picture_kind(b"\0\0\0\x18ftypmif1\0\0\0\0mif1avif"), None);
        assert_eq!(picture_kind(b"\0\0\0\x18ftypisom\0\0\0\0isommp41"), None);
        assert_eq!(picture_kind(b"%PDF-1.7"), None);
        assert_eq!(picture_kind(b""), None);
        assert_eq!(PictureKind::Jpeg.extension(), "jpg");
    }

    #[test]
    fn hidden_kinds_mean_the_same_everywhere() {
        let list = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
        // Never set: the technical kinds are hidden.
        assert!(technical_hidden(None));
        assert!(kind_hidden(None, ItemKind::Server));
        assert!(!kind_hidden(None, ItemKind::Login));
        // Shown: an empty list.
        assert!(!technical_hidden(Some(&[])));
        // Only some hidden: the switch shows them, and just those stay hidden (the desktop's rule).
        let some = list(&["server", "fav"]);
        assert!(!technical_hidden(Some(&some)));
        assert!(kind_hidden(Some(&some), ItemKind::Server));
        assert!(!kind_hidden(Some(&some), ItemKind::Wifi));
        // The desktop's sidebar id for the authenticator.
        assert!(kind_hidden(Some(&list(&["otp"])), ItemKind::Authenticator));
        assert!(kind_hidden(Some(&list(&["authenticator"])), ItemKind::Authenticator));
        assert_eq!(kind_of_id("fav"), None);

        // The switch keeps everything that isn't a technical kind.
        let hidden = set_technical_hidden(Some(&list(&["fav", "server", "otp", "future_kind"])), true);
        assert!(technical_hidden(Some(&hidden)));
        assert_eq!(&hidden[..3], &list(&["fav", "otp", "future_kind"])[..]);
        assert_eq!(hidden.len(), 3 + crate::kinds::TECHNICAL.len());
        let shown = set_technical_hidden(Some(&hidden), false);
        assert_eq!(shown, list(&["fav", "otp", "future_kind"]));
        assert!(!technical_hidden(Some(&shown)));
        // From never set: the default list, or none of it.
        assert_eq!(set_technical_hidden(None, true), default_hidden());
        assert!(set_technical_hidden(None, false).is_empty());
        assert_eq!(
            shown_kinds(None, &[ItemKind::Login, ItemKind::Server, ItemKind::Note]),
            vec![ItemKind::Login, ItemKind::Note]
        );
    }
}
