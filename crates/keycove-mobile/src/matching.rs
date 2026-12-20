//! Which logins belong to what the person is filling: a web page in a browser (its domain or
//! whole address) or an app (its package name or bundle id). The ranking itself is the core's
//! (`keycove_core::matching`), the same the desktop's browser extension uses.

use crate::{Item, Result, item_of, with_vault};
use keycove_core::apps::Platform;
use keycove_core::matching::{self, Options, Target, Want};

/// The platform whose app links name the app being filled.
fn phone_platform() -> Platform {
    if cfg!(target_os = "ios") { Platform::Ios } else { Platform::Android }
}

/// What the phone is filling. Blank values count as none. The app counts only without a page:
/// with one, the package is the browser's, which no login names (so Android may pass the
/// package as it comes, without `takeIf { webDomain == null }`).
pub(crate) fn target<'a>(page: Option<&'a str>, app: Option<&'a str>) -> Target<'a> {
    let page = page.map(str::trim).filter(|page| !page.is_empty());
    Target {
        page,
        app: app.map(str::trim).filter(|app| !app.is_empty() && page.is_none()).map(|app| (phone_platform(), app)),
    }
}

/// The items that fit, best first, as list items. The phones never fill without a tap, so a
/// login that the browser may not fill by itself is still among them, and logins elsewhere on
/// the site (outside their own address setting) are not.
pub(crate) fn ranked(want: Want, page: Option<&str>, app: Option<&str>) -> Result<Vec<Item>> {
    let target = target(page, app);
    with_vault(|vault| {
        Ok(matching::rank(vault.entries(), &target, Options { want, wide: false })
            .into_iter()
            .map(|ranked| item_of(ranked.entry.id, &ranked.entry.overview))
            .collect())
    })
}

/// [`ranked`] for several pages at once, ranked together, each item once.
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

/// `find_logins` for every page a request names (iOS AutoFill's service identifiers): ranked
/// together, each login once (`keycove_core::matching::rank_pages`). Blank pages are skipped.
#[uniffi::export]
pub fn find_logins_on(pages: Vec<String>, package_name: Option<String>) -> Result<Vec<Item>> {
    ranked_pages(Want::Logins, &pages, package_name.as_deref())
}

/// `find_one_time_codes` for every page a request names, ranked together, each item once. With
/// no pages and no package: nothing (use `find_one_time_codes(None, None)` for every code).
#[uniffi::export]
pub fn find_one_time_codes_on(pages: Vec<String>, package_name: Option<String>) -> Result<Vec<Item>> {
    ranked_pages(Want::Codes, &pages, package_name.as_deref())
}

/// Every key under which a login or a code item could fit a fill request (`find_logins_on` /
/// `find_one_time_codes_on`; not the trash, the archive or a locked protected section): what a
/// locked phone keeps, hashed, to tell where unlocking can find something
/// (`keycove_core::matching::place_keys`). Sorted, each once. Fails `Locked` while locked.
#[uniffi::export]
pub fn login_place_keys() -> Result<Vec<String>> {
    with_vault(|vault| Ok(matching::place_keys(vault.entries(), phone_platform())))
}

/// The keys a fill request for these pages and app looks up: if `find_logins_on` or
/// `find_one_time_codes_on` finds anything for them, one of these is among `login_place_keys`.
/// Works while locked.
#[uniffi::export]
pub fn place_keys_of(pages: Vec<String>, package_name: Option<String>) -> Vec<String> {
    let pages: Vec<&str> = pages.iter().map(|page| page.trim()).filter(|page| !page.is_empty()).collect();
    // As in `ranked_pages`: the app counts only without a page.
    let app = if pages.is_empty() { target(None, package_name.as_deref()).app } else { None };
    matching::target_place_keys(&pages, app)
}

/// The page an address bar's text shows (`https://host` when it starts with a scheme, else the
/// bare host), or `None` when it isn't an address (`keycove_core::matching::page_from_address`).
#[uniffi::export]
pub fn page_from_address(text: String) -> Option<String> {
    matching::page_from_address(&text)
}

/// What the system's AutoFill store may suggest (`ASCredentialIdentityStore`). `record` is the
/// item id.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AutofillIdentity {
    Password { site: String, user: String, record: String },
    Code { site: String, label: String, record: String },
    Passkey { rp: String, user: String, credential_id: Vec<u8>, user_handle: Vec<u8>, record: String },
}

/// Everything the system may suggest: never items in a locked protected section, the trash or
/// the archive; web addresses only; the site is the registrable domain (else the host), each
/// once per item; a passkey's user falls back to its display name
/// (`keycove_core::matching::system_identities`). Fails `Locked` while the vault is locked:
/// keep what the store has then.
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
