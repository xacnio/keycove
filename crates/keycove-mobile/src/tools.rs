//! What Keycove makes of values without touching the vault: a card number's bank and colours,
//! a Wi-Fi network's join code, a certificate's names and dates, an SSH key's fingerprint, a
//! recovery phrase's checksum, the password generator.

use crate::{KeycoveError, Result};
use keycove_core::cards::{self, Expiry, Info, Network};
use keycove_core::generator::{self, PasswordRules};
use keycove_core::kinds::{self, SeedCheck};
use keycove_core::{Details, SecretString, strength, tint};
use keycove_i18n::{t, tr};

// ---- Cards ----

#[derive(Debug, Clone, uniffi::Record)]
pub struct CardColors {
    /// `0xRRGGBB`: the bank's colour (or one from the title).
    pub base: u32,
    /// The card picture's diagonal gradient, top left to bottom right, `0xRRGGBB`.
    pub top: u32,
    pub bottom: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CardInfo {
    /// `Visa`, `Mastercard`, `American Express`, `Troy`, `Discover`, `Diners Club`, `JCB`,
    /// `UnionPay`, `Maestro`, `Mir`, `RuPay`, `Elo`.
    pub network: Option<String>,
    /// The issuing bank, short: "Garanti BBVA".
    pub issuer: Option<String>,
    /// The programme or tier: "Bonus", "Platinum".
    pub product: Option<String>,
    /// `credit`, `debit`, `prepaid`, `charge`.
    pub kind: Option<String>,
    pub kind_label: Option<String>,
    pub business: bool,
    pub virtual_card: bool,
    /// "Maximum · Credit card · Business", for the card picture.
    pub product_line: String,
    /// A title from the number: "İş Bankası Maximum".
    pub suggested_title: Option<String>,
    /// The number in its printed groups.
    pub formatted: String,
    /// `•••• •••• •••• 4242`.
    pub masked: String,
    /// As many digits as the network's numbers have.
    pub complete: bool,
    pub luhn_valid: bool,
    /// Shown under a complete number that fails the check.
    pub warning: Option<String>,
    pub colors: CardColors,
}

/// Where a card's expiry stands: `valid`, `soon` (this month or next), `expired`.
pub(crate) fn expiry_key(expiry: Expiry) -> &'static str {
    match expiry {
        Expiry::Valid => "valid",
        Expiry::Soon => "soon",
        Expiry::Expired => "expired",
    }
}

pub(crate) fn colors(issuer: Option<&str>, title: &str) -> CardColors {
    let colors = tint::card_colors(issuer, title);
    CardColors {
        base: colors.base,
        top: colors.top,
        bottom: colors.bottom,
    }
}

fn printed_number(digits: &str, reveal: bool) -> String {
    if digits.is_empty() {
        return "•••• •••• •••• ••••".into();
    }
    let formatted = cards::format(digits);
    if reveal || digits.len() <= 4 {
        return formatted;
    }
    let keep = digits.len() - 4;
    let mut seen = 0;
    formatted
        .chars()
        .map(|c| {
            if c.is_ascii_digit() {
                seen += 1;
                if seen <= keep { '•' } else { c }
            } else {
                c
            }
        })
        .collect()
}

pub(crate) fn card_info_of(number: &str, info: &Info, title: &str) -> CardInfo {
    let digits = cards::digits(number);
    let full = match cards::network_of(&digits) {
        Some(Network::Amex) => 15,
        Some(Network::Diners) => 14,
        _ => 16,
    };
    let complete = digits.len() >= full;
    let luhn_valid = cards::luhn_valid(&digits);
    let mut parts: Vec<&str> = Vec::new();
    if let Some(product) = info.product {
        parts.push(product);
    }
    if let Some(kind) = info.kind {
        parts.push(kind.label());
    }
    if info.business {
        parts.push(t("Business"));
    }
    if info.virtual_only {
        parts.push(t("Virtual"));
    }
    CardInfo {
        network: info.network.map(|network| network.name().to_owned()),
        issuer: info.issuer.map(str::to_owned),
        product: info.product.map(str::to_owned),
        kind: info.kind.map(|kind| kind.key().to_owned()),
        kind_label: info.kind.map(|kind| kind.label().to_owned()),
        business: info.business,
        virtual_card: info.virtual_only,
        product_line: parts.join(" · "),
        suggested_title: cards::suggested_title(number),
        formatted: cards::format(&digits),
        masked: printed_number(&digits, false),
        complete,
        luhn_valid,
        warning: (complete && !luhn_valid).then(|| t("This card number looks invalid. A digit may be missing or incorrect.").to_owned()),
        colors: colors(info.issuer, title),
    }
}

/// What a card number says (network, bank, kind, colours), as the editor and the card picture
/// show it. Works offline from the first digits; the bank needs six.
#[uniffi::export]
pub fn card_info(number: String, title: String) -> CardInfo {
    card_info_of(&number, &cards::lookup(&number), &title)
}

/// The colours of a card picture for a bank (or, unknown, for its title).
#[uniffi::export]
pub fn card_colors(issuer: Option<String>, title: String) -> CardColors {
    colors(issuer.as_deref(), &title)
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CardKindOption {
    /// `credit`, `debit`, `prepaid`.
    pub key: String,
    pub label: String,
}

/// The kinds the editor's "Card type" buttons offer.
#[uniffi::export]
pub fn card_kinds() -> Vec<CardKindOption> {
    cards::Kind::CHOICES
        .into_iter()
        .map(|kind| CardKindOption {
            key: kind.key().to_owned(),
            label: kind.label().to_owned(),
        })
        .collect()
}

/// Whether a card field may hold this text while it is typed (the desktop refuses the rest):
/// `card_number`, `card_expiry`, `card_cvv` (4 digits), `card_pin` (8 digits), `card_holder`.
#[uniffi::export]
pub fn card_input_ok(field: String, text: String) -> bool {
    match field.as_str() {
        "card_number" => cards::number_input_ok(&text),
        "card_expiry" => cards::expiry_input_ok(&text),
        "card_cvv" => cards::code_input_ok(&text, 4),
        "card_pin" => cards::code_input_ok(&text, 8),
        "card_holder" => cards::holder_input_ok(&text),
        _ => true,
    }
}

/// The expiry tidied while typing: "8" → "08/", "0829" → "08/29". `growing`: the text just got
/// longer (deleting the slash is left alone). `None`: leave it as it is.
#[uniffi::export]
pub fn tidy_card_expiry(text: String, growing: bool) -> Option<String> {
    cards::tidy_expiry(&text, growing)
}

// ---- Wi-Fi ----

/// The text a phone camera reads to join a network (`WIFI:T:WPA;S:…;P:…;;`). `security` is
/// `wpa`, `wep` or `open`.
#[uniffi::export]
pub fn wifi_qr_text(ssid: String, password: String, security: String, hidden: bool) -> String {
    kinds::wifi_qr_text(&ssid, &password, &security, hidden)
}

pub(crate) fn wifi_qr_of(details: &Details) -> Option<String> {
    let ssid = details.value("ssid");
    if ssid.is_empty() {
        return None;
    }
    let password = details.password.as_ref().map(SecretString::expose).unwrap_or_default();
    Some(kinds::wifi_qr_text(ssid, password, details.value("security"), details.value("hidden") == "yes"))
}

// ---- Servers ----

pub(crate) fn connection_of(details: &Details) -> kinds::Connection<'_> {
    kinds::Connection {
        protocol: details.value("protocol"),
        host: details.value("host"),
        port: details.value("port").parse().ok(),
        username: details.username.as_ref().map(SecretString::expose).unwrap_or_default(),
        database: details.value("database"),
    }
}

/// The command (or address) that opens a server, for the person to paste: `ssh -p 2222 root@host`.
#[uniffi::export]
pub fn connection_command(protocol: String, host: String, port: Option<u16>, username: String, database: String) -> Option<String> {
    kinds::Connection {
        protocol: &protocol,
        host: host.trim(),
        port,
        username: username.trim(),
        database: database.trim(),
    }
    .command()
}

// ---- Certificates ----

#[derive(Debug, Clone, uniffi::Record)]
pub struct CertificateInfo {
    /// Set when the certificate could not be read; nothing else is then.
    pub error: Option<String>,
    pub subject: String,
    pub issuer: String,
    /// The names it is for, each copied by itself.
    pub names: Vec<String>,
    /// Unix seconds.
    pub not_before: i64,
    pub not_after: i64,
    /// `AB:CD:…`.
    pub fingerprint: String,
    pub serial: String,
    pub self_signed: bool,
    /// "RSA 2048", "ECDSA P-256", "Ed25519".
    pub key_type: String,
    /// `valid`, `soon` (under 30 days), `expired`, `not_yet`.
    pub validity: String,
    /// Days left (valid, soon) or since it ran out (expired).
    pub days: i64,
    /// "Valid · 80 days left", "Expires in 3 days"…
    pub validity_label: String,
    /// The private key against it: `matches`, `mismatch`, `needs_password`, `unreadable`;
    /// `None` without a key.
    pub key_check: Option<String>,
    pub key_check_label: Option<String>,
    /// The subjects of the intermediate certificates, in order.
    pub chain: Vec<String>,
}

fn empty_certificate(error: String) -> CertificateInfo {
    CertificateInfo {
        error: Some(error),
        subject: String::new(),
        issuer: String::new(),
        names: Vec::new(),
        not_before: 0,
        not_after: 0,
        fingerprint: String::new(),
        serial: String::new(),
        self_signed: false,
        key_type: String::new(),
        validity: String::new(),
        days: 0,
        validity_label: String::new(),
        key_check: None,
        key_check_label: None,
        chain: Vec::new(),
    }
}

fn describe_certificate(pem: &str, chain: &str, key: &str, password: &str) -> CertificateInfo {
    let cert = match keycove_cert::read(pem) {
        Ok(certs) => certs.into_iter().next(),
        Err(error) => return empty_certificate(error.to_string()),
    };
    let Some(cert) = cert else {
        return empty_certificate(keycove_cert::CertError::NotACertificate.to_string());
    };
    let now = keycove_core::now_ms() / 1000;
    let (validity, days, validity_label) = match keycove_cert::validity(cert.not_before, cert.not_after, now) {
        keycove_cert::Validity::Valid { days_left } => ("valid", days_left, tr!("Valid · {days_left} {days_left|day|days} left", days_left)),
        keycove_cert::Validity::Soon { days_left: 0 } => ("soon", 0, t("Expires today").to_owned()),
        keycove_cert::Validity::Soon { days_left } => ("soon", days_left, tr!("Expires in {days_left} {days_left|day|days}", days_left)),
        keycove_cert::Validity::Expired { days_ago: 0 } => ("expired", 0, t("Expired today").to_owned()),
        keycove_cert::Validity::Expired { days_ago } => ("expired", days_ago, tr!("Expired {days_ago} {days_ago|day|days} ago", days_ago)),
        keycove_cert::Validity::NotYet => ("not_yet", 0, t("Not valid yet").to_owned()),
    };
    let key_check = (!key.trim().is_empty()).then(|| match keycove_cert::check_key(&cert, key, password) {
        keycove_cert::KeyCheck::Matches => ("matches", t("Key matches")),
        keycove_cert::KeyCheck::Mismatch => ("mismatch", t("Key doesn’t match this certificate")),
        keycove_cert::KeyCheck::NeedsPassword | keycove_cert::KeyCheck::WrongPassword => ("needs_password", t("Encrypted key · Password missing")),
        keycove_cert::KeyCheck::Unreadable => ("unreadable", t("Couldn’t read key type")),
    });
    CertificateInfo {
        error: None,
        names: cert.names(),
        subject: cert.subject,
        issuer: cert.issuer,
        not_before: cert.not_before,
        not_after: cert.not_after,
        fingerprint: cert.fingerprint,
        serial: cert.serial,
        self_signed: cert.self_signed,
        key_type: cert.key_type,
        validity: validity.to_owned(),
        days,
        validity_label,
        key_check: key_check.map(|(key, _)| key.to_owned()),
        key_check_label: key_check.map(|(_, label)| label.to_owned()),
        chain: keycove_cert::read(chain).map(|certs| certs.into_iter().map(|cert| cert.subject).collect()).unwrap_or_default(),
    }
}

pub(crate) fn stored_certificate(details: &Details) -> Option<CertificateInfo> {
    let pem = details.value("certificate");
    if pem.is_empty() {
        return None;
    }
    let password = details.password.as_ref().map(SecretString::expose).unwrap_or_default();
    Some(describe_certificate(pem, details.value("chain"), details.value("private_key"), password))
}

/// What a pasted certificate is (names, dates, issuer) and whether the key fits it, before
/// saving. `chain` may be empty.
#[uniffi::export]
pub fn certificate_info(certificate: String, chain: String, private_key: String, password: String) -> CertificateInfo {
    describe_certificate(&certificate, &chain, &private_key, &password)
}

/// The text to put in a field from a file the person picked: a PEM or JSON file as it is, a
/// binary (DER) certificate as PEM when `certificate` (the certificate and chain fields).
/// `extension` is the file's (`pem`, `crt`, `der`, `json`…). At most 1 MB.
#[uniffi::export]
pub fn key_file_text(bytes: Vec<u8>, extension: String, certificate: bool) -> Result<String> {
    let bytes = zeroize::Zeroizing::new(bytes);
    keycove_cert::file_text(&bytes, &extension, certificate).map_err(KeycoveError::Failed)
}

/// A date of Unix seconds in the language's own order (UTC).
pub(crate) fn date(seconds: i64) -> String {
    // Howard Hinnant's civil-from-days.
    let z = (seconds * 1000).div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = format!("{:02}", doy - (153 * mp + 2) / 5 + 1);
    let month_number = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = format!("{:04}", yoe + era * 400 + i64::from(month_number <= 2));
    let month = format!("{month_number:02}");
    tr!("{year}-{month}-{day}", day, month, year)
}

// ---- SSH keys ----

#[derive(Debug, Clone, uniffi::Record)]
pub struct SshKeyInfo {
    /// "ED25519", "RSA 4096", "ECDSA P256", "MLDSA44-ED25519"…; empty when unreadable.
    pub key_type: String,
    /// `SHA256:…`.
    pub fingerprint: String,
    /// The `authorized_keys` line.
    pub public_key: String,
    pub comment: String,
    pub encrypted: bool,
    /// Keycove can't read this kind of key: it is kept but the agent can't use it.
    pub unreadable: bool,
}

pub(crate) fn ssh_of(details: &Details) -> Option<SshKeyInfo> {
    let fingerprint = details.value("fingerprint");
    if fingerprint.is_empty() && details.value("private_key").is_empty() {
        return None;
    }
    Some(SshKeyInfo {
        key_type: details.value("key_type").to_owned(),
        fingerprint: fingerprint.to_owned(),
        public_key: details.value("public_key").to_owned(),
        comment: String::new(),
        encrypted: !details.password.as_ref().is_none_or(SecretString::is_empty),
        unreadable: fingerprint.is_empty(),
    })
}

fn key_info(info: keycove_ssh::KeyInfo) -> SshKeyInfo {
    SshKeyInfo {
        key_type: info.kind,
        fingerprint: info.fingerprint,
        public_key: info.public_key,
        comment: info.comment,
        encrypted: info.encrypted,
        unreadable: false,
    }
}

/// What a private key is (type, fingerprint, public key), with its passphrase when it has one.
/// The error is in words for the person (a PuTTY key, a wrong passphrase…).
#[uniffi::export]
pub fn inspect_ssh_key(private_key: String, passphrase: String) -> Result<SshKeyInfo> {
    let private_key = zeroize::Zeroizing::new(private_key);
    let passphrase = zeroize::Zeroizing::new(passphrase);
    keycove_ssh::inspect(private_key.trim(), Some(&passphrase))
        .map(key_info)
        .map_err(|error| KeycoveError::Failed(error.to_string()))
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct NewSshKey {
    /// OpenSSH format, encrypted with the passphrase when one was given.
    pub private_key: String,
    pub info: SshKeyInfo,
}

/// Makes an SSH key as the desktop's "Generate" buttons do. `kind`: `ed25519` or
/// `post_quantum` (ML-DSA-44 with Ed25519, OpenSSH 10.6+). `comment`: the item's title
/// (`keycove` when empty).
#[uniffi::export]
pub fn generate_ssh_key(kind: String, comment: String, passphrase: String) -> Result<NewSshKey> {
    let kind = match kind.as_str() {
        "post_quantum" => keycove_ssh::NewKey::PostQuantum,
        _ => keycove_ssh::NewKey::Ed25519,
    };
    let comment = if comment.trim().is_empty() { "keycove".to_owned() } else { comment.trim().to_owned() };
    let passphrase = zeroize::Zeroizing::new(passphrase);
    let (private_key, info) =
        keycove_ssh::generate(kind, &comment, Some(&passphrase)).map_err(|error| KeycoveError::Failed(error.to_string()))?;
    Ok(NewSshKey {
        private_key: private_key.to_string(),
        info: key_info(info),
    })
}

// ---- Wallets and JSON keys ----

#[derive(Debug, Clone, uniffi::Record)]
pub struct SeedCheckInfo {
    /// `valid`, `not_english` (not checked), `word_count`, `unknown_word`, `checksum`.
    pub state: String,
    pub words: Vec<String>,
    /// The first word not on the list, from 0.
    pub unknown_word: Option<u32>,
    /// What to say under the words; `None` for a phrase in another language.
    pub message: Option<String>,
}

pub(crate) fn seed_check(text: &str) -> SeedCheckInfo {
    let words: Vec<&str> = text.split_whitespace().collect();
    let (state, unknown_word, message) = match kinds::check_seed(&words) {
        SeedCheck::Valid => ("valid", None, Some(t("Valid BIP39 recovery phrase").to_owned())),
        SeedCheck::NotEnglish => ("not_english", None, None),
        SeedCheck::WordCount(count) => (
            "word_count",
            None,
            Some(tr!("{count} {count|word|words}: BIP39 phrases must have 12, 15, 18, 21, or 24 words", count)),
        ),
        SeedCheck::UnknownWord(index) => (
            "unknown_word",
            Some(index as u32),
            Some(tr!("Word {index} isn’t in the BIP39 list. Check the spelling", index = index + 1)),
        ),
        SeedCheck::Checksum => (
            "checksum",
            None,
            Some(t("All words are on the list, but the checksum doesn’t match. Check the words and their order").to_owned()),
        ),
    };
    SeedCheckInfo {
        state: state.to_owned(),
        words: words.iter().map(|word| (*word).to_owned()).collect(),
        unknown_word,
        message,
    }
}

/// Whether a wallet's recovery phrase is a valid BIP39 phrase, with the words for the grid.
#[uniffi::export]
pub fn check_recovery_phrase(phrase: String) -> SeedCheckInfo {
    seed_check(&zeroize::Zeroizing::new(phrase))
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct JsonKeyInfo {
    /// "Google service account".
    pub kind: String,
    pub account: String,
    pub project: String,
    pub key_id: String,
    /// What a tool would call the file: `project-0123abcd.json`.
    pub file_name: String,
}

pub(crate) fn json_key_of(text: &str) -> Option<JsonKeyInfo> {
    let key = kinds::read_json_key(text).ok().flatten()?;
    let file_name = if key.project.is_empty() {
        t("key.json").to_owned()
    } else {
        let id: String = key.key_id.chars().take(12).collect();
        if id.is_empty() { format!("{}.json", key.project) } else { format!("{}-{id}.json", key.project) }
    };
    Some(JsonKeyInfo {
        kind: key.kind.to_owned(),
        account: key.account,
        project: key.project,
        key_id: key.key_id,
        file_name,
    })
}

/// What a pasted JSON key file is (a Google service account). `Ok(None)`: JSON of a shape
/// Keycove does not know; an error: not JSON at all.
#[uniffi::export]
pub fn read_json_key(text: String) -> Result<Option<JsonKeyInfo>> {
    let text = zeroize::Zeroizing::new(text);
    match kinds::read_json_key(&text) {
        Err(kinds::NotJson) => Err(KeycoveError::Failed(t("Couldn’t read the JSON key file. Paste the entire file or load it from disk.").into())),
        Ok(_) => Ok(json_key_of(&text)),
    }
}

// ---- Passwords ----

#[derive(Debug, Clone, uniffi::Record)]
pub struct PasswordOptions {
    /// 4 – 128 (the editor's own options stay within 8 – 64).
    pub length: u32,
    pub lowercase: bool,
    pub uppercase: bool,
    pub digits: bool,
    pub symbols: bool,
    /// The punctuation symbols may use (see `symbol_presets`).
    pub symbol_chars: String,
    /// Leaves out 0 O 1 l I | ` ' ".
    pub avoid_ambiguous: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SymbolPreset {
    pub name: String,
    pub chars: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Rating {
    /// `very_weak`, `weak`, `fair`, `strong`, `very_strong`.
    pub level: String,
    /// 0 (very weak) – 4 (very strong).
    pub score: u8,
    /// "Very strong", "Very common"…
    pub label: String,
    pub bits: f64,
    /// For a meter, 0.05 – 1.0.
    pub fraction: f32,
}

fn rules_of(options: &PasswordOptions) -> PasswordRules {
    PasswordRules {
        length: (options.length as usize).clamp(PasswordRules::MIN_LENGTH, PasswordRules::MAX_LENGTH),
        lowercase: options.lowercase,
        uppercase: options.uppercase,
        digits: options.digits,
        symbols: options.symbols,
        symbol_mask: generator::symbol_mask(&options.symbol_chars),
        avoid_ambiguous: options.avoid_ambiguous,
    }
}

/// The generator's defaults: 20 characters of every kind, the default symbols.
#[uniffi::export]
pub fn password_options() -> PasswordOptions {
    let rules = PasswordRules::default();
    PasswordOptions {
        length: rules.length as u32,
        lowercase: rules.lowercase,
        uppercase: rules.uppercase,
        digits: rules.digits,
        symbols: rules.symbols,
        symbol_chars: generator::symbol_chars(rules.symbol_mask),
        avoid_ambiguous: rules.avoid_ambiguous,
    }
}

/// Ready-made symbol sets, for sites that refuse some characters.
#[uniffi::export]
pub fn symbol_presets() -> Vec<SymbolPreset> {
    generator::SYMBOL_PRESETS
        .iter()
        .map(|(name, chars)| SymbolPreset {
            name: t(name).to_owned(),
            chars: (*chars).to_owned(),
        })
        .collect()
}

/// Every punctuation character the symbols can be picked from, in order.
#[uniffi::export]
pub fn all_symbols() -> String {
    generator::symbol_chars(u32::MAX)
}

/// A new random password with these options. Fails when no kind of character is on.
#[uniffi::export]
pub fn generate_password_with(options: PasswordOptions) -> Result<String> {
    Ok(generator::generate(&rules_of(&options))?.expose().to_owned())
}

fn level(score: u8) -> &'static str {
    ["very_weak", "weak", "fair", "strong", "very_strong"][usize::from(score.min(4))]
}

/// How strong passwords made with these options are, from their entropy (the generator's meter).
#[uniffi::export]
pub fn options_rating(options: PasswordOptions) -> Rating {
    let bits = rules_of(&options).entropy_bits();
    let (score, label) = match bits {
        bits if bits >= 100. => (4, t("Very strong")),
        bits if bits >= 70. => (3, t("Strong")),
        bits if bits >= 50. => (2, t("Fair")),
        _ => (1, t("Weak")),
    };
    Rating {
        level: level(score).to_owned(),
        score,
        label: label.to_owned(),
        bits,
        fraction: (bits / 100.).clamp(0.05, 1.) as f32,
    }
}

/// How strong a typed password is, pattern-aware (the detail view's meter).
#[uniffi::export]
pub fn password_rating(password: String) -> Rating {
    use keycove_core::strength::Strength;
    let password = zeroize::Zeroizing::new(password);
    let estimate = strength::estimate(&password);
    let label = match estimate.strength {
        Strength::VeryStrong => t("Very strong"),
        Strength::Strong => t("Strong"),
        Strength::Fair => t("Fair"),
        Strength::Weak => t("Weak"),
        Strength::VeryWeak if estimate.common => t("Very common"),
        Strength::VeryWeak => t("Very weak"),
    };
    let score = estimate.strength as u8;
    Rating {
        level: level(score).to_owned(),
        score,
        label: label.to_owned(),
        bits: estimate.bits,
        fraction: estimate.fraction(),
    }
}
