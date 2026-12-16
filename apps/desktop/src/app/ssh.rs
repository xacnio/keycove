//! SSH agent requests at the root: the keys are listed once the vault and its protected section
//! are open, and each signature waits for the person to allow it.

use keycove_i18n::{t, tr};
use super::{Keycove, Phase, centered};
use crate::ssh_agent::{self, Ask, Client, Incoming};
use crate::theme::{self, accent_text, DIM, MONO, MUTE, icon, panel, primary_button};
use crate::vault_view::ssh_keys::Offer;
use futures::StreamExt;
use futures::channel::{mpsc, oneshot};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, rgb, rgba};
use crate::theme::px;
use keycove_core::ItemId;
use keycove_ssh::agent::{self, Purpose};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How long a request waits for an unlock or an answer.
const WAIT: Duration = Duration::from_secs(60);
/// How long "do not ask again" lasts for one program and key.
const REMEMBER: Duration = Duration::from_secs(10 * 60);

pub(super) struct PendingSign {
    client: Client,
    title: SharedString,
    purpose: Purpose,
    id: ItemId,
    key: Vec<u8>,
    data: Vec<u8>,
    flags: u32,
    reply: oneshot::Sender<Vec<u8>>,
    asked: Instant,
    serial: u64,
}

#[derive(Default)]
pub(super) struct State {
    /// Signatures waiting for an answer, the first one shown.
    queue: VecDeque<PendingSign>,
    /// Key lists waiting for the vault or the section to open, with the program that asked.
    waiting: Vec<(Client, oneshot::Sender<Vec<u8>>, Instant)>,
    /// Programs allowed to use a key for a while without asking.
    allowed: Vec<(PathBuf, Vec<u8>, Instant)>,
    remember: bool,
    serial: u64,
}

impl Keycove {
    /// Connects the agent to this window and starts it when the setting is on.
    pub(super) fn start_ssh_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A demo run must not take the pipe from the real app.
        #[cfg(debug_assertions)]
        if crate::demo::enabled() {
            return;
        }
        let (sender, mut receiver) = mpsc::unbounded::<Incoming>();
        ssh_agent::connect(sender);
        cx.spawn_in(window, async move |this, cx| {
            while let Some(incoming) = receiver.next().await {
                if this.update_in(cx, |this, window, cx| this.on_ssh(incoming, window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        if self.settings.ssh_agent {
            ssh_agent::set_running(true);
        }
    }

    fn offer(&self, cx: &mut Context<Self>) -> Option<Offer> {
        match &self.phase {
            Phase::Open(view) => Some(view.read(cx).ssh_offer()),
            _ => None,
        }
    }

    fn on_ssh(&mut self, incoming: Incoming, window: &mut Window, cx: &mut Context<Self>) {
        let Incoming { client, ask, reply } = incoming;
        match ask {
            Ask::List => match self.offer(cx) {
                Some(Offer::Keys(keys)) => {
                    let _ = reply.send(identities(&keys));
                }
                // Locked: bring Keycove up and answer once it is open.
                _ => {
                    self.ssh.waiting.push((client, reply, Instant::now()));
                    self.ask_for_keys(window, cx);
                }
            },
            Ask::Sign { key, data, flags } => {
                let Some(Offer::Keys(keys)) = self.offer(cx) else {
                    let _ = reply.send(agent::failure());
                    return;
                };
                let Some((_, title, id)) = keys.into_iter().find(|(blob, _, _)| *blob == key) else {
                    let _ = reply.send(agent::failure());
                    return;
                };
                let now = Instant::now();
                self.ssh.allowed.retain(|(_, _, until)| *until > now);
                if self.ssh.allowed.iter().any(|(path, blob, _)| *path == client.path && *blob == key) {
                    self.sign(id, data, flags, reply, cx);
                    return;
                }
                self.ssh.serial += 1;
                self.ssh.queue.push_back(PendingSign {
                    client,
                    title: title.into(),
                    purpose: agent::purpose(&data),
                    id,
                    key,
                    data,
                    flags,
                    reply,
                    asked: now,
                    serial: self.ssh.serial,
                });
                self.raise(window, cx);
                cx.notify();
            }
        }
    }

    /// Raises the window at the lock screen, or at the SSH keys when only the section is locked.
    fn ask_for_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.raise(window, cx);
        match &self.phase {
            Phase::Open(view) => view.update(cx, |view, cx| view.show_ssh_keys(cx)),
            Phase::Unlock { .. } => self.unlock_with_hello(window, cx),
            _ => {}
        }
        cx.notify();
    }

    /// Every second: answers the key lists that can be answered now, and lets the requests
    /// nobody answered go.
    pub(super) fn ssh_tick(&mut self, cx: &mut Context<Self>) {
        if !self.ssh.waiting.is_empty() {
            let keys = match self.offer(cx) {
                Some(Offer::Keys(keys)) => Some(keys),
                _ => None,
            };
            let waiting = std::mem::take(&mut self.ssh.waiting);
            for (client, reply, since) in waiting {
                match &keys {
                    Some(keys) => {
                        let _ = reply.send(identities(keys));
                    }
                    // Nothing on offer after a minute: the client tries its other ways.
                    None if since.elapsed() > WAIT => {
                        let _ = reply.send(identities(&[]));
                    }
                    None => self.ssh.waiting.push((client, reply, since)),
                }
            }
            cx.notify();
        }
        let before = self.ssh.queue.len();
        let (expired, kept): (VecDeque<_>, VecDeque<_>) =
            std::mem::take(&mut self.ssh.queue).into_iter().partition(|pending| pending.asked.elapsed() > WAIT);
        self.ssh.queue = kept;
        for pending in expired {
            let _ = pending.reply.send(agent::failure());
        }
        if self.ssh.queue.len() != before {
            cx.notify();
        }
    }

    /// Refuses everything pending when the vault locks.
    pub(super) fn cancel_ssh(&mut self) {
        for pending in self.ssh.queue.drain(..) {
            let _ = pending.reply.send(agent::failure());
        }
        self.ssh.allowed.clear();
    }

    fn answer_sign(&mut self, allow: bool, cx: &mut Context<Self>) {
        let Some(pending) = self.ssh.queue.pop_front() else {
            return;
        };
        if !allow {
            let _ = pending.reply.send(agent::failure());
            cx.notify();
            return;
        }
        if self.ssh.remember {
            self.ssh.allowed.push((pending.client.path.clone(), pending.key.clone(), Instant::now() + REMEMBER));
        }
        self.sign(pending.id, pending.data, pending.flags, pending.reply, cx);
        cx.notify();
    }

    /// Signs off the UI thread: an RSA signature takes a moment.
    fn sign(&mut self, id: ItemId, data: Vec<u8>, flags: u32, reply: oneshot::Sender<Vec<u8>>, cx: &mut Context<Self>) {
        let secret = match &self.phase {
            Phase::Open(view) => view.read(cx).ssh_secret(id),
            _ => None,
        };
        let Some(secret) = secret else {
            let _ = reply.send(agent::failure());
            return;
        };
        cx.spawn(async move |this, cx| {
            let signed = cx
                .background_executor()
                .spawn(async move {
                    agent::sign(&secret.private_key, secret.passphrase.as_ref().map(|text| text.as_str()), &data, flags)
                })
                .await;
            match signed {
                Ok(answer) => {
                    let _ = reply.send(answer);
                }
                Err(error) => {
                    let _ = reply.send(agent::failure());
                    let _ = this.update(cx, |this, cx| {
                        if let Phase::Open(view) = &this.phase {
                            view.update(cx, |view, cx| view.notify_toast(tr!("Couldn’t sign with SSH: {error}", error), cx));
                        }
                    });
                }
            }
        })
        .detach();
    }

    /// Demo: a signature request as `ssh` would make it.
    #[cfg(debug_assertions)]
    pub(super) fn demo_ssh(&mut self, cx: &mut Context<Self>) {
        let Some(Offer::Keys(keys)) = self.offer(cx) else {
            return;
        };
        let Some((key, title, id)) = keys.into_iter().next() else {
            return;
        };
        let (reply, _) = oneshot::channel();
        self.ssh.serial += 1;
        self.ssh.queue.push_back(PendingSign {
            client: Client { path: r"C:\Windows\System32\OpenSSH\ssh.exe".into() },
            title: title.into(),
            purpose: Purpose::Login { user: "git".into() },
            id,
            key,
            data: Vec::new(),
            flags: 0,
            reply,
            asked: Instant::now(),
            serial: self.ssh.serial,
        });
    }

    /// Demo: `git` waiting for the keys at the lock screen.
    #[cfg(debug_assertions)]
    pub(super) fn demo_ssh_wait(&mut self) {
        let (reply, _) = oneshot::channel();
        let client = Client { path: r"C:\Windows\System32\OpenSSH\ssh.exe".into() };
        self.ssh.waiting.push((client, reply, Instant::now()));
    }

    pub(super) fn render_ssh_request(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.pending_pair.is_some() {
            return None;
        }
        let pending = self.ssh.queue.front()?;
        let (what, detail) = match &pending.purpose {
            Purpose::Login { user } => (t("sign in to a server"), tr!("User: {user}", user)),
            Purpose::Signature { namespace } if namespace == "git" => (t("sign a Git commit"), t("Signature namespace: git").to_owned()),
            Purpose::Signature { namespace } => (t("sign a file"), tr!("Signature namespace: {namespace}", namespace)),
            Purpose::Unknown => (t("create a signature"), String::new()),
        };
        let remember = self.ssh.remember;
        let waiting = self.ssh.queue.len() - 1;
        let dialog = panel()
            .w(px(420.))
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
                    .child(icon("Terminal", DIM, 20.)),
            )
            .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(t("Use SSH key?")))
            .child(
                div()
                    .text_center()
                    .text_size(px(12.))
                    .text_color(rgb(DIM))
                    .child(tr!("{app} wants to use this key to {what}.", app = pending.client.name(), what)),
            )
            .child(
                div()
                    .w_full()
                    .my(px(4.))
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(8.))
                    .bg(theme::field())
                    .border_1()
                    .border_color(rgb(theme::LINE))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(icon("Key", accent_text(), 14.))
                            .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(pending.title.clone())),
                    )
                    .when(!detail.is_empty(), |card| card.child(div().text_size(px(11.5)).text_color(rgb(DIM)).child(detail)))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_family(MONO)
                            .text_color(rgb(MUTE))
                            .child(pending.client.path.display().to_string()),
                    ),
            )
            .child(
                theme::tabbable(div().id("ssh-remember"))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .cursor_pointer()
                    .child(theme::toggle(remember))
                    .child(div().text_size(px(12.)).text_color(rgb(DIM)).child(t("Allow this program to use this key for 10 minutes without asking")))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.ssh.remember = !this.ssh.remember;
                        cx.notify();
                    })),
            )
            .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(if waiting > 0 {
                tr!("Decline if you didn’t initiate this. {waiting} more {waiting|request|requests} waiting.", waiting)
            } else {
                t("Decline if you didn’t initiate this.").to_owned()
            }))
            .child(
                div()
                    .mt(px(6.))
                    .w_full()
                    .flex()
                    .gap(px(8.))
                    .child(
                        theme::secondary_button("ssh-deny")
                            .flex_1()
                            .h(px(40.))
                            .justify_center()
                            .child(t("Decline"))
                            .on_click(cx.listener(|this, _, _, cx| this.answer_sign(false, cx))),
                    )
                    .child(
                        primary_button("ssh-allow", t("Allow"))
                            .flex_1()
                            .on_click(cx.listener(|this, _, _, cx| this.answer_sign(true, cx))),
                    ),
            );
        let serial = pending.serial;
        let dialog = crate::motion::enter(dialog, SharedString::from(format!("ssh-dialog-{serial}")), 12.);
        Some(
            div()
                .id("ssh-request")
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x000000a6))
                .child(centered(dialog))
                .into_any_element(),
        )
    }

    /// A line over the lock screen while a program waits for the keys.
    pub(super) fn render_ssh_waiting(&self) -> Option<AnyElement> {
        let (client, _, _) = self.ssh.waiting.first()?;
        Some(
            div()
                .absolute()
                .top(px(48.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    panel()
                        .rounded(px(999.))
                        .px(px(14.))
                        .py(px(7.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .shadow(theme::popover_shadow())
                        .child(icon("Terminal", accent_text(), 13.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .child(tr!("{app} is requesting your SSH keys · Unlock to share them", app = client.name())),
                        ),
                )
                .into_any_element(),
        )
    }
}

fn identities(keys: &[(Vec<u8>, String, ItemId)]) -> Vec<u8> {
    let list: Vec<(Vec<u8>, String)> = keys.iter().map(|(blob, title, _)| (blob.clone(), title.clone())).collect();
    agent::identities(&list)
}
