//! The icons a tag can have (`keycove_core::organize::TAG_ICONS`), drawn with our own SVGs: the
//! one place that says which picture each id is. Also how a tag's icon is drawn: that picture in
//! the tag's colour (`keycove_core::organize::TAG_COLORS`), if it has one.

use crate::theme;
use keycove_core::organize::{self, TAG_ICONS, TagColor};
use std::collections::BTreeMap;

/// How a tag's icon is drawn: its picture, and the colour chosen for it (none: the colour the
/// place drawing it uses for icons).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub glyph: &'static str,
    pub color: Option<&'static TagColor>,
}

impl Look {
    /// From the ids the vault keeps; unknown ones draw as the defaults.
    pub fn of(icon: Option<&str>, color: Option<&str>) -> Self {
        Self { glyph: glyph(icon), color: color.and_then(organize::tag_color_of) }
    }

    /// The tag's own colour on the current theme, if it has one.
    pub fn own(&self) -> Option<u32> {
        self.color.map(|color| color.value(!theme::is_light()))
    }

    /// The icon's colour on the current theme: the tag's own, else `usual`.
    pub fn tint(&self, usual: u32) -> u32 {
        self.own().unwrap_or(usual)
    }

    /// The icon, `size` big, in the tag's colour or else `usual`.
    pub fn icon(&self, usual: u32, size: f32) -> gpui::Svg {
        theme::icon(self.glyph, self.tint(usual), size)
    }
}

/// Every tag's icon and colour, by tag path as compared (`organize::tag_key`): for drawing
/// several tags at once.
#[derive(Clone, Debug, Default)]
pub struct Looks {
    icons: BTreeMap<String, String>,
    colors: BTreeMap<String, String>,
}

impl Looks {
    pub fn new(icons: BTreeMap<String, String>, colors: BTreeMap<String, String>) -> Self {
        Self { icons, colors }
    }

    /// How the tag `path` (any case) is drawn.
    pub fn of(&self, path: &str) -> Look {
        let key = organize::tag_key(path);
        Look::of(self.icons.get(&key).map(String::as_str), self.colors.get(&key).map(String::as_str))
    }
}

/// The glyph drawn for a tag: its chosen icon, or the tag glyph when it has none or an id this
/// build doesn't know (one from a newer version).
pub fn glyph(icon: Option<&str>) -> &'static str {
    icon.and_then(known_glyph).unwrap_or("Tag")
}

/// The picture of an icon id, if this build knows it.
fn known_glyph(id: &str) -> Option<&'static str> {
    Some(match id {
        "tag" => "Tag",
        "star" => "Star",
        "heart" => "Heart",
        "home" => "Home",
        "user" => "User",
        "family" => "Users",
        "work" => "Briefcase",
        "school" => "GraduationCap",
        "bank" => "Landmark",
        "wallet" => "Wallet",
        "card" => "Card",
        "cart" => "ShoppingCart",
        "gift" => "Gift",
        "game" => "Gamepad",
        "music" => "Music",
        "film" => "Film",
        "camera" => "Camera",
        "book" => "Book",
        "chat" => "MessageCircle",
        "mail" => "Mail",
        "phone" => "Phone",
        "globe" => "Globe",
        "cloud" => "Cloud",
        "server" => "Server",
        "code" => "Code",
        "terminal" => "Terminal",
        "database" => "Database",
        "key" => "Key",
        "shield" => "Shield",
        "lock" => "Lock",
        "wifi" => "Wifi",
        "home_iot" => "Lightbulb",
        "car" => "Car",
        "plane" => "Plane",
        "health" => "Stethoscope",
        "government" => "Building",
        "crypto" => "Bitcoin",
        "folder" => "Folder",
        "archive" => "Archive",
        _ => return None,
    })
}

/// The icons the picker offers, in order, each with its glyph.
pub fn choices() -> impl Iterator<Item = (&'static str, &'static str)> {
    TAG_ICONS.into_iter().filter_map(|id| Some((id, known_glyph(id)?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_a_picture() {
        let icons = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icons");
        for id in TAG_ICONS {
            let glyph = known_glyph(id).unwrap_or_else(|| panic!("no glyph for {id}"));
            assert!(icons.join(format!("{glyph}.svg")).exists(), "{glyph}.svg is missing");
        }
        assert_eq!(choices().count(), TAG_ICONS.len());
    }

    #[test]
    fn looks_find_tags_in_any_case() {
        let looks = Looks::new(
            BTreeMap::from([(organize::tag_key("Work"), "work".to_owned())]),
            BTreeMap::from([(organize::tag_key("Work"), "blue".to_owned()), (organize::tag_key("Home"), "from_a_newer_build".to_owned())]),
        );
        let work = looks.of("WORK");
        assert_eq!(work.glyph, "Briefcase");
        assert_eq!(work.color.map(|color| color.id), Some("blue"));
        assert_eq!(looks.of("Home"), Look { glyph: "Tag", color: None });
        assert_eq!(Look::of(None, None).tint(0x123456), 0x123456);
    }

    #[test]
    fn unknown_and_missing_icons_draw_the_tag() {
        assert_eq!(glyph(None), "Tag");
        assert_eq!(glyph(Some("from_a_newer_build")), "Tag");
        assert_eq!(glyph(Some("work")), "Briefcase");
    }
}
