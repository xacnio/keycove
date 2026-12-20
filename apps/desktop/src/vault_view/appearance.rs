//! The look of the app: accent colour and the picture or clouds behind the window.

use keycove_i18n::{t, tr};
use super::VaultView;
use super::settings_page::section;
use crate::theme::{self, MUTE, TEXT, Wallpaper, accent, icon, px};
use keycove_core::look::{self, PictureKind};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, PathPromptOptions, SharedString, Window, div};
use crate::theme::rgb;
use std::path::{Path, PathBuf};

/// The tiles' size in the background picker.
const TILE_WIDTH: f32 = 132.;
const TILE_HEIGHT: f32 = 76.;

/// The background picture's two levels, each on a slider.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    Blur,
    Dim,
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

    fn set_theme(&mut self, choice: theme::ThemeChoice, window: &mut Window, cx: &mut Context<Self>) {
        self.set_setting(cx, |settings| settings.theme = choice);
        theme::set_choice(choice);
        theme::follow(window, cx);
    }

    /// Dark, light, or as the system has it.
    pub(super) fn render_theme(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = self.settings.theme;
        let pick = self.select_field(
            "theme",
            theme::ThemeChoice::ALL.iter().map(|&choice| (choice, choice.label().into())).collect(),
            current,
            |view, choice, window, cx| view.set_theme(choice, window, cx),
            cx,
        );
        section(
            "Monitor",
            t("Theme"),
            t("Dark, light, or the same as your system’s apps."),
            div().flex().child(pick).into_any_element(),
        )
    }

    pub(super) fn render_accent(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = accent();
        let swatches = look::ACCENTS.map(|(id, color)| {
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
                                    .child(t("Accent and background, the picture too, go to your other devices through sync.")),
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

    /// Whether the item lists put a site's logins under one row that opens (kept on this device).
    pub(super) fn render_group_sites(&self, cx: &mut Context<Self>) -> AnyElement {
        let on = self.settings.group_sites;
        theme::panel()
            .rounded(px(10.))
            .px(px(16.))
            .py(px(10.))
            .child(
                theme::tabbable(div().id("group-sites"))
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
                            .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(t("Group accounts of the same site")))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(MUTE))
                                    .child(t("A site’s logins sit under one row in the lists; open it to see each account.")),
                            ),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_setting(cx, |settings| settings.group_sites = !settings.group_sites);
                        this.select_first_visible(cx);
                    })),
            )
            .into_any_element()
    }

    /// A slider from 0 to 100 in steps of 5: click anywhere on it, drag, or use the arrow keys.
    fn level_slider(&self, level: Level, value: u8, cx: &mut Context<Self>) -> impl IntoElement {
        let (id, track) = match level {
            Level::Blur => ("level-blur", &self.settings_page.blur_track),
            Level::Dim => ("level-dim", &self.settings_page.dim_track),
        };
        crate::slider::slider(id, (u32::from(value.min(100)) + 2) / 5, 20, track, cx, move |this: &mut Self, step, _, cx| {
            this.set_level(level, (step * 5) as u8, cx);
        })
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
        for backdrop in look::BACKDROPS {
            let preview = theme::backdrop_preview(backdrop, 8.);
            tiles.push(tile(backdrop.to_owned(), backdrop_label(backdrop), preview, Wallpaper::Clouds(backdrop)));
        }
        for (name, label) in look::PHOTOS {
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
        let picture = !matches!(current, Wallpaper::Clouds(_));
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
                        .child(level(if theme::is_light() { t("Lighten") } else { t("Darken") }, Level::Dim, self.settings.picture_dim, cx)),
                )
            });
        section(
            "Image",
            t("Background"),
            if theme::is_light() {
                t("Colour clouds, a picture that comes with Keycove, or one of your own. Pictures can be blurred and lightened so text stays readable.")
            } else {
                t("Colour clouds, a picture that comes with Keycove, or one of your own. Pictures can be blurred and darkened so text stays readable.")
            },
            body.into_any_element(),
        )
    }
}

fn picture_preview(wallpaper: &Wallpaper) -> AnyElement {
    match theme::wallpaper_image(wallpaper) {
        // GPUI does not clip a picture to its parent's rounded corners: rounded itself, to fit
        // inside the tile's 2 px border.
        Some(source) => gpui::img(source).size_full().rounded(px(8.)).object_fit(gpui::ObjectFit::Cover).into_any_element(),
        None => div().size_full().into_any_element(),
    }
}

/// The name the settings show for one of `look::BACKDROPS`.
fn backdrop_label(backdrop: &str) -> &'static str {
    match backdrop {
        "violet" => t("Violet"),
        "aurora" => t("Aurora"),
        "ocean" => t("Ocean"),
        "sunset" => t("Sunset"),
        "forest" => t("Forest"),
        _ => t("Plain"),
    }
}

/// Copies a chosen picture into the data folder, under a new name so no stale copy is drawn, and
/// removes the one chosen before. Returns the new file name.
fn copy_picture(path: &Path) -> Result<String, String> {
    let size = std::fs::metadata(path).map_err(|error| tr!("Couldn’t read the picture: {error}", error))?.len();
    if size > look::MAX_PICTURE {
        return Err(t("That picture is too large. Choose one under 25 MB.").to_owned());
    }
    let bytes = std::fs::read(path).map_err(|error| tr!("Couldn’t read the picture: {error}", error))?;
    // HEIC (an iPhone's photos) is a picture the phones show, but the desktop can't decode it.
    let extension = match look::picture_kind(&bytes) {
        Some(PictureKind::Heic) | None => {
            return Err(t("That file isn’t a picture Keycove can show. Choose a PNG, JPEG, WebP, BMP, or GIF.").to_owned());
        }
        Some(kind) => kind.extension(),
    };
    let name = format!("{}{}.{extension}", look::CUSTOM_PICTURE_PREFIX, keycove_core::now_ms());
    store_picture(&crate::store::profile_dir(), &name, &bytes)?;
    Ok(name)
}

/// Where chosen pictures are kept, in the folder of the profile whose look it is. Only Keycove
/// writes here, one picture at a time.
fn backgrounds(profile: &std::path::Path) -> PathBuf {
    profile.join("backgrounds")
}

/// The custom picture `name` as it is in `profile`'s folder, if it is there.
pub(super) fn read_picture(profile: &std::path::Path, name: &str) -> Option<Vec<u8>> {
    if !look::is_plain_file_name(name) {
        return None;
    }
    std::fs::read(backgrounds(profile).join(name)).ok()
}

/// Saves a picture under `name` in the backgrounds folder and removes the one kept before: only
/// the newest picture is kept. A picture from another device keeps its name, whatever prefix that
/// device gives it, so every other file goes.
pub(super) fn store_picture(profile: &std::path::Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    if !look::is_plain_file_name(name) {
        return Err(tr!("Couldn’t save the picture: {error}", error = name));
    }
    let folder = backgrounds(profile);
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
