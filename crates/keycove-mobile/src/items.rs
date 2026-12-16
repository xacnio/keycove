//! Every kind, read whole and saved whole, the way the desktop editor does it: one input record
//! for the form, the values Keycove works out on saving (an SSH key's fingerprint, a card's bank,
//! a certificate's chain), the password history, and the display rows of the detail view.

use crate::catalog::{field_kind_key, field_kind_of, platform_key, platform_of};
use crate::tools::{self, CardInfo, CertificateInfo, JsonKeyInfo, SeedCheckInfo, SshKeyInfo};
use crate::{Field, Item, KeycoveError, Result, item_of, kind_key, not_found, parse_id, parse_kind, with_vault};
use keycove_core::apps::AppLink;
use keycove_core::kinds::{self, Spec, Style};
use keycove_core::model::{BackupCode, Card, CustomField, Identity, PastPassword, UrlMatch, host_of, site_name};
use keycove_core::totp::{Algorithm, Totp, unix_seconds};
use keycove_core::{Details, ItemKind, Overview, SecretString, cards, strength};
use keycove_i18n::{t, tr};
use zeroize::Zeroizing;

// ---- The form ----

#[derive(Debug, Clone, Default, uniffi::Record)]
pub struct CardInput {
    pub holder: String,
    /// Any spacing; saved in its printed groups.
    pub number: String,
    /// `MM/YY`.
    pub expiry: String,
    pub cvv: String,
    pub pin: String,
    /// The person's correction of what the number says: `credit`, `debit`, `prepaid` (`None`:
    /// as the number says).
    pub kind: Option<String>,
    /// The person's correction of the virtual flag (`None`: as the number says).
    pub virtual_card: Option<bool>,
}

#[derive(Debug, Clone, Default, uniffi::Record)]
pub struct IdentityInput {
    pub full_name: String,
    pub email: String,
    pub phone: String,
    pub address: String,
    pub city: String,
    pub postal_code: String,
    pub country: String,
    /// Not in the desktop form; kept as they come.
    pub birth_date: String,
    pub national_id: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct NamedValue {
    /// A key of the kind's specs (`host`, `private_key`, `ssid`…); a choice holds its option's key.
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CustomFieldInput {
    pub name: String,
    pub value: String,
    /// `text`, `hidden`, `multiline`, `multiline_hidden`, `url`, `email`, `phone`.
    pub kind: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct AppLinkInput {
    /// `windows`, `macos`, `linux`, `android`, `ios`.
    pub platform: String,
    /// The executable, bundle id or package name.
    pub id: String,
    /// A window title it must contain (desktop platforms), or empty.
    pub title: String,
    /// The app's name as shown.
    pub name: String,
}

/// Everything the editor of any kind holds. Get one from [`new_item`] or from
/// [`ItemFull::input`], change what the form changed, and pass it to [`save_item`].
#[derive(Debug, Clone, uniffi::Record)]
pub struct ItemInput {
    /// `None` adds a new item.
    pub id: Option<String>,
    /// The kind of a new item; an existing item keeps its own.
    pub kind: String,
    /// Empty: worked out on saving (the site, the card's bank, the server's host…).
    pub title: String,
    pub username: String,
    pub password: String,
    /// Web addresses; an entry may also hold several split by commas or spaces.
    pub urls: Vec<String>,
    /// An `otpauth://` link or a base32 secret; empty: none.
    pub totp: String,
    /// The two-factor backup codes, one a line. Codes still there keep their "used" mark.
    pub backup_codes: String,
    pub notes: String,
    /// An authenticator's account (what its list shows under the title).
    pub account: String,
    pub card: CardInput,
    pub identity: IdentityInput,
    /// The named values of the technical kinds. Choices hold the option's key.
    pub values: Vec<NamedValue>,
    pub custom_fields: Vec<CustomFieldInput>,
    pub tags: Vec<String>,
    /// How narrowly the browser matches a login's addresses: `domain`, `host`, `url`.
    pub url_match: String,
    /// The browser fills this login by itself when its page opens.
    pub autofill: bool,
    pub apps: Vec<AppLinkInput>,
    pub favorite: bool,
}

/// An empty form for a new item of a kind, with its choices on their first option.
#[uniffi::export]
pub fn new_item(kind: String) -> Result<ItemInput> {
    let kind = parse_kind(&kind)?;
    Ok(ItemInput {
        id: None,
        kind: kind_key(kind),
        title: String::new(),
        username: String::new(),
        password: String::new(),
        urls: Vec::new(),
        totp: String::new(),
        backup_codes: String::new(),
        notes: String::new(),
        account: String::new(),
        card: CardInput::default(),
        identity: IdentityInput::default(),
        values: kinds::specs(kind)
            .iter()
            .filter(|spec| matches!(spec.style, Style::Choice(_)))
            .map(|spec| NamedValue {
                key: spec.key.to_owned(),
                value: kinds::default_choice(spec).to_owned(),
            })
            .collect(),
        custom_fields: Vec::new(),
        tags: Vec::new(),
        url_match: UrlMatch::Domain.key().to_owned(),
        autofill: true,
        apps: Vec::new(),
        favorite: false,
    })
}

// ---- Reading ----

#[derive(Debug, Clone, uniffi::Record)]
pub struct TotpInfo {
    /// The setup link, to show as a QR code or move to another app.
    pub uri: String,
    /// Base32.
    pub secret: String,
    pub issuer: Option<String>,
    pub account: Option<String>,
    /// `SHA1`, `SHA256`, `SHA512`.
    pub algorithm: String,
    pub digits: u8,
    pub period: u32,
    /// The code now and the seconds until it changes.
    pub code: String,
    pub remaining: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct BackupCodeInfo {
    /// For [`crate::set_backup_code_used`].
    pub index: u32,
    pub code: String,
    /// When it was marked used, ms.
    pub used_at: Option<i64>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct PastPasswordInfo {
    pub password: String,
    /// When it was replaced, ms.
    pub replaced_at: i64,
}

/// One item, everything of it, secrets included (the screen hides them until asked).
#[derive(Debug, Clone, uniffi::Record)]
pub struct ItemFull {
    pub item: Item,
    /// How many versions it has had ("2 min ago · 3 versions").
    pub revision: i64,
    /// The editor's form, filled.
    pub input: ItemInput,
    /// The detail view's rows, in the desktop's order (see API.md).
    pub rows: Vec<Field>,
    pub totp: Option<TotpInfo>,
    pub backup_codes: Vec<BackupCodeInfo>,
    /// Newest first.
    pub password_history: Vec<PastPasswordInfo>,
    /// 0 – 4, for the password's meter; `None` without one, and for a wallet's PIN.
    pub password_strength: Option<u8>,
    /// What the card's number says, with the person's corrections.
    pub card: Option<CardInfo>,
    /// `valid`, `soon`, `expired` for a card with an expiry or a certificate.
    pub expiry: Option<String>,
    /// The command that opens a server.
    pub connection: Option<String>,
    pub ssh: Option<SshKeyInfo>,
    pub certificate: Option<CertificateInfo>,
    /// The certificate and its chain together (`fullchain.pem`).
    pub fullchain: Option<String>,
    pub json_key: Option<JsonKeyInfo>,
    /// Whether a wallet's recovery phrase is a valid BIP39 phrase.
    pub seed: Option<SeedCheckInfo>,
    /// What a phone camera reads to join a Wi-Fi network: show it as a QR code.
    pub wifi_qr: Option<String>,
    /// The files sealed with it, in the order they were added.
    pub files: Vec<crate::files::FileInfo>,
}

fn expose(value: &Option<SecretString>) -> String {
    value.as_ref().map(|value| value.expose().to_owned()).unwrap_or_default()
}

/// The `otpauth://` link the desktop editor shows: the title stands in for a missing issuer.
fn totp_link(totp: &Totp, title: &str) -> String {
    let algorithm = algorithm_key(totp.algorithm);
    let issuer = totp.issuer.clone().unwrap_or_else(|| title.to_owned());
    format!(
        "otpauth://totp/{}:{}?secret={}&issuer={}&algorithm={algorithm}&digits={}&period={}",
        encode(&issuer),
        encode(totp.account.as_deref().unwrap_or_default()),
        totp.secret.expose(),
        encode(&issuer),
        totp.digits,
        totp.period
    )
}

fn algorithm_key(algorithm: Algorithm) -> &'static str {
    match algorithm {
        Algorithm::Sha1 => "SHA1",
        Algorithm::Sha256 => "SHA256",
        Algorithm::Sha512 => "SHA512",
    }
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

fn input_of(id: &str, overview: &Overview, details: &Details) -> ItemInput {
    let kind = overview.kind;
    let mut values = Vec::new();
    for spec in kinds::specs(kind) {
        if matches!(spec.key, kinds::USERNAME | kinds::PASSWORD | kinds::URL) {
            continue;
        }
        let value = details.value(spec.key);
        let value = match spec.style {
            Style::Choice(options) if !options.iter().any(|(key, _)| *key == value) => kinds::default_choice(spec),
            _ => value,
        };
        if !value.is_empty() {
            values.push(NamedValue {
                key: spec.key.to_owned(),
                value: value.to_owned(),
            });
        }
    }
    let card = details.card.as_ref().map_or_else(CardInput::default, |card| {
        // Corrections are kept only where they differ from what the number says.
        let info = cards::lookup(&expose(&card.number));
        CardInput {
            holder: expose(&card.holder),
            number: expose(&card.number),
            expiry: expose(&card.expiry),
            cvv: expose(&card.cvv),
            pin: expose(&card.pin),
            kind: cards::stamped_kind(&overview.extra).filter(|kind| Some(*kind) != info.kind).map(|kind| kind.key().to_owned()),
            virtual_card: cards::stamped_virtual(&overview.extra).filter(|on| *on != info.virtual_only),
        }
    });
    let identity = details.identity.as_ref().map_or_else(IdentityInput::default, |identity| IdentityInput {
        full_name: expose(&identity.full_name),
        email: expose(&identity.email),
        phone: expose(&identity.phone),
        address: expose(&identity.address),
        city: expose(&identity.city),
        postal_code: expose(&identity.postal_code),
        country: expose(&identity.country),
        birth_date: expose(&identity.birth_date),
        national_id: expose(&identity.national_id),
    });
    ItemInput {
        id: Some(id.to_owned()),
        kind: kind_key(kind),
        title: overview.title.clone(),
        username: expose(&details.username),
        password: expose(&details.password),
        urls: overview.urls.clone(),
        totp: details.totp.as_ref().map(|totp| totp_link(totp, &overview.title)).unwrap_or_default(),
        backup_codes: BackupCode::text(&details.backup_codes).to_string(),
        notes: expose(&details.notes),
        account: if kind == ItemKind::Authenticator { overview.subtitle.clone() } else { String::new() },
        card,
        identity,
        values,
        custom_fields: details
            .fields
            .iter()
            .map(|field| CustomFieldInput {
                name: field.name.clone(),
                value: field.value.expose().to_owned(),
                kind: field_kind_key(field.kind).to_owned(),
            })
            .collect(),
        tags: overview.tags.clone(),
        url_match: UrlMatch::of(overview).key().to_owned(),
        autofill: overview.autofill(),
        apps: overview
            .apps
            .iter()
            .map(|link| AppLinkInput {
                platform: platform_key(link.platform).to_owned(),
                id: link.id.clone(),
                title: link.title.clone(),
                name: link.name.clone(),
            })
            .collect(),
        favorite: overview.favorite,
    }
}

/// One display row.
struct Rows(Vec<Field>);

impl Rows {
    #[allow(clippy::too_many_arguments)]
    fn push(&mut self, key: &str, label: &str, value: &str, display: Option<String>, style: &str, hidden: bool, mono: bool, copyable: bool, group: u8) {
        if value.trim().is_empty() {
            return;
        }
        self.0.push(Field {
            key: key.to_owned(),
            label: label.to_owned(),
            value: value.to_owned(),
            display: display.unwrap_or_else(|| value.to_owned()),
            hidden,
            style: style.to_owned(),
            mono,
            copyable,
            group,
        });
    }

    fn plain(&mut self, key: &str, label: &str, value: Option<&SecretString>, hidden: bool, style: &str, group: u8) {
        if let Some(value) = value {
            self.push(key, label, value.expose(), None, style, hidden, style == "password", true, group);
        }
    }
}

/// A long one-line value (a post-quantum public key is 1.8 KB) shown by its two ends.
fn shortened(text: &str) -> String {
    const LONG: usize = 400;
    const END: usize = 48;
    let length = text.chars().count();
    if length <= LONG || text.contains('\n') {
        return text.to_owned();
    }
    let start: String = text.chars().take(2 * END).collect();
    let end: String = text.chars().skip(length - END).collect();
    let size = format!("{:.1}", text.len() as f64 / 1024.).replace('.', ",");
    format!("{start} … {end}  ({size} KB)")
}

/// The rows the desktop's detail view shows, in its order: the kind's own values (or the
/// username and password), the person's fields, then the addresses and the notes.
pub(crate) fn rows_of(overview: &Overview, details: &Details) -> Vec<Field> {
    let kind = overview.kind;
    let mut rows = Rows(Vec::new());
    if kind.has_values() {
        value_rows(kind, details, &mut rows);
    } else {
        rows.plain("username", t("Username"), details.username.as_ref(), false, "text", 1);
        rows.plain("password", t("Password"), details.password.as_ref(), true, "password", 1);
    }
    if let Some(card) = &details.card {
        rows.plain("card.holder", t("Cardholder"), card.holder.as_ref(), false, "text", 1);
        if let Some(number) = &card.number {
            rows.push("card.number", t("Card number"), number.expose(), None, "text", true, true, true, 1);
        }
        rows.plain("card.expiry", t("Expiration date"), card.expiry.as_ref(), false, "text", 1);
        rows.plain("card.cvv", t("Security code"), card.cvv.as_ref(), true, "password", 1);
        rows.plain("card.pin", "PIN", card.pin.as_ref(), true, "password", 1);
    }
    if let Some(identity) = &details.identity {
        rows.plain("identity.full_name", t("Full name"), identity.full_name.as_ref(), false, "text", 1);
        rows.plain("identity.email", t("Email"), identity.email.as_ref(), false, "email", 1);
        rows.plain("identity.phone", t("Phone"), identity.phone.as_ref(), false, "phone", 1);
        rows.plain("identity.address", t("Address"), identity.address.as_ref(), false, "multiline", 1);
        rows.plain("identity.city", t("City"), identity.city.as_ref(), false, "text", 1);
        rows.plain("identity.postal_code", t("Postal code"), identity.postal_code.as_ref(), false, "text", 1);
        rows.plain("identity.country", t("Country"), identity.country.as_ref(), false, "text", 1);
        rows.plain("identity.birth_date", t("Date of birth"), identity.birth_date.as_ref(), false, "text", 1);
        rows.plain("identity.national_id", t("ID number"), identity.national_id.as_ref(), true, "text", 1);
    }
    for (index, field) in details.fields.iter().enumerate() {
        let style = match field.kind {
            keycove_core::model::FieldKind::Url => "url",
            keycove_core::model::FieldKind::Email => "email",
            keycove_core::model::FieldKind::Phone => "phone",
            kind if kind.multiline() && kind.hidden() => "secret_block",
            kind if kind.multiline() => "multiline",
            keycove_core::model::FieldKind::Hidden => "password",
            _ => "text",
        };
        rows.push(&format!("field.{index}"), &field.name, field.value.expose(), None, style, field.kind.hidden(), false, true, 1);
    }
    let url_label = kinds::specs(kind).iter().find(|spec| spec.key == kinds::URL).map_or(t("Website"), |spec| t(spec.label));
    for (index, url) in overview.urls.iter().enumerate() {
        rows.push(&format!("url.{index}"), url_label, url, None, "url", false, false, true, 2);
    }
    rows.plain("notes", t("Notes"), details.notes.as_ref(), false, "multiline", 2);
    rows.0
}

fn value_rows(kind: ItemKind, details: &Details, rows: &mut Rows) {
    if kind == ItemKind::Server
        && let Some(command) = tools::connection_of(details).command()
    {
        rows.push("connection", t("Connection"), &command, None, "mono", false, true, true, 1);
    }
    if kind == ItemKind::SshKey {
        let fingerprint = details.value("fingerprint");
        if !fingerprint.is_empty() {
            let shown = format!("{} · {fingerprint}", details.value("key_type"));
            rows.push("value.fingerprint", t("Type and fingerprint"), fingerprint, Some(shown), "mono", false, true, true, 1);
        } else if !details.value("private_key").is_empty() {
            let text = t("Keycove can’t read this key type yet. It’s stored in your vault but can’t be used with the SSH agent.");
            rows.push("key_type", t("Type"), text, None, "text", false, false, false, 1);
        }
    }
    if kind == ItemKind::Certificate
        && let Some(info) = tools::stored_certificate(details)
    {
        if let Some(error) = &info.error {
            rows.push("cert.status", t("Status"), error, None, "text", false, false, false, 1);
        } else {
            rows.push("cert.names", t("Domains"), &info.names.join("\n"), None, "lines", false, true, true, 1);
            rows.push("cert.issuer", t("Issued by"), &info.issuer, None, "text", false, false, false, 1);
            let validity = format!("{} – {}", tools::date(info.not_before), tools::date(info.not_after));
            rows.push("cert.validity", t("Validity"), &validity, None, "text", false, false, false, 1);
            rows.push("cert.fingerprint", t("SHA-256 fingerprint"), &info.fingerprint, None, "mono", false, true, true, 1);
        }
    }
    if kind == ItemKind::ApiKey
        && let Some(key) = tools::json_key_of(details.value("json"))
    {
        let mut parts = vec![key.kind.clone()];
        if !key.project.is_empty() {
            parts.push(tr!("Project: {project}", project = key.project));
        }
        if !key.key_id.is_empty() {
            let short: String = key.key_id.chars().take(10).collect();
            parts.push(tr!("Key: {short}…", short));
        }
        rows.push("json_key", t("JSON key"), &parts.join(" · "), None, "text", false, false, false, 1);
    }
    let protocol = details.value("protocol");
    for spec in kinds::specs(kind) {
        if !kinds::applies(spec.key, protocol) {
            continue;
        }
        match spec.key {
            kinds::USERNAME => rows.plain("username", t(spec.label), details.username.as_ref(), false, "text", 1),
            kinds::PASSWORD => rows.plain("password", t(spec.label), details.password.as_ref(), true, "password", 1),
            kinds::URL => {}
            key => {
                if let Some(value) = details.values.get(key) {
                    value_row(kind, spec, value.expose(), rows);
                }
            }
        }
    }
    if kind == ItemKind::Wifi
        && let Some(text) = tools::wifi_qr_of(details)
    {
        rows.push("wifi_qr", t("QR code"), &text, None, "qr", false, false, false, 1);
    }
}

fn value_row(kind: ItemKind, spec: &Spec, value: &str, rows: &mut Rows) {
    let key = format!("value.{}", spec.key);
    let label = t(spec.label);
    if kind == ItemKind::Certificate && matches!(spec.key, "certificate" | "chain") {
        let names: Vec<String> = keycove_cert::read(value).map(|certs| certs.iter().map(|cert| cert.subject.clone()).collect()).unwrap_or_default();
        let summary = match (spec.key, names.len()) {
            ("chain", 0) => t("Couldn’t read").to_owned(),
            ("chain", _) => names.join(" → "),
            _ => tr!("PEM · {lines} {lines|line|lines}", lines = value.lines().count()),
        };
        rows.push(&key, label, value, Some(summary), "pem", false, true, true, 1);
        return;
    }
    match spec.style {
        Style::Choice(_) => {
            let shown = kinds::choice_label(spec, value).to_owned();
            rows.push(&key, label, value, Some(shown), "choice", false, false, false, 1);
        }
        Style::Text => rows.push(&key, label, value, None, "text", false, false, true, 1),
        Style::Secret => rows.push(&key, label, value, None, "password", true, true, true, 1),
        Style::Mono => rows.push(&key, label, value, None, "mono", false, true, true, 1),
        Style::Block if spec.key == "addresses" => rows.push(&key, label, value, None, "lines", false, true, true, 1),
        Style::Block => rows.push(&key, label, value, Some(shortened(value)), "multiline", false, true, true, 1),
        Style::SecretBlock => {
            let summary = if spec.key == "seed" {
                let count = value.split_whitespace().count();
                tr!("{count} {count|word|words}", count)
            } else {
                let lines = value.lines().count();
                if lines > 1 { tr!("{lines} {lines|line|lines}", lines) } else { String::new() }
            };
            rows.push(&key, label, value, Some(summary), "secret_block", true, true, true, 1);
        }
    }
}

fn totp_info(totp: &Totp) -> Result<TotpInfo> {
    let now = unix_seconds();
    Ok(TotpInfo {
        uri: totp.to_uri().to_string(),
        secret: totp.secret.expose().to_owned(),
        issuer: totp.issuer.clone(),
        account: totp.account.clone(),
        algorithm: algorithm_key(totp.algorithm).to_owned(),
        digits: totp.digits,
        period: totp.period,
        code: totp.code_at(now)?.to_string(),
        remaining: totp.remaining_at(now),
    })
}

pub(crate) fn full_of(id: &str, overview: &Overview, revision: i64, details: &Details) -> Result<ItemFull> {
    let kind = overview.kind;
    let mut history: Vec<PastPasswordInfo> = details
        .password_history
        .iter()
        .map(|past| PastPasswordInfo {
            password: past.password.expose().to_owned(),
            replaced_at: past.replaced_at,
        })
        .collect();
    history.sort_by_key(|past| std::cmp::Reverse(past.replaced_at));
    let password_strength = details
        .password
        .as_ref()
        .filter(|password| !password.is_empty() && kind != ItemKind::Wallet)
        .map(|password| strength::estimate(password.expose()).strength as u8);
    let card = details.card.as_ref().map(|card| {
        let mut info = cards::lookup(&expose(&card.number));
        info.kind = cards::stamped_kind(&overview.extra).or(info.kind);
        info.virtual_only = cards::stamped_virtual(&overview.extra).unwrap_or(info.virtual_only);
        tools::card_info_of(&expose(&card.number), &info, &overview.title)
    });
    let certificate = (kind == ItemKind::Certificate).then(|| tools::stored_certificate(details)).flatten();
    let item = item_of(parse_id(id)?, overview);
    Ok(ItemFull {
        expiry: item.expiry.clone(),
        item,
        revision,
        input: input_of(id, overview, details),
        rows: rows_of(overview, details),
        files: details.files.iter().map(Into::into).collect(),
        totp: details.totp.as_ref().map(totp_info).transpose()?,
        backup_codes: details
            .backup_codes
            .iter()
            .enumerate()
            .map(|(index, code)| BackupCodeInfo {
                index: index as u32,
                code: code.code.expose().to_owned(),
                used_at: code.used_at,
            })
            .collect(),
        password_history: history,
        password_strength,
        card,
        connection: (kind == ItemKind::Server).then(|| tools::connection_of(details).command()).flatten(),
        ssh: (kind == ItemKind::SshKey).then(|| tools::ssh_of(details)).flatten(),
        fullchain: certificate
            .as_ref()
            .filter(|info| info.error.is_none())
            .map(|_| keycove_cert::fullchain(details.value("certificate"), details.value("chain"))),
        certificate,
        json_key: (kind == ItemKind::ApiKey).then(|| tools::json_key_of(details.value("json"))).flatten(),
        seed: (kind == ItemKind::Wallet && !details.value("seed").is_empty()).then(|| tools::seed_check(details.value("seed"))),
        wifi_qr: (kind == ItemKind::Wifi).then(|| tools::wifi_qr_of(details)).flatten(),
    })
}

/// One item whole: its form, its rows and what Keycove makes of its values.
#[uniffi::export]
pub fn item_full(id: String) -> Result<ItemFull> {
    let parsed = parse_id(&id)?;
    with_vault(|vault| {
        let entry = vault.entry(parsed).ok_or_else(not_found)?;
        if entry.locked {
            return Err(KeycoveError::Failed(t("Protected section locked").into()));
        }
        let (overview, revision) = (entry.overview.clone(), entry.revision);
        let details = vault.details(parsed)?;
        full_of(&parsed.to_string(), &overview, revision, &details)
    })
}

// ---- Saving ----

fn fail(message: impl Into<String>) -> KeycoveError {
    KeycoveError::Failed(message.into())
}

fn secret(text: &str) -> Option<SecretString> {
    let text = text.trim();
    (!text.is_empty()).then(|| SecretString::new(text))
}

/// What the form makes of a kind's named values.
struct Collected {
    values: Vec<(&'static str, SecretString)>,
    subtitle: String,
    title: String,
    /// A certificate's end, Unix seconds.
    expires: Option<i64>,
    /// Read from a key file when the username was left empty.
    username: Option<String>,
}

/// The option picked for one of the kind's choices, or its first.
fn choice(kind: ItemKind, input: &ItemInput, key: &str) -> &'static str {
    let Some(spec) = kinds::specs(kind).iter().find(|spec| spec.key == key) else {
        return "";
    };
    let Style::Choice(options) = spec.style else {
        return "";
    };
    let picked = input.values.iter().find(|value| value.key == key).map(|value| value.value.trim());
    options
        .iter()
        .find(|(option, _)| Some(*option) == picked)
        .map_or_else(|| kinds::default_choice(spec), |(option, _)| option)
}

fn typed_value(input: &ItemInput, key: &str) -> Zeroizing<String> {
    Zeroizing::new(input.values.iter().find(|value| value.key == key).map(|value| value.value.clone()).unwrap_or_default())
}

/// The named values as typed, with what the list shows under the title and a title to fall
/// back on, as the desktop editor works them out.
fn collect_values(kind: ItemKind, input: &ItemInput) -> Result<Collected> {
    let protocol = choice(kind, input, "protocol");
    let mut values: Vec<(&'static str, SecretString)> = Vec::new();
    for spec in kinds::specs(kind) {
        if matches!(spec.key, kinds::USERNAME | kinds::PASSWORD | kinds::URL) || !kinds::applies(spec.key, protocol) {
            continue;
        }
        let value = match spec.style {
            Style::Choice(_) => choice(kind, input, spec.key).to_owned(),
            style if style.multiline() => {
                let text = typed_value(input, spec.key);
                text.lines().map(str::trim_end).collect::<Vec<_>>().join("\n").trim().to_owned()
            }
            _ => typed_value(input, spec.key).trim().to_owned(),
        };
        if spec.key == "port" && !value.is_empty() && !value.parse::<u16>().is_ok_and(|port| port > 0) {
            return Err(fail(t("Port must be a number from 1 to 65535.")));
        }
        if !value.is_empty() {
            values.push((spec.key, SecretString::from_string(value)));
        }
    }
    let mut derived: Vec<(&'static str, SecretString)> = Vec::new();
    let value = |key: &str| values.iter().find(|(k, _)| *k == key).map_or("", |(_, value)| value.expose());
    let username = input.username.trim().to_owned();
    let password = Zeroizing::new(input.password.trim().to_owned());
    let mut expires = None;
    let mut found_username = None;
    let (subtitle, title) = match kind {
        ItemKind::Server => {
            let connection = kinds::Connection {
                protocol,
                host: value("host"),
                port: value("port").parse().ok(),
                username: &username,
                database: value("database"),
            };
            (connection.summary(), value("host").to_owned())
        }
        ItemKind::SshKey => {
            let private_key = value("private_key");
            match (!private_key.is_empty()).then(|| keycove_ssh::inspect(private_key, Some(&password))) {
                Some(Ok(info)) => {
                    let short: String = info.fingerprint.trim_start_matches("SHA256:").chars().take(12).collect();
                    let subtitle = format!("{} · {short}…", info.kind);
                    let title = if info.comment.is_empty() { t("SSH key").to_owned() } else { info.comment.clone() };
                    derived.push(("public_key", SecretString::from_string(info.public_key)));
                    derived.push(("key_type", SecretString::from_string(info.kind)));
                    derived.push(("fingerprint", SecretString::from_string(info.fingerprint)));
                    (subtitle, title)
                }
                // A wrong passphrase would leave a key the agent cannot use.
                Some(Err(keycove_ssh::KeyError::WrongPassphrase)) => {
                    return Err(fail(keycove_ssh::KeyError::WrongPassphrase.to_string()));
                }
                // A kind Keycove cannot read yet is kept all the same.
                Some(Err(_)) => (t("Unrecognized key type").to_owned(), t("SSH key").to_owned()),
                None => (String::new(), t("SSH key").to_owned()),
            }
        }
        ItemKind::Wallet => {
            let network = value("network");
            let title = if network.is_empty() { t("Crypto wallet").to_owned() } else { tr!("{network} wallet", network) };
            (network.to_owned(), title)
        }
        ItemKind::ApiKey => match value("json") {
            "" => (username.clone(), String::new()),
            json => match kinds::read_json_key(json) {
                Err(kinds::NotJson) => return Err(fail(t("Couldn’t read the JSON key file. Paste the entire file or load it from disk."))),
                Ok(None) => (username.clone(), String::new()),
                Ok(Some(key)) => {
                    if username.is_empty() {
                        found_username = Some(key.account.clone());
                    }
                    let title = if key.project.is_empty() { key.kind.to_owned() } else { format!("{} · Google Cloud", key.project) };
                    (key.account, title)
                }
            },
        },
        ItemKind::License => (value("licensed_to").to_owned(), String::new()),
        ItemKind::Certificate => {
            let read = keycove_cert::prepare(value("certificate"), value("chain"), value("private_key"), &password).map_err(fail)?;
            expires = Some(read.not_after);
            derived.push(("certificate", SecretString::from_string(read.leaf)));
            derived.push(("chain", SecretString::from_string(read.chain)));
            (read.subtitle, read.title)
        }
        ItemKind::Wifi => {
            let security = kinds::specs(kind).iter().find(|spec| spec.key == "security").map_or("", |spec| kinds::choice_label(spec, value("security")));
            (security.to_owned(), value("ssid").to_owned())
        }
        _ => (String::new(), String::new()),
    };
    // What was worked out from the values replaces what was typed for it.
    values.retain(|(key, _)| !derived.iter().any(|(derived, _)| derived == key));
    values.extend(derived);
    // An emptied chain goes rather than staying as an empty value.
    values.retain(|(_, value)| !value.expose().is_empty());
    Ok(Collected { values, subtitle, title, expires, username: found_username })
}

/// The person's fields as typed; rows left empty are dropped. Fails on a value that does not
/// fit its kind (an e-mail address without @).
fn custom_fields(input: &ItemInput) -> Result<Vec<CustomField>> {
    let mut fields = Vec::new();
    for row in &input.custom_fields {
        let kind = field_kind_of(&row.kind);
        let name = row.name.trim().to_owned();
        let value = if kind.multiline() { row.value.trim_end().to_owned() } else { row.value.trim().to_owned() };
        if name.is_empty() && value.is_empty() {
            continue;
        }
        let name = if name.is_empty() { kind.label().to_owned() } else { name };
        if let Some(problem) = kind.check(&value) {
            return Err(fail(tr!("{name}: {problem}.", name, problem)));
        }
        fields.push(CustomField {
            name,
            value: SecretString::from_string(value),
            kind,
        });
    }
    Ok(fields)
}

/// The new password, with the one it replaces added to the history.
fn take_password(details: &mut Details, typed: &str, old_password: Option<SecretString>, old_history: Vec<PastPassword>) {
    details.password = secret(typed);
    details.password_history = old_history;
    if let Some(old) = old_password
        && details.password.as_ref() != Some(&old)
    {
        details.password_history.push(PastPassword {
            password: old,
            replaced_at: keycove_core::now_ms(),
        });
    }
}

fn tidy_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags.iter().map(|tag| tag.trim()).filter(|tag| !tag.is_empty()) {
        if !out.iter().any(|known| known.eq_ignore_ascii_case(tag)) {
            out.push(tag.to_owned());
        }
    }
    out
}

/// Adds or changes an item of any kind, as the desktop editor saves it. Returns its id. The
/// error is in words for the person (an empty title, a bad TOTP, a port out of range…).
#[uniffi::export]
pub fn save_item(input: ItemInput) -> Result<String> {
    with_vault(|vault| {
        let existing = input.id.as_deref().map(parse_id).transpose()?;
        let (original, old) = match existing {
            Some(id) => {
                let entry = vault.entry(id).ok_or_else(not_found)?;
                if entry.locked {
                    return Err(fail(t("Protected section locked")));
                }
                (Some(entry.overview.clone()), Some(vault.details(id)?))
            }
            None => (None, None),
        };
        let kind = match &original {
            Some(overview) => overview.kind,
            None => parse_kind(&input.kind)?,
        };
        let (overview, details) = build(kind, &input, original, old)?;
        let id = match existing {
            Some(id) => {
                vault.update(id, overview, Some(&details))?;
                id
            }
            None => vault.add(overview, &details)?,
        };
        Ok(id.to_string())
    })
}

/// The overview and details the form makes, from the item as it was (`None` for a new one).
pub(crate) fn build(kind: ItemKind, input: &ItemInput, original: Option<Overview>, old: Option<Details>) -> Result<(Overview, Details)> {
    let has_spec = |key: &str| kinds::specs(kind).iter().any(|spec| spec.key == key);
    let mut title = input.title.trim().to_owned();
    let mut urls: Vec<String> = input
        .urls
        .iter()
        .flat_map(|url| url.split([',', ' ']))
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .map(str::to_owned)
        .collect();
    // A kind with no address field keeps none (others keep what they came with, as on desktop).
    if kind.has_values() && !has_spec(kinds::URL) {
        urls.clear();
    }
    let collected = if kind.has_values() { Some(collect_values(kind, input)?) } else { None };
    let custom = custom_fields(input)?;
    let card_number = Zeroizing::new(input.card.number.trim().to_owned());
    if title.is_empty() {
        title = urls.first().map(|url| site_name(url)).unwrap_or_default();
    }
    if title.is_empty()
        && let Some(collected) = &collected
    {
        title = collected.title.clone();
    }
    if title.is_empty() && kind == ItemKind::Card {
        title = cards::suggested_title(&card_number).unwrap_or_default();
    }
    if title.is_empty() {
        return Err(fail(t("Enter a title.")));
    }

    let totp_text = input.totp.trim();
    let totp = if totp_text.is_empty() {
        None
    } else if totp_text.to_lowercase().starts_with("otpauth://") {
        Some(Totp::from_uri(totp_text)?)
    } else {
        Some(Totp::from_secret(totp_text)?)
    };
    if kind == ItemKind::Authenticator && totp.is_none() {
        return Err(fail(t("Enter an otpauth:// link or secret key for the Authenticator.")));
    }

    let (old_password, old_history, old_codes, kept, old_card_extra, old_identity_extra) = match old {
        Some(details) => {
            let Details {
                password,
                password_history,
                backup_codes,
                values,
                files,
                extra,
                card,
                identity,
                ..
            } = details;
            (
                password,
                password_history,
                backup_codes,
                Details { values, files, extra, ..Details::default() },
                card.map(|card| card.extra).unwrap_or_default(),
                identity.map(|identity| identity.extra).unwrap_or_default(),
            )
        }
        None => Default::default(),
    };
    let Details { values: mut kept_values, files: kept_files, extra: kept_extra, .. } = kept;

    let mut details = Details::default();
    let mut overview = original.unwrap_or_else(|| Overview::new(kind, ""));
    overview.title = title;
    // Moved to another site: the old site's icon no longer fits.
    let first_host = |urls: &[String]| urls.first().map(|url| host_of(url));
    if first_host(&overview.urls) != first_host(&urls) {
        overview.set_icon(None);
    }
    overview.urls = urls;
    overview.has_totp = totp.is_some();
    overview.tags = tidy_tags(&input.tags);
    overview.favorite = input.favorite;
    details.notes = secret(&input.notes);
    // Only logins and authenticators edit them; any other kind keeps what it came with.
    details.backup_codes = if matches!(kind, ItemKind::Login | ItemKind::Authenticator) {
        BackupCode::parse(&Zeroizing::new(input.backup_codes.trim().to_owned()), &old_codes)
    } else {
        old_codes
    };
    match kind {
        ItemKind::Login => {
            UrlMatch::from_key(input.url_match.trim()).unwrap_or_default().stamp(&mut overview.extra);
            overview.set_autofill(input.autofill);
            overview.apps = input
                .apps
                .iter()
                .filter_map(|link| {
                    let platform = platform_of(&link.platform)?;
                    let id = link.id.trim();
                    (!id.is_empty()).then(|| AppLink {
                        platform,
                        id: id.to_owned(),
                        title: if platform.has_windows() { link.title.trim().to_owned() } else { String::new() },
                        name: link.name.trim().to_owned(),
                    })
                })
                .collect();
            let username = input.username.trim().to_owned();
            overview.subtitle = username.clone();
            details.username = secret(&username);
            take_password(&mut details, &input.password, old_password, old_history);
        }
        ItemKind::Other => {
            let username = input.username.trim().to_owned();
            overview.subtitle = username.clone();
            details.username = secret(&username);
            take_password(&mut details, &input.password, old_password, old_history);
        }
        kind if kind.has_values() => {
            if has_spec(kinds::USERNAME) {
                details.username = secret(&input.username);
            }
            if has_spec(kinds::PASSWORD) {
                take_password(&mut details, &input.password, old_password, old_history);
            }
            // Values of the kind that were emptied go; anything else stays as it was.
            for key in kinds::specs(kind).iter().map(|spec| spec.key).chain(kinds::DERIVED.iter().copied()) {
                kept_values.remove(key);
            }
            details.values = std::mem::take(&mut kept_values);
            if let Some(collected) = collected {
                overview.subtitle = collected.subtitle;
                if let Some(username) = collected.username {
                    details.username = Some(SecretString::from_string(username));
                }
                if kind == ItemKind::Certificate {
                    kinds::stamp_cert_expiry(&mut overview.extra, collected.expires);
                }
                for (key, value) in collected.values {
                    details.values.insert(key.to_owned(), value);
                }
            }
        }
        ItemKind::Authenticator => {
            overview.subtitle = input.account.trim().to_owned();
        }
        ItemKind::Card => {
            let card = &input.card;
            // Kept in its printed groups, whatever spacing it was typed with.
            let number = cards::format(&card_number);
            let digits = cards::digits(&number);
            let expiry = card.expiry.trim();
            if !expiry.is_empty() && cards::parse_expiry(expiry).is_none() {
                return Err(fail(t("Enter the expiration date as MM/YY, for example 08/29.")));
            }
            if let Some(cvv) = secret(&card.cvv)
                && cvv.len() < 3
            {
                return Err(fail(t("The security code must be 3 or 4 digits.")));
            }
            cards::stamp_expiry(&mut overview.extra, expiry);
            overview.subtitle = if digits.len() >= 4 { format!("•••• {}", &digits[digits.len() - 4..]) } else { String::new() };
            let mut info = cards::lookup(&number);
            info.kind = card.kind.as_deref().and_then(cards::Kind::from_key).or(info.kind);
            info.virtual_only = card.virtual_card.unwrap_or(info.virtual_only);
            cards::stamp(&mut overview.extra, &info);
            details.card = Some(Card {
                holder: secret(&card.holder),
                number: (!number.is_empty()).then(|| SecretString::from_string(number)),
                expiry: secret(expiry),
                cvv: secret(&card.cvv),
                pin: secret(&card.pin),
                brand: info.network.map(|network| network.name().to_owned()),
                extra: old_card_extra,
            });
        }
        ItemKind::Identity => {
            let identity = &input.identity;
            overview.subtitle = identity.email.trim().to_owned();
            details.identity = Some(Identity {
                full_name: secret(&identity.full_name),
                email: secret(&identity.email),
                phone: secret(&identity.phone),
                address: secret(&identity.address),
                city: secret(&identity.city),
                postal_code: secret(&identity.postal_code),
                country: secret(&identity.country),
                birth_date: secret(&identity.birth_date),
                national_id: secret(&identity.national_id),
                extra: old_identity_extra,
            });
        }
        _ => {}
    }
    details.totp = totp;
    details.fields = custom;
    details.extra = kept_extra;
    details.files = kept_files;
    if !kind.has_values() {
        details.values = kept_values;
    }
    Ok((overview, details))
}
