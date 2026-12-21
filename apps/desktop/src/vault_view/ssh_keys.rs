// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! SSH agent's view of the vault: offered keys, and a key's secret once a signature is allowed.

use super::{Category, VaultView};
use gpui::Context;
use keycove_core::ItemId;
use keycove_core::model::ItemKind;
use zeroize::Zeroizing;

pub enum Offer {
    Keys(Vec<(Vec<u8>, String, ItemId)>),
    /// The keys are in the locked protected section.
    Locked,
}

pub struct KeySecret {
    pub private_key: Zeroizing<String>,
    pub passphrase: Option<Zeroizing<String>>,
}

impl VaultView {
    pub fn ssh_offer(&self) -> Offer {
        let entries: Vec<_> = self
            .vault()
            .entries()
            .iter()
            .filter(|entry| entry.overview.kind == ItemKind::SshKey && entry.overview.active())
            .collect();
        if entries.iter().any(|entry| entry.locked) {
            return Offer::Locked;
        }
        let keys = entries
            .into_iter()
            .filter_map(|entry| {
                let details = self.vault().details(entry.id).ok()?;
                let blob = keycove_ssh::public_blob(details.value("public_key"))?;
                Some((blob, entry.overview.title.clone(), entry.id))
            })
            .collect();
        Offer::Keys(keys)
    }

    pub fn ssh_secret(&self, id: ItemId) -> Option<KeySecret> {
        let details = self.vault().details(id).ok()?;
        let private_key = details.value("private_key");
        if private_key.is_empty() {
            return None;
        }
        Some(KeySecret {
            private_key: Zeroizing::new(private_key.to_owned()),
            passphrase: details.password.as_ref().map(|password| Zeroizing::new(password.expose().to_owned())),
        })
    }

    /// Shows the SSH keys (a locked section asks for its password). Leaves an open form alone.
    pub fn show_ssh_keys(&mut self, cx: &mut Context<Self>) {
        if self.editor.is_none() {
            self.set_category(Category::Kind(ItemKind::SshKey), cx);
        }
    }
}
