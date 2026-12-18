//! Linking a standalone authenticator to the login it belongs to: the code moves into the login,
//! so the login shows its 2FA code next to the password and the browser extension can fill it.

use keycove_i18n::{t, tr};
use super::{Category, VaultView};
use crate::theme::{self, accent_text, DIM, MUTE, TEXT, icon, monogram, one_line, well};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, div, rgb};
use crate::theme::px;
use keycove_core::model::{ItemKind, Overview};
use keycove_core::ItemId;

/// Words too common in titles and addresses to say two items belong together.
const NOISE: &[&str] = &[
    "www", "com", "net", "org", "http", "https", "login", "account", "accounts", "hesap", "giris", "app", "mail", "the",
];

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|word| word.chars().count() >= 3 && !NOISE.contains(&word.as_str()))
}

/// How sure we are that `authenticator` is the second factor of `login`: 2 or more when the
/// service names match (a suggestion), 1 for the same account name alone (people reuse those).
fn affinity(authenticator: &Overview, login: &Overview) -> u32 {
    let mut score = 0;
    let account = authenticator.subtitle.trim();
    if !account.is_empty() && account.eq_ignore_ascii_case(login.subtitle.trim()) {
        score += 1;
    }
    let login_words: Vec<String> = words(&login.title)
        .chain(login.urls.iter().flat_map(|url| words(url).collect::<Vec<_>>()))
        .collect();
    if words(&authenticator.title).any(|word| login_words.contains(&word)) {
        score += 2;
    }
    score
}

impl VaultView {
    /// What `id` can be linked with, best matches first: logins without a code for a standalone
    /// authenticator, standalone authenticators for a login without one. With the match score.
    fn link_candidates(&self, id: ItemId) -> Vec<(ItemId, u32)> {
        let vault = self.vault();
        let Some(this) = vault.entry(id).map(|entry| &entry.overview) else {
            return Vec::new();
        };
        let wanted = match this.kind {
            ItemKind::Authenticator => ItemKind::Login,
            ItemKind::Login if !this.has_totp => ItemKind::Authenticator,
            _ => return Vec::new(),
        };
        let mut candidates: Vec<_> = vault
            .entries()
            .iter()
            .filter(|entry| entry.id != id && !entry.overview.trashed && entry.overview.kind == wanted)
            .filter(|entry| wanted == ItemKind::Authenticator || !entry.overview.has_totp)
            .map(|entry| {
                let score = match wanted {
                    ItemKind::Login => affinity(this, &entry.overview),
                    _ => affinity(&entry.overview, this),
                };
                (entry.id, score, entry.overview.title.to_lowercase())
            })
            .collect();
        candidates.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.2.cmp(&b.2)));
        candidates.into_iter().map(|(id, score, _)| (id, score)).collect()
    }

    /// Moves `authenticator`'s code into `login` and puts the authenticator in the trash.
    pub(super) fn link(&mut self, login: ItemId, authenticator: ItemId, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        let result = (|| -> Result<String, String> {
            let totp = vault
                .details(authenticator)
                .map_err(|error| error.to_string())?
                .totp
                .take()
                .ok_or(t("This Authenticator has no code"))?;
            let mut details = vault.details(login).map_err(|error| error.to_string())?;
            if details.totp.is_some() {
                return Err(t("This login already has an Authenticator").into());
            }
            details.totp = Some(totp);
            let mut overview = vault.entry(login).ok_or(t("Login not found"))?.overview.clone();
            overview.has_totp = true;
            let title = overview.title.clone();
            vault.update(login, overview, Some(&details)).map_err(|error| error.to_string())?;
            vault
                .edit_overview(authenticator, |overview| overview.trashed = true)
                .map_err(|error| error.to_string())?;
            Ok(title)
        })();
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
        let suggested: Vec<_> = candidates.iter().filter(|(_, score)| *score >= 2).copied().collect();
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
                    .child(monogram(&overview.title, 24.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(one_line(overview.title.clone()).text_size(px(12.5)).font_weight(FontWeight::MEDIUM))
                            .child(one_line(overview.subtitle.clone()).text_size(px(11.)).text_color(rgb(MUTE))),
                    )
                    .when(score >= 2, |row| row.child(theme::chip(t("match"), "Sparkle", true)))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: ItemKind, title: &str, subtitle: &str, urls: &[&str]) -> Overview {
        let mut overview = Overview::new(kind, title);
        overview.subtitle = subtitle.into();
        overview.urls = urls.iter().map(|url| (*url).to_owned()).collect();
        overview
    }

    #[test]
    fn matches_by_service_and_account() {
        let otp = item(ItemKind::Authenticator, "GitHub", "alperen@example.com", &[]);
        let github = item(ItemKind::Login, "Work", "alperen@example.com", &["https://github.com/login"]);
        let gitlab = item(ItemKind::Login, "GitLab", "someone", &["https://gitlab.com"]);
        let same_user = item(ItemKind::Login, "Forum", "alperen@example.com", &["https://forum.example.org"]);
        assert_eq!(affinity(&otp, &github), 3);
        assert_eq!(affinity(&otp, &gitlab), 0);
        assert_eq!(affinity(&otp, &same_user), 1);
    }

    #[test]
    fn ignores_common_words() {
        let otp = item(ItemKind::Authenticator, "Google Account", "", &[]);
        let other = item(ItemKind::Login, "Microsoft account", "", &["https://login.live.com"]);
        assert_eq!(affinity(&otp, &other), 0);
    }
}
