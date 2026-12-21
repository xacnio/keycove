// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Lock screen. Nothing of the vault is drawn behind: the app is sketched in blurred shapes.

use crate::theme::{self, px};
use gpui::prelude::*;
use gpui::{AnyElement, BoxShadow, Hsla, div, linear_color_stop, linear_gradient, point};

const BLUR: f32 = 14.;

/// Edgeless shape drawn as a Gaussian-blurred shadow.
trait Haze {
    fn haze(self, color: Hsla, blur: f32) -> Self;
}

impl Haze for gpui::Div {
    fn haze(self, color: Hsla, blur: f32) -> Self {
        self.shadow(vec![BoxShadow {
            color,
            offset: point(px(0.), px(0.)),
            blur_radius: px(blur),
            spread_radius: px(0.),
        }])
    }
}

/// Matches `vault_view`'s sidebar width.
const SIDEBAR: f32 = 248.;
const LIST: f32 = 320.;

fn bar(width: f32, height: f32, strength: f32) -> gpui::Div {
    div().w(px(width)).h(px(height)).rounded(px(height / 2.)).haze(theme::ink(strength * 4.5), BLUR * 0.6)
}

fn ghost_row(index: usize) -> gpui::Div {
    let widths = [(150., 96.), (118., 132.), (164., 84.), (102., 120.), (138., 100.), (126., 142.)];
    let (title, line) = widths[index % widths.len()];
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(10.))
        .h(px(54.))
        .child(div().size(px(32.)).rounded(px(9.)).haze(theme::alpha(theme::accent(), 0.75), BLUR))
        .child(div().flex().flex_col().gap(px(7.)).child(bar(title, 9., 0.075)).child(bar(line, 7., 0.045)))
}

fn ghost_app() -> AnyElement {
    let sidebar = div()
        .w(px(SIDEBAR - 12.))
        .m(px(12.))
        .rounded(px(20.))
        .haze(theme::ink(0.11), BLUR * 2.)
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(14.))
        .children([150., 92., 120., 104., 134., 88., 112.].into_iter().enumerate().map(|(index, width)| {
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .h(px(30.))
                .px(px(8.))
                .rounded(px(9.))
                .when(index == 0, |row| row.haze(theme::alpha(theme::accent(), 0.55), BLUR))
                .child(div().size(px(14.)).rounded(px(4.)).haze(theme::ink(0.3), BLUR * 0.6))
                .child(bar(width * 0.8, 8., 0.07))
        }));
    let list = div()
        .w(px(LIST))
        .my(px(12.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(div().h(px(36.)).mx(px(8.)).mb(px(8.)).rounded(px(10.)).haze(theme::ink(0.18), BLUR))
        .children((0..9).map(ghost_row));
    let detail = div()
        .flex_1()
        .m(px(12.))
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .child(div().size(px(48.)).rounded(px(13.)).haze(theme::alpha(theme::accent(), 0.8), BLUR))
                .child(div().flex().flex_col().gap(px(8.)).child(bar(180., 12., 0.09)).child(bar(110., 8., 0.05))),
        )
        .children([3, 2].into_iter().map(|rows| {
            div()
                .rounded(px(12.))
                .haze(theme::ink(0.13), BLUR * 1.5)
                .p(px(16.))
                .flex()
                .flex_col()
                .gap(px(18.))
                .children((0..rows).map(|row| div().flex().flex_col().gap(px(7.)).child(bar(64., 7., 0.05)).child(bar(150. + 30. * row as f32, 9., 0.075))))
        }));
    div()
        .absolute()
        .inset_0()
        .flex()
        .child(sidebar)
        .child(list)
        .child(detail)
        .into_any_element()
}

pub(crate) fn backdrop() -> AnyElement {
    let veil = div().absolute().inset_0().bg(linear_gradient(
        180.,
        linear_color_stop(theme::alpha(theme::BG, 0.32), 0.),
        linear_color_stop(theme::alpha(theme::BG, 0.52), 1.),
    ));
    div()
        .absolute()
        .inset_0()
        .child(div().absolute().inset_0().top(px(40.)).child(ghost_app()))
        .child(veil)
        .into_any_element()
}

pub(super) fn lock_screen(card: AnyElement) -> AnyElement {
    let pane = div()
        .px(px(36.))
        .pt(px(34.))
        .rounded(px(24.))
        .bg(linear_gradient(
            180.,
            linear_color_stop(theme::sheen(0.075), 0.),
            linear_color_stop(theme::sheen(0.035), 1.),
        ))
        .border_1()
        .border_color(theme::ink(0.12))
        .shadow(theme::popover_shadow())
        .child(card);
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(crate::motion::enter(pane, "lock-pane", 14.))
        .into_any_element()
}
