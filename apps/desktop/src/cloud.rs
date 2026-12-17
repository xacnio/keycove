//! Google Drive sync on the desktop: the stored sign-in and the blocking round trips.
//!
//! Each device keeps one file in the account's hidden app folder,
//! `kc-<vault id>-<device id>.kcsnap`, holding its sealed snapshot. A round trip downloads the
//! other devices' files that changed since the last look and uploads this device's own.
//!
//! Next to the snapshots, one file per vault shared by all devices carries the look (see
//! `keycove_core::vault::shared`): `kc-<vault id>-look.kclook` and `kc-<vault id>-picture.kcpic`.

use keycove_i18n::t;
use keycove_core::VaultId;
use keycove_core::vault::sync::{self as vault_sync, DeviceId};
use keycove_drive::{Drive, RemoteFile, Tokens};
use std::collections::HashMap;
use std::path::PathBuf;

const EXTENSION: &str = ".kcsnap";
const LOOK_EXTENSION: &str = ".kclook";
const PICTURE_EXTENSION: &str = ".kcpic";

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

/// The vault's look, shared by all its devices: accent and background.
pub fn look_name(vault: VaultId) -> String {
    format!("kc-{vault}-look{LOOK_EXTENSION}")
}

/// The vault's custom background picture, shared by all its devices.
pub fn picture_name(vault: VaultId) -> String {
    format!("kc-{vault}-picture{PICTURE_EXTENSION}")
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
    /// The shared look file and picture file, if any device uploaded them.
    pub look: Option<RemoteFile>,
    pub picture: Option<RemoteFile>,
    /// The look file's sealed bytes, when it changed since the last look and `fetch_look` asked.
    pub look_bytes: Option<Vec<u8>>,
    /// Other vaults synced into the same account, newest first. A round stops when there is
    /// one: the person picks which vault the account keeps.
    pub others: Vec<OtherVault>,
}

/// A different vault found in the account next to this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtherVault {
    pub vault: VaultId,
    /// How many devices uploaded a copy of it.
    pub devices: usize,
    /// When its newest copy was uploaded, as Google writes it (RFC 3339).
    pub modified: String,
}

/// The vaults with copies in `files` other than `vault`, newest first.
fn other_vaults(files: &[RemoteFile], vault: VaultId) -> Vec<OtherVault> {
    let mut found: Vec<OtherVault> = Vec::new();
    for file in files {
        let Some(id) = vault_of(&file.name).filter(|id| *id != vault) else {
            continue;
        };
        match found.iter_mut().find(|other| other.vault == id) {
            Some(other) => {
                other.devices += 1;
                if file.modified > other.modified {
                    other.modified = file.modified.clone();
                }
            }
            None => found.push(OtherVault { vault: id, devices: 1, modified: file.modified.clone() }),
        }
    }
    found.sort_by(|a, b| b.modified.cmp(&a.modified));
    found
}

/// Deletes every file of `vault` from the account: its copies, look and picture.
pub fn remove_vault(drive: &mut Drive, vault: VaultId) -> keycove_drive::Result<()> {
    for file in drive.list(&prefix(vault))? {
        drive.delete(&file.id)?;
    }
    Ok(())
}

/// The newest copy of `vault` in the account.
pub fn newest_snapshot(drive: &mut Drive, vault: VaultId) -> keycove_drive::Result<Option<Vec<u8>>> {
    let mut files: Vec<RemoteFile> = drive.list(&prefix(vault))?.into_iter().filter(|file| file.name.ends_with(EXTENSION)).collect();
    files.sort_by(|a, b| b.modified.cmp(&a.modified));
    match files.first() {
        Some(file) => drive.download(&file.id).map(Some),
        None => Ok(None),
    }
}

pub fn pull(
    drive: &mut Drive,
    vault: VaultId,
    own: &str,
    seen: &HashMap<String, String>,
    fetch_look: bool,
) -> keycove_drive::Result<Pulled> {
    // The whole account, so another vault synced into it shows up.
    let everything = drive.list("kc-")?;
    let others = other_vaults(&everything, vault);
    let own_prefix = prefix(vault);
    let all: Vec<RemoteFile> = everything.into_iter().filter(|file| file.name.starts_with(&own_prefix)).collect();
    let (look_name, picture_name) = (look_name(vault), picture_name(vault));
    let look = all.iter().find(|file| file.name == look_name).cloned();
    let picture = all.iter().find(|file| file.name == picture_name).cloned();
    let files: Vec<RemoteFile> = all.into_iter().filter(|file| file.name.ends_with(EXTENSION)).collect();
    if !others.is_empty() {
        // Nothing is merged or downloaded until the person has chosen.
        return Ok(Pulled { files, fresh: Vec::new(), look, picture, look_bytes: None, others });
    }
    let mut fresh = Vec::new();
    for file in &files {
        if file.name == own || seen.get(&file.id) == Some(&file.modified) {
            continue;
        }
        let bytes = drive.download(&file.id)?;
        fresh.push((file.clone(), bytes));
    }
    let look_bytes = match &look {
        Some(file) if fetch_look && seen.get(&file.id) != Some(&file.modified) => Some(drive.download(&file.id)?),
        _ => None,
    };
    Ok(Pulled { files, fresh, look, picture, look_bytes, others })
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

    #[test]
    fn finds_other_vaults_newest_first() {
        let file = |name: String, modified: &str| RemoteFile { id: name.clone(), name, modified: modified.into(), size: 0 };
        let (ours, older, newer) = (VaultId::from_bytes([1; 16]), VaultId::from_bytes([2; 16]), VaultId::from_bytes([3; 16]));
        let device = |n: u8| format!("{}{EXTENSION}", format!("{n:02x}").repeat(16));
        let files = vec![
            file(format!("kc-{ours}-{}", device(1)), "2026-12-17T10:00:00Z"),
            file(format!("kc-{older}-{}", device(2)), "2026-12-01T10:00:00Z"),
            file(format!("kc-{older}-{}", device(3)), "2026-12-02T10:00:00Z"),
            file(look_name(newer), "2026-12-17T11:00:00Z"),
            file(format!("kc-{newer}-{}", device(4)), "2026-12-10T10:00:00Z"),
        ];
        let others = other_vaults(&files, ours);
        assert_eq!(
            others,
            vec![
                OtherVault { vault: newer, devices: 1, modified: "2026-12-10T10:00:00Z".into() },
                OtherVault { vault: older, devices: 2, modified: "2026-12-02T10:00:00Z".into() },
            ]
        );
        assert!(other_vaults(&files[..1], ours).is_empty());
    }

    #[test]
    fn shared_files_are_not_snapshots() {
        let vault = VaultId::from_bytes([0xab; 16]);
        let (look, picture) = (look_name(vault), picture_name(vault));
        assert_eq!(look, format!("kc-{vault}-look.kclook"));
        assert_eq!(picture, format!("kc-{vault}-picture.kcpic"));
        // `find_vault` and `pull` only take `.kcsnap` files.
        for name in [&look, &picture] {
            assert!(name.starts_with(&prefix(vault)));
            assert!(!name.ends_with(EXTENSION));
            assert_eq!(vault_of(name), None);
        }
    }
}
