//! The open vault: sidebar, item list, item details, authenticator grid and generator.

use crate::editor::{Editor, EditorEvent};
use crate::generator_view::GeneratorView;
use crate::store::Settings;
use crate::theme::{
    self, ACCENT, DIM, LINK, MONO, MUTE, TEXT, WARN, alpha, glass, icon, icon_button, monogram,
    one_line, well,
};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Entity, FontWeight, SharedString, Subscription, Window,
    div, linear_color_stop, linear_gradient, px, relative, rgb, rgba,
};
use gpui_component::input::{Input, InputEvent, InputState};
use keycove_core::model::{Details, ItemKind};
use keycove_core::totp::{Totp, unix_seconds};
use keycove_core::vault::UnlockedVault;
use keycove_core::{ItemId, SecretString};
use std::time::{Duration, Instant};

mod audit_page;
mod backup_page;
mod bridge_api;
mod cloud_sync;
mod settings_page;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Category {
    All,
    Favorites,
    Kind(ItemKind),
    Authenticator,
    Trash,
    Generator,
    Audit,
    Settings,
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
    search: Entity<InputState>,
    selected: Option<ItemId>,
    /// Secrets of the selected item only; dropped (and wiped) when the selection changes.
    details: Option<(ItemId, Details)>,
    revealed: Option<(SharedString, Instant)>,
    authenticators: Vec<(ItemId, SharedString, SharedString, Totp)>,
    editor: Option<Entity<Editor>>,
    generator: Entity<GeneratorView>,
    toast: Option<(SharedString, Instant)>,
    settings_page: settings_page::State,
    audit_page: audit_page::State,
    cloud: cloud_sync::State,
    backup: backup_page::State,
    _subscriptions: Vec<Subscription>,
}

impl VaultView {
    pub fn new(vault: UnlockedVault, settings: Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Ara: site, kullanıcı, not…"));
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
        crate::platform::exclude_from_capture(window);
        let mut view = Self {
            vault: Some(vault),
            settings,
            category: Category::All,
            sort: Sort::Recent,
            search,
            selected: None,
            details: None,
            revealed: None,
            authenticators: Vec::new(),
            editor: None,
            generator,
            toast: None,
            settings_page,
            audit_page: audit_page::State::default(),
            cloud: cloud_sync::State::load(),
            backup,
            _subscriptions: subscriptions,
        };
        view.select_first_visible(cx);
        view.check_hello(cx);
        view
    }

    /// Development: start on a given page (`otp`, `generator`, `card`, `edit`).
    #[cfg(debug_assertions)]
    pub fn show_page(&mut self, page: &str, window: &mut Window, cx: &mut Context<Self>) {
        match page {
            "otp" => self.set_category(Category::Authenticator, cx),
            "generator" => self.set_category(Category::Generator, cx),
            "card" => self.set_category(Category::Kind(ItemKind::Card), cx),
            "reveal" => {
                self.revealed = Some(("password".into(), Instant::now()));
            }
            "edit" => self.open_editor(self.selected, window, cx),
            "settings" => self.set_category(Category::Settings, cx),
            "audit" => self.set_category(Category::Audit, cx),
            page if page.starts_with("import=") => {
                self.set_category(Category::Settings, cx);
                self.load_import(page["import=".len()..].into(), cx);
            }
            _ => {}
        }
        cx.notify();
    }

    pub fn take_vault(&mut self, cx: &mut Context<Self>) -> Option<UnlockedVault> {
        self.flush_cloud(cx);
        self.details = None;
        self.authenticators.clear();
        self.editor = None;
        self.settings_page.clear(cx);
        self.backup.clear(cx);
        self.forget_audit();
        self.vault.take()
    }

    /// Called once a second by the root view.
    pub fn tick(&mut self, cx: &mut Context<Self>) {
        if let Some((_, since)) = self.revealed
            && since.elapsed() > Duration::from_secs(u64::from(self.settings.reveal_seconds)) {
                self.revealed = None;
            }
        if let Some((_, since)) = &self.toast
            && since.elapsed() > Duration::from_millis(2600) {
                self.toast = None;
            }
        self.cloud_tick(cx);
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
            .filter(|entry| {
                let overview = &entry.overview;
                let in_category = match self.category {
                    Category::Trash => overview.trashed,
                    _ if overview.trashed => false,
                    Category::All | Category::Generator | Category::Audit | Category::Settings => true,
                    Category::Favorites => overview.favorite,
                    Category::Kind(kind) => overview.kind == kind,
                    Category::Authenticator => overview.has_totp,
                };
                in_category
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
            Sort::Name => entries.sort_by_key(|entry| entry.overview.title.to_lowercase()),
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
                match category {
                    Category::Trash => overview.trashed,
                    _ if overview.trashed => false,
                    Category::All | Category::Generator | Category::Audit | Category::Settings => true,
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
        self.selected = id;
        if let Some(id) = id {
            match self.vault().details(id) {
                Ok(details) => self.details = Some((id, details)),
                Err(error) => self.notify_toast(format!("Öğe açılamadı: {error}"), cx),
            }
        }
        cx.notify();
    }

    fn set_category(&mut self, category: Category, cx: &mut Context<Self>) {
        self.category = category;
        self.editor = None;
        self.authenticators.clear();
        if category == Category::Authenticator {
            self.load_authenticators(cx);
        }
        if category == Category::Audit {
            self.run_audit(cx);
        } else {
            self.forget_audit();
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

    fn notify_toast(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.toast = Some((text.into(), Instant::now()));
        cx.notify();
    }

    /// Copies a secret, marks the item used and wipes the clipboard after the configured time.
    fn copy(&mut self, text: &str, what: &str, cx: &mut Context<Self>) {
        let seconds = self.copy_and_clear(text, cx);
        if let Some(id) = self.selected
            && let Some(vault) = self.vault.as_mut() {
                let _ = vault.edit_overview(id, |overview| overview.used_at = Some(keycove_core::now_ms()));
            }
        self.notify_toast(format!("{what} kopyalandı · {seconds} sn sonra panodan silinecek"), cx);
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
        self.notify_toast(format!("Tarayıcıdan kopyalandı · {seconds} sn sonra panodan silinecek"), cx);
    }

    fn open_editor(&mut self, id: Option<ItemId>, window: &mut Window, cx: &mut Context<Self>) {
        let existing = id.and_then(|id| {
            let vault = self.vault();
            Some((id, vault.entry(id)?.overview.clone(), vault.details(id).ok()?))
        });
        let kind = match self.category {
            Category::Kind(kind) => kind,
            Category::Authenticator => ItemKind::Authenticator,
            _ => ItemKind::Login,
        };
        let editor = cx.new(|cx| Editor::new(existing, kind, window, cx));
        self._subscriptions.push(cx.subscribe_in(&editor, window, |this, _, event, window, cx| {
            match event {
                EditorEvent::Cancel => this.editor = None,
                EditorEvent::Save(id, overview, details) => {
                    this.save(*id, (**overview).clone(), details, window, cx);
                }
            }
            cx.notify();
        }));
        self.editor = Some(editor);
        cx.notify();
    }

    fn save(
        &mut self,
        id: Option<ItemId>,
        overview: keycove_core::Overview,
        details: &std::cell::RefCell<Option<Details>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(details) = details.borrow_mut().take() else {
            return;
        };
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        let result = match id {
            Some(id) => vault.update(id, overview, Some(&details)).map(|()| id),
            None => vault.add(overview, &details),
        };
        match result {
            Ok(id) => {
                self.editor = None;
                self.search.update(cx, |_, _| {});
                if self.category == Category::Authenticator {
                    self.load_authenticators(cx);
                }
                self.select(Some(id), cx);
                self.notify_toast("Kaydedildi", cx);
            }
            Err(error) => self.notify_toast(format!("Kaydedilemedi: {error}"), cx),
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
        self.notify_toast(if trashed { "Çöp kutusuna taşındı" } else { "Geri yüklendi" }, cx);
    }

    fn delete_forever(&mut self, id: ItemId, cx: &mut Context<Self>) {
        if let Some(vault) = self.vault.as_mut() {
            let _ = vault.delete(id);
        }
        self.selected = None;
        self.select_first_visible(cx);
        self.notify_toast("Kalıcı olarak silindi", cx);
    }
}

impl Render for VaultView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let main: AnyElement = match self.category {
            Category::Generator => self.generator.clone().into_any_element(),
            Category::Settings => self.render_settings(cx),
            Category::Audit => self.render_audit(cx),
            Category::Authenticator if self.editor.is_none() => self.render_authenticators(cx),
            _ => div()
                .flex_1()
                .flex()
                .gap(px(8.))
                .min_w_0()
                .child(self.render_list(cx))
                .child(self.render_detail(window, cx))
                .into_any_element(),
        };
        div()
            .relative()
            .size_full()
            .flex()
            .gap(px(8.))
            .px(px(8.))
            .pb(px(8.))
            .child(self.render_sidebar(cx))
            .child(div().flex_1().min_w_0().flex().child(main))
            .children(self.toast.as_ref().map(|(text, _)| toast(text.clone())))
    }
}

impl VaultView {
    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let nav = |id: &'static str, glyph: &'static str, label: &'static str, category: Category, count: Option<usize>| {
            let on = self.category == category;
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(9.))
                .px(px(9.))
                .py(px(6.))
                .rounded(px(9.))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if on { rgb(0xffffff) } else { rgba(0xdfe1e8cc) })
                .cursor_pointer()
                .when(on, |row| {
                    row.bg(linear_gradient(
                        90.,
                        linear_color_stop(alpha(ACCENT, 0.2), 0.),
                        linear_color_stop(alpha(theme::ACCENT_2, 0.07), 1.),
                    ))
                    .border_1()
                    .border_color(alpha(ACCENT, 0.28))
                })
                .when(!on, |row| row.hover(|style| style.bg(rgba(0xffffff0d))))
                .child(icon(glyph, if on { ACCENT } else { DIM }, 15.))
                .child(div().flex_1().child(label))
                .children(count.map(|count| {
                    div()
                        .font_family(MONO)
                        .text_size(px(10.5))
                        .text_color(if on { rgb(0xc8fbe6) } else { rgb(MUTE) })
                        .child(count.to_string())
                }))
                .on_click(cx.listener(move |this, _, _, cx| this.set_category(category, cx)))
        };
        let group = |label: &'static str| {
            div()
                .px(px(9.))
                .pt(px(12.))
                .pb(px(4.))
                .text_size(px(10.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(MUTE))
                .child(label)
        };
        glass()
            .w(px(178.))
            .flex_shrink_0()
            .rounded(px(14.))
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(1.))
            .child(nav("all", "Grid", "Tüm öğeler", Category::All, Some(self.count(Category::All))))
            .child(nav("fav", "Star", "Favoriler", Category::Favorites, Some(self.count(Category::Favorites))))
            .child(group("KATEGORİLER"))
            .child(nav("login", "User", "Girişler", Category::Kind(ItemKind::Login), Some(self.count(Category::Kind(ItemKind::Login)))))
            .child(nav("otp", "Clock", "Doğrulayıcı", Category::Authenticator, Some(self.count(Category::Authenticator))))
            .child(nav("passkey", "Passkey", "Passkey", Category::Kind(ItemKind::Passkey), Some(self.count(Category::Kind(ItemKind::Passkey)))))
            .child(nav("card", "Card", "Kartlar", Category::Kind(ItemKind::Card), Some(self.count(Category::Kind(ItemKind::Card)))))
            .child(nav("identity", "Identity", "Kimlikler", Category::Kind(ItemKind::Identity), Some(self.count(Category::Kind(ItemKind::Identity)))))
            .child(nav("note", "Note", "Notlar", Category::Kind(ItemKind::Note), Some(self.count(Category::Kind(ItemKind::Note)))))
            .child(group("ARAÇLAR"))
            .child(nav("generator", "Sparkle", "Üretici", Category::Generator, None))
            .child(nav("audit", "ShieldCheck", "Güvenlik denetimi", Category::Audit, None))
            .child(nav("trash", "Trash", "Çöp kutusu", Category::Trash, Some(self.count(Category::Trash))))
            .child(nav("settings", "Gear", "Ayarlar", Category::Settings, None))
            .child(
                div()
                    .mt_auto()
                    .p(px(10.))
                    .rounded(px(11.))
                    .bg(rgba(0xffffff08))
                    .border_1()
                    .border_color(rgba(0xffffff12))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .text_size(px(11.))
                    .text_color(rgb(DIM))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .child(icon("ShieldCheck", ACCENT, 13.))
                            .child("Yerel kasa · şifreli"),
                    )
                    .child({
                        let (text, on) = self.sync_status();
                        div()
                            .id("sync-status")
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .cursor_pointer()
                            .child(icon("Cloud", if on { ACCENT } else { MUTE }, 13.))
                            .when(!on, |row| row.text_color(rgb(MUTE)))
                            .child(text)
                            .on_click(cx.listener(|this, _, _, cx| this.set_category(Category::Settings, cx)))
                    }),
            )
    }

    fn render_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ids = self.visible(cx);
        let vault = self.vault();
        let title = match self.category {
            Category::All => "Tüm öğeler",
            Category::Favorites => "Favoriler",
            Category::Kind(ItemKind::Login) => "Girişler",
            Category::Kind(ItemKind::Card) => "Kartlar",
            Category::Kind(ItemKind::Identity) => "Kimlikler",
            Category::Kind(ItemKind::Note) => "Notlar",
            Category::Kind(ItemKind::Passkey) => "Passkey",
            Category::Kind(_) => "Öğeler",
            Category::Authenticator => "Doğrulayıcı",
            Category::Trash => "Çöp kutusu",
            Category::Generator => "Üretici",
            Category::Settings => "Ayarlar",
            Category::Audit => "Güvenlik denetimi",
        };
        let sort_chip = |id: &'static str, label: &'static str, sort: Sort| {
            let on = self.sort == sort;
            div()
                .id(id)
                .flex_1()
                .py(px(3.))
                .rounded_full()
                .text_center()
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .text_color(if on { rgb(0xffffff) } else { rgb(MUTE) })
                .when(on, |chip| chip.bg(rgba(0xffffff1f)))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.sort = sort;
                    cx.notify();
                }))
        };
        let rows = ids.iter().filter_map(|&id| {
            let entry = vault.entry(id)?;
            let on = self.selected == Some(id);
            let overview = &entry.overview;
            let hue = theme::hue_of(&overview.title);
            Some(
                div()
                    .id(SharedString::from(format!("item-{id}")))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(8.))
                    .py(px(7.))
                    .rounded(px(11.))
                    .border_1()
                    .border_color(rgba(0x00000000))
                    .cursor_pointer()
                    .when(on, |row| {
                        row.bg(linear_gradient(
                            135.,
                            linear_color_stop(gpui::hsla(hue, 0.7, 0.6, 0.28), 0.),
                            linear_color_stop(gpui::hsla(hue, 0.7, 0.6, 0.07), 1.),
                        ))
                        .border_color(gpui::hsla(hue, 0.8, 0.75, 0.35))
                    })
                    .when(!on, |row| row.hover(|style| style.bg(rgba(0xffffff0a))))
                    .child(monogram(&overview.title, 30.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(one_line(overview.title.clone()).text_size(px(12.5)).font_weight(FontWeight::MEDIUM))
                            .child(
                                one_line(if overview.subtitle.is_empty() {
                                    overview.urls.first().cloned().unwrap_or_default()
                                } else {
                                    overview.subtitle.clone()
                                })
                                .text_size(px(11.))
                                .text_color(rgb(MUTE)),
                            ),
                    )
                    .when(overview.has_totp, |row| row.child(tag("2FA", false)))
                    .when(overview.kind == ItemKind::Passkey, |row| row.child(tag("KEY", true)))
                    .on_click(cx.listener(move |this, _, _, cx| this.select(Some(id), cx))),
            )
        });
        div()
            .w(px(250.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(4.))
                    .pt(px(4.))
                    .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(
                        div()
                            .mt(px(3.))
                            .font_family(MONO)
                            .text_size(px(11.))
                            .text_color(rgb(MUTE))
                            .child(ids.len().to_string()),
                    )
                    .child(div().flex_1())
                    .when(self.category != Category::Trash, |row| {
                        row.child(
                            div()
                                .id("new")
                                .h(px(28.))
                                .pl(px(10.))
                                .pr(px(12.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .gap(px(5.))
                                .bg(theme::accent_fill())
                                .shadow(theme::glow(ACCENT, 0.35, 18.))
                                .text_color(rgb(theme::ON_ACCENT))
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .cursor_pointer()
                                .child(icon("Plus", theme::ON_ACCENT, 12.))
                                .child("Yeni")
                                .on_click(cx.listener(|this, _, window, cx| this.open_editor(None, window, cx))),
                        )
                    }),
            )
            .child(
                glass()
                    .h(px(34.))
                    .rounded_full()
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(icon("Search", MUTE, 13.))
                    .child(div().flex_1().child(Input::new(&self.search).appearance(false).text_size(px(12.5)))),
            )
            .child(
                glass()
                    .rounded_full()
                    .p(px(3.))
                    .flex()
                    .gap(px(2.))
                    .child(sort_chip("sort-recent", "Son kullanılan", Sort::Recent))
                    .child(sort_chip("sort-name", "A–Z", Sort::Name)),
            )
            .child(
                div()
                    .id("item-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(rows)
                    .when(ids.is_empty(), |list| {
                        list.child(
                            div()
                                .pt(px(40.))
                                .text_center()
                                .text_color(rgb(MUTE))
                                .text_size(px(12.))
                                .child(if self.query(cx).is_empty() { "Henüz öğe yok" } else { "Sonuç yok" }),
                        )
                    }),
            )
    }

    fn render_detail(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let _ = window;
        if let Some(editor) = &self.editor {
            return glass()
                .flex_1()
                .min_w_0()
                .rounded(px(16.))
                .overflow_hidden()
                .child(editor.clone())
                .into_any_element();
        }
        let Some((id, details)) = self.details.as_ref() else {
            return glass()
                .flex_1()
                .rounded(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgb(MUTE))
                .child("Bir öğe seç")
                .into_any_element();
        };
        let id = *id;
        let Some(entry) = self.vault().entry(id) else {
            return div().into_any_element();
        };
        let overview = &entry.overview;
        let hue = theme::hue_of(&overview.title);
        let kind_label = match overview.kind {
            ItemKind::Login => "Giriş",
            ItemKind::Card => "Kart",
            ItemKind::Identity => "Kimlik",
            ItemKind::Note => "Güvenli not",
            ItemKind::Authenticator => "Doğrulayıcı",
            ItemKind::Passkey => "Passkey",
            ItemKind::Document => "Belge",
        };

        let mut groups: Vec<AnyElement> = Vec::new();
        let mut first: Vec<AnyElement> = Vec::new();
        if let Some(username) = &details.username {
            first.push(self.field_row("username".into(), "Kullanıcı adı", username, false, cx));
        }
        if let Some(password) = &details.password {
            first.push(self.password_row(password, cx));
        }
        if let Some(totp) = &details.totp {
            first.push(self.totp_row(totp, cx));
        }
        if let Some(card) = &details.card {
            if let Some(holder) = &card.holder {
                first.push(self.field_row("holder".into(), "Kart sahibi", holder, false, cx));
            }
            if let Some(number) = &card.number {
                first.push(self.field_row("number".into(), "Kart numarası", number, true, cx));
            }
            if let Some(expiry) = &card.expiry {
                first.push(self.field_row("expiry".into(), "Son kullanma", expiry, false, cx));
            }
            if let Some(cvv) = &card.cvv {
                first.push(self.field_row("cvv".into(), "Güvenlik kodu", cvv, true, cx));
            }
            if let Some(pin) = &card.pin {
                first.push(self.field_row("pin".into(), "PIN", pin, true, cx));
            }
        }
        for (index, field) in details.fields.iter().enumerate() {
            let hidden = field.kind == keycove_core::model::FieldKind::Hidden;
            first.push(self.field_row(format!("field-{index}").into(), &field.name.clone(), &field.value, hidden, cx));
        }
        if !first.is_empty() {
            groups.push(group(first));
        }
        let mut second: Vec<AnyElement> = Vec::new();
        for (index, url) in overview.urls.iter().enumerate() {
            let url = url.clone();
            second.push(
                row(
                    "Web sitesi",
                    div().text_color(rgb(LINK)).font_weight(FontWeight::MEDIUM).child(url.clone()),
                    vec![
                        icon_button(SharedString::from(format!("open-{index}")), "ExternalLink", DIM)
                            .on_click(move |_, _, cx| cx.open_url(&with_scheme(&url)))
                            .into_any_element(),
                    ],
                ),
            );
        }
        if let Some(notes) = &details.notes {
            second.push(row(
                "Notlar",
                div().text_size(px(12.)).text_color(rgb(DIM)).child(notes.expose().to_owned()),
                vec![],
            ));
        }
        if !second.is_empty() {
            groups.push(group(second));
        }

        let trashed = overview.trashed;
        let favorite = overview.favorite;
        glass()
            .flex_1()
            .min_w_0()
            .rounded(px(16.))
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(13.))
                    .px(px(16.))
                    .pt(px(18.))
                    .pb(px(14.))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(gpui::hsla(hue, 0.7, 0.6, 0.32), 0.),
                        linear_color_stop(gpui::hsla(hue, 0.7, 0.6, 0.), 1.),
                    ))
                    .child(div().shadow(theme::glow(0x000000, 0.35, 24.)).rounded(px(14.)).child(monogram(&overview.title, 48.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(one_line(overview.title.clone()).text_size(px(19.)).font_weight(FontWeight::SEMIBOLD))
                            .child(div().text_size(px(11.5)).text_color(rgb(DIM)).child(kind_label)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .when(!trashed, |actions| {
                                actions
                                    .child(
                                        icon_button("favorite", if favorite { "StarFilled" } else { "Star" }, if favorite { WARN } else { DIM })
                                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_favorite(id, cx))),
                                    )
                                    .child(
                                        icon_button("edit", "Pencil", DIM)
                                            .on_click(cx.listener(move |this, _, window, cx| this.open_editor(Some(id), window, cx))),
                                    )
                                    .child(
                                        icon_button("trash", "Trash", DIM)
                                            .on_click(cx.listener(move |this, _, _, cx| this.set_trashed(id, true, cx))),
                                    )
                            })
                            .when(trashed, |actions| {
                                actions
                                    .child(
                                        theme::ghost_button("restore")
                                            .child("Geri yükle")
                                            .on_click(cx.listener(move |this, _, _, cx| this.set_trashed(id, false, cx))),
                                    )
                                    .child(
                                        theme::ghost_button("delete")
                                            .text_color(rgb(theme::DANGER))
                                            .child("Kalıcı sil")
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
                    .px(px(12.))
                    .pb(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .children(groups)
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .flex_wrap()
                            .child(theme::chip(
                                format!("{} · {} sürüm", relative_time(overview.updated_at), entry.revision),
                                "History",
                                false,
                            ))
                            .child(theme::chip("Bellekte şifreli", "Lock", true)),
                    ),
            )
            .into_any_element()
    }

    fn field_row(&self, key: SharedString, label: &str, value: &SecretString, hidden: bool, cx: &mut Context<Self>) -> AnyElement {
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
        row(label, shown, actions)
    }

    /// Looks a field up again at click time, so no plaintext is captured by the closure.
    fn secret_text(&self, key: &str) -> Option<SecretString> {
        let (_, details) = self.details.as_ref()?;
        let card = details.card.as_ref();
        let value = match key {
            "username" => details.username.as_ref(),
            "password" => details.password.as_ref(),
            "holder" => card.and_then(|card| card.holder.as_ref()),
            "number" => card.and_then(|card| card.number.as_ref()),
            "expiry" => card.and_then(|card| card.expiry.as_ref()),
            "cvv" => card.and_then(|card| card.cvv.as_ref()),
            "pin" => card.and_then(|card| card.pin.as_ref()),
            other => other
                .strip_prefix("field-")
                .and_then(|index| index.parse::<usize>().ok())
                .and_then(|index| details.fields.get(index))
                .map(|field| &field.value),
        }?;
        Some(value.try_clone())
    }

    fn password_row(&self, password: &SecretString, cx: &mut Context<Self>) -> AnyElement {
        let strength = password_strength(password.expose());
        let element = self.field_row("password".into(), "Parola", password, true, cx);
        div()
            .child(element)
            .child(
                div()
                    .px(px(12.))
                    .pb(px(9.))
                    .mt(px(-4.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(10.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(strength.1))
                    .child(
                        div()
                            .w(px(110.))
                            .h(px(4.))
                            .rounded_full()
                            .bg(rgba(0xffffff14))
                            .child(div().h_full().w(relative(strength.0)).rounded_full().bg(rgb(strength.1))),
                    )
                    .child(strength.2),
            )
            .into_any_element()
    }

    fn totp_row(&self, totp: &Totp, cx: &mut Context<Self>) -> AnyElement {
        let now = unix_seconds();
        let code = totp.code_at(now).map(|code| group_digits(&code)).unwrap_or_else(|_| "------".into());
        let left = totp.remaining_at(now);
        let low = left <= 5;
        let fraction = left as f32 / totp.period.max(1) as f32;
        row(
            "Tek kullanımlık kod",
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(
                    div()
                        .font_family(MONO)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(22.))
                        .text_color(rgb(if low { WARN } else { ACCENT }))
                        .child(code),
                )
                .child(countdown(fraction, left, low)),
            vec![
                icon_button("copy-totp", "Copy", DIM)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let code = this
                            .details
                            .as_ref()
                            .and_then(|(_, details)| details.totp.as_ref())
                            .and_then(|totp| totp.code_now().ok());
                        if let Some(code) = code {
                            this.copy(&code, "Kod", cx);
                        }
                    }))
                    .into_any_element(),
            ],
        )
    }

    fn render_authenticators(&self, cx: &mut Context<Self>) -> AnyElement {
        let now = unix_seconds();
        let tiles = self.authenticators.iter().enumerate().map(|(index, (_, title, account, totp))| {
            let code = totp.code_at(now).map(|code| group_digits(&code)).unwrap_or_default();
            let next = totp
                .code_at(now + u64::from(totp.period))
                .map(|code| group_digits(&code))
                .unwrap_or_default();
            let left = totp.remaining_at(now);
            let low = left <= 5;
            let fraction = left as f32 / totp.period.max(1) as f32;
            let hue = theme::hue_of(title);
            div()
                .id(SharedString::from(format!("tile-{index}")))
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .relative()
                .rounded(px(16.))
                .overflow_hidden()
                .pt(px(12.))
                .px(px(12.))
                .bg(linear_gradient(
                    160.,
                    linear_color_stop(gpui::hsla(hue, 0.7, 0.6, 0.18), 0.),
                    linear_color_stop(rgba(0xffffff08), 0.6),
                ))
                .border_1()
                .border_color(rgba(0xffffff1a))
                .shadow(theme::soft_shadow())
                .cursor_pointer()
                .hover(|style| style.border_color(alpha(ACCENT, 0.4)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .child(monogram(title, 26.))
                        .child(
                            div()
                                .min_w_0()
                                .child(one_line(title.clone()).text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD))
                                .child(one_line(account.clone()).text_size(px(10.5)).text_color(rgb(MUTE))),
                        ),
                )
                .child(
                    div()
                        .mt(px(12.))
                        .font_family(MONO)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(25.))
                        .text_color(rgb(if low { WARN } else { TEXT }))
                        .child(code),
                )
                .child(
                    div()
                        .h(px(16.))
                        .font_family(MONO)
                        .text_size(px(10.))
                        .text_color(rgb(MUTE))
                        .when(low, |line| line.child(format!("sıradaki {next}"))),
                )
                .child(
                    div()
                        .mt(px(8.))
                        .mx(px(-12.))
                        .h(px(3.))
                        .bg(rgba(0xffffff12))
                        .child(
                            div()
                                .h_full()
                                .w(relative(fraction))
                                .bg(if low { theme::alpha(WARN, 1.).into() } else { theme::accent_fill() }),
                        ),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let code = this.authenticators.get(index).and_then(|(_, _, _, totp)| totp.code_now().ok());
                    if let Some(code) = code {
                        this.copy(&code, "Kod", cx);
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
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(4.))
                    .pt(px(4.))
                    .pb(px(12.))
                    .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child("Doğrulayıcı"))
                    .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child("Koda tıkla, kopyalansın"))
                    .child(div().flex_1())
                    .child(
                        theme::ghost_button("add-otp")
                            .child(icon("Plus", ACCENT, 13.))
                            .child("Doğrulayıcı ekle")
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
                                        .child("2FA kodu olan öğe yok. Bir girişe doğrulayıcı ekleyebilirsin."),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }
}

fn group(rows: Vec<AnyElement>) -> AnyElement {
    let count = rows.len();
    well()
        .flex()
        .flex_col()
        .children(rows.into_iter().enumerate().map(move |(index, row)| {
            div()
                .when(index + 1 < count, |row| row.border_b_1().border_color(rgba(0xffffff0f)))
                .child(row)
        }))
        .into_any_element()
}

fn row(label: &str, value: impl IntoElement, actions: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(12.))
        .py(px(9.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_size(px(10.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(MUTE)).mb(px(1.)).child(label.to_owned()))
                .child(value),
        )
        .children(actions)
        .into_any_element()
}

fn tag(text: &'static str, blue: bool) -> impl IntoElement {
    let (fg, bg, edge) = if blue {
        (0xcfe8ff, rgba(0x3cc8ff1f), rgba(0x3cc8ff47))
    } else {
        (0xbff7df, rgba(0x4ff0b01f), rgba(0x4ff0b040))
    };
    div()
        .px(px(5.))
        .py(px(1.))
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(edge)
        .font_family(MONO)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(9.))
        .text_color(rgb(fg))
        .child(text)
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
                theme::ACCENT_2
            } else if c.is_alphabetic() {
                TEXT
            } else {
                WARN
            };
            let mut buffer = [0u8; 4];
            div().text_color(rgb(color)).child(SharedString::from(c.encode_utf8(&mut buffer).to_owned()))
        }))
}

fn countdown(fraction: f32, left: u32, low: bool) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .w(px(44.))
                .h(px(4.))
                .rounded_full()
                .bg(rgba(0xffffff14))
                .child(
                    div()
                        .h_full()
                        .w(relative(fraction))
                        .rounded_full()
                        .bg(if low { theme::alpha(WARN, 1.).into() } else { theme::accent_fill() }),
                ),
        )
        .child(
            div()
                .font_family(MONO)
                .text_size(px(10.5))
                .text_color(rgb(if low { WARN } else { MUTE }))
                .child(format!("{left}s")),
        )
}

fn toast(text: SharedString) -> impl IntoElement {
    div()
        .absolute()
        .bottom(px(22.))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .px(px(14.))
                .py(px(8.))
                .rounded_full()
                .bg(rgba(0x1b1d26f2))
                .border_1()
                .border_color(alpha(ACCENT, 0.35))
                .shadow(theme::soft_shadow())
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.))
                .child(icon("Check", ACCENT, 13.))
                .child(text),
        )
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

/// Pattern-aware strength: (fraction, colour, label).
pub(crate) fn password_strength(password: &str) -> (f32, u32, &'static str) {
    use keycove_core::strength::{Strength, estimate};
    let estimate = estimate(password);
    let (color, label) = match estimate.strength {
        Strength::VeryStrong => (ACCENT, "Çok güçlü"),
        Strength::Strong => (ACCENT, "Güçlü"),
        Strength::Fair => (WARN, "Orta"),
        Strength::Weak => (theme::DANGER, "Zayıf"),
        Strength::VeryWeak => (theme::DANGER, if estimate.common { "Çok yaygın" } else { "Çok zayıf" }),
    };
    (estimate.fraction(), color, label)
}

fn relative_time(ms: i64) -> String {
    let seconds = (keycove_core::now_ms() - ms).max(0) / 1000;
    match seconds {
        0..60 => "Az önce".into(),
        60..3600 => format!("{} dk önce", seconds / 60),
        3600..86400 => format!("{} sa önce", seconds / 3600),
        _ => format!("{} gün önce", seconds / 86400),
    }
}
