// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! In-memory file preview (images, PDF, text). Decrypted bytes never touch disk and are
//! dropped when the selection changes.

use keycove_i18n::{t, tr};
use super::VaultView;
use crate::theme::{self, DIM, MONO, MUTE, icon, px};
use gpui::prelude::*;
use gpui::{AnyElement, Context, ImageFormat, ObjectFit, Window, div, img};
use crate::theme::rgb;
use keycove_core::files::{self, FileKind};
use keycove_core::model::ItemKind;
use std::sync::Arc;

pub(super) enum Shown {
    Loading,
    Picture(Arc<gpui::Image>),
    Pdf(super::pdf_view::PdfView),
    /// Selectable text, and whether it was truncated.
    Text(gpui::Entity<gpui_component::input::InputState>, bool),
    Unsupported(&'static str),
}

pub(super) struct FilePreview {
    pub(super) file_id: String,
    pub(super) shown: Shown,
}

/// `files::kind_of`, but HEIC and TIFF count as other files: no decoder on desktop.
enum Kind {
    Picture(ImageFormat),
    Pdf,
    Text,
    Media,
    Other,
}

fn kind_of(name: &str, bytes: &[u8]) -> Kind {
    match files::kind_of(name, bytes) {
        FileKind::Image => match files::picture_format(name, bytes) {
            Some("png") => Kind::Picture(ImageFormat::Png),
            Some("jpg") => Kind::Picture(ImageFormat::Jpeg),
            Some("gif") => Kind::Picture(ImageFormat::Gif),
            Some("webp") => Kind::Picture(ImageFormat::Webp),
            Some("bmp") => Kind::Picture(ImageFormat::Bmp),
            _ => Kind::Other,
        },
        FileKind::Pdf => Kind::Pdf,
        FileKind::Text => Kind::Text,
        FileKind::Media => Kind::Media,
        FileKind::Other => Kind::Other,
    }
}

/// No eye button for video or audio. Other files are tried: only the bytes tell text apart.
pub(super) fn can_show(name: &str) -> bool {
    files::kind_of(name, &[]) != FileKind::Media
}

/// A small file can unpack to gigabytes, and pictures open by themselves.
fn affordable(format: ImageFormat, bytes: &[u8]) -> bool {
    use image::AnimationDecoder;
    const MAX_PIXELS: u64 = 80_000_000;
    let Some(room) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_dimensions().ok())
        .and_then(|(width, height)| MAX_PIXELS.checked_div((u64::from(width) * u64::from(height)).max(1)))
    else {
        return false;
    };
    match format {
        // Every frame is kept, at full size.
        ImageFormat::Gif => image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes))
            .is_ok_and(|decoder| decoder.into_frames().take(room as usize + 1).filter(Result::is_ok).count() as u64 <= room && room > 0),
        ImageFormat::Webp => room > 0 && !keycove_drive::site_icon::animated_webp(bytes),
        _ => room > 0,
    }
}

const UNREADABLE_PDF: &str = "This PDF can’t be read. It may be damaged or password-protected.";

impl VaultView {
    /// Decoded pictures go too: GPUI keeps them until told, past the lock.
    pub(super) fn close_preview(&mut self, cx: &mut Context<Self>) {
        match self.file_preview.take().map(|preview| preview.shown) {
            Some(Shown::Picture(image)) => image.remove_asset(cx),
            Some(Shown::Pdf(view)) => view.into_images().for_each(|image| image.remove_asset(cx)),
            _ => {}
        }
    }

    pub(super) fn view_file(&mut self, file_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_preview.as_ref().is_some_and(|preview| preview.file_id == file_id) {
            self.close_preview(cx);
            self.preview_dismissed = true;
        } else {
            self.open_preview(file_id, window, cx);
        }
        cx.notify();
    }

    pub(super) fn load_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, details)) = self.details.as_ref() else {
            return;
        };
        let is_file_item = self.vault().entry(*id).is_some_and(|entry| entry.overview.kind == ItemKind::Document);
        if !is_file_item || self.file_preview.is_some() || self.preview_dismissed {
            return;
        }
        if let Some(file_id) = details.files.first().map(|file| file.id.clone()) {
            self.open_preview(&file_id, window, cx);
        }
    }

    fn open_preview(&mut self, file_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, details)) = self.details.as_ref() else {
            return;
        };
        let id = *id;
        let Some(file) = details.files.iter().find(|file| file.id == file_id) else {
            return;
        };
        let bytes = match self.vault().file(id, file_id) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.notify_toast(tr!("Couldn’t open: {error}", error), cx);
                return;
            }
        };
        let shown = match kind_of(&file.name, bytes.expose()) {
            Kind::Picture(format) if !affordable(format, bytes.expose()) => {
                Shown::Unsupported("This picture is too large to show here. Save it to open it.")
            }
            Kind::Picture(format) => Shown::Picture(Arc::new(gpui::Image::from_bytes(format, bytes.expose().to_vec()))),
            Kind::Text => {
                let (text, cut) = files::preview_text(bytes.expose());
                let state = cx.new(|cx| {
                    let mut state = gpui_component::input::InputState::new(window, cx).auto_grow(1, 28).on_copy(crate::platform::copy_and_wipe);
                    state.set_value(text, window, cx);
                    state
                });
                Shown::Text(state, cut)
            }
            Kind::Pdf => {
                let data = zeroize::Zeroizing::new(bytes.expose().to_vec());
                let dark = self.pdf_dark;
                let task = cx.background_spawn(async move {
                    let result = super::pdf_view::render(&data, dark);
                    (result, data)
                });
                let wanted = file_id.to_owned();
                cx.spawn(async move |this, cx| {
                    let (result, data) = task.await;
                    let _ = this.update(cx, |this, cx| {
                        let Some(preview) = this.file_preview.as_mut().filter(|preview| preview.file_id == wanted) else {
                            return;
                        };
                        preview.shown = match result {
                            Some((pages, total)) => Shown::Pdf(super::pdf_view::PdfView::new(pages, total, dark, data, cx)),
                            None => Shown::Unsupported(UNREADABLE_PDF),
                        };
                        cx.notify();
                    });
                })
                .detach();
                Shown::Loading
            }
            Kind::Media => Shown::Unsupported("Videos and audio can’t be played here yet. Save the file to open it."),
            Kind::Other => Shown::Unsupported("This kind of file can’t be shown here. Save it to open it."),
        };
        self.file_preview = Some(FilePreview { file_id: file_id.to_owned(), shown });
    }

    pub(super) fn render_file_preview(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let preview = self.file_preview.as_ref()?;
        Some(match &preview.shown {
            Shown::Loading => note(div().child(t("Opening…"))),
            Shown::Picture(image) => div()
                .flex()
                .justify_center()
                .p(px(12.))
                .child(img(image.clone()).max_w_full().max_h(px(560.)).object_fit(ObjectFit::Contain).rounded(px(6.)))
                .into_any_element(),
            Shown::Pdf(view) => self.render_pdf(view, cx),
            Shown::Text(state, cut) => div()
                .p(px(12.))
                .child(
                    div()
                        .rounded(px(8.))
                        .bg(theme::sunken_fill())
                        .px(px(14.))
                        .py(px(12.))
                        .child(read_only(
                            state,
                            gpui_component::input::Input::new(state)
                                .disabled(true)
                                .appearance(false)
                                .p_0()
                                .font_family(MONO)
                                .text_size(px(12.5))
                                .line_height(px(19.)),
                        ))
                        .when(*cut, |text| {
                            text.child(
                                div()
                                    .mt(px(10.))
                                    .text_size(px(12.))
                                    .text_color(rgb(MUTE))
                                    .child(t("The file is longer; only its beginning is shown.")),
                            )
                        }),
                )
                .into_any_element(),
            Shown::Unsupported(reason) => note(div().flex().items_center().gap(px(8.)).child(icon("File", MUTE, 14.)).child(t(reason))),
        })
    }
}

fn note(content: gpui::Div) -> AnyElement {
    div().px(px(16.)).py(px(14.)).text_size(px(12.5)).text_color(rgb(DIM)).child(content).into_any_element()
}

/// Read-only but selectable: the input only extends a drag selection while focused, and a
/// disabled input can't take focus.
pub(super) fn read_only(state: &gpui::Entity<gpui_component::input::InputState>, input: gpui_component::input::Input) -> gpui::Div {
    let state = state.clone();
    div().w_full().child(input).on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
        state.update(cx, |state, cx| state.focus(window, cx));
    })
}

#[cfg(test)]
mod tests {
    use super::{Kind, can_show, kind_of};
    use gpui::ImageFormat;

    #[test]
    fn previews_only_what_the_desktop_can_draw() {
        assert!(matches!(kind_of("scan.PNG", &[]), Kind::Picture(ImageFormat::Png)));
        assert!(matches!(kind_of("photo.heic", &[]), Kind::Other));
        assert!(matches!(kind_of("page.tiff", b"II*\0rest"), Kind::Other));
        assert!(matches!(kind_of("notes", "ünlü\n".as_bytes()), Kind::Text));
        assert!(matches!(kind_of("film.mp4", &[]), Kind::Media));
        assert!(!can_show("song.mp3"));
        assert!(can_show("unknown.bin"));
    }
}
