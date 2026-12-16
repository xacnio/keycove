//! Choosing the punctuation a generated password may use: some sites refuse quotes, slashes or
//! characters that break URLs and form encoding.

use keycove_i18n::{t, tr};
use crate::theme::{self, DIM, MONO, MUTE, px};
use gpui::prelude::*;
use gpui::{AnyElement, Context, SharedString, Window, div, rgb};
use keycove_core::generator::{ALL_SYMBOLS, SYMBOL_PRESETS, symbol_mask};

/// Presets and one key per symbol. `change` receives the new mask; an empty mask is never sent.
pub fn picker<V: 'static>(
    id: &'static str,
    mask: u32,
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
                    key.bg(rgb(theme::SELECTED)).border_color(rgb(theme::LINE_STRONG)).text_color(rgb(theme::TEXT))
                })
                .when(!on, |key| {
                    key.border_color(gpui::transparent_black())
                        .text_color(rgb(theme::LINE_STRONG))
                        .hover(|style| style.bg(rgb(theme::HOVER)).text_color(rgb(MUTE)))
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
        .child(div().flex().flex_wrap().gap(px(4.)).children(keys))
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(MUTE))
                .child(t("Click characters the site doesn’t allow to exclude them. Dimmed characters won’t be used.")),
        )
        .into_any_element()
}
