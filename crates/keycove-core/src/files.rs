// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! File kinds for icons and previews, by extension, then by first bytes.
//! HEIC and TIFF need a system decoder; the desktop shows them as plain files.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileKind {
    Image,
    Pdf,
    Text,
    /// Sound or video: kept, never previewed.
    Media,
    Other,
}

impl FileKind {
    pub fn key(self) -> &'static str {
        match self {
            FileKind::Image => "image",
            FileKind::Pdf => "pdf",
            FileKind::Text => "text",
            FileKind::Media => "media",
            FileKind::Other => "other",
        }
    }

    pub fn previewable(self) -> bool {
        !matches!(self, FileKind::Media | FileKind::Other)
    }
}

/// Bytes the text sniff reads.
pub const TEXT_SAMPLE: usize = 64 * 1024;

/// Text a preview shows; the rest is cut.
pub const MAX_PREVIEW_TEXT: usize = 256 * 1024;

const IMAGES: [&str; 10] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "heic", "heif", "tif", "tiff"];
const MEDIA: [&str; 11] = ["mp4", "mov", "mkv", "avi", "webm", "m4v", "mp3", "wav", "m4a", "ogg", "flac"];
const TEXTS: [&str; 20] = [
    "txt", "md", "csv", "tsv", "json", "xml", "yml", "yaml", "toml", "ini", "conf", "cfg", "log", "pem", "crt", "key", "pub", "env",
    "sh", "html",
];

/// `scan.PDF` → `pdf`; none → empty.
pub fn extension(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => extension.to_lowercase(),
        _ => String::new(),
    }
}

/// `head`: the first bytes, up to the whole file; empty to go by the name alone.
pub fn kind_of(name: &str, head: &[u8]) -> FileKind {
    let extension = extension(name);
    let extension = extension.as_str();
    if IMAGES.contains(&extension) {
        return FileKind::Image;
    }
    if extension == "pdf" || head.starts_with(b"%PDF") {
        return FileKind::Pdf;
    }
    if MEDIA.contains(&extension) {
        return FileKind::Media;
    }
    if crate::look::picture_kind(head).is_some() {
        return FileKind::Image;
    }
    if head.is_empty() {
        return if TEXTS.contains(&extension) { FileKind::Text } else { FileKind::Other };
    }
    if is_text(head) { FileKind::Text } else { FileKind::Other }
}

/// `png`, `jpg`, `gif`, `webp`, `bmp`, `heic` or `tiff`, from the signature, else the name.
/// The desktop can't draw `heic` and `tiff`.
pub fn picture_format(name: &str, head: &[u8]) -> Option<&'static str> {
    if let Some(kind) = crate::look::picture_kind(head) {
        return Some(kind.extension());
    }
    if head.starts_with(b"II*\0") || head.starts_with(b"MM\0*") {
        return Some("tiff");
    }
    Some(match extension(name).as_str() {
        "png" => "png",
        "jpg" | "jpeg" => "jpg",
        "gif" => "gif",
        "webp" => "webp",
        "bmp" => "bmp",
        "heic" | "heif" => "heic",
        "tif" | "tiff" => "tiff",
        _ => return None,
    })
}

/// UTF-8 in the first [`TEXT_SAMPLE`] bytes, no control characters but tab, LF, FF and CR.
/// A character cut by the sample's end counts as text.
pub fn is_text(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(TEXT_SAMPLE)];
    if sample.is_empty() || sample.iter().any(|&byte| byte < 0x20 && !matches!(byte, b'\t' | b'\n' | 0x0c | b'\r')) {
        return false;
    }
    match std::str::from_utf8(sample) {
        Ok(_) => true,
        // `error_len() == None`: the sample ends inside a character.
        Err(error) => error.error_len().is_none(),
    }
}

/// At most [`MAX_PREVIEW_TEXT`] bytes, never splitting a character, and whether it was cut.
pub fn preview_text(bytes: &[u8]) -> (String, bool) {
    let cut = bytes.len() > MAX_PREVIEW_TEXT;
    let mut shown = &bytes[..bytes.len().min(MAX_PREVIEW_TEXT)];
    if cut && let Err(error) = std::str::from_utf8(shown)
        && error.error_len().is_none()
    {
        shown = &shown[..error.valid_up_to()];
    }
    (String::from_utf8_lossy(shown).into_owned(), cut)
}

/// Zero-fills a plaintext file in 64 KiB chunks, then deletes it. Best effort: SSDs and CoW
/// file systems may keep old blocks. Deleted even if the overwrite fails; a missing file is OK.
pub fn shred(path: &std::path::Path) -> std::io::Result<()> {
    use std::io::Write;
    let overwrite = || -> std::io::Result<()> {
        let len = std::fs::metadata(path)?.len();
        let mut file = std::fs::OpenOptions::new().write(true).open(path)?;
        let zeros = vec![0u8; 64 * 1024];
        let mut left = len;
        while left > 0 {
            let chunk = left.min(zeros.len() as u64) as usize;
            file.write_all(&zeros[..chunk])?;
            left -= chunk as u64;
        }
        file.sync_all()
    };
    let _ = overwrite();
    match std::fs::remove_file(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Atomic replace via a sibling temp file, so a crash or full disk leaves the old file whole.
/// Creates the folder if missing.
pub fn write_replacing(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".new");
    let temporary = std::path::PathBuf::from(temporary);
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn by_name_then_by_bytes() {
        assert_eq!(kind_of("Scan.PDF", &[]), FileKind::Pdf);
        assert_eq!(kind_of("photo.heic", &[]), FileKind::Image);
        assert_eq!(kind_of("photo.TIFF", &[]), FileKind::Image);
        assert_eq!(kind_of("clip.mp4", b"\0\0\0"), FileKind::Media);
        assert_eq!(kind_of("notes.txt", &[]), FileKind::Text);
        assert_eq!(kind_of("blob", &[]), FileKind::Other);
        assert_eq!(kind_of("blob", b"%PDF-1.7"), FileKind::Pdf);
        assert_eq!(kind_of("blob", &[0x89, b'P', b'N', b'G', 0, 0]), FileKind::Image);
        assert_eq!(kind_of("blob", "şifre: x\n".as_bytes()), FileKind::Text);
        assert_eq!(kind_of("blob", b"a\0b"), FileKind::Other);
        assert!(!FileKind::Media.previewable() && FileKind::Text.previewable());
    }

    #[test]
    fn a_character_cut_at_the_end_is_still_text() {
        let text = "ğ".repeat(TEXT_SAMPLE); // two bytes each
        let mut bytes = vec![b'a'];
        bytes.extend_from_slice(text.as_bytes());
        assert!(is_text(&bytes), "the sample ends inside a character");
        assert!(is_text(&"ğ".as_bytes()[..1]));
        assert!(!is_text(&[b'a', 0xff, b'b']));
    }

    #[test]
    fn previews_cut_before_a_split_character() {
        let mut bytes = vec![b'a'];
        bytes.extend_from_slice("ğ".repeat(MAX_PREVIEW_TEXT).as_bytes());
        let (text, cut) = preview_text(&bytes);
        assert!(cut);
        assert!(!text.ends_with('\u{fffd}'));
        assert_eq!(text.len(), MAX_PREVIEW_TEXT - 1);
        assert_eq!(preview_text(b"short"), ("short".to_owned(), false));
    }

    #[test]
    fn picture_formats() {
        assert_eq!(picture_format("x.jpeg", &[]), Some("jpg"));
        assert_eq!(picture_format("x", b"II*\0rest"), Some("tiff"));
        assert_eq!(picture_format("x.HEIF", &[]), Some("heic"));
        assert_eq!(picture_format("x.txt", b"hello"), None);
    }

    #[test]
    fn shredding_zeroes_then_deletes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("export.csv");
        std::fs::write(&path, vec![b'x'; 200 * 1024 + 7]).unwrap();
        shred(&path).unwrap();
        assert!(!path.exists());
        shred(&path).unwrap();
    }
}
