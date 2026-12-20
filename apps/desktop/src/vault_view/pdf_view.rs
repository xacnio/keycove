//! PDF pages in the details column, with their text selectable: each page is drawn to a picture,
//! and the position and text of every character on it are read as well, so a drag over the
//! picture selects the characters under it, like in a PDF reader. The selection is copied with
//! Ctrl+C (Cmd+C on macOS) or the Copy button, through the clipboard protections.

use keycove_i18n::{t, tr};
use super::VaultView;
use crate::theme::{self, DIM, MUTE, icon, px};
use gpui::prelude::*;
use gpui::{AnyElement, Bounds, Context, CursorStyle, FocusHandle, ImageFormat, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, Pixels, Point, Window, canvas, div, img, relative};
use crate::theme::rgb;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// At most this many pages are drawn.
pub(super) const MAX_PAGES: usize = 40;

pub(super) struct PdfPage {
    /// The page as printed, and in the dark look; each made when first wanted.
    light: Option<Arc<gpui::Image>>,
    dark: Option<Arc<gpui::Image>>,
    /// Width over height.
    ratio: f32,
    chars: Vec<keycove_pdf::Char>,
}

/// A caret position: page, and the index of the character it stands before.
type Spot = (usize, usize);

pub(super) struct PdfView {
    pages: Vec<PdfPage>,
    total: usize,
    /// The file, kept while shown to draw the pages in the other look when it is switched.
    bytes: Arc<zeroize::Zeroizing<Vec<u8>>>,
    /// The other look is being drawn.
    switching: bool,
    anchor: Option<Spot>,
    focus_spot: Option<Spot>,
    dragging: bool,
    /// Where each page was last drawn, to find the character under the pointer.
    bounds: Rc<RefCell<Vec<Option<Bounds<Pixels>>>>>,
    focus: FocusHandle,
}

/// Draws the pages about 1400 px wide, so they stay sharp on high-DPI screens; see
/// [`keycove_pdf::render`]. Runs off the main thread.
pub(super) fn render(bytes: &[u8], dark: bool) -> Option<(Vec<keycove_pdf::Page>, usize)> {
    keycove_pdf::render(bytes, 0..MAX_PAGES, 1400., dark)
}

impl PdfView {
    pub(super) fn new(
        rendered: Vec<keycove_pdf::Page>,
        total: usize,
        dark: bool,
        bytes: zeroize::Zeroizing<Vec<u8>>,
        cx: &mut Context<VaultView>,
    ) -> Self {
        let pages: Vec<PdfPage> = rendered
            .into_iter()
            .map(|page| {
                let image = Some(Arc::new(gpui::Image::from_bytes(ImageFormat::Png, page.png)));
                let (light, dark) = if dark { (None, image) } else { (image, None) };
                PdfPage { light, dark, ratio: page.ratio, chars: page.chars }
            })
            .collect();
        let count = pages.len();
        PdfView {
            pages,
            total,
            bytes: Arc::new(bytes),
            switching: false,
            anchor: None,
            focus_spot: None,
            dragging: false,
            bounds: Rc::new(RefCell::new(vec![None; count])),
            focus: cx.focus_handle(),
        }
    }

    fn has_text(&self) -> bool {
        self.pages.iter().any(|page| !page.chars.is_empty())
    }

    /// The selection, ordered.
    fn range(&self) -> Option<(Spot, Spot)> {
        let (anchor, focus) = (self.anchor?, self.focus_spot?);
        (anchor != focus).then(|| if anchor < focus { (anchor, focus) } else { (focus, anchor) })
    }

    fn text_between(&self, (start, end): (Spot, Spot)) -> String {
        let chars: Vec<&[keycove_pdf::Char]> = self.pages.iter().map(|page| page.chars.as_slice()).collect();
        keycove_pdf::text_between(&chars, start, end)
    }

    fn selected_text(&self) -> Option<String> {
        self.range().map(|range| self.text_between(range)).filter(|text| !text.trim().is_empty())
    }

    fn all_text(&self) -> String {
        let last = self.pages.len().saturating_sub(1);
        let end = self.pages.last().map_or(0, |page| page.chars.len());
        self.text_between(((0, 0), (last, end)))
    }

    /// The page under a window position, or the nearest one, and the position as fractions of it.
    fn page_at(&self, position: Point<Pixels>) -> Option<(usize, f32, f32)> {
        let bounds = self.bounds.borrow();
        let mut best: Option<(usize, f32, Bounds<Pixels>)> = None;
        for (index, bounds) in bounds.iter().enumerate() {
            let Some(bounds) = bounds else { continue };
            let top = f32::from(bounds.origin.y);
            let bottom = top + f32::from(bounds.size.height);
            let y = f32::from(position.y);
            let distance = if y < top { top - y } else if y > bottom { y - bottom } else { 0. };
            if best.as_ref().is_none_or(|(_, best, _)| distance < *best) {
                best = Some((index, distance, *bounds));
            }
        }
        let (index, _, bounds) = best?;
        let x = (f32::from(position.x) - f32::from(bounds.origin.x)) / f32::from(bounds.size.width).max(1.);
        let y = (f32::from(position.y) - f32::from(bounds.origin.y)) / f32::from(bounds.size.height).max(1.);
        Some((index, x.clamp(0., 1.), y.clamp(0., 1.)))
    }

    fn spot_at(&self, page: usize, x: f32, y: f32) -> Spot {
        let page_data = &self.pages[page];
        (page, keycove_pdf::spot_at(&page_data.chars, page_data.ratio, x, y))
    }

    /// The word around a position, for a double-click.
    fn word_at(&self, (page, at): Spot) -> (Spot, Spot) {
        let word = keycove_pdf::word_at(&self.pages[page].chars, at);
        ((page, word.start), (page, word.end))
    }

    /// The line around a position, for a triple-click.
    fn line_at(&self, (page, at): Spot) -> (Spot, Spot) {
        let line = keycove_pdf::line_at(&self.pages[page].chars, at);
        ((page, line.start), (page, line.end))
    }
}

impl VaultView {
    fn pdf_mut(&mut self) -> Option<&mut PdfView> {
        match &mut self.file_preview.as_mut()?.shown {
            super::file_preview::Shown::Pdf(view) => Some(view),
            _ => None,
        }
    }

    fn pdf_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.pdf_mut() else { return };
        window.focus(&view.focus);
        let Some((page, x, y)) = view.page_at(event.position) else { return };
        let spot = view.spot_at(page, x, y);
        match event.click_count {
            2 => {
                let (start, end) = view.word_at(spot);
                view.anchor = Some(start);
                view.focus_spot = Some(end);
            }
            count if count >= 3 => {
                let (start, end) = view.line_at(spot);
                view.anchor = Some(start);
                view.focus_spot = Some(end);
            }
            _ => {
                if !(event.modifiers.shift && view.anchor.is_some()) {
                    view.anchor = Some(spot);
                }
                view.focus_spot = Some(spot);
                view.dragging = true;
            }
        }
        cx.notify();
    }

    fn pdf_mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(view) = self.pdf_mut() else { return };
        if !view.dragging || event.pressed_button != Some(MouseButton::Left) {
            view.dragging = false;
            return;
        }
        if let Some((page, x, y)) = view.page_at(event.position) {
            let spot = view.spot_at(page, x, y);
            if view.focus_spot != Some(spot) {
                view.focus_spot = Some(spot);
                cx.notify();
            }
        }
    }

    fn pdf_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        let shortcut = if cfg!(target_os = "macos") { keys.modifiers.platform } else { keys.modifiers.control && !keys.modifiers.alt };
        if !shortcut {
            if keys.key == "escape"
                && let Some(view) = self.pdf_mut()
                && view.range().is_some()
            {
                view.anchor = None;
                view.focus_spot = None;
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        match keys.key.as_str() {
            "c" => {
                cx.stop_propagation();
                self.copy_pdf_selection(cx);
            }
            "a" => {
                cx.stop_propagation();
                if let Some(view) = self.pdf_mut() {
                    let last = view.pages.len().saturating_sub(1);
                    let end = view.pages.last().map_or(0, |page| page.chars.len());
                    view.anchor = Some((0, 0));
                    view.focus_spot = Some((last, end));
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    /// Switches PDFs between the dark look and the page as printed, drawing the pages again in the
    /// other look the first time.
    fn toggle_pdf_dark(&mut self, cx: &mut Context<Self>) {
        self.pdf_dark = !self.pdf_dark;
        let dark = self.pdf_dark;
        let Some(file_id) = self.file_preview.as_ref().map(|preview| preview.file_id.clone()) else { return };
        let Some(view) = self.pdf_mut() else { return };
        let missing = view.pages.iter().any(|page| if dark { page.dark.is_none() } else { page.light.is_none() });
        if missing && !view.switching {
            view.switching = true;
            let bytes = view.bytes.clone();
            let task = cx.background_spawn(async move { render(&bytes, dark) });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |this, cx| {
                    if this.file_preview.as_ref().is_none_or(|preview| preview.file_id != file_id) {
                        return;
                    }
                    let Some(view) = this.pdf_mut() else { return };
                    view.switching = false;
                    for (page, drawn) in view.pages.iter_mut().zip(result.map(|(pages, _)| pages).unwrap_or_default()) {
                        let image = Some(Arc::new(gpui::Image::from_bytes(ImageFormat::Png, drawn.png)));
                        if dark {
                            page.dark = image;
                        } else {
                            page.light = image;
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn copy_pdf_selection(&mut self, cx: &mut Context<Self>) {
        let Some(text) = self.pdf_mut().and_then(|view| view.selected_text()) else { return };
        self.copy_plain(&text, t("Text"), cx);
    }

    fn copy_pdf_all(&mut self, cx: &mut Context<Self>) {
        let Some(text) = self.pdf_mut().map(|view| view.all_text()) else { return };
        if !text.trim().is_empty() {
            self.copy_plain(&text, t("Text"), cx);
        }
    }

    /// Copies with the clipboard protections, without marking the item as used.
    fn copy_plain(&mut self, text: &str, what: &str, cx: &mut Context<Self>) {
        let seconds = self.copy_and_clear(text, cx);
        self.notify_toast(tr!("{what} copied · Clipboard clears in {seconds} sec", what, seconds), cx);
    }

    pub(super) fn render_pdf(&self, view: &PdfView, cx: &mut Context<Self>) -> AnyElement {
        let range = view.range();
        let has_text = view.has_text();
        // In a narrow detail the buttons go under the text instead of past the edge.
        let bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(8.))
            .px(px(4.))
            .text_size(px(12.))
            .text_color(rgb(MUTE))
            .child(div().flex_1().min_w(px(180.)).child(if !has_text {
                tr!("{count} {count|page|pages} · No selectable text", count = view.total)
            } else {
                tr!("{count} {count|page|pages} · Drag over the text to select it", count = view.total)
            }))
            .child(
                theme::secondary_button("pdf-dark")
                    .h(px(28.))
                    .child(if self.pdf_dark { t("Light page") } else { t("Dark page") })
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_pdf_dark(cx))),
            )
            .when(range.is_some(), |bar| {
                bar.child(
                    theme::secondary_button("pdf-copy")
                        .h(px(28.))
                        .child(icon("Copy", DIM, 13.))
                        .child(t("Copy"))
                        .on_click(cx.listener(|this, _, _, cx| this.copy_pdf_selection(cx))),
                )
            })
            .when(has_text, |bar| {
                bar.child(
                    theme::secondary_button("pdf-copy-all")
                        .h(px(28.))
                        .child(t("Copy all text"))
                        .on_click(cx.listener(|this, _, _, cx| this.copy_pdf_all(cx))),
                )
            });
        let selection = theme::alpha(theme::accent(), 0.32);
        let dark = self.pdf_dark;
        let pages = view.pages.iter().enumerate().map(|(index, page)| {
            // The selected characters of this page, merged into one box a line.
            let boxes = match range {
                Some(((start_page, start), (end_page, end))) if (start_page..=end_page).contains(&index) => {
                    let from = if index == start_page { start } else { 0 };
                    let to = if index == end_page { end } else { page.chars.len() };
                    keycove_pdf::highlight(&page.chars, from..to)
                }
                _ => Vec::new(),
            };
            let bounds = view.bounds.clone();
            let image = if dark { page.dark.clone().or(page.light.clone()) } else { page.light.clone().or(page.dark.clone()) };
            let mut page_div = div()
                .relative()
                .w_full()
                .rounded(px(4.))
                .overflow_hidden()
                .border_1()
                .border_color(rgb(theme::LINE))
                .bg(if dark { rgb(0x1b1b26) } else { rgb(0xffffff) })
                .when(!page.chars.is_empty(), |page| page.cursor(CursorStyle::IBeam))
                .children(image.map(|image| img(image).absolute().top_0().left_0().size_full().object_fit(ObjectFit::Fill)))
                .children(boxes.into_iter().map(move |[x0, y0, x1, y1]| {
                    div().absolute().left(relative(x0)).top(relative(y0)).w(relative(x1 - x0)).h(relative(y1 - y0)).bg(selection)
                }))
                .child(
                    canvas(
                        move |area, _, _| {
                            if let Some(slot) = bounds.borrow_mut().get_mut(index) {
                                *slot = Some(area);
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                );
            page_div.style().aspect_ratio = Some(page.ratio);
            page_div
        });
        div()
            .id("pdf-pages")
            .track_focus(&view.focus)
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(12.))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.pdf_key(event, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, window, cx| this.pdf_mouse_down(event, window, cx)))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.pdf_mouse_move(event, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| {
                if let Some(view) = this.pdf_mut() {
                    view.dragging = false;
                }
            }))
            .child(bar)
            .children(pages)
            .when(view.total > view.pages.len(), |column| {
                column.child(div().text_size(px(12.)).text_color(rgb(MUTE)).child(tr!(
                    "Showing the first {shown} of {total} pages. Save the file to see the rest.",
                    shown = view.pages.len(),
                    total = view.total
                )))
            })
            .into_any_element()
    }
}
