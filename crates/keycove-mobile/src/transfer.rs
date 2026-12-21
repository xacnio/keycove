// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Import, CSV export and unlock cost. Imports are held here between [`import_open`] and
//! [`import_commit`] so their secrets never cross to Kotlin or Swift; only counts do.

use crate::{KeycoveError, Result, secret, with_vault};
use keycove_core::import::{self, Imported, Locked, OpenError};
use keycove_core::vault::SectionState;
use keycove_core::{ItemKind, SecretString, unlock_cost};
use keycove_crypto::AccountSecretKey;
use keycove_i18n::{t, tr};
use std::path::Path;
use std::sync::Mutex;

struct Pending {
    imported: Imported,
    duplicates: Vec<bool>,
}

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

/// The password kind the file last asked for, to re-ask in the same words after a wrong one.
static ASKED: Mutex<Option<Locked>> = Mutex::new(None);

fn pending() -> std::sync::MutexGuard<'static, Option<Pending>> {
    PENDING.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Import preview counts. No values.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ImportPreview {
    /// "CSV", "Bitwarden export", ...
    pub format: String,
    /// The file was plaintext: offer to delete it.
    pub plaintext: bool,
    pub total: u32,
    pub logins: u32,
    pub notes: u32,
    pub cards: u32,
    pub identities: u32,
    pub authenticators: u32,
    pub passkeys: u32,
    pub documents: u32,
    /// Logins with a TOTP key.
    pub with_totp: u32,
    /// Likely duplicates of existing items.
    pub duplicates: u32,
    /// Attachments to add.
    pub attachments: u32,
    /// Empty or unreadable records.
    pub skipped: u32,
    /// Source attachments that can't be imported.
    pub lost_files: u32,
}

#[derive(Debug, Clone, uniffi::Enum)]
pub enum ImportStep {
    /// Show the preview, then [`import_commit`] or [`import_cancel`].
    Ready { preview: ImportPreview },
    /// Encrypted: show `prompt`, label the field `label`, and call [`import_open`] again with the
    /// password. `wrong` after a failed attempt.
    NeedsPassword { prompt: String, label: String, wrong: bool },
}

/// Reads another manager's export (or a Keycove CSV). Call first without a password. Read-only.
#[uniffi::export]
pub fn import_open(path: String, password: Option<Vec<u8>>) -> Result<ImportStep> {
    *pending() = None;
    let password = password.map(secret);
    let tried = password.is_some();
    let imported = match import::read_path(Path::new(&path), password.as_ref().map(|password| password.expose())) {
        Ok(imported) => imported,
        Err(OpenError::NeedsPassword(locked)) => {
            *ASKED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(locked);
            return Ok(asking(locked, tried));
        }
        Err(OpenError::WrongPassword) => {
            let locked = ASKED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).unwrap_or(Locked::KasperskyVault);
            return Ok(asking(locked, true));
        }
        Err(error) => return Err(KeycoveError::Failed(error.to_string())),
    };
    drop(password);
    if imported.items.is_empty() {
        return Err(KeycoveError::Failed(t("Nothing to import in this file.").into()));
    }
    Ok(ImportStep::Ready { preview: hold(imported)? })
}

/// Reads a Credential Exchange (iOS 26 `ASCredentialImportManager`) CXF JSON payload. Like
/// [`import_open`], returns only counts.
#[uniffi::export]
pub fn import_exchange(json: Vec<u8>) -> Result<ImportPreview> {
    *pending() = None;
    let json = keycove_crypto::SecretBytes::from_vec(json);
    let nothing = || KeycoveError::Failed(t("The other app sent nothing Keycove can import.").into());
    let imported = match import::read_exchange(&json) {
        Ok(imported) => imported,
        // Not CXF: the file import's "unrecognized file" message would not fit.
        Err(OpenError::Unrecognised) => return Err(nothing()),
        Err(error) => return Err(KeycoveError::Failed(error.to_string())),
    };
    drop(json);
    if imported.items.is_empty() {
        return Err(nothing());
    }
    hold(imported)
}

fn hold(imported: Imported) -> Result<ImportPreview> {
    let duplicates = with_vault(|vault| {
        let existing: Vec<_> = vault
            .entries()
            .iter()
            .filter(|entry| !entry.overview.trashed)
            .map(|entry| {
                let username = vault
                    .details(entry.id)
                    .ok()
                    .and_then(|details| details.username.as_ref().map(|name| SecretString::expose(name).to_owned()));
                (entry.overview.clone(), username)
            })
            .collect();
        Ok(import::mark_duplicates(&existing, &imported.items))
    })?;
    let items = &imported.items;
    let count = |kind: ItemKind| items.iter().filter(|(overview, _)| overview.kind == kind).count() as u32;
    let preview = ImportPreview {
        format: imported.format.label().to_owned(),
        plaintext: imported.format.plaintext(),
        total: items.len() as u32,
        logins: count(ItemKind::Login),
        notes: count(ItemKind::Note),
        cards: count(ItemKind::Card),
        identities: count(ItemKind::Identity),
        authenticators: count(ItemKind::Authenticator),
        passkeys: count(ItemKind::Passkey),
        documents: count(ItemKind::Document),
        with_totp: items.iter().filter(|(overview, _)| overview.has_totp).count() as u32,
        duplicates: duplicates.iter().filter(|duplicate| **duplicate).count() as u32,
        attachments: imported.attachments.len() as u32,
        skipped: imported.skipped as u32,
        lost_files: imported.files as u32,
    };
    *pending() = Some(Pending { imported, duplicates });
    Ok(preview)
}

fn asking(locked: Locked, wrong: bool) -> ImportStep {
    ImportStep::NeedsPassword {
        prompt: locked.explanation().to_owned(),
        label: locked.placeholder().to_owned(),
        wrong,
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ImportResult {
    pub added: u32,
    pub failed_files: u32,
}

/// Adds what [`import_open`] read, skipping likely duplicates when `skip_duplicates`.
#[uniffi::export]
pub fn import_commit(skip_duplicates: bool) -> Result<ImportResult> {
    let Some(Pending { imported, duplicates }) = pending().take() else {
        return Err(KeycoveError::Failed(t("Choose a file to import first.").into()));
    };
    let (kept, items): (Vec<usize>, Vec<_>) = imported
        .items
        .into_iter()
        .zip(duplicates)
        .enumerate()
        .filter(|(_, (_, duplicate))| !(skip_duplicates && *duplicate))
        .map(|(index, (item, _))| (index, item))
        .unzip();
    let added = items.len() as u32;
    with_vault(|vault| {
        let ids = vault.add_many(items)?;
        // Attachments go in once their items exist.
        let mut failed_files = 0u32;
        for file in imported.attachments {
            let Some(at) = kept.iter().position(|index| *index == file.item) else {
                continue;
            };
            if vault.attach(ids[at], &file.name, file.bytes.expose()).is_err() {
                failed_files += 1;
            }
        }
        Ok(ImportResult { added, failed_files })
    })
}

/// Forgets and wipes a pending import.
#[uniffi::export]
pub fn import_cancel() {
    *pending() = None;
}

/// Plaintext CSV export (BOM so spreadsheets decode every letter), after a master password check.
/// Fails while the protected section is locked so the file never silently misses items.
#[derive(Debug, Clone, uniffi::Record)]
pub struct CsvExport {
    pub bytes: Vec<u8>,
    pub count: u32,
}

#[uniffi::export]
pub fn export_csv(password: Vec<u8>, secret_key: String) -> Result<CsvExport> {
    let password = secret(password);
    with_vault(|vault| {
        if vault.section_state() == SectionState::Locked {
            return Err(KeycoveError::Failed(
                t("Unlock the protected section first to include technical items in the file.").into(),
            ));
        }
        if password.is_empty() {
            return Err(KeycoveError::Failed(t("Enter your master password first.").into()));
        }
        let key = if vault.needs_secret_key() {
            Some(AccountSecretKey::parse(&secret_key).map_err(|_| KeycoveError::WrongCredentials)?)
        } else {
            None
        };
        if !vault.verify_password_opt(&password, key.as_ref())? {
            return Err(KeycoveError::Failed(t("Incorrect master password.").into()));
        }
        let (csv, count) = keycove_core::export::to_csv(vault)?;
        let mut bytes = Vec::with_capacity(csv.len() + 3);
        bytes.extend_from_slice(b"\xEF\xBB\xBF");
        bytes.extend_from_slice(csv.as_bytes());
        Ok(CsvExport { bytes, count: count as u32 })
    })
}

/// CSV export file name with today's date.
#[uniffi::export]
pub fn export_csv_name(date: String) -> String {
    tr!("Keycove-export-{date}.csv", date)
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct UnlockCostLevel {
    pub name: String,
    pub about: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct UnlockCost {
    /// Levels a phone offers, cheapest first.
    pub levels: Vec<UnlockCostLevel>,
    /// The vault's level if offered (a desktop-only costliest level shows none).
    pub current: Option<u32>,
    /// "128 MiB of memory, 3 passes".
    pub summary: String,
}

#[uniffi::export]
pub fn unlock_cost() -> Result<UnlockCost> {
    with_vault(|vault| {
        let kdf = vault.header().kdf;
        let current = unlock_cost::level_of(kdf).filter(|level| *level < unlock_cost::PHONE_LEVELS);
        Ok(UnlockCost {
            levels: (0..unlock_cost::PHONE_LEVELS)
                .map(|level| UnlockCostLevel {
                    name: unlock_cost::name(level).to_owned(),
                    about: unlock_cost::about(level).to_owned(),
                })
                .collect(),
            current: current.map(|level| level as u32),
            summary: tr!("Now: {setting}", setting = unlock_cost::describe(kdf)),
        })
    })
}

/// Changes the KDF cost after checking the master password. Items are not re-encrypted; other
/// devices get it on the next sync. A wrong password fails with "Incorrect master password."
#[uniffi::export]
pub fn set_unlock_cost(level: u32, password: Vec<u8>, secret_key: String) -> Result<()> {
    let level = level as usize;
    if level >= unlock_cost::PHONE_LEVELS {
        return Err(KeycoveError::Failed(t("This phone can’t use that setting.").into()));
    }
    let password = secret(password);
    with_vault(|vault| {
        let key = if vault.needs_secret_key() {
            Some(AccountSecretKey::parse(&secret_key).map_err(|_| KeycoveError::WrongCredentials)?)
        } else {
            None
        };
        if !vault.verify_password_opt(&password, key.as_ref())? {
            return Err(KeycoveError::Failed(t("Incorrect master password.").into()));
        }
        vault.rewrap_opt(&password, key.as_ref(), unlock_cost::LEVELS[level])?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_file_is_refused() {
        let dir = std::env::temp_dir().join(format!("kc-import-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("random.bin");
        std::fs::write(&path, [0u8, 159, 146, 150]).unwrap();
        assert!(import_open(path.to_string_lossy().into_owned(), None).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_exchange_that_is_not_cxf_is_refused() {
        assert!(import_exchange(b"not json".to_vec()).is_err());
        assert!(import_exchange(br#"{"name": "x"}"#.to_vec()).is_err());
        // CXF with nothing Keycove keeps: refused before the vault is touched.
        let wifi = br#"{"items": [{"id": "aQ", "title": "Home", "credentials": [{"type": "wifi"}]}]}"#;
        assert!(import_exchange(wifi.to_vec()).is_err());
    }
}

/// Localized backup file name with the local date: `Keycove-backup-2026-12-19.kcbackup`.
/// `offset_minutes`: time zone, east of UTC.
#[uniffi::export]
pub fn backup_file_name(now_ms: i64, offset_minutes: i32) -> String {
    keycove_core::export::backup_file_name(now_ms, offset_minutes)
}

/// `Keycove-export-2026-12-19.csv`.
#[uniffi::export]
pub fn csv_file_name(now_ms: i64, offset_minutes: i32) -> String {
    keycove_core::export::csv_file_name(now_ms, offset_minutes)
}
