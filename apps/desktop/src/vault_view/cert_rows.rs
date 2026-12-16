//! A certificate's detail view: whether it is still valid, whether its key fits, the names it
//! covers and who issued it, read from the PEM each time it is shown.

use keycove_i18n::{t, tr};
use super::{VaultView, row};
use crate::theme::{self, DIM, MONO, MUTE, icon, icon_button, px};
use gpui::prelude::*;
use gpui::{AnyElement, Context, SharedString, div, rgb};
use keycove_cert::{CertInfo, KeyCheck, Validity};
use keycove_core::model::Details;

impl VaultView {
    /// The rows that head a certificate, before its stored values.
    pub(super) fn cert_rows(&self, details: &Details, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pem = details.value("certificate");
        if pem.is_empty() {
            return Vec::new();
        }
        let cert = match keycove_cert::read(pem) {
            Ok(certs) => certs.into_iter().next(),
            Err(error) => {
                return vec![row(t("Status"), warning(error.to_string(), theme::WARN), Vec::new())];
            }
        };
        let Some(cert) = cert else {
            return Vec::new();
        };
        let now = keycove_core::now_ms() / 1000;
        let mut chips = vec![validity_chip(keycove_cert::validity(cert.not_before, cert.not_after, now))];
        let key = details.value("private_key");
        if !key.is_empty() {
            let password = details.password.as_ref().map(|password| password.expose()).unwrap_or_default();
            chips.push(match keycove_cert::check_key(&cert, key, password) {
                KeyCheck::Matches => status_chip(t("Key matches"), "Check", theme::SUCCESS),
                KeyCheck::Mismatch => status_chip(t("Key doesn’t match this certificate"), "Shield", theme::DANGER),
                KeyCheck::NeedsPassword | KeyCheck::WrongPassword => {
                    status_chip(t("Encrypted key · Password missing"), "Lock", theme::WARN)
                }
                KeyCheck::Unreadable => status_chip(t("Couldn’t read key type"), "Key", MUTE),
            });
        }
        chips.push(theme::chip(cert.key_type.clone(), "Key", false).into_any_element());
        if cert.self_signed {
            chips.push(theme::chip(t("Self-signed"), "Shield", false).into_any_element());
        }
        let mut rows = vec![row(t("Status"), div().flex().flex_wrap().gap(px(6.)).children(chips), Vec::new())];
        rows.push(self.names_row(&cert, cx));
        rows.push(row(t("Issued by"), div().child(cert.issuer.clone()), Vec::new()));
        rows.push(row(
            t("Validity"),
            div().child(format!("{} – {}", date(cert.not_before), date(cert.not_after))),
            Vec::new(),
        ));
        let fingerprint = cert.fingerprint.clone();
        rows.push(row(
            t("SHA-256 fingerprint"),
            div().font_family(MONO).text_size(px(11.5)).text_color(rgb(DIM)).child(cert.fingerprint.clone()),
            vec![self.copy_text_button("copy-cert-fingerprint", fingerprint, t("Fingerprint"), cx)],
        ));
        rows
    }

    /// The PEM fields: a line each saying what is in them, not the base64 itself.
    pub(super) fn cert_pem_row(&self, key: &'static str, label: &'static str, pem: &str, cx: &mut Context<Self>) -> AnyElement {
        let names: Vec<String> = keycove_cert::read(pem)
            .map(|certs| certs.iter().map(|cert| cert.subject.clone()).collect())
            .unwrap_or_default();
        let summary = match (key, names.len()) {
            ("chain", 0) => t("Couldn’t read").to_owned(),
            ("chain", _) => names.join(" → "),
            _ => tr!("PEM · {lines} {lines|line|lines}", lines = pem.lines().count()),
        };
        let mut actions = vec![self.copy_button(SharedString::from(format!("value-{key}")), label, cx)];
        if key == "certificate" {
            actions.insert(0, self.save_button("fullchain", "fullchain.pem".to_owned(), cx));
            actions.insert(
                0,
                theme::secondary_button("copy-fullchain")
                    .h(px(28.))
                    .child(icon("Copy", DIM, 12.))
                    .child(t("Full chain"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(text) = this.secret_text("value-fullchain") {
                            this.copy(text.expose(), t("Certificate and chain"), cx);
                        }
                    }))
                    .into_any_element(),
            );
        }
        row(label, div().text_size(px(12.5)).text_color(rgb(DIM)).child(summary), actions)
    }

    /// The names the certificate is for, each copied by itself.
    fn names_row(&self, cert: &CertInfo, cx: &mut Context<Self>) -> AnyElement {
        let names = cert.names();
        let lines = div().flex().flex_col().mt(px(2.)).children(names.into_iter().enumerate().map(|(index, name)| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .min_h(px(30.))
                .child(div().flex_1().min_w_0().font_family(MONO).text_size(px(12.5)).child(name.clone()))
                .child(self.copy_text_button(SharedString::from(format!("copy-cert-name-{index}")), name, t("Domain"), cx))
        }));
        div()
            .px(px(14.))
            .py(px(8.))
            .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(t("Domains")))
            .child(lines)
            .into_any_element()
    }

    /// Copies a text that is not secret (a name, a fingerprint).
    fn copy_text_button(&self, id: impl Into<SharedString>, text: String, what: &'static str, cx: &mut Context<Self>) -> AnyElement {
        icon_button(id, "Copy", DIM)
            .on_click(cx.listener(move |this, _, _, cx| this.copy(&text, what, cx)))
            .into_any_element()
    }
}

/// The certificate and its chain together, as servers take them (`fullchain.pem`).
pub(super) fn fullchain(details: &Details) -> String {
    let (cert, chain) = (details.value("certificate").trim(), details.value("chain").trim());
    if chain.is_empty() { format!("{cert}\n") } else { format!("{cert}\n{chain}\n") }
}

fn validity_chip(validity: Validity) -> AnyElement {
    match validity {
        Validity::Valid { days_left } => status_chip(tr!("Valid · {days_left} {days_left|day|days} left", days_left), "Check", theme::SUCCESS),
        Validity::Soon { days_left: 0 } => status_chip(t("Expires today"), "Clock", theme::WARN),
        Validity::Soon { days_left } => status_chip(tr!("Expires in {days_left} {days_left|day|days}", days_left), "Clock", theme::WARN),
        Validity::Expired { days_ago: 0 } => status_chip(t("Expired today"), "Clock", theme::DANGER),
        Validity::Expired { days_ago } => status_chip(tr!("Expired {days_ago} {days_ago|day|days} ago", days_ago), "Clock", theme::DANGER),
        Validity::NotYet => status_chip(t("Not valid yet"), "Clock", theme::WARN),
    }
}

fn status_chip(text: impl Into<SharedString>, glyph: &str, color: u32) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .h(px(22.))
        .px(px(8.))
        .rounded(px(6.))
        .bg(theme::alpha(color, 0.12))
        .border_1()
        .border_color(theme::alpha(color, 0.35))
        .text_size(px(11.))
        .text_color(rgb(color))
        .child(icon(glyph, color, 11.))
        .child(text.into())
        .into_any_element()
}

fn warning(text: String, color: u32) -> impl IntoElement {
    div().text_size(px(12.5)).text_color(rgb(color)).child(text)
}

/// Certificate date in the selected language, from Unix seconds (UTC).
fn date(seconds: i64) -> String {
    let iso = super::backup_page::date_of(seconds * 1000);
    let mut parts = iso.split('-');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(year), Some(month), Some(day)) => tr!("{year}-{month}-{day}", day, month, year),
        _ => iso,
    }
}
