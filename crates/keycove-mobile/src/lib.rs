// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Vault API for the Keycove phone apps. One process-wide vault shared by the app, autofill and
//! accessibility services. Secrets cross to Kotlin/Swift only when shown, copied or filled.

use keycove_core::apps::{AppLink, Platform};
use keycove_core::generator::{self, PasswordRules};
use keycove_core::model::{registrable_domain, site_name as core_site_name};
use keycove_core::totp::{Totp, unix_seconds};
use keycove_core::vault::sync;
use keycove_core::{Details, ItemId, ItemKind, Overview, SecretString, UnlockedVault, Vault, cards, kinds, strength, tint};
use keycove_crypto::{AccountSecretKey, Key, SecretBytes};
use keycove_i18n::{Lang, t};
use std::path::PathBuf;
use std::sync::Mutex;
use zeroize::Zeroize;

mod audit;
mod capture;
mod catalog;
mod cloud_sync;
mod emails;
mod excluded_apps;
mod files;
mod generator_prefs;
mod items;
mod linking;
mod listing;
mod look;
mod matching;
mod organize;
mod passkeys;
mod profiles;
mod pdf;
mod problems;
mod rollback;
mod screen_capture;
mod section;
mod site_icons;
mod tools;
mod throttle;
mod transfer;

pub use audit::*;
pub use capture::*;
pub use catalog::*;
pub use excluded_apps::*;
pub use cloud_sync::*;
pub use files::*;
pub use generator_prefs::*;
pub use items::*;
pub use linking::*;
pub use listing::*;
pub use look::*;
pub use passkeys::*;
pub use problems::*;
pub use rollback::*;
pub use screen_capture::*;
pub use section::*;
pub use site_icons::*;
pub use tools::*;
pub use transfer::*;

uniffi::setup_scaffolding!();

const VAULT_FILE: &str = "vault.keycove";

struct State {
    dir: PathBuf,
    vault: Option<UnlockedVault>,
    /// Key of a vault staged to replace this one ([`stage_vault_replacement`]).
    staged: Option<Key>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

use throttle::Password;

#[derive(Debug, uniffi::Error)]
#[uniffi(flat_error)]
pub enum KeycoveError {
    WrongCredentials,
    /// Locked, or no vault yet.
    Locked,
    /// Already localized.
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
    #[track_caller]
    fn from(error: keycove_core::Error) -> Self {
        if let Some(code) = error.problem_code() {
            keycove_log::problem("vault", "failed", &code);
        }
        match error {
            keycove_core::Error::WrongCredentials => Self::WrongCredentials,
            other => Self::Failed(other.to_string()),
        }
    }
}

impl From<keycove_crypto::Error> for KeycoveError {
    #[track_caller]
    fn from(error: keycove_crypto::Error) -> Self {
        keycove_log::problem("vault", "failed", &format!("crypto-{error:?}"));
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
    with_state(|state| {
        let result = state.vault.as_mut().ok_or(KeycoveError::Locked).and_then(work);
        // The system may end the process at any time, without a lock.
        rollback::remember_changes(state);
        result
    })
}

fn vault_path(state: &State) -> PathBuf {
    state.dir.join(VAULT_FILE)
}

/// Copies into `SecretBytes` and zeroizes the input.
fn secret(mut bytes: Vec<u8>) -> SecretBytes {
    let secret = SecretBytes::from_slice(&bytes);
    bytes.zeroize();
    secret
}

fn parse_id(id: &str) -> Result<ItemId> {
    let bytes: Option<Vec<u8>> = (id.len() == 32 && id.is_ascii())
        .then(|| (0..32).step_by(2).map(|at| u8::from_str_radix(&id[at..at + 2], 16).ok()).collect())
        .flatten();
    bytes
        .as_deref()
        .and_then(ItemId::from_slice)
        .ok_or_else(not_found)
}

/// Call once at startup: vault location and message language (`en`, `tr`).
#[uniffi::export]
pub fn start(data_dir: String, language: String) {
    keycove_i18n::set(Lang::from_code(&language).unwrap_or(Lang::En));
    let mut guard = STATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    match guard.as_mut() {
        Some(state) => {
            let dir = PathBuf::from(data_dir);
            // An open vault belongs to its folder.
            if state.dir != dir {
                if state.vault.is_some() {
                    rollback::remember(state);
                }
                state.vault = None;
                state.staged = None;
            }
            state.dir = dir;
        }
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

/// Tells whether stored unlock material belongs to this vault.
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

/// Creates a vault and leaves it unlocked. Returns the Secret Key, to show once. Refuses master
/// passwords under [`NewPasswordRules::master_min_chars`].
#[uniffi::export]
pub fn create_vault(password: Vec<u8>) -> Result<String> {
    let password = secret(password);
    with_state(|state| {
        std::fs::create_dir_all(&state.dir).map_err(|error| KeycoveError::Failed(error.to_string()))?;
        let (vault, secret_key) = Vault::create_checked(&vault_path(state), &password, false, keycove_crypto::KdfParams::RECOMMENDED)?;
        state.vault = Some(vault);
        rollback::forget(state);
        Ok(secret_key.map(|key| key.to_display().to_string()).unwrap_or_default())
    })
}

/// Creates a vault protected by the master password alone, which must then be at least fair
/// ([`NewPasswordRules::password_only_min_score`]).
#[uniffi::export]
pub fn create_vault_password_only(password: Vec<u8>) -> Result<()> {
    let password = secret(password);
    with_state(|state| {
        std::fs::create_dir_all(&state.dir).map_err(|error| KeycoveError::Failed(error.to_string()))?;
        let (vault, _) = Vault::create_checked(&vault_path(state), &password, true, keycove_crypto::KdfParams::RECOMMENDED)?;
        state.vault = Some(vault);
        rollback::forget(state);
        Ok(())
    })
}

/// Store screenshots only: fills an empty data folder with the sample vault
/// ([`keycove_core::sample`], master password [`keycove_core::sample::PASSWORD`], no Secret Key) and
/// leaves it unlocked. Debug builds call it with a data folder of their own; it never touches a
/// folder that already holds a vault.
#[uniffi::export]
pub fn create_sample_vault(language: String) -> Result<()> {
    let password = secret(keycove_core::sample::PASSWORD.as_bytes().to_vec());
    with_state(|state| {
        if vault_path(state).exists() {
            return Err(KeycoveError::Failed("a vault already exists here".into()));
        }
        std::fs::create_dir_all(&state.dir).map_err(|error| KeycoveError::Failed(error.to_string()))?;
        let mut vault = Vault::create_password_only(&vault_path(state), &password, keycove_crypto::KdfParams::MINIMUM)?;
        keycove_core::sample::seed(&mut vault, &language);
        state.vault = Some(vault);
        rollback::forget(state);
        Ok(())
    })
}

/// False for a password-only vault.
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

/// Whether a backup or snapshot needs a Secret Key. Readable before the password.
#[uniffi::export]
pub fn backup_needs_secret_key(backup: Vec<u8>) -> bool {
    sync::snapshot_needs_secret_key(&backup).unwrap_or(true)
}

/// Normalizes a Secret Key (any case, dashes optional), if it is one.
#[uniffi::export]
pub fn normalize_secret_key(text: String) -> Option<String> {
    AccountSecretKey::parse(&text).ok().map(|key| key.to_display().to_string())
}

/// Sets up this phone from another device's backup or snapshot. Leaves it unlocked.
#[uniffi::export]
pub fn join_from_backup(backup: Vec<u8>, password: Vec<u8>, secret_key: String) -> Result<()> {
    let password = secret(password);
    let secret_key = AccountSecretKey::parse(&secret_key).map_err(|_| KeycoveError::WrongCredentials)?;
    with_state(|state| {
        std::fs::create_dir_all(&state.dir).map_err(|error| KeycoveError::Failed(error.to_string()))?;
        let vault = Vault::join(&vault_path(state), &backup, &password, &secret_key)?;
        state.vault = Some(vault);
        rollback::forget(state);
        Ok(())
    })
}

/// [`join_from_backup`] for a password-only vault.
#[uniffi::export]
pub fn join_from_backup_password_only(backup: Vec<u8>, password: Vec<u8>) -> Result<()> {
    let password = secret(password);
    with_state(|state| {
        std::fs::create_dir_all(&state.dir).map_err(|error| KeycoveError::Failed(error.to_string()))?;
        let vault = Vault::join_opt(&vault_path(state), &backup, &password, None)?;
        state.vault = Some(vault);
        rollback::forget(state);
        Ok(())
    })
}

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
        let unlocked = throttle::guarded(state, Password::Master, |state| {
            let vault = Vault::open(&vault_path(state))?;
            vault.unlock(&password, &secret_key).map_err(|failed| KeycoveError::from(failed.error))
        })?;
        state.vault = Some(unlocked);
        rollback::check(state);
        Ok(())
    })
}

#[uniffi::export]
pub fn unlock_password_only(password: Vec<u8>) -> Result<()> {
    let password = secret(password);
    with_state(|state| {
        if state.vault.is_some() {
            return Ok(());
        }
        let unlocked = throttle::guarded(state, Password::Master, |state| {
            let vault = Vault::open(&vault_path(state))?;
            vault.unlock_opt(&password, None).map_err(|failed| KeycoveError::from(failed.error))
        })?;
        state.vault = Some(unlocked);
        rollback::check(state);
        Ok(())
    })
}

/// Unlocks with the vault key kept behind biometrics.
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
        rollback::check(state);
        Ok(())
    })
}

/// When any item last changed, Unix ms. Shown after setting up from the cloud, which can hand out an
/// old copy.
#[uniffi::export]
pub fn last_change_at() -> Option<i64> {
    with_vault(|vault| Ok(vault.last_change_at())).ok().flatten()
}

/// The vault key, to keep behind biometrics. Never stored as is.
#[uniffi::export]
pub fn vault_key() -> Result<Vec<u8>> {
    with_vault(|vault| Ok(vault.export_vault_key().as_bytes().to_vec()))
}

/// Drops every key and decrypted value.
#[uniffi::export]
pub fn lock() {
    let _ = with_state(|state| {
        rollback::remember(state);
        state.vault = None;
        Ok(())
    });
    // What came out of the vault, or waits to go in, closes with it.
    audit::forget_ranges();
    transfer::import_cancel();
}

/// Removes the vault from this phone. Locks first.
#[uniffi::export]
pub fn delete_vault() -> Result<()> {
    with_state(|state| {
        state.vault = None;
        state.staged = None;
        Vault::cancel_replacement(&vault_path(state));
        Vault::remove_files(&vault_path(state))?;
        rollback::forget(state);
        throttle::forget(state, Password::Master);
        throttle::forget(state, Password::Section);
        Ok(())
    })
}

/// Runs `work` on the open vault once `password` proves to be the master password
/// (`WrongCredentials` if not). One key derivation; wrong ones make the next wait.
fn with_master_password<T>(
    password: &SecretBytes,
    secret_key: &str,
    work: impl FnOnce(&mut UnlockedVault, Option<&AccountSecretKey>) -> Result<T>,
) -> Result<T> {
    with_state(|state| {
        let vault = state.vault.as_ref().ok_or(KeycoveError::Locked)?;
        let key = if vault.needs_secret_key() {
            // Not a wrong password: no wait for it.
            Some(AccountSecretKey::parse(secret_key).map_err(|_| KeycoveError::WrongCredentials)?)
        } else {
            None
        };
        throttle::guarded(state, Password::Master, |state| {
            let vault = state.vault.as_ref().ok_or(KeycoveError::Locked)?;
            if vault.verify_password_opt(password, key.as_ref())? { Ok(()) } else { Err(KeycoveError::WrongCredentials) }
        })?;
        work(state.vault.as_mut().ok_or(KeycoveError::Locked)?, key.as_ref())
    })
}

/// Checks the master password (with this phone's Secret Key, if any). One key derivation.
#[uniffi::export]
pub fn check_master_password(password: Vec<u8>, secret_key: String) -> Result<bool> {
    match with_master_password(&secret(password), &secret_key, |_, _| Ok(true)) {
        Err(KeycoveError::WrongCredentials) => Ok(false),
        other => other,
    }
}

/// Re-wraps the vault key under a new master password; other devices get the header on the next
/// sync. `WrongCredentials` for a wrong current password or key, `Failed` when the new one breaks
/// [`check_new_master_password`]. Only new passwords are length-checked.
#[uniffi::export]
pub fn change_master_password(current: Vec<u8>, new_password: Vec<u8>, secret_key: String) -> Result<()> {
    let current = secret(current);
    let new_password = secret(new_password);
    with_master_password(&current, &secret_key, |vault, key| Ok(vault.change_master_password(&new_password, key)?))
}

/// Password rules for the screens to show up front.
#[derive(Debug, Clone, uniffi::Record)]
pub struct NewPasswordRules {
    /// Unicode scalars, not bytes: 10.
    pub master_min_chars: u32,
    /// 8.
    pub section_min_chars: u32,
    /// Minimum [`password_strength`] for a password-only vault: 2 (fair).
    pub password_only_min_score: u8,
}

#[uniffi::export]
pub fn new_password_rules() -> NewPasswordRules {
    NewPasswordRules {
        master_min_chars: strength::MIN_MASTER_CHARS as u32,
        section_min_chars: strength::MIN_SECTION_CHARS as u32,
        password_only_min_score: strength::PASSWORD_ONLY_MIN as u8,
    }
}

/// `key` is `too_short`, `too_weak`, `mismatch` or `same_as_master`; `message` is localized.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PasswordProblemInfo {
    pub key: String,
    pub message: String,
}

impl From<strength::PasswordProblem> for PasswordProblemInfo {
    fn from(problem: strength::PasswordProblem) -> Self {
        Self { key: problem.key().to_owned(), message: problem.message() }
    }
}

/// First problem with a new master password and its confirmation; `None` when OK. The same check
/// vault creation and [`change_master_password`] make.
#[uniffi::export]
pub fn check_new_master_password(password: Vec<u8>, confirm: Vec<u8>, password_only: bool) -> Option<PasswordProblemInfo> {
    let password = secret(password);
    let confirm = secret(confirm);
    strength::check_new_master(password.expose(), confirm.expose(), password_only).err().map(Into::into)
}

/// Length and match only; differing from the master password is checked on section creation.
#[uniffi::export]
pub fn check_new_section_password(password: Vec<u8>, confirm: Vec<u8>) -> Option<PasswordProblemInfo> {
    let password = secret(password);
    let confirm = secret(confirm);
    let password_only = with_vault(|vault| Ok(!vault.needs_secret_key())).unwrap_or(false);
    strength::check_new_section(password.expose(), confirm.expose(), password_only).err().map(Into::into)
}

/// Step 1 of a vault takeover: opens another vault's snapshot with its credentials and stages it.
/// This vault stays open; wrong credentials leave nothing behind.
#[uniffi::export]
pub fn stage_vault_replacement(snapshot: Vec<u8>, password: Vec<u8>, secret_key: String) -> Result<()> {
    let password = secret(password);
    let secret_key = AccountSecretKey::parse(&secret_key).map_err(|_| KeycoveError::WrongCredentials)?;
    // Don't hold the vault during the slow key derivation.
    let path = with_state(|state| Ok(vault_path(state)))?;
    let key = Vault::stage_replacement(&path, &snapshot, &password, &secret_key)?;
    with_state(|state| {
        state.staged = Some(key);
        Ok(())
    })
}

/// Step 2: closes this vault and opens the staged one, unlocked.
#[uniffi::export]
pub fn finish_vault_replacement() -> Result<()> {
    with_state(|state| {
        let key = state.staged.take().ok_or_else(|| KeycoveError::Failed(t("Nothing to replace the vault with.").into()))?;
        // Locked since: the swap is finished (the old vault may be gone from the cloud already), but
        // the new one opens with its password.
        let open = state.vault.take().is_some();
        let vault = Vault::finish_replacement(&vault_path(state), key)?;
        state.vault = open.then_some(vault);
        rollback::forget(state);
        Ok(())
    })
}

#[uniffi::export]
pub fn cancel_vault_replacement() {
    let _ = with_state(|state| {
        state.staged = None;
        Vault::cancel_replacement(&vault_path(state));
        Ok(())
    });
}

/// Holds no secret.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Item {
    pub id: String,
    /// See `kinds()`.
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
    /// Small PNG, base64.
    pub icon: Option<String>,
    /// Title hue (0.0–1.0) for its letter tile.
    pub hue: f32,
    /// The browser fills it automatically.
    pub autofill: bool,
    /// Bank, network, kind, colours.
    pub card: Option<CardSummary>,
    /// Unix seconds.
    pub cert_expires: Option<i64>,
    /// `valid`, `soon`, `expired`.
    pub expiry: Option<String>,
    /// Registrable site (`kick.com` for `id.kick.com`), for grouping.
    pub site: Option<String>,
    /// User-set order among the site's logins; `None` sorts last.
    pub site_rank: Option<u32>,
    /// Kept but hidden from lists, search, autofill and the audit.
    pub archived: bool,
    /// Renewal reminder interval; `None`: no reminder.
    pub renew_every_days: Option<u32>,
    /// Tile colour `0xRRGGBB` (`keycove_core::tint::tile_color`), letter drawn in white.
    #[uniffi(default = 0)]
    pub tile_color: u32,
    /// Tile letter (`keycove_core::listing::initial`); `None` when the title has none.
    #[uniffi(default = None)]
    pub initial: Option<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CardSummary {
    pub issuer: Option<String>,
    /// As stored: `Visa`, `American Express`, `Mir`.
    pub network: Option<String>,
    /// Stable key for the network mark: `visa`, `mastercard`, `amex`, `troy`, `discover`, `diners`,
    /// `jcb`, `unionpay`, `maestro`, `mir`, `rupay`, `elo`. `None` when absent or unknown.
    pub network_key: Option<String>,
    /// `credit`, `debit`, `prepaid`, `charge` (user override included).
    pub kind: Option<String>,
    /// `None` for cards saved before this was stored.
    pub virtual_card: Option<bool>,
    pub colors: tools::CardColors,
}

fn kind_key(kind: ItemKind) -> String {
    kind.key().to_owned()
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
        let network = overview.extra.get(cards::NETWORK_KEY).and_then(serde_json::Value::as_str);
        CardSummary {
            issuer: issuer.map(str::to_owned),
            network: network.map(str::to_owned),
            network_key: network.and_then(cards::Network::parse).map(|network| network.key().to_owned()),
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
        archived: overview.archived(),
        renew_every_days: overview.renew_every_days(),
        tile_color: tint::tile_color(overview.kind, &overview.title),
        initial: keycove_core::listing::initial(&overview.title),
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

/// Items outside the trash and locked sections, by title. Includes archived ones ([`Item::archived`]).
#[uniffi::export]
pub fn items() -> Result<Vec<Item>> {
    listed(false)
}

/// Trashed items (outside locked sections), by title.
#[uniffi::export]
pub fn trashed_items() -> Result<Vec<Item>> {
    listed(true)
}

/// Tags used outside trash and archive plus standalone tags, unique, by name.
#[uniffi::export]
pub fn tags() -> Result<Vec<String>> {
    with_vault(|vault| Ok(keycove_core::organize::vault_tags(vault)))
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Field {
    /// Stable within an item: `username`, `card.number`, `value.host`, `field.0`, `url.0`, …
    pub key: String,
    pub label: String,
    pub value: String,
    /// Shown when revealed, if different: a choice's label, a PEM summary, a long key's two ends.
    pub display: String,
    pub hidden: bool,
    /// `text`, `password`, `url`, `multiline`, `email`, `phone`, `mono`, `secret_block`,
    /// `lines` (one copyable entry per line), `choice`, `pem`, `qr`.
    pub style: String,
    pub mono: bool,
    pub copyable: bool,
    /// 1: the item's own values; 2: addresses and notes.
    pub group: u8,
    /// In order: `values` (then TOTP, backup codes, history), `fields`, `addresses` (then app
    /// links), `notes`. The first two are group 1.
    pub panel: String,
    /// Masked until revealed and cleared from the clipboard after a copy.
    pub secret: bool,
    /// `https://…`, `mailto:…`, `tel:…` (only `+0-9*#,;`), `ssh://user@host:port`, `sftp://…`,
    /// `telnet://…`.
    pub action_uri: Option<String>,
    /// Save-as name: `privkey.pem`, `fullchain.pem` (save [`ItemFull::fullchain`]), a JSON key's name.
    pub save_as: Option<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ItemDetail {
    pub item: Item,
    pub username: String,
    pub password: String,
    pub notes: String,
    /// Non-empty fields in display order.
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
    pub remaining: u32,
    pub period: u32,
}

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

/// An authenticator for a watch. The watch computes codes from `uri`; the secret goes only to the
/// paired watch.
#[derive(Debug, Clone, uniffi::Record)]
pub struct WatchCode {
    pub id: String,
    pub title: String,
    /// May be empty.
    pub account: String,
    pub uri: String,
    /// Small image, base64.
    pub icon: Option<String>,
    /// Parsed from `uri` so watches needn't: base32 secret (upper case, no padding),
    /// `SHA1`/`SHA256`/`SHA512`, 6–10 digits, period 1–3600 s.
    #[uniffi(default = "")]
    pub secret: String,
    #[uniffi(default = "SHA1")]
    pub algorithm: String,
    #[uniffi(default = 6)]
    pub digits: u8,
    #[uniffi(default = 30)]
    pub period: u32,
    /// Tile letter (`keycove_core::listing::initial`); empty when none (show "?").
    #[uniffi(default = "")]
    pub initial: String,
    /// Tile colour `0xRRGGBB` (`keycove_core::tint::tile_color`).
    #[uniffi(default = 0)]
    pub color: u32,
    /// `inset`, `light` or `full` (`site_icon_look`); empty without an icon.
    #[uniffi(default = "")]
    pub look: String,
}

/// Items with a TOTP, outside trash and locked sections, by title. Only links the watches parse
/// the same way are included (6–10 digits, period 1–3600 s, SHA-1/256/512, valid secret), so a
/// watch never shows a wrong code.
#[uniffi::export]
pub fn watch_codes() -> Result<Vec<WatchCode>> {
    with_vault(|vault| watch_codes_in(vault))
}

fn watch_codes_in(vault: &UnlockedVault) -> Result<Vec<WatchCode>> {
    // The watch keeps them past the section's lock, so what it holds never goes.
    let sectioned = |entry: &keycove_core::vault::Entry| vault.section_holds(entry.overview.kind);
    let ids: Vec<(ItemId, ItemKind, String, String, Option<String>)> = vault
        .entries()
        .iter()
        .filter(|entry| !entry.locked && !sectioned(entry) && entry.overview.active() && entry.overview.has_totp)
        .map(|entry| {
            let overview = &entry.overview;
            (entry.id, overview.kind, overview.title.clone(), overview.subtitle.clone(), overview.icon().map(str::to_owned))
        })
        .collect();
    let mut codes = Vec::with_capacity(ids.len());
    for (id, kind, title, account, icon) in ids {
        if let Some(totp) = vault.details(id)?.totp {
            let uri = totp.to_uri();
            // Skip links that don't round-trip to a code.
            let Ok(read) = Totp::from_uri(&uri) else { continue };
            if read.code_at(0).is_ok() {
                codes.push(WatchCode {
                    id: id.to_string(),
                    initial: keycove_core::listing::initial(&title).unwrap_or_default(),
                    color: tint::tile_color(kind, &title),
                    look: icon.clone().map(site_icon_look).unwrap_or_default(),
                    title,
                    account,
                    uri: uri.to_string(),
                    icon,
                    secret: read.secret.expose().to_owned(),
                    algorithm: read.algorithm.key().to_owned(),
                    digits: read.digits,
                    period: read.period,
                });
            }
        }
    }
    codes.sort_by_key(|code| code.title.to_lowercase());
    Ok(codes)
}

fn watch_code_json(code: &WatchCode) -> serde_json::Value {
    serde_json::json!({
        "id": code.id,
        "title": code.title,
        "account": code.account,
        // Older watch builds read only the link.
        "uri": code.uri,
        "secret": code.secret,
        "algorithm": code.algorithm,
        "digits": code.digits,
        "period": code.period,
        // Older builds ignore these.
        "initial": code.initial,
        "color": code.color,
        "look": code.look,
    })
}

fn codes_json(codes: &[WatchCode]) -> String {
    serde_json::Value::Array(codes.iter().map(watch_code_json).collect()).to_string()
}

fn payload_json(codes: &[WatchCode], accent: Option<u32>) -> String {
    let mut payload = serde_json::json!({ "codes": codes.iter().map(watch_code_json).collect::<Vec<_>>() });
    if let Some(accent) = accent {
        payload["accent"] = serde_json::Value::from(accent & 0xFF_FFFF);
    }
    payload.to_string()
}

/// Wear OS payload: JSON array of `{id, title, account, uri, secret, algorithm, digits, period,
/// initial, color, look}`, icons separate. Prefer [`watch_bundle`].
#[uniffi::export]
pub fn watch_codes_json() -> Result<String> {
    Ok(codes_json(&watch_codes()?))
}

/// Apple Watch application context `payload`: `{"codes": [...], "accent": 0xRRGGBB}` (accent
/// omitted when `None`). Prefer [`watch_bundle`].
#[uniffi::export]
pub fn watch_payload(accent: Option<u32>) -> Result<String> {
    Ok(payload_json(&watch_codes()?, accent))
}

/// Everything both watches get, from one vault read.
#[derive(Debug, Clone, uniffi::Record)]
pub struct WatchBundle {
    pub codes: Vec<WatchCode>,
    /// [`watch_codes_json`]'s array.
    pub codes_json: String,
    /// [`watch_payload`]'s object, with the accent.
    pub payload: String,
    /// Item id → base64 PNG of at most `icon_side` px; `icon_budget` bytes in total, the rest show
    /// their letter.
    pub icons: std::collections::HashMap<String, String>,
    /// Item id → `inset`, `light` or `full`.
    pub looks: std::collections::HashMap<String, String>,
    /// Wear messages under `part_bytes` each: JSON `{"set", "part", "parts", "icons", "looks",
    /// "accent"}`. Always at least one part so the accent is sent without icons.
    pub parts: Vec<Vec<u8>>,
    /// Hash of icons, looks and accent (16 hex digits): resend parts only when it changes.
    pub set: String,
}

/// `icon_side`: px (48). `icon_budget`: total base64 bytes, 0 = no limit (iOS: 48 KiB to keep the
/// application context small). `part_bytes`: max bytes per Wear message, 0 = one message
/// (Android: 80 000, under the Data Layer's 100 KB). Fails `Locked`: the watch keeps what it has.
#[uniffi::export]
pub fn watch_bundle(accent: Option<u32>, icon_side: u32, icon_budget: u32, part_bytes: u32) -> Result<WatchBundle> {
    use base64::Engine;
    use sha2::{Digest, Sha256};
    let codes = with_vault(|vault| watch_codes_in(vault))?;
    let mut icons = std::collections::HashMap::new();
    let mut looks = std::collections::HashMap::new();
    // Codes' order, so the budget keeps the first ones.
    let mut kept: Vec<(String, String, String)> = Vec::new();
    let mut total = 0usize;
    for code in &codes {
        let Some(icon) = &code.icon else { continue };
        let Some(png) = watch_icon(icon.clone(), icon_side) else { continue };
        let png = base64::engine::general_purpose::STANDARD.encode(png);
        if icon_budget > 0 && total + png.len() > icon_budget as usize {
            continue;
        }
        total += png.len();
        icons.insert(code.id.clone(), png.clone());
        looks.insert(code.id.clone(), code.look.clone());
        kept.push((code.id.clone(), png, code.look.clone()));
    }
    let mut hash = Sha256::new();
    for (id, png, look) in &kept {
        hash.update(format!("{id}={png}:{look};").as_bytes());
    }
    hash.update(format!("accent={accent:?}").as_bytes());
    let set: String = hash.finalize().iter().take(8).map(|byte| format!("{byte:02x}")).collect();

    // Leave room for the message wrapper.
    let limit = if part_bytes == 0 { usize::MAX } else { (part_bytes as usize).saturating_sub(300).max(1) };
    let mut groups: Vec<Vec<&(String, String, String)>> = vec![Vec::new()];
    let mut size = 0usize;
    for entry in &kept {
        let len = entry.0.len() * 2 + entry.1.len() + entry.2.len() + 16;
        if size + len > limit && !groups.last().is_some_and(Vec::is_empty) {
            groups.push(Vec::new());
            size = 0;
        }
        groups.last_mut().expect("one group at least").push(entry);
        size += len;
    }
    let count = groups.len();
    let parts = groups
        .iter()
        .enumerate()
        .map(|(index, group)| {
            let icons: serde_json::Map<String, serde_json::Value> = group.iter().map(|(id, png, _)| (id.clone(), png.clone().into())).collect();
            let looks: serde_json::Map<String, serde_json::Value> = group.iter().map(|(id, _, look)| (id.clone(), look.clone().into())).collect();
            let mut part = serde_json::json!({ "set": set, "part": index, "parts": count, "icons": icons, "looks": looks });
            if let Some(accent) = accent {
                part["accent"] = serde_json::Value::from(accent & 0xFF_FFFF);
            }
            part.to_string().into_bytes()
        })
        .collect();
    Ok(WatchBundle { codes_json: codes_json(&codes), payload: payload_json(&codes, accent), codes, icons, looks, parts, set })
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Credentials {
    pub username: String,
    pub password: String,
    /// Current TOTP, to copy after filling.
    pub totp: Option<String>,
}

/// Credentials to fill. `mark_used` ranks the login first next time.
#[uniffi::export]
pub fn credentials(id: String, mark_used: bool) -> Result<Credentials> {
    let id = parse_id(&id)?;
    with_vault(|vault| {
        let details = vault.details(id)?;
        if mark_used {
            let _ = vault.record_use(id);
        }
        let expose = |value: &Option<SecretString>| value.as_ref().map(|value| value.expose().to_owned()).unwrap_or_default();
        Ok(Credentials {
            username: expose(&details.username),
            password: expose(&details.password),
            totp: details.totp.as_ref().and_then(|totp| totp.code_now().ok()).map(|code| code.to_string()),
        })
    })
}

/// Logins for a page or app, best first (the core ranking shared with the extension).
/// `web_domain` may be a bare host (taken as https) or a full URL: pass the URL when the scheme is
/// known so https-only logins are never offered on http.
#[uniffi::export]
pub fn find_logins(web_domain: Option<String>, package_name: Option<String>) -> Result<Vec<Item>> {
    matching::ranked(keycove_core::matching::Want::Logins, web_domain.as_deref(), package_name.as_deref())
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct LoginInput {
    /// `None` adds a new login.
    pub id: Option<String>,
    pub title: String,
    pub username: String,
    pub password: String,
    /// A bare domain gets `https://`.
    pub url: Option<String>,
    /// Android package the login is used in.
    pub package_name: Option<String>,
    pub app_name: Option<String>,
    pub notes: Option<String>,
    /// Base32 or `otpauth://`; empty removes it, `None` keeps it.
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

/// Adds or updates a login; returns its id. For older save screens; captures use [`save_offer`].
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
                    ..AppLink::default()
                });
            }
        }
        let old_password = details.password.as_ref().map(|password| password.expose().to_owned()).unwrap_or_default();
        if !old_password.is_empty() && old_password != input.password {
            // Oldest first, as the editor keeps it.
            details.password_history.push(keycove_core::model::PastPassword {
                password: SecretString::new(&old_password),
                replaced_at: keycove_core::now_ms(),
            });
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
        keycove_core::site_icons::borrow(vault, id);
        Ok(id.to_string())
    })
}

/// Restorable on other devices.
#[uniffi::export]
pub fn trash_item(id: String) -> Result<()> {
    let id = parse_id(&id)?;
    with_vault(|vault| Ok(vault.edit_overview(id, |overview| overview.trashed = true)?))
}

/// Trashes several items; already trashed ones are skipped. See [`organize::bulk_apply`] for a count.
#[uniffi::export]
pub fn trash_items(ids: Vec<String>) -> Result<()> {
    organize::bulk_apply(ids, "trash".into(), None).map(|_| ())
}

#[uniffi::export]
pub fn set_favorite(id: String, favorite: bool) -> Result<()> {
    let id = parse_id(&id)?;
    with_vault(|vault| Ok(vault.edit_overview(id, |overview| overview.favorite = favorite)?))
}

/// Orders a site's logins (sort or drag); used by autofill, desktop and the extension. Synced
/// without bumping edit times.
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

#[uniffi::export]
pub fn restore_item(id: String) -> Result<()> {
    let id = parse_id(&id)?;
    with_vault(|vault| Ok(vault.edit_overview(id, |overview| overview.trashed = false)?))
}

/// Deletes for good on every synced device.
#[uniffi::export]
pub fn delete_item(id: String) -> Result<()> {
    let id = parse_id(&id)?;
    with_vault(|vault| Ok(vault.delete(id)?))
}

/// Empties the trash (not locked sections). Returns how many were removed.
#[uniffi::export]
pub fn empty_trash() -> Result<u32> {
    with_vault(|vault| Ok(vault.empty_trash()? as u32))
}

/// Records a use (copy or fill) for "recent". Call on every copy. Doesn't bump "last changed",
/// but syncs.
#[uniffi::export]
pub fn record_use(id: String) -> Result<()> {
    let id = parse_id(&id)?;
    with_vault(|vault| Ok(vault.record_use(id)?))
}

/// Older name of [`record_use`].
#[uniffi::export]
pub fn mark_used(id: String) -> Result<()> {
    record_use(id)
}

/// Links login `id` to app `app_id` on `platform` (`android`/`ios`) after a fill, so it matches by
/// link next time. Quiet like [`record_use`]. Returns false for a blank id, a non-login, or an
/// existing link (any case). `signer`: the app's signing certificate, SHA-256 in hex, on Android; it
/// replaces the link's. The caller schedules sync on `true`.
#[uniffi::export]
pub fn link_app(id: String, platform: String, app_id: String, name: String, signer: String) -> Result<bool> {
    let platform = catalog::platform_of(&platform.trim().to_ascii_lowercase())
        .ok_or_else(|| KeycoveError::Failed(format!("Unknown platform: {platform}")))?;
    let id = parse_id(&id)?;
    with_vault(|vault| {
        Ok(keycove_core::apps::link_app(vault, id, AppLink { platform, id: app_id, title: String::new(), name, signer })?)
    })
}

/// Marks a backup code used or unused. Returns the mark time, ms.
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

/// The whole vault sealed, for a backup or another device.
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

/// Merges another device's backup or sync file.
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

/// Hex device id; its snapshot is `kc-<vault id>-<device id>.kcsnap`.
#[uniffi::export]
pub fn device_id() -> Result<String> {
    with_vault(|vault| Ok(vault.device_id()?.to_hex()))
}

/// Changes whenever snapshot content changes, to skip empty uploads.
#[uniffi::export]
pub fn sync_fingerprint() -> Result<Vec<u8>> {
    with_vault(|vault| Ok(vault.sync_fingerprint().to_vec()))
}

/// Vault id of a snapshot, readable before the password.
#[uniffi::export]
pub fn snapshot_vault_id(snapshot: Vec<u8>) -> Option<String> {
    sync::peek(&snapshot).ok().map(|info| info.vault_id.to_string())
}

/// Seals non-item shared data (look, picture) under a label for the vault's devices.
#[uniffi::export]
pub fn seal_shared(label: String, plain: Vec<u8>) -> Result<Vec<u8>> {
    with_vault(|vault| Ok(vault.seal_shared(&label, &plain)?))
}

#[uniffi::export]
pub fn open_shared(label: String, sealed: Vec<u8>) -> Result<Vec<u8>> {
    with_vault(|vault| Ok(vault.open_shared(&label, &sealed)?.expose().to_vec()))
}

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

/// Display name for a site: `accounts.google.com` → `Google`.
#[uniffi::export]
pub fn site_name(url: String) -> String {
    core_site_name(&url)
}

/// Host as screens show it: lowercase, no `www.`, port or credentials; empty when none.
#[uniffi::export]
pub fn host_of(url: String) -> String {
    keycove_core::model::host_of(&url)
}

/// Registrable domain: `accounts.google.com` → `google.com`.
#[uniffi::export]
pub fn site_domain(url: String) -> String {
    registrable_domain(&url)
}

#[cfg(test)]
mod tests;
