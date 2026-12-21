// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! One-time code with a smooth countdown. Own view, so it redraws every frame without
//! redrawing the vault view, which ticks once a second.

use super::{MONO, countdown_ring};
use crate::theme::{self, accent, accent_text, px, MUTE, TEXT, WARN};
use gpui::prelude::*;
use gpui::{Context, FontWeight, Window, div, relative};
use crate::theme::rgb;
use keycove_i18n::tr;
use keycove_core::totp::{Totp, group_code};

#[derive(Clone, Copy, PartialEq)]
pub enum LiveStyle {
    Detail,
    Card,
}

pub struct LiveCode {
    totp: Totp,
    style: LiveStyle,
    /// Period of the shown code, the code, and the next one.
    cached: Option<(u64, String, String)>,
}

impl LiveCode {
    pub fn new(totp: Totp, style: LiveStyle) -> Self {
        Self { totp, style, cached: None }
    }

    /// Same secret again (sync or an edit may have changed it).
    pub fn set(&mut self, totp: &Totp) {
        if self.totp != *totp {
            self.totp = copy(totp);
            self.cached = None;
        }
    }

    fn codes(&mut self, now: u64) -> (String, String) {
        let period = u64::from(self.totp.period.max(1));
        let step = now / period;
        if self.cached.as_ref().is_none_or(|(at, _, _)| *at != step) {
            let code = self.totp.code_at(now).map(|code| group_code(&code)).unwrap_or_else(|_| "--- ---".into());
            let next = self.totp.code_at(now + period).map(|code| group_code(&code)).unwrap_or_default();
            self.cached = Some((step, code, next));
        }
        let (_, code, next) = self.cached.as_ref().expect("just set");
        (code.clone(), next.clone())
    }
}

pub fn copy(totp: &Totp) -> Totp {
    Totp {
        secret: totp.secret.try_clone(),
        algorithm: totp.algorithm,
        digits: totp.digits,
        period: totp.period,
        issuer: totp.issuer.clone(),
        account: totp.account.clone(),
    }
}

/// Unix time in fractional seconds.
fn now_exact() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0., |elapsed| elapsed.as_secs_f64())
}

impl Render for LiveCode {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        window.request_animation_frame();
        let exact = now_exact();
        let now = exact as u64;
        let period = f64::from(self.totp.period.max(1));
        let left_exact = period - exact.rem_euclid(period);
        let fraction = (left_exact / period) as f32;
        let left = left_exact.ceil() as u32;
        let low = left <= 5;
        let (code, next) = self.codes(now);
        match self.style {
            LiveStyle::Detail => div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(countdown_ring(fraction, left, low, 26.))
                .child(
                    div()
                        .font_family(MONO)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(22.))
                        .text_color(rgb(if low { WARN } else { accent_text() }))
                        .child(code),
                )
                .when(low, |row| {
                    row.child(div().font_family(MONO).text_size(px(11.)).text_color(rgb(MUTE)).child(tr!("Next {code}", code = next)))
                })
                .into_any_element(),
            LiveStyle::Card => div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .mt(px(12.))
                        .flex()
                        .items_end()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            div()
                                .font_family(MONO)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(24.))
                                .whitespace_nowrap()
                                .text_color(rgb(if low { WARN } else { TEXT }))
                                .child(code),
                        )
                        .child(
                            div()
                                .mb(px(5.))
                                .flex_shrink_0()
                                .font_family(MONO)
                                .text_size(px(11.))
                                .text_color(rgb(if low { WARN } else { MUTE }))
                                .child(format!("{left}s")),
                        ),
                )
                .child(
                    div()
                        .h(px(16.))
                        .font_family(MONO)
                        .text_size(px(10.5))
                        .text_color(rgb(MUTE))
                        .when(low, |line| line.child(tr!("next {next}", next))),
                )
                .child(
                    // Inside the padding: GPUI clips children to the box, not to its rounded corners.
                    div()
                        .mt(px(4.))
                        .mb(px(14.))
                        .h(px(3.))
                        .rounded_full()
                        .bg(rgb(theme::LINE))
                        .child(div().h_full().w(relative(fraction)).rounded_full().bg(rgb(if low { WARN } else { accent() }))),
                )
                .into_any_element(),
        }
    }
}
