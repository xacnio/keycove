//! A Wi-Fi network as the QR code phones join from their camera. It holds the password, so it
//! stays folded like one and folds itself again after a while.

use keycove_i18n::t;
use super::{VaultView, row};
use crate::theme::{self, DIM, MUTE, icon, px};
use gpui::prelude::*;
use gpui::{AnyElement, Bounds, Context, SharedString, canvas, div, fill, point, rgb, size};
use keycove_core::model::Details;
use qrcode::{Color, QrCode};
use std::time::Instant;
use zeroize::Zeroizing;

const KEY: &str = "wifi-qr";

impl VaultView {
    pub(super) fn wifi_qr_row(&self, details: &Details, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ssid = details.value("ssid");
        if ssid.is_empty() {
            return None;
        }
        let revealed = self.revealed.as_ref().is_some_and(|(shown, _)| shown.as_ref() == KEY);
        let toggle = theme::secondary_button(SharedString::from("reveal-wifi-qr"))
            .h(px(28.))
            .child(icon(if revealed { "EyeOff" } else { "Scan" }, DIM, 13.))
            .child(if revealed { t("Hide") } else { t("Show QR code") })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.revealed = if revealed { None } else { Some((KEY.into(), Instant::now())) };
                cx.notify();
            }))
            .into_any_element();
        let hint = div().text_size(px(12.)).text_color(rgb(MUTE)).child(t("Scan with your phone’s camera to join the network without entering the password."));
        if !revealed {
            return Some(row(t("QR code"), hint, vec![toggle]));
        }
        let password = details.password.as_ref().map(|password| password.expose()).unwrap_or_default();
        let payload = wifi_payload(ssid, password, details.value("security"), details.value("hidden") == "yes");
        let code = qr(&payload).map_or_else(
            || div().text_size(px(12.)).text_color(rgb(theme::WARN)).child(t("Couldn’t generate a QR code for this network.")).into_any_element(),
            |code| {
                // A light margin all around: cameras look for it.
                div().flex().child(div().p(px(14.)).rounded(px(10.)).bg(gpui::white()).child(code)).into_any_element()
            },
        );
        Some(row(t("QR code"), div().flex().flex_col().gap(px(8.)).child(code).child(hint), vec![toggle]))
    }
}

/// The text phones read from a Wi-Fi QR code; `\ ; , : "` are escaped as the format asks.
fn wifi_payload(ssid: &str, password: &str, security: &str, hidden: bool) -> Zeroizing<String> {
    fn escape(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            if matches!(c, '\\' | ';' | ',' | ':' | '"') {
                out.push('\\');
            }
            out.push(c);
        }
        out
    }
    let open = security == "open" || password.is_empty();
    let kind = match security {
        _ if open => "nopass",
        "wep" => "WEP",
        _ => "WPA",
    };
    let mut payload = Zeroizing::new(format!("WIFI:T:{kind};S:{};", escape(ssid)));
    if !open {
        let password = Zeroizing::new(escape(password));
        payload.push_str("P:");
        payload.push_str(&password);
        payload.push(';');
    }
    if hidden {
        payload.push_str("H:true;");
    }
    payload.push(';');
    payload
}

/// The code drawn square by square, each square a whole number of pixels so no seams show.
fn qr(text: &str) -> Option<impl IntoElement> {
    let code = QrCode::new(text.as_bytes()).ok()?;
    let width = code.width();
    let dark: Vec<bool> = code.to_colors().into_iter().map(|color| color == Color::Dark).collect();
    let module = (200 / width).max(3) as f32;
    let side = module * width as f32;
    Some(
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                for y in 0..width {
                    // A run of dark squares is drawn as one bar.
                    let mut x = 0;
                    while x < width {
                        if !dark[y * width + x] {
                            x += 1;
                            continue;
                        }
                        let start = x;
                        while x < width && dark[y * width + x] {
                            x += 1;
                        }
                        let origin = bounds.origin + point(gpui::px(start as f32 * module), gpui::px(y as f32 * module));
                        let extent = size(gpui::px((x - start) as f32 * module), gpui::px(module));
                        window.paint_quad(fill(Bounds::new(origin, extent), gpui::black()));
                    }
                }
            },
        )
        .w(gpui::px(side))
        .h(gpui::px(side)),
    )
}

#[cfg(test)]
mod tests {
    use super::wifi_payload;

    #[test]
    fn makes_the_text_phones_read() {
        assert_eq!(wifi_payload("Ev", "parola123", "wpa", false).as_str(), "WIFI:T:WPA;S:Ev;P:parola123;;");
        assert_eq!(wifi_payload("Kafe", "", "open", false).as_str(), "WIFI:T:nopass;S:Kafe;;");
        assert_eq!(wifi_payload("Eski", "abcde", "wep", true).as_str(), "WIFI:T:WEP;S:Eski;P:abcde;H:true;;");
        // The format's own characters are escaped.
        assert_eq!(wifi_payload(r#"a;b,c"#, r#"p:q\"r"#, "wpa", false).as_str(), r#"WIFI:T:WPA;S:a\;b\,c;P:p\:q\\\"r;;"#);
    }
}
