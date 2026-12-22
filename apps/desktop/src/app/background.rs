// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Tray icon, close-to-tray and requests from the tray or a second launch.

use super::{Keycove, Phase};
use crate::shell::{Command, Launch, ProfileMenu, Tray};
use futures::StreamExt;
use gpui::{Context, Window};
use std::time::Duration;

/// Wait after hiding or locking before trimming, so closing animations and freed buffers settle.
const TRIM_AFTER: Duration = Duration::from_secs(2);

impl Keycove {
    pub(super) fn start_background(&mut self, launch: Launch, window: &mut Window, cx: &mut Context<Self>) {
        let Launch {
            hidden,
            renewals,
            sender,
            mut commands,
        } = launch;
        crate::notify::start(sender.clone());
        self.commands = Some(sender.clone());
        if renewals {
            let _ = sender.unbounded_send(Command::Renewals);
        }
        #[cfg(debug_assertions)]
        let isolated = crate::demo::isolated();
        #[cfg(not(debug_assertions))]
        let isolated = false;
        if !isolated {
            match Tray::new(sender) {
                Ok(tray) => self.tray = Some(tray),
                Err(error) => crate::problems::note("app", "tray", error),
            }
        }
        self.sync_tray();
        // Without a tray a hidden start could never be opened.
        if hidden && self.tray.is_none() {
            crate::platform::show(window);
        }
        #[cfg(target_os = "macos")]
        if hidden && self.tray.is_some() {
            crate::platform::show_in_dock(false);
        }
        // Wayland shows every new window, so a sign-in start stays in the tray.
        #[cfg(all(unix, not(target_os = "macos")))]
        if hidden && self.tray.is_some() {
            crate::platform::hide(window);
        }
        if hidden && self.tray.is_some() {
            self.trim_soon(window, cx);
        }
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |this, cx| this.on_close(window, cx)).unwrap_or(true)
        });
        cx.spawn_in(window, async move |this, cx| {
            while let Some(command) = commands.next().await {
                let handled = this.update_in(cx, |this, window, cx| this.on_command(command, window, cx));
                if handled.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn on_command(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            Command::Show => self.reveal(window, cx),
            Command::Lock => self.lock(window, cx),
            Command::Renewals => {
                self.reveal(window, cx);
                self.show_renewals(cx);
            }
            Command::Quit => {
                self.lock(window, cx);
                cx.quit();
            }
            Command::SwitchProfile(id) => {
                if id == crate::store::active_profile() {
                    self.reveal(window, cx);
                } else {
                    self.switch_profile(id, window, cx);
                    crate::platform::show_in_dock(true);
                    crate::platform::bring_to_front(window);
                }
                // The menu ticked the clicked entry. Move the tick back to the active profile.
                self.sync_tray();
            }
        }
    }

    /// Like a fresh launch, a locked vault offers Hello.
    fn reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was_hidden = crate::platform::is_hidden(window);
        crate::platform::show_in_dock(true);
        crate::platform::bring_to_front(window);
        if was_hidden {
            self.unlock_with_hello(window, cx);
        }
    }

    fn show_renewals(&mut self, cx: &mut Context<Self>) {
        match &self.phase {
            Phase::Open(view) => view.update(cx, |view, cx| view.show_renewals(cx)),
            _ => self.renewals_asked = true,
        }
    }

    /// Linux draws its own frame. Windows routes this through WM_CLOSE, which asks `on_close`.
    pub(super) fn close_button(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if cfg!(windows) {
            crate::platform::request_close(window);
        } else if self.on_close(window, cx) {
            window.remove_window();
        }
    }

    /// Returns whether the window may close.
    fn on_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.tray.is_some() && self.close_to_tray(cx) && crate::platform::hide(window) {
            crate::platform::show_in_dock(false);
            self.trim_soon(window, cx);
            return false;
        }
        // Lock first so the vault is wiped from memory and the last change syncs.
        self.lock(window, cx);
        true
    }

    /// In the tray, memory the hidden window held goes back once things settle.
    pub(super) fn trim_soon(&self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(TRIM_AFTER).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let corner_open = this.corner_window.is_some_and(|corner| corner.update(cx, |_, _, _| ()).is_ok());
                if crate::platform::is_hidden(window) && !corner_open {
                    crate::platform::trim_memory();
                }
            });
        })
        .detach();
    }

    fn close_to_tray(&self, cx: &Context<Self>) -> bool {
        match &self.phase {
            Phase::Open(view) => view.read(cx).settings().close_to_tray,
            _ => self.settings.close_to_tray,
        }
    }

    pub(super) fn sync_tray(&mut self) {
        let unlocked = matches!(self.phase, Phase::Open(_));
        if let Some(tray) = self.tray.as_mut() {
            tray.set_unlocked(unlocked);
            tray.follow_app_icon();
            tray.set_profiles(ProfileMenu::of(&crate::store::profiles()));
        }
    }
}
