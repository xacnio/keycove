// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Missing login icons: borrowed from a login on the same host, fetched from the site itself (when
//! enabled, no icon service), or for app-only logins from the installed app or the App Store.
//! Icons are shrunk to small PNGs and synced. The vault is never held during a fetch.

use crate::{KeycoveError, Result, with_vault};
use keycove_core::apps::Platform;
use keycove_core::site_icons;
use keycove_i18n::tr;
use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Hosts with no usable icon; not retried this process.
static FAILED: Mutex<Option<HashSet<String>>> = Mutex::new(None);
/// iOS bundle ids (lowercase) with no usable App Store icon; not retried this process.
static FAILED_APPS: Mutex<Option<HashSet<String>>> = Mutex::new(None);
/// A round is running (one site at a time).
static RUNNING: AtomicBool = AtomicBool::new(false);
/// Run once more after the current round: logins arrived meanwhile.
static AGAIN: AtomicBool = AtomicBool::new(false);
/// The setting was turned off: stop after the current site.
static STOP: AtomicBool = AtomicBool::new(false);
static LEFT: AtomicUsize = AtomicUsize::new(0);

fn failed<T>(work: impl FnOnce(&mut HashSet<String>) -> T) -> T {
    let mut guard = FAILED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    work(guard.get_or_insert_with(HashSet::new))
}

fn failed_apps<T>(work: impl FnOnce(&mut HashSet<String>) -> T) -> T {
    let mut guard = FAILED_APPS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    work(guard.get_or_insert_with(HashSet::new))
}

/// Clears `RUNNING` however the round ends.
struct Round;

impl Drop for Round {
    fn drop(&mut self) {
        LEFT.store(0, Ordering::SeqCst);
        RUNNING.store(false, Ordering::SeqCst);
    }
}

/// Borrows, then fetches each remaining site (https only, one at a time), then the App Store for
/// iOS app logins. Only call when the user allowed fetching. Blocking. Returns logins updated; if
/// a round is already running, returns 0 and that round repeats.
#[uniffi::export]
pub fn fetch_site_icons() -> Result<u32> {
    if RUNNING.swap(true, Ordering::SeqCst) {
        AGAIN.store(true, Ordering::SeqCst);
        return Ok(0);
    }
    let _round = Round;
    STOP.store(false, Ordering::SeqCst);
    let mut given = 0usize;
    loop {
        AGAIN.store(false, Ordering::SeqCst);
        given += round()?;
        if STOP.load(Ordering::SeqCst) || !AGAIN.load(Ordering::SeqCst) {
            return Ok(u32::try_from(given).unwrap_or(u32::MAX));
        }
    }
}

/// Stops a running [`fetch_site_icons`] after the current site.
#[uniffi::export]
pub fn stop_site_icons() {
    STOP.store(true, Ordering::SeqCst);
}

/// Download status for the settings page, or None.
#[uniffi::export]
pub fn site_icon_status() -> Option<String> {
    if RUNNING.load(Ordering::SeqCst) {
        let count = LEFT.load(Ordering::SeqCst);
        return Some(tr!("Getting icons… {count} {count|site|sites} left", count = count));
    }
    let count = failed(|failed| failed.len());
    (count > 0).then(|| tr!("{count} {count|site|sites} didn’t return an icon. Keycove will try again next time it starts.", count = count))
}

fn round() -> Result<usize> {
    let (mut given, sites, apps) = with_vault(|vault| {
        let borrowed = site_icons::borrow_all(vault);
        let sites = failed(|failed| site_icons::sites_to_ask(vault.entries(), |host| failed.contains(host)));
        let apps: Vec<String> = failed_apps(|failed| {
            site_icons::apps_missing_icons(vault.entries())
                .into_iter()
                .filter(|(platform, id)| *platform == Platform::Ios && !failed.contains(&id.to_lowercase()))
                .map(|(_, id)| id)
                .collect()
        });
        Ok((borrowed, sites, apps))
    })?;
    LEFT.store(sites.len() + apps.len(), Ordering::SeqCst);
    for (host, url) in sites {
        if STOP.load(Ordering::SeqCst) || !crate::is_unlocked() {
            break;
        }
        // No lock held while the site answers.
        let icon = keycove_drive::site_icon::fetch(&url);
        LEFT.fetch_sub(1, Ordering::SeqCst);
        // None: no usable icon, or no login on the host needs it anymore.
        let stored = with_vault(|vault| {
            let Some(icon) = icon else { return Ok(None) };
            Ok(site_icons::first_on_host(vault.entries(), &host).map(|id| site_icons::give(vault, id, &icon, false)))
        });
        match stored {
            Ok(Some(count)) => given += count,
            Ok(None) => {
                failed(|failed| failed.insert(host));
            }
            // Locked meanwhile: what was stored stays.
            Err(KeycoveError::Locked) => break,
            Err(error) => return Err(error),
        }
    }
    for bundle_id in apps {
        if STOP.load(Ordering::SeqCst) || !crate::is_unlocked() {
            break;
        }
        // No lock held while the App Store answers.
        let icon = keycove_drive::site_icon::fetch_app_store(&bundle_id);
        LEFT.fetch_sub(1, Ordering::SeqCst);
        let stored = with_vault(|vault| Ok(icon.map(|icon| site_icons::give_app(vault, Platform::Ios, &bundle_id, &icon))));
        match stored {
            Ok(Some(count)) => given += count,
            Ok(None) => {
                failed_apps(|failed| failed.insert(bundle_id.to_lowercase()));
            }
            Err(KeycoveError::Locked) => break,
            Err(error) => return Err(error),
        }
    }
    Ok(given)
}

/// An app used by an icon-less login without a site. `platform`: `android`, `ios`, `windows`,
/// `macos` or `linux`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppRef {
    pub platform: String,
    pub app_id: String,
}

fn platform_key(platform: Platform) -> &'static str {
    match platform {
        Platform::Windows => "windows",
        Platform::Macos => "macos",
        Platform::Linux => "linux",
        Platform::Android => "android",
        Platform::Ios => "ios",
    }
}

fn platform_of(key: &str) -> Option<Platform> {
    Platform::ALL.into_iter().find(|platform| platform_key(*platform) == key.trim().to_ascii_lowercase())
}

/// Apps of live icon-less logins without a host, each once (first app link per login).
#[uniffi::export]
pub fn apps_missing_icons() -> Result<Vec<AppRef>> {
    with_vault(|vault| {
        Ok(site_icons::apps_missing_icons(vault.entries())
            .into_iter()
            .map(|(platform, app_id)| AppRef { platform: platform_key(platform).to_owned(), app_id })
            .collect())
    })
}

/// Gives an app icon (usually PNG) to every live icon-less, site-less login of that app. Unusable
/// images change nothing. Returns logins updated; the caller schedules sync when > 0.
#[uniffi::export]
pub fn give_app_icon(platform: String, app_id: String, png: Vec<u8>) -> Result<u32> {
    let platform = platform_of(&platform).ok_or_else(|| KeycoveError::Failed(format!("Unknown platform: {platform}")))?;
    let Some(icon) = keycove_drive::site_icon::normalize(&png) else {
        return with_vault(|_| Ok(0));
    };
    with_vault(|vault| Ok(u32::try_from(site_icons::give_app(vault, platform, &app_id, &icon)).unwrap_or(u32::MAX)))
}

/// Cached looks and watch thumbnails by icon hash and side. Cleared past a few thousand entries.
static MADE: Mutex<Option<std::collections::HashMap<(u64, u32), Made>>> = Mutex::new(None);

#[derive(Clone)]
enum Made {
    Look(&'static str),
    Thumbnail(Option<Vec<u8>>),
}

fn made(icon: &str, side: u32, make: impl FnOnce() -> Made) -> Made {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    icon.trim().hash(&mut hasher);
    let key = (hasher.finish(), side);
    let mut guard = MADE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let cache = guard.get_or_insert_with(std::collections::HashMap::new);
    if let Some(found) = cache.get(&key) {
        return found.clone();
    }
    if cache.len() > 4096 {
        cache.clear();
    }
    let value = make();
    cache.insert(key, value.clone());
    value
}

/// Tile style for a stored icon: `full` (opaque square), `light` (dark logo on transparency) or
/// `inset` (anything else, also unreadable). Shared rule (`keycove_drive::site_icon::look`).
#[uniffi::export]
pub fn site_icon_look(icon: String) -> String {
    let look = made(&icon, 0, || {
        Made::Look(keycove_drive::site_icon::look_of_stored(&icon).unwrap_or(keycove_drive::site_icon::IconLook::Inset).key())
    });
    match look {
        Made::Look(key) => key.to_owned(),
        Made::Thumbnail(_) => "inset".to_owned(),
    }
}

/// A stored icon as a PNG of at most `side` px for a watch (never enlarged); `None` if unreadable.
#[uniffi::export]
pub fn watch_icon(icon: String, side: u32) -> Option<Vec<u8>> {
    let side = side.max(1);
    let made = made(&icon, side, || Made::Thumbnail(keycove_drive::site_icon::thumbnail_of_stored(&icon, side)));
    match made {
        Made::Thumbnail(png) => png,
        Made::Look(_) => None,
    }
}
