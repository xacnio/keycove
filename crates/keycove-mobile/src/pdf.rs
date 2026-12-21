// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! PDF rendering with the desktop's reader, so every Android version renders alike. Includes char
//! boxes for text selection. The file stays in memory and is wiped on drop.

use crate::{KeycoveError, Result};
use keycove_i18n::t;
use std::sync::Arc;
use zeroize::Zeroizing;

const MAX_PAGES: u32 = 40;

/// Box in fractions of the page.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PdfChar {
    pub text: String,
    /// Inserted before it when copied: "", " " or a line break.
    pub before: String,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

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
    /// Takes bytes from [`crate::files::read_file`]; fails if it isn't a readable PDF.
    #[uniffi::constructor]
    pub fn new(bytes: Vec<u8>) -> Result<Arc<Self>> {
        let bytes = Zeroizing::new(bytes);
        let pages = keycove_pdf::page_count(&bytes)
            .ok_or_else(|| KeycoveError::Failed(t("This PDF can’t be read. It may be damaged or password-protected.").to_owned()))?;
        Ok(Arc::new(PdfDocument { bytes, pages: pages as u32 }))
    }

    pub fn page_count(&self) -> u32 {
        self.pages
    }

    /// Capped at `MAX_PAGES`.
    pub fn shown_pages(&self) -> u32 {
        self.pages.min(MAX_PAGES)
    }

    /// Renders a page about `width` pixels wide.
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
