// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! About > who makes Keycove, the source link, and optional donations. Every feature stays free.

use keycove_i18n::t;
use super::VaultView;
use crate::problems;
use crate::theme::{self, accent_text, DIM, MONO, MUTE, WARN, icon, panel, primary_button, px, rgb};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, div};

const DEVELOPER: &str = "Alperen Çetin (xacnio)";
const WEBSITE: &str = "https://keycove.xacnio.dev/";
const REPOSITORY: &str = "https://github.com/xacnio/keycove";
const EMAIL: &str = "keycove@xacnio.dev";
const COFFEE: &str = "https://buymeacoffee.com/xacnio";

/// Ticker, name, address. The same addresses as the developer's other apps.
const COINS: [(&str, &str, &str); 4] = [
    ("BTC", "Bitcoin", "bc1q068tezys9ajh48a4kqu49n3j2j0ehufe9j7w7q"),
    ("LTC", "Litecoin", "ltc1q960y9z52ndwc563dj78h9k5lhrwpundnm39cnf"),
    ("ETH", "Ethereum", "0x722a2755B766Ec4583f531621D8B3C2915704bBc"),
    ("ETC", "Ethereum Classic", "0xe8D35797052b0563905b29A33945ec2aD5a5f51E"),
];

fn link(id: &'static str, glyph: &'static str, label: impl Into<SharedString>, url: String) -> AnyElement {
    theme::secondary_button(id)
        .child(icon(glyph, MUTE, 14.))
        .child(label.into())
        .on_click(move |_, _, cx| cx.open_url(&url))
        .into_any_element()
}

/// The project's source code, shown in About's header next to the version.
pub(super) fn repository_link() -> AnyElement {
    div()
        .id("about-github")
        .flex()
        .items_center()
        .gap(px(5.))
        .mt(px(2.))
        .cursor_pointer()
        .text_size(px(12.))
        .text_color(rgb(accent_text()))
        .hover(|style| style.underline())
        .child(icon("Code", accent_text(), 13.))
        .child(REPOSITORY.trim_start_matches("https://"))
        .on_click(|_, _, cx| cx.open_url(REPOSITORY))
        .into_any_element()
}

impl VaultView {
    /// Who makes Keycove and how to reach them; sits right under About's header.
    pub(super) fn render_developer(&self) -> AnyElement {
        let maker = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).child(t("Developer")))
                    .child(div().mt(px(2.)).text_size(px(12.)).text_color(rgb(MUTE)).child(DEVELOPER)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(link("about-site", "Globe", "keycove.xacnio.dev", WEBSITE.to_owned()))
                    .child(link("about-mail", "Mail", EMAIL, format!("mailto:{EMAIL}"))),
            );
        panel().rounded(px(10.)).p(px(16.)).flex_shrink_0().child(maker).into_any_element()
    }

    /// The report exactly as it would be sent, the email, and the log behind it.
    pub(super) fn render_report(&self, cx: &mut Context<Self>) -> AnyElement {
        let open = self.settings_page.report_open;
        let shown = open.then(|| {
            theme::well()
                .px(px(12.))
                .py(px(10.))
                .flex()
                .flex_col()
                .text_size(px(11.))
                .line_height(px(16.))
                .font_family(MONO)
                .text_color(rgb(DIM))
                .children(problems::text().lines().map(|line| div().min_h(px(16.)).child(line.to_owned())))
        });
        let buttons = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(primary_button("report-send", t("Send by email")).px(px(16.)).on_click(cx.listener(|this, _, _, cx| {
                if !problems::send(cx) {
                    this.notify_toast(t("The full report is on your clipboard. Paste it into the email."), cx);
                }
            })))
            .child(
                theme::secondary_button("report-show")
                    .child(icon(if open { "EyeOff" } else { "Eye" }, MUTE, 14.))
                    .child(if open { t("Hide") } else { t("Show what’s sent") })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_page.report_open = !open;
                        cx.notify();
                    })),
            )
            .child(
                theme::secondary_button("report-copy")
                    .child(icon("Copy", MUTE, 14.))
                    .child(t("Copy"))
                    .on_click(cx.listener(|this, _, _, cx| this.copy_public(&problems::text(), t("Report"), cx))),
            )
            .when(open, |row| {
                row.child(
                    theme::secondary_button("report-clear")
                        .child(icon("Trash", MUTE, 14.))
                        .child(t("Clear the log"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            keycove_log::clear();
                            this.notify_toast(t("Log cleared"), cx);
                        })),
                )
            });
        panel()
            .rounded(px(10.))
            .p(px(16.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).child(t("Report a problem")))
                    .child(div().mt(px(2.)).text_size(px(12.)).line_height(px(17.)).text_color(rgb(MUTE)).child(t(
                        "Writes an email with your app and system version and the errors of the last 14 days. It never holds passwords, sites, account names or anything else from your vault. Nothing is sent until you send the email.",
                    ))),
            )
            .child(buttons)
            .children(shown)
            .into_any_element()
    }

    pub(super) fn render_support(&self, cx: &mut Context<Self>) -> AnyElement {

        let shown = self.settings_page.donate_qr;
        let coins = COINS.iter().enumerate().map(|(index, &(ticker, name, address))| {
            let open = shown == Some(index);
            let row = div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .w(px(132.))
                        .flex_shrink_0()
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(ticker))
                        .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(name)),
                )
                .child(div().flex_1().min_w_0().truncate().text_size(px(11.5)).font_family(MONO).text_color(rgb(DIM)).child(address))
                .child(
                    theme::secondary_button(SharedString::from(format!("donate-qr-{index}")))
                        .h(px(28.))
                        .child(icon(if open { "EyeOff" } else { "Scan" }, MUTE, 13.))
                        .child(if open { t("Hide") } else { t("QR code") })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.settings_page.donate_qr = if open { None } else { Some(index) };
                            cx.notify();
                        })),
                )
                .child(
                    theme::secondary_button(SharedString::from(format!("donate-copy-{index}")))
                        .h(px(28.))
                        .child(icon("Copy", MUTE, 13.))
                        .child(t("Copy"))
                        .on_click(cx.listener(move |this, _, _, cx| this.copy_public(address, name, cx))),
                );
            let code = open.then(|| super::wifi_qr::qr(address)).flatten().map(|code| {
                div().pl(px(142.)).pt(px(4.)).flex().child(div().p(px(14.)).rounded(px(10.)).bg(gpui::white()).child(code))
            });
            div().flex().flex_col().child(row).children(code)
        });
        let support = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).child(t("Support Keycove")))
                    .child(div().mt(px(2.)).text_size(px(12.)).line_height(px(17.)).text_color(rgb(MUTE)).child(t(
                        "Keycove is free, with no ads and no tracking. If you like it, you can support its development. Donations are optional and don’t unlock anything.",
                    ))),
            )
            .child(
                div().flex().child(
                    primary_button("about-coffee", t("Buy me a coffee"))
                        .px(px(16.))
                        .on_click(|_, _, cx| cx.open_url(COFFEE)),
                ),
            )
            .child(
                theme::well()
                    .px(px(12.))
                    .py(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(icon("Bitcoin", accent_text(), 14.))
                            .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(t("Donate with crypto"))),
                    )
                    .children(coins)
                    .child(div().text_size(px(11.)).text_color(rgb(WARN)).child(t(
                        "Send only the coin and network shown next to each address. Coins sent on the wrong network are lost.",
                    ))),
            );

        panel()
            .rounded(px(10.))
            .p(px(16.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(support)
            .into_any_element()
    }
}
