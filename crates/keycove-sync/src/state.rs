//! What sync remembers between rounds and runs, kept by the app as bytes ([`SyncState::to_bytes`]).
//!
//! Nothing in it is secret (file ids and times, a fingerprint, the look), but it says which
//! files exist; apps keep it next to the stored session.

use crate::look::Look;
use crate::Provider;
use base64::Engine as _;
use keycove_core::VaultId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How far the rounds got with one vault through one provider.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncState {
    /// The provider and vault the rest belongs to; set by the first round. A round with another
    /// one starts over (a new connection, or another vault took this one's place).
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    vault: Option<String>,
    /// Snapshot file id → its modified time when last merged.
    #[serde(default)]
    pub(crate) seen: BTreeMap<String, String>,
    /// The fingerprint of the snapshot last uploaded, in hex.
    #[serde(default)]
    pub(crate) uploaded: Option<String>,
    /// Unix ms of the last round that went through.
    #[serde(default)]
    pub(crate) last_sync: Option<i64>,
    /// The look file's modified time when last read or written.
    #[serde(default)]
    pub(crate) look_seen: Option<String>,
    /// The look in the cloud as last read or written, kept while its file stays unchanged.
    #[serde(default)]
    pub(crate) look_remote: Option<Look>,
    /// This device has taken or given the vault's look since it connected. Until then it is
    /// joining, and takes the look the vault's other devices share.
    #[serde(default)]
    pub(crate) look_joined: bool,
    /// A round looked at the account in this run and found no other vault, so a copy may go up
    /// on its own (before the lock). Not kept: another vault may turn up meanwhile.
    #[serde(skip)]
    pub(crate) checked: bool,
}

impl SyncState {
    /// The state kept earlier; a fresh one for missing or unreadable bytes.
    pub fn from_bytes(bytes: &[u8]) -> SyncState {
        serde_json::from_slice(bytes).unwrap_or_default()
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// For a device that synced before this state was kept: it has seen the vault's look, so it
    /// doesn't take the cloud's as a joining device would.
    pub fn carried_over() -> SyncState {
        SyncState { look_joined: true, ..SyncState::default() }
    }

    /// Makes the state this provider's and vault's, starting over if it was another's.
    pub(crate) fn bind(&mut self, provider: Provider, vault: VaultId) {
        let (provider, vault) = (provider.id().to_owned(), vault.to_string());
        if self.provider.as_ref().is_some_and(|known| *known != provider) || self.vault.as_ref().is_some_and(|known| *known != vault) {
            *self = SyncState::default();
        }
        self.provider = Some(provider);
        self.vault = Some(vault);
    }

    /// Whether the snapshot last uploaded had this fingerprint.
    pub fn is_uploaded(&self, fingerprint: &[u8; 32]) -> bool {
        self.uploaded.as_deref() == Some(hex(fingerprint).as_str())
    }

    pub(crate) fn mark_uploaded(&mut self, fingerprint: &[u8; 32]) {
        self.uploaded = Some(hex(fingerprint));
    }

    /// When the last round went through (Unix ms).
    pub fn last_sync(&self) -> Option<i64> {
        self.last_sync
    }

    /// The `changed_at` of the look in the cloud; `None` until a round has looked. A local
    /// change after it is still to go up.
    pub fn look_synced_at(&self) -> Option<i64> {
        self.look_remote.as_ref().map(|look| look.changed_at)
    }

    /// A round found no other vault in the account during this run.
    pub fn checked(&self) -> bool {
        self.checked
    }

    /// The state from the prefs the phone apps kept before the engine (`drive_seen`, …).
    pub fn from_legacy(legacy: Legacy) -> SyncState {
        let seen = legacy
            .seen
            .and_then(|json| serde_json::from_str::<BTreeMap<String, String>>(&json).ok())
            .unwrap_or_default();
        let uploaded = legacy
            .uploaded
            .and_then(|text| base64::engine::general_purpose::STANDARD.decode(text).ok())
            .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
            .map(|fingerprint| hex(&fingerprint));
        // The look file as last read, with what an upload since then changed.
        let look_remote = legacy.look_remote.and_then(|json| Look::parse(json.as_bytes())).map(|mut look| {
            if let Some(changed_at) = legacy.look_remote_changed_at.filter(|at| *at >= 0) {
                look.changed_at = changed_at;
            }
            if legacy.look_remote_sha.is_some() {
                look.picture_sha256 = legacy.look_remote_sha;
            }
            look
        });
        SyncState {
            provider: legacy.provider.filter(|id| Provider::from_id(id).is_some()),
            vault: None,
            seen,
            uploaded,
            last_sync: legacy.last_sync.filter(|at| *at > 0),
            look_joined: legacy.look_seen.is_some(),
            // Without the look it read, the file is read again.
            look_seen: legacy.look_seen.filter(|_| look_remote.is_some()),
            look_remote,
            checked: false,
        }
    }
}

/// The phone apps' sync prefs from before the engine, each as stored (missing ones `None`).
#[derive(Debug, Clone, Default)]
pub struct Legacy {
    /// `sync_provider`.
    pub provider: Option<String>,
    /// `drive_seen`: JSON, file id → modified.
    pub seen: Option<String>,
    /// `drive_uploaded`: the fingerprint in base64.
    pub uploaded: Option<String>,
    /// `drive_last_sync`: Unix ms, 0 for never.
    pub last_sync: Option<i64>,
    /// `look_seen`: the look file's modified time.
    pub look_seen: Option<String>,
    /// `look_remote`: the look file's JSON as last read.
    pub look_remote: Option<String>,
    /// `look_remote_changed_at`, -1 for none.
    pub look_remote_changed_at: Option<i64>,
    /// `look_remote_sha`.
    pub look_remote_sha: Option<String>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_forgives_bad_bytes() {
        let mut state = SyncState::carried_over();
        state.seen.insert("id".into(), "2026-12-18T03:21:56.599Z".into());
        state.uploaded = Some(hex(&[7; 32]));
        state.checked = true;
        let back = SyncState::from_bytes(&state.to_bytes());
        assert!(back.is_uploaded(&[7; 32]) && !back.is_uploaded(&[8; 32]));
        assert_eq!(back.seen, state.seen);
        assert!(back.look_joined && !back.checked);
        assert_eq!(SyncState::from_bytes(b"not json"), SyncState::default());
        assert_eq!(SyncState::from_bytes(b"{}"), SyncState::default());
    }

    #[test]
    fn starts_over_for_another_provider_or_vault() {
        let (one, two) = (VaultId::from_bytes([1; 16]), VaultId::from_bytes([2; 16]));
        let mut state = SyncState::carried_over();
        state.bind(Provider::Google, one);
        state.seen.insert("a".into(), "b".into());
        state.bind(Provider::Google, one);
        assert_eq!(state.seen.len(), 1);
        state.bind(Provider::ICloud, one);
        assert!(state.seen.is_empty() && !state.look_joined);
        state.seen.insert("a".into(), "b".into());
        state.bind(Provider::ICloud, two);
        assert!(state.seen.is_empty());
    }

    #[test]
    fn takes_over_the_old_phone_prefs() {
        let fingerprint = [0xab; 32];
        let state = SyncState::from_legacy(Legacy {
            provider: Some("icloud".into()),
            seen: Some(r#"{"file-1":"2026-01-01T00:00:00.000Z"}"#.into()),
            uploaded: Some(base64::engine::general_purpose::STANDARD.encode(fingerprint)),
            last_sync: Some(1_797_564_116_599),
            look_seen: Some("2026-01-02T00:00:00.000Z".into()),
            look_remote: Some(r#"{"accent":"rose","wallpaper":"custom:b.jpg","changed_at":5,"picture_sha256":null}"#.into()),
            look_remote_changed_at: Some(9),
            look_remote_sha: Some("ab01".into()),
        });
        assert_eq!(state.provider.as_deref(), Some("icloud"));
        assert_eq!(state.seen.get("file-1").map(String::as_str), Some("2026-01-01T00:00:00.000Z"));
        assert!(state.is_uploaded(&fingerprint));
        assert_eq!(state.last_sync(), Some(1_797_564_116_599));
        assert!(state.look_joined);
        assert_eq!(state.look_seen.as_deref(), Some("2026-01-02T00:00:00.000Z"));
        let look = state.look_remote.unwrap();
        assert_eq!((look.accent.as_str(), look.changed_at, look.picture_sha256.as_deref()), ("rose", 9, Some("ab01")));

        // Never synced the look: joining, as before.
        let fresh = SyncState::from_legacy(Legacy { last_sync: Some(0), uploaded: Some("short".into()), ..Legacy::default() });
        assert_eq!(fresh, SyncState::default());
        // Uploaded a look but never read one: read the file again, but not as a joining device.
        let uploaded = SyncState::from_legacy(Legacy { look_seen: Some("x".into()), ..Legacy::default() });
        assert!(uploaded.look_joined && uploaded.look_seen.is_none());
    }
}
