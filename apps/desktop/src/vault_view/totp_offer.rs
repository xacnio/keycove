// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! "Keep this two-factor key?" window for a setup key or `otpauth://` link seen on a page.
//! Shows the next code so setup needs no phone. Backup codes copied on the site join the offer.

use keycove_i18n::{t, tr};
use super::VaultView;
use super::bridge_api::TotpTarget;
use crate::settled::Settled;
use crate::theme::{self, accent, accent_text, DANGER, DIM, LINE, LINE_STRONG, MUTE, TEXT, WARN, icon, primary_button, px};
use gpui::prelude::*;
use gpui::{AnyElement, Bounds, Context, Entity, FontWeight, MouseButton, SharedString, Subscription, TitlebarOptions, WeakEntity, Window, WindowBounds, WindowControlArea, WindowOptions, div, point, rgba, size};
use crate::theme::rgb;
use gpui_component::input::{Input, InputState};
use keycove_core::matching::{Place, placement};
use keycove_core::model::{BackupCode, host_of, site_name};
use keycove_core::{ItemId, SecretString};
use keycove_core::totp::{Totp, group_code, unix_seconds};
use std::time::{Duration, Instant};

/// Long enough to finish the setup.
const OFFER_LIFETIME: Duration = Duration::from_secs(600);
const VISIBLE_CHOICES: usize = 4;
const CHOICE_HEIGHT: f32 = 40.;
/// Copied backup codes wait this long for the site's key, and a kept key as long for codes.
const CODES_WAIT: Duration = Duration::from_secs(15 * 60);
/// Three lines tall.
const CODES_HEIGHT: f32 = 92.;

pub(super) struct TotpOffer {
    url: String,
    host: SharedString,
    icon: Option<String>,
    totp: Option<Totp>,
    /// Backup codes only, for this item (title) that just got the site's key.
    codes_for: Option<(ItemId, String)>,
    /// Asks whether this code (title), saved without an address, belongs to the site.
    belongs: Option<(ItemId, String)>,
    codes: Entity<InputState>,
    label: Option<SharedString>,
    targets: Vec<TotpTarget>,
    /// `None` keeps it as a standalone authenticator.
    chosen: Option<ItemId>,
    copied: Option<Instant>,
    vault: WeakEntity<VaultView>,
    error: Option<SharedString>,
    settled: Settled,
    /// `codes_for` already has codes; these take their place.
    replaces_codes: bool,
    _subscriptions: Vec<Subscription>,
}

struct Draft {
    replaces_codes: bool,
    url: String,
    icon: Option<String>,
    totp: Option<Totp>,
    codes_for: Option<(ItemId, String)>,
    belongs: Option<(ItemId, String)>,
    label: Option<SharedString>,
    targets: Vec<TotpTarget>,
    chosen: Option<ItemId>,
}

/// Scheme and host: codes only join what came from the same place, not a sibling subdomain.
pub(super) fn origin(url: &str) -> String {
    format!("{}://{}", url.split("://").next().unwrap_or_default(), host_of(url))
}

impl TotpOffer {
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settled.ready() {
            return;
        }
        let codes = self.codes.read(cx).value();
        let codes = Some(codes.trim()).filter(|codes| !codes.is_empty()).map(SecretString::new);
        let url = self.url.clone();
        let saved = if let Some((id, _)) = self.belongs {
            self.vault
                .update(cx, |vault, cx| vault.keep_code_site(id, &url, cx))
                .unwrap_or_else(|_| Err(t("Keycove is locked").into()))
        } else if let Some((id, _)) = self.codes_for {
            match codes {
                Some(codes) => self
                    .vault
                    .update(cx, |vault, cx| vault.save_backup_codes(id, Some(&url), codes, cx))
                    .unwrap_or_else(|_| Err(t("Keycove is locked").into())),
                None => Err(t("Paste backup codes").into()),
            }
        } else {
            let Some(totp) = self.totp.as_ref().map(Totp::duplicate) else {
                return;
            };
            let chosen = self.chosen;
            self.vault
                .update(cx, |vault, cx| vault.save_totp_from_browser(&url, chosen, totp, codes, cx))
                .unwrap_or_else(|_| Err(t("Keycove is locked").into()))
        };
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
        let copied = self.vault.update(cx, |vault, cx| vault.copy_and_clear(&code, cx).is_some()).unwrap_or(false);
        self.copied = copied.then(Instant::now);
        cx.notify();
    }

    fn render_code(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(totp) = self.totp.as_ref() else {
            return div().into_any_element();
        };
        let code = totp.code_now().map(|code| group_code(&code)).unwrap_or_default();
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
                    .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(t("Code requested by the site")))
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
                                    .text_color(rgb(accent_text()))
                                    .child(code),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgb(if remaining <= 5 { WARN } else { MUTE }))
                                    .child(tr!("{remaining} sec", remaining)),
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
            .when(on, |row| row.bg(theme::selected()))
            .when(!on, |row| row.hover(|style| style.bg(theme::hover())))
            .child(
                div()
                    .size(px(15.))
                    .flex_shrink_0()
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(if on { accent() } else { LINE_STRONG }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(on, |dot| dot.child(div().size(px(7.)).rounded_full().bg(rgb(accent())))),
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
                row.child(div().flex_shrink_0().text_size(px(10.5)).text_color(rgb(WARN)).child(t("replace existing")))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.chosen = id;
                this.error = None;
                cx.notify();
            }))
            .into_any_element()
    }
}

impl Render for TotpOffer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.settled.drawn(0);
        // Everything but the close button drags the window.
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

        let asks_site = self.belongs.is_some();
        let codes_only = self.codes_for.is_some() || asks_site;
        let codes = div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(DIM)).child(t("Backup codes")))
            .child(Input::new(&self.codes).h(px(CODES_HEIGHT)).font_family(theme::MONO).text_size(px(12.5)));
        let targets: Vec<(ItemId, String, String, bool)> =
            self.targets.iter().map(|target| (target.id, target.title.clone(), target.username.clone(), target.replaces)).collect();
        let destination = if let Some((_, title)) = &self.belongs {
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .text_size(px(12.))
                .text_color(rgb(DIM))
                .child(theme::well().px(px(12.)).py(px(9.)).font_family(theme::MONO).text_size(px(13.)).text_color(rgb(TEXT)).child(self.host.clone()))
                .child(tr!("“{title}” has no address, only a name like this site’s, and any site can have that name. If the address above is the right one, Keycove saves it to the code and doesn’t ask again.", title))
                .into_any_element()
        } else if let Some((_, title)) = &self.codes_for {
            div()
                .text_size(px(12.))
                .text_color(rgb(MUTE))
                .child(tr!("Save these codes separately from your notes in “{title}”, where you just added two-step verification.", title))
                .when(self.replaces_codes, |text| {
                    text.child(div().pt(px(4.)).text_color(rgb(WARN)).child(t("It already has backup codes. These replace them.")))
                })
                .into_any_element()
        } else if targets.is_empty() {
            div()
                .text_size(px(12.))
                .text_color(rgb(MUTE))
                .child(t("No login saved for this site. The code will be added as a separate Authenticator."))
                .into_any_element()
        } else {
            let mut choices: Vec<AnyElement> = targets
                .into_iter()
                .map(|(id, title, username, replaces)| self.choice(Some(id), title, username, replaces, cx))
                .collect();
            choices.push(self.choice(None, t("As a separate Authenticator").into(), String::new(), false, cx));
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(DIM)).child(t("Where should this go?")))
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
                            .unwrap_or_else(|| theme::monogram(keycove_core::ItemKind::Login, &site_name(&self.url), 36.)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(if asks_site {
                                t("Use this code here?")
                            } else if codes_only {
                                t("Add backup codes?")
                            } else {
                                t("Add two-step verification?")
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
            .when(!codes_only, |body| body.child(self.render_code(cx)))
            .child(destination)
            .when(!asks_site, |body| body.child(codes))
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
                            .child(t("Not now"))
                            .on_click(|_, window, _| window.remove_window()),
                    )
                    .child(
                        primary_button("totp-save", if asks_site { t("Allow") } else { t("Add") })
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
    /// A newer offer replaces one still open.
    pub(super) fn offer_totp(&mut self, url: String, totp: Totp, icon: Option<String>, cx: &mut Context<Self>) {
        self.note_totp_offered(&totp);
        let targets = self.totp_targets(&url, totp.account.as_deref());
        // A login that already has a key is never the default: replacing one must be deliberate.
        let chosen = targets.first().filter(|target| !target.replaces).map(|target| target.id);
        let label = match (totp.issuer.as_deref(), totp.account.as_deref()) {
            (Some(issuer), Some(account)) => Some(format!("{issuer} · {account}")),
            (Some(issuer), None) => Some(issuer.to_owned()),
            (None, Some(account)) => Some(account.to_owned()),
            (None, None) => None,
        }
        .map(SharedString::from);
        // Codes copied before the key showed (some sites hand them out first).
        let site = origin(&url);
        let codes = self
            .pending_backup_codes
            .take_if(|(pending, _, at)| *pending == site && at.elapsed() < CODES_WAIT)
            .map(|(_, codes, _)| codes);

        let choices = if targets.is_empty() { 0 } else { (targets.len() + 1).min(VISIBLE_CHOICES) };
        let list = if choices == 0 { 18. } else { 24. + choices as f32 * (CHOICE_HEIGHT + 2.) };
        let height = 262. + list + if label.is_some() { 16. } else { 0. } + CODES_HEIGHT + 34.;
        let draft = Draft {
            url,
            icon,
            totp: Some(totp),
            codes_for: None,
            belongs: None,
            label,
            targets,
            chosen,
            replaces_codes: false,
        };
        self.open_totp_window(draft, codes, height, cx);
    }

    /// Codes join the site's open offer, or are offered for the item that just got the site's
    /// key, or wait a while for the key to show.
    pub(super) fn receive_backup_codes(&mut self, url: &str, codes: SecretString, cx: &mut Context<Self>) {
        let site = origin(url);
        if let (Some(handle), Some(offer)) = (self.totp_offer, self.totp_offer_view.as_ref().and_then(WeakEntity::upgrade))
            && origin(&offer.read(cx).url) == site
        {
            let input = offer.read(cx).codes.clone();
            let _ = handle.update(cx, |_, window, cx| {
                input.update(cx, |input, cx| input.set_value(codes.expose().to_owned(), window, cx));
            });
            return;
        }
        let recent = self
            .recent_totp
            .as_ref()
            .filter(|(kept, _, at)| *kept == site && at.elapsed() < CODES_WAIT)
            .map(|(_, id, _)| *id);
        let item = recent.and_then(|id| Some((id, self.vault.as_ref()?.entry(id)?.overview.title.clone())));
        let Some((id, title)) = item else {
            self.pending_backup_codes = Some((site, codes, Instant::now()));
            return;
        };
        let replaces_codes =
            self.vault.as_ref().and_then(|vault| vault.details(id).ok()).is_some_and(|details| !details.backup_codes.is_empty());
        let draft = Draft {
            url: url.to_owned(),
            icon: self.vault.as_ref().and_then(|vault| vault.entry(id)?.overview.icon().map(str::to_owned)),
            totp: None,
            codes_for: Some((id, title)),
            belongs: None,
            label: None,
            targets: Vec::new(),
            chosen: Some(id),
            replaces_codes,
        };
        self.open_totp_window(draft, Some(codes), if replaces_codes { 322. } else { 300. } + CODES_HEIGHT, cx);
    }

    /// A page wants the code of an item that only shares the site's name.
    pub(super) fn ask_code_site(&mut self, url: String, id: ItemId, title: String, cx: &mut Context<Self>) {
        let icon = self.vault.as_ref().and_then(|vault| vault.entry(id)?.overview.icon().map(str::to_owned));
        let draft =
            Draft { url, icon, totp: None, codes_for: None, belongs: Some((id, title)), label: None, targets: Vec::new(), chosen: Some(id), replaces_codes: false };
        self.open_totp_window(draft, None, 300., cx);
    }

    fn keep_code_site(&mut self, id: ItemId, url: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let vault = self.vault.as_mut().ok_or(t("Keycove is locked"))?;
        keycove_core::linking::bind_named_code(vault, id, &[url]).map_err(|error| error.to_string())?;
        if self.selected == Some(id) {
            self.select(Some(id), cx);
        }
        self.notify_toast(t("Address saved. Pick the code again in the browser."), cx);
        cx.notify();
        Ok(())
    }

    /// Stores backup codes in their own field, apart from the notes. `url`: the page they came from,
    /// which the item must still belong to.
    pub(super) fn save_backup_codes(&mut self, id: ItemId, url: Option<&str>, codes: SecretString, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(vault) = self.vault.as_mut() else {
            return Err(t("Keycove is locked").into());
        };
        let fits = |entry: &keycove_core::vault::Entry| {
            entry.overview.active() && url.is_none_or(|url| placement(&entry.overview, url) == Some(Place::Here))
        };
        if !vault.entry(id).is_some_and(fits) {
            return Err(t("This login no longer belongs to this site").into());
        }
        let mut details = vault.details(id).map_err(|error| error.to_string())?;
        details.backup_codes = BackupCode::parse(codes.expose(), &details.backup_codes);
        if details.backup_codes.is_empty() {
            return Err(t("No code found").into());
        }
        let overview = vault.entry(id).ok_or(t("Item not found"))?.overview.clone();
        let title = overview.title.clone();
        vault.update(id, overview, Some(&details)).map_err(|error| error.to_string())?;
        self.recent_totp = None;
        if self.selected == Some(id) {
            self.select(Some(id), cx);
        }
        self.notify_toast(tr!("{title}: backup codes saved", title), cx);
        cx.notify();
        Ok(())
    }

    fn open_totp_window(&mut self, draft: Draft, codes: Option<SecretString>, height: f32, cx: &mut Context<Self>) {
        if let Some(open) = self.totp_offer.take() {
            let _ = open.update(cx, |_, window, _| window.remove_window());
        }
        self.totp_offer_view = None;
        let width = px(380.);
        let height = px(height);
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
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(t("Two-step verification · Keycove").into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            is_resizable: false,
            is_minimizable: false,
            // Above the browser without taking keyboard focus: the user types the code there.
            focus: false,
            show: true,
            ..Default::default()
        };
        self.refresh_capture(cx);
        let vault = cx.entity().downgrade();
        let mut made = None;
        let opened = cx.open_window(options, |window, cx| {
            crate::platform::dark_frame(window);
            crate::platform::apply_capture_protection(window);
            crate::platform::keep_on_top(window);
            crate::platform::hide_window_buttons(window);
            let codes_input = cx.new(|cx| {
                let mut input = InputState::new(window, cx)
                    .multi_line(true)
                    .on_copy(crate::platform::copy_and_wipe)
                    .placeholder(t("Optional backup codes from the site"));
                if let Some(codes) = &codes {
                    input.set_value(codes.expose().to_owned(), window, cx);
                }
                input
            });
            let view = cx.new(|cx| {
                let mut subscriptions = Vec::new();
                // Locking drops the vault, and the question with it.
                if let Some(vault) = vault.upgrade() {
                    subscriptions.push(cx.observe_release_in(&vault, window, |_, _, window, _| window.remove_window()));
                }
                // The code changes every period, the countdown every second.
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
                    host: host_of(&draft.url).into(),
                    url: draft.url,
                    icon: draft.icon,
                    totp: draft.totp,
                    codes_for: draft.codes_for,
                    belongs: draft.belongs,
                    codes: codes_input,
                    label: draft.label,
                    targets: draft.targets,
                    chosen: draft.chosen,
                    copied: None,
                    vault,
                    error: None,
                    settled: Settled::default(),
                    replaces_codes: draft.replaces_codes,
                    _subscriptions: subscriptions,
                }
            });
            made = Some(view.downgrade());
            cx.new(|cx| gpui_component::Root::new(view, window, cx))
        });
        match opened {
            Ok(handle) => {
                self.totp_offer = Some(handle);
                self.totp_offer_view = made;
            }
            Err(error) => self.notify_toast(tr!("Couldn’t open the 2FA window: {error}", error), cx),
        }
    }
}
