//! The security audit the desktop's audit page shows: weak, reused and old passwords, sites that
//! offer 2FA not set up, and (when the person asks) passwords seen in breaches.
//!
//! The breach check needs the network, which the phone app does itself: it asks Have I Been
//! Pwned's range API (`https://api.pwnedpasswords.com/range/<prefix>`, header `Add-Padding:
//! true`) for each prefix [`breach_prefixes`] gives, and hands the answers to [`security_audit`].
//! Only the first five hex digits of each password's SHA-1 leave the phone; the rest is
//! compared here.

use crate::{Item, Result, item_of, with_vault};
use keycove_core::audit;
use keycove_i18n::t;

#[derive(Debug, Clone, uniffi::Record)]
pub struct BreachRange {
    /// Five hex digits, as [`breach_prefixes`] gave them.
    pub prefix: String,
    /// The API's answer as it came: lines of `SUFFIX:COUNT`.
    pub body: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct AuditIssue {
    pub item: Item,
    /// 0 (very weak) or 1 (weak) when the password is weak.
    pub weak: Option<u8>,
    /// How many other logins share this password.
    pub reused_with: u32,
    /// Days since the password last changed, when over a year.
    pub old_days: Option<i64>,
    /// The site offers authenticator 2FA and the login has none.
    pub missing_2fa: bool,
    /// How often the password appears in known breaches (after a breach check).
    pub breached: Option<u64>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct AuditReport {
    /// Logins with a password that were checked.
    pub checked: u32,
    /// 0 – 100.
    pub score: u8,
    /// "Excellent" (90+), "Good" (75+), "Needs improvement" (50+), "At risk".
    pub score_label: String,
    /// `excellent`, `good`, `needs_improvement`, `at_risk`.
    pub score_level: String,
    pub weak: u32,
    pub reused: u32,
    pub old: u32,
    pub missing_2fa: u32,
    pub breached: u32,
    /// Whether breach answers were folded in.
    pub breach_checked: bool,
    /// The logins with at least one issue, in the vault's order.
    pub items: Vec<AuditIssue>,
}

/// The first five hex digits of each login password's SHA-1, each once: what to ask the range
/// API about for the breach check.
#[uniffi::export]
pub fn breach_prefixes() -> Result<Vec<String>> {
    with_vault(|vault| Ok(audit::breach_query(vault)?.prefixes()))
}

/// Runs the audit, offline. With `breaches` (the range API's answers), also marks the passwords
/// found in breaches. Opens every login's secrets one at a time: run it off the main thread.
#[uniffi::export]
pub fn security_audit(breaches: Option<Vec<BreachRange>>) -> Result<AuditReport> {
    with_vault(|vault| {
        let mut report = audit::audit(vault, keycove_core::now_ms())?;
        let breach_checked = breaches.is_some();
        if let Some(ranges) = &breaches {
            let query = audit::breach_query(vault)?;
            let found = query.found(|prefix| {
                ranges
                    .iter()
                    .find(|range| range.prefix.eq_ignore_ascii_case(prefix))
                    .map(|range| range.body.as_str())
            });
            report.apply_breaches(found);
        }
        let (score_level, score_label) = match report.score {
            90.. => ("excellent", t("Excellent")),
            75..90 => ("good", t("Good")),
            50..75 => ("needs_improvement", t("Needs improvement")),
            _ => ("at_risk", t("At risk")),
        };
        let items = report
            .items
            .iter()
            .filter(|(_, issues)| issues.any())
            .filter_map(|(id, issues)| {
                let entry = vault.entry(*id)?;
                Some(AuditIssue {
                    item: item_of(*id, &entry.overview),
                    weak: issues.weak.map(|strength| strength as u8),
                    reused_with: issues.reused_with as u32,
                    old_days: issues.old_days,
                    missing_2fa: issues.missing_2fa,
                    breached: issues.breached,
                })
            })
            .collect();
        Ok(AuditReport {
            checked: report.checked as u32,
            score: report.score,
            score_label: score_label.to_owned(),
            score_level: score_level.to_owned(),
            weak: report.weak as u32,
            reused: report.reused as u32,
            old: report.old as u32,
            missing_2fa: report.missing_2fa as u32,
            breached: report.breached as u32,
            breach_checked,
            items,
        })
    })
}
