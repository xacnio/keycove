//! Where the vault, the device-held Secret Key and settings live on disk.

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

/// The Secret Key, sealed with DPAPI so only this Windows user can read it.
pub fn save_secret_key(key: &AccountSecretKey) -> Result<(), String> {
    let protected = crate::platform::protect(key.as_bytes())?;
    write_private(&secret_key_path(), &protected)
}

pub fn load_secret_key() -> Option<AccountSecretKey> {
    let protected = std::fs::read(secret_key_path()).ok()?;
    let plain = crate::platform::unprotect(&protected).ok()?;
    let bytes: &[u8; 16] = plain.expose().try_into().ok()?;
    Some(AccountSecretKey::from_bytes(bytes))
}

fn write_private(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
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
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_lock_minutes: 5,
            clipboard_seconds: 30,
            reveal_seconds: 15,
        }
    }
}

pub fn load_settings() -> Settings {
    std::fs::read(data_dir().join("settings.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}
