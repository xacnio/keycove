//! What sync remembers between rounds and runs, kept by the app as bytes ([`SyncState::to_bytes`]).
//!
//! Nothing in it is secret (file ids and times, a fingerprint, the look), but it says which
//! files exist; apps keep it next to the stored session.

use crate::label::Label;
use crate::look::Look;
use crate::Provider;
use base64::Engine as _;
use keycove_core::VaultId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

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
    /// Other vaults the person keeps in the same account next to this one (another profile's
    /// vault, on this device or another): a round passes them by instead of stopping.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) alongside: BTreeSet<String>,
    /// This device's profile label (masked name and colour) as last written to the account, or
    /// found there when this device first had one: a later rename or recolour here goes up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) label: Option<Label>,
    /// The other devices' snapshots as last read: file id → their version and the blobs they
    /// name. Says which snapshot version this device may write ([`SyncState::min_peer_version`])
    /// and which blobs no device needs any more.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) peers: BTreeMap<String, Peer>,
    /// The lowest snapshot version the other devices read, by their latest snapshots at the last
    /// round (a version-4 snapshot of a build that reads 5 says so); `None` when there were none.
    /// Below 5, this device writes version 4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) peer_min_version: Option<u8>,
    /// The version of the snapshot this device last uploaded; `None` from builds that only wrote
    /// version 4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) uploaded_version: Option<u8>,
    /// The blobs the snapshot last uploaded names (version 5).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) uploaded_blobs: BTreeSet<String>,
    /// The vault's blobs in the account, as last listed and uploaded since: what a last upload
    /// before the lock needn't send.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) blobs_up: BTreeSet<String>,
    /// Unix ms of the last time this device cleared blobs no snapshot names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) last_gc: Option<i64>,
    /// A round looked at the account in this run and found no other vault, so a copy may go up
    /// on its own (before the lock). Not kept: another vault may turn up meanwhile.
    #[serde(skip)]
    pub(crate) checked: bool,
}

/// Another device's snapshot as last read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Peer {
    /// Its `modified` when read.
    pub(crate) modified: String,
    /// Its snapshot version (0: not a snapshot this build reads).
    pub(crate) version: u8,
    /// The newest version its writer reads (see `MergeReport::reads`); its own version when it
    /// didn't say.
    #[serde(default)]
    pub(crate) reads: u8,
    /// The blobs it names (version 5); `None` when it didn't open, so they aren't known.
    #[serde(default)]
    pub(crate) blobs: Option<BTreeSet<String>>,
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

    /// Keeps `vault` next to this one in the account from now on: rounds no longer stop for it.
    pub fn keep_alongside(&mut self, vault: VaultId) {
        self.alongside.insert(vault.to_string());
    }

    /// Whether rounds pass `vault` by (see [`SyncState::keep_alongside`]).
    pub fn is_alongside(&self, vault: VaultId) -> bool {
        self.alongside.contains(&vault.to_string())
    }

    /// Whether the snapshot last uploaded had this fingerprint.
    pub fn is_uploaded(&self, fingerprint: &[u8; 32]) -> bool {
        self.uploaded.as_deref() == Some(hex(fingerprint).as_str())
    }

    pub(crate) fn mark_uploaded(&mut self, fingerprint: &[u8; 32]) {
        self.uploaded = Some(hex(fingerprint));
    }

    /// The lowest snapshot version the vault's other devices read, by their latest snapshots
    /// (`None`: no other device). This device writes version 5 only when it is 5 or there is none.
    pub fn min_peer_version(&self) -> Option<u8> {
        self.peer_min_version
    }

    /// The snapshot version this device writes now: 5 once every other device's latest snapshot
    /// is, 4 (which every build reads) while one isn't.
    pub fn snapshot_version(&self) -> u8 {
        use keycove_core::vault::sync::{INLINE_VERSION, LATEST_VERSION};
        match self.peer_min_version {
            Some(version) if version < LATEST_VERSION => INLINE_VERSION,
            _ => LATEST_VERSION,
        }
    }

    pub(crate) fn mark_uploaded_as(&mut self, fingerprint: &[u8; 32], version: u8, blobs: BTreeSet<String>) {
        self.mark_uploaded(fingerprint);
        self.uploaded_version = Some(version);
        self.uploaded_blobs = blobs;
    }

    /// Whether the snapshot last uploaded was in `version` (builds before version 5 wrote 4).
    pub(crate) fn uploaded_as(&self, version: u8) -> bool {
        self.uploaded_version.unwrap_or(keycove_core::vault::sync::INLINE_VERSION) == version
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
            alongside: BTreeSet::new(),
            label: None,
            ..SyncState::default()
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
    fn reads_the_state_older_builds_kept() {
        let fingerprint = [3; 32];
        let older = format!(r#"{{"provider":"google","vault":null,"seen":{{"f":"2026-01-01T00:00:00.000Z"}},"uploaded":"{}","last_sync":5,"look_seen":null,"look_remote":null,"look_joined":true}}"#, hex(&fingerprint));
        let state = SyncState::from_bytes(older.as_bytes());
        assert!(state.is_uploaded(&fingerprint) && state.look_joined);
        // Those builds wrote version 4 and knew no other device's version yet.
        assert!(state.uploaded_as(4) && !state.uploaded_as(5));
        assert!(state.peers.is_empty() && state.min_peer_version().is_none());
        assert_eq!(state.snapshot_version(), 5);

        let mut state = state;
        state.peers.insert("f".into(), Peer { modified: "m".into(), version: 4, reads: 4, blobs: None });
        state.peer_min_version = Some(4);
        state.mark_uploaded_as(&fingerprint, 4, BTreeSet::new());
        state.last_gc = Some(9);
        let back = SyncState::from_bytes(&state.to_bytes());
        assert_eq!(back, state);
        assert_eq!(back.snapshot_version(), 4);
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
