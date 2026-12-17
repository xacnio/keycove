//! The open vault: sidebar, item list, item details, authenticator grid and generator.

use keycove_i18n::{t, tr};
use crate::editor::{Editor, EditorEvent};
use crate::generator_view::GeneratorView;
use crate::store::Settings;
use crate::theme::{
    self, accent, accent_text, DIM, LINK, MONO, MUTE, TEXT, WARN, icon, icon_button, monogram, one_line, panel,
    primary_button, well,
};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Subscription, Window, div, relative, rgb, uniform_list};
use crate::theme::px;
use gpui_component::input::{Input, InputEvent, InputState};
use keycove_core::model::{BackupCode, Details, ItemKind};
use keycove_core::totp::{Totp, unix_seconds};
use keycove_core::vault::UnlockedVault;
use keycove_core::{ItemId, SecretString};
use std::time::{Duration, Instant};

mod agent_settings;
mod appearance;
mod audit_page;
mod backup_page;
mod cert_rows;
mod emails_page;
mod custom_rows;
pub(crate) mod file_rows;
mod file_preview;
mod pdf_view;
mod bridge_api;
mod cloud_sync;
mod look_sync;
mod linking;
mod protected;
mod quick_add;
pub mod quick_api;
mod quick_settings;
mod save_offer;
mod totp_offer;
mod value_rows;
mod vault_conflict;
mod wifi_qr;
mod kit_page;
mod settings_page;
mod site_icons;
pub mod ssh_keys;

/// What the open vault asks of the app around it.
pub enum VaultEvent {
    /// Put the vault staged next to this one (see `Vault::stage_replacement`) in its place: the
    /// person chose another vault from Google Drive and its credentials opened it.
    Replace {
        vault_key: keycove_crypto::Key,
        secret_key: keycove_crypto::AccountSecretKey,
    },
}

impl gpui::EventEmitter<VaultEvent> for VaultView {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Category {
    All,
    Favorites,
    Kind(ItemKind),
    Authenticator,
    Trash,
    Generator,
    Audit,
    Emails,
    Settings,
}

/// Which cards the card list shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CardFilter {
    All,
    Credit,
    Debit,
    Virtual,
}

impl CardFilter {
    const ALL: [CardFilter; 4] = [Self::All, Self::Credit, Self::Debit, Self::Virtual];

    fn label(self) -> &'static str {
        t(self.label_key())
    }

    // Also used in element IDs, which stay the same in every language.
    fn label_key(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Credit => "Credit",
            Self::Debit => "Debit",
            Self::Virtual => "Virtual",
        }
    }

    fn keeps(self, overview: &keycove_core::Overview) -> bool {
        use crate::cards::{Kind, stamped_kind, stamped_virtual};
        match self {
            Self::All => true,
            Self::Credit => matches!(stamped_kind(&overview.extra), Some(Kind::Credit | Kind::Charge)),
            Self::Debit => matches!(stamped_kind(&overview.extra), Some(Kind::Debit | Kind::Prepaid)),
            Self::Virtual => stamped_virtual(&overview.extra) == Some(true),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Recent,
    Name,
}

pub struct VaultView {
    vault: Option<UnlockedVault>,
    settings: Settings,
    category: Category,
    sort: Sort,
    card_filter: CardFilter,
    search: Entity<InputState>,
    selected: Option<ItemId>,
    /// Secrets of the selected item only; dropped (and wiped) when the selection changes.
    details: Option<(ItemId, Details)>,
    /// The selected item's notes, in a read-only box so they can be selected and copied.
    /// Made when first shown and dropped with the details.
    notes_view: Option<Entity<InputState>>,
    /// The selected item's 2FA backup codes while they are revealed, likewise.
    revealed: Option<(SharedString, Instant)>,
    authenticators: Vec<(ItemId, SharedString, SharedString, Totp)>,
    /// The linking panel lists every candidate, not just the matching ones.
    link_open: bool,
    /// The file whose Remove button is showing, waiting for a second click.
    removing_file: Option<String>,
    /// The selected file item's picture, opened to show; dropped with the details.
    file_preview: Option<file_preview::FilePreview>,
    /// The selected file item's file was hidden by the user, so it isn't shown again by itself.
    preview_dismissed: bool,
    /// PDFs are shown in the dark look (pages turned dark to match the app) rather than as printed.
    pdf_dark: bool,
    /// The small window a login from the browser is typed in, while it is open.
    quick_add: Option<gpui::WindowHandle<gpui_component::Root>>,
    /// The open "save this login?" window, if any.
    save_offer: Option<gpui::WindowHandle<gpui_component::Root>>,
    /// The open "add this two-factor key?" window, if any.
    totp_offer: Option<gpui::WindowHandle<gpui_component::Root>>,
    totp_offer_view: Option<gpui::WeakEntity<totp_offer::TotpOffer>>,
    /// Backup codes copied on a site whose key has not shown yet: (site, codes, when).
    pending_backup_codes: Option<(String, SecretString, Instant)>,
    /// The item a site's key was just kept with, for the backup codes that may follow.
    recent_totp: Option<(String, ItemId, Instant)>,
    /// Hashes of the two-factor keys offered since the vault was opened, so a page that shows
    /// one (or redraws it) asks only once.
    offered_totps: std::collections::HashSet<String>,
    editor: Option<Entity<Editor>>,
    generator: Entity<GeneratorView>,
    toast: Option<(SharedString, Instant)>,
    /// Counts toasts, so each new one plays its entrance.
    toast_serial: usize,
    /// Bumped when the page changes, so the new page's rows play their entrance.
    view_epoch: usize,
    /// When `view_epoch` last changed: rows play their entrance only just after it, not as they
    /// scroll into view later.
    epoch_at: Instant,
    settings_page: settings_page::State,
    site_icons: site_icons::State,
    audit_page: audit_page::State,
    emails_page: emails_page::State,
    cloud: cloud_sync::State,
    backup: backup_page::State,
    protected: protected::State,
    _subscriptions: Vec<Subscription>,
}

impl VaultView {
    pub fn new(vault: UnlockedVault, settings: Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search sites, users, notes…")));
        let generator = cx.new(|cx| GeneratorView::new(settings.clipboard_seconds, cx));
        let mut subscriptions = vec![cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.select_first_visible(cx);
                cx.notify();
            }
        })];
        let (settings_page, page_subscriptions) = settings_page::State::new(window, cx);
        subscriptions.extend(page_subscriptions);
        let (backup, backup_subscription) = backup_page::State::new(window, cx);
        subscriptions.push(backup_subscription);
        let (protected, protected_subscriptions) = protected::State::new(window, cx);
        subscriptions.extend(protected_subscriptions);
        crate::platform::exclude_from_capture(window);
        let mut view = Self {
            vault: Some(vault),
            settings,
            category: Category::All,
            sort: Sort::Recent,
            card_filter: CardFilter::All,
            search,
            selected: None,
            details: None,
            notes_view: None,
            revealed: None,
            authenticators: Vec::new(),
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
            toast_serial: 0,
            view_epoch: 0,
            epoch_at: Instant::now(),
            settings_page,
            site_icons: site_icons::State::default(),
            audit_page: audit_page::State::default(),
            emails_page: emails_page::State::default(),
            cloud: cloud_sync::State::load(),
            backup,
            protected,
            _subscriptions: subscriptions,
        };
        view.select_first_visible(cx);
        view.check_hello(cx);
        view.fetch_missing_icons(cx);
        view
    }

    /// Development: start on a given page (`otp`, `generator`, `card`, `edit`).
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
                    self.revealed = Some(("value-seed".into(), Instant::now()));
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
                self.revealed = Some(("cvv".into(), Instant::now()));
            }
            "reveal" => {
                self.revealed = Some(("password".into(), Instant::now()));
            }
            "edit" => self.open_editor(self.selected, window, cx),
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
                    // Codes copied before the key showed.
                    let codes = SecretString::new("1234 5678\n2345 6789\n3456 7890\n4567 8901\n5678 9012");
                    self.pending_backup_codes = Some(("example.net".into(), codes, Instant::now()));
                }
                if let Ok(totp) = Totp::from_uri(uri) {
                    self.offer_totp(url.into(), totp, crate::demo::icon_named("dark"), cx);
                }
            }
            "backupoffer" => {
                let github = self.vault().entries().iter().find(|entry| entry.overview.title == "GitHub").map(|entry| entry.id);
                if let Some(id) = github {
                    self.recent_totp = Some(("github.com".into(), id, Instant::now()));
                    let codes = SecretString::new("a1b2c-3d4e5\nf6a7b-8c9d0\n1a2b3-c4d5e\n6f7a8-b9c0d");
                    self.receive_backup_codes("https://github.com/settings/two_factor_authentication/setup/intro", codes, cx);
                }
            }
            "codes" | "codesreveal" => {
                let github = self.vault().entries().iter().find(|entry| entry.overview.title == "GitHub").map(|entry| entry.id);
                if let Some(id) = github {
                    let codes = SecretString::new("a1b2c-3d4e5\nf6a7b-8c9d0\n1a2b3-c4d5e\n6f7a8-b9c0d\ne1f2a-3b4c5");
                    let _ = self.save_backup_codes(id, codes, cx);
                    self.select(Some(id), cx);
                    // One already used, a day ago.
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
                // Drawn stand-ins for what the browser would send.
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
            "conflict" | "conflict-keep" | "conflict-take" => self.demo_conflict(page, window, cx),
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
                // Once laid out, down to the agent's block.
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

    /// Development: a protected section with the password "bolumdemo1".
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
        self.details = None;
        self.file_preview = None;
        self.notes_view = None;
        self.authenticators.clear();
        self.editor = None;
        self.settings_page.clear(cx);
        self.backup.clear(cx);
        self.protected.clear(cx);
        self.forget_audit();
        self.forget_emails();
        self.vault.take()
    }

    /// Called once a second by the root view.
    pub fn tick(&mut self, cx: &mut Context<Self>) {
        if let Some((_, since)) = self.revealed
            && since.elapsed() > Duration::from_secs(u64::from(self.settings.reveal_seconds)) {
                self.revealed = None;
            }
        if let Some((_, since)) = &self.toast
            && since.elapsed() > TOAST_LIFE {
                self.toast = None;
            }
        self.cloud_tick(cx);
        self.section_tick(cx);
        cx.notify();
    }

    fn vault(&self) -> &UnlockedVault {
        self.vault.as_ref().expect("vault is open while the view exists")
    }

    fn query(&self, cx: &Context<Self>) -> String {
        self.search.read(cx).value().trim().to_lowercase()
    }

    fn visible(&self, cx: &Context<Self>) -> Vec<ItemId> {
        let Some(vault) = self.vault.as_ref() else {
            return Vec::new();
        };
        let query = self.query(cx);
        let mut entries: Vec<_> = vault
            .entries()
            .iter()
            // What the locked section holds has no title to show; its page asks for the password.
            .filter(|entry| !entry.locked)
            .filter(|entry| {
                let overview = &entry.overview;
                let in_category = match self.category {
                    Category::Trash => overview.trashed,
                    _ if overview.trashed => false,
                    Category::All | Category::Generator | Category::Audit | Category::Emails | Category::Settings => true,
                    Category::Favorites => overview.favorite,
                    Category::Kind(kind) => overview.kind == kind,
                    Category::Authenticator => overview.has_totp,
                };
                let filtered = match self.category {
                    Category::Kind(ItemKind::Card) => self.card_filter.keeps(overview),
                    _ => true,
                };
                in_category
                    && filtered
                    && (query.is_empty()
                        || overview.title.to_lowercase().contains(&query)
                        || overview.subtitle.to_lowercase().contains(&query)
                        || overview.urls.iter().any(|url| url.to_lowercase().contains(&query)))
            })
            .collect();
        match self.sort {
            Sort::Recent => entries.sort_by_key(|entry| {
                std::cmp::Reverse(entry.overview.used_at.unwrap_or(entry.overview.updated_at))
            }),
            Sort::Name => entries.sort_by_cached_key(|entry| entry.overview.title.to_lowercase()),
        }
        entries.into_iter().map(|entry| entry.id).collect()
    }

    fn count(&self, category: Category) -> usize {
        let Some(vault) = self.vault.as_ref() else {
            return 0;
        };
        vault
            .entries()
            .iter()
            .filter(|entry| {
                let overview = &entry.overview;
                // The locked section's items count only under their own kind.
                if entry.locked && !matches!(category, Category::Kind(_)) {
                    return false;
                }
                match category {
                    Category::Trash => overview.trashed,
                    _ if overview.trashed => false,
                    Category::All | Category::Generator | Category::Audit | Category::Emails | Category::Settings => true,
                    Category::Favorites => overview.favorite,
                    Category::Kind(kind) => overview.kind == kind,
                    Category::Authenticator => overview.has_totp,
                }
            })
            .count()
    }

    fn select_first_visible(&mut self, cx: &mut Context<Self>) {
        let first = self.visible(cx).first().copied();
        if self.selected.is_none_or(|id| !self.visible(cx).contains(&id)) {
            self.select(first, cx);
        }
    }

    fn select(&mut self, id: Option<ItemId>, cx: &mut Context<Self>) {
        self.revealed = None;
        self.details = None;
        self.notes_view = None;
        self.link_open = false;
        self.removing_file = None;
        self.file_preview = None;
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

    fn set_category(&mut self, category: Category, cx: &mut Context<Self>) {
        self.category = category;
        self.view_epoch += 1;
        self.epoch_at = Instant::now();
        self.editor = None;
        self.authenticators.clear();
        if category == Category::Authenticator {
            self.load_authenticators(cx);
        }
        // The audit's answers (breach checks included) stay until the vault locks.
        if category == Category::Audit {
            self.run_audit(cx);
        }
        if category == Category::Emails {
            self.load_emails(cx);
        }
        self.selected = None;
        self.select_first_visible(cx);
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

    pub fn notify_toast(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.toast = Some((text.into(), Instant::now()));
        self.toast_serial += 1;
        cx.notify();
    }

    /// Copies a secret, marks the item used and wipes the clipboard after the configured time.
    fn copy(&mut self, text: &str, what: &str, cx: &mut Context<Self>) {
        let seconds = self.copy_and_clear(text, cx);
        if let Some(id) = self.selected
            && let Some(vault) = self.vault.as_mut() {
                let _ = vault.edit_overview(id, |overview| overview.used_at = Some(keycove_core::now_ms()));
            }
        self.notify_toast(tr!("{what} copied · Clipboard clears in {seconds} sec", what, seconds), cx);
    }

    /// Copies with the clipboard protections and schedules the wipe. Returns the delay.
    fn copy_and_clear(&mut self, text: &str, cx: &mut Context<Self>) -> u32 {
        let token = crate::platform::copy_secret(text, cx);
        let seconds = self.settings.clipboard_seconds;
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(Duration::from_secs(u64::from(seconds))).await;
            let _ = cx.update(|cx| crate::platform::clear_clipboard_if_unchanged(token, cx));
        })
        .detach();
        seconds
    }

    /// A copy the browser extension asked for (a 2FA code or a generated password).
    pub(super) fn copy_from_browser(&mut self, text: &str, cx: &mut Context<Self>) {
        let seconds = self.copy_and_clear(text, cx);
        self.notify_toast(tr!("Copied from browser · Clipboard clears in {seconds} sec", seconds), cx);
    }

    fn open_editor(&mut self, id: Option<ItemId>, window: &mut Window, cx: &mut Context<Self>) {
        // A new file is picked from disk; it needs no form.
        if id.is_none() && self.category == Category::Kind(ItemKind::Document) {
            self.pick_new_files(window, cx);
            return;
        }
        let kind = match self.category {
            Category::Kind(kind) => kind,
            Category::Authenticator => ItemKind::Authenticator,
            _ => ItemKind::Login,
        };
        self.open_editor_for(id, kind, window, cx);
    }

    fn open_editor_for(&mut self, id: Option<ItemId>, kind: ItemKind, window: &mut Window, cx: &mut Context<Self>) {
        let existing = id.and_then(|id| {
            let vault = self.vault();
            Some((id, vault.entry(id)?.overview.clone(), vault.details(id).ok()?))
        });
        let hidden: Vec<ItemKind> = crate::item_kinds::ADDABLE
            .into_iter()
            .filter(|&kind| self.settings.hidden_nav.iter().any(|id| id == crate::item_kinds::id(kind)))
            .collect();
        let editor = cx.new(|cx| {
            let mut editor = Editor::new(existing, kind, window, cx);
            editor.hide_kinds(hidden);
            editor
        });
        self._subscriptions.push(cx.subscribe_in(&editor, window, |this, _, event, _, cx| {
            match event {
                EditorEvent::Cancel => this.editor = None,
                EditorEvent::Save(id, overview, details) => {
                    if this.store(*id, (**overview).clone(), details, cx).is_some() {
                        this.editor = None;
                    }
                }
            }
            cx.notify();
        }));
        self.editor = Some(editor);
        cx.notify();
    }

    /// Writes an edited or new item to the vault and selects it. None when it could not be saved.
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
                self.borrow_icon(id, cx);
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
        // Pages that fill the content area get the same margins.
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
        // Pages fade in when switched to; an item's details and the editor rise into place.
        let epoch = self.view_epoch;
        let page = |content: AnyElement| {
            crate::motion::fade(div().flex_1().min_w_0().flex().child(page(content)), SharedString::from(format!("page-{epoch}")))
        };
        let detail_key: SharedString = match (&self.editor, self.selected) {
            (Some(editor), _) => format!("editor-{}", editor.entity_id()).into(),
            (None, Some(id)) => format!("detail-{id}").into(),
            (None, None) => "detail-none".into(),
        };
        let main: AnyElement = match self.category {
            Category::Generator => page(self.generator.clone().into_any_element()),
            Category::Settings => page(self.render_settings(cx)),
            Category::Audit => page(self.render_audit(cx)),
            Category::Emails => page(self.render_emails(window, cx)),
            Category::Authenticator if self.editor.is_none() => page(self.render_authenticators(cx)),
            _ if self.editor.is_none() && self.section_locked_here() => page(self.render_section_lock(cx)),
            _ => div()
                .flex_1()
                .flex()
                .min_w_0()
                .child(self.render_list(cx))
                .child(crate::motion::enter(
                    // Spare room goes to the list first, up to its widest, then to the detail.
                    div()
                        .flex_basis(px(DETAIL_WIDTH + 48.))
                        .flex_shrink()
                        .flex_grow()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .child(self.render_detail(window, cx)),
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
            .children(self.render_conflict(cx))
            .children(self.toast.as_ref().map(|(text, _)| {
                toast(text.clone(), SharedString::from(format!("toast-{}", self.toast_serial)))
            }))
    }
}

/// How long a toast stays.
const TOAST_LIFE: Duration = Duration::from_millis(2600);

#[derive(Clone, Copy, PartialEq, Eq)]
enum NavGroup {
    Top,
    Categories,
    Technical,
    Tools,
}

/// A sidebar entry that can be hidden in the settings. "All items", the trash and the settings
/// always stay.
struct NavEntry {
    id: &'static str,
    glyph: &'static str,
    label: &'static str,
    category: Category,
    group: NavGroup,
    counted: bool,
}

fn nav_entries() -> Vec<NavEntry> {
    let entry = |id, glyph, label, category, group| NavEntry { id, glyph, label, category, group, counted: true };
    let mut entries = vec![
        entry("fav", "Star", t("Favorites"), Category::Favorites, NavGroup::Top),
        entry("login", "User", t("Logins"), Category::Kind(ItemKind::Login), NavGroup::Categories),
        entry("otp", "Clock", t("Authenticator"), Category::Authenticator, NavGroup::Categories),
        entry("passkey", "Passkey", "Passkey", Category::Kind(ItemKind::Passkey), NavGroup::Categories),
        entry("card", "Card", t("Cards"), Category::Kind(ItemKind::Card), NavGroup::Categories),
        entry("identity", "Identity", t("Identities"), Category::Kind(ItemKind::Identity), NavGroup::Categories),
        entry("note", "Note", t("Notes"), Category::Kind(ItemKind::Note), NavGroup::Categories),
        entry("document", "File", t("Files"), Category::Kind(ItemKind::Document), NavGroup::Categories),
        entry("other", "Tag", t("Other"), Category::Kind(ItemKind::Other), NavGroup::Categories),
    ];
    for kind in crate::item_kinds::TECHNICAL {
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

/// The sidebar's width, panel and margin together.
const SIDEBAR: f32 = 248.;
/// The detail pane's width before the list takes any spare room; past the list's widest it grows.
const DETAIL_WIDTH: f32 = 760.;
/// The item list's narrowest and widest; it takes a wide window's spare room up to `LIST_MAX`.
const LIST_MIN: f32 = 290.;
const LIST_MAX: f32 = 480.;

/// A page title with an optional count and actions on the right.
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
        let nav = |id: &'static str, glyph: &'static str, label: &'static str, category: Category, count: Option<usize>| {
            let on = self.category == category;
            // Prefixed: element ids are only unique along their ancestors' ids, and a bare
            // "trash" here shared its focus handle with the detail pane's trash button.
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
        // The entries left after what the person hid, each group with its heading while it has any.
        let mut technical_heading = Some(technical_heading);
        let mut rows: Vec<AnyElement> = Vec::new();
        let entries = nav_entries();
        for group_of in [NavGroup::Top, NavGroup::Categories, NavGroup::Technical, NavGroup::Tools] {
            let shown: Vec<_> = entries
                .iter()
                .filter(|entry| entry.group == group_of && !self.settings.hidden_nav.iter().any(|id| id == entry.id))
                .collect();
            match group_of {
                NavGroup::Top => {}
                NavGroup::Categories if !shown.is_empty() => rows.push(group(t("Categories")).into_any_element()),
                NavGroup::Technical if !shown.is_empty() => rows.extend(technical_heading.take()),
                // The trash is always there, so the tools always have their heading.
                NavGroup::Tools => rows.push(group(t("Tools")).into_any_element()),
                _ => {}
            }
            for entry in shown {
                let count = entry.counted.then(|| self.count(entry.category));
                rows.push(nav(entry.id, entry.glyph, entry.label, entry.category, count).into_any_element());
            }
        }
        let (sync_text, synced) = self.sync_status();
        // A floating panel, as in Shotcove: inset from the window's edges, with its own corners.
        div()
            .w(px(SIDEBAR - 12.))
            .ml(px(12.))
            .mt(px(12.))
            .mb(px(12.))
            .flex_shrink_0()
            .rounded(px(20.))
            .overflow_hidden()
            .bg(theme::chrome_fill())
            .border_1()
            .border_color(theme::edge())
            .flex()
            .flex_col()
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
                    .child(nav("all", "Grid", t("All items"), Category::All, Some(self.count(Category::All))))
                    .children(rows)
                    .child(nav("trash", "Trash", t("Trash"), Category::Trash, Some(self.count(Category::Trash)))),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .p(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    // Where the vault lives and whether it syncs, in a card of its own.
                    .child(
                        div()
                            .id("sync-status")
                            .px(px(12.))
                            .py(px(10.))
                            .rounded(px(14.))
                            .bg(theme::sunken_fill())
                            .border_1()
                            .border_color(theme::edge())
                            .flex()
                            .flex_col()
                            .gap(px(7.))
                            .text_size(px(12.))
                            .cursor_pointer()
                            .hover(|style| style.border_color(rgb(theme::LINE_STRONG)))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(9.))
                                    .text_color(rgb(DIM))
                                    .child(icon("ShieldCheck", theme::SUCCESS, 14.))
                                    .child(t("Local vault · Encrypted")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(9.))
                                    .text_color(rgb(if synced { DIM } else { MUTE }))
                                    .child(
                                        div()
                                            .size(px(7.))
                                            .mx(px(3.5))
                                            .rounded_full()
                                            .bg(rgb(if synced { theme::SUCCESS } else { MUTE })),
                                    )
                                    .child(sync_text),
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.set_category(Category::Settings, cx))),
                    )
                    .child(nav("settings", "Gear", t("Settings"), Category::Settings, None)),
            )
    }


    /// One row of the item list. Every row is the same height (`uniform_list` relies on it).
    fn list_row(&self, id: ItemId, index: usize, slot: f32, animate: bool, cx: &Context<Self>) -> Option<AnyElement> {
        let vault = self.vault();
        let entry = vault.entry(id)?;
        let on = self.selected == Some(id);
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
                .px(px(8.))
                .h(px(54.))
                .rounded(px(8.))
                .cursor_pointer()
                .when(on, |row| row.bg(theme::selected_fill()))
                .when(!on, |row| row.hover(|style| style.bg(theme::hover())))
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
                .on_click(cx.listener(move |this, _, _, cx| this.select(Some(id), cx)))
                .into_any_element(),
        )
        .map(|row| {
            let row = div().w_full().flex_shrink_0().flex().flex_col().pb(px(1.)).child(row);
            if animate {
                crate::motion::enter_after(row, SharedString::from(format!("row-{}-{id}", self.view_epoch)), 6., index)
            } else {
                row.into_any_element()
            }
        })
    }

    fn render_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ids = self.visible(cx);
        let vault = self.vault();
        let title = match self.category {
            Category::All => t("All items"),
            Category::Favorites => t("Favorites"),
            Category::Kind(kind) => crate::item_kinds::plural(kind),
            Category::Authenticator => t("Authenticator"),
            Category::Trash => t("Trash"),
            Category::Generator => t("Generator"),
            Category::Settings => t("Settings"),
            Category::Audit => t("Security audit"),
            Category::Emails => t("Email addresses"),
        };
        let sort_chip = |id: &'static str, label: &'static str, sort: Sort| {
            let on = self.sort == sort;
            theme::tabbable(
                div()
                    .id(id)
                    .flex_1()
                    .h(px(22.))
                    .rounded(px(5.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .text_color(rgb(if on { TEXT } else { MUTE }))
                    .when(on, |chip| chip.bg(theme::selected()))
                    .when(!on, |chip| chip.hover(|style| style.text_color(rgb(TEXT)))),
            )
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.sort = sort;
                cx.notify();
            }))
        };
        // Cards are wider than the square tiles; when the list has any, every row keeps a
        // card's width for its picture so the titles line up.
        let any_card = ids.iter().any(|&id| vault.entry(id).is_some_and(|entry| entry.overview.kind == ItemKind::Card));
        let slot = if any_card { badge_width(LIST_BADGE) } else { LIST_BADGE };
        // Rows fade up into place just after the page opens; later (scrolling, searching) they
        // are simply there.
        let animate = self.epoch_at.elapsed() < Duration::from_millis(600);
        let mut rows: Vec<AnyElement> = Vec::new();
        if self.category == Category::Kind(ItemKind::Card) {
            // Cards are grouped by bank; cards whose bank is unknown come last.
            let bank = |id: ItemId| {
                vault
                    .entry(id)
                    .and_then(|entry| entry.overview.extra.get(crate::cards::ISSUER_KEY)?.as_str().map(str::to_owned))
                    .unwrap_or_default()
            };
            let mut groups: Vec<(String, Vec<ItemId>)> = Vec::new();
            for &id in &ids {
                let name = bank(id);
                match groups.iter_mut().find(|(group, _)| *group == name) {
                    Some((_, members)) => members.push(id),
                    None => groups.push((name, vec![id])),
                }
            }
            groups.sort_by_key(|(name, _)| (name.is_empty(), name.to_lowercase()));
            for (name, members) in groups {
                rows.push(list_heading(if name.is_empty() { t("Other") } else { &name }, members.len()));
                let start = rows.len();
                rows.extend(members.into_iter().enumerate().filter_map(|(index, id)| self.list_row(id, start + index, slot, animate, cx)));
            }
        }
        // Long lists draw only the rows in view; cards (few, grouped under headings) draw all.
        let virtual_list = rows.is_empty() && !ids.is_empty();
        let ids = std::rc::Rc::new(ids);
        let list = virtual_list.then(|| {
            let (view, ids) = (cx.entity(), ids.clone());
            uniform_list("item-list-rows", ids.len(), move |range, _, cx| {
                view.update(cx, |this, cx| {
                    range.filter_map(|index| this.list_row(ids[index], index, slot, animate, cx)).collect::<Vec<_>>()
                })
            })
            .flex_1()
            .min_h_0()
            .px(px(8.))
            .pb(px(8.))
        });
        div()
            .flex_1()
            // Grows far faster than the detail, so it takes the spare room until LIST_MAX.
            .map(|mut list| {
                list.style().flex_grow = Some(1000.);
                list
            })
            .min_w(px(LIST_MIN))
            .max_w(px(LIST_MAX))
            .h_full()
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
                        page_title(title, Some(ids.len()))
                            .child(div().flex_1())
                            .when(self.category != Category::Trash, |row| {
                                row.child(
                                    primary_button("new", t("New"))
                                        .h(px(28.))
                                        .px(px(10.))
                                        .text_size(px(12.))
                                        .child(icon("Plus", theme::ON_ACCENT, 12.))
                                        .flex_row_reverse()
                                        .on_click(cx.listener(|this, _, window, cx| this.open_editor(None, window, cx))),
                                )
                            }),
                    )
                    .child(
                        Input::new(&self.search)
                            .h(px(32.))
                            .text_size(px(12.5))
                            .prefix(icon("Search", MUTE, 13.)),
                    )
                    .child(
                        div()
                            .p(px(2.))
                            .rounded(px(7.))
                            .bg(theme::field())
                            .border_1()
                            .border_color(rgb(theme::LINE))
                            .flex()
                            .gap(px(2.))
                            .child(sort_chip("sort-recent", t("Recently used"), Sort::Recent))
                            .child(sort_chip("sort-name", "A–Z", Sort::Name)),
                    )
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
                div()
                    .id("item-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(8.))
                    .pb(px(8.))
                    .flex()
                    .flex_col()
                    .children(rows)
                    .children(self.locked_note(cx))
                    .when(ids.is_empty() && self.locked_count() == 0, |list| {
                        let searching = !self.query(cx).is_empty();
                        // In the middle of the empty list, a little above centre where the eye rests.
                        list.child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap(px(6.))
                                .pb(px(48.))
                                .child(
                                    div()
                                        .size(px(44.))
                                        .mb(px(6.))
                                        .rounded(px(14.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .bg(theme::alpha(accent(), 0.12))
                                        .child(icon(if searching { "Search" } else { "Key" }, accent_text(), 20.)),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(DIM))
                                        .child(if searching { t("No results") } else { t("No items yet") }),
                                )
                                .child(div().text_size(px(11.5)).text_color(rgb(MUTE)).child(if searching {
                                    t("Try another word.")
                                } else {
                                    t("Add one with New.")
                                })),
                        )
                    }),
            ))
    }

    fn render_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(editor) = &self.editor {
            return div().flex_1().min_w_0().h_full().child(editor.clone()).into_any_element();
        }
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
                        let mut state = InputState::new(window, cx).auto_grow(1, 400);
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

        let mut groups: Vec<AnyElement> = Vec::new();
        let mut first: Vec<AnyElement> = Vec::new();
        if overview.kind.has_values() {
            first.extend(self.value_rows(overview.kind, details, cx));
        } else {
            if let Some(username) = &details.username {
                first.push(self.field_row("username".into(), t("Username"), username, false, cx));
            }
            if let Some(password) = &details.password {
                first.push(self.password_row(t("Password"), password, cx));
            }
        }
        if let Some(identity) = &details.identity {
            for (key, label, value) in identity_values(identity) {
                if let Some(value) = value {
                    first.push(self.field_row(key.into(), label, value, false, cx));
                }
            }
        }
        if let Some(totp) = &details.totp {
            first.push(self.totp_row(totp, cx));
        }
        if !details.backup_codes.is_empty() {
            first.push(self.backup_codes_row(&details.backup_codes, cx));
        }
        // A card's values are shown, copied and revealed on the card picture itself.
        for (index, field) in details.fields.iter().enumerate() {
            first.push(self.custom_row(index, field, cx));
        }
        if !first.is_empty() {
            groups.push(group(first));
        }
        let mut second: Vec<AnyElement> = Vec::new();
        let url_label = keycove_core::kinds::specs(overview.kind)
            .iter()
            .find(|spec| spec.key == keycove_core::kinds::URL)
            .map_or(t("Website"), |spec| t(spec.label));
        for (index, url) in overview.urls.iter().enumerate() {
            let url = url.clone();
            second.push(
                row(
                    url_label,
                    div().text_color(rgb(LINK)).child(url.clone()),
                    vec![
                        icon_button(SharedString::from(format!("open-{index}")), "ExternalLink", DIM)
                            .on_click(move |_, _, cx| cx.open_url(&with_scheme(&url)))
                            .into_any_element(),
                    ],
                ),
            );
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
        if let Some(view) = notes_view {
            second.push(row(
                t("Notes"),
                file_preview::read_only(&view, Input::new(&view).disabled(true).appearance(false).p_0().text_size(px(12.5)).line_height(px(19.))),
                vec![
                    icon_button("copy-notes", "Copy", DIM)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(text) = this.secret_text("notes") {
                                this.copy(text.expose(), t("Notes"), cx);
                            }
                        }))
                        .into_any_element(),
                ],
            ));
        }
        if !second.is_empty() {
            groups.push(group(second));
        }
        let files = self.files_group(id, overview.kind, &details.files, overview.trashed, cx);
        // A file item leads with its file.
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
                    .overflow_y_scroll()
                    .px(px(24.))
                    .pb(px(16.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(12.))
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

    /// Both sides of the card, next to each other. The back's secrets stay hidden until shown.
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
            // Each printed value copies itself; the number goes out as bare digits, as forms want it.
            let copy = |key: &'static str, what: &'static str, value: &Option<SecretString>| -> Option<Click> {
                value.as_ref()?;
                Some(Box::new(cx.listener(move |this, _, _, cx| {
                    if let Some(secret) = this.secret_text(key) {
                        let text = zeroize::Zeroizing::new(if key == "number" {
                            crate::cards::digits(secret.expose())
                        } else {
                            secret.expose().to_owned()
                        });
                        this.copy(&text, what, cx);
                    }
                })))
            };
            let revealed = shown("number");
            let actions = FrontActions {
                number: copy("number", t("Card number"), &card.number),
                holder: copy("holder", t("Cardholder"), &card.holder),
                expiry: copy("expiry", t("Expiration date"), &card.expiry),
                reveal: card.number.as_ref().map(|_| {
                    card_art::card_button("reveal-number", if revealed { "EyeOff" } else { "Eye" })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.revealed = if revealed { None } else { Some(("number".into(), Instant::now())) };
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
            for (key, label, value) in [("cvv", t("SECURITY CODE"), &card.cvv), ("pin", "PIN", &card.pin)] {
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
                            if let Some(secret) = this.secret_text(key) {
                                this.copy(secret.expose(), if key == "pin" { "PIN" } else { t("Security code") }, cx);
                            }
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

    fn field_row(&self, key: SharedString, label: &str, value: &SecretString, hidden: bool, cx: &mut Context<Self>) -> AnyElement {
        self.field_row_with(key, label, value, hidden, None, cx)
    }

    /// A field with `beside` next to its label, like the password's strength.
    fn field_row_with(
        &self,
        key: SharedString,
        label: &str,
        value: &SecretString,
        hidden: bool,
        beside: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let revealed = self.revealed.as_ref().is_some_and(|(field, _)| *field == key);
        let shown = if hidden && !revealed {
            dots(value.len()).into_any_element()
        } else if hidden {
            spelled(value.expose()).into_any_element()
        } else {
            div().child(value.expose().to_owned()).into_any_element()
        };
        let label_owned = label.to_owned();
        let mut actions = Vec::new();
        if hidden {
            actions.push(
                icon_button(SharedString::from(format!("reveal-{key}")), if revealed { "EyeOff" } else { "Eye" }, DIM)
                    .on_click(cx.listener({
                        let key = key.clone();
                        move |this, _, _, cx| {
                        this.revealed = if revealed { None } else { Some((key.clone(), Instant::now())) };
                        cx.notify();
                    }}))
                    .into_any_element(),
            );
        }
        actions.push(
            icon_button(SharedString::from(format!("copy-{key}")), "Copy", DIM)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let text = this.secret_text(&key);
                    if let Some(text) = text {
                        this.copy(text.expose(), &label_owned, cx);
                    }
                }))
                .into_any_element(),
        );
        row_with(label, beside, shown, actions)
    }

    /// Looks a field up again at click time, so no plaintext is captured by the closure.
    fn secret_text(&self, key: &str) -> Option<SecretString> {
        let (_, details) = self.details.as_ref()?;
        let codes = &details.backup_codes;
        if key == "backup_codes" {
            return (!codes.is_empty()).then(|| SecretString::new(&BackupCode::text(codes)));
        }
        if let Some(index) = key.strip_prefix("backup_code-") {
            return codes.get(index.parse::<usize>().ok()?).map(|code| code.code.try_clone());
        }
        if key == "connection" || key.starts_with("value-") {
            return self.value_text(details, key);
        }
        if let Some(identity) = &details.identity
            && let Some((_, _, value)) = identity_values(identity).into_iter().find(|(name, _, _)| *name == key)
        {
            return value.map(SecretString::try_clone);
        }
        let card = details.card.as_ref();
        let value = match key {
            "username" => details.username.as_ref(),
            "password" => details.password.as_ref(),
            "holder" => card.and_then(|card| card.holder.as_ref()),
            "number" => card.and_then(|card| card.number.as_ref()),
            "expiry" => card.and_then(|card| card.expiry.as_ref()),
            "cvv" => card.and_then(|card| card.cvv.as_ref()),
            "pin" => card.and_then(|card| card.pin.as_ref()),
            "notes" => details.notes.as_ref(),
            other => other
                .strip_prefix("field-")
                .and_then(|index| index.parse::<usize>().ok())
                .and_then(|index| details.fields.get(index))
                .map(|field| &field.value),
        }?;
        Some(value.try_clone())
    }

    /// 2FA backup codes: hidden like a password. Revealed, each code has its own copy button
    /// and a box to tick once it has been used; a used code stays listed, struck through.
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
                if let Some(text) = this.secret_text("backup_codes") {
                    this.copy(text.expose(), t("Backup codes"), cx);
                }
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
        // Open, the buttons for all the codes head the list and each code has its own copy
        // button under the one that copies them all.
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
                                if let Some(text) = this.secret_text(&format!("backup_code-{index}")) {
                                    this.revealed = Some(("backup_codes".into(), Instant::now()));
                                    this.copy(text.expose(), t("Backup code"), cx);
                                }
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

    /// Marks a backup code used, or not used after all. The list stays open as it is.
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

    fn password_row(&self, label: &str, password: &SecretString, cx: &mut Context<Self>) -> AnyElement {
        let meter = strength_meter(password.expose());
        self.field_row_with("password".into(), label, password, true, Some(meter), cx)
    }

    fn copy_totp(&mut self, cx: &mut Context<Self>) {
        let code = self
            .details
            .as_ref()
            .and_then(|(_, details)| details.totp.as_ref())
            .and_then(|totp| totp.code_now().ok());
        if let Some(code) = code {
            self.copy(&code, t("Code"), cx);
        }
    }

    fn totp_row(&self, totp: &Totp, cx: &mut Context<Self>) -> AnyElement {
        let now = unix_seconds();
        let code = totp.code_at(now).map(|code| group_digits(&code)).unwrap_or_else(|_| "------".into());
        let left = totp.remaining_at(now);
        let low = left <= 5;
        let fraction = left as f32 / totp.period.max(1) as f32;
        // In its last seconds the code is about to change: the next one shows beside it.
        let next = low.then(|| totp.code_at(now + u64::from(totp.period)).ok()).flatten().map(|code| {
            let code = group_digits(&code);
            div().font_family(MONO).text_size(px(11.)).text_color(rgb(MUTE)).child(tr!("Next {code}", code))
        });
        row(
            t("One-time code"),
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .pt(px(2.))
                .child(countdown_ring(fraction, left, low, 26.))
                .child(
                    div()
                        .id("totp-code")
                        .px(px(6.))
                        .ml(px(-6.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|style| style.bg(theme::hover()))
                        .font_family(MONO)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(22.))
                        .text_color(rgb(if low { WARN } else { accent_text() }))
                        .child(code)
                        .on_click(cx.listener(|this, _, _, cx| this.copy_totp(cx))),
                )
                .children(next),
            vec![
                icon_button("copy-totp", "Copy", DIM)
                    .on_click(cx.listener(|this, _, _, cx| this.copy_totp(cx)))
                    .into_any_element(),
            ],
        )
    }

    fn render_authenticators(&self, cx: &mut Context<Self>) -> AnyElement {
        let now = unix_seconds();
        let tiles = self.authenticators.iter().enumerate().map(|(index, (id, title, account, totp))| {
            let id = *id;
            let in_login = self.vault().entry(id).is_some_and(|entry| entry.overview.kind == ItemKind::Login);
            let code = totp.code_at(now).map(|code| group_digits(&code)).unwrap_or_default();
            let next = totp
                .code_at(now + u64::from(totp.period))
                .map(|code| group_digits(&code))
                .unwrap_or_default();
            let left = totp.remaining_at(now);
            let low = left <= 5;
            let fraction = left as f32 / totp.period.max(1) as f32;
            theme::tabbable(
                panel()
                    .id(SharedString::from(format!("tile-{index}")))
                    .flex_1()
                    .min_w_0()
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
                    .child(monogram(title, 24.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(one_line(title.clone()).text_size(px(12.5)).font_weight(FontWeight::MEDIUM))
                            .child(one_line(account.clone()).text_size(px(11.)).text_color(rgb(MUTE))),
                    )
                    .when(in_login, |header| {
                        header.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .text_size(px(10.5))
                                .text_color(rgb(MUTE))
                                .child(icon("Key", MUTE, 11.))
                                .child(t("linked to login")),
                        )
                    })
                    .when(!in_login, |header| {
                        header.child(
                            icon_button(SharedString::from(format!("tile-link-{index}")), "Link", MUTE).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.start_link(id, cx);
                                }),
                            ),
                        )
                    }),
            )
            .child(
                div()
                    .mt(px(12.))
                    .flex()
                    .items_end()
                    .justify_between()
                    .child(
                        div()
                            .font_family(MONO)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(24.))
                            .text_color(rgb(if low { WARN } else { TEXT }))
                            .child(code),
                    )
                    .child(
                        div()
                            .mb(px(5.))
                            .font_family(MONO)
                            .text_size(px(11.))
                            .text_color(rgb(if low { WARN } else { MUTE }))
                            .child(format!("{left}s")),
                    ),
            )
            .child(
                div()
                    .h(px(16.))
                    .font_family(MONO)
                    .text_size(px(10.5))
                    .text_color(rgb(MUTE))
                    .when(low, |line| line.child(tr!("next {next}", next))),
            )
            .child(
                // Inside the padding: GPUI clips children to the box, not to its rounded corners.
                div()
                    .mt(px(4.))
                    .mb(px(14.))
                    .h(px(3.))
                    .rounded_full()
                    .bg(rgb(theme::LINE))
                    .child(div().h_full().w(relative(fraction)).rounded_full().bg(rgb(if low { WARN } else { accent() }))),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                let code = this.authenticators.get(index).and_then(|(_, _, _, totp)| totp.code_now().ok());
                if let Some(code) = code {
                    this.copy(&code, t("Code"), cx);
                }
            }))
            .into_any_element()
        });
        let mut tiles: Vec<AnyElement> = tiles.collect();
        let mut rows = Vec::new();
        while !tiles.is_empty() {
            let rest = tiles.split_off(tiles.len().min(3));
            let mut row = std::mem::replace(&mut tiles, rest);
            while row.len() < 3 {
                row.push(div().flex_1().min_w_0().into_any_element());
            }
            rows.push(div().flex().flex_shrink_0().gap(px(10.)).children(row));
        }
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
                    .overflow_y_scroll()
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

/// A group's name in the item list, with how many items it holds.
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

/// The little picture before an item's title: a card for cards, the site's icon for logins
/// that have one, a letter for the rest.
pub(crate) fn item_badge(overview: &keycove_core::model::Overview, size: f32) -> AnyElement {
    if (overview.kind.has_values() || overview.kind == ItemKind::Document) && overview.icon().is_none() {
        return theme::glyph_tile(crate::item_kinds::glyph(overview.kind), size);
    }
    if overview.kind != ItemKind::Card {
        return overview
            .icon()
            .and_then(|icon| crate::site_icon::tile(icon, size))
            .unwrap_or_else(|| monogram(&overview.title, size));
    }
    let text = |key: &str| overview.extra.get(key).and_then(|value| value.as_str());
    let network = text(crate::cards::NETWORK_KEY).and_then(crate::cards::Network::from_name);
    crate::card_art::thumbnail(text(crate::cards::ISSUER_KEY), network, &overview.title, badge_width(size))
}

/// The size of the tiles in the item list.
const LIST_BADGE: f32 = 36.;

/// How wide a card's picture is next to a tile of `size`: about as tall as the tile, so it
/// doesn't look like a sliver beside the square tiles.
fn badge_width(size: f32) -> f32 {
    (size * 1.55).round()
}

/// An identity's values in the order the editor lists them: key, label, value.
fn identity_values(identity: &keycove_core::model::Identity) -> [(&'static str, &'static str, Option<&SecretString>); 7] {
    [
        ("identity.full_name", t("Full name"), identity.full_name.as_ref()),
        ("identity.email", t("Email"), identity.email.as_ref()),
        ("identity.phone", t("Phone"), identity.phone.as_ref()),
        ("identity.address", t("Address"), identity.address.as_ref()),
        ("identity.city", t("City"), identity.city.as_ref()),
        ("identity.postal_code", t("Postal code"), identity.postal_code.as_ref()),
        ("identity.country", t("Country"), identity.country.as_ref()),
    ]
}

fn group(rows: Vec<AnyElement>) -> AnyElement {
    let count = rows.len();
    well()
        .flex()
        .flex_col()
        .overflow_hidden()
        .children(rows.into_iter().enumerate().map(move |(index, row)| {
            div()
                .when(index + 1 < count, |row| row.border_b_1().border_color(rgb(theme::LINE)))
                .hover(|style| style.bg(theme::field()))
                .child(row)
        }))
        .into_any_element()
}

fn row(label: &str, value: impl IntoElement, actions: Vec<AnyElement>) -> AnyElement {
    row_with(label, None, value, actions)
}

/// A labelled value with its buttons; `beside` sits on the label's line.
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

/// Five short bars lit by how strong the password is, and the word for it.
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

/// A ring that empties clockwise as the code's time runs out, with the seconds left inside.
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
                    // Quarter turns at most, so every arc has one clear way round.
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

/// A tag in a warning colour, for expired or expiring cards.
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

/// A small mark at the end of a list row: what the item has (a code, a passkey).
fn glyph_tag(glyph: &'static str, color: u32) -> impl IntoElement {
    div().size(px(22.)).flex_shrink_0().flex().items_center().justify_center().child(icon(glyph, color, 15.))
}

/// A backup code, one element a character like [`spelled`] so the code stays out of the text cache.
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

/// Shows a revealed secret one character per element, coloured by kind. GPUI caches shaped text
/// by content; single characters keep the whole secret out of that cache.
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

/// A note at the bottom that rises in and fades away; `key` is new for each toast.
fn toast(text: SharedString, key: SharedString) -> impl IntoElement {
    div()
        .absolute()
        .bottom(px(20.))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(crate::motion::toast(
            div()
                .h(px(34.))
                .px(px(12.))
                .rounded(px(8.))
                .bg(rgb(theme::RAISED))
                .border_1()
                .border_color(rgb(theme::LINE_STRONG))
                .shadow(theme::popover_shadow())
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.5))
                .child(icon("Check", theme::SUCCESS, 14.))
                .child(text),
            key,
            TOAST_LIFE,
        ))
}

fn group_digits(code: &str) -> String {
    let middle = code.len() / 2;
    format!("{} {}", &code[..middle], &code[middle..])
}

fn with_scheme(url: &str) -> String {
    if url.contains("://") {
        url.to_owned()
    } else {
        format!("https://{url}")
    }
}

/// Pattern-aware strength: (level 1–5, colour, label).
fn password_strength(password: &str) -> (usize, u32, &'static str) {
    use keycove_core::strength::{Strength, estimate};
    let estimate = estimate(password);
    match estimate.strength {
        Strength::VeryStrong => (5, theme::SUCCESS, t("Very strong")),
        Strength::Strong => (4, theme::SUCCESS, t("Strong")),
        Strength::Fair => (3, WARN, t("Fair")),
        Strength::Weak => (2, theme::DANGER, t("Weak")),
        Strength::VeryWeak => (1, theme::DANGER, if estimate.common { t("Very common") } else { t("Very weak") }),
    }
}

fn relative_time(ms: i64) -> String {
    let seconds = (keycove_core::now_ms() - ms).max(0) / 1000;
    match seconds {
        0..60 => t("Just now").into(),
        60..3600 => tr!("{minutes} min ago", minutes = seconds / 60),
        3600..86400 => tr!("{hours} hr ago", hours = seconds / 3600),
        _ => tr!("{days} {days|day|days} ago", days = seconds / 86400),
    }
}
