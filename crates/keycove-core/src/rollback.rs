// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Detects a vault file put back to an older copy (restored backup, rewound sync, swapped file).
//! The device's mark holds the vault's sealed sequence (`vault::state_seal`). It can only lag, so
//! normal use never trips it, and without the vault key nobody can raise the file's sequence.

use crate::VaultId;
use crate::vault::StateSeal;

/// Older marks: vault id, then the plain change count (little-endian).
pub const MARK_LEN: usize = 16 + 8;
const MARK_MAGIC: &[u8; 4] = b"KCM2";
/// Vault id, then the sealed sequence (`vault::state_seal`).
const SEALED_MARK_LEN: usize = 4 + 16 + 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Fine,
    /// The file is at change `now`; this device saw `was`.
    Older { was: u64, now: u64 },
    /// The file's rows changed without Keycove, or its record was replaced.
    Changed,
    /// No usable mark for this vault. Fine on first use; otherwise the mark was taken away.
    Unknown,
}

/// The mark to keep after an unlock or lock: the sealed sequence.
pub fn encode(vault: VaultId, sequence: u64) -> Vec<u8> {
    [&MARK_MAGIC[..], &vault.as_bytes()[..], &sequence.to_le_bytes()[..]].concat()
}

fn sealed_sequence(mark: &[u8], vault: VaultId) -> Option<u64> {
    let (id, sequence) = mark.strip_prefix(&MARK_MAGIC[..])?.split_at_checked(16)?;
    (id == vault.as_bytes()).then(|| sequence.try_into().ok().map(u64::from_le_bytes)).flatten()
}

/// The mark that saw the most, of copies kept in different places: putting one back with the vault
/// file then changes nothing.
pub fn latest<'a>(marks: impl IntoIterator<Item = Option<&'a [u8]>>, vault: VaultId) -> Option<&'a [u8]> {
    // A copy for this vault wins over an old or broken one; those count only when there is no other.
    marks.into_iter().flatten().max_by_key(|mark| sealed_sequence(mark, vault).map_or(0, |sequence| sequence.saturating_add(1)))
}

/// `writes` is the plain change count, for marks made before the sealed record.
pub fn judge(mark: Option<&[u8]>, vault: VaultId, seal: StateSeal, writes: u64) -> Verdict {
    if seal == StateSeal::Broken {
        return Verdict::Changed;
    }
    // Vaults from before the record have nothing a mark could have been lost from.
    let without = if matches!(seal, StateSeal::Sealed(_)) { Verdict::Unknown } else { Verdict::Fine };
    let Some(mark) = mark else {
        return without;
    };
    let (id, was) = match mark.len() {
        SEALED_MARK_LEN if mark.starts_with(MARK_MAGIC) => mark[4..].split_at(16),
        MARK_LEN => mark.split_at(16),
        _ => return without,
    };
    if id != vault.as_bytes() {
        return without;
    }
    let was = u64::from_le_bytes(was.try_into().unwrap_or_default());
    let now = match (mark.len(), seal) {
        (SEALED_MARK_LEN, StateSeal::Sealed(sequence)) => sequence,
        // A sealed mark but no record: the record was taken out.
        (SEALED_MARK_LEN, _) => return Verdict::Changed,
        _ => writes,
    };
    if now < was { Verdict::Older { was, now } } else { Verdict::Fine }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(byte: u8) -> VaultId {
        VaultId::from_bytes([byte; 16])
    }

    #[test]
    fn legacy_marks_compare_plain_counts() {
        let mark = [&id(1).as_bytes()[..], &40u64.to_le_bytes()[..]].concat();
        let missing = StateSeal::Missing;
        assert_eq!(judge(None, id(1), missing, 3), Verdict::Fine);
        assert_eq!(judge(Some(&mark), id(1), missing, 40), Verdict::Fine);
        assert_eq!(judge(Some(&mark), id(1), missing, 39), Verdict::Older { was: 40, now: 39 });
        assert_eq!(judge(Some(&mark), id(2), missing, 1), Verdict::Fine);
        assert_eq!(judge(Some(&mark[..10]), id(1), missing, 1), Verdict::Fine);
    }

    #[test]
    fn sealed_marks_compare_sealed_sequences() {
        let mark = encode(id(1), 7);
        // A raised plain count changes nothing.
        assert_eq!(judge(Some(&mark), id(1), StateSeal::Sealed(6), 9999), Verdict::Older { was: 7, now: 6 });
        assert_eq!(judge(Some(&mark), id(1), StateSeal::Sealed(7), 0), Verdict::Fine);
        assert_eq!(judge(Some(&mark), id(1), StateSeal::Sealed(9), 0), Verdict::Fine);
        assert_eq!(judge(Some(&mark), id(1), StateSeal::Missing, 50), Verdict::Changed);
        assert_eq!(judge(None, id(1), StateSeal::Broken, 50), Verdict::Changed);
        assert_eq!(judge(Some(&mark), id(2), StateSeal::Sealed(1), 0), Verdict::Unknown);
        assert_eq!(judge(None, id(1), StateSeal::Sealed(1), 0), Verdict::Unknown);
        assert_eq!(judge(Some(&mark[..10]), id(1), StateSeal::Sealed(1), 0), Verdict::Unknown);
    }

    #[test]
    fn the_copy_that_saw_most_counts() {
        let (old, new, other) = (encode(id(1), 3), encode(id(1), 9), encode(id(2), 50));
        assert_eq!(latest([Some(&old[..]), Some(&new[..])], id(1)), Some(&new[..]));
        assert_eq!(latest([Some(&new[..]), None], id(1)), Some(&new[..]));
        assert_eq!(latest([Some(&other[..]), Some(&old[..])], id(1)), Some(&old[..]));
        assert_eq!(latest([None, None], id(1)), None);
    }
}
