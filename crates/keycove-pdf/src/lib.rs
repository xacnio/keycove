//! PDF pages for Keycove's apps: drawn to pictures, in the page's own colours or a dark look,
//! with the text and the box of every character on them so the apps can let the text be selected
//! and copied. Pure Rust (hayro), so it runs the same on every platform; files never leave memory.

use hayro::hayro_interpret::{Context as PdfContext, InterpreterCache, InterpreterSettings, TransformExt, interpret_page};
use hayro::hayro_syntax::Pdf;
use hayro::kurbo::Rect;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use std::ops::Range;

/// A character on a page: its text, the separator that goes before it when copied (a space or a
/// line break the PDF only implies by position), and its box as fractions of the page (left,
/// top, right, bottom).
#[derive(Debug, Clone, PartialEq)]
pub struct Char {
    pub text: String,
    pub before: &'static str,
    pub rect: [f32; 4],
}

/// A drawn page: a PNG, its width over its height, and its characters.
pub struct Page {
    pub png: Vec<u8>,
    pub ratio: f32,
    pub chars: Vec<Char>,
}

/// How many pages the file has; `None` when it isn't a PDF that opens (damaged, or
/// password-protected).
pub fn page_count(bytes: &[u8]) -> Option<usize> {
    Some(Pdf::new(bytes.to_vec()).ok()?.pages().len())
}

/// Draws the pages in `range` (cut to the file's pages) about `width` pixels wide, and reads their
/// characters. Returns them with the file's page count; `None` when the file doesn't open.
pub fn render(bytes: &[u8], range: Range<usize>, width: f32, dark: bool) -> Option<(Vec<Page>, usize)> {
    let pdf = Pdf::new(bytes.to_vec()).ok()?;
    let pages = pdf.pages();
    let cache = RenderCache::new();
    let text_cache = InterpreterCache::new();
    let settings = InterpreterSettings::default();
    let mut out = Vec::new();
    for page in pages.iter().skip(range.start).take(range.end.saturating_sub(range.start)) {
        let (page_width, page_height) = page.render_dimensions();
        let scale = (width / page_width.max(1.)).clamp(0.25, 4.);
        let mut pixmap = hayro::render(
            page,
            &cache,
            &settings,
            &RenderSettings::default(),
            &PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE },
        );
        if dark {
            darken(pixmap.data_as_u8_slice_mut());
        }
        let png = pixmap.into_png().ok()?;
        let mut collector = Collector { width: page_width, height: page_height, chars: Vec::new() };
        let mut context = PdfContext::new(
            page.initial_transform(true).to_kurbo(),
            Rect::new(0., 0., page_width as f64, page_height as f64),
            &text_cache,
            page.xref(),
            settings.clone(),
        );
        interpret_page(page, &mut context, &mut collector);
        let chars = separated(collector.chars, page_width, page_height);
        out.push(Page { png, ratio: page_width.max(1.) / page_height.max(1.), chars });
    }
    Some((out, pages.len()))
}

/// The text between two caret positions (page, index of the character it stands before), with
/// the separators, and a blank line between pages.
pub fn text_between(pages: &[&[Char]], start: (usize, usize), end: (usize, usize)) -> String {
    let mut text = String::new();
    for (index, chars) in pages.iter().enumerate().take(end.0 + 1).skip(start.0) {
        let from = if index == start.0 { start.1 } else { 0 };
        let to = if index == end.0 { end.1.min(chars.len()) } else { chars.len() };
        if index > start.0 && !text.is_empty() {
            text.push_str("\n\n");
        }
        for (at, char) in chars.iter().enumerate().take(to).skip(from) {
            if at > from {
                text.push_str(char.before);
            }
            text.push_str(&char.text);
        }
    }
    text
}

/// The caret position nearest a point on a page (fractions of it): before the character under
/// it, or after it when the point is on its right half. Lines count more than columns, as in text
/// editors. `ratio` is the page's width over its height.
pub fn spot_at(chars: &[Char], ratio: f32, x: f32, y: f32) -> usize {
    let mut best: Option<(usize, f32)> = None;
    for (index, char) in chars.iter().enumerate() {
        let [x0, y0, x1, y1] = char.rect;
        let dy = if y < y0 { y0 - y } else if y > y1 { y - y1 } else { 0. };
        let dx = if x < x0 { x0 - x } else if x > x1 { x - x1 } else { 0. };
        let score = dy * 6. + dx * ratio;
        if best.is_none_or(|(_, best)| score < best) {
            best = Some((index, score));
        }
    }
    match best {
        Some((index, _)) => {
            let [x0, _, x1, _] = chars[index].rect;
            if x > (x0 + x1) / 2. { index + 1 } else { index }
        }
        None => 0,
    }
}

/// The word around a caret position, as a range of characters.
pub fn word_at(chars: &[Char], at: usize) -> Range<usize> {
    let is_word = |index: usize| chars.get(index).is_some_and(|char| char.text.chars().any(char::is_alphanumeric));
    let at = if is_word(at) {
        at
    } else if at > 0 && is_word(at - 1) {
        at - 1
    } else {
        return at..(at + 1).min(chars.len());
    };
    let mut start = at;
    while start > 0 && is_word(start - 1) && chars[start].before.is_empty() {
        start -= 1;
    }
    let mut end = at + 1;
    while end < chars.len() && is_word(end) && chars[end].before.is_empty() {
        end += 1;
    }
    start..end
}

/// The line around a caret position, as a range of characters.
pub fn line_at(chars: &[Char], at: usize) -> Range<usize> {
    if chars.is_empty() {
        return 0..0;
    }
    let at = at.min(chars.len() - 1);
    let mut start = at;
    while start > 0 && chars[start].before != "\n" {
        start -= 1;
    }
    let mut end = at + 1;
    while end < chars.len() && chars[end].before != "\n" {
        end += 1;
    }
    start..end
}

/// The boxes to highlight for the characters `range` of a page: one a line.
pub fn highlight(chars: &[Char], range: Range<usize>) -> Vec<[f32; 4]> {
    let mut boxes: Vec<[f32; 4]> = Vec::new();
    for char in chars.iter().take(range.end).skip(range.start) {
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
    boxes
}

/// The dark look: lightness turned around while hue and saturation stay, so black text becomes
/// light, white paper dark and a red stamp stays red; then fitted between the app's dark surface
/// and a soft white instead of pure black and white. Pages are drawn opaque on white, so the
/// premultiplied pixels are plain colours.
pub fn darken(pixels: &mut [u8]) {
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
fn separated(chars: Vec<(String, [f32; 4])>, width: f32, height: f32) -> Vec<Char> {
    let mut out: Vec<Char> = Vec::with_capacity(chars.len());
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
        out.push(Char { text: text.clone(), before, rect: [rect[0] / width, rect[1] / height, rect[2] / width, rect[3] / height] });
        last = Some((text, rect));
    }
    out
}

/// A small two-page PDF with a few lines of text on each page, built with its cross-reference
/// table so readers don't have to repair it. For demos and tests.
pub fn sample() -> Vec<u8> {
    let pages: [&[&str]; 2] = [
        &["KIRA SOZLESMESI", "", "Kiraya veren: Ornek Emlak Ltd.", "Kiraci: Alperen", "Adres: Ornek Mah. 12. Sokak No: 4", "Aylik kira: 18.500 TL", "Baslangic: 1 Ocak 2026"],
        &["MADDE 2 - Depozito", "", "Depozito iki aylik kira bedelidir.", "Sozlesme sonunda hasar yoksa iade edilir.", "", "Imzalar: ____________    ____________"],
    ];
    let mut objects: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Kids [4 0 R 6 0 R] /Count 2 >>".into(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
    ];
    for (index, lines) in pages.iter().enumerate() {
        let mut stream = String::from("BT /F1 15 Tf 72 760 Td 22 TL\n");
        for line in lines.iter() {
            stream.push_str(&format!("({line}) Tj T*\n"));
        }
        stream.push_str("ET");
        let content = 5 + index * 2;
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {content} 0 R >>"));
        objects.push(format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()));
    }
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.push_str(&format!("{} 0 obj\n{object}\nendobj\n", index + 1));
    }
    let xref = out.len();
    out.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1));
    for offset in offsets {
        out.push_str(&format!("{offset:010} 00000 n \n"));
    }
    out.push_str(&format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1));
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_text_with_its_spaces_and_lines() {
        let bytes = sample();
        assert_eq!(page_count(&bytes), Some(2));
        let (pages, total) = render(&bytes, 0..2, 600., false).expect("the sample opens");
        assert_eq!((total, pages.len()), (2, 2));
        let chars: Vec<&[Char]> = pages.iter().map(|page| page.chars.as_slice()).collect();
        let all = text_between(&chars, (0, 0), (1, chars[1].len()));
        assert!(all.starts_with("KIRA SOZLESMESI\nKiraya veren: Ornek Emlak Ltd.\nKiraci: Alperen\n"), "{all:?}");
        assert!(all.contains("2026\n\nMADDE 2 - Depozito\n"), "{all:?}");
        assert!(pages[1].chars.iter().all(|char| char.rect.iter().all(|edge| (0. ..=1.).contains(edge))));
        let word = word_at(&pages[0].chars, 2);
        assert_eq!(text_between(&chars, (0, word.start), (0, word.end)), "KIRA");
    }

    #[test]
    fn the_dark_look_turns_paper_dark_and_keeps_colours() {
        let mut pixels = [255, 255, 255, 255, 0, 0, 0, 255, 255, 0, 0, 255];
        darken(&mut pixels);
        assert!(pixels[0] < 40 && pixels[4] > 200);
        assert!(pixels[8] > pixels[9] + 100, "red stays red");
    }

    #[test]
    fn refuses_what_isnt_a_pdf() {
        assert_eq!(page_count(b"not a pdf"), None);
    }
}
