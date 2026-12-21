// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! A record of the items and tombstones, sealed by the vault key after every change Keycove makes.
//!
//! ```text
//! state_seal: seal(vault key, sequence u64 LE ‖ SHA-256 of items and tombstones, "state" ‖ vault id)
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

const RECORD_LEN: usize = 8 + 32;

impl UnlockedVault {
    pub fn state_seal(&self) -> Result<StateSeal> {
        let Some((sequence, digest)) = self.read_state_record()? else {
            return Ok(match self.state_record_bytes()? {
                Some(_) => StateSeal::Broken,
                None => StateSeal::Missing,
            });
        };
        Ok(if digest == self.state_digest()? { StateSeal::Sealed(sequence) } else { StateSeal::Broken })
    }

    /// The sequence for a device to remember. A missing or broken record is written afresh first, so
    /// the rows as they are now count from here on.
    pub fn state_sequence(&self) -> Result<u64> {
        match self.state_seal()? {
            StateSeal::Sealed(sequence) => Ok(sequence),
            StateSeal::Missing | StateSeal::Broken => self.seal_state(),
        }
    }

    /// After a change to items or tombstones: the next sequence, for the rows as they are now.
    pub(crate) fn seal_state(&self) -> Result<u64> {
        let sequence = self.read_state_record()?.map_or(0, |(sequence, _)| sequence) + 1;
        let mut record = Vec::with_capacity(RECORD_LEN);
        record.extend_from_slice(&sequence.to_le_bytes());
        record.extend_from_slice(&self.state_digest()?);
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
    fn read_state_record(&self) -> Result<Option<(u64, [u8; 32])>> {
        let Some(sealed) = self.state_record_bytes()? else {
            return Ok(None);
        };
        let Ok(record) = open(&self.vault_key, &sealed, &self.state_context()) else {
            return Ok(None);
        };
        let record = record.expose();
        if record.len() != RECORD_LEN {
            return Ok(None);
        }
        let (sequence, digest) = record.split_at(8);
        Ok(Some((u64::from_le_bytes(sequence.try_into().unwrap_or_default()), digest.try_into().unwrap_or_default())))
    }

    /// Every item row and tombstone, in id order, each field length-prefixed.
    fn state_digest(&self) -> Result<[u8; 32]> {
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
}
