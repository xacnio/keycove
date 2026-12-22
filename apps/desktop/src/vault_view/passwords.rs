// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! The master and section passwords asked for again inside the open vault. Wrong ones count with
//! those of the unlock screen (`crate::attempts`).

use super::VaultView;
use crate::attempts::{self, Asked};
use crate::secure_input::Typed;
use crate::store;
use gpui::SharedString;
use keycove_core::vault::SectionPassword;
use keycove_crypto::{AccountSecretKey, SecretBytes};
use keycove_i18n::t;

pub(super) enum Refused {
    Wrong(Asked),
    Other(SharedString),
}

impl Refused {
    pub(super) fn wrong(&self) -> bool {
        matches!(self, Self::Wrong(_))
    }

    pub(super) fn message(&self) -> SharedString {
        match self {
            Self::Wrong(Asked::Master) => t("Incorrect master password.").into(),
            Self::Wrong(Asked::Section) => t("Incorrect section password.").into(),
            Self::Other(message) => message.clone(),
        }
    }
}

impl VaultView {
    /// `None` for a password-only vault; an error when this device lost its Secret Key.
    pub(super) fn vault_secret_key(&self) -> Result<Option<AccountSecretKey>, SharedString> {
        if self.vault.as_ref().is_some_and(|vault| !vault.needs_secret_key()) {
            return Ok(None);
        }
        store::load_secret_key().map(Some).ok_or_else(|| t("Secret Key not found on this device.").into())
    }

    /// `Ok` (the Secret Key to use with it) only for the master password.
    pub(super) fn check_master(&mut self, typed: &Typed) -> Result<Option<AccountSecretKey>, Refused> {
        let secret_key = self.vault_secret_key().map_err(Refused::Other)?;
        if let Some(message) = attempts::blocked(Asked::Master) {
            return Err(Refused::Other(message.into()));
        }
        let Some(vault) = self.vault.as_mut() else {
            return Err(Refused::Other(t("Open your vault in Keycove to continue.").into()));
        };
        match typed.verify(vault, secret_key.as_ref()) {
            Ok(true) => {
                attempts::succeeded(Asked::Master);
                Ok(secret_key)
            }
            Ok(false) => {
                attempts::failed(Asked::Master);
                Err(Refused::Wrong(Asked::Master))
            }
            Err(error) => Err(Refused::Other(error.to_string().into())),
        }
    }

    /// `Ok` (the reading that fits) only for the section's password. The section stays as it is.
    pub(super) fn check_section(&mut self, typed: Typed) -> Result<SecretBytes, Refused> {
        let secret_key = self.vault_secret_key().map_err(Refused::Other)?;
        if let Some(message) = attempts::blocked(Asked::Section) {
            return Err(Refused::Other(message.into()));
        }
        let Some((vault, params)) = self.vault.as_ref().and_then(|vault| Some((vault, vault.section_params()?))) else {
            return Err(Refused::Other(t("There is no protected section.").into()));
        };
        for text in std::iter::once(typed.text).chain(typed.legacy) {
            let derived = SectionPassword::derive_opt(params, &text, secret_key.as_ref()).map_err(|error| Refused::Other(error.to_string().into()))?;
            if vault.section_password_fits(&derived) {
                attempts::succeeded(Asked::Section);
                return Ok(text);
            }
        }
        attempts::failed(Asked::Section);
        Err(Refused::Wrong(Asked::Section))
    }
}
