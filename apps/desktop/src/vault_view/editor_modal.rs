//! The item form as a window over the vault: what is typed in it stays while the list behind is
//! out of reach, and closing it with changes asks first. Only its own buttons and Esc close it: a
//! click outside may be meant for one of its menus.

use super::VaultView;
use crate::theme::{self, px, DANGER, DIM, icon};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, MouseButton, div, relative, rgb, rgba};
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
            .flex()
            .flex_col()
            .rounded(px(14.))
            .overflow_hidden()
            .bg(rgb(theme::PANEL))
            .border_1()
            .border_color(theme::edge())
            .shadow(theme::popover_shadow())
            .child(editor);
        let ask = self.discard_ask.then(|| self.render_discard_ask(cx));
        Some(
            div()
                .id("editor-modal")
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x0000008c))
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
                .child(crate::motion::enter(dialog, gpui::ElementId::Name(format!("editor-{}", key.0).into()), 10.))
                .children(ask)
                .into_any_element(),
        )
    }

    /// "Discard your changes?" over the form.
    fn render_discard_ask(&self, cx: &mut Context<Self>) -> AnyElement {
        let dialog = div()
            .w(px(380.))
            .rounded(px(12.))
            .p(px(22.))
            .bg(rgb(theme::PANEL))
            .border_1()
            .border_color(theme::edge())
            .shadow(theme::popover_shadow())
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
                        theme::secondary_button("discard-yes")
                            .flex_1()
                            .h(px(36.))
                            .justify_center()
                            .bg(theme::alpha(DANGER, 0.16))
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
            .bg(rgba(0x00000066))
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

/// The form's entity number, for its window's entrance animation.
struct SharedKey(u64);
