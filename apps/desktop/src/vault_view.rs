// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! The open vault: sidebar, item list, details, authenticator grid and generator.

use keycove_i18n::{t, tr};
use crate::editor::{Editor, EditorEvent};
use crate::generator_view::GeneratorView;
use crate::store::Settings;
use crate::theme::{
    self, accent, accent_text, DIM, LINK, MONO, MUTE, TEXT, WARN, icon, icon_button, monogram, one_line, panel,
    primary_button, well,
};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Subscription, Window, div, uniform_list};
use crate::theme::rgb;
use crate::theme::px;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_component::scroll::{ScrollableElement, Scrollbar};
use keycove_core::listing::{self, CardFilter, Query, Sort};
use keycove_core::look;
use keycove_core::organize::SiteSort;
use keycove_core::detail::{self, Panel};
use keycove_core::model::{BackupCode, Details, ItemKind};
use keycove_core::totp::{Totp, group_code, unix_seconds};
use keycove_core::vault::UnlockedVault;
use keycove_core::{ItemId, SecretString};
use std::time::{Duration, Instant};

mod agent_settings;
mod appearance;
mod audit_page;
pub(crate) use audit_page::thousands;
mod backup_page;
mod capture_page;
mod cert_rows;
mod emails_page;
mod generator_prefs;
mod custom_rows;
pub(crate) mod file_rows;
mod file_preview;
mod pdf_view;
mod bridge_api;
mod cloud_sync;
mod credits_page;
mod danger_zone;
mod look_sync;
mod editor_modal;
mod linking;
mod live_code;
mod organizing;
mod reorder;
mod item_pick;
mod profiles_page;
mod passwords;
mod protected;
mod quick_add;
pub mod quick_api;
mod quick_settings;
mod renewal_alerts;
mod save_offer;
mod totp_offer;
mod value_rows;
mod vault_conflict;
mod wifi_qr;
mod kit_page;
mod rotate_keys;
mod strength_page;
mod select;
mod start_screen;
pub(crate) mod onboarding;
mod settings_page;
mod support;
mod site_icons;
pub mod ssh_keys;

pub enum VaultEvent {
    /// Swap in the vault staged by `Vault::stage_replacement` (another vault from the synced account).
    Replace {
        vault_key: keycove_crypto::Key,
        /// `None` for a password-only vault.
        secret_key: Option<keycove_crypto::AccountSecretKey>,
    },
    /// Renew every key with these checked passwords (`rotate_keys`). Taken out once.
    RotateKeys(std::cell::RefCell<Option<RotateRequest>>),
    SwitchProfile(String),
    /// Ask for a new profile's name, then lock and set it up.
    AddProfile,
    /// From the About page (`crate::update`).
    CheckUpdates,
    InstallUpdate,
    /// Settings > Danger zone, confirmed: delete this computer's vault and its device keys.
    RemoveVault,
}

/// Passwords already checked against the vault.
pub struct RotateRequest {
    pub password: keycove_crypto::SecretBytes,
    /// Given when the vault has a protected section.
    pub section_password: Option<keycove_crypto::SecretBytes>,
}

impl gpui::EventEmitter<VaultEvent> for VaultView {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Category {
    All,
    Favorites,
    Kind(ItemKind),
    Authenticator,
    /// Items with the open tag (`organize.tag`) or a descendant.
    Tag,
    Archive,
    Trash,
    Generator,
    Audit,
    Emails,
    Settings,
}

pub struct VaultView {
    vault: Option<UnlockedVault>,
    /// Input of the last system AutoFill sync (see `sync_identities`).
    identity_fingerprint: Option<(usize, i64, usize)>,
    settings: Settings,
    category: Category,
    sort: Sort,
    card_filter: CardFilter,
    search: Entity<InputState>,
    selected: Option<ItemId>,
    /// Site whose logins the detail shows side by side.
    selected_site: Option<String>,
    site_sort_open: bool,
    /// Secrets of the selected item only; dropped and wiped when the selection changes.
    details: Option<(ItemId, Details)>,
    /// Read-only notes box so they can be selected. Created on first show, dropped with the details.
    notes_view: Option<Entity<InputState>>,
    /// Revealed 2FA backup codes, likewise.
    revealed: Option<(SharedString, Instant)>,
    authenticators: Vec<(ItemId, SharedString, SharedString, Totp)>,
    /// The open form has changes; closing it asks first.
    discard_ask: bool,
    /// Long list scroll, for its scrollbar.
    list_scroll: gpui::UniformListScrollHandle,
    /// Short list scroll (cards under headings, empty list).
    rows_scroll: gpui::ScrollHandle,
    live_codes: std::cell::RefCell<std::collections::HashMap<(ItemId, bool), Entity<live_code::LiveCode>>>,
    /// Linking panel shows every candidate, not just matches.
    link_open: bool,
    /// File whose Remove button awaits a second click.
    removing_file: Option<String>,
    /// Selected file item's preview; dropped with the details.
    file_preview: Option<file_preview::FilePreview>,
    /// The user hid the preview, so it doesn't reopen by itself.
    preview_dismissed: bool,
    /// Render PDFs with dark pages to match the app.
    pdf_dark: bool,
    /// Window for typing in a login sent from the browser.
    quick_add: Option<gpui::WindowHandle<gpui_component::Root>>,
    save_offer: Option<gpui::WindowHandle<gpui_component::Root>>,
    totp_offer: Option<gpui::WindowHandle<gpui_component::Root>>,
    totp_offer_view: Option<gpui::WeakEntity<totp_offer::TotpOffer>>,
    /// Backup codes copied on a site before its key appeared: (site, codes, when).
    pending_backup_codes: Option<(String, SecretString, Instant)>,
    /// Item a site's key was just stored with, for backup codes that may follow.
    recent_totp: Option<(String, ItemId, Instant)>,
    /// Hashes of 2FA keys offered since unlock, so redrawn pages ask only once.
    offered_totps: std::collections::HashSet<String>,
    editor: Option<Entity<Editor>>,
    generator: Entity<GeneratorView>,
    toast: Option<(SharedString, Instant)>,
    /// `crate::update::generation` last drawn.
    update_seen: u64,
    /// Toast counter, so each new toast plays its entrance.
    toast_serial: usize,
    /// Vault file has fewer changes than this device last saw: (then, now). Shown until dismissed.
    older_vault: Option<crate::rollback::Notice>,
    /// Bumped on page change so the new rows animate in.
    view_epoch: usize,
    /// Rows animate only just after an epoch change, not when scrolled into view later.
    epoch_at: Instant,
    settings_page: settings_page::State,
    site_icons: site_icons::State,
    audit_page: audit_page::State,
    emails_page: emails_page::State,
    cloud: cloud_sync::State,
    danger: danger_zone::State,
    backup: backup_page::State,
    protected: protected::State,
    /// Screenshot protection, while an Off choice awaits confirmation.
    capture: capture_page::State,
    organize: organizing::State,
    /// Per-tag sort and rows being dragged into a tag's custom order.
    reorder: reorder::State,
    profiles_page: profiles_page::State,
    /// Input of the last renewal notification plan.
    renewal_plan: Option<renewal_alerts::Plan>,
    /// First-run steps after setup (`onboarding`); drawn instead of the vault until done or skipped.
    onboarding: Option<onboarding::Step>,
    _subscriptions: Vec<Subscription>,
}

impl VaultView {
    pub fn new(vault: UnlockedVault, mut settings: Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search sites, users, notes…")));
        crate::platform::set_clipboard_seconds(settings.clipboard_seconds);
        let generator = cx.new(|cx| GeneratorView::new(settings.clipboard_seconds, window, cx));
        let mut subscriptions = vec![cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.organize.search_folded.clear();
                this.select_first_visible(cx);
                cx.notify();
            }
        })];
        subscriptions.push(cx.subscribe_in(&generator, window, |this, _, event, window, cx| this.generator_event(event, window, cx)));
        // Esc cancels row drags wherever focus is (the dragged row may have scrolled away).
        let view = cx.weak_entity();
        subscriptions.push(cx.intercept_keystrokes(move |event, window, cx| {
            if event.keystroke.key == "escape" && view.update(cx, |this, cx| this.cancel_reorder(window, cx)).unwrap_or(false) {
                cx.stop_propagation();
            }
        }));
        let (settings_page, page_subscriptions) = settings_page::State::new(window, cx);
        subscriptions.extend(page_subscriptions);
        let (backup, backup_subscription) = backup_page::State::new(window, cx);
        subscriptions.push(backup_subscription);
        let (protected, protected_subscriptions) = protected::State::new(window, cx);
        subscriptions.extend(protected_subscriptions);
        let (capture, capture_subscription) = capture_page::State::new(window, cx);
        subscriptions.push(capture_subscription);
        // Apply the device-local capture allowance, if the vault sealed one, to every window.
        crate::capture::load(&vault);
        crate::platform::apply_capture_protection(window);
        crate::capture::reapply(cx);
        let device_key = vault.device_files_key().ok();
        if let Some(key) = &device_key {
            crate::store::load_places(&mut settings, key);
        }
        let mut view = Self {
            identity_fingerprint: None,
            vault: Some(vault),
            settings,
            category: Category::All,
            sort: Sort::Used,
            card_filter: CardFilter::All,
            search,
            selected: None,
            selected_site: None,
            site_sort_open: false,
            details: None,
            notes_view: None,
            revealed: None,
            authenticators: Vec::new(),
            live_codes: Default::default(),
            discard_ask: false,
            list_scroll: gpui::UniformListScrollHandle::new(),
            rows_scroll: gpui::ScrollHandle::new(),
            link_open: false,
            removing_file: None,
            file_preview: None,
            preview_dismissed: false,
            pdf_dark: true,
            quick_add: None,
            save_offer: None,
            totp_offer: None,
            totp_offer_view: None,
            pending_backup_codes: None,
            recent_totp: None,
            offered_totps: Default::default(),
            editor: None,
            generator,
            toast: None,
            update_seen: 0,
            toast_serial: 0,
            older_vault: None,
            view_epoch: 0,
            epoch_at: Instant::now(),
            settings_page,
            site_icons: site_icons::State::default(),
            audit_page: audit_page::State::default(),
            emails_page: emails_page::State::default(),
            cloud: cloud_sync::State::load(device_key),
            danger: danger_zone::State::default(),
            backup,
            protected,
            capture,
            organize: Default::default(),
            reorder: Default::default(),
            profiles_page: Default::default(),
            renewal_plan: None,
            onboarding: None,
            _subscriptions: subscriptions,
        };
        // User-chosen start list (`start_screen`), All by default.
        view.open_start(cx);
        view.refresh_generator(cx);
        view.move_never_save_into_vault(cx);
        view.check_hello(cx);
        view.fetch_missing_icons(cx);
        view
    }

    /// Debug: start on a given page (`otp`, `generator`, `card`, `edit`).
    #[cfg(debug_assertions)]
    pub fn show_page(&mut self, page: &str, window: &mut Window, cx: &mut Context<Self>) {
        match page {
            "otp" => self.set_category(Category::Authenticator, cx),
            "empty" => self.set_category(Category::Kind(ItemKind::Passkey), cx),
            "generator" => self.set_category(Category::Generator, cx),
            "card" => self.set_category(Category::Kind(ItemKind::Card), cx),
            "note" => self.set_category(Category::Kind(ItemKind::Note), cx),
            "files" => self.set_category(Category::Kind(ItemKind::Document), cx),
            "server" | "database" | "wallet" | "wallet-seed" | "wifi" | "wifi-qr" | "license" | "cert" | "cert-soon" | "apikey-json" | "other" | "edit-other" | "files-photo" | "view-photo" | "view-pdf" | "view-text" | "view-identity" | "ssh-pq" | "apps" | "edit-apps" | "edit-apps-form" => {
                let title = match page {
                    "apps" | "edit-apps" | "edit-apps-form" => "Discord",
                    "ssh-pq" => "Yedek sunucu (kuantum sonrası)",
                    "cert" => "keycove.test",
                    "apikey-json" => "keycove-demo · Google Cloud",
                    "other" | "edit-other" => "Spor salonu",
                    "files-photo" | "view-photo" => "Tapu fotoğrafı",
                    "view-pdf" => "Kira sözleşmesi",
                    "view-text" => "Modem notları",
                    "view-identity" => "Ev adresi",
                    "cert-soon" => "rsa.keycove.test",
                    "server" => "Prod web sunucusu",
                    "database" => "Müşteri veritabanı",
                    "wifi" | "wifi-qr" => "Ev",
                    "license" => "Sublime Text",
                    _ => "Ledger · Bitcoin",
                };
                let found = self.vault().entries().iter().find(|entry| entry.overview.title == title).map(|entry| entry.id);
                if let Some(id) = found {
                    let kind = self.vault().entry(id).map(|entry| entry.overview.kind);
                    if let Some(kind) = kind {
                        self.set_category(Category::Kind(kind), cx);
                    }
                    self.select(Some(id), cx);
                }
                if page == "wallet-seed" {
                    self.revealed = Some(("value.seed".into(), Instant::now()));
                }
                if page == "wifi-qr" {
                    self.revealed = Some(("wifi-qr".into(), Instant::now()));
                }
                if page == "edit-other" || page.starts_with("edit-apps") {
                    self.open_editor(found, window, cx);
                }
                if page == "edit-apps-form"
                    && let Some(editor) = self.editor.clone()
                {
                    editor.update(cx, |editor, cx| editor.demo_app_form(window, cx));
                }
            }
            "new-server" | "new-ssh" | "new-wallet" | "new-cert" | "new-other" => {
                let kind = match page {
                    "new-server" => ItemKind::Server,
                    "new-ssh" => ItemKind::SshKey,
                    "new-cert" => ItemKind::Certificate,
                    "new-other" => ItemKind::Other,
                    _ => ItemKind::Wallet,
                };
                self.set_category(Category::Kind(kind), cx);
                self.open_editor(None, window, cx);
            }
            "loginnote" => {
                let found = self.vault().entries().iter().find(|entry| entry.overview.title == "AWS Console").map(|entry| entry.id);
                self.select(found, cx);
            }
            "cardback" => {
                self.set_category(Category::Kind(ItemKind::Card), cx);
                self.revealed = Some(("card.cvv".into(), Instant::now()));
            }
            "reveal" => {
                self.revealed = Some(("password".into(), Instant::now()));
            }
            "edit" => self.open_editor(self.selected, window, cx),
            "discard" => {
                self.open_editor(self.selected, window, cx);
                self.discard_ask = true;
            }
            "cardexpired" => {
                self.set_category(Category::Kind(ItemKind::Card), cx);
                let found = self.vault().entries().iter().find(|entry| entry.overview.title == "Eski Maximum").map(|entry| entry.id);
                self.select(found, cx);
            }
            "cardvirtual" => {
                self.set_category(Category::Kind(ItemKind::Card), cx);
                self.card_filter = CardFilter::Virtual;
                self.select_first_visible(cx);
            }
            "newcard" => {
                self.set_category(Category::Kind(ItemKind::Card), cx);
                self.open_editor(None, window, cx);
            }
            "saveoffer" => {
                use keycove_core::SecretString;
                let (user, password) = (SecretString::new("alperen@example.com"), SecretString::new("x7#Kp!2mQv9_Lw4z"));
                self.offer_save("https://console.ca.ovhcloud.com/login".into(), user, password, crate::demo::icon(), false, cx);
            }
            "totpoffer" | "totpoffer-new" => {
                let (url, uri) = if page == "totpoffer" {
                    ("https://github.com/settings/two_factor_authentication/setup/intro", "otpauth://totp/GitHub:xacnio?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=GitHub")
                } else {
                    ("https://panel.example.net/account/security", "otpauth://totp/Example%20Panel:alperen%40example.com?secret=JBSWY3DPEHPK3PXPJBSWY3DP&issuer=Example%20Panel")
                };
                if page == "totpoffer-new" {
                    let codes = SecretString::new("1234 5678\n2345 6789\n3456 7890\n4567 8901\n5678 9012");
                    self.pending_backup_codes = Some(("https://example.net".into(), codes, Instant::now()));
                }
                if let Ok(totp) = Totp::from_uri(uri) {
                    self.offer_totp(url.into(), totp, crate::demo::icon_named("dark"), cx);
                }
            }
            "backupoffer" => {
                let github = self.vault().entries().iter().find(|entry| entry.overview.title == "GitHub").map(|entry| entry.id);
                if let Some(id) = github {
                    self.recent_totp = Some(("https://github.com".into(), id, Instant::now()));
                    let codes = SecretString::new("a1b2c-3d4e5\nf6a7b-8c9d0\n1a2b3-c4d5e\n6f7a8-b9c0d");
                    self.receive_backup_codes("https://github.com/settings/two_factor_authentication/setup/intro", codes, cx);
                }
            }
            "codes" | "codesreveal" => {
                let github = self.vault().entries().iter().find(|entry| entry.overview.title == "GitHub").map(|entry| entry.id);
                if let Some(id) = github {
                    let codes = SecretString::new("a1b2c-3d4e5\nf6a7b-8c9d0\n1a2b3-c4d5e\n6f7a8-b9c0d\ne1f2a-3b4c5");
                    let _ = self.save_backup_codes(id, None, codes, cx);
                    self.select(Some(id), cx);
                    if let Some(vault) = self.vault.as_mut()
                        && let Ok(mut details) = vault.details(id)
                        && let Some(entry) = vault.entry(id)
                    {
                        let overview = entry.overview.clone();
                        details.backup_codes[1].used_at = Some(keycove_core::now_ms() - 26 * 3600 * 1000);
                        let _ = vault.update(id, overview, Some(&details));
                    }
                    self.select(Some(id), cx);
                    if page == "codesreveal" {
                        self.revealed = Some(("backup_codes".into(), Instant::now()));
                    }
                }
            }
            "icons" => {
                // Stand-ins for browser-sent icons.
                for (title, name) in [("GitHub", "dark"), ("Discord", "blurple"), ("Google", "quad"), ("Apple ID", "dark")] {
                    let found = self.vault().entries().iter().find(|entry| entry.overview.title == title).map(|entry| entry.id);
                    if let (Some(id), Some(icon)) = (found, crate::demo::icon_named(name)) {
                        self.give_icon(id, &icon, true, cx);
                    }
                }
                self.set_category(Category::Kind(ItemKind::Login), cx);
            }
            "newlogin" | "newlogin-url" | "newlogin-plain" => {
                let _ = self.new_login_from_browser("https://console.ca.ovhcloud.com/manager", None, cx);
            }
            "link" | "linkall" => {
                let found = self.vault().entries().iter().find(|entry| entry.overview.kind == ItemKind::Authenticator);
                if let Some(id) = found.map(|entry| entry.id) {
                    self.select(Some(id), cx);
                    self.link_open = page == "linkall";
                }
            }
            "linkdone" => {
                let ids: Vec<_> = self.vault().entries().iter().map(|entry| (entry.id, entry.overview.title.clone())).collect();
                let find = |title: &str| ids.iter().find(|(_, name)| name == title).map(|(id, _)| *id);
                if let (Some(login), Some(otp)) = (find("Apple ID"), find("Apple")) {
                    self.link(login, otp, cx);
                }
            }
            "section-locked" | "section-all" | "section-open" | "section-settings" | "section-new" => {
                if page != "section-new" {
                    self.demo_section(cx);
                }
                match page {
                    "section-locked" => {
                        self.lock_section(cx);
                        self.set_category(Category::Kind(ItemKind::Server), cx);
                    }
                    "section-all" => {
                        self.lock_section(cx);
                        self.set_category(Category::All, cx);
                    }
                    "section-open" => self.set_category(Category::Kind(ItemKind::Server), cx),
                    _ => {
                        self.set_category(Category::Settings, cx);
                        self.settings_page.section = settings_page::Section::Security;
                    }
                }
                self.toast = None;
            }
            "settings" => self.set_category(Category::Settings, cx),
            page if page.starts_with("capture") => self.demo_capture(page, window, cx),
            "conflict" | "conflict-keep" | "conflict-take" => self.demo_conflict(page, window, cx),
            page if page.starts_with("profiles") => self.demo_profiles(page, window, cx),
            // `search-github work`: words in any field, any order.
            page if page.starts_with("search-") => {
                let typed = page["search-".len()..].to_owned();
                self.search.update(cx, |field, cx| field.set_value(typed, window, cx));
                self.select_first_visible(cx);
            }
            "settings-key" | "settings-key-shown" => {
                self.set_category(Category::Settings, cx);
                self.settings_page.section = settings_page::Section::Security;
                if page == "settings-key-shown" {
                    self.revealed = Some(("secret-key".into(), Instant::now()));
                }
                let scroll = self.settings_page.scroll.clone();
                cx.spawn(async move |_, cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(600)).await;
                    scroll.scroll_to_bottom();
                    let _ = cx.update(|cx| cx.refresh_windows());
                })
                .detach();
            }
            "settings-about" | "settings-about-mid" | "settings-about-end" | "settings-about-list" => {
                self.set_category(Category::Settings, cx);
                self.settings_page.section = settings_page::Section::About;
                self.settings_page.credits_open = page == "settings-about-list";
                if page != "settings-about" {
                    let scroll = self.settings_page.scroll.clone();
                    let to_licenses = page != "settings-about-mid";
                    cx.spawn(async move |_, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(600)).await;
                        if to_licenses {
                            scroll.scroll_to_bottom();
                        } else {
                            scroll.set_offset(gpui::point(px(0.), px(-560.)));
                        }
                        let _ = cx.update(|cx| cx.refresh_windows());
                    })
                    .detach();
                }
            }
            "settings-report" => {
                self.set_category(Category::Settings, cx);
                self.settings_page.section = settings_page::Section::About;
                self.settings_page.report_open = true;
                let scroll = self.settings_page.scroll.clone();
                cx.spawn(async move |_, cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(600)).await;
                    scroll.set_offset(gpui::point(px(0.), px(-260.)));
                    let _ = cx.update(|cx| cx.refresh_windows());
                })
                .detach();
            }
            "settings-browsers" => {
                self.set_category(Category::Settings, cx);
                self.settings_page.section = settings_page::Section::Browser;
                // The ones installed here show their own icons, the last one is gone.
                for (name, program) in [
                    ("Google Chrome", r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
                    ("Microsoft Edge", r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
                    ("Brave", r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe"),
                    ("Vivaldi", ""),
                ] {
                    let browser = keycove_bridge::browser::Browser {
                        name: name.into(),
                        program: program.into(),
                        signer: None,
                        verified: true,
                        key: name.into(),
                    };
                    let _ = crate::bridge::pair(name, &browser);
                }
            }
            "settings-look" => {
                self.set_category(Category::Settings, cx);
                self.settings_page.section = settings_page::Section::Appearance;
                theme::set_backdrop("photo:nebula");
                self.settings.backdrop = "photo:nebula".into();
                self.settings.picture_blur = 40;
                self.settings.picture_dim = 30;
                theme::set_picture_look(40, 30);
            }
            "settings-ssh" => {
                self.settings.hidden_nav.retain(|id| id != "ssh_key");
                self.set_category(Category::Settings, cx);
                self.settings_page.section = settings_page::Section::Security;
                // Once laid out, scroll to the agent block.
                let scroll = self.settings_page.scroll.clone();
                cx.spawn(async move |_, cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(600)).await;
                    scroll.scroll_to_bottom();
                    let _ = cx.update(|cx| cx.refresh_windows());
                })
                .detach();
            }
            page if page.starts_with("settings=") => {
                self.set_category(Category::Settings, cx);
                if let Some(section) = settings_page::Section::from_id(&page["settings=".len()..]) {
                    self.settings_page.section = section;
                }
            }
            "audit" => self.set_category(Category::Audit, cx),
            "item" => {
                let found = self.vault().entries().iter().find(|entry| entry.overview.title == "GitHub").map(|entry| entry.id);
                self.select(found, cx);
            }
            "organize-start" => {
                self.demo_organize(page, window, cx);
                self.demo_start_screen(cx);
            }
            page if page.starts_with("organize-order") => self.demo_order(page, window, cx),
            page if page.starts_with("organize") => self.demo_organize(page, window, cx),
            "site" => {
                // The site with the most logins, as cards.
                let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
                let ids: Vec<ItemId> = self.vault().entries().iter().map(|entry| entry.id).collect();
                for id in ids {
                    if let Some(site) = self.site_of(id) {
                        *counts.entry(site).or_default() += 1;
                    }
                }
                if let Some((site, _)) = counts.into_iter().max_by_key(|(_, count)| *count) {
                    self.open_site(site, cx);
                }
            }
            page if page.starts_with("audit-") => {
                self.set_category(Category::Audit, cx);
                let open = page.strip_prefix("audit-").filter(|open| *open != "checked");
                self.demo_audit(open, cx);
            }
            "emails" | "emails-breached" => {
                self.set_category(Category::Emails, cx);
                if page == "emails-breached" {
                    self.demo_email_results();
                }
            }
            page if page.starts_with("import=") => {
                self.set_category(Category::Settings, cx);
                self.load_import(page["import=".len()..].into(), cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// Debug: a protected section with the password "bolumdemo1".
    #[cfg(debug_assertions)]
    fn demo_section(&mut self, cx: &mut Context<Self>) {
        let Some(secret_key) = crate::store::load_secret_key() else {
            return;
        };
        let password = keycove_crypto::SecretBytes::from_slice(b"bolumdemo1");
        if let (Ok(password), Some(vault)) =
            (keycove_core::vault::SectionPassword::new(&password, &secret_key), self.vault.as_mut())
        {
            let _ = vault.create_section(&password);
        }
        self.select_first_visible(cx);
    }

    pub fn take_vault(&mut self, cx: &mut Context<Self>) -> Option<UnlockedVault> {
        self.flush_cloud(cx);
        self.take_replaced_vault(cx)
    }

    /// For a vault about to be replaced: nothing of it is uploaded any more.
    pub fn take_replaced_vault(&mut self, cx: &mut Context<Self>) -> Option<UnlockedVault> {
        self.details = None;
        self.close_preview(cx);
        self.notes_view = None;
        self.authenticators.clear();
        self.editor = None;
        self.settings_page.clear(cx);
        self.backup.clear(cx);
        self.protected.clear(cx);
        self.capture.clear(cx);
        self.forget_audit();
        self.forget_emails();
        self.generator.update(cx, |generator, cx| generator.forget_prefs(cx));
        self.vault.take()
    }

    /// Called every second by the root view.
    pub fn tick(&mut self, cx: &mut Context<Self>) {
        if let Some((_, since)) = self.revealed
            && since.elapsed() > Duration::from_secs(u64::from(self.settings.reveal_seconds)) {
                self.revealed = None;
            }
        if let Some((_, since)) = &self.toast
            && since.elapsed() > TOAST_LIFE {
                self.toast = None;
            }
        let update = crate::update::generation();
        if update != self.update_seen {
            self.update_seen = update;
            cx.notify();
        }
        self.cloud_tick(cx);
        self.section_tick(cx);
        self.capture_tick(cx);
        self.remember_state();
        self.plan_renewal_alerts();
        cx.notify();
    }

    /// Keeps the rollback mark up with changes: the session may end without a lock.
    pub fn remember_state(&self) {
        if let Some(vault) = &self.vault {
            crate::rollback::remember_changes(vault);
        }
    }

    /// macOS: hands logins, passkeys and codes to system AutoFill when the vault changed.
    pub fn sync_identities(&mut self) {
        if !cfg!(target_os = "macos") {
            return;
        }
        let Some(vault) = self.vault.as_ref() else { return };
        let fingerprint = crate::identity_store::fingerprint(vault);
        if self.identity_fingerprint == Some(fingerprint) {
            return;
        }
        self.identity_fingerprint = Some(fingerprint);
        crate::identity_store::replace(keycove_core::matching::system_identities(vault));
    }

    fn vault(&self) -> &UnlockedVault {
        self.vault.as_ref().expect("vault is open while the view exists")
    }

    fn query(&self, cx: &Context<Self>) -> String {
        self.search.read(cx).value().trim().to_lowercase()
    }

    /// Tools and settings pages keep the whole vault behind them.
    fn list_category(&self, category: Category) -> listing::Category {
        match category {
            Category::All | Category::Generator | Category::Audit | Category::Emails | Category::Settings => listing::Category::All,
            Category::Favorites => listing::Category::Favorites,
            Category::Kind(kind) => listing::Category::Kind(kind),
            Category::Authenticator => listing::Category::Authenticator,
            Category::Tag => listing::Category::Tag(self.organize.tag.clone().unwrap_or_default()),
            Category::Archive => listing::Category::Archive,
            Category::Trash => listing::Category::Trash,
        }
    }

    /// Listed items in order (`keycove_core::listing`, as on the phones). Locked-section items
    /// have no title; that page asks for the password.
    fn visible(&self, cx: &Context<Self>) -> Vec<ItemId> {
        let Some(vault) = self.vault.as_ref() else {
            return Vec::new();
        };
        if self.category == Category::Tag && self.organize.tag.is_none() {
            return Vec::new();
        }
        let query = Query::parse(&self.query(cx));
        listing::list_vault(vault, &self.list_category(self.category), &query, self.list_sort(), self.card_filter)
    }

    /// All category counts and the tag tree, in one pass per frame for the sidebar.
    fn counts(&self) -> listing::Counts {
        self.vault.as_ref().map(listing::vault_counts).unwrap_or_default()
    }

    /// Locked-section items count only under their own kind.
    fn count_in(&self, counts: &listing::Counts, category: Category) -> usize {
        let listed = counts.of(&self.list_category(category));
        match category {
            Category::Kind(kind) => listed + counts.locked_of(kind),
            _ => listed,
        }
    }

    fn select_first_visible(&mut self, cx: &mut Context<Self>) {
        // An open site stays open while the list still shows its logins.
        if let Some(site) = self.selected_site.clone() {
            if self.visible(cx).iter().any(|id| self.site_of(*id).as_deref() == Some(site.as_str())) {
                return;
            }
            self.selected_site = None;
        }
        let first = self.visible(cx).first().copied();
        if self.selected.is_none_or(|id| !self.visible(cx).contains(&id)) {
            // Select the first row as a click would (a login opens its site). An open form stays.
            if self.groups_sites()
                && let Some(site) = first.and_then(|id| self.site_of(id))
            {
                self.select(None, cx);
                self.selected_site = Some(site);
                cx.notify();
                return;
            }
            self.select(first, cx);
        }
    }

    fn select(&mut self, id: Option<ItemId>, cx: &mut Context<Self>) {
        // A login of the open site keeps the site (its detail links back); anything else leaves it.
        if let Some(id) = id
            && self.selected_site.is_some()
            && self.site_of(id) != self.selected_site
        {
            self.selected_site = None;
        }
        self.revealed = None;
        self.details = None;
        self.notes_view = None;
        self.link_open = false;
        self.removing_file = None;
        self.close_preview(cx);
        self.preview_dismissed = false;
        self.selected = id;
        if let Some(id) = id {
            match self.vault().details(id) {
                Ok(details) => self.details = Some((id, details)),
                Err(error) => self.notify_toast(tr!("Couldn’t open item: {error}", error), cx),
            }
        }
        cx.notify();
    }

    /// A list click: replaces an open form, like a category change. Not in `select`, which sync and
    /// save also call mid-edit. A login with a site opens the site, even as its only account.
    fn pick(&mut self, id: ItemId, cx: &mut Context<Self>) {
        self.editor = None;
        if self.groups_sites()
            && let Some(site) = self.site_of(id)
        {
            self.open_site(site, cx);
            return;
        }
        self.select(Some(id), cx);
    }

    /// Trash and archive list items individually for one-by-one restore. Off in appearance settings.
    fn groups_sites(&self) -> bool {
        self.settings.group_sites && !matches!(self.category, Category::Trash | Category::Archive)
    }

    /// List id, for the site groups opened in it.
    fn list_key(&self) -> String {
        match self.category {
            Category::Kind(kind) => format!("kind:{}", crate::item_kinds::id(kind)),
            Category::Tag => format!("tag:{}", keycove_core::organize::tag_key(self.organize.tag.as_deref().unwrap_or_default())),
            Category::Favorites => "favorites".into(),
            _ => "all".into(),
        }
    }

    /// Open as toggled in this list; while searching, groups with matches start open.
    fn site_open(&self, site: &str, cx: &Context<Self>) -> bool {
        if !self.query(cx).is_empty() {
            return !self.organize.search_folded.contains(site);
        }
        self.organize.open_sites.get(&self.list_key()).is_some_and(|open| open.contains(site))
    }

    /// `open`: `None` toggles.
    fn set_site_open(&mut self, site: &str, open: Option<bool>, cx: &mut Context<Self>) {
        let open = open.unwrap_or_else(|| !self.site_open(site, cx));
        if !self.query(cx).is_empty() {
            if open {
                self.organize.search_folded.remove(site);
            } else {
                self.organize.search_folded.insert(site.to_owned());
            }
        } else {
            let sites = self.organize.open_sites.entry(self.list_key()).or_default();
            if open {
                sites.insert(site.to_owned());
            } else {
                sites.remove(site);
            }
        }
        cx.notify();
    }

    fn set_category(&mut self, category: Category, cx: &mut Context<Self>) {
        // Leaving the generator drops the tried password and closes its sheet.
        if self.category == Category::Generator && category != Category::Generator {
            self.generator.update(cx, |generator, cx| generator.page_hidden(cx));
        }
        self.category = category;
        self.organize.marked.clear();
        self.organize.choosing = false;
        self.organize.add_menu = false;
        self.view_epoch += 1;
        self.epoch_at = Instant::now();
        self.editor = None;
        self.authenticators.clear();
        if category == Category::Authenticator {
            self.load_authenticators(cx);
        }
        // Audit results (breach checks included) stay until the vault locks.
        if category == Category::Audit {
            self.run_audit(cx);
        }
        if category == Category::Emails {
            self.load_emails(cx);
        }
        // The history drops what expired while away.
        if category == Category::Generator {
            self.refresh_generator(cx);
        }
        self.selected = None;
        self.selected_site = None;
        // Tool pages show no item: one opened behind them would only keep its secrets around.
        if !matches!(category, Category::Generator | Category::Audit | Category::Emails | Category::Settings) {
            self.select_first_visible(cx);
        }
        self.note_place();
        cx.notify();
    }

    fn load_authenticators(&mut self, cx: &mut Context<Self>) {
        let ids = self.visible(cx);
        let vault = self.vault();
        self.authenticators = ids
            .into_iter()
            .filter_map(|id| {
                let entry = vault.entry(id)?;
                let totp = vault.details(id).ok()?.totp.take()?;
                Some((
                    id,
                    entry.overview.title.clone().into(),
                    entry.overview.subtitle.clone().into(),
                    totp,
                ))
            })
            .collect();
    }

    /// The vault file isn't the one this device last saw (see `rollback.rs`).
    pub fn warn_older_vault(&mut self, notice: crate::rollback::Notice, cx: &mut Context<Self>) {
        use crate::rollback::Notice;
        self.older_vault = Some(notice);
        self.settings_page.section = settings_page::Section::Security;
        let text = match notice {
            Notice::Older { .. } => t("This vault is older than the last time you opened it here. See Settings › Security."),
            Notice::Changed => t("This vault was changed outside Keycove. See Settings › Security."),
            Notice::Unknown => t("Keycove can’t tell if this vault is the latest one. See Settings › Security."),
        };
        self.notify_toast(text, cx);
    }

    pub fn notify_toast(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.toast = Some((text.into(), Instant::now()));
        self.toast_serial += 1;
        cx.notify();
    }

    /// Copies a value and records the use quietly ("last changed" stays). Only secrets are wiped from
    /// the clipboard after the configured time.
    fn copy(&mut self, text: &str, what: &str, secret: bool, cx: &mut Context<Self>) {
        self.copy_for(self.selected, text, what, secret, cx);
    }

    fn copy_for(&mut self, id: Option<ItemId>, text: &str, what: &str, secret: bool, cx: &mut Context<Self>) {
        if let Some(id) = id
            && let Some(vault) = self.vault.as_mut()
        {
            let _ = vault.record_use(id);
        }
        if secret {
            if let Some(seconds) = self.copy_and_clear(text, cx) {
                self.notify_toast(tr!("{what} copied · Clipboard clears in {seconds} sec", what, seconds), cx);
            }
        } else {
            self.copy_public(text, what, cx);
        }
    }

    /// Non-secret text that is not an item value (a command, an address); never wiped.
    fn copy_public(&mut self, text: &str, what: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_owned()));
        self.notify_toast(tr!("{what} copied", what), cx);
    }

    /// Copies the value under `key` (see [`Self::secret_text`]), wiped later if secret.
    fn copy_value(&mut self, key: &str, what: &str, cx: &mut Context<Self>) {
        if let Some((text, secret)) = self.copy_text(key) {
            self.copy(text.expose(), what, secret, cx);
        }
    }

    /// Opens the row's link (`detail::Row::action_uri`), read at click time like a copy.
    fn open_row(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(uri) = self.detail_row(key).and_then(|row| row.action_uri.clone()) {
            cx.open_url(&uri);
        }
    }

    /// Copies with clipboard protections and schedules the wipe. Returns the delay; says so itself when nothing was copied.
    fn copy_and_clear(&mut self, text: &str, cx: &mut Context<Self>) -> Option<u32> {
        let Some(token) = crate::platform::copy_secret(text, cx) else {
            self.notify_toast(t("Couldn’t copy: another program is using the clipboard. Try again."), cx);
            return None;
        };
        let seconds = self.settings.clipboard_seconds;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(u64::from(seconds))).await;
            let cleared = cx.update(|cx| crate::platform::clear_clipboard_if_unchanged(token, cx)).unwrap_or(false);
            if cleared {
                let _ = this.update(cx, |this, cx| this.clipboard_cleared(cx));
            }
        })
        .detach();
        Some(seconds)
    }

    /// Called only when the secret was still on the clipboard.
    pub(crate) fn clipboard_cleared(&mut self, cx: &mut Context<Self>) {
        self.notify_toast(t("Clipboard cleared"), cx);
    }

    /// Copy requested by the browser extension (2FA code or generated password).
    pub(super) fn copy_from_browser(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(seconds) = self.copy_and_clear(text, cx) {
            self.notify_toast(tr!("Copied from browser · Clipboard clears in {seconds} sec", seconds), cx);
        }
    }

    fn open_editor(&mut self, id: Option<ItemId>, window: &mut Window, cx: &mut Context<Self>) {
        // Editing opens the item's own form; kind comes from the item, not the list.
        if let Some(id) = id {
            let kind = self.vault().entry(id).map(|entry| entry.overview.kind).unwrap_or(ItemKind::Login);
            self.open_editor_for(Some(id), kind, window, cx);
            return;
        }
        // A new file is picked from disk; no form.
        if self.category == Category::Kind(ItemKind::Document) {
            self.pick_new_files(window, cx);
            return;
        }
        // A kind's own list opens its form directly; elsewhere the kind grid asks first.
        let kind = match self.category {
            Category::Kind(kind) => Some(kind),
            Category::Authenticator => Some(ItemKind::Authenticator),
            _ => None,
        };
        if let Some(kind) = kind.filter(|kind| crate::item_kinds::ADDABLE.contains(kind)) {
            self.open_editor_for(None, kind, window, cx);
            return;
        }
        self.open_editor_for(None, ItemKind::Login, window, cx);
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, _| editor.choose_kind());
        }
    }

    /// Sites with logins, most logins first, for a new login to join.
    fn site_choices(&self) -> Vec<crate::editor::SiteChoice> {
        let vault = self.vault();
        let logins: Vec<ItemId> = vault
            .entries()
            .iter()
            .filter(|entry| entry.overview.kind == ItemKind::Login && entry.overview.active())
            .map(|entry| entry.id)
            .collect();
        let mut sites: Vec<crate::editor::SiteChoice> = keycove_core::group_by_site(logins, |id| self.site_of(*id))
            .into_iter()
            .filter_map(|row| {
                let (site, members) = match row {
                    keycove_core::SiteRow::Site { site, members } => (site, members),
                    keycove_core::SiteRow::One(id) => (self.site_of(id)?, vec![id]),
                };
                // Named and addressed as `editor::prefill_for_site` would.
                members.iter().find_map(|id| vault.entry(*id)?.overview.urls.first())?;
                let prefilled = keycove_core::editor::prefill_for_site(&site, members.iter().filter_map(|id| Some(&vault.entry(*id)?.overview)));
                let url = prefilled.urls.first()?.clone();
                Some(crate::editor::SiteChoice { name: prefilled.title.clone(), count: members.len(), site, url })
            })
            .collect();
        sites.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.site.cmp(&b.site)));
        sites
    }

    /// New login prefilled with the site's name and address.
    fn add_to_site(&mut self, site: String, window: &mut Window, cx: &mut Context<Self>) {
        let members = self.site_members(&site, cx);
        let vault = self.vault();
        let prefilled = keycove_core::editor::prefill_for_site(&site, members.iter().filter_map(|id| Some(&vault.entry(*id)?.overview)));
        self.open_editor_for(None, ItemKind::Login, window, cx);
        if let Some(editor) = self.editor.clone() {
            editor.update(cx, |editor, cx| editor.prefill_site(&prefilled, window, cx));
        }
    }

    fn open_editor_for(&mut self, id: Option<ItemId>, kind: ItemKind, window: &mut Window, cx: &mut Context<Self>) {
        let existing = id.and_then(|id| {
            let vault = self.vault();
            Some((id, vault.entry(id)?.overview.clone(), vault.details(id).ok()?))
        });
        let hidden: Vec<ItemKind> = crate::item_kinds::ADDABLE
            .into_iter()
            .filter(|&kind| look::kind_hidden(Some(&self.settings.hidden_nav), kind))
            .collect();
        let sites = if id.is_none() { self.site_choices() } else { Vec::new() };
        let tags = self.tag_paths();
        let tag_looks = self.tag_looks();
        let templates = self.vault().generator_templates();
        // New items from a tag's list start with that tag.
        let preset: Vec<String> = if id.is_none() && self.category == Category::Tag { self.organize.tag.iter().cloned().collect() } else { Vec::new() };
        // From Favorites, as a favorite.
        let favorite = id.is_none() && self.category == Category::Favorites;
        let editor = cx.new(|cx| {
            let mut editor = Editor::new(existing, kind, window, cx);
            editor.hide_kinds(hidden);
            editor.offer_sites(sites);
            editor.offer_tags(tags);
            editor.offer_tag_looks(tag_looks);
            editor.offer_templates(templates);
            editor.preset_tags(preset);
            editor
        });
        self._subscriptions.push(cx.subscribe_in(&editor, window, move |this, editor, event, _, cx| {
            match event {
                EditorEvent::Cancel => this.close_editor(false, cx),
                EditorEvent::Save(id, overview, details) => {
                    let generated = editor.read(cx).used_generated(cx);
                    let mut overview = (**overview).clone();
                    let kind = overview.kind;
                    if favorite && id.is_none() {
                        overview.favorite = true;
                    }
                    if this.store(*id, overview, details, cx).is_some() {
                        this.remember_saved(kind, generated.as_ref(), cx);
                        this.editor = None;
                        this.discard_ask = false;
                    }
                }
            }
            cx.notify();
        }));
        self.editor = Some(editor);
        self.discard_ask = false;
        cx.notify();
    }

    /// Asks first if there are changes, unless `discard`.
    fn close_editor(&mut self, discard: bool, cx: &mut Context<Self>) {
        let dirty = self.editor.as_ref().is_some_and(|editor| editor.read(cx).is_dirty(cx));
        if dirty && !discard {
            self.discard_ask = true;
        } else {
            self.editor = None;
            self.discard_ask = false;
        }
        cx.notify();
    }

    /// Saves and selects the item. None when saving failed.
    fn store(
        &mut self,
        id: Option<ItemId>,
        overview: keycove_core::Overview,
        details: &std::cell::RefCell<Option<Details>>,
        cx: &mut Context<Self>,
    ) -> Option<ItemId> {
        let details = details.borrow_mut().take()?;
        let vault = self.vault.as_mut()?;
        let result = match id {
            Some(id) => vault.update(id, overview, Some(&details)).map(|()| id),
            None => vault.add(overview, &details),
        };
        match result {
            Ok(id) => {
                // A login without an icon borrows one from another login on its host.
                keycove_core::site_icons::borrow(vault, id);
                self.fetch_missing_icons(cx);
                self.search.update(cx, |_, _| {});
                if self.category == Category::Authenticator {
                    self.load_authenticators(cx);
                }
                self.select(Some(id), cx);
                self.notify_toast(t("Saved"), cx);
                Some(id)
            }
            Err(keycove_core::Error::SectionLocked) => {
                self.notify_toast(t("Couldn’t save. Unlock the protected section first"), cx);
                None
            }
            Err(error) => {
                self.notify_toast(tr!("Couldn’t save: {error}", error), cx);
                None
            }
        }
    }

    fn toggle_favorite(&mut self, id: ItemId, cx: &mut Context<Self>) {
        if let Some(vault) = self.vault.as_mut() {
            let _ = vault.edit_overview(id, |overview| overview.favorite = !overview.favorite);
        }
        cx.notify();
    }

    fn set_trashed(&mut self, id: ItemId, trashed: bool, cx: &mut Context<Self>) {
        if let Some(vault) = self.vault.as_mut() {
            let _ = vault.edit_overview(id, |overview| overview.trashed = trashed);
        }
        self.selected = None;
        self.select_first_visible(cx);
        self.notify_toast(if trashed { t("Moved to Trash") } else { t("Restored") }, cx);
    }

    /// Locked-section items wait, so they don't count.
    fn trash_has_items(&self) -> bool {
        self.vault().entries().iter().any(|entry| entry.overview.trashed && !entry.locked)
    }

    fn delete_forever(&mut self, id: ItemId, cx: &mut Context<Self>) {
        if let Some(vault) = self.vault.as_mut() {
            let _ = vault.delete(id);
        }
        self.selected = None;
        self.select_first_visible(cx);
        self.notify_toast(t("Permanently deleted"), cx);
    }
}

impl Render for VaultView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.settle_reorder(cx);
        if let Some(step) = self.onboarding {
            return self.render_onboarding(step, cx);
        }
        let page = |content: AnyElement| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .px(px(24.))
                .pt(px(20.))
                .pb(px(16.))
                .child(content)
                .into_any_element()
        };
        // Pages fade in; details and the editor rise into place.
        let epoch = self.view_epoch;
        let page = |content: AnyElement| {
            crate::motion::fade(div().flex_1().min_w_0().flex().child(page(content)), SharedString::from(format!("page-{epoch}")))
        };
        let detail_key: SharedString = match self.selected {
            Some(id) => format!("detail-{id}").into(),
            None => "detail-none".into(),
        };
        let main: AnyElement = match self.category {
            Category::Generator => page(self.generator.clone().into_any_element()),
            Category::Settings => page(self.render_settings(cx)),
            Category::Audit => page(self.render_audit(cx)),
            Category::Emails => page(self.render_emails(window, cx)),
            Category::Authenticator => page(self.render_authenticators(cx)),
            _ if self.section_locked_here() => page(self.render_section_lock(cx)),
            _ => div()
                .flex_1()
                .flex()
                .min_w_0()
                .child(self.render_list(cx))
                .child(crate::motion::enter(
                    // Spare room goes to the list first, up to its max, then to the detail.
                    div()
                        .flex_basis(px(DETAIL_WIDTH + 48.))
                        .flex_shrink()
                        .flex_grow()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .child(if self.marked_shown(cx).len() > 1 || (self.organize.choosing && !self.organize.marked.is_empty()) { self.render_bulk(cx) } else { self.render_detail(window, cx) }),
                    detail_key,
                    8.,
                ))
                .into_any_element(),
        };
        div()
            .relative()
            .size_full()
            .flex()
            .child(self.render_sidebar(cx))
            .child(div().flex_1().min_w_0().flex().child(main))
            .children(self.render_editor_modal(cx))
            .children(self.render_organize_ask(cx))
            .children(self.render_conflict(cx))
            .children(self.toast.as_ref().map(|(text, _)| {
                toast(text.clone(), SharedString::from(format!("toast-{}", self.toast_serial)))
            }))
    }
}

const TOAST_LIFE: Duration = Duration::from_millis(2600);

#[derive(Clone, Copy, PartialEq, Eq)]
enum NavGroup {
    Top,
    Categories,
    Technical,
    Tools,
}

/// Hideable sidebar entry. "All", trash and settings always stay.
struct NavEntry {
    id: &'static str,
    glyph: &'static str,
    label: &'static str,
    category: Category,
    group: NavGroup,
    counted: bool,
}

impl NavEntry {
    /// Kinds go through `look::kind_hidden` (knows the phones' ids too); others by their own id.
    fn hidden(&self, hidden: &[String]) -> bool {
        match self.category {
            Category::Kind(kind) => look::kind_hidden(Some(hidden), kind),
            Category::Authenticator => look::kind_hidden(Some(hidden), ItemKind::Authenticator),
            _ => hidden.iter().any(|id| id == self.id),
        }
    }
}

fn nav_entries() -> Vec<NavEntry> {
    let entry = |id, glyph, label, category, group| NavEntry { id, glyph, label, category, group, counted: true };
    let mut entries = vec![entry("fav", "Star", t("Favorites"), Category::Favorites, NavGroup::Top)];
    // Shared category order (`keycove_core::listing`).
    for category in listing::everyday_order() {
        entries.push(match category {
            listing::Category::Authenticator => entry("otp", "Clock", t("Authenticator"), Category::Authenticator, NavGroup::Categories),
            listing::Category::Kind(kind) => {
                let (id, glyph, label) = match kind {
                    ItemKind::Login => ("login", "User", t("Logins")),
                    ItemKind::Passkey => ("passkey", "Passkey", "Passkey"),
                    ItemKind::Card => ("card", "Card", t("Cards")),
                    ItemKind::Identity => ("identity", "Identity", t("Identities")),
                    ItemKind::Note => ("note", "Note", t("Notes")),
                    ItemKind::Document => ("document", "File", t("Files")),
                    ItemKind::Other => ("other", "Tag", t("Other")),
                    kind => (crate::item_kinds::id(kind), crate::item_kinds::glyph(kind), crate::item_kinds::plural(kind)),
                };
                entry(id, glyph, label, Category::Kind(kind), NavGroup::Categories)
            }
            _ => continue,
        });
    }
    for category in listing::technical_order() {
        let listing::Category::Kind(kind) = category else { continue };
        entries.push(entry(
            crate::item_kinds::id(kind),
            crate::item_kinds::glyph(kind),
            crate::item_kinds::plural(kind),
            Category::Kind(kind),
            NavGroup::Technical,
        ));
    }
    entries.push(NavEntry { counted: false, ..entry("generator", "Sparkle", t("Generator"), Category::Generator, NavGroup::Tools) });
    entries.push(NavEntry { counted: false, ..entry("audit", "ShieldCheck", t("Security audit"), Category::Audit, NavGroup::Tools) });
    entries.push(NavEntry { counted: false, ..entry("emails", "Mail", t("Email addresses"), Category::Emails, NavGroup::Tools) });
    entries
}

/// Sidebar width, panel and margin together.
const SIDEBAR: f32 = 248.;
/// Detail width before the list takes spare room; grows past the list's max.
const DETAIL_WIDTH: f32 = 760.;
/// List min and max widths; it takes spare room up to `LIST_MAX`.
const LIST_MIN: f32 = 290.;
const LIST_MAX: f32 = 480.;

fn page_title(title: impl Into<SharedString>, count: Option<usize>) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(title.into()))
        .children(count.map(|count| {
            div()
                .font_family(MONO)
                .text_size(px(11.))
                .text_color(rgb(MUTE))
                .child(count.to_string())
        }))
}

impl VaultView {
    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let group = |label: &'static str| {
            div()
                .px(px(12.))
                .pt(px(16.))
                .pb(px(6.))
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(MUTE))
                .child(label)
        };
        let technical_heading = self.section_group(group(t("Technical")), cx);
        let counts = self.counts();
        let tag_rows = self.tag_rows(&counts.tags, cx);
        let tags_heading = self.tags_heading(group(t("Tags")), cx);
        let profile = self.render_sidebar_profile(cx);
        let nav = |id: &'static str, glyph: &'static str, label: &'static str, category: Category, count: Option<usize>| {
            let on = self.category == category;
            // Prefixed: ids are only unique along ancestors, and a bare "trash" shared the detail pane's focus.
            theme::nav_row(SharedString::from(format!("nav-{id}")), glyph, label, on)
                .children(count.map(|count| {
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(if on { DIM } else { MUTE }))
                        .child(count.to_string())
                }))
                .on_click(cx.listener(move |this, _, _, cx| this.set_category(category, cx)))
        };
        // Visible entries; each group keeps its heading while it has any.
        let mut technical_heading = Some(technical_heading);
        let mut tag_rows = tag_rows;
        let mut tags_heading = Some(tags_heading);
        let mut rows: Vec<AnyElement> = Vec::new();
        let entries = nav_entries();
        for group_of in [NavGroup::Top, NavGroup::Categories, NavGroup::Technical, NavGroup::Tools] {
            let shown: Vec<_> = entries
                .iter()
                .filter(|entry| entry.group == group_of && !entry.hidden(&self.settings.hidden_nav))
                // Hide empty kinds if asked, except the open one so it never vanishes underfoot.
                .filter(|entry| {
                    !self.settings.hide_empty_kinds || !entry.counted || self.category == entry.category || self.count_in(&counts, entry.category) > 0
                })
                .collect();
            // Tags as a tree, between kinds and tools. The heading stays with no tags: its + makes the first.
            if group_of == NavGroup::Tools {
                rows.extend(tags_heading.take());
                rows.extend(std::mem::take(&mut tag_rows));
            }
            match group_of {
                NavGroup::Top => {}
                NavGroup::Categories if !shown.is_empty() => rows.push(group(t("Categories")).into_any_element()),
                NavGroup::Technical if !shown.is_empty() => rows.extend(technical_heading.take()),
                // Trash always exists, so Tools always has its heading.
                NavGroup::Tools => rows.push(group(t("Tools")).into_any_element()),
                _ => {}
            }
            for entry in shown {
                let count = entry.counted.then(|| self.count_in(&counts, entry.category));
                let row = nav(entry.id, entry.glyph, entry.label, entry.category, count);
                // Due reminder count on the audit entry, in red.
                let due = if entry.category == Category::Audit { self.renewals_due() } else { 0 };
                let row = row.when(due > 0, |row| {
                    row.child(
                        div()
                            .px(px(6.))
                            .rounded(px(8.))
                            .bg(theme::alpha(theme::DANGER, 0.18))
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme::DANGER))
                            .child(due.to_string()),
                    )
                });
                rows.push(row.into_any_element());
            }
        }
        // Floating panel inset from the window edges, with its own corners.
        div()
            .w(px(SIDEBAR - 12.))
            .ml(px(12.))
            .mt(px(12.))
            .mb(px(12.))
            .flex_shrink_0()
            .rounded(px(20.))
            .overflow_hidden()
            .backdrop_blur(px(theme::GLASS_BLUR))
            .bg(theme::chrome_fill())
            .border_1()
            .border_color(theme::edge())
            .flex()
            .flex_col()
            .children(profile)
            .child(
                div()
                    .id("sidebar-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(8.))
                    .pt(px(8.))
                    .pb(px(4.))
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(nav("all", "Grid", t("All"), Category::All, Some(self.count_in(&counts, Category::All))))
                    .children(rows)
                    .child(nav("archive", "Archive", t("Archive"), Category::Archive, Some(self.count_in(&counts, Category::Archive))))
                    .child(nav("trash", "Trash", t("Trash"), Category::Trash, Some(self.count_in(&counts, Category::Trash)))),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .p(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(nav("settings", "Gear", t("Settings"), Category::Settings, None)),
            )
    }


    /// Rows share one height (`uniform_list` relies on it). `member`: indented site group login.
    fn list_row(&self, id: ItemId, index: usize, slot: f32, animate: bool, member: bool, cx: &Context<Self>) -> Option<AnyElement> {
        let vault = self.vault();
        let entry = vault.entry(id)?;
        // While choosing, only chosen rows are lit.
        let on = if self.marking() {
            self.is_marked(&[id])
        } else {
            match &self.selected_site {
                // A site's only login stands for its site.
                Some(site) if !member => self.groups_sites() && self.site_of(id).as_ref() == Some(site),
                _ => self.selected == Some(id),
            }
        };
        let marking = self.marking();
        let overview = &entry.overview;
        let subtitle = if overview.subtitle.is_empty() {
            overview.urls.first().cloned().unwrap_or_default()
        } else {
            overview.subtitle.clone()
        };
        Some(
            theme::tabbable(div().id(SharedString::from(format!("item-{id}"))))
                .flex()
                .items_center()
                .gap(px(10.))
                .pl(px(if member { 8. + SITE_INDENT } else { 8. }))
                .pr(px(8.))
                .h(px(54.))
                .rounded(px(8.))
                .cursor_pointer()
                .when(on, |row| row.bg(theme::selected_fill()))
                .when(!on, |row| row.hover(|style| style.bg(theme::hover())))
                .when(marking, |row| row.child(self.mark_box(SharedString::from(format!("mark-{id}")), vec![id], cx)))
                .child(div().w(px(slot)).flex_shrink_0().flex().justify_center().child(item_badge(overview, LIST_BADGE)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(one_line(overview.title.clone()).text_size(px(13.5)).font_weight(FontWeight::MEDIUM))
                        .when(!subtitle.is_empty(), |text| {
                            text.child(one_line(subtitle).text_size(px(11.5)).text_color(rgb(MUTE)))
                        }),
                )
                .when(overview.has_totp, |row| row.child(glyph_tag("Otp", accent_text())))
                .when(overview.kind == ItemKind::Passkey, |row| row.child(glyph_tag("Passkey", DIM)))
                .children(match crate::cards::stamped_expiry(&overview.extra).or_else(|| crate::item_kinds::cert_expiry(&overview.extra)) {
                    Some(crate::cards::Expiry::Expired) => Some(alert_tag(t("EXPIRED"), theme::DANGER)),
                    Some(crate::cards::Expiry::Soon) => Some(alert_tag(t("EXPIRING"), WARN)),
                    _ => None,
                })
                .children(self.renewal_tag(id))
                .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                    if this.click_row(&[id], event.modifiers(), cx) {
                        return;
                    }
                    if member {
                        // Under its open group a login opens on its own (its detail links back to the site).
                        this.editor = None;
                        this.select(Some(id), cx);
                    } else {
                        this.pick(id, cx);
                    }
                })),
        )
        .map(|row| self.draggable_row(row, vec![id], cx))
        .map(|row| self.row_menu(id, row, cx))
        .map(|row| {
            let row = div().relative().w_full().flex_shrink_0().flex().flex_col().pb(px(1.)).child(row).children(self.drop_mark(index));
            if animate {
                crate::motion::enter_after(row, SharedString::from(format!("row-{}-{id}", self.view_epoch)), 6., index)
            } else {
                row.into_any_element()
            }
        })
    }

    /// The item form is open (the title bar clears for it).
    pub fn editing(&self) -> bool {
        self.editor.is_some()
    }

    pub fn status_pill(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (sync_text, synced) = self.sync_status();
        let progress = self.cloud.progress.clone();
        // Screenshot protection off: warning first, its tooltip says for how long.
        let capture = crate::capture::state();
        let capture_off = (capture != crate::capture::State::Protected).then(|| {
            div()
                .id("capture-off")
                .flex()
                .items_center()
                .child(icon("Alert", WARN, 13.))
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::element(move |_, _| {
                        div()
                            .flex()
                            .flex_col()
                            .child(t("Screenshot protection is off"))
                            .child(div().text_color(rgb(MUTE)).child(SharedString::from(crate::capture::status(crate::capture::state()))))
                    })
                    .build(window, cx)
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.settings_page.section = settings_page::Section::Security;
                    this.set_category(Category::Settings, cx);
                }))
        });
        theme::tabbable(div().id("sync-status"))
            .h(px(26.))
            .px(px(10.))
            .mr(px(8.))
            .rounded(px(13.))
            .flex()
            .items_center()
            .gap(px(7.))
            .text_size(px(11.5))
            .text_color(rgb(if synced { DIM } else { MUTE }))
            .cursor_pointer()
            .hover(|style| style.bg(theme::hover()))
            .children(capture_off)
            .child(icon("ShieldCheck", theme::SUCCESS, 13.))
            .child(div().size(px(6.)).rounded_full().bg(rgb(if synced { theme::SUCCESS } else { MUTE })))
            .child(div().whitespace_nowrap().child(sync_text))
            .tooltip(move |window, cx| {
                // Read while shown so the attachment count updates under the pointer.
                let progress = progress.clone();
                gpui_component::tooltip::Tooltip::element(move |_, _| {
                    div()
                        .flex()
                        .flex_col()
                        .child(t("Local vault · Encrypted"))
                        .when_some(progress.view(), |lines, progress| {
                            lines.child(div().text_color(rgb(MUTE)).child(progress.detail()))
                        })
                })
                .build(window, cx)
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.settings_page.section = settings_page::Section::Sync;
                this.set_category(Category::Settings, cx);
            }))
            .into_any_element()
    }

    /// Flat rows for `uniform_list`: one per site group (`group_by_site`), open groups' logins below.
    fn list_lines(&self, ids: &[ItemId], cx: &Context<Self>) -> Vec<ListLine> {
        let vault = self.vault();
        let groups = self.groups_sites();
        let site = |id: &ItemId| if groups { vault.entry(*id).and_then(|entry| keycove_core::site_of(&entry.overview)) } else { None };
        let mut lines = Vec::with_capacity(ids.len());
        for row in keycove_core::group_by_site(ids.to_vec(), site) {
            match row {
                keycove_core::SiteRow::One(id) => lines.push(ListLine::Item(id)),
                keycove_core::SiteRow::Site { site, members } => {
                    let open = self.site_open(&site, cx);
                    let shown = if open { members.clone() } else { Vec::new() };
                    lines.push(ListLine::Site { site, ids: members, open });
                    lines.extend(shown.into_iter().map(ListLine::Member));
                }
            }
        }
        lines
    }

    /// Site row with several logins: icon, name, count and chevron (`open`). A click also shows them
    /// side by side in the detail.
    #[allow(clippy::too_many_arguments)]
    fn site_row(&self, site: &str, ids: &[ItemId], open: bool, index: usize, slot: f32, animate: bool, cx: &Context<Self>) -> Option<AnyElement> {
        let vault = self.vault();
        let first = &vault.entry(*ids.first()?)?.overview;
        let name = self.site_name(site, ids);
        let count = tr!("{count} {count|account|accounts}", count = ids.len());
        let line = if name == site { count.clone() } else { format!("{site} · {count}") };
        let marking = self.marking();
        let on = if marking {
            ids.iter().all(|id| self.organize.marked.contains(id))
        } else if open {
            // Its logins show their own selection under it.
            self.selected_site.as_deref() == Some(site) && self.selected.is_none()
        } else {
            self.selected_site.as_deref() == Some(site) || self.selected.is_some_and(|id| ids.contains(&id))
        };
        let key = site.to_owned();
        let (fold_key, keys_key) = (site.to_owned(), site.to_owned());
        let members = ids.to_vec();
        let chevron = theme::tabbable(div().id(SharedString::from(format!("site-fold-{site}"))))
            .size(px(22.))
            .flex_shrink_0()
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .hover(|style| style.bg(theme::hover()))
            .child(icon(if open { "ChevronDown" } else { "ChevronRight" }, MUTE, 13.))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.set_site_open(&fold_key, None, cx);
            }));
        let row = theme::tabbable(div().id(SharedString::from(format!("site-{site}"))))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(8.))
            .h(px(54.))
            .rounded(px(8.))
            .cursor_pointer()
            .when(on, |row| row.bg(theme::selected_fill()))
            .when(!on, |row| row.hover(|style| style.bg(theme::hover())))
            .when(marking, |row| row.child(self.mark_box(SharedString::from(format!("mark-site-{site}")), ids.to_vec(), cx)))
            .child(div().w(px(slot)).flex_shrink_0().flex().justify_center().child(item_badge(first, LIST_BADGE)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(one_line(name).text_size(px(13.5)).font_weight(FontWeight::MEDIUM))
                    .child(one_line(line).text_size(px(11.5)).text_color(rgb(MUTE))),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(7.))
                    .py(px(1.))
                    .rounded(px(10.))
                    .bg(theme::raised())
                    .text_size(px(11.))
                    .font_family(MONO)
                    .text_color(rgb(DIM))
                    .child(ids.len().to_string()),
            )
            .child(chevron)
            // Right opens the group, left closes it.
            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| match event.keystroke.key.as_str() {
                "right" => {
                    cx.stop_propagation();
                    this.set_site_open(&keys_key, Some(true), cx);
                }
                "left" => {
                    cx.stop_propagation();
                    this.set_site_open(&keys_key, Some(false), cx);
                }
                _ => {}
            }))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                if !this.click_row(&members, event.modifiers(), cx) {
                    // First click shows the site; clicking the shown site toggles its group (the chevron always does).
                    let showing = this.selected_site.as_deref() == Some(key.as_str()) && this.selected.is_none();
                    if showing {
                        this.set_site_open(&key, None, cx);
                    }
                    this.open_site(key.clone(), cx);
                }
            }));
        let row = self.draggable_row(row, ids.to_vec(), cx);
        let row = self.rows_menu(ids.to_vec(), row, cx);
        let row = div().relative().w_full().flex_shrink_0().flex().flex_col().pb(px(1.)).child(row).children(self.drop_mark(index));
        Some(if animate {
            crate::motion::enter_after(row, SharedString::from(format!("row-{}-site-{site}", self.view_epoch)), 6., index)
        } else {
            row.into_any_element()
        })
    }

    /// Shared title if all logins have it, else the domain (`model::site_group_name`).
    fn site_name(&self, site: &str, ids: &[ItemId]) -> String {
        let vault = self.vault();
        let titles = ids.iter().filter_map(|id| vault.entry(*id)).map(|entry| entry.overview.title.as_str());
        keycove_core::model::site_group_name(site, titles)
    }

    /// Cards grouped by bank in list order; unknown banks last.
    fn card_groups(&self, ids: &[ItemId]) -> Vec<(String, Vec<ItemId>)> {
        let vault = self.vault();
        // Shared grouping (`listing::group_by_issuer`): case and spacing insensitive, A-Z, none last.
        keycove_core::listing::group_by_issuer(ids.iter().copied(), |id| {
            vault.entry(*id).and_then(|entry| entry.overview.extra.get(crate::cards::ISSUER_KEY)?.as_str().map(str::to_owned))
        })
    }

    fn render_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ids = self.visible(cx);
        let title: SharedString = match self.category {
            Category::All => t("All").into(),
            Category::Favorites => t("Favorites").into(),
            Category::Kind(kind) => crate::item_kinds::plural(kind).into(),
            Category::Authenticator => t("Authenticator").into(),
            Category::Tag => self.tag_title(),
            Category::Archive => t("Archive").into(),
            Category::Trash => t("Trash").into(),
            Category::Generator => t("Generator").into(),
            Category::Settings => t("Settings").into(),
            Category::Audit => t("Security audit").into(),
            Category::Emails => t("Email addresses").into(),
        };
        let title_icon = (self.category == Category::Tag)
            .then(|| self.tag_looks().of(self.organize.tag.as_deref().unwrap_or_default()).icon(accent_text(), 15.));
        // Square tiles everywhere, cards too, so titles line up.
        let slot = LIST_BADGE;
        // Rows animate only right after the page opens, not on scroll or search.
        let animate = self.epoch_at.elapsed() < Duration::from_millis(600);
        let mut rows: Vec<AnyElement> = Vec::new();
        if self.category == Category::Kind(ItemKind::Card) {
            for (name, members) in self.card_groups(&ids) {
                rows.push(list_heading(if name.is_empty() { t("Other") } else { &name }, members.len()));
                let start = rows.len();
                rows.extend(members.into_iter().enumerate().filter_map(|(index, id)| self.list_row(id, start + index, slot, animate, false, cx)));
            }
        }
        // Long lists render only visible rows; cards (few, grouped) render all.
        let virtual_list = rows.is_empty() && !ids.is_empty();
        let lines = std::rc::Rc::new(if virtual_list { self.list_lines(&ids, cx) } else { Vec::new() });
        let ids = std::rc::Rc::new(ids);
        let list = virtual_list.then(|| {
            let (view, lines, scroll) = (cx.entity(), lines.clone(), self.list_scroll.clone());
            uniform_list("item-list-rows", lines.len(), move |range, _, cx| {
                view.update(cx, |this, cx| {
                    range
                        .filter_map(|index| match &lines[index] {
                            ListLine::Item(id) => this.list_row(*id, index, slot, animate, false, cx),
                            ListLine::Member(id) => this.list_row(*id, index, slot, animate, true, cx),
                            ListLine::Site { site, ids, open } => this.site_row(site, ids, *open, index, slot, animate, cx),
                        })
                        .collect::<Vec<_>>()
                })
            })
            .track_scroll(scroll)
            .size_full()
            .px(px(8.))
            .pb(px(8.))
        });
        // The scrollbar sets no edges: it needs a layer pinned to all sides or it lands below the list.
        let list = list.map(|list| {
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| this.list_keys(event, cx)))
                .on_drag_move::<reorder::RowDrag>(cx.listener(|this, event: &gpui::DragMoveEvent<reorder::RowDrag>, _, cx| {
                    this.drag_moved(event.event.position, cx);
                }))
                .on_drop::<reorder::RowDrag>(cx.listener(|this, _: &reorder::RowDrag, _, cx| this.drop_rows(cx)))
                .child(list)
                .child(div().absolute().top_0().left_0().right_0().bottom_0().child(Scrollbar::vertical(&self.list_scroll)))
        });
        div()
            .flex_1()
            // Grows much faster than the detail, so it takes spare room until LIST_MAX.
            .map(|mut list| {
                list.style().flex_grow = Some(1000.);
                list
            })
            .min_w(px(LIST_MIN))
            .max_w(px(LIST_MAX))
            .h_full()
            .relative()
            .border_r_1()
            .border_color(rgb(theme::LINE))
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(14.))
                    .pt(px(14.))
                    .pb(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .children(title_icon)
                            .child(page_title(title, Some(ids.len())))
                            .child(div().flex_1())
                            .when(self.category == Category::Trash && self.trash_has_items(), |row| {
                                row.child(
                                    theme::secondary_button("empty-trash")
                                        .h(px(28.))
                                        .px(px(10.))
                                        .text_size(px(12.))
                                        .child(icon("Trash", theme::DANGER, 12.))
                                        .child(t("Empty trash"))
                                        .on_click(cx.listener(|this, _, _, cx| this.ask_empty_trash(cx))),
                                )
                            })
                            .when(!matches!(self.category, Category::Trash | Category::Archive), |row| {
                                row.child(
                                    primary_button("new", t("New"))
                                        .h(px(28.))
                                        .px(px(10.))
                                        .text_size(px(12.))
                                        .child(icon("Plus", theme::ON_ACCENT, 12.))
                                        .flex_row_reverse()
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            // A tag's list asks: a new item with the tag, or existing ones.
                                            if this.category == Category::Tag {
                                                this.organize.add_menu = true;
                                                cx.notify();
                                            } else {
                                                this.open_editor(None, window, cx);
                                            }
                                        })),
                                )
                            }),
                    )
                    .child(
                        Input::new(&self.search)
                            .h(px(32.))
                            .text_size(px(12.5))
                            .prefix(icon("Search", MUTE, 13.)),
                    )
                    // Sort control under the search, right-aligned; its label shortens at worst.
                    .child(div().mt(px(-4.)).mb(px(-4.)).flex().justify_end().child(self.sort_button(cx)))
                    .when(self.category == Category::Kind(ItemKind::Card), |header| {
                        header.child(div().flex().gap(px(5.)).children(CardFilter::ALL.map(|filter| {
                            theme::choice(SharedString::from(format!("card-filter-{}", filter.label_key())), self.card_filter == filter)
                                .h(px(26.))
                                .px(px(10.))
                                .text_size(px(12.))
                                .child(filter.label())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.card_filter = filter;
                                    this.select_first_visible(cx);
                                    cx.notify();
                                }))
                        })))
                    }),
            )
            .children(list)
            .when(virtual_list, |column| column.children(self.locked_note(cx).map(|note| div().px(px(8.)).pb(px(8.)).child(note))))
            .when(!virtual_list, |column| column.child(
                // Own scroll handle: `overflow_y_scrollbar` wraps the column and shrinks rows to text width.
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| this.list_keys(event, cx)))
                    .child(
                div()
                    .id("item-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.rows_scroll)
                    .px(px(8.))
                    .pb(px(8.))
                    .flex()
                    .flex_col()
                    .children(rows)
                    .children(self.locked_note(cx))
                    .when(ids.is_empty() && (self.locked_count() == 0 || self.category == Category::Tag), |list| {
                        let searching = !self.query(cx).is_empty();
                        // Empty tag: offer a way to fill it.
                        if self.category == Category::Tag && !searching {
                            return list.child(self.empty_tag_list(cx));
                        }
                        let archive = self.category == Category::Archive && !searching;
                        let kind = match self.category {
                            Category::Kind(kind) => Some(kind),
                            Category::Authenticator => Some(ItemKind::Authenticator),
                            _ => None,
                        };
                        // Slightly above centre.
                        list.child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap(px(6.))
                                .pb(px(48.))
                                .child(match (searching, kind) {
                                    (false, Some(kind)) => div()
                                        .size(px(96.))
                                        .mb(px(10.))
                                        .rounded(px(26.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .bg(theme::alpha(accent(), 0.10))
                                        .child(theme::illustration(crate::item_kinds::id(kind), accent_text(), 58.))
                                        .into_any_element(),
                                    _ => div()
                                        .size(px(44.))
                                        .mb(px(6.))
                                        .rounded(px(14.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .bg(theme::alpha(accent(), 0.12))
                                        .child(icon(if searching { "Search" } else if archive { "Archive" } else { "Key" }, accent_text(), 20.))
                                        .into_any_element(),
                                })
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(DIM))
                                        .child(if searching {
                                            t("No results")
                                        } else if archive {
                                            t("Nothing archived")
                                        } else {
                                            t("No items yet")
                                        }),
                                )
                                .child(div().px(px(24.)).text_center().text_size(px(11.5)).text_color(rgb(MUTE)).child(if searching {
                                    t("Try another word.")
                                } else if archive {
                                    t("Archive the items you no longer use but want to keep.")
                                } else {
                                    t("Add one with New.")
                                })),
                        )
                    }),
                )
                .child(div().absolute().top_0().left_0().right_0().bottom_0().child(Scrollbar::vertical(&self.rows_scroll))),
            ))
            .children(self.render_add_menu(cx))
    }

    fn site_of(&self, id: ItemId) -> Option<String> {
        self.vault().entry(id).and_then(|entry| keycove_core::site_of(&entry.overview))
    }

    /// Shows the site's logins side by side. An open form gives way.
    fn open_site(&mut self, site: String, cx: &mut Context<Self>) {
        self.editor = None;
        self.site_sort_open = false;
        self.select(None, cx);
        self.selected_site = Some(site);
        cx.notify();
    }

    fn copy_from_card(&mut self, id: ItemId, what: CardCopy, cx: &mut Context<Self>) {
        let Ok(details) = self.vault().details(id) else {
            return;
        };
        let text = match what {
            CardCopy::Username => details.username.as_ref().map(|value| zeroize::Zeroizing::new(value.expose().to_owned())),
            CardCopy::Password => details.password.as_ref().map(|value| zeroize::Zeroizing::new(value.expose().to_owned())),
            CardCopy::Code => details.totp.as_ref().and_then(|totp| totp.code_now().ok()),
        };
        let Some(text) = text.filter(|text| !text.is_empty()) else {
            return;
        };
        let label = match what {
            CardCopy::Username => t("Username"),
            CardCopy::Password => t("Password"),
            CardCopy::Code => t("Code"),
        };
        // The username is not secret; password and code are wiped later.
        self.copy_for(Some(id), &text, label, !matches!(what, CardCopy::Username), cx);
    }

    fn render_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(site) = self.selected_site.clone() {
            if self.details.is_none() {
                return self.render_site(&site, cx);
            }
            // One of the site's logins: link back to all of them above the detail.
            let detail = self.render_item_detail(window, cx);
            return div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .child(self.site_back(&site, cx))
                .child(div().flex_1().min_h_0().flex().child(detail))
                .into_any_element();
        }
        self.render_item_detail(window, cx)
    }

    /// The site's logins as the list has them (category and search).
    fn site_members(&self, site: &str, cx: &Context<Self>) -> Vec<ItemId> {
        self.visible(cx).into_iter().filter(|id| self.site_of(*id).as_deref() == Some(site)).collect()
    }

    /// The site's logins in the user's order (stored in the vault, shared with all devices and the
    /// extension); unordered logins follow in list order.
    fn site_sorted(&self, site: &str, cx: &Context<Self>) -> Vec<ItemId> {
        let mut members = self.site_members(site, cx);
        let vault = self.vault();
        members.sort_by_key(|id| vault.entry(*id).map_or(u32::MAX, |entry| entry.overview.rank_key()));
        members
    }

    /// Saves ranks quietly: ordering logins is not changing them.
    fn save_site_order(&mut self, order: &[ItemId], cx: &mut Context<Self>) {
        if let Some(vault) = self.vault.as_mut() {
            for (rank, id) in order.iter().enumerate() {
                let rank = u32::try_from(rank).ok();
                if vault.entry(*id).is_some_and(|entry| entry.overview.site_rank() != rank) {
                    let _ = vault.edit_overview_quietly(*id, |overview| overview.set_site_rank(rank));
                }
            }
        }
        cx.notify();
    }

    /// One-time sort by `by` (`organize::sort_site`); dragging fine-tunes from there.
    fn sort_site(&mut self, site: &str, by: SiteSort, cx: &mut Context<Self>) {
        self.site_sort_open = false;
        let order = self.site_sorted(site, cx);
        let vault = self.vault();
        let mut members: Vec<SiteLogin> = order.iter().filter_map(|id| Some(SiteLogin { id: *id, overview: &vault.entry(*id)?.overview })).collect();
        keycove_core::organize::sort_site(&mut members, by);
        let order: Vec<ItemId> = members.into_iter().map(|member| member.id).collect();
        self.save_site_order(&order, cx);
    }

    fn site_sort_menu(&self, site: &str, cx: &mut Context<Self>) -> AnyElement {
        let open = self.site_sort_open;
        let button = theme::tabbable(div().id("site-sort"))
            .h(px(28.))
            .px(px(9.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(7.))
            .cursor_pointer()
            .text_size(px(12.))
            .text_color(rgb(DIM))
            .when(open, |button| button.bg(theme::hover()))
            .hover(|style| style.bg(theme::hover()))
            .child(icon("Sort", DIM, 13.))
            .child(t("Sort"))
            .child(icon("ChevronDown", MUTE, 11.))
            .on_click(cx.listener(|this, _, _, cx| {
                this.site_sort_open = !this.site_sort_open;
                cx.notify();
            }));
        let menu = open.then(|| {
            let option = |key: &'static str, glyph: &'static str, label: &'static str, by: SiteSort, cx: &mut Context<Self>| {
                let site = site.to_owned();
                theme::tabbable(div().id(SharedString::from(format!("site-sort-{key}"))))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.5))
                    .hover(|style| style.bg(theme::hover()))
                    .child(icon(glyph, MUTE, 13.))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| this.sort_site(&site, by, cx)))
            };
            // Frosted pane right under the button, flush with its right edge.
            gpui::deferred(
                div().absolute().top(px(32.)).right_0().child(
                    theme::float_pane()
                        .id("site-sort-menu")
                        .occlude()
                        .w(px(230.))
                        .p(px(4.))
                        .rounded(px(10.))
                        .flex()
                        .flex_col()
                        .child(option("name", "Tag", t("By name"), SiteSort::Name, cx))
                        .child(option("username", "User", t("By username"), SiteSort::Username, cx))
                        .child(option("recent", "Clock", t("Recently used first"), SiteSort::Recent, cx))
                        .child(option("favorites", "Star", t("Favorites first"), SiteSort::Favorites, cx))
                        .child(div().mx(px(6.)).my(px(4.)).h(px(1.)).bg(rgb(theme::LINE)))
                        .child(
                            div()
                                .px(px(10.))
                                .py(px(5.))
                                .text_size(px(11.))
                                .text_color(rgb(MUTE))
                                .child(t("Or drag the cards. The order is the same in the browser extension and on your phone.")),
                        )
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.site_sort_open = false;
                            cx.notify();
                        })),
                ),
            )
            .with_priority(1)
        });
        div().relative().child(button).children(menu).into_any_element()
    }

    /// The dropped card takes the target's place.
    fn move_card(&mut self, site: &str, moved: ItemId, onto: ItemId, cx: &mut Context<Self>) {
        if moved == onto {
            return;
        }
        let mut order = self.site_sorted(site, cx);
        let (Some(from), Some(to)) = (order.iter().position(|id| *id == moved), order.iter().position(|id| *id == onto)) else {
            return;
        };
        order.remove(from);
        order.insert(to, moved);
        self.save_site_order(&order, cx);
    }

    /// "‹ kick.com · 2 accounts" above a login opened from its site.
    fn site_back(&self, site: &str, cx: &Context<Self>) -> AnyElement {
        let members = self.site_members(site, cx);
        let key = site.to_owned();
        div()
            .px(px(16.))
            .pt(px(12.))
            .child(
                theme::tabbable(div().id("site-back"))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(rgb(DIM))
                    .hover(|style| style.bg(theme::hover()))
                    .child(icon("ChevronLeft", DIM, 13.))
                    .child(format!("{} · {}", self.site_name(site, &members), tr!("{count} {count|account|accounts}", count = members.len())))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_site(key.clone(), cx))),
            )
            .into_any_element()
    }

    /// Site logins as cards with copy buttons for username, password and code. A card opens its login.
    fn render_site(&self, site: &str, cx: &mut Context<Self>) -> AnyElement {
        let members = self.site_sorted(site, cx);
        let vault = self.vault();
        let Some(first) = members.first().and_then(|id| vault.entry(*id)) else {
            return div().flex_1().into_any_element();
        };
        let name = self.site_name(site, &members);
        let page = first.overview.urls.first().cloned();
        let count = tr!("{count} {count|account|accounts}", count = members.len());
        let sort_menu = (members.len() > 1).then(|| self.site_sort_menu(site, cx));
        let now = unix_seconds();
        let cards = members.iter().filter_map(|&id| {
            let overview = &vault.entry(id)?.overview;
            let host = overview.urls.first().map(|url| keycove_core::model::host_of(url).trim_start_matches("www.").to_lowercase()).unwrap_or_default();
            let has_username = !overview.subtitle.is_empty();
            let username = if has_username { overview.subtitle.clone() } else { t("No username").to_owned() };
            // Live 2FA code with seconds left.
            let code = overview.has_totp.then(|| vault.details(id).ok()?.totp).flatten().map(|totp| {
                let code = totp.code_at(now).map(|code| group_code(&code)).unwrap_or_else(|_| "--- ---".into());
                (code, totp.remaining_at(now))
            });
            let copy = |key: &str, glyph: &'static str, what: CardCopy| {
                icon_button(SharedString::from(format!("card-{key}-{id}")), glyph, MUTE).on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.copy_from_card(id, what, cx);
                }))
            };
            Some(
                theme::tabbable(div().id(SharedString::from(format!("site-card-{id}"))))
                    .flex_grow()
                    .flex_basis(px(CARD_MIN))
                    .min_w(px(CARD_MIN))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .p(px(12.))
                    .rounded(px(10.))
                    .backdrop_blur(px(theme::GLASS_BLUR))
                    .bg(theme::raised())
                    .border_1()
                    .border_color(theme::edge())
                    .cursor_pointer()
                    .hover(|style| style.bg(theme::hover()))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(item_badge(overview, 24.))
                            .child(one_line(overview.title.clone()).flex_1().min_w_0().text_size(px(13.)).font_weight(FontWeight::MEDIUM))

                            .child(
                                div()
                                    .flex()
                                    .flex_shrink_0()
                                    .child(
                                        icon_button(
                                            SharedString::from(format!("card-favorite-{id}")),
                                            if overview.favorite { "StarFilled" } else { "Star" },
                                            if overview.favorite { WARN } else { MUTE },
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.toggle_favorite(id, cx);
                                        })),
                                    )
                                    .child(copy("user", "User", CardCopy::Username))
                                    .child(copy("password", "Key", CardCopy::Password)),
                            ),
                    )
                    // Full username, wrapped not cut: it is what tells the cards apart.
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(rgb(if has_username { TEXT } else { MUTE }))
                            .child(username),
                    )
                    .when(!host.is_empty() && host != site, |card| {
                        card.child(one_line(host.clone()).text_size(px(11.)).text_color(rgb(MUTE)))
                    })
                    .children(code.map(|(code, left)| {
                        div()
                            .id(SharedString::from(format!("card-code-{id}")))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .px(px(8.))
                            .py(px(4.))
                            .rounded(px(6.))
                            .bg(theme::field())
                            .hover(|style| style.bg(theme::hover()))
                            .child(icon("Otp", MUTE, 12.))
                            .child(div().flex_1().font_family(MONO).text_size(px(13.)).text_color(rgb(LINK)).child(code))
                            .child(div().text_size(px(11.)).text_color(rgb(if left <= 5 { WARN } else { MUTE })).child(format!("{left}s")))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.copy_from_card(id, CardCopy::Code, cx);
                            }))
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| this.select(Some(id), cx)))
                    .on_drag(CardDrag { id, title: overview.title.clone() }, |drag, _, _, cx| cx.new(|_| drag.clone()))
                    .drag_over::<CardDrag>(|style, _, _, _| style.border_1().border_color(rgb(accent_text())))
                    .on_drop(cx.listener({
                        let site = site.to_owned();
                        move |this, drag: &CardDrag, _, cx| this.move_card(&site, drag.id, id, cx)
                    })),
            )
        });
        // Zero-height filler cards keep the last row from stretching.
        let key = site.to_owned();
        // Ghost button: no border, clear until hovered.
        let add_account = theme::tabbable(div().id("site-add-account"))
            .flex_shrink_0()
            .h(px(28.))
            .px(px(10.))
            .rounded(px(7.))
            .flex()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(TEXT))
            .hover(|style| style.bg(theme::hover()))
            .active(|style| style.bg(theme::pressed()))
            .child(icon("Plus", DIM, 13.))
            .child(t("Add account"))
            .on_click(cx.listener(move |this, _, window, cx| this.add_to_site(key.clone(), window, cx)));
        let fillers = (0..members.len().min(6)).map(|_| div().flex_grow().flex_basis(px(CARD_MIN)).min_w(px(CARD_MIN)).h(px(0.)));
        div()
            .id("site-view")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scrollbar()
            .px(px(20.))
            .pt(px(18.))
            .pb(px(20.))
            .flex()
            .flex_col()
            .gap(px(14.))
            // No shrinking when cards overflow, or the heading slides under them.
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(10.))
                    .pb(px(4.))
                    .child(item_badge(&first.overview, 32.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(one_line(name.clone()).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD))
                            .child(div().text_size(px(11.5)).text_color(rgb(MUTE)).child(if name == site { count } else { format!("{site} · {count}") })),
                    )
                    .children(sort_menu)
                    .children(page.as_deref().and_then(detail::web_address).map(|page| {
                        icon_button("site-open", "ExternalLink", MUTE).on_click(move |_, _, cx| cx.open_url(&page))
                    }))
                    .child(add_account),
            )
            .child(div().flex().flex_shrink_0().flex_wrap().gap_x(px(10.)).children(cards.map(|card| card.mb(px(10.)))).children(fillers))
            .into_any_element()
    }

    fn render_item_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some((id, _)) = self.details.as_ref() else {
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.))
                .text_size(px(12.5))
                .text_color(rgb(MUTE))
                .child(icon("Key", theme::LINE_STRONG, 28.))
                .child(t("Select an item"))
                .into_any_element();
        };
        let id = *id;
        self.load_preview(window, cx);
        let Some((_, details)) = self.details.as_ref() else {
            return div().into_any_element();
        };
        let notes_view = details.notes.as_ref().map(|notes| {
            self.notes_view
                .get_or_insert_with(|| {
                    cx.new(|cx| {
                        let mut state = InputState::new(window, cx).auto_grow(1, 400).on_copy(crate::platform::copy_and_wipe);
                        state.set_value(notes.expose().to_owned(), window, cx);
                        state
                    })
                })
                .clone()
        });
        let Some(entry) = self.vault().entry(id) else {
            return div().into_any_element();
        };
        let overview = &entry.overview;
        let kind_label = crate::item_kinds::name(overview.kind);

        // Shared rows (`keycove_core::detail`): values, code, backup codes and custom fields in the
        // upper card; URLs, apps, renewal, tags and notes in the lower.
        let rows = detail::rows(overview, details);
        let mut groups: Vec<AnyElement> = Vec::new();
        let mut first: Vec<AnyElement> = Vec::new();
        for row in rows.iter().filter(|row| row.panel == Panel::Values) {
            first.extend(self.value_row(overview.kind, row, details, cx));
        }
        if let Some(totp) = &details.totp {
            first.push(self.totp_row(id, totp, cx));
        }
        if !details.backup_codes.is_empty() {
            first.push(self.backup_codes_row(&details.backup_codes, cx));
        }
        for row in rows.iter().filter(|row| row.panel == Panel::Fields) {
            first.push(self.custom_row(row, cx));
        }
        if !first.is_empty() {
            groups.push(group(first));
        }
        let mut second: Vec<AnyElement> = Vec::new();
        for (index, url) in rows.iter().filter(|row| row.panel == Panel::Addresses).enumerate() {
            let key = SharedString::from(url.key.clone());
            second.push(row(
                &url.label,
                div().text_color(rgb(LINK)).child(url.value.clone()),
                vec![
                    icon_button(SharedString::from(format!("open-{index}")), "ExternalLink", DIM)
                        .on_click(cx.listener(move |this, _, _, cx| this.open_row(&key, cx)))
                        .into_any_element(),
                ],
            ));
        }
        if !overview.apps.is_empty() {
            let apps = div().flex().flex_col().gap(px(4.)).children(overview.apps.iter().map(|link| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .child(icon(crate::editor::platform_glyph(link.platform), DIM, 13.))
                    .child(div().child(link.display().to_owned()))
                    .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(crate::editor::describe(link)))
            }));
            second.push(row(t("Apps"), apps, Vec::new()));
        }
        if let Some(renewal) = self.renewal_row(id, overview, details, cx) {
            second.push(renewal);
        }
        if let Some(tags) = self.tags_row(&overview.tags, cx) {
            second.push(tags);
        }
        if let Some(view) = notes_view {
            second.push(row(
                t("Notes"),
                file_preview::read_only(&view, Input::new(&view).disabled(true).appearance(false).p_0().text_size(px(12.5)).line_height(px(19.))),
                vec![
                    icon_button("copy-notes", "Copy", DIM)
                        .on_click(cx.listener(|this, _, _, cx| this.copy_value("notes", t("Notes"), cx)))
                        .into_any_element(),
                ],
            ));
        }
        if !second.is_empty() {
            groups.push(group(second));
        }
        let files = self.files_group(id, overview.kind, &details.files, overview.trashed, cx);
        if let Some(files) = files {
            let at = if overview.kind == ItemKind::Document { 0 } else { groups.len() };
            groups.insert(at, files);
        }
        if !overview.trashed
            && let Some(link) = self.render_link(id, cx)
        {
            groups.insert(groups.len().min(1), link);
        }

        let art = details.card.as_ref().map(|card| self.render_card(card, &overview.title, &overview.extra, cx));
        let trashed = overview.trashed;
        let favorite = overview.favorite;
        let archived = overview.archived();
        let banner = (archived && !trashed).then(|| self.archived_banner(id, cx));
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(24.))
                    .pt(px(20.))
                    .pb(px(16.))
                    .child(item_badge(overview, 40.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(one_line(overview.title.clone()).text_size(px(17.)).font_weight(FontWeight::SEMIBOLD))
                            .child(div().text_size(px(12.)).text_color(rgb(MUTE)).child(kind_label)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(4.))
                            .when(!trashed, |actions| {
                                actions
                                    .child(
                                        icon_button("attach", "Paperclip", DIM)
                                            .on_click(cx.listener(move |this, _, window, cx| this.pick_files(id, window, cx))),
                                    )
                                    .child(
                                        icon_button("favorite", if favorite { "StarFilled" } else { "Star" }, if favorite { WARN } else { DIM })
                                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_favorite(id, cx))),
                                    )
                                    .child(
                                        icon_button("archive", "Archive", if archived { accent_text() } else { DIM })
                                            .tooltip(move |window, cx| {
                                                gpui_component::tooltip::Tooltip::new(if archived { t("Unarchive") } else { t("Move to archive") }).build(window, cx)
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| this.set_archived(id, !archived, cx))),
                                    )
                                    .child(
                                        icon_button("trash", "Trash", DIM)
                                            .on_click(cx.listener(move |this, _, _, cx| this.set_trashed(id, true, cx))),
                                    )
                                    .child(
                                        theme::secondary_button("edit")
                                            .ml(px(4.))
                                            .child(icon("Pencil", DIM, 13.))
                                            .child(t("Edit"))
                                            .on_click(cx.listener(move |this, _, window, cx| this.open_editor(Some(id), window, cx))),
                                    )
                            })
                            .when(trashed, |actions| {
                                actions
                                    .child(
                                        theme::secondary_button("restore")
                                            .child(t("Restore"))
                                            .on_click(cx.listener(move |this, _, _, cx| this.set_trashed(id, false, cx))),
                                    )
                                    .child(
                                        theme::secondary_button("delete")
                                            .text_color(rgb(theme::DANGER))
                                            .child(t("Delete permanently"))
                                            .on_click(cx.listener(move |this, _, _, cx| this.delete_forever(id, cx))),
                                    )
                            }),
                    ),
            )
            .child(
                div()
                    .id("detail-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .px(px(24.))
                    .pb(px(16.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .children(banner)
                            .children(art)
                            .children(groups)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .px(px(4.))
                                    .text_size(px(11.))
                                    .text_color(rgb(MUTE))
                                    .child(icon("History", MUTE, 12.))
                                    .child(tr!(
                                        "{time} · {count} {count|version|versions}",
                                        time = relative_time(overview.updated_at),
                                        count = entry.revision
                                    ))
                                    .when(overview.kind == ItemKind::Login && !overview.autofill(), |line| {
                                        line.child("·").child(icon("EyeOff", MUTE, 12.)).child(t("Autofill off"))
                                    }),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// Both card sides side by side. Back secrets stay hidden until shown.
    fn render_card(
        &self,
        card: &keycove_core::model::Card,
        title: &str,
        extra: &keycove_core::model::Extra,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use crate::card_art::{self, BackValue, Click, Face, FrontActions};
        const WIDTH: f32 = 330.;
        let text = |value: &Option<SecretString>| {
            zeroize::Zeroizing::new(value.as_ref().map(|value| value.expose().to_owned()).unwrap_or_default())
        };
        let shown = |key: &str| self.revealed.as_ref().is_some_and(|(field, _)| field.as_ref() == key);
        let number = text(&card.number);
        let front = {
            let (holder, expiry) = (text(&card.holder), text(&card.expiry));
            // Each value copies itself; the number as bare digits, as forms want.
            let copy = |key: &'static str, what: &'static str, value: &Option<SecretString>| -> Option<Click> {
                value.as_ref()?;
                Some(Box::new(cx.listener(move |this, _, _, cx| {
                    if let Some((secret, clear)) = this.copy_text(key) {
                        let text = zeroize::Zeroizing::new(if key == "card.number" {
                            crate::cards::digits(secret.expose())
                        } else {
                            secret.expose().to_owned()
                        });
                        this.copy(&text, what, clear, cx);
                    }
                })))
            };
            let revealed = shown("card.number");
            let actions = FrontActions {
                number: copy("card.number", t("Card number"), &card.number),
                holder: copy("card.holder", t("Cardholder"), &card.holder),
                expiry: copy("card.expiry", t("Expiration date"), &card.expiry),
                reveal: card.number.as_ref().map(|_| {
                    card_art::card_button("reveal-number", if revealed { "EyeOff" } else { "Eye" })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.revealed = if revealed { None } else { Some(("card.number".into(), Instant::now())) };
                            cx.notify();
                        }))
                        .into_any_element()
                }),
            };
            card_art::face(
                Face {
                    number: &number,
                    holder: &holder,
                    expiry: &expiry,
                    reveal: revealed,
                    title,
                    actions: Some(actions),
                    kind: crate::cards::stamped_kind(extra),
                    virtual_only: crate::cards::stamped_virtual(extra),
                },
                WIDTH,
            )
        };
        let back = {
            let mut values = Vec::new();
            for (key, label, value) in [("card.cvv", t("SECURITY CODE"), &card.cvv), ("card.pin", "PIN", &card.pin)] {
                let Some(value) = value else { continue };
                let revealed = shown(key);
                let actions = vec![
                    card_art::card_button(format!("reveal-{key}"), if revealed { "EyeOff" } else { "Eye" })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.revealed = if revealed { None } else { Some((key.into(), Instant::now())) };
                            cx.notify();
                        }))
                        .into_any_element(),
                    card_art::card_button(format!("copy-{key}"), "Copy")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.copy_value(key, if key == "card.pin" { "PIN" } else { t("Security code") }, cx);
                        }))
                        .into_any_element(),
                ];
                let shown = if revealed { value.expose().to_owned() } else { "•".repeat(value.len().clamp(3, 6)) };
                values.push(BackValue { label, shown, actions });
            }
            card_art::back(&number, title, values, WIDTH)
        };
        let expiry = card.expiry.as_ref().and_then(|expiry| crate::cards::parse_expiry(expiry.expose()));
        let warning = expiry.and_then(|(year, month)| {
            let date = format!("{month:02}/{}", year % 100);
            match crate::cards::expiry_state((year, month), crate::cards::this_month()) {
                crate::cards::Expiry::Expired => {
                    Some((theme::DANGER, tr!("This card expired at the end of {date}. Update the details if you’ve received a new card.", date)))
                }
                crate::cards::Expiry::Soon => Some((WARN, tr!("This card expires at the end of {date}.", date))),
                crate::cards::Expiry::Valid => None,
            }
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(warning.map(|(color, text)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .px(px(12.))
                    .py(px(9.))
                    .rounded(px(8.))
                    .bg(gpui::Rgba { a: 0.1, ..rgb(color) })
                    .border_1()
                    .border_color(gpui::Rgba { a: 0.35, ..rgb(color) })
                    .text_size(px(12.5))
                    .text_color(rgb(color))
                    .child(icon("Clock", color, 14.))
                    .child(text)
            }))
            .child(div().flex().flex_wrap().gap(px(14.)).child(front).child(back))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(rgb(MUTE))
                    .child(t("Click the number, name, or date on the card to copy it.")),
            )
            .into_any_element()
    }

    /// Value (dotted while hidden), an open button for e-mail or web addresses, and copy.
    fn field_row(&self, item: &detail::Row, cx: &mut Context<Self>) -> AnyElement {
        self.field_row_with(item, None, cx)
    }

    /// `beside` sits next to the label, like the password strength.
    fn field_row_with(&self, item: &detail::Row, beside: Option<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        let key = SharedString::from(item.key.clone());
        let hidden = item.hidden;
        let revealed = self.revealed.as_ref().is_some_and(|(field, _)| *field == key);
        let shown = if hidden && !revealed {
            dots(item.value.len()).into_any_element()
        } else if hidden {
            spelled(&item.display).into_any_element()
        } else if matches!(item.style, "url" | "email") {
            div().text_color(rgb(LINK)).child(item.display.clone()).into_any_element()
        } else if item.style == "multiline" {
            div().flex().flex_col().children(item.display.lines().map(|line| div().min_h(px(18.)).child(line.to_owned()))).into_any_element()
        } else {
            div().child(item.display.clone()).into_any_element()
        };
        let mut actions = Vec::new();
        if hidden {
            actions.push(
                icon_button(SharedString::from(format!("reveal-{key}")), if revealed { "EyeOff" } else { "Eye" }, DIM)
                    .on_click(cx.listener({
                        let key = key.clone();
                        move |this, _, _, cx| {
                            this.revealed = if revealed { None } else { Some((key.clone(), Instant::now())) };
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
            );
        }
        // Phone numbers are copy-only: nothing to dial with.
        if item.action_uri.is_some() && matches!(item.style, "url" | "email") {
            let glyph = if item.style == "email" { "Mail" } else { "ExternalLink" };
            actions.push(
                icon_button(SharedString::from(format!("open-{key}")), glyph, DIM)
                    .on_click(cx.listener({
                        let key = key.clone();
                        move |this, _, _, cx| this.open_row(&key, cx)
                    }))
                    .into_any_element(),
            );
        }
        if item.copyable {
            let label = item.label.clone();
            actions.push(
                icon_button(SharedString::from(format!("copy-{key}")), "Copy", DIM)
                    .on_click(cx.listener(move |this, _, _, cx| this.copy_value(&key, &label, cx)))
                    .into_any_element(),
            );
        }
        row_with(&item.label, beside, shown, actions)
    }

    /// Rebuilds the selected item's row `key` (`detail::rows`).
    fn detail_row(&self, key: &str) -> Option<detail::Row> {
        let (id, details) = self.details.as_ref()?;
        let overview = &self.vault().entry(*id)?.overview;
        detail::rows(overview, details).into_iter().find(|row| row.key == key)
    }

    /// Re-reads a value at click time so closures capture no plaintext: a row key (`username`,
    /// `card.number`, `field.0`…), a row line (`value.addresses#2`), backup codes or a cert chain.
    fn secret_text(&self, key: &str) -> Option<SecretString> {
        self.copy_text(key).map(|(text, _)| text)
    }

    /// Also whether it is a secret to wipe from the clipboard.
    fn copy_text(&self, key: &str) -> Option<(SecretString, bool)> {
        let (_, details) = self.details.as_ref()?;
        let codes = &details.backup_codes;
        if key == "backup_codes" {
            return (!codes.is_empty()).then(|| (SecretString::new(&BackupCode::text(codes)), true));
        }
        if let Some(index) = key.strip_prefix("backup_code-") {
            return codes.get(index.parse::<usize>().ok()?).map(|code| (code.code.try_clone(), true));
        }
        if key == "fullchain" {
            return Some((SecretString::from_string(cert_rows::fullchain(details)), false));
        }
        if let Some((key, index)) = key.rsplit_once('#') {
            let row = self.detail_row(key)?;
            let line = row.value.lines().filter(|line| !line.trim().is_empty()).nth(index.parse().ok()?)?;
            return Some((SecretString::new(line.trim()), row.secret));
        }
        let row = self.detail_row(key)?;
        Some((SecretString::new(&row.value), row.secret))
    }

    /// Hidden like a password. Revealed, each code has copy and used buttons; used ones are struck.
    fn backup_codes_row(&self, codes: &[BackupCode], cx: &mut Context<Self>) -> AnyElement {
        let revealed = self.revealed.as_ref().is_some_and(|(key, _)| key.as_ref() == "backup_codes");
        let used = codes.iter().filter(|code| code.used_at.is_some()).count();
        let summary = match used {
            0 => tr!("{count} {count|code|codes}", count = codes.len()),
            used if used == codes.len() => tr!("{count} {count|code|codes} · All used", count = codes.len()),
            used => tr!("{count} {count|code|codes} · {unused} unused", count = codes.len(), unused = codes.len() - used),
        };
        let reveal = icon_button("reveal-backup_codes", if revealed { "EyeOff" } else { "Eye" }, DIM)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.revealed = if revealed { None } else { Some(("backup_codes".into(), Instant::now())) };
                cx.notify();
            }))
            .into_any_element();
        let copy_all = icon_button("copy-backup_codes", "Copy", DIM)
            .on_click(cx.listener(|this, _, _, cx| {
                this.copy_value("backup_codes", t("Backup codes"), cx);
            }))
            .into_any_element();
        if !revealed {
            let shown = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(dots(8))
                .child(div().text_size(px(11.5)).text_color(rgb(MUTE)).child(summary));
            return row(t("Backup codes"), shown, vec![reveal, copy_all]);
        }
        // Open: copy-all heads the list, each code has its own copy button.
        div()
            .flex()
            .flex_col()
            .px(px(14.))
            .py(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(div().flex_1().text_size(px(11.)).text_color(rgb(MUTE)).child(t("Backup codes")))
                    .child(reveal)
                    .child(copy_all),
            )
            .children(codes.iter().enumerate().map(|(index, code)| {
                let is_used = code.used_at.is_some();
                let text = code_chars(code.code.expose()).when(is_used, |text| text.line_through().text_color(rgb(MUTE)));
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(30.))
                    .child(
                        theme::tabbable(
                            div()
                                .id(SharedString::from(format!("used-backup_code-{index}")))
                                .size(px(24.))
                                .flex_shrink_0()
                                .rounded(px(6.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|style| style.bg(theme::hover()))
                                .child(icon(if is_used { "Check" } else { "Square" }, if is_used { theme::SUCCESS } else { DIM }, 14.)),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_backup_code(index, cx))),
                    )
                    .child(text)
                    .children(code.used_at.map(|ms| {
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(MUTE))
                            .child(tr!("used · {time}", time = relative_time(ms).to_lowercase()))
                    }))
                    .child(div().flex_1())
                    .child(
                        icon_button(SharedString::from(format!("copy-backup_code-{index}")), "Copy", DIM)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.revealed = Some(("backup_codes".into(), Instant::now()));
                                this.copy_value(&format!("backup_code-{index}"), t("Backup code"), cx);
                            })),
                    )
            }))
            .child(
                div()
                    .mt(px(4.))
                    .text_size(px(11.))
                    .text_color(rgb(MUTE))
                    .child(tr!("{summary} · Check off each code after you use it", summary)),
            )
            .into_any_element()
    }

    /// The list stays open.
    fn toggle_backup_code(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(id) = self.selected else {
            return;
        };
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        let result = vault.details(id).and_then(|mut details| {
            let code = details.backup_codes.get_mut(index).ok_or(keycove_core::Error::NotFound)?;
            code.used_at = match code.used_at {
                Some(_) => None,
                None => Some(keycove_core::now_ms()),
            };
            let used_at = code.used_at;
            let overview = vault.entry(id).ok_or(keycove_core::Error::NotFound)?.overview.clone();
            vault.update(id, overview, Some(&details))?;
            Ok(used_at)
        });
        match result {
            Ok(used_at) => {
                if let Some((shown, details)) = self.details.as_mut()
                    && *shown == id
                    && let Some(code) = details.backup_codes.get_mut(index)
                {
                    code.used_at = used_at;
                }
                self.revealed = Some(("backup_codes".into(), Instant::now()));
            }
            Err(error) => self.notify_toast(tr!("Couldn’t save: {error}", error), cx),
        }
        cx.notify();
    }

    fn password_row(&self, password: &detail::Row, cx: &mut Context<Self>) -> AnyElement {
        let meter = strength_meter(&password.value);
        self.field_row_with(password, Some(meter), cx)
    }

    fn copy_totp(&mut self, cx: &mut Context<Self>) {
        let code = self
            .details
            .as_ref()
            .and_then(|(_, details)| details.totp.as_ref())
            .and_then(|totp| totp.code_now().ok());
        if let Some(code) = code {
            self.copy(&code, t("Code"), true, cx);
        }
    }

    /// Live code entity, kept between frames.
    fn live_code(&self, id: ItemId, totp: &Totp, style: live_code::LiveStyle, cx: &mut Context<Self>) -> Entity<live_code::LiveCode> {
        let key = (id, style == live_code::LiveStyle::Card);
        let existing = self.live_codes.borrow().get(&key).cloned();
        if let Some(view) = existing {
            view.update(cx, |view, _| view.set(totp));
            return view;
        }
        let view = cx.new(|_| live_code::LiveCode::new(live_code::copy(totp), style));
        self.live_codes.borrow_mut().insert(key, view.clone());
        view
    }

    fn totp_row(&self, id: ItemId, totp: &Totp, cx: &mut Context<Self>) -> AnyElement {
        row(
            t("One-time code"),
            div()
                .id("totp-code")
                .pt(px(2.))
                .px(px(6.))
                .ml(px(-6.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|style| style.bg(theme::hover()))
                .child(self.live_code(id, totp, live_code::LiveStyle::Detail, cx))
                .on_click(cx.listener(|this, _, _, cx| this.copy_totp(cx))),
            vec![
                icon_button("copy-totp", "Copy", DIM)
                    .on_click(cx.listener(|this, _, _, cx| this.copy_totp(cx)))
                    .into_any_element(),
            ],
        )
    }

    /// Icon of a login on the same site (for an authenticator with an address).
    fn site_icon_for(&self, overview: &keycove_core::model::Overview) -> Option<String> {
        let sites: Vec<String> = overview
            .urls
            .iter()
            .map(|url| keycove_core::model::registrable_domain(url).to_lowercase())
            .filter(|site| !site.is_empty())
            .collect();
        if sites.is_empty() {
            return None;
        }
        self.vault().entries().iter().find_map(|entry| {
            let other = &entry.overview;
            (other.kind == ItemKind::Login && !other.trashed)
                .then(|| other.icon())
                .flatten()
                .filter(|_| other.urls.iter().any(|url| sites.contains(&keycove_core::model::registrable_domain(url).to_lowercase())))
                .map(str::to_owned)
        })
    }

    /// A login's code opens the login; an authenticator opens itself.
    fn open_from_codes(&mut self, id: ItemId, cx: &mut Context<Self>) {
        self.set_category(Category::All, cx);
        self.select(Some(id), cx);
    }

    fn render_authenticators(&self, cx: &mut Context<Self>) -> AnyElement {
        let view = cx.weak_entity();
        let tiles = self.authenticators.iter().enumerate().map(|(index, (id, title, account, totp))| {
            let id = *id;
            let entry = self.vault().entry(id);
            let in_login = entry.is_some_and(|entry| entry.overview.kind == ItemKind::Login);
            // Site icon when available, else the letter.
            let badge = match entry {
                Some(entry) if entry.overview.icon().is_none() && !in_login => self
                    .site_icon_for(&entry.overview)
                    .and_then(|icon| crate::site_icon::tile(&icon, 24.))
                    .unwrap_or_else(|| item_badge(&entry.overview, 24.)),
                Some(entry) => item_badge(&entry.overview, 24.),
                None => monogram(ItemKind::Authenticator, title, 24.).into_any_element(),
            };
            let live = self.live_code(id, totp, live_code::LiveStyle::Card, cx);
            let open_label = if in_login { t("Go to login") } else { t("Open item") };
            let menu_view = view.clone();
            theme::tabbable(
                panel()
                    .id(SharedString::from(format!("tile-{index}")))
                    // As many columns as fit, equal widths (see the fillers below).
                    .flex_grow()
                    .flex_basis(px(CODE_CARD_MIN))
                    .min_w(px(CODE_CARD_MIN))
                    .flex()
                    .flex_col()
                    .rounded(px(10.))
                    .overflow_hidden()
                    .pt(px(12.))
                    .px(px(14.))
                    .cursor_pointer()
                    .hover(|style| style.border_color(rgb(theme::LINE_STRONG)).bg(theme::field())),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .child(badge)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(one_line(title.clone()).text_size(px(12.5)).font_weight(FontWeight::MEDIUM))
                            .child(one_line(if in_login { SharedString::from(format!("{account} · {}", t("linked to login"))) } else { account.clone() }).text_size(px(11.)).text_color(rgb(MUTE))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_shrink_0()
                            .when(!in_login, |buttons| {
                                buttons.child(
                                    icon_button(SharedString::from(format!("tile-link-{index}")), "Link", MUTE).on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.start_link(id, cx);
                                        }),
                                    ),
                                )
                            })
                            .child(
                                icon_button(SharedString::from(format!("tile-edit-{index}")), "Pencil", MUTE).on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.open_editor(Some(id), window, cx);
                                    }),
                                ),
                            )
                            .child(
                                icon_button(SharedString::from(format!("tile-open-{index}")), "ChevronRight", MUTE).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.open_from_codes(id, cx);
                                    }),
                                ),
                            ),
                    ),
            )
            .child(live)
            .on_click(cx.listener(move |this, _, _, cx| {
                let code = this.authenticators.get(index).and_then(|(id, _, _, totp)| Some((*id, totp.code_now().ok()?)));
                if let Some((id, code)) = code {
                    this.copy_for(Some(id), &code, t("Code"), true, cx);
                }
            }))
            .context_menu(move |menu, _, _| {
                let action = |view: gpui::WeakEntity<VaultView>, what: CodeMenu| {
                    move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut gpui::App| {
                        let _ = view.update(cx, |this, cx| match what {
                            CodeMenu::Copy => {
                                let code = this.authenticators.get(index).and_then(|(id, _, _, totp)| Some((*id, totp.code_now().ok()?)));
                                if let Some((id, code)) = code {
                                    this.copy_for(Some(id), &code, t("Code"), true, cx);
                                }
                            }
                            CodeMenu::Open => this.open_from_codes(id, cx),
                            CodeMenu::Edit => this.open_editor(Some(id), window, cx),
                            CodeMenu::Link => this.start_link(id, cx),
                        });
                    }
                };
                let menu = menu
                    .item(PopupMenuItem::new(t("Copy code")).on_click(action(menu_view.clone(), CodeMenu::Copy)))
                    .item(PopupMenuItem::new(open_label).on_click(action(menu_view.clone(), CodeMenu::Open)))
                    .item(PopupMenuItem::new(t("Edit")).on_click(action(menu_view.clone(), CodeMenu::Edit)));
                if in_login {
                    menu
                } else {
                    menu.item(PopupMenuItem::new(t("Link to a login")).on_click(action(menu_view.clone(), CodeMenu::Link)))
                }
            })
            .into_any_element()
        });
        let mut tiles: Vec<AnyElement> = tiles.collect();
        // Zero-height fillers keep the last row from stretching.
        if !tiles.is_empty() {
            tiles.extend((0..8).map(|_| div().flex_grow().flex_basis(px(CODE_CARD_MIN)).min_w(px(CODE_CARD_MIN)).h(px(0.)).into_any_element()));
        }
        let rows = [div().flex().flex_wrap().gap(px(10.)).children(tiles)];
        div()
            .flex_1()
            .flex()
            .flex_col()
            .child(
                page_title(t("Authenticator"), Some(self.authenticators.len()))
                    .pb(px(14.))
                    .child(div().text_size(px(12.)).text_color(rgb(MUTE)).child(t("· click code to copy")))
                    .child(div().flex_1())
                    .child(
                        theme::secondary_button("add-otp")
                            .child(icon("Plus", DIM, 13.))
                            .child(t("Add Authenticator"))
                            .on_click(cx.listener(|this, _, window, cx| this.open_editor(None, window, cx))),
                    ),
            )
            .child(
                div()
                    .id("otp-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .children(rows)
                            .when(self.authenticators.is_empty(), |list| {
                                list.child(
                                    div()
                                        .pt(px(40.))
                                        .text_center()
                                        .text_color(rgb(MUTE))
                                        .child(t("No items with 2FA codes. You can add an Authenticator to a login.")),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }
}

/// Narrowest code card where code and seconds still fit on one line.
const CODE_CARD_MIN: f32 = 230.;

#[derive(Clone, Copy)]
enum CodeMenu {
    Copy,
    Open,
    Edit,
    Link,
}

enum ListLine {
    Item(ItemId),
    /// `open` when its logins show under it.
    Site { site: String, ids: Vec<ItemId>, open: bool },
    Member(ItemId),
}

const SITE_INDENT: f32 = 22.;

/// Ordered by `organize::sort_site`.
struct SiteLogin<'a> {
    id: ItemId,
    overview: &'a keycove_core::Overview,
}

impl keycove_core::organize::SiteMember for SiteLogin<'_> {
    fn title(&self) -> &str {
        &self.overview.title
    }
    fn subtitle(&self) -> &str {
        &self.overview.subtitle
    }
    fn used_at(&self) -> Option<i64> {
        self.overview.used_at
    }
    fn updated_at(&self) -> i64 {
        self.overview.updated_at
    }
    fn favorite(&self) -> bool {
        self.overview.favorite
    }
}

/// Drawn under the pointer as its title.
#[derive(Clone)]
struct CardDrag {
    id: ItemId,
    title: String,
}

impl gpui::Render for CardDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(12.))
            .py(px(8.))
            .rounded(px(8.))
            .bg(theme::raised())
            .border_1()
            .border_color(rgb(accent_text()))
            .text_size(px(12.5))
            .font_weight(FontWeight::MEDIUM)
            .child(self.title.clone())
    }
}

#[derive(Clone, Copy)]
enum CardCopy {
    Username,
    Password,
    Code,
}

fn list_heading(name: &str, count: usize) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(8.))
        .pt(px(10.))
        .pb(px(4.))
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(MUTE))
        .child(name.to_owned())
        .child(div().font_family(MONO).text_size(px(10.)).text_color(rgb(theme::LINE_STRONG)).child(count.to_string()))
        .into_any_element()
}

/// Card tile for cards, site icon for logins that have one, a letter otherwise.
pub(crate) fn item_badge(overview: &keycove_core::model::Overview, size: f32) -> AnyElement {
    if (overview.kind.has_values() || overview.kind == ItemKind::Document) && overview.icon().is_none() {
        return theme::glyph_tile(crate::item_kinds::glyph(overview.kind), size);
    }
    if overview.kind != ItemKind::Card {
        return overview
            .icon()
            .and_then(|icon| crate::site_icon::tile(icon, size))
            .unwrap_or_else(|| monogram(overview.kind, &overview.title, size));
    }
    let text = |key: &str| overview.extra.get(key).and_then(|value| value.as_str());
    let network = text(crate::cards::NETWORK_KEY).and_then(crate::cards::Network::from_name);
    crate::card_art::square_thumbnail(text(crate::cards::ISSUER_KEY), network, &overview.title, size)
}

const LIST_BADGE: f32 = 36.;
/// Narrowest site card; cards share the rest of the width.
const CARD_MIN: f32 = 220.;

fn group(rows: Vec<AnyElement>) -> AnyElement {
    let count = rows.len();
    well()
        .flex()
        .flex_col()
        .overflow_hidden()
        .children(rows.into_iter().enumerate().map(move |(index, row)| {
            // GPUI clips to the box, not its corners: end rows round their own or the hover fill pokes out.
            let inner = px(9.);
            div()
                .when(index + 1 < count, |row| row.border_b_1().border_color(rgb(theme::LINE)))
                .when(index == 0, |row| row.rounded_t(inner))
                .when(index + 1 == count, |row| row.rounded_b(inner))
                .hover(|style| style.bg(theme::field()))
                .child(row)
        }))
        .into_any_element()
}

fn row(label: &str, value: impl IntoElement, actions: Vec<AnyElement>) -> AnyElement {
    row_with(label, None, value, actions)
}

/// `beside` sits on the label's line.
fn row_with(label: &str, beside: Option<AnyElement>, value: impl IntoElement, actions: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .px(px(16.))
        .py(px(11.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .mb(px(3.))
                        .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(label.to_owned()))
                        .children(beside),
                )
                .child(div().text_size(px(13.5)).child(value)),
        )
        .children(actions)
        .into_any_element()
}

fn strength_meter(password: &str) -> AnyElement {
    let (lit, color, label) = password_strength(password);
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(div().flex().gap(px(2.)).children((0..5).map(move |index| {
            div().w(px(10.)).h(px(4.)).rounded(px(2.)).bg(rgb(if index < lit { color } else { theme::LINE_STRONG }))
        })))
        .child(div().text_size(px(10.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(color)).child(label))
        .into_any_element()
}

/// Empties clockwise as time runs out, seconds left inside.
fn countdown_ring(fraction: f32, left: u32, low: bool, size: f32) -> impl IntoElement {
    use std::f32::consts::{FRAC_PI_2, TAU};
    let color = if low { WARN } else { accent() };
    let fraction = fraction.clamp(0., 1.);
    div()
        .relative()
        .size(px(size))
        .flex_shrink_0()
        .child(
            gpui::canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let stroke = 2.5;
                    let radius = (size - stroke) / 2.;
                    let center = bounds.center();
                    let at = |turn: f32| {
                        let angle = turn * TAU - FRAC_PI_2;
                        gpui::point(center.x + px(radius * angle.cos()), center.y + px(radius * angle.sin()))
                    };
                    // Quarter turns at most, so every arc has one clear direction.
                    let mut arc = |from: f32, to: f32, color: u32| {
                        let mut path = gpui::PathBuilder::stroke(px(stroke));
                        path.move_to(at(from));
                        let mut start = from;
                        while start < to - 0.0001 {
                            let end = (start + 0.25).min(to);
                            path.arc_to(gpui::point(px(radius), px(radius)), px(0.), false, true, at(end));
                            start = end;
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(path, rgb(color));
                        }
                    };
                    arc(0., 1., theme::LINE_STRONG);
                    if fraction > 0.001 {
                        arc(1. - fraction, 1., color);
                    }
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .font_family(MONO)
                .text_size(px(9.5))
                .text_color(rgb(if low { WARN } else { DIM }))
                .child(left.to_string()),
        )
}

/// For expired or expiring cards.
fn alert_tag(text: &'static str, color: u32) -> AnyElement {
    div()
        .px(px(5.))
        .h(px(16.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .bg(gpui::Rgba { a: 0.14, ..rgb(color) })
        .font_family(MONO)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(9.))
        .text_color(rgb(color))
        .child(text)
        .into_any_element()
}

/// Trailing list row mark (code, passkey).
fn glyph_tag(glyph: &'static str, color: u32) -> gpui::Div {
    div().size(px(22.)).flex_shrink_0().flex().items_center().justify_center().child(icon(glyph, color, 15.))
}

/// One element per character, like [`spelled`], to keep the code out of the text cache.
fn code_chars(text: &str) -> gpui::Div {
    div()
        .flex()
        .font_family(MONO)
        .text_size(px(13.))
        .children(text.chars().map(|c| div().child(c.to_string())))
}

fn dots(count: usize) -> impl IntoElement {
    div()
        .font_family(MONO)
        .text_size(px(14.))
        .child("•".repeat(count.clamp(8, 16)))
}

/// One element per character: GPUI caches shaped text by content, so this keeps secrets out.
fn spelled(text: &str) -> impl IntoElement {
    div()
        .flex()
        .flex_wrap()
        .font_family(MONO)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(14.))
        .children(text.chars().map(|c| {
            let color = if c.is_ascii_digit() {
                accent_text()
            } else if c.is_alphabetic() {
                TEXT
            } else {
                WARN
            };
            let mut buffer = [0u8; 4];
            div().text_color(rgb(color)).child(SharedString::from(c.encode_utf8(&mut buffer).to_owned()))
        }))
}

/// `key` is new for each toast so it animates.
fn toast(text: SharedString, key: SharedString) -> impl IntoElement {
    div()
        .absolute()
        .bottom(px(20.))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(crate::motion::toast(
            theme::float_pane()
                .border_color(theme::ink(0.16))
                .h(px(38.))
                .pl(px(7.))
                .pr(px(16.))
                .rounded_full()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .size(px(24.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme::alpha(theme::accent(), 0.22))
                        .border_1()
                        .border_color(theme::alpha(theme::accent(), 0.35))
                        .child(icon("Check", theme::accent_text(), 12.)),
                )
                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(theme::TEXT)).child(text)),
            key,
            TOAST_LIFE,
        ))
}

/// Pattern-aware strength: (level 1-5, colour, label).
fn password_strength(password: &str) -> (usize, u32, &'static str) {
    use keycove_core::strength::{Strength, estimate};
    let estimate = estimate(password);
    // Shared labels ("Very common" for well-known passwords).
    let (level, color) = match estimate.strength {
        Strength::VeryStrong => (5, theme::SUCCESS),
        Strength::Strong => (4, theme::SUCCESS),
        Strength::Fair => (3, WARN),
        Strength::Weak => (2, theme::DANGER),
        Strength::VeryWeak => (1, theme::DANGER),
    };
    (level, color, estimate.label())
}

pub(crate) fn relative_time(ms: i64) -> String {
    let seconds = (keycove_core::now_ms() - ms).max(0) / 1000;
    match seconds {
        0..60 => t("Just now").into(),
        60..3600 => tr!("{minutes} min ago", minutes = seconds / 60),
        3600..86400 => tr!("{hours} hr ago", hours = seconds / 3600),
        _ => tr!("{days} {days|day|days} ago", days = seconds / 86400),
    }
}
