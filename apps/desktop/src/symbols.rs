// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Symbol picker for generated passwords. Some sites reject quotes, slashes or URL-breaking chars.

use keycove_i18n::{t, tr};
use crate::theme::{self, DIM, MONO, MUTE, px};
use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Entity, Focusable, SharedString, Subscription, Window, div};
use crate::theme::rgb;
use gpui_component::input::{Input, InputEvent, InputState};
use keycove_core::generator::{ALL_SYMBOLS, SYMBOL_PRESETS, symbol_chars, symbol_mask};

/// Editable field of chosen symbols. Non-symbols are ignored, an empty field changes nothing.
pub fn field<V: 'static>(
    mask: u32,
    window: &mut Window,
    cx: &mut Context<V>,
    current: fn(&V) -> u32,
    change: fn(&mut V, u32, &mut Window, &mut Context<V>),
) -> (Entity<InputState>, Subscription) {
    let input = cx.new(|cx| {
        let mut state = InputState::new(window, cx).placeholder(t("Special characters"));
        state.set_value(symbol_chars(mask), window, cx);
        state
    });
    let subscription = cx.subscribe_in(&input, window, move |view: &mut V, input, event: &InputEvent, window, cx| match event {
        InputEvent::Change => {
            let typed = symbol_mask(&input.read(cx).value());
            if typed != 0 && typed != current(view) {
                change(view, typed, window, cx);
            }
        }
        InputEvent::Blur => cx.notify(),
        _ => {}
    });
    (input, subscription)
}

/// Syncs the field to `mask` unless it is being edited.
pub fn follow(input: &Entity<InputState>, mask: u32, window: &mut Window, cx: &mut App) {
    if input.read(cx).focus_handle(cx).is_focused(window) {
        return;
    }
    let chars = symbol_chars(mask);
    if input.read(cx).value().as_ref() != chars.as_str() {
        input.update(cx, |input, cx| input.set_value(chars, window, cx));
    }
}

/// Presets, the [`field`] and one key per symbol. An empty mask is never sent.
pub fn picker<V: 'static>(
    id: &'static str,
    mask: u32,
    input: &Entity<InputState>,
    cx: &mut Context<V>,
    change: fn(&mut V, u32, &mut Window, &mut Context<V>),
) -> AnyElement {
    let presets = SYMBOL_PRESETS.iter().map(|(name, chars)| {
        let preset = symbol_mask(chars);
        theme::choice(SharedString::from(format!("{id}-preset-{name}")), mask == preset)
            .child(t(name))
            .on_click(cx.listener(move |view, _, window, cx| change(view, preset, window, cx)))
    });
    let keys = ALL_SYMBOLS.iter().enumerate().map(|(index, symbol)| {
        let bit = 1u32 << index;
        let on = mask & bit != 0;
        let next = mask ^ bit;
        theme::tabbable(
            div()
                .id(SharedString::from(format!("{id}-key-{index}")))
                .size(px(26.))
                .rounded(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .font_family(MONO)
                .text_size(px(13.))
                .cursor_pointer()
                .border_1()
                .when(on, |key| {
                    key.bg(theme::selected()).border_color(rgb(theme::LINE_STRONG)).text_color(rgb(theme::TEXT))
                })
                .when(!on, |key| {
                    key.border_color(gpui::transparent_black())
                        .text_color(rgb(theme::LINE_STRONG))
                        .hover(|style| style.bg(theme::hover()).text_color(rgb(MUTE)))
                }),
        )
        .child(char::from(*symbol).to_string())
        .on_click(cx.listener(move |view, _, window, cx| {
            if next != 0 {
                change(view, next, window, cx);
            }
        }))
    });
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().text_size(px(12.)).text_color(rgb(DIM)).mr(px(4.)).child(t("Special characters")))
                .children(presets)
                .child(div().flex_1())
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgb(MUTE))
                        .child(tr!("{count} {count|character|characters}", count = mask.count_ones())),
                ),
        )
        .child(Input::new(input).h(px(32.)).text_size(px(13.)).font_family(MONO))
        .child(div().flex().flex_wrap().gap(px(4.)).children(keys))
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(MUTE))
                .child(t("Click characters the site doesn’t allow to exclude them. Dimmed characters won’t be used.")),
        )
        .into_any_element()
}
