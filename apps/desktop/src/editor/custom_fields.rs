// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! User-defined fields for any item kind.

use keycove_i18n::t;
use super::Editor;
use crate::theme::{self, accent_text, DIM, MUTE, icon, icon_button, px};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Window, div};
use crate::theme::rgb;
use gpui_component::input::{Input, InputState};
use keycove_core::editor::FieldForm;
use keycove_core::model::FieldKind;

pub(super) struct CustomRow {
    /// Stable across row removals, for element ids.
    id: usize,
    kind: FieldKind,
    name: Entity<InputState>,
    value: Entity<InputState>,
}

impl CustomRow {
    pub(super) fn fingerprint(&self, cx: &gpui::App) -> String {
        format!("{:?}\u{1f}{}\u{1f}{}", self.kind, self.name.read(cx).value(), self.value.read(cx).value())
    }
}

impl Editor {
    pub(super) fn add_custom(&mut self, kind: FieldKind, field: Option<&FieldForm>, window: &mut Window, cx: &mut Context<Self>) {
        let name = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(t("Field name"));
            if let Some(field) = field {
                state.set_value(field.name.clone(), window, cx);
            }
            state
        });
        let value = cx.new(|cx| {
            let state = InputState::new(window, cx);
            let state = if kind.multiline() { state.auto_grow(2, 12) } else { state.masked(kind.hidden()) };
            let state = if kind.hidden() { state.on_copy(crate::platform::copy_and_wipe) } else { state };
            let mut state = state.placeholder(placeholder(kind));
            if let Some(field) = field {
                state.set_value(field.value.clone(), window, cx);
            }
            state
        });
        if field.is_none() {
            name.update(cx, |name, cx| name.focus(window, cx));
        }
        self.custom_serial += 1;
        self.custom.push(CustomRow { id: self.custom_serial, kind, name, value });
        self.field_menu = false;
        cx.notify();
    }

    fn remove_custom(&mut self, id: usize, cx: &mut Context<Self>) {
        self.custom.retain(|row| row.id != id);
        cx.notify();
    }

    /// Empty rows included. Saving drops them and reports a bad field by its index here.
    pub(super) fn custom_fields(&self, cx: &gpui::App) -> Vec<FieldForm> {
        self.custom
            .iter()
            .map(|row| FieldForm {
                name: row.name.read(cx).value().to_string(),
                value: row.value.read(cx).value().to_string(),
                kind: row.kind,
            })
            .collect()
    }

    pub(super) fn custom_value_input(&self, index: usize) -> Option<Entity<InputState>> {
        self.custom.get(index).map(|row| row.value.clone())
    }

    pub(super) fn render_custom(&self, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.custom.iter().map(|row| {
            let id = row.id;
            let mut value = Input::new(&row.value).text_size(px(13.));
            if !row.kind.multiline() {
                value = value.h(px(36.));
            }
            if row.kind.hidden() && !row.kind.multiline() {
                value = value.mask_toggle();
            }
            div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(div().w(px(220.)).child(Input::new(&row.name).h(px(28.)).text_size(px(11.5))))
                        .child(theme::chip(row.kind.label(), glyph(row.kind), false))
                        .child(div().flex_1())
                        .child(
                            icon_button(SharedString::from(format!("custom-remove-{id}")), "Trash", MUTE)
                                .on_click(cx.listener(move |this, _, _, cx| this.remove_custom(id, cx))),
                        ),
                )
                .child(value)
        });
        let menu = self.field_menu.then(|| {
            div().flex().flex_wrap().gap(px(6.)).children(FieldKind::ALL.map(|kind| {
                theme::choice(SharedString::from(format!("custom-add-{kind:?}")), false)
                    .h(px(28.))
                    .child(icon(glyph(kind), MUTE, 13.))
                    .child(kind.label())
                    .on_click(cx.listener(move |this, _, window, cx| this.add_custom(kind, None, window, cx)))
            }))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .children(rows)
            .child(
                div().flex().child(
                    theme::secondary_button("custom-add")
                        .h(px(30.))
                        .child(icon(if self.field_menu { "X" } else { "Plus" }, if self.field_menu { DIM } else { accent_text() }, 13.))
                        .child(if self.field_menu { t("Cancel") } else { t("Add field") })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.field_menu = !this.field_menu;
                            cx.notify();
                        })),
                ),
            )
            .children(menu.map(|menu| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(rgb(MUTE)).child(t("What type of field?")))
                    .child(menu)
            }))
            .into_any_element()
    }
}

pub(super) fn glyph(kind: FieldKind) -> &'static str {
    match kind {
        FieldKind::Text => "Pencil",
        FieldKind::Hidden => "Lock",
        FieldKind::Multiline => "Note",
        FieldKind::MultilineHidden => "Key",
        FieldKind::Url => "Globe",
        FieldKind::Email => "Mail",
        FieldKind::Phone => "Phone",
    }
}

fn placeholder(kind: FieldKind) -> &'static str {
    match kind {
        FieldKind::Text => t("Value"),
        FieldKind::Hidden => t("Concealed value"),
        FieldKind::Multiline => t("Multiple lines"),
        FieldKind::MultilineHidden => t("Concealed, multiple lines"),
        FieldKind::Url => "https://…",
        FieldKind::Email => t("name@example.com"),
        FieldKind::Phone => t("+1 555 123 4567"),
    }
}
