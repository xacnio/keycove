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
    linear_gradient, point, svg,
};
use include_dir::{Dir, include_dir};
use keycove_core::look;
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

/// Dark (the default), light, or as the system has it; chosen in Settings › Appearance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    #[default]
    Dark,
    Light,
    System,
}

impl ThemeChoice {
    pub const ALL: [Self; 3] = [Self::Dark, Self::Light, Self::System];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => keycove_i18n::t("Dark"),
            Self::Light => keycove_i18n::t("Light"),
            Self::System => keycove_i18n::t("System default"),
        }
    }

    /// Whether this choice draws light, given whether the system is light.
    pub fn is_light(self, system_light: bool) -> bool {
        match self {
            Self::Dark => false,
            Self::Light => true,
            Self::System => system_light,
        }
    }
}

static LIGHT: AtomicBool = AtomicBool::new(false);

/// Draws the light theme from now on (or the dark one); the caller refreshes the windows.
pub fn set_light(on: bool) {
    LIGHT.store(on, Ordering::Relaxed);
}

pub fn is_light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}

static CHOICE: AtomicU32 = AtomicU32::new(0);

/// Keeps the person's choice; [`follow`] applies it.
pub fn set_choice(choice: ThemeChoice) {
    let index = ThemeChoice::ALL.iter().position(|known| *known == choice).unwrap_or(0);
    CHOICE.store(index as u32, Ordering::Relaxed);
}

pub fn theme_choice() -> ThemeChoice {
    ThemeChoice::ALL.get(CHOICE.load(Ordering::Relaxed) as usize).copied().unwrap_or_default()
}

/// Draws in the chosen theme (the system's, for "System default"): at start, when the choice
/// changes, and when the system switches between light and dark.
pub fn follow(window: &mut gpui::Window, cx: &mut gpui::App) {
    set_light(theme_choice().is_light(system_light(window)));
    apply_component_theme(cx);
    crate::platform::dark_frame(window);
    cx.refresh_windows();
}

/// Whether the system's apps are light (Windows: Settings › Personalisation › Colours).
pub fn system_light(window: &gpui::Window) -> bool {
    matches!(window.appearance(), gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight)
}

/// The palette below is the dark theme's. The light theme paints each of its colours as this.
const LIGHT_PALETTE: [(u32, u32); 14] = [
    (BG, 0xf1f1f6),
    (SIDEBAR, 0xeaeaf1),
    (PANEL, 0xfbfbfd),
    (RAISED, 0xffffff),
    (PRESSED, 0xdcd9f2),
    (LINE, 0xdadae4),
    (LINE_STRONG, 0xc2c2d0),
    (TEXT, 0x16161f),
    (DIM, 0x3c3c4f),
    (MUTE, 0x5c5c70),
    (SUCCESS, 0x12915a),
    (WARN, 0xb06a00),
    (DANGER, 0xd5353b),
    (LINK, 0x2563d6),
];

/// A colour of the palette as the current theme paints it; others stay as they are.
pub fn paint(color: u32) -> u32 {
    if !is_light() {
        return color;
    }
    LIGHT_PALETTE.iter().find(|(dark, _)| *dark == color).map_or(color, |(_, light)| *light)
}

/// `gpui::rgb` through the theme: every colour of the interface is drawn with this one.
pub fn rgb(color: u32) -> gpui::Rgba {
    gpui::rgb(paint(color))
}

/// A tint that stands out from the surface: light on the dark theme, dark on the light one
/// (edges, hover, faint marks).
pub fn ink(strength: f32) -> Hsla {
    if is_light() { hsla(0., 0., 0., strength * 0.7) } else { hsla(0., 0., 1., strength) }
}

/// The fill of a pane of glass: white, and thicker on the light theme, where glass is milky.
pub fn sheen(strength: f32) -> Hsla {
    if is_light() { hsla(0., 0., 1., (strength * 6.).min(0.75)) } else { hsla(0., 0., 1., strength) }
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
// `accent_text()`. The others are worked out from it in `keycove_core::look`, the same sums the
// phones use.
static ACCENT: AtomicU32 = AtomicU32::new(0);

/// Uses the accent with this settings id; an unknown id keeps the first.
pub fn set_accent(id: &str) {
    let known = look::known_accent(id);
    let index = look::ACCENTS.iter().position(|(id, _)| *id == known).unwrap_or(0);
    ACCENT.store(index as u32, Ordering::Relaxed);
}

/// The accent's settings id.
fn accent_id() -> &'static str {
    look::ACCENTS.get(ACCENT.load(Ordering::Relaxed) as usize).map_or(look::DEFAULT_ACCENT, |(id, _)| id)
}

pub fn accent() -> u32 {
    look::accent_rgb(accent_id())
}

/// The colours made from the accent, for the current theme.
fn palette() -> look::Palette {
    look::palette(accent_id(), is_light())
}

pub fn accent_hover() -> u32 {
    palette().accent_hover.hex()
}

pub fn accent_pressed() -> u32 {
    palette().accent_pressed.hex()
}

/// Light enough to read on the dark surfaces; dark enough on the light ones.
pub fn accent_text() -> u32 {
    palette().accent_text.hex()
}

/// Where the accent's gradient ends: a little further round the colour wheel.
pub fn accent_end() -> u32 {
    palette().accent_end.hex()
}

pub const ON_ACCENT: u32 = 0xffffff;

// States.
pub const SUCCESS: u32 = 0x3ecf8e;
pub const WARN: u32 = 0xf0b849;
pub const DANGER: u32 = 0xf2555a;
pub const LINK: u32 = 0x7aa7ff;

pub const MONO: &str = "Geist Mono";

/// The window: a faint glow of the accent from the top left over the background.
pub fn backdrop() -> Background {
    let glow = palette().glow.hex();
    if is_light() {
        return if frosted() {
            linear_gradient(150., linear_color_stop(alpha(glow, 0.7), 0.), linear_color_stop(alpha(BG, 0.8), 0.6))
        } else {
            linear_gradient(150., linear_color_stop(gpui::rgb(glow), 0.), linear_color_stop(rgb(BG), 0.55))
        };
    }
    if frosted() {
        // A touch lighter than the glow: the system's frosting under it darkens it.
        let tint = look::shift(accent(), 0., -0.4, |_| 0.15).hex();
        linear_gradient(150., linear_color_stop(alpha(tint, 0.62), 0.), linear_color_stop(alpha(BG, 0.74), 0.6))
    } else {
        linear_gradient(150., linear_color_stop(rgb(glow), 0.), linear_color_stop(rgb(BG), 0.55))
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

/// How far glass surfaces (cards, the side panel, the title bar) blur what is behind them.
pub const GLASS_BLUR: f32 = 20.;

/// The title bar and the side panel: a pane of glass.
pub fn chrome_fill() -> Background {
    sheen(0.035).into()
}

/// A sunken area inside a panel, darker than its surroundings.
pub fn sunken_fill() -> Background {
    if is_light() { hsla(0., 0., 0., 0.045).into() } else { hsla(0., 0., 0., 0.28).into() }
}

/// The edge of a glass surface: a faint light line.
pub fn edge() -> Hsla {
    if is_light() { hsla(0., 0., 0., 0.09) } else { alpha(0xffffff, 0.08) }
}

/// What lies behind the main window's content: colour clouds (all backdrops but "plain"), one of
/// the pictures that come with Keycove, or one of the person's own. Ids, tables and the reading
/// of the setting are `keycove_core::look`'s.
pub use look::Wallpaper;

/// The picture behind the window as drawn on the current theme: Keycove's own have a light
/// version for the light theme (a white veil over a dark picture only turns it grey).
#[derive(Clone, PartialEq, Eq, Debug)]
enum Picture {
    /// One that comes with Keycove, by its file name without `.jpg`.
    Bundled(String),
    /// One the person chose, by its file name in the profile's backgrounds folder.
    Own(String),
}

impl Picture {
    fn of(wallpaper: &Wallpaper) -> Option<Picture> {
        match wallpaper {
            Wallpaper::Clouds(_) => None,
            Wallpaper::Photo(id) => Some(Self::Bundled(look::photo_file(id, is_light()))),
            Wallpaper::Custom(name) => Some(Self::Own(name.clone())),
        }
    }

    /// Tells the pictures apart for the blurred copies (the light and the dark version too).
    fn key(&self) -> String {
        match self {
            Self::Bundled(file) => format!("photo:{file}"),
            Self::Own(name) => format!("custom:{name}"),
        }
    }

    fn source(&self) -> gpui::ImageSource {
        match self {
            Self::Bundled(file) => SharedString::from(format!("backgrounds/{file}.jpg")).into(),
            Self::Own(name) => crate::store::profile_dir().join("backgrounds").join(name).into(),
        }
    }

    /// The picture's file, from the app itself or the profile's folder.
    fn bytes(&self) -> Option<Vec<u8>> {
        match self {
            Self::Bundled(file) => BACKGROUNDS.get_file(format!("{file}.jpg")).map(|file| file.contents().to_vec()),
            Self::Own(name) => std::fs::read(crate::store::profile_dir().join("backgrounds").join(name)).ok(),
        }
    }
}

/// The picture of `wallpaper` as the current theme shows it, if it is one.
pub fn wallpaper_image(wallpaper: &Wallpaper) -> Option<gpui::ImageSource> {
    Picture::of(wallpaper).map(|picture| picture.source())
}

static WALLPAPER: std::sync::RwLock<Option<Wallpaper>> = std::sync::RwLock::new(None);

pub fn set_backdrop(id: &str) {
    *WALLPAPER.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(look::parse_wallpaper(id));
}

pub fn wallpaper() -> Wallpaper {
    WALLPAPER
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
        .unwrap_or(Wallpaper::Clouds(look::DEFAULT_BACKDROP))
}

/// How much a background picture is blurred and darkened, in percent; set from the settings.
static PICTURE_BLUR: AtomicU32 = AtomicU32::new(0);
static PICTURE_DIM: AtomicU32 = AtomicU32::new(look::DEFAULT_DIM as u32);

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
    wanted: Option<(Picture, u32)>,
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
fn blurred_picture(chosen: &Picture, blur: u32, cx: &mut gpui::App) -> Option<std::sync::Arc<gpui::RenderImage>> {
    let id = chosen.key();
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
                let id = chosen.key();
                let source = cache.source.as_ref().filter(|(made, _)| *made == id).map(|(_, small)| small.clone());
                (chosen, blur, source)
            };
            let job = chosen.clone();
            let made = cx
                .background_executor()
                .spawn(async move {
                    let small = match source {
                        Some(small) => small,
                        None => std::sync::Arc::new(small_picture(&job.bytes()?)?),
                    };
                    let image = blur_picture(&small, blur);
                    Some((small, image))
                })
                .await;
            let id = chosen.key();
            let old = {
                let mut cache = BLURRED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                // Asked for again meanwhile only if it moved on: otherwise done (made or not).
                if cache.wanted.as_ref().is_some_and(|(wanted, level)| wanted.key() == id && *level == blur) {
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
    match (Picture::of(&chosen), &chosen) {
        (Some(picture), _) => {
            let blur = PICTURE_BLUR.load(Ordering::Relaxed);
            // The sharp picture shows until the blurred one is ready.
            let source = match blur {
                0 => picture.source(),
                _ => blurred_picture(&picture, blur, cx).map_or_else(|| picture.source(), gpui::ImageSource::Render),
            };
            // The veil keeps text readable on a bright picture; a little thicker at the bottom,
            // white on the light theme (see `look::veil`).
            let dim = PICTURE_DIM.load(Ordering::Relaxed).min(100) as u8;
            let veil = look::veil(dim, is_light(), matches!(picture, Picture::Own(_)));
            // A covering picture is wider or taller than the window; clipped, or on Linux it spills
            // over the clear margin round the window that is there for its shadow.
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .child(gpui::img(source).absolute().inset_0().size_full().object_fit(gpui::ObjectFit::Cover))
                .when_some(veil, |layer, veil| {
                    let shade = veil.shade as f32;
                    layer.child(div().absolute().inset_0().bg(linear_gradient(
                        180.,
                        linear_color_stop(hsla(0., 0., shade, veil.top as f32), 0.),
                        linear_color_stop(hsla(0., 0., shade, veil.bottom as f32), 1.),
                    )))
                })
                .into_any_element()
        }
        (None, Wallpaper::Clouds(backdrop)) => aurora(backdrop).into_any_element(),
        (None, _) => div().into_any_element(),
    }
}

/// The clouds of `backdrop` for the current accent, as GPUI draws them: (centre as a fraction of
/// the window, radius in pixels, colour, strength at the centre). A touch softer on the light
/// theme, where they read as washes of colour.
fn clouds(backdrop: &str) -> Vec<((f32, f32), f32, u32, f32)> {
    let soften = if is_light() { 0.95 } else { 1. };
    look::clouds(backdrop, accent_id())
        .into_iter()
        .map(|cloud| ((cloud.x as f32, cloud.y as f32), cloud.radius as f32, cloud.color.hex(), cloud.strength as f32 * soften))
        .collect()
}

/// Soft clouds of colour behind the main window's content, for the glass to show. Each is one
/// disc with a wide Gaussian blur, worked out in the shader in full precision. (Stacking many
/// faint rings instead rounds each to 8 bits on the way, and GPUs round differently: the same
/// backdrop came out orange on one machine and violet on another.)
fn aurora(backdrop: &str) -> impl IntoElement {
    let clouds = clouds(backdrop);
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            // The clouds are bigger than the window; kept inside it, or on Linux they paint over
            // the clear margin round the window that is there for its shadow and resize handles.
            window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                for &((x, y), radius, color, strength) in &clouds {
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
///
/// GPUI cannot clip the clouds (shadows) to rounded corners, so here they are drawn into a small
/// picture instead, which it can round like the other tiles.
pub fn backdrop_preview(backdrop: &'static str, radius: f32) -> AnyElement {
    div()
        .size_full()
        .relative()
        .rounded(px(radius))
        .bg(self::backdrop())
        .when(!look::clouds(backdrop, accent_id()).is_empty(), |tile| {
            tile.child(
                gpui::img(gpui::ImageSource::Render(cloud_picture(backdrop)))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(px(radius)),
            )
        })
        .into_any_element()
}

/// The previews' pictures, by backdrop, theme and accent (the clouds follow both).
static CLOUD_PICTURES: std::sync::Mutex<Vec<(String, std::sync::Arc<gpui::RenderImage>)>> = std::sync::Mutex::new(Vec::new());

/// The clouds of `backdrop` as the window shows them (see [`aurora`]), for a window 1100 wide,
/// shrunk into a 264 × 152 picture with a clear ground.
fn cloud_picture(backdrop: &str) -> std::sync::Arc<gpui::RenderImage> {
    const WIDTH: u32 = 264;
    const HEIGHT: u32 = 152;
    let key = format!("{backdrop}:{}:{:06x}", is_light(), accent());
    let mut made = CLOUD_PICTURES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((_, picture)) = made.iter().find(|(made, _)| *made == key) {
        return picture.clone();
    }
    let shrink = WIDTH as f32 / look::CLOUD_WIDTH as f32;
    let clouds: Vec<_> = clouds(backdrop)
        .into_iter()
        .map(|((x, y), radius, color, strength)| {
            let radius = radius * shrink;
            let [_, r, g, b] = color.to_be_bytes().map(|channel| f32::from(channel) / 255.);
            // As the shader draws a shadow: a disc of the core's size blurred by sigma.
            ((x * WIDTH as f32, y * HEIGHT as f32), radius * 0.55, radius * 0.25, [r, g, b], strength)
        })
        .collect();
    let mut picture = image::RgbaImage::new(WIDTH, HEIGHT);
    for (px_x, px_y, pixel) in picture.enumerate_pixels_mut() {
        // Each cloud laid over the ones before, in premultiplied colour.
        let (mut color, mut cover) = ([0f32; 3], 0f32);
        for &((cx, cy), core, sigma, rgb, strength) in &clouds {
            let distance = ((px_x as f32 + 0.5 - cx).powi(2) + (px_y as f32 + 0.5 - cy).powi(2)).sqrt();
            let a = strength * 0.5 * (1. - erf((distance - core) / (std::f32::consts::SQRT_2 * sigma)));
            for channel in 0..3 {
                color[channel] = rgb[channel] * a + color[channel] * (1. - a);
            }
            cover = a + cover * (1. - a);
        }
        // GPUI wants BGRA, not premultiplied.
        let straight = |channel: f32| if cover > 0. { (channel / cover * 255.).round().clamp(0., 255.) as u8 } else { 0 };
        *pixel = image::Rgba([straight(color[2]), straight(color[1]), straight(color[0]), (cover * 255.).round() as u8]);
    }
    let picture = std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(picture)]));
    made.push((key, picture.clone()));
    picture
}

/// The error function (Abramowitz and Stegun 7.1.26: within 1.5e-7).
fn erf(x: f32) -> f32 {
    let t = 1. / (1. + 0.327_591_1 * x.abs());
    let poly = t * (0.254_829_6 + t * (-0.284_496_7 + t * (1.421_413_7 + t * (-1.453_152 + t * 1.061_405_4))));
    (1. - poly * (-x * x).exp()).copysign(x)
}

/// The colours GPUI's components (text fields, menus, scroll bars) take from the theme: at start,
/// and again when the theme or the accent changes.
pub fn apply_component_theme(cx: &mut gpui::App) {
    let mode = if is_light() { gpui_component::ThemeMode::Light } else { gpui_component::ThemeMode::Dark };
    if gpui_component::Theme::global(cx).mode != mode {
        gpui_component::Theme::change(mode, None, cx);
    }
    let theme = gpui_component::Theme::global_mut(cx);
    theme.font_family = "Geist".into();
    theme.font_size = gpui::px(16.);
    theme.radius = gpui::px(8.);
    theme.shadow = false;
    // Text fields use `background`; the window paints its own.
    theme.colors.background = field();
    theme.colors.popover = rgb(RAISED).into();
    theme.colors.foreground = rgb(TEXT).into();
    theme.colors.border = rgb(LINE).into();
    theme.colors.input = rgb(LINE).into();
    theme.colors.muted = raised();
    theme.colors.muted_foreground = rgb(MUTE).into();
    theme.colors.accent = hover();
    theme.colors.primary_foreground = rgb(ON_ACCENT).into();
    theme.colors.scrollbar = gpui::rgba(0x00000000).into();
    theme.colors.scrollbar_thumb = rgb(LINE_STRONG).into();
    theme.colors.scrollbar_thumb_hover = rgb(MUTE).into();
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
    if is_light() { hsla(0., 0., 1., 0.72) } else { hsla(0., 0., 0., 0.26) }
}

/// Under the pointer: a lighter tint of whatever is behind.
pub fn hover() -> Hsla {
    ink(0.07)
}

/// Under the pointer while the button is held down.
pub fn pressed() -> Hsla {
    ink(0.11)
}

/// Raised controls (secondary buttons, chips) on glass.
pub fn raised() -> Hsla {
    if is_light() { hsla(0., 0., 1., 0.75) } else { alpha(0xffffff, 0.06) }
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

/// How much floating panes (menus, dialogs, toasts) blur what is behind them.
pub const FLOAT_BLUR: f32 = 12.;
/// How much the veil under a dialog blurs the window.
pub const VEIL_BLUR: f32 = 10.;

/// A floating pane of frosted glass (menus, dialogs, toasts): what is behind shows through
/// blurred under a dark tint, so its text reads over anything. Callers set the corner radius.
/// Nothing should be layered inside it edge to edge: GPUI doesn't clip children to rounded
/// corners.
pub fn float_pane() -> Div {
    div()
        .backdrop_blur(px(FLOAT_BLUR))
        .bg(linear_gradient(180., linear_color_stop(alpha(RAISED, 0.55), 0.), linear_color_stop(alpha(RAISED, 0.45), 1.)))
        .border_1()
        .border_color(ink(0.12))
        .shadow(popover_shadow())
}

/// A list that drops down over the page (a select's choices): frosted glass like the component
/// menus, but thick enough that the text under it can't be read through its own.
pub fn menu_pane() -> Div {
    div()
        .backdrop_blur(px(FLOAT_BLUR))
        .bg(linear_gradient(180., linear_color_stop(alpha(RAISED, 0.9), 0.), linear_color_stop(alpha(RAISED, 0.82), 1.)))
        .border_1()
        .border_color(ink(0.12))
        .shadow(popover_shadow())
}

/// A small window of its own over other programs (quick search): the main window's backdrop, the
/// accent's glow over the background, nearly opaque. Nothing of Keycove is behind it to frost,
/// and it has to read over any desktop.
pub fn pop_up_fill() -> Background {
    let glow = palette().glow.hex();
    linear_gradient(150., linear_color_stop(alpha(glow, 0.97), 0.), linear_color_stop(alpha(BG, 0.97), 0.6))
}

/// Under that window's panel: short, so it fits in the see-through room around it.
pub fn pop_up_shadow() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: hsla(0., 0., 0., if is_light() { 0.18 } else { 0.45 }),
        offset: point(px(0.), px(3.)),
        blur_radius: px(12.),
        spread_radius: px(-1.),
    }]
}

/// Under a dialog: the window behind, out of focus under a dark veil. Covers its parent, and with
/// `over_title` the title bar above it too (a dialog inside the window's body), so the whole
/// window is frosted alike.
pub fn veil(over_title: bool) -> Div {
    div()
        .absolute()
        .top(px(if over_title { -40. } else { 0. }))
        .left_0()
        .right_0()
        .bottom_0()
        .backdrop_blur(px(VEIL_BLUR))
        .bg(alpha(BG, 0.55))
}

/// Dialogs and toasts float above the window; nothing else casts a shadow.
pub fn popover_shadow() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: hsla(0., 0., 0., if is_light() { 0.16 } else { 0.5 }),
        offset: point(px(0.), px(12.)),
        blur_radius: px(32.),
        spread_radius: px(0.),
    }]
}

/// A card: a pane of frosted glass with a light edge. Callers set the corner radius.
pub fn panel() -> Div {
    div()
        .backdrop_blur(px(GLASS_BLUR))
        .bg(linear_gradient(180., linear_color_stop(sheen(0.065), 0.), linear_color_stop(sheen(0.03), 1.)))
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

/// A two-tone picture of an item kind, for the new-item grid and empty lists. Tinted one colour
/// like `icon`, but its soft and strong areas come from the SVG's own opacity, so it reads as an
/// illustration rather than a flat glyph. `name` is the kind's id, as `item_kinds::id` gives it.
pub fn illustration(name: &str, color: u32, size: f32) -> Svg {
    svg()
        .path(format!("illustrations/{name}.svg"))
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
pub fn nav_row(id: impl Into<SharedString>, glyph: &str, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    nav_row_tinted(id, glyph, None, label, on)
}

/// [`nav_row`] whose icon keeps `tint` (a tag's colour), chosen or not, when given.
pub fn nav_row_tinted(id: impl Into<SharedString>, glyph: &str, tint: Option<u32>, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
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
        .child(icon(glyph, tint.unwrap_or(if on { accent_text() } else { MUTE }), 15.))
        .child(div().flex_1().min_w_0().child(label.into()))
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

/// A tile with the first letter of the item title, for items without a picture of their own:
/// the letter (`keycove_core::listing::initial`) in white on the item's colour
/// (`keycove_core::tint::tile_color`), as every app draws it.
pub fn monogram(kind: keycove_core::ItemKind, title: &str, size: f32) -> AnyElement {
    let letter = keycove_core::listing::initial(title).unwrap_or_else(|| "•".into());
    div()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(size * 0.25))
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(keycove_core::tint::tile_color(kind, title)))
        .text_size(px(size * 0.42))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(0xFFFFFF))
        .child(letter)
        .into_any_element()
}

/// A tile like [`monogram`] with the kind's glyph instead of a letter: servers, keys, wallets.
pub fn glyph_tile(glyph: &str, size: f32) -> AnyElement {
    quiet_tile(size).child(icon(glyph, DIM, (size * 0.46).round())).into_any_element()
}

/// The square behind a kind's glyph: plain glass in one grey for every item.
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
static ILLUSTRATIONS: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/assets/illustrations");
static BACKGROUNDS: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/assets/backgrounds");

pub struct Assets;

impl gpui::AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        // Ours are named `EyeOff.svg`; gpui-component's widgets ask for `eye-off.svg`.
        if let Some(name) = path.strip_prefix("backgrounds/") {
            return Ok(BACKGROUNDS.get_file(name).map(|file| Cow::Borrowed(file.contents())));
        }
        if let Some(name) = path.strip_prefix("illustrations/") {
            return Ok(ILLUSTRATIONS.get_file(name).map(|file| Cow::Borrowed(file.contents())));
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
