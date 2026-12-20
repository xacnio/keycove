//! Notices a vault file that was put back to an older copy.
//!
//! The vault counts every change made to it (`writes`, in its file). A device remembers the count
//! it last saw in a small mark (the vault's id and that count). A file with a lower count than the
//! mark is older than the one the device last opened: a backup that was put back, a sync folder
//! that went back in time, or someone who swapped the file for an old copy of it to bring a deleted
//! password or an old master password back.
//!
//! The mark can only lag behind (a crash skips it), never run ahead, so a vault that was merely
//! used never trips it. Putting the vault back on purpose does, once: the mark follows the file
//! straight after the warning. Where the mark is kept (and how it is sealed) is up to each app.

use crate::VaultId;

/// Length of an encoded mark: the vault id, then the change count (little-endian).
pub const MARK_LEN: usize = 16 + 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Fine,
    /// The file has `now` changes; this device saw `was` of them.
    Older { was: u64, now: u64 },
}

/// The mark to remember for a file of this vault with `writes` changes.
pub fn encode(vault: VaultId, writes: u64) -> Vec<u8> {
    [&vault.as_bytes()[..], &writes.to_le_bytes()[..]].concat()
}

/// What `mark` (the bytes remembered, if any) says about a file of this vault with `writes` changes.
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
        // Another vault (a reset, a different account) starts over; a damaged mark says nothing.
        assert_eq!(judge(Some(&mark), id(2), 1), Verdict::Fine);
        assert_eq!(judge(Some(&mark[..10]), id(1), 1), Verdict::Fine);
    }
}
