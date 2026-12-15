//! Colours, glass surfaces and shared building blocks.
//!
//! GPUI cannot blur what is behind an element, so the glass look comes from the system
//! backdrop behind the whole window (Mica / Acrylic) plus translucent gradients, a bright top
//! edge and soft shadows on the panels.

use gpui::prelude::*;
use gpui::{
    AnyElement, Background, BoxShadow, Div, Hsla, Rgba, SharedString, Stateful, Svg, div, hsla,
    linear_color_stop, linear_gradient, point, px, rgb, rgba, svg,
};
use include_dir::{Dir, include_dir};
use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};

pub const ACCENT: u32 = 0x4ff0b0;
pub const ACCENT_2: u32 = 0x3cc8ff;
pub const ON_ACCENT: u32 = 0x04130c;
pub const TEXT: u32 = 0xf3f4f7;
pub const DIM: u32 = 0xb7bac6;
pub const MUTE: u32 = 0x7d8193;
pub const WARN: u32 = 0xffd166;
pub const DANGER: u32 = 0xff6b7a;
pub const LINK: u32 = 0x9cc9ff;

pub const MONO: &str = "Geist Mono";

static GLASS: AtomicBool = AtomicBool::new(false);

pub fn set_glass(on: bool) {
    GLASS.store(on, Ordering::Relaxed);
}

/// The window's own fill: see-through where the system frosts the backdrop.
pub fn backdrop() -> Rgba {
    if GLASS.load(Ordering::Relaxed) {
        rgba(0x0b0c11b0)
    } else {
        rgb(0x0e0f15)
    }
}

pub fn alpha(color: u32, alpha: f32) -> Hsla {
    let mut color: Hsla = rgb(color).into();
    color.a = alpha;
    color
}

pub fn accent_fill() -> Background {
    linear_gradient(
        135.,
        linear_color_stop(rgb(ACCENT), 0.),
        linear_color_stop(rgb(ACCENT_2), 1.),
    )
}

pub fn glow(color: u32, strength: f32, blur: f32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: alpha(color, strength),
        offset: point(px(0.), px(6.)),
        blur_radius: px(blur),
        spread_radius: px(0.),
    }]
}

pub fn soft_shadow() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: hsla(0., 0., 0., 0.28),
        offset: point(px(0.), px(8.)),
        blur_radius: px(24.),
        spread_radius: px(0.),
    }]
}

/// A glass panel: translucent gradient, light edge, soft shadow.
pub fn glass() -> Div {
    div()
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgba(0xffffff16), 0.),
            linear_color_stop(rgba(0xffffff08), 1.),
        ))
        .border_1()
        .border_color(rgba(0xffffff1e))
        .shadow(soft_shadow())
}

/// A quieter surface inside a panel (field groups).
pub fn well() -> Div {
    div()
        .bg(rgba(0xffffff0b))
        .border_1()
        .border_color(rgba(0xffffff14))
        .rounded(px(13.))
}

pub fn icon(name: &str, color: u32, size: f32) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(px(size))
        .text_color(rgb(color))
        .flex_shrink_0()
}

/// Pill button with the accent gradient.
pub fn primary_button(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id.into())
        .h(px(40.))
        .px(px(18.))
        .rounded(px(12.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .bg(accent_fill())
        .shadow(glow(ACCENT, 0.35, 22.))
        .text_color(rgb(ON_ACCENT))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(|style| style.opacity(0.92))
        .child(label.into())
}

/// Translucent button.
pub fn ghost_button(id: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id.into())
        .h(px(30.))
        .px(px(12.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .bg(rgba(0xffffff12))
        .border_1()
        .border_color(rgba(0xffffff1e))
        .text_size(px(12.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(TEXT))
        .cursor_pointer()
        .hover(|style| style.bg(rgba(0xffffff20)))
}

/// Round icon-only button.
pub fn icon_button(id: impl Into<SharedString>, glyph: &str, color: u32) -> Stateful<Div> {
    div()
        .id(id.into())
        .size(px(30.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|style| style.bg(rgba(0xffffff18)))
        .child(icon(glyph, color, 15.))
}

pub fn chip(text: impl Into<SharedString>, glyph: &str, good: bool) -> Div {
    let (fg, bg, edge) = if good {
        (0xbff7df, rgba(0x4ff0b014), rgba(0x4ff0b038))
    } else {
        (DIM, rgba(0xffffff0c), rgba(0xffffff16))
    };
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .px(px(9.))
        .py(px(3.))
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(edge)
        .text_size(px(10.5))
        .text_color(rgb(fg))
        .child(icon(glyph, fg, 11.))
        .child(text.into())
}

/// One line with an ellipsis.
pub fn one_line(text: impl Into<SharedString>) -> Div {
    div()
        .w_full()
        .overflow_hidden()
        .text_ellipsis()
        .line_clamp(1)
        .child(text.into())
}

/// Twelve hues spread around the wheel, so neighbours in a list rarely look alike.
const HUES: [f32; 12] = [
    0.62, 0.07, 0.36, 0.95, 0.13, 0.53, 0.78, 0.0, 0.45, 0.70, 0.27, 0.87,
];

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

/// A coloured tile with the first letter of the item title, in a colour derived from it.
pub fn monogram(title: &str, size: f32) -> AnyElement {
    let letter: String = title
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "•".into());
    let hue = hue_of(title);
    div()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(size * 0.3))
        .flex()
        .items_center()
        .justify_center()
        .bg(linear_gradient(
            135.,
            linear_color_stop(hsla(hue, 0.78, 0.64, 1.), 0.),
            linear_color_stop(hsla(hue, 0.72, 0.44, 1.), 1.),
        ))
        .border_1()
        .border_color(rgba(0xffffff30))
        .text_size(px(size * 0.44))
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(rgb(0xffffff))
        .child(letter)
        .into_any_element()
}
static ICONS: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/assets/icons");

pub struct Assets;

impl gpui::AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(path
            .strip_prefix("icons/")
            .and_then(|name| ICONS.get_file(name))
            .map(|file| Cow::Borrowed(file.contents())))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(if path == "icons" {
            ICONS
                .files()
                .map(|file| format!("icons/{}", file.path().display()).into())
                .collect()
        } else {
            Vec::new()
        })
    }
}

pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/Geist-Regular.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/Geist-Medium.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/Geist-SemiBold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/Geist-Bold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/GeistMono-Medium.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/GeistMono-SemiBold.ttf").as_slice()),
    ]
}
