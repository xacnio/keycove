// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Browser requests: pairing approval, unlock, and routing the rest to the open vault.

use keycove_i18n::{t, tr};
use super::{Keycove, Phase, centered};
use crate::bridge::{self, Incoming};
use crate::theme::{self, accent_text, DIM, MONO, MUTE, icon, primary_button};
use futures::StreamExt;
use futures::channel::{mpsc, oneshot};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div};
use crate::theme::rgb;
use crate::theme::px;
use crate::store;
use keycove_bridge::{ErrorCode, Request, Response, VaultState};
use keycove_core::SecretString;
use keycove_crypto::SecretBytes;
use std::time::Duration;

pub(super) struct PendingPair {
    client: String,
    browser: SharedString,
    code: SharedString,
    reply: oneshot::Sender<Response>,
    serial: u64,
}

/// Failed master passwords from the unlock screen, the browser and the quick window. After a few
/// free tries each wait doubles, up to 15 minutes. Kept per profile in a file sealed with the device
/// key, so restarting the app doesn't start over.
#[derive(Default)]
pub(super) struct Attempts;

const FREE_TRIES: u32 = 3;
const FIRST_WAIT: Duration = Duration::from_secs(30);
const LONGEST_WAIT: Duration = Duration::from_secs(15 * 60);
const ATTEMPTS_MAGIC: &[u8] = b"KCUA1";

impl Attempts {
    fn path() -> std::path::PathBuf {
        store::profile_dir().join("unlock-attempts.sealed")
    }

    /// Failures and the end of the wait (Unix ms). A file that doesn't open counts as used-up free tries.
    fn read() -> (u32, i64) {
        let Ok(sealed) = std::fs::read(Self::path()) else {
            return (0, 0);
        };
        let plain = crate::platform::unprotect(&sealed).ok();
        let body = plain.as_ref().and_then(|plain| plain.expose().strip_prefix(ATTEMPTS_MAGIC));
        match body {
            Some(body) if body.len() == 12 => (
                u32::from_le_bytes(body[..4].try_into().unwrap_or_default()),
                i64::from_le_bytes(body[4..].try_into().unwrap_or_default()),
            ),
            _ => (FREE_TRIES, 0),
        }
    }

    pub(super) fn blocked(&self) -> Option<Duration> {
        let (_, until) = Self::read();
        let left = until.saturating_sub(keycove_core::now_ms());
        // A clock turned back can't stretch a wait past the longest one.
        (left > 0).then(|| Duration::from_millis(left as u64).min(LONGEST_WAIT))
    }

    pub(super) fn failed(&mut self) {
        let (failures, mut until) = Self::read();
        let failures = failures.saturating_add(1);
        if failures >= FREE_TRIES {
            let doublings = (failures - FREE_TRIES).min(8);
            let wait = (FIRST_WAIT * 2u32.pow(doublings)).min(LONGEST_WAIT);
            until = keycove_core::now_ms() + wait.as_millis() as i64;
        }
        let mut plain = ATTEMPTS_MAGIC.to_vec();
        plain.extend_from_slice(&failures.to_le_bytes());
        plain.extend_from_slice(&until.to_le_bytes());
        if let Ok(sealed) = crate::platform::protect(&plain) {
            let _ = store::write_private(&Self::path(), &sealed);
        }
    }

    pub(super) fn succeeded(&mut self) {
        let _ = std::fs::remove_file(Self::path());
    }
}

const PAIR_TIMEOUT: Duration = Duration::from_secs(120);

impl Keycove {
    pub(super) fn start_bridge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A demo run must not take the pipe or touch the browsers' registry.
        #[cfg(debug_assertions)]
        if crate::demo::enabled() {
            return;
        }
        let (sender, mut receiver) = mpsc::unbounded::<Incoming>();
        bridge::forget_legacy_pairings();
        bridge::start(sender);
        cx.spawn_in(window, async move |this, cx| {
            while let Some(incoming) = receiver.next().await {
                let handled = this.update_in(cx, |this, window, cx| this.on_browser(incoming, window, cx));
                if handled.is_err() {
                    break;
                }
            }
        })
        .detach();
        let _ = bridge::register_native_host();
    }

    #[cfg(debug_assertions)]
    pub(super) fn demo_pairing(&mut self) {
        let (reply, _) = oneshot::channel();
        self.pending_pair = Some(PendingPair {
            client: "demo".into(),
            browser: "Google Chrome".into(),
            code: "969 658".into(),
            reply,
            serial: 0,
        });
    }

    /// Demo: passwords typed in the popup in a row; answers go to `demo-browser-unlock.log`.
    #[cfg(debug_assertions)]
    pub(super) fn demo_browser_unlock(&mut self, attempts: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let mut log = String::new();
            for attempt in attempts {
                let (reply, answer) = oneshot::channel();
                let status = this.update_in(cx, |this, window, cx| {
                    let before = format!("{:?}", this.vault_state());
                    this.unlock_from_browser(SecretString::new(&attempt), None, reply, window, cx);
                    before
                });
                let Ok(before) = status else { return };
                let answer = answer.await.map(|response| format!("{response:?}")).unwrap_or_default();
                let after = this.update(cx, |this, _| format!("{:?}", this.vault_state())).unwrap_or_default();
                log.push_str(&format!("{before} -> {answer} -> {after}\n"));
            }
            let _ = std::fs::write(store::app_dir().join("demo-browser-unlock.log"), log);
        })
        .detach();
    }

    fn vault_state(&self) -> VaultState {
        match self.phase {
            Phase::Setup { .. } => VaultState::Setup,
            Phase::Open(_) => VaultState::Unlocked,
            _ => VaultState::Locked,
        }
    }

    fn on_browser(&mut self, incoming: Incoming, window: &mut Window, cx: &mut Context<Self>) {
        let Incoming { envelope, reply, system } = incoming;
        // System AutoFill only asks for the focused field, so it needs no pairing, and may ask nothing else.
        let paired = system || bridge::is_paired(&envelope);
        if system && !system_may_ask(&envelope.request) {
            let _ = reply.send(Response::error(ErrorCode::Denied, t("Not available to the system’s AutoFill")));
            return;
        }
        let response = match envelope.request {
            Request::Status => {
                // Popup unlock is only for a paired browser.
                let (password_unlock, hello) = match &self.phase {
                    Phase::Unlock { vault: Some(_), secret_key, .. } if paired => {
                        (secret_key.is_none(), crate::hello::is_ready(crate::hello::Slot::Vault))
                    }
                    _ => (false, false),
                };
                Response::Status {
                    state: self.vault_state(),
                    paired,
                    reduce_motion: crate::motion::reduced(),
                    password_unlock,
                    hello,
                }
            }
            Request::Pair { .. } if system => Response::error(ErrorCode::BadRequest, t("Invalid pairing request")),
            Request::Pair { browser, code } => {
                let client = envelope.client.unwrap_or_default();
                if self.vault_state() != VaultState::Unlocked {
                    Response::error(ErrorCode::Locked, t("Unlock Keycove first to pair"))
                } else if client.is_empty() || client.len() > 64 || code.len() > 16 || browser.len() > 40 {
                    Response::error(ErrorCode::BadRequest, t("Invalid pairing request"))
                } else {
                    self.ask_to_pair(client, browser, code, reply, window, cx);
                    return;
                }
            }
            // Passkeys only via system AutoFill, which verified the page belongs to the site.
            Request::PasskeyList { .. } | Request::PasskeyAssert { .. } | Request::PasskeyCreate { .. } if !system => {
                Response::error(ErrorCode::Denied, t("Passkeys are offered only through the system’s AutoFill"))
            }
            _ if !paired => Response::error(ErrorCode::NotPaired, t("This browser isn’t paired with Keycove")),
            Request::Unlock => {
                self.raise(window, cx);
                if matches!(self.phase, Phase::Unlock { .. }) {
                    self.unlock_with_hello(window, cx);
                }
                Response::Ok
            }
            Request::UnlockPassword { password } => {
                self.unlock_from_browser(password, None, reply, window, cx);
                return;
            }
            Request::UnlockHello => {
                if self.vault_state() == VaultState::Unlocked {
                    Response::Ok
                } else {
                    self.hello_unlock(Some(reply), window, cx);
                    return;
                }
            }
            Request::Launch => Response::Ok,
            // Needs no vault, so it works while locked.
            Request::SameSite { url, other } => Response::SameSite { same: keycove_core::model::same_site(&url, &other) },
            Request::NewLogin { url, icon } => match &self.phase {
                Phase::Open(view) => view.update(cx, |view, cx| view.new_login_from_browser(&url, icon.as_deref(), cx)),
                _ => Response::error(ErrorCode::Locked, t("Keycove is locked")),
            },
            request => match &self.phase {
                // Newer optional passkey fields ride on the envelope.
                Phase::Open(view) => view.update(cx, |view, cx| view.answer_browser(request, &envelope.passkey, cx)),
                _ => Response::error(ErrorCode::Locked, t("Keycove is locked")),
            },
        };
        let _ = reply.send(response);
    }

    /// The window stays as is (in the tray if started for the browser).
    pub(super) fn unlock_from_browser(
        &mut self,
        password: SecretString,
        legacy: Option<SecretBytes>,
        reply: oneshot::Sender<Response>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let refuse = |reply: oneshot::Sender<Response>, code, message: String| {
            let _ = reply.send(Response::error(code, message));
        };
        if self.vault_state() == VaultState::Unlocked {
            let _ = reply.send(Response::Ok);
            return;
        }
        if let Some(wait) = self.unlock_attempts.blocked() {
            return refuse(reply, ErrorCode::TryLater, tr!("Too many failed attempts. Try again in {seconds} {seconds|second|seconds}.", seconds = wait.as_secs() + 1));
        }
        if password.is_empty() || password.len() > 1024 {
            return refuse(reply, ErrorCode::BadRequest, t("Enter your master password.").into());
        }
        if self.busy {
            return refuse(reply, ErrorCode::Failed, t("Keycove is unlocking.").into());
        }
        // A device without its Secret Key asks for it in the app window.
        let Phase::Unlock { vault: vault @ Some(_), secret_key: None, .. } = &mut self.phase else {
            return refuse(reply, ErrorCode::Failed, t("Open your vault in Keycove to continue.").into());
        };
        let Some(key) = store::load_secret_key() else {
            return refuse(reply, ErrorCode::Failed, t("Your Secret Key isn’t on this device. Open your vault in Keycove.").into());
        };
        let Some(locked) = vault.take() else {
            return;
        };
        let typed = crate::secure_input::Typed { text: SecretBytes::from_slice(password.expose().as_bytes()), legacy };
        drop(password);
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { typed.unlock(locked, &key) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                let answer = match result {
                    Ok(vault) => {
                        this.open(vault, window, cx);
                        Response::Ok
                    }
                    Err(failed) => {
                        let wrong = matches!(failed.error, keycove_core::Error::WrongCredentials);
                        if let Phase::Unlock { vault, .. } = &mut this.phase {
                            *vault = Some(*failed.vault);
                        }
                        if wrong {
                            this.unlock_attempts.failed();
                            Response::error(ErrorCode::WrongPassword, t("Incorrect master password."))
                        } else {
                            Response::error(ErrorCode::Failed, failed.error.to_string())
                        }
                    }
                };
                let _ = reply.send(answer);
                cx.notify();
            });
        })
        .detach();
    }

    fn ask_to_pair(
        &mut self,
        client: String,
        browser: String,
        code: String,
        reply: oneshot::Sender<Response>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(previous) = self.pending_pair.take() {
            let _ = previous.reply.send(Response::error(ErrorCode::Denied, t("A new request came in")));
        }
        self.pair_serial += 1;
        let serial = self.pair_serial;
        self.pending_pair = Some(PendingPair {
            client,
            browser: browser.into(),
            code: code.into(),
            reply,
            serial,
        });
        self.raise(window, cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAIR_TIMEOUT).await;
            let _ = this.update(cx, |this, cx| {
                if this.pending_pair.as_ref().is_some_and(|pending| pending.serial == serial)
                    && let Some(pending) = this.pending_pair.take()
                {
                    let _ = pending
                        .reply
                        .send(Response::error(ErrorCode::Denied, t("The request timed out before you approved it in Keycove")));
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// A window back from the tray shows asynchronously: take the foreground again once visible.
    pub(super) fn raise(&self, window: &mut Window, cx: &mut Context<Self>) {
        crate::platform::show_in_dock(true);
        crate::platform::bring_to_front(window);
        cx.spawn_in(window, async move |_, cx| {
            cx.background_executor().timer(Duration::from_millis(200)).await;
            let _ = cx.update(|window, _| crate::platform::bring_to_front(window));
        })
        .detach();
    }

    fn answer_pair(&mut self, approve: bool, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_pair.take() else {
            return;
        };
        let response = if approve {
            match bridge::pair(&pending.client, &pending.browser) {
                Ok(token) => Response::Paired { token },
                Err(error) => Response::error(ErrorCode::Failed, error),
            }
        } else {
            Response::error(ErrorCode::Denied, t("Pairing declined"))
        };
        let _ = pending.reply.send(response);
        cx.notify();
    }

    pub(super) fn cancel_pairing(&mut self) {
        if let Some(pending) = self.pending_pair.take() {
            let _ = pending.reply.send(Response::error(ErrorCode::Locked, t("Keycove locked")));
        }
    }

    pub(super) fn render_pairing(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pending = self.pending_pair.as_ref()?;
        let dialog = theme::float_pane()
            .w(px(400.))
            .rounded(px(12.))
            .p(px(24.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .size(px(44.))
                    .rounded(px(10.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(theme::RAISED))
                    .border_1()
                    .border_color(rgb(theme::LINE))
                    .child(icon("Globe", DIM, 20.)),
            )
            .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(t("Connect browser")))
            .child(
                div()
                    .text_center()
                    .text_size(px(12.))
                    .text_color(rgb(DIM))
                    .child(tr!("The Keycove extension in {browser} wants to connect to your vault. Approve only if this code matches the one in the extension.", browser = pending.browser)),
            )
            .child(
                div()
                    .my(px(6.))
                    .px(px(18.))
                    .py(px(10.))
                    .rounded(px(8.))
                    .bg(theme::field())
                    .border_1()
                    .border_color(rgb(theme::LINE))
                    .font_family(MONO)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(24.))
                    .text_color(rgb(accent_text()))
                    .child(pending.code.clone()),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(MUTE))
                    .child(t("Decline if you didn’t make this request.")),
            )
            .child(
                div()
                    .mt(px(6.))
                    .w_full()
                    .flex()
                    .gap(px(8.))
                    .child(
                        theme::secondary_button("pair-deny")
                            .flex_1()
                            .h(px(40.))
                            .justify_center()
                            .child(t("Decline"))
                            .on_click(cx.listener(|this, _, _, cx| this.answer_pair(false, cx))),
                    )
                    .child(
                        primary_button("pair-approve", t("Approve"))
                            .flex_1()
                            .on_click(cx.listener(|this, _, _, cx| this.answer_pair(true, cx))),
                    ),
            );
        let serial = self.pair_serial;
        let dialog = crate::motion::enter(dialog, SharedString::from(format!("pair-dialog-{serial}")), 12.);
        Some(crate::motion::fade(
            div()
                .id("pairing")
                .absolute()
                .inset_0()
                .occlude()
                .child(theme::veil(false))
                .child(centered(dialog)),
            SharedString::from(format!("pair-backdrop-{serial}")),
        ))
    }
}

/// What the macOS AutoFill extension sends: status, the list for the focused field, one fill, a code,
/// unlocking and passkeys. Saving, copying, pairing and the rest need a paired browser.
fn system_may_ask(request: &Request) -> bool {
    matches!(
        request,
        Request::Status
            | Request::Unlock
            | Request::UnlockPassword { .. }
            | Request::List { .. }
            | Request::CodeList { .. }
            | Request::Fill { .. }
            | Request::Totp { .. }
            | Request::PasskeyList { .. }
            | Request::PasskeyAssert { .. }
            | Request::PasskeyCreate { .. }
    )
}
