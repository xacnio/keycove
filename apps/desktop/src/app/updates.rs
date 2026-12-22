// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Main window's side of updates (`crate::update`): the daily check, the card by the clock that
//! offers a new version, and quitting once its setup runs.

use super::Keycove;
use crate::shell::Command;
use gpui::{Context, Window};
use std::time::Duration;

/// After launch, so the first check doesn't slow the start.
const FIRST_CHECK: Duration = Duration::from_secs(20);
const WAKE_EVERY: Duration = Duration::from_secs(60 * 60);

impl Keycove {
    pub(super) fn start_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if crate::update::managed_by().is_some() {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(FIRST_CHECK).await;
            loop {
                let due = crate::store::load_settings().auto_update && crate::update::due();
                if this.update(cx, |this, cx| if due { this.check_updates(false, cx) }).is_err() {
                    break;
                }
                cx.background_executor().timer(WAKE_EVERY).await;
            }
        })
        .detach();
    }

    /// `asked`: from the About page, which shows the answer itself.
    pub(super) fn check_updates(&mut self, asked: bool, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        crate::update::check(cx, move |found, cx| {
            let Some(release) = found else {
                return;
            };
            // A version is offered by itself once; the About page still shows it.
            if crate::update::first_offer(&release.version) && !asked {
                let _ = this.update(cx, |this, cx| {
                    this.update_waiting = true;
                    cx.notify();
                });
            }
        });
    }

    /// Opens the card for a found update once the corner window is free.
    pub(super) fn update_tick(&mut self, cx: &mut Context<Self>) {
        if self.update_waiting && self.corner_window.is_none() {
            self.update_waiting = false;
            if crate::update::status().release().is_some() {
                self.corner_update = true;
                self.open_corner(cx);
            }
        }
    }

    /// `from_corner`: a main window in the tray stays there after the update.
    pub(crate) fn install_update(&mut self, from_corner: bool, cx: &mut Context<Self>) {
        let hidden = from_corner && self.main_hidden(cx);
        let commands = self.commands.clone();
        crate::update::install(hidden, cx, move |_| {
            // Locks (wiping the vault from memory) and quits; the setup opens Keycove again.
            if let Some(commands) = commands {
                let _ = commands.unbounded_send(Command::Quit);
            }
        });
        cx.notify();
    }

    fn main_hidden(&self, cx: &mut Context<Self>) -> bool {
        self.main_window
            .and_then(|handle| handle.update(cx, |_, window, _| crate::platform::is_hidden(window)).ok())
            .unwrap_or(false)
    }
}
