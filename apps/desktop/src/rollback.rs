//! Notices a vault file that was put back to an older copy.
//!
//! The vault counts every change made to it (`writes`, in its file). This device remembers the
//! count it last saw in `vault.mark`, sealed like the Secret Key. A file with a lower count than the
//! mark is older than the one this device last opened: a backup that was put back, a sync folder
//! that went back in time, or someone who swapped the file for an old copy of it to bring a deleted
//! password or an old master password back.
//!
//! The mark can only lag behind (a crash skips it), never run ahead, so a vault that was merely
//! used never trips it. Putting the vault back on purpose does, once: the mark follows the file
//! straight after the warning.

use keycove_core::VaultId;

const LEN: usize = 16 + 8;

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Fine,
    /// The file has `now` changes; this device saw `was` of them.
    Older { was: u64, now: u64 },
}

fn path() -> std::path::PathBuf {
    crate::store::data_dir().join("vault.mark")
}

fn encode(vault: VaultId, writes: u64) -> Vec<u8> {
    [&vault.as_bytes()[..], &writes.to_le_bytes()[..]].concat()
}

/// What `mark` (the bytes remembered, if any) says about a file of this vault with `writes` changes.
fn judge(mark: Option<&[u8]>, vault: VaultId, writes: u64) -> Verdict {
    let Some(mark) = mark.filter(|mark| mark.len() == LEN) else {
        return Verdict::Fine;
    };
    let (id, was) = mark.split_at(16);
    let was = u64::from_le_bytes(was.try_into().unwrap_or_default());
    if id == vault.as_bytes() && writes < was { Verdict::Older { was, now: writes } } else { Verdict::Fine }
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
