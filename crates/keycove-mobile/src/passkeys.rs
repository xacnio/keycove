//! Passkeys and one-time codes for the system's AutoFill (iOS credential provider extension,
//! Android Credential Manager and autofill service).
//!
//! The signing is `keycove_core::passkey`; this is the phone apps' side of it: which passkeys a
//! site has, a sign-in with one, a new one saved, and the logins and authenticators whose
//! one-time codes fit a site. The private key never crosses to Swift or Kotlin; only the
//! signature and the public parts do.

use crate::{KeycoveError, Result, item_of, matching, not_found, parse_id, with_vault};
use crate::{Item, ItemId, ItemKind};
use keycove_core::model::site_name as core_site_name;
use keycove_core::passkey::{self, Passkey};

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

/// "Invalid passkey: <what>", in the person's language.
fn failed(what: &'static str) -> KeycoveError {
    keycove_core::Error::InvalidPasskey(what).into()
}

/// Every passkey the vault can sign with (outside the trash and locked sections), with its item.
fn all_passkeys(vault: &keycove_core::UnlockedVault) -> Vec<(ItemId, String, i64, Passkey)> {
    vault
        .entries()
        .iter()
        .filter(|entry| !entry.locked && !entry.overview.trashed && entry.overview.kind == ItemKind::Passkey)
        .filter_map(|entry| {
            let details = vault.details(entry.id).ok()?;
            let key = Passkey::from_item(&entry.overview, &details)?;
            Some((entry.id, entry.overview.title.clone(), entry.overview.used_at.unwrap_or(0), key))
        })
        .collect()
}

fn entry_of(id: ItemId, title: String, used_at: i64, key: &Passkey) -> PasskeyEntry {
    PasskeyEntry {
        id: id.to_string(),
        title,
        rp_id: key.rp_id.clone(),
        user_name: key.user_name.clone(),
        display_name: key.display_name.clone(),
        credential_id: key.credential_id.clone(),
        user_handle: key.user_handle.clone(),
        used_at,
    }
}

/// The passkeys for a site (`rp_id`: `example.com`, or an address), last used first. `None`
/// lists every passkey: for registering them with the system's AutoFill.
#[uniffi::export]
pub fn passkeys_for(rp_id: Option<String>) -> Result<Vec<PasskeyEntry>> {
    let wanted = rp_id.filter(|rp_id| !rp_id.trim().is_empty());
    with_vault(|vault| {
        let mut found: Vec<PasskeyEntry> = all_passkeys(vault)
            .into_iter()
            .filter(|(_, _, _, key)| wanted.as_deref().is_none_or(|wanted| passkey::matches(&key.rp_id, wanted)))
            .map(|(id, title, used_at, key)| entry_of(id, title, used_at, &key))
            .collect();
        found.sort_by(|a, b| b.used_at.cmp(&a.used_at).then_with(|| a.user_name.to_lowercase().cmp(&b.user_name.to_lowercase())));
        Ok(found)
    })
}

/// Whether the vault already has a passkey for the site with one of these credential ids (a
/// site's `excludeCredentials`: it would make a second one for the same account).
#[uniffi::export]
pub fn passkey_exists(rp_id: String, credential_ids: Vec<Vec<u8>>) -> Result<bool> {
    with_vault(|vault| {
        Ok(all_passkeys(vault)
            .iter()
            .any(|(_, _, _, key)| passkey::matches(&key.rp_id, &rp_id) && credential_ids.iter().any(|id| *id == key.credential_id)))
    })
}

/// Signs in to `rp_id` with a passkey, found by its item id or else by its credential id. The
/// passkey must belong to that site. Records the use.
#[uniffi::export]
pub fn passkey_assert(
    id: Option<String>,
    credential_id: Option<Vec<u8>>,
    rp_id: String,
    client_data_hash: Vec<u8>,
) -> Result<PasskeyAssertion> {
    if client_data_hash.len() != 32 {
        return Err(failed("client data hash"));
    }
    let wanted = id.filter(|id| !id.is_empty()).map(|id| parse_id(&id)).transpose()?;
    let credential_id = credential_id.filter(|id| !id.is_empty());
    if wanted.is_none() && credential_id.is_none() {
        return Err(not_found());
    }
    with_vault(|vault| {
        let (item, _, _, key) = all_passkeys(vault)
            .into_iter()
            .find(|(item, _, _, key)| {
                wanted.map_or(true, |wanted| *item == wanted)
                    && credential_id.as_ref().is_none_or(|id| *id == key.credential_id)
            })
            .ok_or_else(not_found)?;
        if !passkey::matches(&key.rp_id, &rp_id) {
            return Err(failed("relying party"));
        }
        let assertion = key.assert(&client_data_hash);
        let _ = vault.edit_overview_quietly(item, |overview| overview.used_at = Some(keycove_core::now_ms()));
        Ok(PasskeyAssertion {
            id: item.to_string(),
            rp_id: key.rp_id.clone(),
            user_name: key.user_name.clone(),
            credential_id: key.credential_id.clone(),
            user_handle: key.user_handle.clone(),
            authenticator_data: assertion.authenticator_data,
            signature: assertion.signature,
        })
    })
}

/// Makes a new passkey for an account on a site and saves it in the vault. The client data hash
/// is not part of a "none" attestation; it is checked only for its length, so a caller that
/// mixed up its arguments finds out here rather than at the site.
#[uniffi::export]
pub fn passkey_create(
    rp_id: String,
    user_name: String,
    display_name: String,
    user_handle: Vec<u8>,
    client_data_hash: Vec<u8>,
) -> Result<PasskeyRegistration> {
    if client_data_hash.len() != 32 {
        return Err(failed("client data hash"));
    }
    let key = Passkey::generate(&rp_id, user_name.trim(), display_name.trim(), &user_handle)?;
    let (mut overview, details) = key.to_item()?;
    // The site's name as the title (`github.com` → `GitHub`), like a login saved from AutoFill.
    let name = core_site_name(&format!("https://{}", key.rp_id));
    if !name.trim().is_empty() {
        overview.title = name;
    }
    with_vault(|vault| {
        let id = vault.add(overview, &details)?;
        Ok(PasskeyRegistration {
            id: id.to_string(),
            rp_id: key.rp_id.clone(),
            credential_id: key.credential_id.clone(),
            attestation_object: key.attestation_object(),
            authenticator_data: key.registration_authenticator_data(),
            public_key_der: key.public_key_der(),
            algorithm: passkey::ES256,
        })
    })
}

// ---- One-time codes ----

/// How well an authenticator (which often has no address, only the issuer as its title) fits
/// a site: its title is the site's name.
fn named_like(title: &str, web_domain: Option<&str>, package: Option<&str>) -> bool {
    let title: String = title.trim().to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    if title.chars().count() < 3 {
        return false;
    }
    if let Some(domain) = web_domain {
        let name: String = core_site_name(&format!("https://{}", domain.trim()))
            .to_lowercase()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        return name == title;
    }
    package.is_some_and(|package| package.to_lowercase().split(['.', '_']).any(|word| word == title))
}

/// The logins and authenticators with a one-time code for a web page (its domain) or an app
/// (its package), best first. With neither, every item that has one.
#[uniffi::export]
pub fn find_one_time_codes(web_domain: Option<String>, package_name: Option<String>) -> Result<Vec<Item>> {
    let web_domain = web_domain.filter(|domain| !domain.trim().is_empty());
    let package = package_name.filter(|package| !package.trim().is_empty());
    let any = web_domain.is_none() && package.is_none();
    with_vault(|vault| {
        let mut found: Vec<(u32, i64, Item)> = vault
            .entries()
            .iter()
            .filter(|entry| {
                !entry.locked
                    && !entry.overview.trashed
                    && entry.overview.has_totp
                    && matches!(entry.overview.kind, ItemKind::Login | ItemKind::Authenticator)
            })
            .filter_map(|entry| {
                let score = if any {
                    Some(1)
                } else {
                    matching::score(&entry.overview, web_domain.as_deref(), package.as_deref()).or_else(|| {
                        // Only an item without addresses: one with addresses said where it belongs.
                        (entry.overview.urls.is_empty() && named_like(&entry.overview.title, web_domain.as_deref(), package.as_deref()))
                            .then_some(120)
                    })
                }?;
                Some((score, entry.overview.used_at.unwrap_or(0), item_of(entry.id, &entry.overview)))
            })
            .collect();
        found.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then_with(|| a.2.title.to_lowercase().cmp(&b.2.title.to_lowercase())));
        Ok(found.into_iter().map(|(_, _, item)| item).collect())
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
