// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Open-vault queries for quick search: logins for a window and query, secrets, app links.

use keycove_i18n::{t, tr};
use super::VaultView;
use crate::autotype::{self, Step};
use gpui::Context;
use keycove_core::ItemId;
use keycove_core::apps::{self, AppLink, Focus, Reason};
use keycove_core::listing::Query;
use keycove_core::model::{ItemKind, Overview};
use zeroize::Zeroizing;

pub struct QuickRow {
    pub id: ItemId,
    pub overview: Overview,
    /// Why it fits the focused window, if it does.
    pub reason: Option<Reason>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickField {
    Username,
    Password,
    Code,
}

impl QuickField {
    pub fn label(self) -> &'static str {
        t(self.label_key())
    }

    // Also used in element ids, so not localized.
    pub fn label_key(self) -> &'static str {
        match self {
            QuickField::Username => "Username",
            QuickField::Password => "Password",
            QuickField::Code => "2FA code",
        }
    }
}

const LIMIT: usize = 60;

/// Only kinds typed into sign-in forms.
fn offered(overview: &Overview) -> bool {
    overview.active() && (overview.kind == ItemKind::Login || overview.has_totp)
}

impl VaultView {
    /// Logins fitting the window first, then most recently used.
    pub fn quick_rows(&self, focus: Option<&Focus>, query: &str) -> Vec<QuickRow> {
        let Some(vault) = self.vault.as_ref() else {
            return Vec::new();
        };
        // Same search as the vault list and the phones (`keycove_core::listing`).
        let query = Query::parse(query);
        let mut rows: Vec<(u32, i64, QuickRow)> = vault
            .entries()
            .iter()
            .filter(|entry| !entry.locked && offered(&entry.overview) && query.matches(&entry.overview))
            .map(|entry| {
                let fit = focus.and_then(|focus| apps::score(&entry.overview, focus));
                let used = entry.overview.used_at.unwrap_or(entry.overview.updated_at);
                let row = QuickRow { id: entry.id, overview: entry.overview.clone(), reason: fit.map(|(_, reason)| reason) };
                (fit.map_or(0, |(score, _)| score), used, row)
            })
            .collect();
        rows.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
        rows.into_iter().take(LIMIT).map(|(_, _, row)| row).collect()
    }

    pub fn quick_reason(&self, id: ItemId, focus: Option<&Focus>) -> Option<Reason> {
        apps::score(&self.vault.as_ref()?.entry(id)?.overview, focus?).map(|(_, reason)| reason)
    }

    pub fn quick_secret(&self, id: ItemId, field: QuickField) -> Result<Zeroizing<String>, String> {
        let vault = self.vault.as_ref().ok_or(t("Vault locked"))?;
        let details = vault.details(id).map_err(|error| error.to_string())?;
        let text = match field {
            QuickField::Username => details.username.as_ref().map(|text| text.expose().to_owned()),
            QuickField::Password => details.password.as_ref().map(|text| text.expose().to_owned()),
            QuickField::Code => match details.totp.as_ref() {
                Some(totp) => Some(totp.code_now().map_err(|error| error.to_string())?.to_string()),
                None => None,
            },
        };
        match text.filter(|text| !text.is_empty()) {
            Some(text) => Ok(Zeroizing::new(text)),
            None => Err(tr!("This item has no {field}", field = field.label().to_lowercase())),
        }
    }

    /// Copies a value and records the use. Password and code are kept out of clipboard history
    /// and cleared later; the username isn't, as in the detail view.
    pub fn quick_copy(&mut self, id: ItemId, field: QuickField, cx: &mut Context<Self>) -> Result<(), String> {
        let text = self.quick_secret(id, field)?;
        match field {
            QuickField::Password | QuickField::Code => {
                if self.copy_and_clear(&text, cx).is_none() {
                    return Err(t("Couldn’t copy: another program is using the clipboard. Try again.").into());
                }
            }
            QuickField::Username => cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_string())),
        }
        if let Some(vault) = self.vault.as_mut() {
            let _ = vault.record_use(id);
        }
        cx.notify();
        Ok(())
    }

    /// Auto-type steps (`field` `None`: username and password, else that field alone), and the
    /// field it ends on, which quick search keeps ready next.
    pub fn quick_type_steps(&self, id: ItemId, field: Option<QuickField>, enter: bool) -> Result<(Vec<Step>, QuickField), String> {
        let (steps, last) = match field {
            Some(field) => (autotype::field_steps(self.quick_secret(id, field)?, enter), field),
            None => {
                let username = self.quick_secret(id, QuickField::Username).ok();
                let password = self.quick_secret(id, QuickField::Password).ok();
                let last = if password.is_some() { QuickField::Password } else { QuickField::Username };
                (autotype::login_steps(username, password, enter), last)
            }
        };
        if steps.is_empty() {
            return Err(t("This login has nothing to type").into());
        }
        Ok((steps, last))
    }

    /// Records a use; auto-type calls it after typing.
    pub fn quick_used(&mut self, id: ItemId, cx: &mut Context<Self>) {
        if let Some(vault) = self.vault.as_mut() {
            let _ = vault.record_use(id);
        }
        cx.notify();
    }

    /// Records the login's use in an app so it ranks first there next time.
    pub fn link_app(&mut self, id: ItemId, link: AppLink, cx: &mut Context<Self>) -> Result<(), String> {
        let vault = self.vault.as_mut().ok_or(t("Vault locked"))?;
        vault
            .edit_overview(id, |overview| {
                if !overview.apps.contains(&link) {
                    overview.apps.push(link);
                }
            })
            .map_err(|error| error.to_string())?;
        cx.notify();
        Ok(())
    }
}
