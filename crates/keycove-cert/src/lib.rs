//! TLS certificates as people paste them: PEM blocks (`fullchain.pem`, `cert.pem`, a CA bundle)
//! and the private key that goes with them.
//!
//! Reading takes what Keycove shows and warns about: the names the certificate is for, who
//! issued it, when it runs out and its fingerprint. Checking a key tells whether it is the one
//! the certificate was made for, the mix-up that breaks a server's TLS.

use keycove_i18n::t;
use der::{Decode, DecodePem, Encode};
use der::asn1::{Ia5StringRef, PrintableStringRef, TeletexStringRef, Utf8StringRef};
use der::oid::ObjectIdentifier;
use sha2::{Digest, Sha256};
use spki::SubjectPublicKeyInfoOwned;
use x509_cert::Certificate;
use x509_cert::ext::pkix::SubjectAltName;
use x509_cert::ext::pkix::name::GeneralName;
use x509_cert::name::Name;

const COMMON_NAME: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.4.3");
const ORGANIZATION: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.4.10");
const SUBJECT_ALT_NAME: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.29.17");
const RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");
const EC: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.2.1");
const P256: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.3.1.7");
const P384: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.132.0.34");
const P521: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.132.0.35");
const ED25519: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.101.112");

/// Days before the end that count as running out.
pub const SOON_DAYS: i64 = 30;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CertError {
    NotACertificate,
    Damaged,
}

impl std::fmt::Display for CertError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotACertificate => f.write_str(t("Certificate not found. Paste PEM text starting with -----BEGIN CERTIFICATE-----.")),
            Self::Damaged => f.write_str(t("Couldn’t read the certificate. The text may be incomplete or damaged.")),
        }
    }
}

impl std::error::Error for CertError {}

/// What Keycove shows of a certificate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertInfo {
    /// The common name, or the whole subject when it has none.
    pub subject: String,
    /// The issuer's common name, or its organisation.
    pub issuer: String,
    /// The DNS names and addresses it is valid for.
    pub domains: Vec<String>,
    /// Unix seconds.
    pub not_before: i64,
    pub not_after: i64,
    /// SHA-256 of the certificate, `AB:CD:…`.
    pub fingerprint: String,
    pub serial: String,
    pub self_signed: bool,
    /// "RSA 2048", "ECDSA P-256", "Ed25519".
    pub key_type: String,
    /// The certificate's public key, to check a private key against.
    public_key: SubjectPublicKeyInfoOwned,
}

impl CertInfo {
    /// The names, the subject first when it is not among them.
    pub fn names(&self) -> Vec<String> {
        let mut names = self.domains.clone();
        if !self.subject.is_empty() && !names.contains(&self.subject) && !self.subject.contains('=') {
            names.insert(0, self.subject.clone());
        }
        names
    }
}

/// Where a certificate stands at `now` (Unix seconds).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Validity {
    NotYet,
    Valid { days_left: i64 },
    Soon { days_left: i64 },
    Expired { days_ago: i64 },
}

impl Validity {
    /// `valid`, `soon`, `expired` or `not_yet`.
    pub fn key(self) -> &'static str {
        match self {
            Validity::Valid { .. } => "valid",
            Validity::Soon { .. } => "soon",
            Validity::Expired { .. } => "expired",
            Validity::NotYet => "not_yet",
        }
    }

    /// Days left (valid, soon) or since it expired; 0 when not valid yet.
    pub fn days(self) -> i64 {
        match self {
            Validity::Valid { days_left } | Validity::Soon { days_left } => days_left,
            Validity::Expired { days_ago } => days_ago,
            Validity::NotYet => 0,
        }
    }

    /// What every app shows for it: "Valid · 40 days left", "Expires today", "Expired 3 days ago"…
    pub fn label(self) -> String {
        match self {
            Validity::Valid { days_left } => keycove_i18n::tr!("Valid · {days_left} {days_left|day|days} left", days_left),
            Validity::Soon { days_left: 0 } => t("Expires today").to_owned(),
            Validity::Soon { days_left } => keycove_i18n::tr!("Expires in {days_left} {days_left|day|days}", days_left),
            Validity::Expired { days_ago: 0 } => t("Expired today").to_owned(),
            Validity::Expired { days_ago } => keycove_i18n::tr!("Expired {days_ago} {days_ago|day|days} ago", days_ago),
            Validity::NotYet => t("Not valid yet").to_owned(),
        }
    }
}

pub fn validity(not_before: i64, not_after: i64, now: i64) -> Validity {
    const DAY: i64 = 86_400;
    if now < not_before {
        Validity::NotYet
    } else if now >= not_after {
        Validity::Expired { days_ago: (now - not_after) / DAY }
    } else {
        let days_left = (not_after - now) / DAY;
        if days_left < SOON_DAYS { Validity::Soon { days_left } } else { Validity::Valid { days_left } }
    }
}

/// The PEM certificate blocks in a text, in order, each from its BEGIN line to its END line.
/// Anything around them (openssl's `subject=` lines, comments) is left out.
pub fn blocks(text: &str) -> Vec<&str> {
    const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
    const END: &str = "-----END CERTIFICATE-----";
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(BEGIN) {
        let Some(length) = rest[start..].find(END) else {
            break;
        };
        let end = start + length + END.len();
        out.push(&rest[start..end]);
        rest = &rest[end..];
    }
    out
}

/// Reads every certificate in a PEM text; the first is normally the server's own.
pub fn read(text: &str) -> Result<Vec<CertInfo>, CertError> {
    let text = text.replace('\r', "");
    let blocks = blocks(&text);
    if blocks.is_empty() {
        return Err(CertError::NotACertificate);
    }
    blocks
        .into_iter()
        .map(|block| Certificate::from_pem(block.trim()).map_err(|_| CertError::Damaged).and_then(|cert| info(&cert)))
        .collect()
}

fn info(cert: &Certificate) -> Result<CertInfo, CertError> {
    let tbs = &cert.tbs_certificate;
    let der = cert.to_der().map_err(|_| CertError::Damaged)?;
    let fingerprint = hex(&Sha256::digest(&der), ":");
    let subject = attribute(&tbs.subject, COMMON_NAME).unwrap_or_else(|| tbs.subject.to_string());
    let issuer = attribute(&tbs.issuer, COMMON_NAME)
        .or_else(|| attribute(&tbs.issuer, ORGANIZATION))
        .unwrap_or_else(|| tbs.issuer.to_string());
    let mut domains = Vec::new();
    for extension in tbs.extensions.iter().flatten() {
        if extension.extn_id != SUBJECT_ALT_NAME {
            continue;
        }
        let Ok(names) = SubjectAltName::from_der(extension.extn_value.as_bytes()) else {
            continue;
        };
        for name in names.0 {
            match name {
                GeneralName::DnsName(name) => domains.push(name.to_string()),
                GeneralName::IpAddress(address) => domains.extend(ip(address.as_bytes())),
                _ => {}
            }
        }
    }
    Ok(CertInfo {
        subject,
        issuer,
        domains,
        not_before: tbs.validity.not_before.to_unix_duration().as_secs() as i64,
        not_after: tbs.validity.not_after.to_unix_duration().as_secs() as i64,
        fingerprint,
        serial: hex(tbs.serial_number.as_bytes(), ":"),
        self_signed: tbs.subject == tbs.issuer,
        key_type: key_type(&tbs.subject_public_key_info),
        public_key: tbs.subject_public_key_info.clone(),
    })
}

fn attribute(name: &Name, oid: ObjectIdentifier) -> Option<String> {
    name.0.iter().flat_map(|rdn| rdn.0.iter()).find(|value| value.oid == oid).and_then(|value| {
        let any = &value.value;
        any.decode_as::<Utf8StringRef<'_>>()
            .map(|text| text.as_str().to_owned())
            .or_else(|_| any.decode_as::<PrintableStringRef<'_>>().map(|text| text.as_str().to_owned()))
            .or_else(|_| any.decode_as::<Ia5StringRef<'_>>().map(|text| text.as_str().to_owned()))
            .or_else(|_| any.decode_as::<TeletexStringRef<'_>>().map(|text| text.as_str().to_owned()))
            .ok()
    })
}

fn ip(bytes: &[u8]) -> Option<String> {
    match bytes.len() {
        4 => Some(std::net::Ipv4Addr::from(<[u8; 4]>::try_from(bytes).ok()?).to_string()),
        16 => Some(std::net::Ipv6Addr::from(<[u8; 16]>::try_from(bytes).ok()?).to_string()),
        _ => None,
    }
}

fn hex(bytes: &[u8], separator: &str) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(separator)
}

fn key_type(spki: &SubjectPublicKeyInfoOwned) -> String {
    let oid = spki.algorithm.oid;
    if oid == RSA {
        let bits = spki
            .to_der()
            .ok()
            .and_then(|der| <rsa::RsaPublicKey as rsa::pkcs8::DecodePublicKey>::from_public_key_der(&der).ok())
            .map(|key| rsa::traits::PublicKeyParts::size(&key) * 8);
        match bits {
            Some(bits) => format!("RSA {bits}"),
            None => "RSA".into(),
        }
    } else if oid == EC {
        let curve = spki.algorithm.parameters.as_ref().and_then(|parameters| parameters.decode_as::<ObjectIdentifier>().ok());
        match curve {
            Some(curve) if curve == P256 => "ECDSA P-256".into(),
            Some(curve) if curve == P384 => "ECDSA P-384".into(),
            Some(curve) if curve == P521 => "ECDSA P-521".into(),
            _ => "ECDSA".into(),
        }
    } else if oid == ED25519 {
        "Ed25519".into()
    } else {
        oid.to_string()
    }
}

/// A certificate as Keycove saves it: the server's own in its field, any others in the chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    /// The first certificate block only.
    pub leaf: String,
    /// Every other certificate pasted, once each, joined by new lines.
    pub chain: String,
    /// When the server's certificate runs out, Unix seconds.
    pub not_after: i64,
    /// What a list shows under the title: the names it covers, or its issuer.
    pub subtitle: String,
    /// A title to fall back on: its first name, or its subject.
    pub title: String,
}

/// Reads the pasted certificate and checks the key against it, as an item is saved. A
/// `fullchain.pem` pasted whole is split: the first certificate stays, the rest go to the chain.
/// The error is in words for the person.
pub fn prepare(text: &str, chain: &str, key: &str, password: &str) -> Result<Prepared, String> {
    if text.is_empty() {
        return Err(t("Paste the certificate.").into());
    }
    let certs = read(text).map_err(|error| error.to_string())?;
    if !chain.is_empty() {
        read(chain).map_err(|_| t("Couldn’t read the intermediate certificates. Paste only PEM certificates.").to_owned())?;
    }
    let leaf = &certs[0];
    if !key.is_empty() {
        match check_key(leaf, key, password) {
            KeyCheck::Matches | KeyCheck::Unreadable => {}
            KeyCheck::Mismatch => return Err(t("This private key belongs to a different certificate.").into()),
            KeyCheck::NeedsPassword => return Err(t("This private key is encrypted. Enter its password too.").into()),
            KeyCheck::WrongPassword => return Err(t("Incorrect private key password.").into()),
        }
    }
    let text = text.replace('\r', "");
    let found = blocks(&text);
    let mut chain_blocks: Vec<String> = found[1..].iter().map(|block| (*block).to_owned()).collect();
    let chain = chain.replace('\r', "");
    for block in blocks(&chain) {
        if !chain_blocks.iter().any(|known| known == block) {
            chain_blocks.push(block.to_owned());
        }
    }
    let names = leaf.names();
    let subtitle = match names.len() {
        0 => leaf.issuer.clone(),
        1 | 2 => names.join(", "),
        count => format!("{}, {} +{}", names[0], names[1], count - 2),
    };
    let title = names.first().cloned().unwrap_or_else(|| leaf.subject.clone());
    Ok(Prepared {
        leaf: found[0].to_owned(),
        chain: chain_blocks.join("\n"),
        not_after: leaf.not_after,
        subtitle,
        title,
    })
}

/// The certificate and its chain together, as servers take them (`fullchain.pem`).
pub fn fullchain(certificate: &str, chain: &str) -> String {
    let (cert, chain) = (certificate.trim(), chain.trim());
    if chain.is_empty() { format!("{cert}\n") } else { format!("{cert}\n{chain}\n") }
}

/// The largest key or certificate file Keycove takes.
pub const MAX_FILE: u64 = 1024 * 1024;

/// The text of a key, certificate or JSON key file loaded into a field. A binary (DER)
/// certificate is turned into PEM when `certificate` is set. `extension` is the file's, any case.
pub fn file_text(bytes: &[u8], extension: &str, certificate: bool) -> Result<String, String> {
    if bytes.len() as u64 > MAX_FILE {
        return Err(t("This file is too large for a key or certificate.").into());
    }
    if matches!(extension.to_lowercase().as_str(), "pfx" | "p12") {
        return Err(t("PFX/P12 files aren’t supported yet. Convert the file to PEM with openssl pkcs12 and load it again.").into());
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok(text.trim_start_matches('\u{feff}').trim().to_owned()),
        Err(_) if certificate => {
            let not_certificate = || t("This file doesn’t look like a certificate.").to_owned();
            let pem = der::pem::encode_string("CERTIFICATE", der::pem::LineEnding::LF, bytes).map_err(|_| not_certificate())?;
            let pem = pem.trim().to_owned();
            read(&pem).map_err(|_| not_certificate())?;
            Ok(pem)
        }
        Err(_) => Err(t("This isn’t a text file. Choose a PEM or JSON file.").into()),
    }
}

/// How a private key stands against a certificate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyCheck {
    Matches,
    /// A readable key, but another certificate's.
    Mismatch,
    /// Encrypted, and no password was given.
    NeedsPassword,
    WrongPassword,
    /// No private key in the text, or one of a kind Keycove does not read.
    Unreadable,
}

impl KeyCheck {
    /// `matches`, `mismatch`, `needs_password` (also a wrong password: the person sees one state)
    /// or `unreadable`.
    pub fn key(self) -> &'static str {
        match self {
            KeyCheck::Matches => "matches",
            KeyCheck::Mismatch => "mismatch",
            KeyCheck::NeedsPassword | KeyCheck::WrongPassword => "needs_password",
            KeyCheck::Unreadable => "unreadable",
        }
    }

    /// What every app shows for it.
    pub fn label(self) -> &'static str {
        match self {
            KeyCheck::Matches => t("Key matches"),
            KeyCheck::Mismatch => t("Key doesn’t match this certificate"),
            KeyCheck::NeedsPassword | KeyCheck::WrongPassword => t("Encrypted key · Password missing"),
            KeyCheck::Unreadable => t("Couldn’t read key type"),
        }
    }
}

/// Whether `key_pem` is the private key of `cert`. `password` opens an encrypted PKCS#8 key.
pub fn check_key(cert: &CertInfo, key_pem: &str, password: &str) -> KeyCheck {
    match public_key_of(key_pem, password) {
        Ok(public_key) => {
            let same = public_key.algorithm.oid == cert.public_key.algorithm.oid
                && public_key.subject_public_key == cert.public_key.subject_public_key;
            if same { KeyCheck::Matches } else { KeyCheck::Mismatch }
        }
        Err(check) => check,
    }
}

/// The first private key block in a text: its label and its DER bytes.
fn private_block(text: &str) -> Option<(String, zeroize::Zeroizing<Vec<u8>>)> {
    let start = text.find("-----BEGIN ")?;
    let label_end = start + text[start..].find("-----\n")?;
    let label = text[start + "-----BEGIN ".len()..label_end].to_owned();
    if !label.ends_with("PRIVATE KEY") {
        return private_block(&text[label_end..]);
    }
    let end_marker = format!("-----END {label}-----");
    let end = start + text[start..].find(&end_marker)? + end_marker.len();
    let block = &text[start..end];
    if block.contains("Proc-Type: 4,ENCRYPTED") {
        // The old OpenSSL encryption: report it as needing a password Keycove cannot use.
        return Some((format!("LEGACY {label}"), zeroize::Zeroizing::new(Vec::new())));
    }
    let (_, der) = der::pem::decode_vec(block.as_bytes()).ok()?;
    Some((label, zeroize::Zeroizing::new(der)))
}

fn public_key_of(key_pem: &str, password: &str) -> Result<SubjectPublicKeyInfoOwned, KeyCheck> {
    use pkcs8::EncodePublicKey;
    let key_pem = zeroize::Zeroizing::new(key_pem.replace('\r', ""));
    let (label, der) = private_block(&key_pem).ok_or(KeyCheck::Unreadable)?;
    let public_der = match label.as_str() {
        "ENCRYPTED PRIVATE KEY" => {
            if password.is_empty() {
                return Err(KeyCheck::NeedsPassword);
            }
            let encrypted = pkcs8::EncryptedPrivateKeyInfo::try_from(der.as_slice()).map_err(|_| KeyCheck::Unreadable)?;
            let document = encrypted.decrypt(password).map_err(|_| KeyCheck::WrongPassword)?;
            return public_key_of_pkcs8(document.as_bytes());
        }
        "PRIVATE KEY" => return public_key_of_pkcs8(&der),
        "RSA PRIVATE KEY" => {
            let key = <rsa::RsaPrivateKey as rsa::pkcs1::DecodeRsaPrivateKey>::from_pkcs1_der(&der)
                .map_err(|_| KeyCheck::Unreadable)?;
            key.to_public_key().to_public_key_der()
        }
        "EC PRIVATE KEY" => {
            if let Ok(key) = p256::SecretKey::from_sec1_der(&der) {
                key.public_key().to_public_key_der()
            } else if let Ok(key) = p384::SecretKey::from_sec1_der(&der) {
                key.public_key().to_public_key_der()
            } else {
                return Err(KeyCheck::Unreadable);
            }
        }
        label if label.starts_with("LEGACY ") => return Err(KeyCheck::Unreadable),
        _ => return Err(KeyCheck::Unreadable),
    }
    .map_err(|_| KeyCheck::Unreadable)?;
    SubjectPublicKeyInfoOwned::from_der(public_der.as_bytes()).map_err(|_| KeyCheck::Unreadable)
}

fn public_key_of_pkcs8(der: &[u8]) -> Result<SubjectPublicKeyInfoOwned, KeyCheck> {
    use pkcs8::{DecodePrivateKey, EncodePublicKey};
    let info = pkcs8::PrivateKeyInfo::try_from(der).map_err(|_| KeyCheck::Unreadable)?;
    let oid = info.algorithm.oid;
    let public_der = if oid == RSA {
        rsa::RsaPrivateKey::from_pkcs8_der(der).map_err(|_| KeyCheck::Unreadable)?.to_public_key().to_public_key_der()
    } else if oid == EC {
        if let Ok(key) = p256::SecretKey::from_pkcs8_der(der) {
            key.public_key().to_public_key_der()
        } else if let Ok(key) = p384::SecretKey::from_pkcs8_der(der) {
            key.public_key().to_public_key_der()
        } else {
            return Err(KeyCheck::Unreadable);
        }
    } else if oid == ED25519 {
        ed25519_dalek::SigningKey::from_pkcs8_der(der).map_err(|_| KeyCheck::Unreadable)?.verifying_key().to_public_key_der()
    } else {
        return Err(KeyCheck::Unreadable);
    }
    .map_err(|_| KeyCheck::Unreadable)?;
    SubjectPublicKeyInfoOwned::from_der(public_der.as_bytes()).map_err(|_| KeyCheck::Unreadable)
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
