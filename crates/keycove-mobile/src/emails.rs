// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Email addresses in the vault and their XposedOrNot breaches. Requests are paced to the free
//! tier (2/s, 25/h, 100/day) and stop at the first limit.

use crate::{Item, Result, item_of, with_vault};
use keycove_core::emails;

#[derive(Debug, Clone, uniffi::Record)]
pub struct EmailPlace {
    pub item: Item,
    /// Which value holds the address: "Username", "Email", a field's name.
    pub place: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct EmailEntry {
    /// Trimmed and lower-cased.
    pub address: String,
    pub uses: Vec<EmailPlace>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct BreachInfo {
    pub name: String,
    pub domain: String,
    /// "2015", empty when unknown.
    pub year: String,
    /// "Email addresses", "Passwords", …
    pub data: Vec<String>,
    /// 0 when unknown.
    pub records: u64,
    /// Passwords leaked in plain text or easy to crack.
    pub passwords_readable: bool,
}

/// Every address in the vault, most used first, trash excluded. Blocking.
#[uniffi::export]
pub fn email_addresses() -> Result<Vec<EmailEntry>> {
    with_vault(|vault| {
        let list = emails::collect(vault)?;
        Ok(list
            .into_iter()
            .map(|known| EmailEntry {
                address: known.address,
                uses: known
                    .uses
                    .into_iter()
                    .filter_map(|used| {
                        let entry = vault.entry(used.item)?;
                        Some(EmailPlace { item: item_of(used.item, &entry.overview), place: used.place })
                    })
                    .collect(),
            })
            .collect())
    })
}

fn breach_info(breach: emails::Breach) -> BreachInfo {
    BreachInfo {
        passwords_readable: breach.exposes_passwords(),
        name: breach.name,
        domain: breach.domain,
        year: breach.year,
        data: breach.data,
        records: breach.records,
    }
}

/// Check progress, called from the run's thread.
#[uniffi::export(with_foreign)]
pub trait EmailProgress: Send + Sync {
    /// Return false to stop the run.
    fn checked(&self, address: String, done: u32, total: u32) -> bool;
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct EmailRun {
    /// `done`, `limited` (retry after `retry_minutes` when given) or `cancelled`.
    pub stopped: String,
    /// Rounded up once, at most a day; `None` when the service didn't say.
    pub retry_minutes: Option<u64>,
    /// Localized summary (`keycove_drive::xposed::Run::ending`). Show as is.
    pub message: Option<String>,
    pub checked: u32,
    /// Several checked, none failed, none breached: show a toast.
    pub none_found: bool,
    /// `message` is an error (a limit, a failed check), else news.
    #[uniffi(default = false)]
    pub problem: bool,
}

/// Last answer per address this run; `breaches` is `None` when the check failed.
#[derive(Debug, Clone, uniffi::Record)]
pub struct EmailResult {
    pub address: String,
    pub breaches: Option<Vec<BreachInfo>>,
}

/// Results per vault id, kept for the app's lifetime so a rate-limited run resumes later.
static RUN: std::sync::Mutex<Option<(String, keycove_drive::xposed::Run)>> = std::sync::Mutex::new(None);

fn with_run<T>(work: impl FnOnce(&mut keycove_drive::xposed::Run) -> T) -> T {
    let vault = crate::vault_id().unwrap_or_default();
    let mut guard = RUN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if guard.as_ref().is_none_or(|(kept, _)| *kept != vault) {
        *guard = Some((vault, keycove_drive::xposed::Run::new()));
    }
    work(&mut guard.as_mut().expect("just set").1)
}

/// The open vault's results so far, in arrival order.
#[uniffi::export]
pub fn email_results() -> Vec<EmailResult> {
    with_run(|run| {
        run.results()
            .iter()
            .map(|(address, breaches)| EmailResult {
                address: address.clone(),
                breaches: breaches.as_ref().map(|breaches| breaches.iter().cloned().map(breach_info).collect()),
            })
            .collect()
    })
}

/// Addresses not checked yet this run, or that failed. Empty means "Check again" (all).
#[uniffi::export]
pub fn email_remaining(addresses: Vec<String>) -> Vec<String> {
    with_run(|run| run.remaining(&addresses))
}

/// Checks `addresses` one at a time, paced to the free tier; stops at the first limit. Sends each
/// address in clear (no hashed lookup exists for emails). Blocking.
#[uniffi::export]
pub fn email_check_run(addresses: Vec<String>, progress: Option<std::sync::Arc<dyn EmailProgress>>) -> EmailRun {
    use keycove_drive::xposed::{self, Stopped};
    let total = addresses.len() as u32;
    with_run(|run| run.start(addresses.len()));
    let stopped = xposed::check_all(&addresses, |index, address, answer| {
        with_run(|run| run.record(address, answer));
        progress.as_ref().is_none_or(|progress| progress.checked(address.to_owned(), index as u32 + 1, total))
    });
    let (ending, checked) = with_run(|run| (run.ending(stopped), run.checked() as u32));
    let (key, retry_minutes) = match stopped {
        Stopped::Done => ("done", None),
        Stopped::Limited { retry_minutes } => ("limited", retry_minutes),
        Stopped::Cancelled => ("cancelled", None),
    };
    EmailRun {
        stopped: key.to_owned(),
        retry_minutes,
        message: Some(ending.message),
        checked,
        none_found: ending.none_found,
        problem: ending.problem,
    }
}
