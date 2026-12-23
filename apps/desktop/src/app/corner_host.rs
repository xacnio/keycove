// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Main window's side of the corner window: what it should ask, and its answers.

use super::{Keycove, Phase};
use crate::corner::{self, Need};
use crate::secure_input::Typed;
use futures::channel::oneshot;
use gpui::{App, Context, SharedString};

impl Keycove {
    /// Opens the corner window, or brings it forward when it is up.
    pub(super) fn open_corner(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.corner_window
            && open.update(cx, |_, window, _| window.activate_window()).is_ok()
        {
            return;
        }
        let Some(asks) = self.quick_asks.clone() else {
            return;
        };
        let need = self.corner_need(cx);
        // The new window reads this entity while drawing, so open it after this update.
        let root = cx.entity().downgrade();
        cx.defer(move |cx| {
            let opened = corner::open(root.clone(), asks, &need, cx);
            let _ = root.update(cx, |this, _| this.corner_window = opened);
        });
    }

    pub(crate) fn corner_need(&self, cx: &App) -> Need {
        // Requests go first; the update card comes back after them.
        if self.corner_update {
            let ssh = self.ssh_asker().is_some() || (matches!(self.phase, Phase::Open(_)) && self.ssh_need(cx).is_some());
            if !ssh && self.pending_pair.is_none() {
                return corner::UpdateCard::now().map_or(Need::Nothing, Need::Update);
            }
        }
        match &self.phase {
            // While a password is being checked the vault is away from the phase.
            Phase::Unlock { vault, secret_key: None, .. } if vault.is_some() || self.busy => Need::Vault {
                hello: self.hello_ready && crate::hello::is_ready(crate::hello::Slot::Vault),
                app: self.ssh_asker(),
                browser: self.waiting_browser(),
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
        self.dismiss_ssh(cx);
        self.dismiss_pairing(cx);
    }
}
