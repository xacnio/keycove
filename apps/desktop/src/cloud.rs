// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Per-profile sync sign-in and state. Rounds themselves live in `keycove_sync::engine`.

use keycove_drive::Connect;
use keycove_sync::{Provider, Store, SyncState};
use std::path::{Path, PathBuf};

/// First line is the provider id, the session follows.
fn session_path(dir: &Path) -> PathBuf {
    dir.join("sync.session")
}

/// Pre-provider-choice Google tokens.
fn legacy_path(dir: &Path) -> PathBuf {
    dir.join("drive.token")
}

/// Sealed like the Secret Key.
pub fn load(dir: &Path) -> Option<Box<dyn Store>> {
    let (store, resave) = match std::fs::read(session_path(dir)) {
        Ok(protected) => {
            let plain = crate::platform::unprotect(&protected).ok()?;
            (decode(plain.expose())?, crate::platform::is_unprotected(&protected))
        }
        // Legacy file held only Google tokens: migrate it.
        Err(_) => {
            let protected = std::fs::read(legacy_path(dir)).ok()?;
            let plain = crate::platform::unprotect(&protected).ok()?;
            (Provider::Google.restore(plain.expose())?, true)
        }
    };
    if resave && save(dir, store.as_ref()).is_ok() {
        let _ = std::fs::remove_file(legacy_path(dir));
    }
    Some(store)
}

pub fn save(dir: &Path, store: &dyn Store) -> Result<(), String> {
    let protected = crate::platform::protect(&encode(store))?;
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

pub fn save_pin(dir: &Path, pin: &str) {
    let _ = crate::store::write_private(&pin_path(dir), pin.as_bytes());
}

pub fn forget_pin(dir: &Path) {
    let _ = std::fs::remove_file(pin_path(dir));
}

/// True when `store` reaches another account than the one last synced with.
pub fn is_other_account(dir: &Path, store: &dyn Store) -> bool {
    match (load_pin(dir), keycove_sync::account_pin(store)) {
        (Some(kept), Some(now)) => kept != now,
        _ => false,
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
