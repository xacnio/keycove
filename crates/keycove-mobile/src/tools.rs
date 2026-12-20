//! What Keycove makes of values without touching the vault: a card number's bank and colours,
//! a Wi-Fi network's join code, a certificate's names and dates, an SSH key's fingerprint, a
//! recovery phrase's checksum, the password generator.

use crate::{KeycoveError, Result};
use keycove_core::cards::{self, Expiry, Info, Network};
use keycove_core::generator::{self, PasswordRules};
use keycove_core::kinds::{self, SeedCheck};
use keycove_core::{Details, SecretString, strength, tint};
use keycove_i18n::t;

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
    /// The network as a key for drawing its mark (see [`crate::CardSummary::network_key`]).
    pub network_key: Option<String>,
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
    expiry.key()
}

pub(crate) fn colors(issuer: Option<&str>, title: &str) -> CardColors {
    let colors = tint::card_colors(issuer, title);
    CardColors {
        base: colors.base,
        top: colors.top,
        bottom: colors.bottom,
    }
}

pub(crate) fn card_info_of(number: &str, info: &Info, title: &str) -> CardInfo {
    let digits = cards::digits(number);
    let complete = cards::number_complete(&digits);
    let luhn_valid = cards::luhn_valid(&digits);
    CardInfo {
        network: info.network.map(|network| network.name().to_owned()),
        network_key: info.network.map(|network| network.key().to_owned()),
        issuer: info.issuer.map(str::to_owned),
        product: info.product.map(str::to_owned),
        kind: info.kind.map(|kind| kind.key().to_owned()),
        kind_label: info.kind.map(|kind| kind.label().to_owned()),
        business: info.business,
        virtual_card: info.virtual_only,
        product_line: info.product_line(),
        suggested_title: cards::suggested_title(number),
        formatted: cards::format(&digits),
        masked: cards::printed_number(&digits, "", false),
        complete,
        luhn_valid,
        warning: cards::number_warning(&digits).map(str::to_owned),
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

/// Where a card with this expiry stands this month: `valid`, `soon` (its last month is this
/// month or next) or `expired`. Takes `MM/YY`, `MM/YYYY` and the same with `-`, `.` or a space
/// between; `None` when the text isn't an expiry. The same state as [`crate::Item::expiry`].
#[uniffi::export]
pub fn card_expiry_state(expiry: String) -> Option<String> {
    cards::expiry_of(&expiry).map(|state| state.key().to_owned())
}

/// A card network's name as the network spells it (`American Express`, `Mir`, `RuPay`, `JCB`),
/// from its key (`amex`) or any stored spelling (`AMEX`, `MIR`). A network Keycove doesn't know
/// keeps its text, first letter capitalised.
#[uniffi::export]
pub fn card_network_name(network: String) -> String {
    match Network::parse(&network) {
        Some(network) => network.name().to_owned(),
        None => {
            let text = network.trim();
            let mut chars = text.chars();
            chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
        }
    }
}

/// A card network's key for drawing its mark (`visa`, `mastercard`, `amex`, …) from its name or
/// any stored spelling; `None` for one Keycove doesn't know.
#[uniffi::export]
pub fn card_network_key(network: String) -> Option<String> {
    Network::parse(&network).map(|network| network.key().to_owned())
}

/// The number as the card picture prints it: `•••• •••• •••• 4242`, or all of it when `reveal`.
/// `formatted` is the number in its printed groups (`CardInfo.formatted`); empty makes it from
/// `digits`.
#[uniffi::export]
pub fn printed_card_number(digits: String, formatted: String, reveal: bool) -> String {
    cards::printed_number(&digits, &formatted, reveal)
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

// ---- Servers ----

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
    let state = keycove_cert::validity(cert.not_before, cert.not_after, now);
    let key_check = (!key.trim().is_empty()).then(|| keycove_cert::check_key(&cert, key, password));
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
        validity: state.key().to_owned(),
        days: state.days(),
        validity_label: state.label(),
        key_check: key_check.map(|check| check.key().to_owned()),
        key_check_label: key_check.map(|check| check.label().to_owned()),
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
    let comment = keycove_ssh::comment_for(&comment);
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
    let check = kinds::check_seed(&words);
    let unknown_word = match check {
        SeedCheck::UnknownWord(index) => Some(index as u32),
        _ => None,
    };
    SeedCheckInfo {
        state: check.key().to_owned(),
        words: words.iter().map(|word| (*word).to_owned()).collect(),
        unknown_word,
        message: check.message(),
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
    let file_name = keycove_core::detail::json_key_file_name(&key);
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
    /// Within [`generator_limits`] (4 – 128).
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
    /// How long a leaked database with a fast hash (10^10 guesses a second) takes to give this
    /// password up, in words: "3 hours", "centuries" (for "Cracked in: …" under the meter).
    #[uniffi(default = "")]
    pub crack_time: String,
}

/// A typed password looked at closely, for the "Try a password" checker.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PasswordAnalysis {
    /// The same as [`password_rating`] gives.
    pub rating: Rating,
    /// Why it is weak, one short line each, most important first (at most 4); empty for a strong
    /// random password.
    pub findings: Vec<String>,
    /// Time to crack it in words ("instantly", "5 minutes", "centuries") through a login page
    /// without lockout: 10 guesses a second.
    pub crack_online: String,
    /// Time to crack it from a leaked database with a slow hash (bcrypt, Argon2): 10^4 guesses
    /// a second.
    pub crack_offline_slow: String,
    /// Time to crack it from a leaked database with a fast hash (MD5, SHA-1 on GPUs): 10^10
    /// guesses a second. The same as `rating.crack_time`.
    pub crack_offline_fast: String,
}

pub(crate) fn rules_of(options: &PasswordOptions) -> PasswordRules {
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
    options_of(PasswordRules::default())
}

/// The lengths the generator takes, for its slider (the same on every app).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct GeneratorLimits {
    pub min: u32,
    pub max: u32,
    pub default_length: u32,
}

#[uniffi::export]
pub fn generator_limits() -> GeneratorLimits {
    GeneratorLimits {
        min: PasswordRules::MIN_LENGTH as u32,
        max: PasswordRules::MAX_LENGTH as u32,
        default_length: PasswordRules::DEFAULT_LENGTH as u32,
    }
}

/// `length` within [`generator_limits`].
#[uniffi::export]
pub fn clamp_password_length(length: u32) -> u32 {
    PasswordRules::clamp_length(length as usize) as u32
}

/// Kept options read back (from the app's preferences): the length within range, at least one
/// kind of character on, symbols to pick from. Run what the preferences held through this.
#[uniffi::export]
pub fn normalize_password_options(options: PasswordOptions) -> PasswordOptions {
    options_of(rules_of(&options).normalized())
}

pub(crate) fn options_of(rules: PasswordRules) -> PasswordOptions {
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

/// Where this profile keeps its generator options (`keycove_core::generator::OPTIONS_FILE`).
fn generator_options_path() -> Result<std::path::PathBuf> {
    crate::with_state(|state| Ok(state.dir.join(generator::OPTIONS_FILE)))
}

/// The generator options this profile last used, for every generator (the tools page, the
/// editor's sheet, the share sheet): kept per profile as plain JSON next to the vault (they are no
/// secret, so they read while it is locked too); the defaults until set. Normalized.
#[uniffi::export]
pub fn generator_options() -> PasswordOptions {
    generator_options_path().map(|path| options_of(generator::read_options(&path))).unwrap_or_else(|_| password_options())
}

/// Keeps `options` as this profile's ([`generator_options`]), normalized first; returns them as
/// kept. Call it when the person changes an option in any generator. Moving from the old
/// preferences (`gen_*`): pass what they held once, then delete them.
#[uniffi::export]
pub fn set_generator_options(options: PasswordOptions) -> Result<PasswordOptions> {
    let path = generator_options_path()?;
    let kept = generator::write_options(&path, rules_of(&options)).map_err(|error| KeycoveError::Failed(error.to_string()))?;
    Ok(options_of(kept))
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

fn rating_of(rated: keycove_core::strength::Strength, label: &str, bits: f64, fraction: f32) -> Rating {
    Rating {
        level: rated.key().to_owned(),
        score: rated as u8,
        label: label.to_owned(),
        bits,
        fraction,
        crack_time: strength::crack_time_text(strength::crack_times_of_bits(bits).offline_fast),
    }
}

/// How strong passwords made with these options are, from their entropy (the generator's meter).
#[uniffi::export]
pub fn options_rating(options: PasswordOptions) -> Rating {
    bits_rating(rules_of(&options).entropy_bits())
}

/// The generator's rating for a number of bits of entropy: 100+ very strong, 70+ strong, 50+
/// fair, else weak; the meter is full at 100 bits. For a generator whose bits come from elsewhere.
#[uniffi::export]
pub fn bits_rating(bits: f64) -> Rating {
    let rated = strength::rating_of_bits(bits);
    rating_of(rated, rated.label(), bits, strength::meter_of_bits(bits))
}

/// How strong a typed password is, pattern-aware (the detail view's meter).
#[uniffi::export]
pub fn password_rating(password: String) -> Rating {
    let password = zeroize::Zeroizing::new(password);
    let estimate = strength::estimate(&password);
    rating_of(estimate.strength, estimate.label(), estimate.bits, estimate.fraction())
}

/// A typed password's rating, why it is weak and how long each kind of attack takes to crack it
/// (the "Try a password" checker). Offline and quick: call it as they type (debounced).
#[uniffi::export]
pub fn password_analysis(password: String) -> PasswordAnalysis {
    let password = zeroize::Zeroizing::new(password);
    let analysis = strength::analyze(&password);
    let estimate = analysis.estimate;
    let times = analysis.crack_times();
    PasswordAnalysis {
        rating: rating_of(estimate.strength, estimate.label(), estimate.bits, estimate.fraction()),
        findings: analysis.findings.iter().map(|finding| finding.message()).collect(),
        crack_online: strength::crack_time_text(times.online),
        crack_offline_slow: strength::crack_time_text(times.offline_slow),
        crack_offline_fast: strength::crack_time_text(times.offline_fast),
    }
}

/// How often this password appears in known data breaches (0: not found), from Have I Been
/// Pwned's range API: only the first five hex digits of its SHA-1 leave the phone. Blocks on the
/// network: call it off the main thread, and only when the person taps "Check breaches", never
/// as they type.
#[uniffi::export]
pub fn password_breach_count(password: String) -> Result<u64> {
    let password = zeroize::Zeroizing::new(password);
    keycove_drive::pwned::count_of(&password).map_err(|error| KeycoveError::Failed(error.to_string()))
}

/// How many logins in the vault use this password (the trash aside). 0 while the vault is
/// locked, or if it can't be read. Opens each login's secrets: call it off the main thread.
#[uniffi::export]
pub fn password_use_count(password: String) -> u32 {
    let password = zeroize::Zeroizing::new(password);
    crate::with_vault(|vault| Ok(vault.password_use_count(&password)?))
        .map_or(0, |count| u32::try_from(count).unwrap_or(u32::MAX))
}

// ---- Settings ----

/// The settings every app offers alike: defaults, and the choices in the order shown.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SettingsDefaults {
    /// Minutes without use before locking; 0 = off.
    pub auto_lock_minutes: u32,
    pub auto_lock_choices: Vec<u32>,
    /// Seconds before a copied secret leaves the clipboard.
    pub clipboard_seconds: u32,
    pub clipboard_choices: Vec<u32>,
    /// Seconds before a shown password is hidden again.
    pub reveal_seconds: u32,
    pub reveal_choices: Vec<u32>,
    /// Seconds after leaving the app before locking; -1 = never by this rule.
    pub lock_on_leave_seconds: i32,
    pub lock_on_leave_choices: Vec<i32>,
    /// Minutes the open protected section stays open unused; 0 = until the vault locks.
    pub section_lock_minutes: u32,
    pub section_lock_choices: Vec<u32>,
    /// Whether due renewal reminders show as notifications (see `renewal_alerts`).
    pub renewal_notifications: bool,
    /// The local hour renewal notifications come at, and the hours offered.
    pub renewal_hour: u32,
    pub renewal_hour_choices: Vec<u32>,
    /// Hours the generator's history keeps a password until set (`generator_history_hours`),
    /// and the choices in the order shown: 1 hour, 24 hours, 7 days, 30 days, off (0).
    pub generator_history_hours: u32,
    pub generator_history_choices: Vec<u32>,
}

#[uniffi::export]
pub fn settings_defaults() -> SettingsDefaults {
    use keycove_core::settings::*;
    SettingsDefaults {
        auto_lock_minutes: AUTO_LOCK_MINUTES,
        auto_lock_choices: AUTO_LOCK_CHOICES.to_vec(),
        clipboard_seconds: CLIPBOARD_SECONDS,
        clipboard_choices: CLIPBOARD_CHOICES.to_vec(),
        reveal_seconds: REVEAL_SECONDS,
        reveal_choices: REVEAL_CHOICES.to_vec(),
        lock_on_leave_seconds: LOCK_ON_LEAVE_SECONDS,
        lock_on_leave_choices: LOCK_ON_LEAVE_CHOICES.to_vec(),
        section_lock_minutes: SECTION_LOCK_MINUTES,
        section_lock_choices: SECTION_LOCK_CHOICES.to_vec(),
        renewal_notifications: RENEWAL_NOTIFICATIONS,
        renewal_hour: RENEWAL_HOUR,
        renewal_hour_choices: RENEWAL_HOUR_CHOICES.to_vec(),
        generator_history_hours: GENERATOR_HISTORY_HOURS,
        generator_history_choices: GENERATOR_HISTORY_CHOICES.to_vec(),
    }
}

/// The person's lock settings, as [`should_lock`] reads them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct LockPolicy {
    /// Minutes without use before locking; 0 = never for being idle.
    pub idle_minutes: u32,
    /// Seconds after leaving the app before locking; 0 = at once, -1 = never by this rule.
    pub leave_seconds: i32,
    /// Lock when the screen turns off (Android's switch; the iPhone passes true).
    pub with_screen: bool,
}

impl From<LockPolicy> for keycove_core::lock::Policy {
    fn from(policy: LockPolicy) -> Self {
        Self { idle_minutes: policy.idle_minutes, leave_seconds: policy.leave_seconds, with_screen: policy.with_screen }
    }
}

/// Something that may lock the vault; the times are seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LockEvent {
    /// No input for this long.
    Idle { seconds: u64 },
    /// The app went to the background this long ago (0 as it leaves).
    Left { seconds: u64 },
    /// The screen turned off.
    ScreenOff,
}

/// Whether the event locks the vault under the policy: idle and leave times lock once reached
/// (`>=`), the screen turning off when `with_screen`. Every app asks this instead of comparing
/// times itself.
#[uniffi::export]
pub fn should_lock(policy: LockPolicy, event: LockEvent) -> bool {
    use keycove_core::lock::Event;
    use std::time::Duration;
    let event = match event {
        LockEvent::Idle { seconds } => Event::Idle(Duration::from_secs(seconds)),
        LockEvent::Left { seconds } => Event::Left(Duration::from_secs(seconds)),
        LockEvent::ScreenOff => Event::ScreenOff,
    };
    keycove_core::lock::Policy::from(policy).should_lock(event)
}

/// The "lock after leaving" setting to use: the stored seconds when there are some (snapped to
/// the choices), else the iPhone's older `lock_with_screen` switch (off = never), else the
/// default. Android has no older switch: pass `None` for it.
#[uniffi::export]
pub fn lock_on_leave_seconds_of(stored: Option<i32>, old_lock_with_screen: Option<bool>) -> i32 {
    keycove_core::lock::leave_seconds_of(stored, old_lock_with_screen)
}

/// Whether the open protected section locks after `unused_seconds` without use, with the
/// section lock setting `minutes` (0 = only with the vault).
#[uniffi::export]
pub fn section_lock_due(minutes: u32, unused_seconds: u64) -> bool {
    keycove_core::lock::section_due(minutes, std::time::Duration::from_secs(unused_seconds))
}

// ---- One-time codes, forms ----

/// A one-time code as every screen shows it: `482 913`, `1234 5678`, `123 456 7890`.
#[uniffi::export]
pub fn group_code(code: String) -> String {
    keycove_core::totp::group_code(&code)
}

/// What a form field takes, from the words that describe it (id, name, hint, label, joined):
/// `username`, `password`, `code` or `other`. Check the field's type and the platform's hints
/// first ([`autofill_hint_kind`]).
#[uniffi::export]
pub fn form_field_kind(described: String) -> String {
    keycove_core::forms::classify(&described).key().to_owned()
}

/// What a platform autofill hint (`autofillHints`, `autocomplete`) says a field takes: `username`,
/// `password`, `code`, `other` (one to leave alone: card numbers, addresses), or `None` when it
/// says nothing.
#[uniffi::export]
pub fn autofill_hint_kind(hint: String) -> Option<String> {
    keycove_core::forms::hint_kind(&hint).map(|kind| kind.key().to_owned())
}
