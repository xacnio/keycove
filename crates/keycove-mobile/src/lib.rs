//! The vault for the Keycove phone apps.
//!
//! One vault per app, held here for the whole process: the app's screens, its autofill service
//! and its accessibility service all ask the same unlocked vault, so unlocking once serves all
//! of them until the app locks it. Secrets cross to Kotlin only when one is shown, copied or
//! filled.

use keycove_core::apps::{AppLink, Platform};
use keycove_core::generator::{self, PasswordRules};
use keycove_core::model::{UrlMatch, registrable_domain, site_name as core_site_name};
use keycove_core::totp::{Totp, unix_seconds};
use keycove_core::vault::sync;
use keycove_core::{Details, ItemId, ItemKind, Overview, SecretString, UnlockedVault, Vault, cards, kinds, strength, tint};
use keycove_crypto::{AccountSecretKey, Key, SecretBytes};
use keycove_i18n::{Lang, t};
use std::path::PathBuf;
use std::sync::Mutex;
use zeroize::Zeroize;

mod audit;
mod catalog;
mod cloud_sync;
mod emails;
mod files;
mod items;
mod matching;
mod passkeys;
mod pdf;
mod section;
mod tools;

pub use audit::*;
pub use catalog::*;
pub use cloud_sync::*;
pub use files::*;
pub use items::*;
pub use passkeys::*;
pub use section::*;
pub use tools::*;

uniffi::setup_scaffolding!();

const VAULT_FILE: &str = "vault.keycove";

struct State {
    dir: PathBuf,
    vault: Option<UnlockedVault>,
    /// The key of a vault from Google Drive built next to this one, waiting to take its place
    /// (see [`stage_vault_replacement`]).
    staged: Option<Key>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

#[derive(Debug, uniffi::Error)]
#[uniffi(flat_error)]
pub enum KeycoveError {
    /// The master password or Secret Key is wrong.
    WrongCredentials,
    /// The vault is locked (or there is none yet).
    Locked,
    /// Anything else, already in words for the person.
    Failed(String),
}

impl std::fmt::Display for KeycoveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WrongCredentials => f.write_str(t("Incorrect master password or Secret Key.")),
            Self::Locked => f.write_str(t("Keycove is locked")),
            Self::Failed(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for KeycoveError {}

impl From<keycove_core::Error> for KeycoveError {
    fn from(error: keycove_core::Error) -> Self {
        match error {
            keycove_core::Error::WrongCredentials => Self::WrongCredentials,
            other => Self::Failed(other.to_string()),
        }
    }
}

impl From<keycove_crypto::Error> for KeycoveError {
    fn from(error: keycove_crypto::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

type Result<T> = std::result::Result<T, KeycoveError>;

fn with_state<T>(work: impl FnOnce(&mut State) -> Result<T>) -> Result<T> {
    let mut guard = STATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let state = guard.as_mut().ok_or_else(|| KeycoveError::Failed("Keycove is not started".into()))?;
    work(state)
}

fn with_vault<T>(work: impl FnOnce(&mut UnlockedVault) -> Result<T>) -> Result<T> {
    with_state(|state| state.vault.as_mut().ok_or(KeycoveError::Locked).and_then(work))
}

fn vault_path(state: &State) -> PathBuf {
    state.dir.join(VAULT_FILE)
}

/// Takes the bytes and wipes the caller's copy as it goes out of scope.
fn secret(mut bytes: Vec<u8>) -> SecretBytes {
    let secret = SecretBytes::from_slice(&bytes);
    bytes.zeroize();
    secret
}

fn parse_id(id: &str) -> Result<ItemId> {
    let bytes: Option<Vec<u8>> = (id.len() == 32)
        .then(|| (0..32).step_by(2).map(|at| u8::from_str_radix(&id[at..at + 2], 16).ok()).collect())
        .flatten();
    bytes
        .as_deref()
        .and_then(ItemId::from_slice)
        .ok_or_else(not_found)
}

// ---- Starting, creating, unlocking ----

/// Called once when the process starts: where the vault lives, and the language of the texts
/// that come from here (`en`, `tr`).
#[uniffi::export]
pub fn start(data_dir: String, language: String) {
    keycove_i18n::set(Lang::from_code(&language).unwrap_or(Lang::En));
    let mut guard = STATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    match guard.as_mut() {
        Some(state) => state.dir = PathBuf::from(data_dir),
        None => {
            *guard = Some(State {
                dir: PathBuf::from(data_dir),
                vault: None,
                staged: None,
            })
        }
    }
}

#[uniffi::export]
pub fn has_vault() -> bool {
    with_state(|state| Ok(vault_path(state).exists())).unwrap_or(false)
}

#[uniffi::export]
pub fn is_unlocked() -> bool {
    with_state(|state| Ok(state.vault.is_some())).unwrap_or(false)
}

/// The vault's id, to tell whether stored unlock material belongs to this vault.
#[uniffi::export]
pub fn vault_id() -> Option<String> {
    with_state(|state| {
        if let Some(vault) = &state.vault {
            return Ok(Some(vault.header().vault_id.to_string()));
        }
        let path = vault_path(state);
        if !path.exists() {
            return Ok(None);
        }
        Ok(Some(Vault::open(&path)?.header().vault_id.to_string()))
    })
    .ok()
    .flatten()
}

/// Makes a new vault and leaves it unlocked. Returns the Secret Key, to show once and keep.
#[uniffi::export]
pub fn create_vault(password: Vec<u8>) -> Result<String> {
    let password = secret(password);
    with_state(|state| {
        std::fs::create_dir_all(&state.dir).map_err(|error| KeycoveError::Failed(error.to_string()))?;
        let (vault, secret_key) = Vault::create(&vault_path(state), &password)?;
        state.vault = Some(vault);
        Ok(secret_key.to_display().to_string())
    })
}

/// Makes a vault protected by the master password alone — no Secret Key to show or keep. The
/// master password is then the only thing protecting it, so the caller should require a strong one.
#[uniffi::export]
pub fn create_vault_password_only(password: Vec<u8>) -> Result<()> {
    let password = secret(password);
    with_state(|state| {
        std::fs::create_dir_all(&state.dir).map_err(|error| KeycoveError::Failed(error.to_string()))?;
        let vault = Vault::create_password_only(&vault_path(state), &password, keycove_crypto::KdfParams::RECOMMENDED)?;
        state.vault = Some(vault);
        Ok(())
    })
}

/// Whether the vault on this phone is protected by a Secret Key, so the UI knows whether to ask
/// for one at unlock. False for a password-only vault.
#[uniffi::export]
pub fn vault_needs_secret_key() -> bool {
    with_state(|state| {
        if let Some(vault) = &state.vault {
            return Ok(vault.needs_secret_key());
        }
        Ok(Vault::open(&vault_path(state))?.needs_secret_key())
    })
    .unwrap_or(true)
}

/// Whether the vault in a backup (or sync snapshot) is protected by a Secret Key, so the restore
/// screen knows whether to ask for one. Readable before the password.
#[uniffi::export]
pub fn backup_needs_secret_key(backup: Vec<u8>) -> bool {
    sync::snapshot_needs_secret_key(&backup).unwrap_or(true)
}

/// Whether the text is a Secret Key (any case, with or without dashes), normalised.
#[uniffi::export]
pub fn normalize_secret_key(text: String) -> Option<String> {
    AccountSecretKey::parse(&text).ok().map(|key| key.to_display().to_string())
}

/// Sets up this phone from a backup file (or a sync snapshot) of a vault made on another
/// device, with that vault's master password and Secret Key. Leaves it unlocked.
#[uniffi::export]
pub fn join_from_backup(backup: Vec<u8>, password: Vec<u8>, secret_key: String) -> Result<()> {
    let password = secret(password);
    let secret_key = AccountSecretKey::parse(&secret_key).map_err(|_| KeycoveError::WrongCredentials)?;
    with_state(|state| {
        std::fs::create_dir_all(&state.dir).map_err(|error| KeycoveError::Failed(error.to_string()))?;
        let vault = Vault::join(&vault_path(state), &backup, &password, &secret_key)?;
        state.vault = Some(vault);
        Ok(())
    })
}

/// Sets up this phone from a password-only vault's backup or snapshot, with its master password
/// and no Secret Key.
#[uniffi::export]
pub fn join_from_backup_password_only(backup: Vec<u8>, password: Vec<u8>) -> Result<()> {
    let password = secret(password);
    with_state(|state| {
        std::fs::create_dir_all(&state.dir).map_err(|error| KeycoveError::Failed(error.to_string()))?;
        let vault = Vault::join_opt(&vault_path(state), &backup, &password, None)?;
        state.vault = Some(vault);
        Ok(())
    })
}

/// Whether the bytes look like a Keycove backup, before asking for the password.
#[uniffi::export]
pub fn is_backup(backup: Vec<u8>) -> bool {
    sync::peek(&backup).is_ok()
}

#[uniffi::export]
pub fn unlock(password: Vec<u8>, secret_key: String) -> Result<()> {
    let password = secret(password);
    let secret_key = AccountSecretKey::parse(&secret_key).map_err(|_| KeycoveError::WrongCredentials)?;
    with_state(|state| {
        if state.vault.is_some() {
            return Ok(());
        }
        let vault = Vault::open(&vault_path(state))?;
        let unlocked = vault.unlock(&password, &secret_key).map_err(|failed| KeycoveError::from(failed.error))?;
        state.vault = Some(unlocked);
        Ok(())
    })
}

/// Unlocks a password-only vault, with the master password and no Secret Key.
#[uniffi::export]
pub fn unlock_password_only(password: Vec<u8>) -> Result<()> {
    let password = secret(password);
    with_state(|state| {
        if state.vault.is_some() {
            return Ok(());
        }
        let vault = Vault::open(&vault_path(state))?;
        let unlocked = vault.unlock_opt(&password, None).map_err(|failed| KeycoveError::from(failed.error))?;
        state.vault = Some(unlocked);
        Ok(())
    })
}

/// Unlocks with the vault key kept behind the fingerprint.
#[uniffi::export]
pub fn unlock_with_key(mut key: Vec<u8>) -> Result<()> {
    let mut bytes: [u8; Key::LEN] = key.as_slice().try_into().map_err(|_| KeycoveError::WrongCredentials)?;
    key.zeroize();
    let vault_key = Key::from_array(&mut bytes);
    with_state(|state| {
        if state.vault.is_some() {
            return Ok(());
        }
        let vault = Vault::open(&vault_path(state))?;
        let unlocked = vault.unlock_with_key(vault_key).map_err(|failed| KeycoveError::from(failed.error))?;
        state.vault = Some(unlocked);
        Ok(())
    })
}

/// The vault key, to keep behind the fingerprint. Never stored as is.
#[uniffi::export]
pub fn vault_key() -> Result<Vec<u8>> {
    with_vault(|vault| Ok(vault.export_vault_key().as_bytes().to_vec()))
}

/// Drops every key and decrypted value.
#[uniffi::export]
pub fn lock() {
    let _ = with_state(|state| {
        state.vault = None;
        Ok(())
    });
}

/// Removes the vault from this phone (the person confirmed it). Locks first.
#[uniffi::export]
pub fn delete_vault() -> Result<()> {
    with_state(|state| {
        state.vault = None;
        state.staged = None;
        Vault::cancel_replacement(&vault_path(state));
        Vault::remove_files(&vault_path(state))?;
        Ok(())
    })
}

/// Whether `password` is the master password, with this phone's Secret Key. Costs one key
/// derivation; changes nothing.
#[uniffi::export]
pub fn check_master_password(password: Vec<u8>, secret_key: String) -> Result<bool> {
    let password = secret(password);
    let secret_key = AccountSecretKey::parse(&secret_key).map_err(|_| KeycoveError::WrongCredentials)?;
    with_vault(|vault| Ok(vault.verify_password(&password, &secret_key)?))
}

/// Changes the vault's master password after checking the current one. The vault stays open with
/// the same key; the new header reaches the other devices on the next sync. A two-secret vault
/// still needs its Secret Key; a password-only vault ignores any key passed. Returns
/// `WrongCredentials` when the current password (or Secret Key) is wrong.
#[uniffi::export]
pub fn change_master_password(current: Vec<u8>, new_password: Vec<u8>, secret_key: String) -> Result<()> {
    let current = secret(current);
    let new_password = secret(new_password);
    with_vault(|vault| {
        let key = if vault.needs_secret_key() {
            Some(AccountSecretKey::parse(&secret_key).map_err(|_| KeycoveError::WrongCredentials)?)
        } else {
            None
        };
        if !vault.verify_password_opt(&current, key.as_ref())? {
            return Err(KeycoveError::WrongCredentials);
        }
        vault.change_password_opt(&new_password, key.as_ref())?;
        Ok(())
    })
}

/// First half of taking over another vault from Google Drive: opens its snapshot with that
/// vault's master password and Secret Key and builds it next to this one, which stays open and
/// untouched. Wrong credentials leave nothing behind.
#[uniffi::export]
pub fn stage_vault_replacement(snapshot: Vec<u8>, password: Vec<u8>, secret_key: String) -> Result<()> {
    let password = secret(password);
    let secret_key = AccountSecretKey::parse(&secret_key).map_err(|_| KeycoveError::WrongCredentials)?;
    // The key derivation takes a while; the rest of the app keeps the vault meanwhile.
    let path = with_state(|state| Ok(vault_path(state)))?;
    let key = Vault::stage_replacement(&path, &snapshot, &password, &secret_key)?;
    with_state(|state| {
        state.staged = Some(key);
        Ok(())
    })
}

/// Second half: closes this vault and opens the staged one in its place, unlocked.
#[uniffi::export]
pub fn finish_vault_replacement() -> Result<()> {
    with_state(|state| {
        let key = state.staged.take().ok_or_else(|| KeycoveError::Failed(t("Nothing to replace the vault with.").into()))?;
        state.vault = None;
        state.vault = Some(Vault::finish_replacement(&vault_path(state), key)?);
        Ok(())
    })
}

/// Drops a staged vault that will not be used.
#[uniffi::export]
pub fn cancel_vault_replacement() {
    let _ = with_state(|state| {
        state.staged = None;
        Vault::cancel_replacement(&vault_path(state));
        Ok(())
    });
}

// ---- Items ----

/// One item as lists show it. Holds no secret.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Item {
    pub id: String,
    /// `login`, `card`, `identity`, `note`, `authenticator`, `wifi`, … (see `kinds()`).
    pub kind: String,
    pub title: String,
    pub subtitle: String,
    pub urls: Vec<String>,
    /// Android package names the login is used in.
    pub packages: Vec<String>,
    pub favorite: bool,
    pub has_totp: bool,
    pub updated_at: i64,
    pub used_at: i64,
    pub created_at: i64,
    pub tags: Vec<String>,
    pub trashed: bool,
    /// The site's icon: a small PNG, base64, when the item has one.
    pub icon: Option<String>,
    /// The title's hue (0.0 – 1.0) for its letter tile, as on desktop.
    pub hue: f32,
    /// A login the browser fills by itself (off only when the person turned it off).
    pub autofill: bool,
    /// What the list shows of a card: bank, network, kind, colours.
    pub card: Option<CardSummary>,
    /// When a certificate runs out, Unix seconds.
    pub cert_expires: Option<i64>,
    /// A card's or certificate's expiry: `valid`, `soon`, `expired`.
    pub expiry: Option<String>,
    /// The site a login belongs to (`kick.com` for `id.kick.com`): the lists show a site's logins together.
    pub site: Option<String>,
    /// The login's place among its site's logins, as put in order on the desktop; none comes last.
    pub site_rank: Option<u32>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CardSummary {
    pub issuer: Option<String>,
    pub network: Option<String>,
    /// `credit`, `debit`, `prepaid`, `charge` (the person's correction included).
    pub kind: Option<String>,
    /// `None` for cards saved before Keycove kept it.
    pub virtual_card: Option<bool>,
    pub colors: tools::CardColors,
}

fn kind_key(kind: ItemKind) -> String {
    match kind {
        ItemKind::Login => "login",
        ItemKind::Card => "card",
        ItemKind::Identity => "identity",
        ItemKind::Note => "note",
        ItemKind::Authenticator => "authenticator",
        ItemKind::Passkey => "passkey",
        ItemKind::Document => "document",
        ItemKind::Server => "server",
        ItemKind::SshKey => "ssh_key",
        ItemKind::Wallet => "wallet",
        ItemKind::ApiKey => "api_key",
        ItemKind::License => "license",
        ItemKind::Wifi => "wifi",
        ItemKind::Certificate => "certificate",
        ItemKind::Other => "other",
    }
    .to_owned()
}

fn parse_kind(key: &str) -> Result<ItemKind> {
    catalog::ALL_KINDS
        .into_iter()
        .find(|kind| kind_key(*kind) == key.trim())
        .ok_or_else(|| KeycoveError::Failed(format!("{}: {key}", t("Unknown item type"))))
}

fn not_found() -> KeycoveError {
    KeycoveError::Failed(t("Item not found").into())
}

fn item_of(id: ItemId, overview: &Overview) -> Item {
    let card = (overview.kind == ItemKind::Card).then(|| {
        let issuer = overview.extra.get(cards::ISSUER_KEY).and_then(serde_json::Value::as_str);
        CardSummary {
            issuer: issuer.map(str::to_owned),
            network: overview.extra.get(cards::NETWORK_KEY).and_then(serde_json::Value::as_str).map(str::to_owned),
            kind: cards::stamped_kind(&overview.extra).map(|kind| kind.key().to_owned()),
            virtual_card: cards::stamped_virtual(&overview.extra),
            colors: tools::colors(issuer, &overview.title),
        }
    });
    let cert_expires = kinds::stamped_cert_expiry(&overview.extra);
    let expiry = match overview.kind {
        ItemKind::Card => cards::stamped_expiry(&overview.extra).map(tools::expiry_key),
        ItemKind::Certificate => cert_expires.map(|not_after| {
            match keycove_cert::validity(i64::MIN, not_after, keycove_core::now_ms() / 1000) {
                keycove_cert::Validity::Expired { .. } => "expired",
                keycove_cert::Validity::Soon { .. } => "soon",
                _ => "valid",
            }
        }),
        _ => None,
    };
    Item {
        id: id.to_string(),
        kind: kind_key(overview.kind),
        title: overview.title.clone(),
        subtitle: overview.subtitle.clone(),
        urls: overview.urls.clone(),
        packages: overview
            .apps
            .iter()
            .filter(|link| link.platform == Platform::Android && !link.id.is_empty())
            .map(|link| link.id.clone())
            .collect(),
        favorite: overview.favorite,
        has_totp: overview.has_totp,
        updated_at: overview.updated_at,
        used_at: overview.used_at.unwrap_or(0),
        created_at: overview.created_at,
        tags: overview.tags.clone(),
        trashed: overview.trashed,
        icon: overview.icon().map(str::to_owned),
        hue: tint::hue_of(&overview.title),
        autofill: overview.autofill(),
        card,
        cert_expires,
        expiry: expiry.map(str::to_owned),
        site: keycove_core::site_of(overview),
        site_rank: overview.site_rank(),
    }
}

fn listed(trashed: bool) -> Result<Vec<Item>> {
    with_vault(|vault| {
        let mut items: Vec<Item> = vault
            .entries()
            .iter()
            .filter(|entry| !entry.locked && entry.overview.trashed == trashed)
            .map(|entry| item_of(entry.id, &entry.overview))
            .collect();
        items.sort_by_key(|item| item.title.to_lowercase());
        Ok(items)
    })
}

/// Every item that is not in the trash and not in a locked protected section, by title.
#[uniffi::export]
pub fn items() -> Result<Vec<Item>> {
    listed(false)
}

/// The items in the trash (not in a locked protected section), by title.
#[uniffi::export]
pub fn trashed_items() -> Result<Vec<Item>> {
    listed(true)
}

/// Every tag the items outside the trash use, each once, by name.
#[uniffi::export]
pub fn tags() -> Result<Vec<String>> {
    with_vault(|vault| {
        let mut tags: Vec<String> = Vec::new();
        for entry in vault.entries().iter().filter(|entry| !entry.locked && !entry.overview.trashed) {
            for tag in &entry.overview.tags {
                if !tags.iter().any(|known| known.eq_ignore_ascii_case(tag)) {
                    tags.push(tag.clone());
                }
            }
        }
        tags.sort_by_key(|tag| tag.to_lowercase());
        Ok(tags)
    })
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Field {
    /// Stable within an item: `username`, `password`, `notes`, `card.number`, `value.host`,
    /// `field.0`, `url.0`, `connection`, `cert.names`, …
    pub key: String,
    pub label: String,
    /// What a copy button copies.
    pub value: String,
    /// What to show when revealed, when it differs from the value: a choice's label, a PEM's
    /// summary, a long key's two ends. Otherwise the value.
    pub display: String,
    /// Hidden until revealed.
    pub hidden: bool,
    /// `text`, `password`, `url`, `multiline`, `email`, `phone`, `mono`, `secret_block`,
    /// `lines` (one copyable entry a line), `choice`, `pem`, `qr` (show as a QR code).
    pub style: String,
    /// In the fixed-width font.
    pub mono: bool,
    /// Has a copy button.
    pub copyable: bool,
    /// 1: the item's own values; 2: addresses and notes, in a group below.
    pub group: u8,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ItemDetail {
    pub item: Item,
    pub username: String,
    pub password: String,
    pub notes: String,
    /// Everything to show, in order, without the empty ones.
    pub fields: Vec<Field>,
}

#[uniffi::export]
pub fn item_detail(id: String) -> Result<ItemDetail> {
    let id = parse_id(&id)?;
    with_vault(|vault| {
        let entry = vault.entry(id).filter(|entry| !entry.locked).ok_or_else(not_found)?;
        let overview = entry.overview.clone();
        let details = vault.details(id)?;
        let expose = |value: &Option<SecretString>| value.as_ref().map(|value| value.expose().to_owned()).unwrap_or_default();
        Ok(ItemDetail {
            item: item_of(id, &overview),
            username: expose(&details.username),
            password: expose(&details.password),
            notes: expose(&details.notes),
            fields: items::rows_of(&overview, &details),
        })
    })
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct TotpCode {
    pub code: String,
    /// Seconds until it changes.
    pub remaining: u32,
    pub period: u32,
}

/// The item's current one-time code, if it has one.
#[uniffi::export]
pub fn totp_code(id: String) -> Result<Option<TotpCode>> {
    let id = parse_id(&id)?;
    with_vault(|vault| {
        let details = vault.details(id)?;
        let Some(totp) = details.totp else { return Ok(None) };
        let now = unix_seconds();
        Ok(Some(TotpCode {
            code: totp.code_at(now)?.to_string(),
            remaining: totp.remaining_at(now),
            period: totp.period,
        }))
    })
}

/// One authenticator for a watch: what it shows, and the `otpauth://` URI the watch makes its
/// codes from by itself (the secret leaves the phone only to the paired watch).
#[derive(Debug, Clone, uniffi::Record)]
pub struct WatchCode {
    pub id: String,
    pub title: String,
    /// The account (username) under the title; may be empty.
    pub account: String,
    pub uri: String,
    /// The site's icon, as on [`Item::icon`]: a small image, base64, when the item has one.
    pub icon: Option<String>,
}

/// Every item with a one-time code, not trashed and not in a locked section, by title.
#[uniffi::export]
pub fn watch_codes() -> Result<Vec<WatchCode>> {
    with_vault(|vault| {
        let ids: Vec<(ItemId, String, String, Option<String>)> = vault
            .entries()
            .iter()
            .filter(|entry| !entry.locked && !entry.overview.trashed && entry.overview.has_totp)
            .map(|entry| {
                let overview = &entry.overview;
                (entry.id, overview.title.clone(), overview.subtitle.clone(), overview.icon().map(str::to_owned))
            })
            .collect();
        let mut codes = Vec::with_capacity(ids.len());
        for (id, title, account, icon) in ids {
            if let Some(totp) = vault.details(id)?.totp {
                codes.push(WatchCode { id: id.to_string(), title, account, uri: totp.to_uri().to_string(), icon });
            }
        }
        codes.sort_by_key(|code| code.title.to_lowercase());
        Ok(codes)
    })
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Credentials {
    pub username: String,
    pub password: String,
    /// The current one-time code, to copy after filling.
    pub totp: Option<String>,
}

/// What to fill for a login. `mark_used` records the use, so it comes first next time.
#[uniffi::export]
pub fn credentials(id: String, mark_used: bool) -> Result<Credentials> {
    let id = parse_id(&id)?;
    with_vault(|vault| {
        let details = vault.details(id)?;
        if mark_used {
            let _ = vault.edit_overview_quietly(id, |overview| overview.used_at = Some(keycove_core::now_ms()));
        }
        let expose = |value: &Option<SecretString>| value.as_ref().map(|value| value.expose().to_owned()).unwrap_or_default();
        Ok(Credentials {
            username: expose(&details.username),
            password: expose(&details.password),
            totp: details.totp.as_ref().and_then(|totp| totp.code_now().ok()).map(|code| code.to_string()),
        })
    })
}

/// The logins for a web page (by its domain) or an app (by its package), best first.
#[uniffi::export]
pub fn find_logins(web_domain: Option<String>, package_name: Option<String>) -> Result<Vec<Item>> {
    let web_domain = web_domain.filter(|domain| !domain.trim().is_empty());
    let package = package_name.filter(|package| !package.trim().is_empty());
    with_vault(|vault| {
        let mut found: Vec<(u32, u32, i64, Item)> = vault
            .entries()
            .iter()
            .filter(|entry| !entry.locked && !entry.overview.trashed && entry.overview.kind == ItemKind::Login)
            .filter_map(|entry| {
                let score = matching::score(&entry.overview, web_domain.as_deref(), package.as_deref())?;
                Some((score, entry.overview.rank_key(), entry.overview.used_at.unwrap_or(0), item_of(entry.id, &entry.overview)))
            })
            .collect();
        // Best match first; among equal matches, the order the person put the site's logins in.
        found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(b.2.cmp(&a.2)));
        Ok(found.into_iter().map(|(_, _, _, item)| item).collect())
    })
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct LoginInput {
    /// `None` adds a new login.
    pub id: Option<String>,
    pub title: String,
    pub username: String,
    pub password: String,
    /// Web address; a bare domain is made `https://`.
    pub url: Option<String>,
    /// The Android app it is used in, and that app's name.
    pub package_name: Option<String>,
    pub app_name: Option<String>,
    pub notes: Option<String>,
    /// A base32 secret or an `otpauth://` link; empty removes it, `None` keeps it.
    pub totp: Option<String>,
}

fn web_address(url: &str) -> String {
    let url = url.trim();
    if url.is_empty() || url.contains("://") {
        url.to_owned()
    } else {
        format!("https://{url}")
    }
}

/// Adds or changes a login. Returns its id.
#[uniffi::export]
pub fn save_login(input: LoginInput) -> Result<String> {
    let totp = match input.totp.as_deref().map(str::trim) {
        None => None,
        Some("") => Some(None),
        Some(text) if text.starts_with("otpauth://") => Some(Some(Totp::from_uri(text)?)),
        Some(text) => Some(Some(Totp::from_secret(text)?)),
    };
    with_vault(|vault| {
        let existing = input.id.as_deref().map(parse_id).transpose()?;
        let (mut overview, mut details) = match existing {
            Some(id) => {
                let entry = vault.entry(id).ok_or_else(not_found)?;
                (entry.overview.clone(), vault.details(id)?)
            }
            None => (Overview::new(ItemKind::Login, ""), Details::default()),
        };
        let url = input.url.as_deref().map(web_address).filter(|url| !url.is_empty());
        let title = match input.title.trim() {
            "" => url
                .as_deref()
                .map(core_site_name)
                .or_else(|| input.app_name.clone())
                .unwrap_or_else(|| t("Login").to_owned()),
            title => title.to_owned(),
        };
        overview.title = title;
        overview.subtitle = input.username.trim().to_owned();
        if let Some(url) = url {
            if !overview.urls.iter().any(|saved| saved == &url) {
                if existing.is_some() && !overview.urls.is_empty() {
                    overview.urls[0] = url;
                } else {
                    overview.urls.insert(0, url);
                }
            }
        }
        if let Some(package) = input.package_name.as_deref().map(str::trim).filter(|package| !package.is_empty()) {
            if !overview.apps.iter().any(|link| link.platform == Platform::Android && link.id == package) {
                overview.apps.push(AppLink {
                    platform: Platform::Android,
                    id: package.to_owned(),
                    title: String::new(),
                    name: input.app_name.clone().unwrap_or_default(),
                });
            }
        }
        let old_password = details.password.as_ref().map(|password| password.expose().to_owned()).unwrap_or_default();
        if !old_password.is_empty() && old_password != input.password {
            details.password_history.insert(
                0,
                keycove_core::model::PastPassword {
                    password: SecretString::new(&old_password),
                    replaced_at: keycove_core::now_ms(),
                },
            );
        }
        details.username = Some(SecretString::new(input.username.trim())).filter(|value| !value.is_empty());
        details.password = Some(SecretString::new(&input.password)).filter(|value| !value.is_empty());
        if let Some(notes) = &input.notes {
            details.notes = Some(SecretString::new(notes)).filter(|value| !value.expose().trim().is_empty());
        }
        if let Some(totp) = totp {
            details.totp = totp;
        }
        overview.has_totp = details.totp.is_some();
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

/// Moves an item to the trash (other devices can still restore it).
#[uniffi::export]
pub fn trash_item(id: String) -> Result<()> {
    let id = parse_id(&id)?;
    with_vault(|vault| Ok(vault.edit_overview(id, |overview| overview.trashed = true)?))
}

/// Moves these items to the trash at once (a whole category), saving the vault once.
#[uniffi::export]
pub fn trash_items(ids: Vec<String>) -> Result<()> {
    let ids = ids.iter().map(|id| parse_id(id)).collect::<Result<Vec<_>>>()?;
    with_vault(|vault| {
        for id in ids {
            vault.edit_overview(id, |overview| overview.trashed = true)?;
        }
        Ok(())
    })
}

#[uniffi::export]
pub fn set_favorite(id: String, favorite: bool) -> Result<()> {
    let id = parse_id(&id)?;
    with_vault(|vault| Ok(vault.edit_overview(id, |overview| overview.favorite = favorite)?))
}

/// Puts a site's logins in this order (a sort or a drag): the first is shown first, here, in the
/// AutoFill list, the desktop app and the browser extension. Synced; the items' edit time stays.
#[uniffi::export]
pub fn set_site_order(ids: Vec<String>) -> Result<()> {
    let ids = ids.iter().map(|id| parse_id(id)).collect::<Result<Vec<_>>>()?;
    with_vault(|vault| {
        for (rank, id) in ids.into_iter().enumerate() {
            let rank = u32::try_from(rank).ok();
            if vault.entry(id).is_some_and(|entry| entry.overview.site_rank() != rank) {
                vault.edit_overview_quietly(id, |overview| overview.set_site_rank(rank))?;
            }
        }
        Ok(())
    })
}

/// Takes an item out of the trash.
#[uniffi::export]
pub fn restore_item(id: String) -> Result<()> {
    let id = parse_id(&id)?;
    with_vault(|vault| Ok(vault.edit_overview(id, |overview| overview.trashed = false)?))
}

/// Removes an item for good, on every device that syncs (ask first).
#[uniffi::export]
pub fn delete_item(id: String) -> Result<()> {
    let id = parse_id(&id)?;
    with_vault(|vault| Ok(vault.delete(id)?))
}

/// Removes every item in the trash for good (not those of a locked protected section). Returns
/// how many went.
#[uniffi::export]
pub fn empty_trash() -> Result<u32> {
    with_vault(|vault| {
        let ids: Vec<ItemId> = vault.entries().iter().filter(|entry| entry.overview.trashed && !entry.locked).map(|entry| entry.id).collect();
        for id in &ids {
            vault.delete(*id)?;
        }
        Ok(ids.len() as u32)
    })
}

/// Records that the item was just used (a value copied), so it comes first in "recent".
#[uniffi::export]
pub fn mark_used(id: String) -> Result<()> {
    let id = parse_id(&id)?;
    with_vault(|vault| Ok(vault.edit_overview_quietly(id, |overview| overview.used_at = Some(keycove_core::now_ms()))?))
}

/// Marks a two-factor backup code used (or not used again). Returns when it was marked, ms.
#[uniffi::export]
pub fn set_backup_code_used(id: String, index: u32, used: bool) -> Result<Option<i64>> {
    let id = parse_id(&id)?;
    with_vault(|vault| {
        let mut details = vault.details(id)?;
        let code = details.backup_codes.get_mut(index as usize).ok_or_else(not_found)?;
        code.used_at = match (used, code.used_at) {
            (true, Some(at)) => Some(at),
            (true, None) => Some(keycove_core::now_ms()),
            (false, _) => None,
        };
        let used_at = code.used_at;
        let overview = vault.entry(id).ok_or_else(not_found)?.overview.clone();
        vault.update(id, overview, Some(&details))?;
        Ok(used_at)
    })
}

// ---- Backups and sync ----

/// The whole vault sealed, for a backup file or another device.
#[uniffi::export]
pub fn export_backup() -> Result<Vec<u8>> {
    with_vault(|vault| Ok(vault.export_snapshot()?))
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MergeSummary {
    pub added: u32,
    pub updated: u32,
    pub removed: u32,
    pub password_changed: bool,
}

/// Brings in what another device changed, from its backup or sync file.
#[uniffi::export]
pub fn merge_backup(backup: Vec<u8>) -> Result<MergeSummary> {
    with_vault(|vault| {
        let report = vault.merge_snapshot(&backup)?;
        Ok(MergeSummary {
            added: report.added as u32,
            updated: report.updated as u32,
            removed: report.removed as u32,
            password_changed: report.header_changed,
        })
    })
}

/// This phone's id in sync, as hex: its snapshot on Drive is `kc-<vault id>-<device id>.kcsnap`.
#[uniffi::export]
pub fn device_id() -> Result<String> {
    with_vault(|vault| Ok(vault.device_id()?.to_hex()))
}

/// Changes whenever something a snapshot carries changes, to skip uploads with nothing new.
#[uniffi::export]
pub fn sync_fingerprint() -> Result<Vec<u8>> {
    with_vault(|vault| Ok(vault.sync_fingerprint().to_vec()))
}

/// The vault a snapshot belongs to, before asking for its password.
#[uniffi::export]
pub fn snapshot_vault_id(snapshot: Vec<u8>) -> Option<String> {
    sync::peek(&snapshot).ok().map(|info| info.vault_id.to_string())
}

/// Seals what the vault's devices share besides the items (the look, its picture) under a label.
#[uniffi::export]
pub fn seal_shared(label: String, plain: Vec<u8>) -> Result<Vec<u8>> {
    with_vault(|vault| Ok(vault.seal_shared(&label, &plain)?))
}

/// Opens what [`seal_shared`] sealed under the same label, on any device of the vault.
#[uniffi::export]
pub fn open_shared(label: String, sealed: Vec<u8>) -> Result<Vec<u8>> {
    with_vault(|vault| Ok(vault.open_shared(&label, &sealed)?.expose().to_vec()))
}

// ---- Tools ----

/// A new random password.
#[uniffi::export]
pub fn generate_password(length: u32, digits: bool, symbols: bool) -> Result<String> {
    let rules = PasswordRules {
        length: (length as usize).clamp(PasswordRules::MIN_LENGTH, PasswordRules::MAX_LENGTH),
        digits,
        symbols,
        ..PasswordRules::default()
    };
    Ok(generator::generate(&rules)?.expose().to_owned())
}

/// 0 (very weak) to 4 (very strong).
#[uniffi::export]
pub fn password_strength(password: String) -> u8 {
    strength::estimate(&password).strength as u8
}

/// A display name for a site: `accounts.google.com` → `Google`.
#[uniffi::export]
pub fn site_name(url: String) -> String {
    core_site_name(&url)
}

/// The part of a host that one owner controls: `accounts.google.com` → `google.com`.
#[uniffi::export]
pub fn site_domain(url: String) -> String {
    registrable_domain(&url)
}

/// Whether a login's addresses fit a page, with the login's own matching setting.
pub(crate) fn url_fits(overview: &Overview, page: &str) -> bool {
    let mode = UrlMatch::of(overview);
    overview.urls.iter().any(|saved| mode.matches(saved, page))
}

#[cfg(test)]
mod tests;
