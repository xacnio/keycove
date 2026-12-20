//! Adding and editing items: the form every app's editor fills, and the one way it becomes an
//! item.
//!
//! The rule that matters most: **building starts from the original item and overwrites only
//! what the form owns**. A field the kind's form does not show (an identity's extra data, a
//! note's backup codes, an imported card's unknown values, a login's `extra`) is written back as
//! it was. The desktop used to start from an empty item and lost an imported identity's birth
//! date and ID number, a card's and identity's `extra` and the backup codes of every kind but
//! logins and authenticators.
//!
//! What a form owns is the kind's [`parts`] (the fields its editor shows, in order), plus what
//! every form has: title, notes, tags, favourite, renewal reminder and the person's own fields;
//! for logins also the address setting, the autofill switch and the app links.
//!
//! Start a form with [`ItemForm::new`] or [`form_of`], change what the screen changed, then
//! [`build`] it. Values are trimmed here, once: the apps pass what was typed.

use crate::SecretString;
use crate::apps::AppLink;
use crate::cards;
use crate::kinds::{self, Spec, Style};
use crate::model::{BackupCode, Card, CustomField, Details, FieldKind, Identity, ItemKind, Overview, PastPassword, UrlMatch, host_of, site_name};
use crate::organize::clean_tags;
use crate::totp::Totp;
use keycove_i18n::{t, tr};
use std::collections::BTreeMap;
use zeroize::{Zeroize, Zeroizing};

// ---- What each kind's form shows ----

/// One field of an editor, in the order the editors ask for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Title,
    Username,
    Password,
    Url,
    Totp,
    BackupCodes,
    Notes,
    /// An authenticator's account (its subtitle).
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
    BirthDate,
    NationalId,
    /// One of the named values of a server, SSH key, wallet… (see [`crate::kinds`]).
    Value(&'static str),
}

impl Part {
    /// Where the value sits in a form, as the phones address it: `title`, `url` (the address
    /// list), `card.number`, `identity.birth_date`, `value.host`…
    pub fn key(self) -> String {
        match self {
            Part::Title => "title".into(),
            Part::Username => "username".into(),
            Part::Password => "password".into(),
            Part::Url => "url".into(),
            Part::Totp => "totp".into(),
            Part::BackupCodes => "backup_codes".into(),
            Part::Notes => "notes".into(),
            Part::Account => "account".into(),
            Part::Holder => "card.holder".into(),
            Part::Number => "card.number".into(),
            Part::Expiry => "card.expiry".into(),
            Part::Cvv => "card.cvv".into(),
            Part::Pin => "card.pin".into(),
            Part::FullName => "identity.full_name".into(),
            Part::Email => "identity.email".into(),
            Part::Phone => "identity.phone".into(),
            Part::Address => "identity.address".into(),
            Part::City => "identity.city".into(),
            Part::PostalCode => "identity.postal_code".into(),
            Part::Country => "identity.country".into(),
            Part::BirthDate => "identity.birth_date".into(),
            Part::NationalId => "identity.national_id".into(),
            Part::Value(key) => format!("value.{key}"),
        }
    }
}

/// The fields of a kind's editor, in order. The person's own fields go before the last one
/// (notes), which closes every form.
pub fn parts(kind: ItemKind) -> Vec<Part> {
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
            Part::BirthDate,
            Part::NationalId,
            Part::Notes,
        ],
        _ => &[Part::Title, Part::Notes],
    };
    parts.to_vec()
}

/// Whether the kind's form shows the field.
pub fn uses(kind: ItemKind, part: Part) -> bool {
    parts(kind).contains(&part)
}

/// Whether items of the kind open in the editor. Passkeys and documents are made elsewhere
/// (a site, an import) and only shown.
pub fn editable(kind: ItemKind) -> bool {
    !matches!(kind, ItemKind::Passkey | ItemKind::Document)
}

// ---- The form ----

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardForm {
    pub holder: String,
    /// Any spacing; saved in its printed groups.
    pub number: String,
    /// `MM/YY`.
    pub expiry: String,
    pub cvv: String,
    pub pin: String,
    /// The person's correction of what the number says (`None`: as the number says).
    pub kind: Option<cards::Kind>,
    /// The person's correction of the virtual flag (`None`: as the number says).
    pub virtual_card: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IdentityForm {
    pub full_name: String,
    pub email: String,
    pub phone: String,
    pub address: String,
    pub city: String,
    pub postal_code: String,
    pub country: String,
    pub birth_date: String,
    pub national_id: String,
}

/// One of the person's own fields as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldForm {
    pub name: String,
    pub value: String,
    pub kind: FieldKind,
}

/// Everything an editor of any kind holds. Wiped when dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemForm {
    /// The kind of a new item; an existing item keeps its own.
    pub kind: ItemKind,
    /// Empty: worked out on saving (the site, the card's bank, the server's host…).
    pub title: String,
    pub username: String,
    pub password: String,
    /// Web addresses; an entry may also hold several split by commas or white space.
    pub urls: Vec<String>,
    /// An `otpauth://` link or a base32 secret; empty: none.
    pub totp: String,
    /// The two-factor backup codes, one a line. Codes still there keep their "used" mark.
    pub backup_codes: String,
    pub notes: String,
    /// An authenticator's account (what its list shows under the title).
    pub account: String,
    pub card: CardForm,
    pub identity: IdentityForm,
    /// The named values of the technical kinds by key; a choice holds its option's key.
    pub values: BTreeMap<String, String>,
    pub custom_fields: Vec<FieldForm>,
    pub tags: Vec<String>,
    /// How narrowly the browser matches a login's addresses.
    pub url_match: UrlMatch,
    /// The browser fills this login by itself when its page opens.
    pub autofill: bool,
    pub apps: Vec<AppLink>,
    pub favorite: bool,
    /// Every how many days the item asks to be renewed; `None`: no reminder.
    pub renew_every_days: Option<u32>,
}

impl Drop for ItemForm {
    fn drop(&mut self) {
        self.username.zeroize();
        self.password.zeroize();
        self.totp.zeroize();
        self.backup_codes.zeroize();
        self.notes.zeroize();
        for text in [&mut self.card.holder, &mut self.card.number, &mut self.card.expiry, &mut self.card.cvv, &mut self.card.pin] {
            text.zeroize();
        }
        let identity = &mut self.identity;
        for text in [
            &mut identity.full_name,
            &mut identity.email,
            &mut identity.phone,
            &mut identity.address,
            &mut identity.city,
            &mut identity.postal_code,
            &mut identity.country,
            &mut identity.birth_date,
            &mut identity.national_id,
        ] {
            text.zeroize();
        }
        for value in self.values.values_mut() {
            value.zeroize();
        }
        for field in &mut self.custom_fields {
            field.value.zeroize();
        }
    }
}

impl ItemForm {
    /// An empty form for a new item of a kind, its choices on their first option.
    pub fn new(kind: ItemKind) -> Self {
        Self {
            kind,
            title: String::new(),
            username: String::new(),
            password: String::new(),
            urls: Vec::new(),
            totp: String::new(),
            backup_codes: String::new(),
            notes: String::new(),
            account: String::new(),
            card: CardForm::default(),
            identity: IdentityForm::default(),
            values: kinds::specs(kind)
                .iter()
                .filter(|spec| matches!(spec.style, Style::Choice(_)))
                .map(|spec| (spec.key.to_owned(), kinds::default_choice(spec).to_owned()))
                .collect(),
            custom_fields: Vec::new(),
            tags: Vec::new(),
            url_match: UrlMatch::Domain,
            autofill: true,
            apps: Vec::new(),
            favorite: false,
            renew_every_days: None,
        }
    }

    /// A named value as typed, empty when there is none.
    pub fn value(&self, key: &str) -> &str {
        self.values.get(key).map_or("", String::as_str)
    }

    /// The option picked for one of the kind's choices, or its first.
    pub fn choice(&self, key: &str) -> &'static str {
        choice_in(self.kind, self, key)
    }
}

/// The option picked for one of `kind`'s choices, or its first.
fn choice_in(kind: ItemKind, form: &ItemForm, key: &str) -> &'static str {
    let Some(spec) = spec_of(kind, key) else {
        return "";
    };
    let Style::Choice(options) = spec.style else {
        return "";
    };
    let picked = form.value(key).trim();
    options
        .iter()
        .find(|(option, _)| *option == picked)
        .map_or_else(|| kinds::default_choice(spec), |(option, _)| option)
}

fn spec_of(kind: ItemKind, key: &str) -> Option<&'static Spec> {
    kinds::specs(kind).iter().find(|spec| spec.key == key)
}

fn expose(value: &Option<SecretString>) -> String {
    value.as_ref().map(|value| value.expose().to_owned()).unwrap_or_default()
}

/// The form of an item, filled: what the editor opens with.
pub fn form_of(overview: &Overview, details: &Details) -> ItemForm {
    let kind = overview.kind;
    let mut form = ItemForm::new(kind);
    form.values.clear();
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
            form.values.insert(spec.key.to_owned(), value.to_owned());
        }
    }
    if let Some(card) = &details.card {
        // Corrections are kept only where they differ from what the number says.
        let info = cards::lookup(&expose(&card.number));
        form.card = CardForm {
            holder: expose(&card.holder),
            number: expose(&card.number),
            expiry: expose(&card.expiry),
            cvv: expose(&card.cvv),
            pin: expose(&card.pin),
            kind: cards::stamped_kind(&overview.extra).filter(|kind| Some(*kind) != info.kind),
            virtual_card: cards::stamped_virtual(&overview.extra).filter(|on| *on != info.virtual_only),
        };
    }
    if let Some(identity) = &details.identity {
        form.identity = IdentityForm {
            full_name: expose(&identity.full_name),
            email: expose(&identity.email),
            phone: expose(&identity.phone),
            address: expose(&identity.address),
            city: expose(&identity.city),
            postal_code: expose(&identity.postal_code),
            country: expose(&identity.country),
            birth_date: expose(&identity.birth_date),
            national_id: expose(&identity.national_id),
        };
    }
    form.title = overview.title.clone();
    form.username = expose(&details.username);
    form.password = expose(&details.password);
    form.urls = overview.urls.clone();
    form.totp = details.totp.as_ref().map(|totp| totp.link(&overview.title).to_string()).unwrap_or_default();
    form.backup_codes = BackupCode::text(&details.backup_codes).to_string();
    form.notes = expose(&details.notes);
    form.account = if kind == ItemKind::Authenticator { overview.subtitle.clone() } else { String::new() };
    form.custom_fields = details
        .fields
        .iter()
        .map(|field| FieldForm {
            name: field.name.clone(),
            value: field.value.expose().to_owned(),
            kind: field.kind,
        })
        .collect();
    form.tags = clean_tags(&overview.tags);
    form.url_match = UrlMatch::of(overview);
    form.autofill = overview.autofill();
    form.apps = overview.apps.clone();
    form.favorite = overview.favorite;
    form.renew_every_days = overview.renew_every_days();
    form
}

/// A new item's form moved to another kind (picked after typing): the title, notes, own fields,
/// tags and renewal stay, and the username, password and addresses when the new kind has them.
/// Everything else starts as the new kind's empty form.
pub fn switch_kind(form: &ItemForm, kind: ItemKind) -> ItemForm {
    let mut next = ItemForm::new(kind);
    next.title = form.title.clone();
    next.notes = form.notes.clone();
    next.custom_fields = form.custom_fields.clone();
    next.tags = form.tags.clone();
    next.renew_every_days = form.renew_every_days;
    let parts = parts(kind);
    if parts.contains(&Part::Username) {
        next.username = form.username.clone();
    }
    if parts.contains(&Part::Password) {
        next.password = form.password.clone();
    }
    if parts.contains(&Part::Url) {
        next.urls = form.urls.clone();
    }
    next
}

/// A new login for a site the vault already has ("add another account"): the name its logins
/// share (see [`crate::model::site_group_name`]) and the first address one of them has, or
/// `https://` and the site.
pub fn prefill_for_site<'a>(site: &str, logins: impl IntoIterator<Item = &'a Overview>) -> ItemForm {
    let logins: Vec<&Overview> = logins.into_iter().collect();
    let mut form = ItemForm::new(ItemKind::Login);
    form.title = crate::model::site_group_name(site, logins.iter().map(|login| login.title.as_str()));
    let url = logins.iter().find_map(|login| login.urls.first().cloned());
    form.urls = vec![url.unwrap_or_else(|| format!("https://{site}"))];
    form
}

/// The addresses as kept: split at commas and white space, empty ones left out.
pub fn split_urls<S: AsRef<str>>(urls: &[S]) -> Vec<String> {
    urls.iter()
        .flat_map(|url| url.as_ref().split(|c: char| c == ',' || c.is_whitespace()).map(str::to_owned).collect::<Vec<_>>())
        .filter(|url| !url.is_empty())
        .collect()
}

/// What saving would make of the form's lists, so two forms can be compared ("unsaved
/// changes?") and a screen shows what is kept: addresses split and trimmed, tags cleaned,
/// a card number's digits (any spacing; ASCII digits only), the person's empty fields dropped.
pub fn tidy(form: &mut ItemForm) {
    form.urls = split_urls(&form.urls);
    form.tags = clean_tags(&form.tags);
    let digits = cards::digits(&form.card.number);
    form.card.number.zeroize();
    form.card.number = digits;
    form.custom_fields.retain(|field| !field.name.trim().is_empty() || !field.value.trim().is_empty());
}

/// What is wrong with one of the person's own fields, in words to show under it:
/// `"Website: a web address can’t contain spaces."`. A field without a name is called by its
/// kind. `None` when it is fine (and when it is empty).
pub fn check_field(kind: FieldKind, name: &str, value: &str) -> Option<String> {
    let problem = kind.check(value)?;
    let name = name.trim();
    let name = if name.is_empty() { kind.label() } else { name };
    Some(tr!("{name}: {problem}.", name, problem))
}

// ---- Saving ----

/// Why a form can't be saved, in words for the person, and the field to point at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormError {
    /// The [`Part::key`] of the field (`title`, `totp`, `card.expiry`, `value.port`…) or
    /// `field.<n>` for the person's n-th own field.
    pub key: String,
    pub message: String,
}

impl FormError {
    fn new(key: impl Into<String>, message: impl Into<String>) -> Self {
        Self { key: key.into(), message: message.into() }
    }
}

impl std::fmt::Display for FormError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for FormError {}

fn secret(text: &str) -> Option<SecretString> {
    let text = text.trim();
    (!text.is_empty()).then(|| SecretString::new(text))
}

/// Several lines as kept: each without trailing spaces, the whole without blank ends.
fn block(text: &str) -> String {
    text.lines().map(str::trim_end).collect::<Vec<_>>().join("\n").trim().to_owned()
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

/// The named values as typed, with what the list shows under the title and a title to fall
/// back on.
fn collect_values(kind: ItemKind, form: &ItemForm) -> Result<Collected, FormError> {
    let protocol = choice_in(kind, form, "protocol");
    let mut values: Vec<(&'static str, SecretString)> = Vec::new();
    for spec in kinds::specs(kind) {
        if matches!(spec.key, kinds::USERNAME | kinds::PASSWORD | kinds::URL) || !kinds::applies(spec.key, protocol) {
            continue;
        }
        let value = Zeroizing::new(match spec.style {
            Style::Choice(_) => choice_in(kind, form, spec.key).to_owned(),
            style if style.multiline() => block(form.value(spec.key)),
            _ => form.value(spec.key).trim().to_owned(),
        });
        if spec.key == "port" && !value.is_empty() && !value.parse::<u16>().is_ok_and(|port| port > 0) {
            return Err(FormError::new("value.port", t("Port must be a number from 1 to 65535.")));
        }
        if !value.is_empty() {
            values.push((spec.key, SecretString::new(&value)));
        }
    }
    let mut derived: Vec<(&'static str, SecretString)> = Vec::new();
    let value = |key: &str| values.iter().find(|(k, _)| *k == key).map_or("", |(_, value)| value.expose());
    let username = form.username.trim().to_owned();
    let password = Zeroizing::new(form.password.trim().to_owned());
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
                    return Err(FormError::new("password", keycove_ssh::KeyError::WrongPassphrase.to_string()));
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
                Err(kinds::NotJson) => {
                    return Err(FormError::new("value.json", t("Couldn’t read the JSON key file. Paste the entire file or load it from disk.")));
                }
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
            let read = keycove_cert::prepare(value("certificate"), value("chain"), value("private_key"), &password)
                .map_err(|error| FormError::new("value.certificate", error))?;
            expires = Some(read.not_after);
            derived.push(("certificate", SecretString::from_string(read.leaf)));
            derived.push(("chain", SecretString::from_string(read.chain)));
            (read.subtitle, read.title)
        }
        ItemKind::Wifi => {
            let security = spec_of(kind, "security").map_or("", |spec| kinds::choice_label(spec, value("security")));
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
fn custom_fields(form: &ItemForm) -> Result<Vec<CustomField>, FormError> {
    let mut fields = Vec::new();
    for (index, row) in form.custom_fields.iter().enumerate() {
        let name = row.name.trim().to_owned();
        let value = Zeroizing::new(if row.kind.multiline() { row.value.trim_end().to_owned() } else { row.value.trim().to_owned() });
        if name.is_empty() && value.is_empty() {
            continue;
        }
        if let Some(problem) = check_field(row.kind, &name, &value) {
            return Err(FormError::new(format!("field.{index}"), problem));
        }
        fields.push(CustomField {
            name: if name.is_empty() { row.kind.label().to_owned() } else { name },
            value: SecretString::new(&value),
            kind: row.kind,
        });
    }
    Ok(fields)
}

/// A login's apps as kept: those naming an app, trimmed; the window title only on desktops.
fn tidy_apps(apps: &[AppLink]) -> Vec<AppLink> {
    apps.iter()
        .filter_map(|link| {
            let id = link.id.trim();
            (!id.is_empty()).then(|| AppLink {
                platform: link.platform,
                id: id.to_owned(),
                title: if link.platform.has_windows() { link.title.trim().to_owned() } else { String::new() },
                name: link.name.trim().to_owned(),
            })
        })
        .collect()
}

/// The new password, with the one it replaces added to the end of the history.
fn take_password(details: &mut Details, typed: &str) {
    let old = details.password.take();
    details.password = secret(typed);
    if let Some(old) = old
        && details.password.as_ref() != Some(&old)
    {
        details.password_history.push(PastPassword {
            password: old,
            replaced_at: crate::now_ms(),
        });
    }
}

/// The TOTP the form holds: the original's untouched when its link was left as shown (so an
/// issuer the title stood in for is not written into it), otherwise what was typed.
fn totp_of(form: &ItemForm, original: Option<(&Overview, &Details)>) -> Result<Option<Totp>, FormError> {
    let text = Zeroizing::new(form.totp.trim().to_owned());
    if text.is_empty() {
        return Ok(None);
    }
    if let Some((overview, details)) = original
        && let Some(totp) = &details.totp
        && *totp.link(&overview.title) == *text
    {
        return Ok(Some(totp.duplicate()));
    }
    let read = if text.to_lowercase().starts_with("otpauth://") { Totp::from_uri(&text) } else { Totp::from_secret(&text) };
    read.map(Some).map_err(|error| FormError::new("totp", error.to_string()))
}

/// The item the form makes. `original` is the item as it was (`None` for a new one): everything
/// the form does not own is taken from it unchanged, and an existing item keeps its kind. The
/// error names the field and says what is wrong (an empty title, a bad TOTP, a port out of
/// range…).
pub fn build(form: &ItemForm, original: Option<(&Overview, &Details)>) -> Result<(Overview, Details), FormError> {
    let kind = original.map_or(form.kind, |(overview, _)| overview.kind);
    let parts = parts(kind);
    let has = |part: Part| parts.contains(&part);
    let mut overview = original.map_or_else(|| Overview::new(kind, ""), |(overview, _)| overview.clone());
    let mut details = original.map_or_else(Details::default, |(_, details)| details.duplicate());

    let urls = if has(Part::Url) { split_urls(&form.urls) } else { overview.urls.clone() };
    let collected = if kind.has_values() { Some(collect_values(kind, form)?) } else { None };
    let custom = custom_fields(form)?;
    let card_number = Zeroizing::new(cards::format(form.card.number.trim()));

    let mut title = form.title.trim().to_owned();
    if title.is_empty() && has(Part::Url) {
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
        return Err(FormError::new("title", t("Enter a title.")));
    }

    if has(Part::Totp) {
        details.totp = totp_of(form, original)?;
        if kind == ItemKind::Authenticator && details.totp.is_none() {
            return Err(FormError::new("totp", t("Enter an otpauth:// link or secret key for the Authenticator.")));
        }
    }

    overview.title = title;
    // Moved to another site: the old site's icon no longer fits.
    let first_host = |urls: &[String]| urls.first().map(|url| host_of(url));
    if first_host(&overview.urls) != first_host(&urls) {
        overview.set_icon(None);
    }
    overview.urls = urls;
    overview.tags = clean_tags(&form.tags);
    overview.favorite = form.favorite;
    overview.set_renew_every_days(form.renew_every_days);
    details.notes = secret(&form.notes);
    details.fields = custom;
    if has(Part::BackupCodes) {
        let text = Zeroizing::new(form.backup_codes.trim().to_owned());
        details.backup_codes = BackupCode::parse(&text, &details.backup_codes);
    }
    if has(Part::Username) {
        details.username = secret(&form.username);
    }
    if has(Part::Password) {
        take_password(&mut details, &form.password);
    }

    match kind {
        ItemKind::Login | ItemKind::Other => {
            overview.subtitle = form.username.trim().to_owned();
            if kind == ItemKind::Login {
                form.url_match.stamp(&mut overview.extra);
                overview.set_autofill(form.autofill);
                overview.apps = tidy_apps(&form.apps);
            }
        }
        ItemKind::Authenticator => overview.subtitle = form.account.trim().to_owned(),
        ItemKind::Card => {
            let card = &form.card;
            let digits = cards::digits(&card_number);
            let expiry = card.expiry.trim();
            if !expiry.is_empty() && cards::parse_expiry(expiry).is_none() {
                return Err(FormError::new("card.expiry", t("Enter the expiration date as MM/YY, for example 08/29.")));
            }
            if let Some(cvv) = secret(&card.cvv)
                && cvv.len() < 3
            {
                return Err(FormError::new("card.cvv", t("The security code must be 3 or 4 digits.")));
            }
            cards::stamp_expiry(&mut overview.extra, expiry);
            overview.subtitle = if digits.len() >= 4 { format!("•••• {}", &digits[digits.len() - 4..]) } else { String::new() };
            let mut info = cards::lookup(&card_number);
            info.kind = card.kind.or(info.kind);
            info.virtual_only = card.virtual_card.unwrap_or(info.virtual_only);
            cards::stamp(&mut overview.extra, &info);
            let extra = details.card.take().map(|card| card.extra).unwrap_or_default();
            details.card = Some(Card {
                holder: secret(&card.holder),
                number: (!card_number.is_empty()).then(|| SecretString::new(&card_number)),
                expiry: secret(expiry),
                cvv: secret(&card.cvv),
                pin: secret(&card.pin),
                brand: info.network.map(|network| network.name().to_owned()),
                extra,
            });
        }
        ItemKind::Identity => {
            let identity = &form.identity;
            overview.subtitle = identity.email.trim().to_owned();
            let extra = details.identity.take().map(|identity| identity.extra).unwrap_or_default();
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
                extra,
            });
        }
        _ => {}
    }
    if let Some(collected) = collected {
        // Values of the kind that were emptied go; anything else stays as it was.
        for key in kinds::specs(kind).iter().map(|spec| spec.key).chain(kinds::DERIVED.iter().copied()) {
            details.values.remove(key);
        }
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
    overview.has_totp = details.totp.is_some();
    Ok((overview, details))
}

#[cfg(test)]
mod tests;
