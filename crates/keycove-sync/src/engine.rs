// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sync rounds, shared by every platform and provider. Blocking: run off the UI thread.
//! Version-5 snapshots reference blobs; a device writes v5 only once every peer's latest is v5,
//! else v4 with files inline ([`SyncState::snapshot_version`]).

use crate::label::Label;
use crate::look::{self, Decision, Look, MAX_PICTURE, sha256_hex};
use crate::names::{self, SNAPSHOT};
use crate::progress::{Direction, IdleOnDrop, SyncProgress};
use crate::state::{Peer, SyncState};
use crate::{Error, RemoteFile, Result, Store};
use keycove_core::vault::shared;
use keycove_core::vault::sync::{BlobRef, DeviceId, INLINE_VERSION, LATEST_VERSION, MergeReport};
use keycove_core::{UnlockedVault, VaultId};
use std::collections::{BTreeMap, BTreeSet};
use zeroize::Zeroizing;

/// GC interval and minimum age of an unreferenced blob: another device may have just sent it,
/// with its snapshot still to come.
const GC_EVERY_MS: i64 = 24 * 60 * 60 * 1000;
const BLOB_GRACE_MS: i64 = 24 * 60 * 60 * 1000;

pub trait LocalVault {
    fn vault_id(&mut self) -> Result<VaultId>;
    fn device_id(&mut self) -> Result<DeviceId>;
    /// Changes whenever a snapshot would carry something new.
    fn fingerprint(&mut self) -> Result<[u8; 32]>;
    /// Every file inline; readable by every build.
    fn export_snapshot(&mut self) -> Result<Vec<u8>>;
    /// Snapshot plus the blobs it names (`UnlockedVault::export_snapshot_v5`).
    fn export_snapshot_v5(&mut self) -> Result<(Vec<u8>, Vec<BlobRef>)>;
    fn merge_snapshot(&mut self, snapshot: &[u8]) -> Result<MergeReport>;
    /// Blobs this device's v5 snapshot names, held or still to come.
    fn blob_refs(&mut self) -> Result<Vec<BlobRef>>;
    /// `None` when no local file has it.
    fn sealed_blob(&mut self, sha256: &str) -> Result<Option<Vec<u8>>>;
    /// Stores a fetched blob; refuses bytes that don't match the hash. Returns whether a file
    /// wanted it.
    fn store_blob(&mut self, sha256: &str, sealed: &[u8]) -> Result<bool>;
    /// Seals non-item shared data (`shared::LOOK`, `shared::PICTURE`).
    fn seal_shared(&mut self, label: &str, plain: &[u8]) -> Result<Vec<u8>>;
    fn open_shared(&mut self, label: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>>;
    /// Imports never-save sites an older device still sends with the look. Returns whether it
    /// changed. Default: no-op.
    fn import_never_save(&mut self, sites: &[String]) -> Result<bool> {
        let _ = sites;
        Ok(false)
    }
}

impl LocalVault for UnlockedVault {
    fn vault_id(&mut self) -> Result<VaultId> {
        Ok(self.header().vault_id)
    }

    fn device_id(&mut self) -> Result<DeviceId> {
        Ok(UnlockedVault::device_id(self)?)
    }

    fn fingerprint(&mut self) -> Result<[u8; 32]> {
        Ok(self.sync_fingerprint())
    }

    fn export_snapshot(&mut self) -> Result<Vec<u8>> {
        Ok(UnlockedVault::export_snapshot(self)?)
    }

    fn export_snapshot_v5(&mut self) -> Result<(Vec<u8>, Vec<BlobRef>)> {
        Ok(UnlockedVault::export_snapshot_v5(self)?)
    }

    fn merge_snapshot(&mut self, snapshot: &[u8]) -> Result<MergeReport> {
        Ok(UnlockedVault::merge_snapshot(self, snapshot)?)
    }

    fn blob_refs(&mut self) -> Result<Vec<BlobRef>> {
        Ok(UnlockedVault::blob_refs(self)?)
    }

    fn sealed_blob(&mut self, sha256: &str) -> Result<Option<Vec<u8>>> {
        Ok(UnlockedVault::sealed_blob(self, sha256)?)
    }

    fn store_blob(&mut self, sha256: &str, sealed: &[u8]) -> Result<bool> {
        Ok(UnlockedVault::store_blob(self, sha256, sealed)?)
    }

    fn seal_shared(&mut self, label: &str, plain: &[u8]) -> Result<Vec<u8>> {
        Ok(UnlockedVault::seal_shared(self, label, plain)?)
    }

    fn open_shared(&mut self, label: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        Ok(Zeroizing::new(UnlockedVault::open_shared(self, label, sealed)?.expose().to_vec()))
    }

    fn import_never_save(&mut self, sites: &[String]) -> Result<bool> {
        Ok(UnlockedVault::import_never_save(self, sites)?)
    }
}

pub trait LocalLook {
    /// `None` when look sync is off here. `picture_sha256` is not needed.
    fn current(&mut self) -> Option<Look>;
    fn picture(&mut self, name: &str) -> Option<Vec<u8>>;
    /// Stores a picture from another device; false on failure.
    fn save_picture(&mut self, name: &str, bytes: &[u8]) -> bool;
    /// Takes the vault's look. Without its picture (`picture_ready` false) a custom background
    /// stays as is here.
    fn adopt(&mut self, look: &Look, picture_ready: bool);
    /// Marks the local look changed at `at` (Unix ms), for a look chosen before sync.
    fn mark_changed(&mut self, at: i64);
    /// Profile name and colour (0xRRGGBB) for the vault label (`crate::label`; masked before
    /// upload). Default `None` writes no label.
    fn profile_label(&mut self) -> Option<(String, Option<u32>)> {
        None
    }
}

#[derive(Debug, Default)]
pub struct Round {
    /// Other vaults in the same account, newest first. When non-empty the round stopped before
    /// merging: the user picks which vault the account keeps.
    pub others: Vec<OtherVault>,
    /// Items merged from other devices.
    pub changed: bool,
    pub password_changed: bool,
    /// Merged vault settings: never-save list, generator history and templates.
    pub prefs_changed: bool,
    /// A copy that couldn't be merged; the round went on without it.
    pub problem: Option<Error>,
    /// Other devices with a copy.
    pub devices: usize,
}

/// Another vault in the account. All fields are readable without its credentials.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtherVault {
    pub vault: VaultId,
    pub devices: usize,
    /// Newest copy's upload time (UTC RFC 3339).
    pub modified: String,
    /// Newest encrypted snapshot size in bytes.
    pub size: u64,
    /// From the snapshot header, which carries it in clear so a joining device knows what to ask.
    pub needs_secret_key: bool,
}

/// One round trip. `state` keeps progress even when it fails halfway. `progress` tracks
/// attachment transfers for polling.
pub fn round(
    store: &mut dyn Store,
    vault: &mut dyn LocalVault,
    look: &mut dyn LocalLook,
    state: &mut SyncState,
    progress: &SyncProgress,
) -> Result<Round> {
    let _idle = IdleOnDrop(progress);
    let vault_id = vault.vault_id()?;
    let own = names::snapshot(vault_id, vault.device_id()?);
    state.bind(store.provider(), vault_id);
    // Old copies of this vault under its previous keys go first, so they never count as another vault.
    for retired in state.retired.clone() {
        if let Some(old) = names::parse_vault_id(&retired).filter(|old| *old != vault_id) {
            remove_vault(store, old)?;
        }
        state.retired.remove(&retired);
    }
    // The whole account, so another vault in it shows up.
    let everything = store.list(names::ALL)?;
    let mut others = other_vaults(&everything, vault_id);
    // Vaults kept alongside on purpose (other profiles) are no conflict.
    others.retain(|other| !state.is_alongside(other.vault));
    if !others.is_empty() {
        // Read each vault's type from its newest snapshot header so the conflict screen asks for a
        // Secret Key only when needed.
        for other in &mut others {
            let newest = everything
                .iter()
                .filter(|file| file.name.ends_with(SNAPSHOT) && names::vault_of(&file.name) == Some(other.vault))
                .max_by(|a, b| a.modified.cmp(&b.modified));
            if let Some(file) = newest
                && let Ok(bytes) = store.download(&file.id)
            {
                // Some providers (iCloud) report no size on `list`.
                other.size = bytes.len() as u64;
                if let Ok(needs) = keycove_core::vault::sync::snapshot_needs_secret_key(&bytes) {
                    other.needs_secret_key = needs;
                }
            }
        }
        // Nothing merges or uploads until the user chooses.
        state.checked = false;
        return Ok(Round { others, ..Round::default() });
    }
    state.checked = true;
    let prefix = names::prefix(vault_id);
    let files: Vec<RemoteFile> = everything.into_iter().filter(|file| file.name.starts_with(&prefix)).collect();
    let blobs: BTreeMap<String, RemoteFile> = files
        .iter()
        .filter_map(|file| names::blob_of(&file.name, vault_id).map(|sha| (sha.to_owned(), file.clone())))
        .collect();
    state.blobs_up = blobs.keys().cloned().collect();

    // Theirs first, so ours carries the merge.
    let mut round = Round::default();
    let theirs: Vec<&RemoteFile> = files.iter().filter(|file| file.name.ends_with(SNAPSHOT) && file.name != own).collect();
    // A device whose snapshot left the account no longer counts.
    state.peers.retain(|id, _| theirs.iter().any(|file| file.id == *id));
    for file in theirs {
        round.devices += 1;
        // Seen before, version and blobs known: nothing new.
        let known = state.peers.get(&file.id).is_some_and(|peer| peer.modified == file.modified);
        if known && state.seen.get(&file.id) == Some(&file.modified) {
            continue;
        }
        let bytes = store.download(&file.id)?;
        // No snapshot at all (anyone with the storage can put a file there): it isn't a device whose
        // version counts.
        let Ok(version) = keycove_core::vault::sync::snapshot_version(&bytes) else {
            round.devices -= 1;
            round.problem = Some(Error::Inconsistent(store.provider()));
            continue;
        };
        let mut peer = Peer { modified: file.modified.clone(), version, reads: version, blobs: None };
        match vault.merge_snapshot(&bytes) {
            Ok(report) => {
                round.changed |= report.changed_items() || report.section_changed;
                round.password_changed |= report.header_changed;
                round.prefs_changed |= report.prefs_changed;
                state.seen.insert(file.id.clone(), file.modified.clone());
                peer.blobs = Some(report.blobs.into_iter().collect());
                // A v4 snapshot from a build that can read v5 says so.
                peer.reads = peer.reads.max(report.reads);
            }
            Err(Error::Locked) => return Err(Error::Locked),
            // One bad file must not stop the rest from syncing.
            Err(error) => round.problem = Some(error),
        }
        state.peers.insert(file.id.clone(), peer);
    }
    state.peer_min_version = state.peers.values().map(|peer| peer.reads.max(peer.version)).min();

    // Fetch blobs merged snapshots name. One missing or failing stays pending for the next round.
    let mut fetched = false;
    let mut seen = BTreeSet::new();
    let wanted: Vec<(String, &RemoteFile, u64)> = vault
        .blob_refs()?
        .into_iter()
        .filter(|blob| !blob.held && seen.insert(blob.sha256.clone()))
        .filter_map(|blob| {
            let file = blobs.get(&blob.sha256)?;
            // Listed size, or the snapshot's where the provider lists none.
            let size = if file.size > 0 { file.size } else { blob.size };
            Some((blob.sha256, file, size))
        })
        .collect();
    progress.start(Direction::Downloading, wanted.len(), wanted.iter().map(|(.., size)| size).sum());
    for (sha256, file, size) in wanted {
        let downloaded = store.download_with(&file.id, &mut |bytes| progress.file_bytes(bytes));
        progress.file_done(size);
        let bytes = match downloaded {
            Ok(bytes) => bytes,
            Err(error @ (Error::SignedOut(_) | Error::OtherAccount(_))) => return Err(error),
            Err(_) => continue,
        };
        match vault.store_blob(&sha256, &bytes) {
            Ok(stored) => fetched |= stored,
            Err(Error::Locked) => return Err(Error::Locked),
            // Hash mismatch: refused, the file keeps waiting.
            Err(error) => round.problem = Some(error),
        }
    }
    progress.reset();
    round.changed |= fetched;

    let version = state.snapshot_version();
    let fingerprint = vault.fingerprint()?;
    let mut existing = files.iter().find(|file| file.name == own).map(|file| file.id.clone());
    // A v4 snapshot carries the newly arrived files to devices that can't fetch blobs.
    let refresh = fetched && version < LATEST_VERSION;
    if existing.is_none() || !state.is_uploaded(&fingerprint) || !state.uploaded_as(version) || refresh {
        existing = Some(upload_snapshot(store, vault, state, vault_id, &own, existing.as_deref(), &fingerprint, version, progress)?);
    } else if version >= LATEST_VERSION {
        // Our remote snapshot names blobs the account lacks (cut-short upload or manual delete):
        // resend them.
        let refs = vault.blob_refs()?;
        send_blobs(store, vault, state, vault_id, &refs, progress)?;
    }

    if let Some(local) = look.current() {
        share_look(store, vault, look, state, vault_id, &files, local)?;
        // Never-save sites imported from an older device's look go out now, not a round later.
        let fingerprint = vault.fingerprint()?;
        if !state.is_uploaded(&fingerprint) {
            upload_snapshot(store, vault, state, vault_id, &own, existing.as_deref(), &fingerprint, version, progress)?;
        }
    }
    // Best effort: a failed label upload doesn't fail the round; the next one retries.
    let _ = share_label(store, look, state, vault_id, &files);
    let now = keycove_core::now_ms();
    state.last_sync = Some(now);
    if round.problem.is_none() {
        collect_garbage(store, vault, state, &blobs, now);
    }
    Ok(round)
}

/// Uploads this device's snapshot; for v5 the missing blobs go first. Returns the file id.
#[allow(clippy::too_many_arguments)]
fn upload_snapshot(
    store: &mut dyn Store,
    vault: &mut dyn LocalVault,
    state: &mut SyncState,
    vault_id: VaultId,
    name: &str,
    existing: Option<&str>,
    fingerprint: &[u8; 32],
    version: u8,
    progress: &SyncProgress,
) -> Result<String> {
    let (snapshot, named) = if version >= LATEST_VERSION {
        let (snapshot, refs) = vault.export_snapshot_v5()?;
        send_blobs(store, vault, state, vault_id, &refs, progress)?;
        (snapshot, refs.into_iter().map(|blob| blob.sha256).collect())
    } else {
        (vault.export_snapshot()?, BTreeSet::new())
    };
    let file = store.upload(name, existing, &snapshot)?;
    state.mark_uploaded_as(fingerprint, version.max(INLINE_VERSION), named);
    Ok(file.id)
}

/// Uploads blobs in `refs` the account lacks. A blob already present is never re-uploaded.
fn send_blobs(
    store: &mut dyn Store,
    vault: &mut dyn LocalVault,
    state: &mut SyncState,
    vault_id: VaultId,
    refs: &[BlobRef],
    progress: &SyncProgress,
) -> Result<()> {
    let mut seen = BTreeSet::new();
    let missing: Vec<&BlobRef> = refs
        .iter()
        .filter(|blob| blob.held && !state.blobs_up.contains(&blob.sha256) && seen.insert(blob.sha256.as_str()))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    progress.start(Direction::Uploading, missing.len(), missing.iter().map(|blob| blob.size).sum());
    for blob in missing {
        // File removed meanwhile: nothing to send, and the next snapshot won't name it.
        let Some(bytes) = vault.sealed_blob(&blob.sha256)? else {
            progress.file_done(blob.size);
            continue;
        };
        store.upload_with(&names::blob(vault_id, &blob.sha256), None, &bytes, &mut |sent| progress.file_bytes(sent))?;
        progress.file_done(blob.size);
        state.blobs_up.insert(blob.sha256.clone());
    }
    progress.reset();
    Ok(())
}

/// Deletes unreferenced blobs, at most daily and only when every latest snapshot (ours too) is v5,
/// so every reference is known. Blobs younger than a day stay: their snapshot may be on the way.
/// Best effort.
fn collect_garbage(
    store: &mut dyn Store,
    vault: &mut dyn LocalVault,
    state: &mut SyncState,
    blobs: &BTreeMap<String, RemoteFile>,
    now: i64,
) {
    if state.last_gc.is_some_and(|at| now - at < GC_EVERY_MS) || !state.uploaded_as(LATEST_VERSION) {
        return;
    }
    if state.peers.values().any(|peer| peer.version < LATEST_VERSION || peer.blobs.is_none()) {
        return;
    }
    let Ok(own) = vault.blob_refs() else {
        return;
    };
    let mut named: BTreeSet<&str> = own.iter().map(|blob| blob.sha256.as_str()).collect();
    named.extend(state.uploaded_blobs.iter().map(String::as_str));
    for peer in state.peers.values() {
        named.extend(peer.blobs.iter().flatten().map(String::as_str));
    }
    let mut deleted = Vec::new();
    for (sha, file) in blobs {
        if named.contains(sha.as_str()) {
            continue;
        }
        let old = crate::timing::unix_ms(&file.modified).is_some_and(|at| now - at >= BLOB_GRACE_MS);
        if old && store.delete(&file.id).is_ok() {
            deleted.push(sha.clone());
        }
    }
    for sha in deleted {
        state.blobs_up.remove(&sha);
    }
    state.last_gc = Some(now);
}

fn share_look(
    store: &mut dyn Store,
    vault: &mut dyn LocalVault,
    look: &mut dyn LocalLook,
    state: &mut SyncState,
    vault_id: VaultId,
    files: &[RemoteFile],
    mut local: Look,
) -> Result<()> {
    let (look_name, picture_name) = (names::look(vault_id), names::picture(vault_id));
    let look_file = files.iter().find(|file| file.name == look_name);
    let picture_file = files.iter().find(|file| file.name == picture_name);
    match look_file {
        Some(file) if state.look_seen.as_ref() != Some(&file.modified) => {
            let sealed = store.download(&file.id)?;
            // Mark seen whatever it holds, so an unreadable file is replaced, not refetched forever.
            state.look_remote = match vault.open_shared(shared::LOOK, &sealed) {
                Ok(plain) => Look::parse(&plain),
                Err(Error::Locked) => return Err(Error::Locked),
                Err(_) => None,
            };
            state.look_seen = Some(file.modified.clone());
        }
        // Unchanged since the last round.
        Some(_) => {}
        None => {
            state.look_remote = None;
            state.look_seen = None;
        }
    }
    // Never-save sites from an older device's look (or this device's old look) move into the
    // vault once; the look no longer carries them.
    for sites in [state.look_remote.as_ref().and_then(|remote| remote.never_save.as_ref()), local.never_save.as_ref()].into_iter().flatten() {
        if let Err(Error::Locked) = vault.import_never_save(sites) {
            return Err(Error::Locked);
        }
    }
    let remote = state.look_remote.clone().map(|remote| Look { never_save: None, ..remote });
    local.never_save = None;
    let decision = match &remote {
        // Joining adopts the look the other devices share. After that the newest change wins.
        Some(_) if !state.look_joined => Decision::Adopt,
        _ => look::decide(&local, remote.as_ref()),
    };
    match (decision, remote) {
        (Decision::Adopt, Some(remote)) => {
            let ready = match remote.custom_picture() {
                Some(name) => picture_ready(store, vault, look, &remote, name, picture_file)?,
                None => true,
            };
            // Changed here meanwhile: the next round decides again.
            if look.current().is_some_and(|now| now.changed_at == local.changed_at) {
                look.adopt(&remote, ready);
                state.look_joined = true;
            }
        }
        (Decision::Upload, remote) => {
            if local.changed_at == 0 && !local.is_default() {
                // A look chosen before sync existed counts as changed now.
                local.changed_at = keycove_core::now_ms();
                look.mark_changed(local.changed_at);
            }
            local.picture_sha256 = None;
            let mut sealed_picture = None;
            if let Some(name) = local.custom_picture().map(str::to_owned)
                && let Some(bytes) = look.picture(&name)
            {
                let sha = sha256_hex(&bytes);
                let remote_sha = remote.as_ref().and_then(|remote| remote.picture_sha256.as_deref());
                if picture_file.is_none() || remote_sha != Some(sha.as_str()) {
                    sealed_picture = Some(vault.seal_shared(shared::PICTURE, &bytes)?);
                }
                local.picture_sha256 = Some(sha);
            }
            // Picture first, then the look that names it.
            if let Some(sealed) = sealed_picture {
                store.upload(&picture_name, picture_file.map(|file| file.id.as_str()), &sealed)?;
            }
            let sealed = vault.seal_shared(shared::LOOK, &local.to_json())?;
            let file = store.upload(&look_name, look_file.map(|file| file.id.as_str()), &sealed)?;
            state.look_seen = Some(file.modified);
            state.look_remote = Some(local);
            state.look_joined = true;
        }
        _ => state.look_joined = true,
    }
    Ok(())
}

/// Uploads the profile label when renamed or recoloured here since our last write, or when the
/// account has none. Otherwise another device's label stays (last writer wins).
fn share_label(store: &mut dyn Store, look: &mut dyn LocalLook, state: &mut SyncState, vault_id: VaultId, files: &[RemoteFile]) -> Result<()> {
    let Some(local) = look.profile_label().and_then(|(name, color)| Label::of(&name, color)) else {
        return Ok(());
    };
    let name = names::label(vault_id);
    let file = files.iter().find(|file| file.name == name);
    match (file, &state.label) {
        (Some(_), Some(known)) if known.same(&local) => return Ok(()),
        (Some(_), None) => {
            state.label = Some(local);
            return Ok(());
        }
        _ => {}
    }
    let label = Label { changed_at: keycove_core::now_ms(), ..local };
    store.upload(&name, file.map(|file| file.id.as_str()), &label.to_json())?;
    state.label = Some(label);
    Ok(())
}

/// Whether the picture `remote` names is here with the right bytes; fetches it if needed.
fn picture_ready(
    store: &mut dyn Store,
    vault: &mut dyn LocalVault,
    look: &mut dyn LocalLook,
    remote: &Look,
    name: &str,
    file: Option<&RemoteFile>,
) -> Result<bool> {
    let have = look.picture(name).map(|bytes| sha256_hex(&bytes));
    Ok(match (have, remote.picture_sha256.as_deref(), file) {
        (Some(have), Some(expected), _) if have == expected => true,
        // No hash to check against: the local picture of that name will do.
        (Some(_), None, _) => true,
        (_, Some(expected), Some(file)) => {
            let sealed = store.download(&file.id)?;
            match vault.open_shared(shared::PICTURE, &sealed) {
                Ok(bytes) => {
                    bytes.len() as u64 <= MAX_PICTURE && sha256_hex(&bytes) == expected && look.save_picture(name, &bytes)
                }
                Err(Error::Locked) => return Err(Error::Locked),
                Err(_) => false,
            }
        }
        _ => false,
    })
}

/// Vaults other than `vault` in `files`, newest first.
fn other_vaults(files: &[RemoteFile], vault: VaultId) -> Vec<OtherVault> {
    let mut found: Vec<OtherVault> = Vec::new();
    for file in files {
        let Some(id) = names::vault_of(&file.name).filter(|id| *id != vault) else {
            continue;
        };
        match found.iter_mut().find(|other| other.vault == id) {
            Some(other) => {
                other.devices += 1;
                if file.modified > other.modified {
                    other.modified = file.modified.clone();
                    other.size = file.size;
                }
            }
            None => found.push(OtherVault {
                vault: id,
                devices: 1,
                modified: file.modified.clone(),
                size: file.size,
                // Filled from the snapshot in `round`; assume two-secret until then.
                needs_secret_key: true,
            }),
        }
    }
    found.sort_by(|a, b| b.modified.cmp(&a.modified));
    found
}

/// Snapshot to upload while locking, with blobs the account may lack.
pub struct Prepared {
    vault: VaultId,
    name: String,
    snapshot: Vec<u8>,
    fingerprint: [u8; 32],
    version: u8,
    /// Every blob the snapshot names (v5).
    named: BTreeSet<String>,
    /// Held here and missing from the account at the last listing: SHA-256 and bytes.
    blobs: Vec<(String, Vec<u8>)>,
}

/// Snapshot to upload before locking, only if a round checked the account this run and something
/// changed since. Needs the vault, not the network. Falls back to v4 if blobs can't be read.
pub fn prepare_flush(vault: &mut dyn LocalVault, state: &SyncState) -> Result<Option<Prepared>> {
    if !state.checked {
        return Ok(None);
    }
    let fingerprint = vault.fingerprint()?;
    let version = state.snapshot_version();
    if state.is_uploaded(&fingerprint) && state.uploaded_as(version) {
        return Ok(None);
    }
    let vault_id = vault.vault_id()?;
    let name = names::snapshot(vault_id, vault.device_id()?);
    if version >= LATEST_VERSION {
        let blobs = vault.export_snapshot_v5().and_then(|(snapshot, refs)| {
            let mut blobs = Vec::new();
            for blob in refs.iter().filter(|blob| blob.held && !state.blobs_up.contains(&blob.sha256)) {
                if let Some(bytes) = vault.sealed_blob(&blob.sha256)? {
                    blobs.push((blob.sha256.clone(), bytes));
                }
            }
            Ok((snapshot, refs, blobs))
        });
        match blobs {
            Ok((snapshot, refs, blobs)) => {
                let named = refs.into_iter().map(|blob| blob.sha256).collect();
                return Ok(Some(Prepared { vault: vault_id, name, snapshot, fingerprint, version, named, blobs }));
            }
            Err(Error::Locked) => return Err(Error::Locked),
            Err(_) => {}
        }
    }
    let snapshot = vault.export_snapshot()?;
    Ok(Some(Prepared {
        vault: vault_id,
        name,
        snapshot,
        fingerprint,
        version: INLINE_VERSION,
        named: BTreeSet::new(),
        blobs: Vec::new(),
    }))
}

impl Prepared {
    /// Uploads missing blobs then the snapshot; works while locked. Sends nothing when another vault
    /// showed up since the last round: this one may have been retired on another device.
    pub fn send(self, store: &mut dyn Store, state: &mut SyncState, progress: &SyncProgress) -> Result<()> {
        let _idle = IdleOnDrop(progress);
        let everything = store.list(names::ALL)?;
        if other_vaults(&everything, self.vault).iter().any(|other| !state.is_alongside(other.vault)) {
            state.checked = false;
            return Ok(());
        }
        let prefix = names::prefix(self.vault);
        let listed: Vec<RemoteFile> = everything.into_iter().filter(|file| file.name.starts_with(&prefix)).collect();
        let blobs: Vec<(&String, String, &[u8])> =
            self.blobs.iter().map(|(sha, bytes)| (sha, names::blob(self.vault, sha), bytes.as_slice())).collect();
        let missing = |name: &str| !listed.iter().any(|file| file.name == name);
        let (count, size) = blobs
            .iter()
            .filter(|(_, name, _)| missing(name))
            .fold((0, 0), |(count, size), (.., bytes)| (count + 1, size + bytes.len() as u64));
        progress.start(Direction::Uploading, count, size);
        for (sha, name, bytes) in &blobs {
            if missing(name) {
                store.upload_with(name, None, bytes, &mut |sent| progress.file_bytes(sent))?;
                progress.file_done(bytes.len() as u64);
            }
            state.blobs_up.insert((*sha).clone());
        }
        progress.reset();
        let existing = listed.iter().find(|file| file.name == self.name);
        store.upload(&self.name, existing.map(|file| file.id.as_str()), &self.snapshot)?;
        state.mark_uploaded_as(&self.fingerprint, self.version, self.named);
        Ok(())
    }
}

/// A vault in the account, to set up a device from.
pub struct Found {
    pub vault: VaultId,
    pub devices: usize,
    /// Newest copy's upload time (UTC RFC 3339).
    pub modified: String,
    pub snapshot: Vec<u8>,
    /// Masked profile name ("K•••••l") from the label file; `None` without one.
    pub label: Option<String>,
    /// Profile colour (0xRRGGBB) from the label file.
    pub color: Option<u32>,
    /// Needs a Secret Key too; read from the newest copy without credentials.
    pub needs_secret_key: bool,
}

/// Every vault in the account, most recently synced first. Several can exist (one recreated after
/// a reset).
pub fn find_vaults(store: &mut dyn Store) -> Result<Vec<Found>> {
    let mut newest: Vec<(VaultId, RemoteFile, usize)> = Vec::new();
    let mut labels: Vec<(VaultId, String)> = Vec::new();
    for file in store.list(names::ALL)? {
        if let Some(vault) = names::vault_of_label(&file.name) {
            labels.push((vault, file.id));
            continue;
        }
        let Some(vault) = names::vault_of(&file.name) else {
            continue;
        };
        match newest.iter_mut().find(|(id, ..)| *id == vault) {
            Some((_, kept, devices)) => {
                *devices += 1;
                if file.modified > kept.modified {
                    *kept = file;
                }
            }
            None => newest.push((vault, file, 1)),
        }
    }
    // Every provider writes RFC 3339 in the same form, so text order is time order.
    newest.sort_by(|a, b| b.1.modified.cmp(&a.1.modified));
    let mut found = Vec::with_capacity(newest.len());
    for (vault, file, devices) in newest {
        let snapshot = store.download(&file.id)?;
        match keycove_core::vault::sync::peek(&snapshot) {
            Ok(info) if info.vault_id == vault => {}
            _ => return Err(Error::Inconsistent(store.provider())),
        }
        let needs_secret_key = keycove_core::vault::sync::snapshot_needs_secret_key(&snapshot).unwrap_or(true);
        // Best effort: an unreadable label leaves the vault unnamed.
        let label = labels
            .iter()
            .find(|(id, _)| *id == vault)
            .and_then(|(_, file)| store.download(file).ok())
            .and_then(|bytes| Label::parse(&bytes));
        // Mask again so a name some writer left unmasked never shows whole.
        let (label, color) = match label {
            Some(label) => (Some(crate::label::mask(&label.name)).filter(|name| !name.is_empty()), label.color),
            None => (None, None),
        };
        found.push(Found { vault, devices, modified: file.modified, snapshot, label, color, needs_secret_key });
    }
    Ok(found)
}

/// Deletes every file of `vault`: copies, blobs, look, picture and label.
pub fn remove_vault(store: &mut dyn Store, vault: VaultId) -> Result<()> {
    for file in store.list(&names::prefix(vault))? {
        store.delete(&file.id)?;
    }
    Ok(())
}

/// Replaces `own` with `other` from the account. `stage` opens other's newest copy beside this
/// vault; then this vault's files leave the account (they would stop the next round again). If
/// that fails, `cancel` drops the staged vault.
pub fn take_over<T>(
    store: &mut dyn Store,
    own: VaultId,
    other: VaultId,
    stage: impl FnOnce(&[u8]) -> Result<T>,
    cancel: impl FnOnce(),
) -> Result<T> {
    let mut copies: Vec<RemoteFile> =
        store.list(&names::prefix(other))?.into_iter().filter(|file| file.name.ends_with(SNAPSHOT)).collect();
    copies.sort_by(|a, b| b.modified.cmp(&a.modified));
    let newest = copies.first().ok_or(Error::Gone(store.provider()))?;
    let snapshot = store.download(&newest.id)?;
    let staged = stage(&snapshot)?;
    if let Err(error) = remove_vault(store, own) {
        cancel();
        return Err(error);
    }
    Ok(staged)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_other_vaults_newest_first() {
        let file = |name: String, modified: &str| RemoteFile { id: name.clone(), name, modified: modified.into(), size: 0 };
        let (ours, older, newer) = (VaultId::from_bytes([1; 16]), VaultId::from_bytes([2; 16]), VaultId::from_bytes([3; 16]));
        let device = |n: u8| format!("{}{SNAPSHOT}", format!("{n:02x}").repeat(16));
        let files = vec![
            file(format!("kc-{ours}-{}", device(1)), "2026-12-17T10:00:00Z"),
            file(format!("kc-{older}-{}", device(2)), "2026-12-01T10:00:00Z"),
            file(format!("kc-{older}-{}", device(3)), "2026-12-02T10:00:00Z"),
            file(names::look(newer), "2026-12-17T11:00:00Z"),
            file(format!("kc-{newer}-{}", device(4)), "2026-12-10T10:00:00Z"),
        ];
        let others = other_vaults(&files, ours);
        assert_eq!(
            others,
            vec![
                OtherVault { vault: newer, devices: 1, modified: "2026-12-10T10:00:00Z".into(), size: 0, needs_secret_key: true },
                OtherVault { vault: older, devices: 2, modified: "2026-12-02T10:00:00Z".into(), size: 0, needs_secret_key: true },
            ]
        );
        assert!(other_vaults(&files[..1], ours).is_empty());
    }
}
