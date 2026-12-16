//! The look of the app: accent colour and the picture or clouds behind the window.

use keycove_i18n::{t, tr};
use super::VaultView;
use super::settings_page::section;
use crate::theme::{self, Backdrop, MUTE, TEXT, Wallpaper, accent, icon, px};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, PathPromptOptions, SharedString, Window, div, rgb};
use std::path::{Path, PathBuf};

/// Pictures larger than this are refused: a background has no use for more.
pub(super) const MAX_PICTURE: u64 = 25 * 1024 * 1024;
/// Chosen pictures are copied into the data folder with this prefix; the last one replaces the rest.
const CUSTOM_PREFIX: &str = "background-";

/// The tiles' size in the background picker.
const TILE_WIDTH: f32 = 132.;
const TILE_HEIGHT: f32 = 76.;

impl VaultView {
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
        section(
            "Image",
            t("Background"),
            t("Colour clouds, a picture that comes with Keycove, or one of your own. Pictures are darkened so text stays readable."),
            div().flex().flex_wrap().gap(px(12.)).children(tiles).into_any_element(),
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
