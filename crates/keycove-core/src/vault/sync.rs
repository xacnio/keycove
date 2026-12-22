// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Vault sync through sealed snapshots: any transport only ever carries ciphertext.
//!
//! ```text
//! "KCSNAP05" | vault id | device id | header len u32 | header | body sealed by vault key
//! ```
//! v2 adds the protected section, v3 inline files, v4 moves the counter and header time into the
//! body, v5 names file blobs (SHA-256) instead of carrying them. All are read; v4 is still written
//! while some device can't read v5. The clear header (needed to derive the key) is bound into the
//! body's context.
//!
//! Merge: last writer wins per item (`updated_at`, then revision, then bytes). A deletion wins
//! unless the item changed after it. A device counter going back is refused as a rollback.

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

const MAGIC_V5: &[u8; 8] = b"KCSNAP05";
const MAGIC: &[u8; 8] = b"KCSNAP04";
const MAGIC_V3: &[u8; 8] = b"KCSNAP03";
const MAGIC_V2: &[u8; 8] = b"KCSNAP02";
const MAGIC_V1: &[u8; 8] = b"KCSNAP01";
const MAX_BLOB: usize = 16 * 1024 * 1024;
/// File id under `prefs::SNAPSHOT_ITEM` saying, in a v4 snapshot, which version the writer reads.
const READS_FILE: [u8; 16] = *b"keycove-reads-01";
/// File id under `prefs::SNAPSHOT_ITEM` naming, in a v4 snapshot, the files its writer lists but
/// is still downloading, laid out as v5 names its blobs. Without it they would look removed.
const WAITING_FILE: [u8; 16] = *b"keycove-waits-01";
/// Largest file plus seal overhead, with room.
const MAX_SEALED_FILE: usize = super::files::MAX_FILE_SIZE + 4096;

/// Written once every device of the vault reads it.
pub const LATEST_VERSION: u8 = 5;
/// Newest version with inline files, readable by every older build.
pub const INLINE_VERSION: u8 = 4;

/// The version a snapshot was written in (1–5), from its first bytes.
pub fn snapshot_version(snapshot: &[u8]) -> Result<u8> {
    match snapshot.get(..8) {
        Some(magic) if magic == MAGIC_V5 => Ok(5),
        Some(magic) if magic == MAGIC => Ok(4),
        Some(magic) if magic == MAGIC_V3 => Ok(3),
        Some(magic) if magic == MAGIC_V2 => Ok(2),
        Some(magic) if magic == MAGIC_V1 => Ok(1),
        _ => Err(Error::Sync(t("not a Keycove snapshot"))),
    }
}

/// SHA-256 of a file's sealed bytes, 64 lowercase hex. Reveals nothing about the file.
pub fn blob_sha256(sealed: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex(&Sha256::digest(sealed))
}

/// A file a version-5 snapshot names instead of carrying.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobRef {
    /// [`blob_sha256`] of the file's sealed bytes.
    pub sha256: String,
    pub size: u64,
    /// False while the bytes are still to come from another device.
    pub held: bool,
}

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
    /// The vault's synced settings (`super::prefs`) changed.
    pub prefs_changed: bool,
    /// Blobs a v5 snapshot names, even if already merged; empty for older versions.
    pub blobs: Vec<String>,
    /// Newest version the writer reads (5 for v5, or v4 from a build that reads 5). 0 when unopened.
    pub reads: u8,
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

/// Whether a joining device must ask for a Secret Key. Read from the cleartext header.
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

pub(super) fn header_changed_at(conn: &Connection) -> Result<i64> {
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
    pub fn device_id(&self) -> Result<DeviceId> {
        device_id(&self.conn)
    }

    /// Needs the same password and Secret Key; nothing is written if they are wrong.
    pub fn join(
        path: &Path,
        snapshot: &[u8],
        password: &SecretBytes,
        secret_key: &AccountSecretKey,
    ) -> Result<UnlockedVault> {
        Self::join_opt(path, snapshot, password, Some(secret_key))
    }

    /// A two-secret vault needs its Secret Key; a password-only one ignores it.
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

/// Staging path for a vault replacing the one at `path`.
pub(super) fn incoming_path(path: &Path) -> std::path::PathBuf {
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

    /// Checks credentials and builds the replacement next to `path`, leaving it untouched.
    /// Returns the key for [`Vault::finish_replacement`]. Wrong credentials leave nothing behind.
    pub fn stage_replacement(
        path: &Path,
        snapshot: &[u8],
        password: &SecretBytes,
        secret_key: &AccountSecretKey,
    ) -> Result<keycove_crypto::Key> {
        Self::stage_replacement_opt(path, snapshot, password, Some(secret_key))
    }

    /// Secret Key optional, for password-only vaults.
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

    /// Once the caller has closed `path`, swaps the staged vault in and opens it with `vault_key`.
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
    pub fn device_id(&self) -> Result<DeviceId> {
        device_id(&self.conn)
    }

    /// Version 4 with every file inline (readable by all builds, used for backups). Each call
    /// bumps the counter so replays are detectable.
    pub fn export_snapshot(&mut self) -> Result<Vec<u8>> {
        Ok(self.export(INLINE_VERSION, true)?.0)
    }

    /// A v4 snapshot without the "reads v5" marker, as older builds write it. For tests.
    #[doc(hidden)]
    pub fn export_snapshot_as_older_build(&mut self) -> Result<Vec<u8>> {
        Ok(self.export(INLINE_VERSION, false)?.0)
    }

    /// [`INLINE_VERSION`] carries the files; [`LATEST_VERSION`] names their blobs.
    pub fn export_snapshot_as(&mut self, version: u8) -> Result<Vec<u8>> {
        Ok(self.export(version, true)?.0)
    }

    /// A v5 snapshot and the blobs it names, held or still pending. Upload the held blobs before
    /// the snapshot.
    pub fn export_snapshot_v5(&mut self) -> Result<(Vec<u8>, Vec<BlobRef>)> {
        let (snapshot, refs) = self.export(LATEST_VERSION, true)?;
        Ok((snapshot, refs.iter().map(FileRef::blob_ref).collect()))
    }

    fn export(&mut self, version: u8, says_reads: bool) -> Result<(Vec<u8>, Vec<FileRef>)> {
        if version != INLINE_VERSION && version != LATEST_VERSION {
            return Err(Error::Sync(t("bad snapshot")));
        }
        // Worked out before the counter moves, so a failure here wastes none.
        let (refs, waiting) = if version >= 5 {
            (self.file_refs()?, Vec::new())
        } else {
            (Vec::new(), self.file_refs()?.into_iter().filter(|file| !file.held).collect())
        };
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
            let mut files = Vec::new();
            // Version 5 names the files' blobs below instead of carrying them.
            if version < 5 {
                let mut statement = self.conn.prepare("SELECT id, item, data FROM files ORDER BY id")?;
                let mut rows = statement.query([])?;
                while let Some(row) = rows.next()? {
                    files.push((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?, row.get::<_, Vec<u8>>(2)?));
                }
            }
            // Settings ride as a file of an item no snapshot holds; older builds skip it.
            if let Some(sealed) = super::prefs::load_sealed(&self.conn)? {
                files.push((super::prefs::SNAPSHOT_FILE.to_vec(), super::prefs::SNAPSHOT_ITEM.as_bytes().to_vec(), sealed));
            }
            // And, in version 4, that this build reads version 5 (older builds skip it too).
            if version < 5 && says_reads {
                files.push((READS_FILE.to_vec(), super::prefs::SNAPSHOT_ITEM.as_bytes().to_vec(), vec![LATEST_VERSION]));
            }
            if !waiting.is_empty() {
                let mut named = Vec::new();
                put_refs(&mut named, &waiting);
                files.push((WAITING_FILE.to_vec(), super::prefs::SNAPSHOT_ITEM.as_bytes().to_vec(), named));
            }
            put_u32(&mut body, files.len());
            for (id, item, data) in &files {
                put_blob(&mut body, id);
                put_blob(&mut body, item);
                put_blob(&mut body, data);
            }
        }
        if version >= 5 {
            put_refs(&mut body, &refs);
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
        let sealed = seal(&self.vault_key, &body, &body_context(version, &info, &header))?;
        let mut out = Vec::with_capacity(48 + header.len() + sealed.len());
        out.extend_from_slice(if version >= 5 { MAGIC_V5 } else { MAGIC });
        out.extend_from_slice(info.vault_id.as_bytes());
        out.extend_from_slice(device.as_bytes());
        put_blob(&mut out, &header);
        out.extend_from_slice(&sealed);
        Ok((out, refs))
    }

    /// Changes whenever other devices would need to hear about something. Cheap enough per second.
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
        hash.update(super::prefs::load_sealed(&self.conn).ok().flatten().unwrap_or_default());
        let mut out = [0u8; 32];
        out.copy_from_slice(&hash.finalize());
        out
    }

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
        let blobs: Vec<String> = body.refs.iter().map(|file| hex(&file.sha)).collect();
        let reads = if parsed.version >= 5 {
            parsed.version
        } else {
            body.files
                .iter()
                .find(|file| file.item == super::prefs::SNAPSHOT_ITEM && file.id == READS_FILE)
                .and_then(|file| file.data.first().copied())
                .map_or(parsed.version, |reads| reads.max(parsed.version))
        };
        // From v4 the counter is inside the body: same rollback check, after decrypting.
        if parsed.version >= 4 {
            let counter = body.counter.unwrap_or(parsed.info.counter);
            if seen.is_some_and(|seen| counter < seen) {
                return Err(Error::Sync(t("an older snapshot was replayed")));
            }
            if seen == Some(counter) {
                return Ok(MergeReport { unchanged: true, blobs, reads, ..Default::default() });
            }
        }
        let mut report = self.apply(&parsed, body)?;
        report.blobs = blobs;
        report.reads = reads;
        Ok(report)
    }

    fn apply(&mut self, parsed: &Parsed<'_>, body: Body) -> Result<MergeReport> {
        let mut report = MergeReport::default();
        // Version 4 sources these from the sealed body; older ones from the cleartext envelope.
        let counter = body.counter.unwrap_or(parsed.info.counter);
        let changed_at = body.header_changed_at.unwrap_or(parsed.header.changed_at);

        // A newer header (password changed elsewhere) must still wrap the key held here.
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

        let local_section_at = super::section::changed_at(&self.conn)?;

        // Merge settings, then prune expired history. Settings that don't open are skipped.
        let merged_prefs = body
            .files
            .iter()
            .find(|file| file.item == super::prefs::SNAPSHOT_ITEM && file.id == super::prefs::SNAPSHOT_FILE)
            .and_then(|file| self.open_prefs(&file.data))
            .and_then(|remote| {
                let mut prefs = self.prefs();
                let before = prefs.clone();
                prefs.merge(&remote);
                prefs.prune_generated(crate::now_ms());
                (prefs != before).then_some(prefs)
            })
            .map(|prefs| self.seal_prefs(&prefs))
            .transpose()?;

        // Check every remote row before touching anything.
        let mut incoming = Vec::with_capacity(body.items.len());
        for item in body.items {
            let overview = self.check_row(&item)?;
            incoming.push((item, overview));
        }
        // And every file this device doesn't hold yet.
        let held = self.held_files()?;
        let pending = self.pending_files()?;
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
        // Version 5 names the files it doesn't carry: they count as the other device's too.
        for file in &body.refs {
            remote_files.entry(file.item).or_default().insert(file.id);
        }
        // What an item's details list, for the items with files here: a file they still list stays
        // even if the snapshot lacks it. Unknown while the section is locked.
        let with_files: HashSet<ItemId> = self.items_with_files()?;
        let listed: HashMap<ItemId, HashSet<[u8; 16]>> = incoming
            .iter()
            .filter(|(item, _)| with_files.contains(&item.id))
            .filter_map(|(item, _)| Some((item.id, self.listed_files(item)?)))
            .collect();
        // Items whose files follow the remote: those it won, and those equal on both sides.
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
        // Files follow the remote for its items (v3+), and go with deleted items.
        if parsed.version >= 3 {
            for file in &new_files {
                // Also a file still to come from elsewhere, whichever copy of its item won.
                if follow_remote.contains(&file.item) || pending.get(&file.id) == Some(&file.item) {
                    tx.execute(
                        "INSERT OR IGNORE INTO files (id, item, data) VALUES (?1, ?2, ?3)",
                        params![&file.id[..], &file.item.as_bytes()[..], file.data],
                    )?;
                    tx.execute("DELETE FROM pending_files WHERE id = ?1", params![&file.id[..]])?;
                }
            }
            // Version 5: the files named but not carried wait for their blobs.
            for file in &body.refs {
                if follow_remote.contains(&file.item) && !held.contains(&file.id) {
                    tx.execute(
                        "INSERT OR IGNORE INTO pending_files (id, item, sha, size) VALUES (?1, ?2, ?3, ?4)",
                        params![&file.id[..], &file.item.as_bytes()[..], &file.sha[..], file.size as i64],
                    )?;
                }
            }
            // A file neither carried, named nor listed by the item was removed there.
            for id in &follow_remote {
                let keep: HashSet<[u8; 16]> = [remote_files.get(id), listed.get(id)].into_iter().flatten().flatten().copied().collect();
                let local: Vec<Vec<u8>> = {
                    let mut statement = tx.prepare("SELECT id FROM files WHERE item = ?1")?;
                    let rows = statement.query_map(params![&id.as_bytes()[..]], |row| row.get(0))?;
                    rows.collect::<std::result::Result<_, _>>()?
                };
                for file in local {
                    let kept = <[u8; 16]>::try_from(file.as_slice())
                        .is_ok_and(|file| keep.contains(&file));
                    if !kept {
                        tx.execute("DELETE FROM files WHERE id = ?1", params![file])?;
                    }
                }
                // A file still to come that the other device no longer lists isn't fetched.
                for (file, item) in &pending {
                    if item == id && !keep.contains(file) {
                        tx.execute("DELETE FROM pending_files WHERE id = ?1", params![&file[..]])?;
                    }
                }
            }
        }
        tx.execute("DELETE FROM files WHERE item NOT IN (SELECT id FROM items)", [])?;
        tx.execute("DELETE FROM pending_files WHERE item NOT IN (SELECT id FROM items)", [])?;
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
        // A newer section replaces ours. One removed elsewhere stays while a protected item is left
        // (edited here since, or the removal is forged), and comes back where such an item arrives:
        // without its header nobody could open that item again.
        let protected_left = super::section::has_protected_rows(&tx)?;
        let new_section = match body.section {
            Some((_, None)) if protected_left => None,
            Some((changed_at, section)) if section != self.section => {
                let orphaned = self.section.is_none() && protected_left;
                (changed_at > local_section_at || orphaned).then_some((changed_at, section))
            }
            _ => None,
        };
        if let Some((changed_at, section)) = &new_section {
            // Items here, or still to come from a third device, may be under the section it replaces.
            if let Some(old) = &self.section {
                super::section::retire(&tx, old)?;
            }
            super::section::write(&tx, section.as_ref(), *changed_at)?;
            report.section_changed = true;
        }
        if let Some(sealed) = &merged_prefs {
            super::prefs::store_sealed(&tx, sealed)?;
            report.prefs_changed = true;
        }
        tx.execute(
            "INSERT OR REPLACE INTO sync_peers (device, counter) VALUES (?1, ?2)",
            params![&parsed.info.device.0[..], counter as i64],
        )?;
        tx.commit()?;
        self.seal_state()?;

        if let Some(header) = new_header {
            self.header = header;
        }
        if let Some((_, section)) = new_section {
            // With another key, it locks until its password is given.
            let keeps_key = match (&section, &self.section_key) {
                (Some(section), Some(key)) => section.fits(self.header.vault_id, key),
                _ => false,
            };
            if !keeps_key {
                self.section_key = None;
            }
            self.section = section;
        }
        if report.changed_items() || report.section_changed {
            self.reload_entries()?;
        }
        Ok(report)
    }

    /// Items with a file here or still to come.
    fn items_with_files(&self) -> Result<HashSet<ItemId>> {
        let mut statement = self.conn.prepare("SELECT item FROM files UNION SELECT item FROM pending_files")?;
        let rows = statement.query_map([], |row| row.get::<_, Vec<u8>>(0))?;
        let mut out = HashSet::new();
        for row in rows {
            out.insert(ItemId::from_slice(&row?).ok_or(Error::Corrupt(t("bad item id")))?);
        }
        Ok(out)
    }

    /// The files a remote item's details list; `None` when they can't be read (locked section).
    fn listed_files(&self, item: &RemoteItem) -> Option<HashSet<[u8; 16]>> {
        let key = self.unwrap_item_key(item.id, &item.row.key, item.row.protected_overview.is_some()).ok()?;
        let plain = open(&key, &item.row.details, &content_context(&self.header, "details", item.id, item.revision)).ok()?;
        let details: crate::Details = from_secret_json(&plain).ok()?;
        Some(details.files.iter().filter_map(|file| super::files::parse_id(&file.id)).collect())
    }

    /// The files still to come from other devices: file id → item.
    fn pending_files(&self) -> Result<HashMap<[u8; 16], ItemId>> {
        let mut statement = self.conn.prepare("SELECT id, item FROM pending_files")?;
        let rows = statement.query_map([], |row| Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?)))?;
        let mut out = HashMap::new();
        for row in rows {
            let (id, item) = row?;
            let id = <[u8; 16]>::try_from(id.as_slice()).map_err(|_| Error::Corrupt(t("bad file id")))?;
            out.insert(id, ItemId::from_slice(&item).ok_or(Error::Corrupt(t("bad item id")))?);
        }
        Ok(out)
    }

    /// Every file a v5 snapshot names: held ones (blob ids cached) and pending ones.
    fn file_refs(&self) -> Result<Vec<FileRef>> {
        use sha2::{Digest, Sha256};
        let unknown: Vec<(Vec<u8>, Vec<u8>)> = {
            let mut statement = self.conn.prepare("SELECT id, data FROM files WHERE id NOT IN (SELECT id FROM file_blobs)")?;
            let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        for (id, data) in unknown {
            self.conn.execute(
                "INSERT OR REPLACE INTO file_blobs (id, sha) VALUES (?1, ?2)",
                params![id, &Sha256::digest(&data)[..]],
            )?;
        }
        self.conn.execute("DELETE FROM file_blobs WHERE id NOT IN (SELECT id FROM files)", [])?;
        let mut out = Vec::new();
        let mut read = |sql: &str, held: bool| -> Result<()> {
            let mut statement = self.conn.prepare(sql)?;
            let rows = statement.query_map([], |row| {
                Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?, row.get::<_, Vec<u8>>(2)?, row.get::<_, i64>(3)?))
            })?;
            for row in rows {
                let (id, item, sha, size) = row?;
                let bad = || Error::Corrupt(t("bad file id"));
                out.push(FileRef {
                    id: id.as_slice().try_into().map_err(|_| bad())?,
                    item: ItemId::from_slice(&item).ok_or(Error::Corrupt(t("bad item id")))?,
                    sha: sha.as_slice().try_into().map_err(|_| bad())?,
                    size: size.max(0) as u64,
                    held,
                });
            }
            Ok(())
        };
        read(
            "SELECT f.id, f.item, b.sha, length(f.data) FROM files f JOIN file_blobs b ON b.id = f.id \
             WHERE f.item IN (SELECT id FROM items)",
            true,
        )?;
        read(
            "SELECT id, item, sha, size FROM pending_files \
             WHERE item IN (SELECT id FROM items) AND id NOT IN (SELECT id FROM files)",
            false,
        )?;
        out.sort_by_key(|file| file.id);
        Ok(out)
    }

    /// Blobs this device's v5 snapshot names, held or pending ([`BlobRef::held`]).
    pub fn blob_refs(&self) -> Result<Vec<BlobRef>> {
        Ok(self.file_refs()?.iter().map(FileRef::blob_ref).collect())
    }

    /// The sealed bytes named `sha256`, if held here.
    /// Call [`UnlockedVault::blob_refs`] first: it computes the names.
    pub fn sealed_blob(&self, sha256: &str) -> Result<Option<Vec<u8>>> {
        let Some(sha) = parse_sha(sha256) else {
            return Ok(None);
        };
        let data: Option<Vec<u8>> = self
            .conn
            .query_row(
                "SELECT f.data FROM files f JOIN file_blobs b ON b.id = f.id WHERE b.sha = ?1 LIMIT 1",
                params![&sha[..]],
                |row| row.get(0),
            )
            .optional()?;
        // A cached name that no longer matches its bytes is not that blob.
        Ok(data.filter(|data| blob_sha256(data) == sha256))
    }

    /// Stores a fetched blob for the pending files naming it. Refuses bytes whose hash differs or
    /// that don't open as the claimed file. Returns whether any file wanted it.
    pub fn store_blob(&mut self, sha256: &str, sealed: &[u8]) -> Result<bool> {
        let mismatch = || Error::Sync(t("a synced file doesn’t match its name"));
        let sha = parse_sha(sha256).ok_or_else(mismatch)?;
        if sealed.len() > MAX_SEALED_FILE || blob_sha256(sealed) != sha256 {
            return Err(mismatch());
        }
        let wanting: Vec<(Vec<u8>, Vec<u8>)> = {
            let mut statement = self.conn.prepare("SELECT id, item FROM pending_files WHERE sha = ?1")?;
            let rows = statement.query_map(params![&sha[..]], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        let mut stored = false;
        for (id, item) in wanting {
            let (Ok(file), Some(item)) = (<[u8; 16]>::try_from(id.as_slice()), ItemId::from_slice(&item)) else {
                continue;
            };
            let row: Option<(Vec<u8>, bool)> = self
                .conn
                .query_row(
                    "SELECT item_key, protected_overview IS NOT NULL FROM items WHERE id = ?1",
                    params![&item.as_bytes()[..]],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let Some((key, protected)) = row else {
                self.conn.execute("DELETE FROM pending_files WHERE id = ?1", params![&file[..]])?;
                continue;
            };
            // Protected-section files are kept as they came; the vault-key-sealed snapshot vouches.
            if !protected {
                let damaged = || Error::Sync(t("the snapshot holds a damaged file"));
                let item_key = open_key(&self.vault_key, &key, &self.item_key_context(item)).map_err(|_| damaged())?;
                open(&item_key, sealed, &super::files::file_context(&self.header, item, &file)).map_err(|_| damaged())?;
            }
            let tx = self.conn.transaction()?;
            tx.execute(
                "INSERT OR IGNORE INTO files (id, item, data) VALUES (?1, ?2, ?3)",
                params![&file[..], &item.as_bytes()[..], sealed],
            )?;
            tx.execute("INSERT OR REPLACE INTO file_blobs (id, sha) VALUES (?1, ?2)", params![&file[..], &sha[..]])?;
            tx.execute("DELETE FROM pending_files WHERE id = ?1", params![&file[..]])?;
            tx.commit()?;
            stored = true;
        }
        if stored {
            self.seal_state()?;
        }
        Ok(stored)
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

    /// Refuses damaged or foreign files before storing. Protected-section files are kept as they came.
    fn check_file(&self, item: &RemoteItem, file: &RemoteFile) -> Result<()> {
        if item.row.protected_overview.is_some() {
            return Ok(());
        }
        let damaged = || Error::Sync(t("the snapshot holds a damaged file"));
        let item_key = open_key(&self.vault_key, &item.row.key, &self.item_key_context(item.id)).map_err(|_| damaged())?;
        open(&item_key, &file.data, &super::files::file_context(&self.header, item.id, &file.id)).map_err(|_| damaged())?;
        Ok(())
    }

    /// Refuses damaged or foreign rows before storing.
    fn check_row(&self, item: &RemoteItem) -> Result<Overview> {
        let damaged = || Error::Sync(t("the snapshot holds a damaged item"));
        if item.row.protected_overview.is_some() {
            // Protected section: the vault key opens the outer layers; inner ones are kept as they came.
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
    // From v4 the counter is inside the body, not the context. v5 parses differently, so its seal
    // names the version.
    if version >= 5 {
        context("sync-snapshot-v5", &[info.vault_id.as_bytes(), info.device.as_bytes(), header])
    } else if version >= 4 {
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

struct FileRef {
    id: [u8; 16],
    item: ItemId,
    sha: [u8; 32],
    size: u64,
    /// Held by the device that wrote it (only known for this device's own).
    held: bool,
}

impl FileRef {
    fn blob_ref(&self) -> BlobRef {
        BlobRef { sha256: hex(&self.sha), size: self.size, held: self.held }
    }
}

struct Body {
    /// v4+: counter and header-changed time, moved out of the cleartext envelope.
    counter: Option<u64>,
    header_changed_at: Option<i64>,
    items: Vec<RemoteItem>,
    /// v3+; from v5 only the vault's settings.
    files: Vec<RemoteFile>,
    /// Files named by their blobs: all of them from v5, those still downloading in v4.
    refs: Vec<FileRef>,
    tombstones: Vec<(ItemId, i64)>,
    /// When the sender's protected section last changed, and its header (v2+).
    section: Option<(i64, Option<super::section::SectionHeader>)>,
}

fn parse(snapshot: &[u8]) -> Result<Parsed<'_>> {
    let mut reader = Reader(snapshot);
    let version = snapshot_version(reader.take(8)?)?;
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
    let mut refs = Vec::new();
    if parsed.version >= 5 {
        refs = read_refs(&mut reader)?;
    } else if let Some(waiting) = files.iter().find(|file| file.item == super::prefs::SNAPSHOT_ITEM && file.id == WAITING_FILE) {
        let mut named = Reader(&waiting.data);
        refs = read_refs(&mut named)?;
        named.end()?;
    }
    let padding = reader.u32()?;
    if reader.take(padding)?.iter().any(|byte| *byte != 0) {
        return Err(Error::Sync(t("bad snapshot padding")));
    }
    reader.end()?;
    Ok(Body { counter, header_changed_at, items, files, refs, tombstones, section })
}

fn put_refs(out: &mut Vec<u8>, refs: &[FileRef]) {
    put_u32(out, refs.len());
    for file in refs {
        out.extend_from_slice(&file.id);
        out.extend_from_slice(file.item.as_bytes());
        out.extend_from_slice(&file.sha);
        out.extend_from_slice(&file.size.to_le_bytes());
    }
}

fn read_refs(reader: &mut Reader<'_>) -> Result<Vec<FileRef>> {
    let count = reader.u32()?;
    let mut refs = Vec::with_capacity(count.min(10_000));
    for _ in 0..count {
        refs.push(FileRef {
            id: reader.array()?,
            item: ItemId::from_bytes(reader.array()?),
            sha: reader.array()?,
            size: u64::from_le_bytes(reader.array()?),
            held: true,
        });
    }
    Ok(refs)
}

/// The next size bucket: steps of an eighth of the enclosing power of two (at least 4 KiB), so
/// padding costs at most a quarter and sizes fall into few classes.
fn padded_len(len: usize) -> usize {
    let step = (len.next_power_of_two() / 8).max(4096);
    len.div_ceil(step) * step
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn parse_sha(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)) {
        return None;
    }
    let mut out = [0u8; 32];
    for (at, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[at * 2..at * 2 + 2], 16).ok()?;
    }
    Some(out)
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
    fn a_section_header_taken_out_comes_back_and_never_spreads() {
        use crate::vault::{SectionPassword, SectionState};
        let (_dir, mut a, mut b, secret_key) = pair();
        let id = a.add(Overview::new(ItemKind::Server, "Prod"), &Details::default()).unwrap();
        a.create_section(&SectionPassword::fast(&password("iki"), &secret_key).unwrap()).unwrap();
        b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap();

        // Someone deletes A's header, with a time newer than any.
        a.conn.execute("DELETE FROM meta WHERE key = 'section'", []).unwrap();
        a.conn.execute("UPDATE meta SET value = ?1 WHERE key = 'section_changed_at'", params![&i64::MAX.to_le_bytes()[..]]).unwrap();
        a.section = None;
        a.section_key = None;
        a.reload_entries().unwrap();
        b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap();
        assert_eq!(b.section_state(), SectionState::Locked);
        assert!(b.section_params().is_some());

        a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap();
        let params = a.section_params().unwrap();
        a.unlock_section(&SectionPassword::derive(params, &password("iki"), &secret_key).unwrap()).unwrap();
        assert_eq!(a.entry(id).unwrap().overview.title, "Prod");
    }

    #[test]
    fn a_removed_section_returns_for_an_item_edited_meanwhile() {
        use crate::vault::{SectionPassword, SectionState};
        let (_dir, mut a, mut b, secret_key) = pair();
        let id = a.add(Overview::new(ItemKind::Server, "Prod"), &Details::default()).unwrap();
        a.create_section(&SectionPassword::fast(&password("iki"), &secret_key).unwrap()).unwrap();
        b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap();
        let params = b.section_params().unwrap();
        b.unlock_section(&SectionPassword::derive(params, &password("iki"), &secret_key).unwrap()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        a.remove_section().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        b.edit_overview(id, |overview| overview.title = "Later".into()).unwrap();

        // B's newer edit is still in the section, so neither device may drop the key to it.
        b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap();
        assert_eq!(b.section_state(), SectionState::Open);
        assert_eq!(b.entry(id).unwrap().overview.title, "Later");
        a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap();
        assert_eq!(a.section_state(), SectionState::Locked);
        let params = a.section_params().unwrap();
        a.unlock_section(&SectionPassword::derive(params, &password("iki"), &secret_key).unwrap()).unwrap();
        assert_eq!(a.entry(id).unwrap().overview.title, "Later");
    }

    #[test]
    fn an_item_of_a_section_made_again_elsewhere_can_be_brought_over() {
        use crate::vault::SectionPassword;
        let (_dir, mut a, mut b, secret_key) = pair();
        let prod = a.add(Overview::new(ItemKind::Server, "Prod"), &Details::default()).unwrap();
        a.create_section(&SectionPassword::fast(&password("iki"), &secret_key).unwrap()).unwrap();
        b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap();
        let open = |vault: &mut UnlockedVault, text: &str| {
            let derived = SectionPassword::derive(vault.section_params().unwrap(), &password(text), &secret_key).unwrap();
            vault.unlock_section(&derived).unwrap();
        };
        open(&mut b, "iki");
        let pause = || std::thread::sleep(std::time::Duration::from_millis(5));
        pause();
        a.remove_section().unwrap();
        let test = a.add(Overview::new(ItemKind::Server, "Test"), &Details::default()).unwrap();
        a.create_section(&SectionPassword::fast(&password("yeni"), &secret_key).unwrap()).unwrap();
        pause();
        b.edit_overview(prod, |overview| overview.title = "Later".into()).unwrap();

        // B's own edit is under the old section's key. The new section still opens, without it.
        for (to, from) in [(&mut b, a.export_snapshot().unwrap())] {
            to.merge_snapshot(&from).unwrap();
        }
        a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap();
        for vault in [&mut a, &mut b] {
            open(vault, "yeni");
            assert_eq!(vault.entry(test).unwrap().overview.title, "Test");
            assert!(vault.entry(prod).unwrap().locked);
            assert_eq!(vault.rescue_section_items(&password("wrong"), Some(&secret_key)).unwrap(), 0);
        }
        assert_eq!(b.rescue_section_items(&password("iki"), Some(&secret_key)).unwrap(), 1);
        assert_eq!(b.entry(prod).unwrap().overview.title, "Later");
        assert!(b.details(prod).is_ok() && !b.entry(prod).unwrap().locked);
        assert_eq!(a.rescue_section_items(&password("iki"), Some(&secret_key)).unwrap(), 1);
        assert_eq!(a.entry(prod).unwrap().overview.title, "Later");
        assert!(matches!(b.state_seal().unwrap(), crate::vault::StateSeal::Sealed(_)));
    }

    #[test]
    fn a_file_still_downloading_is_not_taken_for_removed() {
        let (_dir, mut a, mut b, _) = pair();
        let id = a.entries()[0].id;
        let file = a.attach(id, "scan.pdf", b"bytes").unwrap();
        b.merge_snapshot(&a.export_snapshot_v5().unwrap().0).unwrap();
        assert!(!b.has_file(id, &file.id));

        // B, without the bytes, writes version 4: A keeps its file, and B still waits for it.
        a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap();
        assert!(a.has_file(id, &file.id));
        let report = b.merge_snapshot(&a.export_snapshot_v5().unwrap().0).unwrap();
        assert_eq!(report.blobs.len(), 1);
        assert_eq!(b.blob_refs().unwrap().len(), 1);

        // So does an edit of B's that wins, and a snapshot that doesn't say what it waits for.
        std::thread::sleep(std::time::Duration::from_millis(5));
        b.edit_overview(id, |overview| overview.title = "Newer".into()).unwrap();
        a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap();
        assert_eq!(a.entry(id).unwrap().overview.title, "Newer");
        assert!(a.has_file(id, &file.id));
        b.conn.execute("DELETE FROM pending_files", []).unwrap();
        a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap();
        assert!(a.has_file(id, &file.id));
    }

    #[test]
    fn version_5_names_files_and_their_blobs_follow() {
        let (dir, mut a, mut b, secret_key) = pair();
        let id = a.entries()[0].id;
        let bytes = vec![0x5a; 200_000];
        let file = a.attach(id, "scan.pdf", &bytes).unwrap();
        let (snapshot, refs) = a.export_snapshot_v5().unwrap();
        assert_eq!(&snapshot[..8], b"KCSNAP05");
        assert_eq!(snapshot_version(&snapshot).unwrap(), 5);
        // Named, not carried: the snapshot stays small.
        assert!(snapshot.len() < 20_000, "{}", snapshot.len());
        assert_eq!(refs.len(), 1);
        assert!(refs[0].held && refs[0].size > bytes.len() as u64);
        let blob = a.sealed_blob(&refs[0].sha256).unwrap().unwrap();
        assert_eq!(blob_sha256(&blob), refs[0].sha256);
        assert_eq!(a.blob_refs().unwrap(), refs);

        // B lists the file but waits for its bytes, and names it in its own snapshot meanwhile.
        let report = b.merge_snapshot(&snapshot).unwrap();
        assert_eq!(report.blobs, vec![refs[0].sha256.clone()]);
        assert_eq!(b.details(id).unwrap().files, vec![file.clone()]);
        assert!(!b.has_file(id, &file.id));
        let waiting = b.blob_refs().unwrap();
        assert_eq!(waiting.len(), 1);
        assert!(!waiting[0].held && waiting[0].sha256 == refs[0].sha256);
        assert!(b.sealed_blob(&refs[0].sha256).unwrap().is_none());
        let (from_b, _) = b.export_snapshot_v5().unwrap();
        let mut c = Vault::join(&dir.path().join("c.kcvault"), &from_b, &password("pw"), &secret_key).unwrap();
        assert!(!c.has_file(id, &file.id));

        // Damaged or foreign bytes are refused; the right ones are kept.
        let mut damaged = blob.clone();
        damaged[100] ^= 1;
        assert!(matches!(b.store_blob(&refs[0].sha256, &damaged), Err(Error::Sync(_))));
        assert!(matches!(b.store_blob(&blob_sha256(&damaged), &damaged), Ok(false)));
        assert!(!b.has_file(id, &file.id));
        assert!(b.store_blob(&refs[0].sha256, &blob).unwrap());
        assert_eq!(b.file(id, &file.id).unwrap().expose(), &bytes[..]);
        assert!(b.blob_refs().unwrap()[0].held);
        assert!(!b.store_blob(&refs[0].sha256, &blob).unwrap());

        // A file still to come arrives inline with an older device's snapshot too.
        c.merge_snapshot(&a.export_snapshot().unwrap()).unwrap();
        assert_eq!(c.file(id, &file.id).unwrap().expose(), &bytes[..]);

        // Removed on A: B drops it, and C forgets one it was still waiting for.
        let mut d = Vault::join(&dir.path().join("d.kcvault"), &from_b, &password("pw"), &secret_key).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        a.detach(id, &file.id).unwrap();
        let (gone, refs) = a.export_snapshot_v5().unwrap();
        assert!(refs.is_empty());
        b.merge_snapshot(&gone).unwrap();
        assert!(!b.has_file(id, &file.id) && b.blob_refs().unwrap().is_empty());
        assert_eq!(d.blob_refs().unwrap().len(), 1);
        d.merge_snapshot(&gone).unwrap();
        assert!(d.blob_refs().unwrap().is_empty());
    }

    #[test]
    fn a_waiting_file_goes_with_its_item() {
        let (_dir, mut a, mut b, _) = pair();
        let id = a.entries()[0].id;
        let file = a.attach(id, "a.bin", b"abc").unwrap();
        b.merge_snapshot(&a.export_snapshot_v5().unwrap().0).unwrap();
        assert_eq!(b.blob_refs().unwrap().len(), 1);
        b.detach(id, &file.id).unwrap();
        assert!(b.blob_refs().unwrap().is_empty());
        let other = a.attach(id, "b.bin", b"def").unwrap();
        b.merge_snapshot(&a.export_snapshot_v5().unwrap().0).unwrap();
        assert!(b.blob_refs().unwrap().iter().any(|blob| !blob.held));
        b.delete(id).unwrap();
        assert!(b.blob_refs().unwrap().is_empty());
        let _ = other;
    }

    #[test]
    fn says_which_version_its_writer_reads() {
        let (_dir, mut a, mut b, _) = pair();
        assert_eq!(b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap().reads, 5);
        assert_eq!(b.merge_snapshot(&a.export_snapshot_v5().unwrap().0).unwrap().reads, 5);
        let older = a.export_snapshot_as_older_build().unwrap();
        assert_eq!(snapshot_version(&older).unwrap(), 4);
        assert_eq!(b.merge_snapshot(&older).unwrap().reads, 4);
        // Merged again (unchanged), it still says so.
        assert_eq!(b.merge_snapshot(&older).unwrap().reads, 4);
    }

    #[test]
    fn version_5_still_refuses_replays_and_tampering() {
        let (_dir, mut a, mut b, _) = pair();
        let old = a.export_snapshot_v5().unwrap().0;
        let new = a.export_snapshot_v5().unwrap().0;
        b.merge_snapshot(&new).unwrap();
        assert!(b.merge_snapshot(&new).unwrap().unchanged);
        assert!(matches!(b.merge_snapshot(&old), Err(Error::Sync(_))));
        // An older (version 4) copy with a lower counter is a replay too.
        let mut a4 = a.export_snapshot().unwrap();
        let newer = a.export_snapshot_v5().unwrap().0;
        b.merge_snapshot(&newer).unwrap();
        assert!(matches!(b.merge_snapshot(&a4), Err(Error::Sync(_))));
        // The magic can't be swapped: a version-5 body doesn't open as version 4.
        let mut relabeled = a.export_snapshot_v5().unwrap().0;
        relabeled[..8].copy_from_slice(b"KCSNAP04");
        assert!(matches!(b.merge_snapshot(&relabeled), Err(Error::Sync(_))));
        a4[..8].copy_from_slice(b"KCSNAP05");
        assert!(matches!(b.merge_snapshot(&a4), Err(Error::Sync(_))));
        assert!(matches!(a.export_snapshot_as(3), Err(Error::Sync(_))));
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
        // Magic says version 4, and the envelope carries no u64 counter after the ids.
        assert_eq!(&snap[..8], b"KCSNAP04");
        // The bytes after the device id must not read as a small counter: in v4 they are sealed.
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
