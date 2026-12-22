// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! "Save this login?" in Keycove's own window. The extension only reports what was typed; it
//! draws nothing on the page, and nothing is stored until the user agrees.

use keycove_i18n::{t, tr};
use super::VaultView;
use super::bridge_api::SaveKind;
use crate::settled::Settled;
use crate::theme::{self, DANGER, DIM, MUTE, icon, primary_button, px};
use gpui::prelude::*;
use gpui::{Bounds, Context, Entity, FontWeight, MouseButton, SharedString, Subscription, Task, TitlebarOptions, WeakEntity, Window, WindowBounds, WindowControlArea, WindowOptions, div, point, rgba, size};
use crate::theme::rgb;
use gpui_component::input::{Input, InputEvent, InputState};
use keycove_core::SecretString;
use keycove_core::model::{host_of, registrable_domain, site_name};
use std::time::Duration;

const OFFER_LIFETIME: Duration = Duration::from_secs(180);
/// Typing pause before the offer is recomputed for the typed username.
const RECHECK_DELAY: Duration = Duration::from_millis(250);

struct SaveOffer {
    url: String,
    host: SharedString,
    /// Page icon, validated and downscaled; saved with the login.
    icon: Option<String>,
    /// Updating a saved login's password rather than adding one (the username is fixed then).
    update: bool,
    /// No username caught (password-only page, or typed a page earlier): the user may type it.
    ask_username: bool,
    /// What saving would do for the username typed so far. Fixed while `update`.
    shown: SaveKind,
    recheck: Option<Task<()>>,
    username: Entity<InputState>,
    password: Entity<InputState>,
    vault: WeakEntity<VaultView>,
    error: Option<SharedString>,
    settled: Settled,
    /// Bumped when the question changes.
    question: u64,
    _subscriptions: Vec<Subscription>,
}

impl SaveOffer {
    /// `None` keeps what is shown (vault locked, or site on the never-save list).
    fn current(&self, cx: &Context<Self>) -> Option<SaveKind> {
        let username = self.username.read(cx).value().trim().to_owned();
        let password = self.password.read(cx).value().to_string();
        let vault = self.vault.upgrade()?;
        vault.read(cx).save_kind(&self.url, &username, &password)
    }

    fn recheck(&mut self, cx: &mut Context<Self>) -> bool {
        self.recheck = None;
        let Some(kind) = self.current(cx) else {
            return false;
        };
        if kind == self.shown {
            return false;
        }
        self.shown = kind;
        self.question += 1;
        self.error = None;
        cx.notify();
        true
    }

    fn typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.update {
            return;
        }
        self.recheck = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(RECHECK_DELAY).await;
            let _ = this.update(cx, |this, cx| this.recheck(cx));
        }));
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // What is shown is what gets saved: if it changed, show that first and let the user press
        // again.
        if !self.settled.ready() || (!self.update && self.recheck(cx)) {
            return;
        }
        if matches!(self.shown, SaveKind::Same(_)) {
            window.remove_window();
            return;
        }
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
        if !self.settled.ready() {
            return;
        }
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
        self.settled.drawn(self.question);
        // Everything but the close button drags the window.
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
        let heading: SharedString = match (&self.shown, self.update) {
            (SaveKind::Add, _) => t("Save this login?").into(),
            (SaveKind::Update(_), true) => t("Update password?").into(),
            (SaveKind::Update(title), false) => tr!("Update the password of “{title}”?", title).into(),
            (SaveKind::Same(title), _) => tr!("“{title}” already has this password", title).into(),
        };
        let primary = match self.shown {
            SaveKind::Add => t("Save"),
            SaveKind::Update(_) => t("Update"),
            SaveKind::Same(_) => t("Close"),
        };
        let adding = self.shown == SaveKind::Add;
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
                            .unwrap_or_else(|| theme::monogram(keycove_core::ItemKind::Login, &site_name(&self.url), 36.)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(heading),
                            )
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
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(label(t("Username")))
                    .child(username)
                    .when(self.ask_username, |field| {
                        field.child(
                            div()
                                .text_size(px(11.5))
                                .text_color(rgb(MUTE))
                                .child(t("Keycove couldn’t see a username on this page. Type it to complete the login, or leave it empty.")),
                        )
                    }),
            )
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
                        primary_button("offer-save", primary)
                            .flex_1()
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
            .when(adding, |body| {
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
    /// A newer offer replaces one still open.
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
        let ask_username = !update && username.expose().trim().is_empty();
        let height = px(if update {
            304.
        } else if ask_username {
            376.
        } else {
            338.
        });
        // Top right, where browsers ask about passwords, clear of the address bar.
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
        self.refresh_capture(cx);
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
            // Above the browser without taking keyboard focus from the page.
            focus: false,
            show: true,
            ..Default::default()
        };
        let opened = cx.open_window(options, |window, cx| {
            crate::platform::dark_frame(window);
            crate::platform::apply_capture_protection(window);
            crate::platform::keep_on_top(window);
            crate::platform::hide_window_buttons(window);
            let username_input = cx.new(|cx| {
                let mut input = InputState::new(window, cx).placeholder(t("No username"));
                input.set_value(username.expose().to_owned(), window, cx);
                input
            });
            if ask_username {
                // Focused once the user clicks into the window; it never steals focus from the page.
                username_input.update(cx, |field, cx| field.focus(window, cx));
            }
            let password_input = cx.new(|cx| {
                let mut input = InputState::new(window, cx).masked(true).on_copy(crate::platform::copy_and_wipe);
                input.set_value(password.expose().to_owned(), window, cx);
                input
            });
            let offer = cx.new(|cx| {
                let mut subscriptions = Vec::new();
                for input in [&username_input, &password_input] {
                    subscriptions.push(cx.subscribe_in(input, window, |this: &mut SaveOffer, _, event: &InputEvent, window, cx| {
                        if matches!(event, InputEvent::Change) {
                            this.typed(window, cx);
                        }
                    }));
                }
                // Locking drops the vault, and the question with it.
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
                    ask_username,
                    shown: if update { SaveKind::Update(String::new()) } else { SaveKind::Add },
                    recheck: None,
                    username: username_input,
                    password: password_input,
                    vault,
                    error: None,
                    settled: Settled::default(),
                    question: 0,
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
