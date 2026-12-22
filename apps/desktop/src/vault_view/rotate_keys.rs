// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Settings: renew every key (`UnlockedVault::stage_rotation`). The passwords are checked here;
//! the app then builds the new vault off the UI thread and shows the new Emergency Kit.

use keycove_i18n::t;
use super::settings_page::section;
use super::{RotateRequest, VaultEvent, VaultView};
use crate::theme::{self, DANGER, DIM, WARN, icon, primary_button};
use gpui::prelude::*;
use gpui::{AnyElement, Context, SharedString, div};
use crate::theme::rgb;
use crate::theme::px;
use keycove_core::vault::SectionState;

impl VaultView {
    fn rotate_message(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.settings_page.rotate_message = Some(message.into());
        cx.notify();
    }

    pub(super) fn open_rotate_keys(&mut self, open: bool, cx: &mut Context<Self>) {
        self.settings_page.rotate_open = open;
        self.settings_page.rotate_message = None;
        for field in [&self.settings_page.rotate_password, &self.settings_page.rotate_section] {
            field.update(cx, |field, _| field.clear());
        }
        cx.notify();
    }

    /// Checks both passwords and that every file is here, then hands over to the app.
    pub(super) fn rotate_keys(&mut self, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        if self.settings_page.rotate_password.read(cx).is_empty() {
            return self.rotate_message(t("Enter your master password first."), cx);
        }
        let has_section = vault.section_state() != SectionState::Off;
        if has_section && self.settings_page.rotate_section.read(cx).is_empty() {
            return self.rotate_message(t("Enter your section password."), cx);
        }
        if let Err(error) = vault.can_rotate() {
            self.settings_page.rotate_message = Some(error.to_string().into());
            cx.notify();
            return;
        }
        let typed = self.settings_page.rotate_password.update(cx, |field, _| field.take_typed());
        if let Err(refused) = self.check_master(&typed) {
            return self.rotate_message(refused.message(), cx);
        }
        let section_password = if has_section {
            let typed = self.settings_page.rotate_section.update(cx, |field, _| field.take_typed());
            match self.check_section(typed) {
                Ok(password) => Some(password),
                Err(refused) => return self.rotate_message(refused.message(), cx),
            }
        } else {
            None
        };
        self.settings_page.rotate_open = false;
        self.settings_page.rotate_message = None;
        cx.emit(VaultEvent::RotateKeys(std::cell::RefCell::new(Some(RotateRequest {
            password: typed.text,
            section_password,
        }))));
        cx.notify();
    }

    pub(super) fn render_rotate_keys(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let vault = self.vault.as_ref()?;
        let page = &self.settings_page;
        let has_section = vault.section_state() != SectionState::Off;
        let two_secret = vault.needs_secret_key();
        let body = if !page.rotate_open {
            div()
                .flex()
                .child(
                    theme::secondary_button("rotate-start")
                        .child(icon("Refresh", DIM, 13.))
                        .child(t("Renew keys…"))
                        .on_click(cx.listener(|this, _, _, cx| this.open_rotate_keys(true, cx))),
                )
                .into_any_element()
        } else {
            let points = [
                two_secret.then(|| t("You get a new Secret Key and Emergency Kit. The old Secret Key stops working.")),
                Some(crate::hello::say(t("Windows Hello turns off. Turn it on again afterwards."))),
                Some(t("Your other devices stop syncing until you enter your master password and the new Secret Key on each.")),
                Some(t("Backups made before keep opening with the old keys. Delete the ones you no longer need.")),
            ];
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .max_w(px(480.))
                .child(
                    div().flex().flex_col().gap(px(6.)).children(points.into_iter().flatten().map(|point| {
                        div()
                            .flex()
                            .gap(px(8.))
                            .text_size(px(12.))
                            .text_color(rgb(DIM))
                            .child(div().pt(px(2.)).child(icon("Alert", WARN, 12.)))
                            .child(div().flex_1().whitespace_normal().child(point))
                    })),
                )
                .child(div().w_full().flex().child(page.rotate_password.clone()))
                .when(has_section, |body| body.child(div().w_full().flex().child(page.rotate_section.clone())))
                .children(page.rotate_message.as_ref().map(|message| {
                    div().text_size(px(12.)).text_color(rgb(DANGER)).child(message.clone())
                }))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            primary_button("rotate-yes", t("Renew keys"))
                                .on_click(cx.listener(|this, _, _, cx| this.rotate_keys(cx))),
                        )
                        .child(
                            theme::secondary_button("rotate-cancel")
                                .child(t("Cancel"))
                                .on_click(cx.listener(|this, _, _, cx| this.open_rotate_keys(false, cx))),
                        ),
                )
                .into_any_element()
        };
        Some(section(
            "Refresh",
            t("Renew keys"),
            t("Encrypts everything again under new keys. Use it if a device, a backup or your Emergency Kit may have fallen into the wrong hands. Your passwords stay the same."),
            body,
        ))
    }
}
