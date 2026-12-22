// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sync state between rounds and runs, persisted by the app ([`SyncState::to_bytes`]). Not secret,
//! but reveals which files exist.

use crate::label::Label;
use crate::look::Look;
use crate::Provider;
use base64::Engine as _;
use keycove_core::VaultId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Progress of one vault with one provider.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncState {
    /// Set by the first round; another provider or vault resets the state.
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    vault: Option<String>,
    /// Snapshot file id → its modified time when last merged.
    #[serde(default)]
    pub(crate) seen: BTreeMap<String, String>,
    /// Hex fingerprint of the last uploaded snapshot.
    #[serde(default)]
    pub(crate) uploaded: Option<String>,
    /// Unix ms of the last successful round.
    #[serde(default)]
    pub(crate) last_sync: Option<i64>,
    /// Look file's modified time when last read or written.
    #[serde(default)]
    pub(crate) look_seen: Option<String>,
    /// Remote look as last read or written, valid while the file is unchanged.
    #[serde(default)]
    pub(crate) look_remote: Option<Look>,
    /// Set once this device has taken or given the look; until then it is joining.
    #[serde(default)]
    pub(crate) look_joined: bool,
    /// Other vaults kept in the same account on purpose (other profiles): rounds skip them.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) alongside: BTreeSet<String>,
    /// Profile label as last written (or first found): a later rename or recolour here uploads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) label: Option<Label>,
    /// Peers' snapshots as last read: version and named blobs. Decides the version this device may
    /// write ([`SyncState::min_peer_version`]) and which blobs are unreferenced.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) peers: BTreeMap<String, Peer>,
    /// Lowest version peers read, by their latest snapshots (`None` without peers). Below 5 this
    /// device writes v4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) peer_min_version: Option<u8>,
    /// Version of the last uploaded snapshot; `None` means v4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) uploaded_version: Option<u8>,
    /// Blobs the last uploaded snapshot names (v5).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) uploaded_blobs: BTreeSet<String>,
    /// Vault blobs known in the account: the pre-lock upload needn't send these.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) blobs_up: BTreeSet<String>,
    /// Unix ms of the last blob GC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) last_gc: Option<i64>,
    /// Vaults this one replaced with new keys: the next round deletes their files.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) retired: BTreeSet<String>,
    /// A round this run found no other vault, so a pre-lock upload may go alone. Not persisted:
    /// another vault may appear meanwhile.
    #[serde(skip)]
    pub(crate) checked: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Peer {
    /// `modified` when read.
    pub(crate) modified: String,
    /// 0: not readable by this build.
    pub(crate) version: u8,
    /// Newest version its writer reads (`MergeReport::reads`); its own version when unstated.
    #[serde(default)]
    pub(crate) reads: u8,
    /// Blobs it names (v5); `None` when it didn't open.
    #[serde(default)]
    pub(crate) blobs: Option<BTreeSet<String>>,
}

impl SyncState {
    /// Fresh state for missing or unreadable bytes.
    pub fn from_bytes(bytes: &[u8]) -> SyncState {
        serde_json::from_slice(bytes).unwrap_or_default()
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// For a device that synced before this state existed: it has seen the look, so it isn't joining.
    pub fn carried_over() -> SyncState {
        SyncState { look_joined: true, ..SyncState::default() }
    }

    /// Resets the state when the provider or vault differs.
    pub(crate) fn bind(&mut self, provider: Provider, vault: VaultId) {
        let (provider, vault) = (provider.id().to_owned(), vault.to_string());
        if self.provider.as_ref().is_some_and(|known| *known != provider) || self.vault.as_ref().is_some_and(|known| *known != vault) {
            // A vault that replaced its old self still clears the old one's files.
            let retired = std::mem::take(&mut self.retired);
            *self = SyncState { retired, ..SyncState::default() };
        }
        self.provider = Some(provider);
        self.vault = Some(vault);
    }

    /// The next round deletes `vault`'s files from the account: this vault replaced it.
    pub fn retire(&mut self, vault: VaultId) {
        self.retired.insert(vault.to_string());
    }

    /// Vaults whose old files still have to go from the account.
    pub fn has_retired(&self) -> bool {
        !self.retired.is_empty()
    }

    /// Fresh for a new sign-in, which still has to clear the old vaults' files.
    pub fn signed_out(&self) -> SyncState {
        SyncState { retired: self.retired.clone(), ..SyncState::default() }
    }

    /// Rounds no longer stop for `vault`.
    pub fn keep_alongside(&mut self, vault: VaultId) {
        self.alongside.insert(vault.to_string());
    }

    pub fn is_alongside(&self, vault: VaultId) -> bool {
        self.alongside.contains(&vault.to_string())
    }

    pub fn is_uploaded(&self, fingerprint: &[u8; 32]) -> bool {
        self.uploaded.as_deref() == Some(hex(fingerprint).as_str())
    }

    pub(crate) fn mark_uploaded(&mut self, fingerprint: &[u8; 32]) {
        self.uploaded = Some(hex(fingerprint));
    }

    /// Lowest version peers read (`None`: no peers). v5 is written only when this is 5 or `None`.
    pub fn min_peer_version(&self) -> Option<u8> {
        self.peer_min_version
    }

    /// 5 once every peer's latest snapshot is, else 4 (readable by every build).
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

    /// Pre-v5 builds wrote 4.
    pub(crate) fn uploaded_as(&self, version: u8) -> bool {
        self.uploaded_version.unwrap_or(keycove_core::vault::sync::INLINE_VERSION) == version
    }

    /// Last successful round (Unix ms).
    pub fn last_sync(&self) -> Option<i64> {
        self.last_sync
    }

    /// Remote look's `changed_at`; `None` until a round has looked.
    pub fn look_synced_at(&self) -> Option<i64> {
        self.look_remote.as_ref().map(|look| look.changed_at)
    }

    pub fn checked(&self) -> bool {
        self.checked
    }

    /// Migrates the phone apps' pre-engine prefs (`drive_seen`, …).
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
        // Last read look file, plus what an upload since changed.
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
            // Without the parsed look, the file is read again.
            look_seen: legacy.look_seen.filter(|_| look_remote.is_some()),
            look_remote,
            alongside: BTreeSet::new(),
            label: None,
            ..SyncState::default()
        }
    }
}

/// Pre-engine phone sync prefs, each as stored (`None` when missing).
#[derive(Debug, Clone, Default)]
pub struct Legacy {
    pub provider: Option<String>,
    /// JSON, file id → modified.
    pub seen: Option<String>,
    /// Fingerprint, base64.
    pub uploaded: Option<String>,
    /// Unix ms, 0 for never.
    pub last_sync: Option<i64>,
    /// Look file's modified time.
    pub look_seen: Option<String>,
    /// Look file JSON as last read.
    pub look_remote: Option<String>,
    /// -1 for none.
    pub look_remote_changed_at: Option<i64>,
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
        // Those builds wrote v4 and knew no peer versions.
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

        // Never synced the look: joining.
        let fresh = SyncState::from_legacy(Legacy { last_sync: Some(0), uploaded: Some("short".into()), ..Legacy::default() });
        assert_eq!(fresh, SyncState::default());
        // Uploaded a look but never read one: re-read the file, but not as a joining device.
        let uploaded = SyncState::from_legacy(Legacy { look_seen: Some("x".into()), ..Legacy::default() });
        assert!(uploaded.look_joined && uploaded.look_seen.is_none());
    }
}
