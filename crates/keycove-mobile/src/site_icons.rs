//! Site icons for logins that have none, as on the desktop: shared from another login on the
//! same host, or, when the person turned on "Download missing icons from sites", asked of the
//! site itself (`keycove_drive::favicon`; no icon service in between). The icon is shrunk to a
//! small PNG and sealed in the login's overview, so it syncs like any other change.
//!
//! A login used only in an app (no address) takes the app's icon instead: the phone hands over
//! the icon of an installed app ([`give_app_icon`]), and the same round that asks sites asks the
//! App Store for iOS apps (only the bundle id is sent).
//!
//! [`fetch_site_icons`] blocks on the network: the apps call it on a background thread. The
//! vault is held only while picking the sites and while storing each icon, never during a fetch.

use crate::{KeycoveError, Result, with_vault};
use keycove_core::apps::Platform;
use keycove_core::site_icons;
use keycove_i18n::tr;
use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Hosts that gave no usable icon; not asked again until the app's process ends.
static FAILED: Mutex<Option<HashSet<String>>> = Mutex::new(None);
/// iOS apps (bundle ids, lowercase) the App Store gave no usable icon for; not asked again until
/// the app's process ends.
static FAILED_APPS: Mutex<Option<HashSet<String>>> = Mutex::new(None);
/// A round is under way (one site at a time, as on the desktop).
static RUNNING: AtomicBool = AtomicBool::new(false);
/// Asked once more when the current round ends: logins arrived meanwhile.
static AGAIN: AtomicBool = AtomicBool::new(false);
/// The setting was turned off: the round ends after the site it is asking.
static STOP: AtomicBool = AtomicBool::new(false);
/// Sites still to ask in the current round.
static LEFT: AtomicUsize = AtomicUsize::new(0);

fn failed<T>(work: impl FnOnce(&mut HashSet<String>) -> T) -> T {
    let mut guard = FAILED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    work(guard.get_or_insert_with(HashSet::new))
}

fn failed_apps<T>(work: impl FnOnce(&mut HashSet<String>) -> T) -> T {
    let mut guard = FAILED_APPS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    work(guard.get_or_insert_with(HashSet::new))
}

/// Clears the running mark however the round ends.
struct Round;

impl Drop for Round {
    fn drop(&mut self) {
        LEFT.store(0, Ordering::SeqCst);
        RUNNING.store(false, Ordering::SeqCst);
    }
}

/// Gives icons to logins that have none: first from other logins on the same host, then by
/// asking each remaining site (https only, one at a time), then the App Store for logins of iOS
/// apps without a site. Hosts and apps that give nothing are not asked again while the app runs. Call it only when the person allows asking sites, on a background
/// thread: it blocks on the network. Returns how many logins got an icon; called while a round
/// is already running, it returns 0 at once and that round goes over the vault once more.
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

/// Ends a running [`fetch_site_icons`] after the site it is asking (the setting was turned off).
#[uniffi::export]
pub fn stop_site_icons() {
    STOP.store(true, Ordering::SeqCst);
}

/// What the icon download is doing, for the settings page (as on the desktop), or None.
#[uniffi::export]
pub fn site_icon_status() -> Option<String> {
    if RUNNING.load(Ordering::SeqCst) {
        let count = LEFT.load(Ordering::SeqCst);
        return Some(tr!("Getting icons… {count} {count|site|sites} left", count = count));
    }
    let count = failed(|failed| failed.len());
    (count > 0).then(|| tr!("{count} {count|site|sites} didn’t return an icon. Keycove will try again next time it starts.", count = count))
}

/// One pass: borrows, then asks each site whose logins still have no icon, then the App Store
/// for each iOS app whose logins have none.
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
        // None: no usable icon, or no login left on the host to take it.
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

/// An app a login without an icon (and without a site) is used in: `platform` is `android`,
/// `ios`, `windows`, `macos` or `linux`; `app_id` its package name, bundle id or program.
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

/// The apps whose logins have no icon, each once: for each live login without an icon and
/// without an address with a host (those get the site's icon), its first app link. The phone
/// gives the icons of those it has installed with [`give_app_icon`].
#[uniffi::export]
pub fn apps_missing_icons() -> Result<Vec<AppRef>> {
    with_vault(|vault| {
        Ok(site_icons::apps_missing_icons(vault.entries())
            .into_iter()
            .map(|(platform, app_id)| AppRef { platform: platform_key(platform).to_owned(), app_id })
            .collect())
    })
}

/// Gives the icon of app `app_id` on `platform` (`android` or `ios`; an image, usually PNG) to
/// every live login of that app without an icon or a site. Decoded and shrunk like a site icon;
/// an unusable image (blank, tiny, unreadable) changes nothing. Returns how many logins took it;
/// no sync is scheduled (the app does when it is more than 0).
#[uniffi::export]
pub fn give_app_icon(platform: String, app_id: String, png: Vec<u8>) -> Result<u32> {
    let platform = platform_of(&platform).ok_or_else(|| KeycoveError::Failed(format!("Unknown platform: {platform}")))?;
    let Some(icon) = keycove_drive::site_icon::normalize(&png) else {
        return with_vault(|_| Ok(0));
    };
    with_vault(|vault| Ok(u32::try_from(site_icons::give_app(vault, platform, &app_id, &icon)).unwrap_or(u32::MAX)))
}

/// Looks and watch thumbnails already worked out, by a hash of the stored icon (and the side).
/// Cleared when they grow past a few thousand: a vault has that many icons at most.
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

/// How to draw a stored icon (`Item.icon`, base64) in its tile: `full` (square and solid to its
/// corners: fills the tile), `light` (a dark logo on a see-through background: a light tile) or
/// `inset` (anything else, also an unreadable icon). One rule for every platform
/// (`keycove_drive::site_icon::look`); remembered per icon.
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

/// A stored icon (`Item.icon`, base64) as a PNG no larger than `side` px for a watch (never
/// enlarged); `None` when it can't be read. Remembered per icon and side. The byte budget of
/// what goes to the watch stays with each app (iOS: a total; Android: parts under the message
/// limit).
#[uniffi::export]
pub fn watch_icon(icon: String, side: u32) -> Option<Vec<u8>> {
    let side = side.max(1);
    let made = made(&icon, side, || Made::Thumbnail(keycove_drive::site_icon::thumbnail_of_stored(&icon, side)));
    match made {
        Made::Thumbnail(png) => png,
        Made::Look(_) => None,
    }
}
