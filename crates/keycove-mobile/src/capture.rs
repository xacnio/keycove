//! "Save this login?" after a sign-in the autofill saw (`keycove_core::capture`): what to offer,
//! then saving it. The same rules on both phones and the desktop's browser bridge: an existing
//! login for the page or app with the same username (trimmed, any case) gets the new password; a
//! new one is offered unless the page's site is on the never-save list, which the vault keeps
//! (synced with the items: [`never_save_list`]).

use crate::{KeycoveError, Result, with_vault};
use keycove_core::capture::{self, Offer, Offered, Place, Saved};
use keycove_core::UnlockedVault;
use zeroize::Zeroizing;

/// What to ask after a sign-in.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SaveOffer {
    /// `none` (ask nothing), `never` (a new login on a site on the never-save list: ask nothing,
    /// `site` names it; only from [`save_offer_on`], the older functions say `none` with `site`),
    /// `add` (a new login), `update` (a new password for login `id`), `same` (login `id` already
    /// has this password: ask nothing).
    pub action: String,
    /// The login, for `update` and `same`.
    pub id: Option<String>,
    /// What a new login will be called (the site's group name, the app's name, else "Login");
    /// empty for the others, and for a capture with no page and no app (the person names it).
    pub title: String,
    /// A new login's address, with its scheme; `None` for an app.
    pub url: Option<String>,
    /// A new login's site (`example.com`), to offer "never for this site"; for `never`, the site
    /// on the list.
    pub site: Option<String>,
    /// The title of the login `update` and `same` are about, for the sheet's text.
    #[uniffi(default = None)]
    pub existing_title: Option<String>,
}

fn save_offer_of(offered: Offered, never: &str) -> SaveOffer {
    let existing_title = offered.existing_title;
    let blank = |action: &str| SaveOffer { action: action.into(), id: None, title: String::new(), url: None, site: None, existing_title: existing_title.clone() };
    match offered.offer {
        Offer::Nothing => match offered.never {
            Some(site) => SaveOffer { site: Some(site), ..blank(never) },
            None => blank("none"),
        },
        Offer::Add { title, url, site } => SaveOffer { title, url, site, ..blank("add") },
        Offer::Update { id } => SaveOffer { id: Some(id.to_string()), ..blank("update") },
        Offer::Same { id } => SaveOffer { id: Some(id.to_string()), ..blank("same") },
    }
}

/// The phone's app, by package name or bundle id, when no page is given (in a browser the
/// package is the browser's, which no login names).
fn app_of<'a>(pages: &[&str], package_name: Option<&'a str>) -> Option<(keycove_core::apps::Platform, &'a str)> {
    if pages.is_empty() { crate::matching::target(None, package_name).app } else { None }
}

fn pages_of(pages: &[String]) -> Vec<&str> {
    pages.iter().map(|page| page.trim()).filter(|page| !page.is_empty()).collect()
}

/// What to ask after a sign-in on `page` (the address or bare host the browser showed) or in the
/// app `package_name` (called `app_name`). `never_save`: an extra never-save list besides the
/// vault's own (pass `[]`; the vault's list always counts). Prefer [`save_offer_on`].
#[uniffi::export]
pub fn save_offer(
    page: Option<String>,
    package_name: Option<String>,
    app_name: Option<String>,
    username: String,
    password: String,
    never_save: Vec<String>,
) -> Result<SaveOffer> {
    let password = Zeroizing::new(password);
    let target = crate::matching::target(page.as_deref(), package_name.as_deref());
    with_vault(|vault| {
        let pages: Vec<&str> = target.page.into_iter().collect();
        if pages.is_empty() && target.app.is_none() {
            return Ok(save_offer_of(Offered { offer: Offer::Nothing, never: None, existing_title: None }, "none"));
        }
        let place = Place { pages: &pages, app: target.app, app_name: app_name.as_deref() };
        Ok(save_offer_of(capture::offer_on(vault, &place, &username, &password, &never_save)?, "none"))
    })
}

/// What to ask after a sign-in: `pages` are ranked together (Android: the top page, then the
/// frame the fields are in; iOS: the request's service identifiers), a new login keeps the first.
/// `package_name` counts only without pages (in a browser it is the browser): pass it as is. No
/// pages and no app (text shared with no address): `add` with an empty title, the person names
/// it. A new login on a never-save site: `never` with its `site`.
#[uniffi::export]
pub fn save_offer_on(
    pages: Vec<String>,
    package_name: Option<String>,
    app_name: Option<String>,
    username: String,
    password: String,
) -> Result<SaveOffer> {
    let password = Zeroizing::new(password);
    let pages = pages_of(&pages);
    let place = Place { pages: &pages, app: app_of(&pages, package_name.as_deref()), app_name: app_name.as_deref() };
    with_vault(|vault| Ok(save_offer_of(capture::offer_on(vault, &place, &username, &password, &[] as &[&str])?, "never")))
}

/// What a save did, for the message the sheet shows.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SaveResult {
    /// `added` (a new login), `updated` (it got the new password), `unchanged` (it already had
    /// it; a note given was added to it), `refused` (nothing written: no password, or a new
    /// login on a never-save site).
    pub action: String,
    /// The login, but for `refused`.
    pub id: Option<String>,
    /// The login's title, for the message ("Saved “Kick”"); empty for `refused`.
    pub title: String,
}

fn result_of(vault: &mut UnlockedVault, saved: Saved) -> Result<SaveResult> {
    if saved == Saved::NeedsTitle {
        return Err(KeycoveError::Failed(keycove_i18n::t("Enter a title.").into()));
    }
    let id = saved.id();
    if let Some(id) = id.filter(|_| matches!(saved, Saved::Added(_) | Saved::Updated(_))) {
        keycove_core::site_icons::borrow(vault, id);
    }
    Ok(SaveResult {
        action: saved.key().to_owned(),
        id: id.map(|id| id.to_string()),
        title: id.and_then(|id| vault.entry(id)).map(|entry| entry.overview.title.clone()).unwrap_or_default(),
    })
}

/// Saves what [`save_offer_on`] offers, once the person agreed (or silently, where the app saves
/// without asking): the matching login's new password (the old one to its history, `notes`
/// after its own; nothing else changes), or a new login called `title` (empty or `None`: the
/// offered title) with `notes`. With no pages and no app: a login with only a name, the
/// username, password and notes; without a title it fails "Enter a title.". One call for iOS
/// AutoFill and the share sheet, and Android's save screen. Run it off the main thread.
#[uniffi::export]
#[allow(clippy::too_many_arguments)]
pub fn save_captured_on(
    pages: Vec<String>,
    package_name: Option<String>,
    app_name: Option<String>,
    title: Option<String>,
    username: String,
    password: String,
    notes: Option<String>,
) -> Result<SaveResult> {
    let password = Zeroizing::new(password);
    let notes = notes.map(Zeroizing::new);
    let pages = pages_of(&pages);
    let place = Place { pages: &pages, app: app_of(&pages, package_name.as_deref()), app_name: app_name.as_deref() };
    with_vault(|vault| {
        let extras = capture::Extras { title: title.as_deref(), notes: notes.as_deref().map(String::as_str) };
        let saved = capture::save_on(vault, &place, extras, &username, &password, &[] as &[&str])?;
        result_of(vault, saved)
    })
}

/// Saves what [`save_offer`] offered (see [`save_captured_on`], which also takes several pages
/// and notes): returns the login's id; `None` when there was nothing to save. `never_save`: as
/// for [`save_offer`].
#[uniffi::export]
pub fn save_captured(
    page: Option<String>,
    package_name: Option<String>,
    app_name: Option<String>,
    title: Option<String>,
    username: String,
    password: String,
    never_save: Vec<String>,
) -> Result<Option<String>> {
    let password = Zeroizing::new(password);
    let target = crate::matching::target(page.as_deref(), package_name.as_deref());
    with_vault(|vault| {
        let title = title.as_deref().map(str::trim).filter(|title| !title.is_empty());
        let id = capture::apply(vault, &target, app_name.as_deref(), title, &username, &password, &never_save)?;
        if let Some(id) = id {
            keycove_core::site_icons::borrow(vault, id);
        }
        Ok(id.map(|id| id.to_string()))
    })
}

/// [`save_captured`] with a note, for a login shared to Keycove (the iPhone's share sheet).
/// Prefer [`save_captured_on`], which also saves text shared without an address.
#[uniffi::export]
pub fn save_shared(
    page: Option<String>,
    title: Option<String>,
    username: String,
    password: String,
    notes: Option<String>,
    never_save: Vec<String>,
) -> Result<Option<String>> {
    let password = Zeroizing::new(password);
    let notes = notes.map(Zeroizing::new);
    let target = crate::matching::target(page.as_deref(), None);
    with_vault(|vault| {
        let extras = capture::Extras {
            title: title.as_deref().map(str::trim).filter(|title| !title.is_empty()),
            notes: notes.as_deref().map(String::as_str),
        };
        let id = capture::apply_with(vault, &target, None, extras, &username, &password, &never_save)?;
        if let Some(id) = id {
            keycove_core::site_icons::borrow(vault, id);
        }
        Ok(id.map(|id| id.to_string()))
    })
}

/// Whether saving logins is off for the page's site in `never_save` (a list kept outside the
/// vault; `keycove_core::capture::never_saves`). For the vault's own list use
/// [`never_save_list`] / [`never_save_site_of`].
#[uniffi::export]
pub fn never_saves(never_save: Vec<String>, page: String) -> bool {
    capture::never_saves(&never_save, &page)
}

/// A never-save list kept outside the vault with the site of `site_or_url` added or removed
/// (`keycove_core::capture::set_never_save`). The vault keeps the list now: use
/// [`set_never_save_site`].
#[uniffi::export]
pub fn set_never_save(never_save: Vec<String>, site_or_url: String, on: bool) -> Vec<String> {
    capture::set_never_save(&never_save, &site_or_url, on)
}

/// The sites never to offer saving a new login for, as the vault keeps them (synced with the
/// items, merged site by site across devices): registrable domains, lowercase, sorted. For the
/// settings list.
#[uniffi::export]
pub fn never_save_list() -> Result<Vec<String>> {
    with_vault(|vault| Ok(vault.never_save()))
}

/// Puts the site of `site_or_url` on the vault's never-save list (`on`: "Never ask on this
/// site") or takes it off. Any spelling of the site or an address on it. Returns whether the
/// list changed (then refresh what the app keeps for its locked check).
#[uniffi::export]
pub fn set_never_save_site(site_or_url: String, on: bool) -> Result<bool> {
    with_vault(|vault| Ok(vault.set_never_save(&site_or_url, on)?))
}

/// Moves a never-save list the app kept itself (the look's, its plain preferences) into the
/// vault: its sites the vault knows nothing about are added; one taken off in the vault stays
/// off. Safe to repeat. Call it once after unlocking, then delete the plain copy. Returns whether
/// the vault's list changed.
#[uniffi::export]
pub fn import_never_save(sites: Vec<String>) -> Result<bool> {
    with_vault(|vault| Ok(vault.import_never_save(&sites)?))
}

/// The site `page` is on as the never-save list names its sites (registrable domain, lowercase;
/// empty when it has none). For a check the app makes while the vault is locked (Android's
/// autofill not asking to unlock for a never-save site): the app keeps a keyed hash of each site
/// of [`never_save_list`], under a key that never leaves the device, and compares the page's.
#[uniffi::export]
pub fn never_save_site_of(page: String) -> String {
    capture::never_save_site(&page)
}
