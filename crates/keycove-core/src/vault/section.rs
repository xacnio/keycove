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
use super::{Entry, UnlockedVault, context};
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
    /// Fresh salt, for a new section or password, at the default cost.
    pub fn new(password: &SecretBytes, secret_key: &AccountSecretKey) -> Result<Self> {
        Self::with(KdfParams::RECOMMENDED, keycove_crypto::random_array()?, password, Some(secret_key))
    }

    /// Password-only vault: no Secret Key.
    pub fn new_opt(password: &SecretBytes, secret_key: Option<&AccountSecretKey>) -> Result<Self> {
        Self::with(KdfParams::RECOMMENDED, keycove_crypto::random_array()?, password, secret_key)
    }

    /// Fresh salt, at [`UnlockedVault::new_section_cost`]. No Secret Key for a password-only vault.
    pub fn new_at(kdf: KdfParams, password: &SecretBytes, secret_key: Option<&AccountSecretKey>) -> Result<Self> {
        Self::with(kdf, keycove_crypto::random_array()?, password, secret_key)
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
    // A lost header is no removal for other devices to follow, and any of theirs replaces it.
    if read(conn)?.is_none() && has_protected_rows(conn)? {
        return Ok(0);
    }
    let bytes: Option<Vec<u8>> =
        conn.query_row("SELECT value FROM meta WHERE key = 'section_changed_at'", [], |row| row.get(0)).optional()?;
    Ok(bytes.and_then(|bytes| bytes.try_into().ok()).map(i64::from_le_bytes).unwrap_or(0))
}

/// Protected items without a section header: the header was lost or taken out of the file, since
/// [`UnlockedVault::remove_section`] moves every item out first.
pub(super) fn has_protected_rows(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row("SELECT EXISTS (SELECT 1 FROM items WHERE protected_overview IS NOT NULL)", [], |row| row.get(0))?)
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

/// Headers another device's section replaced while items were left under them, oldest first. Kept
/// here only: without one, nobody could open its items again.
const RETIRED_KEY: &str = "section_retired";
const MAX_RETIRED: usize = 4;

fn read_retired(conn: &Connection) -> Result<Vec<SectionHeader>> {
    let bytes: Option<Vec<u8>> =
        conn.query_row("SELECT value FROM meta WHERE key = ?1", params![RETIRED_KEY], |row| row.get(0)).optional()?;
    let bytes = bytes.unwrap_or_default();
    let mut rest = bytes.as_slice();
    let mut out = Vec::new();
    while let Some((len, after)) = rest.split_first_chunk::<4>() {
        let Some(header) = after.get(..u32::from_le_bytes(*len) as usize) else { break };
        rest = &after[header.len()..];
        out.extend(SectionHeader::decode(header));
    }
    Ok(out)
}

pub(super) fn retire(conn: &Connection, header: &SectionHeader) -> Result<()> {
    let mut kept = read_retired(conn)?;
    if kept.contains(header) {
        return Ok(());
    }
    kept.push(header.clone());
    let skip = kept.len().saturating_sub(MAX_RETIRED);
    let mut bytes = Vec::new();
    for header in &kept[skip..] {
        let header = header.encode();
        bytes.extend_from_slice(&(header.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&header);
    }
    conn.execute("INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)", params![RETIRED_KEY, bytes])?;
    Ok(())
}

/// Going in, an earlier section's items stay as they are; they are in already.
fn belongs_in(entry: &Entry) -> bool {
    entry.overview.kind.goes_in_section() && !entry.locked
}

impl UnlockedVault {
    pub fn section_state(&self) -> SectionState {
        match (&self.section, &self.section_key) {
            (None, _) if self.section_header_lost() => SectionState::Locked,
            (None, _) => SectionState::Off,
            (Some(_), None) => SectionState::Locked,
            (Some(_), Some(_)) => SectionState::Open,
        }
    }

    /// Protected items are left but their section's header is gone: treated as locked, never as off,
    /// until another device's copy brings it back.
    fn section_header_lost(&self) -> bool {
        self.section.is_none() && self.entries.iter().any(|entry| entry.locked)
    }

    pub fn section_params(&self) -> Option<SectionParams> {
        self.section.as_ref().map(|header| SectionParams {
            kdf: header.kdf,
            salt: header.salt,
        })
    }

    /// Whether items of `kind` belong in the section, locked or not.
    pub fn section_holds(&self, kind: crate::model::ItemKind) -> bool {
        kind.goes_in_section() && self.section_state() != SectionState::Off
    }

    /// Every technical kind, once a section exists. Errors while locked.
    pub(super) fn protects(&self, kind: crate::model::ItemKind) -> Result<bool> {
        if !kind.goes_in_section() || (self.section.is_none() && !self.section_header_lost()) {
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
        crate::strength::check_new_section(password.expose(), confirm.expose(), !self.needs_secret_key()).map_err(Error::NewPassword)?;
        if self.verify_password_opt(password, secret_key).unwrap_or(false) {
            return Err(Error::NewPassword(crate::strength::PasswordProblem::SameAsMaster));
        }
        SectionPassword::new_at(self.new_section_cost(), password, if self.needs_secret_key() { secret_key } else { None })
    }

    /// For [`SectionPassword::new_at`]: the cost chosen for the vault holds for its second password too.
    pub fn new_section_cost(&self) -> KdfParams {
        let (chosen, floor) = (self.header.kdf, KdfParams::RECOMMENDED);
        KdfParams {
            memory_kib: chosen.memory_kib.max(floor.memory_kib),
            iterations: chosen.iterations.max(floor.iterations),
            parallelism: chosen.parallelism.max(floor.parallelism),
        }
    }

    /// Past the last change, or a device whose clock was ahead would put the old section back.
    fn section_time(&self) -> Result<i64> {
        Ok(crate::now_ms().max(changed_at(&self.conn)?.saturating_add(1)))
    }

    /// Makes the section and moves the technical items into it. Returns how many moved.
    pub fn create_section(&mut self, password: &SectionPassword) -> Result<usize> {
        if self.section.is_some() || self.section_header_lost() {
            return Err(Error::AlreadyExists);
        }
        // An item whose file is still on its way would keep the key the master password opens.
        if self.entries.iter().any(|entry| entry.overview.kind.goes_in_section() && self.awaits_files(entry.id)) {
            return Err(Error::FilesNotDownloaded);
        }
        let at = self.section_time()?;
        let section_key = Key::generate()?;
        let header = SectionHeader::make(self.header.vault_id, password, &section_key)?;
        self.section = Some(header);
        self.section_key = Some(section_key);
        // The header first: cut short, unlocking the section moves the rest in.
        let saved = write(&self.conn, self.section.as_ref(), at).and_then(|()| self.move_items(true, belongs_in));
        if saved.is_err() {
            // `move_items` is all or none, so no item needs the header.
            let _ = write(&self.conn, None, at);
            let _ = self.seal_state();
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
        // A replaced header with the same key is the section's own earlier password.
        self.drop_retired(&key)?;
        self.section_key = Some(key);
        // Technical items added on a device that had not heard of the section yet go in now.
        self.move_items(true, belongs_in)?;
        self.reload_entries()?;
        self.let_out()
    }

    /// Wi-Fi networks, which older versions kept in the section, come out. Only once the entries are
    /// read with the section's key: before that they are stubs without a name.
    fn let_out(&mut self) -> Result<()> {
        let out = |entry: &Entry| !entry.locked && entry.overview.kind.has_values() && !entry.overview.kind.goes_in_section();
        if self.move_items(false, out)? > 0 {
            self.reload_entries()?;
        }
        Ok(())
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
        write(&self.conn, Some(&header), self.section_time()?)?;
        self.seal_state()?;
        self.section = Some(header);
        Ok(())
    }

    /// Moves every item out of the section and removes it. Needs the section open.
    pub fn remove_section(&mut self) -> Result<usize> {
        if self.section_key.is_none() {
            return Err(Error::SectionLocked);
        }
        let moved = self.move_items(false, |entry| entry.overview.kind.has_values())?;
        // An item another device changed meanwhile may still arrive under this key.
        if let Some(header) = &self.section {
            retire(&self.conn, header)?;
        }
        write(&self.conn, None, self.section_time()?)?;
        self.seal_state()?;
        self.section = None;
        self.section_key = None;
        self.reload_entries()?;
        Ok(moved)
    }

    /// Re-wraps the `wanted` items in or out as new revisions so they sync. All or none.
    ///
    /// Going in, an item also gets a new key, and its files are sealed again under new file ids:
    /// an older copy of the vault holds the old key under the vault key alone, and must not open
    /// what the item holds from now on. An item whose files haven't all arrived keeps its key.
    fn move_items(&mut self, into: bool, wanted: impl Fn(&Entry) -> bool) -> Result<usize> {
        let mut rows = Vec::new();
        let mut new_files: Vec<([u8; 16], ItemId, Vec<u8>)> = Vec::new();
        let mut old_files: Vec<[u8; 16]> = Vec::new();
        let mut secrets = Vec::new();
        for entry in &self.entries {
            if !wanted(entry) {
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
            if into {
                secrets.extend(super::prefs::secrets_of(&details));
            }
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
        self.forget_generated_values(&secrets)?;
        Ok(rows.len())
    }

    fn drop_retired(&self, key: &Key) -> Result<()> {
        let retired = read_retired(&self.conn)?;
        if retired.iter().any(|header| header.fits(self.header.vault_id, key)) {
            self.conn.execute("DELETE FROM meta WHERE key = ?1", params![RETIRED_KEY])?;
            for header in retired.iter().filter(|header| !header.fits(self.header.vault_id, key)) {
                retire(&self.conn, header)?;
            }
        }
        Ok(())
    }

    fn awaits_files(&self, id: ItemId) -> bool {
        self.conn
            .query_row("SELECT 1 FROM pending_files WHERE item = ?1", params![&id.as_bytes()[..]], |_| Ok(()))
            .is_ok()
    }

    /// Items of an earlier section, left when another device made the section again: with that
    /// section's password (often the same one) they move into this one. Needs the section open.
    /// Costs nothing when there are none. Returns how many moved.
    pub fn rescue_section_items(&mut self, password: &SecretBytes, secret_key: Option<&AccountSecretKey>) -> Result<usize> {
        let Some(section_key) = self.section_key.as_ref().map(Key::try_clone) else {
            return Ok(0);
        };
        let left: Vec<ItemId> = self.entries.iter().filter(|entry| entry.locked).map(|entry| entry.id).collect();
        let retired = if left.is_empty() { Vec::new() } else { read_retired(&self.conn)? };
        let secret_key = if self.needs_secret_key() { secret_key } else { None };
        let mut moved = 0;
        for header in retired {
            let old = SectionPassword::with(header.kdf, header.salt, password, secret_key)?;
            let Ok(old_key) = open_key(&old.unlock_key, &header.wrapped_key, &key_context(self.header.vault_id, &header.kdf, &header.salt)) else {
                continue;
            };
            for id in &left {
                moved += usize::from(self.move_from_section(*id, &old_key, &section_key)?);
            }
        }
        if moved > 0 {
            self.seal_state()?;
            self.reload_entries()?;
            self.let_out()?;
        }
        Ok(moved)
    }

    /// `false` when `old` isn't the key `id` is under.
    fn move_from_section(&self, id: ItemId, old: &Key, new: &Key) -> Result<bool> {
        let (sealed_key, revision, sealed_overview, sealed_details): (Vec<u8>, i64, Option<Vec<u8>>, Vec<u8>) = self.conn.query_row(
            "SELECT item_key, revision, protected_overview, details FROM items WHERE id = ?1",
            params![&id.as_bytes()[..]],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        let Ok(inner) = open(&self.vault_key, &sealed_key, &self.protected_item_key_context(id)) else {
            return Ok(false);
        };
        let (Ok(item_key), Some(sealed_overview)) = (open_key(old, inner.expose(), &self.section_item_key_context(id)), sealed_overview) else {
            return Ok(false);
        };
        let damaged = || Error::Corrupt(t("item details do not open"));
        let overview = open(old, &sealed_overview, &self.content_context("protected-overview", id, revision)).map_err(|_| damaged())?;
        let details = open(&item_key, &sealed_details, &self.content_context("details", id, revision)).map_err(|_| damaged())?;
        let mut overview: crate::Overview = from_secret_json(&overview)?;
        let details: crate::Details = from_secret_json(&details)?;
        overview.updated_at = crate::now_ms().max(overview.updated_at.saturating_add(1));
        let revision = revision + 1;
        let inner = seal_key(new, &item_key, &self.section_item_key_context(id))?;
        let key = seal(&self.vault_key, &inner, &self.protected_item_key_context(id))?;
        let (stub, protected_overview, details) = self.seal_content(id, revision, &item_key, &overview, &details, true)?;
        self.conn.execute(
            "UPDATE items SET revision = ?2, item_key = ?3, overview = ?4, protected_overview = ?5, details = ?6 WHERE id = ?1",
            params![&id.as_bytes()[..], revision, key, stub, protected_overview, details],
        )?;
        Ok(true)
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
    use crate::ItemKind;
    use crate::model::Overview;
    use crate::vault::Vault;
    use crate::{Details, SecretString};

    #[test]
    fn the_generator_history_keeps_nothing_of_the_section() {
        let dir = tempfile::tempdir().unwrap();
        let (mut vault, secret_key) =
            Vault::create_with(&dir.path().join("v.kcvault"), &password("pw"), KdfParams::MINIMUM).unwrap();
        let history = |vault: &UnlockedVault| -> Vec<String> {
            vault.generator_history().iter().map(|entry| entry.password.expose().to_owned()).collect()
        };
        for made in ["before-section", "for-login", "for-server"] {
            vault.remember_generated(made).unwrap();
        }
        let (overview, details) = server("Old", "before-section");
        vault.add(overview, &details).unwrap();
        assert_eq!(history(&vault).len(), 3);
        // Moved in with the section, saved into it, and changed inside it.
        vault.create_section(&SectionPassword::fast(&password("iki"), &secret_key).unwrap()).unwrap();
        assert_eq!(history(&vault), ["for-server", "for-login"]);
        let (overview, details) = server("New", "for-server");
        let id = vault.add(overview, &details).unwrap();
        assert_eq!(history(&vault), ["for-login"]);
        vault.remember_generated("changed").unwrap();
        let (overview, details) = server("New", "changed");
        vault.update(id, overview, Some(&details)).unwrap();
        assert_eq!(history(&vault), ["for-login"]);
        assert!(vault.section_holds(ItemKind::Server) && !vault.section_holds(ItemKind::Login));
    }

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

    /// Puts the Wi-Fi networks in the section, as versions up to desktop 1.1.1 did.
    fn put_wifi_in(vault: &mut UnlockedVault) -> usize {
        let moved = vault.move_items(true, |entry| entry.overview.kind == ItemKind::Wifi).unwrap();
        vault.reload_entries().unwrap();
        moved
    }

    fn wifi(title: &str, secret: &str) -> (Overview, Details) {
        let mut overview = Overview::new(ItemKind::Wifi, title);
        overview.favorite = true;
        overview.tags = vec!["Ev".into()];
        (overview, Details { password: Some(SecretString::new(secret)), ..Default::default() })
    }

    #[test]
    fn wifi_stays_out_of_the_section() {
        let (_dir, mut vault, secret_key) = setup();
        let (overview, details) = wifi("Ev", "wifi-1");
        let id = vault.add(overview, &details).unwrap();
        let moved = vault.create_section(&SectionPassword::fast(&password("iki"), &secret_key).unwrap()).unwrap();
        assert_eq!(moved, 0);
        vault.lock_section().unwrap();
        assert!(!vault.entry(id).unwrap().locked);
        assert_eq!(vault.details(id).unwrap().password.unwrap().expose(), "wifi-1");
        // One can be added while the section is locked, too.
        let (overview, details) = wifi("Kafe", "wifi-2");
        assert!(vault.add(overview, &details).is_ok());
    }

    #[test]
    fn wifi_an_older_version_put_in_comes_out_whole() {
        let (dir, mut vault, secret_key) = setup();
        let (overview, details) = wifi("Ev", "wifi-1");
        let id = vault.add(overview, &details).unwrap();
        let file = vault.attach(id, "modem.txt", b"192.168.1.1").unwrap();
        let (overview, details) = server("Prod", "srv");
        let server_id = vault.add(overview, &details).unwrap();
        vault.create_section(&SectionPassword::fast(&password("iki"), &secret_key).unwrap()).unwrap();
        assert_eq!(put_wifi_in(&mut vault), 1);
        drop(vault);

        let path = dir.path().join("v.kcvault");
        let mut vault = Vault::open(&path).unwrap().unlock(&password("master"), &secret_key).unwrap();
        assert!(vault.entry(id).unwrap().locked && vault.entry(id).unwrap().overview.title.is_empty());
        let params = vault.section_params().unwrap();
        vault.unlock_section(&SectionPassword::derive(params, &password("iki"), &secret_key).unwrap()).unwrap();
        vault.lock_section().unwrap();
        drop(vault);

        // From the file, with the master password alone.
        let vault = Vault::open(&path).unwrap().unlock(&password("master"), &secret_key).unwrap();
        let entry = vault.entry(id).unwrap();
        assert!(!entry.locked && entry.overview.favorite);
        assert_eq!((entry.overview.title.as_str(), entry.overview.tags.as_slice()), ("Ev", ["Ev".to_owned()].as_slice()));
        let details = vault.details(id).unwrap();
        assert_eq!(details.password.unwrap().expose(), "wifi-1");
        assert_eq!((details.files.len(), details.files[0].name.as_str()), (1, file.name.as_str()));
        assert_eq!(vault.file(id, &details.files[0].id).unwrap().expose(), b"192.168.1.1");
        // The server stays in.
        assert!(vault.entry(server_id).unwrap().locked);
    }

    #[test]
    fn removing_the_section_takes_an_older_versions_wifi_out_too() {
        let (_dir, mut vault, secret_key) = setup();
        let (overview, details) = wifi("Ev", "wifi-1");
        let id = vault.add(overview, &details).unwrap();
        vault.create_section(&SectionPassword::fast(&password("iki"), &secret_key).unwrap()).unwrap();
        put_wifi_in(&mut vault);
        assert_eq!(vault.remove_section().unwrap(), 1);
        assert_eq!(vault.section_state(), SectionState::Off);
        assert_eq!(vault.entry(id).unwrap().overview.title, "Ev");
        assert_eq!(vault.details(id).unwrap().password.unwrap().expose(), "wifi-1");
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
