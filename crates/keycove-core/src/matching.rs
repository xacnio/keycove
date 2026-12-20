//! Which logins belong where the person is signing in, and in what order to offer them: the one
//! ranking the browser extension (through the desktop app), the phones' autofill and their
//! one-time code lookups all use, so a login offered first on one is offered first on all.
//!
//! What it decided where the apps used to differ:
//!
//! * **A login's own address setting** ([`UrlMatch`]) decides whether it belongs on a page
//!   ([`Place::Here`]). Elsewhere on the same site it is only [`Place::Nearby`]: listed when the
//!   person asks to see more, never filled by itself, never offered by the phones.
//! * **Never an https login on an http page**: anyone on the network could read or change what is
//!   filled there. A login saved for http may be filled on https (the site got safer).
//! * **The narrowest login first**: one saved for this very address, then for this host, then for
//!   the whole site ([`specificity`]). The phones used to give every site match the same weight.
//! * **Then the person's order**: the order they put the site's logins in ([`Overview::rank_key`]),
//!   then the one used last, then favourites, then by title. What the browser fills by itself
//!   ([`autofill_choice`]) is the first of this same order, so the list's first is the one filled.
//! * **[`Overview::autofill`] only stops filling by itself on page load** (the desktop's browser
//!   extension). It never takes a login out of a list: the phones fill only after a tap.
//! * **Sites are registrable domains with the shared hosting suffixes** ([`same_site`]):
//!   `alice.github.io` and `bob.github.io` are different sites.

use crate::ItemId;
use crate::apps::Platform;
use crate::listing::fold;
use crate::model::{ItemKind, Overview, UrlMatch, page_address, registrable_domain, same_site, site_name};
use crate::vault::Entry;
use std::cmp::{Ordering, Reverse};

/// Where the person is filling.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Target<'a> {
    /// The page's address. A bare host (`example.com`, all Android's autofill may give) is taken
    /// as `https://example.com`; pass the whole address when the scheme is known, so a login
    /// saved for https is kept off an http page.
    pub page: Option<&'a str>,
    /// The app being filled, by its package name, bundle id or executable. In a browser this is
    /// the browser, which no login names, so the page decides.
    pub app: Option<(Platform, &'a str)>,
}

impl<'a> Target<'a> {
    pub fn page(page: &'a str) -> Self {
        Self { page: Some(page), app: None }
    }
}

/// Where a login stands for a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Within what the login is limited to: offered and filled.
    Here,
    /// Elsewhere on the same site: shown only when asked for.
    Nearby,
}

/// Why a login fits, strongest first (the order sorts by it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Reason {
    /// The login names this app.
    App,
    /// The page is within the login's address setting.
    Page,
    /// The app's package names the login's site: `instagram` of `instagram.com` in
    /// `com.instagram.android`.
    AppName,
    /// An item without addresses titled as the page's site or a word of the app's package (an
    /// authenticator added by hand). Only with [`Want::Codes`].
    Named,
    /// The login's title is a word of the app's package.
    Title,
    /// Elsewhere on the page's site ([`Place::Nearby`]). Only with [`Options::wide`].
    Nearby,
}

/// How well an item fits a [`Target`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fit {
    pub reason: Reason,
    /// With [`Reason::Page`]: how narrowly the login was saved for the page ([`specificity`]).
    /// 0 otherwise.
    pub specificity: usize,
}

/// What a lookup is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Want {
    /// Logins, to fill a username and password.
    #[default]
    Logins,
    /// Logins and authenticators with a one-time code, to fill a code. An authenticator without
    /// addresses may also fit by its title ([`Reason::Named`]).
    Codes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    pub want: Want,
    /// Also the logins elsewhere on the page's site ([`Reason::Nearby`]), after the others. Only
    /// when the person asked to see them.
    pub wide: bool,
}

/// One item that fits, with why.
#[derive(Debug, Clone, Copy)]
pub struct Ranked<'a> {
    pub entry: &'a Entry,
    pub fit: Fit,
}

/// The page as an address: a bare host becomes `https://host`. Empty when there is none.
pub fn page_of(text: &str) -> String {
    let text = text.trim();
    if text.is_empty() || text.contains("://") {
        text.to_owned()
    } else {
        format!("https://{}", text.trim_end_matches('.'))
    }
}

/// Never a login kept for an encrypted (https) address on an unencrypted (http) page, where
/// anyone on the network could read or change what is filled.
pub fn scheme_ok(saved: &str, page: &str) -> bool {
    let secure = |url: &str| url.trim_start().get(..8).is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"));
    let plain = |url: &str| url.trim_start().get(..7).is_some_and(|scheme| scheme.eq_ignore_ascii_case("http://"));
    !(secure(saved) && plain(page))
}

/// Where a login stands for a page; `None` when it belongs to another site (or only to the
/// https version of this http page).
pub fn placement(overview: &Overview, page: &str) -> Option<Place> {
    let mode = UrlMatch::of(overview);
    let urls = || overview.urls.iter().filter(|saved| scheme_ok(saved, page));
    if urls().any(|saved| mode.matches(saved, page)) {
        Some(Place::Here)
    } else if urls().any(|saved| same_site(saved, page)) {
        Some(Place::Nearby)
    } else {
        None
    }
}

/// How narrowly a login that belongs on `page` was saved for it: the whole site (1), a host (2),
/// or an address (3 and up, the longer the closer).
pub fn specificity(overview: &Overview, page: &str) -> usize {
    let mode = UrlMatch::of(overview);
    match mode {
        UrlMatch::Domain => 1,
        UrlMatch::Host => 2,
        UrlMatch::Prefix => {
            3 + overview
                .urls
                .iter()
                .filter(|saved| scheme_ok(saved, page) && mode.matches(saved, page))
                .map(|saved| page_address(saved).len())
                .max()
                .unwrap_or(0)
        }
    }
}

/// Parts of package names that say nothing about whose app it is.
const NOISE: &[&str] = &[
    "com", "org", "net", "io", "app", "apps", "android", "ios", "mobile", "client", "main", "lite", "beta", "free",
    "pro", "prod", "release", "www", "co", "uk", "tr", "de",
];

/// The words of a package name that can name a site or a service: `com.instagram.android` →
/// `instagram`.
fn package_words(package: &str) -> Vec<String> {
    package
        .to_lowercase()
        .split(['.', '_'])
        .filter(|word| !word.is_empty() && !NOISE.contains(word))
        .map(str::to_owned)
        .collect()
}

/// How well an item fits the target, if at all.
pub fn fit(overview: &Overview, target: &Target) -> Option<Fit> {
    let app = target.app.map(|(platform, id)| (platform, id.trim())).filter(|(_, id)| !id.is_empty());
    if let Some((platform, id)) = app {
        let linked = overview
            .apps
            .iter()
            .any(|link| link.platform == platform && !link.id.trim().is_empty() && link.id.trim().eq_ignore_ascii_case(id));
        if linked {
            return Some(Fit { reason: Reason::App, specificity: 0 });
        }
    }
    let page = target.page.map(page_of).filter(|page| !page.is_empty());
    if let Some(page) = page {
        return match placement(overview, &page)? {
            Place::Here => Some(Fit { reason: Reason::Page, specificity: specificity(overview, &page) }),
            Place::Nearby => Some(Fit { reason: Reason::Nearby, specificity: 0 }),
        };
    }
    let (_, id) = app?;
    let words = package_words(id);
    // "instagram" of instagram.com in com.instagram.android.
    let by_site = overview.urls.iter().any(|url| {
        let domain = registrable_domain(url);
        let label = domain.split('.').next().unwrap_or_default();
        label.chars().count() >= 4 && words.iter().any(|word| word == label)
    });
    if by_site {
        return Some(Fit { reason: Reason::AppName, specificity: 0 });
    }
    let title = overview.title.trim().to_lowercase().replace(' ', "");
    (title.chars().count() >= 4 && words.contains(&title)).then_some(Fit { reason: Reason::Title, specificity: 0 })
}

/// An item without addresses that is titled as the page's site (`GitHub` on `github.com`) or as a
/// word of the app's package: an authenticator added by hand. One with addresses said where it
/// belongs, so it never fits by name.
pub fn fit_by_name(overview: &Overview, target: &Target) -> Option<Fit> {
    if !overview.urls.is_empty() {
        return None;
    }
    let title = squash(&overview.title);
    if title.chars().count() < 3 {
        return None;
    }
    let named = match target.page.map(page_of).filter(|page| !page.is_empty()) {
        Some(page) => squash(&site_name(&page)) == title,
        None => target.app.is_some_and(|(_, id)| package_words(id).contains(&title)),
    };
    named.then_some(Fit { reason: Reason::Named, specificity: 0 })
}

/// A title or site name as [`fit_by_name`] compares them: lowercase, without any whitespace.
fn squash(text: &str) -> String {
    text.trim().to_lowercase().chars().filter(|c| !c.is_whitespace()).collect()
}

/// Every key under which an item a phone's lookup may offer ([`rank`] / [`rank_pages`] for
/// [`Want::Logins`] or [`Want::Codes`], not [`Options::wide`]) could fit some target, sorted,
/// each once. With [`target_place_keys`] it tells, without the items, whether a target may have
/// any (a locked phone keeps them hashed): if the lookup finds an item, the two share a key.
/// Broader than the matcher, never narrower:
///
/// * `site:<registrable domain>` of each address (a login limited to a host or an address is
///   listed under its whole site);
/// * `app:<package>` of each app link for `platform`, lowercase;
/// * `word:<w>` for what a package word may name: the first label of an address's site, the
///   title without spaces ([`Reason::AppName`], [`Reason::Title`]) and, for a code item without
///   addresses, its squashed title ([`Reason::Named`]);
/// * `name:<title>` for a code item without addresses, as a page's site name matches it.
pub fn place_keys(entries: &[Entry], platform: Platform) -> Vec<String> {
    let mut keys = std::collections::BTreeSet::new();
    for entry in entries {
        let codes = wanted(entry, Want::Codes);
        if !codes && !wanted(entry, Want::Logins) {
            continue;
        }
        let overview = &entry.overview;
        for url in &overview.urls {
            let site = registrable_domain(url);
            if site.is_empty() {
                continue;
            }
            let label = site.split('.').next().unwrap_or_default();
            if label.chars().count() >= 4 {
                keys.insert(format!("word:{label}"));
            }
            keys.insert(format!("site:{site}"));
        }
        for link in overview.apps.iter().filter(|link| link.platform == platform) {
            let id = link.id.trim();
            if !id.is_empty() {
                keys.insert(format!("app:{}", id.to_ascii_lowercase()));
            }
        }
        let title = overview.title.trim().to_lowercase().replace(' ', "");
        if title.chars().count() >= 4 {
            keys.insert(format!("word:{title}"));
        }
        let named = squash(&overview.title);
        if codes && overview.urls.is_empty() && named.chars().count() >= 3 {
            keys.insert(format!("word:{named}"));
            keys.insert(format!("name:{named}"));
        }
    }
    keys.into_iter().collect()
}

/// The keys of [`place_keys`] a lookup for these pages and app ([`rank_pages`]) would fit an item
/// by, sorted, each once: each page's site and site name, the app's package and, with no page,
/// the words of its package.
pub fn target_place_keys(pages: &[&str], app: Option<(Platform, &str)>) -> Vec<String> {
    let mut keys = std::collections::BTreeSet::new();
    let app = app.map(|(_, id)| id.trim()).filter(|id| !id.is_empty());
    if let Some(id) = app {
        keys.insert(format!("app:{}", id.to_ascii_lowercase()));
        if pages.is_empty() {
            keys.extend(package_words(id).into_iter().map(|word| format!("word:{word}")));
        }
    }
    for page in pages.iter().map(|page| page_of(page)).filter(|page| !page.is_empty()) {
        let site = registrable_domain(&page);
        if !site.is_empty() {
            keys.insert(format!("site:{site}"));
        }
        let name = squash(&site_name(&page));
        if !name.is_empty() {
            keys.insert(format!("name:{name}"));
        }
    }
    keys.into_iter().collect()
}

/// Whether the item is one a lookup for `want` considers at all.
fn wanted(entry: &Entry, want: Want) -> bool {
    let overview = &entry.overview;
    if entry.locked || !overview.active() {
        return false;
    }
    match want {
        Want::Logins => overview.kind == ItemKind::Login,
        Want::Codes => overview.has_totp && matches!(overview.kind, ItemKind::Login | ItemKind::Authenticator),
    }
}

/// The one order of items that fit: the stronger reason, the narrower address, the person's
/// order for the site, the one used last, favourites, then by title (and id, so it never
/// changes between calls).
pub fn compare(a: (&Overview, ItemId, Fit), b: (&Overview, ItemId, Fit)) -> Ordering {
    let key = |(overview, id, fit): (&Overview, ItemId, Fit)| {
        (
            fit.reason,
            Reverse(fit.specificity),
            overview.rank_key(),
            Reverse(overview.used_at.unwrap_or(0)),
            !overview.favorite,
            fold(&overview.title),
            id,
        )
    };
    key(a).cmp(&key(b))
}

/// The items that fit the target, best first.
pub fn rank<'a>(entries: &'a [Entry], target: &Target, options: Options) -> Vec<Ranked<'a>> {
    let mut found: Vec<Ranked<'a>> = entries
        .iter()
        .filter(|entry| wanted(entry, options.want))
        .filter_map(|entry| {
            let fit = fit(&entry.overview, target).or_else(|| match options.want {
                Want::Codes => fit_by_name(&entry.overview, target),
                Want::Logins => None,
            })?;
            (options.wide || fit.reason != Reason::Nearby).then_some(Ranked { entry, fit })
        })
        .collect();
    found.sort_by(|a, b| compare((&a.entry.overview, a.entry.id, a.fit), (&b.entry.overview, b.entry.id, b.fit)));
    found
}

/// [`rank`] for several pages at once (an iOS AutoFill request names every domain the page
/// uses): each item fits by its best page, then all are sorted together, each once. With no
/// pages only the app decides.
pub fn rank_pages<'a>(entries: &'a [Entry], pages: &[&str], app: Option<(Platform, &str)>, options: Options) -> Vec<Ranked<'a>> {
    let targets: Vec<Target> = if pages.is_empty() {
        vec![Target { page: None, app }]
    } else {
        pages.iter().map(|page| Target { page: Some(page), app }).collect()
    };
    let mut found: Vec<Ranked<'a>> = entries
        .iter()
        .filter(|entry| wanted(entry, options.want))
        .filter_map(|entry| {
            let fit = targets
                .iter()
                .filter_map(|target| {
                    fit(&entry.overview, target).or_else(|| match options.want {
                        Want::Codes => fit_by_name(&entry.overview, target),
                        Want::Logins => None,
                    })
                })
                .min_by_key(|fit| (fit.reason, Reverse(fit.specificity)))?;
            (options.wide || fit.reason != Reason::Nearby).then_some(Ranked { entry, fit })
        })
        .collect();
    found.sort_by(|a, b| compare((&a.entry.overview, a.entry.id, a.fit), (&b.entry.overview, b.entry.id, b.fit)));
    found
}

/// The page an address bar's text shows, for matching: `scheme://host` when the text starts with
/// a scheme, else the bare host (`m.example.com/login` → `m.example.com`, taken as https by
/// [`page_of`]). Lowercase, without user, port, path, query or fragment. `None` for text that
/// isn't an address: blank, with a space, or a host without a dot or shorter than 4 characters
/// (headings and links on a page read as text are not mistaken for it). A scheme later in the
/// text is part of it (a sign-in page's `continue=https://…` is not the site).
pub fn page_from_address(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    let separator = text.find(['/', '?', '#']);
    let (scheme, rest) = match text.find("://") {
        Some(at) if separator.is_none_or(|separator| at < separator) => {
            let scheme = &text[..at];
            let valid = scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'));
            (valid.then(|| scheme.to_ascii_lowercase()), &text[at + 3..])
        }
        _ => (None, text),
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let host = authority.split(':').next().unwrap_or_default().to_lowercase();
    if !host.contains('.') || host.chars().count() < 4 {
        return None;
    }
    Some(match scheme {
        Some(scheme) => format!("{scheme}://{host}"),
        None => host,
    })
}

/// What the system's AutoFill store may suggest (macOS and iOS `ASCredentialIdentityStore`):
/// sites, names and public ids only, never a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemIdentity {
    /// A login's password for a site.
    Password { site: String, user: String, record: ItemId },
    /// A login's or an authenticator's one-time code for a site. `label`: `Title (user)`.
    Code { site: String, label: String, record: ItemId },
    /// A passkey. `user`: its user name, else its display name.
    Passkey { rp: String, user: String, credential_id: Vec<u8>, user_handle: Vec<u8>, record: ItemId },
}

/// Everything the system may suggest: logins (password, and code when they have one),
/// authenticators with addresses, passkeys. Never items in a locked protected section (their
/// overviews are hidden until it opens), in the trash or the archive. Only web addresses
/// (http, https or a bare host); the site is the registrable domain (`mail.google.com` →
/// `google.com`), else the host; each site once per item.
pub fn system_identities(vault: &crate::UnlockedVault) -> Vec<SystemIdentity> {
    let mut identities = Vec::new();
    for entry in vault.entries() {
        let overview = &entry.overview;
        if entry.locked || !overview.active() {
            continue;
        }
        let record = entry.id;
        let sites = || {
            let mut sites: Vec<String> = Vec::new();
            for url in &overview.urls {
                let url = url.trim();
                let scheme = url.split_once("://").map(|(scheme, _)| scheme.to_ascii_lowercase());
                if !matches!(scheme.as_deref(), None | Some("http" | "https")) {
                    continue;
                }
                let mut site = registrable_domain(url);
                if site.is_empty() {
                    site = crate::model::host_of(url);
                }
                if !site.is_empty() && !sites.contains(&site) {
                    sites.push(site);
                }
            }
            sites
        };
        let label = || match (overview.title.trim(), overview.subtitle.trim()) {
            (title, "") => title.to_owned(),
            ("", user) => user.to_owned(),
            (title, user) => format!("{title} ({user})"),
        };
        match overview.kind {
            ItemKind::Login => {
                for site in sites() {
                    if overview.has_totp {
                        identities.push(SystemIdentity::Code { site: site.clone(), label: label(), record });
                    }
                    identities.push(SystemIdentity::Password { site, user: overview.subtitle.clone(), record });
                }
            }
            ItemKind::Authenticator if overview.has_totp => {
                for site in sites() {
                    identities.push(SystemIdentity::Code { site, label: label(), record });
                }
            }
            _ => {}
        }
    }
    for found in crate::passkey::find(vault, None, &[]) {
        let passkey = found.passkey;
        let user = if passkey.user_name.trim().is_empty() { passkey.display_name.clone() } else { passkey.user_name.clone() };
        identities.push(SystemIdentity::Passkey {
            rp: passkey.rp_id.clone(),
            user,
            credential_id: passkey.credential_id.clone(),
            user_handle: passkey.user_handle.clone(),
            record: found.id,
        });
    }
    identities
}

/// The login the browser may fill by itself when `page` shows its fields: the first of the
/// [`rank`] order among the logins that belong here and allow it ([`Overview::autofill`]).
pub fn autofill_choice<'a>(entries: &'a [Entry], page: &str) -> Option<&'a Entry> {
    rank(entries, &Target::page(page), Options::default())
        .into_iter()
        .find(|ranked| ranked.fit.reason == Reason::Page && ranked.entry.overview.autofill())
        .map(|ranked| ranked.entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::AppLink;

    fn login(url: &str, mode: UrlMatch) -> Overview {
        let mut overview = Overview::new(ItemKind::Login, "x");
        overview.urls = vec![url.to_owned()];
        mode.stamp(&mut overview.extra);
        overview
    }

    fn entry(overview: Overview) -> Entry {
        Entry { id: ItemId::generate().unwrap(), revision: 0, overview, locked: false }
    }

    fn reason(overview: &Overview, target: &Target) -> Option<Reason> {
        fit(overview, target).map(|fit| fit.reason)
    }

    #[test]
    fn keeps_https_logins_off_http_pages() {
        let domain = login("https://github.com", UrlMatch::Domain);
        assert_eq!(placement(&domain, "https://github.com/login"), Some(Place::Here));
        assert_eq!(placement(&domain, "http://github.com/login"), None);
        assert_eq!(placement(&login("github.com", UrlMatch::Domain), "http://github.com"), Some(Place::Here));
        assert_eq!(placement(&login("http://github.com", UrlMatch::Domain), "https://github.com"), Some(Place::Here));
        assert_eq!(placement(&domain, "https://evil.com"), None);
        // A bare host, as Android gives it, is taken as https.
        assert_eq!(reason(&domain, &Target::page("github.com")), Some(Reason::Page));
        assert_eq!(reason(&domain, &Target::page("http://github.com")), None);
    }

    #[test]
    fn the_narrowest_login_comes_first() {
        let page = "https://mail.example.com/admin/users";
        let site = login("https://example.com", UrlMatch::Domain);
        let host = login("https://mail.example.com", UrlMatch::Host);
        let admin = login("https://mail.example.com/admin", UrlMatch::Prefix);
        let users = login("https://mail.example.com/admin/users", UrlMatch::Prefix);
        let ranks = [&site, &host, &admin, &users].map(|overview| specificity(overview, page));
        assert!(ranks.windows(2).all(|pair| pair[0] < pair[1]), "{ranks:?}");

        // The ranking puts them the other way round, whatever order the vault holds them in
        // and even when the wider one was used last.
        let mut site = site;
        site.used_at = Some(10);
        let entries = vec![entry(site), entry(users.clone()), entry(host), entry(admin)];
        let order: Vec<usize> = rank(&entries, &Target::page(page), Options::default())
            .iter()
            .map(|ranked| ranked.fit.specificity)
            .collect();
        assert_eq!(order.len(), 4);
        assert!(order.windows(2).all(|pair| pair[0] > pair[1]), "{order:?}");
        assert_eq!(autofill_choice(&entries, page).map(|entry| entry.id), Some(entries[1].id));
    }

    #[test]
    fn narrow_logins_are_nearby_elsewhere_on_the_site() {
        let host = login("https://mail.example.com", UrlMatch::Host);
        assert_eq!(placement(&host, "https://mail.example.com/inbox"), Some(Place::Here));
        assert_eq!(placement(&host, "https://shop.example.com"), Some(Place::Nearby));
        let prefix = login("https://example.com/admin", UrlMatch::Prefix);
        assert_eq!(placement(&prefix, "https://example.com/admin/x"), Some(Place::Here));
        assert_eq!(placement(&prefix, "https://example.com/blog"), Some(Place::Nearby));
        assert_eq!(placement(&prefix, "https://other.com/admin"), None);

        // Listed only when asked for, after the others.
        let entries = vec![entry(host), entry(login("https://example.com", UrlMatch::Domain))];
        let page = Target::page("https://shop.example.com");
        assert_eq!(rank(&entries, &page, Options::default()).len(), 1);
        let wide = rank(&entries, &page, Options { wide: true, ..Options::default() });
        assert_eq!(wide.iter().map(|ranked| ranked.fit.reason).collect::<Vec<_>>(), [Reason::Page, Reason::Nearby]);
    }

    #[test]
    fn shared_hosting_tenants_are_different_sites() {
        let alice = login("https://alice.github.io", UrlMatch::Domain);
        assert_eq!(reason(&alice, &Target::page("https://alice.github.io/blog")), Some(Reason::Page));
        assert_eq!(reason(&alice, &Target::page("https://docs.alice.github.io")), Some(Reason::Page));
        assert_eq!(reason(&alice, &Target::page("https://evil.github.io")), None);
        let entries = vec![entry(alice)];
        let wide = Options { wide: true, ..Options::default() };
        assert!(rank(&entries, &Target::page("https://evil.github.io"), wide).is_empty());
    }

    #[test]
    fn turning_autofill_off_keeps_a_login_listed() {
        let mut quiet = login("https://example.com", UrlMatch::Domain);
        quiet.set_autofill(false);
        let entries = vec![entry(quiet)];
        assert_eq!(rank(&entries, &Target::page("example.com"), Options::default()).len(), 1);
        assert!(autofill_choice(&entries, "https://example.com").is_none());
    }

    #[test]
    fn the_persons_order_comes_after_the_address() {
        let mut first = login("https://example.com", UrlMatch::Domain);
        first.set_site_rank(Some(0));
        let mut second = login("https://example.com", UrlMatch::Domain);
        second.set_site_rank(Some(1));
        second.used_at = Some(99);
        let mut unranked = login("https://example.com", UrlMatch::Domain);
        unranked.used_at = Some(100);
        let entries = vec![entry(unranked), entry(second), entry(first)];
        let order: Vec<ItemId> =
            rank(&entries, &Target::page("https://example.com"), Options::default()).iter().map(|ranked| ranked.entry.id).collect();
        assert_eq!(order, [entries[2].id, entries[1].id, entries[0].id]);
        assert_eq!(autofill_choice(&entries, "https://example.com").map(|entry| entry.id), Some(entries[2].id));
    }

    #[test]
    fn matches_apps_by_link_and_by_name() {
        let android = |id: &str| AppLink { platform: Platform::Android, id: id.into(), title: String::new(), name: String::new() };
        let app = |id: &'static str| Target { page: None, app: Some((Platform::Android, id)) };
        let mut instagram = login("https://www.instagram.com/accounts/login", UrlMatch::Domain);
        instagram.title = "Instagram".into();
        assert_eq!(reason(&instagram, &app("com.instagram.android")), Some(Reason::AppName));
        assert_eq!(reason(&instagram, &app("com.whatsapp")), None);
        // In a browser, the page decides.
        let chrome = Target { page: Some("m.instagram.com"), app: Some((Platform::Android, "com.android.chrome")) };
        assert_eq!(reason(&instagram, &chrome), Some(Reason::Page));

        let mut bank = Overview::new(ItemKind::Login, "Banka");
        bank.apps.push(android("com.example.bank"));
        assert_eq!(reason(&bank, &app("com.example.bank")), Some(Reason::App));
        assert_eq!(reason(&bank, &app("com.example.other")), None);
        // Another platform's link does not count.
        assert_eq!(reason(&bank, &Target { page: None, app: Some((Platform::Ios, "com.example.bank")) }), None);

        let discord = Overview::new(ItemKind::Login, "Discord");
        assert_eq!(reason(&discord, &app("com.discord")), Some(Reason::Title));
        assert_eq!(reason(&discord, &app("com.discordia.game")), None);
    }

    #[test]
    fn codes_take_authenticators_by_name() {
        let mut github = Overview::new(ItemKind::Authenticator, "GitHub");
        github.has_totp = true;
        let mut elsewhere = Overview::new(ItemKind::Authenticator, "GitHub");
        elsewhere.has_totp = true;
        elsewhere.urls.push("https://gitlab.com".into());
        let entries = vec![entry(github), entry(elsewhere)];
        let codes = Options { want: Want::Codes, ..Options::default() };
        let found = rank(&entries, &Target::page("github.com"), codes);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].fit.reason, Reason::Named);
        assert!(rank(&entries, &Target::page("github.com"), Options::default()).is_empty());
    }

    #[test]
    fn archived_trashed_and_locked_items_are_never_offered() {
        let mut archived = login("https://example.com", UrlMatch::Domain);
        archived.set_archived(true);
        let mut trashed = login("https://example.com", UrlMatch::Domain);
        trashed.trashed = true;
        let mut locked = entry(login("https://example.com", UrlMatch::Domain));
        locked.locked = true;
        let entries = vec![entry(archived), entry(trashed), locked];
        assert!(rank(&entries, &Target::page("https://example.com"), Options { wide: true, ..Options::default() }).is_empty());
    }

    #[test]
    fn address_bar_text_becomes_a_page() {
        assert_eq!(page_from_address("m.example.com/login").as_deref(), Some("m.example.com"));
        assert_eq!(page_from_address(" HTTPS://User@Mail.Example.com:8443/x?y#z ").as_deref(), Some("https://mail.example.com"));
        assert_eq!(page_from_address("http://example.com").as_deref(), Some("http://example.com"));
        // A scheme after the path is part of the address, not its start.
        assert_eq!(page_from_address("accounts.google.com/signin?continue=https://evil.com").as_deref(), Some("accounts.google.com"));
        for text in ["", "   ", "Sign in", "localhost", "a.b", "hello world.com"] {
            assert_eq!(page_from_address(text), None, "{text}");
        }
    }

    #[test]
    fn several_pages_rank_together_once() {
        let apple = login("https://apple.com", UrlMatch::Domain);
        let icloud = login("https://www.icloud.com", UrlMatch::Host);
        let both = {
            let mut both = login("https://apple.com", UrlMatch::Domain);
            both.urls.push("https://icloud.com".into());
            both.used_at = Some(5);
            both
        };
        let other = login("https://other.com", UrlMatch::Domain);
        let entries = vec![entry(apple), entry(icloud), entry(both), entry(other)];
        let found = rank_pages(&entries, &["apple.com", "www.icloud.com"], None, Options::default());
        let ids: Vec<ItemId> = found.iter().map(|ranked| ranked.entry.id).collect();
        assert_eq!(ids.len(), 3, "each once, other.com left out");
        // The host-limited one fits its page more narrowly, so it comes first.
        assert_eq!(ids[0], entries[1].id);
        assert_eq!(rank_pages(&entries, &[], None, Options::default()).len(), 0);
    }

    #[test]
    fn place_keys_name_sites_apps_and_words() {
        let android = |id: &str| AppLink { platform: Platform::Android, id: id.into(), title: String::new(), name: String::new() };
        let mut github = login("https://Gist.GitHub.com/login", UrlMatch::Prefix);
        github.title = "Git Hub".into();
        github.apps = vec![android(" Com.GitHub.Android "), AppLink { platform: Platform::Ios, ..android("com.github.ios") }];
        let mut code = Overview::new(ItemKind::Authenticator, "Kick Tv");
        code.has_totp = true;
        let mut no_code = Overview::new(ItemKind::Authenticator, "Plain");
        no_code.urls = vec!["https://plain.com".into()];
        let note = {
            let mut note = Overview::new(ItemKind::Note, "Notes");
            note.urls = vec!["https://notes.com".into()];
            note
        };
        let mut trashed = login("https://trash.com", UrlMatch::Domain);
        trashed.trashed = true;
        let entries = vec![entry(github), entry(code), entry(no_code), entry(note), entry(trashed)];
        assert_eq!(
            place_keys(&entries, Platform::Android),
            [
                "app:com.github.android",
                "name:kicktv",
                "site:github.com",
                "word:github",
                "word:kicktv",
            ]
        );
        assert_eq!(target_place_keys(&["Mail.GitHub.com", " "], None), ["name:github", "site:github.com"]);
        assert_eq!(
            target_place_keys(&[], Some((Platform::Android, " com.Instagram.android "))),
            ["app:com.instagram.android", "word:instagram"]
        );
        // With a page the package is only matched by its links.
        assert_eq!(target_place_keys(&["x.com"], Some((Platform::Android, "com.foo"))), ["app:com.foo", "name:x", "site:x.com"]);
        assert!(target_place_keys(&[], Some((Platform::Android, "  "))).is_empty());
    }

    /// Whatever a phone's lookup finds, the keys share one: every item of a varied set against
    /// every target, for logins and for codes.
    #[test]
    fn place_keys_cover_every_match() {
        let android = |id: &str| AppLink { platform: Platform::Android, id: id.into(), title: String::new(), name: String::new() };
        let urls = [
            "https://github.com",
            "https://mail.example.com",
            "https://example.com/admin",
            "http://shop.example.co.uk/login",
            "alice.github.io",
            "https://www.instagram.com/accounts/login",
            "https://192.168.1.10:8443/x",
            "ftp://files.example.com",
            "androidapp://com.example.bank",
            "localhost",
            "https://WWW.Kick.com.",
        ];
        let titles = ["GitHub", "Instagram", "Kick", "Discord App", "ab", "Banka", "Mail Example", " "];
        let mut overviews = Vec::new();
        for kind in [ItemKind::Login, ItemKind::Authenticator] {
            for totp in [false, true] {
                for title in titles {
                    for mode in UrlMatch::ALL {
                        for url in urls.iter().map(|url| Some(*url)).chain([None]) {
                            let mut overview = Overview::new(kind, title);
                            overview.has_totp = totp;
                            overview.urls = url.map(str::to_owned).into_iter().collect();
                            mode.stamp(&mut overview.extra);
                            overviews.push(overview);
                        }
                    }
                }
            }
        }
        for package in ["com.example.bank", "COM.Discord", "org.kick.mobile"] {
            let mut linked = Overview::new(ItemKind::Login, "x");
            linked.apps = vec![android(package)];
            overviews.push(linked);
        }
        let pages: Vec<Vec<&str>> = vec![
            vec![],
            vec!["github.com"],
            vec!["https://gist.github.com/x"],
            vec!["http://github.com"],
            vec!["mail.example.com"],
            vec!["https://example.com/admin/users"],
            vec!["https://example.com/blog"],
            vec!["http://shop.example.co.uk"],
            vec!["https://docs.alice.github.io", "https://ads.net"],
            vec!["https://evil.github.io"],
            vec!["instagram.com"],
            vec!["192.168.1.10"],
            vec!["files.example.com"],
            vec!["com.example.bank"],
            vec!["localhost"],
            vec!["kick.com."],
            vec!["discord.com"],
            vec!["banka.com.tr"],
        ];
        let apps = [
            None,
            Some("com.example.bank"),
            Some("com.discord"),
            Some("com.instagram.android"),
            Some("com.github.android"),
            Some("org.kick.mobile"),
            Some("tr.com.banka"),
            Some("com.mail.example"),
        ];
        let mut checked = 0;
        for overview in overviews {
            let entries = [entry(overview)];
            let keys = place_keys(&entries, Platform::Android);
            for pages in &pages {
                for app in apps {
                    let app = app.map(|id| (Platform::Android, id));
                    let target = target_place_keys(pages, app);
                    for want in [Want::Logins, Want::Codes] {
                        if rank_pages(&entries, pages, app, Options { want, wide: false }).is_empty() {
                            continue;
                        }
                        checked += 1;
                        assert!(
                            target.iter().any(|key| keys.contains(key)),
                            "{:?} found on {pages:?} {app:?} ({want:?}) but keys {keys:?} miss {target:?}",
                            entries[0].overview.urls
                        );
                    }
                }
            }
        }
        assert!(checked > 1000, "{checked}");
    }

    #[test]
    fn system_identities_skip_locked_trashed_and_odd_addresses() {
        use crate::model::Details;
        use crate::passkey::{NewPasskey, register};
        use crate::vault::{SectionPassword, Vault};
        use keycove_crypto::{KdfParams, SecretBytes};
        let dir = tempfile::tempdir().unwrap();
        let (mut vault, secret_key) =
            Vault::create_with(&dir.path().join("v"), &SecretBytes::from_slice(b"pw"), KdfParams::MINIMUM).unwrap();
        let mut github = Overview::new(ItemKind::Login, "GitHub");
        github.subtitle = "ada".into();
        github.has_totp = true;
        github.urls = vec!["https://github.com/login".into(), "github.com".into(), "ssh://git@github.com".into(), "https://gist.github.com".into()];
        let github = vault.add(github, &Details::default()).unwrap();
        let mut mail = Overview::new(ItemKind::Login, "Mail");
        mail.urls = vec!["https://mail.google.com".into(), "androidapp://com.google".into()];
        let mail = vault.add(mail, &Details::default()).unwrap();
        let mut trashed = Overview::new(ItemKind::Login, "Old");
        trashed.urls = vec!["https://old.com".into()];
        trashed.trashed = true;
        vault.add(trashed, &Details::default()).unwrap();
        let mut authenticator = Overview::new(ItemKind::Authenticator, "Kick");
        authenticator.has_totp = true;
        authenticator.urls = vec!["https://kick.com".into()];
        let kick = vault.add(authenticator, &Details::default()).unwrap();
        let new = NewPasskey {
            rp_id: "example.com",
            user_name: " ",
            display_name: "Ada L.",
            user_handle: b"h",
            client_data_hash: &[0; 32],
            algorithms: &[],
            excluded: &[],
        };
        let passkey = register(&mut vault, &new).unwrap();

        let identities = system_identities(&vault);
        let expected = [
            SystemIdentity::Code { site: "github.com".into(), label: "GitHub (ada)".into(), record: github },
            SystemIdentity::Password { site: "github.com".into(), user: "ada".into(), record: github },
            SystemIdentity::Password { site: "google.com".into(), user: String::new(), record: mail },
            SystemIdentity::Code { site: "kick.com".into(), label: "Kick".into(), record: kick },
        ];
        assert_eq!(&identities[..4], &expected);
        let SystemIdentity::Passkey { rp, user, record, .. } = &identities[4] else { panic!("{identities:?}") };
        assert_eq!((rp.as_str(), user.as_str(), *record), ("example.com", "Ada L.", passkey.id));
        assert_eq!(identities.len(), 5);

        // Passkeys go into the protected section; while it is locked the system hears nothing of them.
        vault.create_section(&SectionPassword::fast(&SecretBytes::from_slice(b"second"), &secret_key).unwrap()).unwrap();
        assert_eq!(system_identities(&vault).len(), 5);
        vault.lock_section().unwrap();
        assert_eq!(system_identities(&vault).len(), 4);
    }
}
