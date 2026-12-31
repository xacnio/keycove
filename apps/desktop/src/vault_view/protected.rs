// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Protected section: technical items behind their own password. Unlock panel, auto-lock and
//! the security settings card.

use keycove_i18n::{t, tr};
use super::{Category, VaultView, settings_page::section};
use crate::attempts::{self, Asked};
use crate::hello::Slot;
use crate::secure_input::{SecureInput, SecureInputEvent, Typed};
use futures::channel::oneshot;
use crate::theme::{self, accent_text, DANGER, DIM, MUTE, SUCCESS, TEXT, WARN, icon, primary_button, toggle};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Subscription, Window, div};
use crate::theme::rgb;
use crate::theme::px;
use keycove_core::vault::{SectionPassword, SectionState};
use keycove_core::{Error, ItemKind};
use std::time::Instant;

pub(super) struct State {
    password: Entity<SecureInput>,
    /// The section's password again, for changing it, removing the section or turning Hello on.
    current: Entity<SecureInput>,
    new: Entity<SecureInput>,
    confirm: Entity<SecureInput>,
    busy: bool,
    unlock_message: Option<SharedString>,
    settings_message: Option<(SharedString, bool)>,
    hello_enabled: bool,
    /// Hello can open the section now (`crate::hello::is_ready`).
    hello_ready: bool,
    /// Last time the user was in the section, for auto-lock.
    used_at: Instant,
    confirm_remove: bool,
}

impl State {
    pub(super) fn new(window: &mut Window, cx: &mut Context<VaultView>) -> (Self, Vec<Subscription>) {
        let mut subscriptions = Vec::new();
        let password = cx.new(|cx| SecureInput::new(t("Section password"), cx));
        subscriptions.push(cx.subscribe_in(&password, window, |this, _, event, _, cx| match event {
            SecureInputEvent::Submit => this.unlock_section(cx),
            SecureInputEvent::Changed => {
                this.protected.unlock_message = None;
                cx.notify();
            }
        }));
        let mut field = |placeholder: &'static str, cx: &mut Context<VaultView>| {
            let field = cx.new(|cx| SecureInput::new(placeholder, cx));
            subscriptions.push(cx.subscribe_in(&field, window, |this, _, event, _, cx| match event {
                SecureInputEvent::Submit => this.save_section_password(cx),
                SecureInputEvent::Changed => {
                    this.protected.settings_message = None;
                    cx.notify();
                }
            }));
            field
        };
        let current = field(t("Current section password"), cx);
        let new = field(t("Section password (at least 8 characters)"), cx);
        let confirm = field(t("Confirm password"), cx);
        (
            Self {
                password,
                current,
                new,
                confirm,
                busy: false,
                unlock_message: None,
                settings_message: None,
                hello_enabled: crate::hello::is_enabled(Slot::Section),
                hello_ready: crate::hello::is_ready(Slot::Section),
                used_at: Instant::now(),
                confirm_remove: false,
            },
            subscriptions,
        )
    }

    pub(super) fn clear(&mut self, cx: &mut Context<VaultView>) {
        for field in [&self.password, &self.current, &self.new, &self.confirm] {
            field.update(cx, |field, _| field.clear());
        }
    }
}

impl VaultView {
    pub(super) fn section_state(&self) -> SectionState {
        self.vault.as_ref().map_or(SectionState::Off, |vault| vault.section_state())
    }

    pub(super) fn section_locked_here(&self) -> bool {
        // A Wi-Fi network that an older version put in stays there until the section is next opened.
        let holds = |kind: ItemKind| {
            kind.goes_in_section()
                || self.vault.as_ref().is_some_and(|vault| vault.entries().iter().any(|entry| entry.locked && entry.overview.kind == kind))
        };
        matches!(self.category, Category::Kind(kind) if holds(kind)) && self.section_state() == SectionState::Locked
    }

    /// Items in the locked section, excluding the trash.
    pub(super) fn locked_count(&self) -> usize {
        self.vault.as_ref().map_or(0, |vault| {
            vault.entries().iter().filter(|entry| entry.locked && !entry.overview.trashed).count()
        })
    }

    fn in_section(&self, cx: &gpui::App) -> bool {
        if self.editor.as_ref().is_some_and(|editor| editor.read(cx).kind().goes_in_section()) {
            return true;
        }
        let technical = |kind: ItemKind| kind.goes_in_section();
        if matches!(self.category, Category::Generator | Category::Audit | Category::Emails | Category::Settings) {
            return false;
        }
        matches!(self.category, Category::Kind(kind) if technical(kind))
            || self
                .selected
                .and_then(|id| self.vault.as_ref()?.entry(id))
                .is_some_and(|entry| technical(entry.overview.kind))
    }

    /// The person moved, clicked or typed: counts as use of the section while they are in it.
    pub fn section_used(&mut self, cx: &gpui::App) {
        if self.section_state() == SectionState::Open && self.in_section(cx) {
            self.protected.used_at = Instant::now();
        }
    }

    /// Once a second: locks the section after the set idle time.
    pub(super) fn section_tick(&mut self, cx: &mut Context<Self>) {
        if self.section_state() != SectionState::Open {
            return;
        }
        if keycove_core::lock::section_due(self.settings.section_lock_minutes, self.protected.used_at.elapsed()) {
            self.lock_section(cx);
        }
    }

    pub(super) fn lock_section(&mut self, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        if let Err(error) = vault.lock_section() {
            self.notify_toast(tr!("Couldn’t lock: {error}", error), cx);
            return;
        }
        // The open item may be from the section: drop it and its secrets.
        let gone = self.selected.is_some_and(|id| self.vault().entry(id).is_none_or(|entry| entry.locked));
        if gone {
            self.editor = None;
            self.selected = None;
            self.select_first_visible(cx);
        }
        // Codes and addresses read from its items go too.
        self.authenticators.clear();
        self.live_codes.borrow_mut().clear();
        if self.category == Category::Authenticator {
            self.load_authenticators(cx);
        }
        self.emails_page.drop_list();
        if self.category == Category::Emails {
            self.load_emails(cx);
        }
        self.protected.current.update(cx, |field, _| field.clear());
        self.protected.confirm_remove = false;
        self.notify_toast(t("Protected section locked"), cx);
    }

    fn section_opened(&mut self, cx: &mut Context<Self>) {
        if self.protected.hello_enabled
            && let Some(key) = self.vault().export_section_key()
        {
            crate::hello::arm(Slot::Section, &key, self.vault().header().vault_id);
            self.protected.hello_ready = crate::hello::is_ready(Slot::Section);
        }
        self.protected.used_at = Instant::now();
        self.protected.unlock_message = None;
        self.selected = None;
        self.select_first_visible(cx);
        self.notify_toast(t("Protected section unlocked"), cx);
    }

    pub(super) fn unlock_section(&mut self, cx: &mut Context<Self>) {
        if self.protected.busy {
            return;
        }
        let message = if self.protected.password.read(cx).is_empty() {
            Some(t("Enter your section password."))
        } else {
            None
        };
        let (Some(_), None) = (self.vault().section_params(), message) else {
            self.protected.unlock_message = message.map(Into::into);
            cx.notify();
            return;
        };
        let typed = self.protected.password.update(cx, |field, _| field.take_typed());
        self.open_section(typed, None, cx);
    }

    /// For the corner window: opens the section with `typed`; `reply` hears the outcome.
    pub fn unlock_section_from(&mut self, typed: Typed, reply: oneshot::Sender<Result<(), SharedString>>, cx: &mut Context<Self>) {
        if self.protected.busy {
            let _ = reply.send(Err(t("Keycove is unlocking.").into()));
            return;
        }
        self.open_section(typed, Some(reply), cx);
    }

    /// `reply` set: the outcome goes there instead of under the section's own field.
    fn open_section(&mut self, typed: Typed, reply: Option<oneshot::Sender<Result<(), SharedString>>>, cx: &mut Context<Self>) {
        let ready = match attempts::blocked(Asked::Section) {
            Some(message) => Err(message.into()),
            None => self.vault_secret_key(),
        };
        let secret_key = match (ready, reply.is_some()) {
            (Ok(secret_key), _) => secret_key,
            (Err(message), true) => {
                if let Some(reply) = reply {
                    let _ = reply.send(Err(message));
                }
                return;
            }
            (Err(message), false) => {
                self.protected.unlock_message = Some(message);
                cx.notify();
                return;
            }
        };
        let Some(params) = self.vault().section_params() else {
            return;
        };
        let cost = self.vault().new_section_cost();
        self.protected.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            // Also the legacy key reading (see `Typed`): one more derivation, only then.
            let derived = cx
                .background_executor()
                .spawn(async move {
                    let typed_password = SectionPassword::derive_opt(params, &typed.text, secret_key.as_ref())?;
                    let old = match &typed.legacy {
                        Some(legacy) => Some(SectionPassword::derive_opt(params, legacy, secret_key.as_ref())?),
                        None => None,
                    };
                    // Ready to migrate to the typed password if the legacy reading opens it.
                    let renewed = match old {
                        Some(_) => Some(SectionPassword::new_at(cost, &typed.text, secret_key.as_ref())?),
                        None => None,
                    };
                    Ok::<_, Error>((typed_password, old, renewed, typed.text, secret_key))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.protected.busy = false;
                let Some(vault) = this.vault.as_mut() else {
                    return;
                };
                let opened = derived.and_then(|(typed_password, old, renewed, text, secret_key)| {
                    match vault.unlock_section(&typed_password) {
                        Err(Error::WrongCredentials) if old.is_some() => {
                            vault.unlock_section(old.as_ref().expect("checked"))?;
                            if let Some(renewed) = renewed {
                                let _ = vault.change_section_password(&renewed);
                            }
                        }
                        other => other?,
                    }
                    // Items another device left under a section it had made anew.
                    let _ = vault.rescue_section_items(&text, secret_key.as_ref());
                    Ok(())
                });
                let outcome = match opened {
                    Ok(()) => {
                        attempts::succeeded(Asked::Section);
                        this.section_opened(cx);
                        Ok(())
                    }
                    Err(Error::WrongCredentials) => {
                        attempts::failed(Asked::Section);
                        Err(SharedString::from(t("Incorrect password.")))
                    }
                    Err(error) => Err(tr!("Couldn’t open: {error}", error).into()),
                };
                match (reply, outcome) {
                    (Some(reply), outcome) => {
                        let _ = reply.send(outcome);
                    }
                    (None, Err(message)) => this.protected.unlock_message = Some(message),
                    (None, Ok(())) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn unlock_section_with_hello(&mut self, cx: &mut Context<Self>) {
        self.section_hello(None, cx);
    }

    /// Hello can open the section now.
    pub fn section_hello_ready(&self) -> bool {
        self.protected.hello_ready
    }

    pub fn unlock_section_with_hello_from(&mut self, reply: oneshot::Sender<Result<(), SharedString>>, cx: &mut Context<Self>) {
        self.section_hello(Some(reply), cx);
    }

    fn section_hello(&mut self, reply: Option<oneshot::Sender<Result<(), SharedString>>>, cx: &mut Context<Self>) {
        if self.protected.busy {
            if let Some(reply) = reply {
                let _ = reply.send(Err(t("Keycove is unlocking.").into()));
            }
            return;
        }
        let vault_id = self.vault().header().vault_id;
        self.protected.busy = true;
        self.protected.unlock_message = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let key = cx
                .background_executor()
                .spawn(async move { crate::hello::unlock(Slot::Section, vault_id) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.protected.busy = false;
                let Some(vault) = this.vault.as_mut() else {
                    return;
                };
                let outcome = match key.map(|key| vault.unlock_section_with_key(key)) {
                    Ok(Ok(())) => {
                        this.section_opened(cx);
                        Ok(())
                    }
                    // The section was recreated elsewhere: this copy of its key is stale.
                    Ok(Err(Error::WrongCredentials)) => Err(SharedString::from(crate::hello::say(t(
                        "The section was recreated on another device. Unlock it with your password and set up Windows Hello again.",
                    )))),
                    Ok(Err(error)) => Err(tr!("Couldn’t open: {error}", error).into()),
                    Err(error) => Err(error.into()),
                };
                match (reply, outcome) {
                    (Some(reply), outcome) => {
                        let _ = reply.send(outcome);
                    }
                    (None, Err(message)) => this.protected.unlock_message = Some(message),
                    (None, Ok(())) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_section_password(&mut self, cx: &mut Context<Self>) {
        let state = self.section_state();
        if self.protected.busy || state == SectionState::Locked {
            return;
        }
        let password_only = !self.vault().needs_secret_key();
        let (new, confirm) = (self.protected.new.read(cx), self.protected.confirm.read(cx));
        if let Err(problem) = keycove_core::strength::check_new_section(new.secret().expose(), confirm.secret().expose(), password_only) {
            self.protected.settings_message = Some((problem.message().into(), false));
            cx.notify();
            return;
        }
        let secret_key = match self.vault_secret_key() {
            Ok(secret_key) => secret_key,
            Err(message) => {
                self.protected.settings_message = Some((message, false));
                cx.notify();
                return;
            }
        };
        // Must differ from the vault password, or the second lock opens with the first. Checked
        // here because `new_section_password` would derive the key on this thread.
        if self.vault().verify_password_opt(self.protected.new.read(cx).secret(), secret_key.as_ref()).unwrap_or(false) {
            self.protected.settings_message = Some((keycove_core::strength::PasswordProblem::SameAsMaster.message().into(), false));
            cx.notify();
            return;
        }
        if state == SectionState::Open && !self.current_section_password_fits(cx) {
            return;
        }
        let cost = self.vault().new_section_cost();
        let password = self.protected.new.update(cx, |field, _| field.take());
        self.protected.confirm.update(cx, |field, _| field.clear());
        self.protected.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let derived = cx
                .background_executor()
                .spawn(async move { SectionPassword::new_at(cost, &password, secret_key.as_ref()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.protected.busy = false;
                let Some(vault) = this.vault.as_mut() else {
                    return;
                };
                let result = derived.and_then(|password| match state {
                    SectionState::Off => vault.create_section(&password).map(Some),
                    _ => vault.change_section_password(&password).map(|()| None),
                });
                this.protected.settings_message = Some(match result {
                    Ok(Some(moved)) => {
                        this.protected.used_at = Instant::now();
                        let text = tr!("Protected section ready. Moved {moved} technical {moved|item|items} into it.", moved);
                        this.notify_toast(text.clone(), cx);
                        (text.into(), true)
                    }
                    Ok(None) => {
                        // Set up again by someone who knows the new password.
                        crate::hello::disable(Slot::Section);
                        this.protected.hello_enabled = false;
                        this.protected.hello_ready = false;
                        (t("Section password changed.").into(), true)
                    }
                    Err(error) => (tr!("Couldn’t save: {error}", error).into(), false),
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks for the section's password again under its settings; says why not there.
    fn current_section_password_fits(&mut self, cx: &mut Context<Self>) -> bool {
        let typed = self.protected.current.update(cx, |field, _| field.take_typed());
        let refused = if typed.text.expose().is_empty() {
            Some(t("Enter the current section password first.").into())
        } else {
            self.check_section(typed).err().map(|refused| refused.message())
        };
        let fits = refused.is_none();
        if let Some(message) = refused {
            self.protected.settings_message = Some((message, false));
        }
        cx.notify();
        fits
    }

    fn toggle_section_hello(&mut self, cx: &mut Context<Self>) {
        crate::motion::flipped();
        if self.protected.busy {
            return;
        }
        if self.protected.hello_enabled {
            crate::hello::disable(Slot::Section);
            self.protected.hello_enabled = false;
            self.protected.hello_ready = false;
            self.protected.settings_message = Some((crate::hello::say(t("Windows Hello turned off for this section")).into(), true));
            cx.notify();
            return;
        }
        if !self.current_section_password_fits(cx) {
            return;
        }
        let Some(key) = self.vault().export_section_key() else {
            return;
        };
        let vault_id = self.vault().header().vault_id;
        self.protected.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::hello::enable(Slot::Section, &key, vault_id) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.protected.busy = false;
                this.protected.settings_message = Some(match result {
                    Ok(()) => {
                        this.protected.hello_enabled = true;
                        this.protected.hello_ready = true;
                        (crate::hello::say(t("You can now unlock the section with Windows Hello")).into(), true)
                    }
                    Err(error) => (error.into(), false),
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_section(&mut self, cx: &mut Context<Self>) {
        if !self.protected.confirm_remove {
            self.protected.confirm_remove = true;
            cx.notify();
            return;
        }
        self.protected.confirm_remove = false;
        if !self.current_section_password_fits(cx) {
            return;
        }
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        self.protected.settings_message = Some(match vault.remove_section() {
            Ok(moved) => {
                crate::hello::disable(Slot::Section);
                self.protected.hello_enabled = false;
                self.protected.hello_ready = false;
                (tr!("Protected section removed. Your master password now unlocks {moved} {moved|item|items}.", moved).into(), true)
            }
            Err(error) => (tr!("Couldn’t remove: {error}", error).into(), false),
        });
        cx.notify();
    }

    /// First kind with locked items, to lead the user to the unlock panel.
    fn locked_kind(&self) -> ItemKind {
        self.vault
            .as_ref()
            .and_then(|vault| vault.entries().iter().find(|entry| entry.locked && !entry.overview.trashed))
            .map_or(ItemKind::Server, |entry| entry.overview.kind)
    }

    pub(super) fn section_group(&self, heading: gpui::Div, cx: &mut Context<Self>) -> AnyElement {
        let state = self.section_state();
        if state == SectionState::Off {
            return heading.into_any_element();
        }
        let open = state == SectionState::Open;
        heading
            .flex()
            .items_center()
            .child(div().flex_1())
            .child(
                theme::tabbable(div().id("section-lock-toggle"))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(6.))
                    .h(px(18.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_size(px(11.))
                    .text_color(rgb(if open { SUCCESS } else { MUTE }))
                    .hover(|style| style.bg(theme::hover()))
                    .child(icon(if open { "Unlock" } else { "Lock" }, if open { SUCCESS } else { MUTE }, 11.))
                    .child(if open { t("Unlocked") } else { t("Locked") })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if open {
                            this.lock_section(cx);
                        } else {
                            let kind = this.locked_kind();
                            this.set_category(Category::Kind(kind), cx);
                        }
                    })),
            )
            .into_any_element()
    }

    pub(super) fn locked_note(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let count = self.locked_count();
        (count > 0 && self.category == Category::All).then(|| {
            theme::tabbable(div().id("locked-note"))
                .mt(px(6.))
                .mx(px(4.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(theme::LINE))
                .flex()
                .items_center()
                .gap(px(8.))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(rgb(DIM))
                .hover(|style| style.bg(theme::hover()))
                .child(icon("Lock", MUTE, 13.))
                .child(div().flex_1().child(tr!("{count} technical {count|item|items} in the protected section", count)))
                .child(div().text_color(rgb(accent_text())).child(t("Unlock")))
                .on_click(cx.listener(|this, _, _, cx| {
                    let kind = this.locked_kind();
                    this.set_category(Category::Kind(kind), cx);
                }))
                .into_any_element()
        })
    }

    pub(super) fn render_section_lock(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.protected;
        let count = self.locked_count();
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(360.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .size(px(52.))
                            .rounded(px(14.))
                            .bg(rgb(theme::RAISED))
                            .border_1()
                            .border_color(rgb(theme::LINE))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon("Lock", accent_text(), 22.)),
                    )
                    .child(div().pt(px(4.)).text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(t("Protected section is locked")))
                    .child(
                        div()
                            .text_center()
                            .text_size(px(12.5))
                            .line_height(px(18.))
                            .text_color(rgb(MUTE))
                            .child(tr!("Technical items ({count}) are encrypted with a separate password. Your master password can’t unlock them.", count)),
                    )
                    .child(div().pt(px(6.)).w_full().flex().child(page.password.clone()))
                    .children(page.unlock_message.as_ref().map(|message| {
                        div().w_full().text_size(px(12.)).text_color(rgb(DANGER)).child(message.clone())
                    }))
                    .child(
                        primary_button("section-unlock", if page.busy { t("Unlocking…") } else { t("Unlock section") })
                            .w_full()
                            .on_click(cx.listener(|this, _, _, cx| this.unlock_section(cx))),
                    )
                    .when(page.hello_ready, |column| {
                        column.child(
                            theme::secondary_button("section-hello")
                                .w_full()
                                .h(px(36.))
                                .child(icon(crate::hello::GLYPH, DIM, 15.))
                                .child(crate::hello::say(t("Unlock with Windows Hello")))
                                .on_click(cx.listener(|this, _, _, cx| this.unlock_section_with_hello(cx))),
                        )
                    }),
            )
            .into_any_element()
    }

    pub(super) fn render_section_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.protected;
        let state = self.section_state();
        let message = page.settings_message.as_ref().map(|(message, good)| {
            div().text_size(px(12.)).text_color(rgb(if *good { SUCCESS } else { DANGER })).child(message.clone())
        });
        let fields = || {
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .max_w(px(420.))
                .child(div().w_full().flex().child(page.new.clone()))
                .child(div().w_full().flex().child(page.confirm.clone()))
        };
        let label = |title: &'static str, hint: &'static str| {
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(title))
                .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(hint))
        };
        let body = match state {
            SectionState::Off => div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(fields())
                .child(
                    div()
                        .max_w(px(520.))
                        .flex()
                        .gap(px(8.))
                        .child(div().pt(px(1.)).child(icon("Shield", WARN, 13.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(11.5))
                                .line_height(px(16.))
                                .text_color(rgb(DIM))
                                .child(t("If you forget this password, you can’t recover the items in this section. Your master password and Secret Key alone can’t unlock them. Choose a different password from your master password.")),
                        ),
                )
                .children(message)
                .child(
                    div().flex().child(
                        primary_button("section-create", if page.busy { t("Setting up…") } else { t("Create protected section") })
                            .on_click(cx.listener(|this, _, _, cx| this.save_section_password(cx))),
                    ),
                ),
            SectionState::Locked => div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(label(t("Section locked"), t("Unlock the section to change its settings.")))
                .child(
                    theme::secondary_button("section-go-unlock")
                        .child(icon("Unlock", DIM, 13.))
                        .child(t("Unlock"))
                        .on_click(cx.listener(|this, _, _, cx| this.set_category(Category::Kind(ItemKind::Server), cx))),
                ),
            SectionState::Open => {
                let minutes = self.settings.section_lock_minutes;
                let lock_options = keycove_core::settings::SECTION_LOCK_CHOICES.map(|value| {
                    let text = match value {
                        0 => t("With vault").to_owned(),
                        60 => t("1 hr").to_owned(),
                        minutes => tr!("{minutes} min", minutes),
                    };
                    theme::choice(SharedString::from(format!("section-lock-{value}")), minutes == value)
                        .child(text)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_setting(cx, |settings| settings.section_lock_minutes = value)
                        }))
                });
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(label(t("Auto-lock"), t("The section locks again after this much time without using technical items.")))
                            .child(div().flex().gap(px(5.)).children(lock_options)),
                    )
                    .child(
                        div()
                            .pt(px(4.))
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .max_w(px(420.))
                            .child(label(t("Current section password"), t("Needed for every change below.")))
                            .child(div().w_full().flex().child(page.current.clone())),
                    )
                    .when(self.settings_page.hello_available == Some(true), |column| {
                        column.child(
                            theme::tabbable(div().id("section-hello-toggle"))
                                .flex()
                                .items_center()
                                .gap(px(12.))
                                .py(px(4.))
                                .cursor_pointer()
                                .child(toggle(page.hello_enabled))
                                .child(label(
                                    if page.busy { crate::hello::say(t("Waiting for Windows Hello…")) } else { crate::hello::say(t("Unlock with Windows Hello")) },
                                    t("Uses a separate TPM key from your vault. Your section password always works."),
                                ))
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_section_hello(cx))),
                        )
                    })
                    .child(div().pt(px(4.)).text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(t("Change section password")))
                    .child(
                        div()
                            .max_w(px(520.))
                            .text_size(px(11.5))
                            .line_height(px(16.))
                            .text_color(rgb(MUTE))
                            .child(t("If someone else learned the old password, also renew your keys in Settings › Master password: a copy of the vault made earlier still opens with it.")),
                    )
                    .child(fields())
                    .children(message)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                primary_button("section-change", if page.busy { t("Saving…") } else { t("Change password") })
                                    .on_click(cx.listener(|this, _, _, cx| this.save_section_password(cx))),
                            )
                            .child(div().flex_1())
                            .child(
                                theme::secondary_button("section-lock-now")
                                    .child(icon("Lock", DIM, 13.))
                                    .child(t("Lock now"))
                                    .on_click(cx.listener(|this, _, _, cx| this.lock_section(cx))),
                            )
                            .child(
                                theme::secondary_button("section-remove")
                                    .text_color(rgb(if page.confirm_remove { TEXT } else { DANGER }))
                                    .when(page.confirm_remove, |button| button.bg(rgb(DANGER)).border_color(rgb(DANGER)))
                                    .child(if page.confirm_remove { t("Click again to confirm") } else { t("Remove section") })
                                    .on_click(cx.listener(|this, _, _, cx| this.remove_section(cx))),
                            ),
                    )
            }
        };
        let subtitle = match state {
            SectionState::Off => {
                t("Servers, SSH keys, SSL certificates, wallets, API keys, and licenses get a second layer of encryption with a separate password. This section stays locked when you unlock the vault.")
            }
            _ => t("Technical items have a second layer of encryption with a separate password. Your master password alone can’t unlock them."),
        };
        section("Lock", t("Protected section"), subtitle, body.into_any_element())
    }
}
