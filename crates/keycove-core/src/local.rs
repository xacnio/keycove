//! A profile's preferences that stay on this device but say something about what the vault
//! holds (which tags it has, for one), so they are sealed with the vault key like the vault's
//! other secrets: readable only while it is unlocked, and only by this vault (the seal binds its
//! id). The phones kept them in plain preferences; the desktop seals them with the system's
//! keychain instead, in its own store.
//!
//! One small JSON file in the profile's folder, next to the vault ([`FILE`]):
//! `{"folded_tags": [...]}`. Fields a newer app adds are kept when an older one writes.

use crate::{Error, Result, UnlockedVault};
use keycove_i18n::t;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The file's name in the profile's folder.
pub const FILE: &str = "local.kcprefs";

/// The label its seal carries (`UnlockedVault::seal_shared`): never shared, the label only keeps
/// it apart from what is.
const LABEL: &str = "local-prefs";

/// What a profile keeps here.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LocalPrefs {
    /// The tag tree's folded tags (`organize::toggle_folded`); the tree starts open.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folded_tags: Vec<String>,
    /// What a newer app keeps here, written back as it was.
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

impl LocalPrefs {
    /// The prefs in `path`, sealed for this vault; empty when there are none or they don't open
    /// (another vault's, damaged): they are only preferences.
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

    /// Seals and writes them to `path` (a new file put in place, so a crash leaves the old one).
    pub fn write(&self, vault: &UnlockedVault, path: &Path) -> Result<()> {
        let failed = |_| Error::Corrupt(t("the preferences couldn’t be saved"));
        let json = serde_json::to_vec(self).map_err(|_| Error::Corrupt(t("the preferences couldn’t be saved")))?;
        let sealed = vault.seal_shared(LABEL, &json)?;
        crate::files::write_replacing(path, &sealed).map_err(failed)
    }

    /// Changes them with `edit` and writes them back when they changed. Returns them as kept.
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
