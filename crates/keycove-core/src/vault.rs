// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! The local vault file: SQLite holding only sealed blobs.
//!
//! ```text
//! meta:  format | vault_id | kdf params | salt | vault_key (sealed by AUK) | check (sealed by vault key)
//! items: id | revision | item_key (sealed by vault key) | overview (sealed by vault key) | details (sealed by item key)
//!        | protected_overview (only in the protected section, see [`section`])
//! ```
//! Each blob's context binds purpose, vault id, item id and revision, so blobs can't be swapped.

use keycove_i18n::t;
use crate::encoding::{from_secret_json, to_secret_json};
use crate::{Details, Error, ItemId, Overview, Result, VaultId, strength};
use keycove_crypto::kdf::SALT_LEN;
use keycove_crypto::seal::{open, open_key, seal, seal_key};
use keycove_crypto::{AccountSecretKey, KdfParams, Key, SecretBytes, derive_unlock_key, derive_unlock_key_opt};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::path::Path;

pub mod files;
pub mod prefs;
pub mod rotate;
pub mod screen_capture;
pub mod section;
pub mod shared;
pub mod state_seal;
pub mod sync;

pub use section::{SectionPassword, SectionState};
pub use state_seal::StateSeal;

/// Format written by this version. Newer formats are refused rather than misread.
pub const FORMAT: u32 = 1;
const CHECK_PLAINTEXT: &[u8] = b"keycove vault";

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value BLOB NOT NULL);
    CREATE TABLE IF NOT EXISTS items (
        id BLOB PRIMARY KEY,
        revision INTEGER NOT NULL,
        item_key BLOB NOT NULL,
        overview BLOB NOT NULL,
        details BLOB NOT NULL
    );
    CREATE TABLE IF NOT EXISTS tombstones (id BLOB PRIMARY KEY, deleted_at INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS sync_peers (device BLOB PRIMARY KEY, counter INTEGER NOT NULL);
    -- Counts every change to this file, and never goes down by itself: a device that remembers it
    -- can tell when the file it opens is an older copy than the one it last saw.
    CREATE TABLE IF NOT EXISTS writes (only INTEGER PRIMARY KEY CHECK (only = 1), count INTEGER NOT NULL);
    INSERT OR IGNORE INTO writes (only, count) VALUES (1, 0);
    CREATE TRIGGER IF NOT EXISTS writes_items_insert AFTER INSERT ON items BEGIN UPDATE writes SET count = count + 1; END;
    CREATE TRIGGER IF NOT EXISTS writes_items_update AFTER UPDATE ON items BEGIN UPDATE writes SET count = count + 1; END;
    CREATE TRIGGER IF NOT EXISTS writes_items_delete AFTER DELETE ON items BEGIN UPDATE writes SET count = count + 1; END;
    CREATE TRIGGER IF NOT EXISTS writes_tombstones AFTER INSERT ON tombstones BEGIN UPDATE writes SET count = count + 1; END;
    CREATE TRIGGER IF NOT EXISTS writes_meta_insert AFTER INSERT ON meta BEGIN UPDATE writes SET count = count + 1; END;
    CREATE TRIGGER IF NOT EXISTS writes_meta_update AFTER UPDATE ON meta BEGIN UPDATE writes SET count = count + 1; END;
";

#[derive(Debug, Clone)]
pub struct Header {
    pub format: u32,
    pub vault_id: VaultId,
    pub kdf: KdfParams,
    /// `false` for a password-only vault (master password alone).
    pub needs_secret_key: bool,
    salt: [u8; SALT_LEN],
    wrapped_vault_key: Vec<u8>,
    check: Vec<u8>,
}

impl Header {
    fn kdf_bytes(&self) -> [u8; 12] {
        let mut out = [0u8; 12];
        out[..4].copy_from_slice(&self.kdf.memory_kib.to_le_bytes());
        out[4..8].copy_from_slice(&self.kdf.iterations.to_le_bytes());
        out[8..].copy_from_slice(&self.kdf.parallelism.to_le_bytes());
        out
    }

    /// The wrapped vault key is bound to the derivation inputs, so editing them is detected.
    fn vault_key_context(&self) -> Vec<u8> {
        context(
            "vault-key",
            &[
                &self.format.to_le_bytes(),
                self.vault_id.as_bytes(),
                &self.kdf_bytes(),
                &self.salt,
            ],
        )
    }

    fn check_context(&self) -> Vec<u8> {
        context("check", &[self.vault_id.as_bytes()])
    }
}

/// A vault on disk whose keys are not in memory.
pub struct Vault {
    conn: Connection,
    header: Header,
}

/// Hands the locked vault back for another try.
pub struct UnlockError {
    pub vault: Box<Vault>,
    pub error: Error,
}

impl std::fmt::Debug for UnlockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.error.fmt(f)
    }
}

impl Vault {
    /// Returns it unlocked with a new Secret Key for the caller to show (Emergency Kit) and store.
    pub fn create(path: &Path, password: &SecretBytes) -> Result<(UnlockedVault, AccountSecretKey)> {
        Self::create_with(path, password, KdfParams::RECOMMENDED)
    }

    pub fn create_with(
        path: &Path,
        password: &SecretBytes,
        kdf: KdfParams,
    ) -> Result<(UnlockedVault, AccountSecretKey)> {
        let mut conn = connect(path, true)?;
        let existing: i64 = conn.query_row("SELECT COUNT(*) FROM meta", [], |row| row.get(0))?;
        if existing > 0 {
            return Err(Error::AlreadyExists);
        }

        let secret_key = AccountSecretKey::generate()?;
        let mut header = Header {
            format: FORMAT,
            vault_id: VaultId::generate()?,
            kdf,
            needs_secret_key: true,
            salt: keycove_crypto::random_array()?,
            wrapped_vault_key: Vec::new(),
            check: Vec::new(),
        };
        let unlock_key = derive_unlock_key(password, &secret_key, &header.salt, kdf)?;
        let vault_key = Key::generate()?;
        header.wrapped_vault_key =
            seal_key(&unlock_key, &vault_key, &header.vault_key_context())?;
        header.check = seal(&vault_key, CHECK_PLAINTEXT, &header.check_context())?;

        let tx = conn.transaction()?;
        write_header(&tx, &header)?;
        sync::set_header_changed_at(&tx, crate::now_ms())?;
        tx.commit()?;

        let vault = UnlockedVault {
            conn,
            header,
            vault_key,
            entries: Vec::new(),
            section: None,
            section_key: None,
        };
        Ok((vault, secret_key))
    }

    /// No Secret Key: the master password alone protects the file, so insist on a strong one.
    pub fn create_password_only(path: &Path, password: &SecretBytes, kdf: KdfParams) -> Result<UnlockedVault> {
        let mut conn = connect(path, true)?;
        let existing: i64 = conn.query_row("SELECT COUNT(*) FROM meta", [], |row| row.get(0))?;
        if existing > 0 {
            return Err(Error::AlreadyExists);
        }
        let mut header = Header {
            format: FORMAT,
            vault_id: VaultId::generate()?,
            kdf,
            needs_secret_key: false,
            salt: keycove_crypto::random_array()?,
            wrapped_vault_key: Vec::new(),
            check: Vec::new(),
        };
        let unlock_key = derive_unlock_key_opt(password, None, &header.salt, kdf)?;
        let vault_key = Key::generate()?;
        header.wrapped_vault_key = seal_key(&unlock_key, &vault_key, &header.vault_key_context())?;
        header.check = seal(&vault_key, CHECK_PLAINTEXT, &header.check_context())?;
        let tx = conn.transaction()?;
        write_header(&tx, &header)?;
        sync::set_header_changed_at(&tx, crate::now_ms())?;
        tx.commit()?;
        Ok(UnlockedVault {
            conn,
            header,
            vault_key,
            entries: Vec::new(),
            section: None,
            section_key: None,
        })
    }

    /// Checks the password with [`strength::new_master_problem`]. Secret Key unless `password_only`.
    pub fn create_checked(
        path: &Path,
        password: &SecretBytes,
        password_only: bool,
        kdf: KdfParams,
    ) -> Result<(UnlockedVault, Option<AccountSecretKey>)> {
        if let Some(problem) = strength::new_master_problem(password.expose(), password_only) {
            return Err(Error::NewPassword(problem));
        }
        if password_only {
            Ok((Self::create_password_only(path, password, kdf)?, None))
        } else {
            Self::create_with(path, password, kdf).map(|(vault, key)| (vault, Some(key)))
        }
    }

    pub fn open(path: &Path) -> Result<Self> {
        let conn = connect(path, false)?;
        let header = read_header(&conn)?;
        Ok(Self { conn, header })
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    /// Change count (`writes` in the schema).
    pub fn writes(&self) -> Result<u64> {
        read_writes(&self.conn)
    }

    pub fn needs_secret_key(&self) -> bool {
        self.header.needs_secret_key
    }

    /// Up to about a second on a phone: run off the UI thread.
    pub fn unlock(
        self,
        password: &SecretBytes,
        secret_key: &AccountSecretKey,
    ) -> std::result::Result<UnlockedVault, UnlockError> {
        self.unlock_opt(password, Some(secret_key))
    }

    /// A two-secret vault needs its Secret Key (`None` is refused); a password-only one ignores it.
    pub fn unlock_opt(
        self,
        password: &SecretBytes,
        secret_key: Option<&AccountSecretKey>,
    ) -> std::result::Result<UnlockedVault, UnlockError> {
        let secret_key = if self.header.needs_secret_key { secret_key } else { None };
        let vault_key = derive_unlock_key_opt(password, secret_key, &self.header.salt, self.header.kdf)
            .map_err(Error::from)
            .and_then(|unlock_key| {
                open_key(
                    &unlock_key,
                    &self.header.wrapped_vault_key,
                    &self.header.vault_key_context(),
                )
                .map_err(|_| Error::WrongCredentials)
            });
        match vault_key {
            Ok(key) => self.unlock_with_key(key),
            Err(error) => Err(UnlockError {
                vault: Box::new(self),
                error,
            }),
        }
    }

    /// Opens the vault with a vault key released by Windows Hello or another device store.
    pub fn unlock_with_key(self, vault_key: Key) -> std::result::Result<UnlockedVault, UnlockError> {
        let checked = open(&vault_key, &self.header.check, &self.header.check_context())
            .map_err(|_| Error::WrongCredentials)
            .map(|_| ());
        let loaded = checked.and_then(|()| {
            let section = section::read(&self.conn)?;
            Ok((load_entries(&self.conn, &self.header, &vault_key, None)?, section))
        });
        match loaded {
            Ok((entries, section)) => {
                let mut vault = UnlockedVault {
                    conn: self.conn,
                    header: self.header,
                    vault_key,
                    entries,
                    section,
                    section_key: None,
                };
                // Prune expired generator passwords. Listing skips them anyway, so failure is ignored.
                // Never over a broken record: the change would seal it afresh before anyone looked.
                if matches!(vault.state_seal(), Ok(StateSeal::Sealed(_))) {
                    let _ = vault.prune_generated();
                }
                Ok(vault)
            }
            Err(error) => Err(UnlockError {
                vault: Box::new(self),
                error,
            }),
        }
    }
}

/// One item as the list sees it. Secrets stay sealed until [`UnlockedVault::details`].
#[derive(Debug, Clone)]
pub struct Entry {
    pub id: ItemId,
    pub revision: i64,
    pub overview: Overview,
    /// Locked protected-section item: the overview holds only kind and times.
    pub locked: bool,
}

pub struct UnlockedVault {
    conn: Connection,
    header: Header,
    vault_key: Key,
    entries: Vec<Entry>,
    section: Option<section::SectionHeader>,
    /// Held only while the protected section is open.
    section_key: Option<Key>,
}

impl std::fmt::Debug for UnlockedVault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UnlockedVault")
            .field("vault_id", &self.header.vault_id)
            .field("items", &self.entries.len())
            .finish_non_exhaustive()
    }
}

impl UnlockedVault {
    /// Change count (`writes` in the schema).
    pub fn writes(&self) -> Result<u64> {
        read_writes(&self.conn)
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    /// When any item last changed, Unix ms. A device set up from the cloud shows it: the cloud can
    /// hand out an old copy, and a first contact has nothing to compare it with.
    pub fn last_change_at(&self) -> Option<i64> {
        self.entries.iter().map(|entry| entry.overview.updated_at).max()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn entry(&self, id: ItemId) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// A copy of the vault key, for wrapping under Windows Hello. Handle with care.
    pub fn export_vault_key(&self) -> Key {
        self.vault_key.try_clone()
    }

    pub fn add(&mut self, overview: Overview, details: &Details) -> Result<ItemId> {
        let (id, row) = self.seal_new(&overview, details)?;
        insert(&self.conn, id, &row)?;
        self.seal_state()?;
        self.forget_generated_in(overview.kind, details)?;
        self.entries.push(Entry {
            id,
            revision: 1,
            overview,
            locked: false,
        });
        Ok(id)
    }

    /// All or none, in one transaction.
    pub fn add_many(&mut self, mut items: Vec<(Overview, Details)>) -> Result<Vec<ItemId>> {
        // Another manager's file: its addresses may hold what the editors split at.
        let now = crate::now_ms();
        for (overview, _) in &mut items {
            for url in &mut overview.urls {
                *url = crate::model::clean_address(url);
            }
            // A time ahead of the clock would win every later sync.
            overview.created_at = overview.created_at.min(now);
            overview.updated_at = overview.updated_at.min(now);
        }
        let mut sealed = Vec::with_capacity(items.len());
        for (overview, details) in &items {
            sealed.push(self.seal_new(overview, details)?);
        }
        let tx = self.conn.transaction()?;
        for (id, row) in &sealed {
            insert(&tx, *id, row)?;
        }
        tx.commit()?;
        self.seal_state()?;
        for (overview, details) in &items {
            self.forget_generated_in(overview.kind, details)?;
        }
        let ids: Vec<ItemId> = sealed.iter().map(|(id, _)| *id).collect();
        for ((overview, _details), id) in items.into_iter().zip(&ids) {
            self.entries.push(Entry {
                id: *id,
                revision: 1,
                overview,
                locked: false,
            });
        }
        Ok(ids)
    }

    fn seal_new(&self, overview: &Overview, details: &Details) -> Result<(ItemId, SealedRow)> {
        let id = ItemId::generate()?;
        let item_key = Key::generate()?;
        let protected = self.protects(overview.kind)?;
        let key = self.wrap_item_key(id, &item_key, protected)?;
        let (overview, protected_overview, details) = self.seal_content(id, 1, &item_key, overview, details, protected)?;
        Ok((id, SealedRow { key, overview, protected_overview, details }))
    }

    /// Decrypts one item's secrets. Drop the result as soon as it is no longer shown.
    pub fn details(&self, id: ItemId) -> Result<Details> {
        let (item_key, revision, sealed, _) = self.load_item(id)?;
        let plaintext = open(&item_key, &sealed, &self.content_context("details", id, revision))
            .map_err(|_| Error::Corrupt(t("item details do not open")))?;
        from_secret_json(&plaintext)
    }

    /// Details are kept when `None`.
    pub fn update(&mut self, id: ItemId, overview: Overview, details: Option<&Details>) -> Result<()> {
        self.write(id, overview, details, true)
    }

    fn write(&mut self, id: ItemId, mut overview: Overview, details: Option<&Details>, touch: bool) -> Result<()> {
        let kept;
        let details = match details {
            Some(details) => details,
            None => {
                kept = self.details(id)?;
                &kept
            }
        };
        let (item_key, revision, _, protected) = self.load_item(id)?;
        let revision = revision + 1;
        if touch {
            // Past the last change even when that came from a clock ahead of this one.
            overview.updated_at = crate::now_ms().max(self.changed_at(id).saturating_add(1));
        }
        let (sealed_overview, protected_overview, sealed_details) =
            self.seal_content(id, revision, &item_key, &overview, details, protected)?;
        self.conn.execute(
            "UPDATE items SET revision = ?2, overview = ?3, protected_overview = ?4, details = ?5 WHERE id = ?1",
            params![&id.as_bytes()[..], revision, sealed_overview, protected_overview, sealed_details],
        )?;
        self.seal_state()?;
        if protected {
            self.forget_generated_in(overview.kind, details)?;
        }
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.id == id)
            .ok_or(Error::NotFound)?;
        entry.revision = revision;
        entry.overview = overview;
        entry.locked = false;
        Ok(())
    }

    /// Changes only overview fields (favourite, trash, last used), keeping the details.
    pub fn edit_overview(&mut self, id: ItemId, edit: impl FnOnce(&mut Overview)) -> Result<()> {
        let mut overview = self.entry(id).ok_or(Error::NotFound)?.overview.clone();
        edit(&mut overview);
        self.update(id, overview, None)
    }

    /// For bookkeeping the user didn't do (an icon arriving): new revision, "last changed" kept.
    pub fn edit_overview_quietly(&mut self, id: ItemId, edit: impl FnOnce(&mut Overview)) -> Result<()> {
        let mut overview = self.entry(id).ok_or(Error::NotFound)?.overview.clone();
        edit(&mut overview);
        self.write(id, overview, None, false)
    }

    fn changed_at(&self, id: ItemId) -> i64 {
        self.entry(id).map_or(0, |entry| entry.overview.updated_at)
    }

    /// Deletes for good; trashing is `edit_overview` with `trashed`.
    pub fn delete(&mut self, id: ItemId) -> Result<()> {
        let deleted_at = crate::now_ms().max(self.changed_at(id).saturating_add(1));
        let tx = self.conn.transaction()?;
        let removed = tx.execute("DELETE FROM items WHERE id = ?1", params![&id.as_bytes()[..]])?;
        if removed == 0 {
            return Err(Error::NotFound);
        }
        tx.execute("DELETE FROM files WHERE item = ?1", params![&id.as_bytes()[..]])?;
        tx.execute("DELETE FROM pending_files WHERE item = ?1", params![&id.as_bytes()[..]])?;
        // Tombstone so other devices delete it too instead of syncing it back.
        tx.execute(
            "INSERT OR REPLACE INTO tombstones (id, deleted_at) VALUES (?1, ?2)",
            params![&id.as_bytes()[..], deleted_at],
        )?;
        tx.commit()?;
        self.seal_state()?;
        self.entries.retain(|entry| entry.id != id);
        Ok(())
    }

    /// Skips a locked section's items. Returns how many went.
    pub fn empty_trash(&mut self) -> Result<usize> {
        let trashed: Vec<ItemId> =
            self.entries.iter().filter(|entry| entry.overview.trashed && !entry.locked).map(|entry| entry.id).collect();
        for id in &trashed {
            self.delete(*id)?;
        }
        Ok(trashed.len())
    }

    /// Changes nothing. Costs one key derivation.
    pub fn verify_password(&self, password: &SecretBytes, secret_key: &AccountSecretKey) -> Result<bool> {
        self.verify_password_opt(password, Some(secret_key))
    }

    pub fn verify_password_opt(&self, password: &SecretBytes, secret_key: Option<&AccountSecretKey>) -> Result<bool> {
        let secret_key = if self.header.needs_secret_key { secret_key } else { None };
        let unlock_key = derive_unlock_key_opt(password, secret_key, &self.header.salt, self.header.kdf)?;
        Ok(open_key(&unlock_key, &self.header.wrapped_vault_key, &self.header.vault_key_context()).is_ok())
    }

    pub fn needs_secret_key(&self) -> bool {
        self.header.needs_secret_key
    }

    /// Re-wraps the vault key under a new password and salt; items untouched. A costlier KDF is kept.
    pub fn change_password(
        &mut self,
        new_password: &SecretBytes,
        secret_key: &AccountSecretKey,
    ) -> Result<()> {
        self.change_password_opt(new_password, Some(secret_key))
    }

    /// As [`Self::change_password`], for a vault that may be password-only.
    pub fn change_password_opt(
        &mut self,
        new_password: &SecretBytes,
        secret_key: Option<&AccountSecretKey>,
    ) -> Result<()> {
        let current = self.header.kdf;
        let floor = KdfParams::RECOMMENDED;
        let kdf = KdfParams {
            memory_kib: current.memory_kib.max(floor.memory_kib),
            iterations: current.iterations.max(floor.iterations),
            parallelism: current.parallelism.max(floor.parallelism),
        };
        self.rewrap_opt(new_password, secret_key, kdf)
    }

    /// Checks the new password with [`strength::new_master_problem`]. Verify the current one first.
    pub fn change_master_password(&mut self, new_password: &SecretBytes, secret_key: Option<&AccountSecretKey>) -> Result<()> {
        if let Some(problem) = strength::new_master_problem(new_password.expose(), !self.needs_secret_key()) {
            return Err(Error::NewPassword(problem));
        }
        if let Some(params) = self.section_params() {
            let secret_key = if self.header.needs_secret_key { secret_key } else { None };
            if self.section_password_fits(&section::SectionPassword::derive_opt(params, new_password, secret_key)?) {
                return Err(Error::NewPassword(strength::PasswordProblem::SameAsSection));
            }
        }
        self.change_password_opt(new_password, secret_key)
    }

    /// Marks the item just used (sorts first among recent). Keeps "last changed"; syncs as a revision.
    pub fn record_use(&mut self, id: ItemId) -> Result<()> {
        self.edit_overview_quietly(id, |overview| overview.used_at = Some(crate::now_ms()))
    }

    /// Re-wraps the vault key with a fresh salt and `kdf` (same password to only change the cost).
    /// The cost syncs with the header; every device must have the memory for it.
    pub fn rewrap(
        &mut self,
        password: &SecretBytes,
        secret_key: &AccountSecretKey,
        kdf: KdfParams,
    ) -> Result<()> {
        self.rewrap_opt(password, Some(secret_key), kdf)
    }

    /// As [`Self::rewrap`], for a vault that may be password-only.
    pub fn rewrap_opt(
        &mut self,
        password: &SecretBytes,
        secret_key: Option<&AccountSecretKey>,
        kdf: KdfParams,
    ) -> Result<()> {
        kdf.validate()?;
        let secret_key = if self.header.needs_secret_key { secret_key } else { None };
        let mut header = self.header.clone();
        header.salt = keycove_crypto::random_array()?;
        header.kdf = kdf;
        let unlock_key = derive_unlock_key_opt(password, secret_key, &header.salt, header.kdf)?;
        header.wrapped_vault_key =
            seal_key(&unlock_key, &self.vault_key, &header.vault_key_context())?;
        // Past the last change, or a device whose clock was ahead would put the old password back.
        let at = crate::now_ms().max(sync::header_changed_at(&self.conn)?.saturating_add(1));
        let tx = self.conn.transaction()?;
        write_header(&tx, &header)?;
        sync::set_header_changed_at(&tx, at)?;
        tx.commit()?;
        self.header = header;
        self.seal_state()?;
        Ok(())
    }

    /// Forgets every key and decrypted overview.
    pub fn lock(self) -> Vault {
        Vault {
            conn: self.conn,
            header: self.header,
        }
    }

    /// The item's key, revision and sealed details, and whether it is in the protected section.
    fn load_item(&self, id: ItemId) -> Result<(Key, i64, Vec<u8>, bool)> {
        let row: Option<(Vec<u8>, i64, Vec<u8>, bool)> = self
            .conn
            .query_row(
                "SELECT item_key, revision, details, protected_overview IS NOT NULL FROM items WHERE id = ?1",
                params![&id.as_bytes()[..]],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let (sealed_key, revision, details, protected) = row.ok_or(Error::NotFound)?;
        let item_key = self.unwrap_item_key(id, &sealed_key, protected)?;
        Ok((item_key, revision, details, protected))
    }

    /// The overview, the real overview of a protected item, and the details, sealed. A protected
    /// item's overview under the vault key is only its stub.
    #[allow(clippy::type_complexity)]
    fn seal_content(
        &self,
        id: ItemId,
        revision: i64,
        item_key: &Key,
        overview: &Overview,
        details: &Details,
        protected: bool,
    ) -> Result<(Vec<u8>, Option<Vec<u8>>, Vec<u8>)> {
        let protected_overview = protected.then(|| self.seal_protected_overview(id, revision, overview)).transpose()?;
        let shown = if protected { overview.stub() } else { overview.clone() };
        let overview_json = to_secret_json(&shown)?;
        let details_json = to_secret_json(details)?;
        Ok((
            seal(
                &self.vault_key,
                overview_json.expose(),
                &self.content_context("overview", id, revision),
            )?,
            protected_overview,
            seal(
                item_key,
                details_json.expose(),
                &self.content_context("details", id, revision),
            )?,
        ))
    }

    fn item_key_context(&self, id: ItemId) -> Vec<u8> {
        context("item-key", &[self.header.vault_id.as_bytes(), id.as_bytes()])
    }

    fn content_context(&self, purpose: &str, id: ItemId, revision: i64) -> Vec<u8> {
        content_context(&self.header, purpose, id, revision)
    }
}

fn content_context(header: &Header, purpose: &str, id: ItemId, revision: i64) -> Vec<u8> {
    context(
        purpose,
        &[header.vault_id.as_bytes(), id.as_bytes(), &revision.to_le_bytes()],
    )
}

/// `keycove/v1/<purpose>` followed by length-prefixed parts, so no two different lists of parts
/// produce the same bytes.
fn context(purpose: &str, parts: &[&[u8]]) -> Vec<u8> {
    let mut out = format!("keycove/v1/{purpose}").into_bytes();
    for part in parts {
        out.extend_from_slice(&(part.len() as u32).to_le_bytes());
        out.extend_from_slice(part);
    }
    out
}

struct SealedRow {
    key: Vec<u8>,
    overview: Vec<u8>,
    protected_overview: Option<Vec<u8>>,
    details: Vec<u8>,
}

fn insert(conn: &Connection, id: ItemId, row: &SealedRow) -> Result<()> {
    conn.execute(
        "INSERT INTO items (id, revision, item_key, overview, protected_overview, details) VALUES (?1, 1, ?2, ?3, ?4, ?5)",
        params![&id.as_bytes()[..], row.key, row.overview, row.protected_overview, row.details],
    )?;
    Ok(())
}

/// Other accounts of the computer have no business in the file. SQLite gives its companions the
/// same mode. Best effort: some file systems have no modes.
#[cfg(unix)]
fn owner_only(path: &Path, create: bool) {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    if create {
        let _ = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path);
    }
    if std::fs::metadata(path).is_ok_and(|file| file.permissions().mode() & 0o077 != 0) {
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
}

#[cfg(not(unix))]
fn owner_only(_: &Path, _: bool) {}

fn connect(path: &Path, create: bool) -> Result<Connection> {
    owner_only(path, create);
    let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    if create {
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    }
    let conn = Connection::open_with_flags(path, flags)?;
    conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA secure_delete = ON;")?;
    // Idempotent, so vaults made by older builds gain new tables.
    conn.execute_batch(SCHEMA)?;
    conn.execute_batch(files::SCHEMA)?;
    conn.execute_batch(state_seal::SCHEMA)?;
    // And the protected section's column.
    let has_column = conn
        .prepare("SELECT 1 FROM pragma_table_info('items') WHERE name = 'protected_overview'")?
        .exists([])?;
    if !has_column {
        conn.execute_batch("ALTER TABLE items ADD COLUMN protected_overview BLOB")?;
    }
    Ok(conn)
}

fn read_writes(conn: &Connection) -> Result<u64> {
    let count: i64 = conn.query_row("SELECT count FROM writes", [], |row| row.get(0))?;
    Ok(count.max(0) as u64)
}

fn write_header(conn: &Connection, header: &Header) -> Result<()> {
    let mut put = conn.prepare("INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)")?;
    put.execute(params!["format", &header.format.to_le_bytes()[..]])?;
    put.execute(params!["vault_id", &header.vault_id.as_bytes()[..]])?;
    put.execute(params!["kdf", &header.kdf_bytes()[..]])?;
    put.execute(params!["salt", &header.salt[..]])?;
    put.execute(params!["vault_key", header.wrapped_vault_key])?;
    put.execute(params!["check", header.check])?;
    put.execute(params!["needs_secret_key", &[u8::from(header.needs_secret_key)][..]])?;
    Ok(())
}

fn read_header(conn: &Connection) -> Result<Header> {
    let get = |key: &str| -> Result<Vec<u8>> {
        conn.query_row("SELECT value FROM meta WHERE key = ?1", params![key], |row| row.get(0))
            .optional()?
            .ok_or(Error::Corrupt(t("missing vault header")))
    };
    let format = u32::from_le_bytes(
        get("format")?
            .try_into()
            .map_err(|_| Error::Corrupt(t("bad format field")))?,
    );
    if format > FORMAT {
        return Err(Error::UnsupportedFormat(format));
    }
    let kdf = get("kdf")?;
    if kdf.len() != 12 {
        return Err(Error::Corrupt(t("bad key derivation field")));
    }
    let word = |at: usize| u32::from_le_bytes(kdf[at..at + 4].try_into().expect("4 bytes"));
    let kdf = KdfParams {
        memory_kib: word(0),
        iterations: word(4),
        parallelism: word(8),
    };
    kdf.validate()?;
    let get_opt = |key: &str| -> Result<Option<Vec<u8>>> {
        Ok(conn.query_row("SELECT value FROM meta WHERE key = ?1", params![key], |row| row.get(0)).optional()?)
    };
    let needs_secret_key = get_opt("needs_secret_key")?.map(|value| value != [0]).unwrap_or(true);
    Ok(Header {
        format,
        vault_id: VaultId::from_slice(&get("vault_id")?).ok_or(Error::Corrupt(t("bad vault id")))?,
        kdf,
        needs_secret_key,
        salt: get("salt")?
            .try_into()
            .map_err(|_| Error::Corrupt(t("bad salt")))?,
        wrapped_vault_key: get("vault_key")?,
        check: get("check")?,
    })
}

/// Every item's overview; those of the protected section only while its key is given.
fn load_entries(conn: &Connection, header: &Header, vault_key: &Key, section_key: Option<&Key>) -> Result<Vec<Entry>> {
    let mut statement = conn.prepare("SELECT id, revision, overview, protected_overview FROM items")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, Vec<u8>>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, Vec<u8>>(2)?,
            row.get::<_, Option<Vec<u8>>>(3)?,
        ))
    })?;
    let mut entries = Vec::new();
    for row in rows {
        let (id, revision, stub, protected) = row?;
        let stub = &stub;
        let id = ItemId::from_slice(&id).ok_or(Error::Corrupt(t("bad item id")))?;
        let (sealed, key, purpose) = match (&protected, section_key) {
            (Some(protected), Some(section_key)) => (protected, section_key, "protected-overview"),
            _ => (stub, vault_key, "overview"),
        };
        let opened = open(key, sealed, &content_context(header, purpose, id, revision));
        // An item of an earlier section (made again on another device meanwhile): it stays locked,
        // and the rest opens. `UnlockedVault::rescue_section_items` brings it over.
        let foreign = opened.is_err() && purpose == "protected-overview";
        let plaintext = match opened {
            Err(_) if foreign => open(vault_key, stub, &content_context(header, "overview", id, revision)),
            other => other,
        }
        .map_err(|_| Error::Corrupt(t("item overview does not open")))?;
        entries.push(Entry {
            id,
            revision,
            overview: from_secret_json(&plaintext)?,
            locked: foreign || (protected.is_some() && section_key.is_none()),
        });
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Card, ItemKind};
    use crate::totp::Totp;
    use crate::SecretString;

    const FAST: KdfParams = KdfParams::MINIMUM;

    fn password(text: &str) -> SecretBytes {
        SecretBytes::from_slice(text.as_bytes())
    }

    fn login(title: &str, pass: &str) -> (Overview, Details) {
        let mut overview = Overview::new(ItemKind::Login, title);
        overview.subtitle = "alperen@example.com".into();
        overview.urls = vec!["https://discord.com".into()];
        let details = Details {
            username: Some(SecretString::new("alperen@example.com")),
            password: Some(SecretString::new(pass)),
            totp: Some(Totp::from_secret("JBSWY3DPEHPK3PXP").unwrap()),
            ..Default::default()
        };
        (overview, details)
    }

    #[test]
    fn create_lock_and_unlock() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.kcvault");
        let (mut vault, secret_key) = Vault::create_with(&path, &password("pw"), FAST).unwrap();
        let (overview, details) = login("Discord", "s3cret\"with\\escapes");
        let id = vault.add(overview, &details).unwrap();
        drop(vault.lock());

        let vault = Vault::open(&path).unwrap();
        let vault = vault.unlock(&password("pw"), &secret_key).unwrap();
        assert_eq!(vault.entries().len(), 1);
        assert_eq!(vault.entry(id).unwrap().overview.title, "Discord");
        let loaded = vault.details(id).unwrap();
        assert_eq!(loaded, details);
        assert_eq!(loaded.password.unwrap().expose(), "s3cret\"with\\escapes");
    }

    #[test]
    fn verifies_the_current_password() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.kcvault");
        let (vault, secret_key) = Vault::create_with(&path, &password("pw"), FAST).unwrap();
        assert!(vault.verify_password(&password("pw"), &secret_key).unwrap());
        assert!(!vault.verify_password(&password("nope"), &secret_key).unwrap());
    }

    #[test]
    fn add_many_stores_everything() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.kcvault");
        let (mut vault, secret_key) = Vault::create_with(&path, &password("pw"), FAST).unwrap();
        let items: Vec<_> = (0..50).map(|n| login(&format!("Site {n}"), &format!("pw{n}"))).collect();
        let ids = vault.add_many(items).unwrap();
        assert_eq!(ids.len(), 50);
        drop(vault.lock());

        let vault = Vault::open(&path).unwrap().unlock(&password("pw"), &secret_key).unwrap();
        assert_eq!(vault.entries().len(), 50);
        assert_eq!(vault.details(ids[42]).unwrap().password.unwrap().expose(), "pw42");
    }

    #[test]
    fn wrong_password_or_secret_key_is_refused_and_retryable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.kcvault");
        let (_, secret_key) = Vault::create_with(&path, &password("right"), FAST).unwrap();

        let failed = Vault::open(&path).unwrap().unlock(&password("wrong"), &secret_key).unwrap_err();
        assert!(matches!(failed.error, Error::WrongCredentials));

        let other_key = AccountSecretKey::generate().unwrap();
        let failed = failed.vault.unlock(&password("right"), &other_key).unwrap_err();
        assert!(matches!(failed.error, Error::WrongCredentials));

        assert!(failed.vault.unlock(&password("right"), &secret_key).is_ok());
    }

    #[test]
    fn file_holds_no_plaintext() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.kcvault");
        let (mut vault, _) = Vault::create_with(&path, &password("pw"), FAST).unwrap();
        let (overview, details) = login("UniqueTitleMarker", "UniquePasswordMarker");
        vault.add(overview, &details).unwrap();
        drop(vault.lock());
        let mut bytes = std::fs::read(&path).unwrap();
        if let Ok(wal) = std::fs::read(path.with_extension("kcvault-wal")) {
            bytes.extend(wal);
        }
        for marker in ["UniqueTitleMarker", "UniquePasswordMarker", "alperen@example.com", "discord.com", "JBSWY3DP"] {
            assert!(
                !bytes.windows(marker.len()).any(|window| window == marker.as_bytes()),
                "{marker} found in the vault file"
            );
        }
    }

    #[test]
    fn update_edit_and_delete() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.kcvault");
        let (mut vault, secret_key) = Vault::create_with(&path, &password("pw"), FAST).unwrap();
        let (overview, details) = login("Discord", "one");
        let id = vault.add(overview, &details).unwrap();

        let mut card_overview = Overview::new(ItemKind::Card, "Visa");
        card_overview.subtitle = "•••• 4242".into();
        let card = Details {
            card: Some(Card {
                number: Some(SecretString::new("4242424242424242")),
                cvv: Some(SecretString::new("123")),
                ..Default::default()
            }),
            ..Default::default()
        };
        let card_id = vault.add(card_overview, &card).unwrap();

        let (mut changed, mut new_details) = login("Discord", "two");
        changed.title = "Discord (main)".into();
        new_details.notes = Some(SecretString::new("backup codes in notes"));
        vault.update(id, changed, Some(&new_details)).unwrap();
        vault.edit_overview(id, |overview| overview.favorite = true).unwrap();
        assert_eq!(vault.entry(id).unwrap().revision, 3);

        vault.delete(card_id).unwrap();
        assert!(matches!(vault.details(card_id), Err(Error::NotFound)));

        let vault = vault.lock().unlock(&password("pw"), &secret_key).unwrap();
        let entry = vault.entry(id).unwrap();
        assert_eq!(entry.overview.title, "Discord (main)");
        assert!(entry.overview.favorite);
        let details = vault.details(id).unwrap();
        assert_eq!(details.password.unwrap().expose(), "two");
        assert_eq!(details.notes.unwrap().expose(), "backup codes in notes");
        assert_eq!(vault.entries().len(), 1);
    }

    #[test]
    fn quiet_edits_keep_the_change_time() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.kcvault");
        let (mut vault, secret_key) = Vault::create_with(&path, &password("pw"), FAST).unwrap();
        let (overview, details) = login("Discord", "x");
        let id = vault.add(overview, &details).unwrap();
        let before = vault.entry(id).unwrap().overview.updated_at;
        std::thread::sleep(std::time::Duration::from_millis(5));
        vault.edit_overview_quietly(id, |overview| overview.set_icon(Some("iVBOR"))).unwrap();
        let entry = vault.entry(id).unwrap();
        assert_eq!((entry.overview.updated_at, entry.revision), (before, 2));

        let vault = vault.lock().unlock(&password("pw"), &secret_key).unwrap();
        assert_eq!(vault.entry(id).unwrap().overview.icon(), Some("iVBOR"));
        assert_eq!(vault.details(id).unwrap().password.unwrap().expose(), "x");
    }

    #[test]
    fn counts_every_change_and_older_copies_count_less() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.kcvault");
        let (mut vault, secret_key) = Vault::create_with(&path, &password("pw"), FAST).unwrap();
        let first = vault.writes().unwrap();
        let (overview, details) = login("Discord", "x");
        let id = vault.add(overview, &details).unwrap();
        let added = vault.writes().unwrap();
        assert!(added > first);
        vault.edit_overview(id, |overview| overview.used_at = Some(1)).unwrap();
        let edited = vault.writes().unwrap();
        assert!(edited > added);
        vault.delete(id).unwrap();
        assert!(vault.writes().unwrap() > edited);
        // Locking and unlocking change nothing, and the count is the same when read locked.
        let now = vault.writes().unwrap();
        let locked = vault.lock();
        assert_eq!(locked.writes().unwrap(), now);
        let vault = locked.unlock(&password("pw"), &secret_key).unwrap();
        assert_eq!(vault.writes().unwrap(), now);
    }

    #[test]
    fn password_only_vault_opens_with_the_password_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v.kcvault");
        let mut vault = Vault::create_password_only(&path, &password("only the password"), FAST).unwrap();
        assert!(!vault.needs_secret_key());
        let (overview, details) = login("Discord", "secret");
        let id = vault.add(overview, &details).unwrap();
        drop(vault.lock());

        // Opens with the password and no Secret Key.
        let opened = Vault::open(&path).unwrap();
        assert!(!opened.needs_secret_key());
        let vault = opened.unlock_opt(&password("only the password"), None).unwrap();
        assert_eq!(vault.details(id).unwrap().password.unwrap().expose(), "secret");

        // A wrong password is refused, and a stray Secret Key makes no difference.
        let locked = Vault::open(&path).unwrap();
        let stray = keycove_crypto::AccountSecretKey::generate().unwrap();
        assert!(locked.unlock_opt(&password("wrong"), Some(&stray)).is_err());
        let locked = Vault::open(&path).unwrap();
        assert!(locked.unlock_opt(&password("only the password"), Some(&stray)).is_ok());
    }

    #[test]
    fn a_two_secret_vault_still_needs_its_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v.kcvault");
        let (vault, secret_key) = Vault::create_with(&path, &password("pw"), FAST).unwrap();
        assert!(vault.needs_secret_key());
        drop(vault.lock());
        // No key -> refused, even with the right password.
        let locked = Vault::open(&path).unwrap();
        assert!(locked.unlock_opt(&password("pw"), None).is_err());
        let locked = Vault::open(&path).unwrap();
        assert!(locked.unlock_opt(&password("pw"), Some(&secret_key)).is_ok());
    }

    #[test]
    fn change_password_keeps_items() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.kcvault");
        let (mut vault, secret_key) = Vault::create_with(&path, &password("old"), FAST).unwrap();
        let (overview, details) = login("Discord", "x");
        let id = vault.add(overview, &details).unwrap();
        vault.change_password(&password("new"), &secret_key).unwrap();
        assert_eq!(vault.header().kdf, KdfParams::RECOMMENDED);
        let failed = vault.lock().unlock(&password("old"), &secret_key).unwrap_err();
        let vault = failed.vault.unlock(&password("new"), &secret_key).unwrap();
        assert!(vault.details(id).is_ok());
    }

    #[test]
    fn rewrap_changes_only_the_cost_and_a_costlier_vault_keeps_it_through_a_password_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.kcvault");
        let (mut vault, secret_key) = Vault::create_with(&path, &password("pw"), FAST).unwrap();
        let (overview, details) = login("Discord", "x");
        let id = vault.add(overview, &details).unwrap();
        let before = vault.header().salt;
        let costlier = KdfParams { memory_kib: 160 * 1024, iterations: 5, parallelism: 2 };
        vault.rewrap(&password("pw"), &secret_key, costlier).unwrap();
        assert_eq!(vault.header().kdf, costlier);
        assert_ne!(vault.header().salt, before);
        // A cost below the floor is refused and changes nothing.
        let weak = KdfParams { memory_kib: 1024, ..costlier };
        assert!(vault.rewrap(&password("pw"), &secret_key, weak).is_err());
        assert_eq!(vault.header().kdf, costlier);

        vault.change_password(&password("new"), &secret_key).unwrap();
        // The recommended floor applies per field: nothing gets cheaper.
        assert_eq!(vault.header().kdf, KdfParams { memory_kib: 160 * 1024, iterations: 5, parallelism: 4 });
        let vault = vault.lock().unlock(&password("new"), &secret_key).unwrap();
        assert!(vault.details(id).is_ok());
    }

    #[test]
    fn unlock_with_exported_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.kcvault");
        let (vault, _) = Vault::create_with(&path, &password("pw"), FAST).unwrap();
        let key = vault.export_vault_key();
        let locked = vault.lock();
        let failed = locked.unlock_with_key(Key::generate().unwrap()).unwrap_err();
        assert!(matches!(failed.error, Error::WrongCredentials));
        assert!(failed.vault.unlock_with_key(key).is_ok());
    }

    #[test]
    fn swapped_blobs_are_detected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.kcvault");
        let (mut vault, secret_key) = Vault::create_with(&path, &password("pw"), FAST).unwrap();
        let (a, a_details) = login("A", "a");
        let (b, b_details) = login("B", "b");
        let a = vault.add(a, &a_details).unwrap();
        let b = vault.add(b, &b_details).unwrap();
        drop(vault.lock());

        // Copy B's details blob over A's.
        let conn = Connection::open(&path).unwrap();
        let b_blob: Vec<u8> = conn
            .query_row("SELECT details FROM items WHERE id = ?1", params![&b.as_bytes()[..]], |row| row.get(0))
            .unwrap();
        conn.execute("UPDATE items SET details = ?2 WHERE id = ?1", params![&a.as_bytes()[..], b_blob])
            .unwrap();
        drop(conn);

        let vault = Vault::open(&path).unwrap().unlock(&password("pw"), &secret_key).unwrap();
        assert!(matches!(vault.details(a), Err(Error::Corrupt(_))));
        assert!(vault.details(b).is_ok());
    }

    #[test]
    fn creating_over_an_existing_vault_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.kcvault");
        Vault::create_with(&path, &password("pw"), FAST).unwrap();
        assert!(matches!(
            Vault::create_with(&path, &password("pw"), FAST),
            Err(Error::AlreadyExists)
        ));
    }

    #[test]
    fn keeps_fields_from_newer_versions() {
        let json = br#"{"kind":"login","title":"T","created_at":1,"updated_at":2,"future_field":{"a":1}}"#;
        let overview: Overview = from_secret_json(&SecretBytes::from_slice(json)).unwrap();
        let back = to_secret_json(&overview).unwrap();
        assert!(back.expose_str().unwrap().contains("\"future_field\":{\"a\":1}"));
    }
}
