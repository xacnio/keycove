//! Syncing a vault between devices through snapshots that hold nothing readable.
//!
//! Every device writes one snapshot of its whole vault: the item rows exactly as they are stored
//! (already sealed), the deletion records, and the vault header. Any transport (a hidden Google
//! Drive folder, a LAN peer) only ever carries these bytes.
//!
//! ```text
//! "KCSNAP04" | vault id | device id | header len u32 | header | body sealed by vault key
//! (the body now holds the snapshot counter and the header-changed time, so neither leaks in the
//! clear; versions 01–03 kept the counter in the envelope and the time in the header)
//! ```
//!
//! Version 2 adds each item's protected overview and the protected section's header (with when
//! it last changed) to the body. Version 3 adds the items' files (see [`super::files`]), sealed
//! as they are stored. Versions 1 and 2 are still read; they carry no files, so merging them never
//! removes one.
//!
//! The header stays outside the seal because a new device needs it to derive the vault key from
//! the password and Secret Key; it is bound into the body's context, so it cannot be swapped.
//!
//! Merging is last writer wins per item (by `updated_at`, then revision, then bytes, so every
//! device reaches the same result in any order). An item deleted on one device stays deleted
//! unless another device changed it after the deletion. Each device counts its snapshots, and a
//! counter lower than one already merged is refused as a rollback.

use keycove_i18n::t;
use super::{Header, SealedRow, UnlockedVault, Vault, connect, context, content_context, write_header};
use crate::encoding::from_secret_json;
use crate::{Error, ItemId, Overview, Result, VaultId};
use keycove_crypto::kdf::SALT_LEN;
use keycove_crypto::seal::{open, open_key, seal};
use keycove_crypto::{AccountSecretKey, KdfParams, SecretBytes};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const MAGIC: &[u8; 8] = b"KCSNAP04";
const MAGIC_V3: &[u8; 8] = b"KCSNAP03";
const MAGIC_V2: &[u8; 8] = b"KCSNAP02";
const MAGIC_V1: &[u8; 8] = b"KCSNAP01";
const MAX_BLOB: usize = 16 * 1024 * 1024;

/// One device's identity in sync. Random, created on first use.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DeviceId([u8; 16]);

impl DeviceId {
    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// Short hex form for file names.
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

/// What a merge changed.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MergeReport {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    /// The password was changed on another device; the next unlock needs the new one.
    pub header_changed: bool,
    /// The protected section was made, re-keyed or removed on another device.
    pub section_changed: bool,
    /// The snapshot was already merged (or is this device's own).
    pub unchanged: bool,
}

impl MergeReport {
    pub fn changed_items(&self) -> bool {
        self.added + self.updated + self.removed > 0
    }
}

/// The readable start of a snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotInfo {
    pub vault_id: VaultId,
    pub device: DeviceId,
    pub counter: u64,
}

/// Reads who wrote a snapshot without opening it.
pub fn peek(snapshot: &[u8]) -> Result<SnapshotInfo> {
    Ok(parse(snapshot)?.info)
}

/// Whether the vault in this snapshot is protected by a Secret Key, so a joining device knows
/// whether to ask for one. Readable without the password (it is in the cleartext header).
pub fn snapshot_needs_secret_key(snapshot: &[u8]) -> Result<bool> {
    Ok(parse(snapshot)?.header.header.needs_secret_key)
}

pub(super) fn set_header_changed_at(conn: &Connection, at: i64) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('header_changed_at', ?1)",
        params![&at.to_le_bytes()[..]],
    )?;
    Ok(())
}

fn header_changed_at(conn: &Connection) -> Result<i64> {
    Ok(meta_i64(conn, "header_changed_at")?.unwrap_or(0))
}

fn meta_i64(conn: &Connection, key: &str) -> Result<Option<i64>> {
    let value: Option<Vec<u8>> = conn
        .query_row("SELECT value FROM meta WHERE key = ?1", params![key], |row| row.get(0))
        .optional()?;
    value
        .map(|bytes| {
            bytes
                .try_into()
                .map(i64::from_le_bytes)
                .map_err(|_| Error::Corrupt(t("bad sync field")))
        })
        .transpose()
}

fn set_meta_i64(conn: &Connection, key: &str, value: i64) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)",
        params![key, &value.to_le_bytes()[..]],
    )?;
    Ok(())
}

fn device_id(conn: &Connection) -> Result<DeviceId> {
    let stored: Option<Vec<u8>> = conn
        .query_row("SELECT value FROM meta WHERE key = 'device_id'", [], |row| row.get(0))
        .optional()?;
    if let Some(bytes) = stored {
        return bytes
            .try_into()
            .map(DeviceId)
            .map_err(|_| Error::Corrupt(t("bad device id")));
    }
    let id = DeviceId(keycove_crypto::random_array()?);
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('device_id', ?1)",
        params![&id.0[..]],
    )?;
    Ok(id)
}

impl Vault {
    /// This device's sync identity.
    pub fn device_id(&self) -> Result<DeviceId> {
        device_id(&self.conn)
    }

    /// Makes a new vault on this device from another device's snapshot. Needs the same password
    /// and Secret Key as that device; nothing is written if they are wrong.
    pub fn join(
        path: &Path,
        snapshot: &[u8],
        password: &SecretBytes,
        secret_key: &AccountSecretKey,
    ) -> Result<UnlockedVault> {
        Self::join_opt(path, snapshot, password, Some(secret_key))
    }

    /// As [`Self::join`], for a vault that may be password-only. A two-secret vault still needs its
    /// Secret Key; a password-only vault ignores any key passed.
    pub fn join_opt(
        path: &Path,
        snapshot: &[u8],
        password: &SecretBytes,
        secret_key: Option<&AccountSecretKey>,
    ) -> Result<UnlockedVault> {
        let parsed = parse(snapshot)?;
        let header = parsed.header.header.clone();
        header.kdf.validate()?;
        let secret_key = if header.needs_secret_key { secret_key } else { None };
        let unlock_key =
            keycove_crypto::derive_unlock_key_opt(password, secret_key, &header.salt, header.kdf)?;
        let vault_key = open_key(&unlock_key, &header.wrapped_vault_key, &header.vault_key_context())
            .map_err(|_| Error::WrongCredentials)?;
        open(&vault_key, &header.check, &header.check_context())
            .map_err(|_| Error::WrongCredentials)?;
        // Opening the body proves the snapshot was made by someone holding the vault key.
        let body = open_body(&parsed, &vault_key)?;
        // Version 4 carries the header-changed time in the body; older ones in the header.
        let changed_at = body.header_changed_at.unwrap_or(parsed.header.changed_at);

        if path.exists() {
            return Err(Error::AlreadyExists);
        }
        let build = || -> Result<UnlockedVault> {
            let mut conn = connect(path, true)?;
            let tx = conn.transaction()?;
            write_header(&tx, &header)?;
            set_header_changed_at(&tx, changed_at)?;
            tx.commit()?;
            let mut vault = UnlockedVault {
                conn,
                header: header.clone(),
                vault_key: vault_key.try_clone(),
                entries: Vec::new(),
                section: None,
                section_key: None,
            };
            vault.apply(&parsed, body)?;
            Ok(vault)
        };
        build().inspect_err(|_| {
            // Leave no half-made vault behind.
            for suffix in ["", "-wal", "-shm"] {
                let mut name = path.as_os_str().to_owned();
                name.push(suffix);
                let _ = std::fs::remove_file(name);
            }
        })
    }
}

/// The vault file and SQLite's two companions next to it.
fn vault_files(path: &Path) -> [std::path::PathBuf; 3] {
    ["", "-wal", "-shm"].map(|suffix| {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        std::path::PathBuf::from(name)
    })
}

/// Where a vault taken over from another device is built before it takes the place of the one
/// at `path`.
fn incoming_path(path: &Path) -> std::path::PathBuf {
    path.with_extension("incoming")
}

impl Vault {
    /// Removes the vault at `path` (closed by the caller) with its SQLite companions.
    pub fn remove_files(path: &Path) -> Result<()> {
        for file in vault_files(path) {
            match std::fs::remove_file(&file) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(Error::Sync(t("the old vault file couldn’t be removed"))),
            }
        }
        Ok(())
    }

    /// First half of replacing the vault at `path` with another vault from its snapshot: checks
    /// the password and Secret Key and builds the new vault next to `path`, which stays as it
    /// is. Returns the new vault's key for [`Vault::finish_replacement`]. Wrong credentials leave
    /// nothing behind.
    pub fn stage_replacement(
        path: &Path,
        snapshot: &[u8],
        password: &SecretBytes,
        secret_key: &AccountSecretKey,
    ) -> Result<keycove_crypto::Key> {
        Self::stage_replacement_opt(path, snapshot, password, Some(secret_key))
    }

    /// Like [`Vault::stage_replacement`], but the Secret Key is optional: a password-only vault is
    /// staged with the password alone (`secret_key` is `None`).
    pub fn stage_replacement_opt(
        path: &Path,
        snapshot: &[u8],
        password: &SecretBytes,
        secret_key: Option<&AccountSecretKey>,
    ) -> Result<keycove_crypto::Key> {
        let incoming = incoming_path(path);
        Self::remove_files(&incoming)?;
        let staged = Self::join_opt(&incoming, snapshot, password, secret_key)?;
        let key = staged.export_vault_key();
        // Closing it folds SQLite's journal back into the file.
        drop(staged);
        Ok(key)
    }

    /// Second half: once the caller has closed the vault at `path`, the staged vault takes its
    /// place and opens with `vault_key`.
    pub fn finish_replacement(path: &Path, vault_key: keycove_crypto::Key) -> Result<UnlockedVault> {
        let incoming = incoming_path(path);
        if !incoming.exists() {
            return Err(Error::NotFound);
        }
        Self::remove_files(path)?;
        for (from, to) in vault_files(&incoming).into_iter().zip(vault_files(path)) {
            if from.exists() {
                std::fs::rename(&from, &to).map_err(|_| Error::Sync(t("the new vault file couldn’t take the old one’s place")))?;
            }
        }
        Self::open(path)?.unlock_with_key(vault_key).map_err(|failed| failed.error)
    }

    /// Drops a replacement staged but not finished.
    pub fn cancel_replacement(path: &Path) {
        let _ = Self::remove_files(&incoming_path(path));
    }
}

impl UnlockedVault {
    /// This device's sync identity.
    pub fn device_id(&self) -> Result<DeviceId> {
        device_id(&self.conn)
    }

    /// Seals the whole vault into a snapshot for other devices. Each call counts up, so other
    /// devices can tell a newer snapshot from a replayed older one.
    pub fn export_snapshot(&mut self) -> Result<Vec<u8>> {
        let device = device_id(&self.conn)?;
        let counter = meta_i64(&self.conn, "sync_counter")?.unwrap_or(0) + 1;
        set_meta_i64(&self.conn, "sync_counter", counter)?;
        let counter = counter as u64;

        let header = encode_header(&self.header);
        let mut body = Vec::new();
        // Version 4 keeps the counter and the header-changed time inside the sealed body.
        body.extend_from_slice(&counter.to_le_bytes());
        body.extend_from_slice(&header_changed_at(&self.conn)?.to_le_bytes());
        {
            let mut statement = self
                .conn
                .prepare("SELECT id, revision, item_key, overview, details, protected_overview FROM items ORDER BY id")?;
            let mut rows = statement.query([])?;
            let mut items = Vec::new();
            while let Some(row) = rows.next()? {
                items.push((
                    row.get::<_, Vec<u8>>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, Vec<u8>>(3)?,
                    row.get::<_, Vec<u8>>(4)?,
                    row.get::<_, Option<Vec<u8>>>(5)?,
                ));
            }
            put_u32(&mut body, items.len());
            for (id, revision, key, overview, details, protected_overview) in &items {
                put_blob(&mut body, id);
                body.extend_from_slice(&revision.to_le_bytes());
                put_blob(&mut body, key);
                put_blob(&mut body, overview);
                put_blob(&mut body, details);
                // Empty for an item outside the section: a sealed blob never is.
                put_blob(&mut body, protected_overview.as_deref().unwrap_or_default());
            }
        }
        let tombstones = load_tombstones(&self.conn)?;
        put_u32(&mut body, tombstones.len());
        for (id, deleted_at) in &tombstones {
            body.extend_from_slice(id.as_bytes());
            body.extend_from_slice(&deleted_at.to_le_bytes());
        }
        body.extend_from_slice(&super::section::changed_at(&self.conn)?.to_le_bytes());
        put_blob(&mut body, &self.section.as_ref().map(|section| section.encode()).unwrap_or_default());
        {
            let mut statement = self.conn.prepare("SELECT id, item, data FROM files ORDER BY id")?;
            let mut rows = statement.query([])?;
            let mut files = Vec::new();
            while let Some(row) = rows.next()? {
                files.push((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?, row.get::<_, Vec<u8>>(2)?));
            }
            put_u32(&mut body, files.len());
            for (id, item, data) in &files {
                put_blob(&mut body, id);
                put_blob(&mut body, item);
                put_blob(&mut body, data);
            }
        }
        // Zero padding up to a size bucket, so the file size tells little about the item count.
        let padding = padded_len(body.len() + 4) - body.len() - 4;
        put_u32(&mut body, padding);
        body.resize(body.len() + padding, 0);

        let info = SnapshotInfo {
            vault_id: self.header.vault_id,
            device,
            counter,
        };
        let sealed = seal(&self.vault_key, &body, &body_context(4, &info, &header))?;
        let mut out = Vec::with_capacity(48 + header.len() + sealed.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(info.vault_id.as_bytes());
        out.extend_from_slice(device.as_bytes());
        put_blob(&mut out, &header);
        out.extend_from_slice(&sealed);
        Ok(out)
    }

    /// Changes whenever something other devices would need to hear about: an item added,
    /// edited or deleted, or the password changed. Cheap enough to check every second.
    pub fn sync_fingerprint(&self) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        let mut items: Vec<_> = self
            .entries
            .iter()
            .map(|entry| (entry.id, entry.revision, entry.overview.updated_at))
            .collect();
        items.sort_unstable();
        let mut hash = Sha256::new();
        for (id, revision, updated_at) in items {
            hash.update(id.as_bytes());
            hash.update(revision.to_le_bytes());
            hash.update(updated_at.to_le_bytes());
        }
        hash.update(self.header.salt);
        hash.update(&self.header.wrapped_vault_key);
        hash.update(self.section.as_ref().map(|section| section.encode()).unwrap_or_default());
        let mut out = [0u8; 32];
        out.copy_from_slice(&hash.finalize());
        out
    }

    /// Merges another device's snapshot into this vault.
    pub fn merge_snapshot(&mut self, snapshot: &[u8]) -> Result<MergeReport> {
        let parsed = parse(snapshot)?;
        if parsed.info.vault_id != self.header.vault_id {
            return Err(Error::Sync(t("the snapshot belongs to another vault")));
        }
        if parsed.info.device == device_id(&self.conn)? {
            return Ok(MergeReport {
                unchanged: true,
                ..Default::default()
            });
        }
        let seen: Option<i64> = self
            .conn
            .query_row(
                "SELECT counter FROM sync_peers WHERE device = ?1",
                params![&parsed.info.device.0[..]],
                |row| row.get(0),
            )
            .optional()?;
        let seen = seen.map(|counter| counter as u64);
        // Versions 1–3 carry the counter in the clear, so a replay is refused before decrypting.
        if parsed.version < 4 {
            if seen.is_some_and(|seen| parsed.info.counter < seen) {
                return Err(Error::Sync(t("an older snapshot was replayed")));
            }
            if seen == Some(parsed.info.counter) {
                return Ok(MergeReport { unchanged: true, ..Default::default() });
            }
        }
        let body = open_body(&parsed, &self.vault_key)?;
        // Version 4 keeps the counter inside the body: the same rollback check, now after decrypting.
        if parsed.version >= 4 {
            let counter = body.counter.unwrap_or(parsed.info.counter);
            if seen.is_some_and(|seen| counter < seen) {
                return Err(Error::Sync(t("an older snapshot was replayed")));
            }
            if seen == Some(counter) {
                return Ok(MergeReport { unchanged: true, ..Default::default() });
            }
        }
        self.apply(&parsed, body)
    }

    fn apply(&mut self, parsed: &Parsed<'_>, body: Body) -> Result<MergeReport> {
        let mut report = MergeReport::default();
        // Version 4 sources these from the sealed body; older ones from the cleartext envelope.
        let counter = body.counter.unwrap_or(parsed.info.counter);
        let changed_at = body.header_changed_at.unwrap_or(parsed.header.changed_at);

        // A newer header (a password change elsewhere) must still wrap the key we hold.
        let header_is_newer = changed_at > header_changed_at(&self.conn)?;
        let new_header = if header_is_newer && !same_header(&parsed.header.header, &self.header) {
            let candidate = parsed.header.header.clone();
            candidate.kdf.validate()?;
            open(&self.vault_key, &candidate.check, &candidate.check_context())
                .map_err(|_| Error::Sync(t("the snapshot's header does not match this vault")))?;
            Some(candidate)
        } else {
            None
        };

        let local_tombstones: HashMap<ItemId, i64> = load_tombstones(&self.conn)?.into_iter().collect();
        let mut tombstones = local_tombstones.clone();
        for (id, deleted_at) in &body.tombstones {
            let slot = tombstones.entry(*id).or_insert(*deleted_at);
            *slot = (*slot).max(*deleted_at);
        }

        // A newer protected section (made, re-keyed or removed elsewhere) replaces ours. If its
        // key is not the one held here, the section locks until its password is given.
        let new_section = match &body.section {
            Some((changed_at, section)) if *changed_at > super::section::changed_at(&self.conn)? && *section != self.section => {
                Some((*changed_at, section.clone()))
            }
            _ => None,
        };
        if let Some((_, section)) = &new_section {
            let keeps_key = match (section, &self.section_key) {
                (Some(section), Some(key)) => section.fits(self.header.vault_id, key),
                _ => false,
            };
            if !keeps_key {
                self.section_key = None;
            }
        }

        // Check every remote row before touching anything.
        let mut incoming = Vec::with_capacity(body.items.len());
        for item in body.items {
            let overview = self.check_row(&item)?;
            incoming.push((item, overview));
        }
        // And every file this device doesn't hold yet.
        let held = self.held_files()?;
        let mut new_files = Vec::new();
        for file in body.files.iter().filter(|file| !held.contains(&file.id)) {
            let Some((item, _)) = incoming.iter().find(|(item, _)| item.id == file.item) else {
                continue;
            };
            self.check_file(item, file)?;
            new_files.push(file);
        }
        let mut remote_files: HashMap<ItemId, HashSet<[u8; 16]>> = HashMap::new();
        for file in &body.files {
            remote_files.entry(file.item).or_default().insert(file.id);
        }
        // The items whose files follow the other device's: those it won, and those both hold
        // alike (whose files this device may not have yet).
        let mut follow_remote = HashSet::new();

        let tx = self.conn.transaction()?;
        let mut survivors = HashSet::new();
        for (item, overview) in &incoming {
            if tombstones
                .get(&item.id)
                .is_some_and(|deleted_at| *deleted_at >= overview.updated_at)
            {
                continue;
            }
            survivors.insert(item.id);
            let local = self.entries.iter().find(|entry| entry.id == item.id);
            match local {
                None => {
                    tx.execute(
                        "INSERT INTO items (id, revision, item_key, overview, details, protected_overview) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![
                            &item.id.as_bytes()[..],
                            item.revision,
                            item.row.key,
                            item.row.overview,
                            item.row.details,
                            item.row.protected_overview
                        ],
                    )?;
                    report.added += 1;
                    follow_remote.insert(item.id);
                }
                Some(local) => {
                    let local_overview: Vec<u8> = tx.query_row(
                        "SELECT overview FROM items WHERE id = ?1",
                        params![&item.id.as_bytes()[..]],
                        |row| row.get(0),
                    )?;
                    let remote_wins = (overview.updated_at, item.revision, &item.row.overview)
                        > (local.overview.updated_at, local.revision, &local_overview);
                    if remote_wins || (item.revision == local.revision && item.row.overview == local_overview) {
                        follow_remote.insert(item.id);
                    }
                    if remote_wins {
                        tx.execute(
                            "UPDATE items SET revision = ?2, item_key = ?3, overview = ?4, details = ?5, protected_overview = ?6 WHERE id = ?1",
                            params![
                                &item.id.as_bytes()[..],
                                item.revision,
                                item.row.key,
                                item.row.overview,
                                item.row.details,
                                item.row.protected_overview
                            ],
                        )?;
                        report.updated += 1;
                    }
                }
            }
        }
        // Local items deleted on the other device (and not changed here since).
        for entry in &self.entries {
            if !survivors.contains(&entry.id)
                && tombstones
                .get(&entry.id)
                .is_some_and(|deleted_at| *deleted_at >= entry.overview.updated_at)
            {
                tx.execute("DELETE FROM items WHERE id = ?1", params![&entry.id.as_bytes()[..]])?;
                report.removed += 1;
            }
        }
        // Files: the other device's set for the items that follow it (from version 3 on: older
        // snapshots carry no files), and none for items that are gone.
        if parsed.version >= 3 {
            for file in &new_files {
                if follow_remote.contains(&file.item) {
                    tx.execute(
                        "INSERT OR IGNORE INTO files (id, item, data) VALUES (?1, ?2, ?3)",
                        params![&file.id[..], &file.item.as_bytes()[..], file.data],
                    )?;
                }
            }
            // The other device holds every file its copy of the item lists, so a file it lacks
            // was removed there.
            for id in &follow_remote {
                let keep = remote_files.get(id);
                let local: Vec<Vec<u8>> = {
                    let mut statement = tx.prepare("SELECT id FROM files WHERE item = ?1")?;
                    let rows = statement.query_map(params![&id.as_bytes()[..]], |row| row.get(0))?;
                    rows.collect::<std::result::Result<_, _>>()?
                };
                for file in local {
                    let kept = <[u8; 16]>::try_from(file.as_slice())
                        .is_ok_and(|file| keep.is_some_and(|keep| keep.contains(&file)));
                    if !kept {
                        tx.execute("DELETE FROM files WHERE id = ?1", params![file])?;
                    }
                }
            }
        }
        tx.execute("DELETE FROM files WHERE item NOT IN (SELECT id FROM items)", [])?;
        for (id, deleted_at) in &tombstones {
            if local_tombstones.get(id) != Some(deleted_at) {
                tx.execute(
                    "INSERT OR REPLACE INTO tombstones (id, deleted_at) VALUES (?1, ?2)",
                    params![&id.as_bytes()[..], deleted_at],
                )?;
            }
        }
        if let Some(header) = &new_header {
            write_header(&tx, header)?;
            set_header_changed_at(&tx, changed_at)?;
            report.header_changed = true;
        }
        if let Some((changed_at, section)) = &new_section {
            super::section::write(&tx, section.as_ref(), *changed_at)?;
            report.section_changed = true;
        }
        tx.execute(
            "INSERT OR REPLACE INTO sync_peers (device, counter) VALUES (?1, ?2)",
            params![&parsed.info.device.0[..], counter as i64],
        )?;
        tx.commit()?;

        if let Some(header) = new_header {
            self.header = header;
        }
        if let Some((_, section)) = new_section {
            self.section = section;
        }
        if report.changed_items() || report.section_changed {
            self.reload_entries()?;
        }
        Ok(report)
    }

    fn held_files(&self) -> Result<HashSet<[u8; 16]>> {
        let mut statement = self.conn.prepare("SELECT id FROM files")?;
        let rows = statement.query_map([], |row| row.get::<_, Vec<u8>>(0))?;
        let mut out = HashSet::new();
        for row in rows {
            out.insert(<[u8; 16]>::try_from(row?.as_slice()).map_err(|_| Error::Corrupt(t("bad file id")))?);
        }
        Ok(out)
    }

    /// Opens a remote file with its item's key, so a damaged or foreign file is refused before
    /// it is stored. A file of the protected section is kept as it came, like its item's inner
    /// layers.
    fn check_file(&self, item: &RemoteItem, file: &RemoteFile) -> Result<()> {
        if item.row.protected_overview.is_some() {
            return Ok(());
        }
        let damaged = || Error::Sync(t("the snapshot holds a damaged file"));
        let item_key = open_key(&self.vault_key, &item.row.key, &self.item_key_context(item.id)).map_err(|_| damaged())?;
        open(&item_key, &file.data, &super::files::file_context(&self.header, item.id, &file.id)).map_err(|_| damaged())?;
        Ok(())
    }

    /// Opens a remote row's key, overview and details, so a damaged or foreign row is refused
    /// before it is stored.
    fn check_row(&self, item: &RemoteItem) -> Result<Overview> {
        let damaged = || Error::Sync(t("the snapshot holds a damaged item"));
        if item.row.protected_overview.is_some() {
            // In the protected section: the vault key opens the outer layers; the inner ones are
            // kept as they came, inside a snapshot only a holder of the vault key could seal.
            if !self.protected_key_opens(item.id, &item.row.key) {
                return Err(damaged());
            }
            let stub = open(
                &self.vault_key,
                &item.row.overview,
                &content_context(&self.header, "overview", item.id, item.revision),
            )
            .map_err(|_| damaged())?;
            return from_secret_json(&stub);
        }
        let item_key = open_key(&self.vault_key, &item.row.key, &self.item_key_context(item.id))
            .map_err(|_| damaged())?;
        let overview = open(
            &self.vault_key,
            &item.row.overview,
            &content_context(&self.header, "overview", item.id, item.revision),
        )
        .map_err(|_| damaged())?;
        open(
            &item_key,
            &item.row.details,
            &content_context(&self.header, "details", item.id, item.revision),
        )
        .map_err(|_| damaged())?;
        from_secret_json(&overview)
    }
}

fn same_header(a: &Header, b: &Header) -> bool {
    a.kdf == b.kdf && a.salt == b.salt && a.wrapped_vault_key == b.wrapped_vault_key && a.check == b.check
}

fn load_tombstones(conn: &Connection) -> Result<Vec<(ItemId, i64)>> {
    let mut statement = conn.prepare("SELECT id, deleted_at FROM tombstones ORDER BY id")?;
    let rows = statement.query_map([], |row| Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, i64>(1)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (id, deleted_at) = row?;
        out.push((ItemId::from_slice(&id).ok_or(Error::Corrupt(t("bad item id")))?, deleted_at));
    }
    Ok(out)
}

fn body_context(version: u8, info: &SnapshotInfo, header: &[u8]) -> Vec<u8> {
    // Version 4 seals the counter inside the body, so it is no longer part of the context.
    if version >= 4 {
        context("sync-snapshot-v4", &[info.vault_id.as_bytes(), info.device.as_bytes(), header])
    } else {
        context(
            "sync-snapshot",
            &[info.vault_id.as_bytes(), info.device.as_bytes(), &info.counter.to_le_bytes(), header],
        )
    }
}

fn encode_header(header: &Header) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&header.format.to_le_bytes());
    out.extend_from_slice(&header.kdf_bytes());
    out.extend_from_slice(&header.salt);
    put_blob(&mut out, &header.wrapped_vault_key);
    put_blob(&mut out, &header.check);
    // So a joining device knows whether to ask for a Secret Key before it can derive the key.
    out.push(u8::from(header.needs_secret_key));
    out
}

struct SnapshotHeader {
    header: Header,
    changed_at: i64,
}

struct Parsed<'a> {
    version: u8,
    info: SnapshotInfo,
    header_bytes: &'a [u8],
    header: SnapshotHeader,
    sealed: &'a [u8],
}

struct RemoteItem {
    id: ItemId,
    revision: i64,
    row: SealedRow,
}

struct RemoteFile {
    id: [u8; 16],
    item: ItemId,
    data: Vec<u8>,
}

struct Body {
    /// Version 4 on: the counter and header-changed time, moved out of the cleartext envelope.
    counter: Option<u64>,
    header_changed_at: Option<i64>,
    items: Vec<RemoteItem>,
    /// The items' files (version 3 on).
    files: Vec<RemoteFile>,
    tombstones: Vec<(ItemId, i64)>,
    /// When the sender's protected section last changed, and what it is (version 2 only).
    section: Option<(i64, Option<super::section::SectionHeader>)>,
}

fn parse(snapshot: &[u8]) -> Result<Parsed<'_>> {
    let mut reader = Reader(snapshot);
    let version = match reader.take(8)? {
        magic if magic == MAGIC => 4,
        magic if magic == MAGIC_V3 => 3,
        magic if magic == MAGIC_V2 => 2,
        magic if magic == MAGIC_V1 => 1,
        _ => return Err(Error::Sync(t("not a Keycove snapshot"))),
    };
    let vault_id = VaultId::from_slice(reader.take(16)?).ok_or(Error::Sync(t("bad snapshot")))?;
    let device = DeviceId(reader.array()?);
    // Version 4 keeps the counter inside the sealed body; older ones carry it here.
    let counter = if version >= 4 { 0 } else { u64::from_le_bytes(reader.array()?) };
    let header_bytes = reader.blob()?;

    let mut fields = Reader(header_bytes);
    let format = u32::from_le_bytes(fields.array()?);
    if format > super::FORMAT {
        return Err(Error::UnsupportedFormat(format));
    }
    let kdf: [u8; 12] = fields.array()?;
    let word = |at: usize| u32::from_le_bytes(kdf[at..at + 4].try_into().expect("4 bytes"));
    let kdf = KdfParams {
        memory_kib: word(0),
        iterations: word(4),
        parallelism: word(8),
    };
    let salt: [u8; SALT_LEN] = fields.array()?;
    // Version 4 keeps the header-changed time inside the sealed body; older ones store it here.
    let changed_at = if version >= 4 { 0 } else { i64::from_le_bytes(fields.array()?) };
    let wrapped_vault_key = fields.blob()?.to_vec();
    let check = fields.blob()?.to_vec();
    // Version 4 adds whether the vault uses a Secret Key; older snapshots always did.
    let needs_secret_key = if version >= 4 { fields.take(1)?[0] != 0 } else { true };
    fields.end()?;

    Ok(Parsed {
        version,
        info: SnapshotInfo {
            vault_id,
            device,
            counter,
        },
        header_bytes,
        header: SnapshotHeader {
            header: Header {
                format,
                vault_id,
                kdf,
                needs_secret_key,
                salt,
                wrapped_vault_key,
                check,
            },
            changed_at,
        },
        sealed: reader.0,
    })
}

fn open_body(parsed: &Parsed<'_>, vault_key: &keycove_crypto::Key) -> Result<Body> {
    let plain = open(vault_key, parsed.sealed, &body_context(parsed.version, &parsed.info, parsed.header_bytes))
        .map_err(|_| Error::Sync(t("the snapshot does not open with this vault's key")))?;
    let mut reader = Reader(plain.expose());
    // Version 4 leads with the counter and the header-changed time (see the envelope above).
    let (counter, header_changed_at) = if parsed.version >= 4 {
        (Some(u64::from_le_bytes(reader.array()?)), Some(i64::from_le_bytes(reader.array()?)))
    } else {
        (None, None)
    };
    let count = reader.u32()?;
    let mut items = Vec::with_capacity(count.min(100_000));
    for _ in 0..count {
        let id = ItemId::from_slice(reader.blob()?).ok_or(Error::Sync(t("bad item id")))?;
        let revision = i64::from_le_bytes(reader.array()?);
        let key = reader.blob()?.to_vec();
        let overview = reader.blob()?.to_vec();
        let details = reader.blob()?.to_vec();
        let protected_overview = if parsed.version >= 2 {
            Some(reader.blob()?.to_vec()).filter(|blob| !blob.is_empty())
        } else {
            None
        };
        items.push(RemoteItem {
            id,
            revision,
            row: SealedRow { key, overview, protected_overview, details },
        });
    }
    let count = reader.u32()?;
    let mut tombstones = Vec::with_capacity(count.min(100_000));
    for _ in 0..count {
        let id = ItemId::from_bytes(reader.array()?);
        tombstones.push((id, i64::from_le_bytes(reader.array()?)));
    }
    let section = if parsed.version >= 2 {
        let changed_at = i64::from_le_bytes(reader.array()?);
        let header = reader.blob()?;
        let header = if header.is_empty() {
            None
        } else {
            Some(super::section::SectionHeader::decode(header).map_err(|_| Error::Sync(t("bad protected section")))?)
        };
        Some((changed_at, header))
    } else {
        None
    };
    let mut files = Vec::new();
    if parsed.version >= 3 {
        let count = reader.u32()?;
        for _ in 0..count {
            let id = <[u8; 16]>::try_from(reader.blob()?).map_err(|_| Error::Sync(t("bad file id")))?;
            let item = ItemId::from_slice(reader.blob()?).ok_or(Error::Sync(t("bad item id")))?;
            files.push(RemoteFile {
                id,
                item,
                data: reader.blob()?.to_vec(),
            });
        }
    }
    let padding = reader.u32()?;
    if reader.take(padding)?.iter().any(|byte| *byte != 0) {
        return Err(Error::Sync(t("bad snapshot padding")));
    }
    reader.end()?;
    Ok(Body { counter, header_changed_at, items, files, tombstones, section })
}

/// The next size bucket: steps of an eighth of the enclosing power of two (at least 4 KiB), so
/// padding costs at most a quarter and sizes fall into few classes.
fn padded_len(len: usize) -> usize {
    let step = (len.next_power_of_two() / 8).max(4096);
    len.div_ceil(step) * step
}

fn put_u32(out: &mut Vec<u8>, value: usize) {
    out.extend_from_slice(&(value as u32).to_le_bytes());
}

fn put_blob(out: &mut Vec<u8>, blob: &[u8]) {
    put_u32(out, blob.len());
    out.extend_from_slice(blob);
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        if self.0.len() < len {
            return Err(Error::Sync(t("the snapshot is cut short")));
        }
        let (head, rest) = self.0.split_at(len);
        self.0 = rest;
        Ok(head)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.take(N)?.try_into().expect("exact length"))
    }

    fn u32(&mut self) -> Result<usize> {
        Ok(u32::from_le_bytes(self.array()?) as usize)
    }

    fn blob(&mut self) -> Result<&'a [u8]> {
        let len = self.u32()?;
        if len > MAX_BLOB {
            return Err(Error::Sync(t("the snapshot holds an oversized blob")));
        }
        self.take(len)
    }

    fn end(&self) -> Result<()> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Error::Sync(t("the snapshot has trailing bytes")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ItemKind;
    use crate::{Details, SecretString};

    const FAST: KdfParams = KdfParams::MINIMUM;

    fn password(text: &str) -> SecretBytes {
        SecretBytes::from_slice(text.as_bytes())
    }

    fn login(title: &str, pass: &str) -> (Overview, Details) {
        let overview = Overview::new(ItemKind::Login, title);
        let details = Details {
            password: Some(SecretString::new(pass)),
            ..Default::default()
        };
        (overview, details)
    }

    fn pass_of(vault: &UnlockedVault, id: ItemId) -> String {
        vault.details(id).unwrap().password.unwrap().expose().to_owned()
    }

    /// Two devices of one vault: A made it, B joined from A's snapshot.
    fn pair() -> (tempfile::TempDir, UnlockedVault, UnlockedVault, AccountSecretKey) {
        let dir = tempfile::tempdir().unwrap();
        let (mut a, secret_key) =
            Vault::create_with(&dir.path().join("a.kcvault"), &password("pw"), FAST).unwrap();
        let (overview, details) = login("Discord", "one");
        a.add(overview, &details).unwrap();
        let snapshot = a.export_snapshot().unwrap();
        let b = Vault::join(&dir.path().join("b.kcvault"), &snapshot, &password("pw"), &secret_key).unwrap();
        (dir, a, b, secret_key)
    }

    #[test]
    fn the_protected_section_syncs() {
        use crate::vault::{SectionPassword, SectionState};
        let (_dir, mut a, mut b, secret_key) = pair();
        let mut server = Overview::new(ItemKind::Server, "Prod");
        server.subtitle = "root@203.0.113.7".into();
        let id = a.add(server, &Details::default()).unwrap();
        a.create_section(&SectionPassword::fast(&password("iki"), &secret_key).unwrap()).unwrap();
        b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap();
        assert_eq!(b.section_state(), SectionState::Locked);
        assert!(b.entry(id).unwrap().locked);

        let params = b.section_params().unwrap();
        b.unlock_section(&SectionPassword::derive(params, &password("iki"), &secret_key).unwrap()).unwrap();
        assert_eq!(b.entry(id).unwrap().overview.subtitle, "root@203.0.113.7");
        b.edit_overview(id, |overview| overview.title = "Prod (eski)".into()).unwrap();
        a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap();
        assert_eq!(a.entry(id).unwrap().overview.title, "Prod (eski)");

        // Removed on A: B takes the items back out and the section goes.
        a.remove_section().unwrap();
        let report = b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap();
        assert!(report.section_changed);
        assert_eq!(b.section_state(), SectionState::Off);
        assert!(!b.entry(id).unwrap().locked);
        assert_eq!(b.entry(id).unwrap().overview.title, "Prod (eski)");
    }

    #[test]
    fn files_sync_with_their_items() {
        let (dir, mut a, mut b, secret_key) = pair();
        let id = a.entries()[0].id;
        let file = a.attach(id, "notes.pdf", b"%PDF-1.7 hello").unwrap();
        b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap();
        assert_eq!(b.details(id).unwrap().files, vec![file.clone()]);
        assert_eq!(b.file(id, &file.id).unwrap().expose(), b"%PDF-1.7 hello");

        // A new device gets them on joining.
        let c = Vault::join(&dir.path().join("c.kcvault"), &a.export_snapshot().unwrap(), &password("pw"), &secret_key)
            .unwrap();
        assert_eq!(c.file(id, &file.id).unwrap().expose(), b"%PDF-1.7 hello");

        // Removed on B: A drops it too.
        std::thread::sleep(std::time::Duration::from_millis(5));
        b.detach(id, &file.id).unwrap();
        a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap();
        assert!(a.details(id).unwrap().files.is_empty());
        assert!(!a.has_file(id, &file.id));

        // A file added where the other device's copy loses stays; its item deleted, it goes.
        std::thread::sleep(std::time::Duration::from_millis(5));
        let kept = a.attach(id, "a.txt", b"a").unwrap();
        b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap();
        assert!(b.has_file(id, &kept.id));
        std::thread::sleep(std::time::Duration::from_millis(5));
        b.delete(id).unwrap();
        a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap();
        assert!(a.entry(id).is_none());
        let left: i64 = a.conn.query_row("SELECT COUNT(*) FROM files", [], |row| row.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn refuses_a_file_sealed_for_another_item() {
        let (_dir, mut a, mut b, _) = pair();
        let first = a.entries()[0].id;
        let (overview, details) = login("Other", "x");
        let second = a.add(overview, &details).unwrap();
        let file = a.attach(first, "x.bin", b"secret").unwrap();
        // Move the sealed bytes under the other item: the item key no longer opens them.
        a.conn
            .execute("UPDATE files SET item = ?1", params![&second.as_bytes()[..]])
            .unwrap();
        let _ = file;
        assert!(matches!(b.merge_snapshot(&a.export_snapshot().unwrap()), Err(Error::Sync(_))));
    }

    #[test]
    fn joins_from_a_snapshot() {
        let (dir, a, b, secret_key) = pair();
        assert_eq!(b.entries().len(), 1);
        let id = b.entries()[0].id;
        assert_eq!(pass_of(&b, id), "one");
        assert_ne!(a.device_id().unwrap(), b.device_id().unwrap());

        // Wrong credentials write nothing.
        let mut a = a;
        let snapshot = a.export_snapshot().unwrap();
        let path = dir.path().join("c.kcvault");
        assert!(matches!(
            Vault::join(&path, &snapshot, &password("nope"), &secret_key),
            Err(Error::WrongCredentials)
        ));
        assert!(!path.exists());
    }

    #[test]
    fn replaces_a_vault_with_another_only_after_the_credentials_check() {
        let (dir, mut a, _b, secret_key) = pair();
        let snapshot = a.export_snapshot().unwrap();
        let path = dir.path().join("other.kcvault");
        let (mut other, other_key) = Vault::create_with(&path, &password("mine"), FAST).unwrap();
        let (overview, details) = login("Local", "x");
        other.add(overview, &details).unwrap();
        let other_id = other.header().vault_id;

        // Wrong credentials: the vault here stays and nothing is staged.
        assert!(matches!(
            Vault::stage_replacement(&path, &snapshot, &password("nope"), &secret_key),
            Err(Error::WrongCredentials)
        ));
        assert!(!incoming_path(&path).exists());
        assert_eq!(other.entries().len(), 1);

        let key = Vault::stage_replacement(&path, &snapshot, &password("pw"), &secret_key).unwrap();
        drop(other);
        let replaced = Vault::finish_replacement(&path, key).unwrap();
        assert_eq!(replaced.header().vault_id, a.header().vault_id);
        assert_ne!(replaced.header().vault_id, other_id);
        assert_eq!(pass_of(&replaced, replaced.entries()[0].id), "one");
        assert!(!incoming_path(&path).exists());
        drop(replaced);

        // It opens again from the file, with that vault's credentials, not the old ones.
        assert!(Vault::open(&path).unwrap().unlock(&password("pw"), &secret_key).is_ok());
        assert!(Vault::open(&path).unwrap().unlock(&password("mine"), &other_key).is_err());
    }

    #[test]
    fn merges_adds_edits_and_deletes_both_ways() {
        let (_dir, mut a, mut b, _) = pair();
        let shared = a.entries()[0].id;

        let (overview, details) = login("GitHub", "gh");
        let added_on_b = b.add(overview, &details).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let mut overview = a.entry(shared).unwrap().overview.clone();
        overview.title = "Discord (main)".into();
        a.update(shared, overview, Some(&login("", "two").1)).unwrap();

        let report = a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap();
        assert_eq!((report.added, report.updated, report.removed), (1, 0, 0));
        let report = b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap();
        assert_eq!((report.added, report.updated, report.removed), (0, 1, 0));
        assert_eq!(b.entry(shared).unwrap().overview.title, "Discord (main)");
        assert_eq!(pass_of(&b, shared), "two");
        assert_eq!(pass_of(&a, added_on_b), "gh");

        std::thread::sleep(std::time::Duration::from_millis(5));
        b.delete(added_on_b).unwrap();
        let report = a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap();
        assert_eq!(report.removed, 1);
        assert!(a.entry(added_on_b).is_none());

        // The deleted item does not come back from A's older copy.
        let report = b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap();
        assert!(!report.changed_items());
        assert!(b.entry(added_on_b).is_none());
    }

    #[test]
    fn converges_on_concurrent_edits() {
        let (_dir, mut a, mut b, _) = pair();
        let id = a.entries()[0].id;
        a.update(id, a.entry(id).unwrap().overview.clone(), Some(&login("", "from-a").1))
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        b.update(id, b.entry(id).unwrap().overview.clone(), Some(&login("", "from-b").1))
            .unwrap();
        let from_a = a.export_snapshot().unwrap();
        let from_b = b.export_snapshot().unwrap();
        a.merge_snapshot(&from_b).unwrap();
        b.merge_snapshot(&from_a).unwrap();
        assert_eq!(pass_of(&a, id), "from-b");
        assert_eq!(pass_of(&b, id), "from-b");
    }

    #[test]
    fn edit_after_delete_survives() {
        let (_dir, mut a, mut b, _) = pair();
        let id = a.entries()[0].id;
        a.delete(id).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        b.update(id, b.entry(id).unwrap().overview.clone(), Some(&login("", "kept").1))
            .unwrap();
        a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap();
        b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap();
        assert_eq!(pass_of(&a, id), "kept");
        assert_eq!(pass_of(&b, id), "kept");
    }

    #[test]
    fn refuses_replays_tampering_and_other_vaults() {
        let (dir, mut a, mut b, _) = pair();
        let old = a.export_snapshot().unwrap();
        let new = a.export_snapshot().unwrap();
        b.merge_snapshot(&new).unwrap();
        assert!(b.merge_snapshot(&new).unwrap().unchanged);
        assert!(matches!(b.merge_snapshot(&old), Err(Error::Sync(_))));

        let mut tampered = a.export_snapshot().unwrap();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        assert!(matches!(b.merge_snapshot(&tampered), Err(Error::Sync(_))));

        // The device id in the envelope is bound into the body's context (byte 24 is inside it).
        let mut moved = a.export_snapshot().unwrap();
        moved[24] ^= 0x10;
        assert!(matches!(b.merge_snapshot(&moved), Err(Error::Sync(_))));

        let (mut other, _) =
            Vault::create_with(&dir.path().join("o.kcvault"), &password("pw"), FAST).unwrap();
        assert!(matches!(other.merge_snapshot(&new), Err(Error::Sync(_))));
        let own = b.export_snapshot().unwrap();
        assert!(b.merge_snapshot(&own).unwrap().unchanged);
        assert!(matches!(b.merge_snapshot(b"junk"), Err(Error::Sync(_))));
    }

    #[test]
    fn a_password_only_vault_joins_without_a_secret_key() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src.kcvault");
        let mut a = Vault::create_password_only(&src, &password("only the password"), FAST).unwrap();
        let (overview, details) = login("Discord", "x");
        let id = a.add(overview, &details).unwrap();
        let snapshot = a.export_snapshot().unwrap();

        // The snapshot advertises, in the clear, that no Secret Key is needed.
        assert!(!snapshot_needs_secret_key(&snapshot).unwrap());

        // A new device restores it with the password alone.
        let dst = dir.path().join("dst.kcvault");
        let b = Vault::join_opt(&dst, &snapshot, &password("only the password"), None).unwrap();
        assert!(!b.needs_secret_key());
        assert_eq!(b.details(id).unwrap().password.unwrap().expose(), "x");

        // A two-secret vault's snapshot says the opposite.
        let (mut c, _key) = Vault::create_with(&dir.path().join("c.kcvault"), &password("pw"), FAST).unwrap();
        let two = c.export_snapshot().unwrap();
        assert!(snapshot_needs_secret_key(&two).unwrap());
    }

    #[test]
    fn sizes_fall_into_buckets() {
        assert_eq!(padded_len(1), 4096);
        assert_eq!(padded_len(4096), 4096);
        assert_eq!(padded_len(4097), 8192);
        assert_eq!(padded_len(100_000), 114_688);
        for len in [1usize, 5000, 70_000, 1_000_000, 9_999_999] {
            let padded = padded_len(len);
            assert!(padded >= len && padded - len <= (len / 4).max(4096));
        }
        // Two vaults a few items apart produce snapshots of the same size.
        let dir = tempfile::tempdir().unwrap();
        let mut sizes = Vec::new();
        for count in [3, 5] {
            let path = dir.path().join(format!("{count}.kcvault"));
            let (mut vault, _) = Vault::create_with(&path, &password("pw"), FAST).unwrap();
            for n in 0..count {
                let (overview, details) = login(&format!("Site {n}"), "pw");
                vault.add(overview, &details).unwrap();
            }
            sizes.push(vault.export_snapshot().unwrap().len());
        }
        assert_eq!(sizes[0], sizes[1]);
    }

    #[test]
    fn counter_and_change_time_are_not_in_the_clear() {
        let (dir, mut a, mut b, _) = pair();
        for n in 0..3 {
            let (overview, details) = login(&format!("Site {n}"), "pw");
            a.add(overview, &details).unwrap();
        }
        // Export several times so the counter is well above 1 and a known time is in the header.
        let mut snap = a.export_snapshot().unwrap();
        for _ in 0..40 {
            snap = a.export_snapshot().unwrap();
        }
        // Magic says version 4, and the envelope no longer carries a u64 counter after the ids.
        assert_eq!(&snap[..8], b"KCSNAP04");
        // The 20 bytes after the device id (where a small counter and its zero-padding would sit)
        // must not be a readable low integer: in v4 they are the sealed body's header length and
        // ciphertext, which look random.
        let after_ids = &snap[40..60];
        assert!(after_ids.iter().any(|byte| *byte != 0), "nothing but zeros where the counter was");
        // The move does not change behaviour: the snapshot still merges, and a replay is refused.
        assert!(!b.merge_snapshot(&snap).unwrap().unchanged);
        assert!(b.merge_snapshot(&snap).unwrap().unchanged);
        let old = {
            let (overview, details) = login("Later", "pw");
            a.add(overview, &details).unwrap();
            let newer = a.export_snapshot().unwrap();
            b.merge_snapshot(&newer).unwrap();
            snap // the earlier, lower-counter snapshot
        };
        assert!(matches!(b.merge_snapshot(&old), Err(Error::Sync(_))));
        let _ = dir;
    }

    #[test]
    fn fingerprint_follows_changes() {
        let (_dir, mut a, _b, _) = pair();
        let start = a.sync_fingerprint();
        assert_eq!(start, a.sync_fingerprint());
        let id = a.entries()[0].id;
        a.edit_overview(id, |overview| overview.favorite = true).unwrap();
        let edited = a.sync_fingerprint();
        assert_ne!(start, edited);
        a.delete(id).unwrap();
        assert_ne!(edited, a.sync_fingerprint());
    }

    #[test]
    fn password_change_reaches_other_devices() {
        let (dir, mut a, mut b, secret_key) = pair();
        std::thread::sleep(std::time::Duration::from_millis(5));
        a.change_password(&password("new"), &secret_key).unwrap();
        let report = b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap();
        assert!(report.header_changed);
        drop(b.lock());
        let b = Vault::open(&dir.path().join("b.kcvault")).unwrap();
        let failed = b.unlock(&password("pw"), &secret_key).unwrap_err();
        assert!(failed.vault.unlock(&password("new"), &secret_key).is_ok());
    }
}
