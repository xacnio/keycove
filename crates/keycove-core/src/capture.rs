// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! "Save this login?": what to offer after a password sign-in, and saving it.
//! One rule for the browser extension and the phones' autofill.

use crate::apps::{AppLink, Platform};
use crate::matching::{self, Options, Target, Want};
use crate::model::{Details, ItemKind, Overview, PastPassword, UrlMatch, page_address, registrable_domain, site_group_name, site_name};
use crate::{ItemId, Result, SecretString, UnlockedVault};
use keycove_i18n::t;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offer {
    /// No password, or a new login for a never-save site.
    Nothing,
    /// `url` is `None` for an app.
    Add { title: String, url: Option<String>, site: Option<String> },
    Update { id: ItemId },
    Same { id: ItemId },
}

/// Trimmed, case-insensitive.
fn same_username(saved: &str, typed: &str) -> bool {
    saved.trim().to_lowercase() == typed.trim().to_lowercase()
}

fn page_parts(target: &Target) -> Option<(String, String)> {
    let page = matching::page_of(target.page?);
    if page.is_empty() {
        return None;
    }
    let url = page_address(&page);
    let site = registrable_domain(&url).to_lowercase();
    Some((url, site))
}

/// Lowercase registrable domain: `https://www.Kick.com/x` -> `kick.com`. Empty for nothing.
pub fn never_save_site(text: &str) -> String {
    registrable_domain(&matching::page_of(text)).to_lowercase()
}

impl UnlockedVault {
    /// Registrable domains, lowercase, sorted. Synced with the vault (`vault::prefs`).
    pub fn never_save(&self) -> Vec<String> {
        self.prefs().never_save_sites()
    }

    /// Adds or removes the site of `site_or_url`. Returns whether the list changed.
    pub fn set_never_save(&mut self, site_or_url: &str, on: bool) -> Result<bool> {
        let site = never_save_site(site_or_url);
        self.edit_prefs(|prefs| prefs.set_never_save(&site, on))
    }

    /// Merges a never-save list kept outside the vault. Only unknown sites are added, so an old
    /// list never brings back a site removed here. Idempotent; returns whether the list changed.
    pub fn import_never_save<S: AsRef<str>>(&mut self, sites: &[S]) -> Result<bool> {
        let sites: Vec<String> = sites.iter().map(|site| never_save_site(site.as_ref())).filter(|site| !site.is_empty()).collect();
        self.edit_prefs(|prefs| {
            let mut changed = false;
            for site in &sites {
                if !prefs.never_save.contains_key(site) {
                    changed |= prefs.set_never_save(site, true);
                }
            }
            changed
        })
    }

    pub fn never_saves(&self, page: &str) -> bool {
        never_saves(&self.never_save(), page)
    }
}


/// Entries are read as sites, so whole addresses or other cases still match.
pub fn never_saves<S: AsRef<str>>(never_save: &[S], page: &str) -> bool {
    let site = never_save_site(page);
    !site.is_empty() && never_save.iter().any(|entry| never_save_site(entry.as_ref()) == site)
}

/// Each entry as its lowercase registrable domain, deduped and sorted. Non-sites are dropped.
pub fn set_never_save<S: AsRef<str>>(never_save: &[S], site_or_url: &str, on: bool) -> Vec<String> {
    let site = never_save_site(site_or_url);
    let mut list: Vec<String> = never_save
        .iter()
        .map(|entry| never_save_site(entry.as_ref()))
        .filter(|entry| !entry.is_empty() && *entry != site)
        .collect();
    if on && !site.is_empty() {
        list.push(site);
    }
    list.sort();
    list.dedup();
    list
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Place<'a> {
    /// Ranked together (top page, then sign-in frame); a new login keeps the
    /// first, or the frame when that is another site. Empty for apps.
    pub pages: &'a [&'a str],
    pub app: Option<(Platform, &'a str)>,
    pub app_name: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    pub offer: Offer,
    /// The never-save site behind an [`Offer::Nothing`], so the sheet can say so.
    pub never: Option<String>,
    pub existing_title: Option<String>,
}

impl Offered {
    fn of(offer: Offer) -> Self {
        Offered { offer, never: None, existing_title: None }
    }
}

/// Whether an existing login may be overwritten from here: it names this app, or belongs to the page
/// the password was typed on. A guess by name, or a match on another page only, adds instead.
fn sure(vault: &UnlockedVault, id: ItemId, reason: matching::Reason, place: &Place, typed_on: Option<&str>) -> bool {
    match (reason, typed_on) {
        (matching::Reason::App, _) => true,
        (matching::Reason::Page, Some(page)) => vault
            .entry(id)
            .and_then(|entry| matching::fit(&entry.overview, &Target { page: Some(page), app: place.app }))
            .is_some_and(|fit| fit.reason == matching::Reason::Page),
        _ => false,
    }
}

/// `never_save`: an extra list kept outside the vault, besides the vault's own.
pub fn offer_on<S: AsRef<str>>(vault: &UnlockedVault, place: &Place, username: &str, password: &str, never_save: &[S]) -> Result<Offered> {
    if password.is_empty() {
        return Ok(Offered::of(Offer::Nothing));
    }
    let pages: Vec<&str> = place.pages.iter().map(|page| page.trim()).filter(|page| !page.is_empty()).collect();
    // The sign-in frame when it is another site's: the password is that site's, not the page's around it.
    let typed_on = pages.last().copied();
    if !pages.is_empty() || place.app.is_some() {
        // No username (password-only page): a login here with this password is the one used.
        let unknown_user = username.trim().is_empty();
        let mut same_password = None;
        for ranked in matching::rank_pages(vault.entries(), &pages, place.app, Options { want: Want::Logins, wide: false }) {
            let id = ranked.entry.id;
            let details = vault.details(id)?;
            let saved = details.username.as_ref().map(SecretString::expose).unwrap_or_default();
            let same = details.password.as_ref().is_some_and(|saved| saved.expose() == password);
            if same_username(saved, username) && (same || sure(vault, id, ranked.fit.reason, place, typed_on)) {
                let offer = if same { Offer::Same { id } } else { Offer::Update { id } };
                return Ok(Offered { offer, never: None, existing_title: Some(ranked.entry.overview.title.clone()) });
            }
            if unknown_user && same && same_password.is_none() {
                same_password = Some((id, ranked.entry.overview.title.clone()));
            }
        }
        if let Some((id, title)) = same_password {
            return Ok(Offered { offer: Offer::Same { id }, never: None, existing_title: Some(title) });
        }
    }
    let site_of = |page: &str| registrable_domain(&matching::page_of(page)).to_lowercase();
    let own = match (pages.first(), typed_on) {
        (Some(top), Some(frame)) if site_of(top) == site_of(frame) => Some(*top),
        _ => typed_on,
    };
    let Some((url, site)) = page_parts(&Target { page: own, app: place.app }) else {
        let Some((platform, app)) = place.app else {
            // Nothing to go by: the user names the login.
            return Ok(Offered::of(Offer::Add { title: String::new(), url: None, site: None }));
        };
        if platform == Platform::Android && vault.excluded_app(app).is_some_and(|excluded| excluded.save) {
            // Excluded app: like a never-save site, only new logins are blocked.
            return Ok(Offered::of(Offer::Nothing));
        }
        let title = place.app_name.map(str::trim).filter(|name| !name.is_empty()).unwrap_or(t("Login"));
        return Ok(Offered::of(Offer::Add { title: title.to_owned(), url: None, site: None }));
    };
    let kept = vault.never_save();
    if let Some(page) = pages.iter().find(|page| never_saves(never_save, page) || never_saves(&kept, page)) {
        return Ok(Offered { offer: Offer::Nothing, never: Some(never_save_site(page)), existing_title: None });
    }
    let titles: Vec<&str> = vault
        .entries()
        .iter()
        .filter(|entry| !entry.locked && entry.overview.kind == ItemKind::Login && entry.overview.active())
        .filter(|entry| crate::site_of(&entry.overview).as_deref() == Some(site.as_str()))
        .map(|entry| entry.overview.title.as_str())
        .collect();
    let title = if titles.is_empty() { site_name(&url) } else { site_group_name(&site, titles) };
    Ok(Offered::of(Offer::Add { title, url: Some(url), site: (!site.is_empty()).then_some(site) }))
}

/// [`offer_on`] for one page. With no page and no app, offers nothing.
pub fn offer<S: AsRef<str>>(vault: &UnlockedVault, target: &Target, app_name: Option<&str>, username: &str, password: &str, never_save: &[S]) -> Result<Offer> {
    if target.page.is_none() && target.app.is_none() {
        return Ok(Offer::Nothing);
    }
    let pages: Vec<&str> = target.page.into_iter().collect();
    Ok(offer_on(vault, &Place { pages: &pages, app: target.app, app_name }, username, password, never_save)?.offer)
}

/// Saves what [`offer`] offers. `None` when there was nothing to save.
#[allow(clippy::too_many_arguments)]
pub fn apply<S: AsRef<str>>(
    vault: &mut UnlockedVault,
    target: &Target,
    app_name: Option<&str>,
    title: Option<&str>,
    username: &str,
    password: &str,
    never_save: &[S],
) -> Result<Option<ItemId>> {
    apply_with(vault, target, app_name, Extras { title, notes: None }, username, password, never_save)
}

/// Extras from the iPhone share sheet.
#[derive(Debug, Clone, Copy, Default)]
pub struct Extras<'a> {
    /// Overrides a new login's title.
    pub title: Option<&'a str>,
    /// A new login's notes, or appended to an existing login's notes after a blank line.
    pub notes: Option<&'a str>,
}

/// [`apply`] with [`Extras`]. An existing login only gets the new password and note.
#[allow(clippy::too_many_arguments)]
pub fn apply_with<S: AsRef<str>>(
    vault: &mut UnlockedVault,
    target: &Target,
    app_name: Option<&str>,
    extras: Extras,
    username: &str,
    password: &str,
    never_save: &[S],
) -> Result<Option<ItemId>> {
    let offered = offer(vault, target, app_name, username, password, never_save)?;
    let place_pages: Vec<&str> = target.page.into_iter().collect();
    let place = Place { pages: &place_pages, app: target.app, app_name };
    Ok(match apply_offer(vault, &place, Offered::of(offered), extras, username, password)? {
        Saved::Added(id) | Saved::Updated(id) | Saved::Unchanged(id) => Some(id),
        Saved::Refused | Saved::NeedsTitle => None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saved {
    Added(ItemId),
    /// The old password went to the history.
    Updated(ItemId),
    /// A given note was still added.
    Unchanged(ItemId),
    /// No password, or a new login on a never-save site.
    Refused,
    /// No page and no app: ask for a title.
    NeedsTitle,
}

impl Saved {
    pub fn id(self) -> Option<ItemId> {
        match self {
            Saved::Added(id) | Saved::Updated(id) | Saved::Unchanged(id) => Some(id),
            Saved::Refused | Saved::NeedsTitle => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Saved::Added(_) => "added",
            Saved::Updated(_) => "updated",
            Saved::Unchanged(_) => "unchanged",
            Saved::Refused => "refused",
            Saved::NeedsTitle => "needs_title",
        }
    }
}

/// Saves what [`offer_on`] offers for `place`. With no page and no app, saves a name-only
/// login ([`Saved::NeedsTitle`] without a title).
pub fn save_on<S: AsRef<str>>(vault: &mut UnlockedVault, place: &Place, extras: Extras, username: &str, password: &str, never_save: &[S]) -> Result<Saved> {
    let offered = offer_on(vault, place, username, password, never_save)?;
    apply_offer(vault, place, offered, extras, username, password)
}

fn apply_offer(vault: &mut UnlockedVault, place: &Place, offered: Offered, extras: Extras, username: &str, password: &str) -> Result<Saved> {
    let note = extras.notes.map(str::trim).filter(|note| !note.is_empty());
    let append = |details: &mut Details| {
        if let Some(note) = note {
            let notes = details.notes.as_ref().map(|notes| notes.expose().trim_end().to_owned()).unwrap_or_default();
            let joined = if notes.is_empty() { note.to_owned() } else { format!("{notes}\n\n{note}") };
            details.notes = Some(SecretString::from_string(joined));
        }
    };
    match offered.offer {
        Offer::Nothing => Ok(Saved::Refused),
        Offer::Same { id } => {
            if note.is_some() {
                let mut details = vault.details(id)?;
                append(&mut details);
                let overview = vault.entry(id).ok_or(crate::Error::NotFound)?.overview.clone();
                vault.update(id, overview, Some(&details))?;
            }
            Ok(Saved::Unchanged(id))
        }
        Offer::Update { id } => {
            let mut details = vault.details(id)?;
            if let Some(old) = details.password.take() {
                details.password_history.push(PastPassword { password: old, replaced_at: crate::now_ms() });
            }
            details.password = Some(SecretString::new(password));
            append(&mut details);
            let overview = vault.entry(id).ok_or(crate::Error::NotFound)?.overview.clone();
            vault.update(id, overview, Some(&details))?;
            Ok(Saved::Updated(id))
        }
        Offer::Add { title: offered, url, .. } => {
            let given = extras.title.map(str::trim).filter(|title| !title.is_empty());
            let title = match given {
                Some(title) => title,
                None if offered.is_empty() => return Ok(Saved::NeedsTitle),
                None => &offered,
            };
            let mut overview = Overview::new(ItemKind::Login, title);
            let username = username.trim();
            overview.subtitle = username.to_owned();
            if let Some(url) = url {
                overview.urls = vec![url];
                UrlMatch::Host.stamp(&mut overview.extra);
            }
            if let Some((platform, id)) = place.app.map(|(platform, id)| (platform, id.trim())).filter(|(_, id)| !id.is_empty())
                && place.pages.iter().all(|page| page.trim().is_empty())
            {
                overview.apps.push(AppLink {
                    platform,
                    id: id.to_owned(),
                    title: String::new(),
                    name: place.app_name.map(str::trim).unwrap_or_default().to_owned(),
                    ..AppLink::default()
                });
            }
            let details = Details {
                username: (!username.is_empty()).then(|| SecretString::new(username)),
                password: Some(SecretString::new(password)),
                notes: note.map(SecretString::new),
                ..Details::default()
            };
            Ok(Saved::Added(vault.add(overview, &details)?))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::Platform;
    use crate::vault::Vault;
    use keycove_crypto::{KdfParams, SecretBytes};

    fn vault(dir: &tempfile::TempDir) -> UnlockedVault {
        Vault::create_with(&dir.path().join("v"), &SecretBytes::from_slice(b"pw"), KdfParams::MINIMUM).unwrap().0
    }

    fn add_login(vault: &mut UnlockedVault, title: &str, url: &str, username: &str, password: &str) -> ItemId {
        let mut overview = Overview::new(ItemKind::Login, title);
        overview.urls = vec![url.to_owned()];
        let details = Details { username: Some(SecretString::new(username)), password: Some(SecretString::new(password)), ..Details::default() };
        vault.add(overview, &details).unwrap()
    }

    const NONE: &[&str] = &[];

    #[test]
    fn same_update_and_add() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = vault(&dir);
        let id = add_login(&mut vault, "Kick", "https://kick.com", "Ada@Example.com", "old pass");
        let page = Target::page("https://kick.com/login?next=x");
        assert_eq!(offer(&vault, &page, None, " ada@example.com ", "old pass", NONE).unwrap(), Offer::Same { id });
        assert_eq!(offer(&vault, &page, None, "ada@example.com", "new pass", NONE).unwrap(), Offer::Update { id });
        assert_eq!(offer(&vault, &page, None, "ada", "", NONE).unwrap(), Offer::Nothing);
        assert_eq!(
            offer(&vault, &page, None, "someone else", "x", NONE).unwrap(),
            Offer::Add { title: "Kick".into(), url: Some("https://kick.com/login".into()), site: Some("kick.com".into()) }
        );

        // Updating keeps everything but the password, the old one going to the history.
        assert_eq!(apply(&mut vault, &page, None, None, "ADA@example.com", "new pass", NONE).unwrap(), Some(id));
        let details = vault.details(id).unwrap();
        assert_eq!(details.password.as_ref().unwrap().expose(), "new pass");
        assert_eq!(details.password_history.last().unwrap().password.expose(), "old pass");
        assert_eq!(details.username.as_ref().unwrap().expose(), "Ada@Example.com");
    }

    #[test]
    fn no_username_caught() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = vault(&dir);
        let id = add_login(&mut vault, "Kick", "https://kick.com", "ada", "secret");
        let page = Target::page("https://kick.com/password");
        // The saved password: signed in with that login, nothing to save.
        assert_eq!(offer(&vault, &page, None, "  ", "secret", NONE).unwrap(), Offer::Same { id });
        // Another password: a new login.
        assert!(matches!(offer(&vault, &page, None, "", "other", NONE).unwrap(), Offer::Add { .. }));
        // Typed later, it finds the login again.
        assert_eq!(offer(&vault, &page, None, "ADA", "other", NONE).unwrap(), Offer::Update { id });
    }

    #[test]
    fn never_save_blocks_only_new_logins() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = vault(&dir);
        let id = add_login(&mut vault, "Kick", "https://kick.com", "ada", "old");
        let page = Target::page("id.kick.com");
        let never = ["KICK.com"];
        assert_eq!(offer(&vault, &page, None, "ada", "new", &never).unwrap(), Offer::Update { id });
        assert_eq!(offer(&vault, &page, None, "bob", "new", &never).unwrap(), Offer::Nothing);
        assert!(never_saves(&never, "https://www.kick.com/x"));
    }

    #[test]
    fn a_new_login_for_a_bare_host_and_for_an_app() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = vault(&dir);
        let page = Target::page("mail.example.com");
        let id = apply(&mut vault, &page, None, None, " ada ", "pw", NONE).unwrap().unwrap();
        let overview = vault.entry(id).unwrap().overview.clone();
        assert_eq!(overview.title, "Example");
        assert_eq!(overview.urls, ["https://mail.example.com"]);
        assert_eq!(UrlMatch::of(&overview), UrlMatch::Host);
        assert_eq!(overview.subtitle, "ada");

        let app = Target { page: None, app: Some((Platform::Android, "com.chat.app")) };
        let id = apply(&mut vault, &app, Some("Chat"), Some("My chat"), "ada", "pw", NONE).unwrap().unwrap();
        let overview = vault.entry(id).unwrap().overview.clone();
        assert_eq!(overview.title, "My chat");
        assert!(overview.urls.is_empty());
        assert_eq!(overview.apps[0].id, "com.chat.app");
        // The login is linked to the app.
        assert_eq!(offer(&vault, &app, Some("Chat"), "ada", "pw", NONE).unwrap(), Offer::Same { id });
    }

    #[test]
    fn an_app_excluded_from_saving_gets_only_updates() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = vault(&dir);
        let app = Target { page: None, app: Some((Platform::Android, "com.chat.app")) };
        let id = apply(&mut vault, &app, Some("Chat"), None, "ada", "pw", NONE).unwrap().unwrap();
        // Only the floating button off: saving still asks.
        assert!(vault.set_excluded_app("Com.Chat.App", false, true, false).unwrap());
        assert!(matches!(offer(&vault, &app, Some("Chat"), "bob", "pw", NONE).unwrap(), Offer::Add { .. }));
        assert!(vault.set_excluded_app("com.chat.app", true, true, false).unwrap());
        assert_eq!(offer(&vault, &app, Some("Chat"), "bob", "pw", NONE).unwrap(), Offer::Nothing);
        assert_eq!(apply(&mut vault, &app, Some("Chat"), None, "bob", "pw", NONE).unwrap(), None);
        assert_eq!(offer(&vault, &app, Some("Chat"), "ada", "new", NONE).unwrap(), Offer::Update { id });
        // Another app, and a page, are not concerned.
        let other = Target { page: None, app: Some((Platform::Android, "com.other")) };
        assert!(matches!(offer(&vault, &other, Some("Other"), "bob", "pw", NONE).unwrap(), Offer::Add { .. }));
        assert!(vault.remove_excluded_app("com.chat.app").unwrap());
        assert!(matches!(offer(&vault, &app, Some("Chat"), "bob", "pw", NONE).unwrap(), Offer::Add { .. }));
    }

    #[test]
    fn a_new_login_takes_the_title_its_site_shares() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = vault(&dir);
        add_login(&mut vault, "Work mail", "https://mail.example.com", "a", "1");
        add_login(&mut vault, "work mail", "https://example.com", "b", "2");
        let offered = offer(&vault, &Target::page("https://example.com/signup"), None, "c", "3", NONE).unwrap();
        assert!(matches!(offered, Offer::Add { ref title, .. } if title == "Work mail"));
    }

    #[test]
    fn never_save_entries_are_sites() {
        let old = ["https://www.Kick.com/login", "bank.example", "", "Bank.Example"];
        assert!(never_saves(&old, "kick.com"));
        let added = set_never_save(&old, "https://mail.Google.com/x", true);
        assert_eq!(added, ["bank.example", "google.com", "kick.com"]);
        assert_eq!(set_never_save(&added, "KICK.COM", false), ["bank.example", "google.com"]);
        assert_eq!(set_never_save(&added, "   ", true), added);
    }

    #[test]
    fn notes_go_on_new_logins_and_after_existing_ones() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = vault(&dir);
        let page = Target::page("https://shop.example.com/a?b");
        let note = Extras { title: Some("Shop"), notes: Some("  first note 
") };
        let id = apply_with(&mut vault, &page, None, note, "ada", "pw", NONE).unwrap().unwrap();
        assert_eq!(vault.details(id).unwrap().notes.unwrap().expose(), "first note");
        assert_eq!(vault.entry(id).unwrap().overview.title, "Shop");
        // Same password: only the note is added. A new one: the password changes, the addresses stay.
        apply_with(&mut vault, &page, None, Extras { title: None, notes: Some("second") }, "ada", "pw", NONE).unwrap();
        let other = Target::page("https://shop.example.com/other");
        apply_with(&mut vault, &other, None, Extras { title: Some("Ignored"), notes: Some("third") }, "ADA", "new", NONE).unwrap();
        let details = vault.details(id).unwrap();
        assert_eq!(details.notes.unwrap().expose(), "first note

second

third");
        assert_eq!(details.password.unwrap().expose(), "new");
        let overview = &vault.entry(id).unwrap().overview;
        assert_eq!((overview.title.as_str(), overview.urls.as_slice()), ("Shop", &["https://shop.example.com/a".to_owned()][..]));
        assert_eq!(apply_with(&mut vault, &page, None, note, "bob", "", NONE).unwrap(), None);
    }

    #[test]
    fn the_vault_keeps_the_never_save_list() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = vault(&dir);
        assert!(vault.set_never_save("https://www.Kick.com/login", true).unwrap());
        assert!(!vault.set_never_save("kick.com", true).unwrap());
        assert_eq!(vault.never_save(), ["kick.com"]);
        let page = Target::page("id.kick.com");
        assert_eq!(offer(&vault, &page, None, "bob", "pw", NONE).unwrap(), Offer::Nothing);
        let offered = offer_on(&vault, &Place { pages: &["id.kick.com"], ..Place::default() }, "bob", "pw", NONE).unwrap();
        assert_eq!((offered.offer, offered.never.as_deref()), (Offer::Nothing, Some("kick.com")));
        assert!(vault.set_never_save("KICK.COM", false).unwrap());
        assert!(vault.never_save().is_empty());
        assert!(matches!(offer(&vault, &page, None, "bob", "pw", NONE).unwrap(), Offer::Add { .. }));
    }

    #[test]
    fn importing_an_old_list_is_idempotent_and_never_brings_back_a_removal() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = vault(&dir);
        let old = ["https://www.Bank.example/", "kick.com", ""];
        assert!(vault.import_never_save(&old).unwrap());
        assert_eq!(vault.never_save(), ["bank.example", "kick.com"]);
        assert!(!vault.import_never_save(&old).unwrap());
        // Removed here: the same old list does not bring it back.
        vault.set_never_save("kick.com", false).unwrap();
        assert!(!vault.import_never_save(&old).unwrap());
        assert_eq!(vault.never_save(), ["bank.example"]);
        // A new site in it still comes.
        assert!(vault.import_never_save(&["shop.example"]).unwrap());
        assert_eq!(vault.never_save(), ["bank.example", "shop.example"]);
    }

    #[test]
    fn the_never_save_list_syncs_site_by_site() {
        use keycove_crypto::KdfParams;
        let dir = tempfile::tempdir().unwrap();
        let (mut a, key) = crate::Vault::create_with(&dir.path().join("a"), &SecretBytes::from_slice(b"pw"), KdfParams::MINIMUM).unwrap();
        a.set_never_save("one.example", true).unwrap();
        a.set_never_save("two.example", true).unwrap();
        let mut b = crate::Vault::join(&dir.path().join("b"), &a.export_snapshot().unwrap(), &SecretBytes::from_slice(b"pw"), &key).unwrap();
        assert_eq!(b.never_save(), ["one.example", "two.example"]);
        // Meanwhile each adds one and removes one.
        let before = a.sync_fingerprint();
        a.set_never_save("three.example", true).unwrap();
        a.set_never_save("one.example", false).unwrap();
        assert_ne!(before, a.sync_fingerprint());
        b.set_never_save("four.example", true).unwrap();
        b.set_never_save("two.example", false).unwrap();
        let from_a = a.export_snapshot().unwrap();
        let from_b = b.export_snapshot().unwrap();
        let report = a.merge_snapshot(&from_b).unwrap();
        assert!(report.prefs_changed && !report.changed_items());
        assert!(b.merge_snapshot(&from_a).unwrap().prefs_changed);
        assert_eq!(a.never_save(), ["four.example", "three.example"]);
        assert_eq!(b.never_save(), a.never_save());
        assert!(!a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap().prefs_changed);
    }

    #[test]
    fn several_pages_and_no_page() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = vault(&dir);
        let id = add_login(&mut vault, "Accounts", "https://accounts.example.com", "ada", "old");
        // Signed in through a frame of another site: the frame's login is found.
        let place = Place { pages: &["https://shop.test", "https://accounts.example.com"], ..Place::default() };
        let offered = offer_on(&vault, &place, "ada", "new", NONE).unwrap();
        assert_eq!((offered.offer, offered.existing_title.as_deref()), (Offer::Update { id }, Some("Accounts")));
        assert_eq!(save_on(&mut vault, &place, Extras::default(), "ada", "new", NONE).unwrap(), Saved::Updated(id));
        assert_eq!(save_on(&mut vault, &place, Extras::default(), "ada", "new", NONE).unwrap(), Saved::Unchanged(id));
        // A new one belongs to the frame it was typed in, never to the page around it.
        let Saved::Added(new) = save_on(&mut vault, &place, Extras::default(), "bob", "pw", NONE).unwrap() else { panic!() };
        assert_eq!(vault.entry(new).unwrap().overview.urls, ["https://accounts.example.com"]);
        // On one site the page itself is kept.
        let same = Place { pages: &["https://www.example.org/in", "https://login.example.org"], ..Place::default() };
        let Saved::Added(new) = save_on(&mut vault, &same, Extras::default(), "dan", "pw", NONE).unwrap() else { panic!() };
        assert_eq!(vault.entry(new).unwrap().overview.urls, ["https://www.example.org/in"]);
        // A login of the page around the frame isn't overwritten with the frame's password.
        let shop = add_login(&mut vault, "Shop", "https://shop.test", "eve", "shop pw");
        assert!(matches!(offer_on(&vault, &place, "eve", "new", NONE).unwrap().offer, Offer::Add { .. }));
        assert_eq!(offer_on(&vault, &place, "eve", "shop pw", NONE).unwrap().offer, Offer::Same { id: shop });
        // Nor one that an app's name only suggests.
        let app = Place { app: Some((Platform::Android, "com.shop.android")), ..Place::default() };
        assert!(matches!(offer_on(&vault, &app, "eve", "new", NONE).unwrap().offer, Offer::Add { .. }));
        // A never-save site among the pages refuses a new login.
        vault.set_never_save("shop.test", true).unwrap();
        assert_eq!(save_on(&mut vault, &place, Extras::default(), "carl", "pw", NONE).unwrap(), Saved::Refused);

        // No page, no app: a login with only a name, or ask for one.
        let nowhere = Place::default();
        assert_eq!(offer_on(&vault, &nowhere, "x", "pw", NONE).unwrap().offer, Offer::Add { title: String::new(), url: None, site: None });
        assert_eq!(save_on(&mut vault, &nowhere, Extras::default(), "x", "pw", NONE).unwrap(), Saved::NeedsTitle);
        assert_eq!(save_on(&mut vault, &nowhere, Extras { title: Some("  "), notes: None }, "x", "pw", NONE).unwrap(), Saved::NeedsTitle);
        let extras = Extras { title: Some(" Router "), notes: Some("in the hall") };
        let Saved::Added(router) = save_on(&mut vault, &nowhere, extras, " admin ", "pw", NONE).unwrap() else { panic!() };
        let overview = &vault.entry(router).unwrap().overview;
        assert_eq!((overview.title.as_str(), overview.urls.len(), overview.subtitle.as_str()), ("Router", 0, "admin"));
        assert_eq!(vault.details(router).unwrap().notes.unwrap().expose(), "in the hall");
        assert_eq!(save_on(&mut vault, &nowhere, extras, "admin", "", NONE).unwrap(), Saved::Refused);
    }
}
