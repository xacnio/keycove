//! The look of the app: accent colour and the picture or clouds behind the window.

use keycove_i18n::{t, tr};
use super::VaultView;
use super::settings_page::section;
use crate::theme::{self, Backdrop, MUTE, TEXT, Wallpaper, accent, icon, px};
use gpui::prelude::*;
use gpui::{
    AnyElement, Bounds, Context, DragMoveEvent, FontWeight, MouseButton, MouseDownEvent, PathPromptOptions, Pixels,
    SharedString, Window, canvas, div, relative, rgb,
};
use std::path::{Path, PathBuf};

/// Pictures larger than this are refused: a background has no use for more.
pub(super) const MAX_PICTURE: u64 = 25 * 1024 * 1024;
/// Chosen pictures are copied into the data folder with this prefix; the last one replaces the rest.
const CUSTOM_PREFIX: &str = "background-";

/// The tiles' size in the background picker.
const TILE_WIDTH: f32 = 132.;
const TILE_HEIGHT: f32 = 76.;

/// The background picture's two levels, each on a slider.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    Blur,
    Dim,
}

/// A slider's thumb being dragged.
struct LevelDrag(Level);

impl Render for LevelDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// The level under `x` on a slider drawn at `bounds`, in steps of 5.
fn level_at(bounds: Bounds<Pixels>, x: Pixels) -> Option<u8> {
    let width = bounds.size.width;
    if width <= gpui::px(0.) {
        return None;
    }
    let fraction = ((x - bounds.left()) / width).clamp(0., 1.);
    Some(((fraction * 20.).round() * 5.) as u8)
}

impl VaultView {
    fn set_level(&mut self, level: Level, value: u8, cx: &mut Context<Self>) {
        let now = match level {
            Level::Blur => self.settings.picture_blur,
            Level::Dim => self.settings.picture_dim,
        };
        if now == value {
            return;
        }
        // Part of the look, so it goes to the other devices too.
        self.set_setting(cx, |settings| {
            match level {
                Level::Blur => settings.picture_blur = value,
                Level::Dim => settings.picture_dim = value,
            }
            settings.look_changed_at = keycove_core::now_ms();
        });
        theme::set_picture_look(self.settings.picture_blur, self.settings.picture_dim);
        cx.refresh_windows();
    }

    fn set_accent(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.set_setting(cx, |settings| {
            settings.accent = id.to_owned();
            settings.look_changed_at = keycove_core::now_ms();
        });
        theme::set_accent(id);
        theme::apply_component_theme(cx);
        window.refresh();
        cx.refresh_windows();
    }

    fn set_wallpaper(&mut self, wallpaper: Wallpaper, window: &mut Window, cx: &mut Context<Self>) {
        let id = wallpaper.id();
        theme::set_backdrop(&id);
        self.set_setting(cx, |settings| {
            settings.backdrop = id;
            settings.look_changed_at = keycove_core::now_ms();
        });
        window.refresh();
        cx.refresh_windows();
    }

    fn choose_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Choose").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let copied = cx.background_executor().spawn(async move { copy_picture(&path) }).await;
            let _ = this.update_in(cx, |this, window, cx| match copied {
                Ok(name) => this.set_wallpaper(Wallpaper::Custom(name), window, cx),
                Err(error) => this.notify_toast(error, cx),
            });
        })
        .detach();
    }

    pub(super) fn render_accent(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = accent();
        let swatches = theme::ACCENTS.map(|(id, color)| {
            let on = color == current;
            theme::tabbable(div().id(SharedString::from(format!("accent-{id}"))))
                .size(px(30.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .border_2()
                .border_color(if on { rgb(TEXT) } else { gpui::Rgba { a: 0., ..rgb(TEXT) } })
                .child(
                    div()
                        .size(px(22.))
                        .rounded_full()
                        .bg(rgb(color))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(on, |dot| dot.child(icon("Check", 0xffffff, 12.))),
                )
                .hover(|style| style.border_color(theme::alpha(TEXT, 0.4)))
                .on_click(cx.listener(move |this, _, window, cx| this.set_accent(id, window, cx)))
        });
        section(
            "Palette",
            t("Accent colour"),
            t("Buttons, the selection, and highlights take this colour."),
            div().flex().flex_wrap().gap(px(6.)).children(swatches).into_any_element(),
        )
    }

    pub(super) fn render_look_sync(&self, cx: &mut Context<Self>) -> AnyElement {
        let on = self.settings.sync_look;
        theme::panel()
            .rounded(px(10.))
            .px(px(16.))
            .py(px(10.))
            .child(
                theme::tabbable(div().id("sync-look"))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .child(theme::toggle(on))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(t("Sync the look across devices")))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(MUTE))
                                    .child(t("Accent and background, the picture too, go to your other devices through Google Drive.")),
                            ),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_setting(cx, |settings| settings.sync_look = !settings.sync_look);
                        if this.settings.sync_look {
                            this.sync_now(cx);
                        }
                    })),
            )
            .into_any_element()
    }

    /// A slider from 0 to 100: click anywhere on it, or drag.
    fn level_slider(&self, level: Level, value: u8, cx: &mut Context<Self>) -> impl IntoElement {
        let track = match level {
            Level::Blur => self.settings_page.blur_track.clone(),
            Level::Dim => self.settings_page.dim_track.clone(),
        };
        let fraction = f32::from(value.min(100)) / 100.;
        const THUMB: f32 = 18.;
        div()
            .id(match level {
                Level::Blur => "level-blur",
                Level::Dim => "level-dim",
            })
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(24.))
            .flex()
            .items_center()
            .cursor_pointer()
            .child({
                let track = track.clone();
                canvas(move |bounds, _, _| track.set(bounds), |_, _, _, _| {}).absolute().inset_0()
            })
            .child(
                div()
                    .w_full()
                    .h(px(4.))
                    .rounded_full()
                    .bg(theme::alpha(TEXT, 0.12))
                    .child(div().h_full().w(relative(fraction)).rounded_full().bg(theme::accent_fill())),
            )
            .child(
                // The thumb's centre sits on the level; it stays inside at both ends.
                div()
                    .absolute()
                    .top(px((24. - THUMB) / 2.))
                    .left(relative(fraction))
                    .ml(px(-THUMB * fraction))
                    .size(px(THUMB))
                    .rounded_full()
                    // Filled circles, no border: GPUI smooths a fill's edge better than a ring's.
                    .bg(rgb(0xffffff))
                    .shadow(theme::accent_glow())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().size(px(8.)).rounded_full().bg(rgb(accent()))),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if let Some(value) = level_at(track.get(), event.position.x) {
                        this.set_level(level, value, cx);
                    }
                }),
            )
            .on_drag(LevelDrag(level), |drag, _, _, cx| cx.new(|_| LevelDrag(drag.0)))
            .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<LevelDrag>, _, cx| {
                if event.drag(cx).0 == level
                    && let Some(value) = level_at(event.bounds, event.event.position.x)
                {
                    this.set_level(level, value, cx);
                }
            }))
    }

    fn set_app_icon(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        // Kept on this device: the phone has its own.
        self.set_setting(cx, |settings| settings.app_icon = id.to_owned());
        crate::app_icon::set(id);
        crate::platform::set_window_icon(window);
        cx.refresh_windows();
    }

    pub(super) fn render_app_icon(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = crate::app_icon::current().id;
        let tiles = crate::app_icon::all().map(|app_icon| {
            let on = app_icon.id == current;
            let id = app_icon.id;
            div()
                .w(px(64.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .child(
                    theme::tabbable(div().id(SharedString::from(format!("app-icon-{id}"))))
                        .p(px(3.))
                        .rounded(px(16.))
                        .cursor_pointer()
                        .border_2()
                        .border_color(if on { rgb(accent()) } else { gpui::Rgba { a: 0., ..rgb(TEXT) } })
                        .hover(|style| style.border_color(theme::alpha(TEXT, 0.35)))
                        .child(gpui::img(gpui::ImageSource::Image(crate::app_icon::picture(app_icon))).size(px(48.)))
                        .on_click(cx.listener(move |this, _, window, cx| this.set_app_icon(id, window, cx))),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_center()
                        .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                        .text_color(rgb(if on { TEXT } else { MUTE }))
                        .child(crate::app_icon::label(id)),
                )
        });
        section(
            "Grid",
            t("App icon"),
            t("Shown on the window, the taskbar and the notification area. Pinned shortcuts and keycove.exe keep the default one."),
            div().flex().flex_wrap().gap(px(10.)).children(tiles).into_any_element(),
        )
    }

    pub(super) fn render_wallpaper(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = theme::wallpaper();
        let tile = |id: String, label: &'static str, preview: AnyElement, wallpaper: Wallpaper| {
            let on = wallpaper == current;
            div()
                .w(px(TILE_WIDTH))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    theme::tabbable(div().id(SharedString::from(format!("wallpaper-{id}"))))
                        .relative()
                        .w(px(TILE_WIDTH))
                        .h(px(TILE_HEIGHT))
                        .rounded(px(10.))
                        .overflow_hidden()
                        .cursor_pointer()
                        .border_2()
                        .border_color(if on { rgb(accent()) } else { gpui::Rgba { a: 0., ..rgb(TEXT) } })
                        .hover(|style| style.border_color(theme::alpha(TEXT, 0.35)))
                        .child(preview)
                        .on_click(cx.listener(move |this, _, window, cx| this.set_wallpaper(wallpaper.clone(), window, cx))),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                        .text_color(rgb(if on { TEXT } else { MUTE }))
                        .child(label),
                )
                .into_any_element()
        };
        let mut tiles: Vec<AnyElement> = Vec::new();
        for backdrop in Backdrop::ALL {
            let preview = div().size_full().bg(theme::sunken_fill()).child(div().size_full().bg(backdrop.swatch()));
            tiles.push(tile(backdrop.id().to_owned(), backdrop_label(backdrop), preview.into_any_element(), Wallpaper::Clouds(backdrop)));
        }
        for (name, label) in theme::PHOTOS {
            let wallpaper = Wallpaper::Photo(name);
            let preview = picture_preview(&wallpaper);
            tiles.push(tile(format!("photo-{name}"), t(label), preview, wallpaper));
        }
        if let Wallpaper::Custom(name) = &current {
            let preview = picture_preview(&current);
            tiles.push(tile(format!("custom-{name}"), t("Your picture"), preview, current.clone()));
        }
        tiles.push(
            div()
                .w(px(TILE_WIDTH))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    theme::tabbable(div().id("wallpaper-choose"))
                        .w(px(TILE_WIDTH))
                        .h(px(TILE_HEIGHT))
                        .rounded(px(10.))
                        .border_1()
                        .border_dashed()
                        .border_color(theme::alpha(TEXT, 0.2))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(4.))
                        .cursor_pointer()
                        .hover(|style| style.border_color(theme::alpha(TEXT, 0.45)).bg(theme::alpha(TEXT, 0.04)))
                        .child(icon("Plus", theme::DIM, 16.))
                        .on_click(cx.listener(|this, _, window, cx| this.choose_picture(window, cx))),
                )
                .child(div().text_size(px(11.5)).text_color(rgb(MUTE)).child(t("Choose a picture…")))
                .into_any_element(),
        );
        let picture = current.image().is_some();
        let level = |label: &'static str, level: Level, value: u8, cx: &mut Context<Self>| {
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .child(div().w(px(110.)).flex_shrink_0().text_size(px(12.5)).child(label))
                .child(self.level_slider(level, value, cx))
                .child(
                    div()
                        .w(px(40.))
                        .flex_shrink_0()
                        .text_right()
                        .text_size(px(12.))
                        .text_color(rgb(MUTE))
                        .child(tr!("{value}%", value)),
                )
        };
        let body = div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(div().flex().flex_wrap().gap(px(12.)).children(tiles))
            .when(picture, |body| {
                body.child(
                    div()
                        .pt(px(14.))
                        .border_t_1()
                        .border_color(theme::edge())
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .child(level(t("Blur"), Level::Blur, self.settings.picture_blur, cx))
                        .child(level(t("Darken"), Level::Dim, self.settings.picture_dim, cx)),
                )
            });
        section(
            "Image",
            t("Background"),
            t("Colour clouds, a picture that comes with Keycove, or one of your own. Pictures can be blurred and darkened so text stays readable."),
            body.into_any_element(),
        )
    }
}

fn picture_preview(wallpaper: &Wallpaper) -> AnyElement {
    match wallpaper.image() {
        Some(source) => gpui::img(source).size_full().object_fit(gpui::ObjectFit::Cover).into_any_element(),
        None => div().size_full().into_any_element(),
    }
}

fn backdrop_label(backdrop: Backdrop) -> &'static str {
    match backdrop {
        Backdrop::Violet => t("Violet"),
        Backdrop::Aurora => t("Aurora"),
        Backdrop::Ocean => t("Ocean"),
        Backdrop::Sunset => t("Sunset"),
        Backdrop::Forest => t("Forest"),
        Backdrop::Plain => t("Plain"),
    }
}

/// Copies a chosen picture into the data folder, under a new name so no stale copy is drawn, and
/// removes the one chosen before. Returns the new file name.
fn copy_picture(path: &Path) -> Result<String, String> {
    let size = std::fs::metadata(path).map_err(|error| tr!("Couldn’t read the picture: {error}", error))?.len();
    if size > MAX_PICTURE {
        return Err(t("That picture is too large. Choose one under 25 MB.").to_owned());
    }
    let bytes = std::fs::read(path).map_err(|error| tr!("Couldn’t read the picture: {error}", error))?;
    let extension = match image::guess_format(&bytes) {
        Ok(image::ImageFormat::Png) => "png",
        Ok(image::ImageFormat::Jpeg) => "jpg",
        Ok(image::ImageFormat::WebP) => "webp",
        Ok(image::ImageFormat::Bmp) => "bmp",
        Ok(image::ImageFormat::Gif) => "gif",
        _ => return Err(t("That file isn’t a picture Keycove can show. Choose a PNG, JPEG, WebP, BMP, or GIF.").to_owned()),
    };
    let name = format!("{CUSTOM_PREFIX}{}.{extension}", keycove_core::now_ms());
    store_picture(&name, &bytes)?;
    Ok(name)
}

/// Where chosen pictures are kept. Only Keycove writes here, one picture at a time.
fn backgrounds() -> PathBuf {
    crate::store::data_dir().join("backgrounds")
}

/// The custom picture `name` as it is on this device, if it is there.
pub(super) fn read_picture(name: &str) -> Option<Vec<u8>> {
    if !theme::is_plain_file_name(name) {
        return None;
    }
    std::fs::read(backgrounds().join(name)).ok()
}

/// Saves a picture under `name` in the backgrounds folder and removes the one kept before: only
/// the newest picture is kept. A picture from another device keeps its name, whatever prefix that
/// device gives it, so every other file goes.
pub(super) fn store_picture(name: &str, bytes: &[u8]) -> Result<(), String> {
    if !theme::is_plain_file_name(name) {
        return Err(tr!("Couldn’t save the picture: {error}", error = name));
    }
    let folder = backgrounds();
    std::fs::create_dir_all(&folder).map_err(|error| tr!("Couldn’t save the picture: {error}", error))?;
    crate::store::write_private(&folder.join(name), bytes).map_err(|error| tr!("Couldn’t save the picture: {error}", error))?;
    for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
        let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
        if is_file && entry.file_name().to_string_lossy() != name {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(())
}
