// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Main window's side of the corner window: what it should ask, and its answers.

use super::{Keycove, Phase};
use crate::corner::{self, Need};
use crate::secure_input::Typed;
use futures::channel::oneshot;
use gpui::{App, Context, SharedString};

impl Keycove {
    /// Asks for the master password, for logins in `browser`.
    pub(super) fn ask_unlock(&mut self, browser: String, cx: &mut Context<Self>) {
        self.unlock_asked = Some(browser);
        self.open_corner_by_pointer(cx);
    }

    /// As `open_corner`, but beside the pointer: a browser asks, on a click there.
    pub(super) fn open_corner_by_pointer(&mut self, cx: &mut Context<Self>) {
        self.corner_at = crate::platform::pointer();
        cx.notify();
        if let Some(open) = self.corner_window
            && open.update(cx, |_, window, _| crate::platform::bring_to_front(window)).is_ok()
        {
            return;
        }
        self.new_corner(cx);
    }

    /// Whether the corner window can open the vault (else only the Keycove window can).
    pub(super) fn corner_unlocks(&self) -> bool {
        // While a password is being checked the vault is away from the phase.
        matches!(&self.phase, Phase::Unlock { vault, secret_key: None, .. } if vault.is_some() || self.busy)
    }

    pub(crate) fn corner_at(&self) -> Option<[i32; 2]> {
        self.corner_at
    }

    /// Opens the corner window, or brings it forward when it is up.
    pub(super) fn open_corner(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.corner_window
            && open.update(cx, |_, window, _| window.activate_window()).is_ok()
        {
            return;
        }
        self.unlock_asked = None;
        self.corner_at = None;
        self.new_corner(cx);
    }

    fn new_corner(&mut self, cx: &mut Context<Self>) {
        let Some(asks) = self.quick_asks.clone() else {
            return;
        };
        let (need, at) = (self.corner_need(cx), self.corner_at);
        // The new window reads this entity while drawing, so open it after this update.
        let root = cx.entity().downgrade();
        cx.defer(move |cx| {
            let opened = corner::open(root.clone(), asks, &need, at, cx);
            let _ = root.update(cx, |this, _| this.corner_window = opened);
        });
    }

    pub(crate) fn corner_need(&self, cx: &App) -> Need {
        // Requests go first; the update card comes back after them.
        if self.corner_update {
            let ssh = self.ssh_asker().is_some() || (matches!(self.phase, Phase::Open(_)) && self.ssh_need(cx).is_some());
            let unlock = self.unlock_asked.is_some() && self.corner_unlocks();
            if !ssh && !unlock && self.pending_pair.is_none() {
                return corner::UpdateCard::now().map_or(Need::Nothing, Need::Update);
            }
        }
        match &self.phase {
            Phase::Unlock { .. } if self.corner_unlocks() => Need::Vault {
                hello: self.hello_ready && crate::hello::is_ready(crate::hello::Slot::Vault),
                app: self.ssh_asker(),
                browser: self.waiting_browser(),
                fill: self.unlock_asked.clone(),
            },
            Phase::Open(_) => self.ssh_need(cx).or_else(|| self.pair_need()).unwrap_or(Need::Nothing),
            _ => Need::Elsewhere,
        }
    }

    pub(crate) fn corner_section(&mut self, typed: Typed, reply: oneshot::Sender<Result<(), SharedString>>, cx: &mut Context<Self>) {
        match &self.phase {
            Phase::Open(view) => view.update(cx, |view, cx| view.unlock_section_from(typed, reply, cx)),
            _ => drop(reply),
        }
    }

    pub(crate) fn corner_section_hello(&mut self, reply: oneshot::Sender<Result<(), SharedString>>, cx: &mut Context<Self>) {
        match &self.phase {
            Phase::Open(view) => view.update(cx, |view, cx| view.unlock_section_with_hello_from(reply, cx)),
            _ => drop(reply),
        }
    }

    pub(crate) fn corner_answer(&mut self, serial: u64, allow: bool, cx: &mut Context<Self>) {
        self.answer_sign(serial, allow, cx);
    }

    pub(crate) fn corner_update_now(&mut self, cx: &mut Context<Self>) {
        self.install_update(true, cx);
    }

    pub(crate) fn corner_remember(&mut self, cx: &mut Context<Self>) {
        self.toggle_ssh_remember(cx);
    }

    /// Closed without an answer: SSH clients and a browser waiting on it are turned down.
    pub(crate) fn corner_closed(&mut self, cx: &mut Context<Self>) {
        self.corner_update = false;
        self.unlock_asked = None;
        self.corner_at = None;
        self.dismiss_ssh(cx);
        self.dismiss_pairing(cx);
    }
}
