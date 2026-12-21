// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Custom fields in the detail view, drawn by kind (secret, multiline, address).

use keycove_i18n::tr;
use super::{VaultView, dots, row};
use crate::theme::{DIM, MUTE, icon_button, px};
use gpui::prelude::*;
use gpui::{AnyElement, Context, SharedString, div};
use crate::theme::rgb;
use keycove_core::detail::Row;
use std::time::Instant;

impl VaultView {
    pub(super) fn custom_row(&self, item: &Row, cx: &mut Context<Self>) -> AnyElement {
        // Secret blocks stay folded; everything else draws as a plain value.
        if item.style != "secret_block" {
            return self.field_row(item, cx);
        }
        let key = SharedString::from(item.key.clone());
        let revealed = self.revealed.as_ref().is_some_and(|(shown, _)| *shown == key);
        let lines = item.value.lines().count();
        let shown = if revealed {
            div().flex().flex_col().children(item.value.lines().map(|line| div().min_h(px(18.)).child(line.to_owned()))).into_any_element()
        } else {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(dots(8))
                .when(lines > 1, |line| line.child(div().text_size(px(11.5)).text_color(rgb(MUTE)).child(tr!("{lines} {lines|line|lines}", lines))))
                .into_any_element()
        };
        let reveal = icon_button(SharedString::from(format!("reveal-{key}")), if revealed { "EyeOff" } else { "Eye" }, DIM)
            .on_click(cx.listener({
                let key = key.clone();
                move |this, _, _, cx| {
                    this.revealed = if revealed { None } else { Some((key.clone(), Instant::now())) };
                    cx.notify();
                }
            }))
            .into_any_element();
        row(&item.label, shown, vec![reveal, self.copy_button(item, &item.label, cx)])
    }
}
