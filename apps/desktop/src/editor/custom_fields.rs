//! Fields of one's own, for any kind: a name, a value and how the value is kept (shown, hidden,
//! several lines, an address). Added from a menu under the form, each with a button to drop it.

use keycove_i18n::{t, tr};
use super::Editor;
use crate::theme::{self, accent_text, DIM, MUTE, icon, icon_button, px};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Window, div, rgb};
use gpui_component::input::{Input, InputState};
use keycove_core::SecretString;
use keycove_core::model::{CustomField, FieldKind};

pub(super) struct CustomRow {
    /// Stays with the row as others come and go, for its element ids.
    id: usize,
    kind: FieldKind,
    name: Entity<InputState>,
    value: Entity<InputState>,
}

impl CustomRow {
    /// The row's kind, name and value, to tell whether the form changed.
    pub(super) fn fingerprint(&self, cx: &gpui::App) -> String {
        format!("{:?}\u{1f}{}\u{1f}{}", self.kind, self.name.read(cx).value(), self.value.read(cx).value())
    }
}

impl Editor {
    /// Adds a field. With a name and value when the item already had it.
    pub(super) fn add_custom(&mut self, kind: FieldKind, field: Option<&CustomField>, window: &mut Window, cx: &mut Context<Self>) {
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
            let mut state = state.placeholder(placeholder(kind));
            if let Some(field) = field {
                state.set_value(field.value.expose().to_owned(), window, cx);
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

    /// The fields as typed; rows left empty are dropped. Fails on a value that does not fit its
    /// kind (an e-mail address without @).
    pub(super) fn custom_fields(&self, cx: &Context<Self>) -> Result<Vec<CustomField>, String> {
        let mut fields = Vec::new();
        for row in &self.custom {
            let name = row.name.read(cx).value().trim().to_owned();
            let value = zeroize::Zeroizing::new(row.value.read(cx).value().to_string());
            let value = if row.kind.multiline() { value.trim_end().to_owned() } else { value.trim().to_owned() };
            if name.is_empty() && value.is_empty() {
                continue;
            }
            let name = if name.is_empty() { row.kind.label().to_owned() } else { name };
            if let Some(problem) = row.kind.check(&value) {
                return Err(tr!("{name}: {problem}.", name, problem));
            }
            fields.push(CustomField {
                name,
                value: SecretString::from_string(value),
                kind: row.kind,
            });
        }
        Ok(fields)
    }

    /// The fields, then the button that adds one and, open, its menu of kinds.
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
