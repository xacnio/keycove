// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! The protected section: a vault inside the vault for technical kinds, with its own password.
//!
//! ```text
//! meta:  section = kdf | salt | section key (sealed by its own unlock key) | check (sealed by section key)
//! items: item_key = seal(vault key, seal(section key, item key))
//!        overview = seal(vault key, stub: kind and times only)
//!        protected_overview = seal(section key, the real overview)
//! ```
//! The section key comes from the section password and Secret Key and is never wrapped by the
//! vault key, so the master password alone opens no section item.

use keycove_i18n::t;
use super::{UnlockedVault, context};
use crate::encoding::{from_secret_json, to_secret_json};
use crate::{Error, ItemId, Result, VaultId};
use keycove_crypto::kdf::SALT_LEN;
use keycove_crypto::seal::{open, open_key, seal, seal_key};
use keycove_crypto::{AccountSecretKey, KdfParams, Key, SecretBytes, derive_unlock_key_opt};
use rusqlite::{Connection, OptionalExtension, params};

const CHECK_PLAINTEXT: &[u8] = b"keycove protected section";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionHeader {
    kdf: KdfParams,
    salt: [u8; SALT_LEN],
    wrapped_key: Vec<u8>,
    check: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionState {
    /// No protected section: every item opens with the vault key.
    Off,
    Locked,
    Open,
}

#[derive(Debug, Clone, Copy)]
pub struct SectionParams {
    kdf: KdfParams,
    salt: [u8; SALT_LEN],
}

/// Derived section password (up to about a second on a phone: off the UI thread).
pub struct SectionPassword {
    kdf: KdfParams,
    salt: [u8; SALT_LEN],
    unlock_key: Key,
}

impl SectionPassword {
    /// Fresh salt, for a new section or password.
    pub fn new(password: &SecretBytes, secret_key: &AccountSecretKey) -> Result<Self> {
        Self::with(KdfParams::RECOMMENDED, keycove_crypto::random_array()?, password, Some(secret_key))
    }

    /// Password-only vault: no Secret Key.
    pub fn new_opt(password: &SecretBytes, secret_key: Option<&AccountSecretKey>) -> Result<Self> {
        Self::with(KdfParams::RECOMMENDED, keycove_crypto::random_array()?, password, secret_key)
    }

    /// For opening the existing section.
    pub fn derive(params: SectionParams, password: &SecretBytes, secret_key: &AccountSecretKey) -> Result<Self> {
        Self::with(params.kdf, params.salt, password, Some(secret_key))
    }

    /// As [`Self::derive`], for a password-only vault.
    pub fn derive_opt(params: SectionParams, password: &SecretBytes, secret_key: Option<&AccountSecretKey>) -> Result<Self> {
        Self::with(params.kdf, params.salt, password, secret_key)
    }

    /// A fresh salt at the cost of the section being renewed.
    pub(super) fn renew(params: SectionParams, password: &SecretBytes, secret_key: Option<&AccountSecretKey>) -> Result<Self> {
        Self::with(params.kdf, keycove_crypto::random_array()?, password, secret_key)
    }

    #[cfg(test)]
    pub(crate) fn fast(password: &SecretBytes, secret_key: &AccountSecretKey) -> Result<Self> {
        Self::with(KdfParams::MINIMUM, keycove_crypto::random_array()?, password, Some(secret_key))
    }

    fn with(kdf: KdfParams, salt: [u8; SALT_LEN], password: &SecretBytes, secret_key: Option<&AccountSecretKey>) -> Result<Self> {
        kdf.validate()?;
        let unlock_key = derive_unlock_key_opt(password, secret_key, &salt, kdf)?;
        Ok(Self { kdf, salt, unlock_key })
    }
}

fn kdf_bytes(kdf: &KdfParams) -> [u8; 12] {
    let mut out = [0u8; 12];
    out[..4].copy_from_slice(&kdf.memory_kib.to_le_bytes());
    out[4..8].copy_from_slice(&kdf.iterations.to_le_bytes());
    out[8..].copy_from_slice(&kdf.parallelism.to_le_bytes());
    out
}

fn key_context(vault_id: VaultId, kdf: &KdfParams, salt: &[u8]) -> Vec<u8> {
    context("section-key", &[vault_id.as_bytes(), &kdf_bytes(kdf), salt])
}

fn check_context(vault_id: VaultId) -> Vec<u8> {
    context("section-check", &[vault_id.as_bytes()])
}

impl SectionHeader {
    fn make(vault_id: VaultId, password: &SectionPassword, section_key: &Key) -> Result<Self> {
        Ok(Self {
            kdf: password.kdf,
            salt: password.salt,
            wrapped_key: seal_key(&password.unlock_key, section_key, &key_context(vault_id, &password.kdf, &password.salt))?,
            check: seal(section_key, CHECK_PLAINTEXT, &check_context(vault_id))?,
        })
    }

    pub(super) fn fits(&self, vault_id: VaultId, key: &Key) -> bool {
        open(key, &self.check, &check_context(vault_id)).is_ok()
    }

    pub(super) fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&kdf_bytes(&self.kdf));
        out.extend_from_slice(&self.salt);
        out.extend_from_slice(&(self.wrapped_key.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.wrapped_key);
        out.extend_from_slice(&(self.check.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.check);
        out
    }

    pub(super) fn decode(bytes: &[u8]) -> Result<Self> {
        let bad = || Error::Corrupt(t("bad protected section header"));
        let take = |at: &mut usize, len: usize| -> Result<&[u8]> {
            let part = bytes.get(*at..*at + len).ok_or_else(bad)?;
            *at += len;
            Ok(part)
        };
        let mut at = 0;
        let kdf = take(&mut at, 12)?;
        let word = |offset: usize| u32::from_le_bytes(kdf[offset..offset + 4].try_into().expect("4 bytes"));
        let kdf = KdfParams {
            memory_kib: word(0),
            iterations: word(4),
            parallelism: word(8),
        };
        kdf.validate()?;
        let salt: [u8; SALT_LEN] = take(&mut at, SALT_LEN)?.try_into().map_err(|_| bad())?;
        let blob = |at: &mut usize| -> Result<Vec<u8>> {
            let len = u32::from_le_bytes(take(at, 4)?.try_into().map_err(|_| bad())?) as usize;
            Ok(take(at, len)?.to_vec())
        };
        let wrapped_key = blob(&mut at)?;
        let check = blob(&mut at)?;
        if at != bytes.len() {
            return Err(bad());
        }
        Ok(Self { kdf, salt, wrapped_key, check })
    }
}

pub(super) fn read(conn: &Connection) -> Result<Option<SectionHeader>> {
    let bytes: Option<Vec<u8>> =
        conn.query_row("SELECT value FROM meta WHERE key = 'section'", [], |row| row.get(0)).optional()?;
    bytes.map(|bytes| SectionHeader::decode(&bytes)).transpose()
}

pub(super) fn changed_at(conn: &Connection) -> Result<i64> {
    let bytes: Option<Vec<u8>> =
        conn.query_row("SELECT value FROM meta WHERE key = 'section_changed_at'", [], |row| row.get(0)).optional()?;
    Ok(bytes.and_then(|bytes| bytes.try_into().ok()).map(i64::from_le_bytes).unwrap_or(0))
}

/// Stores the section (or its removal) with a timestamp for other devices to follow.
pub(super) fn write(conn: &Connection, header: Option<&SectionHeader>, at: i64) -> Result<()> {
    match header {
        Some(header) => conn.execute("INSERT OR REPLACE INTO meta (key, value) VALUES ('section', ?1)", params![header.encode()])?,
        None => conn.execute("DELETE FROM meta WHERE key = 'section'", [])?,
    };
    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('section_changed_at', ?1)",
        params![&at.to_le_bytes()[..]],
    )?;
    Ok(())
}

impl UnlockedVault {
    pub fn section_state(&self) -> SectionState {
        match (&self.section, &self.section_key) {
            (None, _) => SectionState::Off,
            (Some(_), None) => SectionState::Locked,
            (Some(_), Some(_)) => SectionState::Open,
        }
    }

    pub fn section_params(&self) -> Option<SectionParams> {
        self.section.as_ref().map(|header| SectionParams {
            kdf: header.kdf,
            salt: header.salt,
        })
    }

    /// Every technical kind, once a section exists. Errors while locked.
    pub(super) fn protects(&self, kind: crate::model::ItemKind) -> Result<bool> {
        if self.section.is_none() || !kind.has_values() {
            Ok(false)
        } else if self.section_key.is_none() {
            Err(Error::SectionLocked)
        } else {
            Ok(true)
        }
    }

    /// Checks with [`crate::strength::check_new_section`] and against the master password,
    /// then derives (about a second).
    pub fn new_section_password(&self, password: &SecretBytes, confirm: &SecretBytes, secret_key: Option<&AccountSecretKey>) -> Result<SectionPassword> {
        crate::strength::check_new_section(password.expose(), confirm.expose()).map_err(Error::NewPassword)?;
        if self.verify_password_opt(password, secret_key).unwrap_or(false) {
            return Err(Error::NewPassword(crate::strength::PasswordProblem::SameAsMaster));
        }
        SectionPassword::new_opt(password, secret_key)
    }

    /// Makes the section and moves the technical items into it. Returns how many moved.
    pub fn create_section(&mut self, password: &SectionPassword) -> Result<usize> {
        if self.section.is_some() {
            return Err(Error::AlreadyExists);
        }
        let section_key = Key::generate()?;
        let header = SectionHeader::make(self.header.vault_id, password, &section_key)?;
        self.section = Some(header);
        self.section_key = Some(section_key);
        let moved = self.move_items(true);
        let saved = moved.and_then(|moved| {
            write(&self.conn, self.section.as_ref(), crate::now_ms())?;
            Ok(moved)
        });
        if saved.is_err() {
            self.section = None;
            self.section_key = None;
        }
        self.reload_entries()?;
        saved
    }

    /// Opens the section with its password. A wrong one is `WrongCredentials`.
    pub fn unlock_section(&mut self, password: &SectionPassword) -> Result<()> {
        let key = self.section_key_for(password)?;
        self.unlock_section_with_key(key)
    }

    /// Whether `password` opens the section. Changes nothing.
    pub fn section_password_fits(&self, password: &SectionPassword) -> bool {
        self.section_key_for(password).is_ok()
    }

    /// The section key `password` opens, without opening the section. A wrong one is `WrongCredentials`.
    pub(super) fn section_key_for(&self, password: &SectionPassword) -> Result<Key> {
        let header = self.section.as_ref().ok_or(Error::NotFound)?;
        open_key(&password.unlock_key, &header.wrapped_key, &key_context(self.header.vault_id, &header.kdf, &header.salt))
            .map_err(|_| Error::WrongCredentials)
    }

    /// Opens the section with a key released by Windows Hello.
    pub fn unlock_section_with_key(&mut self, key: Key) -> Result<()> {
        let header = self.section.as_ref().ok_or(Error::NotFound)?;
        if !header.fits(self.header.vault_id, &key) {
            return Err(Error::WrongCredentials);
        }
        self.section_key = Some(key);
        // Technical items added on a device that had not heard of the section yet go in now.
        self.move_items(true)?;
        self.reload_entries()
    }

    /// A copy of the section key, for wrapping under Windows Hello.
    pub fn export_section_key(&self) -> Option<Key> {
        self.section_key.as_ref().map(Key::try_clone)
    }

    /// Forgets the section key and what its items are called.
    pub fn lock_section(&mut self) -> Result<()> {
        if self.section_key.take().is_some() {
            self.reload_entries()?;
        }
        Ok(())
    }

    /// Wraps the section key under a new password. The items stay as they are.
    pub fn change_section_password(&mut self, password: &SectionPassword) -> Result<()> {
        let key = self.section_key.as_ref().ok_or(Error::SectionLocked)?;
        let header = SectionHeader::make(self.header.vault_id, password, key)?;
        write(&self.conn, Some(&header), crate::now_ms())?;
        self.section = Some(header);
        Ok(())
    }

    /// Moves every item out of the section and removes it. Needs the section open.
    pub fn remove_section(&mut self) -> Result<usize> {
        if self.section_key.is_none() {
            return Err(Error::SectionLocked);
        }
        let moved = self.move_items(false)?;
        write(&self.conn, None, crate::now_ms())?;
        self.section = None;
        self.section_key = None;
        self.reload_entries()?;
        Ok(moved)
    }

    /// Re-wraps the technical items in or out as new revisions so they sync. All or none.
    ///
    /// Going in, an item also gets a new key, and its files are sealed again under new file ids:
    /// an older copy of the vault holds the old key under the vault key alone, and must not open
    /// what the item holds from now on. An item whose files haven't all arrived keeps its key.
    fn move_items(&mut self, into: bool) -> Result<usize> {
        let mut rows = Vec::new();
        let mut new_files: Vec<([u8; 16], ItemId, Vec<u8>)> = Vec::new();
        let mut old_files: Vec<[u8; 16]> = Vec::new();
        for entry in &self.entries {
            if !entry.overview.kind.has_values() {
                continue;
            }
            let (item_key, revision, sealed_details, protected) = self.load_item(entry.id)?;
            if protected == into {
                continue;
            }
            let plaintext = open(&item_key, &sealed_details, &self.content_context("details", entry.id, revision))
                .map_err(|_| Error::Corrupt(t("item details do not open")))?;
            let mut details: crate::Details = from_secret_json(&plaintext)?;
            let mut item_key = item_key;
            if into && let Some((key, files)) = self.rekey_files(entry.id, &item_key, &mut details)? {
                item_key = key;
                for (old, new, sealed) in files {
                    old_files.push(old);
                    new_files.push((new, entry.id, sealed));
                }
            }
            let mut overview = entry.overview.clone();
            overview.updated_at = crate::now_ms().max(overview.updated_at + 1);
            let revision = revision + 1;
            let key = self.wrap_item_key(entry.id, &item_key, into)?;
            let (sealed_overview, protected_overview, sealed_details) =
                self.seal_content(entry.id, revision, &item_key, &overview, &details, into)?;
            rows.push((entry.id, revision, key, sealed_overview, protected_overview, sealed_details));
        }
        let tx = self.conn.transaction()?;
        for (id, revision, key, overview, protected_overview, details) in &rows {
            tx.execute(
                "UPDATE items SET revision = ?2, item_key = ?3, overview = ?4, protected_overview = ?5, details = ?6 WHERE id = ?1",
                params![&id.as_bytes()[..], revision, key, overview, protected_overview, details],
            )?;
        }
        for (file, item, sealed) in &new_files {
            tx.execute("INSERT INTO files (id, item, data) VALUES (?1, ?2, ?3)", params![&file[..], &item.as_bytes()[..], sealed])?;
        }
        for file in &old_files {
            tx.execute("DELETE FROM files WHERE id = ?1", params![&file[..]])?;
        }
        tx.commit()?;
        self.seal_state()?;
        Ok(rows.len())
    }

    /// A new key for `id`, with each of its files sealed under it as a new file id, and `details`
    /// pointing at those. `None` when a file's bytes aren't here yet (sync is behind).
    #[allow(clippy::type_complexity)]
    fn rekey_files(
        &self,
        id: ItemId,
        old_key: &Key,
        details: &mut crate::Details,
    ) -> Result<Option<(Key, Vec<([u8; 16], [u8; 16], Vec<u8>)>)>> {
        let new_key = Key::generate()?;
        let mut files = Vec::with_capacity(details.files.len());
        for attachment in &details.files {
            let Some(old) = super::files::parse_id(&attachment.id) else {
                return Ok(None);
            };
            let data: Option<Vec<u8>> = self
                .conn
                .query_row("SELECT data FROM files WHERE id = ?1 AND item = ?2", params![&old[..], &id.as_bytes()[..]], |row| row.get(0))
                .optional()?;
            let Some(data) = data else {
                return Ok(None);
            };
            let bytes = open(old_key, &data, &super::files::file_context(&self.header, id, &old))
                .map_err(|_| Error::Corrupt(t("a file does not open")))?;
            let new: [u8; 16] = keycove_crypto::random_array()?;
            let sealed = seal(&new_key, bytes.expose(), &super::files::file_context(&self.header, id, &new))?;
            files.push((old, new, sealed));
        }
        for (attachment, (_, new, _)) in details.files.iter_mut().zip(&files) {
            attachment.id = super::files::to_hex(new);
        }
        Ok(Some((new_key, files)))
    }

    pub(super) fn wrap_item_key(&self, id: ItemId, item_key: &Key, protected: bool) -> Result<Vec<u8>> {
        if !protected {
            return Ok(seal_key(&self.vault_key, item_key, &self.item_key_context(id))?);
        }
        let section_key = self.section_key.as_ref().ok_or(Error::SectionLocked)?;
        let inner = seal_key(section_key, item_key, &self.section_item_key_context(id))?;
        Ok(seal(&self.vault_key, &inner, &self.protected_item_key_context(id))?)
    }

    pub(super) fn unwrap_item_key(&self, id: ItemId, sealed: &[u8], protected: bool) -> Result<Key> {
        let damaged = || Error::Corrupt(t("item key does not open"));
        if !protected {
            return open_key(&self.vault_key, sealed, &self.item_key_context(id)).map_err(|_| damaged());
        }
        let section_key = self.section_key.as_ref().ok_or(Error::SectionLocked)?;
        let inner = open(&self.vault_key, sealed, &self.protected_item_key_context(id)).map_err(|_| damaged())?;
        open_key(section_key, inner.expose(), &self.section_item_key_context(id)).map_err(|_| damaged())
    }

    /// The outer layer of a protected item's key opens with the vault key alone.
    pub(super) fn protected_key_opens(&self, id: ItemId, sealed: &[u8]) -> bool {
        open(&self.vault_key, sealed, &self.protected_item_key_context(id)).is_ok()
    }

    pub(super) fn seal_protected_overview(&self, id: ItemId, revision: i64, overview: &crate::Overview) -> Result<Vec<u8>> {
        let section_key = self.section_key.as_ref().ok_or(Error::SectionLocked)?;
        let json = to_secret_json(overview)?;
        Ok(seal(section_key, json.expose(), &self.content_context("protected-overview", id, revision))?)
    }

    pub(super) fn section_item_key_context(&self, id: ItemId) -> Vec<u8> {
        context("section-item-key", &[self.header.vault_id.as_bytes(), id.as_bytes()])
    }

    pub(super) fn protected_item_key_context(&self, id: ItemId) -> Vec<u8> {
        context("protected-item-key", &[self.header.vault_id.as_bytes(), id.as_bytes()])
    }

    pub(super) fn reload_entries(&mut self) -> Result<()> {
        self.entries = super::load_entries(&self.conn, &self.header, &self.vault_key, self.section_key.as_ref())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ItemKind, Overview};
    use crate::vault::Vault;
    use crate::{Details, SecretString};

    fn password(text: &str) -> SecretBytes {
        SecretBytes::from_slice(text.as_bytes())
    }

    fn server(title: &str, secret: &str) -> (Overview, Details) {
        let overview = Overview::new(ItemKind::Server, title);
        let details = Details {
            password: Some(SecretString::new(secret)),
            ..Default::default()
        };
        (overview, details)
    }

    fn setup() -> (tempfile::TempDir, UnlockedVault, AccountSecretKey) {
        let dir = tempfile::tempdir().unwrap();
        let (vault, secret_key) =
            Vault::create_with(&dir.path().join("v.kcvault"), &password("master"), KdfParams::MINIMUM).unwrap();
        (dir, vault, secret_key)
    }

    #[test]
    fn technical_items_move_in_and_hide_while_locked() {
        let (dir, mut vault, secret_key) = setup();
        let (overview, details) = server("Prod sunucusu", "srv-secret-1");
        let server_id = vault.add(overview, &details).unwrap();
        let login = vault.add(Overview::new(ItemKind::Login, "GitHub"), &Details::default()).unwrap();

        let moved = vault.create_section(&SectionPassword::fast(&password("ikinci"), &secret_key).unwrap()).unwrap();
        assert_eq!(moved, 1);
        assert_eq!(vault.section_state(), SectionState::Open);
        assert_eq!(vault.details(server_id).unwrap().password.unwrap().expose(), "srv-secret-1");

        vault.lock_section().unwrap();
        assert_eq!(vault.section_state(), SectionState::Locked);
        let entry = vault.entry(server_id).unwrap();
        assert!(entry.locked && entry.overview.title.is_empty());
        assert!(matches!(vault.details(server_id), Err(Error::SectionLocked)));
        assert!(vault.details(login).is_ok());
        // Nothing technical goes in while it is locked.
        let (overview, details) = server("Yeni", "x");
        assert!(matches!(vault.add(overview, &details), Err(Error::SectionLocked)));

        // The master password alone, from the file, sees no title or secret of the section.
        let path = dir.path().join("v.kcvault");
        drop(vault);
        let reopened = Vault::open(&path).unwrap().unlock(&password("master"), &secret_key).unwrap();
        let entry = reopened.entry(server_id).unwrap();
        assert!(entry.locked && entry.overview.title.is_empty() && entry.overview.kind == ItemKind::Server);
        let mut reopened = reopened;
        let params = reopened.section_params().unwrap();
        let wrong = SectionPassword::derive(params, &password("yanlış"), &secret_key).unwrap();
        assert!(matches!(reopened.unlock_section(&wrong), Err(Error::WrongCredentials)));
        let right = SectionPassword::derive(params, &password("ikinci"), &secret_key).unwrap();
        reopened.unlock_section(&right).unwrap();
        assert_eq!(reopened.entry(server_id).unwrap().overview.title, "Prod sunucusu");
        assert_eq!(reopened.details(server_id).unwrap().password.unwrap().expose(), "srv-secret-1");

        let bytes = std::fs::read(&path).unwrap();
        for needle in [b"Prod sunucusu".as_slice(), b"srv-secret-1"] {
            assert!(!bytes.windows(needle.len()).any(|window| window == needle));
        }
    }

    #[test]
    fn moving_in_gives_a_new_key_and_new_file_ids() {
        let (_dir, mut vault, secret_key) = setup();
        let (overview, details) = server("Prod", "srv-secret-1");
        let id = vault.add(overview, &details).unwrap();
        let attachment = vault.attach(id, "id_ed25519", b"private key bytes").unwrap();
        let (old_key, ..) = vault.load_item(id).unwrap();

        vault.create_section(&SectionPassword::fast(&password("ikinci"), &secret_key).unwrap()).unwrap();
        let (new_key, revision, sealed, protected) = vault.load_item(id).unwrap();
        assert!(protected);
        // What the item holds now doesn't open with the key an older copy of the vault has.
        assert!(open(&old_key, &sealed, &vault.content_context("details", id, revision)).is_err());
        assert!(open(&new_key, &sealed, &vault.content_context("details", id, revision)).is_ok());

        let details = vault.details(id).unwrap();
        assert_eq!(details.password.unwrap().expose(), "srv-secret-1");
        assert_eq!(details.files.len(), 1);
        assert_ne!(details.files[0].id, attachment.id);
        assert_eq!(details.files[0].name, attachment.name);
        assert!(!vault.has_file(id, &attachment.id));
        assert_eq!(vault.file(id, &details.files[0].id).unwrap().expose(), b"private key bytes");
    }

    #[test]
    fn edits_new_items_password_change_and_removal() {
        let (_dir, mut vault, secret_key) = setup();
        vault.create_section(&SectionPassword::fast(&password("iki"), &secret_key).unwrap()).unwrap();
        let (overview, details) = server("DB", "first");
        let id = vault.add(overview, &details).unwrap();
        let mut overview = vault.entry(id).unwrap().overview.clone();
        overview.title = "DB (prod)".into();
        let details = Details {
            password: Some(SecretString::new("second")),
            ..Default::default()
        };
        vault.update(id, overview, Some(&details)).unwrap();
        vault.edit_overview(id, |overview| overview.favorite = true).unwrap();
        assert_eq!(vault.details(id).unwrap().password.unwrap().expose(), "second");

        let key = vault.export_section_key().unwrap();
        vault.change_section_password(&SectionPassword::fast(&password("üç"), &secret_key).unwrap()).unwrap();
        vault.lock_section().unwrap();
        // The key itself did not change: a Hello copy still opens it.
        vault.unlock_section_with_key(key).unwrap();
        assert!(vault.entry(id).unwrap().overview.favorite);

        assert_eq!(vault.remove_section().unwrap(), 1);
        assert_eq!(vault.section_state(), SectionState::Off);
        assert_eq!(vault.entry(id).unwrap().overview.title, "DB (prod)");
        assert!(!vault.entry(id).unwrap().locked);
        assert_eq!(vault.details(id).unwrap().password.unwrap().expose(), "second");
    }

    #[test]
    fn header_round_trips() {
        let (_dir, mut vault, secret_key) = setup();
        vault.create_section(&SectionPassword::fast(&password("x"), &secret_key).unwrap()).unwrap();
        let header = vault.section.clone().unwrap();
        assert_eq!(SectionHeader::decode(&header.encode()).unwrap(), header);
        assert!(SectionHeader::decode(&header.encode()[1..]).is_err());
    }
}
