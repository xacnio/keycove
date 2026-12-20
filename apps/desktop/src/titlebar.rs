use keycove_i18n::t;
use crate::theme::{self, DIM, icon};
use gpui::prelude::*;
use gpui::{App, ClickEvent, Div, FontWeight, MouseButton, Window, WindowControlArea, div, rgba};
use crate::theme::rgb;
use crate::theme::px;

/// Room the traffic lights take at the bar's left on macOS (three buttons from 14 px in, and a gap).
const TRAFFIC_LIGHTS: f32 = 84.;

/// Brand, drag area, lock button (when open) and window controls. On macOS the system draws
/// the window buttons (the traffic lights) at the left: the brand starts after them and the
/// bar has no buttons of its own.
pub fn titlebar(
    open: bool,
    on_lock: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    status: Option<gpui::AnyElement>,
    window: &Window,
) -> Div {
    let control = |id: &'static str, hover: gpui::Hsla| {
        div()
            .id(id)
            .h_full()
            .w(px(44.))
            .flex()
            .items_center()
            .justify_center()
            .hover(move |style| style.bg(hover))
    };
    let maximize = if window.is_maximized() {
        "WindowRestore"
    } else {
        "WindowMaximize"
    };
    div()
        .h(px(40.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .bg(theme::chrome_fill())
        .border_b_1()
        .border_color(rgb(theme::LINE))
        .child(
            // The brand moves the window too.
            div()
                .flex_1()
                .h_full()
                .pl(px(if cfg!(target_os = "macos") { TRAFFIC_LIGHTS } else { 12. }))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(theme::logo_tile(20.))
                .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child("Keycove"))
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
        .children(status)
        .when(open, |bar| {
            bar.child(
                theme::secondary_button("lock")
                    .h(px(26.))
                    .mr(px(8.))
                    .child(icon("Lock", DIM, 12.))
                    .child(t("Lock"))
                    .on_click(on_lock),
            )
        })
        .when(!cfg!(target_os = "macos"), |bar| {
            bar.child(
                control("minimize", theme::hover())
                    .child(icon("WindowMinimize", DIM, 15.))
                    .on_click(|_, window, _| window.minimize_window()),
            )
            .child(
                control("maximize", theme::hover())
                    .child(icon(maximize, DIM, 15.))
                    .on_click(|_, window, _| window.zoom_window()),
            )
            .child(
                control("close", rgba(0xc42b1cff).into())
                    .child(icon("WindowClose", DIM, 15.))
                    .on_click(on_close),
            )
        })
}
