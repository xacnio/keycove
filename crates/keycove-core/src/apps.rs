// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! A login's apps, and finding the logins that fit the focused window.

use keycove_i18n::t;
use crate::model::{ItemKind, Overview, registrable_domain};
use crate::{ItemId, Result, UnlockedVault};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Windows,
    Macos,
    Linux,
    Android,
    Ios,
}

impl Platform {
    pub const ALL: [Platform; 5] = [Platform::Windows, Platform::Macos, Platform::Linux, Platform::Android, Platform::Ios];

    pub fn current() -> Platform {
        if cfg!(target_os = "macos") {
            Platform::Macos
        } else if cfg!(target_os = "linux") {
            Platform::Linux
        } else if cfg!(target_os = "android") {
            Platform::Android
        } else if cfg!(target_os = "ios") {
            Platform::Ios
        } else {
            Platform::Windows
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Platform::Windows => "Windows",
            Platform::Macos => "macOS",
            Platform::Linux => "Linux",
            Platform::Android => "Android",
            Platform::Ios => "iOS",
        }
    }

    pub fn id_label(self) -> (&'static str, &'static str) {
        match self {
            Platform::Windows => (t("Executable file"), "discord.exe"),
            Platform::Macos => ("Bundle ID", "com.hnc.Discord"),
            Platform::Linux => (t("App ID (WM_CLASS)"), "discord"),
            Platform::Android => (t("Package name"), "com.discord"),
            Platform::Ios => ("Bundle ID", "com.hammerandchisel.discord"),
        }
    }

    pub fn has_windows(self) -> bool {
        matches!(self, Platform::Windows | Platform::Macos | Platform::Linux)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppLink {
    pub platform: Platform,
    /// Executable, bundle id, app id or package name. Empty: any program whose title matches.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// Substring of the window title (desktop only). Empty: any window.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Android: the app's signing certificate, SHA-256 in hex. Anyone may take a package name, so an
    /// app with another signer, or a link without one, is asked about first.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub signer: String,
}

impl AppLink {
    pub fn display(&self) -> &str {
        [&self.name, &self.id, &self.title].into_iter().find(|text| !text.is_empty()).map_or("", |text| text.as_str())
    }

    pub fn is_empty(&self) -> bool {
        self.id.trim().is_empty() && self.title.trim().is_empty()
    }

    /// Whether this links `app_id`, whoever signed it.
    pub fn is_for(&self, platform: Platform, app_id: &str) -> bool {
        self.platform == platform && !app_id.trim().is_empty() && self.id.trim().eq_ignore_ascii_case(app_id.trim())
    }

    fn matches(&self, focus: &Focus) -> bool {
        if self.platform != focus.platform || self.is_empty() {
            return false;
        }
        let id_ok = self.id.is_empty() || same_app(&self.id, &focus.app);
        let title_ok = self.title.is_empty() || focus.title.to_lowercase().contains(&self.title.to_lowercase());
        id_ok && title_ok
    }
}

/// Links login `id` to an app after a fill. Quiet: keeps the item's "last changed" time.
/// `false` for a blank id, neither login nor code, a locked section or an existing link. An existing
/// link takes the new signer: the user has just agreed to that app.
pub fn link_app(vault: &mut UnlockedVault, id: ItemId, link: AppLink) -> Result<bool> {
    let app_id = link.id.trim().to_owned();
    if app_id.is_empty() {
        return Ok(false);
    }
    let Some(entry) = vault.entry(id) else { return Err(crate::Error::NotFound) };
    if entry.locked || !matches!(entry.overview.kind, ItemKind::Login | ItemKind::Authenticator) {
        return Ok(false);
    }
    let signer = link.signer.trim().to_ascii_lowercase();
    if let Some(at) = entry.overview.apps.iter().position(|have| have.is_for(link.platform, &app_id)) {
        if signer.is_empty() || entry.overview.apps[at].signer == signer {
            return Ok(false);
        }
        vault.edit_overview_quietly(id, |overview| {
            if let Some(have) = overview.apps.get_mut(at) {
                have.signer = signer;
            }
        })?;
        return Ok(true);
    }
    let added = AppLink { platform: link.platform, id: app_id, name: link.name.trim().to_owned(), signer, ..AppLink::default() };
    vault.edit_overview_quietly(id, |overview| overview.apps.push(added))?;
    Ok(true)
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Focus {
    pub platform: Platform,
    /// Executable, bundle id or app id.
    pub app: String,
    pub title: String,
    /// Window class (Windows) or WM_CLASS (Linux), if known.
    pub class: String,
}

impl Default for Platform {
    fn default() -> Self {
        Platform::current()
    }
}

impl Focus {
    pub fn is_browser(&self) -> bool {
        is_browser_name(&self.app) || is_browser_name(&self.class)
    }

    /// "Instagram - Profile 1 - Google Chrome" -> "Instagram".
    pub fn page_title(&self) -> String {
        if !self.is_browser() {
            return self.title.trim().to_owned();
        }
        // Edge puts a zero-width space in its name.
        let title = self.title.replace('\u{200b}', "").replace(" — ", " - ").replace(" – ", " - ");
        let mut parts: Vec<&str> = title.split(" - ").collect();
        while parts.len() > 1 {
            let last = parts[parts.len() - 1].trim().to_lowercase();
            let browser_name = BROWSER_NAMES.iter().any(|name| last.contains(name));
            let profile = ["profil", "profile", "kişisel", "personal", "work", "iş"].iter().any(|word| last.starts_with(word));
            if browser_name || profile {
                parts.pop();
            } else {
                break;
            }
        }
        parts.join(" - ").trim().to_owned()
    }

    /// "Instagram · Chrome", "Discord".
    pub fn label(&self) -> String {
        let title = self.page_title();
        let app = app_stem(&self.app);
        match (title.is_empty(), app.is_empty()) {
            (true, _) => app,
            (false, true) => title,
            (false, false) if title.to_lowercase().contains(&app.to_lowercase()) => title,
            _ => format!("{title} · {app}"),
        }
    }
}

/// `brave-browser-nightly`, `C:\…\chrome.exe`, `firefox-esr`, `com.google.Chrome.canary`: the browser
/// in every channel.
fn is_browser_name(app: &str) -> bool {
    const CHANNELS: &[&str] = &["stable", "beta", "dev", "nightly", "canary", "esr", "snapshot", "developer-edition", "developeredition", "bin", "browser", "portable"];
    let app = app.rsplit(['\\', '/']).next().unwrap_or(app).trim().to_lowercase();
    let mut name = app.trim_end_matches(".exe").trim_end_matches(".desktop");
    if name.is_empty() {
        return false;
    }
    loop {
        if BROWSERS.contains(&name) || BROWSER_CLASSES.contains(&name) {
            return true;
        }
        let shorter = CHANNELS.iter().find_map(|channel| {
            let rest = name.strip_suffix(channel)?;
            Some(rest.trim_end_matches(['-', '.', '_', ' '])).filter(|rest| !rest.is_empty())
        });
        match shorter {
            Some(shorter) => name = shorter,
            None => return false,
        }
    }
}

/// Window classes only browsers use: Firefox and its kin on Linux.
const BROWSER_CLASSES: &[&str] = &["navigator"];

const BROWSERS: &[&str] = &[
    "chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "arc", "chromium", "librewolf", "waterfox", "yandex",
    "com.google.chrome", "com.microsoft.edgemac", "org.mozilla.firefox", "com.brave.browser", "com.apple.safari",
    "com.operasoftware.opera", "com.vivaldi.vivaldi", "company.thebrowser.browser", "google-chrome", "chromium-browser",
    "brave-browser", "microsoft-edge", "zen", "zen-browser", "iexplore", "floorp", "thorium", "palemoon", "basilisk", "seamonkey",
    "iridium", "ungoogled-chromium", "epiphany", "org.gnome.epiphany", "gnome-web", "konqueror", "org.kde.konqueror", "falkon",
    "org.kde.falkon", "midori", "qutebrowser", "org.qutebrowser.qutebrowser", "nyxt", "min", "vivaldi-stable", "vivaldi-bin",
    "librewolf-default", "mullvad-browser", "mullvadbrowser", "tor browser", "torbrowser", "opera_gx", "operagx", "comet", "dia",
    "orion", "com.kagi.kagimacos", "com.duckduckgo.macos", "duckduckgo", "org.chromium.chromium", "io.gitlab.librewolf-community",
    "app.zen_browser.zen", "net.waterfox.waterfox", "one.ablaze.floorp", "org.torproject.torbrowser", "yandexbrowser",
    "ru.yandex.desktop.yandex-browser", "yandex-browser", "maxthon", "whale", "slimjet", "cent", "centbrowser", "360se", "360chrome",
    "avastbrowser", "avgbrowser", "ccleanerbrowser", "supermium", "sidekick", "wavebox", "helium",
];

const BROWSER_NAMES: &[&str] = &[
    "google chrome", "chrome", "microsoft edge", "edge", "mozilla firefox", "firefox", "brave", "opera", "vivaldi",
    "chromium", "safari", "librewolf", "waterfox", "yandex", "zen browser",
];

/// Strongest first: the derived order ranks matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason {
    App,
    /// The window shows the login's address, or its name in a browser.
    Site,
    Title,
}

impl Reason {
    fn score(self) -> u32 {
        match self {
            Reason::App => 300,
            Reason::Site => 200,
            Reason::Title => 100,
        }
    }
}

/// Higher is better; `None` if the login does not fit.
pub fn score(overview: &Overview, focus: &Focus) -> Option<(u32, Reason)> {
    let linked = overview.apps.iter().any(|link| link.matches(focus));
    // Any page can be in a browser, whatever a link to the browser itself says.
    if linked && !focus.is_browser() {
        return Some((Reason::App.score(), Reason::App));
    }
    let title = focus.page_title().to_lowercase();
    if title.is_empty() {
        return None;
    }
    let stem = app_stem(&focus.app).to_lowercase();
    let mut best: Option<(u32, Reason)> = None;
    let mut consider = |points: u32, reason: Reason| {
        if best.is_none_or(|(score, _)| points > score) {
            best = Some((points, reason));
        }
    };
    for url in &overview.urls {
        let domain = registrable_domain(url);
        if domain.is_empty() {
            continue;
        }
        if title.contains(&domain) {
            consider(Reason::Site.score() + 20, Reason::Site);
            continue;
        }
        // "instagram" from instagram.com, matched as a whole word.
        let label = domain.split('.').next().unwrap_or_default();
        if label.chars().count() >= 3 && (contains_word(&title, label) || (!focus.is_browser() && stem == label)) {
            consider(Reason::Site.score(), Reason::Site);
        }
    }
    let name = overview.title.trim().to_lowercase();
    if name.chars().count() >= 3 && (contains_word(&title, &name) || (!focus.is_browser() && stem == name)) {
        consider(Reason::Title.score(), Reason::Title);
    }
    if linked {
        consider(Reason::Title.score(), Reason::Title);
    }
    best
}

pub fn app_stem(app: &str) -> String {
    let file = app.rsplit(['\\', '/']).next().unwrap_or(app);
    let stem = file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(file);
    // A bundle id names the app last: com.hnc.Discord.
    if stem.contains('.') && !stem.contains(' ') {
        return stem.rsplit('.').next().unwrap_or(stem).to_owned();
    }
    stem.to_owned()
}

fn same_app(saved: &str, running: &str) -> bool {
    let file = |text: &str| text.rsplit(['\\', '/']).next().unwrap_or(text).trim().to_lowercase();
    let (saved, running) = (file(saved), file(running));
    !saved.is_empty() && (saved == running || saved.trim_end_matches(".exe") == running.trim_end_matches(".exe"))
}

/// No letter or digit right before or after the match.
fn contains_word(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let mut from = 0;
    while let Some(found) = haystack[from..].find(needle) {
        let start = from + found;
        let end = start + needle.len();
        let before = haystack[..start].chars().next_back();
        let after = haystack[end..].chars().next();
        let boundary = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        if boundary(before) && boundary(after) {
            return true;
        }
        from = start + haystack[start..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browsers_in_every_channel() {
        for app in ["chrome.exe", "C:\\Program Files\\Google\\chrome.exe", "google-chrome-stable", "google-chrome-beta", "firefox-esr", "brave-browser-nightly", "com.google.Chrome.canary", "firefox-bin", "org.mozilla.firefox", "iexplore.exe", "opera_gx.exe"] {
            assert!(is_browser_name(app), "{app}");
        }
        for app in ["discord.exe", "steam", "-stable", "", "com.hnc.Discord", "chromecast.exe"] {
            assert!(!is_browser_name(app), "{app}");
        }
        let gecko = Focus { app: "unknown".into(), class: "Navigator".into(), ..Focus::default() };
        assert!(gecko.is_browser());
    }
    use crate::model::ItemKind;

    fn login(title: &str, url: &str) -> Overview {
        let mut overview = Overview::new(ItemKind::Login, title);
        if !url.is_empty() {
            overview.urls.push(url.into());
        }
        overview
    }

    fn window(app: &str, title: &str) -> Focus {
        Focus { platform: Platform::Windows, app: app.into(), title: title.into(), class: String::new() }
    }

    #[test]
    fn reads_the_page_out_of_a_browser_title() {
        assert_eq!(window("chrome.exe", "Instagram - Profil 1 - Google Chrome").page_title(), "Instagram");
        assert_eq!(window("msedge.exe", "GitHub ve 2 sayfa daha - Kişisel - Microsoft\u{200b} Edge").page_title(), "GitHub ve 2 sayfa daha");
        assert_eq!(window("firefox.exe", "Gelen Kutusu - Gmail — Mozilla Firefox").page_title(), "Gelen Kutusu - Gmail");
        assert_eq!(window("code.exe", "main.rs - keycove - Visual Studio Code").page_title(), "main.rs - keycove - Visual Studio Code");
        assert_eq!(window("chrome.exe", "Instagram - Google Chrome").label(), "Instagram · chrome");
    }

    #[test]
    fn finds_a_site_by_its_name_in_the_browser() {
        let instagram = login("Instagram", "https://www.instagram.com/accounts/login/");
        let google = login("Google hesabı", "https://accounts.google.com");
        let focus = window("chrome.exe", "Instagram - Google Chrome");
        assert_eq!(score(&instagram, &focus).map(|(_, reason)| reason), Some(Reason::Site));
        // "Google Chrome" is the browser, not the page.
        assert_eq!(score(&google, &focus), None);
        // The address in the title counts more than the name.
        let address = window("firefox.exe", "instagram.com - Mozilla Firefox");
        assert!(score(&instagram, &address).unwrap().0 > score(&instagram, &focus).unwrap().0);
        // Whole words only.
        assert_eq!(score(&login("Ram", "https://ram.com"), &window("chrome.exe", "Program - Google Chrome")), None);
    }

    #[test]
    fn finds_a_program_by_its_name_or_its_link() {
        let discord = login("Discord", "https://discord.com/login");
        assert_eq!(score(&discord, &window("Discord.exe", "#genel | Sunucu")).map(|(_, reason)| reason), Some(Reason::Site));
        assert_eq!(score(&discord, &window("Discord.exe", "Discord")).map(|(_, reason)| reason), Some(Reason::Site));

        let mut steam = login("Oyun hesabım", "");
        assert_eq!(score(&steam, &window("steamwebhelper.exe", "Steam")), None);
        steam.apps.push(AppLink { platform: Platform::Windows, id: "steamwebhelper.exe".into(), title: String::new(), name: "Steam".into(), ..AppLink::default() });
        assert_eq!(score(&steam, &window(r"C:\Program Files\Steam\steamwebhelper.exe", "Steam")).map(|(_, reason)| reason), Some(Reason::App));
        // A link for another platform does not count here.
        let mut mobile = login("Ziraat", "");
        mobile.apps.push(AppLink { platform: Platform::Android, id: "com.banka".into(), title: String::new(), name: String::new(), ..AppLink::default() });
        assert_eq!(score(&mobile, &window("com.banka", "Hesaplarım")), None);
    }

    #[test]
    fn a_link_can_look_at_the_title_only() {
        let mut vpn = login("Şirket VPN", "");
        vpn.apps.push(AppLink { platform: Platform::Windows, id: String::new(), title: "FortiClient".into(), name: String::new(), ..AppLink::default() });
        assert!(score(&vpn, &window("FortiClient.exe", "FortiClient -- Zero Trust Fabric Agent")).is_some());
        assert!(score(&vpn, &window("notepad.exe", "notlar.txt")).is_none());
    }

    #[test]
    fn names_programs() {
        assert_eq!(app_stem(r"C:\Apps\Discord.exe"), "Discord");
        assert_eq!(app_stem("com.hnc.Discord"), "Discord");
        assert_eq!(app_stem("discord"), "discord");
        assert!(contains_word("giriş: instagram'da", "instagram"));
        assert!(!contains_word("instagramlar", "instagram"));
    }

    #[test]
    fn linking_an_app_on_pick_adds_it_once_and_quietly() {
        use crate::matching::{Reason as Fits, Target, fit};
        use crate::model::Details;
        let dir = tempfile::tempdir().unwrap();
        let (mut vault, _) = crate::Vault::create_with(
            &dir.path().join("v"),
            &keycove_crypto::SecretBytes::from_slice(b"pw"),
            keycove_crypto::KdfParams::MINIMUM,
        )
        .unwrap();
        let mut overview = login("Instagram", "https://instagram.com");
        overview.updated_at = 1234;
        let id = vault.add(overview, &Details::default()).unwrap();
        let note = vault.add(Overview::new(ItemKind::Note, "Instagram"), &Details::default()).unwrap();
        let target = Target { page: None, app: Some((Platform::Android, "com.instagram.android")) };
        assert_eq!(fit(&vault.entry(id).unwrap().overview, &target).map(|fit| fit.reason), Some(Fits::AppName));

        let (before, revision) = (vault.entry(id).unwrap().overview.updated_at, vault.entry(id).unwrap().revision);
        let link = |app: &str, name: &str| AppLink { platform: Platform::Android, id: app.into(), title: "ignored".into(), name: name.into(), ..AppLink::default() };
        assert!(link_app(&mut vault, id, link(" com.instagram.android ", "Instagram")).unwrap());
        let entry = vault.entry(id).unwrap();
        assert_eq!(
            entry.overview.apps,
            [AppLink { platform: Platform::Android, id: "com.instagram.android".into(), title: String::new(), name: "Instagram".into(), ..AppLink::default() }]
        );
        assert_eq!(entry.revision, revision + 1, "a new revision, so it syncs");
        assert_eq!(entry.overview.updated_at, before, "quiet: last changed stays");
        assert_eq!(fit(&entry.overview, &target).map(|fit| fit.reason), Some(Fits::App));

        // Idempotent, ignoring case and spacing.
        assert!(!link_app(&mut vault, id, link("COM.Instagram.Android", "")).unwrap());
        assert_eq!(vault.entry(id).unwrap().revision, revision + 1);
        // The same id on another platform is another app.
        assert!(link_app(&mut vault, id, AppLink { platform: Platform::Ios, ..link("com.instagram.android", "") }).unwrap());
        // Not for a blank id or an item that is not a login.
        assert!(!link_app(&mut vault, id, link("  ", "x")).unwrap());
        assert!(!link_app(&mut vault, note, link("com.instagram.android", "")).unwrap());
        assert!(vault.entry(note).unwrap().overview.apps.is_empty());
        assert!(link_app(&mut vault, ItemId::generate().unwrap(), link("a.b", "")).is_err());
    }

    #[test]
    fn old_items_have_no_apps() {
        let json = serde_json::to_string(&login("x", "https://x.com")).unwrap();
        assert!(!json.contains("apps"));
        let back: Overview = serde_json::from_str(&json).unwrap();
        assert!(back.apps.is_empty());
    }
}
