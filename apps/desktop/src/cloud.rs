// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Per-profile sync sign-in and state. Rounds themselves live in `keycove_sync::engine`.

use crate::store;
use keycove_crypto::Key;
use keycove_drive::Connect;
use keycove_sync::{Provider, Store, SyncState};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// Bumped per profile when its account or vault changes: a pre-lock upload that started before must
/// not write its session and state back over the change.
static CONNECTIONS: Mutex<BTreeMap<PathBuf, u64>> = Mutex::new(BTreeMap::new());
/// Held by the pre-lock upload, so deleting the cloud copy can wait for it.
pub static FLUSH: Mutex<()> = Mutex::new(());

fn connections() -> MutexGuard<'static, BTreeMap<PathBuf, u64>> {
    CONNECTIONS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn connection(dir: &Path) -> u64 {
    connections().get(dir).copied().unwrap_or_default()
}

pub fn renew_connection(dir: &Path) {
    *connections().entry(dir.to_owned()).or_default() += 1;
}

/// Runs `work` only while `connection` is still the profile's; a change waits for it to end.
pub fn if_connected(dir: &Path, connection: u64, work: impl FnOnce()) {
    let connections = connections();
    if connections.get(dir).copied().unwrap_or_default() == connection {
        work();
    }
}

/// First line is the provider id, the session follows.
fn session_path(dir: &Path) -> PathBuf {
    dir.join("sync.session")
}

/// Pre-provider-choice Google tokens.
fn legacy_path(dir: &Path) -> PathBuf {
    dir.join("drive.token")
}

/// Sealed like the Secret Key, and with the vault's own `key`: a locked vault's sign-in is no
/// other program's to use.
pub fn load(dir: &Path, key: &Key) -> Option<Box<dyn Store>> {
    let (store, resave) = match std::fs::read(session_path(dir)) {
        Ok(protected) => {
            let (plain, old) = store::unprotect_with(key, &protected).ok()?;
            (decode(plain.expose())?, old)
        }
        // Legacy file held only Google tokens: migrate it.
        Err(_) => {
            let protected = std::fs::read(legacy_path(dir)).ok()?;
            let plain = crate::platform::unprotect(&protected).ok()?;
            (Provider::Google.restore(plain.expose())?, true)
        }
    };
    if resave && save(dir, store.as_ref(), key).is_ok() {
        let _ = std::fs::remove_file(legacy_path(dir));
    }
    Some(store)
}

/// A sign-in is kept; whether it still opens takes the vault.
pub fn is_connected(dir: &Path) -> bool {
    session_path(dir).exists() || legacy_path(dir).exists()
}

/// The vault got new keys.
pub fn reseal(dir: &Path, old: &Key, new: &Key) {
    store::reseal(&[session_path(dir)], old, new);
}

pub fn save(dir: &Path, store: &dyn Store, key: &Key) -> Result<(), String> {
    let protected = store::protect_with(key, &encode(store))?;
    crate::store::write_private(&session_path(dir), &protected)
}

fn encode(store: &dyn Store) -> zeroize::Zeroizing<Vec<u8>> {
    let session = store.session();
    let mut plain = zeroize::Zeroizing::new(Vec::with_capacity(session.len() + 8));
    plain.extend_from_slice(store.provider().id().as_bytes());
    plain.push(b'\n');
    plain.extend_from_slice(&session);
    plain
}

fn decode(plain: &[u8]) -> Option<Box<dyn Store>> {
    let line = plain.iter().position(|byte| *byte == b'\n')?;
    Provider::from_id(std::str::from_utf8(&plain[..line]).ok()?)?.restore(&plain[line + 1..])
}

pub fn forget(dir: &Path) {
    renew_connection(dir);
    let _ = std::fs::remove_file(session_path(dir));
    let _ = std::fs::remove_file(legacy_path(dir));
    let _ = std::fs::remove_file(state_path(dir));
}

/// Fingerprint of the account last synced with (`keycove_sync::account_pin`). Outlives an expired
/// session, so signing in again can notice another account; disconnecting drops it.
fn pin_path(dir: &Path) -> PathBuf {
    dir.join("account.pin")
}

pub fn load_pin(dir: &Path) -> Option<String> {
    std::fs::read_to_string(pin_path(dir)).ok().map(|pin| pin.trim().to_owned()).filter(|pin| !pin.is_empty())
}

/// There while the pin comes from the last sign-in alone. If another account's link turns up, such a
/// pin may be the wrong one; a pin that a later sign-in matched is the user's.
fn new_pin_path(dir: &Path) -> PathBuf {
    dir.join("account.new")
}

pub fn save_pin(dir: &Path, pin: &str) {
    if load_pin(dir).as_deref() == Some(pin) {
        let _ = std::fs::remove_file(new_pin_path(dir));
        return;
    }
    let _ = crate::store::write_private(&new_pin_path(dir), b"");
    let _ = crate::store::write_private(&pin_path(dir), pin.as_bytes());
}

pub fn forget_pin(dir: &Path) {
    let _ = std::fs::remove_file(pin_path(dir));
    let _ = std::fs::remove_file(new_pin_path(dir));
}

/// Two accounts answered one sign-in: forgets the pin unless it was there before.
pub fn doubt_pin(dir: &Path) {
    if new_pin_path(dir).exists() {
        forget_pin(dir);
    }
}

/// What to ask before a store just signed in to gets the vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountDoubt {
    /// Not the account last synced with.
    Other,
    /// Nothing to compare with, and Apple's answer comes as a link anyone could have sent.
    First,
}

pub fn account_doubt(dir: &Path, store: &dyn Store) -> Option<AccountDoubt> {
    match (load_pin(dir), keycove_sync::account_pin(store)) {
        (Some(kept), Some(now)) => (kept != now).then_some(AccountDoubt::Other),
        _ => (store.provider() == Provider::ICloud).then_some(AccountDoubt::First),
    }
}

pub fn label(provider: Provider, account: &str) -> String {
    if account.is_empty() {
        provider.name().to_owned()
    } else {
        format!("{} · {account}", provider.name())
    }
}

/// Not secret: file ids and times.
fn state_path(dir: &Path) -> PathBuf {
    dir.join("sync.state")
}

/// A device connected before state was kept carries on without joining again.
pub fn load_state(dir: &Path, connected: bool) -> SyncState {
    match std::fs::read(state_path(dir)) {
        Ok(bytes) => SyncState::from_bytes(&bytes),
        Err(_) if connected => SyncState::carried_over(),
        Err(_) => SyncState::default(),
    }
}

pub fn save_state(dir: &Path, state: &SyncState) {
    let _ = crate::store::write_private(&state_path(dir), &state.to_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_upload_from_before_a_change_writes_nothing() {
        let dir = Path::new("cloud-connection-test");
        let before = connection(dir);
        let mut wrote = 0;
        if_connected(dir, before, || wrote += 1);
        renew_connection(dir);
        if_connected(dir, before, || wrote += 1);
        assert_eq!(wrote, 1);
    }

    #[test]
    fn only_an_unproven_pin_is_dropped() {
        let folder = std::env::temp_dir().join(format!("keycove-account-pin-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let dir = folder.as_path();
        let icloud = |user: &str| Provider::ICloud.restore(format!(r#"{{"token":"t","user":"{user}"}}"#).as_bytes()).unwrap();
        let (mine, theirs) = (icloud("mine"), icloud("theirs"));
        assert_eq!(account_doubt(dir, mine.as_ref()), Some(AccountDoubt::First));
        let pin = keycove_sync::account_pin(mine.as_ref()).unwrap();
        save_pin(dir, &pin);
        assert_eq!(account_doubt(dir, mine.as_ref()), None);
        assert_eq!(account_doubt(dir, theirs.as_ref()), Some(AccountDoubt::Other));
        doubt_pin(dir);
        assert_eq!(load_pin(dir), None);
        save_pin(dir, &pin);
        save_pin(dir, &pin);
        doubt_pin(dir);
        assert_eq!(load_pin(dir), Some(pin));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn sessions_keep_their_provider() {
        let icloud = Provider::ICloud.restore(br#"{"token":"t"}"#).unwrap();
        let back = decode(&encode(icloud.as_ref())).unwrap();
        assert_eq!(back.provider(), Provider::ICloud);
        assert_eq!(back.session(), icloud.session());
        let tokens = br#"{"access":"a","refresh":"r","expires_at":0,"email":"me@example.com"}"#;
        let google = Provider::Google.restore(tokens).unwrap();
        let back = decode(&encode(google.as_ref())).unwrap();
        assert_eq!((back.provider(), back.account().as_str()), (Provider::Google, "me@example.com"));
        assert!(decode(b"dropbox\n{}").is_none());
        assert!(decode(tokens).is_none());
        assert_eq!(label(Provider::Google, "me@example.com"), "Google Drive · me@example.com");
        assert_eq!(label(Provider::Google, ""), "Google Drive");
        assert_eq!(label(Provider::ICloud, ""), "iCloud");
    }
}
