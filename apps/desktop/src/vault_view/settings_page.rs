// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Settings: security timers, importing from other managers, changing the master password.

use keycove_i18n::{t, tr};
use super::VaultView;
use crate::secure_input::{SecureInput, SecureInputEvent};
use crate::store;
use crate::theme::{self, accent_text, DANGER, DIM, MONO, MUTE, SUCCESS, TEXT, icon, panel, primary_button, toggle, well};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, FontWeight, PathPromptOptions, SharedString, Subscription, Window, div};
use crate::theme::rgb;
use crate::theme::px;
use gpui_component::scroll::Scrollbar;
use keycove_core::ItemKind;
use keycove_core::look;
use keycove_core::settings as core_settings;
use keycove_core::import::{self, Imported, Locked, OpenError};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    General,
    Profiles,
    Security,
    Credentials,
    Protected,
    Sync,
    Import,
    Backup,
    Browser,
    Appearance,
    About,
    Danger,
}

impl Section {
    const ALL: [Section; 12] = [
        Self::General,
        Self::Profiles,
        Self::Security,
        Self::Credentials,
        Self::Protected,
        Self::Sync,
        Self::Import,
        Self::Backup,
        Self::Browser,
        Self::Appearance,
        Self::About,
        Self::Danger,
    ];

    fn glyph(self) -> &'static str {
        match self {
            Self::General => "Gear",
            Self::Profiles => "Users",
            Self::Security => "Shield",
            Self::Credentials => "Key",
            Self::Protected => "Lock",
            Self::Sync => "Cloud",
            Self::Import => "Download",
            Self::Backup => "Upload",
            Self::Browser => "Globe",
            Self::Appearance => "Palette",
            Self::About => "Atom",
            Self::Danger => "Alert",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::General => t("General"),
            Self::Profiles => t("Profiles"),
            Self::Security => t("Security"),
            Self::Credentials => t("Master password"),
            Self::Protected => t("Protected and technical"),
            Self::Sync => t("Sync"),
            Self::Import => t("Import"),
            Self::Backup => t("Export"),
            Self::Browser => t("Browser"),
            Self::Appearance => t("Appearance"),
            Self::About => t("About"),
            Self::Danger => t("Danger zone"),
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Profiles => "profiles",
            Self::Security => "security",
            Self::Credentials => "credentials",
            Self::Protected => "protected",
            Self::Sync => "sync",
            Self::Import => "import",
            Self::Backup => "backup",
            Self::Browser => "browser",
            Self::Appearance => "appearance",
            Self::About => "about",
            Self::Danger => "danger",
        }
    }

    #[cfg(debug_assertions)]
    pub(super) fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|section| section.id() == id)
    }
}

pub(super) struct State {
    pub(super) section: Section,
    /// About > Credits shows every package, not just the credits.
    pub(super) credits_open: bool,
    /// About > donations: the address whose QR code shows.
    pub(super) donate_qr: Option<usize>,
    /// About > Report a problem shows the report.
    pub(super) report_open: bool,
    pub(super) credits_scroll: gpui::UniformListScrollHandle,
    import: Option<Preview>,
    import_error: Option<SharedString>,
    /// Last import: file, item count, and whether it was plaintext (offered for shredding).
    imported_from: Option<(PathBuf, usize, bool)>,
    /// Encrypted export (Kaspersky, protected Bitwarden, KeePass) waiting for its password.
    locked: Option<(PathBuf, Locked)>,
    /// Taken out (and wiped) as soon as it is used.
    locked_password: Entity<SecureInput>,
    locked_busy: bool,
    reading: Option<PathBuf>,
    /// Select with an open list (see `select.rs`), and the one an outside press just closed.
    pub(super) select_open: Option<&'static str>,
    pub(super) select_closed: Option<(&'static str, std::time::Instant)>,
    /// Open select's scroll, and whether it was just opened (then scrolls to the current choice).
    pub(super) select_scroll: gpui::ScrollHandle,
    pub(super) select_reveal: std::cell::Cell<bool>,
    current: Entity<SecureInput>,
    new: Entity<SecureInput>,
    confirm: Entity<SecureInput>,
    password_message: Option<(SharedString, bool)>,
    /// Chosen KDF cost (index into the levels; `None` until picked), applied after the password.
    pub(super) strength_level: Option<usize>,
    pub(super) strength_password: Entity<SecureInput>,
    pub(super) strength_message: Option<(SharedString, bool)>,
    /// Key renewal form shown, its fields and its last problem.
    pub(super) rotate_open: bool,
    pub(super) rotate_password: Entity<SecureInput>,
    pub(super) rotate_section: Entity<SecureInput>,
    pub(super) rotate_message: Option<SharedString>,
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
    pub(super) shortcut_focus: gpui::FocusHandle,
    pub(super) recording: bool,
    pub(super) shortcut_error: Option<SharedString>,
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
        let locked_password = cx.new(|cx| SecureInput::new(t("Password"), cx));
        subscriptions.push(cx.subscribe_in(&locked_password, window, |this, _, event, _, cx| match event {
            SecureInputEvent::Submit => this.open_locked(cx),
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
        let mut rotate_field = |placeholder: &'static str, cx: &mut Context<VaultView>| {
            let field = cx.new(|cx| SecureInput::new(placeholder, cx));
            subscriptions.push(cx.subscribe_in(&field, window, |this, _, event, _, cx| match event {
                SecureInputEvent::Submit => this.rotate_keys(cx),
                SecureInputEvent::Changed => {
                    if this.settings_page.rotate_message.take().is_some() {
                        cx.notify();
                    }
                }
            }));
            field
        };
        let rotate_password = rotate_field(t("Master password"), cx);
        let rotate_section = rotate_field(t("Section password"), cx);
        VaultView::watch_system_keys(cx);
        let shortcut_focus = cx.focus_handle();
        // Clicking elsewhere while recording restores the old shortcut.
        subscriptions.push(cx.on_blur(&shortcut_focus, window, |this: &mut VaultView, _, cx| this.stop_recording(cx)));
        (
            Self {
                section: Section::Security,
                credits_open: false,
                donate_qr: None,
                report_open: false,
                credits_scroll: gpui::UniformListScrollHandle::new(),
                import: None,
                import_error: None,
                imported_from: None,
                locked: None,
                locked_password,
                locked_busy: false,
                reading: None,
                select_open: None,
                select_closed: None,
                select_scroll: gpui::ScrollHandle::new(),
                select_reveal: Default::default(),
                current,
                new,
                confirm,
                password_message: None,
                strength_level: None,
                strength_password,
                strength_message: None,
                rotate_open: false,
                rotate_password,
                rotate_section,
                rotate_message: None,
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

    pub(super) fn clear(&mut self, cx: &mut Context<VaultView>) {
        self.import = None;
        self.import_error = None;
        self.locked = None;
        self.reading = None;
        self.kit_message = None;
        self.strength_message = None;
        self.rotate_open = false;
        self.rotate_message = None;
        for field in [
            &self.current,
            &self.new,
            &self.confirm,
            &self.locked_password,
            &self.kit_password,
            &self.strength_password,
            &self.rotate_password,
            &self.rotate_section,
        ] {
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
        crate::platform::set_clipboard_seconds(seconds);
        let saved = store::save_settings(&self.settings).and_then(|()| self.save_places());
        if let Err(error) = saved {
            self.notify_toast(tr!("Couldn’t save settings: {error}", error), cx);
        }
        cx.notify();
    }

    /// Folded tags and the start list, which only the open vault can read back.
    pub(super) fn save_places(&self) -> Result<(), String> {
        match &self.cloud.key {
            Some(key) => store::save_places(&self.settings, key),
            None => Ok(()),
        }
    }

    /// The never-save list is the vault's (`UnlockedVault::set_never_save`), so it syncs.
    pub(super) fn set_never_save(&mut self, domain: &str, on: bool, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        if let Err(error) = vault.set_never_save(domain, on) {
            self.notify_toast(tr!("Couldn’t save: {error}", error), cx);
        }
        cx.notify();
    }

    /// One-time move of the legacy device-local never-save list into the vault (vault entries
    /// win). The device copy is then emptied; on failure it stays for the next unlock.
    pub(super) fn move_never_save_into_vault(&mut self, cx: &mut Context<Self>) {
        if self.settings.never_save.is_empty() {
            return;
        }
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        if vault.import_never_save(&self.settings.never_save).is_ok() {
            self.set_setting(cx, |settings| settings.never_save.clear());
        }
    }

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
        // The system dialog closes on Enter, which can land on this still-focused toggle: ignore a
        // toggle right after the dialog answered.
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
        page.locked = None;
        page.locked_password.update(cx, |field, _| field.clear());
        page.reading = Some(path.clone());
        cx.notify();
        // Format is detected from content; encrypted files ask for a password first. Read off the
        // UI thread: exports can be large.
        cx.spawn(async move |this, cx| {
            let file = path.clone();
            let result = cx.background_executor().spawn(async move { import::read_path(&file, None) }).await;
            let _ = this.update(cx, |this, cx| {
                let page = &mut this.settings_page;
                // Another file picked meanwhile: drop the result.
                if page.reading.as_ref() != Some(&path) {
                    return;
                }
                page.reading = None;
                match result {
                    Ok(imported) => this.show_import(path, imported),
                    Err(OpenError::NeedsPassword(locked)) => {
                        page.locked_password.update(cx, |field, _| field.set_placeholder(locked.placeholder()));
                        page.locked = Some((path, locked));
                    }
                    Err(error) => page.import_error = Some(error.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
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

    /// The password leaves the field here and is wiped after the background read. Errors never
    /// include a value.
    fn open_locked(&mut self, cx: &mut Context<Self>) {
        let page = &mut self.settings_page;
        if page.locked_busy {
            return;
        }
        let Some((path, locked)) = page.locked.clone() else {
            return;
        };
        if page.locked_password.read(cx).is_empty() {
            page.import_error = Some(locked.prompt().into());
            cx.notify();
            return;
        }
        let password = page.locked_password.update(cx, |field, _| field.take());
        page.locked_busy = true;
        page.import_error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let file = path.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let result = import::read_path(&file, Some(password.expose()));
                    drop(password);
                    result
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let page = &mut this.settings_page;
                page.locked_busy = false;
                cx.notify();
                // Cancelled or another file picked meanwhile: drop the result.
                if page.locked.as_ref().map(|(waiting, _)| waiting) != Some(&path) {
                    return;
                }
                match result {
                    Ok(imported) => {
                        page.locked = None;
                        this.show_import(path, imported);
                    }
                    Err(error) => page.import_error = Some(error.to_string().into()),
                }
            });
        })
        .detach();
    }

    fn cancel_locked(&mut self, cx: &mut Context<Self>) {
        let page = &mut self.settings_page;
        page.locked = None;
        page.import_error = None;
        page.locked_password.update(cx, |field, _| field.clear());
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
        let plaintext = imported.format.plaintext();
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
                // Attachments are added once their items exist.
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
        // Zero-filled, then removed (`files::shred`, as on the phones).
        match keycove_core::files::shred(&path) {
            Ok(()) => self.notify_toast(t("Export file deleted"), cx),
            Err(error) => self.notify_toast(tr!("Couldn’t delete: {error}", error), cx),
        }
    }

    pub(super) fn change_password(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let page = &self.settings_page;
        let (current, new, confirm) = (page.current.read(cx), page.new.read(cx), page.confirm.read(cx));
        // Shared rule (`keycove_core::strength`); a password-only vault's must not be weak either.
        let password_only = self.vault.as_ref().is_some_and(|vault| !vault.needs_secret_key());
        let message = if current.is_empty() {
            Some(t("Enter your current password.").to_owned())
        } else {
            keycove_core::strength::check_new_master(new.secret().expose(), confirm.secret().expose(), password_only)
                .err()
                .map(|problem| problem.message())
        };
        if let Some(message) = message {
            self.settings_page.password_message = Some((message.into(), false));
            cx.notify();
            return;
        }
        let current = self.settings_page.current.update(cx, |field, _| field.take_typed());
        let secret_key = match self.check_master(&current) {
            Ok(secret_key) => secret_key,
            Err(refused) => {
                let message = if refused.wrong() { t("Incorrect current password.").into() } else { refused.message() };
                self.settings_page.password_message = Some((message, false));
                cx.notify();
                return;
            }
        };
        let new = self.settings_page.new.update(cx, |field, _| field.take());
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        self.settings_page.password_message = Some(match vault.change_master_password(&new, secret_key.as_ref()) {
            Ok(()) => {
                self.settings_page.confirm.update(cx, |field, _| field.clear());
                let text = if password_only { t("Master password changed.") } else { t("Master password changed. Your Secret Key is unchanged.") };
                (text.into(), true)
            }
            Err(keycove_core::Error::NewPassword(problem)) => (problem.message().into(), false),
            Err(error) => (tr!("Couldn’t change password: {error}", error).into(), false),
        });
        cx.notify();
    }

    pub(super) fn render_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = self.settings_page.section;
        let sections: Vec<AnyElement> = match current {
            Section::Security => [
                self.render_older_vault(cx),
                Some(self.render_security(cx)),
                self.render_hello(cx),
                self.render_capture(cx),
            ]
            .into_iter()
            .flatten()
            .collect(),
            Section::Credentials => [
                Some(self.render_password(cx)),
                self.render_strength(cx),
                self.vault.as_ref().map(|v| v.needs_secret_key()).unwrap_or(true).then(|| self.render_secret_key(cx)),
                self.render_rotate_keys(cx),
            ]
            .into_iter()
            .flatten()
            .collect(),
            Section::Protected => [Some(self.render_section_settings(cx)), self.render_ssh_agent(cx)]
                .into_iter()
                .flatten()
                .collect(),
            Section::Sync => vec![self.render_sync(cx)],
            Section::Profiles => vec![self.render_profiles(cx)],
            Section::Import => vec![self.render_import(cx)],
            Section::Backup => vec![self.render_backup(cx)],
            Section::Browser => vec![self.render_browsers(cx), self.render_never_save(cx), self.render_site_icons(cx)],
            Section::General => [
                Some(self.render_language(cx)),
                Some(self.render_start_screen(cx)),
                self.render_quick_settings(cx),
                Some(self.render_menu(cx)),
                self.render_background(cx),
                self.render_renewal_notifications(cx),
            ]
            .into_iter()
            .flatten()
            .collect(),
            Section::Appearance => vec![
                self.render_theme(cx),
                self.render_accent(cx),
                self.render_app_icon(cx),
                self.render_wallpaper(cx),
                self.render_look_sync(cx),
                self.render_group_sites(cx),
                self.render_motion(cx),
            ],
            Section::About => vec![self.render_about(cx), self.render_credits(cx)],
            Section::Danger => self.render_danger_zone(cx),
        };
        let entry = |section: Section| {
            let on = section == current;
            let tint = (section == Section::Danger).then_some(DANGER);
            theme::nav_row_tinted(SharedString::from(format!("settings-{}", section.id())), section.glyph(), tint, section.label(), on)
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
                // Own scrollbar on the right edge (an absolute bar with no edges would land below).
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
                .flex_wrap()
                .items_center()
                .gap_x(px(12.))
                .gap_y(px(8.))
                .py(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(220.))
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(label))
                        .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(hint)),
                )
                .child(div().flex().flex_wrap().gap(px(5.)).children(options))
        };
        let choices = |list: &[u32], text: fn(u32) -> SharedString| -> Vec<(u32, SharedString)> {
            list.iter().map(|&value| (value, text(value))).collect()
        };
        let lock = vec![self.select_field(
            "lock",
            choices(&core_settings::AUTO_LOCK_CHOICES, minutes_text),
            settings.auto_lock_minutes,
            |this, value, _, cx| this.set_setting(cx, |s| s.auto_lock_minutes = value),
            cx,
        )];
        let clipboard = vec![self.select_field(
            "clip",
            choices(&core_settings::CLIPBOARD_CHOICES, seconds_text),
            settings.clipboard_seconds,
            |this, value, _, cx| this.set_setting(cx, |s| s.clipboard_seconds = value),
            cx,
        )];
        let reveal = vec![self.select_field(
            "reveal",
            choices(&core_settings::REVEAL_CHOICES, seconds_text),
            settings.reveal_seconds,
            |this, value, _, cx| this.set_setting(cx, |s| s.reveal_seconds = value),
            cx,
        )];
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
                        #[cfg(all(unix, not(target_os = "macos")))]
                        if !crate::platform::lock_is_noticed() {
                            t("This desktop doesn’t say when its screen is locked, so the vault locks only on sleep and after the time above.")
                        } else {
                            t("Lock the vault when you lock the screen or the computer goes to sleep.")
                        }
                        #[cfg(not(all(unix, not(target_os = "macos"))))]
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

    /// Tray (menu bar on macOS) and start at sign-in. On Linux only when a panel shows tray
    /// icons, else a closed window couldn't be brought back.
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
                .when(page.autostart, |column| {
                    column.child(
                        row(
                            "unlock-at-startup",
                            self.settings.unlock_at_startup,
                            t("Ask for the master password at startup"),
                            t("A small window by the clock asks for it. The Keycove window stays closed."),
                        )
                        .pl(px(44.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_setting(cx, |settings| settings.unlock_at_startup = !settings.unlock_at_startup)
                        })),
                    )
                })
                .children(page.autostart_error.as_ref().map(|error| {
                    div().pt(px(4.)).text_size(px(12.)).text_color(rgb(DANGER)).child(error.clone())
                }))
                .into_any_element(),
        ))
    }

    /// Not on macOS yet.
    fn render_renewal_notifications(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !crate::notify::SUPPORTED {
            return None;
        }
        let on = self.settings.renewal_notifications;
        let hours = core_settings::RENEWAL_HOUR_CHOICES.iter().map(|&hour| (hour, SharedString::from(format!("{hour:02}:00")))).collect();
        let time = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(12.))
            .gap_y(px(8.))
            .py(px(6.))
            .child(div().flex_1().min_w(px(220.)).text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(t("Notification time")))
            .child(self.select_field(
                "renewal-hour",
                hours,
                self.settings.renewal_hour,
                |this, hour, _, cx| this.set_setting(cx, |settings| settings.renewal_hour = hour),
                cx,
            ));
        Some(section(
            "Clock",
            t("Notifications"),
            t("A notification when renewal reminders fall due or come within a week. It says only how many items, never which."),
            div()
                .flex()
                .flex_col()
                .child(
                    theme::tabbable(div().id("renewal-notifications"))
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
                                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(t("Renewal notifications")))
                                .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(if cfg!(windows) {
                                    t("Windows shows them at the chosen time, even when Keycove is closed.")
                                } else {
                                    t("Shown at the chosen time while Keycove is running.")
                                })),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_setting(cx, |settings| settings.renewal_notifications = !settings.renewal_notifications)
                        })),
                )
                .when(on, |body| body.child(time))
                .into_any_element(),
        ))
    }

    fn hide_technical(&mut self, hide: bool, cx: &mut Context<Self>) {
        self.set_setting(cx, |settings| {
            settings.hidden_nav = look::set_technical_hidden(Some(&settings.hidden_nav), hide);
            // Hidden kinds ride on the look, so the choice syncs.
            settings.look_changed_at = keycove_core::now_ms();
        });
    }

    /// Empty categories (this device only) and technical kinds (synced with the look).
    fn render_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let technical_shown = !look::technical_hidden(Some(&self.settings.hidden_nav));
        let hide_empty = self.settings.hide_empty_kinds;
        let switch = |id: &'static str, on: bool, title: &'static str, text: &'static str| {
            theme::tabbable(div().id(id))
                .flex()
                .items_center()
                .gap(px(12.))
                .py(px(4.))
                .cursor_pointer()
                .child(toggle(on))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(title))
                        .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(text)),
                )
        };
        section(
            "Grid",
            t("Menu"),
            t("Choose which categories the sidebar shows."),
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    switch("menu-hide-empty", hide_empty, t("Hide empty categories"), t("Categories with no items stay out of the list until you add one."))
                        .on_click(cx.listener(move |this, _, _, cx| this.set_setting(cx, |settings| settings.hide_empty_kinds = !hide_empty))),
                )
                .child(
                    switch(
                        "menu-technical",
                        technical_shown,
                        t("Technical items"),
                        t("Servers, SSH keys, SSL certificates, crypto wallets, API keys, licenses, and Wi-Fi networks. Most people won’t need these."),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.hide_technical(technical_shown, cx))),
                )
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
                .child(self.select_field(
                    "motion",
                    Motion::ALL.iter().map(|&choice| (choice, choice.label().into())).collect(),
                    current,
                    |this, choice, _, cx| this.set_setting(cx, |settings| settings.motion = choice),
                    cx,
                ))
                .child(div().text_size(px(11.5)).text_color(rgb(MUTE)).child(hint))
                .into_any_element(),
        )
    }

    /// Windows Hello, Touch ID, or polkit on Linux (password, or fingerprint where supported).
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
            } else if crate::hello::mac_password() {
                t("This Mac has no Touch ID: unlock with your Mac’s login password instead of the master password.")
            } else if cfg!(all(unix, not(target_os = "macos"))) {
                t("Unlock with your computer’s password or fingerprint instead of the master password.")
            } else {
                t("Unlock with your fingerprint without entering your master password every time.")
            },
            body.into_any_element(),
        ))
    }

    pub(super) fn render_browsers(&self, cx: &mut Context<Self>) -> AnyElement {
        let browsers = crate::bridge::paired();
        let fill_on_load = self.settings.fill_on_load;
        let mut body = div().flex().flex_col().gap(px(10.)).child(
            theme::tabbable(div().id("fill-on-load"))
                .flex()
                .items_center()
                .gap(px(12.))
                .py(px(6.))
                .rounded(px(6.))
                .cursor_pointer()
                .child(toggle(fill_on_load))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(t("Fill logins when a page opens")))
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(MUTE))
                                .child(t("Fills the first login for the site without a click. A harmful script on that site could then read it.")),
                        ),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.set_setting(cx, |settings| settings.fill_on_load = !settings.fill_on_load);
                })),
        );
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
                    .child(match crate::program_icon::of(&browser.program) {
                        Some(logo) => gpui::img(logo).size(px(20.)).flex_none().into_any_element(),
                        None => div().size(px(20.)).flex().items_center().justify_center().child(icon("Globe", MUTE, 15.)).into_any_element(),
                    })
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
                .items_center()
                .gap(px(12.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(11.5))
                        .text_color(rgb(DIM))
                        .child(t("Add Keycove from the Chrome Web Store (other Chromium browsers install it from there too) or from Firefox Add-ons. Then click the Keycove icon in the toolbar, choose Connect, and approve it here.")),
                )
                .child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .gap(px(8.))
                        .child(
                            theme::secondary_button("get-extension")
                                .child("Chrome")
                                .on_click(cx.listener(|_, _, _, cx| cx.open_url(&crate::bridge::store_url()))),
                        )
                        .child(
                            theme::secondary_button("get-extension-firefox")
                                .child("Firefox")
                                .on_click(cx.listener(|_, _, _, cx| cx.open_url(crate::bridge::FIREFOX_STORE_URL))),
                        ),
                ),
        );
        section(
            "Globe",
            t("Browser extension"),
            t("Fill logins and get prompts to save them in Chrome, Edge, Brave, Opera and other Chromium browsers, and in Firefox. Only browsers you approve can connect."),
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
        let sites = self.vault.as_ref().map(|vault| vault.never_save()).unwrap_or_default();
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
            None if page.locked.is_some() => body = body.child(self.render_locked(cx)),
            None if page.reading.is_some() => {
                body = body.child(div().text_size(px(12.)).text_color(rgb(DIM)).child(t("Opening…")));
            }
            None => {
                body = body
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_x(px(12.))
                            .gap_y(px(6.))
                            .child(
                                primary_button("pick-import", t("Choose file…"))
                                    .on_click(cx.listener(|this, _, window, cx| this.pick_import(window, cx))),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(200.))
                                    .text_size(px(11.5))
                                    .text_color(rgb(MUTE))
                                    .child(t("Keycove recognises the format from the file itself; you don’t need to pick it.")),
                            ),
                    )
                    .child(
                        div()
                            .mt(px(4.))
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(MUTE))
                            .child(t("WHAT YOU CAN IMPORT")),
                    )
                    .child(div().flex().flex_col().gap(px(6.)).children(import_sources()));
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

    fn render_locked(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.settings_page;
        let Some((path, locked)) = page.locked.as_ref() else {
            return div().into_any_element();
        };
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let busy = page.locked_busy;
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
                    .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(locked.format().label())),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(DIM))
                    .child(locked.explanation()),
            )
            .child(div().w_full().flex().child(page.locked_password.clone()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        primary_button("open-locked", if busy { t("Opening…") } else { t("Open file") })
                            .when(busy, |button| button.opacity(0.45))
                            .on_click(cx.listener(|this, _, _, cx| this.open_locked(cx))),
                    )
                    .child(
                        theme::secondary_button("cancel-locked")
                            .child(t("Cancel"))
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_locked(cx))),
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
        let format = preview.imported.format.label();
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
                    .child(theme::monogram(overview.kind, &overview.title, 22.))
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
                        .child(tr!("{files} {files|file|files} couldn’t be read or {files|is|are} too large and won’t be imported. Save them from the other app if you need them.", files)),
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

    /// The vault file is older than this device last saw (see `rollback.rs`).
    fn render_older_vault(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::rollback::Notice;
        let notice = self.older_vault?;
        Some(section(
            "Alert",
            match notice {
                Notice::Older { .. } => t("This vault is older than before"),
                Notice::Changed => t("This vault was changed outside Keycove"),
                Notice::Unknown => t("Keycove can’t tell if this vault is the latest one"),
            },
            if notice == Notice::Unknown {
                t("This device’s note about the vault’s last state is missing or can’t be read. That happens when Keycove’s folder is copied from another computer, or when the system’s key store was reset. It also happens if someone put an older copy of the vault back and removed the note.")
            } else if notice == Notice::Changed {
                t("The vault file on this device holds items or deletions that Keycove didn’t write, or its seal was replaced. Someone may have edited the file or mixed in parts of an old copy, which can bring back a password you deleted.")
            } else {
                t("The vault file on this device has fewer changes than the last time you opened it here. That happens when a backup is put back, or when a sync folder goes back in time. It also happens if someone swapped the file for an old copy, which can bring back a password you deleted or an old master password.")
            },
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .max_w(px(480.))
                .when_some(if let Notice::Older { was, now } = notice { Some((was, now)) } else { None }, |body, (was, now)| {
                    body.child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(DIM))
                            .child(tr!("Changes now: {now}. Changes last seen on this device: {was}.", now, was)),
                    )
                })
                .child(div().text_size(px(12.)).child(t("If you didn’t put an older copy back, change your master password and check your accounts for changes you didn’t make.")))
                .child(
                    div().flex().child(
                        theme::secondary_button("older-vault-ok").child(t("I know, dismiss")).on_click(cx.listener(|this, _, _, cx| {
                            crate::rollback::dismiss();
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

struct Source {
    title: &'static str,
    files: &'static [&'static str],
    brings: &'static str,
    /// Whether the export always has its own password, or may.
    lock: Option<&'static str>,
}

fn import_sources() -> Vec<AnyElement> {
    const SOURCES: &[Source] = &[
        Source {
            title: "Bitwarden",
            files: &[".json", ".csv"],
            brings: "Logins, 2FA codes, passkeys, cards, identities, secure notes and SSH keys. Folders become tags. A password-protected export asks for its password.",
            lock: Some("Encrypted ones too"),
        },
        Source {
            title: "1Password",
            files: &[".1pux", ".csv"],
            brings: "Every item with its fields, 2FA codes, tags and attached files. Fields Keycove has no place for become custom fields.",
            lock: None,
        },
        Source {
            title: "KeePass · KeePassXC",
            files: &[".kdbx"],
            brings: "Logins, 2FA codes, custom fields and attachments. Groups become tags; the Recycle Bin is left out. Opened with the database password (key files aren’t supported).",
            lock: Some("Password protected"),
        },
        Source {
            title: "Kaspersky Password Manager",
            files: &[".edb", ".txt"],
            brings: "The vault backup (.edb) brings everything, 2FA codes, passkeys, cards, addresses and password history included; it asks for the main password. The text export brings logins and notes.",
            lock: Some("Encrypted ones too"),
        },
        Source {
            title: "Chrome · Edge · Firefox",
            files: &[".csv"],
            brings: "Passwords saved in the browser: site, username and password.",
            lock: None,
        },
        Source {
            title: "Proton Pass and other CSV files",
            files: &[".csv"],
            brings: "Logins from any password manager’s CSV export, read by its column names.",
            lock: None,
        },
        Source {
            title: "Authenticator apps (Aegis, 2FAS…)",
            files: &[".txt"],
            brings: "A list of otpauth:// links becomes Authenticator items with their codes.",
            lock: None,
        },
    ];
    SOURCES
        .iter()
        .map(|source| {
            let kinds = source.files.join(" · ");
            div()
                .px(px(12.))
                .py(px(9.))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(theme::LINE))
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_baseline()
                        .gap_x(px(8.))
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(TEXT)).child(t(source.title)))
                        .child(div().font_family(MONO).text_size(px(10.5)).text_color(rgb(MUTE)).child(kinds))
                        .children(source.lock.map(|lock| div().text_size(px(11.)).text_color(rgb(MUTE)).child(t(lock)))),
                )
                .child(div().text_size(px(11.5)).line_height(px(16.)).text_color(rgb(DIM)).child(t(source.brings)))
                .into_any_element()
        })
        .collect()
}

pub(super) fn section(glyph: &str, title: &'static str, subtitle: &'static str, body: AnyElement) -> AnyElement {
    panel()
        .rounded(px(10.))
        .p(px(16.))
        // Never shrinks, or its padding would be lost under the content.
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
                    .child(div().text_size(px(12.)).text_color(rgb(MUTE)).child(system))
                    .child(div().flex().child(super::support::repository_link())),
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
        // Only Windows can hide the window from capture.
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
            // TPM when available, else the Windows account (see `tpm.rs`). Only two-secret vaults
            // store a Secret Key here.
            if needs_key { cards.push(if tpm_available() {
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
        // Password-only vaults have no Secret Key; say what protects them instead.
        if !needs_key {
            cards.push(protection(
                "Key",
                t("Protected by your master password"),
                t("This vault has no Secret Key. Your master password alone opens it, stretched with a memory-hard function so guessing is slow and costly."),
                "Argon2id",
            ));
        }
        // As many cards per row as fit; the last row's cards grow to fill it.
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
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(header)
            .child(self.render_developer())
            .child(self.render_updates(cx))
            .child(self.render_report(cx))
            .child(encryption)
            .child(self.render_support(cx))
            .into_any_element()
    }

    /// Where updates come from, the newest version and the daily check (`crate::update`).
    fn render_updates(&self, cx: &mut Context<Self>) -> AnyElement {
        use crate::update::Status;
        let managed = crate::update::managed_by();
        let status = crate::update::status();
        let auto = self.settings.auto_update;
        let (line, color): (SharedString, u32) = match (managed, &status) {
            (Some("store"), _) => (t("Updates come from the Microsoft Store.").into(), MUTE),
            (Some(_), _) => (t("Development builds don’t update themselves.").into(), MUTE),
            (None, Status::Checking) => (t("Checking for updates…").into(), MUTE),
            (None, Status::Current) => (t("You have the latest version.").into(), SUCCESS),
            (None, Status::Available(release)) => (tr!("Keycove {version} is available.", version = release.version).into(), TEXT),
            (None, Status::Downloading(_, fraction)) => {
                (tr!("Downloading… {percent}%", percent = (fraction * 100.).round() as u32).into(), MUTE)
            }
            (None, Status::Installing(_)) => (t("Starting the update…").into(), MUTE),
            (None, Status::Failed(_, error)) => (tr!("Couldn’t update: {error}", error).into(), DANGER),
            (None, Status::Idle) if auto => (t("Keycove looks for a new version once a day.").into(), MUTE),
            (None, Status::Idle) => (t("Automatic checks are off.").into(), MUTE),
        };
        let release = status.release().cloned().filter(|_| managed.is_none());
        let busy = matches!(status, Status::Checking | Status::Downloading(..) | Status::Installing(_));
        let button = if managed.is_some() || busy {
            None
        } else if let Some(release) = &release {
            let label = if release.file.is_none() {
                t("Download")
            } else if matches!(status, Status::Failed(..)) {
                t("Try again")
            } else {
                t("Update now")
            };
            Some(primary_button("about-update", label).px(px(16.)).on_click(cx.listener(|_, _, _, cx| cx.emit(super::VaultEvent::InstallUpdate))).into_any_element())
        } else {
            Some(
                theme::secondary_button("about-check-update")
                    .child(icon("Refresh", MUTE, 14.))
                    .child(t("Check for updates"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(super::VaultEvent::CheckUpdates)))
                    .into_any_element(),
            )
        };
        let notes = release.as_ref().map(|release| crate::update::short_notes(&release.notes, 6)).unwrap_or_default();
        let page = release.as_ref().map(|release| release.page.clone());
        let top = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).child(t("Updates")))
                    .child(div().mt(px(2.)).text_size(px(12.)).text_color(rgb(color)).child(line)),
            )
            .children(page.map(|page| {
                theme::secondary_button("about-release-notes")
                    .child(t("Release notes"))
                    .on_click(move |_, _, cx| cx.open_url(&page))
            }))
            .children(button);
        panel()
            .rounded(px(10.))
            .p(px(16.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(top)
            .when(!notes.is_empty(), |panel| {
                panel.child(
                    well().px(px(12.)).py(px(10.)).flex().flex_col().gap(px(4.)).children(notes.into_iter().map(|note| {
                        div()
                            .flex()
                            .gap(px(8.))
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .text_color(rgb(DIM))
                            .child(div().flex_shrink_0().text_color(rgb(accent_text())).child("•"))
                            .child(div().flex_1().min_w_0().child(note))
                    })),
                )
            })
            .when(managed.is_none(), |panel| {
                panel.child(
                    theme::tabbable(div().id("auto-update"))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .py(px(2.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .child(toggle(auto))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(t("Check for updates automatically")))
                                .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(t("Once a day. A small window by the clock tells you about a new version."))),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.set_setting(cx, |settings| settings.auto_update = !settings.auto_update))),
                )
            })
            .into_any_element()
    }
}

/// 0 is off.
fn minutes_text(minutes: u32) -> SharedString {
    match minutes {
        0 => t("Off").into(),
        1 => t("1 min").into(),
        5 => t("5 min").into(),
        15 => t("15 min").into(),
        60 => t("1 hr").into(),
        other => seconds_text(other * 60),
    }
}

fn seconds_text(seconds: u32) -> SharedString {
    match seconds {
        10 => t("10 sec").into(),
        15 => t("15 sec").into(),
        30 => t("30 sec").into(),
        60 => t("1 min").into(),
        90 => t("90 sec").into(),
        remaining => tr!("{remaining} sec", remaining).into(),
    }
}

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

/// Only Windows seals the Secret Key with the TPM.
fn tpm_available() -> bool {
    #[cfg(windows)]
    return crate::tpm::available();
    #[cfg(not(windows))]
    false
}
