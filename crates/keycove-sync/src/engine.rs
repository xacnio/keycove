//! The sync rounds, the same on every platform and with every provider.
//!
//! A round lists the account, stops if another vault is in it, merges the snapshots other
//! devices uploaded since the last round, uploads this device's when it changed, and shares the
//! look. Everything blocks: run it off the UI thread. The vault and the look are reached through
//! [`LocalVault`] and [`LocalLook`], so the app keeps them wherever it does.

use crate::look::{self, Decision, Look, MAX_PICTURE, sha256_hex};
use crate::names::{self, SNAPSHOT};
use crate::state::SyncState;
use crate::{Error, RemoteFile, Result, Store};
use keycove_core::vault::shared;
use keycove_core::vault::sync::{DeviceId, MergeReport};
use keycove_core::{UnlockedVault, VaultId};
use zeroize::Zeroizing;

/// This device's open vault, as a round needs it.
pub trait LocalVault {
    fn vault_id(&mut self) -> Result<VaultId>;
    fn device_id(&mut self) -> Result<DeviceId>;
    /// Changes whenever a snapshot would carry something new.
    fn fingerprint(&mut self) -> Result<[u8; 32]>;
    fn export_snapshot(&mut self) -> Result<Vec<u8>>;
    fn merge_snapshot(&mut self, snapshot: &[u8]) -> Result<MergeReport>;
    /// Seals what the vault's devices share besides the items (`shared::LOOK`, `shared::PICTURE`).
    fn seal_shared(&mut self, label: &str, plain: &[u8]) -> Result<Vec<u8>>;
    fn open_shared(&mut self, label: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>>;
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

    fn merge_snapshot(&mut self, snapshot: &[u8]) -> Result<MergeReport> {
        Ok(UnlockedVault::merge_snapshot(self, snapshot)?)
    }

    fn seal_shared(&mut self, label: &str, plain: &[u8]) -> Result<Vec<u8>> {
        Ok(UnlockedVault::seal_shared(self, label, plain)?)
    }

    fn open_shared(&mut self, label: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        Ok(Zeroizing::new(UnlockedVault::open_shared(self, label, sealed)?.expose().to_vec()))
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
pub fn round(
    store: &mut dyn Store,
    vault: &mut dyn LocalVault,
    look: &mut dyn LocalLook,
    state: &mut SyncState,
) -> Result<Round> {
    let vault_id = vault.vault_id()?;
    let own = names::snapshot(vault_id, vault.device_id()?);
    state.bind(store.provider(), vault_id);
    // The whole account, so another vault synced into it shows up.
    let everything = store.list(names::ALL)?;
    let mut others = other_vaults(&everything, vault_id);
    if !others.is_empty() {
        // Read each other vault's type from its newest snapshot (readable without its credentials),
        // so the conflict screen can say what it is and ask for a Secret Key only when there is one.
        for other in &mut others {
            let newest = everything
                .iter()
                .filter(|file| file.name.ends_with(SNAPSHOT) && names::vault_of(&file.name) == Some(other.vault))
                .max_by(|a, b| a.modified.cmp(&b.modified));
            if let Some(file) = newest {
                if let Ok(bytes) = store.download(&file.id) {
                    // The true encrypted size, since some providers (iCloud) don't report it on `list`.
                    other.size = bytes.len() as u64;
                    if let Ok(needs) = keycove_core::vault::sync::snapshot_needs_secret_key(&bytes) {
                        other.needs_secret_key = needs;
                    }
                }
            }
        }
        // Nothing is merged or uploaded until the person has chosen.
        return Ok(Round { others, ..Round::default() });
    }
    state.checked = true;
    let prefix = names::prefix(vault_id);
    let files: Vec<RemoteFile> = everything.into_iter().filter(|file| file.name.starts_with(&prefix)).collect();

    // Theirs first, so ours carries the merge.
    let mut round = Round::default();
    for file in files.iter().filter(|file| file.name.ends_with(SNAPSHOT) && file.name != own) {
        round.devices += 1;
        if state.seen.get(&file.id) == Some(&file.modified) {
            continue;
        }
        let bytes = store.download(&file.id)?;
        match vault.merge_snapshot(&bytes) {
            Ok(report) => {
                round.changed |= report.changed_items() || report.section_changed;
                round.password_changed |= report.header_changed;
                state.seen.insert(file.id.clone(), file.modified.clone());
            }
            Err(Error::Locked) => return Err(Error::Locked),
            // Keep going: one bad file must not stop the rest from syncing.
            Err(error) => round.problem = Some(error),
        }
    }

    let fingerprint = vault.fingerprint()?;
    let existing = files.iter().find(|file| file.name == own);
    if existing.is_none() || !state.is_uploaded(&fingerprint) {
        let snapshot = vault.export_snapshot()?;
        store.upload(&own, existing.map(|file| file.id.as_str()), &snapshot)?;
        state.mark_uploaded(&fingerprint);
    }

    if let Some(local) = look.current() {
        share_look(store, vault, look, state, vault_id, &files, local)?;
    }
    state.last_sync = Some(keycove_core::now_ms());
    Ok(round)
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
    let remote = state.look_remote.clone();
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

/// This device's snapshot, ready to go up on the way to locking.
pub struct Prepared {
    name: String,
    snapshot: Vec<u8>,
    fingerprint: [u8; 32],
}

/// The snapshot to upload before the vault locks: only when a round has checked the account
/// in this run, and something changed since the last upload. Needs the vault, not the network.
pub fn prepare_flush(vault: &mut dyn LocalVault, state: &SyncState) -> Result<Option<Prepared>> {
    if !state.checked {
        return Ok(None);
    }
    let fingerprint = vault.fingerprint()?;
    if state.is_uploaded(&fingerprint) {
        return Ok(None);
    }
    let name = names::snapshot(vault.vault_id()?, vault.device_id()?);
    Ok(Some(Prepared { name, snapshot: vault.export_snapshot()?, fingerprint }))
}

impl Prepared {
    /// Uploads it; works with the vault locked.
    pub fn send(self, store: &mut dyn Store, state: &mut SyncState) -> Result<()> {
        let existing = store.list(&self.name)?.into_iter().find(|file| file.name == self.name);
        store.upload(&self.name, existing.as_ref().map(|file| file.id.as_str()), &self.snapshot)?;
        state.mark_uploaded(&self.fingerprint);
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
}

/// Every vault in the account with its newest copy, the most recently synced first. An account
/// can hold more than one (a vault made again after a reset).
pub fn find_vaults(store: &mut dyn Store) -> Result<Vec<Found>> {
    let mut newest: Vec<(VaultId, RemoteFile, usize)> = Vec::new();
    for file in store.list(names::ALL)? {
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
        found.push(Found { vault, devices, modified: file.modified, snapshot });
    }
    Ok(found)
}

/// Deletes every file of `vault` from the account: its copies, look and picture.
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
