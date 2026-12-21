// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Key rotation: the same items in a new vault under all new keys.
//!
//! A new vault id, vault key, Secret Key (for a two-secret vault), item keys and section key,
//! with the same master and section passwords. Nothing sealed under an old key opens with a new
//! one, so a copy of an old key or an old Secret Key no longer opens what the vault holds from
//! then on. Item and file ids stay, so links between items and orders keep working.
//!
//! The new vault is built next to this one; [`Vault::finish_replacement`] swaps it in.
//! Other devices join it like any other vault in the account.

use super::files::{file_context, parse_id};
use super::section::SectionPassword;
use super::sync::incoming_path;
use super::{Entry, SealedRow, UnlockedVault, Vault, insert};
use crate::{Error, Result};
use keycove_crypto::seal::seal;
use keycove_crypto::{AccountSecretKey, Key, SecretBytes};
use rusqlite::params;
use std::path::Path;

/// What a staged rotation hands back.
pub struct Rotation {
    /// Opens the new vault once it has taken this one's place.
    pub vault_key: Key,
    /// The new Secret Key to store and show; `None` for a password-only vault.
    pub secret_key: Option<AccountSecretKey>,
}

impl UnlockedVault {
    /// Builds this vault again under new keys next to `path`, leaving this one untouched.
    ///
    /// Needs the master password (and the current Secret Key unless password-only), and the section
    /// password when there is a section. Refuses while attached files are still downloading:
    /// they couldn't be sealed again. Wrong credentials or a failure leave nothing behind.
    pub fn stage_rotation(
        &mut self,
        path: &Path,
        password: &SecretBytes,
        secret_key: Option<&AccountSecretKey>,
        section_password: Option<&SecretBytes>,
    ) -> Result<Rotation> {
        if !self.verify_password_opt(password, secret_key)? {
            return Err(Error::WrongCredentials);
        }
        let section = match self.section_params() {
            Some(params) => {
                let typed = section_password.ok_or(Error::SectionLocked)?;
                let derived = SectionPassword::derive_opt(params, typed, secret_key)?;
                let key = self.section_key_for(&derived)?;
                if self.section_key.is_none() {
                    self.unlock_section_with_key(key)?;
                }
                Some((params, typed))
            }
            None => None,
        };
        self.can_rotate()?;

        let incoming = incoming_path(path);
        Vault::remove_files(&incoming)?;
        let kdf = self.header.kdf;
        let build = || -> Result<Rotation> {
            let (mut new, new_secret_key) = if self.header.needs_secret_key {
                let (vault, key) = Vault::create_with(&incoming, password, kdf)?;
                (vault, Some(key))
            } else {
                (Vault::create_password_only(&incoming, password, kdf)?, None)
            };
            if let Some((params, typed)) = section {
                new.create_section(&SectionPassword::renew(params, typed, new_secret_key.as_ref())?)?;
            }
            let prefs = self.prefs();
            new.edit_prefs(|kept| {
                *kept = prefs;
                true
            })?;
            self.copy_items_into(&mut new)?;
            new.seal_state()?;
            let vault_key = new.export_vault_key();
            // Closing it folds SQLite's journal back into the file.
            drop(new);
            Ok(Rotation { vault_key, secret_key: new_secret_key })
        };
        build().inspect_err(|_| {
            let _ = Vault::remove_files(&incoming);
        })
    }

    /// `FilesNotDownloaded` while files another device added are still on their way.
    pub fn can_rotate(&self) -> Result<()> {
        let pending: i64 = self.conn.query_row("SELECT COUNT(*) FROM pending_files", [], |row| row.get(0))?;
        if pending > 0 {
            return Err(Error::FilesNotDownloaded);
        }
        Ok(())
    }

    /// Every item, trashed ones too, under a new item key, with its files sealed again.
    fn copy_items_into(&self, new: &mut UnlockedVault) -> Result<()> {
        let tx = new.conn.unchecked_transaction()?;
        let mut entries = Vec::with_capacity(self.entries.len());
        for entry in &self.entries {
            let details = self.details(entry.id)?;
            let item_key = Key::generate()?;
            let protected = new.protects(entry.overview.kind)?;
            let key = new.wrap_item_key(entry.id, &item_key, protected)?;
            let (overview, protected_overview, sealed_details) =
                new.seal_content(entry.id, 1, &item_key, &entry.overview, &details, protected)?;
            insert(&tx, entry.id, &SealedRow { key, overview, protected_overview, details: sealed_details })?;
            for attachment in &details.files {
                let file = parse_id(&attachment.id).ok_or(Error::Corrupt(keycove_i18n::t("bad file id")))?;
                let bytes = match self.file(entry.id, &attachment.id) {
                    Err(Error::NotFound) => return Err(Error::FilesNotDownloaded),
                    other => other?,
                };
                let sealed = seal(&item_key, bytes.expose(), &file_context(&new.header, entry.id, &file))?;
                tx.execute(
                    "INSERT INTO files (id, item, data) VALUES (?1, ?2, ?3)",
                    params![&file[..], &entry.id.as_bytes()[..], sealed],
                )?;
            }
            entries.push(Entry { id: entry.id, revision: 1, overview: entry.overview.clone(), locked: false });
        }
        tx.commit()?;
        new.entries = entries;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ItemKind, Overview};
    use crate::vault::SectionState;
    use crate::{Details, SecretString};
    use keycove_crypto::KdfParams;
    use keycove_crypto::seal::open_key;

    fn password(text: &str) -> SecretBytes {
        SecretBytes::from_slice(text.as_bytes())
    }

    fn item(kind: ItemKind, title: &str, secret: &str) -> (Overview, Details) {
        let details = Details { password: Some(SecretString::new(secret)), ..Default::default() };
        (Overview::new(kind, title), details)
    }

    #[test]
    fn rotation_keeps_the_items_under_all_new_keys() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v.kcvault");
        let (mut vault, old_secret) = Vault::create_with(&path, &password("master"), KdfParams::MINIMUM).unwrap();
        let (overview, details) = item(ItemKind::Login, "GitHub", "gh-secret");
        let login = vault.add(overview, &details).unwrap();
        let attachment = vault.attach(login, "notes.txt", b"file bytes").unwrap();
        let (overview, details) = item(ItemKind::Server, "Prod", "srv-secret");
        let server = vault.add(overview, &details).unwrap();
        vault.edit_overview(server, |overview| overview.trashed = true).unwrap();
        vault.create_section(&SectionPassword::fast(&password("ikinci"), &old_secret).unwrap()).unwrap();
        vault.lock_section().unwrap();
        vault.create_tag("iş").unwrap();
        let old_id = vault.header().vault_id;
        let (old_item_key, ..) = vault.load_item(login).unwrap();
        let old_vault_key = vault.export_vault_key();

        // Each credential is checked; nothing is left behind when one is wrong.
        let wrong = vault.stage_rotation(&path, &password("nope"), Some(&old_secret), Some(&password("ikinci")));
        assert!(matches!(wrong, Err(Error::WrongCredentials)));
        let no_section = vault.stage_rotation(&path, &password("master"), Some(&old_secret), None);
        assert!(matches!(no_section, Err(Error::SectionLocked)));
        let wrong_section = vault.stage_rotation(&path, &password("master"), Some(&old_secret), Some(&password("x")));
        assert!(matches!(wrong_section, Err(Error::WrongCredentials)));
        assert!(!incoming_path(&path).exists());

        let rotation = vault.stage_rotation(&path, &password("master"), Some(&old_secret), Some(&password("ikinci"))).unwrap();
        let new_secret = rotation.secret_key.unwrap();
        assert_ne!(new_secret.as_bytes(), old_secret.as_bytes());
        drop(vault);
        let mut rotated = Vault::finish_replacement(&path, rotation.vault_key).unwrap();
        assert_ne!(rotated.header().vault_id, old_id);
        assert_eq!(rotated.section_state(), SectionState::Locked);
        assert_eq!(rotated.details(login).unwrap().password.unwrap().expose(), "gh-secret");
        assert_eq!(rotated.file(login, &attachment.id).unwrap().expose(), b"file bytes");
        assert_eq!(rotated.made_tags(), vec!["iş".to_owned()]);
        // The old item key and vault key open nothing in it.
        let (new_item_key, ..) = rotated.load_item(login).unwrap();
        assert_ne!(new_item_key.as_bytes(), old_item_key.as_bytes());
        let sealed: Vec<u8> = rotated
            .conn
            .query_row("SELECT item_key FROM items WHERE id = ?1", params![&login.as_bytes()[..]], |row| row.get(0))
            .unwrap();
        assert!(open_key(&old_vault_key, &sealed, &rotated.item_key_context(login)).is_err());

        // The new Secret Key opens it, the old one doesn't; the section takes its own password.
        drop(rotated);
        let failed = Vault::open(&path).unwrap().unlock(&password("master"), &old_secret).unwrap_err();
        assert!(matches!(failed.error, Error::WrongCredentials));
        rotated = Vault::open(&path).unwrap().unlock(&password("master"), &new_secret).unwrap();
        let params = rotated.section_params().unwrap();
        let section = SectionPassword::derive(params, &password("ikinci"), &new_secret).unwrap();
        rotated.unlock_section(&section).unwrap();
        let entry = rotated.entry(server).unwrap();
        assert!(entry.overview.trashed && entry.overview.title == "Prod");
        assert_eq!(rotated.details(server).unwrap().password.unwrap().expose(), "srv-secret");
    }

    #[test]
    fn rotation_waits_for_files_still_downloading() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v.kcvault");
        let mut vault = Vault::create_password_only(&path, &password("master"), KdfParams::MINIMUM).unwrap();
        let (overview, details) = item(ItemKind::Login, "GitHub", "gh-secret");
        let id = vault.add(overview, &details).unwrap();
        vault
            .conn
            .execute(
                "INSERT INTO pending_files (id, item, sha, size) VALUES (?1, ?2, ?3, 1)",
                params![&[7u8; 16][..], &id.as_bytes()[..], &[0u8; 32][..]],
            )
            .unwrap();
        let refused = vault.stage_rotation(&path, &password("master"), None, None);
        assert!(matches!(refused, Err(Error::FilesNotDownloaded)));

        vault.conn.execute("DELETE FROM pending_files", []).unwrap();
        let rotation = vault.stage_rotation(&path, &password("master"), None, None).unwrap();
        assert!(rotation.secret_key.is_none());
        drop(vault);
        let rotated = Vault::finish_replacement(&path, rotation.vault_key).unwrap();
        assert!(!rotated.needs_secret_key());
        assert_eq!(rotated.details(id).unwrap().password.unwrap().expose(), "gh-secret");
    }
}
