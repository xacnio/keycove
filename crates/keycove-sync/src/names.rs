// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Account file names (ids are 32 lowercase hex): `kc-<vault>-<device>.kcsnap` (each device's own
//! snapshot), `-look.kclook`, `-picture.kcpic`, `-label.kclabel` (plaintext, `crate::label`) and
//! `-blob-<sha256>.kcblob` (a sealed attachment, named by the hash of the sealed bytes, written
//! once). Only snapshot names identify a vault ([`vault_of`]), so older builds skip the rest.

use keycove_core::VaultId;
use keycove_core::vault::sync::DeviceId;

/// Common prefix: listing it lists the whole account.
pub const ALL: &str = "kc-";
pub const SNAPSHOT: &str = ".kcsnap";
const LOOK: &str = "look.kclook";
const PICTURE: &str = "picture.kcpic";
const LABEL: &str = "label.kclabel";
pub const BLOB: &str = ".kcblob";
const BLOB_TAG: &str = "blob-";

pub fn prefix(vault: VaultId) -> String {
    format!("kc-{vault}-")
}

pub fn snapshot(vault: VaultId, device: DeviceId) -> String {
    format!("kc-{vault}-{}{SNAPSHOT}", device.to_hex())
}

pub fn look(vault: VaultId) -> String {
    format!("kc-{vault}-{LOOK}")
}

pub fn picture(vault: VaultId) -> String {
    format!("kc-{vault}-{PICTURE}")
}

/// Readable without the vault key.
pub fn label(vault: VaultId) -> String {
    format!("kc-{vault}-{LABEL}")
}

/// `sha256` of the sealed bytes, 64 lowercase hex characters.
pub fn blob(vault: VaultId, sha256: &str) -> String {
    format!("kc-{vault}-{BLOB_TAG}{sha256}{BLOB}")
}

/// The blob's SHA-256; `None` for any other file, including another vault's blobs.
pub fn blob_of(name: &str, vault: VaultId) -> Option<&str> {
    let sha = name.strip_prefix(&prefix(vault))?.strip_prefix(BLOB_TAG)?.strip_suffix(BLOB)?;
    (sha.len() == 64 && sha.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))).then_some(sha)
}

pub fn vault_of_label(name: &str) -> Option<VaultId> {
    parse_vault_id(name.strip_prefix(ALL)?.strip_suffix(LABEL)?.strip_suffix('-')?)
}

pub fn vault_of(name: &str) -> Option<VaultId> {
    parse_vault_id(name.strip_prefix(ALL)?.strip_suffix(SNAPSHOT)?.split('-').next()?)
}

/// From 32 lowercase hex characters.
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
        assert_eq!(label(vault), format!("kc-{vault}-label.kclabel"));
        assert_eq!(vault_of_label(&label(vault)), Some(vault));
        assert_eq!(vault_of_label(&look(vault)), None);
        assert_eq!(vault_of_label(&format!("kc-{vault}-{}{SNAPSHOT}", "00".repeat(16))), None);
        let sha = "0f".repeat(32);
        let blob = blob(vault, &sha);
        assert_eq!(blob, format!("kc-{vault}-blob-{sha}.kcblob"));
        assert_eq!(blob_of(&blob, vault), Some(sha.as_str()));
        assert_eq!(blob_of(&blob, VaultId::from_bytes([1; 16])), None);
        assert_eq!(blob_of(&look(vault), vault), None);
        assert_eq!(blob_of(&format!("kc-{vault}-blob-{}.kcblob", "0F".repeat(32)), vault), None);
        assert_eq!(blob_of(&format!("kc-{vault}-blob-ab.kcblob"), vault), None);
        assert_eq!(vault_of_label(&blob), None);
        for name in [look(vault), picture(vault), label(vault), blob] {
            assert!(name.starts_with(&prefix(vault)));
            assert!(!name.ends_with(SNAPSHOT));
            assert_eq!(vault_of(&name), None);
        }
    }
}
