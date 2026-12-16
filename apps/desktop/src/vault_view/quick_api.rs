//! What quick search asks of the open vault: the logins to list for a window and a query, a
//! secret to copy, and linking a login to the program it was used in.

use keycove_i18n::{t, tr};
use super::VaultView;
use gpui::Context;
use keycove_core::ItemId;
use keycove_core::apps::{self, AppLink, Focus, Reason};
use keycove_core::model::{ItemKind, Overview};
use zeroize::Zeroizing;

/// One login in quick search.
pub struct QuickRow {
    pub id: ItemId,
    pub overview: Overview,
    /// Why it fits the window the person was in, when it does.
    pub reason: Option<Reason>,
}

/// What quick search copies.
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

    // Also used in element IDs, which stay the same in every language.
    pub fn label_key(self) -> &'static str {
        match self {
            QuickField::Username => "Username",
            QuickField::Password => "Password",
            QuickField::Code => "2FA code",
        }
    }
}

/// How many rows quick search lists at most.
const LIMIT: usize = 60;

/// Kinds quick search offers: what is typed into sign-in forms.
fn offered(overview: &Overview) -> bool {
    !overview.trashed && (overview.kind == ItemKind::Login || overview.has_totp)
}

fn found(overview: &Overview, query: &str) -> bool {
    query.is_empty()
        || overview.title.to_lowercase().contains(query)
        || overview.subtitle.to_lowercase().contains(query)
        || overview.urls.iter().any(|url| url.to_lowercase().contains(query))
        || overview.apps.iter().any(|link| link.display().to_lowercase().contains(query) || link.id.to_lowercase().contains(query))
}

impl VaultView {
    /// The logins for quick search: those that fit the window first, then the most recently used.
    pub fn quick_rows(&self, focus: Option<&Focus>, query: &str) -> Vec<QuickRow> {
        let Some(vault) = self.vault.as_ref() else {
            return Vec::new();
        };
        let query = query.trim().to_lowercase();
        let mut rows: Vec<(u32, i64, QuickRow)> = vault
            .entries()
            .iter()
            .filter(|entry| !entry.locked && offered(&entry.overview) && found(&entry.overview, &query))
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

    /// The login's secret, for copying or showing.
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

    /// Copies one of the login's secrets, clears it from the clipboard later and notes the use.
    /// Returns how many seconds it stays on the clipboard.
    pub fn quick_copy(&mut self, id: ItemId, field: QuickField, cx: &mut Context<Self>) -> Result<u32, String> {
        let text = self.quick_secret(id, field)?;
        let seconds = self.copy_and_clear(&text, cx);
        if let Some(vault) = self.vault.as_mut() {
            let _ = vault.edit_overview_quietly(id, |overview| overview.used_at = Some(keycove_core::now_ms()));
        }
        cx.notify();
        Ok(seconds)
    }

    /// Notes that a login is used in a program, so it comes first there next time.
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
