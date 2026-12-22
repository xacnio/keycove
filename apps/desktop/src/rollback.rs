// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Detects a vault file rolled back to an older copy or changed outside Keycove. The last sealed
//! sequence seen lives in `vault.mark` and in a copy outside the data folder, so putting an old
//! folder back whole doesn't bring back a mark that fits it. A warning stays until dismissed.

use keycove_core::rollback::{Verdict, encode, judge, latest};
use keycove_core::vault::StateSeal;
use keycove_core::{UnlockedVault, VaultId};
use std::sync::atomic::{AtomicU64, Ordering};

/// What to tell the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    /// The file is at change `now`; this device saw `was`.
    Older { was: u64, now: u64 },
    /// Changed without Keycove.
    Changed,
    /// This device opened the vault before, but its mark is gone or can't be read.
    Unknown,
}

impl Notice {
    fn encode(self) -> Vec<u8> {
        let (kind, was, now) = match self {
            Notice::Older { was, now } => (1u8, was, now),
            Notice::Changed => (2, 0, 0),
            Notice::Unknown => (3, 0, 0),
        };
        [&[kind][..], &was.to_le_bytes(), &now.to_le_bytes()].concat()
    }

    fn decode(bytes: &[u8]) -> Option<Notice> {
        let (kind, counts) = bytes.split_first()?;
        let (was, now) = counts.split_first_chunk::<8>()?;
        match kind {
            1 => Some(Notice::Older { was: u64::from_le_bytes(*was), now: u64::from_le_bytes(now.try_into().ok()?) }),
            2 => Some(Notice::Changed),
            3 => Some(Notice::Unknown),
            _ => None,
        }
    }
}

/// The plain change count at the last [`remember`], to skip work while nothing changes.
static REMEMBERED: AtomicU64 = AtomicU64::new(u64::MAX);

fn path() -> std::path::PathBuf {
    crate::store::profile_dir().join("vault.mark")
}

fn notice_path() -> std::path::PathBuf {
    crate::store::profile_dir().join("vault.notice")
}

fn read(path: &std::path::Path) -> Option<keycove_crypto::SecretBytes> {
    std::fs::read(path).ok().and_then(|sealed| crate::platform::unprotect(&sealed).ok())
}

/// Compares the opened vault with the remembered sequence, then stores the new one. `known`: this
/// profile opened this vault before, so there should be a mark. Returns an earlier warning too, until
/// [`dismiss`].
pub fn check(vault: &UnlockedVault, known: bool) -> Option<Notice> {
    let marks = [read(&path()), elsewhere::read().and_then(|sealed| crate::platform::unprotect(&sealed).ok())];
    let id = vault.header().vault_id;
    let mark = latest(marks.iter().map(|mark| mark.as_ref().map(|mark| mark.expose())), id);
    let found = notice(mark, id, vault.state_seal().unwrap_or(StateSeal::Broken), vault.writes().unwrap_or(0), known && keeps_marks());
    let earlier = read(&notice_path()).and_then(|bytes| Notice::decode(bytes.expose()));
    let notice = merge(earlier, found);
    if let Some(notice) = notice.filter(|notice| Some(*notice) != earlier)
        && let Ok(sealed) = crate::platform::protect(&notice.encode())
    {
        let _ = crate::store::write_private(&notice_path(), &sealed);
    }
    remember(vault);
    notice
}

fn notice(mark: Option<&[u8]>, vault: VaultId, seal: StateSeal, writes: u64, known: bool) -> Option<Notice> {
    match judge(mark, vault, seal, writes) {
        Verdict::Older { was, now } => Some(Notice::Older { was, now }),
        Verdict::Changed => Some(Notice::Changed),
        Verdict::Unknown => known.then_some(Notice::Unknown),
        Verdict::Fine => None,
    }
}

/// An unanswered warning isn't replaced by a milder one, and keeps how far back the file went.
fn merge(earlier: Option<Notice>, found: Option<Notice>) -> Option<Notice> {
    match (earlier, found) {
        (Some(Notice::Older { was: before, .. }), Some(Notice::Older { was, now })) => Some(Notice::Older { was: was.max(before), now }),
        (Some(earlier), Some(Notice::Unknown) | None) => Some(earlier),
        (_, found) => found,
    }
}

/// Without a desktop keyring Linux keeps nothing, so a missing mark means nothing there.
fn keeps_marks() -> bool {
    crate::platform::protect(&[0]).is_ok()
}

/// On unlock and before locking.
pub fn remember(vault: &UnlockedVault) {
    let Ok(sequence) = vault.state_sequence() else { return };
    if let Ok(sealed) = crate::platform::protect(&encode(vault.header().vault_id, sequence)) {
        let _ = crate::store::write_private(&path(), &sealed);
        elsewhere::write(&sealed);
    }
    REMEMBERED.store(vault.writes().unwrap_or(u64::MAX), Ordering::Relaxed);
}

/// [`remember`] when something changed since: a session may end without a lock.
pub fn remember_changes(vault: &UnlockedVault) {
    if vault.writes().is_ok_and(|writes| writes != REMEMBERED.load(Ordering::Relaxed)) {
        remember(vault);
    }
}

/// The user has read the warning.
pub fn dismiss() {
    let _ = std::fs::remove_file(notice_path());
}

/// For a vault replaced on purpose or reset.
pub fn forget() {
    let _ = std::fs::remove_file(path());
    elsewhere::remove();
    dismiss();
    crate::store::forget_vault();
}

/// The second copy of the sealed mark: the registry on Windows, the user's preferences or state
/// folder elsewhere. Restoring Keycove's data folder doesn't touch it.
mod elsewhere {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use sha2::{Digest, Sha256};

    /// One per profile folder, so debug runs and tests stay apart from the real one.
    fn name() -> String {
        let dir = crate::store::profile_dir();
        Sha256::digest(dir.to_string_lossy().as_bytes()).iter().take(8).map(|byte| format!("{byte:02x}")).collect()
    }

    #[cfg(windows)]
    const KEY: &str = r"Software\Keycove\Marks";

    #[cfg(windows)]
    pub fn read() -> Option<Vec<u8>> {
        STANDARD.decode(crate::platform::registry_value(KEY, &name())?).ok()
    }

    #[cfg(windows)]
    pub fn write(sealed: &[u8]) {
        let _ = crate::platform::set_registry_value(KEY, &name(), &STANDARD.encode(sealed));
    }

    #[cfg(windows)]
    pub fn remove() {
        crate::platform::remove_registry_value(KEY, &name());
    }

    #[cfg(not(windows))]
    fn path() -> Option<std::path::PathBuf> {
        let dir = if cfg!(target_os = "macos") { dirs::preference_dir() } else { dirs::state_dir() }?;
        Some(dir.join("dev.xacnio.keycove.marks").join(name()))
    }

    #[cfg(not(windows))]
    pub fn read() -> Option<Vec<u8>> {
        STANDARD.decode(std::fs::read(path()?).ok()?).ok()
    }

    #[cfg(not(windows))]
    pub fn write(sealed: &[u8]) {
        let Some(path) = path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = crate::store::write_private(&path, STANDARD.encode(sealed).as_bytes());
    }

    #[cfg(not(windows))]
    pub fn remove() {
        if let Some(path) = path() {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_survive_until_answered() {
        for notice in [Notice::Older { was: 9, now: 4 }, Notice::Changed, Notice::Unknown] {
            assert_eq!(Notice::decode(&notice.encode()), Some(notice));
            assert_eq!(merge(Some(notice), None), Some(notice));
        }
        let older = |was, now| Some(Notice::Older { was, now });
        assert_eq!(merge(older(9, 4), older(6, 5)), older(9, 5));
        assert_eq!(merge(older(9, 4), Some(Notice::Unknown)), older(9, 4));
        assert_eq!(merge(Some(Notice::Unknown), older(6, 5)), older(6, 5));
        assert_eq!(Notice::decode(&[1, 2]), None);
    }

    #[test]
    fn a_lost_mark_is_told_only_for_a_known_vault() {
        let id = VaultId::from_bytes([7; 16]);
        assert_eq!(notice(None, id, StateSeal::Sealed(5), 0, true), Some(Notice::Unknown));
        assert_eq!(notice(None, id, StateSeal::Sealed(5), 0, false), None);
        assert_eq!(notice(Some(&encode(id, 5)), id, StateSeal::Sealed(5), 0, true), None);
    }
}
