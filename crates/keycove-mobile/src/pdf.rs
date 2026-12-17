//! PDF files shown in the app: pages drawn in Rust (the same reader as the desktop app, so every
//! Android version shows them alike), in the page's own colours or the dark look, with the
//! characters and their boxes so the text can be selected and copied. The file stays in memory
//! and is wiped when the document is dropped.

use crate::{KeycoveError, Result};
use keycove_i18n::t;
use std::sync::Arc;
use zeroize::Zeroizing;

/// At most this many pages are shown.
const MAX_PAGES: u32 = 40;

/// A character on a page; its box is in fractions of the page.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PdfChar {
    pub text: String,
    /// What goes before it when copied: "", " " or a line break.
    pub before: String,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// A drawn page.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PdfPage {
    pub png: Vec<u8>,
    /// Width over height.
    pub ratio: f32,
    pub chars: Vec<PdfChar>,
}

#[derive(uniffi::Object)]
pub struct PdfDocument {
    bytes: Zeroizing<Vec<u8>>,
    pages: u32,
}

#[uniffi::export]
impl PdfDocument {
    /// Opens a file read with [`crate::files::read_file`]; fails when it isn't a PDF that opens.
    #[uniffi::constructor]
    pub fn new(bytes: Vec<u8>) -> Result<Arc<Self>> {
        let bytes = Zeroizing::new(bytes);
        let pages = keycove_pdf::page_count(&bytes)
            .ok_or_else(|| KeycoveError::Failed(t("This PDF can’t be read. It may be damaged or password-protected.").to_owned()))?;
        Ok(Arc::new(PdfDocument { bytes, pages: pages as u32 }))
    }

    /// How many pages the file has.
    pub fn page_count(&self) -> u32 {
        self.pages
    }

    /// How many pages are shown.
    pub fn shown_pages(&self) -> u32 {
        self.pages.min(MAX_PAGES)
    }

    /// Draws a page about `width` pixels wide.
    pub fn page(&self, index: u32, width: u32, dark: bool) -> Option<PdfPage> {
        let index = index as usize;
        let (mut pages, _) = keycove_pdf::render(&self.bytes, index..index + 1, width as f32, dark)?;
        let page = pages.pop()?;
        Some(PdfPage {
            png: page.png,
            ratio: page.ratio,
            chars: page
                .chars
                .into_iter()
                .map(|char| PdfChar {
                    text: char.text,
                    before: char.before.to_owned(),
                    left: char.rect[0],
                    top: char.rect[1],
                    right: char.rect[2],
                    bottom: char.rect[3],
                })
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_pages_with_their_text() {
        let document = PdfDocument::new(keycove_pdf::sample()).expect("the sample opens");
        assert_eq!(document.page_count(), 2);
        let page = document.page(1, 400, true).expect("the second page draws");
        assert!(page.png.starts_with(&[0x89, b'P', b'N', b'G']));
        assert_eq!(page.chars.first().map(|char| char.text.as_str()), Some("M"));
        assert!(document.page(2, 400, false).is_none());
        assert!(PdfDocument::new(b"nope".to_vec()).is_err());
    }
}
