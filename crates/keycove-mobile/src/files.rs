//! An item's files: listed with the item ([`crate::ItemFull::files`]), added from bytes the app
//! read through the system's file picker, read back to save or share, and removed. They are
//! sealed in the vault with the item's key and travel in sync snapshots.

use crate::{Result, parse_id, with_vault};
use keycove_core::model::Attachment;
use zeroize::Zeroize;

/// One file of an item.
#[derive(Debug, Clone, uniffi::Record)]
pub struct FileInfo {
    /// For [`read_file`] and [`remove_file`].
    pub id: String,
    pub name: String,
    /// Bytes.
    pub size: u64,
    /// Unix ms; 0 when unknown.
    pub added_at: i64,
    /// What it is from its name alone (`image`, `pdf`, `text`, `media`, `other`), for the list's
    /// icon. The preview asks [`file_kind`] with the first bytes, which can tell more.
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

/// What a file is from its name and its first bytes (up to [`FileLimits::text_sample`] of
/// them; empty goes by the name alone): `image`, `pdf`, `text`, `media` or `other`. The
/// extension wins, then a PDF or picture signature, then whether the bytes read as text.
#[uniffi::export]
pub fn file_kind(name: String, head: Vec<u8>) -> String {
    keycove_core::files::kind_of(&name, &head).key().to_owned()
}

/// The picture format to decode (`png`, `jpg`, `gif`, `webp`, `bmp`, `heic`, `tiff`) from the
/// signature, else the extension; `None` when it is no picture.
#[uniffi::export]
pub fn picture_format(name: String, head: Vec<u8>) -> Option<String> {
    keycove_core::files::picture_format(&name, &head).map(str::to_owned)
}

/// How much of a file the previews read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct FileLimits {
    /// Bytes [`file_kind`] needs to tell text from binary.
    pub text_sample: u64,
    /// Bytes of text a preview shows at most.
    pub max_preview_text: u64,
}

#[uniffi::export]
pub fn file_limits() -> FileLimits {
    FileLimits {
        text_sample: keycove_core::files::TEXT_SAMPLE as u64,
        max_preview_text: keycove_core::files::MAX_PREVIEW_TEXT as u64,
    }
}

/// A text file's preview: the text (invalid bytes replaced) up to [`FileLimits::max_preview_text`],
/// cut before a split character, and whether it was cut.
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

/// A size as every screen shows it: `512 B`, `12,3 KB`, `4,1 MB` (files, vault copies).
#[uniffi::export]
pub fn size_text(bytes: u64) -> String {
    keycove_core::vault::files::size_text(bytes)
}

/// The largest file an item takes, in bytes.
#[uniffi::export]
pub fn max_file_size() -> u64 {
    keycove_core::vault::files::MAX_FILE_SIZE as u64
}

/// Makes a file item (the Files category) from a picked file. Returns its id. The caller's
/// bytes are wiped once sealed.
#[uniffi::export]
pub fn add_file_item(name: String, mut bytes: Vec<u8>) -> Result<String> {
    let title = keycove_core::vault::files::file_title(&name);
    let result = with_vault(|vault| Ok(vault.add_file_item(&title, &name, &bytes, None)?.to_string()));
    bytes.zeroize();
    result
}

/// Seals a file into the item. The caller's bytes are wiped once sealed.
#[uniffi::export]
pub fn attach_file(item_id: String, name: String, mut bytes: Vec<u8>) -> Result<FileInfo> {
    let id = parse_id(&item_id);
    let result = id.and_then(|id| with_vault(|vault| Ok(FileInfo::from(&vault.attach(id, &name, &bytes)?))));
    bytes.zeroize();
    result
}

/// A file's bytes, to save where the person picks or hand to another app.
#[uniffi::export]
pub fn read_file(item_id: String, file_id: String) -> Result<Vec<u8>> {
    let id = parse_id(&item_id)?;
    with_vault(|vault| Ok(vault.file(id, &file_id)?.expose().to_vec()))
}

/// Removes a file from the item.
#[uniffi::export]
pub fn remove_file(item_id: String, file_id: String) -> Result<()> {
    let id = parse_id(&item_id)?;
    with_vault(|vault| Ok(vault.detach(id, &file_id)?))
}

/// Overwrites a plaintext file (an export, an import's copy) with zeros in chunks, then deletes
/// it (`keycove_core::files::shred`); deleted even when the overwrite fails. A file already gone
/// is no error.
#[uniffi::export]
pub fn shred_file(path: String) -> crate::Result<()> {
    keycove_core::files::shred(std::path::Path::new(&path)).map_err(|error| crate::KeycoveError::Failed(error.to_string()))
}
