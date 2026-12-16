//! The person's own fields in the detail view, each shown as its kind asks: hidden ones behind
//! dots, several lines as a block, an address with a button that opens it.

use keycove_i18n::tr;
use super::{VaultView, dots, row, spelled, with_scheme};
use crate::theme::{DIM, LINK, MUTE, icon_button, px};
use gpui::prelude::*;
use gpui::{AnyElement, Context, SharedString, div, rgb};
use keycove_core::model::{CustomField, FieldKind};
use std::time::Instant;

impl VaultView {
    pub(super) fn custom_row(&self, index: usize, field: &CustomField, cx: &mut Context<Self>) -> AnyElement {
        let key = SharedString::from(format!("field-{index}"));
        let kind = field.kind;
        let revealed = self.revealed.as_ref().is_some_and(|(shown, _)| *shown == key);
        let text = field.value.expose();
        let lines = text.lines().count();
        let shown = if kind.hidden() && !revealed {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(dots(if kind.multiline() { 8 } else { field.value.len() }))
                .when(kind.multiline() && lines > 1, |line| {
                    line.child(div().text_size(px(11.5)).text_color(rgb(MUTE)).child(tr!("{lines} {lines|line|lines}", lines)))
                })
                .into_any_element()
        } else if kind.multiline() {
            div().flex().flex_col().children(text.lines().map(|line| div().min_h(px(18.)).child(line.to_owned()))).into_any_element()
        } else if kind.hidden() {
            spelled(text).into_any_element()
        } else if matches!(kind, FieldKind::Url | FieldKind::Email) {
            div().text_color(rgb(LINK)).child(text.to_owned()).into_any_element()
        } else {
            div().child(text.to_owned()).into_any_element()
        };
        let mut actions = Vec::new();
        if kind.hidden() {
            actions.push(
                icon_button(SharedString::from(format!("reveal-{key}")), if revealed { "EyeOff" } else { "Eye" }, DIM)
                    .on_click(cx.listener({
                        let key = key.clone();
                        move |this, _, _, cx| {
                            this.revealed = if revealed { None } else { Some((key.clone(), Instant::now())) };
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
            );
        }
        // Opening reads the value again at click time, like copying.
        if matches!(kind, FieldKind::Url | FieldKind::Email) {
            actions.push(
                icon_button(SharedString::from(format!("open-{key}")), if kind == FieldKind::Email { "Mail" } else { "ExternalLink" }, DIM)
                    .on_click(cx.listener({
                        let key = key.clone();
                        move |this, _, _, cx| {
                            if let Some(text) = this.secret_text(&key) {
                                let target = if kind == FieldKind::Email {
                                    format!("mailto:{}", text.expose().trim())
                                } else {
                                    with_scheme(text.expose().trim())
                                };
                                cx.open_url(&target);
                            }
                        }
                    }))
                    .into_any_element(),
            );
        }
        let label = field.name.clone();
        actions.push(
            icon_button(SharedString::from(format!("copy-{key}")), "Copy", DIM)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(text) = this.secret_text(&key) {
                        this.copy(text.expose(), &label, cx);
                    }
                }))
                .into_any_element(),
        );
        row(&field.name, shown, actions)
    }
}
