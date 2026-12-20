//! What sync keeps on the desktop between runs: the sealed sign-in of the provider the person
//! connected, and how far the rounds got. The rounds themselves are `keycove_sync::engine`'s
//! (`docs/sync.md`).
//!
//! Each profile keeps its own, in its folder (`dir`, from `store::profile_dir` when its vault
//! opened: a round still running after a switch writes to the profile it belongs to).

use keycove_drive::Connect;
use keycove_sync::{Provider, Store, SyncState};
use std::path::{Path, PathBuf};

/// The sealed sign-in: the provider's id on the first line, its session after it.
fn session_path(dir: &Path) -> PathBuf {
    dir.join("sync.session")
}

/// Where Google tokens were kept before there was a choice of provider.
fn legacy_path(dir: &Path) -> PathBuf {
    dir.join("drive.token")
}

/// The saved sign-in, if any. Sealed like the Secret Key.
pub fn load(dir: &Path) -> Option<Box<dyn Store>> {
    let (store, resave) = match std::fs::read(session_path(dir)) {
        Ok(protected) => {
            let plain = crate::platform::unprotect(&protected).ok()?;
            (decode(plain.expose())?, crate::platform::is_unprotected(&protected))
        }
        // An older Keycove kept the Google tokens alone: they move into the new file.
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

/// Drops the sign-in and the sync state.
pub fn forget(dir: &Path) {
    let _ = std::fs::remove_file(session_path(dir));
    let _ = std::fs::remove_file(legacy_path(dir));
    let _ = std::fs::remove_file(state_path(dir));
}

/// The account as the person knows it: "Google Drive · name@gmail.com", "iCloud".
pub fn label(provider: Provider, account: &str) -> String {
    if account.is_empty() {
        provider.name().to_owned()
    } else {
        format!("{} · {account}", provider.name())
    }
}

/// How far the rounds got (`keycove_sync::SyncState`). Nothing secret: file ids and times.
fn state_path(dir: &Path) -> PathBuf {
    dir.join("sync.state")
}

/// The kept sync state. A device connected before it was kept carries on without joining again.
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
        // What an older Keycove kept for Google: the tokens alone, as `load` migrates them.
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
