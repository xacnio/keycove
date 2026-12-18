//! Where the vault, the device-held Secret Key and settings live on disk.

use keycove_i18n::t;
use keycove_crypto::AccountSecretKey;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub fn data_dir() -> PathBuf {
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

pub fn vault_path() -> PathBuf {
    data_dir().join("vault.kcvault")
}

fn secret_key_path() -> PathBuf {
    data_dir().join("device.key")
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
    /// Sites (registrable domains) where the browser never offers to save a login.
    pub never_save: Vec<String>,
    /// Animations: as Windows has them, always, or reduced.
    pub motion: crate::motion::Motion,
    /// Ask sites for their icons when a login has none. Off by default: it is a request to every
    /// site in the vault. Icons the browser hands over need no request and arrive either way.
    pub fetch_icons: bool,
    /// Lock the protected section after this many minutes away from it. 0 = with the vault.
    pub section_lock_minutes: u32,
    /// Sidebar entries the person hid. The technical kinds start hidden: most people never
    /// keep a server or an SSH key.
    pub hidden_nav: Vec<String>,
    /// Serve the SSH keys to Windows' OpenSSH as its agent. Off by default.
    pub ssh_agent: bool,
    /// Open quick search from any program with `quick_shortcut`.
    pub quick_search: bool,
    pub quick_shortcut: crate::global_key::Shortcut,
    /// "tr" or "en"; empty follows the system's language.
    #[serde(default)]
    pub language: String,
    /// The accent colour's id, from `theme::ACCENTS`.
    pub accent: String,
    /// The window background's id, from `theme::Backdrop`.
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
            auto_lock_minutes: 5,
            clipboard_seconds: 30,
            reveal_seconds: 15,
            lock_with_system: true,
            close_to_tray: true,
            never_save: Vec::new(),
            motion: crate::motion::Motion::default(),
            fetch_icons: false,
            section_lock_minutes: 5,
            hidden_nav: crate::item_kinds::TECHNICAL.iter().map(|&kind| crate::item_kinds::id(kind).to_owned()).collect(),
            ssh_agent: false,
            quick_search: true,
            quick_shortcut: crate::global_key::Shortcut::default(),
            language: String::new(),
            accent: crate::theme::ACCENTS[0].0.to_owned(),
            backdrop: crate::theme::Backdrop::Violet.id().to_owned(),
            sync_look: true,
            look_changed_at: 0,
            picture_blur: 0,
            picture_dim: crate::theme::DEFAULT_DIM,
            app_icon: crate::app_icon::DEFAULT.to_owned(),
        }
    }
}

/// Where the sites that never get a save offer are kept, sealed like the Secret Key: the list says
/// where its owner has accounts, which `settings.json` (readable by any program) must not.
fn never_save_path() -> std::path::PathBuf {
    data_dir().join("never-save.sealed")
}

/// What goes into `settings.json`: everything but the list of sites.
fn settings_json(settings: &Settings) -> Result<Vec<u8>, String> {
    let mut value = serde_json::to_value(settings).map_err(|error| error.to_string())?;
    if let Some(fields) = value.as_object_mut() {
        fields.remove("never_save");
    }
    serde_json::to_vec_pretty(&value).map_err(|error| error.to_string())
}

pub fn save_settings(settings: &Settings) -> Result<(), String> {
    let bytes = settings_json(settings)?;
    // The list goes first: a failure here leaves it where it was, in `settings.json`.
    save_never_save(&settings.never_save)?;
    write_private(&data_dir().join("settings.json"), &bytes)
}

fn save_never_save(sites: &[String]) -> Result<(), String> {
    if sites.is_empty() {
        let _ = std::fs::remove_file(never_save_path());
        return Ok(());
    }
    let json = zeroize::Zeroizing::new(serde_json::to_vec(sites).map_err(|error| error.to_string())?);
    write_private(&never_save_path(), &crate::platform::protect(&json)?)
}

fn load_never_save() -> Vec<String> {
    let Ok(sealed) = std::fs::read(never_save_path()) else {
        return Vec::new();
    };
    let Ok(plain) = crate::platform::unprotect(&sealed) else {
        return Vec::new();
    };
    serde_json::from_slice(plain.expose()).unwrap_or_default()
}

/// Overwrites a plaintext export with zeros before deleting it. (On SSDs and copy-on-write
/// file systems the old blocks may survive; this still keeps it out of casual recovery.)
pub fn shred(path: &std::path::Path) -> Result<(), String> {
    use std::io::Write;
    let len = std::fs::metadata(path).map_err(|error| error.to_string())?.len();
    {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .map_err(|error| error.to_string())?;
        let zeros = vec![0u8; 64 * 1024];
        let mut left = len;
        while left > 0 {
            let chunk = left.min(zeros.len() as u64) as usize;
            file.write_all(&zeros[..chunk]).map_err(|error| error.to_string())?;
            left -= chunk as u64;
        }
        file.sync_all().map_err(|error| error.to_string())?;
    }
    std::fs::remove_file(path).map_err(|error| error.to_string())
}

/// Reads an export into protected memory as text. Handles UTF-8 (with or without BOM) and
/// UTF-16 with BOM, which Windows tools often write.
pub fn read_export(path: &std::path::Path) -> Result<keycove_crypto::SecretBytes, String> {
    let raw = keycove_crypto::SecretBytes::from_vec(std::fs::read(path).map_err(|error| error.to_string())?);
    let bytes = raw.expose();
    let utf16 = |little: bool| -> Result<keycove_crypto::SecretBytes, String> {
        let units = bytes[2..].as_chunks::<2>().0.iter().map(|pair| {
            if little {
                u16::from_le_bytes([pair[0], pair[1]])
            } else {
                u16::from_be_bytes([pair[0], pair[1]])
            }
        });
        let mut text = zeroize::Zeroizing::new(String::with_capacity(bytes.len()));
        for unit in char::decode_utf16(units) {
            text.push(unit.map_err(|_| t("Couldn’t read file: invalid UTF-16").to_owned())?);
        }
        Ok(keycove_crypto::SecretBytes::from_slice(text.as_bytes()))
    };
    match bytes {
        [0xff, 0xfe, ..] => utf16(true),
        [0xfe, 0xff, ..] => utf16(false),
        _ => {
            let text = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
            std::str::from_utf8(text).map_err(|_| t("File isn’t encoded in UTF-8").to_owned())?;
            Ok(keycove_crypto::SecretBytes::from_slice(text))
        }
    }
}

pub fn load_settings() -> Settings {
    let mut settings = load_settings_from(std::fs::read(data_dir().join("settings.json")).ok());
    if settings.never_save.is_empty() {
        settings.never_save = load_never_save();
    } else {
        // Written by a Keycove that kept the list in `settings.json`: it moves to the sealed file.
        let _ = save_settings(&settings);
    }
    settings
}

fn load_settings_from(bytes: Option<Vec<u8>>) -> Settings {
    bytes.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn older_settings_sync_the_look() {
        let settings = load_settings_from(Some(br#"{"accent":"rose","backdrop":"ocean"}"#.to_vec()));
        assert_eq!(settings.accent, "rose");
        assert!(settings.sync_look);
        assert_eq!(settings.look_changed_at, 0);
    }
}
