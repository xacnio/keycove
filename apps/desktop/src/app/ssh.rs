// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! SSH agent requests. Keys are listed once the vault and section are open; each signature asks.

use keycove_i18n::{t, tr};
use super::{Keycove, Phase};
use crate::corner::{Need, SignCard};
use crate::ssh_agent::{self, Ask, Client, Incoming};
use crate::theme::{self, accent_text, icon};
use crate::vault_view::ssh_keys::Offer;
use futures::StreamExt;
use futures::channel::{mpsc, oneshot};
use gpui::prelude::*;
use gpui::{AnyElement, App, Context, SharedString, Window, div};
use crate::theme::px;
use keycove_core::ItemId;
use keycove_ssh::agent::{self, Purpose};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Wait for an unlock or an answer.
const WAIT: Duration = Duration::from_secs(60);
/// How long "do not ask again" lasts for the same program, key and purpose.
const REMEMBER: Duration = Duration::from_secs(10 * 60);
/// Requests waiting at once, from one program and from all.
const MOST_PER_CLIENT: usize = 16;
const MOST: usize = 48;
/// A program declined this often in a row, or whose window was closed, isn't asked about for a while.
const DECLINES: u32 = 3;
const PAUSE: Duration = Duration::from_secs(10);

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
    queue: VecDeque<PendingSign>,
    /// Key lists waiting for the vault or section to open.
    waiting: Vec<(Client, oneshot::Sender<Vec<u8>>, Instant)>,
    allowed: Vec<Allowed>,
    /// For the request in front only.
    remember: bool,
    serial: u64,
    declined: Vec<(PathBuf, u32, Instant)>,
}

impl State {
    fn has_room(&self, client: &Client) -> bool {
        let clients = self.queue.iter().map(|pending| &pending.client).chain(self.waiting.iter().map(|(client, _, _)| client));
        let (mut own, mut all) = (0, 0);
        for waiting in clients {
            all += 1;
            own += usize::from(waiting.path == client.path);
        }
        own < MOST_PER_CLIENT && all < MOST
    }

    fn paused(&mut self, client: &Client) -> bool {
        self.declined.retain(|(_, _, at)| at.elapsed() < PAUSE);
        self.declined.iter().any(|(path, count, _)| *path == client.path && *count >= DECLINES)
    }

    fn decline(&mut self, path: &std::path::Path, times: u32) {
        match self.declined.iter_mut().find(|(known, _, _)| known == path) {
            Some((_, count, at)) => (*count, *at) = (count.saturating_add(times), Instant::now()),
            None => self.declined.push((path.to_owned(), times, Instant::now())),
        }
    }
}

/// Signed again without asking until then: only the same request, for the same user and server.
struct Allowed {
    path: PathBuf,
    key: Vec<u8>,
    purpose: Purpose,
    until: Instant,
}

/// What can't be read, or comes from a server the user is on, is asked every time.
fn can_remember(client: &Client, purpose: &Purpose) -> bool {
    !client.forwarded && *purpose != Purpose::Unknown
}

impl Keycove {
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
        if !ssh_agent::is_on() || !self.ssh.has_room(&client) || self.ssh.paused(&client) {
            let _ = reply.send(agent::failure());
            return;
        }
        match ask {
            Ask::List => match self.offer(cx) {
                Some(Offer::Keys(keys)) => {
                    let _ = reply.send(identities(&keys));
                }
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
                let purpose = agent::purpose(&data);
                self.ssh.allowed.retain(|allowed| allowed.until > now);
                if can_remember(&client, &purpose)
                    && self.ssh.allowed.iter().any(|allowed| allowed.path == client.path && allowed.key == key && allowed.purpose == purpose)
                {
                    self.sign(id, data, flags, reply, cx);
                    return;
                }
                self.ssh.serial += 1;
                self.ssh.queue.push_back(PendingSign {
                    client,
                    title: title.into(),
                    purpose,
                    id,
                    key,
                    data,
                    flags,
                    reply,
                    asked: now,
                    serial: self.ssh.serial,
                });
                self.open_corner(cx);
                cx.notify();
            }
        }
    }

    /// The corner window asks for the vault or section password; the Keycove window stays as it is.
    fn ask_for_keys(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.open_corner(cx);
        cx.notify();
    }

    /// What the corner window should ask about SSH, if anything waits.
    pub(super) fn ssh_need(&self, cx: &App) -> Option<Need> {
        if let Some(pending) = self.ssh.queue.front() {
            let (what, mut detail) = describe(&pending.purpose);
            if pending.client.forwarded {
                let from = t("Asked by the server you are connected to, not by this computer");
                detail = if detail.is_empty() { from.to_owned() } else { format!("{detail} · {from}") };
            }
            return Some(Need::Sign(SignCard {
                serial: pending.serial,
                app: pending.client.name(),
                path: pending.client.path.display().to_string(),
                title: pending.title.to_string(),
                what,
                detail,
                waiting: self.ssh.queue.len() - 1,
                remember: can_remember(&pending.client, &pending.purpose).then_some(self.ssh.remember),
            }));
        }
        let (client, _, _) = self.ssh.waiting.first()?;
        match &self.phase {
            Phase::Open(view) if matches!(view.read(cx).ssh_offer(), Offer::Locked) => {
                Some(Need::Section { hello: view.read(cx).section_hello_ready(), app: Some(client.name()) })
            }
            // Answered on the next tick.
            Phase::Open(_) => Some(Need::Nothing),
            _ => None,
        }
    }

    /// The app asking for keys, while any wait.
    pub(super) fn ssh_asker(&self) -> Option<String> {
        self.ssh.waiting.first().map(|(client, _, _)| client.name())
    }

    /// The corner window was closed: nothing waits for an answer any more.
    pub(super) fn dismiss_ssh(&mut self, cx: &mut Context<Self>) {
        self.ssh.remember = false;
        for pending in std::mem::take(&mut self.ssh.queue) {
            self.ssh.decline(&pending.client.path, DECLINES);
            let _ = pending.reply.send(agent::failure());
        }
        for (_, reply, _) in self.ssh.waiting.drain(..) {
            let _ = reply.send(identities(&[]));
        }
        cx.notify();
    }

    pub(super) fn toggle_ssh_remember(&mut self, cx: &mut Context<Self>) {
        self.ssh.remember = !self.ssh.remember;
        cx.notify();
    }

    /// Answers key lists that can be answered now and expires stale requests.
    pub(super) fn ssh_tick(&mut self, cx: &mut Context<Self>) {
        #[cfg(debug_assertions)]
        let on = ssh_agent::is_on() || crate::demo::enabled();
        #[cfg(not(debug_assertions))]
        let on = ssh_agent::is_on();
        if !on {
            self.cancel_ssh();
            for (_, reply, _) in self.ssh.waiting.drain(..) {
                let _ = reply.send(identities(&[]));
            }
        }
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
                    // Nothing offered after a minute: the client falls back to other methods.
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
            self.ssh.remember = false;
            cx.notify();
        }
    }

    pub(super) fn cancel_ssh(&mut self) {
        for pending in self.ssh.queue.drain(..) {
            let _ = pending.reply.send(agent::failure());
        }
        self.ssh.remember = false;
        self.ssh.allowed.clear();
    }

    /// `serial`: the request that was on screen. Another one in front by now stays unanswered.
    pub(super) fn answer_sign(&mut self, serial: u64, allow: bool, cx: &mut Context<Self>) {
        let Some(pending) = self.ssh.queue.pop_front_if(|pending| pending.serial == serial) else {
            return;
        };
        let remember = std::mem::take(&mut self.ssh.remember);
        if !allow {
            self.ssh.decline(&pending.client.path, 1);
            let _ = pending.reply.send(agent::failure());
            cx.notify();
            return;
        }
        self.ssh.declined.retain(|(path, _, _)| *path != pending.client.path);
        if remember && can_remember(&pending.client, &pending.purpose) {
            self.ssh.allowed.push(Allowed {
                path: pending.client.path.clone(),
                key: pending.key.clone(),
                purpose: pending.purpose.clone(),
                until: Instant::now() + REMEMBER,
            });
        }
        self.sign(pending.id, pending.data, pending.flags, pending.reply, cx);
        cx.notify();
    }

    /// Off the UI thread: an RSA signature takes a moment.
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
            client: Client { path: r"C:\Windows\System32\OpenSSH\ssh.exe".into(), forwarded: false },
            title: title.into(),
            purpose: Purpose::Login { user: "git".into(), host_key: None },
            id,
            key,
            data: Vec::new(),
            flags: 0,
            reply,
            asked: Instant::now(),
            serial: self.ssh.serial,
        });
        self.open_corner(cx);
    }

    #[cfg(debug_assertions)]
    pub(super) fn demo_ssh_wait(&mut self) {
        let (reply, _) = oneshot::channel();
        let client = Client { path: r"C:\Windows\System32\OpenSSH\ssh.exe".into(), forwarded: false };
        self.ssh.waiting.push((client, reply, Instant::now()));
    }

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
                    theme::float_pane()
                        .rounded(px(999.))
                        .px(px(14.))
                        .py(px(7.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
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

/// What a signature is for, and a detail line (may be empty).
fn describe(purpose: &Purpose) -> (&'static str, String) {
    match purpose {
        Purpose::Login { user, .. } => (t("sign in to a server"), tr!("User: {user}", user)),
        Purpose::Signature { namespace } if namespace == "git" => (t("sign a Git commit"), t("Signature namespace: git").to_owned()),
        Purpose::Signature { namespace } => (t("sign a file"), tr!("Signature namespace: {namespace}", namespace)),
        Purpose::Unknown => (t("create a signature"), String::new()),
    }
}

fn identities(keys: &[(Vec<u8>, String, ItemId)]) -> Vec<u8> {
    let list: Vec<(Vec<u8>, String)> = keys.iter().map(|(blob, title, _)| (blob.clone(), title.clone())).collect();
    agent::identities(&list)
}
