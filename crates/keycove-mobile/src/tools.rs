// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Vault-free helpers: card info, Wi-Fi codes, certificates, SSH keys, BIP39 phrases, generator.

use crate::{KeycoveError, Result};
use keycove_core::cards::{self, Expiry, Info, Network};
use keycove_core::generator::{self, PasswordRules};
use keycove_core::kinds::{self, SeedCheck};
use keycove_core::{Details, SecretString, strength, tint};
use keycove_i18n::t;

#[derive(Debug, Clone, uniffi::Record)]
pub struct CardColors {
    /// `0xRRGGBB`: the bank's colour, or one from the title.
    pub base: u32,
    /// Card picture diagonal gradient, top left to bottom right, `0xRRGGBB`.
    pub top: u32,
    pub bottom: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CardInfo {
    /// `Visa`, `Mastercard`, `American Express`, `Troy`, `Discover`, `Diners Club`, `JCB`,
    /// `UnionPay`, `Maestro`, `Mir`, `RuPay`, `Elo`.
    pub network: Option<String>,
    /// See [`crate::CardSummary::network_key`].
    pub network_key: Option<String>,
    /// Short bank name: "Garanti BBVA".
    pub issuer: Option<String>,
    /// Programme or tier: "Bonus", "Platinum".
    pub product: Option<String>,
    /// `credit`, `debit`, `prepaid`, `charge`.
    pub kind: Option<String>,
    pub kind_label: Option<String>,
    pub business: bool,
    pub virtual_card: bool,
    /// "Maximum · Credit card · Business".
    pub product_line: String,
    /// Title derived from the number: "Garanti BBVA Bonus".
    pub suggested_title: Option<String>,
    /// In printed groups.
    pub formatted: String,
    /// `•••• •••• •••• 4242`.
    pub masked: String,
    /// Has the network's full digit count.
    pub complete: bool,
    pub luhn_valid: bool,
    /// Shown under a complete number that fails the checksum.
    pub warning: Option<String>,
    pub colors: CardColors,
}

/// `valid`, `soon` (this month or next), `expired`.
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

/// Card info from the number, offline. The bank needs six digits.
#[uniffi::export]
pub fn card_info(number: String, title: String) -> CardInfo {
    card_info_of(&number, &cards::lookup(&number), &title)
}

/// Card picture colours for a bank (or, if unknown, its title).
#[uniffi::export]
pub fn card_colors(issuer: Option<String>, title: String) -> CardColors {
    colors(issuer.as_deref(), &title)
}

/// `valid`, `soon` (last month is this or next) or `expired`. Accepts `MM/YY`, `MM/YYYY` with `/`,
/// `-`, `.` or a space; `None` if not an expiry.
#[uniffi::export]
pub fn card_expiry_state(expiry: String) -> Option<String> {
    cards::expiry_of(&expiry).map(|state| state.key().to_owned())
}

/// Canonical network name (`American Express`, `RuPay`) from a key or stored spelling. Unknown
/// networks keep their text, first letter capitalised.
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

/// Network key (`visa`, `amex`, …) from a name or stored spelling; `None` if unknown.
#[uniffi::export]
pub fn card_network_key(network: String) -> Option<String> {
    Network::parse(&network).map(|network| network.key().to_owned())
}

/// `•••• •••• •••• 4242`, or the full number when `reveal`. Empty `formatted` is built from `digits`.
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

/// Whether a card field accepts this text while typing: `card_number`, `card_expiry`, `card_cvv`
/// (4 digits), `card_pin` (8 digits), `card_holder`.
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

/// Expiry formatting while typing: "8" → "08/", "0829" → "08/29". `growing`: text got longer
/// (so deleting the slash is left alone). `None`: leave as is.
#[uniffi::export]
pub fn tidy_card_expiry(text: String, growing: bool) -> Option<String> {
    cards::tidy_expiry(&text, growing)
}

/// Wi-Fi QR text (`WIFI:T:WPA;S:…;P:…;;`). `security`: `wpa`, `wep` or `open`.
#[uniffi::export]
pub fn wifi_qr_text(ssid: String, password: String, security: String, hidden: bool) -> String {
    kinds::wifi_qr_text(&ssid, &password, &security, hidden)
}

/// Command or address that opens a server: `ssh -p 2222 root@host`.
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

#[derive(Debug, Clone, uniffi::Record)]
pub struct CertificateInfo {
    /// Set when unreadable; nothing else is then.
    pub error: Option<String>,
    pub subject: String,
    pub issuer: String,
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
    /// Days left (valid, soon) or since expiry (expired).
    pub days: i64,
    /// "Valid · 80 days left", "Expires in 3 days"…
    pub validity_label: String,
    /// `matches`, `mismatch`, `needs_password`, `unreadable`; `None` without a key.
    pub key_check: Option<String>,
    pub key_check_label: Option<String>,
    /// Intermediate subjects, in order.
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

/// Parses a pasted certificate and checks the key against it. `chain` may be empty.
#[uniffi::export]
pub fn certificate_info(certificate: String, chain: String, private_key: String, password: String) -> CertificateInfo {
    describe_certificate(&certificate, &chain, &private_key, &password)
}

/// Field text from a picked file: PEM/JSON as is, DER certificates as PEM when `certificate`.
/// `extension`: `pem`, `crt`, `der`, `json`…. Max 1 MB.
#[uniffi::export]
pub fn key_file_text(bytes: Vec<u8>, extension: String, certificate: bool) -> Result<String> {
    let bytes = zeroize::Zeroizing::new(bytes);
    keycove_cert::file_text(&bytes, &extension, certificate).map_err(KeycoveError::Failed)
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SshKeyInfo {
    /// "ED25519", "RSA 4096", "ECDSA P256", "MLDSA44-ED25519"…; empty when unreadable.
    pub key_type: String,
    /// `SHA256:…`.
    pub fingerprint: String,
    /// `authorized_keys` line.
    pub public_key: String,
    pub comment: String,
    pub encrypted: bool,
    /// Unsupported key type: kept, but the agent can't use it.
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

/// Type, fingerprint and public key of a private key. Errors are localized (PuTTY key, wrong
/// passphrase…).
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
    /// OpenSSH format, encrypted when a passphrase was given.
    pub private_key: String,
    pub info: SshKeyInfo,
}

/// Generates an SSH key. `kind`: `ed25519` or `post_quantum` (ML-DSA-44 + Ed25519, OpenSSH 10.6+).
/// `comment` defaults to `keycove`.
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

#[derive(Debug, Clone, uniffi::Record)]
pub struct SeedCheckInfo {
    /// `valid`, `not_english` (not checked), `word_count`, `unknown_word`, `checksum`.
    pub state: String,
    pub words: Vec<String>,
    /// First word not on the list, 0-based.
    pub unknown_word: Option<u32>,
    /// `None` for a non-English phrase.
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

/// BIP39 check of a recovery phrase, with the words for the grid.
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
    /// Conventional file name: `project-0123abcd.json`.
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

/// Identifies a pasted JSON key (Google service account). `Ok(None)`: unknown shape; error: not JSON.
#[uniffi::export]
pub fn read_json_key(text: String) -> Result<Option<JsonKeyInfo>> {
    let text = zeroize::Zeroizing::new(text);
    match kinds::read_json_key(&text) {
        Err(kinds::NotJson) => Err(KeycoveError::Failed(t("Couldn’t read the JSON key file. Paste the entire file or load it from disk.").into())),
        Ok(_) => Ok(json_key_of(&text)),
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct PasswordOptions {
    /// Within [`generator_limits`] (4–128).
    pub length: u32,
    pub lowercase: bool,
    pub uppercase: bool,
    pub digits: bool,
    pub symbols: bool,
    /// Allowed punctuation (see `symbol_presets`).
    pub symbol_chars: String,
    /// Excludes 0 O 1 l I | ` ' ".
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
    /// For a meter, 0.05–1.0.
    pub fraction: f32,
    /// Offline crack time at 10^10 guesses/s (fast hash): "3 hours", "centuries".
    #[uniffi(default = "")]
    pub crack_time: String,
}

/// Detailed analysis for the "Try a password" checker.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PasswordAnalysis {
    pub rating: Rating,
    /// Weaknesses, most important first (max 4); empty for a strong random password.
    pub findings: Vec<String>,
    /// Online, no lockout: 10 guesses/s.
    pub crack_online: String,
    /// Slow hash (bcrypt, Argon2): 10^4 guesses/s.
    pub crack_offline_slow: String,
    /// Fast hash (MD5, SHA-1 on GPUs): 10^10 guesses/s. Same as `rating.crack_time`.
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

/// 20 characters of every kind, default symbols.
#[uniffi::export]
pub fn password_options() -> PasswordOptions {
    options_of(PasswordRules::default())
}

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

/// Clamps `length` to [`generator_limits`].
#[uniffi::export]
pub fn clamp_password_length(length: u32) -> u32 {
    PasswordRules::clamp_length(length as usize) as u32
}

/// Normalizes stored options: length in range, at least one character kind, a non-empty symbol set.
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

fn generator_options_path() -> Result<std::path::PathBuf> {
    crate::with_state(|state| Ok(state.dir.join(generator::OPTIONS_FILE)))
}

/// This profile's last generator options, plain JSON next to the vault (not secret, so readable
/// while locked). Normalized; defaults until set.
#[uniffi::export]
pub fn generator_options() -> PasswordOptions {
    generator_options_path().map(|path| options_of(generator::read_options(&path))).unwrap_or_else(|_| password_options())
}

/// Stores normalized `options` for this profile and returns them. To migrate the old `gen_*`
/// prefs, pass them once, then delete them.
#[uniffi::export]
pub fn set_generator_options(options: PasswordOptions) -> Result<PasswordOptions> {
    let path = generator_options_path()?;
    let kept = generator::write_options(&path, rules_of(&options)).map_err(|error| KeycoveError::Failed(error.to_string()))?;
    Ok(options_of(kept))
}

/// For sites that refuse some characters.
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

#[uniffi::export]
pub fn all_symbols() -> String {
    generator::symbol_chars(u32::MAX)
}

/// Fails when no character kind is enabled.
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

#[uniffi::export]
pub fn options_rating(options: PasswordOptions) -> Rating {
    bits_rating(rules_of(&options).entropy_bits())
}

/// Rating for bits of entropy: 100+ very strong, 70+ strong, 50+ fair, else weak. Meter full at 100.
#[uniffi::export]
pub fn bits_rating(bits: f64) -> Rating {
    let rated = strength::rating_of_bits(bits);
    rating_of(rated, rated.label(), bits, strength::meter_of_bits(bits))
}

/// Pattern-aware.
#[uniffi::export]
pub fn password_rating(password: String) -> Rating {
    let password = zeroize::Zeroizing::new(password);
    let estimate = strength::estimate(&password);
    rating_of(estimate.strength, estimate.label(), estimate.bits, estimate.fraction())
}

/// Rating, weaknesses and crack times for the "Try a password" checker. Fast: call debounced.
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

/// Breach count from HIBP's range API (0: not found); only the first five hex digits of the SHA-1
/// leave the phone. Blocking; call only on explicit "Check breaches", never while typing.
#[uniffi::export]
pub fn password_breach_count(password: String) -> Result<u64> {
    let password = zeroize::Zeroizing::new(password);
    keycove_drive::pwned::count_of(&password).map_err(|error| KeycoveError::Failed(error.to_string()))
}

/// Logins using this password (trash excluded); 0 when locked or unreadable. Blocking.
#[uniffi::export]
pub fn password_use_count(password: String) -> u32 {
    let password = zeroize::Zeroizing::new(password);
    crate::with_vault(|vault| Ok(vault.password_use_count(&password)?))
        .map_or(0, |count| u32::try_from(count).unwrap_or(u32::MAX))
}

/// Shared settings defaults, choices in display order.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SettingsDefaults {
    /// 0 = off.
    pub auto_lock_minutes: u32,
    pub auto_lock_choices: Vec<u32>,
    /// Before a copied secret leaves the clipboard.
    pub clipboard_seconds: u32,
    pub clipboard_choices: Vec<u32>,
    /// Before a shown password is hidden again.
    pub reveal_seconds: u32,
    pub reveal_choices: Vec<u32>,
    /// After leaving the app; -1 = never by this rule.
    pub lock_on_leave_seconds: i32,
    pub lock_on_leave_choices: Vec<i32>,
    /// Idle minutes for the open section; 0 = until the vault locks.
    pub section_lock_minutes: u32,
    pub section_lock_choices: Vec<u32>,
    /// Due reminders as notifications (see `renewal_alerts`).
    pub renewal_notifications: bool,
    /// Local hour of renewal notifications, plus the hours offered.
    pub renewal_hour: u32,
    pub renewal_hour_choices: Vec<u32>,
    /// Generator history retention plus choices: 1 h, 24 h, 7 days, 30 days, off (0).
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct LockPolicy {
    /// 0 = never for idleness.
    pub idle_minutes: u32,
    /// 0 = immediately, -1 = never by this rule.
    pub leave_seconds: i32,
    /// Android's switch; iOS passes true.
    pub with_screen: bool,
}

impl From<LockPolicy> for keycove_core::lock::Policy {
    fn from(policy: LockPolicy) -> Self {
        Self { idle_minutes: policy.idle_minutes, leave_seconds: policy.leave_seconds, with_screen: policy.with_screen }
    }
}

/// Times in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LockEvent {
    Idle { seconds: u64 },
    /// 0 as it leaves.
    Left { seconds: u64 },
    ScreenOff,
}

/// Whether the event locks the vault: idle and leave times at `>=`, screen off when `with_screen`.
/// Apps call this instead of comparing times.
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

/// Effective "lock after leaving": stored seconds (snapped), else iOS's old `lock_with_screen`
/// (off = never), else the default. Android passes `None`.
#[uniffi::export]
pub fn lock_on_leave_seconds_of(stored: Option<i32>, old_lock_with_screen: Option<bool>) -> i32 {
    keycove_core::lock::leave_seconds_of(stored, old_lock_with_screen)
}

/// Whether the open section locks after `unused_seconds`; `minutes` 0 means only with the vault.
#[uniffi::export]
pub fn section_lock_due(minutes: u32, unused_seconds: u64) -> bool {
    keycove_core::lock::section_due(minutes, std::time::Duration::from_secs(unused_seconds))
}

/// Display format: `482 913`, `1234 5678`, `123 456 7890`.
#[uniffi::export]
pub fn group_code(code: String) -> String {
    keycove_core::totp::group_code(&code)
}

/// Field purpose from its words (id, name, hint, label): `username`, `password`, `code` or
/// `other`. Check type and [`autofill_hint_kind`] first.
#[uniffi::export]
pub fn form_field_kind(described: String) -> String {
    keycove_core::forms::classify(&described).key().to_owned()
}

/// Field purpose from `autofillHints`/`autocomplete`: `username`, `password`, `code`, `other`
/// (card numbers, addresses), or `None`.
#[uniffi::export]
pub fn autofill_hint_kind(hint: String) -> Option<String> {
    keycove_core::forms::hint_kind(&hint).map(|kind| kind.key().to_owned())
}
