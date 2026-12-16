//! Colours and the shared building blocks.
//!
//! Flat surfaces separated by thin lines, one accent colour, no gradients or glows. Surfaces go
//! from the window background up through panels, fields and raised controls; the accent marks
//! the primary action, the selection and focus.

use gpui::prelude::*;
use gpui::{AnyElement, BoxShadow, Div, Hsla, Pixels, Rgba, SharedString, Stateful, Svg, div, hsla, point, rgb, svg};
use include_dir::{Dir, include_dir};
use std::borrow::Cow;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// How much larger than designed the interface is drawn. GPUI follows the display's DPI by
/// itself but not the Windows "Text size" setting, which every other app honours.
pub fn scale() -> f32 {
    static SCALE: OnceLock<f32> = OnceLock::new();
    *SCALE.get_or_init(system_text_scale)
}

/// Layout pixels, grown with the system text size. Every size in the interface goes through here.
pub fn px(value: f32) -> Pixels {
    gpui::px(value * scale())
}

fn system_text_scale() -> f32 {
    // Demo screenshots stay at the designed size unless one asks for a scale.
    #[cfg(debug_assertions)]
    if crate::demo::enabled() {
        return std::env::var("KEYCOVE_SCALE").ok().and_then(|scale| scale.parse().ok()).unwrap_or(1.);
    }
    #[cfg(windows)]
    {
        use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
        use windows::core::w;
        let mut value = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        // SAFETY: the value is a DWORD and the buffer is one, with its size given.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!(r"SOFTWARE\Microsoft\Accessibility"),
                w!("TextScaleFactor"),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut value as *mut u32).cast()),
                Some(&mut size),
            )
        };
        if status.is_ok() {
            return (value as f32 / 100.).clamp(1., 2.25);
        }
    }
    1.
}

// Surfaces, from the window background up.
pub const BG: u32 = 0x0b0b0d;
pub const SIDEBAR: u32 = 0x0e0e11;
pub const PANEL: u32 = 0x111114;
pub const FIELD: u32 = 0x141417;
pub const RAISED: u32 = 0x19191d;
pub const HOVER: u32 = 0x1c1c21;
pub const SELECTED: u32 = 0x212128;
/// Under the pointer while the button is held down.
pub const PRESSED: u32 = 0x26262e;

// Lines.
pub const LINE: u32 = 0x24242b;
pub const LINE_STRONG: u32 = 0x34343e;

// Text.
pub const TEXT: u32 = 0xededf0;
pub const DIM: u32 = 0xa1a1aa;
pub const MUTE: u32 = 0x6b6b76;

// The accent: fills use ACCENT, text and small icons the lighter ACCENT_TEXT.
pub const ACCENT: u32 = 0x6d5efc;
pub const ACCENT_HOVER: u32 = 0x7d70fd;
pub const ACCENT_PRESSED: u32 = 0x5d4fe6;
pub const ACCENT_TEXT: u32 = 0xa99fff;
pub const ON_ACCENT: u32 = 0xffffff;

// States.
pub const SUCCESS: u32 = 0x3ecf8e;
pub const WARN: u32 = 0xf0b849;
pub const DANGER: u32 = 0xf2555a;
pub const LINK: u32 = 0x7aa7ff;

pub const MONO: &str = "Geist Mono";

pub fn backdrop() -> Rgba {
    rgb(BG)
}

pub fn alpha(color: u32, alpha: f32) -> Hsla {
    let mut color: Hsla = rgb(color).into();
    color.a = alpha;
    color
}

/// Dialogs and toasts float above the window; nothing else casts a shadow.
pub fn popover_shadow() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: hsla(0., 0., 0., 0.5),
        offset: point(px(0.), px(12.)),
        blur_radius: px(32.),
        spread_radius: px(0.),
    }]
}

/// A card: panel colour, thin line. Callers set the corner radius.
pub fn panel() -> Div {
    div().bg(rgb(PANEL)).border_1().border_color(rgb(LINE))
}

/// A group of fields inside a pane.
pub fn well() -> Div {
    panel().rounded(px(10.))
}

pub fn icon(name: &str, color: u32, size: f32) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(px(size))
        .text_color(rgb(color))
        .flex_shrink_0()
}

/// The app mark on an accent tile.
pub fn logo_tile(size: f32) -> Div {
    div()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(size * 0.26))
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(ACCENT))
        .child(icon("Logo", ON_ACCENT, size * 0.62))
}

// Keyboard focus. The ring shows only after Tab, never for mouse clicks.

static KEYBOARD: AtomicBool = AtomicBool::new(false);

/// Called on Tab (true) and on any mouse press (false). Returns whether it changed.
pub fn set_keyboard_focus(on: bool) -> bool {
    KEYBOARD.swap(on, Ordering::Relaxed) != on
}

/// An accent ring 2px away from the control, with the backdrop showing in between.
fn focus_ring() -> Vec<BoxShadow> {
    // Never a zero blur: the shadow shader divides by it, and zero draws nothing.
    let ring = |color, spread| BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.6),
        spread_radius: px(spread),
    };
    vec![ring(alpha(ACCENT_TEXT, 1.), 3.5), ring(alpha(BG, 1.), 1.5)]
}

/// A row of a side menu: icon, label and room for a count, roomy like Shotcove's.
pub fn nav_row(id: impl Into<SharedString>, glyph: &str, label: &'static str, on: bool) -> Stateful<Div> {
    tabbable(div().id(id.into()))
        .h(px(34.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(11.))
        .px(px(12.))
        .rounded(px(11.))
        .text_size(px(13.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(if on { TEXT } else { DIM }))
        .cursor_pointer()
        .when(on, |row| row.bg(rgb(SELECTED)))
        .when(!on, |row| row.hover(|style| style.bg(rgb(HOVER)).text_color(rgb(TEXT))))
        .active(|style| style.bg(rgb(PRESSED)))
        .child(icon(glyph, if on { ACCENT_TEXT } else { MUTE }, 15.))
        .child(div().flex_1().min_w_0().child(label))
}

/// Makes a control reachable with Tab; Enter and Space then click it.
pub fn tabbable(element: Stateful<Div>) -> Stateful<Div> {
    element
        .tab_index(0)
        .when(KEYBOARD.load(Ordering::Relaxed), |element| element.focus(|style| style.shadow(focus_ring())))
}

/// The main action: solid accent.
pub fn primary_button(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Stateful<Div> {
    tabbable(
        div()
            .id(id.into())
            .h(px(36.))
            .px(px(14.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(7.))
            .bg(rgb(ACCENT))
            .text_color(rgb(ON_ACCENT))
            .text_size(px(13.))
            .font_weight(gpui::FontWeight::MEDIUM)
            .cursor_pointer()
            .hover(|style| style.bg(rgb(ACCENT_HOVER)))
            .active(|style| style.bg(rgb(ACCENT_PRESSED)))
            .child(label.into()),
    )
}

/// Everything else: raised, outlined.
pub fn secondary_button(id: impl Into<SharedString>) -> Stateful<Div> {
    tabbable(
        div()
            .id(id.into())
            .h(px(30.))
            .px(px(11.))
            .rounded(px(7.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .bg(rgb(RAISED))
            .border_1()
            .border_color(rgb(LINE))
            .text_size(px(12.))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(rgb(TEXT))
            .cursor_pointer()
            .hover(|style| style.bg(rgb(HOVER)).border_color(rgb(LINE_STRONG)))
            .active(|style| style.bg(rgb(PRESSED))),
    )
}

/// Icon-only button.
pub fn icon_button(id: impl Into<SharedString>, glyph: &str, color: u32) -> Stateful<Div> {
    tabbable(
        div()
            .id(id.into())
            .size(px(28.))
            .flex_shrink_0()
            .rounded(px(7.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|style| style.bg(rgb(HOVER)))
            .active(|style| style.bg(rgb(PRESSED)))
            .child(icon(glyph, color, 15.)),
    )
}

/// One option of a set (segmented controls, presets, kind pickers).
pub fn choice(id: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    tabbable(
        div()
            .id(id.into())
            .h(px(26.))
            .px(px(10.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .text_size(px(12.))
            .font_weight(gpui::FontWeight::MEDIUM)
            .cursor_pointer()
            .border_1()
            .active(|style| style.bg(rgb(PRESSED)))
            .when(on, |chip| chip.bg(rgb(SELECTED)).border_color(rgb(LINE_STRONG)).text_color(rgb(TEXT)))
            .when(!on, |chip| {
                chip.border_color(rgb(LINE))
                    .text_color(rgb(DIM))
                    .hover(|style| style.bg(rgb(HOVER)).text_color(rgb(TEXT)))
            }),
    )
}

/// An on/off switch, drawn inside a clickable row.
pub fn toggle(on: bool) -> AnyElement {
    div()
        .w(px(32.))
        .h(px(18.))
        .flex_shrink_0()
        .rounded_full()
        .p(px(2.))
        .flex()
        .when(on, |track| track.justify_end().bg(rgb(ACCENT)))
        .when(!on, |track| track.bg(rgb(LINE_STRONG)))
        .child(crate::motion::slide_knob(div().size(px(14.)).rounded_full().bg(rgb(0xffffff)), on, 14.))
        .into_any_element()
}

/// A thin progress bar.
pub fn bar(fraction: f32, color: u32, width: f32, height: f32) -> Div {
    div()
        .w(px(width))
        .h(px(height))
        .flex_shrink_0()
        .rounded_full()
        .bg(rgb(LINE))
        .child(div().h_full().w(gpui::relative(fraction.clamp(0.02, 1.))).rounded_full().bg(rgb(color)))
}

/// Small label with an icon. `good` tints the icon with the accent.
pub fn chip(text: impl Into<SharedString>, glyph: &str, good: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .h(px(22.))
        .px(px(8.))
        .rounded(px(6.))
        .bg(rgb(RAISED))
        .border_1()
        .border_color(rgb(LINE))
        .text_size(px(11.))
        .text_color(rgb(DIM))
        .child(icon(glyph, if good { ACCENT_TEXT } else { MUTE }, 11.))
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

/// A tile with the first letter of the item title: a dark tint of a hue derived from the title,
/// with the letter in a light tint of the same hue.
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
        .rounded(px(size * 0.25))
        .flex()
        .items_center()
        .justify_center()
        .bg(hsla(hue, 0.42, 0.2, 1.))
        .text_size(px(size * 0.42))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(hsla(hue, 0.9, 0.8, 1.))
        .child(letter)
        .into_any_element()
}

/// A tile like [`monogram`] with the kind's glyph instead of a letter: servers, keys, wallets.
pub fn glyph_tile(glyph: &str, hue: f32, size: f32) -> AnyElement {
    div()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(size * 0.25))
        .flex()
        .items_center()
        .justify_center()
        .bg(hsla(hue, 0.42, 0.2, 1.))
        .child(
            gpui::svg()
                .path(format!("icons/{glyph}.svg"))
                .size(px((size * 0.46).round()))
                .text_color(hsla(hue, 0.9, 0.8, 1.)),
        )
        .into_any_element()
}

static ICONS: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/assets/icons");

pub struct Assets;

impl gpui::AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        // Ours are named `EyeOff.svg`; gpui-component's widgets ask for `eye-off.svg`.
        Ok(path
            .strip_prefix("icons/")
            .and_then(|name| ICONS.get_file(name).or_else(|| ICONS.get_file(pascal_case(name))))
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

/// `eye-off.svg` → `EyeOff.svg`
fn pascal_case(name: &str) -> String {
    name.split('-')
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map(|first| first.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default()
        })
        .collect()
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
