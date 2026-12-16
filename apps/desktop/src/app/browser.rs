//! Browser requests at the root: pairing approval, unlock requests, and routing the rest to the
//! open vault.

use super::{Keycove, Phase, centered};
use crate::bridge::{self, Incoming};
use crate::theme::{self, ACCENT_TEXT, DIM, MONO, MUTE, icon, panel, primary_button};
use futures::StreamExt;
use futures::channel::{mpsc, oneshot};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, rgb, rgba};
use crate::theme::px;
use crate::store;
use keycove_bridge::{ErrorCode, Request, Response, VaultState};
use keycove_core::SecretString;
use keycove_crypto::SecretBytes;
use std::time::{Duration, Instant};

pub(super) struct PendingPair {
    client: String,
    browser: SharedString,
    code: SharedString,
    reply: oneshot::Sender<Response>,
    serial: u64,
}

/// Wrong master passwords typed in the browser. The first few are free; after them each try
/// waits twice as long as the last, up to a quarter of an hour. Keycove's own unlock screen is
/// not slowed: whoever sits at it can already see the vault's window.
#[derive(Default)]
pub(super) struct Attempts {
    failures: u32,
    wait_until: Option<Instant>,
}

const FREE_TRIES: u32 = 3;
const FIRST_WAIT: Duration = Duration::from_secs(30);
const LONGEST_WAIT: Duration = Duration::from_secs(15 * 60);

impl Attempts {
    fn blocked(&self) -> Option<Duration> {
        self.wait_until.and_then(|until| until.checked_duration_since(Instant::now()))
    }

    fn failed(&mut self) {
        self.failures += 1;
        if self.failures >= FREE_TRIES {
            let doublings = (self.failures - FREE_TRIES).min(8);
            let wait = (FIRST_WAIT * 2u32.pow(doublings)).min(LONGEST_WAIT);
            self.wait_until = Some(Instant::now() + wait);
        }
    }
}

/// How long a pairing request waits for the user.
const PAIR_TIMEOUT: Duration = Duration::from_secs(120);

impl Keycove {
    /// Starts the pipe server and the loop that answers it on the UI thread.
    pub(super) fn start_bridge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A demo run must not take the pipe from the real app, nor touch the browsers' registry.
        #[cfg(debug_assertions)]
        if crate::demo::enabled() {
            return;
        }
        let (sender, mut receiver) = mpsc::unbounded::<Incoming>();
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

    /// Demo: the pairing dialog as a browser would raise it.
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

    /// Demo: master passwords typed in the popup one after another, each answer written to
    /// `demo-browser-unlock.log` in the data folder.
    #[cfg(debug_assertions)]
    pub(super) fn demo_browser_unlock(&mut self, attempts: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let mut log = String::new();
            for attempt in attempts {
                let (reply, answer) = oneshot::channel();
                let status = this.update_in(cx, |this, window, cx| {
                    let before = format!("{:?}", this.vault_state());
                    this.unlock_from_browser(SecretString::new(&attempt), reply, window, cx);
                    before
                });
                let Ok(before) = status else { return };
                let answer = answer.await.map(|response| format!("{response:?}")).unwrap_or_default();
                let after = this.update(cx, |this, _| format!("{:?}", this.vault_state())).unwrap_or_default();
                log.push_str(&format!("{before} -> {answer} -> {after}\n"));
            }
            let _ = std::fs::write(store::data_dir().join("demo-browser-unlock.log"), log);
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
        let Incoming { envelope, reply } = incoming;
        let paired = bridge::is_paired(&envelope);
        let response = match envelope.request {
            Request::Status => {
                // The ways the popup itself can unlock: only for a paired browser.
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
            Request::Pair { browser, code } => {
                let client = envelope.client.unwrap_or_default();
                if self.vault_state() != VaultState::Unlocked {
                    Response::error(ErrorCode::Locked, "Eşleştirmek için önce Keycove'un kilidini aç")
                } else if client.is_empty() || client.len() > 64 || code.len() > 16 || browser.len() > 40 {
                    Response::error(ErrorCode::BadRequest, "geçersiz eşleştirme isteği")
                } else {
                    self.ask_to_pair(client, browser, code, reply, window, cx);
                    return;
                }
            }
            _ if !paired => Response::error(ErrorCode::NotPaired, "Bu tarayıcı Keycove ile eşleştirilmemiş"),
            Request::Unlock => {
                self.raise(window, cx);
                if matches!(self.phase, Phase::Unlock { .. }) {
                    self.unlock_with_hello(window, cx);
                }
                Response::Ok
            }
            Request::UnlockPassword { password } => {
                self.unlock_from_browser(password, reply, window, cx);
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
            Request::NewLogin { url, icon } => match &self.phase {
                Phase::Open(view) => view.update(cx, |view, cx| view.new_login_from_browser(&url, icon.as_deref(), cx)),
                _ => Response::error(ErrorCode::Locked, "Keycove kilitli"),
            },
            request => match &self.phase {
                Phase::Open(view) => view.update(cx, |view, cx| view.answer_browser(request, cx)),
                _ => Response::error(ErrorCode::Locked, "Keycove kilitli"),
            },
        };
        let _ = reply.send(response);
    }

    /// Unlocks with the master password typed in the browser. The window stays as it is: in the
    /// tray when Keycove was started for the browser.
    pub(super) fn unlock_from_browser(&mut self, password: SecretString, reply: oneshot::Sender<Response>, window: &mut Window, cx: &mut Context<Self>) {
        let refuse = |reply: oneshot::Sender<Response>, code, message: String| {
            let _ = reply.send(Response::error(code, message));
        };
        if self.vault_state() == VaultState::Unlocked {
            let _ = reply.send(Response::Ok);
            return;
        }
        if let Some(wait) = self.browser_unlock.blocked() {
            return refuse(reply, ErrorCode::TryLater, format!("Çok fazla yanlış deneme; {} saniye sonra yeniden dene.", wait.as_secs() + 1));
        }
        if password.is_empty() || password.len() > 1024 {
            return refuse(reply, ErrorCode::BadRequest, "Ana parolayı yaz.".into());
        }
        if self.busy {
            return refuse(reply, ErrorCode::Failed, "Keycove şu an kilidi açıyor.".into());
        }
        // A device without its Secret Key asks for it in Keycove's own window.
        let Phase::Unlock { vault: vault @ Some(_), secret_key: None, .. } = &mut self.phase else {
            return refuse(reply, ErrorCode::Failed, "Kasa buradan açılamıyor; Keycove'da aç.".into());
        };
        let Some(key) = store::load_secret_key() else {
            return refuse(reply, ErrorCode::Failed, "Bu cihazda Gizli Anahtar yok; Keycove'da aç.".into());
        };
        let Some(locked) = vault.take() else {
            return;
        };
        let secret = SecretBytes::from_slice(password.expose().as_bytes());
        drop(password);
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { locked.unlock(&secret, &key) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                let answer = match result {
                    Ok(vault) => {
                        this.browser_unlock = Attempts::default();
                        this.open(vault, window, cx);
                        Response::Ok
                    }
                    Err(failed) => {
                        let wrong = matches!(failed.error, keycove_core::Error::WrongCredentials);
                        if let Phase::Unlock { vault, .. } = &mut this.phase {
                            *vault = Some(*failed.vault);
                        }
                        if wrong {
                            this.browser_unlock.failed();
                            Response::error(ErrorCode::WrongPassword, "Ana parola yanlış.")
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
            let _ = previous.reply.send(Response::error(ErrorCode::Denied, "Yeni bir istek geldi"));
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
                        .send(Response::error(ErrorCode::Denied, "Keycove'da onay verilmedi, süre doldu"));
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Brings the window up for a browser request. A window coming back from the tray is shown
    /// asynchronously, so the foreground is taken again once it is on screen.
    pub(super) fn raise(&self, window: &mut Window, cx: &mut Context<Self>) {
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
            Response::error(ErrorCode::Denied, "Eşleştirme reddedildi")
        };
        let _ = pending.reply.send(response);
        cx.notify();
    }

    /// Drops a pending pairing when the vault locks.
    pub(super) fn cancel_pairing(&mut self) {
        if let Some(pending) = self.pending_pair.take() {
            let _ = pending.reply.send(Response::error(ErrorCode::Locked, "Keycove kilitlendi"));
        }
    }

    pub(super) fn render_pairing(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pending = self.pending_pair.as_ref()?;
        let dialog = panel()
            .w(px(400.))
            .rounded(px(12.))
            .p(px(24.))
            .shadow(theme::popover_shadow())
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
            .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child("Tarayıcıyı bağla"))
            .child(
                div()
                    .text_center()
                    .text_size(px(12.))
                    .text_color(rgb(DIM))
                    .child(format!(
                        "{} içindeki Keycove eklentisi kasana bağlanmak istiyor. Eklentide gördüğün kod bununla aynıysa onayla.",
                        pending.browser
                    )),
            )
            .child(
                div()
                    .my(px(6.))
                    .px(px(18.))
                    .py(px(10.))
                    .rounded(px(8.))
                    .bg(rgb(theme::FIELD))
                    .border_1()
                    .border_color(rgb(theme::LINE))
                    .font_family(MONO)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(24.))
                    .text_color(rgb(ACCENT_TEXT))
                    .child(pending.code.clone()),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(MUTE))
                    .child("Bu isteği sen başlatmadıysan reddet."),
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
                            .child("Reddet")
                            .on_click(cx.listener(|this, _, _, cx| this.answer_pair(false, cx))),
                    )
                    .child(
                        primary_button("pair-approve", "Onayla")
                            .flex_1()
                            .on_click(cx.listener(|this, _, _, cx| this.answer_pair(true, cx))),
                    ),
            );
        // The backdrop fades in and the dialog rises into place, once per request.
        let serial = self.pair_serial;
        let dialog = crate::motion::enter(dialog, SharedString::from(format!("pair-dialog-{serial}")), 12.);
        Some(crate::motion::fade(
            div()
                .id("pairing")
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x000000a6))
                .child(centered(dialog)),
            SharedString::from(format!("pair-backdrop-{serial}")),
        ))
    }
}
