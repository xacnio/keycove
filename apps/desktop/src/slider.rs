// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Stepped slider: click, drag, or arrows / Page Up/Down / Home / End once focused.

use crate::theme::{self, TEXT, accent, px, rgb};
use gpui::prelude::*;
use gpui::{
    Bounds, Context, Div, DragMoveEvent, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, SharedString, Stateful, Window, canvas,
    div, relative,
};
use std::cell::Cell;
use std::rc::Rc;

/// Last drawn track bounds, for hit-testing clicks. One per slider.
pub type Track = Rc<Cell<Bounds<Pixels>>>;

struct SliderDrag(SharedString);

impl Render for SliderDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

fn step_at(bounds: Bounds<Pixels>, x: Pixels, steps: u32) -> Option<u32> {
    let width = bounds.size.width;
    if width <= gpui::px(0.) || steps == 0 {
        return None;
    }
    let fraction = ((x - bounds.left()) / width).clamp(0., 1.);
    Some((fraction * steps as f32).round() as u32)
}

fn step_for_key(key: &str, step: u32, steps: u32) -> Option<u32> {
    let page = (steps / 10).max(1);
    Some(match key {
        "left" | "down" => step.saturating_sub(1),
        "right" | "up" => (step + 1).min(steps),
        "pagedown" => step.saturating_sub(page),
        "pageup" => (step + page).min(steps),
        "home" => 0,
        "end" => steps,
        _ => return None,
    })
}

const HEIGHT: f32 = 24.;
const THUMB: f32 = 18.;

/// `change` fires only when the step differs.
pub fn slider<V: 'static>(
    id: impl Into<SharedString>,
    step: u32,
    steps: u32,
    track: &Track,
    cx: &mut Context<V>,
    change: impl Fn(&mut V, u32, &mut Window, &mut Context<V>) + 'static,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    let step = step.min(steps);
    let fraction = if steps == 0 { 0. } else { step as f32 / steps as f32 };
    let change = Rc::new(change);
    let (on_press, on_drag, on_key) = (change.clone(), change.clone(), change);
    let (press_track, paint_track) = (track.clone(), track.clone());
    let dragged = id.clone();
    theme::tabbable(div().id(id.clone()))
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(HEIGHT))
        .flex()
        .items_center()
        .cursor_pointer()
        .rounded(px(HEIGHT / 2.))
        .child(canvas(move |bounds, _, _| paint_track.set(bounds), |_, _, _, _| {}).absolute().inset_0())
        .child(
            div()
                .w_full()
                .h(px(4.))
                .rounded_full()
                .bg(theme::alpha(TEXT, 0.12))
                .child(div().h_full().w(relative(fraction)).rounded_full().bg(theme::accent_fill())),
        )
        .child(
            // Thumb centred on the step, clamped inside at both ends.
            div()
                .absolute()
                .top(px((HEIGHT - THUMB) / 2.))
                .left(relative(fraction))
                .ml(px(-THUMB * fraction))
                .size(px(THUMB))
                .rounded_full()
                // Fill, no border: GPUI anti-aliases fills better than rings.
                .bg(rgb(0xffffff))
                .shadow(theme::accent_glow())
                .flex()
                .items_center()
                .justify_center()
                .child(div().size(px(8.)).rounded_full().bg(rgb(accent()))),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                if let Some(next) = step_at(press_track.get(), event.position.x, steps)
                    && next != step
                {
                    on_press(view, next, window, cx);
                }
            }),
        )
        .on_drag(SliderDrag(id), |drag, _, _, cx| cx.new(|_| SliderDrag(drag.0.clone())))
        .on_drag_move(cx.listener(move |view, event: &DragMoveEvent<SliderDrag>, window, cx| {
            if event.drag(cx).0 == dragged
                && let Some(next) = step_at(event.bounds, event.event.position.x, steps)
                && next != step
            {
                on_drag(view, next, window, cx);
            }
        }))
        .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
            if event.keystroke.modifiers.modified() {
                return;
            }
            if let Some(next) = step_for_key(&event.keystroke.key, step, steps) {
                cx.stop_propagation();
                if next != step {
                    on_key(view, next, window, cx);
                }
            }
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_move_within_the_track() {
        assert_eq!(step_for_key("left", 0, 20), Some(0));
        assert_eq!(step_for_key("right", 20, 20), Some(20));
        assert_eq!(step_for_key("up", 4, 20), Some(5));
        assert_eq!(step_for_key("pagedown", 1, 124), Some(0));
        assert_eq!(step_for_key("pageup", 100, 124), Some(112));
        assert_eq!(step_for_key("end", 3, 124), Some(124));
        assert_eq!(step_for_key("a", 3, 124), None);
    }

    #[test]
    fn clicks_find_the_nearest_step() {
        let bounds = Bounds::new(gpui::point(gpui::px(100.), gpui::px(0.)), gpui::size(gpui::px(200.), gpui::px(24.)));
        assert_eq!(step_at(bounds, gpui::px(50.), 20), Some(0));
        assert_eq!(step_at(bounds, gpui::px(200.), 20), Some(10));
        assert_eq!(step_at(bounds, gpui::px(400.), 20), Some(20));
        assert_eq!(step_at(bounds, gpui::px(200.), 0), None);
    }
}
