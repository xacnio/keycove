//! The main window's side of quick search: it listens for the shortcut, opens the small window
//! and unlocks the vault when that window asks.

use super::{Keycove, Phase};
use crate::global_key::{self, Pressed};
use crate::quick::{self, QuickAsk};
use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{Context, Window};

impl Keycove {
    pub(super) fn start_quick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (asks, mut asked) = mpsc::unbounded::<QuickAsk>();
        self.quick_asks = Some(asks);
        cx.spawn_in(window, async move |this, cx| {
            while let Some(ask) = asked.next().await {
                let handled = this.update_in(cx, |this, window, cx| match ask {
                    QuickAsk::Unlock(password, legacy, reply) => this.unlock_from_browser(password, legacy, reply, window, cx),
                    QuickAsk::Hello(reply) => this.hello_unlock(Some(reply), window, cx),
                    QuickAsk::ShowMain => this.raise(window, cx),
                });
                if handled.is_err() {
                    break;
                }
            }
        })
        .detach();
        // A demo run must not take the shortcut from the real app.
        #[cfg(debug_assertions)]
        if crate::demo::enabled() {
            return;
        }
        let (presses, mut pressed) = mpsc::unbounded::<Pressed>();
        global_key::connect(presses);
        cx.spawn_in(window, async move |this, cx| {
            while let Some(press) = pressed.next().await {
                if this.update_in(cx, |this, _, cx| this.toggle_quick(press, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let shortcut = self.settings.quick_search.then_some(&self.settings.quick_shortcut);
        let _ = global_key::apply(shortcut);
    }

    /// Opens quick search, or closes it when it is already open.
    pub(super) fn toggle_quick(&mut self, press: Pressed, cx: &mut Context<Self>) {
        if let Some(open) = self.quick_window.take()
            && open.update(cx, |_, window, _| window.remove_window()).is_ok()
        {
            return;
        }
        let Some(asks) = self.quick_asks.clone() else {
            return;
        };
        // Changed in the settings page, the open vault's settings are newer than this copy.
        let position = match &self.phase {
            Phase::Open(view) => view.read(cx).settings().quick_position,
            _ => self.settings.quick_position,
        };
        // The new window draws at once and reads this entity, so it opens after this update.
        let root = cx.entity().downgrade();
        cx.defer(move |cx| {
            let opened = quick::open(root.clone(), asks, press, position, cx);
            let _ = root.update(cx, |this, _| this.quick_window = opened);
        });
    }

    /// Demo: quick search as if the shortcut were pressed in a browser on GitHub (`quick`), in
    /// Discord (`quick-app`), right after copying GitHub's username (`quick-pinned`), or while
    /// the vault is locked (`quick-locked`).
    #[cfg(debug_assertions)]
    pub(super) fn demo_quick(&mut self, screen: &str, cx: &mut Context<Self>) {
        use keycove_core::apps::{Focus, Platform};
        let window = |app: &str, title: &str| Focus { platform: Platform::Windows, app: app.into(), title: title.into(), class: String::new() };
        let focus = match screen {
            "quick-app" => window("Discord.exe", "#genel | Keycove geliştiricileri - Discord"),
            "quick-pinned" => window("notepad.exe", "giris-notlari.txt - Not Defteri"),
            _ => window("chrome.exe", "GitHub · Build and ship software - Google Chrome"),
        };
        if screen == "quick-pinned"
            && let Phase::Open(view) = &self.phase
            && let Some(id) = view.read(cx).quick_rows(None, "github").first().map(|row| row.id)
        {
            quick::demo_pin(id, crate::vault_view::quick_api::QuickField::Username);
        }
        self.toggle_quick(Pressed { focus: Some(focus), window: 0, monitor: None }, cx);
    }

    /// The vault as quick search sees it.
    pub(crate) fn quick_vault(&self) -> quick::Vault {
        match &self.phase {
            Phase::Open(view) => quick::Vault::Open(view.clone()),
            Phase::Unlock { vault: Some(_), secret_key, .. } => quick::Vault::Locked {
                password: secret_key.is_none(),
                hello: crate::hello::is_ready(crate::hello::Slot::Vault),
            },
            _ => quick::Vault::Elsewhere,
        }
    }
}
