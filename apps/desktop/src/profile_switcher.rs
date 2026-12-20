//! The active profile as a pill (its colour and name) and, on a click, the list of profiles to
//! switch to with "Add profile" under it. Shown on the lock screen and in the sidebar once the
//! device has more than one profile; the root view and the open vault each keep one.

use crate::theme::{self, DIM, MUTE, TEXT, icon, px, rgb};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div};
use keycove_core::profiles::{self, Profiles};
use keycove_i18n::t;
use std::time::{Duration, Instant};

/// Whether the list is open, and when a press outside last closed it (that press, on the pill,
/// must not open it again).
#[derive(Default)]
pub struct Switcher {
    open: bool,
    closed: Option<Instant>,
}

impl Switcher {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens the list (demo screens).
    #[cfg(debug_assertions)]
    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    pub fn close(&mut self) {
        self.open = false;
    }
}

/// What was picked in the list.
pub enum Pick {
    /// The profile to switch to.
    Profile(String),
    /// "Add profile".
    Add,
}

/// A profile's colour, as a dot.
pub fn dot(color: u32, size: f32) -> gpui::Div {
    div().size(px(size)).flex_shrink_0().rounded_full().bg(gpui::rgb(color & 0xFF_FFFF))
}

/// The pill and its list. `state` reaches the view's [`Switcher`]; `pick` gets what was picked.
/// `wide` fills the width (the sidebar) instead of fitting the
/// name (the lock screen).
pub fn switcher<V: 'static>(
    key: &'static str,
    profiles: &Profiles,
    state: fn(&mut V) -> &mut Switcher,
    open: bool,
    pick: fn(&mut V, Pick, &mut Window, &mut Context<V>),
    wide: bool,
    cx: &mut Context<V>,
) -> AnyElement {
    let active = profiles.active_profile();
    let pill = theme::tabbable(div().id(SharedString::from(format!("{key}-pill"))))
        .h(px(30.))
        .px(px(11.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded_full()
        .bg(theme::raised())
        .border_1()
        .border_color(theme::edge())
        .cursor_pointer()
        .hover(|style| style.bg(theme::hover()))
        .when(wide, |pill| pill.w_full())
        .child(dot(active.color, 9.))
        .child(
            div()
                .when(wide, |name| name.flex_1())
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(TEXT))
                .child(active.name.clone()),
        )
        .child(icon("ChevronDown", MUTE, 12.))
        .on_click(cx.listener(move |this, _, _, cx| {
            let state = state(this);
            let just_closed = state.closed.is_some_and(|at| at.elapsed() < Duration::from_millis(300));
            state.open = !state.open && !just_closed;
            state.closed = None;
            cx.notify();
        }));
    let menu = open.then(|| {
        let row = |id: SharedString| {
            theme::tabbable(div().id(id))
                .flex()
                .items_center()
                .gap(px(9.))
                .px(px(10.))
                .h(px(32.))
                .rounded(px(7.))
                .cursor_pointer()
                .text_size(px(12.5))
                .text_color(rgb(DIM))
                .hover(|style| style.bg(theme::hover()).text_color(rgb(TEXT)))
        };
        let rows = profiles.list.iter().map(|profile| {
            let on = profile.id == profiles.active;
            let id = profile.id.clone();
            row(SharedString::from(format!("{key}-profile-{}", profile.id)))
                .when(on, |row| row.text_color(rgb(TEXT)))
                .child(dot(profile.color, 9.))
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(profile.name.clone()))
                .when(on, |row| row.child(icon("Check", theme::accent_text(), 12.)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    state(this).open = false;
                    pick(this, Pick::Profile(id.clone()), window, cx);
                    cx.notify();
                }))
        });
        let add_row = (profiles.list.len() < profiles::MAX).then(|| {
            row(SharedString::from(format!("{key}-add")))
                .child(icon("Plus", MUTE, 12.))
                .child(t("Add profile"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    state(this).open = false;
                    pick(this, Pick::Add, window, cx);
                    cx.notify();
                }))
        });
        gpui::deferred(
            div().absolute().top(px(36.)).left_0().right_0().flex().justify_center().child(
                theme::float_pane()
                    .id(SharedString::from(format!("{key}-menu")))
                    .occlude()
                    .when(wide, |pane| pane.w_full())
                    .when(!wide, |pane| pane.w(px(230.)).flex_shrink_0())
                    .p(px(4.))
                    .rounded(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(
                        div()
                            .px(px(10.))
                            .pt(px(6.))
                            .pb(px(4.))
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(MUTE))
                            .child(t("Switch profile")),
                    )
                    .children(rows)
                    .children(add_row.map(|add| {
                        div()
                            .mt(px(3.))
                            .pt(px(3.))
                            .border_t_1()
                            .border_color(theme::edge())
                            .child(add)
                    }))
                    .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                        let state = state(this);
                        if state.open {
                            state.open = false;
                            state.closed = Some(Instant::now());
                            cx.notify();
                        }
                    })),
            ),
        )
        .with_priority(2)
    });
    div()
        .relative()
        .flex()
        .flex_col()
        .when(wide, |holder| holder.w_full())
        .flex_none()
        .child(pill)
        .children(menu)
        .into_any_element()
}
