// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Passkeys and TOTP for the system AutoFill (iOS credential provider, Android Credential Manager).
//! Signing happens in `keycove_core::passkey`; the private key never crosses the FFI.

use crate::{Result, item_of, not_found, parse_id, with_vault};
use crate::{Item, ItemKind};
use keycove_core::matching::Want;
use keycove_core::passkey;

/// Holds no secret.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PasskeyEntry {
    /// Item id (the AutoFill record identifier).
    pub id: String,
    pub title: String,
    /// `example.com`.
    pub rp_id: String,
    pub user_name: String,
    pub display_name: String,
    /// Raw bytes; base64url in WebAuthn JSON.
    pub credential_id: Vec<u8>,
    /// Raw bytes.
    pub user_handle: Vec<u8>,
    pub used_at: i64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct PasskeyAssertion {
    pub id: String,
    pub rp_id: String,
    pub user_name: String,
    pub credential_id: Vec<u8>,
    pub user_handle: Vec<u8>,
    pub authenticator_data: Vec<u8>,
    /// DER ECDSA (ES256) signature over authenticator data and the client data hash.
    pub signature: Vec<u8>,
}

/// A saved passkey plus what the site needs to register it.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PasskeyRegistration {
    pub id: String,
    pub rp_id: String,
    pub credential_id: Vec<u8>,
    /// CBOR, "none" attestation.
    pub attestation_object: Vec<u8>,
    /// Also inside the attestation object; Android's JSON asks for it separately.
    pub authenticator_data: Vec<u8>,
    /// X.509 SubjectPublicKeyInfo DER (Android's `publicKey`).
    pub public_key_der: Vec<u8>,
    /// Always -7 (ES256).
    pub algorithm: i64,
}

fn entry_of(found: passkey::Found) -> PasskeyEntry {
    PasskeyEntry {
        id: found.id.to_string(),
        title: found.title,
        rp_id: found.passkey.rp_id.clone(),
        user_name: found.passkey.user_name.clone(),
        display_name: found.passkey.display_name.clone(),
        credential_id: found.passkey.credential_id.clone(),
        user_handle: found.passkey.user_handle.clone(),
        used_at: found.used_at,
    }
}

/// [`find_passkeys`] with no allow list, for tests.
#[cfg(test)]
pub fn passkeys_for(rp_id: Option<String>) -> Result<Vec<PasskeyEntry>> {
    find_passkeys(rp_id, Vec::new())
}

/// Passkeys usable for a request: the site's (`None`: all), filtered by `allowCredentials` (empty:
/// any). Last used first, then by user name.
#[uniffi::export]
pub fn find_passkeys(rp_id: Option<String>, allowed: Vec<Vec<u8>>) -> Result<Vec<PasskeyEntry>> {
    with_vault(|vault| Ok(passkey::find(vault, rp_id.as_deref(), &allowed).into_iter().map(entry_of).collect()))
}

#[cfg(test)]
pub fn passkey_exists(rp_id: String, credential_ids: Vec<Vec<u8>>) -> Result<bool> {
    if credential_ids.is_empty() {
        return Ok(false);
    }
    with_vault(|vault| Ok(!passkey::find(vault, Some(&rp_id), &credential_ids).is_empty()))
}

/// Signs in to `rp_id` with a passkey picked by item id, credential id, or both (must agree). The
/// passkey must belong to the site and the client data hash be 32 bytes. Records the use.
/// `user_verified`: a biometric or the master password was given for this request, not before it.
#[uniffi::export]
pub fn passkey_assert(
    id: Option<String>,
    credential_id: Option<Vec<u8>>,
    rp_id: String,
    client_data_hash: Vec<u8>,
    user_verified: bool,
) -> Result<PasskeyAssertion> {
    let item = id.filter(|id| !id.is_empty()).map(|id| parse_id(&id)).transpose()?;
    with_vault(|vault| {
        let signed = passkey::sign_in(vault, &rp_id, item, credential_id.as_deref(), &client_data_hash, user_verified).map_err(|error| match error {
            keycove_core::Error::NotFound => not_found(),
            other => other.into(),
        })?;
        Ok(PasskeyAssertion {
            id: signed.id.to_string(),
            rp_id: signed.passkey.rp_id.clone(),
            user_name: signed.passkey.user_name.clone(),
            credential_id: signed.passkey.credential_id.clone(),
            user_handle: signed.passkey.user_handle.clone(),
            authenticator_data: signed.assertion.authenticator_data,
            signature: signed.assertion.signature,
        })
    })
}

/// A registration request.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PasskeyRequest {
    pub rp_id: String,
    pub user_name: String,
    /// Empty: none (Android's JSON has one; iOS passes the user name).
    pub display_name: String,
    pub user_handle: Vec<u8>,
    pub client_data_hash: Vec<u8>,
    /// `pubKeyCredParams`; empty when unspecified.
    pub algorithms: Vec<i64>,
    /// `excludeCredentials`.
    pub excluded: Vec<Vec<u8>>,
    /// As in [`passkey_assert`].
    pub user_verified: bool,
}

/// `outcome`: `made` (`registration` set), `unsupported` (no ES256: `NotSupportedError`) or
/// `excluded` (`InvalidStateError`). `message` is localized for the last two.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PasskeyRegisterResult {
    pub outcome: String,
    pub message: String,
    pub registration: Option<PasskeyRegistration>,
}

/// Creates and saves a passkey (`keycove_core::passkey::register`). Names are trimmed and capped at
/// 256 bytes. A bad request or failed save fails with `KeycoveError.Failed(message)`.
#[uniffi::export]
pub fn passkey_register(request: PasskeyRequest) -> Result<PasskeyRegisterResult> {
    let new = passkey::NewPasskey {
        rp_id: &request.rp_id,
        user_name: &request.user_name,
        display_name: &request.display_name,
        user_handle: &request.user_handle,
        client_data_hash: &request.client_data_hash,
        algorithms: &request.algorithms,
        excluded: &request.excluded,
    };
    with_vault(|vault| match passkey::register(vault, &new) {
        Ok(made) => Ok(PasskeyRegisterResult {
            outcome: "made".into(),
            message: String::new(),
            registration: Some(registration_of(made, request.user_verified)),
        }),
        Err(refused @ (passkey::RegisterError::Unsupported | passkey::RegisterError::Excluded)) => Ok(PasskeyRegisterResult {
            outcome: refused.key().into(),
            message: refused.to_string(),
            registration: None,
        }),
        Err(passkey::RegisterError::Invalid(error) | passkey::RegisterError::Failed(error)) => Err(error.into()),
    })
}

fn registration_of(made: passkey::Registered, user_verified: bool) -> PasskeyRegistration {
    let key = made.passkey;
    PasskeyRegistration {
        id: made.id.to_string(),
        rp_id: key.rp_id.clone(),
        credential_id: key.credential_id.clone(),
        attestation_object: key.attestation_object(user_verified),
        authenticator_data: key.registration_authenticator_data(user_verified),
        public_key_der: key.public_key_der(),
        algorithm: passkey::ES256,
    }
}

/// [`passkey_register`] with no algorithm or exclusion list, for tests.
#[cfg(test)]
pub fn passkey_create(
    rp_id: String,
    user_name: String,
    display_name: String,
    user_handle: Vec<u8>,
    client_data_hash: Vec<u8>,
) -> Result<PasskeyRegistration> {
    let result = passkey_register(PasskeyRequest {
        rp_id,
        user_name,
        display_name,
        user_handle,
        client_data_hash,
        algorithms: Vec::new(),
        excluded: Vec::new(),
        user_verified: true,
    })?;
    result.registration.ok_or(crate::KeycoveError::Failed(result.message))
}

/// Logins and authenticators with a TOTP for a page or app, best first; an authenticator without
/// URLs matches by title (`GitHub` on github.com). With neither, every one, last used first.
#[uniffi::export]
pub fn find_one_time_codes(web_domain: Option<String>, package_name: Option<String>) -> Result<Vec<Item>> {
    let target = crate::matching::target(web_domain.as_deref(), package_name.as_deref());
    if target.page.is_some() || target.app.is_some() {
        return crate::matching::ranked(Want::Codes, web_domain.as_deref(), package_name.as_deref());
    }
    with_vault(|vault| {
        let mut found: Vec<&keycove_core::Entry> = vault
            .entries()
            .iter()
            .filter(|entry| {
                !entry.locked
                    && entry.overview.active()
                    && entry.overview.has_totp
                    && matches!(entry.overview.kind, ItemKind::Login | ItemKind::Authenticator)
            })
            .collect();
        keycove_core::listing::sort_entries(&mut found, keycove_core::listing::Sort::Used);
        Ok(found.into_iter().map(|entry| item_of(entry.id, &entry.overview)).collect())
    })
}

/// Current TOTP to fill; records the use. `None` when the item has none.
#[uniffi::export]
pub fn fill_one_time_code(id: String) -> Result<Option<String>> {
    fill_one_time_code_on(id, Vec::new())
}

/// [`fill_one_time_code`] for a code picked on `pages`: an addressless authenticator that matched one
/// by name is bound to it, so look-alike sites stop getting it.
#[uniffi::export]
pub fn fill_one_time_code_on(id: String, pages: Vec<String>) -> Result<Option<String>> {
    let id = parse_id(&id)?;
    with_vault(|vault| {
        let details = vault.details(id)?;
        let Some(totp) = details.totp else { return Ok(None) };
        let code = totp.code_now()?.to_string();
        let pages: Vec<&str> = pages.iter().map(String::as_str).collect();
        let _ = keycove_core::linking::bind_named_code(vault, id, &pages);
        let _ = vault.edit_overview_quietly(id, |overview| overview.used_at = Some(keycove_core::now_ms()));
        Ok(Some(code))
    })
}
