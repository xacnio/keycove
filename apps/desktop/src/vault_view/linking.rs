//! Linking a standalone authenticator to the login it belongs to: the code moves into the login,
//! so the login shows its 2FA code next to the password and the browser extension can fill it.

use keycove_i18n::{t, tr};
use super::{Category, VaultView};
use crate::theme::{self, accent_text, DIM, MUTE, TEXT, icon, monogram, one_line, well};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, div};
use crate::theme::rgb;
use crate::theme::px;
use keycove_core::linking::{self, SUGGESTED};
use keycove_core::model::ItemKind;
use keycove_core::ItemId;

impl VaultView {
    /// What `id` can be linked with, best matches first: logins without a code for a standalone
    /// authenticator, standalone authenticators for a login without one. With the match score.
    fn link_candidates(&self, id: ItemId) -> Vec<(ItemId, u32)> {
        linking::candidates(self.vault(), id)
    }

    /// Moves `authenticator`'s code into `login` and puts the authenticator in the trash.
    pub(super) fn link(&mut self, login: ItemId, authenticator: ItemId, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        let result = linking::link(vault, login, authenticator);
        match result {
            Ok(title) => {
                self.link_open = false;
                if self.category == Category::Authenticator {
                    self.load_authenticators(cx);
                } else {
                    self.select(Some(login), cx);
                }
                self.notify_toast(tr!("Authenticator linked to “{title}” · Original item moved to Trash", title), cx);
            }
            Err(error) => self.notify_toast(tr!("Couldn’t link: {error}", error), cx),
        }
    }

    /// From an authenticator tile: shows the item with its link choices open.
    pub(super) fn start_link(&mut self, id: ItemId, cx: &mut Context<Self>) {
        self.set_category(Category::All, cx);
        self.select(Some(id), cx);
        self.link_open = true;
        cx.notify();
    }

    /// The detail pane's linking panel, for a standalone authenticator or a login without a code.
    pub(super) fn render_link(&self, id: ItemId, cx: &mut Context<Self>) -> Option<AnyElement> {
        let kind = self.vault().entry(id)?.overview.kind;
        let candidates = self.link_candidates(id);
        if candidates.is_empty() {
            return None;
        }
        let from_login = kind == ItemKind::Login;
        let suggested: Vec<_> = candidates.iter().filter(|(_, score)| *score >= SUGGESTED).copied().collect();
        // A login only offers itself when a matching authenticator exists, or when asked.
        if from_login && suggested.is_empty() && !self.link_open {
            return Some(
                theme::secondary_button("link-open")
                    .child(icon("Link", DIM, 13.))
                    .child(t("Link Authenticator"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.link_open = true;
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        let shown: Vec<_> = if self.link_open || suggested.is_empty() {
            candidates.clone()
        } else {
            suggested.clone()
        };
        let vault = self.vault();
        let rows = shown.iter().filter_map(|&(other, score)| {
            let overview = &vault.entry(other)?.overview;
            let (login, authenticator) = if from_login { (id, other) } else { (other, id) };
            Some(
                theme::tabbable(div().id(SharedString::from(format!("link-{other}"))))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme::hover()))
                    .child(monogram(overview.kind, &overview.title, 24.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(one_line(overview.title.clone()).text_size(px(12.5)).font_weight(FontWeight::MEDIUM))
                            .child(one_line(overview.subtitle.clone()).text_size(px(11.)).text_color(rgb(MUTE))),
                    )
                    .when(score >= SUGGESTED, |row| row.child(theme::chip(t("match"), "Sparkle", true)))
                    .child(div().text_size(px(12.)).text_color(rgb(accent_text())).font_weight(FontWeight::MEDIUM).child(t("Link")))
                    .on_click(cx.listener(move |this, _, _, cx| this.link(login, authenticator, cx))),
            )
        });
        let hidden = candidates.len() - shown.len();
        let (title, hint) = if from_login {
            (
                t("Link Authenticator"),
                t("If this login’s 2FA code is saved as a separate Authenticator, move it here to see the code next to your password."),
            )
        } else {
            (
                t("Link to a login"),
                t("Move this 2FA code to its login to see it next to your password and fill it with the browser extension."),
            )
        };
        Some(
            well()
                .min_w_0()
                .p(px(12.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .child(div().pt(px(1.)).child(icon("Link", MUTE, 14.)))
                        .child(
                            // Without a floor of zero the text sets the width and runs past the panel
                            // instead of wrapping.
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(TEXT)).child(title))
                                .child(div().mt(px(2.)).text_size(px(11.5)).text_color(rgb(MUTE)).child(hint)),
                        ),
                )
                .child(
                    div()
                        .id("link-list")
                        .max_h(px(260.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .children(rows),
                )
                .when(hidden > 0, |panel| {
                    panel.child(
                        theme::tabbable(div().id("link-more"))
                            .px(px(10.))
                            .py(px(4.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(rgb(DIM))
                            .hover(|style| style.text_color(rgb(TEXT)))
                            .child(if from_login {
                                tr!("All authenticators ({hidden} more)", hidden)
                            } else {
                                tr!("All logins ({hidden} more)", hidden)
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.link_open = true;
                                cx.notify();
                            })),
                    )
                })
                .into_any_element(),
        )
    }
}
