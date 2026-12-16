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
use keycove_bridge::{ErrorCode, Request, Response, VaultState};
use std::time::Duration;

pub(super) struct PendingPair {
    client: String,
    browser: SharedString,
    code: SharedString,
    reply: oneshot::Sender<Response>,
    serial: u64,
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
            Request::Status => Response::Status {
                state: self.vault_state(),
                paired,
                reduce_motion: crate::motion::reduced(),
            },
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
