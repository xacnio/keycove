// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Picks which logins share a site icon (host of first address) or app icon (first app link).

use crate::apps::Platform;
use crate::model::{ItemKind, Overview, host_of};
use crate::vault::{Entry, UnlockedVault};
use crate::ItemId;
use std::collections::HashMap;

/// Host of the first address.
pub fn icon_host(overview: &Overview) -> Option<String> {
    let host = host_of(overview.urls.first()?);
    (!host.is_empty()).then_some(host)
}

/// Iconless logins on the same host; `replace` includes `id` even if it has an icon.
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

/// Gives a checked `icon` to `id` and its iconless host neighbours. Returns the count.
pub fn give(vault: &mut UnlockedVault, id: ItemId, icon: &str, replace: bool) -> usize {
    let targets = share_targets(vault.entries(), id, icon, replace);
    targets
        .into_iter()
        .filter(|target| vault.edit_overview_quietly(*target, |overview| overview.set_icon(Some(icon))).is_ok())
        .count()
}

/// An icon a host neighbour has, if `id` is an iconless login.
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

/// Lends a host neighbour's icon to `id` and its iconless neighbours. Returns the count.
pub fn borrow(vault: &mut UnlockedVault, id: ItemId) -> usize {
    match borrowable(vault.entries(), id) {
        Some(icon) => give(vault, id, &icon, false),
        None => 0,
    }
}

/// [`borrow`] for every iconless login. Returns the count.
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

/// `(host, address)` per host whose live logins lack an icon. Schemeless addresses use https;
/// plain http ones are skipped.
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

pub fn first_on_host(entries: &[Entry], host: &str) -> Option<ItemId> {
    entries
        .iter()
        .find(|entry| entry.overview.kind == ItemKind::Login && icon_host(&entry.overview).as_deref() == Some(host))
        .map(|entry| entry.id)
}

/// App links with an id, in order (a Windows link without an icon can fall back to Android's).
pub fn icon_apps(overview: &Overview) -> impl Iterator<Item = (Platform, &str)> {
    overview.apps.iter().map(|link| (link.platform, link.id.trim())).filter(|(_, id)| !id.is_empty())
}

/// Live, iconless, and no address with a host.
fn wants_app_icon(overview: &Overview) -> bool {
    overview.kind == ItemKind::Login && !overview.trashed && overview.icon().is_none() && icon_host(overview).is_none()
}

/// Live iconless logins without a site linked to `app_id` on `platform`. Ids ignore case.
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

/// Gives a checked app icon to every login of [`app_share_targets`]. Returns the count.
pub fn give_app(vault: &mut UnlockedVault, platform: Platform, app_id: &str, icon: &str) -> usize {
    let targets = app_share_targets(vault.entries(), platform, app_id);
    targets
        .into_iter()
        .filter(|target| vault.edit_overview_quietly(*target, |overview| overview.set_icon(Some(icon))).is_ok())
        .count()
}

/// Apps whose logins still wait for an icon, each once, in vault order.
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
            .map(|(platform, id)| AppLink { platform: *platform, id: (*id).to_owned(), title: String::new(), name: String::new(), ..AppLink::default() })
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
