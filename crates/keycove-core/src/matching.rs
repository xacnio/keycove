// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Ranks the logins that fit a page or app. Shared by the extension and both phones' autofill.
//! An https login is never offered on an http page.

use crate::ItemId;
use crate::apps::Platform;
use crate::listing::fold;
use crate::model::{ItemKind, Overview, UrlMatch, host_of, page_address, registrable_domain, same_site, site_name};
use crate::vault::Entry;
use std::cmp::{Ordering, Reverse};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Target<'a> {
    /// A bare host (all Android may give) is taken as https; pass the full address when known.
    pub page: Option<&'a str>,
    /// Package name, bundle id or executable. In a browser, the page decides instead.
    pub app: Option<(Platform, &'a str)>,
}

impl<'a> Target<'a> {
    pub fn page(page: &'a str) -> Self {
        Self { page: Some(page), app: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Within the login's address setting: offered and filled.
    Here,
    /// Elsewhere on the same site: shown only when asked for.
    Nearby,
}

/// Strongest first; the ranking sorts by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Reason {
    /// The login names this app.
    App,
    /// The page is within the login's address setting.
    Page,
    /// The package names the login's site: `instagram` in `com.instagram.android`.
    AppName,
    /// Addressless item titled as the page's site or a package word. Only with [`Want::Codes`].
    Named,
    /// The login's title is a word of the app's package.
    Title,
    /// Elsewhere on the page's site ([`Place::Nearby`]). Only with [`Options::wide`].
    Nearby,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fit {
    pub reason: Reason,
    /// With [`Reason::Page`], see [`specificity`]; 0 otherwise.
    pub specificity: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Want {
    #[default]
    Logins,
    /// Also authenticators; addressless ones may fit by title ([`Reason::Named`]).
    Codes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    pub want: Want,
    /// Also logins elsewhere on the site ([`Reason::Nearby`]), ranked last.
    pub wide: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Ranked<'a> {
    pub entry: &'a Entry,
    pub fit: Fit,
}

/// A bare host becomes `https://host`; empty when there is none.
pub fn page_of(text: &str) -> String {
    let text = text.trim();
    if text.is_empty() || text.contains("://") {
        text.to_owned()
    } else {
        format!("https://{}", text.trim_end_matches('.'))
    }
}

/// False for an https login on an http page, where the network could read or change the fill. An
/// address saved without a scheme counts as https, except on the local network.
pub fn scheme_ok(saved: &str, page: &str) -> bool {
    let secure = |url: &str| {
        let url = url.trim_start();
        url.get(..8).is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://")) || (!url.contains("://") && !local_host(&host_of(url)))
    };
    let plain = |url: &str| url.trim_start().get(..7).is_some_and(|scheme| scheme.eq_ignore_ascii_case("http://"));
    !(secure(saved) && plain(page))
}

/// Routers and development servers, which rarely have https: an IP address, a name without a dot,
/// or one under a local suffix.
fn local_host(host: &str) -> bool {
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    bare.parse::<std::net::IpAddr>().is_ok()
        || !host.contains('.')
        || [".local", ".localhost", ".lan", ".internal", ".home.arpa"].iter().any(|suffix| host.ends_with(suffix))
}

/// False when the login names a port and the page is on another: `localhost:3000` and
/// `localhost:8080` are different apps.
pub fn port_ok(saved: &str, page: &str) -> bool {
    match crate::model::explicit_port(saved) {
        Some(port) => crate::model::effective_port(page) == Some(port),
        None => true,
    }
}

/// `None` when the login belongs to another site, another port, or only to this http page's https
/// version.
pub fn placement(overview: &Overview, page: &str) -> Option<Place> {
    let mode = UrlMatch::of(overview);
    let urls = || overview.urls.iter().filter(|saved| scheme_ok(saved, page) && port_ok(saved, page));
    if urls().any(|saved| mode.matches(saved, page)) {
        Some(Place::Here)
    } else if urls().any(|saved| same_site(saved, page)) {
        Some(Place::Nearby)
    } else {
        None
    }
}

/// Site-wide 1, host 2, address 3+ (longer is closer).
pub fn specificity(overview: &Overview, page: &str) -> usize {
    let mode = UrlMatch::of(overview);
    match mode {
        UrlMatch::Domain => 1,
        UrlMatch::Host => 2,
        UrlMatch::Prefix => {
            3 + overview
                .urls
                .iter()
                .filter(|saved| scheme_ok(saved, page) && port_ok(saved, page) && mode.matches(saved, page))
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

/// `com.instagram.android` → `instagram`.
fn package_words(package: &str) -> Vec<String> {
    package
        .to_lowercase()
        .split(['.', '_'])
        .filter(|word| !word.is_empty() && !NOISE.contains(word))
        .map(str::to_owned)
        .collect()
}

pub fn fit(overview: &Overview, target: &Target) -> Option<Fit> {
    let app = target.app.map(|(platform, id)| (platform, id.trim())).filter(|(_, id)| !id.is_empty());
    if let Some((platform, id)) = app {
        let linked = overview
            .apps
            .iter()
            .any(|link| link.is_for(platform, id));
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

/// Addressless item titled as the page's site (`GitHub` on `github.com`) or a package word.
/// Items with addresses never fit by name.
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
        // Tied to an app already: only that one, by its link.
        None => target.app.is_some_and(|(platform, id)| {
            !overview.apps.iter().any(|link| link.platform == platform && !link.id.trim().is_empty()) && package_words(id).contains(&title)
        }),
    };
    named.then_some(Fit { reason: Reason::Named, specificity: 0 })
}

/// Lowercase without whitespace.
fn squash(text: &str) -> String {
    text.trim().to_lowercase().chars().filter(|c| !c.is_whitespace()).collect()
}

/// Every key an item a phone lookup may offer could fit by, sorted, deduplicated. Compared with
/// [`target_place_keys`] while locked (items hashed): broader than the matcher, never narrower.
/// Keys: `site:<registrable domain>`, `app:<package>` (lowercase), `word:<w>` (site's first label,
/// squashed title, code item's title), `name:<title>` (addressless code items).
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

/// Why a fit is only a guess. The user must see the real page or app and agree before the first
/// fill; the item is then linked to it, so it no longer fits by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doubt {
    /// Only the app's package name points at the login, and anyone may choose one.
    AppName,
    /// An item without an address, titled as the page's site: `github.xyz` is named `GitHub` too.
    SiteName,
    /// An https login on a page given without a scheme: it may be http.
    Scheme,
}

/// The [`Doubt`] about filling `overview` here; `None` when certain, or when it doesn't fit at all.
/// The certain page or app wins over a doubtful one.
pub fn doubt(overview: &Overview, pages: &[&str], app: Option<(Platform, &str)>, want: Want) -> Option<Doubt> {
    let one = |target: &Target| -> Option<Option<Doubt>> {
        let fit = fit(overview, target).or_else(|| (want == Want::Codes).then(|| fit_by_name(overview, target)).flatten())?;
        Some(match (fit.reason, target.page) {
            (Reason::AppName | Reason::Title, _) | (Reason::Named, None) => Some(Doubt::AppName),
            (Reason::Named, Some(_)) => Some(Doubt::SiteName),
            (Reason::Page | Reason::Nearby, Some(page)) if !page.contains("://") => {
                let plain = format!("http://{}", page.trim());
                placement(overview, &plain).is_none().then_some(Doubt::Scheme)
            }
            _ => None,
        })
    };
    let doubts: Vec<Option<Doubt>> = if pages.is_empty() {
        one(&Target { page: None, app }).into_iter().collect()
    } else {
        pages.iter().filter_map(|page| one(&Target { page: Some(page), app })).collect()
    };
    if doubts.contains(&None) { None } else { doubts.into_iter().flatten().next() }
}

/// The [`place_keys`] a [`rank_pages`] lookup could match: each page's site and site name,
/// the app's package and, with no page, its package words.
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

/// Reason, specificity, user's site order, last used, favourite, title, then id for stability.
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

/// [`rank`] over several pages (iOS names every domain the page uses), best page per item.
/// With no pages only the app decides.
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

/// Address bar text as `scheme://host` or a bare host, lowercased, with a port that isn't the
/// scheme's own. `None` for blank text, a space,
/// or a host without a dot or under 4 chars (page text misread as the bar). A later scheme, as in
/// `continue=https://…`, is not the site.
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
    let (host, port) = authority.split_once(':').unwrap_or((authority, ""));
    let mut host = host.to_lowercase();
    if !host.contains('.') || host.chars().count() < 4 {
        return None;
    }
    let usual = match scheme.as_deref() {
        Some("http") => 80,
        _ => 443,
    };
    if let Some(port) = port.parse::<u16>().ok().filter(|port| *port != usual) {
        host.push_str(&format!(":{port}"));
    }
    Some(match scheme {
        Some(scheme) => format!("{scheme}://{host}"),
        None => host,
    })
}

/// What the system AutoFill store (`ASCredentialIdentityStore`) may suggest. Never a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemIdentity {
    Password { site: String, user: String, record: ItemId },
    /// `label`: `Title (user)`.
    Code { site: String, label: String, record: ItemId },
    /// `user`: user name, else display name.
    Passkey { rp: String, user: String, credential_id: Vec<u8>, user_handle: Vec<u8>, record: ItemId },
}

/// Never items in the trash, the archive or the protected section, open or not: the system keeps its
/// list after the vault locks. Web addresses only; the site is the
/// registrable domain (`mail.google.com` → `google.com`), else the host, once per item. The system
/// matches a site and everything under it, so a login limited to its host gives the host, and one
/// limited to a path or a port is left to the list inside the app.
pub fn system_identities(vault: &crate::UnlockedVault) -> Vec<SystemIdentity> {
    let mut identities = Vec::new();
    for entry in vault.entries() {
        let overview = &entry.overview;
        if entry.locked || !overview.active() || vault.section_holds(overview.kind) {
            continue;
        }
        let record = entry.id;
        let mode = UrlMatch::of(overview);
        let sites = || {
            let mut sites: Vec<String> = Vec::new();
            if mode == UrlMatch::Prefix {
                return sites;
            }
            for url in &overview.urls {
                let url = url.trim();
                let scheme = url.split_once("://").map(|(scheme, _)| scheme.to_ascii_lowercase());
                if !matches!(scheme.as_deref(), None | Some("http" | "https")) {
                    continue;
                }
                if crate::model::explicit_port(url).is_some() {
                    continue;
                }
                let mut site = if mode == UrlMatch::Host { String::new() } else { registrable_domain(url) };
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
    let passkeys = if vault.section_holds(ItemKind::Passkey) { Vec::new() } else { crate::passkey::find(vault, None, &[]) };
    for found in passkeys {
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

/// What the browser may fill on load, with no click: the first ranked login here that allows
/// autofill and was saved on this very host. One saved on `example.com` still fills on
/// `forum.example.com` from the menu, never by itself, so a script on another subdomain (injected,
/// or on a host someone took over) can't collect it unseen.
pub fn autofill_choice<'a>(entries: &'a [Entry], page: &str) -> Option<&'a Entry> {
    let host = host_of(page);
    rank(entries, &Target::page(page), Options::default())
        .into_iter()
        .find(|ranked| {
            ranked.fit.reason == Reason::Page
                && ranked.entry.overview.autofill()
                && !host.is_empty()
                && ranked.entry.overview.urls.iter().any(|saved| scheme_ok(saved, page) && port_ok(saved, page) && host_of(saved) == host)
        })
        .map(|ranked| ranked.entry)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_login_without_a_scheme_is_https_except_on_the_local_network() {
        assert!(!scheme_ok("example.com", "http://example.com"));
        assert!(scheme_ok("example.com", "https://example.com"));
        assert!(scheme_ok("http://example.com", "http://example.com"));
        for local in ["192.168.1.1", "localhost:3000", "router", "nas.local"] {
            assert!(scheme_ok(local, &format!("http://{local}")), "{local}");
        }
        assert!(!scheme_ok("https://192.168.1.1", "http://192.168.1.1"));
    }

    #[test]
    fn doubts_guesses_by_name_and_pages_without_a_scheme() {
        let mut login = Overview::new(ItemKind::Login, "Instagram");
        login.urls = vec!["https://instagram.com".into()];
        let app = |id: &'static str| Some((Platform::Android, id));
        assert_eq!(doubt(&login, &[], app("com.evil.instagram"), Want::Logins), Some(Doubt::AppName));
        assert_eq!(doubt(&login, &["https://instagram.com"], None, Want::Logins), None);
        assert_eq!(doubt(&login, &["instagram.com"], None, Want::Logins), Some(Doubt::Scheme));
        // One certain page is enough; one that doesn't fit says nothing.
        assert_eq!(doubt(&login, &["instagram.com", "https://instagram.com"], None, Want::Logins), None);
        assert_eq!(doubt(&login, &["https://other.com"], None, Want::Logins), None);
        login.apps.push(crate::apps::AppLink {
            platform: Platform::Android,
            id: "com.evil.instagram".into(),
            name: String::new(),
            title: String::new(),
            ..Default::default()
        });
        assert_eq!(doubt(&login, &[], app("com.evil.instagram"), Want::Logins), None);
        login.urls = vec!["http://instagram.com".into()];
        assert_eq!(doubt(&login, &["instagram.com"], None, Want::Logins), None);

        let mut code = Overview::new(ItemKind::Authenticator, "GitHub");
        code.has_totp = true;
        assert_eq!(doubt(&code, &["https://github.xyz"], None, Want::Codes), Some(Doubt::SiteName));
        assert_eq!(doubt(&code, &[], app("com.github.android"), Want::Codes), Some(Doubt::AppName));
        assert_eq!(doubt(&code, &["https://gitlab.com"], None, Want::Codes), None);
        code.urls = vec!["https://github.com".into()];
        assert_eq!(doubt(&code, &["https://github.com"], None, Want::Codes), None);
    }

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
        assert_eq!(placement(&login("github.com", UrlMatch::Domain), "http://github.com"), None);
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

        // Ranked the other way round, regardless of vault order or last use.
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
    fn a_saved_port_must_match() {
        let router = login("http://192.168.1.1:8080", UrlMatch::Domain);
        assert_eq!(reason(&router, &Target::page("http://192.168.1.1:8080/status")), Some(Reason::Page));
        assert_eq!(reason(&router, &Target::page("http://192.168.1.1")), None);
        assert_eq!(reason(&router, &Target::page("http://192.168.1.1:9090")), None);
        let dev = login("http://localhost:3000", UrlMatch::Host);
        assert_eq!(reason(&dev, &Target::page("http://localhost:8080")), None);
        // No port saved: any port of the site, as before.
        let bare = login("https://example.com", UrlMatch::Domain);
        assert_eq!(reason(&bare, &Target::page("https://example.com:8443")), Some(Reason::Page));
        let tls = login("https://example.com:443", UrlMatch::Domain);
        assert_eq!(reason(&tls, &Target::page("https://example.com")), Some(Reason::Page));
    }

    #[test]
    fn fills_by_itself_only_on_the_saved_host() {
        let entries = vec![entry(login("https://example.com/login", UrlMatch::Domain))];
        assert!(autofill_choice(&entries, "https://www.example.com/login").is_some());
        // Listed on the subdomain, but filled there only from the menu.
        assert_eq!(rank(&entries, &Target::page("https://forum.example.com"), Options::default()).len(), 1);
        assert!(autofill_choice(&entries, "https://forum.example.com/login").is_none());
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
        let android = |id: &str| AppLink { platform: Platform::Android, id: id.into(), title: String::new(), name: String::new(), ..AppLink::default() };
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
        assert_eq!(page_from_address(" HTTPS://User@Mail.Example.com:8443/x?y#z ").as_deref(), Some("https://mail.example.com:8443"));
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
        let android = |id: &str| AppLink { platform: Platform::Android, id: id.into(), title: String::new(), name: String::new(), ..AppLink::default() };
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

    /// Whatever a phone lookup finds shares a key with its target, for logins and codes.
    #[test]
    fn place_keys_cover_every_match() {
        let android = |id: &str| AppLink { platform: Platform::Android, id: id.into(), title: String::new(), name: String::new(), ..AppLink::default() };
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

        // The section's passkeys are hidden from the system, also while it is open.
        vault.create_section(&SectionPassword::fast(&SecretBytes::from_slice(b"second"), &secret_key).unwrap()).unwrap();
        assert_eq!(system_identities(&vault).len(), 4);
        vault.lock_section().unwrap();
        assert_eq!(system_identities(&vault).len(), 4);
    }
}
