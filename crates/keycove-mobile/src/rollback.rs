// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Detects a vault file rolled back to an older copy (`keycove_core::rollback`). The mark is
//! unsealed; the app sandbox protects it like the vault file.

use crate::{State, with_state};
use keycove_core::rollback::{Verdict, encode, judge};
use keycove_core::vault::StateSeal;
use std::sync::atomic::{AtomicU64, Ordering};

const MARK_FILE: &str = "vault.mark";
/// A file, not memory: iOS AutoFill and share extensions unlock in their own processes.
const NOTICE_FILE: &str = "vault.rollback";

/// The unlocked vault has fewer changes than this phone saw last time; both 0 when it was changed
/// outside Keycove.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct RollbackNotice {
    pub was: u64,
    pub now: u64,
}

/// After unlock: records a notice if the file is older than the mark or changed outside Keycove
/// (`was` and `now` both 0), then updates the mark.
pub(crate) fn check(state: &mut State) {
    let Some(vault) = &state.vault else { return };
    let mark = std::fs::read(state.dir.join(MARK_FILE)).ok();
    let seal = vault.state_seal().unwrap_or(StateSeal::Broken);
    let writes = vault.writes().unwrap_or(0);
    let notice = match judge(mark.as_deref(), vault.header().vault_id, seal, writes) {
        // A pending notice keeps its count: that is how far back the file went.
        Verdict::Older { was, now } => Some((read_notice(state).map_or(was, |earlier| earlier.was.max(was)), now)),
        Verdict::Changed => Some((0, 0)),
        // A mark that is there but unusable was tampered with. None at all is a first use, or cleared
        // together with everything else in the sandbox.
        Verdict::Unknown => mark.is_some().then_some((0, 0)),
        Verdict::Fine => None,
    };
    if let Some((was, now)) = notice {
        let notice = [was.to_le_bytes(), now.to_le_bytes()].concat();
        let _ = std::fs::write(state.dir.join(NOTICE_FILE), notice);
    }
    remember(state);
}

/// The plain change count at the last [`remember`], to skip work while nothing changes.
static REMEMBERED: AtomicU64 = AtomicU64::new(u64::MAX);

/// [`remember`] when something changed since.
pub(crate) fn remember_changes(state: &State) {
    let writes = state.vault.as_ref().and_then(|vault| vault.writes().ok());
    if writes.is_some_and(|writes| writes != REMEMBERED.load(Ordering::Relaxed)) {
        remember(state);
    }
}

/// On unlock and lock.
pub(crate) fn remember(state: &State) {
    let Some(vault) = &state.vault else { return };
    let Ok(sequence) = vault.state_sequence() else { return };
    let _ = std::fs::write(state.dir.join(MARK_FILE), encode(vault.header().vault_id, sequence));
    REMEMBERED.store(vault.writes().unwrap_or(u64::MAX), Ordering::Relaxed);
}

/// Resets the mark for a vault set up, replaced or removed on purpose.
pub(crate) fn forget(state: &mut State) {
    let _ = std::fs::remove_file(state.dir.join(NOTICE_FILE));
    let _ = std::fs::remove_file(state.dir.join(MARK_FILE));
    remember(state);
}

/// The last unlock's notice, returned once.
#[uniffi::export]
pub fn take_rollback_notice() -> Option<RollbackNotice> {
    with_state(|state| {
        let notice = read_notice(state);
        let _ = std::fs::remove_file(state.dir.join(NOTICE_FILE));
        Ok(notice)
    })
    .ok()
    .flatten()
}

fn read_notice(state: &State) -> Option<RollbackNotice> {
    let bytes = std::fs::read(state.dir.join(NOTICE_FILE)).ok()?;
    let (was, now) = bytes.split_first_chunk::<8>()?;
    let now: &[u8; 8] = now.try_into().ok()?;
    Some(RollbackNotice { was: u64::from_le_bytes(*was), now: u64::from_le_bytes(*now) })
}
