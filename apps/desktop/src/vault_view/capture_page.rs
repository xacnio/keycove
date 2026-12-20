//! Settings › Security › Screenshot protection: on, or off for a while after the master password
//! or Windows Hello confirms it (`crate::capture`). Windows only: elsewhere the windows are not
//! kept out of capture.

use keycove_i18n::{t, tr};
use super::VaultView;
use super::select::Choice as Pick;
use super::settings_page::section;
use crate::capture::{self, Choice, State as Capture};
use crate::secure_input::{SecureInput, SecureInputEvent};
use crate::store;
use crate::theme::{self, DANGER, DIM, MUTE, SUCCESS, WARN, icon, primary_button};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Subscription, Window, div};
use crate::theme::rgb;
use crate::theme::px;

pub(super) struct State {
    /// The Off choice waiting for the person to confirm it.
    pending: Option<Choice>,
    password: Entity<SecureInput>,
    message: Option<SharedString>,
    /// Windows Hello can confirm (read when the choice was made: it reads files).
    hello: bool,
    /// Waiting for Windows Hello's answer.
    busy: bool,
}

impl State {
    pub(super) fn new(window: &mut Window, cx: &mut Context<VaultView>) -> (Self, Subscription) {
        let password = cx.new(|cx| SecureInput::new(t("Master password"), cx));
        let subscription = cx.subscribe_in(&password, window, |this, _, event, _, cx| match event {
            SecureInputEvent::Submit => this.confirm_capture_with_password(cx),
            SecureInputEvent::Changed => {
                if this.capture.message.take().is_some() {
                    cx.notify();
                }
            }
        });
        (Self { pending: None, password, message: None, hello: false, busy: false }, subscription)
    }

    pub(super) fn clear(&mut self, cx: &mut Context<VaultView>) {
        self.pending = None;
        self.message = None;
        self.busy = false;
        self.password.update(cx, |field, _| field.clear());
    }
}

impl VaultView {
    /// Opens the kept allowance again with the vault (before a window of the vault's opens), and
    /// puts the windows in line when that changed something.
    pub(super) fn refresh_capture(&mut self, cx: &mut Context<Self>) {
        if let Some(vault) = self.vault.as_ref()
            && capture::load(vault)
        {
            capture::reapply(cx);
        }
    }

    /// Once a second: a timed allowance that ran out puts the protection back on every window.
    pub(super) fn capture_tick(&mut self, cx: &mut Context<Self>) {
        if capture::expire() {
            capture::reapply(cx);
        }
    }

    fn pick_capture(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        let state = &mut self.capture;
        state.message = None;
        state.password.update(cx, |field, _| field.clear());
        // Back on needs nothing; the same choice again changes nothing.
        if choice == Choice::On || choice == Choice::of(capture::state()) {
            state.pending = None;
            if choice == Choice::On {
                self.apply_capture(choice, cx);
            }
            cx.notify();
            return;
        }
        state.pending = Some(choice);
        state.hello = crate::hello::is_ready(crate::hello::Slot::Vault);
        state.password.read(cx).focus(window);
        cx.notify();
    }

    fn apply_capture(&mut self, choice: Choice, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_ref() else {
            return;
        };
        let result = capture::choose(vault, choice);
        capture::reapply(cx);
        let state = &mut self.capture;
        state.pending = None;
        state.busy = false;
        state.password.update(cx, |field, _| field.clear());
        if let Err(error) = result {
            self.notify_toast(tr!("Couldn’t save: {error}", error), cx);
        }
        cx.notify();
    }

    fn confirm_capture_with_password(&mut self, cx: &mut Context<Self>) {
        let Some(choice) = self.capture.pending else {
            return;
        };
        if self.capture.password.read(cx).is_empty() {
            self.capture.message = Some(t("Enter your master password first.").into());
            cx.notify();
            return;
        }
        let Some(vault) = self.vault.as_ref() else {
            return;
        };
        let secret_key = store::load_secret_key();
        if vault.needs_secret_key() && secret_key.is_none() {
            self.capture.message = Some(t("Secret Key not found on this device.").into());
            cx.notify();
            return;
        }
        let typed = self.capture.password.update(cx, |field, _| field.take_typed());
        // The typed text, then the field's old reading of the same keys (see `secure_input::Typed`).
        let verified = std::iter::once(&typed.text)
            .chain(typed.legacy.as_ref())
            .try_fold(false, |found, text| Ok::<_, keycove_core::Error>(found || vault.verify_password_opt(text, secret_key.as_ref())?));
        match verified {
            Ok(true) => self.apply_capture(choice, cx),
            Ok(false) => {
                self.capture.message = Some(t("Incorrect master password.").into());
                self.capture.password.update(cx, |field, cx| {
                    field.invalid = true;
                    cx.notify();
                });
            }
            Err(error) => self.capture.message = Some(error.to_string().into()),
        }
        cx.notify();
    }

    /// Windows Hello confirms: it opens this vault's key only for the person at the computer.
    fn confirm_capture_with_hello(&mut self, cx: &mut Context<Self>) {
        let (Some(choice), Some(vault)) = (self.capture.pending, self.vault.as_ref()) else {
            return;
        };
        if self.capture.busy {
            return;
        }
        let vault_id = vault.header().vault_id;
        self.capture.busy = true;
        self.capture.message = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { crate::hello::unlock(crate::hello::Slot::Vault, vault_id) }).await;
            let _ = this.update(cx, |this, cx| {
                this.capture.busy = false;
                // Gone back meanwhile, or another choice made.
                if this.capture.pending != Some(choice) {
                    cx.notify();
                    return;
                }
                let same = |key: &keycove_crypto::Key| this.vault.as_ref().is_some_and(|vault| vault.export_vault_key() == *key);
                match result {
                    Ok(key) if same(&key) => this.apply_capture(choice, cx),
                    Ok(_) => this.capture.message = Some(crate::hello::say(t("Windows Hello failed")).into()),
                    Err(error) => this.capture.message = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Development: Settings › Security scrolled to the protection: `capture` on, `capture-off`
    /// off for 15 minutes (as if confirmed), `capture-confirm` waiting for the password.
    #[cfg(debug_assertions)]
    pub(super) fn demo_capture(&mut self, page: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.set_category(super::Category::Settings, cx);
        self.settings_page.section = super::settings_page::Section::Security;
        match page {
            "capture-off" => self.apply_capture(Choice::Off15, cx),
            "capture-confirm" => self.pick_capture(Choice::Off60, window, cx),
            _ => {}
        }
        let scroll = self.settings_page.scroll.clone();
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(600)).await;
            scroll.scroll_to_bottom();
            let _ = cx.update(|cx| cx.refresh_windows());
        })
        .detach();
    }

    pub(super) fn render_capture(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !cfg!(windows) {
            return None;
        }
        let state = capture::state();
        let page = &self.capture;
        let off = state != Capture::Protected;
        let picks = Choice::ALL.into_iter().map(|choice| Pick::new(choice, choice.label())).collect();
        let current = page.pending.unwrap_or(Choice::of(state));
        let select = self.select_with("capture", picks, current, 230., |this, choice, window, cx| this.pick_capture(choice, window, cx), cx);
        let status = div()
            .flex_1()
            .min_w(px(200.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(icon(if off { "Alert" } else { "ShieldCheck" }, if off { WARN } else { SUCCESS }, 14.))
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(if off { WARN } else { theme::TEXT }))
                    .child(SharedString::from(capture::status(state))),
            );
        let confirm = page.pending.map(|choice| {
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .max_w(px(420.))
                .child(div().text_size(px(12.)).text_color(rgb(DIM)).child(t("Enter your master password to turn it off.")))
                .child(div().w_full().flex().child(page.password.clone()))
                .children(page.message.clone().map(|message| div().text_size(px(12.)).text_color(rgb(DANGER)).child(message)))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .child(primary_button("capture-confirm", t("Turn off")).on_click(cx.listener(|this, _, _, cx| this.confirm_capture_with_password(cx))))
                        .when(page.hello, |row| {
                            row.child(
                                theme::secondary_button("capture-hello")
                                    .child(icon(crate::hello::GLYPH, DIM, 13.))
                                    .child(if page.busy { crate::hello::say(t("Waiting for Windows Hello…")) } else { crate::hello::say(t("Use Windows Hello")) })
                                    .on_click(cx.listener(|this, _, _, cx| this.confirm_capture_with_hello(cx))),
                            )
                        })
                        .child(theme::secondary_button("capture-cancel").child(t("Cancel")).on_click(cx.listener(move |this, _, _, cx| {
                            if this.capture.pending == Some(choice) {
                                this.capture.clear(cx);
                            }
                            cx.notify();
                        }))),
                )
        });
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().flex().flex_wrap().items_center().gap_x(px(12.)).gap_y(px(8.)).child(status).child(select))
            .when(off || page.pending.is_some(), |body| {
                body.child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(8.))
                        .text_size(px(11.5))
                        .text_color(rgb(MUTE))
                        .child(div().pt(px(1.)).child(icon("Alert", WARN, 12.)))
                        .child(div().flex_1().min_w_0().child(t("While it’s off, Windows Recall, screen sharing and screen recorders can see Keycove."))),
                )
            })
            .children(confirm);
        Some(section("EyeOff", t("Screenshot protection"), t("Keeps Keycove out of screenshots, screen recordings and screen sharing."), body.into_any_element()))
    }
}
