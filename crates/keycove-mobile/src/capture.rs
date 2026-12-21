// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! "Save this login?" after an autofill sign-in. Same rules on both phones and the desktop bridge.

use crate::{KeycoveError, Result, with_vault};
use keycove_core::capture::{self, Offer, Offered, Place, Saved};
use keycove_core::UnlockedVault;
use zeroize::Zeroizing;

#[derive(Debug, Clone, uniffi::Record)]
pub struct SaveOffer {
    /// `none`, `never` (site on the never-save list, see `site`), `add`, `update` (login `id`),
    /// `same` (login `id` already has this password).
    pub action: String,
    /// For `update` and `same`.
    pub id: Option<String>,
    /// Title for a new login; empty when there is no page and no app (the user names it).
    pub title: String,
    /// A new login's URL with scheme; `None` for an app.
    pub url: Option<String>,
    /// Registrable site, for "never for this site"; for `never`, the listed site.
    pub site: Option<String>,
    /// Title of the `update` / `same` login.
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

/// The app, only when no page is given (in a browser the package is the browser).
fn app_of<'a>(pages: &[&str], package_name: Option<&'a str>) -> Option<(keycove_core::apps::Platform, &'a str)> {
    if pages.is_empty() { crate::matching::target(None, package_name).app } else { None }
}

fn pages_of(pages: &[String]) -> Vec<&str> {
    pages.iter().map(|page| page.trim()).filter(|page| !page.is_empty()).collect()
}

/// Single-page form of [`save_offer_on`]. `never_save` adds to the vault's own list.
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

/// Ranks `pages` together; a new login keeps the first. `package_name` counts only without pages.
/// No pages and no app: `add` with an empty title.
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

#[derive(Debug, Clone, uniffi::Record)]
pub struct SaveResult {
    /// `added`, `updated`, `unchanged` (a given note is still added), `refused` (no password, or a
    /// new login on a never-save site).
    pub action: String,
    /// `None` for `refused`.
    pub id: Option<String>,
    /// Empty for `refused`.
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

/// Saves what [`save_offer_on`] offers: the new password on the matching login (old one to
/// history), or a new login. Without pages or app, a title is required. Blocking.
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

/// Older form of [`save_captured_on`]. Returns the login id, `None` if nothing was saved.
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

/// [`save_captured`] with a note. Prefer [`save_captured_on`].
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

/// Checks a never-save list kept outside the vault. For the vault's list use [`never_save_list`].
#[uniffi::export]
pub fn never_saves(never_save: Vec<String>, page: String) -> bool {
    capture::never_saves(&never_save, &page)
}

/// Edits a never-save list kept outside the vault. Prefer [`set_never_save_site`].
#[uniffi::export]
pub fn set_never_save(never_save: Vec<String>, site_or_url: String, on: bool) -> Vec<String> {
    capture::set_never_save(&never_save, &site_or_url, on)
}

/// The vault's never-save sites: registrable domains, lowercase, sorted. Merged per site on sync.
#[uniffi::export]
pub fn never_save_list() -> Result<Vec<String>> {
    with_vault(|vault| Ok(vault.never_save()))
}

/// Adds or removes a site on the vault's never-save list. Returns whether it changed.
#[uniffi::export]
pub fn set_never_save_site(site_or_url: String, on: bool) -> Result<bool> {
    with_vault(|vault| Ok(vault.set_never_save(&site_or_url, on)?))
}

/// Merges a never-save list kept outside the vault into it; sites removed in the vault stay off.
/// Idempotent. Call once after unlock, then delete the plain copy.
#[uniffi::export]
pub fn import_never_save(sites: Vec<String>) -> Result<bool> {
    with_vault(|vault| Ok(vault.import_never_save(&sites)?))
}

/// Registrable domain of `page` as the never-save list names it; empty if none. The app keeps
/// keyed hashes (device-only key) of the list to check it while the vault is locked.
#[uniffi::export]
pub fn never_save_site_of(page: String) -> String {
    capture::never_save_site(&page)
}
