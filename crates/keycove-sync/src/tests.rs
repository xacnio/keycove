// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Rounds between real vaults through an in-memory account.

use crate::engine::{self, LocalLook};
use crate::look::{Look, sha256_hex};
use crate::progress::{Direction, ProgressView};
use crate::{Error, Provider, RemoteFile, Result, Store, SyncProgress, SyncState, names};
use keycove_core::{Details, ItemKind, Overview, UnlockedVault, Vault, VaultId};
use keycove_crypto::{KdfParams, SecretBytes};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use zeroize::Zeroizing;

/// File name → (modified, bytes); the clock ticks on every write.
#[derive(Default)]
struct Account {
    files: BTreeMap<String, (String, Vec<u8>)>,
    clock: u32,
    uploads: usize,
    /// Every upload and download, by name.
    uploaded: Vec<String>,
    downloaded: Vec<String>,
    /// Date for new files; long past until set, so every blob counts as old.
    day: Option<&'static str>,
}

/// One device's handle on the account. The file id is the name, as on iCloud.
#[derive(Clone, Default)]
struct Memory(Arc<Mutex<Account>>);

impl Memory {
    fn uploads(&self) -> usize {
        self.0.lock().unwrap().uploads
    }

    fn names(&self) -> Vec<String> {
        self.0.lock().unwrap().files.keys().cloned().collect()
    }

    fn bytes(&self, name: &str) -> Vec<u8> {
        self.0.lock().unwrap().files[name].1.clone()
    }

    fn put(&self, name: &str, bytes: Vec<u8>) {
        self.0.lock().unwrap().files.get_mut(name).unwrap().1 = bytes;
    }

    fn remove(&self, name: &str) {
        self.0.lock().unwrap().files.remove(name);
    }

    fn blobs(&self) -> Vec<String> {
        self.names().into_iter().filter(|name| name.ends_with(names::BLOB)).collect()
    }

    fn uploads_of(&self, name: &str) -> usize {
        self.0.lock().unwrap().uploaded.iter().filter(|up| *up == name).count()
    }

    fn downloads_of(&self, name: &str) -> usize {
        self.0.lock().unwrap().downloaded.iter().filter(|down| *down == name).count()
    }

    fn downloads(&self) -> usize {
        self.0.lock().unwrap().downloaded.len()
    }

    /// Dates new files `day` (`YYYY-MM-DD`).
    fn date(&self, day: &'static str) {
        self.0.lock().unwrap().day = Some(day);
    }
}

impl Store for Memory {
    fn provider(&self) -> Provider {
        Provider::ICloud
    }

    fn account(&self) -> String {
        String::new()
    }

    fn list(&mut self, prefix: &str) -> Result<Vec<RemoteFile>> {
        let account = self.0.lock().unwrap();
        Ok(account
            .files
            .iter()
            .filter(|(name, _)| name.starts_with(prefix))
            .map(|(name, (modified, bytes))| RemoteFile { id: name.clone(), name: name.clone(), modified: modified.clone(), size: bytes.len() as u64 })
            .collect())
    }

    fn download(&mut self, id: &str) -> Result<Vec<u8>> {
        let mut account = self.0.lock().unwrap();
        account.downloaded.push(id.into());
        account.files.get(id).map(|(_, bytes)| bytes.clone()).ok_or_else(|| Error::Api(Provider::ICloud, 404, id.into()))
    }

    fn upload(&mut self, name: &str, _existing: Option<&str>, bytes: &[u8]) -> Result<RemoteFile> {
        let mut account = self.0.lock().unwrap();
        account.clock += 1;
        account.uploads += 1;
        account.uploaded.push(name.into());
        let day = account.day.unwrap_or("2020-01-01");
        let modified = format!("{day}T{:02}:{:02}:{:02}.000Z", account.clock / 3600, account.clock / 60 % 60, account.clock % 60);
        account.files.insert(name.into(), (modified.clone(), bytes.to_vec()));
        Ok(RemoteFile { id: name.into(), name: name.into(), modified, size: bytes.len() as u64 })
    }

    fn delete(&mut self, id: &str) -> Result<()> {
        self.0.lock().unwrap().files.remove(id);
        Ok(())
    }

    fn take_session_changed(&mut self) -> bool {
        false
    }

    fn session(&self) -> Zeroizing<Vec<u8>> {
        Zeroizing::new(Vec::new())
    }

    fn disconnect(self: Box<Self>) {}
}

struct Looks {
    look: Option<Look>,
    pictures: HashMap<String, Vec<u8>>,
    adopted: Vec<bool>,
    /// For the label; `None` like an older build.
    profile: Option<(String, Option<u32>)>,
}

impl Looks {
    fn new(accent: &str, wallpaper: &str, changed_at: i64) -> Self {
        let look = Look {
            accent: accent.into(),
            wallpaper: wallpaper.into(),
            changed_at,
            picture_sha256: None,
            picture_blur: Some(10),
            picture_dim: Some(50),
            hidden_kinds: None,
            never_save: None,
        };
        Looks { look: Some(look), pictures: HashMap::new(), adopted: Vec::new(), profile: None }
    }

    fn accent(&self) -> &str {
        &self.look.as_ref().unwrap().accent
    }

    fn change(&mut self, accent: &str, changed_at: i64) {
        let look = self.look.as_mut().unwrap();
        look.accent = accent.into();
        look.changed_at = changed_at;
    }
}

impl LocalLook for Looks {
    fn current(&mut self) -> Option<Look> {
        self.look.clone()
    }

    fn picture(&mut self, name: &str) -> Option<Vec<u8>> {
        self.pictures.get(name).cloned()
    }

    fn save_picture(&mut self, name: &str, bytes: &[u8]) -> bool {
        self.pictures.insert(name.into(), bytes.to_vec());
        true
    }

    fn adopt(&mut self, look: &Look, picture_ready: bool) {
        self.look = Some(Look { picture_sha256: None, ..look.clone() });
        self.adopted.push(picture_ready);
    }

    fn mark_changed(&mut self, at: i64) {
        self.look.as_mut().unwrap().changed_at = at;
    }

    fn profile_label(&mut self) -> Option<(String, Option<u32>)> {
        self.profile.clone()
    }
}

struct Device {
    vault: UnlockedVault,
    look: Looks,
    store: Memory,
    state: SyncState,
}

impl Device {
    fn round(&mut self) -> engine::Round {
        engine::round(&mut self.store, &mut self.vault, &mut self.look, &mut self.state, &SyncProgress::new()).unwrap()
    }

    fn add(&mut self, title: &str) {
        self.vault.add(Overview::new(ItemKind::Note, title), &Details::default()).unwrap();
    }

    fn titles(&self) -> Vec<String> {
        let mut titles: Vec<String> = self.vault.entries().iter().map(|entry| entry.overview.title.clone()).collect();
        titles.sort();
        titles
    }
}

/// A new vault on one device, joined on another.
fn two_devices(dir: &std::path::Path, account: &Memory) -> (Device, Device) {
    let mut devices = devices(dir, account, 2);
    let b = devices.pop().unwrap();
    (devices.pop().unwrap(), b)
}

/// A new vault on one device, joined on `count - 1` more.
fn devices(dir: &std::path::Path, account: &Memory, count: usize) -> Vec<Device> {
    let password = SecretBytes::from_slice(b"correct horse");
    let (mut vault, secret_key) = Vault::create_with(&dir.join("a.keycove"), &password, KdfParams::MINIMUM).unwrap();
    let snapshot = vault.export_snapshot().unwrap();
    let device = |vault, look| Device { vault, look, store: account.clone(), state: SyncState::default() };
    let mut out = vec![device(vault, Looks::new("rose", "photo:dusk", 100))];
    for n in 1..count {
        let joined = Vault::join(&dir.join(format!("{n}.keycove")), &snapshot, &password, &secret_key).unwrap();
        out.push(device(joined, Looks::new("green", "ocean", 500)));
    }
    out
}

#[test]
fn two_devices_merge_both_ways_and_share_the_look() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let (mut a, mut b) = two_devices(dir.path(), &account);

    a.add("from a");
    let first = a.round();
    assert!(first.others.is_empty() && !first.changed && first.devices == 0);
    assert!(a.state.checked() && a.state.look_synced_at() == Some(100));
    let vault = a.vault.header().vault_id;
    assert!(account.names().contains(&names::look(vault)));

    // Joining: B takes the items, and the vault's look although its own is newer.
    let joined = b.round();
    assert!(joined.changed && joined.devices == 1);
    assert_eq!(b.titles(), ["from a"]);
    assert_eq!((b.look.accent(), b.look.look.as_ref().unwrap().changed_at), ("rose", 100));
    assert_eq!(b.look.adopted, [true]);

    b.add("from b");
    assert!(!b.round().changed);
    let back = a.round();
    assert!(back.changed && back.devices == 1);
    assert_eq!(a.titles(), ["from a", "from b"]);

    // After joining, the newest change wins.
    b.look.change("amber", 900);
    b.round();
    a.round();
    assert_eq!(a.look.accent(), "amber");
    a.look.change("cyan", 1000);
    a.round();
    b.round();
    assert_eq!(b.look.accent(), "cyan");

    // Nothing new: nothing goes up.
    let uploads = account.uploads();
    a.round();
    b.round();
    assert_eq!(account.uploads(), uploads);

    // The state survives a restart: no re-merge, no re-upload, not joining again.
    let mut restarted = SyncState::from_bytes(&a.state.to_bytes());
    assert!(!restarted.checked());
    engine::round(&mut a.store, &mut a.vault, &mut a.look, &mut restarted, &SyncProgress::new()).unwrap();
    assert_eq!(account.uploads(), uploads);
}

#[test]
fn the_picture_goes_with_the_look() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let (mut a, mut b) = two_devices(dir.path(), &account);
    let picture = b"\xff\xd8 a picture".to_vec();
    a.look.look = Some(Look { wallpaper: "custom:background-1.jpg".into(), ..a.look.current().unwrap() });
    a.look.pictures.insert("background-1.jpg".into(), picture.clone());
    a.round();
    let vault = a.vault.header().vault_id;
    assert!(account.names().contains(&names::picture(vault)));

    b.round();
    assert_eq!(b.look.adopted, [true]);
    assert_eq!(b.look.pictures.get("background-1.jpg"), Some(&picture));
    assert_eq!(b.look.current().unwrap().wallpaper, "custom:background-1.jpg");

    // The same picture isn't sent again with the next look change.
    let uploads = account.uploads();
    b.look.change("blue", 2000);
    b.round();
    assert_eq!(account.uploads(), uploads + 1);
    a.round();
    assert_eq!(a.look.accent(), "blue");
    assert_eq!(sha256_hex(&a.look.pictures["background-1.jpg"]), sha256_hex(&picture));
}

#[test]
fn a_look_chosen_before_syncing_beats_the_default() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let (mut a, mut b) = two_devices(dir.path(), &account);
    a.look = Looks::new("indigo", "violet", 0);
    a.round();
    // B already took the vault's look once (an older build): its untouched choice goes up.
    b.state = SyncState::carried_over();
    b.look = Looks::new("rose", "photo:dusk", 0);
    b.round();
    assert!(b.look.adopted.is_empty() && b.look.current().unwrap().changed_at > 0);
    a.round();
    assert_eq!(a.look.accent(), "rose");
}

#[test]
fn another_vault_stops_the_round_until_one_is_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let (mut a, mut b) = two_devices(dir.path(), &account);
    a.round();
    let password = SecretBytes::from_slice(b"other");
    let (other, _) = Vault::create_with(&dir.path().join("c.keycove"), &password, KdfParams::MINIMUM).unwrap();
    let mut c = Device { vault: other, look: Looks::new("red", "plain", 1), store: account.clone(), state: SyncState::default() };
    let other_id = c.vault.header().vault_id;
    // C sees A's vault and stops before uploading anything.
    assert_eq!(c.round().others.len(), 1);
    assert!(!c.state.checked());
    // Placed by hand, as by a device of that vault before the reset.
    let snapshot = c.vault.export_snapshot().unwrap();
    let name = names::snapshot(other_id, c.vault.device_id().unwrap());
    c.store.upload(&name, None, &snapshot).unwrap();

    let found = engine::find_vaults(&mut b.store).unwrap();
    assert_eq!(found.iter().map(|found| found.vault).collect::<Vec<_>>(), [other_id, a.vault.header().vault_id]);

    b.add("waits");
    let stopped = b.round();
    assert_eq!(stopped.others.len(), 1);
    let only = &stopped.others[0];
    assert_eq!(only.vault, other_id);
    assert_eq!(only.devices, 1);
    assert_eq!(only.modified, found[0].modified);
    // Read without credentials: a two-secret vault of non-zero size.
    assert!(only.needs_secret_key);
    assert!(only.size > 0);
    assert!(!stopped.changed && !b.state.checked());
    assert!(engine::prepare_flush(&mut b.vault, &b.state).unwrap().is_none());

    // A checked the account before the other vault came: its upload on lock must notice, too.
    a.add("late");
    assert!(a.state.checked());
    let files = a.store.list(names::ALL).unwrap();
    let prepared = engine::prepare_flush(&mut a.vault, &a.state).unwrap().unwrap();
    prepared.send(&mut a.store, &mut a.state, &SyncProgress::new()).unwrap();
    assert_eq!(a.store.list(names::ALL).unwrap(), files);
    assert!(!a.state.checked());

    // Keeping this vault: the other one's files go, and sync goes on.
    engine::remove_vault(&mut b.store, other_id).unwrap();
    assert!(b.round().others.is_empty());
    assert!(account.names().iter().all(|name| !name.contains(&other_id.to_string())));

    // Taking the other vault instead: this vault's files go once the other one opened.
    c.store.upload(&name, None, &snapshot).unwrap();
    let own = a.vault.header().vault_id;
    let staged = engine::take_over(&mut a.store, own, other_id, |snapshot| Ok(snapshot.to_vec()), || panic!("not cancelled")).unwrap();
    assert_eq!(staged, snapshot);
    assert_eq!(account.names(), [name]);
    let gone = engine::take_over(&mut a.store, own, VaultId::from_bytes([9; 16]), |_| Ok(()), || {});
    assert!(matches!(gone, Err(Error::Gone(Provider::ICloud))));
}

#[test]
fn a_vault_with_new_keys_clears_its_old_self_and_the_others_take_it_over() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let password = SecretBytes::from_slice(b"correct horse");
    let path = dir.path().join("a.keycove");
    let (mut vault, secret_key) = Vault::create_with(&path, &password, KdfParams::MINIMUM).unwrap();
    let joined = Vault::join(&dir.path().join("b.keycove"), &vault.export_snapshot_as(4).unwrap(), &password, &secret_key).unwrap();
    let device = |vault| Device { vault, look: Looks::new("rose", "plain", 1), store: account.clone(), state: SyncState::default() };
    let (mut a, mut b) = (device(vault), device(joined));
    a.add("kept");
    a.round();
    b.round();
    let old = a.vault.header().vault_id;

    // A gets new keys, as the app does it: staged, swapped in, the old vault retired.
    let rotation = a.vault.stage_rotation(&path, &password, Some(&secret_key), None).unwrap();
    let new_secret = rotation.secret_key.unwrap();
    let placeholder = Vault::create_password_only(&dir.path().join("x.keycove"), &password, KdfParams::MINIMUM).unwrap();
    drop(std::mem::replace(&mut a.vault, placeholder));
    a.vault = Vault::finish_replacement(&path, rotation.vault_key).unwrap();
    let new = a.vault.header().vault_id;
    a.state.retire(old);
    // Survives a save and the reset a new vault id brings.
    a.state = SyncState::from_bytes(&a.state.to_bytes());
    assert!(a.round().others.is_empty());
    assert!(account.names().iter().all(|name| !name.contains(&old.to_string())));
    assert!(a.round().others.is_empty());

    // B still holds the old vault: it stops, then takes the new one over with the new Secret Key.
    let stopped = b.round();
    assert_eq!(stopped.others.iter().map(|other| other.vault).collect::<Vec<_>>(), [new]);
    let staged = engine::take_over(
        &mut b.store,
        old,
        new,
        |snapshot| Vault::join(&dir.path().join("b-new.keycove"), snapshot, &password, &new_secret).map_err(Error::Vault),
        || {},
    )
    .unwrap();
    assert_eq!(staged.header().vault_id, new);
    assert_eq!(staged.entries().iter().map(|entry| entry.overview.title.as_str()).collect::<Vec<_>>(), ["kept"]);
}

#[test]
fn a_vault_kept_alongside_is_no_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let (mut a, _) = two_devices(dir.path(), &account);
    a.round();
    let password = SecretBytes::from_slice(b"work");
    let (work, _) = Vault::create_with(&dir.path().join("w.keycove"), &password, KdfParams::MINIMUM).unwrap();
    let mut w = Device { vault: work, look: Looks::new("red", "plain", 1), store: account.clone(), state: SyncState::default() };
    assert_eq!(w.round().others.len(), 1);
    // Another profile's vault, kept in the same account on purpose: both sync on.
    w.state.keep_alongside(a.vault.header().vault_id);
    let kept = SyncState::from_bytes(&w.state.to_bytes());
    assert!(kept.is_alongside(a.vault.header().vault_id));
    w.add("work note");
    assert!(w.round().others.is_empty());
    assert!(w.state.checked());
    a.state.keep_alongside(w.vault.header().vault_id);
    a.add("home note");
    assert!(a.round().others.is_empty());
    assert!(!a.titles().contains(&"work note".to_owned()));
}

#[test]
fn a_last_change_goes_up_before_the_lock() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let (mut a, mut b) = two_devices(dir.path(), &account);
    assert!(engine::prepare_flush(&mut a.vault, &a.state).unwrap().is_none());
    a.round();
    assert!(engine::prepare_flush(&mut a.vault, &a.state).unwrap().is_none());
    a.add("just before locking");
    let prepared = engine::prepare_flush(&mut a.vault, &a.state).unwrap().unwrap();
    prepared.send(&mut a.store, &mut a.state, &SyncProgress::new()).unwrap();
    assert!(a.state.is_uploaded(&a.vault.sync_fingerprint()));
    b.round();
    assert_eq!(b.titles(), ["just before locking"]);
}

#[test]
fn provider_ids_are_stable() {
    assert_eq!(Provider::Google.id(), "google");
    assert_eq!(Provider::ICloud.id(), "icloud");
    for provider in Provider::ALL {
        assert_eq!(Provider::from_id(provider.id()), Some(provider));
    }
    assert_eq!(Provider::from_id("dropbox"), None);
    // Messages name the provider they are about.
    let text = Error::Api(Provider::ICloud, 500, "INTERNAL_ERROR".into()).to_string();
    assert!(text.contains("iCloud") && !text.contains("Google"));
}

#[test]
fn an_older_devices_never_save_list_lands_in_the_vault_and_the_look_stops_carrying_it() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let (mut a, mut b) = two_devices(dir.path(), &account);
    a.round();
    b.round();
    // A plays an older build: its look carries the list.
    a.look.look.as_mut().unwrap().never_save = Some(vec!["bank.example".into(), "kick.com".into()]);
    a.look.change("amber", 2000);
    // Its own round imports the list into the vault and uploads the look without it...
    a.round();
    assert_eq!(a.vault.never_save(), ["bank.example", "kick.com"]);
    // ...and B gets it with the snapshot, not the look.
    b.round();
    assert_eq!(b.vault.never_save(), ["bank.example", "kick.com"]);
    assert_eq!(b.look.look.as_ref().unwrap().never_save, None);
    // An older build uploads the look with its list.
    let older = Look { never_save: Some(vec!["kick.com".into(), "old.example".into()]), changed_at: 3000, ..a.look.look.clone().unwrap() };
    let mut store = account.clone();
    let id = store.list("").unwrap().into_iter().find(|file| file.name == names::look(a.vault.header().vault_id)).unwrap().id;
    let sealed = a.vault.seal_shared(keycove_core::vault::shared::LOOK, &older.to_json()).unwrap();
    store.upload(&names::look(a.vault.header().vault_id), Some(&id), &sealed).unwrap();
    // A removal on B stays though the older device's list still names the site; its new one comes.
    b.vault.set_never_save("kick.com", false).unwrap();
    b.round();
    a.round();
    b.round();
    assert_eq!(a.vault.never_save(), ["bank.example", "old.example"]);
    assert_eq!(b.vault.never_save(), ["bank.example", "old.example"]);
}

fn label_in(account: &Memory, vault: VaultId) -> Option<crate::Label> {
    let account = account.0.lock().unwrap();
    account.files.get(&names::label(vault)).and_then(|(_, bytes)| crate::Label::parse(bytes))
}

#[test]
fn the_profile_label_goes_up_masked_and_find_vaults_reads_it() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let (mut a, mut b) = two_devices(dir.path(), &account);
    let vault = a.vault.header().vault_id;
    a.look.profile = Some(("Kişisel".into(), Some(0x7C5CFF)));
    a.round();
    let written = label_in(&account, vault).unwrap();
    assert_eq!((written.name.as_str(), written.color), ("K•••••l", Some(0x7C5CFF)));
    assert!(written.changed_at > 0);
    // Plaintext: readable without the vault key, and the whole name never goes up.
    let raw = account.0.lock().unwrap().files[&names::label(vault)].1.clone();
    assert!(String::from_utf8(raw).unwrap().contains("K•••••l"));

    let found = engine::find_vaults(&mut b.store).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].label.as_deref(), found[0].color, found[0].needs_secret_key), (Some("K•••••l"), Some(0x7C5CFF), true));

    // Nothing changed: nothing goes up again.
    let uploads = account.uploads();
    a.round();
    assert_eq!(account.uploads(), uploads);

    // B joins under another name: the account already names the vault, so it stays.
    b.look.profile = Some(("Personal".into(), None));
    b.round();
    assert_eq!(label_in(&account, vault).unwrap().name, "K•••••l");
    // Renamed on B: B's goes up, and A (unchanged since its write) leaves it be.
    b.look.profile = Some(("Ev".into(), Some(0x10B981)));
    b.round();
    a.round();
    let renamed = label_in(&account, vault).unwrap();
    assert_eq!((renamed.name.as_str(), renamed.color), ("E•", Some(0x10B981)));
    // Recoloured on A: the last writer wins again.
    a.look.profile = Some(("Kişisel".into(), Some(0xEF4444)));
    a.round();
    b.round();
    let recoloured = label_in(&account, vault).unwrap();
    assert_eq!((recoloured.name.as_str(), recoloured.color), ("K•••••l", Some(0xEF4444)));
    assert_eq!(engine::find_vaults(&mut b.store).unwrap()[0].color, Some(0xEF4444));

    // Gone from the account (removed by hand): the next round puts it back.
    let id = names::label(vault);
    a.store.delete(&id).unwrap();
    a.round();
    assert!(label_in(&account, vault).is_some());

    // Removing the vault takes its label too.
    engine::remove_vault(&mut a.store, vault).unwrap();
    assert!(account.names().is_empty());
}

#[test]
fn a_vault_without_a_label_is_unnamed_and_older_readers_pass_labels_by() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let (mut a, mut b) = two_devices(dir.path(), &account);
    // A device that gives no label (an older build) writes none.
    a.round();
    let vault = a.vault.header().vault_id;
    assert!(label_in(&account, vault).is_none());
    let found = engine::find_vaults(&mut b.store).unwrap();
    assert_eq!((found[0].label.as_deref(), found[0].color), (None, None));

    // A password-only vault says it needs no Secret Key.
    let only = Vault::create_password_only(&dir.path().join("p.keycove"), &SecretBytes::from_slice(b"pw"), KdfParams::MINIMUM).unwrap();
    let mut p = Device { vault: only, look: Looks::new("red", "plain", 1), store: account.clone(), state: SyncState::default() };
    p.look.profile = Some(("İş".into(), None));
    let other = p.vault.header().vault_id;
    let snapshot = p.vault.export_snapshot().unwrap();
    p.store.upload(&names::snapshot(other, p.vault.device_id().unwrap()), None, &snapshot).unwrap();
    // Another vault's label alone, with no copy of it: no vault to find, nothing to stop for.
    let stray = VaultId::from_bytes([7; 16]);
    let label = crate::Label { name: "S•y".into(), color: None, changed_at: 1 };
    p.store.upload(&names::label(stray), None, &label.to_json()).unwrap();
    p.state.keep_alongside(vault);
    p.round();
    assert_eq!(label_in(&account, other).unwrap().name, "İ•");
    let found = engine::find_vaults(&mut b.store).unwrap();
    let ids: Vec<VaultId> = found.iter().map(|found| found.vault).collect();
    assert!(ids.contains(&other) && ids.contains(&vault) && !ids.contains(&stray));
    let only = found.iter().find(|found| found.vault == other).unwrap();
    assert_eq!((only.label.as_deref(), only.needs_secret_key), (Some("İ•"), false));

    // What an older build reads: only snapshots name a vault, so the labels change nothing.
    for name in [names::label(vault), names::label(other), names::label(stray)] {
        assert_eq!(names::vault_of(&name), None);
    }
    // B (giving no label, as an older build) keeps P alongside and syncs on past every label.
    b.state.keep_alongside(other);
    let round = b.round();
    assert!(round.others.is_empty() && b.state.checked());
}

// Attachments travel once, as blobs (snapshot version 5).

impl Device {
    /// Adds a file item holding `bytes`; returns its id and the file's.
    fn attach(&mut self, title: &str, bytes: &[u8]) -> (keycove_core::ItemId, String) {
        let id = self.vault.add(Overview::new(ItemKind::Document, title), &Details::default()).unwrap();
        (id, self.vault.attach(id, &format!("{title}.pdf"), bytes).unwrap().id)
    }

    fn snapshot_name(&self) -> String {
        names::snapshot(self.vault.header().vault_id, self.vault.device_id().unwrap())
    }

    fn blob_name(&self, sha: &str) -> String {
        names::blob(self.vault.header().vault_id, sha)
    }

    /// A pre-v5 build's round: merges what it can read and uploads v4 without claiming v5 reads.
    fn old_round(&mut self) {
        let own = self.snapshot_name();
        let prefix = names::prefix(self.vault.header().vault_id);
        for file in self.store.list(&prefix).unwrap() {
            if file.name.ends_with(names::SNAPSHOT) && file.name != own {
                let bytes = self.store.download(&file.id).unwrap();
                if keycove_core::vault::sync::snapshot_version(&bytes).unwrap() <= 4 {
                    self.vault.merge_snapshot(&bytes).unwrap();
                }
            }
        }
        let snapshot = self.vault.export_snapshot_as_older_build().unwrap();
        self.store.upload(&own, None, &snapshot).unwrap();
    }
}

/// File bytes unique per test.
fn pdf(seed: u8, len: usize) -> Vec<u8> {
    (0..len).map(|n| (n as u32 * 7 + seed as u32) as u8).collect()
}

fn version_in(account: &Memory, name: &str) -> u8 {
    keycove_core::vault::sync::snapshot_version(&account.bytes(name)).unwrap()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

#[test]
fn attachments_go_up_once_and_come_down_once() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let mut all = devices(dir.path(), &account, 3);
    let mut c = all.pop().unwrap();
    let mut b = all.pop().unwrap();
    let mut a = all.pop().unwrap();
    a.round();
    b.round();
    c.round();

    let bytes = pdf(1, 300_000);
    let (id, file) = a.attach("Passport", &bytes);
    let before = account.uploads();
    a.round();
    // The blob, then the snapshot that names it.
    assert_eq!(account.uploads(), before + 2);
    let blobs = account.blobs();
    assert_eq!(blobs.len(), 1);
    let blob = account.bytes(&blobs[0]);
    assert!(blob.len() > bytes.len());
    assert_eq!(blobs[0], a.blob_name(&keycove_core::vault::sync::blob_sha256(&blob)));
    // The snapshot is small and holds none of the file.
    let snapshot = account.bytes(&a.snapshot_name());
    assert_eq!(version_in(&account, &a.snapshot_name()), 5);
    assert!(snapshot.len() < 32 * 1024, "{}", snapshot.len());
    assert!(!contains(&snapshot, &blob[blob.len() / 2..blob.len() / 2 + 64]));

    // Each other device fetches it once; none sends it again.
    assert!(b.round().changed);
    c.round();
    for device in [&b, &c] {
        assert_eq!(device.vault.file(id, &file).unwrap().expose(), &bytes[..]);
    }
    assert_eq!(account.downloads_of(&blobs[0]), 2);
    assert_eq!(account.uploads_of(&blobs[0]), 1);
    for device in [&a, &b, &c] {
        assert_eq!(version_in(&account, &device.snapshot_name()), 5);
    }

    // Settled: every device has read every other's latest snapshot.
    a.round();
    b.round();

    // An edit to another item: only snapshots move.
    a.add("Another");
    let uploads = account.uploads();
    a.round();
    assert_eq!(account.uploads(), uploads + 1);
    let downloads = account.downloads();
    b.round();
    // A's snapshot only.
    assert_eq!(account.downloads(), downloads + 1);
    c.round();
    assert_eq!(account.downloads_of(&blobs[0]), 2);
    assert_eq!(account.uploads_of(&blobs[0]), 1);
    assert!(b.titles().contains(&"Another".to_owned()));

    // Blobs name no vault: the account still holds one.
    let found = engine::find_vaults(&mut b.store).unwrap();
    assert_eq!(found.len(), 1);
    assert!(b.round().others.is_empty());
}

#[test]
fn version_4_goes_up_while_an_older_device_syncs() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let mut all = devices(dir.path(), &account, 3);
    let mut old = all.pop().unwrap();
    let mut b = all.pop().unwrap();
    let mut a = all.pop().unwrap();
    // O runs an older build and attaches a file.
    let bytes = pdf(2, 50_000);
    let (id, file) = old.attach("Lease", &bytes);
    old.old_round();
    a.round();
    b.round();
    // A and B read O's file inline and write version 4 (with the file inline) for O.
    assert_eq!(a.vault.file(id, &file).unwrap().expose(), &bytes[..]);
    assert_eq!(a.state.min_peer_version(), Some(4));
    assert_eq!(version_in(&account, &a.snapshot_name()), 4);
    assert_eq!(version_in(&account, &b.snapshot_name()), 4);
    assert!(account.blobs().is_empty());

    // A file added on A reaches O inline.
    let more = pdf(3, 40_000);
    let (more_id, more_file) = a.attach("Deed", &more);
    a.round();
    old.old_round();
    assert_eq!(old.vault.file(more_id, &more_file).unwrap().expose(), &more[..]);
    assert!(account.blobs().is_empty());
    // Both new devices keep writing version 4 while O is there.
    b.round();
    a.round();
    assert_eq!(version_in(&account, &a.snapshot_name()), 4);
    assert_eq!(version_in(&account, &b.snapshot_name()), 4);

    // O is updated: A's and B's v4 snapshots say they read 5, so O writes 5 and uploads blobs;
    // then A and B move to 5 and send none again.
    old.state = SyncState::carried_over();
    old.round();
    assert_eq!(version_in(&account, &old.snapshot_name()), 5);
    assert_eq!(account.blobs().len(), 2);
    a.round();
    b.round();
    assert_eq!(version_in(&account, &a.snapshot_name()), 5);
    assert_eq!(version_in(&account, &b.snapshot_name()), 5);
    for blob in account.blobs() {
        assert_eq!(account.uploads_of(&blob), 1);
    }
}

#[test]
fn files_merged_inline_go_up_as_blobs_once_version_5_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let (mut a, mut old) = two_devices(dir.path(), &account);
    let bytes = pdf(4, 20_000);
    let (id, file) = old.attach("Will", &bytes);
    old.old_round();
    a.round();
    assert_eq!(version_in(&account, &a.snapshot_name()), 4);
    assert_eq!(a.vault.file(id, &file).unwrap().expose(), &bytes[..]);
    // The older device leaves the vault: A is alone, writes 5 and sends the file it got inline.
    account.remove(&old.snapshot_name());
    a.round();
    assert_eq!(version_in(&account, &a.snapshot_name()), 5);
    assert_eq!(a.state.min_peer_version(), None);
    assert_eq!(account.blobs().len(), 1);
}

#[test]
fn a_missing_blob_waits_for_a_later_round() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let (mut a, mut b) = two_devices(dir.path(), &account);
    a.round();
    b.round();
    let bytes = pdf(5, 10_000);
    let (id, file) = a.attach("Visa", &bytes);
    a.round();
    let blob = account.blobs().pop().unwrap();
    let kept = account.bytes(&blob);
    // Not in the account (yet): the round goes through, the file waits, the reference stays.
    account.remove(&blob);
    let round = b.round();
    assert!(round.problem.is_none() && round.changed);
    assert_eq!(b.vault.details(id).unwrap().files.len(), 1);
    assert!(!b.vault.has_file(id, &file));
    assert_eq!(version_in(&account, &b.snapshot_name()), 5);
    let refs = b.vault.blob_refs().unwrap();
    assert!(refs.len() == 1 && !refs[0].held && blob.contains(&refs[0].sha256));
    // B can't send what it doesn't hold.
    assert!(account.blobs().is_empty());

    // A puts it back (its snapshot names it, and it isn't up there), and B fetches it.
    a.round();
    assert_eq!(account.bytes(&blob), kept);
    b.round();
    assert_eq!(b.vault.file(id, &file).unwrap().expose(), &bytes[..]);
}

#[test]
fn a_damaged_blob_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let (mut a, mut b) = two_devices(dir.path(), &account);
    a.round();
    let bytes = pdf(6, 10_000);
    let (id, file) = a.attach("Card", &bytes);
    a.round();
    let blob = account.blobs().pop().unwrap();
    let good = account.bytes(&blob);
    let mut bad = good.clone();
    bad[5000] ^= 0x40;
    account.put(&blob, bad);
    let round = b.round();
    assert!(matches!(round.problem, Some(Error::Vault(keycove_core::Error::Sync(_)))));
    assert!(!b.vault.has_file(id, &file));
    assert_eq!(b.titles(), ["Card"]);
    // The right bytes come later.
    account.put(&blob, good);
    let round = b.round();
    assert!(round.problem.is_none());
    assert_eq!(b.vault.file(id, &file).unwrap().expose(), &bytes[..]);
}

#[test]
fn unnamed_old_blobs_are_cleared_once_every_device_writes_version_5() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let mut all = devices(dir.path(), &account, 3);
    let mut old = all.pop().unwrap();
    let mut b = all.pop().unwrap();
    let mut a = all.pop().unwrap();
    a.round();
    b.round();
    let (id1, f1) = a.attach("One", &pdf(7, 5_000));
    let (id2, f2) = a.attach("Two", &pdf(8, 5_000));
    a.round();
    b.round();
    assert!(b.vault.has_file(id1, &f1) && b.vault.has_file(id2, &f2));
    let named = |device: &Device| -> Vec<String> {
        device.vault.blob_refs().unwrap().into_iter().map(|blob| device.blob_name(&blob.sha256)).collect()
    };
    let both = named(&a);
    assert_eq!(both.len(), 2);

    std::thread::sleep(std::time::Duration::from_millis(5));
    a.vault.detach(id1, &f1).unwrap();
    let left = named(&a);
    let gone = both.iter().find(|name| !left.contains(name)).unwrap().clone();
    // B's snapshot still names it: it stays.
    a.state.last_gc = None;
    a.round();
    assert!(account.names().contains(&gone));
    // Once no snapshot names it, the next clear-up (a day later) deletes it, and only it.
    b.round();
    assert!(account.names().contains(&gone));
    a.round();
    assert!(account.names().contains(&gone), "at most once a day");
    a.state.last_gc = None;
    a.round();
    assert!(!account.names().contains(&gone));
    assert_eq!(account.blobs(), left);

    // A blob younger than a day stays though no snapshot names it.
    account.date("2999-01-01");
    let (id3, f3) = a.attach("Three", &pdf(9, 5_000));
    a.round();
    b.round();
    std::thread::sleep(std::time::Duration::from_millis(5));
    a.vault.detach(id3, &f3).unwrap();
    a.round();
    b.round();
    a.state.last_gc = None;
    b.state.last_gc = None;
    a.round();
    b.round();
    assert_eq!(account.blobs().len(), 2);

    // An old stray blob stays while an older device syncs (its snapshot names no blobs)...
    account.date("2020-01-02");
    let stray = a.blob_name(&"ab".repeat(32));
    a.store.upload(&stray, None, b"stray").unwrap();
    old.old_round();
    a.state.last_gc = None;
    a.round();
    assert_eq!(version_in(&account, &a.snapshot_name()), 4);
    assert!(account.names().contains(&stray));
    // ...and goes once it is updated and every snapshot is version 5 again.
    old.state = SyncState::carried_over();
    old.round();
    b.round();
    a.round();
    assert_eq!(version_in(&account, &a.snapshot_name()), 5);
    a.state.last_gc = None;
    a.round();
    assert!(!account.names().contains(&stray));
    // The named file and the young one are still there.
    assert_eq!(account.blobs().len(), 2);
    assert!(account.blobs().contains(&left[0]));
    assert!(old.vault.has_file(id2, &f2));
}

#[test]
fn a_replayed_older_snapshot_is_still_refused() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let (mut a, mut b) = two_devices(dir.path(), &account);
    a.add("first");
    a.round();
    let older = account.bytes(&a.snapshot_name());
    a.add("second");
    a.round();
    b.round();
    assert_eq!(b.titles(), ["first", "second"]);
    // Someone puts A's older copy back.
    a.store.upload(&a.snapshot_name(), None, &older).unwrap();
    let round = b.round();
    assert!(matches!(round.problem, Some(Error::Vault(keycove_core::Error::Sync(_)))));
    assert_eq!(b.titles(), ["first", "second"]);
}

#[test]
fn a_last_change_takes_its_new_blob_along_before_the_lock() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let (mut a, mut b) = two_devices(dir.path(), &account);
    a.round();
    b.round();
    let bytes = pdf(10, 30_000);
    let (id, file) = a.attach("Last", &bytes);
    let prepared = engine::prepare_flush(&mut a.vault, &a.state).unwrap().unwrap();
    prepared.send(&mut a.store, &mut a.state, &SyncProgress::new()).unwrap();
    assert_eq!(account.blobs().len(), 1);
    assert_eq!(version_in(&account, &a.snapshot_name()), 5);
    assert!(engine::prepare_flush(&mut a.vault, &a.state).unwrap().is_none());
    b.round();
    assert_eq!(b.vault.file(id, &file).unwrap().expose(), &bytes[..]);
    // Nothing left to send: A's next round uploads nothing.
    let uploads = account.uploads();
    a.round();
    assert_eq!(account.uploads(), uploads);

}

#[test]
fn a_last_change_goes_up_as_version_4_while_an_older_device_syncs() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let (mut a, mut old) = two_devices(dir.path(), &account);
    old.old_round();
    a.round();
    let bytes = pdf(11, 30_000);
    let (id, file) = a.attach("Last", &bytes);
    let prepared = engine::prepare_flush(&mut a.vault, &a.state).unwrap().unwrap();
    prepared.send(&mut a.store, &mut a.state, &SyncProgress::new()).unwrap();
    assert_eq!(version_in(&account, &a.snapshot_name()), 4);
    assert!(account.blobs().is_empty());
    old.old_round();
    assert_eq!(old.vault.file(id, &file).unwrap().expose(), &bytes[..]);
}

/// A store that records progress at each blob, reports each blob in two halves, and can fail
/// blob uploads.
struct Watched {
    store: Memory,
    progress: Arc<SyncProgress>,
    seen: Vec<ProgressView>,
    fail_blobs: bool,
}

impl Watched {
    fn note(&mut self) {
        self.seen.push(self.progress.view().expect("a blob moves while the progress shows"));
    }
}

impl Store for Watched {
    fn provider(&self) -> Provider {
        self.store.provider()
    }

    fn account(&self) -> String {
        String::new()
    }

    fn list(&mut self, prefix: &str) -> Result<Vec<RemoteFile>> {
        self.store.list(prefix)
    }

    fn download(&mut self, id: &str) -> Result<Vec<u8>> {
        self.store.download(id)
    }

    fn upload(&mut self, name: &str, existing: Option<&str>, bytes: &[u8]) -> Result<RemoteFile> {
        // Only snapshot, look and label pass here, and nothing shows for them.
        assert!(!name.ends_with(names::BLOB));
        assert_eq!(self.progress.view(), None);
        self.store.upload(name, existing, bytes)
    }

    fn delete(&mut self, id: &str) -> Result<()> {
        self.store.delete(id)
    }

    fn download_with(&mut self, id: &str, progress: &mut dyn FnMut(u64)) -> Result<Vec<u8>> {
        if !id.ends_with(names::BLOB) {
            assert_eq!(self.progress.view(), None);
            return self.store.download(id);
        }
        self.note();
        let bytes = self.store.download(id)?;
        progress(bytes.len() as u64 / 2);
        self.note();
        progress(bytes.len() as u64);
        Ok(bytes)
    }

    fn upload_with(&mut self, name: &str, existing: Option<&str>, bytes: &[u8], progress: &mut dyn FnMut(u64)) -> Result<RemoteFile> {
        assert!(name.ends_with(names::BLOB));
        self.note();
        progress(bytes.len() as u64 / 2);
        self.note();
        if self.fail_blobs {
            return Err(Error::Offline(Provider::ICloud, "dropped".into()));
        }
        let file = self.store.upload(name, existing, bytes)?;
        progress(bytes.len() as u64);
        Ok(file)
    }

    fn take_session_changed(&mut self) -> bool {
        false
    }

    fn session(&self) -> Zeroizing<Vec<u8>> {
        Zeroizing::new(Vec::new())
    }

    fn disconnect(self: Box<Self>) {}
}

#[test]
fn attachments_moving_show_their_progress_and_it_ends_idle() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let (mut a, mut b) = two_devices(dir.path(), &account);
    a.round();
    b.round();
    let progress = Arc::new(SyncProgress::new());
    let watched = |device: &Device| Watched { store: device.store.clone(), progress: progress.clone(), seen: Vec::new(), fail_blobs: false };
    let round = |device: &mut Device, store: &mut Watched| {
        engine::round(store, &mut device.vault, &mut device.look, &mut device.state, &progress)
    };

    // Three files go up: every blob counted, and the bytes in halves.
    for (n, len) in [(20u8, 30_000), (21, 70_000), (22, 5_000)] {
        a.attach(&format!("File {n}"), &pdf(n, len));
    }
    let mut store = watched(&a);
    round(&mut a, &mut store).unwrap();
    assert_eq!(progress.view(), None);
    let total: u64 = account.blobs().iter().map(|name| account.bytes(name).len() as u64).sum();
    let seen = std::mem::take(&mut store.seen);
    assert_eq!(seen.len(), 6);
    assert!(seen.iter().all(|view| view.direction == Direction::Uploading && view.files_total == 3 && view.bytes_total == total));
    assert_eq!(seen.iter().map(|view| view.files_done).collect::<Vec<_>>(), [0, 0, 1, 1, 2, 2]);
    assert_eq!(seen[0].bytes_done, 0);
    assert!(seen[1].bytes_done > 0 && seen.windows(2).all(|pair| pair[0].bytes_done < pair[1].bytes_done));
    assert!(seen[5].bytes_done < total && seen[5].fraction() < 1.);
    assert!(seen[0].text().starts_with("Uploading attachments… ") && seen[0].detail().starts_with("Uploading attachment 1 of 3 · "));

    // B fetches them: the listed sizes make the total.
    let mut store = watched(&b);
    round(&mut b, &mut store).unwrap();
    assert_eq!(progress.view(), None);
    assert_eq!(store.seen.len(), 6);
    assert!(store.seen.iter().all(|view| view.direction == Direction::Downloading && view.files_total == 3 && view.bytes_total == total));
    assert_eq!(store.seen[5].files_done, 2);
    assert!(store.seen[3].detail().starts_with("Downloading attachment 2 of 3 · "));

    // Nothing to move: nothing shows.
    let mut store = watched(&a);
    round(&mut a, &mut store).unwrap();
    assert!(store.seen.is_empty());

    // A round that fails on the way leaves nothing showing.
    a.attach("Broken", &pdf(23, 10_000));
    let mut store = Watched { fail_blobs: true, ..watched(&a) };
    assert!(matches!(round(&mut a, &mut store), Err(Error::Offline(..))));
    assert_eq!(store.seen.len(), 2);
    assert_eq!(store.seen[0].files_total, 1);
    assert_eq!(progress.view(), None);

    // The last change before lock: its blob shows going up, then nothing, also on failure.
    let prepared = engine::prepare_flush(&mut a.vault, &a.state).unwrap().unwrap();
    assert!(prepared.send(&mut store, &mut a.state, &progress).is_err());
    assert_eq!(progress.view(), None);
    let prepared = engine::prepare_flush(&mut a.vault, &a.state).unwrap().unwrap();
    let mut store = watched(&a);
    prepared.send(&mut store, &mut a.state, &progress).unwrap();
    assert_eq!(store.seen.len(), 2);
    assert!(store.seen.iter().all(|view| view.uploading() && view.files_total == 1));
    assert_eq!(progress.view(), None);
    b.round();
    assert_eq!(b.titles().len(), 4);
}
