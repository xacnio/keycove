//! A file's contents shown in the details column: pictures, PDF pages and text. A file item shows
//! its file as soon as it is selected; a file added to another item shows when its eye button is
//! clicked. The bytes are decrypted in memory only and dropped when another item is selected;
//! nothing is written to disk.

use keycove_i18n::{t, tr};
use super::VaultView;
use crate::theme::{self, DIM, MONO, MUTE, icon, px};
use gpui::prelude::*;
use gpui::{AnyElement, Context, ImageFormat, ObjectFit, Window, div, img, rgb};
use keycove_core::model::ItemKind;
use std::sync::Arc;

/// Text beyond this is cut, so a large log stays quick to show.
const MAX_TEXT: usize = 256 * 1024;

pub(super) enum Shown {
    Loading,
    Picture(Arc<gpui::Image>),
    /// A PDF's pages, with their text selectable.
    Pdf(super::pdf_view::PdfView),
    /// The text, selectable, and whether it was cut.
    Text(gpui::Entity<gpui_component::input::InputState>, bool),
    /// Why it can't be shown here.
    Unsupported(&'static str),
}

pub(super) struct FilePreview {
    pub(super) file_id: String,
    pub(super) shown: Shown,
}

/// What a file is, by its name and first bytes.
enum Kind {
    Picture(ImageFormat),
    Pdf,
    Text,
    Media,
    Other,
}

fn kind_of(name: &str, bytes: &[u8]) -> Kind {
    let lower = name.to_lowercase();
    let ext = lower.rsplit_once('.').map(|(_, ext)| ext).unwrap_or_default();
    match ext {
        "png" => return Kind::Picture(ImageFormat::Png),
        "jpg" | "jpeg" => return Kind::Picture(ImageFormat::Jpeg),
        "gif" => return Kind::Picture(ImageFormat::Gif),
        "webp" => return Kind::Picture(ImageFormat::Webp),
        "bmp" => return Kind::Picture(ImageFormat::Bmp),
        "pdf" => return Kind::Pdf,
        "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" | "mp3" | "wav" | "m4a" | "ogg" | "flac" => return Kind::Media,
        _ => {}
    }
    if bytes.starts_with(b"%PDF") {
        return Kind::Pdf;
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        return Kind::Picture(ImageFormat::Png);
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Kind::Picture(ImageFormat::Jpeg);
    }
    if !bytes.is_empty() && is_text(bytes) {
        return Kind::Text;
    }
    Kind::Other
}

/// Valid UTF-8 (a character cut at the end of the sample allowed) without control bytes other
/// than line breaks, tabs and form feeds.
fn is_text(bytes: &[u8]) -> bool {
    const SAMPLE: usize = 64 * 1024;
    let sample = &bytes[..bytes.len().min(SAMPLE)];
    let valid = match std::str::from_utf8(sample) {
        Ok(_) => true,
        Err(error) => error.error_len().is_none() && bytes.len() > SAMPLE,
    };
    valid && !sample.iter().any(|b| *b < 0x20 && !matches!(b, b'\n' | b'\r' | b'\t' | 0x0c))
}

/// Whether a file of this name may be shown here; videos and audio aren't.
pub(super) fn can_show(name: &str) -> bool {
    !matches!(kind_of(name, &[]), Kind::Media)
}

const UNREADABLE_PDF: &str = "This PDF can’t be read. It may be damaged or password-protected.";

impl VaultView {
    /// Shows a file of the selected item in the details, or hides it when it is already shown.
    pub(super) fn view_file(&mut self, file_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_preview.as_ref().is_some_and(|preview| preview.file_id == file_id) {
            self.file_preview = None;
            self.preview_dismissed = true;
        } else {
            self.open_preview(file_id, window, cx);
        }
        cx.notify();
    }

    /// A selected file item shows its file without being asked.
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
            Kind::Picture(format) => Shown::Picture(Arc::new(gpui::Image::from_bytes(format, bytes.expose().to_vec()))),
            Kind::Text => {
                let cut = bytes.len() > MAX_TEXT;
                let text = String::from_utf8_lossy(&bytes.expose()[..bytes.len().min(MAX_TEXT)]).into_owned();
                let state = cx.new(|cx| {
                    let mut state = gpui_component::input::InputState::new(window, cx).auto_grow(1, 28);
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
                        // Only if the same file is still waiting for it.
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

    /// The shown file, as a row of the files group.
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

/// A read-only text field whose text can still be selected with the mouse and copied: the
/// component only extends a drag selection while focused, and a disabled field doesn't take
/// focus on its own.
pub(super) fn read_only(state: &gpui::Entity<gpui_component::input::InputState>, input: gpui_component::input::Input) -> gpui::Div {
    let state = state.clone();
    div().w_full().child(input).on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
        state.update(cx, |state, cx| state.focus(window, cx));
    })
}
