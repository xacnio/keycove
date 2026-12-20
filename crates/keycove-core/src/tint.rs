//! The colours Keycove derives from an item rather than from the theme: a title's hue for its
//! tile, and a card picture's background from its bank. Shared so every app tints an item alike.

/// The hues a title can get, spread around the wheel (0.0 – 1.0).
const HUES: [f32; 12] = [0.62, 0.07, 0.36, 0.95, 0.13, 0.53, 0.78, 0.0, 0.45, 0.70, 0.27, 0.87];

/// A stable hue for an item, from a well-mixed hash of its title.
pub fn hue_of(title: &str) -> f32 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in title.to_lowercase().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash ^= hash >> 29;
    HUES[(hash % HUES.len() as u64) as usize]
}

/// Saturation and lightness of a title's tile colour ([`tile_color`]): bright enough for white
/// letters, the middle of the colours the phones used to pick from.
const TILE_SATURATION: f32 = 0.70;
const TILE_LIGHTNESS: f32 = 0.52;

/// The colour of an item's letter tile (`0xRRGGBB`), the one scheme every app draws: a fixed
/// colour for the kinds that have one (cards blue, identities teal, notes amber, authenticators
/// green, Wi-Fi cyan, as the phones had them), else one from [`hue_of`] the title, so a login is
/// the same colour on the desktop, the phones, their autofill, the watches and the browser
/// extension. Draw the letter ([`crate::listing::initial`]) in white on it.
pub fn tile_color(kind: crate::ItemKind, title: &str) -> u32 {
    use crate::ItemKind;
    match kind {
        ItemKind::Card => 0x2E9BFF,
        ItemKind::Identity => 0x14B8A6,
        ItemKind::Note => 0xF59E0B,
        ItemKind::Authenticator => 0x22C55E,
        ItemKind::Wifi => 0x06B6D4,
        _ => hsl_to_rgb(hue_of(title), TILE_SATURATION, TILE_LIGHTNESS),
    }
}

/// `0xRRGGBB` of a colour given as hue, saturation and lightness, each 0.0 – 1.0.
pub fn hsl_to_rgb(hue: f32, saturation: f32, lightness: f32) -> u32 {
    let (h, s, l) = (hue.rem_euclid(1.), saturation.clamp(0., 1.), lightness.clamp(0., 1.));
    let channel = |offset: f32| {
        let k = (offset + h * 12.).rem_euclid(12.);
        let a = s * l.min(1. - l);
        let value = l - a * (k - 3.).min(9. - k).clamp(-1., 1.);
        (value * 255.).round().clamp(0., 255.) as u32
    };
    (channel(0.) << 16) | (channel(8.) << 8) | channel(4.)
}

/// Hue, saturation and lightness (0.0 – 1.0) of `0xRRGGBB`.
pub fn rgb_to_hsl(rgb: u32) -> (f32, f32, f32) {
    let r = ((rgb >> 16) & 0xff) as f32 / 255.;
    let g = ((rgb >> 8) & 0xff) as f32 / 255.;
    let b = (rgb & 0xff) as f32 / 255.;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.;
    if max == min {
        return (0., 0., l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2. - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6. } else { 0. }
    } else if max == g {
        (b - r) / d + 2.
    } else {
        (r - g) / d + 4.
    };
    (h / 6., s, l)
}

/// The colours of a card picture: its base, and the two ends of the diagonal gradient it is
/// painted with (top left to bottom right), all `0xRRGGBB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardColors {
    pub base: u32,
    pub top: u32,
    pub bottom: u32,
}

/// The bank's colour when Keycove knows it, otherwise one picked from the card's title.
pub fn card_colors(issuer: Option<&str>, title: &str) -> CardColors {
    let (h, s, l) = match issuer.and_then(crate::cards::bank_color) {
        Some(color) => rgb_to_hsl(color),
        None => (hue_of(title), 0.32, 0.42),
    };
    let shade = |lightness: f32| hsl_to_rgb(h, (s * 0.85).min(0.75), lightness);
    CardColors {
        base: hsl_to_rgb(h, s, l),
        top: shade((l * 0.72).clamp(0.2, 0.34)),
        bottom: shade((l * 0.32).clamp(0.08, 0.15)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_between_rgb_and_hsl() {
        assert_eq!(hsl_to_rgb(0., 1., 0.5), 0xff0000);
        assert_eq!(hsl_to_rgb(1. / 3., 1., 0.5), 0x00ff00);
        assert_eq!(hsl_to_rgb(0.5, 0., 1.), 0xffffff);
        for color in [0x00845a, 0x0b4ea2, 0xd5121b, 0x123456] {
            let (h, s, l) = rgb_to_hsl(color);
            assert_eq!(hsl_to_rgb(h, s, l), color);
        }
    }

    #[test]
    fn tile_colours_are_one_scheme() {
        use crate::ItemKind;
        // The same title gives the same colour in any case, on every call.
        assert_eq!(tile_color(ItemKind::Login, "GitHub"), tile_color(ItemKind::Login, "github"));
        assert_eq!(tile_color(ItemKind::Login, "Kick"), hsl_to_rgb(hue_of("Kick"), TILE_SATURATION, TILE_LIGHTNESS));
        // Pinned values, so a change to the scheme is a decision, not an accident.
        assert_eq!(format!("{:06X}", tile_color(ItemKind::Login, "GitHub")), "512FDA");
        assert_eq!(tile_color(ItemKind::Card, "anything"), 0x2E9BFF);
        assert_eq!(tile_color(ItemKind::Wifi, "Home"), 0x06B6D4);
        assert_eq!(tile_color(ItemKind::Server, "Home"), tile_color(ItemKind::Login, "Home"));
        // Every title colour is one of twelve.
        let colours: std::collections::HashSet<u32> =
            (0..500).map(|n| tile_color(ItemKind::Login, &format!("site {n}"))).collect();
        assert!(colours.len() <= HUES.len());
        assert!(colours.iter().all(|colour| HUES.iter().any(|hue| hsl_to_rgb(*hue, 0.70, 0.52) == *colour)));
    }

    #[test]
    fn tints_cards_and_titles() {
        assert_eq!(hue_of("GitHub"), hue_of("github"));
        assert!(HUES.contains(&hue_of("anything")));
        let garanti = card_colors(Some("Garanti BBVA"), "x");
        assert_eq!(garanti.base, 0x00845a);
        assert_ne!(garanti.top, garanti.bottom);
        let unknown = card_colors(None, "My card");
        assert_eq!(unknown, card_colors(Some("Unknown bank"), "My card"));
    }
}
