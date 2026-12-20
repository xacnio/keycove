//! A Wi-Fi network as the QR code phones join from their camera. It holds the password, so it
//! stays folded like one and folds itself again after a while.

use keycove_i18n::t;
use super::{VaultView, row};
use crate::theme::{self, DIM, MUTE, icon, px};
use gpui::prelude::*;
use gpui::{AnyElement, Bounds, Context, SharedString, canvas, div, fill, point, size};
use crate::theme::rgb;
use qrcode::{Color, QrCode};
use std::time::Instant;

const KEY: &str = "wifi-qr";

impl VaultView {
    /// The Wi-Fi row of `keycove_core::detail::rows`: its value is the text the code holds
    /// (`keycove_core::kinds::wifi_qr_text`).
    pub(super) fn wifi_qr_row(&self, payload: &str, cx: &mut Context<Self>) -> AnyElement {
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
            return row(t("QR code"), hint, vec![toggle]);
        }
        let code = qr(payload).map_or_else(
            || div().text_size(px(12.)).text_color(rgb(theme::WARN)).child(t("Couldn’t generate a QR code for this network.")).into_any_element(),
            |code| {
                // A light margin all around: cameras look for it.
                div().flex().child(div().p(px(14.)).rounded(px(10.)).bg(gpui::white()).child(code)).into_any_element()
            },
        );
        row(t("QR code"), div().flex().flex_col().gap(px(8.)).child(code).child(hint), vec![toggle])
    }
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
