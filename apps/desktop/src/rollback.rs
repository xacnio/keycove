// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Detects a vault file rolled back to an older copy or changed outside Keycove. The last sealed
//! sequence seen lives in `vault.mark`.

use keycove_core::UnlockedVault;
use keycove_core::rollback::{encode, judge};
use keycove_core::vault::StateSeal;

pub use keycove_core::rollback::Verdict;

fn path() -> std::path::PathBuf {
    crate::store::profile_dir().join("vault.mark")
}

/// Compares the opened vault with the remembered sequence, then stores the new one.
pub fn check(vault: &UnlockedVault) -> Verdict {
    let remembered = std::fs::read(path()).ok().and_then(|sealed| crate::platform::unprotect(&sealed).ok());
    let seal = vault.state_seal().unwrap_or(StateSeal::Broken);
    let writes = vault.writes().unwrap_or(0);
    let verdict = judge(remembered.as_ref().map(|mark| mark.expose()), vault.header().vault_id, seal, writes);
    remember(vault);
    verdict
}

/// On unlock and before locking.
pub fn remember(vault: &UnlockedVault) {
    let Ok(sequence) = vault.state_sequence() else { return };
    if let Ok(sealed) = crate::platform::protect(&encode(vault.header().vault_id, sequence)) {
        let _ = crate::store::write_private(&path(), &sealed);
    }
}

/// For a vault replaced on purpose or reset.
pub fn forget() {
    let _ = std::fs::remove_file(path());
}
