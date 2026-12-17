//! PDF pages in the details column, with their text selectable: each page is drawn to a picture,
//! and the position and text of every character on it are read as well, so a drag over the
//! picture selects the characters under it, like in a PDF reader. The selection is copied with
//! Ctrl+C (Cmd+C on macOS) or the Copy button, through the clipboard protections.

use keycove_i18n::{t, tr};
use super::VaultView;
use crate::theme::{self, DIM, MUTE, icon, px};
use gpui::prelude::*;
use gpui::{
    AnyElement, Bounds, Context, CursorStyle, FocusHandle, ImageFormat, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    ObjectFit, Pixels, Point, Window, canvas, div, img, relative, rgb,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// At most this many pages are drawn.
pub(super) const MAX_PAGES: usize = 40;

/// A character on a page: its text, the separator that goes before it when copied (a space or a
/// line break the PDF only implies by position), and its box as fractions of the page.
#[derive(Clone)]
pub(super) struct PdfChar {
    text: String,
    before: &'static str,
    rect: [f32; 4],
}

/// A page as drawn off the main thread: the PNG and the characters.
pub(super) struct RenderedPage {
    png: Vec<u8>,
    ratio: f32,
    chars: Vec<PdfChar>,
}

pub(super) struct PdfPage {
    /// The page as printed, and in the dark look; each made when first wanted.
    light: Option<Arc<gpui::Image>>,
    dark: Option<Arc<gpui::Image>>,
    /// Width over height.
    ratio: f32,
    chars: Vec<PdfChar>,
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

/// Reads the pages: pictures about 1400 px wide, so they stay sharp on high-DPI screens, and the
/// characters. `None` when the file isn't a PDF hayro can open (damaged, or password-protected).
pub(super) fn render(bytes: &[u8], dark: bool) -> Option<(Vec<RenderedPage>, usize)> {
    use hayro::hayro_interpret::{Context as PdfContext, InterpreterCache, InterpreterSettings, TransformExt, interpret_page};
    use hayro::hayro_syntax::Pdf;
    use hayro::kurbo::Rect;
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{PixmapSettings, RenderCache, RenderSettings};
    let pdf = Pdf::new(bytes.to_vec()).ok()?;
    let pages = pdf.pages();
    let cache = RenderCache::new();
    let text_cache = InterpreterCache::new();
    let settings = InterpreterSettings::default();
    let mut out = Vec::new();
    for page in pages.iter().take(MAX_PAGES) {
        let (width, height) = page.render_dimensions();
        let scale = (1400. / width.max(1.)).clamp(0.5, 4.);
        let pixmap = hayro::render(
            page,
            &cache,
            &settings,
            &RenderSettings::default(),
            &PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE },
        );
        let mut pixmap = pixmap;
        if dark {
            darken(pixmap.data_as_u8_slice_mut());
        }
        let png = pixmap.into_png().ok()?;
        let mut collector = Collector { width, height, chars: Vec::new() };
        let mut context = PdfContext::new(
            page.initial_transform(true).to_kurbo(),
            Rect::new(0., 0., width as f64, height as f64),
            &text_cache,
            page.xref(),
            settings.clone(),
        );
        interpret_page(page, &mut context, &mut collector);
        let chars = separated(collector.chars, width, height);
        out.push(RenderedPage { png, ratio: width.max(1.) / height.max(1.), chars });
    }
    Some((out, pages.len()))
}

/// The dark look: lightness turned around while hue and saturation stay, so black text becomes
/// light, white paper dark and a red stamp stays red; then fitted between the app's dark surface
/// and a soft white instead of pure black and white. Pages are drawn opaque on white, so the
/// premultiplied pixels are plain colours.
fn darken(pixels: &mut [u8]) {
    const LOW: [f32; 3] = [27., 27., 38.];
    const HIGH: [f32; 3] = [230., 230., 238.];
    for pixel in pixels.chunks_exact_mut(4) {
        let (r, g, b) = (pixel[0] as i32, pixel[1] as i32, pixel[2] as i32);
        let shift = 255 - r.max(g).max(b) - r.min(g).min(b);
        for (channel, value) in [r, g, b].into_iter().enumerate() {
            let turned = (value + shift).clamp(0, 255) as f32;
            pixel[channel] = (LOW[channel] + turned * (HIGH[channel] - LOW[channel]) / 255.).round() as u8;
        }
    }
}

/// Gathers the characters hayro shows, with their boxes.
struct Collector {
    width: f32,
    height: f32,
    chars: Vec<(String, [f32; 4])>,
}

impl<'a> hayro::hayro_interpret::Device<'a> for Collector {
    fn draw_path(&mut self, _: &hayro::kurbo::BezPath, _: hayro::hayro_interpret::DrawProps<'a>, _: &hayro::hayro_interpret::DrawMode) {}
    fn push_clip_path(&mut self, _: &hayro::hayro_interpret::ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<hayro::hayro_interpret::SoftMask<'a>>,
        _: hayro::hayro_interpret::BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn draw_glyph_run(
        &mut self,
        run: &hayro::hayro_interpret::font::GlyphRun<'_, 'a>,
        props: hayro::hayro_interpret::DrawProps<'a>,
        _: &hayro::hayro_interpret::DrawMode,
    ) {
        use hayro::hayro_interpret::hayro_cmap::BfString;
        use hayro::hayro_interpret::font::Glyph;
        use hayro::kurbo::Point as KPoint;
        for glyph in run.glyphs() {
            let Some(text) = glyph.as_unicode() else {
                continue;
            };
            let text = match text {
                BfString::Char(char) => char.to_string(),
                BfString::String(text) => text,
            };
            if text.is_empty() || text.chars().all(char::is_control) {
                continue;
            }
            let advance = match &**glyph {
                Glyph::Outline(outline) => outline.advance_width(),
                Glyph::Type3(glyph) => glyph.advance_width(),
            }
            .filter(|advance| *advance > 0.)
            .unwrap_or(500.) as f64;
            // Glyph space is 1000 units an em; the box runs from the descender to the ascender.
            let transform = props.transform * glyph.transform();
            let corners = [(0., -220.), (advance, -220.), (0., 880.), (advance, 880.)].map(|(x, y)| transform * KPoint::new(x, y));
            let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for corner in corners {
                x0 = x0.min(corner.x);
                y0 = y0.min(corner.y);
                x1 = x1.max(corner.x);
                y1 = y1.max(corner.y);
            }
            let (width, height) = (self.width as f64, self.height as f64);
            if x1 < 0. || y1 < 0. || x0 > width || y0 > height {
                continue;
            }
            self.chars.push((text, [x0 as f32, y0 as f32, x1 as f32, y1 as f32]));
        }
    }
    fn draw_image(&mut self, _: hayro::hayro_interpret::Image<'a, '_>, _: hayro::hayro_interpret::ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// Adds the separators a PDF leaves to position (a line break where the next character sits on
/// another line, a space where it sits clearly apart on the same one) and turns the boxes, in
/// points, into fractions of the page.
fn separated(chars: Vec<(String, [f32; 4])>, width: f32, height: f32) -> Vec<PdfChar> {
    let mut out: Vec<PdfChar> = Vec::with_capacity(chars.len());
    let mut last: Option<(String, [f32; 4])> = None;
    for (text, rect) in chars {
        let before = match &last {
            None => "",
            Some((last_text, last_rect)) => {
                let size = (rect[3] - rect[1]).max(last_rect[3] - last_rect[1]).max(0.1);
                let middle = (rect[1] + rect[3]) / 2.;
                let last_middle = (last_rect[1] + last_rect[3]) / 2.;
                let spaced = last_text.ends_with(char::is_whitespace) || text.starts_with(char::is_whitespace);
                if (middle - last_middle).abs() > size * 0.5 || rect[2] < last_rect[0] - size {
                    "
"
                } else if !spaced && rect[0] - last_rect[2] > size * 0.15 {
                    " "
                } else {
                    ""
                }
            }
        };
        let (width, height) = (width.max(1.), height.max(1.));
        out.push(PdfChar { text: text.clone(), before, rect: [rect[0] / width, rect[1] / height, rect[2] / width, rect[3] / height] });
        last = Some((text, rect));
    }
    out
}

impl PdfView {
    pub(super) fn new(
        rendered: Vec<RenderedPage>,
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
        let mut text = String::new();
        for (index, page) in self.pages.iter().enumerate().take(end.0 + 1).skip(start.0) {
            let from = if index == start.0 { start.1 } else { 0 };
            let to = if index == end.0 { end.1 } else { page.chars.len() };
            if index > start.0 && !text.is_empty() {
                text.push_str("\n\n");
            }
            for (at, char) in page.chars.iter().enumerate().take(to).skip(from) {
                if at > from {
                    text.push_str(char.before);
                }
                text.push_str(&char.text);
            }
        }
        text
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

    /// The caret position nearest a point on a page: before the character under it, or after it
    /// when the point is on its right half. Lines count more than columns, as in text editors.
    fn spot_at(&self, page: usize, x: f32, y: f32) -> Spot {
        let chars = &self.pages[page].chars;
        let mut best: Option<(usize, f32)> = None;
        for (index, char) in chars.iter().enumerate() {
            let [x0, y0, x1, y1] = char.rect;
            let dy = if y < y0 { y0 - y } else if y > y1 { y - y1 } else { 0. };
            let dx = if x < x0 { x0 - x } else if x > x1 { x - x1 } else { 0. };
            let score = dy * 6. + dx * self.pages[page].ratio;
            if best.is_none_or(|(_, best)| score < best) {
                best = Some((index, score));
            }
        }
        match best {
            Some((index, _)) => {
                let [x0, _, x1, _] = chars[index].rect;
                (page, if x > (x0 + x1) / 2. { index + 1 } else { index })
            }
            None => (page, 0),
        }
    }

    /// The word around a position, for a double-click.
    fn word_at(&self, (page, at): Spot) -> (Spot, Spot) {
        let chars = &self.pages[page].chars;
        let is_word = |index: usize| chars.get(index).is_some_and(|char| char.text.chars().any(char::is_alphanumeric));
        let at = if is_word(at) { at } else if at > 0 && is_word(at - 1) { at - 1 } else { return ((page, at), (page, (at + 1).min(chars.len()))) };
        let mut start = at;
        while start > 0 && is_word(start - 1) && chars[start].before.is_empty() {
            start -= 1;
        }
        let mut end = at + 1;
        while end < chars.len() && is_word(end) && chars[end].before.is_empty() {
            end += 1;
        }
        ((page, start), (page, end))
    }

    /// The line around a position, for a triple-click.
    fn line_at(&self, (page, at): Spot) -> (Spot, Spot) {
        let chars = &self.pages[page].chars;
        let at = at.min(chars.len().saturating_sub(1));
        let mut start = at;
        while start > 0 && chars[start].before != "\n" {
            start -= 1;
        }
        let mut end = at + 1;
        while end < chars.len() && chars[end].before != "\n" {
            end += 1;
        }
        ((page, start), (page, end.min(chars.len())))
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
        let bar = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(4.))
            .text_size(px(12.))
            .text_color(rgb(MUTE))
            .child(div().flex_1().child(if !has_text {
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
            let mut boxes: Vec<[f32; 4]> = Vec::new();
            if let Some(((start_page, start), (end_page, end))) = range
                && (start_page..=end_page).contains(&index)
            {
                let from = if index == start_page { start } else { 0 };
                let to = if index == end_page { end } else { page.chars.len() };
                for char in page.chars.iter().take(to).skip(from) {
                    let rect = char.rect;
                    match boxes.last_mut() {
                        Some(last) if char.before != "\n" && (rect[1] - last[1]).abs() < (last[3] - last[1]) * 0.5 => {
                            last[0] = last[0].min(rect[0]);
                            last[1] = last[1].min(rect[1]);
                            last[2] = last[2].max(rect[2]);
                            last[3] = last[3].max(rect[3]);
                        }
                        _ => boxes.push(rect),
                    }
                }
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_text_with_its_spaces_and_lines() {
        let (pages, total) = render(&crate::demo::demo_pdf(), false).expect("the demo PDF opens");
        assert_eq!(total, 2);
        let text: String = pages[0].chars.iter().map(|char| format!("{}{}", char.before, char.text)).collect();
        assert!(text.starts_with("KIRA SOZLESMESI\nKiraya veren: Ornek Emlak Ltd.\nKiraci: Alperen\n"), "{text:?}");
        assert!(pages[1].chars.iter().all(|char| char.rect.iter().all(|edge| (0. ..=1.).contains(edge))));
    }
}
