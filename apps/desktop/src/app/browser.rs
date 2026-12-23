// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Browser requests: pairing approval, unlock, and routing the rest to the open vault.

use keycove_i18n::t;
use super::{Keycove, Phase};
use crate::attempts::{self, Asked};
use crate::bridge::{self, Incoming};
use crate::corner::{Need, PairCard};
use futures::StreamExt;
use futures::channel::{mpsc, oneshot};
use gpui::{Context, SharedString, Window};
use crate::store;
use keycove_bridge::browser::Browser;
use keycove_bridge::{ErrorCode, Request, Response, VaultState};
use keycove_core::SecretString;
use keycove_crypto::SecretBytes;
use std::time::Duration;

pub(super) struct PendingPair {
    client: String,
    browser: Browser,
    /// Empty from a known browser: its signature says more than a code.
    code: SharedString,
    reply: oneshot::Sender<Response>,
    serial: u64,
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
    pub(super) fn demo_pairing(&mut self, verified: bool) {
        let (reply, _) = oneshot::channel();
        let (name, program) = if verified {
            ("Google Chrome", r"C:\Program Files\Google\Chrome\Application\chrome.exe")
        } else {
            ("thorium.exe", r"C:\Users\Ada\AppData\Local\Thorium\Application\thorium.exe")
        };
        self.pending_pair = Some(PendingPair {
            client: "demo".into(),
            browser: Browser {
                name: name.into(),
                program: program.into(),
                signer: verified.then(|| "Google LLC".into()),
                verified,
                key: name.into(),
            },
            code: if verified { "" } else { "969 658" }.into(),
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
        let Incoming { envelope, reply, system, browser } = incoming;
        // System AutoFill only asks for the focused field, so it needs no pairing, and may ask nothing else.
        let paired = system || browser.as_ref().is_some_and(|browser| bridge::is_paired(&envelope, browser));
        if !system && browser.is_none() {
            let _ = reply.send(Response::error(ErrorCode::Denied, t("Keycove answers only web browsers")));
            return;
        }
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
                    known_browser: browser.is_some_and(|browser| browser.verified),
                }
            }
            Request::Pair { .. } if system => Response::error(ErrorCode::BadRequest, t("Invalid pairing request")),
            // The browser's name comes from its program, not from what the request says.
            Request::Pair { code, .. } => {
                let client = envelope.client.unwrap_or_default();
                let Some(browser) = browser else { return };
                // From a browser we know, the corner window asks for the master password first.
                if self.vault_state() != VaultState::Unlocked && !(browser.verified && self.corner_unlocks()) {
                    Response::error(ErrorCode::Locked, t("Unlock Keycove first to pair"))
                } else if client.is_empty() || client.len() > 64 || code.len() > 16 || (code.is_empty() && !browser.verified) {
                    Response::error(ErrorCode::BadRequest, t("Invalid pairing request"))
                } else {
                    self.ask_to_pair(client, browser, code, reply, cx);
                    return;
                }
            }
            // Passkeys only via system AutoFill, which verified the page belongs to the site.
            Request::PasskeyList { .. } | Request::PasskeyAssert { .. } | Request::PasskeyCreate { .. } if !system => {
                Response::error(ErrorCode::Denied, t("Passkeys are offered only through the system’s AutoFill"))
            }
            _ if !paired => Response::error(ErrorCode::NotPaired, t("This browser isn’t paired with Keycove")),
            Request::Unlock => {
                match browser {
                    Some(_) if self.vault_state() == VaultState::Unlocked => {}
                    // Asked in the small window by the pointer; the Keycove window stays as it is.
                    Some(browser) if self.corner_unlocks() => self.ask_unlock(browser.name, cx),
                    _ => {
                        self.raise(window, cx);
                        if matches!(self.phase, Phase::Unlock { .. }) {
                            self.unlock_with_hello(window, cx);
                        }
                    }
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
        if let Some(message) = attempts::blocked(Asked::Master) {
            return refuse(reply, ErrorCode::TryLater, message);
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
                            attempts::failed(Asked::Master);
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
        browser: Browser,
        code: String,
        reply: oneshot::Sender<Response>,
        cx: &mut Context<Self>,
    ) {
        if let Some(previous) = self.pending_pair.take() {
            let _ = previous.reply.send(Response::error(ErrorCode::Denied, t("A new request came in")));
        }
        self.pair_serial += 1;
        let serial = self.pair_serial;
        self.pending_pair = Some(PendingPair {
            client,
            browser,
            code: code.into(),
            reply,
            serial,
        });
        // The corner window asks; the Keycove window stays as it is.
        self.open_corner_by_pointer(cx);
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

    /// The corner window was closed without an answer.
    pub(super) fn dismiss_pairing(&mut self, cx: &mut Context<Self>) {
        self.answer_pair(false, cx);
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

    pub(super) fn waiting_browser(&self) -> Option<String> {
        self.pending_pair.as_ref().map(|pending| pending.browser.name.clone())
    }

    pub(super) fn pair_need(&self) -> Option<Need> {
        let pending = self.pending_pair.as_ref()?;
        Some(Need::Pair(PairCard {
            serial: pending.serial,
            browser: pending.browser.clone(),
            code: pending.code.clone(),
        }))
    }

    pub(crate) fn corner_pair(&mut self, serial: u64, approve: bool, cx: &mut Context<Self>) {
        if self.pending_pair.as_ref().is_some_and(|pending| pending.serial == serial) && matches!(self.phase, Phase::Open(_)) {
            self.answer_pair(approve, cx);
        }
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
