//! A certificate's detail view beyond its rows from `keycove_core::detail` (names, issuer,
//! validity, fingerprint): whether it is still valid and whether its key fits, read from the PEM
//! each time it is shown.

use keycove_i18n::t;
use super::{VaultView, row};
use crate::theme::{self, DIM, MUTE, icon, px};
use gpui::prelude::*;
use gpui::{AnyElement, Context, SharedString, div};
use crate::theme::rgb;
use keycove_cert::{KeyCheck, Validity};
use keycove_core::detail::Row;
use keycove_core::model::Details;

impl VaultView {
    /// The certificate's state, which heads its rows from `keycove_core::detail`: whether it is
    /// still valid, whether its key fits, its key type and whether it signed itself.
    pub(super) fn cert_status_row(&self, details: &Details) -> Option<AnyElement> {
        let cert = keycove_cert::read(details.value("certificate")).ok()?.into_iter().next()?;
        let now = keycove_core::now_ms() / 1000;
        let mut chips = vec![validity_chip(keycove_cert::validity(cert.not_before, cert.not_after, now))];
        let key = details.value("private_key");
        if !key.is_empty() {
            let password = details.password.as_ref().map(|password| password.expose()).unwrap_or_default();
            // The words every app shows (`KeyCheck::label`); the look is the desktop's.
            let check = keycove_cert::check_key(&cert, key, password);
            let (glyph, color) = match check {
                KeyCheck::Matches => ("Check", theme::SUCCESS),
                KeyCheck::Mismatch => ("Shield", theme::DANGER),
                KeyCheck::NeedsPassword | KeyCheck::WrongPassword => ("Lock", theme::WARN),
                KeyCheck::Unreadable => ("Key", MUTE),
            };
            chips.push(status_chip(check.label(), glyph, color));
        }
        chips.push(theme::chip(cert.key_type.clone(), "Key", false).into_any_element());
        if cert.self_signed {
            chips.push(theme::chip(t("Self-signed"), "Shield", false).into_any_element());
        }
        Some(row(t("Status"), div().flex().flex_wrap().gap(px(6.)).children(chips), Vec::new()))
    }

    /// The PEM fields: a line each saying what is in them (`Row::display`), not the base64
    /// itself. The certificate also copies and saves with its chain (`fullchain.pem`).
    pub(super) fn cert_pem_row(&self, item: &Row, cx: &mut Context<Self>) -> AnyElement {
        let mut actions = vec![self.copy_button(item, &item.label, cx)];
        if let Some(name) = item.save_as.clone() {
            actions.insert(0, self.save_button("fullchain", name, cx));
            actions.insert(
                0,
                theme::secondary_button("copy-fullchain")
                    .h(px(28.))
                    .child(icon("Copy", DIM, 12.))
                    .child(t("Full chain"))
                    .on_click(cx.listener(|this, _, _, cx| this.copy_value("fullchain", t("Certificate and chain"), cx)))
                    .into_any_element(),
            );
        }
        row(&item.label, div().text_size(px(12.5)).text_color(rgb(DIM)).child(item.display.clone()), actions)
    }
}

/// The certificate and its chain together, as servers take them (`fullchain.pem`).
pub(super) fn fullchain(details: &Details) -> String {
    keycove_cert::fullchain(details.value("certificate"), details.value("chain"))
}

/// The validity in the words every app shows (`Validity::label`).
fn validity_chip(validity: Validity) -> AnyElement {
    let (glyph, color) = match validity {
        Validity::Valid { .. } => ("Check", theme::SUCCESS),
        Validity::Soon { .. } | Validity::NotYet => ("Clock", theme::WARN),
        Validity::Expired { .. } => ("Clock", theme::DANGER),
    };
    status_chip(validity.label(), glyph, color)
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
