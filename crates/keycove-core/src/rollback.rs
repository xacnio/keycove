// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Detects a vault file put back to an older copy (restored backup, rewound sync, swapped file).
//! The device's mark (vault id + write count) can only lag, so normal use never trips it.

use crate::VaultId;

/// Vault id, then the change count (little-endian).
pub const MARK_LEN: usize = 16 + 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Fine,
    /// The file has `now` changes; this device saw `was` of them.
    Older { was: u64, now: u64 },
}

pub fn encode(vault: VaultId, writes: u64) -> Vec<u8> {
    [&vault.as_bytes()[..], &writes.to_le_bytes()[..]].concat()
}

pub fn judge(mark: Option<&[u8]>, vault: VaultId, writes: u64) -> Verdict {
    let Some(mark) = mark.filter(|mark| mark.len() == MARK_LEN) else {
        return Verdict::Fine;
    };
    let (id, was) = mark.split_at(16);
    let was = u64::from_le_bytes(was.try_into().unwrap_or_default());
    if id == vault.as_bytes() && writes < was { Verdict::Older { was, now: writes } } else { Verdict::Fine }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(byte: u8) -> VaultId {
        VaultId::from_bytes([byte; 16])
    }

    #[test]
    fn only_an_older_file_of_the_same_vault_is_noticed() {
        let mark = encode(id(1), 40);
        assert_eq!(judge(None, id(1), 3), Verdict::Fine);
        assert_eq!(judge(Some(&mark), id(1), 40), Verdict::Fine);
        assert_eq!(judge(Some(&mark), id(1), 55), Verdict::Fine);
        assert_eq!(judge(Some(&mark), id(1), 39), Verdict::Older { was: 40, now: 39 });
        // Another vault starts over; a damaged mark says nothing.
        assert_eq!(judge(Some(&mark), id(2), 1), Verdict::Fine);
        assert_eq!(judge(Some(&mark[..10]), id(1), 1), Verdict::Fine);
    }
}
