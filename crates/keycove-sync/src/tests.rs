//! Rounds between real vaults through an account kept in memory.

use crate::engine::{self, LocalLook};
use crate::look::{Look, sha256_hex};
use crate::{Error, Provider, RemoteFile, Result, Store, SyncState, names};
use keycove_core::{Details, ItemKind, Overview, UnlockedVault, Vault, VaultId};
use keycove_crypto::{KdfParams, SecretBytes};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use zeroize::Zeroizing;

/// An account: file name → (modified, bytes), with a clock that ticks on every write.
#[derive(Default)]
struct Account {
    files: BTreeMap<String, (String, Vec<u8>)>,
    clock: u32,
    uploads: usize,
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
        let account = self.0.lock().unwrap();
        account.files.get(id).map(|(_, bytes)| bytes.clone()).ok_or_else(|| Error::Api(Provider::ICloud, 404, id.into()))
    }

    fn upload(&mut self, name: &str, _existing: Option<&str>, bytes: &[u8]) -> Result<RemoteFile> {
        let mut account = self.0.lock().unwrap();
        account.clock += 1;
        account.uploads += 1;
        let modified = format!("2026-12-18T{:02}:{:02}:{:02}.000Z", account.clock / 3600, account.clock / 60 % 60, account.clock % 60);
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

/// A device's look settings and background pictures.
struct Looks {
    look: Option<Look>,
    pictures: HashMap<String, Vec<u8>>,
    adopted: Vec<bool>,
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
        };
        Looks { look: Some(look), pictures: HashMap::new(), adopted: Vec::new() }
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
}

struct Device {
    vault: UnlockedVault,
    look: Looks,
    store: Memory,
    state: SyncState,
}

impl Device {
    fn round(&mut self) -> engine::Round {
        engine::round(&mut self.store, &mut self.vault, &mut self.look, &mut self.state).unwrap()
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

/// A new vault on one device and the same vault joined on another, both on `account`.
fn two_devices(dir: &std::path::Path, account: &Memory) -> (Device, Device) {
    let password = SecretBytes::from_slice(b"correct horse");
    let (mut vault, secret_key) = Vault::create_with(&dir.join("a.keycove"), &password, KdfParams::MINIMUM).unwrap();
    let snapshot = vault.export_snapshot().unwrap();
    let joined = Vault::join(&dir.join("b.keycove"), &snapshot, &password, &secret_key).unwrap();
    let device = |vault, look| Device { vault, look, store: account.clone(), state: SyncState::default() };
    (device(vault, Looks::new("rose", "photo:dusk", 100)), device(joined, Looks::new("green", "ocean", 500)))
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

    // The other way.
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
    engine::round(&mut a.store, &mut a.vault, &mut a.look, &mut restarted).unwrap();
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
    // B already took the vault's look once (an older Keycove): its untouched choice goes up.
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
    // Put there by hand, as by a device of that vault before the reset.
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
    // Read from the snapshot without its credentials: a two-secret vault of a non-empty size.
    assert!(only.needs_secret_key);
    assert!(only.size > 0);
    assert!(!stopped.changed && !b.state.checked());
    assert!(engine::prepare_flush(&mut b.vault, &b.state).unwrap().is_none());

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
fn a_last_change_goes_up_before_the_lock() {
    let dir = tempfile::tempdir().unwrap();
    let account = Memory::default();
    let (mut a, mut b) = two_devices(dir.path(), &account);
    assert!(engine::prepare_flush(&mut a.vault, &a.state).unwrap().is_none());
    a.round();
    assert!(engine::prepare_flush(&mut a.vault, &a.state).unwrap().is_none());
    a.add("just before locking");
    let prepared = engine::prepare_flush(&mut a.vault, &a.state).unwrap().unwrap();
    prepared.send(&mut a.store, &mut a.state).unwrap();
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
