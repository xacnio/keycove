// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Item attachments, sealed with the item's key and carried in sync snapshots.

use crate::{Result, parse_id, with_vault};
use keycove_core::model::Attachment;
use zeroize::Zeroize;

#[derive(Debug, Clone, uniffi::Record)]
pub struct FileInfo {
    /// For [`read_file`] and [`remove_file`].
    pub id: String,
    pub name: String,
    /// Bytes.
    pub size: u64,
    /// Unix ms; 0 when unknown.
    pub added_at: i64,
    /// By name only (`image`, `pdf`, `text`, `media`, `other`); [`file_kind`] can sniff bytes too.
    pub kind: String,
}

impl From<&Attachment> for FileInfo {
    fn from(file: &Attachment) -> Self {
        FileInfo {
            id: file.id.clone(),
            name: file.name.clone(),
            size: file.size,
            added_at: file.added_at,
            kind: keycove_core::files::kind_of(&file.name, &[]).key().to_owned(),
        }
    }
}

/// `image`, `pdf`, `text`, `media` or `other` from the name and up to
/// [`FileLimits::text_sample`] bytes. Extension wins, then signature, then a text check.
#[uniffi::export]
pub fn file_kind(name: String, head: Vec<u8>) -> String {
    keycove_core::files::kind_of(&name, &head).key().to_owned()
}

/// Image format to decode (`png`, `jpg`, `gif`, `webp`, `bmp`, `heic`, `tiff`) from the
/// signature, else the extension; `None` when not an image.
#[uniffi::export]
pub fn picture_format(name: String, head: Vec<u8>) -> Option<String> {
    keycove_core::files::picture_format(&name, &head).map(str::to_owned)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct FileLimits {
    /// Bytes [`file_kind`] needs to tell text from binary.
    pub text_sample: u64,
    pub max_preview_text: u64,
}

#[uniffi::export]
pub fn file_limits() -> FileLimits {
    FileLimits {
        text_sample: keycove_core::files::TEXT_SAMPLE as u64,
        max_preview_text: keycove_core::files::MAX_PREVIEW_TEXT as u64,
    }
}

/// Text preview (invalid bytes replaced), cut on a char boundary at
/// [`FileLimits::max_preview_text`].
#[derive(Debug, Clone, uniffi::Record)]
pub struct FilePreviewText {
    pub text: String,
    pub cut: bool,
}

#[uniffi::export]
pub fn file_preview_text(mut bytes: Vec<u8>) -> FilePreviewText {
    let (text, cut) = keycove_core::files::preview_text(&bytes);
    bytes.zeroize();
    FilePreviewText { text, cut }
}

/// Display size: `512 B`, `12,3 KB`, `4,1 MB`.
#[uniffi::export]
pub fn size_text(bytes: u64) -> String {
    keycove_core::vault::files::size_text(bytes)
}

/// Max file size per item, in bytes.
#[uniffi::export]
pub fn max_file_size() -> u64 {
    keycove_core::vault::files::MAX_FILE_SIZE as u64
}

/// Creates a file item from a picked file and returns its id. Wipes the caller's bytes.
#[uniffi::export]
pub fn add_file_item(name: String, mut bytes: Vec<u8>) -> Result<String> {
    let title = keycove_core::vault::files::file_title(&name);
    let result = with_vault(|vault| Ok(vault.add_file_item(&title, &name, &bytes, None)?.to_string()));
    bytes.zeroize();
    result
}

/// Wipes the caller's bytes once sealed.
#[uniffi::export]
pub fn attach_file(item_id: String, name: String, mut bytes: Vec<u8>) -> Result<FileInfo> {
    let id = parse_id(&item_id);
    let result = id.and_then(|id| with_vault(|vault| Ok(FileInfo::from(&vault.attach(id, &name, &bytes)?))));
    bytes.zeroize();
    result
}

#[uniffi::export]
pub fn read_file(item_id: String, file_id: String) -> Result<Vec<u8>> {
    let id = parse_id(&item_id)?;
    with_vault(|vault| Ok(vault.file(id, &file_id)?.expose().to_vec()))
}

#[uniffi::export]
pub fn remove_file(item_id: String, file_id: String) -> Result<()> {
    let id = parse_id(&item_id)?;
    with_vault(|vault| Ok(vault.detach(id, &file_id)?))
}

/// Zero-fills a plaintext file in chunks, then deletes it, even if the overwrite fails. A missing
/// file is not an error.
#[uniffi::export]
pub fn shred_file(path: String) -> crate::Result<()> {
    keycove_core::files::shred(std::path::Path::new(&path)).map_err(|error| crate::KeycoveError::Failed(error.to_string()))
}
