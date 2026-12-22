// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Security audit: weak, reused, old, missing-2FA and breached passwords.
//! The breach check sends only the first five hex digits of each SHA-1 to HIBP's range API.

use crate::{Item, KeycoveError, Result, item_of, with_vault};
use keycove_core::audit;
use std::sync::Arc;

#[derive(Debug, Clone, uniffi::Record)]
pub struct BreachRange {
    /// Five hex digits of a SHA-1.
    pub prefix: String,
    /// Raw API response: `SUFFIX:COUNT` lines.
    pub body: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct AuditIssue {
    pub item: Item,
    /// 0 = very weak, 1 = weak.
    pub weak: Option<u8>,
    /// Other logins sharing this password.
    pub reused_with: u32,
    /// Days since the last change, only when over a year.
    pub old_days: Option<i64>,
    /// The site supports TOTP and the login has none.
    pub missing_2fa: bool,
    /// Breach count, after a breach check.
    pub breached: Option<u64>,
    /// First-seen time per problem (ms since epoch), the same on every device.
    #[uniffi(default = None)]
    pub breached_since: Option<i64>,
    #[uniffi(default = None)]
    pub weak_since: Option<i64>,
    #[uniffi(default = None)]
    pub reused_since: Option<i64>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct AuditReport {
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
    pub breach_checked: bool,
    /// Logins with at least one issue, in vault order.
    pub items: Vec<AuditIssue>,
    /// Logins excluded via [`set_audit_ignored`]; not counted above.
    pub ignored: Vec<Item>,
}

/// Unique SHA-1 prefixes (5 hex digits) of login passwords, for the range API.
#[uniffi::export]
pub fn breach_prefixes() -> Result<Vec<String>> {
    with_vault(|vault| Ok(audit::breach_query(vault)?.prefixes()))
}

/// Breach check progress, called from worker threads.
#[uniffi::export(with_foreign)]
pub trait BreachProgress: Send + Sync {
    fn progress(&self, finished: u32, total: u32);
}

/// Fetches each prefix's range, six at a time. Fails on the first error so a partial answer
/// never reads as "none found". Blocking.
#[uniffi::export]
pub fn breach_ranges(prefixes: Vec<String>, progress: Option<Arc<dyn BreachProgress>>) -> Result<Vec<BreachRange>> {
    let done = |finished: usize, total: usize| {
        if let Some(progress) = &progress {
            progress.progress(finished as u32, total as u32);
        }
    };
    let bodies = keycove_drive::pwned::ranges(&prefixes, &done).map_err(|error| KeycoveError::Failed(error.to_string()))?;
    Ok(prefixes
        .into_iter()
        .zip(bodies)
        .map(|(prefix, body)| BreachRange { prefix, body: body.to_string() })
        .collect())
}

/// Prefixes plus ranges in one call. The vault is not held during the network wait.
#[uniffi::export]
pub fn check_breaches(progress: Option<Arc<dyn BreachProgress>>) -> Result<Vec<BreachRange>> {
    let prefixes = breach_prefixes()?;
    let ranges = breach_ranges(prefixes, progress)?;
    keep_ranges(&ranges);
    Ok(ranges)
}

/// Last breach check results and their vault id, kept until the vault locks.
static RANGES: std::sync::Mutex<Option<(String, Vec<BreachRange>)>> = std::sync::Mutex::new(None);

fn keep_ranges(ranges: &[BreachRange]) {
    let vault = crate::vault_id().unwrap_or_default();
    *RANGES.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((vault, ranges.to_vec()));
}

pub(crate) fn forget_ranges() {
    *RANGES.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
}

/// Cached breach results for the open vault, if any since it opened.
#[uniffi::export]
pub fn audit_breaches() -> Option<Vec<BreachRange>> {
    let vault = crate::vault_id().unwrap_or_default();
    let kept = RANGES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    kept.as_ref().filter(|(kept, _)| *kept == vault).map(|(_, ranges)| ranges.clone())
}

/// Excludes a login from the audit or includes it again. Bumps its modified time, as on desktop.
#[uniffi::export]
pub fn set_audit_ignored(id: String, ignored: bool) -> Result<()> {
    let id = crate::parse_id(&id)?;
    with_vault(|vault| {
        let entry = vault.entry(id).ok_or_else(crate::not_found)?;
        if audit::is_ignored(&entry.overview) != ignored {
            vault.edit_overview(id, |overview| audit::set_ignored(overview, ignored))?;
        }
        Ok(())
    })
}

/// Runs the audit offline; `breaches` also marks breached passwords. Blocking.
#[uniffi::export]
pub fn security_audit(breaches: Option<Vec<BreachRange>>) -> Result<AuditReport> {
    let report = audit_with(breaches.as_deref())?;
    // After audit_with released the vault: keep_ranges locks it itself.
    if let Some(ranges) = &breaches {
        keep_ranges(ranges);
    }
    Ok(report)
}

fn audit_with(breaches: Option<&[BreachRange]>) -> Result<AuditReport> {
    with_vault(|vault| {
        let mut report = audit::audit(vault, keycove_core::now_ms())?;
        let breach_checked = breaches.is_some();
        if let Some(ranges) = breaches {
            let query = audit::breach_query(vault)?;
            let found = query.found(|prefix| {
                ranges
                    .iter()
                    .find(|range| range.prefix.eq_ignore_ascii_case(prefix))
                    .map(|range| range.body.as_str())
            });
            report.apply_breaches(found);
        }
        // Best effort; the next audit stamps what fails here.
        let _ = audit::stamp_findings(vault, &report, breach_checked, keycove_core::now_ms());
        let level = report.level();
        let since = |overview: &keycove_core::Overview, finding| audit::found_at(overview, finding);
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
                    breached_since: issues.breached.and_then(|_| since(&entry.overview, audit::Finding::Breached)),
                    weak_since: issues.weak.and_then(|_| since(&entry.overview, audit::Finding::Weak)),
                    reused_since: (issues.reused_with > 0).then(|| since(&entry.overview, audit::Finding::Reused)).flatten(),
                })
            })
            .collect();
        Ok(AuditReport {
            checked: report.checked as u32,
            score: report.score,
            score_label: level.label().to_owned(),
            score_level: level.key().to_owned(),
            weak: report.weak as u32,
            reused: report.reused as u32,
            old: report.old as u32,
            missing_2fa: report.missing_2fa as u32,
            breached: report.breached as u32,
            breach_checked,
            items,
            ignored: report.ignored.iter().filter_map(|id| Some(item_of(*id, &vault.entry(*id)?.overview))).collect(),
        })
    })
}

/// Audit list filters in display order. `renewal` lists `renewals()`, not issues.
#[uniffi::export]
pub fn audit_filters() -> Vec<String> {
    audit::Filter::ALL.iter().map(|filter| filter.key().to_owned()).collect()
}

/// Whether the issue matches the filter; unknown filters match nothing.
#[uniffi::export]
pub fn audit_issue_matches(filter: String, issue: AuditIssue) -> bool {
    use keycove_core::strength::Strength;
    let Some(filter) = audit::Filter::from_key(&filter) else {
        return false;
    };
    let issues = audit::Issues {
        weak: issue.weak.map(|score| if score == 0 { Strength::VeryWeak } else { Strength::Weak }),
        reused_with: issue.reused_with as usize,
        old_days: issue.old_days,
        missing_2fa: issue.missing_2fa,
        breached: issue.breached,
        changed_at: 0,
    };
    filter.keeps(&issues)
}
