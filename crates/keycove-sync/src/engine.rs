//! The sync rounds, the same on every platform and with every provider.
//!
//! A round lists the account, stops if another vault is in it, merges the snapshots other
//! devices uploaded since the last round, fetches the files (blobs) they name that this device
//! lacks, uploads this device's snapshot when it changed (its new blobs first), shares the look,
//! and now and then clears blobs no snapshot names. Everything blocks: run it off the UI thread.
//! The vault and the look are reached through [`LocalVault`] and [`LocalLook`], so the app keeps
//! them wherever it does.
//!
//! Snapshots name their files' blobs from version 5 on; a device writes version 5 only once
//! every other device's latest snapshot is version 5 (older builds read up to 4), and version 4,
//! every file inline, while one isn't ([`SyncState::snapshot_version`]).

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

/// How often a device clears blobs no snapshot names, and how old such a blob must be: another
/// device may have just sent it, with the snapshot that names it still to come.
const GC_EVERY_MS: i64 = 24 * 60 * 60 * 1000;
const BLOB_GRACE_MS: i64 = 24 * 60 * 60 * 1000;

/// This device's open vault, as a round needs it.
pub trait LocalVault {
    fn vault_id(&mut self) -> Result<VaultId>;
    fn device_id(&mut self) -> Result<DeviceId>;
    /// Changes whenever a snapshot would carry something new.
    fn fingerprint(&mut self) -> Result<[u8; 32]>;
    /// A version-4 snapshot: every file inline, readable by every build.
    fn export_snapshot(&mut self) -> Result<Vec<u8>>;
    /// A version-5 snapshot and the blobs it names (`UnlockedVault::export_snapshot_v5`).
    fn export_snapshot_v5(&mut self) -> Result<(Vec<u8>, Vec<BlobRef>)>;
    fn merge_snapshot(&mut self, snapshot: &[u8]) -> Result<MergeReport>;
    /// The blobs this device's version-5 snapshot names, held here or still to come
    /// (`UnlockedVault::blob_refs`).
    fn blob_refs(&mut self) -> Result<Vec<BlobRef>>;
    /// A blob's bytes as kept here; `None` when no file here has it.
    fn sealed_blob(&mut self, sha256: &str) -> Result<Option<Vec<u8>>>;
    /// Keeps a fetched blob for the files waiting for it; refuses bytes that don't match its
    /// name. Whether a file wanted it.
    fn store_blob(&mut self, sha256: &str, sealed: &[u8]) -> Result<bool>;
    /// Seals what the vault's devices share besides the items (`shared::LOOK`, `shared::PICTURE`).
    fn seal_shared(&mut self, label: &str, plain: &[u8]) -> Result<Vec<u8>>;
    fn open_shared(&mut self, label: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>>;
    /// Takes in the never-save sites an older device still sends with the look
    /// (`UnlockedVault::import_never_save`): the list lives in the vault now. Returns whether it
    /// changed. The default does nothing, for a vault that can't keep it.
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

/// This device's look and its pictures, as the app keeps them.
pub trait LocalLook {
    /// The look here, or `None` when the look doesn't sync on this device. Its
    /// `picture_sha256` is not needed.
    fn current(&mut self) -> Option<Look>;
    /// The custom picture `name` as it is here.
    fn picture(&mut self, name: &str) -> Option<Vec<u8>>;
    /// Keeps a picture from another device under `name`; false if it couldn't.
    fn save_picture(&mut self, name: &str, bytes: &[u8]) -> bool;
    /// Takes over the vault's look, its `changed_at` too. Without its picture (`picture_ready`
    /// false) a custom background stays as it is here; the rest comes over.
    fn adopt(&mut self, look: &Look, picture_ready: bool);
    /// The look here counts as changed at `at` (Unix ms): one chosen before the look synced.
    fn mark_changed(&mut self, at: i64);
    /// The name and colour (0xRRGGBB) of the profile this vault is open in, for the vault's label
    /// in the account (`crate::label`; the name is masked before it goes up). A rename or recolour
    /// goes up with the next round. The default, `None`, writes no label.
    fn profile_label(&mut self) -> Option<(String, Option<u32>)> {
        None
    }
}

/// What a round did.
#[derive(Debug, Default)]
pub struct Round {
    /// Other vaults synced into the same account, newest first. When there is one the round
    /// stopped before merging anything: the person picks which vault the account keeps.
    pub others: Vec<OtherVault>,
    /// Items changed here (merged from other devices).
    pub changed: bool,
    /// The master password changed on another device; the next unlock needs the new one.
    pub password_changed: bool,
    /// The vault's settings changed (merged from other devices): the never-save list, the
    /// generator's history and templates.
    pub prefs_changed: bool,
    /// A copy from another device that couldn't be merged. The round went on without it.
    pub problem: Option<Error>,
    /// How many other devices have a copy in the account.
    pub devices: usize,
}

/// A different vault found in the account next to this one. The fields are all readable without
/// the vault's credentials; its contents (how many items, their names) stay sealed and unknown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtherVault {
    pub vault: VaultId,
    /// How many devices uploaded a copy of it.
    pub devices: usize,
    /// When its newest copy was uploaded (UTC RFC 3339).
    pub modified: String,
    /// The size in bytes of its newest encrypted snapshot (the vault database, not the item count).
    pub size: u64,
    /// Whether it is protected by a Secret Key (false for a password-only vault). Read from the
    /// snapshot header, which carries this in the clear so a joining device knows what to ask for.
    pub needs_secret_key: bool,
}

/// One sync round trip. `state` keeps what it got through even when it fails halfway.
/// `progress` follows the attachments moving (for the app to poll); idle again when it returns.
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
    // The whole account, so another vault synced into it shows up.
    let everything = store.list(names::ALL)?;
    let mut others = other_vaults(&everything, vault_id);
    // Vaults kept here on purpose (another profile's) are no conflict.
    others.retain(|other| !state.is_alongside(other.vault));
    if !others.is_empty() {
        // Read each other vault's type from its newest snapshot (readable without its credentials),
        // so the conflict screen can say what it is and ask for a Secret Key only when there is one.
        for other in &mut others {
            let newest = everything
                .iter()
                .filter(|file| file.name.ends_with(SNAPSHOT) && names::vault_of(&file.name) == Some(other.vault))
                .max_by(|a, b| a.modified.cmp(&b.modified));
            if let Some(file) = newest
                && let Ok(bytes) = store.download(&file.id)
            {
                // The true encrypted size, since some providers (iCloud) don't report it on `list`.
                other.size = bytes.len() as u64;
                if let Ok(needs) = keycove_core::vault::sync::snapshot_needs_secret_key(&bytes) {
                    other.needs_secret_key = needs;
                }
            }
        }
        // Nothing is merged or uploaded until the person has chosen.
        return Ok(Round { others, ..Round::default() });
    }
    state.checked = true;
    let prefix = names::prefix(vault_id);
    let files: Vec<RemoteFile> = everything.into_iter().filter(|file| file.name.starts_with(&prefix)).collect();
    // The vault's blobs in the account, by SHA-256.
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
        // Read before, with its version and blobs known: nothing new.
        let known = state.peers.get(&file.id).is_some_and(|peer| peer.modified == file.modified);
        if known && state.seen.get(&file.id) == Some(&file.modified) {
            continue;
        }
        let bytes = store.download(&file.id)?;
        // One this build can't read counts as an older one: version 4 stays readable for it.
        let version = keycove_core::vault::sync::snapshot_version(&bytes).unwrap_or(0);
        let mut peer = Peer { modified: file.modified.clone(), version, reads: version, blobs: None };
        match vault.merge_snapshot(&bytes) {
            Ok(report) => {
                round.changed |= report.changed_items() || report.section_changed;
                round.password_changed |= report.header_changed;
                round.prefs_changed |= report.prefs_changed;
                state.seen.insert(file.id.clone(), file.modified.clone());
                peer.blobs = Some(report.blobs.into_iter().collect());
                // A version-4 snapshot of a build that reads 5 says so.
                peer.reads = peer.reads.max(report.reads);
            }
            Err(Error::Locked) => return Err(Error::Locked),
            // Keep going: one bad file must not stop the rest from syncing.
            Err(error) => round.problem = Some(error),
        }
        state.peers.insert(file.id.clone(), peer);
    }
    state.peer_min_version = state.peers.values().map(|peer| peer.reads.max(peer.version)).min();

    // The files merged snapshots name whose bytes aren't here yet. One whose blob isn't in the
    // account (yet) or doesn't come down stays waiting for the next round.
    let mut fetched = false;
    let mut seen = BTreeSet::new();
    let wanted: Vec<(String, &RemoteFile, u64)> = vault
        .blob_refs()?
        .into_iter()
        .filter(|blob| !blob.held && seen.insert(blob.sha256.clone()))
        .filter_map(|blob| {
            let file = blobs.get(&blob.sha256)?;
            // The size listed, or the one the snapshot names where the provider lists none.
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
            Err(error @ Error::SignedOut(_)) => return Err(error),
            Err(_) => continue,
        };
        match vault.store_blob(&sha256, &bytes) {
            Ok(stored) => fetched |= stored,
            Err(Error::Locked) => return Err(Error::Locked),
            // Bytes that don't match their name: refused, and the file keeps waiting.
            Err(error) => round.problem = Some(error),
        }
    }
    progress.reset();
    // Files arrived: what shows them reloads.
    round.changed |= fetched;

    let version = state.snapshot_version();
    let fingerprint = vault.fingerprint()?;
    let mut existing = files.iter().find(|file| file.name == own).map(|file| file.id.clone());
    // A version-4 snapshot carries the files that just arrived to the devices that can't fetch them.
    let refresh = fetched && version < LATEST_VERSION;
    if existing.is_none() || !state.is_uploaded(&fingerprint) || !state.uploaded_as(version) || refresh {
        existing = Some(upload_snapshot(store, vault, state, vault_id, &own, existing.as_deref(), &fingerprint, version, progress)?);
    } else if version >= LATEST_VERSION {
        // The snapshot up there names blobs the account lacks (an upload cut short, or cleared
        // by hand): sent again from here.
        let refs = vault.blob_refs()?;
        send_blobs(store, vault, state, vault_id, &refs, progress)?;
    }

    if let Some(local) = look.current() {
        share_look(store, vault, look, state, vault_id, &files, local)?;
        // The look brought never-save sites into the vault (from an older device): they go to
        // the other devices now, not a round later.
        let fingerprint = vault.fingerprint()?;
        if !state.is_uploaded(&fingerprint) {
            upload_snapshot(store, vault, state, vault_id, &own, existing.as_deref(), &fingerprint, version, progress)?;
        }
    }
    // Only a name tag: a failed upload doesn't fail the round, and is tried again by the next.
    let _ = share_label(store, look, state, vault_id, &files);
    let now = keycove_core::now_ms();
    state.last_sync = Some(now);
    if round.problem.is_none() {
        collect_garbage(store, vault, state, &blobs, now);
    }
    Ok(round)
}

/// Uploads this device's snapshot in `version`; for version 5, the blobs it names that the
/// account lacks go first. Returns the snapshot's file id.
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

/// Uploads the blobs held here among `refs` that the account doesn't have. A blob is never
/// uploaded again once its name is there.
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
        // Its file removed meanwhile: nothing to send, and the next snapshot no longer names it.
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

/// Deletes the vault's blobs no device's latest snapshot names, at most once a day and only
/// when every snapshot (this device's too) is version 5, so every name is known. A blob younger
/// than a day stays: its snapshot may be on the way. Best effort: what fails goes another day.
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

/// The look part of a round.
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
            // Seen whatever it holds: a file this device can't read is replaced, not fetched
            // again and again.
            state.look_remote = match vault.open_shared(shared::LOOK, &sealed) {
                Ok(plain) => Look::parse(&plain),
                Err(Error::Locked) => return Err(Error::Locked),
                Err(_) => None,
            };
            state.look_seen = Some(file.modified.clone());
        }
        // Unchanged since the last round: the one kept from then holds.
        Some(_) => {}
        None => {
            state.look_remote = None;
            state.look_seen = None;
        }
    }
    // The never-save list lives in the vault now: one an older device still sends with the look
    // is taken in there, and the look no longer carries it either way.
    // This device's own list (kept with its look before) goes in the same way, once.
    for sites in [state.look_remote.as_ref().and_then(|remote| remote.never_save.as_ref()), local.never_save.as_ref()].into_iter().flatten() {
        if let Err(Error::Locked) = vault.import_never_save(sites) {
            return Err(Error::Locked);
        }
    }
    let remote = state.look_remote.clone().map(|remote| Look { never_save: None, ..remote });
    local.never_save = None;
    let decision = match &remote {
        // Joining: take the look the vault's other devices already share, whatever was chosen
        // here before. After that the newest change wins.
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
                // A look chosen before syncing it existed: from now on it counts as changed.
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
            // The picture first, then the look that names it.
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

/// Puts this device's profile label up when the profile was renamed or recoloured here since
/// this device last wrote it, or when the account has none. One another device of the vault wrote
/// stays while this device's profile doesn't change (the last writer wins), also the one found
/// when this device first has a label to give: the account already names the vault.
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

/// Whether the picture `remote` names is here with the right bytes, fetching it if needed.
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
        // Nothing to check against: the picture of that name here will do.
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

/// The vaults with copies in `files` other than `vault`, newest first.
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
                // Filled from the snapshot in `round`; a two-secret vault until then.
                needs_secret_key: true,
            }),
        }
    }
    found.sort_by(|a, b| b.modified.cmp(&a.modified));
    found
}

/// This device's snapshot, ready to go up on the way to locking, with the blobs it names that
/// the account may lack.
pub struct Prepared {
    vault: VaultId,
    name: String,
    snapshot: Vec<u8>,
    fingerprint: [u8; 32],
    version: u8,
    /// Every blob the snapshot names (version 5).
    named: BTreeSet<String>,
    /// Those held here that weren't in the account at the last look: SHA-256 and bytes.
    blobs: Vec<(String, Vec<u8>)>,
}

/// The snapshot to upload before the vault locks: only when a round has checked the account
/// in this run, and something changed since the last upload. Needs the vault, not the network.
/// In version 5 it takes the bytes of the new blobs along; when it can't, it falls back to
/// version 4, every file inline.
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
    /// Uploads it, the blobs the account lacks first; works with the vault locked. `progress`
    /// follows the blobs going up; idle again when it returns.
    pub fn send(self, store: &mut dyn Store, state: &mut SyncState, progress: &SyncProgress) -> Result<()> {
        let _idle = IdleOnDrop(progress);
        let listed = store.list(&names::prefix(self.vault))?;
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

/// A vault found in the account, for setting up a device from it.
pub struct Found {
    pub vault: VaultId,
    /// How many devices uploaded a copy of it.
    pub devices: usize,
    /// When its newest copy was uploaded (UTC RFC 3339).
    pub modified: String,
    /// Its newest copy.
    pub snapshot: Vec<u8>,
    /// Its profile's name, masked ("K•••••l"), from its label file; `None` without one (a vault
    /// last synced by an older build, or by a device that doesn't give a label).
    pub label: Option<String>,
    /// Its profile's colour (0xRRGGBB), from the label file.
    pub color: Option<u32>,
    /// Whether opening it takes a Secret Key as well as the master password (false for a
    /// password-only vault). Read from its newest copy, without its credentials.
    pub needs_secret_key: bool,
}

/// Every vault in the account with its newest copy, the most recently synced first. An account
/// can hold more than one (a vault made again after a reset).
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
    // Every provider writes its times in the same RFC 3339 form, so text order is time order.
    newest.sort_by(|a, b| b.1.modified.cmp(&a.1.modified));
    let mut found = Vec::with_capacity(newest.len());
    for (vault, file, devices) in newest {
        let snapshot = store.download(&file.id)?;
        match keycove_core::vault::sync::peek(&snapshot) {
            Ok(info) if info.vault_id == vault => {}
            _ => return Err(Error::Inconsistent(store.provider())),
        }
        let needs_secret_key = keycove_core::vault::sync::snapshot_needs_secret_key(&snapshot).unwrap_or(true);
        // Only a name tag: one that can't be fetched or read leaves the vault unnamed.
        let label = labels
            .iter()
            .find(|(id, _)| *id == vault)
            .and_then(|(_, file)| store.download(file).ok())
            .and_then(|bytes| Label::parse(&bytes));
        // Masked again, so a name some writer left whole never shows whole here (the same for
        // one already masked).
        let (label, color) = match label {
            Some(label) => (Some(crate::label::mask(&label.name)).filter(|name| !name.is_empty()), label.color),
            None => (None, None),
        };
        found.push(Found { vault, devices, modified: file.modified, snapshot, label, color, needs_secret_key });
    }
    Ok(found)
}

/// Deletes every file of `vault` from the account: its copies, blobs, look, picture and label.
pub fn remove_vault(store: &mut dyn Store, vault: VaultId) -> Result<()> {
    for file in store.list(&names::prefix(vault))? {
        store.delete(&file.id)?;
    }
    Ok(())
}

/// Puts the vault `other` from the account in place of `own`, the vault here. `stage` opens
/// other's newest copy (with that vault's master password and Secret Key) next to this vault
/// and gives what the app needs to swap them; then this vault's files leave the account, as its
/// copies would only stop the next round again. If they can't, `cancel` drops the staged vault.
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
