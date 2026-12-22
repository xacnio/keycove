// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! On-disk layout: [`app_dir`] for shared files, [`profile_dir`] per profile.
//! The first profile's folder is the app folder itself.

use keycove_core::VaultId;
use keycove_core::profiles::{self, Profiles};
use keycove_core::settings as core_settings;
use keycove_crypto::{AccountSecretKey, Key, SecretBytes};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

/// Files shared by every profile.
pub fn app_dir() -> PathBuf {
    // Debug builds can point at a throwaway folder.
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("KEYCOVE_DATA_DIR") {
        let dir = PathBuf::from(dir);
        let _ = std::fs::create_dir_all(&dir);
        return dir;
    }
    let dir = dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Keycove");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Cached profile list; read from disk on first use.
static PROFILES: Mutex<Option<Profiles>> = Mutex::new(None);

pub fn profiles() -> Profiles {
    let mut kept = PROFILES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    kept.get_or_insert_with(|| Profiles::load(&app_dir())).clone()
}

/// Changes and saves the profile list. On failure nothing changes.
pub fn change_profiles<T>(change: impl FnOnce(&mut Profiles) -> Result<T, String>) -> Result<T, String> {
    let mut kept = PROFILES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut profiles = kept.get_or_insert_with(|| Profiles::load(&app_dir())).clone();
    let value = change(&mut profiles)?;
    profiles.save(&app_dir())?;
    *kept = Some(profiles);
    Ok(value)
}

pub fn active_profile() -> String {
    profiles().active
}

/// Suffix for device-wide names (Hello keys) of non-first profiles, to keep them apart.
pub fn profile_tag() -> Option<String> {
    Some(active_profile()).filter(|id| id != profiles::FIRST)
}

pub fn profile_dir() -> PathBuf {
    let dir = Profiles::folder(&app_dir(), &active_profile());
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Whether this profile opened this vault before. Ask before [`note_vault`].
pub fn knows_vault(vault: VaultId) -> bool {
    profiles().get(&active_profile()).is_some_and(|profile| profile.vault_id.as_deref() == Some(vault.to_string().as_str()))
}

/// The profile's vault was reset or replaced on purpose; the next one is new to it.
pub fn forget_vault() {
    let id = active_profile();
    if profiles().get(&id).is_some_and(|profile| profile.vault_id.is_some()) {
        let _ = change_profiles(|profiles| Ok(profiles.set_vault_id(&id, None)));
    }
}

/// Records the vault id on its profile so sync can tell this device's vaults from a stranger's.
pub fn note_vault(vault: VaultId) {
    let id = active_profile();
    if knows_vault(vault) {
        return;
    }
    let _ = change_profiles(|profiles| Ok(profiles.set_vault_id(&id, Some(vault.to_string()))));
}

/// Other profiles' vaults on this device, which sync keeps alongside.
pub fn sibling_vaults() -> Vec<VaultId> {
    profiles().sibling_vaults(&active_profile()).iter().filter_map(|hex| keycove_sync::names::parse_vault_id(hex)).collect()
}

/// Generator options from the shared `generator::OPTIONS_FILE`; defaults until saved.
pub fn generator_options() -> keycove_core::generator::PasswordRules {
    keycove_core::generator::read_options(&profile_dir().join(keycove_core::generator::OPTIONS_FILE))
}

/// Saves normalized options and returns them. If saving fails they still apply until exit.
pub fn save_generator_options(rules: keycove_core::generator::PasswordRules) -> keycove_core::generator::PasswordRules {
    keycove_core::generator::write_options(&profile_dir().join(keycove_core::generator::OPTIONS_FILE), rules).unwrap_or_else(|_| rules.normalized())
}

pub const VAULT_FILE: &str = "vault.kcvault";

pub fn vault_path() -> PathBuf {
    profile_dir().join(VAULT_FILE)
}

fn secret_key_path() -> PathBuf {
    profile_dir().join("device.key")
}

pub fn vault_exists() -> bool {
    vault_path().exists()
}

/// Sealed to this user and computer: TPM (or DPAPI) on Windows, login keychain on macOS.
pub fn save_secret_key(key: &AccountSecretKey) -> Result<(), String> {
    let protected = crate::platform::protect(key.as_bytes())?;
    write_private(&secret_key_path(), &protected)
}

/// Used on reset.
pub fn forget_secret_key() {
    let _ = std::fs::remove_file(secret_key_path());
}

pub fn load_secret_key() -> Option<AccountSecretKey> {
    let protected = std::fs::read(secret_key_path()).ok()?;
    let plain = crate::platform::unprotect(&protected).ok()?;
    let bytes: &[u8; 16] = plain.expose().try_into().ok()?;
    let key = AccountSecretKey::from_bytes(bytes);
    // Written unsealed (macOS before the keychain): seal it now.
    if crate::platform::is_unprotected(&protected) {
        let _ = save_secret_key(&key);
    }
    Some(key)
}

pub fn write_private(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    // Our own new file, closed to others from the start: in a shared folder someone could have made
    // one with a name they can guess.
    let random: [u8; 8] = keycove_crypto::random_array().map_err(|error| error.to_string())?;
    let temporary = path.with_file_name(format!(".keycove-{:016x}.tmp", u64::from_le_bytes(random)));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options
        .open(&temporary)
        .and_then(|mut file| file.write_all(bytes))
        .and_then(|()| std::fs::rename(&temporary, path));
    written.map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        error.to_string()
    })
}

/// Inside the device seal, a second one with a key only the open vault gives
/// (`UnlockedVault::device_files_key`): the device key alone is in reach of every program of the user.
const VAULT_MAGIC: &[u8] = b"KCVF1";
const VAULT_CONTEXT: &[u8] = b"keycove/v1/vault-file";

pub fn protect_with(key: &Key, data: &[u8]) -> Result<Vec<u8>, String> {
    let sealed = keycove_crypto::seal::seal(key, data, VAULT_CONTEXT).map_err(|error| error.to_string())?;
    crate::platform::protect(&[VAULT_MAGIC, &sealed].concat())
}

/// `true`: an older version wrote it without the vault's seal, so it is due for a new one.
pub fn unprotect_with(key: &Key, data: &[u8]) -> Result<(SecretBytes, bool), String> {
    let plain = crate::platform::unprotect(data)?;
    match plain.expose().strip_prefix(VAULT_MAGIC) {
        Some(sealed) => {
            let opened = keycove_crypto::seal::open(key, sealed, VAULT_CONTEXT).map_err(|error| error.to_string())?;
            Ok((opened, crate::platform::is_unprotected(data)))
        }
        None => Ok((plain, true)),
    }
}

/// The vault got new keys: what this device keeps under the old ones follows.
pub fn reseal(paths: &[std::path::PathBuf], old: &Key, new: &Key) {
    for path in paths {
        let Ok(sealed) = std::fs::read(path) else {
            continue;
        };
        let moved = unprotect_with(old, &sealed).and_then(|(plain, _)| protect_with(new, plain.expose()));
        if moved.and_then(|sealed| write_private(path, &sealed)).is_err() {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Minutes without input before locking. 0 = never.
    pub auto_lock_minutes: u32,
    pub clipboard_seconds: u32,
    pub reveal_seconds: u32,
    /// Lock when the OS locks or the computer sleeps.
    pub lock_with_system: bool,
    pub close_to_tray: bool,
    /// A sign-in start asks for the master password in a small window by the clock.
    pub unlock_at_startup: bool,
    /// Check for a newer release once a day (copies from GitHub; `update.rs`).
    pub auto_update: bool,
    /// Legacy device-local never-save list. Moved into the vault at next unlock
    /// (`VaultView::move_never_save_into_vault`), then emptied.
    pub never_save: Vec<String>,
    pub motion: crate::motion::Motion,
    pub theme: crate::theme::ThemeChoice,
    /// Off by default: fetching contacts every site in the vault. Browser-provided icons still arrive.
    pub fetch_icons: bool,
    /// Fill a login by itself when a page opens. Off by default: it gives the password to the page
    /// without a click, so a script injected into the right site could read it.
    pub fill_on_load: bool,
    /// Minutes away before the protected section locks. 0 = with the vault.
    pub section_lock_minutes: u32,
    /// Hidden sidebar entries. Technical kinds start hidden.
    pub hidden_nav: Vec<String>,
    /// Hide kinds with no items. Device-local, not part of the synced look.
    pub hide_empty_kinds: bool,
    pub ssh_agent: bool,
    pub quick_search: bool,
    pub quick_shortcut: crate::global_key::Shortcut,
    /// Device-local.
    pub quick_position: crate::quick::Position,
    /// Press Enter after auto-type. Device-local.
    pub quick_type_enter: bool,
    /// Windows: take the shortcut even when another program holds it (that program's stops working).
    pub quick_priority: bool,
    /// Set once `move_old_shortcut` ran. False in older settings, true in new ones.
    #[serde(default)]
    pub quick_shortcut_moved: bool,
    /// "tr" or "en"; empty follows the system.
    #[serde(default)]
    pub language: String,
    /// Accent id from `keycove_core::look::ACCENTS`.
    pub accent: String,
    /// Backdrop id, "photo:<id>" or "custom:<file name>" (`look::parse_wallpaper`).
    pub backdrop: String,
    /// Sync accent and background (picture included) across devices.
    pub sync_look: bool,
    /// Last accent or background change, Unix ms. Newer look wins.
    pub look_changed_at: i64,
    /// Background blur percent. Device-local.
    pub picture_blur: u8,
    /// Background dim percent. Device-local.
    pub picture_dim: u8,
    /// App icon id from `app_icon`. Device-local.
    pub app_icon: String,
    /// Notify when renewals are due or within a week (counts only).
    pub renewal_notifications: bool,
    /// Local hour, one of `RENEWAL_HOUR_CHOICES`.
    pub renewal_hour: u32,
    /// Group a site's logins under one expandable row. Device-local.
    pub group_sites: bool,
    /// Folded sidebar tag paths. Sealed per profile: tag names are vault data.
    #[serde(skip)]
    pub folded_tags: Vec<String>,
    /// Start list key (`vault_view::start_screen`): "last", "all" (or empty), "fav", "kind:login",
    /// "tag:Work/Dev"… Device-local, sealed because tag names are vault data.
    #[serde(skip)]
    pub start_screen: String,
    /// List open when the vault was last left; where "last" opens.
    #[serde(skip)]
    pub last_place: String,
}

impl Settings {
    /// The picked language, else the system's.
    /// For the locked app: folded tags and the start list are the vault's.
    pub fn without_places(&self) -> Self {
        Self { folded_tags: Vec::new(), start_screen: String::new(), last_place: String::new(), ..self.clone() }
    }

    pub fn lang(&self) -> keycove_i18n::Lang {
        keycove_i18n::Lang::from_code(&self.language).unwrap_or_else(keycove_i18n::Lang::system)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_lock_minutes: core_settings::AUTO_LOCK_MINUTES,
            clipboard_seconds: core_settings::CLIPBOARD_SECONDS,
            reveal_seconds: core_settings::REVEAL_SECONDS,
            lock_with_system: true,
            close_to_tray: true,
            unlock_at_startup: true,
            auto_update: true,
            never_save: Vec::new(),
            motion: crate::motion::Motion::default(),
            theme: crate::theme::ThemeChoice::default(),
            fetch_icons: false,
            fill_on_load: false,
            section_lock_minutes: keycove_core::settings::SECTION_LOCK_MINUTES,
            hidden_nav: keycove_core::look::default_hidden(),
            hide_empty_kinds: false,
            ssh_agent: false,
            quick_search: true,
            quick_shortcut: crate::global_key::Shortcut::default(),
            quick_position: crate::quick::Position::default(),
            quick_type_enter: true,
            quick_priority: false,
            quick_shortcut_moved: true,
            language: String::new(),
            accent: keycove_core::look::DEFAULT_ACCENT.to_owned(),
            backdrop: keycove_core::look::DEFAULT_BACKDROP.to_owned(),
            sync_look: true,
            look_changed_at: 0,
            picture_blur: 0,
            picture_dim: keycove_core::look::DEFAULT_DIM,
            app_icon: crate::app_icon::DEFAULT.to_owned(),
            renewal_notifications: core_settings::RENEWAL_NOTIFICATIONS,
            renewal_hour: core_settings::RENEWAL_HOUR,
            group_sites: true,
            folded_tags: Vec::new(),
            start_screen: String::new(),
            last_place: String::new(),
        }
    }
}

/// Sealed legacy never-save list: it reveals where the owner has accounts, and `settings.json`
/// is readable by any program. Deleted once the list moved into the vault.
fn never_save_path() -> std::path::PathBuf {
    profile_dir().join("never-save.sealed")
}

/// Sealed folded tags (`organize::toggle_folded` and friends maintain the list).
fn folded_tags_path() -> std::path::PathBuf {
    profile_dir().join("folded-tags.sealed")
}

/// Sealed start screen and last place.
fn start_screen_path() -> std::path::PathBuf {
    profile_dir().join("start-screen.sealed")
}

/// Empty while both are defaults.
fn start_screen_list(settings: &Settings) -> Vec<String> {
    if settings.start_screen.is_empty() && settings.last_place.is_empty() {
        return Vec::new();
    }
    vec![settings.start_screen.clone(), settings.last_place.clone()]
}

/// Folded tags, the start screen and the last place.
pub fn save_places(settings: &Settings, key: &Key) -> Result<(), String> {
    save_sealed(&folded_tags_path(), &settings.folded_tags, Some(key))?;
    save_sealed(&start_screen_path(), &start_screen_list(settings), Some(key))
}

pub fn load_places(settings: &mut Settings, key: &Key) {
    let (folded, old_folded) = load_sealed(&folded_tags_path(), Some(key));
    let (start, old_start) = load_sealed(&start_screen_path(), Some(key));
    let mut start = start.into_iter();
    settings.folded_tags = folded;
    settings.start_screen = start.next().unwrap_or_default();
    settings.last_place = start.next().unwrap_or_default();
    if old_folded || old_start {
        let _ = save_places(settings, key);
    }
}

/// What [`reseal`] moves to a renewed vault's key.
pub fn place_paths() -> [std::path::PathBuf; 2] {
    [folded_tags_path(), start_screen_path()]
}

/// `settings.json` content: everything but the site list.
fn settings_json(settings: &Settings) -> Result<Vec<u8>, String> {
    let mut value = serde_json::to_value(settings).map_err(|error| error.to_string())?;
    if let Some(fields) = value.as_object_mut() {
        fields.remove("never_save");
    }
    serde_json::to_vec_pretty(&value).map_err(|error| error.to_string())
}

/// Per-profile settings (look and hidden sidebar entries, which sync with the look). The first
/// profile keeps them in the app's `settings.json`, others in their own folder.
const PROFILE_KEYS: [&str; 7] = ["accent", "backdrop", "sync_look", "look_changed_at", "picture_blur", "picture_dim", "hidden_nav"];

type Fields = serde_json::Map<String, serde_json::Value>;

fn read_fields(path: &std::path::Path) -> Option<Fields> {
    serde_json::from_slice::<Fields>(&std::fs::read(path).ok()?).ok()
}

/// Splits `all` into the app file (keeping the first profile's look from `app`) and the profile's.
fn split_settings(mut all: Fields, app: Option<Fields>) -> (Fields, Fields) {
    let mut own = Fields::new();
    for key in PROFILE_KEYS {
        if let Some(value) = all.remove(key) {
            own.insert(key.to_owned(), value);
        }
        if let Some(value) = app.as_ref().and_then(|app| app.get(key)) {
            all.insert(key.to_owned(), value.clone());
        }
    }
    (all, own)
}

/// A non-first profile's settings: the app's, with its own look (defaults until it has one).
fn join_settings(mut app: Fields, own: Option<Fields>) -> Fields {
    app.remove("never_save");
    for key in PROFILE_KEYS {
        app.remove(key);
    }
    for (key, value) in own.unwrap_or_default() {
        if PROFILE_KEYS.contains(&key.as_str()) {
            app.insert(key, value);
        }
    }
    app
}

pub fn save_settings(settings: &Settings) -> Result<(), String> {
    let bytes = settings_json(settings)?;
    // List first: a failure leaves it in `settings.json`.
    save_sealed(&never_save_path(), &settings.never_save, None)?;
    let app_file = app_dir().join("settings.json");
    if profile_tag().is_none() {
        return write_private(&app_file, &bytes);
    }
    let all: Fields = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    let (app, own) = split_settings(all, read_fields(&app_file));
    let pretty = |fields: &Fields| serde_json::to_vec_pretty(fields).map_err(|error| error.to_string());
    write_private(&profile_dir().join("settings.json"), &pretty(&own)?)?;
    write_private(&app_file, &pretty(&app)?)
}

/// None: no file.
fn save_sealed(path: &std::path::Path, list: &[String], key: Option<&Key>) -> Result<(), String> {
    if list.is_empty() {
        let _ = std::fs::remove_file(path);
        return Ok(());
    }
    let json = zeroize::Zeroizing::new(serde_json::to_vec(list).map_err(|error| error.to_string())?);
    let sealed = match key {
        Some(key) => protect_with(key, &json)?,
        None => crate::platform::protect(&json)?,
    };
    write_private(path, &sealed)
}

/// With `true` when it is due for a new seal ([`unprotect_with`]).
fn load_sealed(path: &std::path::Path, key: Option<&Key>) -> (Vec<String>, bool) {
    let Ok(sealed) = std::fs::read(path) else {
        return (Vec::new(), false);
    };
    let opened = match key {
        Some(key) => unprotect_with(key, &sealed),
        None => crate::platform::unprotect(&sealed).map(|plain| (plain, false)),
    };
    opened.map_or((Vec::new(), false), |(plain, old)| (serde_json::from_slice(plain.expose()).unwrap_or_default(), old))
}

pub fn load_settings() -> Settings {
    let app_file = app_dir().join("settings.json");
    let mut settings = if profile_tag().is_none() {
        load_settings_from(std::fs::read(&app_file).ok())
    } else {
        let fields = join_settings(read_fields(&app_file).unwrap_or_default(), read_fields(&profile_dir().join("settings.json")));
        serde_json::from_value(serde_json::Value::Object(fields)).unwrap_or_default()
    };
    // Unknown timeouts (old or hand-edited) snap to the default so the UI can show the one in force.
    settings.auto_lock_minutes = core_settings::choose(settings.auto_lock_minutes, &core_settings::AUTO_LOCK_CHOICES, core_settings::AUTO_LOCK_MINUTES);
    settings.clipboard_seconds = core_settings::choose(settings.clipboard_seconds, &core_settings::CLIPBOARD_CHOICES, core_settings::CLIPBOARD_SECONDS);
    settings.reveal_seconds = core_settings::choose(settings.reveal_seconds, &core_settings::REVEAL_CHOICES, core_settings::REVEAL_SECONDS);
    settings.renewal_hour = core_settings::choose(settings.renewal_hour, &core_settings::RENEWAL_HOUR_CHOICES, core_settings::RENEWAL_HOUR);
    let moved = move_old_shortcut(&mut settings);
    if settings.never_save.is_empty() {
        settings.never_save = load_sealed(&never_save_path(), None).0;
        if moved {
            let _ = save_settings(&settings);
        }
    } else {
        // Legacy list in `settings.json`: move it to the sealed file.
        let _ = save_settings(&settings);
    }
    settings
}

/// One-time move of the old default shortcut (Ctrl+Alt+X) to Ctrl+Alt+A. User picks stay,
/// including Ctrl+Alt+X picked later. Returns whether settings changed.
fn move_old_shortcut(settings: &mut Settings) -> bool {
    if settings.quick_shortcut_moved {
        return false;
    }
    settings.quick_shortcut_moved = true;
    if settings.quick_shortcut == crate::global_key::Shortcut::old_default() {
        settings.quick_shortcut = crate::global_key::Shortcut::default();
    }
    true
}

fn load_settings_from(bytes: Option<Vec<u8>>) -> Settings {
    bytes.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folded_tags_stay_out_of_settings_json() {
        let settings = Settings { folded_tags: vec!["Bank/Cards".to_owned()], ..Settings::default() };
        let json = String::from_utf8(settings_json(&settings).unwrap()).unwrap();
        assert!(!json.contains("Bank/Cards") && !json.contains("folded_tags"));
        assert!(load_settings_from(Some(json.into_bytes())).folded_tags.is_empty());
    }

    #[test]
    fn the_start_screen_stays_out_of_settings_json() {
        let settings = Settings { start_screen: "tag:Bank/Cards".to_owned(), last_place: "tag:Work".to_owned(), ..Settings::default() };
        let json = String::from_utf8(settings_json(&settings).unwrap()).unwrap();
        assert!(!json.contains("Bank/Cards") && !json.contains("Work") && !json.contains("start_screen") && !json.contains("last_place"));
        let back = load_settings_from(Some(json.into_bytes()));
        assert!(back.start_screen.is_empty() && back.last_place.is_empty());
        // Sealed as a pair; nothing while both are defaults.
        assert_eq!(start_screen_list(&settings), ["tag:Bank/Cards", "tag:Work"]);
        assert!(start_screen_list(&Settings::default()).is_empty());
        let last_only = Settings { last_place: "fav".to_owned(), ..Settings::default() };
        assert_eq!(start_screen_list(&last_only), ["", "fav"]);
    }

    #[test]
    fn the_sites_without_save_offers_stay_out_of_settings_json() {
        let settings = Settings { never_save: vec!["bank.example".to_owned()], ..Settings::default() };
        let json = String::from_utf8(settings_json(&settings).unwrap()).unwrap();
        assert!(!json.contains("bank.example") && !json.contains("never_save"));
        // Legacy settings.json still reads so the list can move.
        let old = load_settings_from(Some(br#"{"never_save":["bank.example"]}"#.to_vec()));
        assert_eq!(old.never_save, ["bank.example"]);
        let back = load_settings_from(Some(json.into_bytes()));
        assert_eq!(back.auto_lock_minutes, settings.auto_lock_minutes);
        assert!(back.never_save.is_empty());
    }

    #[test]
    fn each_profile_keeps_its_own_look() {
        let fields = |json: &str| serde_json::from_str::<Fields>(json).unwrap();
        // Second profile active: its look goes to its folder, the first's stays in the app file.
        let saved = fields(r#"{"accent":"rose","picture_dim":10,"theme":"light","auto_lock_minutes":1}"#);
        let app = fields(r#"{"accent":"violet","picture_dim":50,"theme":"dark","auto_lock_minutes":5}"#);
        let (app, own) = split_settings(saved, Some(app));
        assert_eq!(app, fields(r#"{"accent":"violet","picture_dim":50,"theme":"light","auto_lock_minutes":1}"#));
        assert_eq!(own, fields(r#"{"accent":"rose","picture_dim":10}"#));
        // Read back: app settings with the profile's look; a new profile gets defaults.
        let back = join_settings(app.clone(), Some(own));
        assert_eq!(back, fields(r#"{"accent":"rose","picture_dim":10,"theme":"light","auto_lock_minutes":1}"#));
        let fresh: Settings = serde_json::from_value(serde_json::Value::Object(join_settings(app, None))).unwrap();
        assert_eq!(fresh.accent, Settings::default().accent);
        assert_eq!(fresh.auto_lock_minutes, 1);
    }

    #[test]
    fn older_settings_sync_the_look() {
        let settings = load_settings_from(Some(br#"{"accent":"rose","backdrop":"ocean"}"#.to_vec()));
        assert_eq!(settings.accent, "rose");
        assert!(settings.sync_look);
        assert_eq!(settings.look_changed_at, 0);
        // Older settings: on, at the default hour.
        assert!(settings.renewal_notifications);
        assert_eq!(settings.renewal_hour, core_settings::RENEWAL_HOUR);
    }

    #[test]
    fn the_old_default_shortcut_moves_once() {
        use crate::global_key::Shortcut;
        // Old settings on Ctrl+Alt+X move to Ctrl+Alt+A once.
        let old = br#"{"quick_search":true,"quick_shortcut":{"ctrl":true,"alt":true,"shift":false,"win":false,"key":"X"}}"#;
        let mut settings = load_settings_from(Some(old.to_vec()));
        assert!(!settings.quick_shortcut_moved);
        assert!(move_old_shortcut(&mut settings));
        assert_eq!(settings.quick_shortcut, Shortcut::default());
        assert!(!move_old_shortcut(&mut settings));
        // Picked again later, Ctrl+Alt+X stays.
        settings.quick_shortcut = Shortcut::old_default();
        let mut back = load_settings_from(Some(settings_json(&settings).unwrap()));
        assert!(!move_old_shortcut(&mut back));
        assert_eq!(back.quick_shortcut, Shortcut::old_default());
        let own = br#"{"quick_shortcut":{"ctrl":true,"alt":false,"shift":true,"win":false,"key":"K"}}"#;
        let mut settings = load_settings_from(Some(own.to_vec()));
        assert!(move_old_shortcut(&mut settings));
        assert_eq!(settings.quick_shortcut.key, "K");
        let mut fresh = load_settings_from(None);
        assert_eq!(fresh.quick_shortcut, Shortcut::default());
        assert!(!move_old_shortcut(&mut fresh));
    }

    #[test]
    fn quick_search_opens_top_center_unless_moved() {
        use crate::quick::Position;
        assert_eq!(load_settings_from(Some(b"{}".to_vec())).quick_position, Position::TopCenter);
        let settings = Settings { quick_position: Position::BottomRight, ..Settings::default() };
        let json = settings_json(&settings).unwrap();
        assert!(String::from_utf8_lossy(&json).contains(r#""quick_position": "bottom_right""#));
        assert_eq!(load_settings_from(Some(json)).quick_position, Position::BottomRight);
        // Unknown position from a newer version keeps the other settings.
        let newer = load_settings_from(Some(br#"{"quick_position":"middle","auto_lock_minutes":1}"#.to_vec()));
        assert_eq!(newer.quick_position, Position::TopCenter);
        assert_eq!(newer.auto_lock_minutes, 1);
    }

    #[test]
    fn auto_type_presses_enter_unless_turned_off() {
        assert!(load_settings_from(Some(b"{}".to_vec())).quick_type_enter);
        assert!(load_settings_from(None).quick_type_enter);
        let settings = Settings { quick_type_enter: false, ..Settings::default() };
        let json = settings_json(&settings).unwrap();
        assert!(!load_settings_from(Some(json)).quick_type_enter);
    }
}
