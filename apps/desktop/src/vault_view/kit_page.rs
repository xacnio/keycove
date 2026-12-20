//! The Secret Key in the settings: shown again after the master password, for setting up
//! another device or writing down an Emergency Kit that was lost.

use keycove_i18n::{t, tr};
use super::VaultView;
use super::settings_page::section;
use crate::store;
use crate::theme::{self, DANGER, DIM, MONO, accent_text, icon, primary_button};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, div};
use crate::theme::rgb;
use crate::theme::px;
use std::time::Instant;

/// The key in `revealed` while the Secret Key is on show; it hides like a revealed password.
const SHOWN: &str = "secret-key";

impl VaultView {
    pub(super) fn show_secret_key(&mut self, cx: &mut Context<Self>) {
        if self.settings_page.kit_password.read(cx).is_empty() {
            return;
        }
        let Some(secret_key) = store::load_secret_key() else {
            self.settings_page.kit_message = Some(t("Secret Key not found on this device.").into());
            cx.notify();
            return;
        };
        let typed = self.settings_page.kit_password.update(cx, |field, _| field.take_typed());
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        match typed.verify(vault, &secret_key) {
            Ok(true) => {
                self.settings_page.kit_message = None;
                self.revealed = Some((SHOWN.into(), Instant::now()));
            }
            Ok(false) => {
                self.settings_page.kit_message = Some(t("Incorrect master password.").into());
                self.settings_page.kit_password.update(cx, |field, cx| {
                    field.invalid = true;
                    cx.notify();
                });
            }
            Err(error) => self.settings_page.kit_message = Some(error.to_string().into()),
        }
        cx.notify();
    }

    pub(super) fn render_secret_key(&self, cx: &mut Context<Self>) -> AnyElement {
        let shown = self.revealed.as_ref().is_some_and(|(key, _)| key.as_ref() == SHOWN);
        let body = match shown.then(store::load_secret_key).flatten() {
            Some(secret_key) => {
                let text: SharedString = secret_key.to_display().as_str().to_owned().into();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .max_w(px(420.))
                    .child(
                        div()
                            .p(px(14.))
                            .rounded(px(8.))
                            .bg(theme::field())
                            .border_1()
                            .border_color(rgb(theme::LINE))
                            .flex()
                            .justify_center()
                            .font_family(MONO)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(15.))
                            .text_color(rgb(accent_text()))
                            .child(super::spelled(&text)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(
                                theme::secondary_button("secret-key-copy")
                                    .child(icon("Copy", DIM, 13.))
                                    .child(t("Copy"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let seconds = this.copy_and_clear(&text, cx);
                                        this.notify_toast(tr!("Secret Key copied · clears in {seconds} s", seconds), cx);
                                    })),
                            )
                            .child(
                                theme::secondary_button("secret-key-hide")
                                    .child(icon("EyeOff", DIM, 13.))
                                    .child(t("Hide"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.revealed = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .into_any_element()
            }
            None => div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .max_w(px(420.))
                .child(div().w_full().flex().child(self.settings_page.kit_password.clone()))
                .children(
                    self.settings_page
                        .kit_message
                        .clone()
                        .map(|message| div().text_size(px(12.)).text_color(rgb(DANGER)).child(message)),
                )
                .child(
                    div().flex().child(
                        primary_button("secret-key-show", t("Show Secret Key"))
                            .on_click(cx.listener(|this, _, _, cx| this.show_secret_key(cx))),
                    ),
                )
                .into_any_element(),
        };
        section(
            "Key",
            t("Secret Key"),
            t("Together with your master password, it opens your vault on a new device. Enter your master password to see it. Keep it out of sight of others."),
            body,
        )
    }
}
