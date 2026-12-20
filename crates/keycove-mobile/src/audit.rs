//! The security audit the desktop's audit page shows: weak, reused and old passwords, sites that
//! offer 2FA not set up, and (when the person asks) passwords seen in breaches.
//!
//! The breach check asks Have I Been Pwned's range API from here ([`check_breaches`], or
//! [`breach_ranges`] for prefixes [`breach_prefixes`] gave), with the policy every app shares
//! (`keycove_drive::pwned`: six ranges at a time, the same timeouts, a generic User-Agent); the
//! app keeps the answers and hands them to [`security_audit`]. Only the first five hex digits of
//! each password's SHA-1 leave the phone; the rest is compared here.

use crate::{Item, KeycoveError, Result, item_of, with_vault};
use keycove_core::audit;
use std::sync::Arc;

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
    /// When each problem was first found (ms since the epoch), the same on every device: the
    /// lists show the newest first and the date beside it.
    #[uniffi(default = None)]
    pub breached_since: Option<i64>,
    #[uniffi(default = None)]
    pub weak_since: Option<i64>,
    #[uniffi(default = None)]
    pub reused_since: Option<i64>,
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
    /// The logins the person asked the audit to leave alone ([`set_audit_ignored`]), not counted
    /// above.
    pub ignored: Vec<Item>,
}

/// The first five hex digits of each login password's SHA-1, each once: what to ask the range
/// API about for the breach check.
#[uniffi::export]
pub fn breach_prefixes() -> Result<Vec<String>> {
    with_vault(|vault| Ok(audit::breach_query(vault)?.prefixes()))
}

/// Told as a breach check goes, from the check's own threads (hop to the main thread to show it).
#[uniffi::export(with_foreign)]
pub trait BreachProgress: Send + Sync {
    /// `finished` of `total` ranges are in.
    fn progress(&self, finished: u32, total: u32);
}

/// Asks the range API for each prefix (as [`breach_prefixes`] gave them), six at a time, and
/// returns the answers in their order. Fails at the first one that can't be had, so a partial
/// answer never passes for "none found". Blocks: run it off the main thread.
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

/// The whole network part of the breach check: the vault's prefixes, then their ranges
/// ([`breach_ranges`]). Keep what it returns and pass it to [`security_audit`]. The vault is
/// only held while the prefixes are worked out, not during the network wait.
#[uniffi::export]
pub fn check_breaches(progress: Option<Arc<dyn BreachProgress>>) -> Result<Vec<BreachRange>> {
    let prefixes = breach_prefixes()?;
    let ranges = breach_ranges(prefixes, progress)?;
    keep_ranges(&ranges);
    Ok(ranges)
}

/// The last breach check's answers, for the vault they belong to: kept while the app runs, so the
/// audit can show breaches again without asking the network. Another vault starts without.
static RANGES: std::sync::Mutex<Option<(String, Vec<BreachRange>)>> = std::sync::Mutex::new(None);

fn keep_ranges(ranges: &[BreachRange]) {
    let vault = crate::vault_id().unwrap_or_default();
    *RANGES.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((vault, ranges.to_vec()));
}

/// The open vault's last breach check answers (from [`check_breaches`] or given to
/// [`security_audit`]), `None` when there was none in this run of the app. Pass them to
/// [`security_audit`] to show the breaches again.
#[uniffi::export]
pub fn audit_breaches() -> Option<Vec<BreachRange>> {
    let vault = crate::vault_id().unwrap_or_default();
    let kept = RANGES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    kept.as_ref().filter(|(kept, _)| *kept == vault).map(|(_, ranges)| ranges.clone())
}

/// Tells the audit to leave a login alone (`ignored`), or to look at it again. Its "last
/// changed" time moves, as on the desktop: the person changed it.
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

/// Runs the audit, offline. With `breaches` (the range API's answers), also marks the passwords
/// found in breaches. Opens every login's secrets one at a time: run it off the main thread.
#[uniffi::export]
pub fn security_audit(breaches: Option<Vec<BreachRange>>) -> Result<AuditReport> {
    let report = audit_with(breaches.as_deref())?;
    // Kept after the vault is let go: `keep_ranges` asks for the vault's id itself.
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
        // When each problem was first found, kept with the item as the desktop keeps it. A date
        // that can't be written now is written by the next audit.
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

// ---- The list's filters ----

/// The filters of the audit list, in the order shown: `all`, `breached`, `weak`, `reused`,
/// `missing_2fa`, `old`, `renewal` (the last lists `renewals()`, not these issues).
#[uniffi::export]
pub fn audit_filters() -> Vec<String> {
    audit::Filter::ALL.iter().map(|filter| filter.key().to_owned()).collect()
}

/// Whether the issue is listed under the filter (one of [`audit_filters`]); an unknown filter
/// keeps nothing.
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
