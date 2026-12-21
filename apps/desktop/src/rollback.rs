// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Detects a vault file rolled back to an older copy. Last seen change count lives in `vault.mark`.

use keycove_core::VaultId;
use keycove_core::rollback::{encode, judge};

pub use keycove_core::rollback::Verdict;

fn path() -> std::path::PathBuf {
    crate::store::profile_dir().join("vault.mark")
}

/// Compares the opened vault with the remembered count, then stores the new one.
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

/// For a vault replaced on purpose or reset.
pub fn forget() {
    let _ = std::fs::remove_file(path());
}
