// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! A record of the items, tombstones, attachments, headers and preferences, sealed by the vault key after every change Keycove makes.
//!
//! ```text
//! state_seal: seal(vault key, sequence u64 LE ‖ SHA-256 of those ‖ 3, "state" ‖ vault id)
//! ```
//! The sequence only grows, and nobody without the vault key can raise it, so a device that
//! remembers it notices an older copy of the file put back. The digest ties the record to the
//! rows, so a newer record copied into an older file doesn't fit. Not synced.

use super::{UnlockedVault, context};
use crate::Result;
use keycove_crypto::seal::{open, seal};
use rusqlite::{OptionalExtension, params};
use sha2::{Digest, Sha256};

pub(super) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS state_seal (only INTEGER PRIMARY KEY CHECK (only = 1), data BLOB NOT NULL);
";

/// What the file says about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateSeal {
    /// Written by a version without the record.
    Missing,
    /// The record doesn't open, or the rows changed without Keycove: edited outside the app.
    Broken,
    /// Rows exactly as Keycove left them after its `sequence`th change.
    Sealed(u64),
}

/// Up to 1.1 without the last byte, and its digest over items and tombstones only.
const OLD_RECORD_LEN: usize = 8 + 32;
const RECORD_LEN: usize = OLD_RECORD_LEN + 1;
const COVERS_ALL: u8 = 3;

/// The rows of `meta` that say how the vault opens, or what it allows. A counter for sync isn't
/// one: it changes without a change to the vault.
const COVERED_META: [&str; 11] = [
    "format",
    "vault_id",
    "kdf",
    "salt",
    "vault_key",
    "check",
    "needs_secret_key",
    "header_changed_at",
    "section",
    "section_changed_at",
    super::screen_capture::EPOCH_KEY,
];

struct Record {
    sequence: u64,
    digest: [u8; 32],
    covers_all: bool,
}

impl UnlockedVault {
    pub fn state_seal(&self) -> Result<StateSeal> {
        let Some(record) = self.read_state_record()? else {
            return Ok(match self.state_record_bytes()? {
                Some(_) => StateSeal::Broken,
                None => StateSeal::Missing,
            });
        };
        let fits = record.digest == self.state_digest(record.covers_all)?;
        Ok(if fits { StateSeal::Sealed(record.sequence) } else { StateSeal::Broken })
    }

    /// The sequence for a device to remember. A missing or broken record is written afresh first, so
    /// the rows as they are now count from here on.
    pub fn state_sequence(&self) -> Result<u64> {
        match self.state_seal()? {
            StateSeal::Sealed(sequence) if self.read_state_record()?.is_some_and(|record| record.covers_all) => Ok(sequence),
            // An older version's record: written again, now over everything.
            StateSeal::Sealed(_) => self.seal_state(),
            // A screen-capture allowance someone put back must not count from here on.
            StateSeal::Missing | StateSeal::Broken => {
                self.renew_capture_epoch()?;
                self.seal_state()
            }
        }
    }

    /// After a change to anything the digest covers: the next sequence, for the rows as they are now.
    pub(crate) fn seal_state(&self) -> Result<u64> {
        let sequence = self.read_state_record()?.map_or(0, |record| record.sequence) + 1;
        let mut record = Vec::with_capacity(RECORD_LEN);
        record.extend_from_slice(&sequence.to_le_bytes());
        record.extend_from_slice(&self.state_digest(true)?);
        record.push(COVERS_ALL);
        let sealed = seal(&self.vault_key, &record, &self.state_context())?;
        self.conn.execute("INSERT OR REPLACE INTO state_seal (only, data) VALUES (1, ?1)", params![sealed])?;
        Ok(sequence)
    }

    fn state_context(&self) -> Vec<u8> {
        context("state", &[self.header.vault_id.as_bytes()])
    }

    fn state_record_bytes(&self) -> Result<Option<Vec<u8>>> {
        Ok(self.conn.query_row("SELECT data FROM state_seal WHERE only = 1", [], |row| row.get(0)).optional()?)
    }

    /// `None` when missing or not opening.
    fn read_state_record(&self) -> Result<Option<Record>> {
        let Some(sealed) = self.state_record_bytes()? else {
            return Ok(None);
        };
        let Ok(record) = open(&self.vault_key, &sealed, &self.state_context()) else {
            return Ok(None);
        };
        let (record, covers_all) = match record.expose() {
            record if record.len() == OLD_RECORD_LEN => (record, false),
            record if record.len() == RECORD_LEN && record[OLD_RECORD_LEN] == COVERS_ALL => (&record[..OLD_RECORD_LEN], true),
            _ => return Ok(None),
        };
        let (sequence, digest) = record.split_at(8);
        Ok(Some(Record {
            sequence: u64::from_le_bytes(sequence.try_into().unwrap_or_default()),
            digest: digest.try_into().unwrap_or_default(),
            covers_all,
        }))
    }

    /// Every item row and tombstone, in id order, then the attachments by id (their bytes are sealed
    /// to it), [`COVERED_META`] and the preferences, each field length-prefixed.
    fn state_digest(&self, all: bool) -> Result<[u8; 32]> {
        let mut hash = Sha256::new();
        let mut field = |bytes: &[u8]| {
            hash.update((bytes.len() as u64).to_le_bytes());
            hash.update(bytes);
        };
        let mut items = self
            .conn
            .prepare("SELECT id, revision, item_key, overview, protected_overview, details FROM items ORDER BY id")?;
        let mut rows = items.query([])?;
        while let Some(row) = rows.next()? {
            field(b"item");
            field(&row.get::<_, Vec<u8>>(0)?);
            field(&row.get::<_, i64>(1)?.to_le_bytes());
            field(&row.get::<_, Vec<u8>>(2)?);
            field(&row.get::<_, Vec<u8>>(3)?);
            match row.get::<_, Option<Vec<u8>>>(4)? {
                Some(bytes) => field(&bytes),
                None => field(b"-"),
            }
            field(&row.get::<_, Vec<u8>>(5)?);
        }
        let mut tombstones = self.conn.prepare("SELECT id, deleted_at FROM tombstones ORDER BY id")?;
        let mut rows = tombstones.query([])?;
        while let Some(row) = rows.next()? {
            field(b"tombstone");
            field(&row.get::<_, Vec<u8>>(0)?);
            field(&row.get::<_, i64>(1)?.to_le_bytes());
        }
        if all {
            for table in ["files", "pending_files"] {
                let mut files = self.conn.prepare(&format!("SELECT id, item FROM {table} ORDER BY id"))?;
                let mut rows = files.query([])?;
                while let Some(row) = rows.next()? {
                    field(table.as_bytes());
                    field(&row.get::<_, Vec<u8>>(0)?);
                    field(&row.get::<_, Vec<u8>>(1)?);
                }
            }
            for key in COVERED_META.into_iter().chain([super::prefs::META_KEY]) {
                let value: Option<Vec<u8>> =
                    self.conn.query_row("SELECT value FROM meta WHERE key = ?1", params![key], |row| row.get(0)).optional()?;
                field(key.as_bytes());
                match value {
                    Some(value) => field(&value),
                    None => field(b"-"),
                }
            }
        }
        Ok(hash.finalize().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Details, ItemKind, Overview};
    use crate::vault::Vault;
    use keycove_crypto::{KdfParams, SecretBytes};

    #[test]
    fn counts_changes_and_notices_rows_changed_outside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v.keycove");
        let password = SecretBytes::from_slice(b"state test");
        let (mut vault, secret_key) = Vault::create_with(&path, &password, KdfParams::MINIMUM).unwrap();
        assert_eq!(vault.state_seal().unwrap(), StateSeal::Missing);
        let id = vault.add(Overview::new(ItemKind::Login, "GitHub"), &Details::default()).unwrap();
        assert_eq!(vault.state_seal().unwrap(), StateSeal::Sealed(1));
        vault.edit_overview(id, |overview| overview.favorite = true).unwrap();
        assert_eq!(vault.state_seal().unwrap(), StateSeal::Sealed(2));

        // An older copy of the file keeps its own, lower sequence.
        drop(vault);
        let older = std::fs::read(&path).unwrap();
        let mut vault = Vault::open(&path).unwrap().unlock(&password, &secret_key).unwrap();
        vault.delete(id).unwrap();
        assert_eq!(vault.state_seal().unwrap(), StateSeal::Sealed(3));
        let newer_record = vault.state_record_bytes().unwrap().unwrap();
        drop(vault);
        std::fs::write(&path, &older).unwrap();
        let _ = std::fs::remove_file(path.with_extension("keycove-wal"));
        let vault = Vault::open(&path).unwrap().unlock(&password, &secret_key).unwrap();
        assert_eq!(vault.state_seal().unwrap(), StateSeal::Sealed(2));

        // The newer record doesn't fit the older rows.
        vault.conn.execute("UPDATE state_seal SET data = ?1", params![newer_record]).unwrap();
        assert_eq!(vault.state_seal().unwrap(), StateSeal::Broken);
        // Nor does a row edited outside the app.
        vault.seal_state().unwrap();
        vault.conn.execute("DELETE FROM tombstones", []).unwrap();
        vault.conn.execute("UPDATE items SET revision = revision + 5", []).unwrap();
        assert_eq!(vault.state_seal().unwrap(), StateSeal::Broken);
    }

    #[test]
    fn an_older_record_without_the_section_still_fits_and_is_renewed() {
        let dir = tempfile::tempdir().unwrap();
        let password = SecretBytes::from_slice(b"state test");
        let (mut vault, _) = Vault::create_with(&dir.path().join("v.keycove"), &password, KdfParams::MINIMUM).unwrap();
        vault.add(Overview::new(ItemKind::Login, "GitHub"), &Details::default()).unwrap();
        let mut record = 7u64.to_le_bytes().to_vec();
        record.extend_from_slice(&vault.state_digest(false).unwrap());
        let sealed = seal(&vault.vault_key, &record, &vault.state_context()).unwrap();
        vault.conn.execute("UPDATE state_seal SET data = ?1", params![sealed]).unwrap();
        assert_eq!(vault.state_seal().unwrap(), StateSeal::Sealed(7));
        assert_eq!(vault.state_sequence().unwrap(), 8);
        assert_eq!(vault.state_seal().unwrap(), StateSeal::Sealed(8));
        assert_eq!(vault.state_sequence().unwrap(), 8);
    }

    #[test]
    fn every_change_of_keycoves_own_keeps_the_record_whole() {
        use crate::vault::screen_capture::CaptureAllowance;
        use crate::vault::SectionPassword;
        let dir = tempfile::tempdir().unwrap();
        let password = SecretBytes::from_slice(b"state test");
        let path = dir.path().join("v.keycove");
        let (mut vault, secret_key) = Vault::create_with(&path, &password, KdfParams::MINIMUM).unwrap();
        let id = vault.add(Overview::new(ItemKind::Login, "GitHub"), &Details::default()).unwrap();
        let mut last = 0;
        let mut whole = |vault: &UnlockedVault, step: &str| match vault.state_seal().unwrap() {
            StateSeal::Sealed(sequence) => {
                assert!(sequence > last, "{step} isn't recorded");
                last = sequence;
            }
            other => panic!("{step}: {other:?}"),
        };
        let file = vault.attach(id, "a.txt", b"bytes").unwrap();
        whole(&vault, "attach");
        vault.detach(id, &file.id).unwrap();
        whole(&vault, "detach");
        vault.set_never_save("example.com", true).unwrap();
        whole(&vault, "prefs");
        vault.rewrap(&SecretBytes::from_slice(b"another one"), &secret_key, KdfParams::MINIMUM).unwrap();
        whole(&vault, "password");
        vault.add(Overview::new(ItemKind::Server, "Prod"), &Details::default()).unwrap();
        vault.create_section(&SectionPassword::fast(&SecretBytes::from_slice(b"section"), &secret_key).unwrap()).unwrap();
        whole(&vault, "section");
        vault.change_section_password(&SectionPassword::fast(&SecretBytes::from_slice(b"again"), &secret_key).unwrap()).unwrap();
        whole(&vault, "section password");
        let now = crate::now_ms();
        let allowance = vault.seal_capture_allowance(CaptureAllowance::Permanent, now).unwrap();
        whole(&vault, "allowance");
        let epoch: Vec<u8> = vault.conn.query_row("SELECT value FROM meta WHERE key = 'capture_epoch'", [], |row| row.get(0)).unwrap();
        vault.revoke_capture_allowances().unwrap();
        vault.remove_section().unwrap();
        whole(&vault, "removed section");

        // A revoked allowance put back with its epoch: noticed, and void once the rows count again.
        vault.conn.execute("UPDATE meta SET value = ?1 WHERE key = 'capture_epoch'", params![epoch]).unwrap();
        assert_eq!(vault.state_seal().unwrap(), StateSeal::Broken);
        vault.state_sequence().unwrap();
        assert_eq!(vault.open_capture_allowance(&allowance, now), None);
        // So is an old master password, also after unlocking prunes the preferences.
        let kept: Vec<u8> = vault.conn.query_row("SELECT value FROM meta WHERE key = 'vault_key'", [], |row| row.get(0)).unwrap();
        let salt: Vec<u8> = vault.conn.query_row("SELECT value FROM meta WHERE key = 'salt'", [], |row| row.get(0)).unwrap();
        vault.rewrap(&password, &secret_key, KdfParams::MINIMUM).unwrap();
        vault.conn.execute("UPDATE meta SET value = ?1 WHERE key = 'vault_key'", params![kept]).unwrap();
        vault.conn.execute("UPDATE meta SET value = ?1 WHERE key = 'salt'", params![salt]).unwrap();
        drop(vault);
        let vault = Vault::open(&path).unwrap().unlock(&SecretBytes::from_slice(b"another one"), &secret_key).unwrap();
        assert_eq!(vault.state_seal().unwrap(), StateSeal::Broken);
    }

    #[test]
    fn notices_the_section_header_taken_out() {
        use crate::vault::{SectionPassword, SectionState};
        let dir = tempfile::tempdir().unwrap();
        let password = SecretBytes::from_slice(b"state test");
        let path = dir.path().join("v.keycove");
        let (mut vault, secret_key) = Vault::create_with(&path, &password, KdfParams::MINIMUM).unwrap();
        vault.add(Overview::new(ItemKind::Server, "Prod"), &Details::default()).unwrap();
        vault.create_section(&SectionPassword::fast(&SecretBytes::from_slice(b"section"), &secret_key).unwrap()).unwrap();
        assert!(matches!(vault.state_seal().unwrap(), StateSeal::Sealed(_)));
        vault.conn.execute("DELETE FROM meta WHERE key = 'section'", []).unwrap();
        assert_eq!(vault.state_seal().unwrap(), StateSeal::Broken);
        drop(vault);

        // Never off: a technical item isn't saved in the open, and the section can't be made anew.
        let mut vault = Vault::open(&path).unwrap().unlock(&password, &secret_key).unwrap();
        assert_eq!(vault.section_state(), SectionState::Locked);
        assert!(vault.add(Overview::new(ItemKind::Server, "New"), &Details::default()).is_err());
        assert!(vault.create_section(&SectionPassword::fast(&SecretBytes::from_slice(b"other"), &secret_key).unwrap()).is_err());
    }
}
