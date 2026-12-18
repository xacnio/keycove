//! "Save this login?": asked in a small Keycove window of its own when a login is typed in the
//! browser. The extension only reports what was typed; it draws nothing on the page, and nothing
//! is stored until the person agrees here.

use keycove_i18n::{t, tr};
use super::VaultView;
use crate::theme::{self, DANGER, DIM, MUTE, icon, primary_button, px};
use gpui::prelude::*;
use gpui::{
    Bounds, Context, Entity, FontWeight, MouseButton, SharedString, Subscription, TitlebarOptions, WeakEntity, Window,
    WindowBounds, WindowControlArea, WindowOptions, div, point, rgb, rgba, size,
};
use gpui_component::input::{Input, InputState};
use keycove_core::SecretString;
use keycove_core::model::{host_of, registrable_domain, site_name};
use std::time::Duration;

/// Unanswered offers close by themselves after this long.
const OFFER_LIFETIME: Duration = Duration::from_secs(180);

struct SaveOffer {
    url: String,
    host: SharedString,
    /// The page's icon, checked and shrunk; saved with the login.
    icon: Option<String>,
    /// Updating the password of a saved login rather than adding one.
    update: bool,
    username: Entity<InputState>,
    password: Entity<InputState>,
    vault: WeakEntity<VaultView>,
    error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl SaveOffer {
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let username = SecretString::new(self.username.read(cx).value().trim());
        let password = SecretString::new(self.password.read(cx).value().as_ref());
        let url = self.url.clone();
        let icon = self.icon.clone();
        let saved = self
            .vault
            .update(cx, |vault, cx| vault.save_from_browser(&url, username, password, icon.as_deref(), cx))
            .unwrap_or_else(|_| Err(t("Keycove is locked").into()));
        match saved {
            Ok(()) => window.remove_window(),
            Err(error) => {
                self.error = Some(error.into());
                cx.notify();
            }
        }
    }

    fn never(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let domain = registrable_domain(&self.url);
        let _ = self.vault.update(cx, |vault, cx| {
            vault.set_never_save(&domain, true, cx);
            vault.notify_toast(tr!("Keycove won’t ask to save logins for {domain} again", domain), cx);
        });
        window.remove_window();
    }
}

impl Render for SaveOffer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Everything but the close button moves the window.
        let titlebar = div()
            .h(px(36.))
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
                    .pl(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .window_control_area(WindowControlArea::Drag)
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                    .child(theme::logo_tile(16.))
                    .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).child("Keycove")),
            )
            .child(
                div()
                    .id("offer-close")
                    .h_full()
                    .w(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover(|style| style.bg(rgba(0xc42b1cff)))
                    .child(icon("WindowClose", DIM, 14.))
                    .on_click(|_, window, _| window.remove_window()),
            );
        let label = |text: &'static str| div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(DIM)).child(text);
        let mut username = Input::new(&self.username).h(px(34.)).text_size(px(13.));
        if self.update {
            username = username.disabled(true);
        }
        let body = div()
            .flex_1()
            .min_h_0()
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(11.))
                    .child(
                        self.icon
                            .as_deref()
                            .and_then(|icon| crate::site_icon::tile(icon, 36.))
                            .unwrap_or_else(|| theme::monogram(&site_name(&self.url), 36.)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(if self.update {
                                t("Update password?")
                            } else {
                                t("Save this login?")
                            }))
                            .child(
                                div()
                                    .pt(px(1.))
                                    .text_size(px(12.))
                                    .text_color(rgb(MUTE))
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(self.host.clone()),
                            ),
                    ),
            )
            .child(div().flex().flex_col().gap(px(5.)).child(label(t("Username"))).child(username))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(label(t("Password")))
                    .child(Input::new(&self.password).h(px(34.)).text_size(px(13.)).mask_toggle()),
            )
            .children(self.error.clone().map(|error| div().text_size(px(12.)).text_color(rgb(DANGER)).child(error)))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .pt(px(2.))
                    .child(
                        theme::secondary_button("offer-later")
                            .flex_1()
                            .h(px(36.))
                            .child(t("Not now"))
                            .on_click(|_, window, _| window.remove_window()),
                    )
                    .child(
                        primary_button("offer-save", if self.update { t("Update") } else { t("Save") })
                            .flex_1()
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
            .when(!self.update, |body| {
                body.child(
                    div().flex().justify_center().child(
                        div()
                            .id("offer-never")
                            .text_size(px(12.))
                            .text_color(rgb(MUTE))
                            .cursor_pointer()
                            .hover(|style| style.text_color(rgb(theme::TEXT)).underline())
                            .child(t("Never ask on this site"))
                            .on_click(cx.listener(|this, _, window, cx| this.never(window, cx))),
                    ),
                )
            });
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::PANEL))
            .text_color(rgb(theme::TEXT))
            .font_family("Geist")
            .text_size(px(13.))
            .child(titlebar)
            .child(crate::motion::enter(body, "offer-body", 8.))
    }
}

impl VaultView {
    /// Asks in Keycove's own window whether to keep a login typed on `url`. A newer offer
    /// replaces one still open.
    pub(super) fn offer_save(
        &mut self,
        url: String,
        username: SecretString,
        password: SecretString,
        icon: Option<String>,
        update: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = self.save_offer.take() {
            let _ = open.update(cx, |_, window, _| window.remove_window());
        }
        let width = px(380.);
        let height = px(if update { 304. } else { 338. });
        // Top right, where a browser asks about passwords, clear of the address bar.
        let bounds = match cx.primary_display() {
            Some(display) => {
                let screen = display.bounds();
                Bounds::new(
                    point(screen.origin.x + screen.size.width - width - px(24.), screen.origin.y + px(96.)),
                    size(width, height),
                )
            }
            None => Bounds::centered(None, size(width, height), cx),
        };
        let vault = cx.entity().downgrade();
        let host: SharedString = host_of(&url).into();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(t("Save login? · Keycove").into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            is_resizable: false,
            is_minimizable: false,
            // Shown above the browser without taking the keyboard from the page.
            focus: false,
            show: true,
            ..Default::default()
        };
        let opened = cx.open_window(options, |window, cx| {
            crate::platform::dark_frame(window);
            crate::platform::exclude_from_capture(window);
            crate::platform::keep_on_top(window);
            crate::platform::hide_window_buttons(window);
            let username_input = cx.new(|cx| {
                let mut input = InputState::new(window, cx).placeholder(t("No username"));
                input.set_value(username.expose().to_owned(), window, cx);
                input
            });
            let password_input = cx.new(|cx| {
                let mut input = InputState::new(window, cx).masked(true);
                input.set_value(password.expose().to_owned(), window, cx);
                input
            });
            let offer = cx.new(|cx| {
                let mut subscriptions = Vec::new();
                // Locking drops the open vault: the question goes with it.
                if let Some(vault) = vault.upgrade() {
                    subscriptions.push(cx.observe_release_in(&vault, window, |_, _, window, _| window.remove_window()));
                }
                cx.spawn_in(window, async move |_, cx| {
                    cx.background_executor().timer(OFFER_LIFETIME).await;
                    let _ = cx.update(|window, _| window.remove_window());
                })
                .detach();
                SaveOffer {
                    url,
                    host,
                    icon,
                    update,
                    username: username_input,
                    password: password_input,
                    vault,
                    error: None,
                    _subscriptions: subscriptions,
                }
            });
            cx.new(|cx| gpui_component::Root::new(offer, window, cx))
        });
        match opened {
            Ok(handle) => self.save_offer = Some(handle),
            Err(error) => self.notify_toast(tr!("Couldn’t open the save prompt: {error}", error), cx),
        }
    }
}
