// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Email addresses in the vault, the items using them, and optional XposedOrNot breach checks.

use super::{Category, VaultView};
use crate::theme::px;
use crate::theme::{self, DANGER, DIM, LINK, MUTE, SUCCESS, WARN, alpha, icon, icon_button, monogram, one_line, panel};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div};
use crate::theme::rgb;
use keycove_core::ItemId;
use keycove_core::emails::{self, Breach, EmailAddress};
use keycove_drive::xposed;
use keycove_i18n::{t, tr};
use futures::StreamExt;
use std::collections::HashSet;

/// `None`: not checked yet, `Some(None)`: check failed, else its breaches.
type Outcome<'a> = Option<Option<&'a [Breach]>>;

#[derive(Default)]
pub(super) struct State {
    list: Option<Vec<EmailAddress>>,
    error: Option<SharedString>,
    /// Kept while unlocked so a run that hit the hourly limit resumes instead of asking again.
    checks: xposed::Run,
    expanded: HashSet<String>,
    uses_open: HashSet<String>,
    checking: Option<(usize, usize)>,
    /// Addresses waiting for the person to agree to send them to XposedOrNot.
    pending: Option<Vec<String>>,
    /// Agreed once while unlocked; locking asks again.
    agreed: bool,
    /// Bumped on lock; a running check sees it and stops.
    run: u64,
}

impl State {
    /// The section locked: its addresses must not stay on the page.
    pub(super) fn drop_list(&mut self) {
        self.list = None;
    }
}

impl VaultView {
    pub(super) fn load_emails(&mut self, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_ref() else {
            return;
        };
        match emails::collect(vault) {
            Ok(list) => {
                self.emails_page.list = Some(list);
                self.emails_page.error = None;
            }
            Err(error) => {
                self.emails_page.list = None;
                self.emails_page.error = Some(tr!("Couldn’t list the addresses: {error}", error).into());
            }
        }
        cx.notify();
    }

    pub(super) fn forget_emails(&mut self) {
        let run = self.emails_page.run + 1;
        self.emails_page = State { run, ..State::default() };
    }

    /// Checks `addresses` with XposedOrNot (`xposed::check_all`), paced to its rate limit.
    /// Only on user request; addresses are sent as-is.
    fn check_emails(&mut self, addresses: Vec<String>, cx: &mut Context<Self>) {
        if self.emails_page.checking.is_some() || addresses.is_empty() {
            return;
        }
        // XposedOrNot has no lookup by hash: say so before any address leaves.
        if !self.emails_page.agreed {
            self.emails_page.pending = Some(addresses);
            cx.notify();
            return;
        }
        self.emails_page.pending = None;
        let run = self.emails_page.run;
        let total = addresses.len();
        self.emails_page.checking = Some((0, total));
        self.emails_page.error = None;
        self.emails_page.checks.start(total);
        cx.notify();
        // Stops once the receiver is dropped (vault locked).
        let (sender, mut answers) = futures::channel::mpsc::unbounded::<(usize, String, Result<Vec<Breach>, xposed::Error>)>();
        let stopped = cx.background_executor().spawn(async move {
            xposed::check_all(&addresses, |index, address, answer| {
                sender.unbounded_send((index, address.to_owned(), copy_answer(answer))).is_ok()
            })
        });
        cx.spawn(async move |this, cx| {
            while let Some((index, address, answer)) = answers.next().await {
                let go_on = this
                    .update(cx, |this, cx| {
                        let page = &mut this.emails_page;
                        if page.run != run {
                            return false;
                        }
                        page.checks.record(&address, &answer);
                        page.checking = Some((index + 1, total)).filter(|(done, total)| done < total);
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !go_on {
                    break;
                }
            }
            drop(answers);
            let stopped = stopped.await;
            let _ = this.update(cx, |this, cx| {
                if this.emails_page.run != run {
                    return;
                }
                this.emails_page.checking = None;
                // Limits, failures and "none found" get a toast; the summary line covers the rest.
                let ending = this.emails_page.checks.ending(stopped);
                if ending.problem {
                    this.emails_page.error = Some(ending.message.into());
                } else if ending.none_found {
                    this.notify_toast(ending.message, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Demo screenshots: fake results, no network.
    pub(super) fn demo_email_results(&mut self) {
        let Some(list) = &self.emails_page.list else {
            return;
        };
        let mut addresses = list.iter().map(|known| known.address.clone());
        if let Some(first) = addresses.next() {
            let breach = |name: &str, domain: &str, year: &str, data: &str, records: u64, risk: &str| Breach {
                name: name.into(),
                domain: domain.into(),
                year: year.into(),
                data: data.split(';').map(str::to_owned).collect(),
                records,
                password_risk: risk.into(),
            };
            self.emails_page.checks.record(
                &first,
                &Ok(vec![
                    breach("ExampleShop", "exampleshop.test", "2021", "Email addresses;Names;Passwords", 1_250_000, "plaintext"),
                    breach("OldForum", "oldforum.test", "2016", "Email addresses;Usernames", 48_211, "hardtocrack"),
                ]),
            );
            self.emails_page.expanded.insert(first);
        }
        if let Some(second) = addresses.next() {
            self.emails_page.checks.record(&second, &Ok(Vec::new()));
        }
        if let Some(third) = addresses.next() {
            self.emails_page.checks.record(&third, &Err(xposed::Error::Offline(String::new())));
        }
    }

    fn unchecked_emails(&self) -> Vec<String> {
        let page = &self.emails_page;
        let addresses: Vec<&str> = page.list.iter().flatten().map(|known| known.address.as_str()).collect();
        page.checks.remaining(&addresses)
    }

    fn open_email_use(&mut self, id: ItemId, cx: &mut Context<Self>) {
        self.set_category(Category::All, cx);
        self.select(Some(id), cx);
    }

    pub(super) fn render_emails(&self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.emails_page;
        let list = page.list.as_deref().unwrap_or_default();
        let unchecked = self.unchecked_emails().len();
        let breached = list
            .iter()
            .filter(|known| matches!(page.checks.result(&known.address), Some(Some(breaches)) if !breaches.is_empty()))
            .count();
        let checked = list.len() - unchecked;
        let button_label: SharedString = match page.checking {
            Some((done, total)) => tr!("Checking… {done}/{total}", done, total).into(),
            None if checked > 0 && unchecked > 0 => tr!("Check the other {count}", count = unchecked).into(),
            None if checked > 0 => t("Check again").into(),
            None => t("Check for breaches").into(),
        };
        let header = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(t("Email addresses")))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTE))
                    .child(tr!("· {count} {count|address|addresses}", count = list.len())),
            )
            .child(div().flex_1())
            .when(!list.is_empty(), |header| {
                header.child(
                    theme::secondary_button("email-breaches")
                        .child(icon("Globe", DIM, 13.))
                        .child(button_label)
                        .when(page.checking.is_some(), |button| button.opacity(0.5))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let mut addresses = this.unchecked_emails();
                            if addresses.is_empty() {
                                addresses = this.emails_page.list.iter().flatten().map(|known| known.address.clone()).collect();
                            }
                            this.check_emails(addresses, cx);
                        })),
                )
            })
            .child(
                theme::secondary_button("email-rescan")
                    .child(icon("Refresh", DIM, 13.))
                    .child(t("Scan again"))
                    .on_click(cx.listener(|this, _, _, cx| this.load_emails(cx))),
            );
        let note = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .text_size(px(11.5))
            .line_height(px(17.))
            .text_color(rgb(MUTE))
            .child(t("Addresses from usernames, identities and email fields. Breach checks are optional: each address is sent to XposedOrNot to look it up. Nothing else leaves this computer. XposedOrNot allows 25 checks an hour and 100 a day."))
            .child(
                div()
                    .id("xposed-credit")
                    .flex()
                    .gap(px(4.))
                    .cursor_pointer()
                    .child(t("Breach data:"))
                    .child(div().text_color(rgb(LINK)).child("XposedOrNot"))
                    .on_click(|_, _, cx| cx.open_url("https://xposedornot.com")),
            );
        let consent = page.pending.as_ref().map(|pending| {
            let count = pending.len();
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(12.))
                .py(px(10.))
                .rounded(px(8.))
                .bg(alpha(WARN, 0.10))
                .child(icon("Globe", WARN, 15.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .child(tr!("Send {count} {count|address|addresses} to XposedOrNot? It sees each address as written, and your IP address. It can't be checked anonymously.", count)),
                )
                .child(
                    theme::secondary_button("email-consent-cancel")
                        .child(t("Cancel"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.emails_page.pending = None;
                            cx.notify();
                        })),
                )
                .child(
                    theme::primary_button("email-consent-send", t("Send and check"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.emails_page.agreed = true;
                            if let Some(addresses) = this.emails_page.pending.take() {
                                this.check_emails(addresses, cx);
                            }
                        })),
                )
        });
        let mut body = div().max_w(px(960.)).flex().flex_col().gap(px(12.)).pb(px(12.)).child(header).child(note).children(consent);
        if let Some(error) = &page.error {
            body = body.child(div().text_size(px(12.)).text_color(rgb(DANGER)).child(error.clone()));
        }
        if checked > 0 {
            body = body.child(
                div()
                    .text_size(px(12.5))
                    .text_color(rgb(if breached > 0 { DANGER } else { SUCCESS }))
                    .child(match breached {
                        0 => tr!("{checked} {checked|address|addresses} checked · none found in known breaches", checked),
                        _ => tr!("{checked} {checked|address|addresses} checked · {breached} found in known breaches", checked, breached),
                    }),
            );
        }
        body = body.child(self.email_list(list, cx));
        div().id("emails-scroll").flex_1().min_w_0().overflow_y_scroll().child(body).into_any_element()
    }

    fn email_list(&self, list: &[EmailAddress], cx: &mut Context<Self>) -> AnyElement {
        let rows: Vec<AnyElement> = list.iter().enumerate().map(|(index, known)| self.email_row(index, known, cx)).collect();
        let empty = rows.is_empty();
        panel()
            .rounded(px(10.))
            .p(px(4.))
            .flex()
            .flex_col()
            .children(rows)
            .when(empty && self.emails_page.list.is_some(), |list| {
                list.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(8.))
                        .py(px(28.))
                        .child(icon("Mail", MUTE, 26.))
                        .child(div().text_size(px(13.)).child(t("No email addresses yet")))
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(MUTE))
                                .child(t("Addresses you use as usernames or keep in identities show up here.")),
                        ),
                )
            })
            .into_any_element()
    }

    fn email_row(&self, index: usize, known: &EmailAddress, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.emails_page;
        let address = known.address.clone();
        let open = page.expanded.contains(&address);
        let outcome = page.checks.result(&address);
        let status = match outcome {
            None => None,
            Some(None) => Some(chip(t("Couldn’t check"), WARN)),
            Some(Some([])) => Some(chip(t("No breaches"), SUCCESS)),
            Some(Some(breaches)) => {
                Some(chip(tr!("{count} {count|breach|breaches}", count = breaches.len()), DANGER))
            }
        };
        let used = tr!("Used in {count} {count|item|items}", count = known.uses.len());
        let head = theme::tabbable(
            div()
                .id(SharedString::from(format!("email-{index}")))
                .flex()
                .items_center()
                .gap(px(11.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(7.))
                .cursor_pointer()
                .hover(|style| style.bg(theme::hover())),
        )
        .child(
            div()
                .size(px(30.))
                .flex_shrink_0()
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .bg(alpha(LINK, 0.12))
                .child(icon("Mail", LINK, 15.)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(one_line(address.clone()).text_size(px(12.5)).font_weight(FontWeight::MEDIUM))
                .child(one_line(used).text_size(px(11.)).text_color(rgb(MUTE))),
        )
        .children(status)
        .child(icon_button(SharedString::from(format!("copy-email-{index}")), "Copy", DIM).on_click(cx.listener({
            let address = address.clone();
            move |this, _, _, cx| {
                cx.stop_propagation();
                this.copy_public(&address, t("Email"), cx);
            }
        })))
        .child(icon_button(SharedString::from(format!("check-email-{index}")), "Globe", DIM).on_click(cx.listener({
            let address = address.clone();
            move |this, _, _, cx| {
                cx.stop_propagation();
                this.check_emails(vec![address.clone()], cx);
            }
        })))
        .child(icon(if open { "ChevronDown" } else { "ChevronRight" }, MUTE, 13.))
        .on_click(cx.listener({
            let address = address.clone();
            move |this, _, _, cx| {
                let expanded = &mut this.emails_page.expanded;
                if !expanded.remove(&address) {
                    expanded.insert(address.clone());
                }
                cx.notify();
            }
        }));
        let mut row = div().flex().flex_col().child(head);
        if open {
            row = row.child(self.email_details(index, known, outcome, cx));
        }
        row.into_any_element()
    }

    fn email_details(&self, index: usize, known: &EmailAddress, outcome: Outcome<'_>, cx: &mut Context<Self>) -> AnyElement {
        let Some(vault) = self.vault.as_ref() else {
            return div().into_any_element();
        };
        let uses = known.uses.iter().enumerate().filter_map(|(at, used)| {
            let entry = vault.entry(used.item)?;
            let id = used.item;
            Some(
                theme::tabbable(
                    div()
                        .id(SharedString::from(format!("email-{index}-use-{at}")))
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .px(px(8.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|style| style.bg(theme::hover())),
                )
                .child(monogram(entry.overview.kind, &entry.overview.title, 22.))
                .child(one_line(entry.overview.title.clone()).flex_1().min_w_0().text_size(px(12.)))
                .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(used.place.clone()))
                .child(icon("ChevronRight", MUTE, 12.))
                .on_click(cx.listener(move |this, _, _, cx| this.open_email_use(id, cx))),
            )
        });
        let note = |text: &'static str, color: u32| div().text_size(px(11.5)).text_color(rgb(color)).child(text);
        let breaches = match outcome {
            Some(Some(breaches)) if !breaches.is_empty() => div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(t("Known breaches")))
                .children(breaches.iter().map(breach_row))
                .into_any_element(),
            Some(Some(_)) => note(t("Not found in any known breach."), SUCCESS).into_any_element(),
            Some(None) => note(t("Couldn’t check this address. Try again later."), WARN).into_any_element(),
            None => note(t("Not checked yet. Check it with the globe button."), MUTE).into_any_element(),
        };
        let address = known.address.clone();
        let uses_open = self.emails_page.uses_open.contains(&address);
        let toggle = theme::tabbable(div().id(SharedString::from(format!("email-{index}-uses"))))
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .py(px(5.))
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|style| style.bg(theme::hover()))
            .child(icon(if uses_open { "ChevronDown" } else { "ChevronRight" }, MUTE, 12.))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(rgb(DIM))
                    .child(tr!("Used in {count} {count|item|items}", count = known.uses.len())),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                let open = &mut this.emails_page.uses_open;
                if !open.remove(&address) {
                    open.insert(address.clone());
                }
                cx.notify();
            }));
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .pl(px(51.))
            .pr(px(10.))
            .pb(px(10.))
            .child(breaches)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .ml(px(-8.))
                    .child(toggle)
                    .when(uses_open, |list| list.child(div().flex().flex_col().pl(px(8.)).children(uses))),
            )
            .into_any_element()
    }
}

fn breach_row(breach: &Breach) -> AnyElement {
    let mut facts: Vec<String> = Vec::new();
    if !breach.domain.is_empty() {
        facts.push(breach.domain.clone());
    }
    if !breach.year.is_empty() {
        facts.push(breach.year.clone());
    }
    if breach.records > 0 {
        facts.push(tr!("{count} accounts", count = super::audit_page::thousands(breach.records)));
    }
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .px(px(10.))
        .py(px(8.))
        .rounded(px(8.))
        .bg(alpha(DANGER, 0.06))
        .border_1()
        .border_color(alpha(DANGER, 0.25))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(breach.name.clone()))
                .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(facts.join(" · ")))
                .child(div().flex_1())
                .when(breach.exposes_passwords(), |line| line.child(chip(t("Passwords readable"), DANGER))),
        )
        .when(!breach.data.is_empty(), |card| {
            card.child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(DIM))
                    .child(tr!("Leaked: {data}", data = breach.data.join(", "))),
            )
        })
        .into_any_element()
}

fn chip(text: impl Into<SharedString>, color: u32) -> AnyElement {
    div()
        .flex_shrink_0()
        .px(px(7.))
        .h(px(20.))
        .flex()
        .items_center()
        .rounded(px(5.))
        .bg(alpha(color, 0.1))
        .border_1()
        .border_color(alpha(color, 0.3))
        .text_size(px(11.))
        .text_color(rgb(color))
        .child(text.into())
        .into_any_element()
}

/// Owned copy of a borrowed answer (`xposed::Error` isn't `Clone`).
fn copy_answer(answer: &Result<Vec<Breach>, xposed::Error>) -> Result<Vec<Breach>, xposed::Error> {
    match answer {
        Ok(breaches) => Ok(breaches.clone()),
        Err(xposed::Error::Offline(reason)) => Err(xposed::Error::Offline(reason.clone())),
        Err(xposed::Error::Limited(seconds)) => Err(xposed::Error::Limited(*seconds)),
        Err(xposed::Error::Unreadable(status)) => Err(xposed::Error::Unreadable(*status)),
    }
}
