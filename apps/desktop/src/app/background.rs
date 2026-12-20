//! Running in the background: the tray icon, closing to the tray, and requests from the tray or a
//! second launch.

use super::{Keycove, Phase};
use crate::shell::{Command, Launch, ProfileMenu, Tray};
use futures::StreamExt;
use gpui::{Context, Window};

impl Keycove {
    pub(super) fn start_background(&mut self, launch: Launch, window: &mut Window, cx: &mut Context<Self>) {
        let Launch {
            hidden,
            renewals,
            sender,
            mut commands,
        } = launch;
        crate::notify::start(sender.clone());
        // Started by a click on a renewal notification.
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
                Err(error) => eprintln!("keycove: no tray icon: {error}"),
            }
        }
        self.sync_tray();
        // Without a tray a hidden start could never be opened.
        if hidden && self.tray.is_none() {
            crate::platform::show(window);
        }
        // macOS: a start at sign-in sits in the menu bar only, out of the Dock.
        #[cfg(target_os = "macos")]
        if hidden && self.tray.is_some() {
            crate::platform::show_in_dock(false);
        }
        // Wayland shows every new window: a start at sign-in leaves it for the tray instead.
        #[cfg(all(unix, not(target_os = "macos")))]
        if hidden && self.tray.is_some() {
            crate::platform::hide(window);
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
                    // As picked in the switcher: no Hello for the profile switched to.
                    self.switch_profile(id, window, cx);
                    crate::platform::show_in_dock(true);
                    crate::platform::bring_to_front(window);
                }
                // The menu ticked the entry clicked: the tick goes back to the active profile.
                self.sync_tray();
            }
        }
    }

    /// Opens the window from the tray. Like a fresh launch, a locked vault offers Hello.
    fn reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was_hidden = crate::platform::is_hidden(window);
        crate::platform::show_in_dock(true);
        crate::platform::bring_to_front(window);
        if was_hidden {
            self.unlock_with_hello(window, cx);
        }
    }

    /// The reminders' list, now if the vault is open, else as soon as it is.
    fn show_renewals(&mut self, cx: &mut Context<Self>) {
        match &self.phase {
            Phase::Open(view) => view.update(cx, |view, cx| view.show_renewals(cx)),
            _ => self.renewals_asked = true,
        }
    }

    /// Our own close button (Linux draws the window frame itself): the same choice as the system's
    /// close, tray or quit. Windows routes it through WM_CLOSE, which asks `on_close`.
    pub(super) fn close_button(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if cfg!(windows) {
            crate::platform::request_close(window);
        } else if self.on_close(window, cx) {
            window.remove_window();
        }
    }

    /// The window's close button and Alt+F4. Returns whether the window may really close.
    fn on_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.tray.is_some() && self.close_to_tray(cx) && crate::platform::hide(window) {
            // macOS: only the menu-bar icon stays.
            crate::platform::show_in_dock(false);
            return false;
        }
        // Quitting: lock first, so the vault is wiped from memory and the last change syncs.
        self.lock(window, cx);
        true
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
