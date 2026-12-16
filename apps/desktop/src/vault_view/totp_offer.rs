//! "Keep this two-factor key?": asked in a small Keycove window of its own when a page that
//! sets up two-factor sign-in shows the key to type by hand (or an `otpauth://` link). The
//! window shows the code the site asks for next, so setting it up needs no phone, and keeps the
//! key with the site's login, or on its own, only if the person agrees.

use super::VaultView;
use super::bridge_api::TotpTarget;
use crate::theme::{self, ACCENT, ACCENT_TEXT, DANGER, DIM, LINE, LINE_STRONG, MUTE, TEXT, WARN, icon, primary_button, px};
use gpui::prelude::*;
use gpui::{
    AnyElement, Bounds, Context, FontWeight, MouseButton, SharedString, Subscription, TitlebarOptions, WeakEntity,
    Window, WindowBounds, WindowControlArea, WindowOptions, div, point, rgb, rgba, size,
};
use keycove_core::ItemId;
use keycove_core::model::{host_of, site_name};
use keycove_core::totp::{Totp, unix_seconds};
use std::time::{Duration, Instant};

/// Unanswered offers close by themselves after this long: long enough to finish the setup.
const OFFER_LIFETIME: Duration = Duration::from_secs(600);
/// Logins listed before the list scrolls.
const VISIBLE_CHOICES: usize = 4;
const CHOICE_HEIGHT: f32 = 40.;

struct TotpOffer {
    url: String,
    host: SharedString,
    icon: Option<String>,
    /// Taken when saved.
    totp: Option<Totp>,
    /// Issuer and account the key names, if any.
    label: Option<SharedString>,
    targets: Vec<TotpTarget>,
    /// The login to keep the key with; `None` keeps it as an authenticator of its own.
    chosen: Option<ItemId>,
    copied: Option<Instant>,
    vault: WeakEntity<VaultView>,
    error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl TotpOffer {
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A copy goes in (through its setup link, which carries every setting), so the key is
        // still here to try another choice if saving fails.
        let Some(totp) = self.totp.as_ref().and_then(|totp| Totp::from_uri(&totp.to_uri()).ok()) else {
            return;
        };
        let url = self.url.clone();
        let chosen = self.chosen;
        let saved = self
            .vault
            .update(cx, |vault, cx| vault.save_totp_from_browser(&url, chosen, totp, cx))
            .unwrap_or_else(|_| Err("Keycove kilitli".into()));
        match saved {
            Ok(()) => window.remove_window(),
            Err(error) => {
                self.error = Some(error.into());
                cx.notify();
            }
        }
    }

    fn copy_code(&mut self, cx: &mut Context<Self>) {
        let Some(code) = self.totp.as_ref().and_then(|totp| totp.code_now().ok()) else {
            return;
        };
        let _ = self.vault.update(cx, |vault, cx| {
            vault.copy_and_clear(&code, cx);
        });
        self.copied = Some(Instant::now());
        cx.notify();
    }

    fn render_code(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(totp) = self.totp.as_ref() else {
            return div().into_any_element();
        };
        let code = totp.code_now().map(|code| group_digits(&code)).unwrap_or_default();
        let remaining = totp.remaining_at(unix_seconds());
        let copied = self.copied.is_some_and(|at| at.elapsed() < Duration::from_secs(2));
        theme::well()
            .px(px(14.))
            .py(px(10.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child("Sitenin istediği kod"))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(8.))
                            .child(
                                div()
                                    .font_family(theme::MONO)
                                    .text_size(px(24.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(ACCENT_TEXT))
                                    .child(code),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgb(if remaining <= 5 { WARN } else { MUTE }))
                                    .child(format!("{remaining} sn")),
                            ),
                    )
                    .children(self.label.clone().map(|label| {
                        div()
                            .text_size(px(11.5))
                            .text_color(rgb(MUTE))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(label)
                    })),
            )
            .child(
                theme::icon_button("totp-copy", if copied { "Check" } else { "Copy" }, if copied { theme::SUCCESS } else { DIM })
                    .on_click(cx.listener(|this, _, _, cx| this.copy_code(cx))),
            )
            .into_any_element()
    }

    fn choice(&self, id: Option<ItemId>, title: String, detail: String, replaces: bool, cx: &mut Context<Self>) -> AnyElement {
        let on = self.chosen == id;
        let key = id.map_or_else(|| "alone".to_owned(), |id| id.to_string());
        theme::tabbable(div().id(SharedString::from(format!("totp-choice-{key}"))))
            .h(px(CHOICE_HEIGHT))
            .flex_shrink_0()
            .px(px(10.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .cursor_pointer()
            .when(on, |row| row.bg(rgb(theme::SELECTED)))
            .when(!on, |row| row.hover(|style| style.bg(rgb(theme::HOVER))))
            .child(
                div()
                    .size(px(15.))
                    .flex_shrink_0()
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(if on { ACCENT } else { LINE_STRONG }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(on, |dot| dot.child(div().size(px(7.)).rounded_full().bg(rgb(ACCENT)))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).overflow_hidden().text_ellipsis().whitespace_nowrap().child(title))
                    .when(!detail.is_empty(), |text| {
                        text.child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(MUTE))
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(detail),
                        )
                    }),
            )
            .when(replaces, |row| {
                row.child(div().flex_shrink_0().text_size(px(10.5)).text_color(rgb(WARN)).child("var olanın yerine"))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.chosen = id;
                this.error = None;
                cx.notify();
            }))
            .into_any_element()
    }
}

/// "482913" → "482 913", "12345678" → "1234 5678".
fn group_digits(code: &str) -> String {
    let half = if code.len() == 8 { 4 } else { 3 };
    let mut grouped = String::new();
    for (index, digit) in code.chars().enumerate() {
        if index > 0 && index % half == 0 {
            grouped.push(' ');
        }
        grouped.push(digit);
    }
    grouped
}

impl Render for TotpOffer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Everything but the close button moves the window.
        let titlebar = div()
            .h(px(36.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .bg(rgb(theme::SIDEBAR))
            .border_b_1()
            .border_color(rgb(LINE))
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
                    .id("totp-offer-close")
                    .h_full()
                    .w(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover(|style| style.bg(rgba(0xc42b1cff)))
                    .child(icon("WindowClose", DIM, 14.))
                    .on_click(|_, window, _| window.remove_window()),
            );

        let targets: Vec<(ItemId, String, String, bool)> =
            self.targets.iter().map(|target| (target.id, target.title.clone(), target.username.clone(), target.replaces)).collect();
        let destination = if targets.is_empty() {
            div()
                .text_size(px(12.))
                .text_color(rgb(MUTE))
                .child("Bu site için kayıtlı giriş yok; ayrı bir doğrulayıcı olarak eklenir.")
                .into_any_element()
        } else {
            let mut choices: Vec<AnyElement> = targets
                .into_iter()
                .map(|(id, title, username, replaces)| self.choice(Some(id), title, username, replaces, cx))
                .collect();
            choices.push(self.choice(None, "Ayrı doğrulayıcı olarak".into(), String::new(), false, cx));
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(DIM)).child("Nereye eklensin?"))
                .child(
                    div()
                        .id("totp-choices")
                        .max_h(px(VISIBLE_CHOICES as f32 * (CHOICE_HEIGHT + 2.)))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .children(choices),
                )
                .into_any_element()
        };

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
                            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child("İki adımlı doğrulama eklensin mi?"))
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
            .child(self.render_code(cx))
            .child(destination)
            .children(self.error.clone().map(|error| div().text_size(px(12.)).text_color(rgb(DANGER)).child(error)))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .pt(px(2.))
                    .child(
                        theme::secondary_button("totp-later")
                            .flex_1()
                            .h(px(36.))
                            .child("Şimdi değil")
                            .on_click(|_, window, _| window.remove_window()),
                    )
                    .child(
                        primary_button("totp-save", "Ekle")
                            .flex_1()
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::PANEL))
            .text_color(rgb(TEXT))
            .font_family("Geist")
            .text_size(px(13.))
            .child(titlebar)
            .child(crate::motion::enter(body, "totp-offer-body", 8.))
    }
}

impl VaultView {
    /// Asks in Keycove's own window whether to keep a two-factor key a page on `url` showed.
    /// A newer offer replaces one still open.
    pub(super) fn offer_totp(&mut self, url: String, totp: Totp, icon: Option<String>, cx: &mut Context<Self>) {
        if let Some(open) = self.totp_offer.take() {
            let _ = open.update(cx, |_, window, _| window.remove_window());
        }
        self.note_totp_offered(&totp);
        let targets = self.totp_targets(&url, totp.account.as_deref());
        // A login that already has a key is never the default: replacing one is chosen on purpose.
        let chosen = targets.first().filter(|target| !target.replaces).map(|target| target.id);
        let label = match (totp.issuer.as_deref(), totp.account.as_deref()) {
            (Some(issuer), Some(account)) => Some(format!("{issuer} · {account}")),
            (Some(issuer), None) => Some(issuer.to_owned()),
            (None, Some(account)) => Some(account.to_owned()),
            (None, None) => None,
        }
        .map(SharedString::from);

        let width = px(380.);
        let choices = if targets.is_empty() { 0 } else { (targets.len() + 1).min(VISIBLE_CHOICES) };
        let list = if choices == 0 { 18. } else { 24. + choices as f32 * (CHOICE_HEIGHT + 2.) };
        let height = px(262. + list + if label.is_some() { 16. } else { 0. });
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
                title: Some("İki adımlı doğrulama · Keycove".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            is_resizable: false,
            is_minimizable: false,
            // Shown above the browser without taking the keyboard from the page: the person
            // types the code there.
            focus: false,
            show: true,
            ..Default::default()
        };
        let opened = cx.open_window(options, |window, cx| {
            crate::platform::dark_frame(window);
            crate::platform::exclude_from_capture(window);
            crate::platform::keep_on_top(window);
            let offer = cx.new(|cx| {
                let mut subscriptions = Vec::new();
                // Locking drops the open vault: the question goes with it.
                if let Some(vault) = vault.upgrade() {
                    subscriptions.push(cx.observe_release_in(&vault, window, |_, _, window, _| window.remove_window()));
                }
                // The code changes every period; the countdown every second.
                cx.spawn_in(window, async move |this, cx| {
                    let started = Instant::now();
                    loop {
                        cx.background_executor().timer(Duration::from_secs(1)).await;
                        if started.elapsed() >= OFFER_LIFETIME {
                            let _ = cx.update(|window, _| window.remove_window());
                            break;
                        }
                        if this.update(cx, |_, cx| cx.notify()).is_err() {
                            break;
                        }
                    }
                })
                .detach();
                TotpOffer {
                    url,
                    host,
                    icon,
                    totp: Some(totp),
                    label,
                    targets,
                    chosen,
                    copied: None,
                    vault,
                    error: None,
                    _subscriptions: subscriptions,
                }
            });
            cx.new(|cx| gpui_component::Root::new(offer, window, cx))
        });
        match opened {
            Ok(handle) => self.totp_offer = Some(handle),
            Err(error) => self.notify_toast(format!("2FA penceresi açılamadı: {error}"), cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::group_digits;

    #[test]
    fn groups_codes_for_reading() {
        assert_eq!(group_digits("482913"), "482 913");
        assert_eq!(group_digits("12345678"), "1234 5678");
        assert_eq!(group_digits("1234567"), "123 456 7");
    }
}
