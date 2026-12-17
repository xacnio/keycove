//! The email addresses page, as on the desktop: every address the vault holds with the items
//! that use it, and the breaches XposedOrNot knows each one from.
//!
//! The phone app does the network part itself: for each address it asks
//! `https://api.xposedornot.com/v1/breach-analytics?email=<address, percent-encoded>` (no more
//! than 2 a second; the free tier allows 25 an hour and 100 a day, and answers 429 with
//! `Retry-After` past that; 404 means no data) and hands each answer to [`parse_email_breaches`].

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

/// The breaches in one breach-analytics answer, newest first; empty when the address is in none.
/// `None` when the body isn't such an answer.
#[uniffi::export]
pub fn parse_email_breaches(body: String) -> Option<Vec<BreachInfo>> {
    let breaches = emails::parse_breaches(&body)?;
    Some(
        breaches
            .into_iter()
            .map(|breach| BreachInfo {
                passwords_readable: breach.exposes_passwords(),
                name: breach.name,
                domain: breach.domain,
                year: breach.year,
                data: breach.data,
                records: breach.records,
            })
            .collect(),
    )
}
