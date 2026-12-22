// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Protected section: technical items behind their own password, stretched with the Secret Key.
//! Locked items show only as a count. Key derivation can take ~1 s on a phone: run off the main thread.

use crate::throttle::{Password, guarded};
use crate::{KeycoveError, Result, secret, with_vault};
use keycove_core::vault::{SectionPassword, SectionState};
use keycove_crypto::{AccountSecretKey, Key};
use keycove_i18n::{t, tr};
use zeroize::Zeroize;

/// `None` for a password-only vault.
fn section_secret_key(vault: &keycove_core::UnlockedVault, text: &str) -> Result<Option<AccountSecretKey>> {
    if vault.needs_secret_key() {
        Ok(Some(secret_key(text)?))
    } else {
        Ok(None)
    }
}

fn secret_key(text: &str) -> Result<AccountSecretKey> {
    AccountSecretKey::parse(text).map_err(|_| KeycoveError::Failed(t("Secret Key not found on this device.").into()))
}

fn failed(error: keycove_core::Error) -> KeycoveError {
    match error {
        keycove_core::Error::WrongCredentials => KeycoveError::Failed(t("Incorrect password.").into()),
        other => KeycoveError::Failed(other.to_string()),
    }
}

/// `off`, `locked` or `open`.
#[uniffi::export]
pub fn section_state() -> Result<String> {
    with_vault(|vault| {
        Ok(match vault.section_state() {
            SectionState::Off => "off",
            SectionState::Locked => "locked",
            SectionState::Open => "open",
        }
        .to_owned())
    })
}

/// Items in the locked section (trash excluded); 0 when open or off.
#[uniffi::export]
pub fn locked_count() -> Result<u32> {
    with_vault(|vault| Ok(vault.entries().iter().filter(|entry| entry.locked && !entry.overview.trashed).count() as u32))
}

/// A wrong password fails with "Incorrect password."
#[uniffi::export]
pub fn unlock_section(password: Vec<u8>, secret_key_text: String) -> Result<()> {
    let password = secret(password);
    if password.is_empty() {
        return Err(KeycoveError::Failed(t("Enter your section password.").into()));
    }
    crate::with_state(|state| {
        let result = guarded(state, Password::Section, |state| {
        let vault = state.vault.as_mut().ok_or(KeycoveError::Locked)?;
        let key = section_secret_key(vault, &secret_key_text)?;
        let params = vault.section_params().ok_or_else(|| KeycoveError::Failed(t("There is no protected section.").into()))?;
        let derived = SectionPassword::derive_opt(params, &password, key.as_ref()).map_err(failed)?;
        vault.unlock_section(&derived)?;
        let _ = vault.rescue_section_items(&password, key.as_ref());
        Ok(())
        });
        result.map_err(|error| match error {
            KeycoveError::WrongCredentials => failed(keycove_core::Error::WrongCredentials),
            other => other,
        })
    })
}

/// Section key to keep behind biometrics. `None` while locked.
#[uniffi::export]
pub fn section_key() -> Result<Option<Vec<u8>>> {
    with_vault(|vault| Ok(vault.export_section_key().map(|key| key.as_bytes().to_vec())))
}

/// Opens with the biometric-held key. Fails if the section was recreated on another device.
#[uniffi::export]
pub fn unlock_section_with_key(mut key: Vec<u8>) -> Result<()> {
    let mut bytes: [u8; Key::LEN] = key.as_slice().try_into().map_err(|_| KeycoveError::WrongCredentials)?;
    key.zeroize();
    let section_key = Key::from_array(&mut bytes);
    with_vault(|vault| {
        vault.unlock_section_with_key(section_key).map_err(|error| match error {
            keycove_core::Error::WrongCredentials => KeycoveError::Failed(
                t("The section was recreated on another device. Unlock it with your password and turn on fingerprint unlock again.").into(),
            ),
            other => failed(other),
        })
    })
}

/// Forgets the section key and item names.
#[uniffi::export]
pub fn lock_section() -> Result<()> {
    with_vault(|vault| Ok(vault.lock_section()?))
}

/// Shared rules (`keycove_core::strength::check_new_section`); returns the derived password.
fn new_password(password: Vec<u8>, confirm: Vec<u8>, secret_key_text: &str, vault: &keycove_core::UnlockedVault) -> Result<SectionPassword> {
    let password = secret(password);
    let confirm = secret(confirm);
    // Rules first, so a short password fails before the Secret Key lookup.
    keycove_core::strength::check_new_section(password.expose(), confirm.expose(), !vault.needs_secret_key())
        .map_err(|problem| KeycoveError::Failed(problem.message()))?;
    let key = section_secret_key(vault, secret_key_text)?;
    vault.new_section_password(&password, &confirm, key.as_ref()).map_err(failed)
}

/// Creates the section and moves technical items into it; returns how many moved.
#[uniffi::export]
pub fn create_section(password: Vec<u8>, confirm: Vec<u8>, secret_key_text: String) -> Result<u32> {
    with_vault(|vault| {
        if vault.section_state() != SectionState::Off {
            return Err(KeycoveError::Failed(t("A protected section already exists.").into()));
        }
        let password = new_password(password, confirm, &secret_key_text, vault)?;
        let moved = vault.create_section(&password).map_err(|error| KeycoveError::Failed(tr!("Couldn’t save: {error}", error)))?;
        Ok(moved as u32)
    })
}

/// Changes the open section's password.
#[uniffi::export]
pub fn change_section_password(password: Vec<u8>, confirm: Vec<u8>, secret_key_text: String) -> Result<()> {
    with_vault(|vault| {
        if vault.section_state() != SectionState::Open {
            return Err(KeycoveError::Failed(t("Unlock the section to change its settings.").into()));
        }
        let password = new_password(password, confirm, &secret_key_text, vault)?;
        vault.change_section_password(&password).map_err(|error| KeycoveError::Failed(tr!("Couldn’t save: {error}", error)))
    })
}

/// Moves every item out and removes the section; returns how many moved. Confirm twice first.
#[uniffi::export]
pub fn remove_section() -> Result<u32> {
    with_vault(|vault| {
        let moved = vault.remove_section().map_err(|error| KeycoveError::Failed(tr!("Couldn’t remove: {error}", error)))?;
        Ok(moved as u32)
    })
}
