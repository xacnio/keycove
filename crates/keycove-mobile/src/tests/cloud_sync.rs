//! Sync through the FFI: a store and a look written outside Rust, as the apps write theirs.

use super::serial;
use crate::*;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// An account kept in memory, standing in for the iPhone's CloudKit store.
#[derive(Default)]
struct Account {
    files: Mutex<BTreeMap<String, (String, Vec<u8>)>>,
}

impl RemoteStore for Account {
    fn provider(&self) -> SyncProvider {
        SyncProvider::ICloud
    }

    fn account(&self) -> String {
        String::new()
    }

    fn list(&self, prefix: String) -> std::result::Result<Vec<RemoteFile>, StoreError> {
        let files = self.files.lock().unwrap();
        Ok(files
            .iter()
            .filter(|(name, _)| name.starts_with(&prefix))
            .map(|(name, (modified, bytes))| RemoteFile { id: name.clone(), name: name.clone(), modified: modified.clone(), size: bytes.len() as u64 })
            .collect())
    }

    fn download(&self, id: String) -> std::result::Result<Vec<u8>, StoreError> {
        let files = self.files.lock().unwrap();
        files.get(&id).map(|(_, bytes)| bytes.clone()).ok_or(StoreError::Api { status: 404, detail: id })
    }

    fn upload(&self, name: String, _existing: Option<String>, bytes: Vec<u8>) -> std::result::Result<RemoteFile, StoreError> {
        let mut files = self.files.lock().unwrap();
        let modified = format!("2026-12-18T00:00:{:02}.000Z", files.len());
        files.insert(name.clone(), (modified.clone(), bytes.clone()));
        Ok(RemoteFile { id: name.clone(), name, modified, size: bytes.len() as u64 })
    }

    fn delete(&self, id: String) -> std::result::Result<(), StoreError> {
        self.files.lock().unwrap().remove(&id);
        Ok(())
    }

    fn session(&self) -> Option<Vec<u8>> {
        None
    }

    fn take_session_changed(&self) -> bool {
        false
    }

    fn disconnect(&self) {}
}

struct Looks(Mutex<SyncLook>);

impl LookHost for Looks {
    fn current(&self) -> Option<SyncLook> {
        Some(self.0.lock().unwrap().clone())
    }

    fn picture(&self, _name: String) -> Option<Vec<u8>> {
        None
    }

    fn save_picture(&self, _name: String, _bytes: Vec<u8>) -> bool {
        false
    }

    fn adopt(&self, look: SyncLook, _picture_ready: bool) {
        *self.0.lock().unwrap() = look;
    }

    fn mark_changed(&self, changed_at: i64) {
        self.0.lock().unwrap().changed_at = changed_at;
    }
}

#[test]
fn syncs_the_held_vault_through_a_foreign_store() {
    let _serial = serial();
    lock();
    let dir = std::env::temp_dir().join(format!("keycove-mobile-sync-{}", ItemId::generate().unwrap()));
    start(dir.to_string_lossy().into_owned(), "en".into());
    create_vault(b"master password".to_vec()).unwrap();
    let vault = vault_id().unwrap();

    let account = Arc::new(Account::default());
    let look = SyncLook {
        accent: "rose".into(),
        wallpaper: "photo:dusk".into(),
        changed_at: 7,
        picture_sha256: None,
        picture_blur: Some(10),
        picture_dim: Some(50),
        hidden_kinds: None,
    };
    let engine = SyncEngine::new(None, Arc::new(Looks(Mutex::new(look))));
    assert!(matches!(engine.round(), Err(SyncError::NotConnected)));
    engine.connect(account.clone());
    let round = engine.round().unwrap();
    assert!(round.others.is_empty() && round.devices == 0 && round.merge_problem.is_none());
    let names: Vec<String> = account.files.lock().unwrap().keys().cloned().collect();
    assert_eq!(names, [format!("kc-{vault}-{}.kcsnap", device_id().unwrap()), format!("kc-{vault}-look.kclook")]);
    assert!(engine.last_sync().is_some() && engine.take_session().is_none());

    // A change goes up before the lock, with the vault locked by then.
    let state = engine.state();
    assert!(engine.clone().prepare_flush().unwrap().is_none());
    save_login(LoginInput {
        id: None,
        title: "Example".into(),
        username: "ada@example.com".into(),
        password: "pw".into(),
        url: None,
        package_name: None,
        app_name: None,
        notes: None,
        totp: None,
    })
    .unwrap();
    let pending = engine.clone().prepare_flush().unwrap().unwrap();
    lock();
    pending.send().unwrap();
    assert!(matches!(engine.round(), Err(SyncError::Locked)));

    // The kept state carries over to the next start.
    let restarted = SyncEngine::new(Some(state), Arc::new(Looks(Mutex::new(current_look()))));
    restarted.resume(account.clone());
    assert_eq!(restarted.last_sync(), engine.last_sync());

    let found = find_vaults(account.clone()).unwrap();
    assert_eq!((found.len(), found[0].vault_id.as_str(), found[0].devices), (1, vault.as_str(), 1));
    engine.keep_this_vault(vec!["not an id".into()]).unwrap();
    engine.disconnect();
    assert!(!engine.is_connected() && engine.last_sync().is_none());
    let _ = std::fs::remove_dir_all(dir);
}

fn current_look() -> SyncLook {
    SyncLook {
        accent: "rose".into(),
        wallpaper: "photo:dusk".into(),
        changed_at: 0,
        picture_sha256: None,
        picture_blur: None,
        picture_dim: None,
        hidden_kinds: None,
    }
}

#[test]
fn old_prefs_and_sessions_carry_over() {
    let state = migrate_sync_state(LegacySyncPrefs {
        provider: Some("google".into()),
        seen: Some(r#"{"a":"b"}"#.into()),
        uploaded: None,
        last_sync: Some(5),
        look_seen: None,
        look_remote: None,
        look_remote_changed_at: Some(-1),
        look_remote_sha: None,
    });
    let engine = SyncEngine::new(Some(state), Arc::new(Looks(Mutex::new(current_look()))));
    assert_eq!(engine.last_sync(), Some(5));

    let session = icloud_session_from_token("a+b/c==".into()).unwrap();
    let store = icloud_store(session.clone()).unwrap();
    assert_eq!((store.provider(), store.session()), (SyncProvider::ICloud, Some(session)));
    assert!(icloud_session_from_token(String::new()).is_none() && icloud_store(b"{}".to_vec()).is_none());
    assert_eq!(sync_provider_from_id(sync_provider_id(SyncProvider::Google)), Some(SyncProvider::Google));
}
