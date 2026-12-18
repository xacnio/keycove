//! The names of a vault's files in an account, the same on every platform:
//!
//! - `kc-<vault id>-<device id>.kcsnap`: one device's sealed snapshot; each device writes only its own.
//! - `kc-<vault id>-look.kclook`: the vault's look, shared by its devices.
//! - `kc-<vault id>-picture.kcpic`: the look's custom background picture.
//!
//! Ids are 32 lowercase hex characters.

use keycove_core::VaultId;
use keycove_core::vault::sync::DeviceId;

/// What every Keycove file's name starts with: listing it lists the whole account.
pub const ALL: &str = "kc-";
pub const SNAPSHOT: &str = ".kcsnap";
const LOOK: &str = "look.kclook";
const PICTURE: &str = "picture.kcpic";

/// What the names of `vault`'s files start with.
pub fn prefix(vault: VaultId) -> String {
    format!("kc-{vault}-")
}

/// This device's snapshot of `vault`.
pub fn snapshot(vault: VaultId, device: DeviceId) -> String {
    format!("kc-{vault}-{}{SNAPSHOT}", device.to_hex())
}

/// The vault's look, shared by all its devices: accent and background.
pub fn look(vault: VaultId) -> String {
    format!("kc-{vault}-{LOOK}")
}

/// The vault's custom background picture, shared by all its devices.
pub fn picture(vault: VaultId) -> String {
    format!("kc-{vault}-{PICTURE}")
}

/// The vault a snapshot file belongs to, read from its name; `None` for any other file.
pub fn vault_of(name: &str) -> Option<VaultId> {
    parse_vault_id(name.strip_prefix(ALL)?.strip_suffix(SNAPSHOT)?.split('-').next()?)
}

/// A vault id from its 32 lowercase hex characters.
pub fn parse_vault_id(hex: &str) -> Option<VaultId> {
    if hex.len() != 32 || !hex.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)) {
        return None;
    }
    let mut bytes = [0u8; 16];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(VaultId::from_bytes(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_vault_ids_from_names() {
        let vault = VaultId::from_bytes([0xab; 16]);
        let name = format!("kc-{vault}-{}{SNAPSHOT}", "00".repeat(16));
        assert_eq!(vault_of(&name), Some(vault));
        assert_eq!(vault_of("kc-zz-00.kcsnap"), None);
        assert_eq!(vault_of(&name.to_uppercase()), None);
        assert_eq!(vault_of("other.txt"), None);
        assert!(name.starts_with(&prefix(vault)));
        assert_eq!(parse_vault_id(&vault.to_string()), Some(vault));
        assert_eq!(parse_vault_id(&"AB".repeat(16)), None);
    }

    #[test]
    fn shared_files_are_not_snapshots() {
        let vault = VaultId::from_bytes([0xab; 16]);
        assert_eq!(look(vault), format!("kc-{vault}-look.kclook"));
        assert_eq!(picture(vault), format!("kc-{vault}-picture.kcpic"));
        for name in [look(vault), picture(vault)] {
            assert!(name.starts_with(&prefix(vault)));
            assert!(!name.ends_with(SNAPSHOT));
            assert_eq!(vault_of(&name), None);
        }
    }
}
