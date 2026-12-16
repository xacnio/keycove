//! Google Drive sync on the desktop: the stored sign-in and the blocking round trips.
//!
//! Each device keeps one file in the account's hidden app folder,
//! `kc-<vault id>-<device id>.kcsnap`, holding its sealed snapshot. A round trip downloads the
//! other devices' files that changed since the last look and uploads this device's own.

use keycove_i18n::t;
use keycove_core::VaultId;
use keycove_core::vault::sync::{self as vault_sync, DeviceId};
use keycove_drive::{Drive, RemoteFile, Tokens};
use std::collections::HashMap;
use std::path::PathBuf;

const EXTENSION: &str = ".kcsnap";

fn token_path() -> PathBuf {
    crate::store::data_dir().join("drive.token")
}

/// The saved Google sign-in, if any. Sealed with DPAPI like the Secret Key.
pub fn load() -> Option<Drive> {
    let protected = std::fs::read(token_path()).ok()?;
    let plain = crate::platform::unprotect(&protected).ok()?;
    Tokens::from_json(plain.expose()).map(Drive::new)
}

pub fn save(tokens: &Tokens) -> Result<(), String> {
    let protected = crate::platform::protect(&tokens.to_json())?;
    crate::store::write_private(&token_path(), &protected)
}

pub fn forget() {
    let _ = std::fs::remove_file(token_path());
}

pub fn prefix(vault: VaultId) -> String {
    format!("kc-{vault}-")
}

pub fn file_name(vault: VaultId, device: DeviceId) -> String {
    format!("kc-{vault}-{}{EXTENSION}", device.to_hex())
}

/// The vault a snapshot file belongs to, read from its name.
fn vault_of(name: &str) -> Option<VaultId> {
    let hex = name.strip_prefix("kc-")?.strip_suffix(EXTENSION)?.split('-').next()?;
    if hex.len() != 32 {
        return None;
    }
    let mut bytes = [0u8; 16];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(hex.get(index * 2..index * 2 + 2)?, 16).ok()?;
    }
    Some(VaultId::from_bytes(bytes))
}

/// What the other devices have uploaded since the last look.
pub struct Pulled {
    /// Every snapshot of this vault, this device's included.
    pub files: Vec<RemoteFile>,
    pub fresh: Vec<(RemoteFile, Vec<u8>)>,
}

pub fn pull(
    drive: &mut Drive,
    vault: VaultId,
    own: &str,
    seen: &HashMap<String, String>,
) -> keycove_drive::Result<Pulled> {
    let files: Vec<RemoteFile> = drive
        .list(&prefix(vault))?
        .into_iter()
        .filter(|file| file.name.ends_with(EXTENSION))
        .collect();
    let mut fresh = Vec::new();
    for file in &files {
        if file.name == own || seen.get(&file.id) == Some(&file.modified) {
            continue;
        }
        let bytes = drive.download(&file.id)?;
        fresh.push((file.clone(), bytes));
    }
    Ok(Pulled { files, fresh })
}

/// A vault found in the account, for setting up this device from it.
pub struct Found {
    pub devices: usize,
    pub snapshot: Vec<u8>,
}

/// The newest snapshot of the most recently synced vault in the account.
pub fn find_vault(drive: &mut Drive) -> Result<Option<Found>, String> {
    let files = drive.list("kc-").map_err(|error| error.to_string())?;
    let mut snapshots: Vec<(VaultId, RemoteFile)> = files
        .into_iter()
        .filter_map(|file| Some((vault_of(&file.name)?, file)))
        .collect();
    // Google writes every time in the same RFC 3339 form, so text order is time order.
    snapshots.sort_by(|a, b| b.1.modified.cmp(&a.1.modified));
    let Some((vault, newest)) = snapshots.first().cloned() else {
        return Ok(None);
    };
    let devices = snapshots.iter().filter(|(id, _)| *id == vault).count();
    let snapshot = drive.download(&newest.id).map_err(|error| error.to_string())?;
    let info = vault_sync::peek(&snapshot).map_err(|error| error.to_string())?;
    if info.vault_id != vault {
        return Err(t("The vault file on Drive is inconsistent").into());
    }
    Ok(Some(Found {
        devices,
        snapshot,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_vault_ids_from_names() {
        let vault = VaultId::from_bytes([0xab; 16]);
        let name = format!("kc-{vault}-{}{EXTENSION}", "00".repeat(16));
        assert_eq!(vault_of(&name), Some(vault));
        assert_eq!(vault_of("kc-zz-00.kcsnap"), None);
        assert_eq!(vault_of("other.txt"), None);
        assert!(name.starts_with(&prefix(vault)));
    }
}
