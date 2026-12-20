//! A select for the settings: the current choice with a ▾, and under it, on a click, the list of
//! choices (a pane like the site's "Sort" menu). A long list scrolls and stays inside the window.

use super::VaultView;
use crate::theme::{self, DIM, MUTE, TEXT, icon, px};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, div};
use gpui_component::scroll::Scrollbar;
use crate::theme::rgb;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Width of the button and of its list.
const WIDTH: f32 = 170.;

/// The tallest the list gets before it scrolls: the window is never shorter than 560.
const LIST_HEIGHT: f32 = 320.;

/// One choice of a select: its value and label, with an icon before the label (in its own colour,
/// a tag's, when given) and a line above it (the start of a group) when asked.
pub(super) struct Choice<T> {
    value: T,
    label: SharedString,
    glyph: Option<&'static str>,
    tint: Option<u32>,
    divider: bool,
}

impl<T> Choice<T> {
    pub(super) fn new(value: T, label: impl Into<SharedString>) -> Self {
        Self { value, label: label.into(), glyph: None, tint: None, divider: false }
    }

    pub(super) fn glyph(mut self, glyph: &'static str) -> Self {
        self.glyph = Some(glyph);
        self
    }

    /// The icon's own colour, kept chosen or not (`None`: the list's usual grey).
    pub(super) fn tint(mut self, tint: Option<u32>) -> Self {
        self.tint = tint;
        self
    }

    /// A line above this choice, when `divider`.
    pub(super) fn divider(mut self, divider: bool) -> Self {
        self.divider = divider;
        self
    }
}

impl super::settings_page::State {
    /// Opens the select `key`'s list, scrolled to its choice.
    pub(super) fn open_select(&mut self, key: &'static str) {
        self.select_open = Some(key);
        self.select_scroll = gpui::ScrollHandle::new();
        self.select_reveal.set(true);
    }
}

impl VaultView {
    /// `choices` are (value, label); `pick` runs with the value chosen.
    pub(super) fn select_field<T: Copy + PartialEq + 'static>(
        &self,
        key: &'static str,
        choices: Vec<(T, SharedString)>,
        current: T,
        pick: impl Fn(&mut VaultView, T, &mut gpui::Window, &mut Context<VaultView>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let choices = choices.into_iter().map(|(value, label)| Choice::new(value, label)).collect();
        self.select_with(key, choices, current, WIDTH, pick, cx)
    }

    /// [`Self::select_field`] with icons and groups in the list, `width` wide.
    pub(super) fn select_with<T: Copy + PartialEq + 'static>(
        &self,
        key: &'static str,
        choices: Vec<Choice<T>>,
        current: T,
        width: f32,
        pick: impl Fn(&mut VaultView, T, &mut gpui::Window, &mut Context<VaultView>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = &self.settings_page;
        let open = page.select_open == Some(key);
        let chosen = choices.iter().position(|choice| choice.value == current);
        let (label, glyph, tint) = chosen
            .map(|index| (choices[index].label.clone(), choices[index].glyph, choices[index].tint))
            .unwrap_or_default();
        let button = theme::tabbable(div().id(SharedString::from(format!("select-{key}"))))
            .w(px(width))
            .h(px(30.))
            .px(px(10.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .rounded(px(7.))
            .bg(theme::raised())
            .border_1()
            // A glass edge: a light line on the dark theme, a soft dark one on the light theme.
            .border_color(theme::ink(if open { 0.26 } else { 0.16 }))
            .cursor_pointer()
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(TEXT))
            .hover(|style| style.bg(theme::hover()).border_color(theme::ink(if open { 0.26 } else { 0.22 })))
            .children(glyph.map(|glyph| icon(glyph, tint.unwrap_or(DIM), 13.)))
            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(label))
            .child(icon("ChevronDown", MUTE, 12.))
            .on_click(cx.listener(move |this, _, _, cx| {
                let page = &mut this.settings_page;
                // The press that closed the list (outside it, on this button) doesn't open it again.
                let just_closed = page
                    .select_closed
                    .is_some_and(|(closed, at)| closed == key && at.elapsed() < Duration::from_millis(300));
                if page.select_open == Some(key) || just_closed {
                    page.select_open = None;
                } else {
                    page.open_select(key);
                }
                page.select_closed = None;
                cx.notify();
            }));
        let pick = Rc::new(pick);
        let menu = open.then(|| {
            // Just opened: the list scrolls to the choice in force, once it has been laid out
            // (the scroll needs to know where the list is: one frame later).
            if page.select_reveal.get() {
                if page.select_scroll.bounds().size.height > px(0.) {
                    page.select_reveal.set(false);
                    if let Some(index) = chosen {
                        page.select_scroll.scroll_to_item(index);
                    }
                } else {
                    cx.notify();
                }
            }
            // One child per choice (its line inside it), so the scroll finds a choice by its index.
            let options = choices.into_iter().enumerate().map(|(index, choice)| {
                let pick = pick.clone();
                let value = choice.value;
                let on = value == current;
                let row = theme::tabbable(div().id(SharedString::from(format!("select-{key}-{index}"))))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.5))
                    .text_color(rgb(if on { TEXT } else { DIM }))
                    .hover(|style| style.bg(theme::hover()).text_color(rgb(TEXT)))
                    .children(choice.glyph.map(|glyph| icon(glyph, choice.tint.unwrap_or(if on { TEXT } else { MUTE }), 13.)))
                    .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(choice.label))
                    .when(on, |row| row.child(icon("Check", theme::accent_text(), 12.)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.settings_page.select_open = None;
                        pick(this, value, window, cx);
                        cx.notify();
                    }));
                div()
                    .flex()
                    .flex_col()
                    .when(choice.divider, |group| group.child(div().mx(px(6.)).my(px(4.)).h(px(1.)).bg(rgb(theme::LINE))))
                    .child(row)
            });
            gpui::deferred(
                div().absolute().top(px(34.)).left_0().child(
                    // Kept inside the window: near its bottom the list moves up as far as it must.
                    gpui::anchored().snap_to_window_with_margin(px(8.)).child(
                        theme::menu_pane()
                            .id(SharedString::from(format!("select-{key}-list")))
                            .occlude()
                            .w(px(width))
                            .p(px(4.))
                            .rounded(px(9.))
                            .child(
                                div()
                                    .relative()
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("select-{key}-scroll")))
                                            .max_h(px(LIST_HEIGHT))
                                            .overflow_y_scroll()
                                            .track_scroll(&page.select_scroll)
                                            .flex()
                                            .flex_col()
                                            .children(options),
                                    )
                                    .child(div().absolute().top_0().left_0().right_0().bottom_0().child(Scrollbar::vertical(&page.select_scroll))),
                            )
                            .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                                let page = &mut this.settings_page;
                                if page.select_open == Some(key) {
                                    page.select_open = None;
                                    page.select_closed = Some((key, Instant::now()));
                                    cx.notify();
                                }
                            })),
                    ),
                ),
            )
            .with_priority(1)
        });
        div().relative().flex_none().child(button).children(menu).into_any_element()
    }
}
