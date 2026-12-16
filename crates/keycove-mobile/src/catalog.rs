//! What the phone app needs to draw every kind's form and detail view the way the desktop does:
//! the kinds, the fields of each kind's editor in order, the kinds of custom fields, the
//! platforms an app link can name.

use crate::{kind_key, parse_kind};
use keycove_core::apps::Platform;
use keycove_core::kinds::{self, Spec, Style};
use keycove_core::model::{FieldKind, ItemKind};
use keycove_i18n::t;

/// Every kind, the ones a person can add first, in the order the "new item" picker shows them.
pub(crate) const ALL_KINDS: [ItemKind; 15] = [
    ItemKind::Login,
    ItemKind::Authenticator,
    ItemKind::Card,
    ItemKind::Identity,
    ItemKind::Note,
    ItemKind::Other,
    ItemKind::Server,
    ItemKind::SshKey,
    ItemKind::Wallet,
    ItemKind::ApiKey,
    ItemKind::License,
    ItemKind::Wifi,
    ItemKind::Certificate,
    ItemKind::Passkey,
    ItemKind::Document,
];

#[derive(Debug, Clone, uniffi::Record)]
pub struct ChoiceOption {
    /// What is stored: `ssh`, `wpa`, `no`…
    pub key: String,
    pub label: String,
}

/// One field of a kind's editor, in the order the desktop asks for them.
#[derive(Debug, Clone, uniffi::Record)]
pub struct EditorField {
    /// Where the value goes in [`crate::items::ItemInput`]: `title`, `username`, `password`,
    /// `url` (the `urls` list), `totp`, `backup_codes`, `notes`, `account`, `card.number`,
    /// `card.holder`, `card.expiry`, `card.cvv`, `card.pin`, `identity.full_name`, …,
    /// `value.<key>` (an entry of `values`).
    pub key: String,
    pub label: String,
    /// The text in the empty field.
    pub hint: String,
    /// `text`, `mono`, `secret`, `block` (several lines), `secret_block`, `choice`.
    pub style: String,
    /// Masked until revealed (with an eye button).
    pub hidden: bool,
    pub multiline: bool,
    /// In the fixed-width font.
    pub mono: bool,
    /// For `choice`: the buttons, the first is the default.
    pub options: Vec<ChoiceOption>,
    /// A "Generate" button (and its options) next to it: the password of every kind but a
    /// certificate.
    pub generate: bool,
    /// A "Load from file" button above it (PEM, key or JSON file; see `key_file_text`).
    pub loads_file: bool,
    /// Shown only while the server's protocol is one of these (a database name); empty: always.
    pub protocols: Vec<String>,
    /// What may be typed, checked as it is typed with `card_input_ok`: `card_number`,
    /// `card_expiry`, `card_cvv`, `card_pin`, `card_holder`; empty: anything.
    pub input: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct KindInfo {
    /// `login`, `card`, `identity`, `note`, `authenticator`, `passkey`, `document`, `server`,
    /// `ssh_key`, `wallet`, `api_key`, `license`, `wifi`, `certificate`, `other`.
    pub kind: String,
    /// One item: "Server".
    pub name: String,
    /// The list: "Servers".
    pub plural: String,
    /// The picker's button: "Wallet".
    pub short: String,
    /// The desktop's icon name for it (`Server`, `Terminal`, `Wallet`…).
    pub glyph: String,
    /// The tile tint of a technical kind (0.0 – 1.0).
    pub hue: f32,
    /// Offered in the "new item" picker (passkeys and documents are not, yet).
    pub addable: bool,
    /// Listed under "Technical" and kept in the protected section once there is one.
    pub technical: bool,
    /// Kept as named values (`ItemInput.values`).
    pub has_values: bool,
    /// The editor's fields in order. The person's own fields go before the last one (notes),
    /// which closes every form.
    pub fields: Vec<EditorField>,
    pub uses_username: bool,
    pub uses_password: bool,
    pub uses_urls: bool,
    pub uses_totp: bool,
    /// Saving fails without a TOTP (authenticators).
    pub requires_totp: bool,
    pub uses_backup_codes: bool,
    pub uses_card: bool,
    pub uses_identity: bool,
    /// The "Account" field (an authenticator's subtitle).
    pub uses_account: bool,
    /// Browser matching, the autofill switch and the app links under the website (logins).
    pub uses_url_match: bool,
    pub uses_autofill: bool,
    pub uses_apps: bool,
    /// Custom fields and notes: every kind.
    pub uses_custom_fields: bool,
    pub uses_notes: bool,
}

/// A field of the desktop editor, before it is described.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Title,
    Username,
    Password,
    Url,
    Totp,
    BackupCodes,
    Notes,
    Account,
    Holder,
    Number,
    Expiry,
    Cvv,
    Pin,
    FullName,
    Email,
    Phone,
    Address,
    City,
    PostalCode,
    Country,
    Value(&'static str),
}

fn spec_of(kind: ItemKind, key: &str) -> Option<&'static Spec> {
    kinds::specs(kind).iter().find(|spec| spec.key == key)
}

fn parts(kind: ItemKind) -> Vec<Part> {
    if kind.has_values() {
        let mut parts = vec![Part::Title];
        parts.extend(kinds::specs(kind).iter().map(|spec| match spec.key {
            kinds::USERNAME => Part::Username,
            kinds::PASSWORD => Part::Password,
            kinds::URL => Part::Url,
            key => Part::Value(key),
        }));
        parts.push(Part::Notes);
        return parts;
    }
    let parts: &[Part] = match kind {
        ItemKind::Login => &[Part::Title, Part::Username, Part::Password, Part::Url, Part::Totp, Part::BackupCodes, Part::Notes],
        ItemKind::Other => &[Part::Title, Part::Username, Part::Password, Part::Url, Part::Notes],
        ItemKind::Authenticator => &[Part::Title, Part::Account, Part::Totp, Part::BackupCodes, Part::Notes],
        // The title comes after the number, which can name the card by itself.
        ItemKind::Card => &[Part::Number, Part::Holder, Part::Expiry, Part::Cvv, Part::Pin, Part::Title, Part::Notes],
        ItemKind::Identity => &[
            Part::Title,
            Part::FullName,
            Part::Email,
            Part::Phone,
            Part::Address,
            Part::City,
            Part::PostalCode,
            Part::Country,
            Part::Notes,
        ],
        _ => &[Part::Title, Part::Notes],
    };
    parts.to_vec()
}

fn style_key(style: Style) -> &'static str {
    match style {
        Style::Text => "text",
        Style::Mono => "mono",
        Style::Secret => "secret",
        Style::Block => "block",
        Style::SecretBlock => "secret_block",
        Style::Choice(_) => "choice",
    }
}

fn describe(kind: ItemKind, part: Part) -> EditorField {
    let spec = match part {
        Part::Username => spec_of(kind, kinds::USERNAME),
        Part::Password => spec_of(kind, kinds::PASSWORD),
        Part::Url => spec_of(kind, kinds::URL),
        Part::Value(key) => spec_of(kind, key),
        _ => None,
    };
    let (key, label, style, input): (String, &str, &str, &str) = match part {
        Part::Title => ("title".into(), t("Title"), "text", ""),
        Part::Username => ("username".into(), t("Username or email"), "text", ""),
        Part::Password => ("password".into(), t("Password"), "secret", ""),
        Part::Url => ("url".into(), t("Website"), "text", ""),
        Part::Totp => ("totp".into(), t("Authenticator (otpauth:// link or secret key)"), "secret", ""),
        Part::BackupCodes => ("backup_codes".into(), t("Backup codes (2FA)"), "block", ""),
        Part::Notes => ("notes".into(), t("Notes"), "block", ""),
        Part::Account => ("account".into(), t("Account"), "text", ""),
        Part::Holder => ("card.holder".into(), t("Cardholder"), "text", "card_holder"),
        Part::Number => ("card.number".into(), t("Card number"), "mono", "card_number"),
        Part::Expiry => ("card.expiry".into(), t("Expiration (MM/YY)"), "text", "card_expiry"),
        Part::Cvv => ("card.cvv".into(), t("Security code"), "secret", "card_cvv"),
        Part::Pin => ("card.pin".into(), "PIN", "secret", "card_pin"),
        Part::FullName => ("identity.full_name".into(), t("Full name"), "text", ""),
        Part::Email => ("identity.email".into(), t("Email"), "text", ""),
        Part::Phone => ("identity.phone".into(), t("Phone"), "text", ""),
        Part::Address => ("identity.address".into(), t("Address"), "text", ""),
        Part::City => ("identity.city".into(), t("City"), "text", ""),
        Part::PostalCode => ("identity.postal_code".into(), t("Postal code"), "text", ""),
        Part::Country => ("identity.country".into(), t("Country"), "text", ""),
        Part::Value(key) => (format!("value.{key}"), key, spec.map_or("text", |spec| style_key(spec.style)), ""),
    };
    let label = spec.map_or(label, |spec| t(spec.label));
    let hint = match (spec, part) {
        (Some(spec), _) if !spec.hint.is_empty() => t(spec.hint),
        (Some(spec), _) => t(spec.label),
        (None, Part::Number) => "0000 0000 0000 0000",
        (None, Part::Expiry) => t("MM/YY"),
        (None, Part::Cvv) => t("3 or 4 digits"),
        (None, Part::Holder) => t("As shown on the card"),
        (None, Part::BackupCodes) => t("Codes from the site, one per line"),
        _ => label,
    };
    let value_style = match part {
        Part::Value(_) => spec.map(|spec| spec.style),
        _ => None,
    };
    let hidden = match value_style {
        Some(style) => style.hidden(),
        None => matches!(part, Part::Password | Part::Cvv | Part::Pin | Part::Totp),
    };
    let multiline = match value_style {
        Some(style) => style.multiline(),
        None => matches!(part, Part::Notes | Part::BackupCodes),
    };
    let mono = match value_style {
        Some(style) => style.mono(),
        None => matches!(part, Part::Totp | Part::BackupCodes | Part::Number | Part::Cvv | Part::Pin),
    };
    let options = match value_style {
        Some(Style::Choice(options)) => options
            .iter()
            .map(|(key, label)| ChoiceOption {
                key: (*key).to_owned(),
                label: t(label).to_owned(),
            })
            .collect(),
        _ => Vec::new(),
    };
    let loads_file = matches!(
        (kind, part),
        (ItemKind::Certificate, Part::Value("certificate" | "private_key" | "chain"))
            | (ItemKind::SshKey, Part::Value("private_key"))
            | (ItemKind::ApiKey, Part::Value("json"))
    );
    let protocols = match part {
        Part::Value(key) if kinds::applies(key, "") != kinds::applies(key, "mysql") => kinds::PROTOCOLS
            .iter()
            .filter(|(protocol, _)| kinds::applies(key, protocol))
            .map(|(protocol, _)| (*protocol).to_owned())
            .collect(),
        _ => Vec::new(),
    };
    EditorField {
        key,
        label: label.to_owned(),
        hint: hint.to_owned(),
        style: style.to_owned(),
        hidden,
        multiline,
        mono,
        options,
        generate: part == Part::Password && kind != ItemKind::Certificate,
        loads_file,
        protocols,
        input: input.to_owned(),
    }
}

pub(crate) fn info_of(kind: ItemKind) -> KindInfo {
    let parts = parts(kind);
    let has = |part: Part| parts.contains(&part);
    KindInfo {
        kind: kind_key(kind),
        name: kinds::name(kind).to_owned(),
        plural: kinds::plural(kind).to_owned(),
        short: kinds::short(kind).to_owned(),
        glyph: kinds::glyph(kind).to_owned(),
        hue: kinds::hue(kind),
        addable: kinds::ADDABLE.contains(&kind),
        technical: kinds::TECHNICAL.contains(&kind),
        has_values: kind.has_values(),
        fields: parts.iter().map(|&part| describe(kind, part)).collect(),
        uses_username: has(Part::Username),
        uses_password: has(Part::Password),
        uses_urls: has(Part::Url),
        uses_totp: has(Part::Totp),
        requires_totp: kind == ItemKind::Authenticator,
        uses_backup_codes: has(Part::BackupCodes),
        uses_card: kind == ItemKind::Card,
        uses_identity: kind == ItemKind::Identity,
        uses_account: has(Part::Account),
        uses_url_match: kind == ItemKind::Login,
        uses_autofill: kind == ItemKind::Login,
        uses_apps: kind == ItemKind::Login,
        uses_custom_fields: true,
        uses_notes: true,
    }
}

/// Every kind, the addable ones first in the picker's order, with its editor's fields.
#[uniffi::export]
pub fn kinds() -> Vec<KindInfo> {
    ALL_KINDS.into_iter().map(info_of).collect()
}

/// One kind (see [`kinds`]); `None` for a key Keycove does not know.
#[uniffi::export]
pub fn kind_info(kind: String) -> Option<KindInfo> {
    parse_kind(&kind).ok().map(info_of)
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FieldKindInfo {
    /// `text`, `hidden`, `multiline`, `multiline_hidden`, `url`, `email`, `phone`.
    pub key: String,
    pub label: String,
    pub hidden: bool,
    pub multiline: bool,
}

pub(crate) fn field_kind_key(kind: FieldKind) -> &'static str {
    match kind {
        FieldKind::Text => "text",
        FieldKind::Hidden => "hidden",
        FieldKind::Multiline => "multiline",
        FieldKind::MultilineHidden => "multiline_hidden",
        FieldKind::Url => "url",
        FieldKind::Email => "email",
        FieldKind::Phone => "phone",
    }
}

pub(crate) fn field_kind_of(key: &str) -> FieldKind {
    FieldKind::ALL.into_iter().find(|kind| field_kind_key(*kind) == key).unwrap_or_default()
}

/// The kinds of the person's own fields, in the order the "add a field" menu lists them.
#[uniffi::export]
pub fn field_kinds() -> Vec<FieldKindInfo> {
    FieldKind::ALL
        .into_iter()
        .map(|kind| FieldKindInfo {
            key: field_kind_key(kind).to_owned(),
            label: kind.label().to_owned(),
            hidden: kind.hidden(),
            multiline: kind.multiline(),
        })
        .collect()
}

/// What is wrong with a custom field's value for its kind (`email`, `url`, `phone`), if anything.
#[uniffi::export]
pub fn check_field_value(kind: String, value: String) -> Option<String> {
    field_kind_of(&kind).check(&value).map(str::to_owned)
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct PlatformInfo {
    /// `windows`, `macos`, `linux`, `android`, `ios`.
    pub key: String,
    pub label: String,
    /// What names an app there ("Package name") and an example ("com.discord").
    pub id_label: String,
    pub id_example: String,
    /// Desktop platforms: an app link can also name a window title.
    pub has_windows: bool,
}

pub(crate) fn platform_key(platform: Platform) -> &'static str {
    match platform {
        Platform::Windows => "windows",
        Platform::Macos => "macos",
        Platform::Linux => "linux",
        Platform::Android => "android",
        Platform::Ios => "ios",
    }
}

pub(crate) fn platform_of(key: &str) -> Option<Platform> {
    Platform::ALL.into_iter().find(|platform| platform_key(*platform) == key)
}

/// The platforms a login's app links can be for, in the desktop's order.
#[uniffi::export]
pub fn platforms() -> Vec<PlatformInfo> {
    Platform::ALL
        .into_iter()
        .map(|platform| {
            let (id_label, id_example) = platform.id_label();
            PlatformInfo {
                key: platform_key(platform).to_owned(),
                label: platform.label().to_owned(),
                id_label: id_label.to_owned(),
                id_example: id_example.to_owned(),
                has_windows: platform.has_windows(),
            }
        })
        .collect()
}

/// The port a server protocol listens on unless told otherwise: the port field's hint.
#[uniffi::export]
pub fn default_port(protocol: String) -> Option<u16> {
    kinds::default_port(&protocol)
}
