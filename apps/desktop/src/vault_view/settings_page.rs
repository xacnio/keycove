//! Settings: security timers, importing from other managers, changing the master password.

use super::VaultView;
use crate::secure_input::{SecureInput, SecureInputEvent};
use crate::store;
use crate::theme::{self, ACCENT_TEXT, DANGER, DIM, MONO, MUTE, SUCCESS, TEXT, icon, panel, primary_button, toggle, well};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Entity, FontWeight, PathPromptOptions, SharedString, Subscription, Window, div, rgb,
};
use crate::theme::px;
use keycove_core::ItemKind;
use keycove_core::import::{self, Format, Imported};
use std::path::PathBuf;

/// The settings page's subcategories, in the order its menu lists them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Security,
    Sync,
    Import,
    Browser,
    App,
    About,
}

impl Section {
    const ALL: [Section; 6] = [Self::Security, Self::Sync, Self::Import, Self::Browser, Self::App, Self::About];

    fn glyph(self) -> &'static str {
        match self {
            Self::Security => "Shield",
            Self::Sync => "Cloud",
            Self::Import => "Download",
            Self::Browser => "Globe",
            Self::App => "Monitor",
            Self::About => "Atom",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Security => "Güvenlik",
            Self::Sync => "Eşitleme ve yedek",
            Self::Import => "İçe aktar",
            Self::Browser => "Tarayıcı",
            Self::App => "Uygulama",
            Self::About => "Hakkında",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Security => "security",
            Self::Sync => "sync",
            Self::Import => "import",
            Self::Browser => "browser",
            Self::App => "app",
            Self::About => "about",
        }
    }

    #[cfg(debug_assertions)]
    pub(super) fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|section| section.id() == id)
    }
}

pub(super) struct State {
    pub(super) section: Section,
    import: Option<Preview>,
    import_error: Option<SharedString>,
    /// The export that was just imported, offered for shredding.
    imported_from: Option<(PathBuf, usize)>,
    current: Entity<SecureInput>,
    new: Entity<SecureInput>,
    confirm: Entity<SecureInput>,
    password_message: Option<(SharedString, bool)>,
    /// `None` until the system has answered.
    pub(super) hello_available: Option<bool>,
    hello_enabled: bool,
    pub(super) scroll: gpui::ScrollHandle,
    hello_busy: bool,
    hello_message: Option<(SharedString, bool)>,
    /// Read from the registry once; the registry is the truth.
    autostart: bool,
    autostart_error: Option<SharedString>,
    /// Takes the key press while a new quick search shortcut is being recorded.
    pub(super) shortcut_focus: gpui::FocusHandle,
    pub(super) recording: bool,
    pub(super) shortcut_error: Option<SharedString>,
}

struct Preview {
    path: PathBuf,
    imported: Imported,
    duplicates: Vec<bool>,
    skip_duplicates: bool,
}

impl Preview {
    fn chosen(&self) -> usize {
        self.duplicates
            .iter()
            .filter(|duplicate| !(self.skip_duplicates && **duplicate))
            .count()
    }
}

impl State {
    pub(super) fn new(window: &mut Window, cx: &mut Context<VaultView>) -> (Self, Vec<Subscription>) {
        let mut subscriptions = Vec::new();
        let mut field = |placeholder: &'static str, cx: &mut Context<VaultView>| {
            let field = cx.new(|cx| SecureInput::new(placeholder, cx));
            subscriptions.push(cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
                SecureInputEvent::Submit => this.change_password(window, cx),
                SecureInputEvent::Changed => {
                    this.settings_page.password_message = None;
                    cx.notify();
                }
            }));
            field
        };
        let current = field("Şu anki ana parola", cx);
        let new = field("Yeni ana parola (en az 10 karakter)", cx);
        let confirm = field("Yeni parolayı tekrar yaz", cx);
        let shortcut_focus = cx.focus_handle();
        // Clicking elsewhere while recording gives the old shortcut back.
        subscriptions.push(cx.on_blur(&shortcut_focus, window, |this: &mut VaultView, _, cx| this.stop_recording(cx)));
        (
            Self {
                section: Section::Security,
                import: None,
                import_error: None,
                imported_from: None,
                current,
                new,
                confirm,
                password_message: None,
                hello_available: None,
                hello_enabled: crate::hello::is_enabled(crate::hello::Slot::Vault),
                scroll: gpui::ScrollHandle::new(),
                hello_busy: false,
                hello_message: None,
                autostart: crate::platform::autostart_enabled(),
                autostart_error: None,
                shortcut_focus,
                recording: false,
                shortcut_error: None,
            },
            subscriptions,
        )
    }

    /// Forgets anything read from an export.
    pub(super) fn clear(&mut self, cx: &mut Context<VaultView>) {
        self.import = None;
        self.import_error = None;
        for field in [&self.current, &self.new, &self.confirm] {
            field.update(cx, |field, _| field.clear());
        }
    }
}

impl VaultView {
    pub fn settings(&self) -> &store::Settings {
        &self.settings
    }

    pub(super) fn set_setting(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut store::Settings)) {
        edit(&mut self.settings);
        crate::motion::apply(self.settings.motion);
        crate::motion::flipped();
        let seconds = self.settings.clipboard_seconds;
        self.generator.update(cx, |generator, _| generator.set_clipboard_seconds(seconds));
        if let Err(error) = store::save_settings(&self.settings) {
            self.notify_toast(format!("Ayarlar kaydedilemedi: {error}"), cx);
        }
        cx.notify();
    }

    /// Adds or removes a site from the ones where the browser never offers to save.
    pub(super) fn set_never_save(&mut self, domain: &str, on: bool, cx: &mut Context<Self>) {
        let domain = domain.to_owned();
        self.set_setting(cx, |settings| {
            settings.never_save.retain(|site| *site != domain);
            if on {
                settings.never_save.push(domain);
                settings.never_save.sort();
            }
        });
    }

    /// Asks the system once whether Hello can be used here.
    pub(super) fn check_hello(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let available = cx.background_executor().spawn(async { crate::hello::available() }).await;
            let _ = this.update(cx, |this, cx| {
                this.settings_page.hello_available = Some(available);
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_hello(&mut self, cx: &mut Context<Self>) {
        crate::motion::flipped();
        let page = &mut self.settings_page;
        if page.hello_busy {
            return;
        }
        page.hello_message = None;
        if page.hello_enabled {
            crate::hello::disable(crate::hello::Slot::Vault);
            page.hello_enabled = false;
            page.hello_message = Some(("Windows Hello kapatıldı".into(), true));
            cx.notify();
            return;
        }
        let Some(vault) = self.vault.as_ref() else {
            return;
        };
        let key = vault.export_vault_key();
        let vault_id = vault.header().vault_id;
        self.settings_page.hello_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::hello::enable(crate::hello::Slot::Vault, &key, vault_id) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let page = &mut this.settings_page;
                page.hello_busy = false;
                match result {
                    Ok(()) => {
                        page.hello_enabled = true;
                        page.hello_message = Some(("Hazır: kilit ekranında Windows Hello ile açabilirsin".into(), true));
                    }
                    Err(error) => page.hello_message = Some((error.into(), false)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn pick_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("İçe aktar".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| this.load_import(path, cx));
        })
        .detach();
    }

    pub(super) fn load_import(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let page = &mut self.settings_page;
        page.section = Section::Import;
        page.import = None;
        page.import_error = None;
        page.imported_from = None;
        let parsed = store::read_export(&path).and_then(|text| {
            let text = text.expose_str().map_err(|_| "Dosya okunamadı".to_owned())?;
            import::parse(text).ok_or_else(|| {
                "Bu dosya tanınmadı. Kaspersky metin dışa aktarması, tarayıcı/parola yöneticisi CSV'si ya da otpauth listesi seç."
                    .to_owned()
            })
        });
        match parsed {
            Ok(imported) => {
                let duplicates = self.find_duplicates(&imported);
                self.settings_page.import = Some(Preview {
                    path,
                    imported,
                    duplicates,
                    skip_duplicates: true,
                });
            }
            Err(error) => self.settings_page.import_error = Some(error.into()),
        }
        cx.notify();
    }

    fn find_duplicates(&self, imported: &Imported) -> Vec<bool> {
        let Some(vault) = self.vault.as_ref() else {
            return vec![false; imported.items.len()];
        };
        let existing: Vec<_> = vault
            .entries()
            .iter()
            .filter(|entry| !entry.overview.trashed)
            .map(|entry| {
                let username = vault
                    .details(entry.id)
                    .ok()
                    .and_then(|details| details.username.as_ref().map(|name| name.expose().to_owned()));
                (entry.overview.clone(), username)
            })
            .collect();
        import::mark_duplicates(&existing, &imported.items)
    }

    fn run_import(&mut self, cx: &mut Context<Self>) {
        let Some(preview) = self.settings_page.import.take() else {
            return;
        };
        let Preview {
            path,
            imported,
            duplicates,
            skip_duplicates,
        } = preview;
        let items: Vec<_> = imported
            .items
            .into_iter()
            .zip(duplicates)
            .filter(|(_, duplicate)| !(skip_duplicates && *duplicate))
            .map(|(item, _)| item)
            .collect();
        let count = items.len();
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        match vault.add_many(items) {
            Ok(_) => {
                self.settings_page.imported_from = Some((path, count));
                self.notify_toast(format!("{count} öğe içe aktarıldı"), cx);
            }
            Err(error) => self.settings_page.import_error = Some(format!("İçe aktarılamadı: {error}").into()),
        }
        cx.notify();
    }

    fn shred_export(&mut self, cx: &mut Context<Self>) {
        let Some((path, _)) = self.settings_page.imported_from.take() else {
            return;
        };
        match store::shred(&path) {
            Ok(()) => self.notify_toast("Dışa aktarma dosyası silindi", cx),
            Err(error) => self.notify_toast(format!("Silinemedi: {error}"), cx),
        }
    }

    pub(super) fn change_password(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let page = &self.settings_page;
        let (current, new, confirm) = (page.current.read(cx), page.new.read(cx), page.confirm.read(cx));
        let message = if current.is_empty() {
            Some("Şu anki parolanı gir.")
        } else if new.chars() < crate::app::MIN_PASSWORD_CHARS {
            Some("Yeni parola en az 10 karakter olmalı.")
        } else if new.secret() != confirm.secret() {
            Some("Yeni parolalar eşleşmiyor.")
        } else {
            None
        };
        if let Some(message) = message {
            self.settings_page.password_message = Some((message.into(), false));
            cx.notify();
            return;
        }
        let Some(secret_key) = store::load_secret_key() else {
            self.settings_page.password_message =
                Some(("Bu cihazda Gizli Anahtar bulunamadı.".into(), false));
            cx.notify();
            return;
        };
        let current = self.settings_page.current.update(cx, |field, _| field.take());
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        let result = match vault.verify_password(&current, &secret_key) {
            Ok(true) => {
                let new = self.settings_page.new.update(cx, |field, _| field.take());
                vault.change_password(&new, &secret_key).map(|()| true)
            }
            other => other,
        };
        self.settings_page.password_message = Some(match result {
            Ok(true) => {
                self.settings_page.confirm.update(cx, |field, _| field.clear());
                ("Ana parola değiştirildi. Gizli Anahtar aynı kaldı.".into(), true)
            }
            Ok(false) => ("Şu anki parola yanlış.".into(), false),
            Err(error) => (format!("Değiştirilemedi: {error}").into(), false),
        });
        cx.notify();
    }

    pub(super) fn render_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = self.settings_page.section;
        let sections: Vec<AnyElement> = match current {
            Section::Security => [
                Some(self.render_security(cx)),
                Some(self.render_hello(cx)),
                Some(self.render_section_settings(cx)),
                self.render_ssh_agent(cx),
                Some(self.render_password(cx)),
            ]
            .into_iter()
            .flatten()
            .collect(),
            Section::Sync => vec![self.render_sync(cx), self.render_backup(cx)],
            Section::Import => vec![self.render_import(cx)],
            Section::Browser => vec![self.render_browsers(cx), self.render_never_save(cx), self.render_site_icons(cx)],
            Section::App => vec![
                self.render_language(cx),
                self.render_quick_settings(cx),
                self.render_menu(cx),
                self.render_background(cx),
                self.render_motion(cx),
            ],
            Section::About => vec![render_about(), render_notices()],
        };
        let entry = |section: Section| {
            let on = section == current;
            theme::nav_row(SharedString::from(format!("settings-{}", section.id())), section.glyph(), section.label(), on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings_page.section = section;
                    cx.notify();
                }))
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .gap(px(20.))
            .child(
                div()
                    .w(px(210.))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(div().pb(px(10.)).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child("Ayarlar"))
                    .children(Section::ALL.map(entry)),
            )
            .child(
                div()
                    .id("settings-scroll")
                    .track_scroll(&self.settings_page.scroll)
                    .flex_1()
                    .min_w_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .max_w(px(720.))
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .pb(px(12.))
                            .child(
                                div()
                                    .pb(px(2.))
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(current.label()),
                            )
                            .child(crate::motion::enter(
                                div().flex().flex_col().gap(px(12.)).children(sections),
                                SharedString::from(format!("section-{}", current.id())),
                                6.,
                            )),
                    ),
            )
            .into_any_element()
    }

    fn render_security(&self, cx: &mut Context<Self>) -> AnyElement {
        let settings = &self.settings;
        let row = |label: &'static str, hint: &'static str, options: Vec<AnyElement>| {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .py(px(8.))
                .child(
                    div()
                        .flex_1()
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(label))
                        .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(hint)),
                )
                .child(div().flex().gap(px(5.)).children(options))
        };
        let lock = [(0, "Kapalı"), (1, "1 dk"), (5, "5 dk"), (15, "15 dk"), (60, "1 sa")]
            .into_iter()
            .map(|(value, text)| {
                option("lock", value, text, settings.auto_lock_minutes == value, cx, move |s| {
                    s.auto_lock_minutes = value
                })
            })
            .collect();
        let clipboard = [(10, "10 sn"), (30, "30 sn"), (60, "1 dk"), (90, "90 sn")]
            .into_iter()
            .map(|(value, text)| {
                option("clip", value, text, settings.clipboard_seconds == value, cx, move |s| {
                    s.clipboard_seconds = value
                })
            })
            .collect();
        let reveal = [(10, "10 sn"), (15, "15 sn"), (30, "30 sn"), (60, "1 dk")]
            .into_iter()
            .map(|(value, text)| {
                option("reveal", value, text, settings.reveal_seconds == value, cx, move |s| {
                    s.reveal_seconds = value
                })
            })
            .collect();
        section(
            "Clock",
            "Kilit ve süreler",
            "Kasa açıkken sırlarının ne kadar ortada kalacağı.",
            div()
                .flex()
                .flex_col()
                .child(row("Otomatik kilit", "Bu kadar süre işlem yapılmazsa kasa kilitlenir.", lock))
                .child(row("Panoyu temizle", "Kopyalanan parola bu süre sonra panodan silinir.", clipboard))
                .child(row("Parolayı gizle", "Gösterilen parola bu süre sonra yeniden gizlenir.", reveal))
                .child(row(
                    "Windows ile birlikte kilitle",
                    "Win+L, ekran kilidi ya da uyku moduna geçince kasa da kilitlenir.",
                    vec![
                        theme::tabbable(div().id("lock-with-system"))
                            .cursor_pointer()
                            .child(toggle(settings.lock_with_system))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_setting(cx, |settings| settings.lock_with_system = !settings.lock_with_system)
                            }))
                            .into_any_element(),
                    ],
                ))
                .into_any_element(),
        )
    }

    fn toggle_autostart(&mut self, cx: &mut Context<Self>) {
        crate::motion::flipped();
        let page = &mut self.settings_page;
        let on = !page.autostart;
        match crate::platform::set_autostart(on) {
            Ok(()) => {
                page.autostart = on;
                page.autostart_error = None;
            }
            Err(error) => page.autostart_error = Some(error.into()),
        }
        cx.notify();
    }

    fn render_background(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.settings_page;
        let row = |id: &'static str, on: bool, label: &'static str, hint: &'static str| {
            theme::tabbable(div().id(id))
                .flex()
                .items_center()
                .gap(px(12.))
                .py(px(6.))
                .rounded(px(6.))
                .cursor_pointer()
                .child(toggle(on))
                .child(
                    div()
                        .flex_1()
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(label))
                        .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(hint)),
                )
        };
        section(
            "Monitor",
            "Arka planda çalışma",
            "Pencereyi kapatınca Keycove bildirim alanında (saatin yanında) açık kalabilir.",
            div()
                .flex()
                .flex_col()
                .child(
                    row(
                        "close-to-tray",
                        self.settings.close_to_tray,
                        "Kapatınca simge olarak çalışmaya devam et",
                        "Tarayıcı eklentisi ve otomatik kilit çalışmaya devam eder. Tamamen kapatmak için simgeye sağ tıklayıp Çıkış'ı seç.",
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_setting(cx, |settings| settings.close_to_tray = !settings.close_to_tray)
                    })),
                )
                .child(
                    row(
                        "autostart",
                        page.autostart,
                        "Windows açılınca başlat",
                        "Oturum açınca Keycove kilitli olarak bildirim alanında başlar; pencere açılmaz.",
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_autostart(cx))),
                )
                .children(page.autostart_error.as_ref().map(|error| {
                    div().pt(px(4.)).text_size(px(12.)).text_color(rgb(DANGER)).child(error.clone())
                }))
                .into_any_element(),
        )
    }

    fn toggle_nav(&mut self, ids: Vec<&'static str>, show: bool, cx: &mut Context<Self>) {
        self.set_setting(cx, |settings| {
            settings.hidden_nav.retain(|hidden| !ids.contains(&hidden.as_str()));
            if !show {
                settings.hidden_nav.extend(ids.iter().map(|id| (*id).to_owned()));
            }
        });
    }

    /// Which sidebar entries show. Hidden ones keep their items, in "Tüm öğeler" and search.
    fn render_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        use super::NavGroup;
        let entries = super::nav_entries();
        let hidden = |id: &str| self.settings.hidden_nav.iter().any(|hidden| hidden == id);
        let technical: Vec<&'static str> =
            entries.iter().filter(|entry| entry.group == NavGroup::Technical).map(|entry| entry.id).collect();
        let technical_shown = technical.iter().any(|id| !hidden(id));
        let chips = |group: NavGroup, cx: &mut Context<Self>| {
            div().flex().flex_wrap().gap(px(6.)).children(entries.iter().filter(|entry| entry.group == group).map(|entry| {
                let shown = !hidden(entry.id);
                let id = entry.id;
                theme::choice(SharedString::from(format!("menu-{id}")), shown)
                    .h(px(28.))
                    .child(icon(entry.glyph, if shown { ACCENT_TEXT } else { MUTE }, 13.))
                    .child(entry.label)
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_nav(vec![id], !shown, cx)))
            }))
        };
        let heading = |text: &'static str| div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(DIM)).child(text);
        let categories = div().flex().flex_wrap().gap(px(6.)).child(chips(NavGroup::Top, cx)).child(chips(NavGroup::Categories, cx));
        let tools = chips(NavGroup::Tools, cx);
        let technical_chips = technical_shown.then(|| chips(NavGroup::Technical, cx));
        section(
            "Grid",
            "Menü",
            "Kullanmadığın bölümleri kenar çubuğundan ve yeni öğe seçicisinden gizle. İçlerindeki öğeler silinmez; Tüm öğeler'de ve aramada görünmeye devam eder.",
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(heading("Kategoriler"))
                .child(categories)
                .child(
                    theme::tabbable(div().id("menu-technical"))
                        .mt(px(4.))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .cursor_pointer()
                        .child(toggle(technical_shown))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child("Teknik bölüm"))
                                .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(
                                    "Sunucular, SSH anahtarları, SSL sertifikaları, kripto cüzdanlar, API anahtarları, lisanslar ve Wi-Fi. Çoğu kişinin ihtiyacı olmaz.",
                                )),
                        )
                        .on_click(cx.listener({
                            let technical = technical.clone();
                            move |this, _, _, cx| this.toggle_nav(technical.clone(), !technical_shown, cx)
                        })),
                )
                .children(technical_chips)
                .child(heading("Araçlar"))
                .child(tools)
                .into_any_element(),
        )
    }

    fn render_motion(&self, cx: &mut Context<Self>) -> AnyElement {
        use crate::motion::Motion;
        let current = self.settings.motion;
        let hint = match current {
            Motion::System if crate::motion::system_reduced() => {
                "Windows'ta animasyon efektleri kapalı; Keycove de hareketsiz açılıyor."
            }
            Motion::System => "Windows'taki \"Animasyon efektleri\" ayarına uyar; şu an açık.",
            Motion::Full => "Öğeler, sayfalar ve bildirimler kısa bir geçişle belirir.",
            Motion::Reduced => "Her şey olduğu yerde, kaydırma ve solma olmadan belirir.",
        };
        section(
            "Sparkle",
            "Animasyonlar",
            "Eklenen öğeler ve açılan sayfalar kısa bir geçişle belirir. Tarayıcı eklentisi de buna uyar.",
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(div().flex().gap(px(5.)).children(Motion::ALL.map(|choice| {
                    theme::choice(SharedString::from(format!("motion-{choice:?}")), current == choice)
                        .child(choice.label())
                        .on_click(cx.listener(move |this, _, _, cx| this.set_setting(cx, |settings| settings.motion = choice)))
                })))
                .child(div().text_size(px(11.5)).text_color(rgb(MUTE)).child(hint))
                .into_any_element(),
        )
    }

    fn render_hello(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.settings_page;
        let body = match page.hello_available {
            None => div().text_size(px(12.)).text_color(rgb(MUTE)).child("Kontrol ediliyor…"),
            Some(false) => div()
                .text_size(px(12.))
                .text_color(rgb(MUTE))
                .child("Bu bilgisayarda Windows Hello kurulu değil. Ayarlar › Hesaplar › Oturum açma seçenekleri'nden PIN, yüz ya da parmak izi ekleyebilirsin."),
            Some(true) => {
                let on = page.hello_enabled;
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        theme::tabbable(div().id("hello-toggle"))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .cursor_pointer()
                            .child(toggle(on))
                            .child(
                                div()
                                    .flex_1()
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(if page.hello_busy { "Windows Hello bekleniyor…" } else { "Windows Hello ile kilidi aç" }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(rgb(MUTE))
                                            .child("Anahtar TPM'de kalır; yüzün, parmak izin ya da PIN'in olmadan çalışmaz. Ana parola her zaman çalışmaya devam eder."),
                                    ),
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_hello(cx))),
                    )
                    .children(page.hello_message.as_ref().map(|(message, good)| {
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(if *good { SUCCESS } else { DANGER }))
                            .child(message.clone())
                    }))
            }
        };
        section(
            "Hello",
            "Windows Hello",
            "Her seferinde ana parolayı yazmadan, yüzün ya da parmak izinle aç.",
            body.into_any_element(),
        )
    }

    fn render_browsers(&self, cx: &mut Context<Self>) -> AnyElement {
        let browsers = crate::bridge::paired();
        let folder = crate::bridge::extension_dir();
        let folder_text = std::fs::canonicalize(&folder)
            .unwrap_or(folder)
            .display()
            .to_string()
            .trim_start_matches(r"\\?\")
            .to_owned();
        let mut body = div().flex().flex_col().gap(px(10.));
        if browsers.is_empty() {
            body = body.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTE))
                    .child("Henüz bağlı tarayıcı yok."),
            );
        } else {
            body = body.child(well().px(px(12.)).py(px(4.)).flex().flex_col().children(browsers.into_iter().map(|browser| {
                let client = browser.client.clone();
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .py(px(7.))
                    .child(icon("Globe", MUTE, 15.))
                    .child(
                        div()
                            .flex_1()
                            .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(browser.browser.clone()))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(MUTE))
                                    .child(format!("Bağlandı: {}", super::relative_time(browser.paired_at))),
                            ),
                    )
                    .child(
                        theme::secondary_button(SharedString::from(format!("unpair-{client}")))
                            .child("Bağlantıyı kes")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                crate::bridge::unpair(&client);
                                this.notify_toast("Tarayıcı bağlantısı kesildi", cx);
                            })),
                    )
            })));
        }
        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .text_size(px(11.5))
                .text_color(rgb(DIM))
                .child("Kurulum: chrome://extensions (Edge'de edge://extensions) › Geliştirici modu › Paketlenmemiş öğe yükle › şu klasörü seç:")
                .child(
                    div()
                        .font_family(MONO)
                        .text_size(px(11.))
                        .text_color(rgb(TEXT))
                        .child(folder_text),
                )
                .child("Sonra araç çubuğundaki Keycove simgesinden Bağlan'ı seç; burada çıkan kodu onayla."),
        );
        section(
            "Globe",
            "Tarayıcı eklentisi",
            "Chrome, Edge ve Brave'de girişleri doldurur ve kaydetmeyi önerir. Yalnız onayladığın tarayıcılar bağlanabilir.",
            body.into_any_element(),
        )
    }

    fn render_site_icons(&self, cx: &mut Context<Self>) -> AnyElement {
        let on = self.settings.fetch_icons;
        let status = self.icon_status();
        section(
            "Globe",
            "Site ikonları",
            "Girişler sitenin ikonunu tarayıcıdan alır; bunun için istek gitmez. İkonlar kasada şifreli durur.",
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    theme::tabbable(div().id("fetch-icons"))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .py(px(6.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .child(toggle(on))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child("Eksik ikonları sitelerden indir"))
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(rgb(MUTE))
                                        .child("Yalnız sitenin kendisine sorulur, arada ikon servisi yok. Siteler isteği görür."),
                                ),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_setting(cx, |settings| settings.fetch_icons = !settings.fetch_icons);
                            this.fetch_missing_icons(cx);
                        })),
                )
                .children(status.map(|text| div().text_size(px(11.5)).text_color(rgb(DIM)).child(text)))
                .into_any_element(),
        )
    }

    fn render_never_save(&self, cx: &mut Context<Self>) -> AnyElement {
        let sites = &self.settings.never_save;
        let body = if sites.is_empty() {
            div()
                .text_size(px(12.))
                .text_color(rgb(MUTE))
                .child("Kaydetme önerisinde \"Bu sitede sorma\" dediğin siteler burada listelenir.")
        } else {
            well().px(px(12.)).py(px(4.)).flex().flex_col().children(sites.iter().map(|site| {
                let domain = site.clone();
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .py(px(5.))
                    .child(icon("Globe", MUTE, 14.))
                    .child(div().flex_1().text_size(px(12.5)).child(site.clone()))
                    .child(
                        theme::secondary_button(SharedString::from(format!("never-{site}")))
                            .child("Yeniden sor")
                            .on_click(cx.listener(move |this, _, _, cx| this.set_never_save(&domain, false, cx))),
                    )
            }))
        };
        section(
            "EyeOff",
            "Kaydetme sorulmayan siteler",
            "Bu sitelerde yeni giriş için kaydetme önerilmez. Kayıtlı girişlerin parolası değişirse güncellemek yine sorulur.",
            body.into_any_element(),
        )
    }

    fn render_import(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.settings_page;
        let mut body = div().flex().flex_col().gap(px(10.));
        match &page.import {
            None => {
                body = body
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.))
                            .child(theme::chip("Kaspersky (.txt)", "File", false))
                            .child(theme::chip("Chrome · Edge · Firefox (.csv)", "Globe", false))
                            .child(theme::chip("Bitwarden · 1Password · Proton (.csv)", "Key", false))
                            .child(theme::chip("otpauth listesi", "Clock", false)),
                    )
                    .child(
                        div().flex().child(
                            primary_button("pick-import", "Dosya seç…")
                                .on_click(cx.listener(|this, _, window, cx| this.pick_import(window, cx))),
                        ),
                    );
            }
            Some(preview) => body = body.child(self.render_preview(preview, cx)),
        }
        if let Some(error) = &page.import_error {
            body = body.child(div().text_size(px(12.)).text_color(rgb(DANGER)).child(error.clone()));
        }
        if let Some((path, count)) = &page.imported_from {
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            body = body.child(
                well()
                    .p(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(icon("ShieldCheck", SUCCESS, 16.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(12.))
                            .child(format!("{count} öğe kasana eklendi. "))
                            .child(
                                div()
                                    .text_color(rgb(DIM))
                                    .child(format!("“{name}” şifresiz duruyor; artık gerek yoksa sil.")),
                            ),
                    )
                    .child(
                        theme::secondary_button("shred")
                            .child(icon("Trash", theme::DANGER, 13.))
                            .child("Dosyayı güvenle sil")
                            .on_click(cx.listener(|this, _, _, cx| this.shred_export(cx))),
                    ),
            );
        }
        section(
            "Download",
            "İçe aktar",
            "Başka bir parola yöneticisinden ya da tarayıcıdan dışa aktardığın dosyayı seç. Dosya sadece bu bilgisayarda okunur.",
            body.into_any_element(),
        )
    }

    fn render_preview(&self, preview: &Preview, cx: &mut Context<Self>) -> AnyElement {
        let items = &preview.imported.items;
        let count = |kind: ItemKind| items.iter().filter(|(overview, _)| overview.kind == kind).count();
        let with_totp = items.iter().filter(|(overview, _)| overview.has_totp).count();
        let duplicates = preview.duplicates.iter().filter(|duplicate| **duplicate).count();
        let format = match preview.imported.format {
            Format::KasperskyText => "Kaspersky metin dışa aktarması",
            Format::Csv => "CSV",
            Format::OtpAuthList => "otpauth listesi",
        };
        let name = preview
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let stat = |value: usize, label: &'static str| {
            div()
                .flex_1()
                .p(px(10.))
                .rounded(px(8.))
                .bg(rgb(theme::FIELD))
                .border_1()
                .border_color(rgb(theme::LINE))
                .child(
                    div()
                        .font_family(MONO)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(18.))
                        .child(value.to_string()),
                )
                .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(label))
        };
        let sample: Vec<AnyElement> = items
            .iter()
            .zip(&preview.duplicates)
            .take(8)
            .map(|((overview, _), duplicate)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .py(px(4.))
                    .child(theme::monogram(&overview.title, 22.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(theme::one_line(overview.title.clone()).text_size(px(12.)))
                            .child(
                                theme::one_line(overview.subtitle.clone())
                                    .text_size(px(10.5))
                                    .text_color(rgb(MUTE)),
                            ),
                    )
                    .when(*duplicate, |row| row.child(theme::chip("zaten var", "Copy", false)))
                    .into_any_element()
            })
            .collect();
        let chosen = preview.chosen();
        let skip = preview.skip_duplicates;
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(icon("File", DIM, 14.))
                    .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(name))
                    .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(format)),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(stat(count(ItemKind::Login), "giriş"))
                    .child(stat(count(ItemKind::Note), "not"))
                    .child(stat(with_totp, "2FA"))
                    .child(stat(duplicates, "zaten kasada"))
                    .child(stat(preview.imported.skipped, "okunamadı")),
            )
            .child(well().px(px(12.)).py(px(6.)).flex().flex_col().children(sample).when(items.len() > 8, |list| {
                list.child(
                    div()
                        .pt(px(4.))
                        .text_size(px(11.))
                        .text_color(rgb(MUTE))
                        .child(format!("… ve {} öğe daha", items.len() - 8)),
                )
            }))
            .when(duplicates > 0, |column| {
                column.child(
                    theme::tabbable(div().id("skip-dupes"))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .child(icon(if skip { "Check" } else { "Square" }, if skip { ACCENT_TEXT } else { DIM }, 14.))
                        .child("Kasada zaten olanları atla")
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(preview) = this.settings_page.import.as_mut() {
                                preview.skip_duplicates = !preview.skip_duplicates;
                            }
                            cx.notify();
                        })),
                )
            })
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        primary_button("run-import", format!("{chosen} öğeyi içe aktar"))
                            .when(chosen == 0, |button| button.opacity(0.45))
                            .on_click(cx.listener(|this, _, _, cx| this.run_import(cx))),
                    )
                    .child(
                        theme::secondary_button("cancel-import")
                            .child("Vazgeç")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.settings_page.import = None;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }

    fn render_password(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.settings_page;
        section(
            "Key",
            "Ana parola",
            "Değiştirince kasa anahtarı yeni parolanla yeniden sarılır; öğeler yeniden şifrelenmez, Gizli Anahtar değişmez.",
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .max_w(px(420.))
                .child(div().w_full().flex().child(page.current.clone()))
                .child(div().w_full().flex().child(page.new.clone()))
                .child(div().w_full().flex().child(page.confirm.clone()))
                .children(page.password_message.as_ref().map(|(message, good)| {
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(if *good { SUCCESS } else { DANGER }))
                        .child(message.clone())
                }))
                .child(
                    div().flex().child(
                        primary_button("change-password", "Parolayı değiştir")
                            .on_click(cx.listener(|this, _, window, cx| this.change_password(window, cx))),
                    ),
                )
                .into_any_element(),
        )
    }
}

fn option(
    group: &'static str,
    value: u32,
    text: &'static str,
    on: bool,
    cx: &mut Context<VaultView>,
    apply: impl Fn(&mut store::Settings) + 'static,
) -> AnyElement {
    theme::choice(SharedString::from(format!("{group}-{value}")), on)
        .child(text)
        .on_click(cx.listener(move |this, _, _, cx| this.set_setting(cx, &apply)))
        .into_any_element()
}

pub(super) fn section(glyph: &str, title: &'static str, subtitle: &'static str, body: AnyElement) -> AnyElement {
    panel()
        .rounded(px(10.))
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .gap(px(10.))
                .child(div().pt(px(1.)).child(icon(glyph, MUTE, 15.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(div().mt(px(2.)).text_size(px(12.)).line_height(px(17.)).text_color(rgb(MUTE)).child(subtitle)),
                ),
        )
        .child(body)
        .into_any_element()
}

fn render_about() -> AnyElement {
    let line = |label: &'static str, value: String| {
        div()
            .flex()
            .gap(px(10.))
            .py(px(3.))
            .text_size(px(12.))
            .child(div().w(px(150.)).flex_shrink_0().text_color(rgb(MUTE)).child(label))
            .child(div().flex_1().min_w_0().text_color(rgb(TEXT)).child(value))
    };
    section(
        "Atom",
        "Şifreleme",
        "Kasan bu bilgisayarda böyle korunuyor.",
        div()
            .flex()
            .flex_col()
            .child(line("Anahtar türetme", "Argon2id · 128 MiB · 3 tur + 128-bit Gizli Anahtar".into()))
            .child(line("Öğe şifreleme", "XChaCha20-Poly1305 · öğe başına ayrı anahtar".into()))
            .child(line("Kuantum sonrası", "X-Wing (ML-KEM-768 + X25519) · senkron ve paylaşım için".into()))
            .child(line("Bellek", "Kilitli sayfalar · kullanımdan sonra sıfırlama · ekran kaydına kapalı".into()))
            .child(line("Kasa dosyası", store::vault_path().display().to_string()))
            .child(line("Sürüm", format!("Keycove {}", env!("CARGO_PKG_VERSION"))))
            .into_any_element(),
    )
}

/// Credits for the data Keycove ships with.
fn render_notices() -> AnyElement {
    let source = |name: &'static str, license: &'static str, use_: &'static str| {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .py(px(5.))
            .child(
                div()
                    .flex_1()
                    .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(name))
                    .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(use_)),
            )
            .child(theme::chip(license, "File", false))
    };
    section(
        "Card",
        "Kart verisi",
        "Kart numarasından banka ve kart ağını bulmak için cihazda duran bir tablo kullanılır; numara hiçbir yere gönderilmez.",
        div()
            .flex()
            .flex_col()
            .child(source("Techbuddie Solutions · binlist-data", "CC BY 4.0", "Dünya geneli BIN aralıkları (Ian Nuttall ve Venelin Kochev listelerini birleştirir)"))
            .child(source("mamuk0 · turkey-binlist-json", "Apache 2.0", "Türk bankalarının BIN aralıkları ve kart programları"))
            .into_any_element(),
    )
}
