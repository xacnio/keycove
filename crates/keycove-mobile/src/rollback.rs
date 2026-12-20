//! Notices a vault file put back to an older copy (see `keycove_core::rollback`).
//!
//! The mark lives next to the vault in the app's private folder, unsealed: the app sandbox keeps
//! other apps away from it, as it does the vault file.

use crate::{State, with_state};
use keycove_core::rollback::{Verdict, encode, judge};

const MARK_FILE: &str = "vault.mark";
/// A notice not shown yet. A file, not memory: on iOS the AutoFill and share extensions unlock the
/// same vault in their own processes, and the app must still hear of an older copy they opened.
const NOTICE_FILE: &str = "vault.rollback";

/// The vault just unlocked has fewer changes than this phone saw the last time it was open here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct RollbackNotice {
    /// Changes this phone saw last time.
    pub was: u64,
    /// Changes the file has now.
    pub now: u64,
}

/// After an unlock: compares the file with the mark, keeps a notice for the app when it is an
/// older copy, then remembers the file.
pub(crate) fn check(state: &mut State) {
    let Some(vault) = &state.vault else { return };
    let Ok(writes) = vault.writes() else { return };
    let mark = std::fs::read(state.dir.join(MARK_FILE)).ok();
    if let Verdict::Older { was, now } = judge(mark.as_deref(), vault.header().vault_id, writes) {
        // An earlier notice not shown yet keeps the count it saw: that is how far back the file went.
        let was = read_notice(state).map_or(was, |earlier| earlier.was.max(was));
        let notice = [was.to_le_bytes(), now.to_le_bytes()].concat();
        let _ = std::fs::write(state.dir.join(NOTICE_FILE), notice);
    }
    remember(state);
}

/// Remembers the open vault's change count (on unlock and lock).
pub(crate) fn remember(state: &State) {
    let Some(vault) = &state.vault else { return };
    let Ok(writes) = vault.writes() else { return };
    let _ = std::fs::write(state.dir.join(MARK_FILE), encode(vault.header().vault_id, writes));
}

/// For a vault set up, replaced or removed on purpose: the mark starts over from the open vault.
pub(crate) fn forget(state: &mut State) {
    let _ = std::fs::remove_file(state.dir.join(NOTICE_FILE));
    let _ = std::fs::remove_file(state.dir.join(MARK_FILE));
    remember(state);
}

/// The notice from the last unlock, once: show it, then it is gone.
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
