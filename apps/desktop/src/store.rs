//! Where the vault, the device-held Secret Key and settings live on disk.
//!
//! Two folders: the app's own ([`app_dir`]: the profile list, app-wide settings, browser pairings,
//! the device's TPM key) and the active profile's ([`profile_dir`]: its vault, Secret Key, Hello
//! files, sync sign-in and state, look, rollback mark…). The first profile's folder is the app's
//! own, so a device with one profile keeps every file where it always was.

use keycove_core::VaultId;
use keycove_core::profiles::{self, Profiles};
use keycove_core::settings as core_settings;
use keycove_crypto::AccountSecretKey;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

/// The app's own folder: what every profile shares.
pub fn app_dir() -> PathBuf {
    // Development builds can point at a throwaway folder.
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

/// The profile list as last read or changed; read from disk the first time.
static PROFILES: Mutex<Option<Profiles>> = Mutex::new(None);

/// The profiles on this device.
pub fn profiles() -> Profiles {
    let mut kept = PROFILES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    kept.get_or_insert_with(|| Profiles::load(&app_dir())).clone()
}

/// Changes the profile list and saves it. On failure nothing changes.
pub fn change_profiles<T>(change: impl FnOnce(&mut Profiles) -> Result<T, String>) -> Result<T, String> {
    let mut kept = PROFILES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut profiles = kept.get_or_insert_with(|| Profiles::load(&app_dir())).clone();
    let value = change(&mut profiles)?;
    profiles.save(&app_dir())?;
    *kept = Some(profiles);
    Ok(value)
}

/// The id of the profile in use.
pub fn active_profile() -> String {
    profiles().active
}

/// The active profile's id when it is not the first: what its names on this device (Hello's
/// keys) carry so they don't meet the first profile's, which keep the names they always had.
pub fn profile_tag() -> Option<String> {
    Some(active_profile()).filter(|id| id != profiles::FIRST)
}

/// The active profile's folder: its vault and everything kept next to it.
pub fn profile_dir() -> PathBuf {
    let dir = Profiles::folder(&app_dir(), &active_profile());
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Notes the open vault's id on its profile, so sync tells this device's other vaults apart from
/// a stranger's in the same account.
pub fn note_vault(vault: VaultId) {
    let id = active_profile();
    if profiles().get(&id).is_some_and(|profile| profile.vault_id.as_deref() == Some(vault.to_string().as_str())) {
        return;
    }
    let _ = change_profiles(|profiles| Ok(profiles.set_vault_id(&id, Some(vault.to_string()))));
}

/// The vaults of this device's other profiles: sync keeps them next to this one.
pub fn sibling_vaults() -> Vec<VaultId> {
    profiles().sibling_vaults(&active_profile()).iter().filter_map(|hex| keycove_sync::names::parse_vault_id(hex)).collect()
}

/// The profile's password generator options: the file every app keeps them in
/// (`keycove_core::generator::OPTIONS_FILE`), so the generator page and the editor's start where
/// the last one left off. The defaults until there are some.
pub fn generator_options() -> keycove_core::generator::PasswordRules {
    keycove_core::generator::read_options(&profile_dir().join(keycove_core::generator::OPTIONS_FILE))
}

/// Keeps the generator options (normalized, as `keycove_core::generator::write_options` does) and
/// returns them as kept. Not kept, they still count until the app closes.
pub fn save_generator_options(rules: keycove_core::generator::PasswordRules) -> keycove_core::generator::PasswordRules {
    keycove_core::generator::write_options(&profile_dir().join(keycove_core::generator::OPTIONS_FILE), rules).unwrap_or_else(|_| rules.normalized())
}

/// The vault's file in a profile's folder.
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

/// The Secret Key, sealed so only this user on this computer can read it: in the TPM (or with DPAPI without one) on Windows,
/// with a key in the login keychain on macOS.
pub fn save_secret_key(key: &AccountSecretKey) -> Result<(), String> {
    let protected = crate::platform::protect(key.as_bytes())?;
    write_private(&secret_key_path(), &protected)
}

/// Removes the Secret Key from this device, when Keycove is reset.
pub fn forget_secret_key() {
    let _ = std::fs::remove_file(secret_key_path());
}

pub fn load_secret_key() -> Option<AccountSecretKey> {
    let protected = std::fs::read(secret_key_path()).ok()?;
    let plain = crate::platform::unprotect(&protected).ok()?;
    let bytes: &[u8; 16] = plain.expose().try_into().ok()?;
    let key = AccountSecretKey::from_bytes(bytes);
    // Written before this system sealed it (macOS before the keychain): seal it now.
    if crate::platform::is_unprotected(&protected) {
        let _ = save_secret_key(&key);
    }
    Some(key)
}

pub fn write_private(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, bytes).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&temporary, path).map_err(|error| error.to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Lock after this many minutes without input. 0 = never.
    pub auto_lock_minutes: u32,
    /// Seconds before a copied secret is wiped from the clipboard.
    pub clipboard_seconds: u32,
    /// Seconds a revealed password stays visible.
    pub reveal_seconds: u32,
    /// Lock when Windows locks or the computer sleeps.
    pub lock_with_system: bool,
    /// Closing the window keeps Keycove running in the notification area.
    pub close_to_tray: bool,
    /// Sites (registrable domains) where the browser never offers to save a login, as an older
    /// Keycove kept them on this device. The list lives in the vault now
    /// (`UnlockedVault::never_save`): this one moves there at the next unlock and is then emptied
    /// (`VaultView::move_never_save_into_vault`), which deletes its sealed file.
    pub never_save: Vec<String>,
    /// Animations: as Windows has them, always, or reduced.
    pub motion: crate::motion::Motion,
    /// Dark (the default), light, or as the system has it.
    pub theme: crate::theme::ThemeChoice,
    /// Ask sites for their icons when a login has none. Off by default: it is a request to every
    /// site in the vault. Icons the browser hands over need no request and arrive either way.
    pub fetch_icons: bool,
    /// Lock the protected section after this many minutes away from it. 0 = with the vault.
    pub section_lock_minutes: u32,
    /// Sidebar entries the person hid. The technical kinds start hidden: most people never
    /// keep a server or an SSH key.
    pub hidden_nav: Vec<String>,
    /// Kinds with no items stay out of the sidebar. Off by default: every kind not hidden shows,
    /// empty or not. Kept on this device only (not with the synced look).
    pub hide_empty_kinds: bool,
    /// Serve the SSH keys to Windows' OpenSSH as its agent. Off by default.
    pub ssh_agent: bool,
    /// Open quick search from any program with `quick_shortcut`.
    pub quick_search: bool,
    pub quick_shortcut: crate::global_key::Shortcut,
    /// Where on the screen quick search opens. Kept on this device only.
    pub quick_position: crate::quick::Position,
    /// Auto-type (Ctrl+Enter in quick search) presses Enter after the login. On by default;
    /// kept on this device only.
    pub quick_type_enter: bool,
    /// The shortcut has been through `move_old_shortcut`: an older Keycove's default
    /// (Ctrl+Alt+X) became the new one once. False in settings from before, true in new ones.
    #[serde(default)]
    pub quick_shortcut_moved: bool,
    /// "tr" or "en"; empty follows the system's language.
    #[serde(default)]
    pub language: String,
    /// The accent colour's id, from `keycove_core::look::ACCENTS`.
    pub accent: String,
    /// The window background as `keycove_core::look::parse_wallpaper` reads it: a backdrop's id,
    /// "photo:<id>" or "custom:<file name>".
    pub backdrop: String,
    /// Share the accent and background (the picture too) with the vault's other devices through
    /// sync.
    pub sync_look: bool,
    /// When the accent or background last changed, here or on another device (Unix ms). The
    /// newer look wins.
    pub look_changed_at: i64,
    /// How much a background picture is blurred, in percent. Kept on this device only.
    pub picture_blur: u8,
    /// How much a background picture is darkened, in percent. Kept on this device only.
    pub picture_dim: u8,
    /// The app icon's id, from `app_icon`. Kept on this device only.
    pub app_icon: String,
    /// A notification when renewal reminders fall due or come within a week (counts only).
    pub renewal_notifications: bool,
    /// The local hour those notifications come at, one of `RENEWAL_HOUR_CHOICES`.
    pub renewal_hour: u32,
    /// The item lists put a site's logins under one row that opens to show them. On by default;
    /// kept on this device only.
    pub group_sites: bool,
    /// The sidebar's folded tags (their paths, as `keycove_core::organize::shown_tags` reads
    /// them); the tree starts open. The profile's, sealed beside the never-save list: tag names
    /// are the vault's.
    #[serde(skip)]
    pub folded_tags: Vec<String>,
    /// The list the vault opens on after unlocking, as a key (`vault_view::start_screen`):
    /// "last", "all" (empty: the same), "fav", "kind:login", "tag:Work/Dev"… Kept on this device
    /// only, sealed beside the folded tags: a tag's name is the vault's.
    #[serde(skip)]
    pub start_screen: String,
    /// The list open when the vault was last left, in the same keys: where "last" opens.
    #[serde(skip)]
    pub last_place: String,
}

impl Settings {
    /// The language to show: the one picked, else the system's.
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
            never_save: Vec::new(),
            motion: crate::motion::Motion::default(),
            theme: crate::theme::ThemeChoice::default(),
            fetch_icons: false,
            section_lock_minutes: keycove_core::settings::SECTION_LOCK_MINUTES,
            hidden_nav: keycove_core::look::default_hidden(),
            hide_empty_kinds: false,
            ssh_agent: false,
            quick_search: true,
            quick_shortcut: crate::global_key::Shortcut::default(),
            quick_position: crate::quick::Position::default(),
            quick_type_enter: true,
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

/// Where an older Keycove kept the sites that never get a save offer, sealed like the Secret Key:
/// the list says where its owner has accounts, which `settings.json` (readable by any program)
/// must not. Kept only until the list has moved into the vault; empty, the file goes.
fn never_save_path() -> std::path::PathBuf {
    profile_dir().join("never-save.sealed")
}

/// Where the folded tags are kept, sealed the same way (`keycove_core::organize::toggle_folded`
/// and the rest keep the list).
fn folded_tags_path() -> std::path::PathBuf {
    profile_dir().join("folded-tags.sealed")
}

/// Where the start screen and the last place are kept, sealed the same way.
fn start_screen_path() -> std::path::PathBuf {
    profile_dir().join("start-screen.sealed")
}

/// The start screen and the last place as their sealed file keeps them: none while both are
/// the defaults.
fn start_screen_list(settings: &Settings) -> Vec<String> {
    if settings.start_screen.is_empty() && settings.last_place.is_empty() {
        return Vec::new();
    }
    vec![settings.start_screen.clone(), settings.last_place.clone()]
}

/// Keeps the start screen and the last place, and nothing else: for the last place, which
/// changes as the person moves around the vault.
pub fn save_start_screen(settings: &Settings) -> Result<(), String> {
    save_sealed(&start_screen_path(), &start_screen_list(settings))
}

/// What goes into `settings.json`: everything but the list of sites.
fn settings_json(settings: &Settings) -> Result<Vec<u8>, String> {
    let mut value = serde_json::to_value(settings).map_err(|error| error.to_string())?;
    if let Some(fields) = value.as_object_mut() {
        fields.remove("never_save");
    }
    serde_json::to_vec_pretty(&value).map_err(|error| error.to_string())
}

/// The settings that are a profile's rather than the app's: its look, and the sidebar entries it
/// hides (which sync with the look). The first profile keeps them in the app's `settings.json`,
/// as always; any other in its own folder's.
const PROFILE_KEYS: [&str; 7] = ["accent", "backdrop", "sync_look", "look_changed_at", "picture_blur", "picture_dim", "hidden_nav"];

type Fields = serde_json::Map<String, serde_json::Value>;

fn read_fields(path: &std::path::Path) -> Option<Fields> {
    serde_json::from_slice::<Fields>(&std::fs::read(path).ok()?).ok()
}

/// `all` (the settings as saved) split into the app's file, which keeps the first profile's look
/// from `app` (the app's file as it is), and the other profile's own file.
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

/// The settings of another profile than the first: the app's, with that profile's own look
/// (the defaults until it has one).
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
    // The list goes first: a failure here leaves it where it was, in `settings.json`.
    save_sealed(&never_save_path(), &settings.never_save)?;
    save_sealed(&folded_tags_path(), &settings.folded_tags)?;
    save_start_screen(settings)?;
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

/// Keeps a list sealed at `path` (none: no file).
fn save_sealed(path: &std::path::Path, list: &[String]) -> Result<(), String> {
    if list.is_empty() {
        let _ = std::fs::remove_file(path);
        return Ok(());
    }
    let json = zeroize::Zeroizing::new(serde_json::to_vec(list).map_err(|error| error.to_string())?);
    write_private(path, &crate::platform::protect(&json)?)
}

fn load_sealed(path: &std::path::Path) -> Vec<String> {
    let Ok(sealed) = std::fs::read(path) else {
        return Vec::new();
    };
    let Ok(plain) = crate::platform::unprotect(&sealed) else {
        return Vec::new();
    };
    serde_json::from_slice(plain.expose()).unwrap_or_default()
}

pub fn load_settings() -> Settings {
    let app_file = app_dir().join("settings.json");
    let mut settings = if profile_tag().is_none() {
        load_settings_from(std::fs::read(&app_file).ok())
    } else {
        let fields = join_settings(read_fields(&app_file).unwrap_or_default(), read_fields(&profile_dir().join("settings.json")));
        serde_json::from_value(serde_json::Value::Object(fields)).unwrap_or_default()
    };
    // A timeout that is none of the choices (from an older Keycove, or edited by hand) becomes
    // the default, so the settings can show which one is in force.
    settings.auto_lock_minutes = core_settings::choose(settings.auto_lock_minutes, &core_settings::AUTO_LOCK_CHOICES, core_settings::AUTO_LOCK_MINUTES);
    settings.clipboard_seconds = core_settings::choose(settings.clipboard_seconds, &core_settings::CLIPBOARD_CHOICES, core_settings::CLIPBOARD_SECONDS);
    settings.reveal_seconds = core_settings::choose(settings.reveal_seconds, &core_settings::REVEAL_CHOICES, core_settings::REVEAL_SECONDS);
    settings.renewal_hour = core_settings::choose(settings.renewal_hour, &core_settings::RENEWAL_HOUR_CHOICES, core_settings::RENEWAL_HOUR);
    settings.folded_tags = load_sealed(&folded_tags_path());
    let mut start = load_sealed(&start_screen_path()).into_iter();
    settings.start_screen = start.next().unwrap_or_default();
    settings.last_place = start.next().unwrap_or_default();
    let moved = move_old_shortcut(&mut settings);
    if settings.never_save.is_empty() {
        settings.never_save = load_sealed(&never_save_path());
        if moved {
            let _ = save_settings(&settings);
        }
    } else {
        // Written by a Keycove that kept the list in `settings.json`: it moves to the sealed file.
        let _ = save_settings(&settings);
    }
    settings
}

/// Once: quick search's shortcut, still an older Keycove's default (Ctrl+Alt+X), becomes today's
/// (Ctrl+Alt+A). One picked by the person stays, and so does Ctrl+Alt+X when picked again later.
/// True when the settings changed and should be saved.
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
        // Sealed as a pair; nothing at all while both are the defaults.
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
        // A settings.json from before still reads, so the list can move to its sealed file.
        let old = load_settings_from(Some(br#"{"never_save":["bank.example"]}"#.to_vec()));
        assert_eq!(old.never_save, ["bank.example"]);
        // The rest of the settings are what was saved.
        let back = load_settings_from(Some(json.into_bytes()));
        assert_eq!(back.auto_lock_minutes, settings.auto_lock_minutes);
        assert!(back.never_save.is_empty());
    }

    #[test]
    fn each_profile_keeps_its_own_look() {
        let fields = |json: &str| serde_json::from_str::<Fields>(json).unwrap();
        // Saved while a second profile is in use: its look goes to its folder, the first
        // profile's stays in the app's file, and the app's settings are shared.
        let saved = fields(r#"{"accent":"rose","picture_dim":10,"theme":"light","auto_lock_minutes":1}"#);
        let app = fields(r#"{"accent":"violet","picture_dim":50,"theme":"dark","auto_lock_minutes":5}"#);
        let (app, own) = split_settings(saved, Some(app));
        assert_eq!(app, fields(r#"{"accent":"violet","picture_dim":50,"theme":"light","auto_lock_minutes":1}"#));
        assert_eq!(own, fields(r#"{"accent":"rose","picture_dim":10}"#));
        // Read back: the app's settings with the profile's look; a new profile has the defaults.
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
        // From before the renewal notifications: on, at the hour every app starts with.
        assert!(settings.renewal_notifications);
        assert_eq!(settings.renewal_hour, core_settings::RENEWAL_HOUR);
    }

    #[test]
    fn the_old_default_shortcut_moves_once() {
        use crate::global_key::Shortcut;
        // Settings from before, still on Ctrl+Alt+X: it becomes Ctrl+Alt+A, once.
        let old = br#"{"quick_search":true,"quick_shortcut":{"ctrl":true,"alt":true,"shift":false,"win":false,"key":"X"}}"#;
        let mut settings = load_settings_from(Some(old.to_vec()));
        assert!(!settings.quick_shortcut_moved);
        assert!(move_old_shortcut(&mut settings));
        assert_eq!(settings.quick_shortcut, Shortcut::default());
        assert!(!move_old_shortcut(&mut settings));
        // Picked again afterwards, Ctrl+Alt+X stays: saved with the mark, it is not moved again.
        settings.quick_shortcut = Shortcut::old_default();
        let mut back = load_settings_from(Some(settings_json(&settings).unwrap()));
        assert!(!move_old_shortcut(&mut back));
        assert_eq!(back.quick_shortcut, Shortcut::old_default());
        // A shortcut of the person's own stays as it is.
        let own = br#"{"quick_shortcut":{"ctrl":true,"alt":false,"shift":true,"win":false,"key":"K"}}"#;
        let mut settings = load_settings_from(Some(own.to_vec()));
        assert!(move_old_shortcut(&mut settings));
        assert_eq!(settings.quick_shortcut.key, "K");
        // New settings start with today's default and nothing to move.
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
        // A position from a newer Keycove keeps the rest of the settings.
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
