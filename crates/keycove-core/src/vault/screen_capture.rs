//! Letting screenshots and screen recording see Keycove for a while, or for good, on this device
//! only: an *allowance* that only the unlocked vault can make or read, so a program that rewrites
//! the app's settings files can't switch the protection off by itself.
//!
//! Each app keeps the sealed allowance in its own local storage (a file in the profile's folder,
//! the phone's private preferences). Missing, damaged, forged, made by another vault or device, or
//! run out: [`UnlockedVault::open_capture_allowance`] says `None` and the protection stays on.
//! "Until the vault locks" is never sealed: the app keeps it in memory.
//!
//! ```text
//! "KCCAPT01" | mode u8 (1 timed, 2 permanent) | until ms i64 LE (0 when permanent)
//!            | made at ms i64 LE | HMAC-SHA-256 tag (32 bytes)          = 57 bytes
//! tag = HMAC(key, context("capture-allowance", vault id, device id, epoch, the 25 bytes before it))
//! key = HKDF-SHA-512(vault key, salt: vault id, info: "keycove/v1/capture-allowance")
//! ```
//!
//! The *epoch* is 16 random bytes kept in this vault file's `meta` table (`capture_epoch`), which
//! no snapshot carries, so it never leaves the device. Every seal and every
//! [`revoke`](UnlockedVault::revoke_capture_allowances) replaces it, so only the allowance sealed
//! last can open, and turning the protection back on voids every allowance made before: a copy
//! of an older "permanent" one put back in place doesn't open. A vault file built anew (joined,
//! replaced from another device) has no epoch and a new device id, so nothing opens there.

use super::{UnlockedVault, context};
use crate::{Error, Result};
use hmac::{Hmac, KeyInit, Mac};
use rusqlite::{OptionalExtension, params};
use sha2::Sha256;

const MAGIC: &[u8; 8] = b"KCCAPT01";
/// The bytes the tag covers: magic, mode, until, made at.
const BODY_LEN: usize = 8 + 1 + 8 + 8;
const TAG_LEN: usize = 32;
/// The length of a sealed allowance.
pub const SEALED_LEN: usize = BODY_LEN + TAG_LEN;

const MODE_TIMED: u8 = 1;
const MODE_PERMANENT: u8 = 2;

/// The longest a timed allowance may run, from when it was made.
pub const MAX_TIMED_MS: i64 = 24 * 60 * 60 * 1000;
/// How far the clock may have gone back since a timed allowance was made before it stops
/// opening (small corrections of the clock are fine; winding it back to stretch one is not).
pub const CLOCK_SLACK_MS: i64 = 5 * 60 * 1000;

const EPOCH_KEY: &str = "capture_epoch";
const EPOCH_LEN: usize = 16;

/// Screen capture allowed on this device. "Until the vault locks" is not one: it is never stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureAllowance {
    /// Until this time (ms since the Unix epoch), then the protection is back on.
    Timed { until_ms: i64 },
    /// Until the person turns the protection back on.
    Permanent,
}

impl CaptureAllowance {
    /// When a timed allowance runs out; `None` when permanent.
    pub fn until_ms(&self) -> Option<i64> {
        match self {
            Self::Timed { until_ms } => Some(*until_ms),
            Self::Permanent => None,
        }
    }
}

impl UnlockedVault {
    /// Seals `allowance` for this vault on this device, made at `now_ms`. Voids every allowance
    /// sealed before (see the module). A timed one must end after `now_ms` and within
    /// [`MAX_TIMED_MS`] of it ([`Error::InvalidAllowance`] otherwise). The app asks the person to
    /// confirm (master password, biometrics) before calling this.
    pub fn seal_capture_allowance(&self, allowance: CaptureAllowance, now_ms: i64) -> Result<Vec<u8>> {
        let (mode, until_ms) = match allowance {
            CaptureAllowance::Timed { until_ms } => {
                if until_ms <= now_ms || until_ms.saturating_sub(now_ms) > MAX_TIMED_MS {
                    return Err(Error::InvalidAllowance);
                }
                (MODE_TIMED, until_ms)
            }
            CaptureAllowance::Permanent => (MODE_PERMANENT, 0),
        };
        let epoch = self.renew_capture_epoch()?;
        let mut sealed = Vec::with_capacity(SEALED_LEN);
        sealed.extend_from_slice(MAGIC);
        sealed.push(mode);
        sealed.extend_from_slice(&until_ms.to_le_bytes());
        sealed.extend_from_slice(&now_ms.to_le_bytes());
        let tag = self.capture_tag(&epoch, &sealed)?.finalize().into_bytes();
        sealed.extend_from_slice(&tag);
        Ok(sealed)
    }

    /// The allowance `sealed` holds, if it is the one sealed last for this vault on this device
    /// and still runs at `now_ms`. `None` for anything else: forged or changed, another vault's
    /// or device's, voided by a later seal or [`revoke`](Self::revoke_capture_allowances), run
    /// out, or not an allowance at all. `None` means the protection is on.
    pub fn open_capture_allowance(&self, sealed: &[u8], now_ms: i64) -> Option<CaptureAllowance> {
        if sealed.len() != SEALED_LEN || !sealed.starts_with(MAGIC) {
            return None;
        }
        let (body, tag) = sealed.split_at(BODY_LEN);
        let epoch = self.capture_epoch()?;
        self.capture_tag(&epoch, body).ok()?.verify_slice(tag).ok()?;
        let mode = body[8];
        let until_ms = i64::from_le_bytes(body[9..17].try_into().ok()?);
        let made_ms = i64::from_le_bytes(body[17..25].try_into().ok()?);
        match mode {
            MODE_PERMANENT if until_ms == 0 => Some(CaptureAllowance::Permanent),
            MODE_TIMED
                if now_ms < until_ms
                    && made_ms < until_ms
                    && until_ms - made_ms <= MAX_TIMED_MS
                    && made_ms <= now_ms.saturating_add(CLOCK_SLACK_MS) =>
            {
                Some(CaptureAllowance::Timed { until_ms })
            }
            _ => None,
        }
    }

    /// Voids every allowance sealed so far, so none opens again: for turning the protection back
    /// on, and for "until the vault locks" (which keeps nothing).
    pub fn revoke_capture_allowances(&self) -> Result<()> {
        self.renew_capture_epoch().map(drop)
    }

    /// The tag's state over `body`, keyed for this vault and bound to this device and `epoch`.
    fn capture_tag(&self, epoch: &[u8; EPOCH_LEN], body: &[u8]) -> Result<Hmac<Sha256>> {
        let vault_id = self.header.vault_id;
        let device = self.device_id()?;
        let key = keycove_crypto::derive_key(&self.vault_key.as_bytes(), vault_id.as_bytes(), "capture-allowance")?;
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(&key.as_bytes()).expect("HMAC takes any key length");
        mac.update(&context("capture-allowance", &[vault_id.as_bytes(), device.as_bytes(), epoch, body]));
        Ok(mac)
    }

    fn capture_epoch(&self) -> Option<[u8; EPOCH_LEN]> {
        let stored: Vec<u8> = self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", params![EPOCH_KEY], |row| row.get(0))
            .optional()
            .ok()??;
        stored.try_into().ok()
    }

    fn renew_capture_epoch(&self) -> Result<[u8; EPOCH_LEN]> {
        let epoch: [u8; EPOCH_LEN] = keycove_crypto::random_array()?;
        self.conn.execute(
            "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)",
            params![EPOCH_KEY, &epoch[..]],
        )?;
        Ok(epoch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vault;
    use keycove_crypto::{KdfParams, SecretBytes};

    const NOW: i64 = 1_800_000_000_000;
    const MINUTE: i64 = 60_000;

    fn new_vault(dir: &std::path::Path, name: &str) -> (UnlockedVault, keycove_crypto::AccountSecretKey) {
        Vault::create_with(&dir.join(name), &SecretBytes::from_slice(b"pw"), KdfParams::MINIMUM).unwrap()
    }

    /// Seals `body` as the vault would, to test what the checks after the tag refuse.
    fn tagged(vault: &UnlockedVault, body: &[u8]) -> Vec<u8> {
        let epoch = vault.capture_epoch().unwrap();
        let tag = vault.capture_tag(&epoch, body).unwrap().finalize().into_bytes();
        [body, &tag[..]].concat()
    }

    fn body(mode: u8, until_ms: i64, made_ms: i64) -> Vec<u8> {
        [&MAGIC[..], &[mode], &until_ms.to_le_bytes(), &made_ms.to_le_bytes()].concat()
    }

    #[test]
    fn opens_what_it_sealed_until_it_runs_out() {
        let dir = tempfile::tempdir().unwrap();
        let (vault, _) = new_vault(dir.path(), "a");
        let timed = CaptureAllowance::Timed { until_ms: NOW + 15 * MINUTE };
        let sealed = vault.seal_capture_allowance(timed, NOW).unwrap();
        assert_eq!(sealed.len(), SEALED_LEN);
        assert_eq!(vault.open_capture_allowance(&sealed, NOW), Some(timed));
        assert_eq!(vault.open_capture_allowance(&sealed, NOW + 15 * MINUTE - 1), Some(timed));
        assert_eq!(timed.until_ms(), Some(NOW + 15 * MINUTE));
        // Run out.
        assert_eq!(vault.open_capture_allowance(&sealed, NOW + 15 * MINUTE), None);
        assert_eq!(vault.open_capture_allowance(&sealed, NOW + 60 * MINUTE), None);
        // The clock wound back past when it was made (beyond the slack).
        assert_eq!(vault.open_capture_allowance(&sealed, NOW - CLOCK_SLACK_MS), Some(timed));
        assert_eq!(vault.open_capture_allowance(&sealed, NOW - CLOCK_SLACK_MS - 1), None);

        let sealed = vault.seal_capture_allowance(CaptureAllowance::Permanent, NOW).unwrap();
        assert_eq!(vault.open_capture_allowance(&sealed, NOW + 3650 * 24 * 60 * MINUTE), Some(CaptureAllowance::Permanent));
        assert_eq!(CaptureAllowance::Permanent.until_ms(), None);
    }

    #[test]
    fn refuses_timed_allowances_out_of_range() {
        let dir = tempfile::tempdir().unwrap();
        let (vault, _) = new_vault(dir.path(), "a");
        for until_ms in [NOW, NOW - 1, NOW + MAX_TIMED_MS + 1, i64::MIN, i64::MAX] {
            let refused = vault.seal_capture_allowance(CaptureAllowance::Timed { until_ms }, NOW);
            assert!(matches!(refused, Err(Error::InvalidAllowance)), "{until_ms}");
        }
        assert!(vault.seal_capture_allowance(CaptureAllowance::Timed { until_ms: NOW + MAX_TIMED_MS }, NOW).is_ok());
    }

    #[test]
    fn forged_or_changed_allowances_do_not_open() {
        let dir = tempfile::tempdir().unwrap();
        let (vault, _) = new_vault(dir.path(), "a");
        let sealed = vault.seal_capture_allowance(CaptureAllowance::Permanent, NOW).unwrap();
        // Every bit of it counts.
        for at in 0..sealed.len() {
            for bit in 0..8 {
                let mut flipped = sealed.clone();
                flipped[at] ^= 1 << bit;
                assert_eq!(vault.open_capture_allowance(&flipped, NOW), None, "byte {at} bit {bit}");
            }
        }
        // A tag made up, or turned into a timed one that lasts years.
        let mut forged = body(MODE_PERMANENT, 0, NOW);
        forged.extend_from_slice(&[0; TAG_LEN]);
        assert_eq!(vault.open_capture_allowance(&forged, NOW), None);
        let mut stretched = sealed.clone();
        stretched[8] = MODE_TIMED;
        stretched[9..17].copy_from_slice(&i64::MAX.to_le_bytes());
        assert_eq!(vault.open_capture_allowance(&stretched, NOW), None);
        // Still the real one.
        assert_eq!(vault.open_capture_allowance(&sealed, NOW), Some(CaptureAllowance::Permanent));
    }

    #[test]
    fn malformed_allowances_do_not_open() {
        let dir = tempfile::tempdir().unwrap();
        let (vault, _) = new_vault(dir.path(), "a");
        let sealed = vault.seal_capture_allowance(CaptureAllowance::Permanent, NOW).unwrap();
        for bad in [&[][..], b"garbage", &sealed[..SEALED_LEN - 1], &[0; SEALED_LEN]] {
            assert_eq!(vault.open_capture_allowance(bad, NOW), None);
        }
        let longer = [&sealed[..], &[0]].concat();
        assert_eq!(vault.open_capture_allowance(&longer, NOW), None);
        let mut magic = sealed.clone();
        magic[..8].copy_from_slice(b"KCCAPT02");
        assert_eq!(vault.open_capture_allowance(&magic, NOW), None);

        // Rightly tagged, but not a valid allowance: the checks after the tag hold too.
        let until = NOW + 15 * MINUTE;
        for (mode, until_ms, made_ms) in [
            (0, until, NOW),
            (3, until, NOW),
            (MODE_PERMANENT, until, NOW),
            (MODE_TIMED, 0, NOW),
            (MODE_TIMED, NOW + MAX_TIMED_MS + 1, NOW),
            (MODE_TIMED, until, until),
            (MODE_TIMED, until, until + 1),
        ] {
            let tagged = tagged(&vault, &body(mode, until_ms, made_ms));
            assert_eq!(vault.open_capture_allowance(&tagged, NOW), None, "{mode} {until_ms} {made_ms}");
        }
        let fine = tagged(&vault, &body(MODE_TIMED, until, NOW));
        assert_eq!(vault.open_capture_allowance(&fine, NOW), Some(CaptureAllowance::Timed { until_ms: until }));
    }

    #[test]
    fn opens_only_for_its_vault_and_device() {
        let dir = tempfile::tempdir().unwrap();
        let password = SecretBytes::from_slice(b"pw");
        let (mut vault, secret_key) = new_vault(dir.path(), "a");
        let (other, _) = new_vault(dir.path(), "b");
        let sealed = vault.seal_capture_allowance(CaptureAllowance::Permanent, NOW).unwrap();
        assert_eq!(other.open_capture_allowance(&sealed, NOW), None);
        // The same vault on another device: same vault key, its own device id and no epoch.
        let snapshot = vault.export_snapshot().unwrap();
        let phone = Vault::join(&dir.path().join("phone"), &snapshot, &password, &secret_key).unwrap();
        assert_eq!(phone.header().vault_id, vault.header().vault_id);
        assert_eq!(phone.open_capture_allowance(&sealed, NOW), None);
        // Even with this device's epoch copied over, the device id differs.
        let epoch = vault.capture_epoch().unwrap();
        phone.conn.execute("INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)", params![EPOCH_KEY, &epoch[..]]).unwrap();
        assert_eq!(phone.open_capture_allowance(&sealed, NOW), None);
        let made_there = phone.seal_capture_allowance(CaptureAllowance::Permanent, NOW).unwrap();
        assert_eq!(phone.open_capture_allowance(&made_there, NOW), Some(CaptureAllowance::Permanent));
        assert_eq!(vault.open_capture_allowance(&made_there, NOW), None);
        // Merging that device's snapshot doesn't bring its epoch here.
        let mut phone = phone;
        vault.merge_snapshot(&phone.export_snapshot().unwrap()).unwrap();
        assert_eq!(vault.open_capture_allowance(&sealed, NOW), Some(CaptureAllowance::Permanent));
    }

    #[test]
    fn an_older_allowance_put_back_does_not_open() {
        let dir = tempfile::tempdir().unwrap();
        let password = SecretBytes::from_slice(b"pw");
        let path = dir.path().join("a");
        let (vault, secret_key) = new_vault(dir.path(), "a");
        let permanent = vault.seal_capture_allowance(CaptureAllowance::Permanent, NOW).unwrap();
        assert!(vault.open_capture_allowance(&permanent, NOW).is_some());
        // Turned back on: the copy kept of it is void.
        vault.revoke_capture_allowances().unwrap();
        assert_eq!(vault.open_capture_allowance(&permanent, NOW), None);
        // Only the one sealed last opens.
        let first = vault.seal_capture_allowance(CaptureAllowance::Permanent, NOW).unwrap();
        let timed = CaptureAllowance::Timed { until_ms: NOW + 60 * MINUTE };
        let second = vault.seal_capture_allowance(timed, NOW).unwrap();
        assert_eq!(vault.open_capture_allowance(&first, NOW), None);
        assert_eq!(vault.open_capture_allowance(&second, NOW), Some(timed));
        // It still opens after locking and unlocking again; the earlier ones still don't.
        drop(vault);
        let vault = Vault::open(&path).unwrap().unlock(&password, &secret_key).unwrap();
        assert_eq!(vault.open_capture_allowance(&second, NOW), Some(timed));
        assert_eq!(vault.open_capture_allowance(&first, NOW), None);
        assert_eq!(vault.open_capture_allowance(&permanent, NOW), None);
        // Nothing sealed yet in a new vault: nothing opens.
        let (fresh, _) = new_vault(dir.path(), "c");
        assert_eq!(fresh.capture_epoch(), None);
        assert_eq!(fresh.open_capture_allowance(&second, NOW), None);
    }
}
