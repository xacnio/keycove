//! Passkeys (WebAuthn credentials) that Keycove keeps and signs in with itself, through the
//! system's AutoFill on macOS, iOS and Android: an ES256 (ECDSA P-256) key pair per site and
//! account. The private key never leaves the vault; only signatures do.
//!
//! A passkey item keeps its data in [`Details::values`] under the keys below, the username in
//! [`Details::username`] and the site as `https://<rp id>` in the overview's URLs. Passkeys
//! imported from Kaspersky Password Manager before this existed kept the same data as custom
//! fields; [`Passkey::from_item`] reads those too.

use crate::model::{CustomField, Details, FieldKind, ItemKind, Overview};
use crate::{Error, Result, SecretString};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use p256::pkcs8::{DecodePrivateKey, EncodePrivateKey};
use sha2::{Digest, Sha256};

/// The relying party: the site the passkey signs in to (`example.com`).
pub const RP_ID: &str = "rp_id";
/// The name the site shows for the account, besides the username.
pub const DISPLAY_NAME: &str = "display_name";
/// The credential's id as the site knows it, base64url.
pub const CREDENTIAL_ID: &str = "credential_id";
/// The site's id for the account, base64url; handed back on every sign-in.
pub const USER_HANDLE: &str = "user_handle";
/// The P-256 private key, PKCS#8 DER in base64.
pub const PRIVATE_KEY: &str = "private_key";

/// Authenticator data flags (WebAuthn §6.1): user present, user verified, backup eligible and
/// backed up (the vault syncs, so every passkey is a synced one), attested credential data.
const UP: u8 = 0x01;
const UV: u8 = 0x04;
const BE: u8 = 0x08;
const BS: u8 = 0x10;
const AT: u8 = 0x40;

/// COSE algorithm -7: ECDSA with SHA-256 on P-256. The only one Keycove makes and the one every
/// site accepts.
pub const ES256: i64 = -7;

/// One passkey, ready to sign with.
pub struct Passkey {
    pub rp_id: String,
    pub user_name: String,
    pub display_name: String,
    pub credential_id: Vec<u8>,
    pub user_handle: Vec<u8>,
    key: SigningKey,
}

/// A sign-in: what the site checks (WebAuthn `navigator.credentials.get`).
pub struct Assertion {
    pub authenticator_data: Vec<u8>,
    /// DER-encoded ECDSA signature over the authenticator data and the client data hash.
    pub signature: Vec<u8>,
}

impl Passkey {
    /// A new passkey for an account on a site: a fresh key pair and a random credential id.
    pub fn generate(rp_id: &str, user_name: &str, display_name: &str, user_handle: &[u8]) -> Result<Passkey> {
        let rp_id = normalize_rp_id(rp_id).ok_or_else(|| Error::InvalidPasskey("relying party"))?;
        if user_handle.is_empty() || user_handle.len() > 64 {
            return Err(Error::InvalidPasskey("user handle"));
        }
        let key = loop {
            let bytes = zeroize::Zeroizing::new(keycove_crypto::random_array::<32>()?);
            // Almost every 32 bytes are a valid scalar; the loop only guards the rare exception.
            if let Ok(key) = SigningKey::from_slice(bytes.as_ref()) {
                break key;
            }
        };
        Ok(Passkey {
            rp_id,
            user_name: user_name.to_owned(),
            display_name: display_name.to_owned(),
            credential_id: keycove_crypto::random_array::<16>()?.to_vec(),
            user_handle: user_handle.to_vec(),
            key,
        })
    }

    /// The passkey an item holds, if it is a passkey with everything needed to sign.
    pub fn from_item(overview: &Overview, details: &Details) -> Option<Passkey> {
        if overview.kind != ItemKind::Passkey {
            return None;
        }
        let value = |key: &str, legacy: &'static str| -> Option<String> {
            details
                .values
                .get(key)
                .map(|value| value.expose().trim().to_owned())
                .filter(|value| !value.is_empty())
                .or_else(|| legacy_field(details, legacy))
        };
        let rp_id = value(RP_ID, "Relying party")
            .or_else(|| overview.urls.first().map(|url| crate::model::host_of(url)))
            .and_then(|rp_id| normalize_rp_id(&rp_id))?;
        let credential_id = decode(&value(CREDENTIAL_ID, "Credential ID")?)?;
        let user_handle = value(USER_HANDLE, "User handle").and_then(|handle| decode(&handle)).unwrap_or_default();
        let key = parse_key(&value(PRIVATE_KEY, "Private key")?)?;
        let user_name = details
            .username
            .as_ref()
            .map(|name| name.expose().to_owned())
            .or_else(|| legacy_field(details, "Username"))
            .unwrap_or_else(|| overview.subtitle.clone());
        Some(Passkey {
            rp_id,
            user_name,
            display_name: value(DISPLAY_NAME, "Display name").unwrap_or_default(),
            credential_id,
            user_handle,
            key,
        })
    }

    /// The item to save it as.
    pub fn to_item(&self) -> Result<(Overview, Details)> {
        let mut overview = Overview::new(ItemKind::Passkey, self.rp_id.clone());
        overview.urls = vec![format!("https://{}", self.rp_id)];
        overview.subtitle = if self.user_name.is_empty() { self.display_name.clone() } else { self.user_name.clone() };
        let der = self.key.to_pkcs8_der().map_err(|_| Error::InvalidPasskey("private key"))?;
        let mut details = Details {
            username: (!self.user_name.is_empty()).then(|| SecretString::new(&self.user_name)),
            ..Details::default()
        };
        let mut put = |key: &str, value: String| {
            if !value.is_empty() {
                details.values.insert(key.to_owned(), SecretString::from_string(value));
            }
        };
        put(RP_ID, self.rp_id.clone());
        put(DISPLAY_NAME, self.display_name.clone());
        put(CREDENTIAL_ID, URL_SAFE_NO_PAD.encode(&self.credential_id));
        put(USER_HANDLE, URL_SAFE_NO_PAD.encode(&self.user_handle));
        put(PRIVATE_KEY, STANDARD.encode(der.as_bytes()));
        Ok((overview, details))
    }

    /// Signs in: authenticator data for this site, signed together with the hash of the
    /// browser's client data.
    pub fn assert(&self, client_data_hash: &[u8]) -> Assertion {
        let authenticator_data = self.authenticator_data(UP | UV | BE | BS, None);
        let mut signed = authenticator_data.clone();
        signed.extend_from_slice(client_data_hash);
        let signature: Signature = self.key.sign(&signed);
        Assertion {
            authenticator_data,
            signature: signature.to_der().as_bytes().to_vec(),
        }
    }

    /// The attestation object for registering it (WebAuthn `navigator.credentials.create`), with
    /// "none" attestation: the site gets the public key and the credential id, no certificate.
    pub fn attestation_object(&self) -> Vec<u8> {
        let mut attested = Vec::with_capacity(16 + 2 + self.credential_id.len() + 77);
        // AAGUID: all zeros, as for "none" attestation.
        attested.extend_from_slice(&[0u8; 16]);
        attested.extend_from_slice(&(self.credential_id.len() as u16).to_be_bytes());
        attested.extend_from_slice(&self.credential_id);
        attested.extend_from_slice(&self.cose_public_key());
        let authenticator_data = self.authenticator_data(UP | UV | BE | BS | AT, Some(&attested));
        let mut object = vec![0xa3];
        cbor_text(&mut object, "fmt");
        cbor_text(&mut object, "none");
        cbor_text(&mut object, "attStmt");
        object.push(0xa0);
        cbor_text(&mut object, "authData");
        cbor_bytes(&mut object, &authenticator_data);
        object
    }

    /// The authenticator data as made for a registration (the attested public key included);
    /// some platforms want it besides the attestation object.
    pub fn registration_authenticator_data(&self) -> Vec<u8> {
        let mut attested = Vec::new();
        attested.extend_from_slice(&[0u8; 16]);
        attested.extend_from_slice(&(self.credential_id.len() as u16).to_be_bytes());
        attested.extend_from_slice(&self.credential_id);
        attested.extend_from_slice(&self.cose_public_key());
        self.authenticator_data(UP | UV | BE | BS | AT, Some(&attested))
    }

    /// The public key as COSE_Key (RFC 9053): EC2, ES256, P-256, x and y.
    pub fn cose_public_key(&self) -> Vec<u8> {
        let point = self.key.verifying_key().to_encoded_point(false);
        let (x, y) = (point.x().map(|x| x.to_vec()).unwrap_or_default(), point.y().map(|y| y.to_vec()).unwrap_or_default());
        let mut key = vec![0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21];
        cbor_bytes(&mut key, &x);
        key.push(0x22);
        cbor_bytes(&mut key, &y);
        key
    }

    /// The public key as X.509 SubjectPublicKeyInfo DER, which Android's Credential Manager asks for.
    pub fn public_key_der(&self) -> Vec<u8> {
        use p256::pkcs8::EncodePublicKey;
        self.key
            .verifying_key()
            .to_public_key_der()
            .map(|der| der.as_bytes().to_vec())
            .unwrap_or_default()
    }

    /// rpIdHash, flags, a signature counter of 0 (a synced passkey has none) and the attested
    /// credential data when registering.
    fn authenticator_data(&self, flags: u8, attested: Option<&[u8]>) -> Vec<u8> {
        let mut data = Vec::with_capacity(37 + attested.map_or(0, <[u8]>::len));
        data.extend_from_slice(&Sha256::digest(self.rp_id.as_bytes()));
        data.push(flags);
        data.extend_from_slice(&0u32.to_be_bytes());
        if let Some(attested) = attested {
            data.extend_from_slice(attested);
        }
        data
    }
}

/// `example.com` from `https://Example.com/`, `example.com` or `Example.COM`; `None` for
/// something that isn't a host name.
pub fn normalize_rp_id(value: &str) -> Option<String> {
    let value = value.trim();
    let host = value.split_once("://").map_or(value, |(_, rest)| rest);
    let host = host.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let host = host.split(':').next().unwrap_or_default().trim_end_matches('.').to_ascii_lowercase();
    let valid = !host.is_empty()
        && host.len() <= 253
        && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        && !host.starts_with('.');
    valid.then_some(host)
}

/// Whether a passkey made for `rp_id` may sign in on a page or app asking for `requested`: the
/// same relying party (the system has already checked the page belongs to it).
pub fn matches(rp_id: &str, requested: &str) -> bool {
    normalize_rp_id(requested).is_some_and(|requested| requested == rp_id)
}

/// The credential id of a passkey item as base64url, without reading its private key: for
/// listing passkeys without decoding them.
pub fn credential_id_of(details: &Details) -> Option<String> {
    details
        .values
        .get(CREDENTIAL_ID)
        .map(|value| value.expose().trim().to_owned())
        .or_else(|| legacy_field(details, "Credential ID"))
}

/// base64url (as WebAuthn writes ids) or standard base64, with or without padding.
pub fn decode(text: &str) -> Option<Vec<u8>> {
    let text = text.trim().trim_end_matches('=');
    URL_SAFE_NO_PAD
        .decode(text)
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(text))
        .ok()
        .filter(|bytes| !bytes.is_empty())
}

/// A field an older import kept the value in, under its English name or the name in the
/// language it was imported in.
fn legacy_field(details: &Details, english: &'static str) -> Option<String> {
    let translated = keycove_i18n::t(english);
    details
        .fields
        .iter()
        .find(|field: &&CustomField| field.name == english || field.name == translated)
        .map(|field| field.value.expose().trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// PKCS#8 or SEC1 DER in base64 (what imports bring), or PEM.
fn parse_key(text: &str) -> Option<SigningKey> {
    let text = text.trim();
    if text.starts_with("-----BEGIN") {
        use p256::pkcs8::DecodePrivateKey as _;
        if let Ok(key) = SigningKey::from_pkcs8_pem(text) {
            return Some(key);
        }
        return p256::SecretKey::from_sec1_pem(text).ok().map(SigningKey::from);
    }
    let der = zeroize::Zeroizing::new(decode_any(text)?);
    SigningKey::from_pkcs8_der(&der)
        .ok()
        .or_else(|| p256::SecretKey::from_sec1_der(&der).ok().map(SigningKey::from))
        .or_else(|| (der.len() == 32).then(|| SigningKey::from_slice(&der).ok()).flatten())
}

fn decode_any(text: &str) -> Option<Vec<u8>> {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    STANDARD
        .decode(&compact)
        .ok()
        .or_else(|| decode(&compact))
}

fn cbor_head(out: &mut Vec<u8>, major: u8, length: usize) {
    let major = major << 5;
    match length {
        0..=23 => out.push(major | length as u8),
        24..=0xff => out.extend_from_slice(&[major | 24, length as u8]),
        0x100..=0xffff => {
            out.push(major | 25);
            out.extend_from_slice(&(length as u16).to_be_bytes());
        }
        _ => {
            out.push(major | 26);
            out.extend_from_slice(&(length as u32).to_be_bytes());
        }
    }
}

fn cbor_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    cbor_head(out, 2, bytes.len());
    out.extend_from_slice(bytes);
}

fn cbor_text(out: &mut Vec<u8>, text: &str) {
    cbor_head(out, 3, text.len());
    out.extend_from_slice(text.as_bytes());
}

/// A passkey the vault can sign with, as the AutoFill lists show it.
pub struct Found {
    pub id: crate::ItemId,
    pub title: String,
    /// When it was last used (ms since the epoch; 0: never).
    pub used_at: i64,
    pub passkey: Passkey,
}

/// The passkeys a site can sign in with: for `rp_id` (`example.com`, or an address; `None`: every
/// passkey, for registering them with the system's AutoFill), limited to `allowed` credential
/// ids when the site named some (WebAuthn `allowCredentials`; empty: any). Never from the trash,
/// the archive or a locked protected section. Last used first, then by user name (any case).
pub fn find(vault: &crate::UnlockedVault, rp_id: Option<&str>, allowed: &[Vec<u8>]) -> Vec<Found> {
    let wanted = rp_id.map(str::trim).filter(|rp_id| !rp_id.is_empty());
    let mut found: Vec<Found> = vault
        .entries()
        .iter()
        .filter(|entry| !entry.locked && entry.overview.active() && entry.overview.kind == ItemKind::Passkey)
        .filter_map(|entry| {
            let details = vault.details(entry.id).ok()?;
            let passkey = Passkey::from_item(&entry.overview, &details)?;
            let fits = wanted.is_none_or(|wanted| matches(&passkey.rp_id, wanted))
                && (allowed.is_empty() || allowed.contains(&passkey.credential_id));
            fits.then(|| Found {
                id: entry.id,
                title: entry.overview.title.clone(),
                used_at: entry.overview.used_at.unwrap_or(0),
                passkey,
            })
        })
        .collect();
    found.sort_by(|a, b| {
        b.used_at
            .cmp(&a.used_at)
            .then_with(|| a.passkey.user_name.to_lowercase().cmp(&b.passkey.user_name.to_lowercase()))
    });
    found
}

/// The length of a client data hash: SHA-256.
pub const CLIENT_DATA_HASH_LEN: usize = 32;

/// A sign-in made: the passkey used (its item's use is recorded) and the signature.
pub struct SignIn {
    pub id: crate::ItemId,
    pub passkey: Passkey,
    pub assertion: Assertion,
}

/// Signs in to `rp_id` with the passkey picked by its item, its credential id, or both (then
/// both must name the same passkey: an item the system suggested for another credential is
/// refused). The passkey must belong to that site and the client data hash be a SHA-256.
/// Records the use ([`crate::UnlockedVault::record_use`]: "last changed" stays).
pub fn sign_in(
    vault: &mut crate::UnlockedVault,
    rp_id: &str,
    item: Option<crate::ItemId>,
    credential_id: Option<&[u8]>,
    client_data_hash: &[u8],
) -> Result<SignIn> {
    if client_data_hash.len() != CLIENT_DATA_HASH_LEN {
        return Err(Error::InvalidPasskey("client data hash"));
    }
    let credential_id = credential_id.filter(|id| !id.is_empty());
    if item.is_none() && credential_id.is_none() {
        return Err(Error::NotFound);
    }
    let chosen = find(vault, None, &[]).into_iter().find(|found| {
        item.is_none_or(|item| item == found.id) && credential_id.is_none_or(|id| id == found.passkey.credential_id.as_slice())
    });
    let Found { id, passkey, .. } = chosen.ok_or(Error::NotFound)?;
    if !matches(&passkey.rp_id, rp_id) {
        return Err(Error::InvalidPasskey("relying party"));
    }
    let assertion = passkey.assert(client_data_hash);
    // A sign-in that worked must not fail because the use couldn't be written down.
    let _ = vault.record_use(id);
    Ok(SignIn { id, passkey, assertion })
}

/// The longest user or display name kept, in bytes (cut at a character, not refused: WebAuthn
/// lets an authenticator shorten names).
pub const MAX_NAME_BYTES: usize = 256;

/// What a site asks for when it registers a new passkey (WebAuthn `navigator.credentials.create`).
pub struct NewPasskey<'a> {
    pub rp_id: &'a str,
    pub user_name: &'a str,
    pub display_name: &'a str,
    pub user_handle: &'a [u8],
    pub client_data_hash: &'a [u8],
    /// The COSE algorithms the site takes (`pubKeyCredParams`); empty when it did not say, which
    /// WebAuthn reads as ES256 and RS256.
    pub algorithms: &'a [i64],
    /// Credential ids the site already has for this account (`excludeCredentials`).
    pub excluded: &'a [Vec<u8>],
}

/// A new passkey, saved.
pub struct Registered {
    pub id: crate::ItemId,
    pub passkey: Passkey,
}

/// Why no passkey was made.
#[derive(Debug)]
pub enum RegisterError {
    /// The site takes none of the algorithms Keycove makes (ES256 only): WebAuthn `NotSupportedError`.
    Unsupported,
    /// The vault already has one of the site's excluded credentials: `InvalidStateError`.
    Excluded,
    /// The request is not usable (relying party, user handle, client data hash).
    Invalid(Error),
    /// Making or saving it failed.
    Failed(Error),
}

impl std::fmt::Display for RegisterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => f.write_str(keycove_i18n::t("This site asks for a kind of passkey Keycove can’t make.")),
            Self::Excluded => f.write_str(keycove_i18n::t("Keycove already has a passkey for this account.")),
            Self::Invalid(error) | Self::Failed(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for RegisterError {}

impl RegisterError {
    /// `unsupported`, `excluded`, `invalid` or `failed`.
    pub fn key(&self) -> &'static str {
        match self {
            Self::Unsupported => "unsupported",
            Self::Excluded => "excluded",
            Self::Invalid(_) => "invalid",
            Self::Failed(_) => "failed",
        }
    }
}

/// `name` trimmed and cut to [`MAX_NAME_BYTES`] at a character boundary.
fn tidy_name(name: &str) -> &str {
    let name = name.trim();
    if name.len() <= MAX_NAME_BYTES {
        return name;
    }
    let mut end = MAX_NAME_BYTES;
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name[..end].trim_end()
}

/// Makes the passkey a site asks for and saves it, titled with the site's name
/// (`github.com` → `GitHub`) like a login saved from AutoFill. Refuses a site that takes no ES256
/// key and an account the vault already has a passkey for (one of `excluded`, same site).
pub fn register(vault: &mut crate::UnlockedVault, new: &NewPasskey) -> std::result::Result<Registered, RegisterError> {
    if !new.algorithms.is_empty() && !new.algorithms.contains(&ES256) {
        return Err(RegisterError::Unsupported);
    }
    if new.client_data_hash.len() != CLIENT_DATA_HASH_LEN {
        return Err(RegisterError::Invalid(Error::InvalidPasskey("client data hash")));
    }
    let rp_id = normalize_rp_id(new.rp_id).ok_or(RegisterError::Invalid(Error::InvalidPasskey("relying party")))?;
    if !new.excluded.is_empty() && !find(vault, Some(&rp_id), new.excluded).is_empty() {
        return Err(RegisterError::Excluded);
    }
    let passkey = Passkey::generate(&rp_id, tidy_name(new.user_name), tidy_name(new.display_name), new.user_handle)
        .map_err(RegisterError::Invalid)?;
    let (mut overview, details) = passkey.to_item().map_err(RegisterError::Failed)?;
    let name = crate::model::site_name(&format!("https://{}", passkey.rp_id));
    if !name.trim().is_empty() {
        overview.title = name;
    }
    let id = vault.add(overview, &details).map_err(RegisterError::Failed)?;
    Ok(Registered { id, passkey })
}

/// Field kinds the passkey values are shown with, for kinds that list them.
pub const SHOWN_AS: &[(&str, FieldKind)] = &[
    (RP_ID, FieldKind::Text),
    (DISPLAY_NAME, FieldKind::Text),
    (CREDENTIAL_ID, FieldKind::Text),
    (USER_HANDLE, FieldKind::Hidden),
    (PRIVATE_KEY, FieldKind::MultilineHidden),
];

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::VerifyingKey;
    use p256::ecdsa::signature::Verifier;

    #[test]
    fn a_new_passkey_survives_the_vault_and_signs_what_the_site_checks() {
        let made = Passkey::generate("https://Example.com/login", "ada", "Ada L.", b"user-1").unwrap();
        assert_eq!(made.rp_id, "example.com");
        let (overview, details) = made.to_item().unwrap();
        let passkey = Passkey::from_item(&overview, &details).unwrap();
        assert_eq!(passkey.credential_id, made.credential_id);
        assert_eq!(passkey.user_handle, b"user-1");
        assert_eq!(passkey.user_name, "ada");

        let client_data_hash = Sha256::digest(b"{\"type\":\"webauthn.get\"}");
        let assertion = passkey.assert(&client_data_hash);
        assert_eq!(&assertion.authenticator_data[..32], Sha256::digest(b"example.com").as_slice());
        assert_eq!(assertion.authenticator_data[32], UP | UV | BE | BS);
        let mut signed = assertion.authenticator_data.clone();
        signed.extend_from_slice(&client_data_hash);
        let verifying: VerifyingKey = *made.key.verifying_key();
        let signature = Signature::from_der(&assertion.signature).unwrap();
        assert!(verifying.verify(&signed, &signature).is_ok());
    }

    #[test]
    fn the_attestation_object_carries_the_public_key_in_cbor() {
        let passkey = Passkey::generate("example.com", "ada", "", b"u").unwrap();
        let object = passkey.attestation_object();
        // {"fmt": "none", "attStmt": {}, "authData": …}
        assert_eq!(object[0], 0xa3);
        assert_eq!(&object[1..5], b"cfmt");
        let auth = passkey.registration_authenticator_data();
        assert!(object.ends_with(&auth));
        assert_eq!(auth[32], UP | UV | BE | BS | AT);
        let id_len = u16::from_be_bytes([auth[53], auth[54]]) as usize;
        assert_eq!(&auth[55..55 + id_len], passkey.credential_id.as_slice());
        let cose = &auth[55 + id_len..];
        assert_eq!(cose, passkey.cose_public_key().as_slice());
        assert_eq!(cose.len(), 77);
    }

    #[test]
    fn an_imported_passkey_with_its_data_in_fields_still_signs() {
        let made = Passkey::generate("example.com", "ada", "", b"handle").unwrap();
        let sec1 = p256::SecretKey::from(made.key.as_nonzero_scalar()).to_sec1_der().unwrap();
        let mut overview = Overview::new(ItemKind::Passkey, String::from("Example"));
        overview.urls = vec!["https://example.com".into()];
        let field = |name: &str, value: String| CustomField {
            name: name.into(),
            value: SecretString::from_string(value),
            kind: FieldKind::Text,
        };
        let details = Details {
            fields: vec![
                field("Relying party", "example.com".into()),
                field("Credential ID", URL_SAFE_NO_PAD.encode(&made.credential_id)),
                field("User handle", URL_SAFE_NO_PAD.encode(b"handle")),
                field("Private key", STANDARD.encode(sec1.as_slice())),
            ],
            ..Details::default()
        };
        let passkey = Passkey::from_item(&overview, &details).unwrap();
        assert_eq!(passkey.credential_id, made.credential_id);
        assert_eq!(passkey.cose_public_key(), made.cose_public_key());
    }

    #[test]
    fn relying_parties_are_compared_as_hosts() {
        assert_eq!(normalize_rp_id("https://Login.Example.com:443/x").as_deref(), Some("login.example.com"));
        assert!(matches("example.com", "EXAMPLE.com"));
        assert!(!matches("example.com", "evil.com"));
        assert_eq!(normalize_rp_id("not a host"), None);
    }

    fn vault(dir: &tempfile::TempDir) -> crate::UnlockedVault {
        let password = keycove_crypto::SecretBytes::from_slice(b"pw");
        crate::Vault::create_with(&dir.path().join("v"), &password, keycove_crypto::KdfParams::MINIMUM).unwrap().0
    }

    fn request<'a>(rp_id: &'a str, user: &'a str, algorithms: &'a [i64], excluded: &'a [Vec<u8>]) -> NewPasskey<'a> {
        NewPasskey {
            rp_id,
            user_name: user,
            display_name: user,
            user_handle: b"handle",
            client_data_hash: &[7; 32],
            algorithms,
            excluded,
        }
    }

    #[test]
    fn registering_checks_algorithms_exclusions_and_names() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = vault(&dir);
        assert!(matches!(register(&mut vault, &request("github.com", "ada", &[-257], &[])), Err(RegisterError::Unsupported)));
        let short = NewPasskey { client_data_hash: &[1; 31], ..request("github.com", "ada", &[], &[]) };
        assert!(matches!(register(&mut vault, &short), Err(RegisterError::Invalid(_))));
        let long = format!("  {}ş  ", "a".repeat(MAX_NAME_BYTES - 1));
        let made = register(&mut vault, &request("https://GitHub.com/x", &long, &[-257, ES256], &[])).unwrap();
        assert_eq!(made.passkey.user_name.len(), MAX_NAME_BYTES - 1, "cut before the split ş, trimmed");
        assert_eq!(vault.entry(made.id).unwrap().overview.title, "Github");
        let excluded = [made.passkey.credential_id.clone()];
        assert!(matches!(register(&mut vault, &request("github.com", "ada", &[], &excluded)), Err(RegisterError::Excluded)));
        // Another site's exclusion list doesn't match this credential.
        assert!(register(&mut vault, &request("gitlab.com", "ada", &[], &excluded)).is_ok());
    }

    #[test]
    fn finding_and_signing_in_follow_the_and_rule() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = vault(&dir);
        let ada = register(&mut vault, &request("example.com", "ada", &[], &[])).unwrap();
        let bob = register(&mut vault, &request("example.com", "Bob", &[], &[])).unwrap();
        let other = register(&mut vault, &request("other.com", "ada", &[], &[])).unwrap();
        // Never used: by user name.
        let names: Vec<String> = find(&vault, Some("https://example.com/"), &[]).into_iter().map(|f| f.passkey.user_name).collect();
        assert_eq!(names, ["ada", "Bob"]);
        assert_eq!(find(&vault, None, &[]).len(), 3);
        let only_bob = find(&vault, Some("example.com"), std::slice::from_ref(&bob.passkey.credential_id));
        assert_eq!(only_bob.len(), 1);
        assert_eq!(only_bob[0].id, bob.id);

        let hash = [9u8; 32];
        assert!(sign_in(&mut vault, "example.com", Some(ada.id), None, &hash[..31]).is_err(), "32-byte hash only");
        assert!(sign_in(&mut vault, "example.com", None, None, &hash).is_err());
        // Both given: they must be the same passkey.
        assert!(matches!(
            sign_in(&mut vault, "example.com", Some(ada.id), Some(&bob.passkey.credential_id), &hash),
            Err(Error::NotFound)
        ));
        assert!(matches!(sign_in(&mut vault, "example.com", Some(other.id), None, &hash), Err(Error::InvalidPasskey(_))));
        let updated = vault.entry(bob.id).unwrap().overview.updated_at;
        let signed = sign_in(&mut vault, "EXAMPLE.com", None, Some(&bob.passkey.credential_id), &hash).unwrap();
        assert_eq!(signed.id, bob.id);
        let entry = vault.entry(bob.id).unwrap();
        assert!(entry.overview.used_at.is_some());
        assert_eq!(entry.overview.updated_at, updated, "a sign-in is not a change");
        // Last used first.
        assert_eq!(find(&vault, Some("example.com"), &[])[0].id, bob.id);
        // Trashed passkeys are gone from the list and can't sign.
        vault.edit_overview(bob.id, |overview| overview.trashed = true).unwrap();
        assert_eq!(find(&vault, Some("example.com"), &[]).len(), 1);
        assert!(sign_in(&mut vault, "example.com", Some(bob.id), None, &hash).is_err());
    }
}
