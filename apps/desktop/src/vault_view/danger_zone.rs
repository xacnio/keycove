// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Settings > Danger zone: emptying the trash, leaving or deleting the synced copy, and removing
//! the vault from this computer. Each asks before it runs.

use keycove_i18n::{t, tr};
use super::{VaultEvent, VaultView};
use crate::theme::{self, DANGER, DIM, MUTE, alpha, icon, panel};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Subscription, Window, div};
use crate::theme::rgb;
use crate::theme::px;
use gpui_component::input::{Input, InputEvent, InputState};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Asking {
    StopSync,
    DeleteCloud,
    RemoveVault,
}

#[derive(Default)]
pub(super) struct State {
    asking: Option<Asking>,
    /// The confirmation word for removing the vault.
    word: Option<Entity<InputState>>,
    error: Option<SharedString>,
    _subscription: Option<Subscription>,
}

impl VaultView {
    fn danger_ask(&mut self, asking: Asking, window: &mut Window, cx: &mut Context<Self>) {
        self.danger = State { asking: Some(asking), ..State::default() };
        if asking == Asking::RemoveVault {
            let word = cx.new(|cx| InputState::new(window, cx).placeholder(t("Type RESET to confirm")));
            word.update(cx, |field, cx| field.focus(window, cx));
            self.danger._subscription = Some(cx.subscribe_in(&word, window, |this, _, event: &InputEvent, _, cx| match event {
                InputEvent::PressEnter { .. } => this.remove_vault(cx),
                InputEvent::Change => {
                    this.danger.error = None;
                    cx.notify();
                }
                _ => {}
            }));
            self.danger.word = Some(word);
        }
        cx.notify();
    }

    fn danger_cancel(&mut self, cx: &mut Context<Self>) {
        self.danger = State::default();
        cx.notify();
    }

    fn remove_vault(&mut self, cx: &mut Context<Self>) {
        let Some(word) = &self.danger.word else {
            return;
        };
        let typed = word.read(cx).value().trim().to_uppercase();
        if typed != t("RESET").to_uppercase() {
            self.danger.error = Some(t("Type the word exactly to confirm.").into());
            cx.notify();
            return;
        }
        self.danger = State::default();
        // Signs out of the synced account first, so its token goes too.
        self.disconnect(cx);
        cx.emit(VaultEvent::RemoveVault);
    }

    fn trash_count(&self) -> usize {
        self.vault.as_ref().map_or(0, |vault| vault.entries().iter().filter(|entry| entry.overview.trashed && !entry.locked).count())
    }

    pub(super) fn render_danger_zone(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let asking = self.danger.asking;
        let mut groups = Vec::new();

        let trashed = self.trash_count();
        groups.push(group(
            "Trash",
            t("Items"),
            row(
                "Trash",
                t("Empty the trash"),
                if trashed == 0 {
                    t("The trash is empty.").into()
                } else {
                    tr!("{count} {count|item|items} in the trash are deleted for good.", count = trashed).into()
                },
                danger_button("danger-empty-trash", t("Empty trash"), trashed > 0)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.trash_count() > 0 {
                            this.ask_empty_trash(cx);
                        }
                    }))
                    .into_any_element(),
            ),
        ));

        if let Some(provider) = self.sync_provider() {
            let provider = provider.name();
            let busy = self.cloud_busy();
            let mut body = div().flex().flex_col().gap(px(12.));
            body = body.child(row(
                "Cloud",
                t("Stop syncing"),
                tr!("This computer stops syncing with {provider}. The copies there stay.", provider).into(),
                danger_button("danger-stop-sync", t("Stop syncing"), !busy && asking.is_none())
                    .on_click(cx.listener(|this, _, window, cx| {
                        if !this.cloud_busy() {
                            this.danger_ask(Asking::StopSync, window, cx);
                        }
                    }))
                    .into_any_element(),
            ));
            if asking == Some(Asking::StopSync) {
                body = body.child(confirm(
                    t("Stop syncing?"),
                    tr!("This computer stops syncing with {provider}. The copies there stay, and your other devices keep syncing.", provider)
                        .into(),
                    None,
                    None,
                    danger_button("danger-stop-sync-yes", t("Stop syncing"), true)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.danger = State::default();
                            this.disconnect(cx);
                            cx.notify();
                        }))
                        .into_any_element(),
                    cx,
                ));
            }
            body = body.child(row(
                "Trash",
                tr!("Delete the copy on {provider}", provider),
                if busy { t("Syncing…").into() } else { t("Removes this vault from the synced account.").into() },
                danger_button("danger-delete-cloud", t("Delete"), !busy && asking.is_none())
                    .on_click(cx.listener(|this, _, window, cx| {
                        if !this.cloud_busy() {
                            this.danger_ask(Asking::DeleteCloud, window, cx);
                        }
                    }))
                    .into_any_element(),
            ));
            if asking == Some(Asking::DeleteCloud) {
                body = body.child(confirm(
                    tr!("Delete the copy on {provider}?", provider),
                    tr!("Every copy of this vault on {provider} is deleted, and this computer stops syncing. No device can restore or join the vault from there any more; each keeps its own copy.", provider).into(),
                    None,
                    None,
                    danger_button("danger-delete-cloud-yes", t("Delete"), !busy)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.danger = State::default();
                            this.delete_cloud_copy(cx);
                        }))
                        .into_any_element(),
                    cx,
                ));
            }
            groups.push(group("Cloud", t("Sync"), body.into_any_element()));
        }

        let mut body = div().flex().flex_col().gap(px(12.)).child(row(
            "Monitor",
            t("Remove the vault from this computer"),
            t("Your other devices and backups keep their copy.").into(),
            danger_button("danger-remove-vault", t("Remove"), asking.is_none())
                .on_click(cx.listener(|this, _, window, cx| this.danger_ask(Asking::RemoveVault, window, cx)))
                .into_any_element(),
        ));
        if asking == Some(Asking::RemoveVault)
            && let Some(word) = &self.danger.word
        {
            body = body.child(confirm(
                t("Remove the vault?"),
                crate::hello::say(t("This deletes the vault, its Secret Key, Windows Hello and the sync sign-in from this computer. Copies on Google Drive or iCloud, your other devices and backup files stay. Items that exist only on this computer are lost for good.")).into(),
                Some(Input::new(word).h(px(34.)).into_any_element()),
                self.danger.error.clone(),
                danger_button("danger-remove-vault-yes", t("Remove the vault"), true)
                    .on_click(cx.listener(|this, _, _, cx| this.remove_vault(cx)))
                    .into_any_element(),
                cx,
            ));
        }
        groups.push(group("Monitor", t("This computer"), body.into_any_element()));
        groups
    }
}

/// Red-edged panel, like the mobile apps' danger group.
fn group(glyph: &str, title: &'static str, body: AnyElement) -> AnyElement {
    panel()
        .rounded(px(10.))
        .p(px(16.))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(12.))
        .border_color(alpha(DANGER, 0.35))
        .bg(alpha(DANGER, 0.05))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(icon(glyph, DANGER, 15.))
                .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(DANGER)).child(title)),
        )
        .child(body)
        .into_any_element()
}

fn row(glyph: &str, title: impl Into<SharedString>, text: SharedString, action: AnyElement) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(icon(glyph, DANGER, 14.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(title.into()))
                .child(div().mt(px(2.)).text_size(px(11.5)).text_color(rgb(MUTE)).child(text)),
        )
        .child(action)
        .into_any_element()
}

/// Spelled out under the row it confirms: Cancel and a red button.
fn confirm(
    title: impl Into<SharedString>,
    text: SharedString,
    field: Option<AnyElement>,
    error: Option<SharedString>,
    yes: AnyElement,
    cx: &mut Context<VaultView>,
) -> AnyElement {
    div()
        .p(px(12.))
        .rounded(px(8.))
        .border_1()
        .border_color(alpha(DANGER, 0.30))
        .bg(alpha(DANGER, 0.06))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon("Alert", DANGER, 14.))
                .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(title.into())),
        )
        .child(div().text_size(px(12.)).line_height(px(17.)).text_color(rgb(DIM)).child(text))
        .children(field)
        .children(error.map(|error| div().text_size(px(12.)).text_color(rgb(DANGER)).child(error)))
        .child(
            div()
                .mt(px(2.))
                .flex()
                .justify_end()
                .gap(px(8.))
                .child(
                    theme::secondary_button("danger-cancel")
                        .child(t("Cancel"))
                        .on_click(cx.listener(|this, _, _, cx| this.danger_cancel(cx))),
                )
                .child(yes),
        )
        .into_any_element()
}

/// Red outline button; dimmed and inert when `enabled` is false.
fn danger_button(id: &'static str, label: &'static str, enabled: bool) -> gpui::Stateful<gpui::Div> {
    // Not `secondary_button`: its hover can't be overridden.
    theme::tabbable(div().id(id))
        .h(px(30.))
        .px(px(12.))
        .flex_shrink_0()
        .rounded(px(7.))
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(alpha(DANGER, 0.30))
        .bg(alpha(DANGER, 0.12))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(DANGER))
        .child(label)
        .map(|button| {
            if enabled {
                button.cursor_pointer().hover(|style| style.bg(alpha(DANGER, 0.24)))
            } else {
                button.opacity(0.45)
            }
        })
}
