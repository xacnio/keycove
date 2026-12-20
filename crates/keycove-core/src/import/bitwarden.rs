//! Bitwarden JSON exports: the plain one, and the "password protected" encrypted one.
//!
//! A plain export is `{"encrypted": false, "folders": […], "items": […]}`; each item has a
//! `type` (1 login, 2 secure note, 3 card, 4 identity, 5 SSH key; newer apps add bank accounts,
//! driver's licences and passports), its name, notes, custom `fields`, `passwordHistory` and the
//! object of its type (`login`, `card`, `identity`, `sshKey`…).
//!
//! A password-protected export wraps the plain JSON in one encrypted value, as Bitwarden's
//! clients write it (`libs/tools/export-vault-core`, `libs/legacy-crypto`, read for this):
//!
//! * key = PBKDF2-HMAC-SHA256(password, salt, `kdfIterations`, 32 bytes) for `kdfType` 0, or
//!   Argon2id v1.3(password, SHA-256(salt), `kdfIterations` passes, `kdfMemory` MiB,
//!   `kdfParallelism` lanes, 32 bytes) for `kdfType` 1. The salt is the `salt` text itself (it
//!   looks like base64 but is used as its UTF-8 bytes).
//! * stretched: enc key = HKDF-Expand-SHA256(key, "enc", 32), mac key = HKDF-Expand(key, "mac", 32)
//! * values are EncStrings type 2: `2.<iv>|<ciphertext>|<mac>` in base64, AES-256-CBC (PKCS#7)
//!   with HMAC-SHA256(mac key, iv ‖ ciphertext).
//! * `encKeyValidation_DO_NOT_EDIT` holds a random GUID: when its MAC checks out the password is
//!   right. `data` holds the plain export.
//!
//! The KDF settings are bounded the way Bitwarden's own importer bounds them, so a crafted file
//! cannot make Argon2 take all the memory.
//!
//! An "account restricted" export (`encrypted: true` without `passwordProtected`) is sealed with
//! the Bitwarden account's own key, which only Bitwarden has: it is refused with a message.

use super::loose::Loose;
use super::{Format, Imported, OpenError, card_subtitle, field, iso_ms, totp_from};
use crate::SecretString;
use crate::model::{Card, Details, FieldKind, Identity, ItemKind, Overview, PastPassword, site_name};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use keycove_crypto::SecretBytes;
use keycove_i18n::t;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use zeroize::Zeroizing;

const PBKDF2_ITERATIONS: std::ops::RangeInclusive<i64> = 5_000..=2_000_000;
const ARGON2_ITERATIONS: std::ops::RangeInclusive<i64> = 2..=10;
const ARGON2_MEMORY_MIB: std::ops::RangeInclusive<i64> = 16..=1024;
const ARGON2_PARALLELISM: std::ops::RangeInclusive<i64> = 1..=16;

/// What kind of Bitwarden export a JSON document is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Plain,
    PasswordProtected,
    /// Sealed with the account's key: unreadable outside Bitwarden.
    AccountRestricted,
}

pub(super) fn kind(doc: &Loose) -> Option<Kind> {
    let encrypted = match doc.get("encrypted")? {
        Loose::Bool(value) => *value,
        _ => return None,
    };
    if !encrypted {
        return matches!(doc.get("items"), Some(Loose::List(_))).then_some(Kind::Plain);
    }
    if doc.get("passwordProtected").is_some_and(Loose::truthy) {
        return (doc.text("data").is_some() && doc.text("salt").is_some()).then_some(Kind::PasswordProtected);
    }
    Some(Kind::AccountRestricted)
}

/// Reads a plain export.
pub(super) fn read_plain(doc: &Loose) -> Imported {
    let folders: HashMap<&str, &str> = doc
        .list("folders")
        .iter()
        .filter_map(|folder| Some((folder.text("id")?, folder.text("name")?)))
        .collect();
    let mut items = Vec::new();
    let mut skipped = 0;
    for item in doc.list("items") {
        if !item.is_map() || item.get("deletedDate").is_some_and(|date| !matches!(date, Loose::Null)) {
            skipped += 1;
            continue;
        }
        let (built, passkeys, unusable) = read_item(item, &folders);
        items.push(built);
        items.extend(passkeys);
        skipped += unusable;
    }
    Imported {
        format: Format::BitwardenJson,
        items,
        skipped,
        files: 0,
        attachments: Vec::new(),
    }
}

/// Opens a password-protected export with its password and reads what it holds.
pub(super) fn read_protected(doc: &Loose, password: &[u8]) -> Result<Imported, OpenError> {
    let (enc, mac) = stretched_key(doc, password)?;
    let check = doc.text("encKeyValidation_DO_NOT_EDIT").ok_or_else(layout_error)?;
    match open(&enc, &mac, check) {
        Ok(_) => {}
        Err(Fault::Mac) => return Err(OpenError::WrongPassword),
        Err(Fault::Layout) => return Err(layout_error()),
    }
    let data = doc.text("data").ok_or_else(layout_error)?;
    let plain = open(&enc, &mac, data).map_err(|_| layout_error())?;
    let inner = Loose::parse(plain.expose()).ok_or_else(layout_error)?;
    if kind(&inner) != Some(Kind::Plain) {
        return Err(layout_error());
    }
    let mut imported = read_plain(&inner);
    imported.format = Format::BitwardenEncrypted;
    Ok(imported)
}

/// The message for an account-restricted export.
pub(super) fn account_restricted() -> OpenError {
    OpenError::Failed(
        t("This Bitwarden export is locked to your Bitwarden account and can’t be opened outside Bitwarden. Export again as “Password protected” or as unencrypted JSON.")
            .to_owned(),
    )
}

fn layout_error() -> OpenError {
    OpenError::Failed(t("This Bitwarden export is damaged or uses a format Keycove doesn’t know yet.").to_owned())
}

// ---------------------------------------------------------------------------------------------
// Crypto

enum Fault {
    /// Not an EncString of type 2, or not base64.
    Layout,
    /// The MAC does not match: the wrong key (or a changed file).
    Mac,
}

/// The enc and mac keys made from the password as the export's KDF settings say.
/// The enc key and the mac key.
type Keys = (Zeroizing<[u8; 32]>, Zeroizing<[u8; 32]>);

fn stretched_key(doc: &Loose, password: &[u8]) -> Result<Keys, OpenError> {
    let salt = doc.text("salt").ok_or_else(layout_error)?.as_bytes();
    let number = |key: &str| doc.get(key).and_then(Loose::int);
    let unsupported = || OpenError::Failed(t("This Bitwarden export uses key settings Keycove doesn’t accept.").to_owned());
    let iterations = number("kdfIterations").ok_or_else(unsupported)?;
    let key: Zeroizing<[u8; 32]> = match number("kdfType").unwrap_or(0) {
        0 if PBKDF2_ITERATIONS.contains(&iterations) => {
            super::kaspersky_vault::derive_key(password, salt, iterations as u32)
        }
        1 => {
            let memory = number("kdfMemory").filter(|memory| ARGON2_MEMORY_MIB.contains(memory)).ok_or_else(unsupported)?;
            let lanes = number("kdfParallelism").filter(|lanes| ARGON2_PARALLELISM.contains(lanes)).ok_or_else(unsupported)?;
            if !ARGON2_ITERATIONS.contains(&iterations) {
                return Err(unsupported());
            }
            let params = argon2::Params::new(memory as u32 * 1024, iterations as u32, lanes as u32, Some(32)).map_err(|_| unsupported())?;
            let argon = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
            let salt_hash = Sha256::digest(salt);
            let mut key = Zeroizing::new([0u8; 32]);
            argon.hash_password_into(password, &salt_hash, &mut key[..]).map_err(|_| unsupported())?;
            key
        }
        _ => return Err(unsupported()),
    };
    let hkdf = hkdf::Hkdf::<Sha256>::from_prk(&key[..]).map_err(|_| layout_error())?;
    let mut enc = Zeroizing::new([0u8; 32]);
    let mut mac = Zeroizing::new([0u8; 32]);
    hkdf.expand(b"enc", &mut enc[..]).map_err(|_| layout_error())?;
    hkdf.expand(b"mac", &mut mac[..]).map_err(|_| layout_error())?;
    Ok((enc, mac))
}

/// Opens an EncString of type 2: `2.iv|ciphertext|mac`.
fn open(enc: &[u8; 32], mac_key: &[u8; 32], encoded: &str) -> Result<SecretBytes, Fault> {
    let rest = encoded.trim().strip_prefix("2.").ok_or(Fault::Layout)?;
    let mut parts = rest.split('|');
    let (Some(iv), Some(ciphertext), Some(tag), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return Err(Fault::Layout);
    };
    let decode = |text: &str| STANDARD.decode(text.trim()).map_err(|_| Fault::Layout);
    let (iv, ciphertext, tag) = (decode(iv)?, decode(ciphertext)?, decode(tag)?);
    if iv.len() != 16 || ciphertext.is_empty() || ciphertext.len() % 16 != 0 {
        return Err(Fault::Layout);
    }
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(mac_key).expect("HMAC takes any key length");
    mac.update(&iv);
    mac.update(&ciphertext);
    mac.verify_slice(&tag).map_err(|_| Fault::Mac)?;
    super::kaspersky_vault::cbc_decrypt(enc, &iv, &ciphertext).ok_or(Fault::Layout)
}

// ---------------------------------------------------------------------------------------------
// Items

/// An item, the passkeys of a login (items of their own), and how many parts were left out.
fn read_item(item: &Loose, folders: &HashMap<&str, &str>) -> ((Overview, Details), Vec<(Overview, Details)>, usize) {
    let kind_number = item.get("type").and_then(Loose::int).unwrap_or(0);
    let name = item.text("name");
    let mut details = Details {
        notes: item.secret("notes"),
        ..Details::default()
    };
    let mut overview = Overview::new(ItemKind::Login, name.unwrap_or_default());
    overview.favorite = item.get("favorite").is_some_and(Loose::truthy);
    if let Some(folder) = item.text("folderId").and_then(|id| folders.get(id)) {
        overview.tags = vec![(*folder).to_owned()];
    }
    if let Some(created) = item.text("creationDate").and_then(iso_ms) {
        overview.created_at = created;
    }
    if let Some(updated) = item.text("revisionDate").and_then(iso_ms) {
        overview.updated_at = updated.max(overview.created_at);
    }
    custom_fields(item, &mut details);
    details.password_history = item
        .list("passwordHistory")
        .iter()
        .filter_map(|past| {
            Some(PastPassword {
                password: past.secret("password")?,
                replaced_at: past.text("lastUsedDate").and_then(iso_ms).unwrap_or(0),
            })
        })
        .collect();

    let mut passkeys = Vec::new();
    let mut unusable = 0;
    match kind_number {
        1 => {
            let login = item.get("login").unwrap_or(&Loose::Null);
            overview.urls = login.list("uris").iter().filter_map(|uri| uri.text("uri")).map(str::to_owned).collect();
            if let Some(username) = login.text("username") {
                overview.subtitle = username.to_owned();
                details.username = Some(SecretString::new(username));
            }
            details.password = login.secret("password");
            if let Some(code) = login.text("totp") {
                match totp_from(code) {
                    Some(totp) => {
                        overview.has_totp = true;
                        details.totp = Some(totp);
                    }
                    // Steam codes and other forms Keycove can't make codes from are kept.
                    None => details.fields.push(field(t("Secret key"), code, FieldKind::Hidden)),
                }
            }
            for credential in login.list("fido2Credentials") {
                match passkey(credential, name, overview.favorite) {
                    Some(item) => passkeys.push(item),
                    None => unusable += 1,
                }
            }
            if overview.title.is_empty() {
                overview.title = overview
                    .urls
                    .first()
                    .map(|url| site_name(url))
                    .filter(|name| !name.is_empty())
                    .or_else(|| (!overview.subtitle.is_empty()).then(|| overview.subtitle.clone()))
                    .unwrap_or_default();
            }
        }
        2 => overview.kind = ItemKind::Note,
        3 => {
            overview.kind = ItemKind::Card;
            let card = item.get("card").unwrap_or(&Loose::Null);
            let expiry = match (card.text("expMonth"), card.text("expYear")) {
                (Some(month), Some(year)) => {
                    let month = month.parse::<u32>().map_or_else(|_| month.to_owned(), |month| format!("{month:02}"));
                    let year = if year.len() == 4 { &year[2..] } else { year };
                    Some(SecretString::from_string(format!("{month}/{year}")))
                }
                (Some(month), None) => Some(SecretString::new(month)),
                (None, Some(year)) => Some(SecretString::new(year)),
                (None, None) => None,
            };
            let built = Card {
                holder: card.secret("cardholderName"),
                number: card.secret("number"),
                expiry,
                cvv: card.secret("code"),
                brand: card.text("brand").map(str::to_owned),
                ..Card::default()
            };
            overview.subtitle = card_subtitle(built.holder.as_ref(), built.number.as_ref());
            details.card = Some(built);
        }
        4 => {
            overview.kind = ItemKind::Identity;
            let identity = item.get("identity").unwrap_or(&Loose::Null);
            let names: Vec<&str> = ["firstName", "middleName", "lastName"].into_iter().filter_map(|key| identity.text(key)).collect();
            let full_name = Zeroizing::new(names.join(" "));
            let address: Vec<&str> = ["address1", "address2", "address3"].into_iter().filter_map(|key| identity.text(key)).collect();
            let address = Zeroizing::new(address.join("\n"));
            let built = Identity {
                full_name: (!full_name.is_empty()).then(|| SecretString::new(&full_name)),
                email: identity.secret("email"),
                phone: identity.secret("phone"),
                address: (!address.is_empty()).then(|| SecretString::new(&address)),
                city: identity.secret("city"),
                postal_code: identity.secret("postalCode"),
                country: identity.secret("country"),
                national_id: identity.secret("ssn"),
                ..Identity::default()
            };
            overview.subtitle = identity.text("email").unwrap_or_default().to_owned();
            if overview.title.is_empty() {
                overview.title = full_name.to_string();
            }
            details.identity = Some(built);
            for (key, label, kind) in [
                ("title", t("Title"), FieldKind::Text),
                ("state", t("State or province"), FieldKind::Text),
                ("company", t("Company"), FieldKind::Text),
                ("username", t("Username"), FieldKind::Text),
                ("passportNumber", t("Passport number"), FieldKind::Hidden),
                ("licenseNumber", t("License number"), FieldKind::Hidden),
            ] {
                if let Some(value) = identity.text(key) {
                    details.fields.push(field(label, value, kind));
                }
            }
        }
        5 => {
            overview.kind = ItemKind::SshKey;
            let key = item.get("sshKey").unwrap_or(&Loose::Null);
            for (from, to) in [("privateKey", "private_key"), ("publicKey", "public_key")] {
                if let Some(value) = key.secret(from) {
                    details.values.insert(to.to_owned(), value);
                }
            }
        }
        // Bank accounts, driver's licences, passports and whatever comes later: their values as
        // fields of an "other" item.
        _ => {
            overview.kind = ItemKind::Other;
            let known = ["login", "secureNote", "card", "identity", "sshKey", "fields", "passwordHistory", "fido2Credentials"];
            for (key, value) in item.entries() {
                if known.contains(&key.as_str()) || !value.is_map() {
                    continue;
                }
                for (name, inner) in value.entries() {
                    if let Some(text) = inner.scalar() {
                        details.fields.push(field(&humanize(name), &text, guess_kind(name)));
                    }
                }
            }
        }
    }
    if overview.title.trim().is_empty() {
        overview.title = (if overview.kind == ItemKind::Note { t("Note") } else { t("Untitled") }).to_owned();
    }
    ((overview, details), passkeys, unusable)
}

/// The item's own fields: text, hidden and true/false ones. Linked fields (type 3) only point
/// at the login's username or password and are left out.
fn custom_fields(item: &Loose, details: &mut Details) {
    for entry in item.list("fields") {
        let kind = match entry.get("type").and_then(Loose::int).unwrap_or(0) {
            0 | 2 => FieldKind::Text,
            1 => FieldKind::Hidden,
            _ => continue,
        };
        let Some(value) = entry.get("value").and_then(Loose::scalar) else {
            continue;
        };
        let kind = match kind {
            FieldKind::Text if value.contains('\n') => FieldKind::Multiline,
            FieldKind::Hidden if value.contains('\n') => FieldKind::MultilineHidden,
            kind => kind,
        };
        let name = entry.text("name").unwrap_or(t("Field"));
        details.fields.push(field(name, &value, kind));
    }
}

/// A passkey of a login as a passkey item, when it is one Keycove can sign with (ES256).
fn passkey(credential: &Loose, login_name: Option<&str>, favorite: bool) -> Option<(Overview, Details)> {
    use crate::passkey::{CREDENTIAL_ID, DISPLAY_NAME, PRIVATE_KEY, RP_ID, USER_HANDLE, decode, normalize_rp_id};
    let algorithm = credential.text("keyAlgorithm").unwrap_or("ECDSA");
    let curve = credential.text("keyCurve").unwrap_or("P-256");
    if !algorithm.eq_ignore_ascii_case("ECDSA") || !curve.eq_ignore_ascii_case("P-256") {
        return None;
    }
    let rp_id = normalize_rp_id(credential.text("rpId")?)?;
    let id = credential_id(credential.text("credentialId")?)?;
    let key = Zeroizing::new(decode(credential.text("keyValue")?)?);
    let user_name = credential.text("userName");
    let display_name = credential.text("userDisplayName");
    let title = credential.text("rpName").or(login_name).unwrap_or(&rp_id).to_owned();
    let mut overview = Overview::new(ItemKind::Passkey, title);
    overview.urls = vec![format!("https://{rp_id}")];
    overview.subtitle = user_name.or(display_name).unwrap_or_default().to_owned();
    overview.favorite = favorite;
    if let Some(created) = credential.text("creationDate").and_then(iso_ms) {
        overview.created_at = created;
        overview.updated_at = overview.updated_at.max(created);
    }
    let mut details = Details {
        username: user_name.map(SecretString::new),
        ..Details::default()
    };
    details.values.insert(RP_ID.to_owned(), SecretString::new(&rp_id));
    details.values.insert(CREDENTIAL_ID.to_owned(), SecretString::from_string(URL_SAFE_NO_PAD.encode(&id)));
    details.values.insert(PRIVATE_KEY.to_owned(), SecretString::from_string(STANDARD.encode(&key[..])));
    if let Some(handle) = credential.text("userHandle").and_then(decode) {
        details.values.insert(USER_HANDLE.to_owned(), SecretString::from_string(URL_SAFE_NO_PAD.encode(handle)));
    }
    if let Some(display_name) = display_name {
        details.values.insert(DISPLAY_NAME.to_owned(), SecretString::new(display_name));
    }
    Some((overview, details))
}

/// Bitwarden keeps a credential id as a GUID (its 16 bytes in written order), or as `b64.`
/// followed by base64url for ids made elsewhere.
fn credential_id(text: &str) -> Option<Vec<u8>> {
    if let Some(encoded) = text.strip_prefix("b64.") {
        return crate::passkey::decode(encoded);
    }
    let hex: String = text.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    (0..32).step_by(2).map(|at| u8::from_str_radix(&hex[at..at + 2], 16).ok()).collect()
}

/// `accountNumber` → `Account number`.
fn humanize(key: &str) -> String {
    let mut out = String::with_capacity(key.len() + 4);
    for (index, c) in key.chars().enumerate() {
        if index == 0 {
            out.extend(c.to_uppercase());
        } else if c.is_uppercase() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Numbers, codes and PINs of bank accounts and documents are hidden.
fn guess_kind(key: &str) -> FieldKind {
    let key = key.to_lowercase();
    if ["number", "pin", "code", "password", "iban", "ssn", "secret"].iter().any(|word| key.contains(word)) {
        FieldKind::Hidden
    } else {
        FieldKind::Text
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use cbc::cipher::{BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};

    pub(crate) const PLAIN: &str = r#"{
      "encrypted": false,
      "folders": [{"id": "f1", "name": "Work"}],
      "items": [
        {"id": "1", "folderId": "f1", "type": 1, "name": "GitHub", "notes": "dummy note", "favorite": true,
         "creationDate": "2024-01-02T03:04:05.678Z", "revisionDate": "2024-02-03T04:05:06Z",
         "fields": [{"name": "PIN", "value": "1234", "type": 1}, {"name": "Flag", "value": "true", "type": 2},
                    {"name": "Linked", "value": null, "type": 3, "linkedId": 100}],
         "passwordHistory": [{"lastUsedDate": "2023-05-06T07:08:09Z", "password": "old-dummy"}],
         "login": {"uris": [{"match": null, "uri": "https://github.com/login"}], "username": "octo",
                   "password": "dummy-pass", "totp": "JBSWY3DPEHPK3PXP",
                   "fido2Credentials": [{"credentialId": "fb6ed2f3-1c3b-4a5e-9b6a-0123456789ab", "keyType": "public-key",
                     "keyAlgorithm": "ECDSA", "keyCurve": "P-256", "keyValue": "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQg",
                     "rpId": "github.com", "userHandle": "dXNlcg", "userName": "octo", "counter": "0", "rpName": "GitHub",
                     "userDisplayName": "Octo Cat", "discoverable": "true", "creationDate": "2024-01-02T03:04:05Z"}]}},
        {"id": "2", "type": 2, "name": "Recovery", "notes": "dummy codes", "secureNote": {"type": 0}},
        {"id": "3", "type": 3, "name": "Visa", "card": {"cardholderName": "Jo Doe", "brand": "Visa", "number": "4111111111111111",
         "expMonth": "4", "expYear": "2031", "code": "123"}},
        {"id": "4", "type": 4, "name": "Me", "identity": {"firstName": "Jo", "lastName": "Doe", "email": "jo@example.com",
         "address1": "1 Main St", "city": "Town", "company": "Acme", "ssn": "000-00-0000"}},
        {"id": "5", "type": 5, "name": "Server key", "sshKey": {"privateKey": "-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\n-----END OPENSSH PRIVATE KEY-----", "publicKey": "ssh-ed25519 AAAA", "keyFingerprint": "SHA256:x"}},
        {"id": "6", "type": 6, "name": "Bank", "bankAccount": {"bankName": "Dummy Bank", "accountNumber": "000123"}},
        {"id": "7", "type": 2, "name": "Gone", "deletedDate": "2024-01-01T00:00:00Z"}
      ]
    }"#;

    #[test]
    fn reads_a_plain_export() {
        let doc = Loose::parse(PLAIN.as_bytes()).unwrap();
        assert_eq!(kind(&doc), Some(Kind::Plain));
        let imported = read_plain(&doc);
        assert_eq!(imported.format, Format::BitwardenJson);
        assert_eq!(imported.skipped, 1);
        let kinds: Vec<ItemKind> = imported.items.iter().map(|(overview, _)| overview.kind).collect();
        assert_eq!(
            kinds,
            [ItemKind::Login, ItemKind::Passkey, ItemKind::Note, ItemKind::Card, ItemKind::Identity, ItemKind::SshKey, ItemKind::Other]
        );

        let (login, details) = &imported.items[0];
        assert_eq!(login.title, "GitHub");
        assert_eq!(login.urls, ["https://github.com/login"]);
        assert_eq!(login.tags, ["Work"]);
        assert!(login.favorite && login.has_totp);
        assert_eq!(login.created_at, 1_704_164_645_678);
        assert_eq!(details.password.as_ref().unwrap().expose(), "dummy-pass");
        assert_eq!(details.fields.len(), 2);
        assert_eq!(details.fields[0].kind, FieldKind::Hidden);
        assert_eq!(details.password_history.len(), 1);

        let (passkey, details) = &imported.items[1];
        assert_eq!(passkey.urls, ["https://github.com"]);
        assert_eq!(details.values[crate::passkey::CREDENTIAL_ID].expose(), "-27S8xw7Sl6bagEjRWeJqw");
        assert_eq!(details.values[crate::passkey::USER_HANDLE].expose(), "dXNlcg");

        let (card, details) = &imported.items[3];
        assert_eq!(card.subtitle, "Jo Doe · 1111");
        assert_eq!(details.card.as_ref().unwrap().expiry.as_ref().unwrap().expose(), "04/31");

        let (identity, details) = &imported.items[4];
        assert_eq!(identity.subtitle, "jo@example.com");
        assert_eq!(details.identity.as_ref().unwrap().full_name.as_ref().unwrap().expose(), "Jo Doe");

        let (_, details) = &imported.items[5];
        assert_eq!(details.value("public_key"), "ssh-ed25519 AAAA");

        let (_, details) = &imported.items[6];
        assert_eq!(details.fields[1].name, "Account number");
        assert_eq!(details.fields[1].kind, FieldKind::Hidden);
    }

    fn seal(enc: &[u8; 32], mac_key: &[u8; 32], iv: [u8; 16], plain: &[u8]) -> String {
        let mut buffer = plain.to_vec();
        buffer.resize(plain.len() + 16, 0);
        let len = cbc::Encryptor::<aes::Aes256>::new_from_slices(enc, &iv)
            .unwrap()
            .encrypt_padded_mut::<Pkcs7>(&mut buffer, plain.len())
            .unwrap()
            .len();
        buffer.truncate(len);
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(mac_key).unwrap();
        mac.update(&iv);
        mac.update(&buffer);
        format!("2.{}|{}|{}", STANDARD.encode(iv), STANDARD.encode(&buffer), STANDARD.encode(mac.finalize().into_bytes()))
    }

    /// Writes a password-protected export the way Bitwarden's clients do.
    pub(crate) fn protected_export(password: &str, argon: bool) -> String {
        let salt = "c2FsdHNhbHRzYWx0c2FsdA==";
        let settings = if argon {
            serde_json::json!({"kdfType": 1, "kdfIterations": 2, "kdfMemory": 16, "kdfParallelism": 1})
        } else {
            serde_json::json!({"kdfType": 0, "kdfIterations": 5000})
        };
        let mut with_salt = serde_json::json!({"salt": salt});
        with_salt.as_object_mut().unwrap().extend(settings.as_object().unwrap().clone());
        let settings = Loose::parse(with_salt.to_string().as_bytes()).unwrap();
        let (enc, mac) = stretched_key(&settings, password.as_bytes()).ok().unwrap();
        let mut out = with_salt;
        let object = out.as_object_mut().unwrap();
        object.insert("encrypted".into(), true.into());
        object.insert("passwordProtected".into(), true.into());
        object.insert("encKeyValidation_DO_NOT_EDIT".into(), seal(&enc, &mac, [1; 16], b"6f1c1a2e-0000-4000-8000-000000000000").into());
        object.insert("data".into(), seal(&enc, &mac, [2; 16], PLAIN.as_bytes()).into());
        out.to_string()
    }

    #[test]
    fn stretches_the_key_like_bitwarden() {
        // HKDF-Expand with SHA-256, as RFC 5869 test case 1's expand step (PRK and info from
        // there, 32 bytes of output).
        let prk: [u8; 32] = (0..32)
            .map(|at| u8::from_str_radix(&"077709362c2e32df0ddc3f0dc47bba6390b6c73bb50f9c3122ec844ad7c2b3e5"[at * 2..at * 2 + 2], 16).unwrap())
            .collect::<Vec<u8>>()
            .try_into()
            .unwrap();
        let mut okm = [0u8; 42];
        hkdf::Hkdf::<Sha256>::from_prk(&prk).unwrap().expand(&(0xf0u8..=0xf9).collect::<Vec<u8>>(), &mut okm).unwrap();
        assert_eq!(okm[..4], [0x3c, 0xb2, 0x5f, 0x25]);
    }

    #[test]
    fn opens_a_password_protected_export() {
        for argon in [false, true] {
            let file = protected_export("dummy-export-password", argon);
            let doc = Loose::parse(file.as_bytes()).unwrap();
            assert_eq!(kind(&doc), Some(Kind::PasswordProtected));
            let imported = read_protected(&doc, b"dummy-export-password").unwrap();
            assert_eq!(imported.format, Format::BitwardenEncrypted);
            assert_eq!(imported.items.len(), 7);
            assert!(matches!(read_protected(&doc, b"wrong"), Err(OpenError::WrongPassword)));
        }
    }

    #[test]
    fn refuses_account_restricted_and_hostile_settings() {
        let doc = Loose::parse(br#"{"encrypted": true, "encKeyValidation_DO_NOT_EDIT": "2.x|y|z", "items": []}"#).unwrap();
        assert_eq!(kind(&doc), Some(Kind::AccountRestricted));
        let doc = Loose::parse(
            br#"{"encrypted": true, "passwordProtected": true, "salt": "x", "kdfType": 1, "kdfIterations": 3, "kdfMemory": 999999, "kdfParallelism": 4, "encKeyValidation_DO_NOT_EDIT": "2.a|b|c", "data": "2.a|b|c"}"#,
        )
        .unwrap();
        assert!(matches!(read_protected(&doc, b"pw"), Err(OpenError::Failed(_))));
        assert!(kind(&Loose::parse(br#"{"items": []}"#).unwrap()).is_none());
    }
}
