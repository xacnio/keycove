//! Passkeys and one-time codes for the system's AutoFill (iOS credential provider extension,
//! Android Credential Manager and autofill service).
//!
//! The signing is `keycove_core::passkey`; this is the phone apps' side of it: which passkeys a
//! site has, a sign-in with one, a new one saved, and the logins and authenticators whose
//! one-time codes fit a site. The private key never crosses to Swift or Kotlin; only the
//! signature and the public parts do.

use crate::{Result, item_of, not_found, parse_id, with_vault};
use crate::{Item, ItemKind};
use keycove_core::matching::Want;
use keycove_core::passkey;

/// A passkey as AutoFill lists it. Holds no secret.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PasskeyEntry {
    /// The item's id (the AutoFill record identifier).
    pub id: String,
    pub title: String,
    /// The site it signs in to: `example.com`.
    pub rp_id: String,
    pub user_name: String,
    pub display_name: String,
    /// As the site knows it (raw bytes; base64url in WebAuthn JSON).
    pub credential_id: Vec<u8>,
    /// The site's id for the account (raw bytes).
    pub user_handle: Vec<u8>,
    pub used_at: i64,
}

/// A sign-in, ready to hand to the system.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PasskeyAssertion {
    pub id: String,
    pub rp_id: String,
    pub user_name: String,
    pub credential_id: Vec<u8>,
    pub user_handle: Vec<u8>,
    pub authenticator_data: Vec<u8>,
    /// DER-encoded ECDSA (ES256) signature over the authenticator data and the client data hash.
    pub signature: Vec<u8>,
}

/// A new passkey, saved in the vault, with what the site needs to register it.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PasskeyRegistration {
    /// The new item's id.
    pub id: String,
    pub rp_id: String,
    pub credential_id: Vec<u8>,
    /// CBOR, "none" attestation.
    pub attestation_object: Vec<u8>,
    /// The authenticator data inside the attestation object (Android's JSON asks for it too).
    pub authenticator_data: Vec<u8>,
    /// X.509 SubjectPublicKeyInfo DER (Android's `publicKey`).
    pub public_key_der: Vec<u8>,
    /// COSE algorithm: always -7 (ES256).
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

/// The passkeys for a site, as the tests ask: [`find_passkeys`] with no allowed list.
#[cfg(test)]
pub fn passkeys_for(rp_id: Option<String>) -> Result<Vec<PasskeyEntry>> {
    find_passkeys(rp_id, Vec::new())
}

/// The passkeys a sign-in request can use: the site's (`None`: every passkey), only those whose
/// credential id the site allows (its `allowCredentials`; empty: any). Last used first, then by
/// user name (`keycove_core::passkey::find`).
#[uniffi::export]
pub fn find_passkeys(rp_id: Option<String>, allowed: Vec<Vec<u8>>) -> Result<Vec<PasskeyEntry>> {
    with_vault(|vault| Ok(passkey::find(vault, rp_id.as_deref(), &allowed).into_iter().map(entry_of).collect()))
}

/// Whether the vault has a passkey for the site with one of these credential ids (the tests'
/// check; [`passkey_register`] does it itself).
#[cfg(test)]
pub fn passkey_exists(rp_id: String, credential_ids: Vec<Vec<u8>>) -> Result<bool> {
    if credential_ids.is_empty() {
        return Ok(false);
    }
    with_vault(|vault| Ok(!passkey::find(vault, Some(&rp_id), &credential_ids).is_empty()))
}

/// Signs in to `rp_id` with a passkey picked by its item id, its credential id, or both (then
/// both must name the same passkey). The passkey must belong to that site and the client data
/// hash be 32 bytes. Records the use (`keycove_core::passkey::sign_in`).
#[uniffi::export]
pub fn passkey_assert(
    id: Option<String>,
    credential_id: Option<Vec<u8>>,
    rp_id: String,
    client_data_hash: Vec<u8>,
) -> Result<PasskeyAssertion> {
    let item = id.filter(|id| !id.is_empty()).map(|id| parse_id(&id)).transpose()?;
    with_vault(|vault| {
        let signed = passkey::sign_in(vault, &rp_id, item, credential_id.as_deref(), &client_data_hash).map_err(|error| match error {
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

/// What a site asks for when it registers a passkey.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PasskeyRequest {
    pub rp_id: String,
    pub user_name: String,
    /// Empty: none (Android's JSON has one; iOS passes the user name).
    pub display_name: String,
    pub user_handle: Vec<u8>,
    pub client_data_hash: Vec<u8>,
    /// COSE algorithms the site takes (`pubKeyCredParams`); empty when it did not say.
    pub algorithms: Vec<i64>,
    /// Credential ids the site already has for the account (`excludeCredentials`).
    pub excluded: Vec<Vec<u8>>,
}

/// The answer to [`passkey_register`]. `outcome`: `made` (then `registration` is set),
/// `unsupported` (the site takes no ES256: WebAuthn `NotSupportedError`) or `excluded` (the
/// vault already has one of the excluded credentials: `InvalidStateError`). `message` says it
/// in the person's language for the last two.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PasskeyRegisterResult {
    pub outcome: String,
    pub message: String,
    pub registration: Option<PasskeyRegistration>,
}

/// Makes the passkey a site asks for and saves it (`keycove_core::passkey::register`): checks
/// the algorithms and the excluded credentials, trims the names and caps them at 256 bytes,
/// titles it with the site's name. An unusable request (relying party, user handle, client
/// data hash) or a failed save fails with `KeycoveError.Failed(message)`.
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
            registration: Some(registration_of(made)),
        }),
        Err(refused @ (passkey::RegisterError::Unsupported | passkey::RegisterError::Excluded)) => Ok(PasskeyRegisterResult {
            outcome: refused.key().into(),
            message: refused.to_string(),
            registration: None,
        }),
        Err(passkey::RegisterError::Invalid(error) | passkey::RegisterError::Failed(error)) => Err(error.into()),
    })
}

fn registration_of(made: passkey::Registered) -> PasskeyRegistration {
    let key = made.passkey;
    PasskeyRegistration {
        id: made.id.to_string(),
        rp_id: key.rp_id.clone(),
        credential_id: key.credential_id.clone(),
        attestation_object: key.attestation_object(),
        authenticator_data: key.registration_authenticator_data(),
        public_key_der: key.public_key_der(),
        algorithm: passkey::ES256,
    }
}

/// [`passkey_register`] with no algorithm or exclusion list, for the tests.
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
    })?;
    result.registration.ok_or(crate::KeycoveError::Failed(result.message))
}

// ---- One-time codes ----

/// The logins and authenticators with a one-time code for a web page (its domain or address) or
/// an app (its package), best first, in the core's ranking; an authenticator without addresses
/// fits by its title (`GitHub` on github.com). With neither, every item that has one, last used
/// first.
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

/// The item's current one-time code, to fill: records the use. `None` when it has none.
#[uniffi::export]
pub fn fill_one_time_code(id: String) -> Result<Option<String>> {
    let id = parse_id(&id)?;
    with_vault(|vault| {
        let details = vault.details(id)?;
        let Some(totp) = details.totp else { return Ok(None) };
        let code = totp.code_now()?.to_string();
        let _ = vault.edit_overview_quietly(id, |overview| overview.used_at = Some(keycove_core::now_ms()));
        Ok(Some(code))
    })
}
