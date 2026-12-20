//! A small window of its own for a login added from the browser: the person types it in Keycove,
//! without the whole vault opening, and nothing secret passes through the extension.

use keycove_i18n::{t, tr};
use super::VaultView;
use crate::editor::{Editor, EditorEvent};
use crate::theme::{self, DIM, MUTE, icon, px};
use gpui::prelude::*;
use gpui::{Bounds, Context, Entity, FontWeight, MouseButton, SharedString, Subscription, TitlebarOptions, WeakEntity, Window, WindowBounds, WindowControlArea, WindowOptions, div, rgba, size};
use crate::theme::rgb;
use keycove_bridge::{ErrorCode, Response};
use keycove_core::model::{ItemKind, site_name};
use std::time::Duration;

struct QuickAdd {
    editor: Entity<Editor>,
    host: SharedString,
    _subscriptions: Vec<Subscription>,
}

impl QuickAdd {
    fn new(
        editor: Entity<Editor>,
        host: SharedString,
        icon: Option<String>,
        vault: WeakEntity<VaultView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let saver = vault.clone();
        let mut subscriptions = vec![cx.subscribe_in(&editor, window, move |_, editor, event: &EditorEvent, window, cx| {
            match event {
                EditorEvent::Cancel => window.remove_window(),
                EditorEvent::Save(id, overview, details) => {
                    let generated = editor.read(cx).used_generated(cx);
                    let saved = saver
                        .update(cx, |vault, cx| {
                            let saved = vault.store(*id, (**overview).clone(), details, cx);
                            if let (Some(id), Some(icon)) = (saved, icon.as_deref()) {
                                vault.give_icon(id, icon, true, cx);
                            }
                            if saved.is_some() {
                                vault.remember_generated(generated.as_ref(), cx);
                            }
                            saved.is_some()
                        })
                        .unwrap_or(false);
                    if saved {
                        window.remove_window();
                    }
                }
            }
        })];
        // Locking drops the open vault: the window goes with it.
        if let Some(vault) = vault.upgrade() {
            subscriptions.push(cx.observe_release_in(&vault, window, |_, _, window, _| window.remove_window()));
        }
        Self {
            editor,
            host,
            _subscriptions: subscriptions,
        }
    }
}

impl Render for QuickAdd {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Everything but the close button moves the window, the title included.
        let titlebar = div()
            .h(px(40.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .bg(rgb(theme::SIDEBAR))
            .border_b_1()
            .border_color(rgb(theme::LINE))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .pl(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .window_control_area(WindowControlArea::Drag)
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                    .child(theme::logo_tile(18.))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(t("New login")))
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(12.))
                            .text_color(rgb(MUTE))
                            .child(self.host.clone()),
                    ),
            )
            .child(
                div()
                    .id("quick-close")
                    .h_full()
                    .w(px(44.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover(|style| style.bg(rgba(0xc42b1cff)))
                    .child(icon("WindowClose", DIM, 15.))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.editor.update(cx, |_, cx| cx.emit(EditorEvent::Cancel));
                    })),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::PANEL))
            .text_color(rgb(theme::TEXT))
            .font_family("Geist")
            .text_size(px(13.))
            .child(titlebar)
            .child(crate::motion::enter(div().flex_1().min_h_0().child(self.editor.clone()), "quick-body", 8.))
    }
}

impl VaultView {
    /// The extension's "+": opens (or brings back) the small window for a new login on `url`.
    pub fn new_login_from_browser(&mut self, url: &str, icon: Option<&str>, cx: &mut Context<Self>) -> Response {
        if !(url.starts_with("https://") || url.starts_with("http://")) || url.len() > 2048 {
            return Response::error(ErrorCode::BadRequest, t("Invalid URL"));
        }
        // One at a time: a second "+" brings the open window forward.
        if let Some(handle) = self.quick_add
            && handle.update(cx, |_, window, _| crate::platform::bring_to_front(window)).is_ok()
        {
            return Response::Ok;
        }
        let title = site_name(url);
        // The whole page address (no query or fragment), so the login can be narrowed to it.
        let page = keycove_core::model::page_address(url);
        let host: SharedString = keycove_core::model::host_of(url).into();
        let icon = icon.and_then(crate::site_icon::from_browser);
        let templates = self.vault.as_ref().map(|vault| vault.generator_templates()).unwrap_or_default();
        self.refresh_capture(cx);
        let vault = cx.entity().downgrade();
        let bounds = Bounds::centered(None, size(px(480.), px(640.)), cx);
        // Demo runs open it without taking the focus.
        #[cfg(debug_assertions)]
        let quiet = crate::demo::quiet();
        #[cfg(not(debug_assertions))]
        let quiet = false;
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(400.), px(420.))),
            titlebar: Some(TitlebarOptions {
                title: Some(t("New login · Keycove").into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            is_minimizable: false,
            focus: !quiet,
            show: true,
            ..Default::default()
        };
        let opened = cx.open_window(options, |window, cx| {
            crate::platform::dark_frame(window);
            crate::platform::apply_capture_protection(window);
            // Stays above the browser it was opened from while the login is typed.
            crate::platform::keep_on_top(window);
            crate::platform::hide_window_buttons(window);
            let editor = cx.new(|cx| Editor::new(None, ItemKind::Login, window, cx));
            editor.update(cx, |editor, cx| {
                editor.offer_templates(templates);
                editor.prefill_login(&title, &page, &page, window, cx);
            });
            #[cfg(debug_assertions)]
            if quiet {
                match crate::demo::screen().as_str() {
                    "newlogin-url" => editor.update(cx, |editor, cx| editor.demo_url_match(window, cx)),
                    "newlogin" => editor.update(cx, |editor, cx| editor.demo_rules(window, cx)),
                    _ => {}
                }
            }
            let quick = cx.new(|cx| QuickAdd::new(editor, host, icon, vault, window, cx));
            cx.new(|cx| gpui_component::Root::new(quick, window, cx))
        });
        match opened {
            Ok(handle) => {
                self.quick_add = Some(handle);
                // Taken from the browser: ask for the foreground once the window is on screen.
                cx.spawn(async move |_, cx| {
                    cx.background_executor().timer(Duration::from_millis(150)).await;
                    let _ = handle.update(cx, |_, window, _| crate::platform::bring_to_front(window));
                })
                .detach();
                Response::Ok
            }
            Err(error) => Response::error(ErrorCode::Failed, tr!("Couldn’t open window: {error}", error)),
        }
    }
}
