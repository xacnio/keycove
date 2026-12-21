// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Item form as a modal. Only its buttons and Esc close it: an outside click may target one
//! of its menus.

use super::VaultView;
use crate::theme::{self, px, DANGER, DIM, icon};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, MouseButton, div, linear_color_stop, linear_gradient, relative};
use crate::theme::rgb;
use keycove_i18n::t;

impl VaultView {
    pub(super) fn render_editor_modal(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let editor = self.editor.clone()?;
        let key = SharedKey(editor.entity_id().as_u64());
        let dialog = div()
            .id("editor-dialog")
            .w(px(760.))
            .max_w(relative(0.94))
            .h(relative(0.9))
            .max_h(px(900.))
            .relative()
            .flex()
            .flex_col()
            .rounded(px(16.))
            .overflow_hidden()
            .backdrop_blur(px(PANE_BLUR))
            // No inner layers: GPUI doesn't clip children to rounded corners.
            .bg(linear_gradient(
                180.,
                linear_color_stop(theme::sheen(0.085), 0.),
                linear_color_stop(theme::sheen(0.04), 1.),
            ))
            .border_1()
            .border_color(theme::ink(0.14))
            .shadow(theme::popover_shadow())
            .child(editor);
        let ask = self.discard_ask.then(|| self.render_discard_ask(cx));
        Some(
            div()
                .id("editor-modal")
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .capture_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        cx.stop_propagation();
                        if this.discard_ask {
                            this.discard_ask = false;
                            cx.notify();
                        } else {
                            this.close_editor(false, cx);
                        }
                    }
                }))
                // Blurred vault under a dark veil, title bar included (it turns clear while open).
                .child(
                    div()
                        .absolute()
                        .top(px(-40.))
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .backdrop_blur(px(BLUR))
                        .bg(linear_gradient(
                            180.,
                            linear_color_stop(theme::alpha(theme::BG, 0.30), 0.),
                            linear_color_stop(theme::alpha(theme::BG, 0.50), 1.),
                        )),
                )
                .child(crate::motion::enter(dialog, gpui::ElementId::Name(format!("editor-{}", key.0).into()), 10.))
                .children(ask)
                .into_any_element(),
        )
    }

    fn render_discard_ask(&self, cx: &mut Context<Self>) -> AnyElement {
        let dialog = theme::float_pane()
            .w(px(380.))
            .rounded(px(12.))
            .p(px(22.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .size(px(42.))
                    .rounded(px(10.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(theme::alpha(DANGER, 0.14))
                    .child(icon("Alert", DANGER, 19.)),
            )
            .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_center().child(t("Discard your changes?")))
            .child(
                div()
                    .text_center()
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .text_color(rgb(DIM))
                    .child(t("What you typed in this form is not saved and will be lost.")),
            )
            .child(
                div()
                    .mt(px(8.))
                    .w_full()
                    .flex()
                    .gap(px(8.))
                    .child(
                        theme::secondary_button("discard-keep")
                            .flex_1()
                            .h(px(36.))
                            .justify_center()
                            .child(t("Keep editing"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.discard_ask = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        // Not `secondary_button`: its hover can't be overridden.
                        theme::tabbable(div().id("discard-yes"))
                            .flex_1()
                            .h(px(36.))
                            .rounded(px(7.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .border_1()
                            .border_color(theme::alpha(DANGER, 0.30))
                            .bg(theme::alpha(DANGER, 0.16))
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(DANGER))
                            .hover(|style| style.bg(theme::alpha(DANGER, 0.26)))
                            .child(t("Discard"))
                            .on_click(cx.listener(|this, _, _, cx| this.close_editor(true, cx))),
                    ),
            );
        div()
            .id("discard-ask")
            .absolute()
            .inset_0()
            .child(theme::veil(true))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.discard_ask = false;
                cx.notify();
            }))
            .child(crate::motion::enter(dialog, "discard-ask-dialog", 6.))
            .into_any_element()
    }
}

const BLUR: f32 = 14.;
const PANE_BLUR: f32 = 26.;

/// Form entity id, keys the window's entrance animation.
struct SharedKey(u64);
