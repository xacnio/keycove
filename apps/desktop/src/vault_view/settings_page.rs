//! Settings: security timers, importing from other managers, changing the master password.

use keycove_i18n::{t, tr};
use super::VaultView;
use crate::secure_input::{SecureInput, SecureInputEvent};
use crate::store;
use crate::theme::{self, accent_text, DANGER, DIM, MONO, MUTE, SUCCESS, TEXT, icon, panel, primary_button, toggle, well};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Entity, FontWeight, PathPromptOptions, SharedString, Subscription, Window, div, rgb,
};
use crate::theme::px;
use gpui_component::scroll::Scrollbar;
use keycove_core::ItemKind;
use keycove_core::import::{self, Format, Imported, kaspersky_vault};
use std::path::PathBuf;

/// The settings page's subcategories, in the order its menu lists them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Security,
    Credentials,
    Protected,
    Sync,
    Import,
    Backup,
    Browser,
    Appearance,
    App,
    About,
}

impl Section {
    const ALL: [Section; 10] = [
        Self::Security,
        Self::Credentials,
        Self::Protected,
        Self::Sync,
        Self::Import,
        Self::Backup,
        Self::Browser,
        Self::Appearance,
        Self::App,
        Self::About,
    ];

    fn glyph(self) -> &'static str {
        match self {
            Self::Security => "Shield",
            Self::Credentials => "Key",
            Self::Protected => "Lock",
            Self::Sync => "Cloud",
            Self::Import => "Download",
            Self::Backup => "Upload",
            Self::Browser => "Globe",
            Self::Appearance => "Palette",
            Self::App => "Monitor",
            Self::About => "Atom",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Security => t("Security"),
            Self::Credentials => t("Master password"),
            Self::Protected => t("Protected and technical"),
            Self::Sync => t("Sync"),
            Self::Import => t("Import"),
            Self::Backup => t("Export"),
            Self::Browser => t("Browser"),
            Self::Appearance => t("Appearance"),
            Self::App => t("App"),
            Self::About => t("About"),
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Security => "security",
            Self::Credentials => "credentials",
            Self::Protected => "protected",
            Self::Sync => "sync",
            Self::Import => "import",
            Self::Backup => "backup",
            Self::Browser => "browser",
            Self::Appearance => "appearance",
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
    /// About › Credits shows every package, not just the credits.
    pub(super) credits_open: bool,
    /// Where the long list of packages is scrolled, for its bar.
    pub(super) credits_scroll: gpui::UniformListScrollHandle,
    import: Option<Preview>,
    import_error: Option<SharedString>,
    /// The file that was just imported, how many items it gave, and whether it was plaintext (then
    /// it is offered for shredding).
    imported_from: Option<(PathBuf, usize, bool)>,
    /// A Kaspersky Password Manager vault backup waiting for its main password.
    kaspersky: Option<PathBuf>,
    /// The Kaspersky main password. Taken out (and so wiped) as soon as it is used.
    kaspersky_password: Entity<SecureInput>,
    /// The backup is being opened on a background thread.
    kaspersky_busy: bool,
    current: Entity<SecureInput>,
    new: Entity<SecureInput>,
    confirm: Entity<SecureInput>,
    password_message: Option<(SharedString, bool)>,
    /// The cost of guessing the master password, as chosen (an index into the levels; none until
    /// one is picked) and the
    /// password asked before it is applied.
    pub(super) strength_level: Option<usize>,
    pub(super) strength_password: Entity<SecureInput>,
    pub(super) strength_message: Option<(SharedString, bool)>,
    /// `None` until the system has answered.
    pub(super) hello_available: Option<bool>,
    hello_enabled: bool,
    pub(super) scroll: gpui::ScrollHandle,
    hello_busy: bool,
    /// When the system last answered an enable: a toggle right after is ignored.
    hello_answered: Option<std::time::Instant>,
    hello_message: Option<(SharedString, bool)>,
    /// Read from the registry once; the registry is the truth.
    autostart: bool,
    autostart_error: Option<SharedString>,
    /// Takes the key press while a new quick search shortcut is being recorded.
    pub(super) shortcut_focus: gpui::FocusHandle,
    pub(super) recording: bool,
    pub(super) shortcut_error: Option<SharedString>,
    /// Where the background picture's blur and veil sliders were last drawn, for a click to
    /// find its level.
    /// The master password asked before the Secret Key is shown, and what went wrong.
    pub(super) kit_password: Entity<SecureInput>,
    pub(super) kit_message: Option<SharedString>,
    pub(super) blur_track: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    pub(super) dim_track: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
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
        let current = field(t("Current master password"), cx);
        let new = field(t("New master password (at least 10 characters)"), cx);
        let confirm = field(t("Confirm new password"), cx);
        let kaspersky_password = cx.new(|cx| SecureInput::new(t("Kaspersky main password"), cx));
        subscriptions.push(cx.subscribe_in(&kaspersky_password, window, |this, _, event, _, cx| match event {
            SecureInputEvent::Submit => this.open_kaspersky(cx),
            SecureInputEvent::Changed => {
                if this.settings_page.import_error.take().is_some() {
                    cx.notify();
                }
            }
        }));
        let kit_password = cx.new(|cx| SecureInput::new(t("Master password"), cx));
        subscriptions.push(cx.subscribe_in(&kit_password, window, |this, _, event, _, cx| match event {
            SecureInputEvent::Submit => this.show_secret_key(cx),
            SecureInputEvent::Changed => {
                if this.settings_page.kit_message.take().is_some() {
                    cx.notify();
                }
            }
        }));
        let strength_password = cx.new(|cx| SecureInput::new(t("Master password"), cx));
        subscriptions.push(cx.subscribe_in(&strength_password, window, |this, _, event, _, cx| match event {
            SecureInputEvent::Submit => this.apply_strength(cx),
            SecureInputEvent::Changed => {
                if this.settings_page.strength_message.take().is_some() {
                    cx.notify();
                }
            }
        }));
        VaultView::watch_system_keys(cx);
        let shortcut_focus = cx.focus_handle();
        // Clicking elsewhere while recording gives the old shortcut back.
        subscriptions.push(cx.on_blur(&shortcut_focus, window, |this: &mut VaultView, _, cx| this.stop_recording(cx)));
        (
            Self {
                section: Section::Security,
                credits_open: false,
                credits_scroll: gpui::UniformListScrollHandle::new(),
                import: None,
                import_error: None,
                imported_from: None,
                kaspersky: None,
                kaspersky_password,
                kaspersky_busy: false,
                current,
                new,
                confirm,
                password_message: None,
                strength_level: None,
                strength_password,
                strength_message: None,
                hello_available: None,
                hello_enabled: crate::hello::is_enabled(crate::hello::Slot::Vault),
                scroll: gpui::ScrollHandle::new(),
                hello_busy: false,
                hello_answered: None,
                hello_message: None,
                autostart: crate::platform::autostart_enabled(),
                autostart_error: None,
                shortcut_focus,
                recording: false,
                shortcut_error: None,
                kit_password,
                kit_message: None,
                blur_track: Default::default(),
                dim_track: Default::default(),
            },
            subscriptions,
        )
    }

    /// Forgets anything read from an export.
    pub(super) fn clear(&mut self, cx: &mut Context<VaultView>) {
        self.import = None;
        self.import_error = None;
        self.kaspersky = None;
        self.kit_message = None;
        self.strength_message = None;
        for field in [&self.current, &self.new, &self.confirm, &self.kaspersky_password, &self.kit_password, &self.strength_password] {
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
            self.notify_toast(tr!("Couldn’t save settings: {error}", error), cx);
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
        // The system's dialog closes on Enter, and that key can land on this toggle, still focused:
        // a toggle right after the dialog answered is that key, not a choice.
        if page.hello_busy || page.hello_answered.is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(1200)) {
            return;
        }
        page.hello_message = None;
        if page.hello_enabled {
            crate::hello::disable(crate::hello::Slot::Vault);
            page.hello_enabled = false;
            page.hello_message = Some((crate::hello::say(t("Windows Hello turned off")).into(), true));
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
                page.hello_answered = Some(std::time::Instant::now());
                match result {
                    Ok(()) => {
                        page.hello_enabled = true;
                        page.hello_message = Some((crate::hello::say(t("You can now use Windows Hello on the lock screen")).into(), true));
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
            prompt: Some(t("Import").into()),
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
        page.kaspersky = None;
        page.kaspersky_password.update(cx, |field, _| field.clear());
        // An encrypted Kaspersky backup: ask for its main password before reading anything.
        let edb = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case(kaspersky_vault::EXTENSION));
        if kaspersky_vault::is_vault(&path) {
            page.kaspersky = Some(path);
            cx.notify();
            return;
        }
        if edb {
            page.import_error = Some(kaspersky_vault::Error::NotAVault.to_string().into());
            cx.notify();
            return;
        }
        let parsed = store::read_export(&path).and_then(|text| {
            let text = text.expose_str().map_err(|_| t("Couldn’t read file").to_owned())?;
            import::parse(text).ok_or_else(|| {
                t("Unrecognized file. Choose a Kaspersky text export or vault backup (.edb), a CSV from a browser or password manager, or an otpauth list.")
                    .to_owned()
            })
        });
        match parsed {
            Ok(imported) => self.show_import(path, imported),
            Err(error) => self.settings_page.import_error = Some(error.into()),
        }
        cx.notify();
    }

    fn show_import(&mut self, path: PathBuf, imported: Imported) {
        let duplicates = self.find_duplicates(&imported);
        self.settings_page.import = Some(Preview {
            path,
            imported,
            duplicates,
            skip_duplicates: true,
        });
    }

    /// Opens the waiting Kaspersky backup with the main password typed in. The password leaves the
    /// field here and is wiped when the background read is done with it; a failure names the step
    /// that failed (password check or values), never a value.
    fn open_kaspersky(&mut self, cx: &mut Context<Self>) {
        let page = &mut self.settings_page;
        if page.kaspersky_busy {
            return;
        }
        let Some(path) = page.kaspersky.clone() else {
            return;
        };
        if page.kaspersky_password.read(cx).is_empty() {
            page.import_error = Some(t("Enter the Kaspersky main password.").into());
            cx.notify();
            return;
        }
        let password = page.kaspersky_password.update(cx, |field, _| field.take());
        page.kaspersky_busy = true;
        page.import_error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let file = path.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let result = kaspersky_vault::read(&file, password.expose());
                    drop(password);
                    result
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let page = &mut this.settings_page;
                page.kaspersky_busy = false;
                cx.notify();
                // Gone back or picked another file meanwhile: drop what was read.
                if page.kaspersky.as_ref() != Some(&path) {
                    return;
                }
                match result {
                    Ok(imported) => {
                        page.kaspersky = None;
                        this.show_import(path, imported);
                    }
                    Err(error) => page.import_error = Some(error.to_string().into()),
                }
            });
        })
        .detach();
    }

    fn cancel_kaspersky(&mut self, cx: &mut Context<Self>) {
        let page = &mut self.settings_page;
        page.kaspersky = None;
        page.import_error = None;
        page.kaspersky_password.update(cx, |field, _| field.clear());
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
        let plaintext = imported.format != Format::KasperskyVault;
        let (kept, items): (Vec<usize>, Vec<_>) = imported
            .items
            .into_iter()
            .zip(duplicates)
            .enumerate()
            .filter(|(_, (_, duplicate))| !(skip_duplicates && *duplicate))
            .map(|(index, (item, _))| (index, item))
            .unzip();
        let count = items.len();
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        match vault.add_many(items) {
            Ok(ids) => {
                // The files go into their items once those exist.
                let mut failed = 0usize;
                for file in imported.attachments {
                    let Some(at) = kept.iter().position(|index| *index == file.item) else {
                        continue;
                    };
                    if vault.attach(ids[at], &file.name, file.bytes.expose()).is_err() {
                        failed += 1;
                    }
                }
                self.settings_page.imported_from = Some((path, count, plaintext));
                if failed > 0 {
                    self.notify_toast(tr!("Imported {count} {count|item|items} · {failed} {failed|file|files} couldn’t be added", count, failed), cx);
                } else {
                    self.notify_toast(tr!("Imported {count} {count|item|items}", count), cx);
                }
            }
            Err(error) => self.settings_page.import_error = Some(tr!("Couldn’t import: {error}", error).into()),
        }
        cx.notify();
    }

    fn shred_export(&mut self, cx: &mut Context<Self>) {
        let Some((path, ..)) = self.settings_page.imported_from.take() else {
            return;
        };
        match store::shred(&path) {
            Ok(()) => self.notify_toast(t("Export file deleted"), cx),
            Err(error) => self.notify_toast(tr!("Couldn’t delete: {error}", error), cx),
        }
    }

    pub(super) fn change_password(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let page = &self.settings_page;
        let (current, new, confirm) = (page.current.read(cx), page.new.read(cx), page.confirm.read(cx));
        let message = if current.is_empty() {
            Some(t("Enter your current password."))
        } else if new.chars() < crate::app::MIN_PASSWORD_CHARS {
            Some(t("Your new password must be at least 10 characters long."))
        } else if new.secret() != confirm.secret() {
            Some(t("New passwords don’t match."))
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
                Some((t("Secret Key not found on this device.").into(), false));
            cx.notify();
            return;
        };
        let current = self.settings_page.current.update(cx, |field, _| field.take_typed());
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        let result = match current.verify(vault, &secret_key) {
            Ok(true) => {
                let new = self.settings_page.new.update(cx, |field, _| field.take());
                vault.change_password(&new, &secret_key).map(|()| true)
            }
            other => other,
        };
        self.settings_page.password_message = Some(match result {
            Ok(true) => {
                self.settings_page.confirm.update(cx, |field, _| field.clear());
                (t("Master password changed. Your Secret Key is unchanged.").into(), true)
            }
            Ok(false) => (t("Incorrect current password.").into(), false),
            Err(error) => (tr!("Couldn’t change password: {error}", error).into(), false),
        });
        cx.notify();
    }

    pub(super) fn render_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = self.settings_page.section;
        let sections: Vec<AnyElement> = match current {
            Section::Security => [
                // Unlocking: a warning first when it applies, then locking and biometrics.
                self.render_older_vault(cx),
                Some(self.render_security(cx)),
                self.render_hello(cx),
            ]
            .into_iter()
            .flatten()
            .collect(),
            Section::Credentials => [
                Some(self.render_password(cx)),
                self.render_strength(cx),
                self.vault.as_ref().map(|v| v.needs_secret_key()).unwrap_or(true).then(|| self.render_secret_key(cx)),
            ]
            .into_iter()
            .flatten()
            .collect(),
            Section::Protected => [Some(self.render_section_settings(cx)), self.render_ssh_agent(cx)]
                .into_iter()
                .flatten()
                .collect(),
            Section::Sync => vec![self.render_sync(cx)],
            Section::Import => vec![self.render_import(cx)],
            Section::Backup => vec![self.render_backup(cx)],
            Section::Browser => vec![self.render_browsers(cx), self.render_never_save(cx), self.render_site_icons(cx)],
            Section::App => [
                Some(self.render_language(cx)),
                self.render_quick_settings(cx),
                Some(self.render_menu(cx)),
                self.render_background(cx),
            ]
            .into_iter()
            .flatten()
            .collect(),
            Section::Appearance => vec![
                self.render_accent(cx),
                self.render_app_icon(cx),
                self.render_wallpaper(cx),
                self.render_look_sync(cx),
                self.render_motion(cx),
            ],
            Section::About => vec![self.render_about(cx), self.render_credits(cx)],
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
                    .child(div().pb(px(10.)).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(t("Settings")))
                    .children(Section::ALL.map(entry)),
            )
            .child(
                // Its own bar over the right edge (the pinned layer: an absolute bar with no edges would land below).
                div().relative().flex_1().min_w_0().flex().flex_col().child(
                div()
                    .id("settings-scroll")
                    .track_scroll(&self.settings_page.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(1100.))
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
                    ))
                .child(div().absolute().top_0().left_0().right_0().bottom_0().child(Scrollbar::vertical(&self.settings_page.scroll))),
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
        let lock = [(0, t("Off")), (1, t("1 min")), (5, t("5 min")), (15, t("15 min")), (60, t("1 hr"))]
            .into_iter()
            .map(|(value, text)| {
                option("lock", value, text, settings.auto_lock_minutes == value, cx, move |s| {
                    s.auto_lock_minutes = value
                })
            })
            .collect();
        let clipboard = [(10, t("10 sec")), (30, t("30 sec")), (60, t("1 min")), (90, t("90 sec"))]
            .into_iter()
            .map(|(value, text)| {
                option("clip", value, text, settings.clipboard_seconds == value, cx, move |s| {
                    s.clipboard_seconds = value
                })
            })
            .collect();
        let reveal = [(10, t("10 sec")), (15, t("15 sec")), (30, t("30 sec")), (60, t("1 min"))]
            .into_iter()
            .map(|(value, text)| {
                option("reveal", value, text, settings.reveal_seconds == value, cx, move |s| {
                    s.reveal_seconds = value
                })
            })
            .collect();
        section(
            "Clock",
            t("Locking and timeouts"),
            t("Choose how long sensitive information stays visible while your vault is unlocked."),
            div()
                .flex()
                .flex_col()
                .child(row(t("Auto-lock"), t("Lock the vault after this much inactivity."), lock))
                .child(row(t("Clear clipboard"), t("Remove copied passwords from the clipboard after this long."), clipboard))
                .child(row(t("Hide password"), t("Hide revealed passwords again after this long."), reveal))
                .child(row(
                    if cfg!(windows) {
                        t("Lock with Windows")
                    } else if cfg!(target_os = "macos") {
                        t("Lock with your Mac")
                    } else {
                        t("Lock with the screen")
                    },
                    if cfg!(windows) {
                        t("Lock the vault when you press Win+L, lock the screen, or put your computer to sleep.")
                    } else if cfg!(target_os = "macos") {
                        t("Lock the vault when you lock your Mac’s screen, another user takes it over, or it goes to sleep.")
                    } else {
                        t("Lock the vault when you lock the screen or the computer goes to sleep.")
                    },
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

    /// Keeping Keycove in the tray (the menu bar on macOS) and starting it at sign-in. On Linux
    /// only when a panel shows tray icons: otherwise a closed window could not be brought back.
    fn render_background(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let linux = cfg!(all(unix, not(target_os = "macos")));
        if linux && !crate::shell::tray_shown() {
            return None;
        }
        let mac = cfg!(target_os = "macos");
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
                        .min_w_0()
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(label))
                        .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(hint)),
                )
        };
        Some(section(
            "Monitor",
            t("Run in the background"),
            if mac {
                t("Keycove can stay in the menu bar when you close the window.")
            } else {
                t("Keycove can stay in the system tray next to the clock when you close the window.")
            },
            div()
                .flex()
                .flex_col()
                .child(
                    row(
                        "close-to-tray",
                        self.settings.close_to_tray,
                        if mac { t("Keep running in the menu bar when closed") } else { t("Keep running in the system tray when closed") },
                        if mac {
                            t("The browser extension and auto-lock keep working. To quit, click the menu bar icon and choose Quit.")
                        } else if linux {
                            t("Closing sends the window down to the dock; the browser extension and auto-lock keep working. To quit, open the tray icon's menu and choose Quit.")
                        } else {
                            t("The browser extension and auto-lock keep working. To quit, right-click the tray icon and choose Quit.")
                        },
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_setting(cx, |settings| settings.close_to_tray = !settings.close_to_tray)
                    })),
                )
                .child(
                    row(
                        "autostart",
                        page.autostart,
                        if mac { t("Open at login") } else if linux { t("Start at sign-in") } else { t("Start with Windows") },
                        if mac {
                            t("When you log in, Keycove starts locked in the menu bar without opening a window.")
                        } else if linux {
                            t("When you sign in, Keycove starts locked, its window down in the dock.")
                        } else {
                            t("When you sign in, Keycove starts locked in the system tray without opening a window.")
                        },
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_autostart(cx))),
                )
                .children(page.autostart_error.as_ref().map(|error| {
                    div().pt(px(4.)).text_size(px(12.)).text_color(rgb(DANGER)).child(error.clone())
                }))
                .into_any_element(),
        ))
    }

    fn toggle_nav(&mut self, ids: Vec<&'static str>, show: bool, cx: &mut Context<Self>) {
        self.set_setting(cx, |settings| {
            settings.hidden_nav.retain(|hidden| !ids.contains(&hidden.as_str()));
            if !show {
                settings.hidden_nav.extend(ids.iter().map(|id| (*id).to_owned()));
            }
            // Hidden kinds ride on the look now, so the choice reaches the other devices.
            settings.look_changed_at = keycove_core::now_ms();
        });
    }

    /// Which sidebar entries show. Hidden ones keep their items, in "All items" and search.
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
                    .child(icon(entry.glyph, if shown { accent_text() } else { MUTE }, 13.))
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
            t("Menu"),
            t("Hide unused sections from the sidebar and new item menu. Your items stay in All items and search."),
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(heading(t("Categories")))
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
                                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(t("Technical items")))
                                .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(
                                    t("Servers, SSH keys, SSL certificates, crypto wallets, API keys, licenses, and Wi-Fi networks. Most people won’t need these."),
                                )),
                        )
                        .on_click(cx.listener({
                            let technical = technical.clone();
                            move |this, _, _, cx| this.toggle_nav(technical.clone(), !technical_shown, cx)
                        })),
                )
                .children(technical_chips)
                .child(heading(t("Tools")))
                .child(tools)
                .into_any_element(),
        )
    }

    fn render_motion(&self, cx: &mut Context<Self>) -> AnyElement {
        use crate::motion::Motion;
        let current = self.settings.motion;
        let hint = match current {
            Motion::System if crate::motion::system_reduced() => {
                if cfg!(windows) {
                    t("Animation effects are off in Windows, so Keycove opens without animations.")
                } else if cfg!(target_os = "macos") {
                    t("Reduce motion is on in macOS, so Keycove opens without animations.")
                } else {
                    t("Animations are off on your desktop, so Keycove opens without animations.")
                }
            }
            Motion::System if cfg!(windows) => t("Follows the Windows “Animation effects” setting, which is currently on."),
            Motion::System if cfg!(target_os = "macos") => t("Follows Reduce motion in macOS Accessibility settings, which is currently off."),
            Motion::System => t("Follows your desktop’s animation setting, which is currently on."),
            Motion::Full => t("Items, pages, and notifications appear with a brief transition."),
            Motion::Reduced => t("Everything appears in place without sliding or fading."),
        };
        section(
            "Sparkle",
            t("Animations"),
            t("New items and pages appear with a brief transition. The browser extension follows this setting too."),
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

    /// Windows Hello, Touch ID, or on Linux the system's own authentication (polkit: the
    /// password, or a fingerprint where sign-in takes one).
    fn render_hello(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let page = &self.settings_page;
        let body = match page.hello_available {
            None => div().text_size(px(12.)).text_color(rgb(MUTE)).child(t("Checking…")),
            Some(false) => div()
                .text_size(px(12.))
                .text_color(rgb(MUTE))
                .child(if cfg!(target_os = "macos") {
                    t("Touch ID isn’t set up on this Mac. Add a fingerprint in System Settings › Touch ID & Password.")
                } else if cfg!(unix) {
                    t("Keycove’s system permission isn’t installed. Copy dev.xacnio.keycove.policy, which comes with Keycove, to /usr/share/polkit-1/actions/ (this needs administrator rights), then open the settings again.")
                } else {
                    t("Windows Hello isn’t set up on this computer. Add a PIN, face, or fingerprint under Settings › Accounts › Sign-in options.")
                }),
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
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(if page.hello_busy { crate::hello::say(t("Waiting for Windows Hello…")) } else { crate::hello::say(t("Unlock with Windows Hello")) }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(rgb(MUTE))
                                            .child(if cfg!(target_os = "macos") {
                                                t("The key stays in this Mac’s keychain and opens only after Touch ID. You can always use your master password.")
                                            } else if cfg!(unix) {
                                                t("The key stays in your keyring and opens only after the system confirms it’s you: your password, or your fingerprint if you sign in with it. You can always use your master password.")
                                            } else {
                                                t("The key stays in the TPM and requires your face, fingerprint, or PIN. You can always use your master password.")
                                            }),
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
        Some(section(
            crate::hello::GLYPH,
            crate::hello::title(),
            if cfg!(windows) {
                t("Unlock with your face or fingerprint without entering your master password every time.")
            } else if cfg!(all(unix, not(target_os = "macos"))) {
                t("Unlock with your computer’s password or fingerprint instead of the master password.")
            } else {
                t("Unlock with your fingerprint without entering your master password every time.")
            },
            body.into_any_element(),
        ))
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
                    .child(t("No browsers connected yet.")),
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
                                    .child(tr!("Connected: {time}", time = super::relative_time(browser.paired_at))),
                            ),
                    )
                    .child(
                        theme::secondary_button(SharedString::from(format!("unpair-{client}")))
                            .child(t("Disconnect"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                crate::bridge::unpair(&client);
                                this.notify_toast(t("Browser disconnected"), cx);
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
                .child(t("To install, open chrome://extensions (edge://extensions in Edge), turn on Developer mode, click Load unpacked, and select this folder:"))
                .child(
                    div()
                        .font_family(MONO)
                        .text_size(px(11.))
                        .text_color(rgb(TEXT))
                        .child(folder_text),
                )
                .child(t("Then click the Keycove icon in the toolbar, choose Connect, and confirm the code shown here.")),
        );
        section(
            "Globe",
            t("Browser extension"),
            t("Fill logins and get prompts to save them in Chrome, Edge, and Brave. Only browsers you approve can connect."),
            body.into_any_element(),
        )
    }

    fn render_site_icons(&self, cx: &mut Context<Self>) -> AnyElement {
        let on = self.settings.fetch_icons;
        let status = self.icon_status();
        section(
            "Globe",
            t("Site icons"),
            t("Keycove gets site icons from your browser without making extra requests. Icons are encrypted in your vault."),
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
                                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(t("Download missing icons from sites")))
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(rgb(MUTE))
                                        .child(t("Keycove requests icons directly from each site. The sites can see these requests.")),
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
                .child(t("Sites where you chose “Never ask on this site” when prompted to save a login appear here."))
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
                            .child(t("Ask again"))
                            .on_click(cx.listener(move |this, _, _, cx| this.set_never_save(&domain, false, cx))),
                    )
            }))
        };
        section(
            "EyeOff",
            t("Sites excluded from save prompts"),
            t("Keycove won’t ask to save new logins on these sites. It will still ask to update saved passwords when they change."),
            body.into_any_element(),
        )
    }

    fn render_import(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.settings_page;
        let mut body = div().flex().flex_col().gap(px(10.));
        match &page.import {
            None if page.kaspersky.is_some() => body = body.child(self.render_kaspersky(cx)),
            None => {
                body = body
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.))
                            .child(theme::chip("Kaspersky (.txt)", "File", false))
                            .child(theme::chip("Kaspersky (.edb)", "Lock", false))
                            .child(theme::chip("Chrome · Edge · Firefox (.csv)", "Globe", false))
                            .child(theme::chip("Bitwarden · 1Password · Proton (.csv)", "Key", false))
                            .child(theme::chip(t("otpauth list"), "Clock", false)),
                    )
                    .child(
                        div().flex().child(
                            primary_button("pick-import", t("Choose file…"))
                                .on_click(cx.listener(|this, _, window, cx| this.pick_import(window, cx))),
                        ),
                    );
            }
            Some(preview) => body = body.child(self.render_preview(preview, cx)),
        }
        if let Some(error) = &page.import_error {
            body = body.child(div().flex_shrink_0().text_size(px(12.)).text_color(rgb(DANGER)).child(error.clone()));
        }
        if let Some((path, count, plaintext)) = &page.imported_from {
            let plaintext = *plaintext;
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
                            .child(tr!("Added {count} {count|item|items} to your vault. ", count))
                            .when(plaintext, |text| {
                                text.child(
                                    div()
                                        .text_color(rgb(DIM))
                                        .child(tr!("“{name}” is unencrypted. Delete it if you no longer need it.", name)),
                                )
                            }),
                    )
                    .when(plaintext, |well| {
                        well.child(
                            theme::secondary_button("shred")
                                .child(icon("Trash", theme::DANGER, 13.))
                                .child(t("Securely delete file"))
                                .on_click(cx.listener(|this, _, _, cx| this.shred_export(cx))),
                        )
                    }),
            );
        }
        section(
            "Download",
            t("Import"),
            t("Choose a file exported from another password manager or browser. Keycove reads it only on this computer."),
            body.into_any_element(),
        )
    }

    /// The main password prompt for a Kaspersky vault backup.
    fn render_kaspersky(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.settings_page;
        let name = page
            .kaspersky
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let busy = page.kaspersky_busy;
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .max_w(px(460.))
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(icon("Lock", DIM, 14.))
                    .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(name))
                    .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(t("Kaspersky vault backup"))),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(DIM))
                    .child(t("This backup is encrypted. Enter the main password you use in Kaspersky Password Manager. Keycove uses it only to open this file and doesn’t keep it.")),
            )
            .child(div().w_full().flex().child(page.kaspersky_password.clone()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        primary_button("open-kaspersky", if busy { t("Opening…") } else { t("Open backup") })
                            .when(busy, |button| button.opacity(0.45))
                            .on_click(cx.listener(|this, _, _, cx| this.open_kaspersky(cx))),
                    )
                    .child(
                        theme::secondary_button("cancel-kaspersky")
                            .child(t("Cancel"))
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_kaspersky(cx))),
                    ),
            )
            .into_any_element()
    }

    fn render_preview(&self, preview: &Preview, cx: &mut Context<Self>) -> AnyElement {
        let items = &preview.imported.items;
        let count = |kind: ItemKind| items.iter().filter(|(overview, _)| overview.kind == kind).count();
        let logins = count(ItemKind::Login);
        let notes = count(ItemKind::Note);
        let with_totp = items.iter().filter(|(overview, _)| overview.has_totp).count();
        let duplicates = preview.duplicates.iter().filter(|duplicate| **duplicate).count();
        let format = match preview.imported.format {
            Format::KasperskyText => t("Kaspersky text export"),
            Format::Csv => "CSV",
            Format::OtpAuthList => t("otpauth list"),
            Format::KasperskyVault => t("Kaspersky vault backup"),
        };
        // Kinds only some sources have, shown when the file has them.
        let more: Vec<(usize, SharedString)> = [
            (ItemKind::Card, tr!("{count|card|cards}", count = count(ItemKind::Card))),
            (ItemKind::Identity, tr!("{count|identity|identities}", count = count(ItemKind::Identity))),
            (ItemKind::Authenticator, tr!("{count|authenticator|authenticators}", count = count(ItemKind::Authenticator))),
            (ItemKind::Passkey, tr!("{count|passkey|passkeys}", count = count(ItemKind::Passkey))),
            (ItemKind::Document, tr!("{count|file|files}", count = count(ItemKind::Document))),
        ]
        .into_iter()
        .map(|(kind, label)| (count(kind), label.into()))
        .filter(|(value, _)| *value > 0)
        .collect();
        let files = preview.imported.files;
        let name = preview
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let stat = |value: usize, label: SharedString| {
            div()
                .flex_1()
                .p(px(10.))
                .rounded(px(8.))
                .bg(theme::field())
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
                    .when(*duplicate, |row| row.child(theme::chip(t("already exists"), "Copy", false)))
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
                    .child(stat(logins, tr!("{count|login|logins}", count = logins).into()))
                    .child(stat(notes, tr!("{count|note|notes}", count = notes).into()))
                    .child(stat(with_totp, "2FA".into()))
                    .child(stat(duplicates, t("already in vault").into()))
                    .child(stat(preview.imported.skipped, t("unreadable").into())),
            )
            .when(!more.is_empty(), |column| {
                column.child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .children(more.into_iter().map(|(value, label)| stat(value, label))),
                )
            })
            .when(files > 0, |column| {
                column.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgb(MUTE))
                        .child(tr!("{files} {files|file|files} couldn’t be read and won’t be imported. Save them from Kaspersky if you need them.", files)),
                )
            })
            .child(well().px(px(12.)).py(px(6.)).flex().flex_col().children(sample).when(items.len() > 8, |list| {
                list.child(
                    div()
                        .pt(px(4.))
                        .text_size(px(11.))
                        .text_color(rgb(MUTE))
                        .child(tr!("… and {count} more {count|item|items}", count = items.len() - 8)),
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
                        .child(icon(if skip { "Check" } else { "Square" }, if skip { accent_text() } else { DIM }, 14.))
                        .child(t("Skip items already in your vault"))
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
                        primary_button("run-import", tr!("Import {chosen} {chosen|item|items}", chosen))
                            .when(chosen == 0, |button| button.opacity(0.45))
                            .on_click(cx.listener(|this, _, _, cx| this.run_import(cx))),
                    )
                    .child(
                        theme::secondary_button("cancel-import")
                            .child(t("Cancel"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.settings_page.import = None;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }

    /// The vault file is an older copy than this device last saw (see `rollback.rs`).
    fn render_older_vault(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (was, now) = self.older_vault?;
        Some(section(
            "Alert",
            t("This vault is older than before"),
            t("The vault file on this device has fewer changes than the last time you opened it here. That happens when a backup is put back, or when a sync folder goes back in time. It also happens if someone swapped the file for an old copy, which can bring back a password you deleted or an old master password."),
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .max_w(px(480.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(DIM))
                        .child(tr!("Changes now: {now}. Changes last seen on this device: {was}.", now, was)),
                )
                .child(div().text_size(px(12.)).child(t("If you didn’t put an older copy back, change your master password and check your accounts for changes you didn’t make.")))
                .child(
                    div().flex().child(
                        theme::secondary_button("older-vault-ok").child(t("I know, dismiss")).on_click(cx.listener(|this, _, _, cx| {
                            this.older_vault = None;
                            cx.notify();
                        })),
                    ),
                )
                .into_any_element(),
        ))
    }

    fn render_password(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.settings_page;
        section(
            "Key",
            t("Master password"),
            t("Changing your password rewraps the vault key with your new password. Your items aren’t re-encrypted and your Secret Key stays the same."),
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
                        primary_button("change-password", t("Change password"))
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
        // Never squeezed by the page around it: its padding would be lost under the content.
        .flex_shrink_0()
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

impl VaultView {
    pub(super) fn render_about(&self, cx: &mut Context<Self>) -> AnyElement {
        let needs_key = self.vault.as_ref().map(|v| v.needs_secret_key()).unwrap_or(true);
        let build = if cfg!(debug_assertions) { t("Debug build") } else { t("Release build") };
        let version = format!("Keycove {}", env!("CARGO_PKG_VERSION"));
        let built = format!("{build} · {} · {}", env!("KEYCOVE_COMMIT"), env!("KEYCOVE_BUILT"));
        let system = crate::platform::system_name();
        // What a bug report needs, in one paste.
        let details = format!("{version}
{built}
{system}");

        let header = panel()
            .rounded(px(10.))
            .p(px(16.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(16.))
            .child(theme::logo_tile(56.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(version))
                    .child(div().text_size(px(12.)).text_color(rgb(MUTE)).child(built))
                    .child(div().text_size(px(12.)).text_color(rgb(MUTE)).child(system)),
            )
            .child(
                theme::secondary_button("about-copy-details")
                    .child(icon("Copy", MUTE, 14.))
                    .child(t("Copy details"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(details.clone()));
                        this.notify_toast(t("Details copied"), cx);
                    })),
            );

        // What protects the vault, said plainly: one card for each thing, the technical name small underneath.
        let mut cards = vec![
            protection(
                "Key",
                t("Password and Secret Key"),
                t("Opening the vault takes your password and the Secret Key kept on your devices. Guessing the password alone gets nobody in."),
                "Argon2id · 128 MiB · 3 passes",
            ),
            protection(
                "Lock",
                t("Every item sealed on its own"),
                t("Each item has its own key, so opening one never opens another."),
                "XChaCha20-Poly1305",
            ),
            protection(
                "Atom",
                t("Safe against quantum computers"),
                t("Your vault file, and its copies on Google Drive or iCloud, are sealed with 256-bit keys. Quantum computers can’t meaningfully weaken those. The connection to Google Drive also uses a post-quantum key exchange."),
                "256-bit keys · X25519MLKEM768",
            ),
            protection(
                "Shield",
                t("Secrets stay in memory only briefly"),
                t("A password is decrypted only when you copy, show or fill it. It sits in locked memory and is wiped right after."),
                "",
            ),
        ];
        // The rest depends on the system: only Windows can hide the window from capture.
        if cfg!(windows) {
            cards.push(protection(
                "EyeOff",
                t("Hidden from screen capture"),
                t("Screenshots, recordings and screen sharing show a black window instead of your vault."),
                "WDA_EXCLUDEFROMCAPTURE",
            ));
            cards.push(protection(
                "ShieldCheck",
                t("No crash reports, no snooping"),
                t("Windows never writes Keycove’s memory into a crash report, and other programs on this PC can’t read it."),
                "",
            ));
            // The TPM when this PC has one, else the Windows account (see `tpm.rs`). Only a
            // two-secret vault stores a Secret Key here.
            if needs_key { cards.push(if crate::tpm::available() {
                protection(
                    "Database",
                    t("Secret Key locked in this PC’s chip"),
                    t("Your Secret Key is saved in a file that only this PC’s security chip (TPM) can open. Copying the file to another computer gets nobody anywhere."),
                    "TPM 2.0 · RSA-2048 OAEP",
                )
            } else {
                protection(
                    "Database",
                    t("Secret Key sealed to this PC"),
                    t("Your Secret Key is saved in a file that only this Windows account can open. This PC has no usable security chip (TPM)."),
                    "DPAPI",
                )
            }); }
        } else if cfg!(target_os = "macos") {
            if needs_key { cards.push(protection(
                "Database",
                t("Secret Key sealed by your Keychain"),
                t("Your Secret Key is saved in a file sealed with a key from this Mac’s login Keychain."),
                "Keychain",
            )); }
        } else {
            if needs_key { cards.push(protection(
                "Database",
                t("Secret Key sealed by your keyring"),
                t("Your Secret Key is saved in a file sealed with a key from your desktop’s keyring (GNOME Keyring or KWallet)."),
                "Secret Service",
            )); }
        }
        // A password-only vault has no Secret Key; say what protects it instead.
        if !needs_key {
            cards.push(protection(
                "Key",
                t("Protected by your master password"),
                t("This vault has no Secret Key. Your master password alone opens it, stretched with a memory-hard function so guessing is slow and costly."),
                "Argon2id",
            ));
        }
        // As many cards to a row as fit; the last row's cards grow to fill it.
        let rows = div().flex().flex_wrap().gap(px(10.)).children(cards);
        let encryption = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .px(px(2.))
                    .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).child(t("Encryption")))
                    .child(div().mt(px(2.)).text_size(px(12.)).text_color(rgb(MUTE)).child(t("How your vault is protected on this computer."))),
            )
            .child(rows);
        div().flex().flex_col().gap(px(14.)).child(header).child(encryption).into_any_element()
    }
}

/// One thing that protects the vault: what it does in plain words, and its technical name in small print.
fn protection(glyph: &str, title: &'static str, text: &'static str, technical: &'static str) -> AnyElement {
    well()
        .flex_basis(px(300.))
        .flex_grow()
        .min_w(px(260.))
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(icon(glyph, accent_text(), 18.))
        .child(div().mt(px(2.)).text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).child(title))
        .child(div().text_size(px(12.)).line_height(px(17.)).text_color(rgb(MUTE)).child(text))
        .when(!technical.is_empty(), |card| {
            card.child(div().mt(px(2.)).text_size(px(11.)).font_family(MONO).text_color(rgb(DIM)).child(technical))
        })
        .into_any_element()
}

