//! Small things every device of a vault shares besides the items, such as the look (accent and
//! background, the background picture too). Each is sealed by the vault key under a label, so a
//! transport like the hidden Drive folder only ever carries ciphertext.
//!
//! ```text
//! "KCSHARE1" | body sealed by vault key (context: label, vault id)
//! ```
//!
//! On Drive they live next to the snapshots, one file per label and vault, shared by all devices
//! and last writer wins: `kc-<vault id>-look.kclook` (JSON, see [`LOOK`]) and
//! `kc-<vault id>-picture.kcpic` (the picture's bytes, see [`PICTURE`]).

use keycove_i18n::t;
use super::{UnlockedVault, context};
use crate::{Error, Result};
use keycove_crypto::SecretBytes;
use keycove_crypto::seal::{open, seal};

const MAGIC: &[u8; 8] = b"KCSHARE1";

/// The label of the look: JSON `{"accent", "wallpaper", "changed_at", "picture_sha256"}`.
pub const LOOK: &str = "look";
/// The label of the custom background picture the look names.
pub const PICTURE: &str = "picture";

impl UnlockedVault {
    /// Seals `plain` for the vault's other devices under `label`.
    pub fn seal_shared(&self, label: &str, plain: &[u8]) -> Result<Vec<u8>> {
        let sealed = seal(&self.vault_key, plain, &self.shared_context(label))?;
        let mut out = Vec::with_capacity(MAGIC.len() + sealed.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&sealed);
        Ok(out)
    }

    /// Opens what [`seal_shared`](Self::seal_shared) sealed under the same `label` for this vault.
    pub fn open_shared(&self, label: &str, sealed: &[u8]) -> Result<SecretBytes> {
        let body = sealed.strip_prefix(MAGIC.as_slice()).ok_or(Error::Corrupt(t("not a shared file")))?;
        Ok(open(&self.vault_key, body, &self.shared_context(label))?)
    }

    fn shared_context(&self, label: &str) -> Vec<u8> {
        context("shared", &[label.as_bytes(), self.header.vault_id.as_bytes()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vault;
    use keycove_crypto::SecretBytes;

    #[test]
    fn opens_only_under_its_label_and_vault() {
        let dir = std::env::temp_dir().join(format!("kc-shared-{}", crate::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let password = SecretBytes::from_slice(b"correct horse");
        let (vault, _) = Vault::create(&dir.join("a.keycove"), &password).unwrap();
        let (other, _) = Vault::create(&dir.join("b.keycove"), &password).unwrap();
        let sealed = vault.seal_shared(LOOK, b"{\"accent\":\"blue\"}").unwrap();
        assert_eq!(vault.open_shared(LOOK, &sealed).unwrap().expose(), b"{\"accent\":\"blue\"}");
        assert!(vault.open_shared(PICTURE, &sealed).is_err());
        assert!(other.open_shared(LOOK, &sealed).is_err());
        assert!(vault.open_shared(LOOK, b"garbage").is_err());
        drop((vault, other));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
