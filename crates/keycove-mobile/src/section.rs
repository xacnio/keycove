//! The protected section: the technical items (servers, SSH keys, certificates, wallets, API
//! keys, licences, Wi-Fi) behind a password of their own, stretched with the Secret Key like the
//! master password. While it is locked those items show only as a count, and none can be added.
//!
//! Deriving a section password can take up to about a second on a phone: call these off the main thread.

use crate::{KeycoveError, Result, secret, with_vault};
use keycove_core::vault::{SectionPassword, SectionState};
use keycove_crypto::{AccountSecretKey, Key};
use keycove_i18n::{t, tr};
use zeroize::Zeroize;

/// The shortest section password.
const MIN_CHARS: usize = 8;

/// The Secret Key a section needs, or `None` for a password-only vault (which has none).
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

/// `off` (no section), `locked` or `open`.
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

/// How many items the locked section holds (not counting the trash); 0 when it is open or off.
#[uniffi::export]
pub fn locked_count() -> Result<u32> {
    with_vault(|vault| Ok(vault.entries().iter().filter(|entry| entry.locked && !entry.overview.trashed).count() as u32))
}

/// Opens the section with its password. A wrong one fails with "Incorrect password."
#[uniffi::export]
pub fn unlock_section(password: Vec<u8>, secret_key_text: String) -> Result<()> {
    let password = secret(password);
    if password.is_empty() {
        return Err(KeycoveError::Failed(t("Enter your section password.").into()));
    }
    with_vault(|vault| {
        let key = section_secret_key(vault, &secret_key_text)?;
        let params = vault.section_params().ok_or_else(|| KeycoveError::Failed(t("There is no protected section.").into()))?;
        let derived = SectionPassword::derive_opt(params, &password, key.as_ref()).map_err(failed)?;
        vault.unlock_section(&derived).map_err(failed)
    })
}

/// The section key, to keep behind the fingerprint like the vault key. `None` while locked.
#[uniffi::export]
pub fn section_key() -> Result<Option<Vec<u8>>> {
    with_vault(|vault| Ok(vault.export_section_key().map(|key| key.as_bytes().to_vec())))
}

/// Opens the section with the key kept behind the fingerprint. Fails when the section was made
/// again on another device (that copy of its key is stale: unlock with the password).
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

/// Forgets the section key and what its items are called.
#[uniffi::export]
pub fn lock_section() -> Result<()> {
    with_vault(|vault| Ok(vault.lock_section()?))
}

/// Checks a new section password as the desktop does; the derived password when it is fine.
fn new_password(password: Vec<u8>, confirm: Vec<u8>, secret_key_text: &str, vault: &keycove_core::UnlockedVault) -> Result<SectionPassword> {
    let password = secret(password);
    let confirm = secret(confirm);
    let chars = std::str::from_utf8(password.expose()).map(|text| text.chars().count()).unwrap_or(password.len());
    if chars < MIN_CHARS {
        return Err(KeycoveError::Failed(t("Your section password must be at least 8 characters long.").into()));
    }
    if password.expose() != confirm.expose() {
        return Err(KeycoveError::Failed(t("Passwords don’t match.").into()));
    }
    let key = section_secret_key(vault, secret_key_text)?;
    // The same password as the vault's would make the second lock open with the first.
    if vault.verify_password_opt(&password, key.as_ref()).unwrap_or(false) {
        return Err(KeycoveError::Failed(t("Choose a password different from your master password.").into()));
    }
    SectionPassword::new_opt(&password, key.as_ref()).map_err(failed)
}

/// Makes the section and moves the technical items into it; returns how many moved. The
/// password must be 8+ characters, typed twice, and differ from the master password.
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

/// Gives the open section a new password; its items stay as they are.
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

/// Moves every item out of the open section and removes it; returns how many moved. Ask twice
/// first, as the desktop does.
#[uniffi::export]
pub fn remove_section() -> Result<u32> {
    with_vault(|vault| {
        let moved = vault.remove_section().map_err(|error| KeycoveError::Failed(tr!("Couldn’t remove: {error}", error)))?;
        Ok(moved as u32)
    })
}
