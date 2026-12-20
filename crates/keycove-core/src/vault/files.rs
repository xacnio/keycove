//! Files kept with items: a scanned passport, a PDF, a key file.
//!
//! ```text
//! files: id | item | data (sealed by the item's key)
//! ```
//!
//! An item's details list its files ([`Details::files`]: id, name, size); the bytes live in their
//! own table, so listing the vault, opening an item or editing a password never decrypts them.
//! Each file is sealed once with its item's key (the same key as the item's details, so files of
//! the protected section lock with it) and bound to the vault, the item and the file's own id: a
//! file cannot be moved to another item or vault. A file never changes; replacing one is adding
//! the new file and removing the old.
//!
//! Only [`UnlockedVault::detach`], deleting the item and sync remove a file's bytes. An ordinary
//! save whose details no longer list a file leaves its bytes in place, so an editor that forgets
//! the list cannot lose a file.
//!
//! [`Details::files`]: crate::model::Details::files

use super::{Header, UnlockedVault, context};
use crate::model::{Attachment, Details, ItemKind, Overview};
use crate::{Error, ItemId, Result};
use keycove_crypto::SecretBytes;
use keycove_crypto::seal::{open, seal};
use keycove_i18n::t;
use rusqlite::{OptionalExtension, params};

/// The largest file kept: 10 MiB. Sync carries each file once, as a blob of its own (an older
/// device's snapshot still carries every file).
pub const MAX_FILE_SIZE: usize = 10 * 1024 * 1024;

/// 512 B, 12,3 KB, 4,1 MB.
pub fn size_text(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let (value, unit) = if bytes < 1024 * 1024 {
        (bytes as f64 / 1024., "KB")
    } else {
        (bytes as f64 / (1024. * 1024.), "MB")
    };
    format!("{value:.1} {unit}").replace('.', ",")
}

/// "PDF · 178,1 KB": what a file item shows under its title.
pub fn file_subtitle(name: &str, size: u64) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && (1..=5).contains(&ext.len()) => format!("{} · {}", ext.to_uppercase(), size_text(size)),
        _ => size_text(size),
    }
}

/// "Üyelik sözleşmesi" for `Üyelik sözleşmesi.pdf`: a file item's title from its file's name.
pub fn file_title(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.trim().is_empty() && (1..=5).contains(&ext.len()) => stem.trim().to_owned(),
        _ => name.trim().to_owned(),
    }
}

pub(super) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS files (id BLOB PRIMARY KEY, item BLOB NOT NULL, data BLOB NOT NULL);
    CREATE INDEX IF NOT EXISTS files_by_item ON files (item);
    -- Sync: the SHA-256 of each file's sealed bytes (its blob's name), worked out once.
    CREATE TABLE IF NOT EXISTS file_blobs (id BLOB PRIMARY KEY, sha BLOB NOT NULL);
    -- Sync: files another device's snapshot lists whose bytes aren't here yet (fetched by a round).
    CREATE TABLE IF NOT EXISTS pending_files (id BLOB PRIMARY KEY, item BLOB NOT NULL, sha BLOB NOT NULL, size INTEGER NOT NULL);
    CREATE INDEX IF NOT EXISTS pending_files_by_sha ON pending_files (sha);
";

pub(super) fn file_context(header: &Header, item: ItemId, file: &[u8; 16]) -> Vec<u8> {
    context("file", &[header.vault_id.as_bytes(), item.as_bytes(), file])
}

/// A file id as the details write it: 32 lowercase hex digits.
pub(super) fn to_hex(file: &[u8; 16]) -> String {
    file.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(super) fn parse_id(text: &str) -> Option<[u8; 16]> {
    if text.len() != 32 || !text.is_ascii() {
        return None;
    }
    let mut out = [0u8; 16];
    for (at, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[at * 2..at * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// A file name as kept: its last path part, without control characters, at most 255 characters.
fn clean_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cleaned: String = base.chars().filter(|c| !c.is_control()).take(255).collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() { t("File").to_owned() } else { cleaned.to_owned() }
}

impl UnlockedVault {
    /// Makes a file item (the Files category) holding one file; nothing stays behind when the
    /// file can't be added.
    pub fn add_file_item(&mut self, title: &str, name: &str, bytes: &[u8], notes: Option<crate::SecretString>) -> Result<ItemId> {
        if bytes.len() > MAX_FILE_SIZE {
            return Err(Error::FileTooLarge);
        }
        let mut overview = Overview::new(ItemKind::Document, title);
        overview.subtitle = file_subtitle(name, bytes.len() as u64);
        let id = self.add(overview, &Details { notes, ..Default::default() })?;
        if let Err(error) = self.attach(id, name, bytes) {
            let _ = self.delete(id);
            return Err(error);
        }
        Ok(id)
    }

    /// Seals `bytes` as a new file of item `id` and lists it in the item's details (a new
    /// revision, so other devices hear of it).
    pub fn attach(&mut self, id: ItemId, name: &str, bytes: &[u8]) -> Result<Attachment> {
        if bytes.len() > MAX_FILE_SIZE {
            return Err(Error::FileTooLarge);
        }
        let (item_key, ..) = self.load_item(id)?;
        let file: [u8; 16] = keycove_crypto::random_array()?;
        let sealed = seal(&item_key, bytes, &file_context(&self.header, id, &file))?;
        let mut details = self.details(id)?;
        let attachment = Attachment {
            id: to_hex(&file),
            name: clean_name(name),
            size: bytes.len() as u64,
            added_at: crate::now_ms(),
        };
        details.files.push(attachment.clone());
        let overview = self.entry(id).ok_or(Error::NotFound)?.overview.clone();
        self.conn.execute(
            "INSERT INTO files (id, item, data) VALUES (?1, ?2, ?3)",
            params![&file[..], &id.as_bytes()[..], sealed],
        )?;
        if let Err(error) = self.update(id, overview, Some(&details)) {
            self.conn.execute("DELETE FROM files WHERE id = ?1", params![&file[..]])?;
            return Err(error);
        }
        Ok(attachment)
    }

    /// Decrypts one of an item's files. Drop the result as soon as it is saved or shown.
    pub fn file(&self, id: ItemId, file_id: &str) -> Result<SecretBytes> {
        let file = parse_id(file_id).ok_or(Error::NotFound)?;
        let (item_key, ..) = self.load_item(id)?;
        let data: Vec<u8> = self
            .conn
            .query_row(
                "SELECT data FROM files WHERE id = ?1 AND item = ?2",
                params![&file[..], &id.as_bytes()[..]],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(Error::NotFound)?;
        open(&item_key, &data, &file_context(&self.header, id, &file)).map_err(|_| Error::Corrupt(t("a file does not open")))
    }

    /// Whether this device holds the bytes of the file (it may not yet, while sync is behind).
    pub fn has_file(&self, id: ItemId, file_id: &str) -> bool {
        parse_id(file_id).is_some_and(|file| {
            self.conn
                .query_row(
                    "SELECT 1 FROM files WHERE id = ?1 AND item = ?2",
                    params![&file[..], &id.as_bytes()[..]],
                    |_| Ok(()),
                )
                .is_ok()
        })
    }

    /// Removes one of an item's files: from its details, and its bytes for good.
    pub fn detach(&mut self, id: ItemId, file_id: &str) -> Result<()> {
        let mut details = self.details(id)?;
        let before = details.files.len();
        details.files.retain(|file| file.id != file_id);
        if details.files.len() == before {
            return Err(Error::NotFound);
        }
        let overview = self.entry(id).ok_or(Error::NotFound)?.overview.clone();
        self.update(id, overview, Some(&details))?;
        if let Some(file) = parse_id(file_id) {
            self.conn.execute(
                "DELETE FROM files WHERE id = ?1 AND item = ?2",
                params![&file[..], &id.as_bytes()[..]],
            )?;
            // One still on its way from another device isn't fetched any more.
            self.conn.execute(
                "DELETE FROM pending_files WHERE id = ?1 AND item = ?2",
                params![&file[..], &id.as_bytes()[..]],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Details, ItemKind, Overview};
    use crate::vault::Vault;
    use keycove_crypto::KdfParams;

    fn vault() -> (tempfile::TempDir, UnlockedVault) {
        let dir = tempfile::tempdir().unwrap();
        let password = SecretBytes::from_slice(b"files test");
        let (vault, _) = Vault::create_with(&dir.path().join("v.keycove"), &password, KdfParams::MINIMUM).unwrap();
        (dir, vault)
    }

    fn document(vault: &mut UnlockedVault) -> ItemId {
        vault.add(Overview::new(ItemKind::Document, "Passport"), &Details::default()).unwrap()
    }

    #[test]
    fn attaches_reads_and_detaches() {
        let (_dir, mut vault) = vault();
        let id = document(&mut vault);
        let pdf = b"%PDF-1.7 made-up".to_vec();
        let attachment = vault.attach(id, "C:\\scans\\pass\u{7}port.pdf", &pdf).unwrap();
        assert_eq!(attachment.name, "passport.pdf");
        assert_eq!(attachment.size, pdf.len() as u64);
        assert_eq!(vault.details(id).unwrap().files, std::slice::from_ref(&attachment));
        assert_eq!(vault.file(id, &attachment.id).unwrap().expose(), &pdf[..]);
        assert!(vault.has_file(id, &attachment.id));

        // An ordinary save that drops the list keeps the bytes.
        let overview = vault.entry(id).unwrap().overview.clone();
        vault.update(id, overview, Some(&Details::default())).unwrap();
        assert!(vault.has_file(id, &attachment.id));

        let mut details = vault.details(id).unwrap();
        details.files.push(attachment.clone());
        let overview = vault.entry(id).unwrap().overview.clone();
        vault.update(id, overview, Some(&details)).unwrap();
        vault.detach(id, &attachment.id).unwrap();
        assert!(vault.details(id).unwrap().files.is_empty());
        assert!(!vault.has_file(id, &attachment.id));
        assert!(matches!(vault.file(id, &attachment.id), Err(Error::NotFound)));
    }

    #[test]
    fn a_file_opens_only_with_its_own_item() {
        let (_dir, mut vault) = vault();
        let (first, second) = (document(&mut vault), document(&mut vault));
        let attachment = vault.attach(first, "a.txt", b"secret").unwrap();
        assert!(matches!(vault.file(second, &attachment.id), Err(Error::NotFound)));
        // Moving the sealed bytes to another item does not open them.
        let file = parse_id(&attachment.id).unwrap();
        vault
            .conn
            .execute("UPDATE files SET item = ?1 WHERE id = ?2", params![&second.as_bytes()[..], &file[..]])
            .unwrap();
        assert!(matches!(vault.file(second, &attachment.id), Err(Error::Corrupt(_))));
    }

    #[test]
    fn refuses_large_files_and_forgets_deleted_items() {
        let (_dir, mut vault) = vault();
        let id = document(&mut vault);
        assert!(matches!(vault.attach(id, "big.bin", &vec![0; MAX_FILE_SIZE + 1]), Err(Error::FileTooLarge)));
        let attachment = vault.attach(id, "small.bin", &[1, 2, 3]).unwrap();
        vault.delete(id).unwrap();
        let left: i64 = vault.conn.query_row("SELECT COUNT(*) FROM files", [], |row| row.get(0)).unwrap();
        assert_eq!(left, 0, "{attachment:?}");
    }

    #[test]
    fn file_ids_round_trip() {
        let id = [0xab; 16];
        assert_eq!(parse_id(&to_hex(&id)), Some(id));
        assert_eq!(parse_id("zz"), None);
    }
}
