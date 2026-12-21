// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Device-local profile prefs that reveal vault contents (e.g. tags), so sealed with the vault key.
//! JSON in [`FILE`]; unknown fields are kept for newer apps.

use crate::{Error, Result, UnlockedVault};
use keycove_i18n::t;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const FILE: &str = "local.kcprefs";

/// Seal label. Never shared; it only keeps the seal apart from shared ones.
const LABEL: &str = "local-prefs";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LocalPrefs {
    /// Folded tags of the tag tree (`organize::toggle_folded`); the tree starts open.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folded_tags: Vec<String>,
    /// Newer apps' fields, written back unchanged.
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

impl LocalPrefs {
    /// Empty when missing or unopenable (another vault's, damaged): they are only preferences.
    pub fn read(vault: &UnlockedVault, path: &Path) -> LocalPrefs {
        let Ok(sealed) = std::fs::read(path) else {
            return LocalPrefs::default();
        };
        vault
            .open_shared(LABEL, &sealed)
            .ok()
            .and_then(|plain| serde_json::from_slice(plain.expose()).ok())
            .unwrap_or_default()
    }

    /// Atomic write, so a crash leaves the old file.
    pub fn write(&self, vault: &UnlockedVault, path: &Path) -> Result<()> {
        let failed = |_| Error::Corrupt(t("the preferences couldn’t be saved"));
        let json = serde_json::to_vec(self).map_err(|_| Error::Corrupt(t("the preferences couldn’t be saved")))?;
        let sealed = vault.seal_shared(LABEL, &json)?;
        crate::files::write_replacing(path, &sealed).map_err(failed)
    }

    /// Writes only on change. Returns the prefs as kept.
    pub fn update(vault: &UnlockedVault, path: &Path, edit: impl FnOnce(&mut LocalPrefs)) -> Result<LocalPrefs> {
        let before = Self::read(vault, path);
        let mut prefs = before.clone();
        edit(&mut prefs);
        if prefs != before {
            prefs.write(vault, path)?;
        }
        Ok(prefs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vault;
    use keycove_crypto::{KdfParams, SecretBytes};

    #[test]
    fn sealed_for_this_vault_only() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::create_with(&dir.path().join("a"), &SecretBytes::from_slice(b"pw"), KdfParams::MINIMUM).unwrap().0;
        let other = Vault::create_with(&dir.path().join("b"), &SecretBytes::from_slice(b"pw"), KdfParams::MINIMUM).unwrap().0;
        let path = dir.path().join(FILE);
        assert_eq!(LocalPrefs::read(&vault, &path), LocalPrefs::default());
        LocalPrefs::update(&vault, &path, |prefs| prefs.folded_tags = vec!["Work".into()]).unwrap();
        assert_eq!(LocalPrefs::read(&vault, &path).folded_tags, ["Work"]);
        // Not readable as plain text, nor by another vault.
        assert!(!String::from_utf8_lossy(&std::fs::read(&path).unwrap()).contains("Work"));
        assert_eq!(LocalPrefs::read(&other, &path), LocalPrefs::default());
        // A newer app's fields survive an older one's write.
        let mut newer = LocalPrefs::read(&vault, &path);
        newer.other.insert("future".into(), serde_json::json!(1));
        newer.write(&vault, &path).unwrap();
        LocalPrefs::update(&vault, &path, |prefs| prefs.folded_tags.clear()).unwrap();
        assert_eq!(LocalPrefs::read(&vault, &path).other.get("future"), Some(&serde_json::json!(1)));
    }
}
