//! Which logins a site icon goes to. A login's icon belongs to the host of its first address,
//! and every login on that host shares it: one arriving (from the browser or the site) is given
//! to all of them that have none, and a login saved without one borrows a neighbour's.
//!
//! A login used only in an app (saved from a phone app, so it has an app link and no address)
//! takes the app's icon instead: the phone hands it over, or the App Store gives it for an iOS
//! app. It belongs to the login's first app link, and every iconless login on that app shares it.
//!
//! Decoding and shrinking the image is `keycove_drive::site_icon`; asking the site is
//! `keycove_drive::favicon`. This only picks the logins.

use crate::apps::Platform;
use crate::model::{ItemKind, Overview, host_of};
use crate::vault::{Entry, UnlockedVault};
use crate::ItemId;
use std::collections::HashMap;

/// The host a login's icon belongs to: that of its first address.
pub fn icon_host(overview: &Overview) -> Option<String> {
    let host = host_of(overview.urls.first()?);
    (!host.is_empty()).then_some(host)
}

/// The logins that take `icon` when login `id` gets it: every login on the same host that has
/// none (`replace` adds `id` itself even when it has one: the site may have a new icon).
pub fn share_targets(entries: &[Entry], id: ItemId, icon: &str, replace: bool) -> Vec<ItemId> {
    let Some(host) = entries.iter().find(|entry| entry.id == id).and_then(|entry| icon_host(&entry.overview)) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter(|entry| {
            let overview = &entry.overview;
            let current = overview.icon();
            let wanted = current.is_none() || (replace && entry.id == id);
            wanted
                && current != Some(icon)
                && overview.kind == ItemKind::Login
                && !overview.trashed
                && icon_host(overview).as_deref() == Some(host.as_str())
        })
        .map(|entry| entry.id)
        .collect()
}

/// Gives login `id` an icon that is already checked, and with it every other login on its host
/// that has none (see [`share_targets`]). Returns how many logins took it.
pub fn give(vault: &mut UnlockedVault, id: ItemId, icon: &str, replace: bool) -> usize {
    let targets = share_targets(vault.entries(), id, icon, replace);
    targets
        .into_iter()
        .filter(|target| vault.edit_overview_quietly(*target, |overview| overview.set_icon(Some(icon))).is_ok())
        .count()
}

/// The icon login `id` can borrow from another login on its host: None when it is no login,
/// already has an icon, or no neighbour has one.
pub fn borrowable(entries: &[Entry], id: ItemId) -> Option<String> {
    let entry = entries.iter().find(|entry| entry.id == id)?;
    if entry.overview.kind != ItemKind::Login || entry.overview.icon().is_some() {
        return None;
    }
    let host = icon_host(&entry.overview)?;
    entries.iter().find_map(|other| {
        (other.overview.kind == ItemKind::Login && icon_host(&other.overview).as_deref() == Some(host.as_str()))
            .then(|| other.overview.icon().map(str::to_owned))
            .flatten()
    })
}

/// A login saved without an icon takes the one another login on its host already has (and so
/// do its other iconless neighbours). Returns how many logins took it.
pub fn borrow(vault: &mut UnlockedVault, id: ItemId) -> usize {
    match borrowable(vault.entries(), id) {
        Some(icon) => give(vault, id, &icon, false),
        None => 0,
    }
}

/// [`borrow`] for every login without an icon. Returns how many logins took one.
pub fn borrow_all(vault: &mut UnlockedVault) -> usize {
    let mut icons: HashMap<String, (ItemId, String)> = HashMap::new();
    let mut wanting: Vec<String> = Vec::new();
    for entry in vault.entries() {
        let overview = &entry.overview;
        if overview.kind != ItemKind::Login {
            continue;
        }
        let Some(host) = icon_host(overview) else { continue };
        match overview.icon() {
            Some(icon) => {
                icons.entry(host).or_insert_with(|| (entry.id, icon.to_owned()));
            }
            None if !overview.trashed => wanting.push(host),
            None => {}
        }
    }
    wanting.sort();
    wanting.dedup();
    wanting
        .into_iter()
        .filter_map(|host| icons.remove(&host))
        .map(|(id, icon)| give(vault, id, &icon, false))
        .sum()
}

/// The sites to ask for an icon, one per host: `(host, address)` for each host whose live
/// logins have none, skipping hosts `skip` names. Addresses saved without a scheme are asked
/// over https; plain http ones not at all.
pub fn sites_to_ask(entries: &[Entry], skip: impl Fn(&str) -> bool) -> Vec<(String, String)> {
    let mut sites: Vec<(String, String)> = Vec::new();
    for entry in entries {
        let overview = &entry.overview;
        if overview.kind != ItemKind::Login || overview.trashed || overview.icon().is_some() {
            continue;
        }
        let Some(saved) = overview.urls.first() else { continue };
        let url = if saved.contains("://") { saved.clone() } else { format!("https://{saved}") };
        let Some(host) = icon_host(overview) else { continue };
        if !url.starts_with("https://") || skip(&host) || sites.iter().any(|(known, _)| *known == host) {
            continue;
        }
        sites.push((host, url));
    }
    sites
}

/// The first login on `host`, to hand an icon the site gave to [`give`].
pub fn first_on_host(entries: &[Entry], host: &str) -> Option<ItemId> {
    entries
        .iter()
        .find(|entry| entry.overview.kind == ItemKind::Login && icon_host(&entry.overview).as_deref() == Some(host))
        .map(|entry| entry.id)
}

/// The apps a login's icon may come from: every app link that has an id, in order (a login
/// whose first link is a Windows app without an icon can take its Android app's).
pub fn icon_apps(overview: &Overview) -> impl Iterator<Item = (Platform, &str)> {
    overview.apps.iter().map(|link| (link.platform, link.id.trim())).filter(|(_, id)| !id.is_empty())
}

/// A live login without an icon whose icon would come from its app: no address with a host.
fn wants_app_icon(overview: &Overview) -> bool {
    overview.kind == ItemKind::Login && !overview.trashed && overview.icon().is_none() && icon_host(overview).is_none()
}

/// The logins that take an icon of app `app_id` on `platform`: live logins without an icon (and
/// without a site, whose icon is the site's) linked to that app ([`icon_apps`]). Ids compare ignoring case.
pub fn app_share_targets(entries: &[Entry], platform: Platform, app_id: &str) -> Vec<ItemId> {
    let app_id = app_id.trim();
    if app_id.is_empty() {
        return Vec::new();
    }
    entries
        .iter()
        .filter(|entry| {
            wants_app_icon(&entry.overview)
                && icon_apps(&entry.overview).any(|(on, id)| on == platform && id.eq_ignore_ascii_case(app_id))
        })
        .map(|entry| entry.id)
        .collect()
}

/// Gives the icon of app `app_id` on `platform`, already checked, to every login of
/// [`app_share_targets`]. Returns how many logins took it.
pub fn give_app(vault: &mut UnlockedVault, platform: Platform, app_id: &str, icon: &str) -> usize {
    let targets = app_share_targets(vault.entries(), platform, app_id);
    targets
        .into_iter()
        .filter(|target| vault.edit_overview_quietly(*target, |overview| overview.set_icon(Some(icon))).is_ok())
        .count()
}

/// The apps whose logins still wait for an icon, each once, in vault order: every app linked
/// ([`icon_apps`]) to a live login without an icon or a site.
pub fn apps_missing_icons(entries: &[Entry]) -> Vec<(Platform, String)> {
    let mut apps: Vec<(Platform, String)> = Vec::new();
    for entry in entries {
        if !wants_app_icon(&entry.overview) {
            continue;
        }
        for (platform, id) in icon_apps(&entry.overview) {
            if !apps.iter().any(|(on, known)| *on == platform && known.eq_ignore_ascii_case(id)) {
                apps.push((platform, id.to_owned()));
            }
        }
    }
    apps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::AppLink;

    fn app_login(url: &str, apps: &[(Platform, &str)], icon: Option<&str>, trashed: bool) -> Entry {
        let mut entry = login(url, icon, trashed);
        entry.overview.apps = apps
            .iter()
            .map(|(platform, id)| AppLink { platform: *platform, id: (*id).to_owned(), title: String::new(), name: String::new() })
            .collect();
        entry
    }

    #[test]
    fn app_icons_go_to_the_iconless_logins_of_the_app() {
        let entries = vec![
            app_login("", &[(Platform::Android, "com.bank")], None, false),
            app_login("", &[(Platform::Android, "COM.BANK"), (Platform::Ios, "com.bank.ios")], None, false),
            app_login("", &[(Platform::Android, "com.bank")], Some("old"), false),
            app_login("", &[(Platform::Android, "com.bank")], None, true),
            // A site gives this one its icon.
            app_login("https://bank.com", &[(Platform::Android, "com.bank")], None, false),
            // Its first link is another app: the Android one still gives it an icon.
            app_login("", &[(Platform::Ios, "com.bank.ios"), (Platform::Android, "com.bank")], None, false),
            app_login("", &[(Platform::Ios, "com.bank")], None, false),
            app_login("", &[(Platform::Android, "")], None, false),
        ];
        assert_eq!(app_share_targets(&entries, Platform::Android, " com.bank "), vec![entries[0].id, entries[1].id, entries[5].id]);
        assert_eq!(app_share_targets(&entries, Platform::Ios, "com.bank.ios"), vec![entries[1].id, entries[5].id]);
        assert!(app_share_targets(&entries, Platform::Android, "").is_empty());
        assert_eq!(icon_apps(&entries[1].overview).collect::<Vec<_>>(), vec![(Platform::Android, "COM.BANK"), (Platform::Ios, "com.bank.ios")]);
        assert_eq!(icon_apps(&entries[7].overview).count(), 0);
        assert_eq!(
            apps_missing_icons(&entries),
            vec![
                (Platform::Android, "com.bank".to_owned()),
                (Platform::Ios, "com.bank.ios".to_owned()),
                (Platform::Ios, "com.bank".to_owned()),
            ]
        );
    }

    fn login(url: &str, icon: Option<&str>, trashed: bool) -> Entry {
        let mut overview = Overview::new(ItemKind::Login, "x");
        if !url.is_empty() {
            overview.urls.push(url.to_owned());
        }
        overview.set_icon(icon);
        overview.trashed = trashed;
        Entry { id: ItemId::generate().unwrap(), revision: 1, overview, locked: false }
    }

    #[test]
    fn shares_with_the_iconless_logins_on_the_host() {
        let entries = vec![
            login("https://www.github.com/login", None, false),
            login("github.com", None, false),
            login("https://github.com/x", Some("old"), false),
            login("https://github.com", None, true),
            login("https://gitlab.com", None, false),
        ];
        let targets = share_targets(&entries, entries[0].id, "new", false);
        assert_eq!(targets, vec![entries[0].id, entries[1].id]);
        let replaced = share_targets(&entries, entries[2].id, "new", true);
        assert_eq!(replaced, vec![entries[0].id, entries[1].id, entries[2].id]);
        assert_eq!(borrowable(&entries, entries[1].id).as_deref(), Some("old"));
        assert_eq!(borrowable(&entries, entries[2].id), None);
        assert_eq!(borrowable(&entries, entries[4].id), None);
        assert_eq!(first_on_host(&entries, "gitlab.com"), Some(entries[4].id));
    }

    #[test]
    fn asks_each_https_host_once() {
        let entries = vec![
            login("https://a.com/1", None, false),
            login("a.com/2", None, false),
            login("http://b.com", None, false),
            login("c.com", None, false),
            login("https://d.com", Some("icon"), false),
            login("https://e.com", None, true),
            login("", None, false),
        ];
        let sites = sites_to_ask(&entries, |host| host == "c.com");
        assert_eq!(sites, vec![("a.com".to_owned(), "https://a.com/1".to_owned())]);
    }
}
