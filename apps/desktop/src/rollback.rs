//! Notices a vault file that was put back to an older copy (the logic is in
//! `keycove_core::rollback`).
//!
//! This device remembers the change count it last saw in `vault.mark`, sealed like the Secret Key.

use keycove_core::VaultId;
use keycove_core::rollback::{encode, judge};

pub use keycove_core::rollback::Verdict;

fn path() -> std::path::PathBuf {
    crate::store::profile_dir().join("vault.mark")
}

/// Compares the vault just opened with what this device remembers, then remembers it.
pub fn check(vault: VaultId, writes: u64) -> Verdict {
    let remembered = std::fs::read(path()).ok().and_then(|sealed| crate::platform::unprotect(&sealed).ok());
    let verdict = judge(remembered.as_ref().map(|mark| mark.expose()), vault, writes);
    remember(vault, writes);
    verdict
}

pub fn remember(vault: VaultId, writes: u64) {
    if let Ok(sealed) = crate::platform::protect(&encode(vault, writes)) {
        let _ = crate::store::write_private(&path(), &sealed);
    }
}

/// For a vault that was replaced on purpose, or reset.
pub fn forget() {
    let _ = std::fs::remove_file(path());
}
