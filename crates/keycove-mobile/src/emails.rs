//! The email addresses page, as on the desktop: every address the vault holds with the items
//! that use it, and the breaches XposedOrNot knows each one from.
//!
//! [`email_check_run`] asks XposedOrNot about the addresses, with the run every app shares
//! (`keycove_drive::xposed::{check_all, Run}`): one at a time, paced to the free tier (2 a
//! second, 25 an hour, 100 a day), stopping at the first limit.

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
    /// The year it happened ("2015"), empty when unknown.
    pub year: String,
    /// What leaked: "Email addresses", "Passwords", …
    pub data: Vec<String>,
    /// Accounts in the breach, 0 when unknown.
    pub records: u64,
    /// Passwords leaked in plain text or easy to crack.
    pub passwords_readable: bool,
}

/// Every email address in the vault, the most used first. Trashed items are left out. Opens
/// every item's details: run it off the main thread.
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

/// Told as an [`email_check_run`] goes, from its thread (hop to the main thread to show it).
#[uniffi::export(with_foreign)]
pub trait EmailProgress: Send + Sync {
    /// `address` was asked about; `done` of `total` are. Return false to stop the run.
    fn checked(&self, address: String, done: u32, total: u32) -> bool;
}

/// How an [`email_check_run`] ended.
#[derive(Debug, Clone, uniffi::Record)]
pub struct EmailRun {
    /// `done` (every address asked about), `limited` (XposedOrNot's limit: the rest wait; try
    /// again after `retry_minutes` when it said) or `cancelled`.
    pub stopped: String,
    /// Minutes to wait after a limit (rounded up once, at most a day); `None` when it didn't say.
    pub retry_minutes: Option<u64>,
    /// What to show, always (in the person's language, plurals done): the limit with its wait,
    /// "Couldn’t check: …", "None of your addresses appeared in known breaches", or how many
    /// were checked and found (`keycove_drive::xposed::Run::ending`). Show it as is.
    pub message: Option<String>,
    /// How many addresses were asked about in this run.
    pub checked: u32,
    /// Several addresses were checked, none failed and none is in a breach: say so (a toast).
    pub none_found: bool,
    /// `message` is a problem (a limit, an address that couldn't be checked): show it where
    /// errors go; otherwise it is news (a toast, or nothing when it says what the list shows).
    #[uniffi(default = false)]
    pub problem: bool,
}

/// One address's last answer in this run of the app: `breaches` `None` when it couldn't be checked.
#[derive(Debug, Clone, uniffi::Record)]
pub struct EmailResult {
    pub address: String,
    pub breaches: Option<Vec<BreachInfo>>,
}

/// The answers so far, for the vault they belong to: kept while the app runs, so a run stopped by
/// the hourly limit goes on later from where it stopped. Another vault starts empty.
static RUN: std::sync::Mutex<Option<(String, keycove_drive::xposed::Run)>> = std::sync::Mutex::new(None);

fn with_run<T>(work: impl FnOnce(&mut keycove_drive::xposed::Run) -> T) -> T {
    let vault = crate::vault_id().unwrap_or_default();
    let mut guard = RUN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if guard.as_ref().is_none_or(|(kept, _)| *kept != vault) {
        *guard = Some((vault, keycove_drive::xposed::Run::new()));
    }
    work(&mut guard.as_mut().expect("just set").1)
}

/// The open vault's answers so far (see [`email_check_run`]), in the order they came.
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

/// The addresses among `addresses` still to check: never asked about in this run of the app, or
/// that couldn't be checked. For "Check the rest"; empty means "Check again" (all of them).
#[uniffi::export]
pub fn email_remaining(addresses: Vec<String>) -> Vec<String> {
    with_run(|run| run.remaining(&addresses))
}

/// Asks XposedOrNot about `addresses`, one at a time and paced to its free tier
/// (`keycove_drive::xposed::check_all`), keeping each answer ([`email_results`]) and telling
/// `progress` after each. Stops at the first limit. Sends each address itself (there is no
/// hashed lookup for emails). Blocks: run it off the main thread. The desktop runs the same
/// (`keycove_drive::xposed::Run`).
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
