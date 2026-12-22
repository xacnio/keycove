// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Logins that fit a page or app, ranked by `keycove_core::matching` (shared with the extension).

use crate::{Item, Result, item_of, with_vault};
use keycove_core::apps::Platform;
use keycove_core::matching::{self, Options, Target, Want};

fn phone_platform() -> Platform {
    if cfg!(target_os = "ios") { Platform::Ios } else { Platform::Android }
}

/// Blank values count as none. The app counts only without a page: in a browser the package is
/// the browser's.
pub(crate) fn target<'a>(page: Option<&'a str>, app: Option<&'a str>) -> Target<'a> {
    let page = page.map(str::trim).filter(|page| !page.is_empty());
    Target {
        page,
        app: app.map(str::trim).filter(|app| !app.is_empty() && page.is_none()).map(|app| (phone_platform(), app)),
    }
}

/// Matching items, best first. Phones never fill without a tap, so logins the browser may not
/// autofill are kept, but logins elsewhere on the site (outside their URL match) are not.
pub(crate) fn ranked(want: Want, page: Option<&str>, app: Option<&str>) -> Result<Vec<Item>> {
    let target = target(page, app);
    with_vault(|vault| {
        Ok(matching::rank(vault.entries(), &target, Options { want, wide: false })
            .into_iter()
            .map(|ranked| item_of(ranked.entry.id, &ranked.entry.overview))
            .collect())
    })
}

/// [`ranked`] for several pages, ranked together, each item once.
fn ranked_pages(want: Want, pages: &[String], app: Option<&str>) -> Result<Vec<Item>> {
    let pages: Vec<&str> = pages.iter().map(|page| page.trim()).filter(|page| !page.is_empty()).collect();
    // As in `target`: the app counts only without a page.
    let app = if pages.is_empty() { target(None, app).app } else { None };
    with_vault(|vault| {
        Ok(matching::rank_pages(vault.entries(), &pages, app, Options { want, wide: false })
            .into_iter()
            .map(|ranked| item_of(ranked.entry.id, &ranked.entry.overview))
            .collect())
    })
}

/// `find_logins` over several pages (iOS service identifiers), ranked together. Blank pages skipped.
#[uniffi::export]
pub fn find_logins_on(pages: Vec<String>, package_name: Option<String>) -> Result<Vec<Item>> {
    ranked_pages(Want::Logins, &pages, package_name.as_deref())
}

/// `find_one_time_codes` over several pages. No pages and no package: nothing.
#[uniffi::export]
pub fn find_one_time_codes_on(pages: Vec<String>, package_name: Option<String>) -> Result<Vec<Item>> {
    ranked_pages(Want::Codes, &pages, package_name.as_deref())
}

/// Why filling an item here needs the user's word first ([`fill_doubt`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FillDoubt {
    /// The item isn't linked to this app: it was picked by hand, or fits by the app's name alone,
    /// which any app may choose.
    AppName,
    /// A code without an address, titled as the page's site (`GitHub` on `github.xyz`).
    SiteName,
    /// An https login on a page given without a scheme, so maybe http.
    Scheme,
}

/// What to ask before filling `id` on `pages`, or in `package_name` without any. Ask once: filling
/// an app links it (`link_app`) and filling a code binds its site (`fill_one_time_code_on`). `codes`:
/// a one-time code is wanted. `signer`: the app's signing certificate, SHA-256 in hex. A link made for
/// another signer, or without one, is asked about once more.
#[uniffi::export]
pub fn fill_doubt(id: String, pages: Vec<String>, package_name: Option<String>, signer: Option<String>, codes: bool) -> Result<Option<FillDoubt>> {
    use keycove_core::matching::Doubt;
    let id = crate::parse_id(&id)?;
    let pages: Vec<&str> = pages.iter().map(|page| page.trim()).filter(|page| !page.is_empty()).collect();
    let app = if pages.is_empty() { target(None, package_name.as_deref()).app } else { None };
    with_vault(|vault| {
        let overview = &vault.entry(id).ok_or_else(crate::not_found)?.overview;
        let doubt = matching::doubt(overview, &pages, app, if codes { Want::Codes } else { Want::Logins });
        Ok(match doubt {
            Some(Doubt::AppName) => Some(FillDoubt::AppName),
            Some(Doubt::SiteName) => Some(FillDoubt::SiteName),
            Some(Doubt::Scheme) => Some(FillDoubt::Scheme),
            None => {
                let linked = app.is_none_or(|(_, id)| {
                    overview.apps.iter().any(|link| {
                        link.is_for(phone_platform(), id)
                            && signer.as_deref().is_none_or(|signer| link.signer.eq_ignore_ascii_case(signer.trim()))
                    })
                });
                (!linked).then_some(FillDoubt::AppName)
            }
        })
    })
}

/// Every key a login or code item could match a fill request under, sorted and unique. A locked
/// phone keeps them hashed to know whether unlocking will find something. Fails `Locked`.
#[uniffi::export]
pub fn login_place_keys() -> Result<Vec<String>> {
    with_vault(|vault| Ok(matching::place_keys(vault.entries(), phone_platform())))
}

/// Keys a fill request looks up; any hit is in `login_place_keys`. Works while locked.
#[uniffi::export]
pub fn place_keys_of(pages: Vec<String>, package_name: Option<String>) -> Vec<String> {
    let pages: Vec<&str> = pages.iter().map(|page| page.trim()).filter(|page| !page.is_empty()).collect();
    // As in `ranked_pages`: the app counts only without a page.
    let app = if pages.is_empty() { target(None, package_name.as_deref()).app } else { None };
    matching::target_place_keys(&pages, app)
}

/// Page for an address bar's text (`https://host` with a scheme, else the bare host); `None` if
/// not an address.
#[uniffi::export]
pub fn page_from_address(text: String) -> Option<String> {
    matching::page_from_address(&text)
}

/// An `ASCredentialIdentityStore` entry. `record` is the item id.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AutofillIdentity {
    Password { site: String, user: String, record: String },
    Code { site: String, label: String, record: String },
    Passkey { rp: String, user: String, credential_id: Vec<u8>, user_handle: Vec<u8>, record: String },
}

/// Everything the system may suggest (`keycove_core::matching::system_identities`): web
/// addresses only, no trash, archive or protected section. Fails `Locked`: keep the store as is.
#[uniffi::export]
pub fn autofill_identities() -> Result<Vec<AutofillIdentity>> {
    use keycove_core::matching::SystemIdentity;
    with_vault(|vault| {
        Ok(matching::system_identities(vault)
            .into_iter()
            .map(|identity| match identity {
                SystemIdentity::Password { site, user, record } => AutofillIdentity::Password { site, user, record: record.to_string() },
                SystemIdentity::Code { site, label, record } => AutofillIdentity::Code { site, label, record: record.to_string() },
                SystemIdentity::Passkey { rp, user, credential_id, user_handle, record } => {
                    AutofillIdentity::Passkey { rp, user, credential_id, user_handle, record: record.to_string() }
                }
            })
            .collect())
    })
}
