//! Colours and the shared building blocks.
//!
//! Dark surfaces with a cool indigo tint, separated by thin lines. Surfaces go from the window
//! background up through panels, fields and raised controls. The accent marks the primary action,
//! the selection and focus, with a soft gradient where it fills; each category has its own colour.
//!
//! Glass: soft colour clouds ([`aurora`]) lie behind the main window's content, and the side
//! panel and the panels over them are see-through with light edges. Where Windows frosts what is
//! behind the window (Acrylic, with "Transparency effects" on) the window's own fill is
//! see-through too. GPUI cannot blur behind a single element; the only blur is the system's.

use gpui::prelude::*;
use gpui::{
    AnyElement, Background, BoxShadow, Div, Hsla, Pixels, SharedString, Stateful, Svg, div, hsla, linear_color_stop,
    linear_gradient, point, rgb, svg,
};
use include_dir::{Dir, include_dir};
use std::borrow::Cow;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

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
pub const BG: u32 = 0x0d0d14;
pub const SIDEBAR: u32 = 0x13131d;
pub const PANEL: u32 = 0x161621;
pub const RAISED: u32 = 0x20202d;
/// Under the pointer while the button is held down.
pub const PRESSED: u32 = 0x302d4d;

// Lines.
pub const LINE: u32 = 0x282838;
pub const LINE_STRONG: u32 = 0x3a3a52;

// Text.
pub const TEXT: u32 = 0xf0f0f5;
pub const DIM: u32 = 0xacacc0;
pub const MUTE: u32 = 0x77778e;

// The accent, chosen in the settings: fills use `accent()`, text and small icons the lighter
// `accent_text()`. The others are worked out from it.
static ACCENT: AtomicU32 = AtomicU32::new(ACCENTS[0].1);

/// The accents to choose from: (settings id, colour).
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

/// Uses the accent with this settings id; an unknown id keeps the first.
pub fn set_accent(id: &str) {
    let color = ACCENTS.iter().find(|(known, _)| *known == id).map_or(ACCENTS[0].1, |(_, color)| *color);
    ACCENT.store(color, Ordering::Relaxed);
}

pub fn accent() -> u32 {
    ACCENT.load(Ordering::Relaxed)
}

/// The accent moved in hue, saturation and lightness, as a colour of its own.
fn shifted(hue: f32, saturation: f32, lightness: impl Fn(f32) -> f32) -> u32 {
    let base: Hsla = rgb(accent()).into();
    to_u32(hsla((base.h + hue).rem_euclid(1.), (base.s + saturation).clamp(0., 1.), lightness(base.l).clamp(0., 1.), 1.))
}

pub fn accent_hover() -> u32 {
    shifted(0., 0., |l| l + 0.05)
}

pub fn accent_pressed() -> u32 {
    shifted(0., 0., |l| l - 0.06)
}

/// Light enough to read on the dark surfaces.
pub fn accent_text() -> u32 {
    shifted(0., 0., |l| l.max(0.8))
}

/// Where the accent's gradient ends: a little further round the colour wheel.
pub fn accent_end() -> u32 {
    shifted(0.07, 0., |l| l)
}

fn to_u32(color: Hsla) -> u32 {
    let color: gpui::Rgba = color.into();
    let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u32;
    channel(color.r) << 16 | channel(color.g) << 8 | channel(color.b)
}
pub const ON_ACCENT: u32 = 0xffffff;

// States.
pub const SUCCESS: u32 = 0x3ecf8e;
pub const WARN: u32 = 0xf0b849;
pub const DANGER: u32 = 0xf2555a;
pub const LINK: u32 = 0x7aa7ff;

pub const MONO: &str = "Geist Mono";

/// The window: a faint indigo glow from the top left over the background.
pub fn backdrop() -> Background {
    if frosted() {
        linear_gradient(150., linear_color_stop(alpha(shifted(0., -0.4, |_| 0.15), 0.62), 0.), linear_color_stop(alpha(BG, 0.74), 0.6))
    } else {
        linear_gradient(150., linear_color_stop(rgb(shifted(0., -0.4, |_| 0.12)), 0.), linear_color_stop(rgb(BG), 0.55))
    }
}

static FROSTED: AtomicBool = AtomicBool::new(false);

/// Whether the system frosts what is behind the main window, so its own fill can be see-through.
pub fn set_frosted(on: bool) {
    FROSTED.store(on, Ordering::Relaxed);
}

fn frosted() -> bool {
    FROSTED.load(Ordering::Relaxed)
}

/// The title bar and the side panel: a pane of glass.
pub fn chrome_fill() -> Background {
    alpha(0xffffff, 0.035).into()
}

/// A sunken area inside a panel, darker than its surroundings.
pub fn sunken_fill() -> Background {
    hsla(0., 0., 0., 0.28).into()
}

/// The edge of a glass surface: a faint light line.
pub fn edge() -> Hsla {
    alpha(0xffffff, 0.08)
}

/// The window's backgrounds to choose from. All but `Plain` have clouds of colour for the glass.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Backdrop {
    /// The default: the accent and its violet end, the colours of the app icon.
    Violet,
    Aurora,
    Ocean,
    Sunset,
    Forest,
    Plain,
}

impl Backdrop {
    pub const ALL: [Backdrop; 6] = [Self::Violet, Self::Aurora, Self::Ocean, Self::Sunset, Self::Forest, Self::Plain];

    /// The id kept in the settings.
    pub fn id(self) -> &'static str {
        match self {
            Self::Violet => "violet",
            Self::Aurora => "aurora",
            Self::Ocean => "ocean",
            Self::Sunset => "sunset",
            Self::Forest => "forest",
            Self::Plain => "plain",
        }
    }

    pub fn from_id(id: &str) -> Backdrop {
        Self::ALL.into_iter().find(|backdrop| backdrop.id() == id).unwrap_or(Self::Violet)
    }

    /// (centre as a fraction of the window, radius in pixels, colour, strength at the centre)
    fn clouds(self) -> Vec<((f32, f32), f32, u32, f32)> {
        match self {
            // The accent and its violet end only, as the app icon has them.
            Self::Violet => vec![
                ((0.2, 0.0), 540., accent(), 0.40),
                ((0.85, 0.12), 460., accent_end(), 0.30),
                ((0.95, 1.0), 520., shifted(0.04, 0., |l| l * 0.8), 0.16),
                ((0.0, 0.92), 420., shifted(-0.06, 0., |l| l * 0.85), 0.20),
            ],
            // The accent's own colours.
            Self::Aurora => vec![
                ((0.22, 0.0), 520., accent(), 0.42),
                ((0.72, 0.28), 420., accent_end(), 0.22),
                ((0.98, 1.0), 560., 0x22c6e8, 0.18),
                ((0.0, 0.9), 420., shifted(-0.08, 0., |l| l), 0.22),
            ],
            Self::Ocean => vec![
                ((0.2, 0.0), 520., 0x2563eb, 0.40),
                ((0.75, 0.3), 440., 0x06b6d4, 0.24),
                ((0.98, 1.0), 560., 0x14b8a6, 0.22),
                ((0.0, 0.9), 420., 0x3b82f6, 0.22),
            ],
            Self::Sunset => vec![
                ((0.2, 0.0), 520., 0xf97316, 0.30),
                ((0.75, 0.25), 440., 0xec4899, 0.28),
                ((0.98, 1.0), 560., 0xa855f7, 0.26),
                ((0.0, 0.9), 420., 0xf43f5e, 0.18),
            ],
            Self::Forest => vec![
                ((0.2, 0.0), 520., 0x10b981, 0.32),
                ((0.75, 0.3), 440., 0x84cc16, 0.16),
                ((0.98, 1.0), 560., 0x0ea5e9, 0.20),
                ((0.0, 0.9), 420., 0x22c55e, 0.18),
            ],
            Self::Plain => Vec::new(),
        }
    }
}

/// The pictures that come with Keycove: (settings id and file name, label).
pub const PHOTOS: [(&str, &str); 4] = [
    ("nebula", "Nebula"),
    ("ocean", "Deep sea"),
    ("dusk", "Dusk"),
    ("aurora", "Northern lights"),
];

/// What lies behind the main window's content.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Wallpaper {
    Clouds(Backdrop),
    /// One of [`PHOTOS`], by id.
    Photo(&'static str),
    /// A picture the person chose, copied into the data folder under this file name.
    Custom(String),
}

impl Wallpaper {
    /// "aurora", "photo:nebula", "custom:background-…jpg": as the settings keep it.
    pub fn from_id(id: &str) -> Wallpaper {
        if let Some(name) = id.strip_prefix("photo:")
            && let Some((known, _)) = PHOTOS.iter().find(|(known, _)| *known == name)
        {
            return Self::Photo(known);
        }
        if let Some(name) = id.strip_prefix("custom:").filter(|name| is_plain_file_name(name)) {
            return Self::Custom(name.to_owned());
        }
        Self::Clouds(Backdrop::from_id(id))
    }

    pub fn id(&self) -> String {
        match self {
            Self::Clouds(backdrop) => backdrop.id().to_owned(),
            Self::Photo(name) => format!("photo:{name}"),
            Self::Custom(name) => format!("custom:{name}"),
        }
    }

    /// The picture, if it is one.
    pub fn image(&self) -> Option<gpui::ImageSource> {
        match self {
            Self::Clouds(_) => None,
            Self::Photo(name) => Some(SharedString::from(format!("backgrounds/{name}.jpg")).into()),
            Self::Custom(name) => Some(crate::store::data_dir().join("backgrounds").join(name).into()),
        }
    }
}

/// A file name with no folder in it, so a setting can never point outside the backgrounds folder.
pub fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\', ':']) && name != "." && name != ".."
}

static WALLPAPER: std::sync::RwLock<Option<Wallpaper>> = std::sync::RwLock::new(None);

pub fn set_backdrop(id: &str) {
    *WALLPAPER.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Wallpaper::from_id(id));
}

pub fn wallpaper() -> Wallpaper {
    WALLPAPER
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
        .unwrap_or(Wallpaper::Clouds(Backdrop::Violet))
}

/// How much a background picture is blurred and darkened, in percent; set from the settings.
static PICTURE_BLUR: AtomicU32 = AtomicU32::new(0);
static PICTURE_DIM: AtomicU32 = AtomicU32::new(DEFAULT_DIM as u32);
/// The veil's strength a fresh install starts with: what pictures always had.
pub const DEFAULT_DIM: u8 = 50;

pub fn set_picture_look(blur: u8, dim: u8) {
    PICTURE_BLUR.store(u32::from(blur.min(100)), Ordering::Relaxed);
    PICTURE_DIM.store(u32::from(dim.min(100)), Ordering::Relaxed);
}

/// The blurred pictures. GPUI cannot blur an image as it draws it, so a copy is made off the
/// main thread and drawn in its place. While a slider moves, one copy is made at a time, always
/// for the newest level, and the last one made stays on show meanwhile: the blur follows the
/// thumb instead of flashing back to the sharp picture.
struct BlurCache {
    /// The last copy made: for which picture (its id) and level.
    made: Option<(String, u32, std::sync::Arc<gpui::RenderImage>)>,
    /// The copy asked for next, when it differs from `made`.
    wanted: Option<(Wallpaper, u32)>,
    /// A copy is being made.
    busy: bool,
    /// The picture brought down to `BLUR_SIZE`, so each level only blurs.
    source: Option<(String, std::sync::Arc<image::RgbaImage>)>,
}

static BLURRED: std::sync::Mutex<BlurCache> =
    std::sync::Mutex::new(BlurCache { made: None, wanted: None, busy: false, source: None });

/// The picture's longer side is brought down to this before blurring: it is blurred anyway, and
/// a smaller one blurs quickly.
const BLUR_SIZE: u32 = 960;

/// The blurred picture to show for `blur`: the copy for that level when made, else the last copy
/// of this picture (while the new one is made), else `None`.
fn blurred_picture(chosen: &Wallpaper, blur: u32, cx: &mut gpui::App) -> Option<std::sync::Arc<gpui::RenderImage>> {
    let id = chosen.id();
    let mut cache = BLURRED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let shown = cache.made.as_ref().filter(|(made, _, _)| *made == id).map(|(_, _, image)| image.clone());
    let ready = cache.made.as_ref().is_some_and(|(made, level, _)| *made == id && *level == blur);
    if ready {
        cache.wanted = None;
    } else {
        cache.wanted = Some((chosen.clone(), blur));
        if !cache.busy {
            cache.busy = true;
            drop(cache);
            make_blurred(cx);
        }
    }
    shown
}

/// Makes the copies asked for, one after another, until the newest one asked for is made.
fn make_blurred(cx: &mut gpui::App) {
    cx.spawn(async move |cx| {
        loop {
            let (chosen, blur, source) = {
                let mut cache = BLURRED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                let Some((chosen, blur)) = cache.wanted.clone() else {
                    cache.busy = false;
                    return;
                };
                let id = chosen.id();
                let source = cache.source.as_ref().filter(|(made, _)| *made == id).map(|(_, small)| small.clone());
                (chosen, blur, source)
            };
            let job = chosen.clone();
            let made = cx
                .background_executor()
                .spawn(async move {
                    let small = match source {
                        Some(small) => small,
                        None => std::sync::Arc::new(small_picture(&picture_bytes(&job)?)?),
                    };
                    let image = blur_picture(&small, blur);
                    Some((small, image))
                })
                .await;
            let id = chosen.id();
            let old = {
                let mut cache = BLURRED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                // Asked for again meanwhile only if it moved on: otherwise done (made or not).
                if cache.wanted.as_ref().is_some_and(|(wanted, level)| wanted.id() == id && *level == blur) {
                    cache.wanted = None;
                }
                match made {
                    Some((small, image)) => {
                        cache.source = Some((id.clone(), small));
                        cache.made.replace((id, blur, std::sync::Arc::new(image)))
                    }
                    None => None,
                }
            };
            let _ = cx.update(|cx| {
                if let Some((_, _, old)) = old {
                    // Its texture would otherwise stay on the graphics card.
                    cx.drop_image(old, None);
                }
                cx.refresh_windows();
            });
        }
    })
    .detach();
}

/// The picture's file, from the app itself or the data folder.
fn picture_bytes(wallpaper: &Wallpaper) -> Option<Vec<u8>> {
    match wallpaper {
        Wallpaper::Clouds(_) => None,
        Wallpaper::Photo(name) => BACKGROUNDS.get_file(format!("{name}.jpg")).map(|file| file.contents().to_vec()),
        Wallpaper::Custom(name) => std::fs::read(crate::store::data_dir().join("backgrounds").join(name)).ok(),
    }
}

/// The picture brought down to `BLUR_SIZE`.
fn small_picture(bytes: &[u8]) -> Option<image::RgbaImage> {
    let picture = image::load_from_memory(bytes).ok()?;
    Some(picture.resize(BLUR_SIZE, BLUR_SIZE, image::imageops::FilterType::Triangle).into_rgba8())
}

/// `small` blurred by `blur` percent, ready for GPUI (which wants BGRA).
fn blur_picture(small: &image::RgbaImage, blur: u32) -> gpui::RenderImage {
    // At full strength the blur is about a twentieth of the picture's width.
    let mut blurred = image::imageops::fast_blur(small, blur as f32 * 0.45);
    for pixel in blurred.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    gpui::RenderImage::new(vec![image::Frame::new(blurred)])
}

/// Behind the main window's content: the chosen picture under a dark veil, or the clouds.
pub fn wallpaper_layer(cx: &mut gpui::App) -> AnyElement {
    let chosen = wallpaper();
    match (chosen.image(), &chosen) {
        (Some(source), _) => {
            let blur = PICTURE_BLUR.load(Ordering::Relaxed);
            // The sharp picture shows until the blurred one is ready.
            let source = match blur {
                0 => source,
                _ => blurred_picture(&chosen, blur, cx).map_or(source, gpui::ImageSource::Render),
            };
            let dim = PICTURE_DIM.load(Ordering::Relaxed) as f32 / 100.;
            // A covering picture is wider or taller than the window; clipped, or on Linux it spills
            // over the clear margin round the window that is there for its shadow.
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .child(gpui::img(source).absolute().inset_0().size_full().object_fit(gpui::ObjectFit::Cover))
                // The veil keeps text readable on a bright picture; a little darker at the bottom.
                .when(dim > 0., |layer| {
                    layer.child(div().absolute().inset_0().bg(linear_gradient(
                        180.,
                        linear_color_stop(hsla(0., 0., 0., dim * 0.84), 0.),
                        linear_color_stop(hsla(0., 0., 0., (dim * 1.16).min(1.)), 1.),
                    )))
                })
                .into_any_element()
        }
        (None, Wallpaper::Clouds(backdrop)) => aurora(*backdrop, None).into_any_element(),
        (None, _) => div().into_any_element(),
    }
}

/// Soft clouds of colour behind the main window's content, for the glass to show. Each is one
/// disc with a wide Gaussian blur, worked out in the shader in full precision. (Stacking many
/// faint rings instead rounds each to 8 bits on the way, and GPUs round differently: the same
/// backdrop came out orange on one machine and violet on another.)
///
/// With `reference`, the clouds are drawn for a window that wide and shrunk to fit: a preview.
fn aurora(backdrop: Backdrop, reference: Option<f32>) -> impl IntoElement {
    let clouds = backdrop.clouds();
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            // The clouds are bigger than the window; kept inside it, or on Linux they paint over
            // the clear margin round the window that is there for its shadow and resize handles.
            window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                let shrink = reference.map_or(1., |width| f32::from(bounds.size.width) / (width * scale()));
                for &((x, y), radius, color, strength) in &clouds {
                    let radius = radius * shrink;
                    let center = bounds.origin + point(bounds.size.width * x, bounds.size.height * y);
                    // A core a little over half the cloud's size, blurred (sigma) so that it fades
                    // out at about its radius, as the clouds always did.
                    let core = radius * 0.55;
                    let disc = gpui::Bounds::new(center - point(px(core), px(core)), gpui::size(px(2. * core), px(2. * core)));
                    window.paint_shadows(
                        disc,
                        gpui::Corners::all(px(core)),
                        &[BoxShadow {
                            color: alpha(color, strength),
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(radius * 0.25),
                            spread_radius: px(0.),
                        }],
                    );
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// A small picture of a backdrop as the window shows it, for the settings.
pub fn backdrop_preview(backdrop: Backdrop) -> AnyElement {
    div()
        .size_full()
        .relative()
        .bg(self::backdrop())
        .child(aurora(backdrop, Some(1100.)))
        .into_any_element()
}

/// The colours GPUI's components (text fields, menus) take from the theme, after the accent.
pub fn apply_component_theme(cx: &mut gpui::App) {
    let theme = gpui_component::Theme::global_mut(cx);
    theme.colors.ring = rgb(accent()).into();
    theme.colors.primary = rgb(accent()).into();
    theme.colors.primary_hover = rgb(accent_hover()).into();
    theme.colors.caret = rgb(accent_text()).into();
    theme.colors.selection = alpha(accent(), 0.35);
}

/// The accent as a fill: the primary button, badges.
pub fn accent_fill() -> Background {
    linear_gradient(120., linear_color_stop(rgb(accent()), 0.), linear_color_stop(rgb(accent_end()), 1.))
}

/// A selected row: the accent, strong at the left and fading out.
pub fn selected_fill() -> Background {
    linear_gradient(90., linear_color_stop(alpha(accent(), 0.30), 0.), linear_color_stop(alpha(accent(), 0.10), 1.))
}

/// A selected chip or row: the accent, faint.
pub fn selected() -> Hsla {
    alpha(accent(), 0.22)
}

/// Text fields and sunken spots: a darker tint of whatever is behind.
pub fn field() -> Hsla {
    hsla(0., 0., 0., 0.26)
}

/// Under the pointer: a lighter tint of whatever is behind.
pub fn hover() -> Hsla {
    alpha(0xffffff, 0.07)
}

/// Under the pointer while the button is held down.
pub fn pressed() -> Hsla {
    alpha(0xffffff, 0.11)
}

/// Raised controls (secondary buttons, chips) on glass.
pub fn raised() -> Hsla {
    alpha(0xffffff, 0.06)
}

/// A soft accent glow under the primary button.
pub fn accent_glow() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: alpha(accent(), 0.35),
        offset: point(px(0.), px(4.)),
        blur_radius: px(14.),
        spread_radius: px(-2.),
    }]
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

/// A card: a pane of glass with a light edge. Callers set the corner radius.
pub fn panel() -> Div {
    div()
        .bg(linear_gradient(180., linear_color_stop(alpha(0xffffff, 0.065), 0.), linear_color_stop(alpha(0xffffff, 0.03), 1.)))
        .border_1()
        .border_color(edge())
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

/// The app icon chosen in the settings.
pub fn logo_tile(size: f32) -> Div {
    let picture = crate::app_icon::picture(crate::app_icon::current());
    div()
        .size(px(size))
        .flex_shrink_0()
        .child(gpui::img(gpui::ImageSource::Image(picture)).size(px(size)))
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
    vec![ring(alpha(accent_text(), 1.), 3.5), ring(alpha(BG, 1.), 1.5)]
}

/// A row of a side menu: icon, label and room for a count, roomy like Shotcove's. The icon is
/// grey; only the chosen row takes the accent.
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
        .when(on, |row| row.bg(selected_fill()))
        .when(!on, |row| row.hover(|style| style.bg(hover()).text_color(rgb(TEXT))))
        .active(|style| style.bg(pressed()))
        .child(icon(glyph, if on { accent_text() } else { MUTE }, 15.))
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
            .bg(accent_fill())
            .shadow(accent_glow())
            .text_color(rgb(ON_ACCENT))
            .text_size(px(13.))
            .font_weight(gpui::FontWeight::MEDIUM)
            .cursor_pointer()
            .hover(|style| style.bg(linear_gradient(120., linear_color_stop(rgb(accent_hover()), 0.), linear_color_stop(rgb(0xb06ef5), 1.))))
            .active(|style| style.bg(rgb(accent_pressed())))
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
            .bg(raised())
            .border_1()
            .border_color(edge())
            .text_size(px(12.))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(rgb(TEXT))
            .cursor_pointer()
            .hover(|style| style.bg(hover()).border_color(rgb(LINE_STRONG)))
            .active(|style| style.bg(pressed())),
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
            .hover(|style| style.bg(hover()))
            .active(|style| style.bg(pressed()))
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
            .active(|style| style.bg(pressed()))
            .when(on, |chip| chip.bg(selected()).border_color(rgb(LINE_STRONG)).text_color(rgb(TEXT)))
            .when(!on, |chip| {
                chip.border_color(rgb(LINE))
                    .text_color(rgb(DIM))
                    .hover(|style| style.bg(hover()).text_color(rgb(TEXT)))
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
        .when(on, |track| track.justify_end().bg(accent_fill()))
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
        .bg(raised())
        .border_1()
        .border_color(rgb(LINE))
        .text_size(px(11.))
        .text_color(rgb(DIM))
        .child(icon(glyph, if good { accent_text() } else { MUTE }, 11.))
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

/// A stable hue for an item, from a well-mixed hash of its title (shared with the phone app).
pub fn hue_of(title: &str) -> f32 {
    keycove_core::tint::hue_of(title)
}

/// A tile with the first letter of the item title, for items without a picture of their own.
pub fn monogram(title: &str, size: f32) -> AnyElement {
    let letter: String = title
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "•".into());
    quiet_tile(size)
        .text_size(px(size * 0.42))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(DIM))
        .child(letter)
        .into_any_element()
}

/// A tile like [`monogram`] with the kind's glyph instead of a letter: servers, keys, wallets.
pub fn glyph_tile(glyph: &str, size: f32) -> AnyElement {
    quiet_tile(size).child(icon(glyph, DIM, (size * 0.46).round())).into_any_element()
}

/// The square behind a letter or a glyph: plain glass in one grey for every item, so colour in
/// the list comes only from real pictures (site icons, cards).
fn quiet_tile(size: f32) -> Div {
    div()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(size * 0.25))
        .flex()
        .items_center()
        .justify_center()
        .bg(raised())
        .border_1()
        .border_color(edge())
}

static ICONS: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/assets/icons");
static BACKGROUNDS: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/assets/backgrounds");

pub struct Assets;

impl gpui::AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        // Ours are named `EyeOff.svg`; gpui-component's widgets ask for `eye-off.svg`.
        if let Some(name) = path.strip_prefix("backgrounds/") {
            return Ok(BACKGROUNDS.get_file(name).map(|file| Cow::Borrowed(file.contents())));
        }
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
