use crate::theme::{self, DIM, icon};
use gpui::prelude::*;
use gpui::{
    App, ClickEvent, Div, FontWeight, MouseButton, Window, WindowControlArea, div, px, rgba,
};

/// Brand, drag area, lock button (when open) and window controls.
pub fn titlebar(
    open: bool,
    on_lock: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &Window,
) -> Div {
    let control = |id: &'static str, hover: u32| {
        div()
            .id(id)
            .h(px(30.))
            .w(px(40.))
            .ml(px(4.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(9.))
            .hover(move |style| style.bg(rgba(hover)))
    };
    let maximize = if window.is_maximized() {
        "WindowRestore"
    } else {
        "WindowMaximize"
    };
    div()
        .h(px(46.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .pl(px(14.))
        .pr(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .size(px(22.))
                        .rounded(px(7.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme::accent_fill())
                        .shadow(theme::glow(theme::ACCENT, 0.4, 16.))
                        .child(icon("Key", theme::ON_ACCENT, 13.)),
                )
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Keycove"),
                ),
        )
        .child(
            div()
                .flex_1()
                .h_full()
                .window_control_area(WindowControlArea::Drag)
                .occlude()
                .on_mouse_down(MouseButton::Left, |event, window, _| {
                    if event.click_count == 2 && !cfg!(windows) {
                        window.zoom_window();
                    } else {
                        window.start_window_move();
                    }
                }),
        )
        .when(open, |bar| {
            bar.child(
                theme::ghost_button("lock")
                    .mr(px(6.))
                    .child(icon("Lock", DIM, 13.))
                    .child("Kilitle")
                    .on_click(on_lock),
            )
        })
        .child(
            control("minimize", 0xffffff1a)
                .child(icon("WindowMinimize", DIM, 16.))
                .on_click(|_, window, _| window.minimize_window()),
        )
        .child(
            control("maximize", 0xffffff1a)
                .child(icon(maximize, DIM, 16.))
                .on_click(|_, window, _| window.zoom_window()),
        )
        .child(
            control("close", 0xc42b1cff)
                .child(icon("WindowClose", DIM, 16.))
                .on_click(|_, window, _| crate::platform::request_close(window)),
        )
}
