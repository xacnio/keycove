//! Settings › About › Credits: the open-source work Keycove is built on, with each project's license and a link
//! to its page, and (folded away) every Rust package in the build.
//!
//! The curated part is written here. The long list is `assets/credits.json`, written by `scripts/credits.py` from
//! Cargo's own metadata, so it cannot fall behind the dependencies.

use super::VaultView;
use super::settings_page::section;
use crate::theme::{self, DIM, MUTE, TEXT, px};
use gpui::prelude::*;
use gpui_component::scroll::Scrollbar;
use gpui::{AnyElement, Context, FontWeight, SharedString, div};
use crate::theme::rgb;
use keycove_i18n::{t, tr};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Deserialize)]
struct Listed {
    name: String,
    versions: Vec<String>,
    license: String,
    url: String,
}

#[derive(Deserialize)]
struct Listing {
    packages: Vec<Listed>,
}

/// One line of the list: a Rust package, or the data Keycove ships with.
struct Package {
    name: String,
    /// The versions in the build; for data, what it is for (said in the person's language).
    versions: String,
    note: Option<fn() -> &'static str>,
    license: String,
    url: String,
}

/// A license expression longer than a badge can hold is a count there ("5 licenses"), and said in full under the name.
const LONG_LICENSE: usize = 30;

impl Package {
    /// Under the name: the versions (or what the data is for), and a long license in full.
    fn detail(&self) -> String {
        let about = self.note.map_or_else(|| self.versions.clone(), |note| note().to_owned());
        match (about.is_empty(), self.license.chars().count() > LONG_LICENSE) {
            (_, false) => about,
            (true, true) => self.license.clone(),
            (false, true) => format!("{about} · {}", self.license),
        }
    }

    /// In the badge.
    fn badge(&self) -> String {
        if self.license.chars().count() > LONG_LICENSE {
            tr!("{count} licenses", count = license_ids(&self.license).len())
        } else {
            self.license.clone()
        }
    }
}

/// Everything under an open-source license in Keycove, A to Z: the Rust packages (from `credits.json`) and the card
/// data (the bank and network of a card number), credited as its licenses ask.
fn packages() -> &'static [Package] {
    static ALL: OnceLock<Vec<Package>> = OnceLock::new();
    ALL.get_or_init(|| {
        let listed = serde_json::from_str::<Listing>(include_str!("../../assets/credits.json")).map(|list| list.packages).unwrap_or_default();
        let mut all: Vec<Package> = listed
            .into_iter()
            .map(|package| Package {
                name: package.name,
                versions: package.versions.join(", "),
                note: None,
                license: package.license,
                url: package.url,
            })
            .collect();
        all.push(Package {
            name: "binlist-data · Techbuddie Solutions".into(),
            versions: String::new(),
            note: Some(|| t("Card bank and network data (combines lists by Ian Nuttall and Venelin Kochev)")),
            license: "CC-BY-4.0".into(),
            url: "https://github.com/Techbuddie-Solutions/binlist-data".into(),
        });
        all.push(Package {
            name: "turkey-binlist-json · mamuk0".into(),
            versions: String::new(),
            note: Some(|| t("Card bank and network data for Turkish banks")),
            license: "Apache-2.0".into(),
            url: "https://github.com/mamuk0/turkey-binlist-json".into(),
        });
        all.sort_by_key(|package| package.name.to_lowercase());
        all
    })
}

/// The license names in an SPDX expression: "(MIT OR Apache-2.0) AND Unicode-3.0" gives MIT, Apache-2.0, Unicode-3.0.
fn license_ids(expression: &str) -> Vec<String> {
    let mut ids = Vec::new();
    let mut after_with = false;
    for token in expression.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))) {
        match token {
            "" | "OR" | "AND" => {}
            "WITH" => after_with = true,
            // The exception named after WITH ("LLVM-exception") is part of the license before it.
            _ if after_with => after_with = false,
            _ => {
                if !ids.iter().any(|id| id == token) {
                    ids.push(token.to_owned());
                }
            }
        }
    }
    ids
}

/// How many packages use each license, the most used first.
fn license_counts() -> &'static [(String, usize)] {
    static COUNTS: OnceLock<Vec<(String, usize)>> = OnceLock::new();
    COUNTS.get_or_init(|| {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for package in packages() {
            for id in license_ids(&package.license) {
                *counts.entry(id).or_default() += 1;
            }
        }
        let mut counts: Vec<_> = counts.into_iter().collect();
        counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        counts
    })
}

/// The height of a row of the long list (all alike: it scrolls and draws only the rows in view).
const ROW: f32 = 46.;

struct Credit {
    name: &'static str,
    detail: String,
    license: String,
    url: &'static str,
}

fn credit(name: &'static str, detail: impl Into<String>, license: impl Into<String>, url: &'static str) -> Credit {
    Credit { name, detail: detail.into(), license: license.into(), url }
}

/// What the app is made of, by kind. Names and licenses are as the projects state them.
fn groups() -> Vec<(&'static str, Vec<Credit>)> {
    vec![
        (
            t("Interface"),
            vec![
                credit("GPUI · Zed Industries", t("Interface toolkit"), "Apache-2.0", "https://github.com/zed-industries/zed"),
                credit("gpui-component · Longbridge", t("Interface components"), "Apache-2.0", "https://github.com/longbridge/gpui-component"),
                credit("tray-icon · Tauri", t("Notification area icon"), "MIT OR Apache-2.0", "https://github.com/tauri-apps/tray-icon"),
                credit("windows-rs · Microsoft", t("Windows APIs for Rust"), "MIT OR Apache-2.0", "https://github.com/microsoft/windows-rs"),
                credit("image-rs", t("Image decoding"), "MIT OR Apache-2.0", "https://github.com/image-rs/image"),
                credit("qrcode-rust", t("QR codes"), "MIT OR Apache-2.0", "https://github.com/kennytm/qrcode-rust"),
            ],
        ),
        (
            t("Vault engine"),
            vec![
                credit(
                    "RustCrypto",
                    "Argon2, XChaCha20-Poly1305, ML-KEM, X-Wing, ML-DSA, SHA-2, HKDF, RSA, SSH",
                    "MIT OR Apache-2.0",
                    "https://github.com/RustCrypto",
                ),
                credit("curve25519-dalek", "Ed25519, X25519", "BSD-3-Clause", "https://github.com/dalek-cryptography/curve25519-dalek"),
                credit("subtle", t("Constant-time comparison"), "BSD-3-Clause", "https://github.com/dalek-cryptography/subtle"),
                credit("SQLite", t("Vault storage"), t("Public domain"), "https://sqlite.org/copyright.html"),
                credit("rusqlite", t("SQLite for Rust"), "MIT", "https://github.com/rusqlite/rusqlite"),
                credit("Serde", t("Data formats"), "MIT OR Apache-2.0", "https://github.com/serde-rs/serde"),
                credit("hayro", t("PDF viewer"), "MIT OR Apache-2.0", "https://github.com/LaurenzV/hayro"),
                credit("region", t("Locks memory pages"), "MIT", "https://github.com/darfink/region-rs"),
                credit("flate2", t("Compression"), "MIT OR Apache-2.0", "https://github.com/rust-lang/flate2-rs"),
                credit("rust-bip39", "", "CC0-1.0", "https://github.com/rust-bitcoin/rust-bip39"),
            ],
        ),
        (
            t("Fonts"),
            vec![credit(
                "Geist · Vercel",
                t("Interface and monospace fonts"),
                "OFL-1.1",
                "https://github.com/vercel/geist-font",
            )],
        ),
        (
            t("Services"),
            vec![
                credit("Google Drive", t("Sync to your Google Drive (optional)"), t("Service"), "https://developers.google.com/drive"),
                credit("iCloud", t("Sync through iCloud (optional)"), t("Service"), "https://developer.apple.com/icloud/cloudkit/"),
                credit("XposedOrNot", t("Breach check for email addresses (optional)"), t("Service"), "https://xposedornot.com"),
            ],
        ),
    ]
}

fn heading(text: &'static str, first: bool) -> gpui::Div {
    div()
        .when(!first, |heading| heading.mt(px(10.)).pt(px(12.)).border_t_1().border_color(theme::edge()))
        .mb(px(4.))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(DIM))
        .child(text)
}

/// A project: its name and what it is for, its license, and the whole row opens its page.
fn link_row(
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    license: impl Into<SharedString>,
    url: impl Into<String>,
    height: Option<f32>,
) -> AnyElement {
    let (url, detail) = (url.into(), detail.into());
    theme::tabbable(div().id(id.into()))
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(8.))
        // A scrolling list wants every row the same height; elsewhere the row is as tall as its text.
        .map(|row| match height {
            // `w_full`: a row of the scrolling list is only as wide as its text otherwise, and the license sits beside the name.
            Some(height) => row.h(px(height)).w_full(),
            None => row.py(px(5.)),
        })
        .rounded(px(7.))
        .cursor_pointer()
        .hover(|style| style.bg(theme::hover()))
        .on_click(move |_, _, cx| cx.open_url(&url))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(TEXT)).truncate().child(name.into()))
                .when(!detail.is_empty(), |text| {
                    text.child(div().text_size(px(11.)).text_color(rgb(MUTE)).truncate().child(detail))
                }),
        )
        .child(div().flex_shrink_0().child(theme::chip(license, "File", false)))
        .into_any_element()
}

impl VaultView {
    pub(super) fn render_credits(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut thanks = div().flex().flex_col();
        for (index, (title, credits)) in groups().into_iter().enumerate() {
            thanks = thanks.child(heading(title, index == 0)).children(credits.into_iter().enumerate().map(|(row, credit)| {
                link_row(format!("credit-{index}-{row}"), credit.name, credit.detail, credit.license, credit.url, None)
            }));
        }
        thanks = thanks
            .child(heading(t("Artwork"), false))
            .child(
                div()
                    .px(px(8.))
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .text_color(rgb(MUTE))
                    .child(t("The Keycove icons, logo and background pictures were made for Keycove.")),
            );
        let credits = section(
            "Sparkle",
            t("Credits"),
            t("Keycove is built on open-source work. Each project is used under its own license; click one to open its page."),
            thanks.into_any_element(),
        );

        let all = packages();
        let open = self.settings_page.credits_open;
        let mut licenses = div().flex().flex_wrap().gap(px(6.));
        for (index, (id, count)) in license_counts().iter().enumerate() {
            let url = format!("https://spdx.org/licenses/{id}.html");
            licenses = licenses.child(
                div()
                    .id(SharedString::from(format!("license-{index}")))
                    .cursor_pointer()
                    .on_click(move |_, _, cx| cx.open_url(&url))
                    .child(theme::chip(format!("{id} · {count}"), "License", false)),
            );
        }
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(heading(t("Licenses"), true))
            .child(licenses);
        body = body.child(div().flex().child(
            theme::secondary_button("credits-toggle")
                .child(if open { t("Hide the list").to_owned() } else { tr!("Show all {count} projects", count = all.len()) })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings_page.credits_open = !this.settings_page.credits_open;
                    cx.notify();
                })),
        ));
        if open {
            // A box of its own, as tall as it is, with its own bar: the list is long, and only the rows in view are drawn.
            let scroll = self.settings_page.credits_scroll.clone();
            let rows = gpui::uniform_list("credits-rows", all.len(), move |range, _, _| {
                range
                    .map(|index| {
                        let package = &packages()[index];
                        link_row(format!("package-{index}"), package.name.clone(), package.detail(), package.badge(), package.url.clone(), Some(ROW))
                    })
                    .collect::<Vec<_>>()
            })
            .track_scroll(scroll.clone())
            .size_full()
            .pr(px(12.));
            body = body.child(
                div()
                    .relative()
                    .h(px(ROW * 7.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme::edge())
                    .child(rows)
                    .child(div().absolute().top_0().left_0().right_0().bottom_0().child(Scrollbar::vertical(&scroll))),
            );
        }
        let licenses = section(
            "License",
            t("Open-source licenses"),
            t("What Keycove is built from, each under its own license. Click a license to read it, or a project to open its page."),
            body.into_any_element(),
        );
        div().flex().flex_col().gap(px(14.)).child(credits).child(licenses).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_names_out_of_a_license_expression() {
        assert_eq!(license_ids("MIT OR Apache-2.0"), ["MIT", "Apache-2.0"]);
        assert_eq!(license_ids("(MIT OR Apache-2.0) AND Unicode-3.0"), ["MIT", "Apache-2.0", "Unicode-3.0"]);
        assert_eq!(license_ids("MIT/Apache-2.0"), ["MIT", "Apache-2.0"]);
        assert_eq!(license_ids("Apache-2.0 WITH LLVM-exception OR MIT"), ["Apache-2.0", "MIT"]);
    }

    #[test]
    fn a_long_license_is_a_count_in_the_badge_and_whole_under_the_name() {
        let package = packages().iter().find(|package| package.name == "aws-lc-sys").expect("aws-lc-sys is in the build");
        assert!(package.license.chars().count() > LONG_LICENSE);
        assert_eq!(package.badge(), format!("{} licenses", license_ids(&package.license).len()));
        assert!(package.detail().contains(&package.license));
        let short = packages().iter().find(|package| package.name == "serde").unwrap();
        assert_eq!(short.badge(), short.license);
    }

    #[test]
    fn the_package_list_is_there() {
        let all = packages();
        assert!(all.len() > 100, "assets/credits.json is empty: run scripts/credits.py");
        assert!(all.iter().all(|package| !package.license.is_empty() && package.url.starts_with("https://")));
        assert!(all.iter().any(|package| package.name == "gpui"));
    }
}
