// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Item read/save records for the phones over `keycove_core::editor` and `keycove_core::detail`.
//! Saving starts from the stored item, so fields the form doesn't show are kept.

use crate::catalog::{field_kind_key, field_kind_of, platform_key, platform_of};
use crate::tools::{self, CardInfo, CertificateInfo, JsonKeyInfo, SeedCheckInfo, SshKeyInfo};
use crate::{Field, Item, KeycoveError, Result, item_of, kind_key, not_found, parse_id, parse_kind, with_vault};
use keycove_core::apps::AppLink;
use keycove_core::editor::{self, CardForm, FieldForm, FormError, IdentityForm, ItemForm};
use keycove_core::model::UrlMatch;
use keycove_core::totp::{Totp, unix_seconds};
use keycove_core::{Details, ItemId, ItemKind, Overview, UnlockedVault, cards, detail, strength};
use keycove_i18n::t;

#[derive(Debug, Clone, Default, uniffi::Record)]
pub struct CardInput {
    pub holder: String,
    /// Any spacing; saved in printed groups.
    pub number: String,
    /// `MM/YY`.
    pub expiry: String,
    pub cvv: String,
    pub pin: String,
    /// User override: `credit`, `debit`, `prepaid`; `None` follows the number.
    pub kind: Option<String>,
    /// User override of the virtual flag; `None` follows the number.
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
    /// Executable, bundle id or package name.
    pub id: String,
    /// Window title substring (desktop platforms), or empty.
    pub title: String,
    pub name: String,
    /// Android: the app's signing certificate, SHA-256 in hex; empty when unknown.
    #[uniffi(default = "")]
    pub signer: String,
}

/// Editor state for any kind: from [`new_item`] or [`ItemFull::input`], passed to [`save_item`].
#[derive(Debug, Clone, uniffi::Record)]
pub struct ItemInput {
    /// `None` adds a new item.
    pub id: Option<String>,
    /// Ignored for an existing item.
    pub kind: String,
    /// Empty: derived on save (site, card bank, server host…).
    pub title: String,
    pub username: String,
    pub password: String,
    /// An entry may hold several addresses split by commas or spaces.
    pub urls: Vec<String>,
    /// An `otpauth://` link or a base32 secret; empty: none.
    pub totp: String,
    /// One per line. Codes still present keep their "used" mark.
    pub backup_codes: String,
    pub notes: String,
    /// Authenticator subtitle.
    pub account: String,
    pub card: CardInput,
    pub identity: IdentityInput,
    /// Choices hold the option's key.
    pub values: Vec<NamedValue>,
    pub custom_fields: Vec<CustomFieldInput>,
    pub tags: Vec<String>,
    /// `domain`, `host`, `url`.
    pub url_match: String,
    /// Fill automatically when the page opens.
    pub autofill: bool,
    pub apps: Vec<AppLinkInput>,
    pub favorite: bool,
    /// Renewal reminder interval; `None`: no reminder.
    pub renew_every_days: Option<u32>,
}


/// Choices start on their first option.
#[uniffi::export]
pub fn new_item(kind: String) -> Result<ItemInput> {
    Ok(input_of_form(None, &ItemForm::new(parse_kind(&kind)?)))
}

/// New login for a known site ("add another account"): the shared name and first address
/// (`https://` + site when none has one).
#[uniffi::export]
pub fn new_item_for_site(site: String) -> Result<ItemInput> {
    with_vault(|vault| {
        let logins = vault
            .entries()
            .iter()
            .filter(|entry| !entry.locked && entry.overview.active() && keycove_core::site_of(&entry.overview).as_deref() == Some(site.as_str()))
            .map(|entry| &entry.overview);
        Ok(input_of_form(None, &editor::prefill_for_site(&site, logins)))
    })
}

/// Converts a new item's form to another kind. Keeps title, notes, custom fields, tags, renewal,
/// and username, password and addresses when the new kind has them.
#[uniffi::export]
pub fn switch_item_kind(input: ItemInput, kind: String) -> Result<ItemInput> {
    let kind = parse_kind(&kind)?;
    let (id, form) = form_of_input(input)?;
    Ok(input_of_form(id, &editor::switch_kind(&form, kind)))
}

/// Normalized form lists, for "unsaved changes?" comparisons.
#[uniffi::export]
pub fn tidy_item(input: ItemInput) -> Result<ItemInput> {
    let (id, mut form) = form_of_input(input)?;
    editor::tidy(&mut form);
    Ok(input_of_form(id, &form))
}

/// Localized problem with a custom field ("Website: a web address can’t contain spaces.");
/// `None` when fine. [`save_item`] fails with the same text.
#[uniffi::export]
pub fn check_custom_field(kind: String, name: String, value: String) -> Option<String> {
    editor::check_field(field_kind_of(&kind), &name, &value)
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FormProblem {
    /// Editor field key (`title`, `card.expiry`, `value.port`…), or `field.<n>` for a custom field.
    pub key: String,
    /// Localized; the same text [`save_item`] fails with.
    pub message: String,
}

impl From<FormError> for FormProblem {
    fn from(error: FormError) -> Self {
        Self { key: error.key.clone(), message: error.message.clone() }
    }
}

/// What [`save_item`] would refuse; `None` when it would save.
#[uniffi::export]
pub fn item_problem(input: ItemInput) -> Result<Option<FormProblem>> {
    let (id, form) = form_of_input(input)?;
    with_vault(|vault| {
        let original = original_of(vault, id)?;
        Ok(editor::build(&form, original.as_ref().map(|(overview, details)| (overview, details))).err().map(Into::into))
    })
}

fn card_kind_of(key: Option<&str>) -> Option<cards::Kind> {
    key.and_then(cards::Kind::from_key)
}

fn form_of_input(input: ItemInput) -> Result<(Option<ItemId>, ItemForm)> {
    let id = input.id.as_deref().map(parse_id).transpose()?;
    let ItemInput {
        kind,
        title,
        username,
        password,
        urls,
        totp,
        backup_codes,
        notes,
        account,
        card,
        identity,
        values,
        custom_fields,
        tags,
        url_match,
        autofill,
        apps,
        favorite,
        renew_every_days,
        ..
    } = input;
    let mut form = ItemForm::new(parse_kind(&kind)?);
    form.title = title;
    form.username = username;
    form.password = password;
    form.urls = urls;
    form.totp = totp;
    form.backup_codes = backup_codes;
    form.notes = notes;
    form.account = account;
    form.card = CardForm {
        kind: card_kind_of(card.kind.as_deref()),
        virtual_card: card.virtual_card,
        holder: card.holder,
        number: card.number,
        expiry: card.expiry,
        cvv: card.cvv,
        pin: card.pin,
    };
    form.identity = IdentityForm {
        full_name: identity.full_name,
        email: identity.email,
        phone: identity.phone,
        address: identity.address,
        city: identity.city,
        postal_code: identity.postal_code,
        country: identity.country,
        birth_date: identity.birth_date,
        national_id: identity.national_id,
    };
    // Duplicate keys: the last one wins.
    form.values = values.into_iter().map(|value| (value.key, value.value)).collect();
    form.custom_fields = custom_fields
        .into_iter()
        .map(|field| FieldForm { kind: field_kind_of(&field.kind), name: field.name, value: field.value })
        .collect();
    form.tags = tags;
    form.url_match = UrlMatch::from_key(url_match.trim()).unwrap_or_default();
    form.autofill = autofill;
    form.apps = apps
        .into_iter()
        .filter_map(|link| {
            Some(AppLink {
                platform: platform_of(&link.platform)?,
                id: link.id,
                title: link.title,
                name: link.name,
                signer: link.signer,
            })
        })
        .collect();
    form.favorite = favorite;
    form.renew_every_days = renew_every_days;
    Ok((id, form))
}

fn input_of_form(id: Option<ItemId>, form: &ItemForm) -> ItemInput {
    ItemInput {
        id: id.map(|id| id.to_string()),
        kind: kind_key(form.kind),
        title: form.title.clone(),
        username: form.username.clone(),
        password: form.password.clone(),
        urls: form.urls.clone(),
        totp: form.totp.clone(),
        backup_codes: form.backup_codes.clone(),
        notes: form.notes.clone(),
        account: form.account.clone(),
        card: CardInput {
            holder: form.card.holder.clone(),
            number: form.card.number.clone(),
            expiry: form.card.expiry.clone(),
            cvv: form.card.cvv.clone(),
            pin: form.card.pin.clone(),
            kind: form.card.kind.map(|kind| kind.key().to_owned()),
            virtual_card: form.card.virtual_card,
        },
        identity: IdentityInput {
            full_name: form.identity.full_name.clone(),
            email: form.identity.email.clone(),
            phone: form.identity.phone.clone(),
            address: form.identity.address.clone(),
            city: form.identity.city.clone(),
            postal_code: form.identity.postal_code.clone(),
            country: form.identity.country.clone(),
            birth_date: form.identity.birth_date.clone(),
            national_id: form.identity.national_id.clone(),
        },
        // Kind's spec order, as the editor asks.
        values: keycove_core::kinds::specs(form.kind)
            .iter()
            .filter_map(|spec| form.values.get(spec.key).map(|value| (spec.key, value)))
            .chain(form.values.iter().filter(|(key, _)| !keycove_core::kinds::specs(form.kind).iter().any(|spec| spec.key == key.as_str())).map(|(key, value)| (key.as_str(), value)))
            .map(|(key, value)| NamedValue { key: key.to_owned(), value: value.clone() })
            .collect(),
        custom_fields: form
            .custom_fields
            .iter()
            .map(|field| CustomFieldInput {
                name: field.name.clone(),
                value: field.value.clone(),
                kind: field_kind_key(field.kind).to_owned(),
            })
            .collect(),
        tags: form.tags.clone(),
        url_match: form.url_match.key().to_owned(),
        autofill: form.autofill,
        apps: form
            .apps
            .iter()
            .map(|link| AppLinkInput {
                platform: platform_key(link.platform).to_owned(),
                id: link.id.clone(),
                title: link.title.clone(),
                name: link.name.clone(),
                signer: link.signer.clone(),
            })
            .collect(),
        favorite: form.favorite,
        renew_every_days: form.renew_every_days,
    }
}

/// The stored item (`None` when new). Fails for a locked item.
fn original_of(vault: &UnlockedVault, id: Option<ItemId>) -> Result<Option<(Overview, Details)>> {
    let Some(id) = id else { return Ok(None) };
    let entry = vault.entry(id).ok_or_else(not_found)?;
    if entry.locked {
        return Err(KeycoveError::Failed(t("Protected section is locked").into()));
    }
    let overview = entry.overview.clone();
    Ok(Some((overview, vault.details(id)?)))
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct TotpInfo {
    /// The setup link, for a QR code or another app.
    pub uri: String,
    /// Base32.
    pub secret: String,
    pub issuer: Option<String>,
    pub account: Option<String>,
    /// `SHA1`, `SHA256`, `SHA512`.
    pub algorithm: String,
    pub digits: u8,
    pub period: u32,
    pub code: String,
    pub remaining: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct BackupCodeInfo {
    /// For [`crate::set_backup_code_used`].
    pub index: u32,
    pub code: String,
    /// Ms.
    pub used_at: Option<i64>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct PastPasswordInfo {
    pub password: String,
    /// Ms.
    pub replaced_at: i64,
}

/// One item with secrets included.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ItemFull {
    pub item: Item,
    /// Version count ("2 min ago · 3 versions").
    pub revision: i64,
    pub input: ItemInput,
    /// Detail rows in desktop order (see API.md).
    pub rows: Vec<Field>,
    pub totp: Option<TotpInfo>,
    pub backup_codes: Vec<BackupCodeInfo>,
    /// Newest first.
    pub password_history: Vec<PastPasswordInfo>,
    /// 0–4; `None` without a password, and for a wallet's PIN.
    pub password_strength: Option<u8>,
    /// Derived from the number, with user overrides.
    pub card: Option<CardInfo>,
    /// `valid`, `soon`, `expired` for a card with an expiry or a certificate.
    pub expiry: Option<String>,
    /// Command that opens a server.
    pub connection: Option<String>,
    pub ssh: Option<SshKeyInfo>,
    pub certificate: Option<CertificateInfo>,
    /// Certificate plus chain (`fullchain.pem`).
    pub fullchain: Option<String>,
    pub json_key: Option<JsonKeyInfo>,
    /// BIP39 validity of a wallet's recovery phrase.
    pub seed: Option<SeedCheckInfo>,
    /// Wi-Fi join string for a QR code.
    pub wifi_qr: Option<String>,
    /// In the order added.
    pub files: Vec<crate::files::FileInfo>,
    pub renewal: Option<crate::organize::RenewalInfo>,
}


fn expose(value: &Option<keycove_core::SecretString>) -> String {
    value.as_ref().map(|value| value.expose().to_owned()).unwrap_or_default()
}

pub(crate) fn field_of(mut row: detail::Row) -> Field {
    Field {
        key: std::mem::take(&mut row.key),
        label: std::mem::take(&mut row.label),
        value: std::mem::take(&mut row.value),
        display: std::mem::take(&mut row.display),
        hidden: row.hidden,
        style: row.style.to_owned(),
        mono: row.mono,
        copyable: row.copyable,
        group: row.panel.group(),
        panel: row.panel.key().to_owned(),
        secret: row.secret,
        action_uri: row.action_uri.take(),
        save_as: row.save_as.take(),
    }
}

pub(crate) fn rows_of(overview: &Overview, details: &Details) -> Vec<Field> {
    detail::rows(overview, details).into_iter().map(field_of).collect()
}

fn totp_info(totp: &Totp, title: &str) -> Result<TotpInfo> {
    let now = unix_seconds();
    Ok(TotpInfo {
        uri: totp.link(title).to_string(),
        secret: totp.secret.expose().to_owned(),
        issuer: totp.issuer.clone(),
        account: totp.account.clone(),
        algorithm: totp.algorithm.key().to_owned(),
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
        input: input_of_form(Some(parse_id(id)?), &editor::form_of(overview, details)),
        rows: rows_of(overview, details),
        files: details.files.iter().map(Into::into).collect(),
        renewal: keycove_core::organize::renewal(overview, Some(details), keycove_core::now_ms()).map(Into::into),
        totp: details.totp.as_ref().map(|totp| totp_info(totp, &overview.title)).transpose()?,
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
        connection: (kind == ItemKind::Server).then(|| detail::connection(details).command()).flatten(),
        ssh: (kind == ItemKind::SshKey).then(|| tools::ssh_of(details)).flatten(),
        fullchain: certificate
            .as_ref()
            .filter(|info| info.error.is_none())
            .map(|_| keycove_cert::fullchain(details.value("certificate"), details.value("chain"))),
        certificate,
        json_key: (kind == ItemKind::ApiKey).then(|| tools::json_key_of(details.value("json"))).flatten(),
        seed: (kind == ItemKind::Wallet && !details.value("seed").is_empty()).then(|| tools::seed_check(details.value("seed"))),
        wifi_qr: (kind == ItemKind::Wifi).then(|| detail::wifi_qr(details)).flatten(),
    })
}

/// One item whole: form, rows and derived values.
#[uniffi::export]
pub fn item_full(id: String) -> Result<ItemFull> {
    let parsed = parse_id(&id)?;
    with_vault(|vault| {
        let entry = vault.entry(parsed).ok_or_else(not_found)?;
        if entry.locked {
            return Err(KeycoveError::Failed(t("Protected section is locked").into()));
        }
        let (overview, revision) = (entry.overview.clone(), entry.revision);
        let details = vault.details(parsed)?;
        full_of(&parsed.to_string(), &overview, revision, &details)
    })
}

/// Adds or updates an item; returns its id. Starts from the stored item so fields the form
/// doesn't show are kept. Errors are localized (see [`item_problem`] for the field).
#[uniffi::export]
pub fn save_item(input: ItemInput) -> Result<String> {
    let (id, form) = form_of_input(input)?;
    with_vault(|vault| {
        let original = original_of(vault, id)?;
        let (overview, details) = editor::build(&form, original.as_ref().map(|(overview, details)| (overview, details)))
            .map_err(|error| KeycoveError::Failed(error.message))?;
        let id = match id {
            Some(id) => {
                vault.update(id, overview, Some(&details))?;
                id
            }
            None => vault.add(overview, &details)?,
        };
        // Borrow another login's icon on the same host (no network).
        keycove_core::site_icons::borrow(vault, id);
        Ok(id.to_string())
    })
}
