//! The renewal notifications: worked out from the open vault whenever it opens or its items
//! change, and handed to the system (`crate::notify`). They name no item, only how many.

use super::{Category, VaultView};
use crate::notify::{self, Alert};
use gpui::Context;
use keycove_core::organize;

/// What the notifications were last worked out from: the items (how many, and their revisions),
/// the setting and hour, and the language of their words.
pub(super) type Plan = (usize, i64, bool, u32, keycove_i18n::Lang);

impl VaultView {
    /// Hands the system the notifications still to come, when anything they depend on changed
    /// since the last time. Called each second by `tick`, and so right after an unlock.
    pub(super) fn plan_renewal_alerts(&mut self) {
        let Some(vault) = self.vault.as_ref() else {
            return;
        };
        let entries = vault.entries();
        let plan: Plan = (
            entries.len(),
            entries.iter().fold(0i64, |sum, entry| sum.wrapping_add(entry.revision)),
            self.settings.renewal_notifications && notify::SUPPORTED,
            self.settings.renewal_hour,
            keycove_i18n::current(),
        );
        if self.renewal_plan == Some(plan) {
            return;
        }
        self.renewal_plan = Some(plan);
        if !plan.2 {
            notify::replace(Vec::new());
            return;
        }
        let now = keycove_core::now_ms();
        let offset = notify::utc_offset_minutes(now);
        match organize::renewal_schedule(vault, now, offset, self.settings.renewal_hour) {
            Ok(schedule) => notify::replace(
                schedule
                    .alerts
                    .iter()
                    .map(|alert| {
                        let (title, body) = organize::renewal_alert_text(alert);
                        Alert { at_ms: notify::keep_local_hour(alert.at_ms, offset), title, body }
                    })
                    .collect(),
            ),
            // Tried again with the next change.
            Err(error) => eprintln!("keycove: renewal notifications not worked out: {error}"),
        }
    }

    /// A renewal notification was clicked: the reminders due, unless an item is being edited.
    pub fn show_renewals(&mut self, cx: &mut Context<Self>) {
        if self.editor.is_some() {
            return;
        }
        self.set_category(Category::Audit, cx);
        self.audit_page_renewals_open(true);
        cx.notify();
    }

    /// How many reminders are due now, for the badge beside the security audit.
    pub(super) fn renewals_due(&self) -> usize {
        self.renewal_states().values().filter(|renewal| renewal.due()).count()
    }
}
