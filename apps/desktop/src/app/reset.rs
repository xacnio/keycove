//! Starting over on this computer, and putting another vault from the synced account in place
//! of the open one.
//!
//! Resetting deletes the vault, its Secret Key, Windows Hello and the sync sign-in from this
//! computer only; copies in the cloud, other devices and backup files stay. It is offered on the lock
//! screen, for when the master password or Secret Key is gone, and needs a typed word.

use keycove_i18n::t;
use super::{Keycove, Phase, card};
use crate::cloud;
use crate::store;
use crate::theme::{self, DANGER, DIM, icon};
use crate::vault_view::{VaultEvent, VaultView};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, Window, div};
use crate::theme::rgb;
use crate::theme::px;
use gpui_component::input::{Input, InputEvent, InputState};
use keycove_core::vault::Vault;

impl Keycove {
    pub(super) fn show_reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Phase::Unlock { vault, .. } = &mut self.phase else {
            return;
        };
        let vault = vault.take();
        self._subscriptions.clear();
        let word = cx.new(|cx| InputState::new(window, cx).placeholder(t("Type RESET to confirm")));
        self._subscriptions.push(cx.subscribe(&word, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.error = None;
                cx.notify();
            }
        }));
        word.update(cx, |field, cx| field.focus(window, cx));
        self.error = None;
        self.phase = Phase::Reset { vault, word };
        cx.notify();
    }

    fn leave_reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Phase::Reset { vault, .. } = &mut self.phase else {
            return;
        };
        let vault = vault.take();
        self.error = None;
        self.show_unlock(vault, window, cx);
        cx.notify();
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Phase::Reset { vault, word } = &mut self.phase else {
            return;
        };
        let typed = word.read(cx).value().trim().to_uppercase();
        if typed != t("RESET").to_uppercase() {
            self.error = Some(t("Type the word exactly to confirm.").into());
            cx.notify();
            return;
        }
        // The file must be closed before it can go.
        drop(vault.take());
        let path = store::vault_path();
        Vault::cancel_replacement(&path);
        if let Err(error) = Vault::remove_files(&path) {
            self.error = Some(error.to_string().into());
            cx.notify();
            return;
        }
        forget_device_material();
        self.error = None;
        self.show_setup(window, cx);
        cx.notify();
    }

    pub(super) fn render_reset(&self, word: &Entity<InputState>, cx: &mut Context<Self>) -> AnyElement {
        card(
            t("Reset Keycove on this computer"),
            crate::hello::say(t("This deletes the vault, its Secret Key, Windows Hello and the sync sign-in from this computer. Copies on Google Drive or iCloud, your other devices and backup files stay. Items that exist only on this computer are lost for good.")),
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(DIM))
                        .child(t("Afterwards you can create a new vault, or set this computer up again from Google Drive, iCloud or a backup with that vault’s master password and Secret Key.")),
                )
                .child(Input::new(word).h(px(38.)))
                .children(self.error_line())
                .child(
                    theme::secondary_button("reset-yes")
                        .w_full()
                        .h(px(38.))
                        .justify_center()
                        .border_color(rgb(DANGER))
                        .text_color(rgb(DANGER))
                        .child(icon("Trash", DANGER, 13.))
                        .child(t("Reset Keycove"))
                        .on_click(cx.listener(|this, _, window, cx| this.reset(window, cx))),
                )
                .child(
                    theme::secondary_button("reset-back")
                        .w_full()
                        .h(px(38.))
                        .justify_center()
                        .child(t("Back"))
                        .on_click(cx.listener(|this, _, window, cx| this.leave_reset(window, cx))),
                ),
        )
    }

    /// Listens to the open vault: its ask to be replaced, or to switch profiles.
    pub(super) fn watch_vault(&mut self, view: &Entity<VaultView>, window: &mut Window, cx: &mut Context<Self>) {
        self._subscriptions.push(cx.subscribe_in(view, window, |this, _, event: &VaultEvent, window, cx| match event {
            VaultEvent::Replace { vault_key, secret_key } => {
                // Clone the key through its bytes (it isn't `Clone`); a password-only vault has none.
                let secret_key = secret_key.as_ref().and_then(|key| {
                    <&[u8; 16]>::try_from(key.as_bytes()).ok().map(keycove_crypto::AccountSecretKey::from_bytes)
                });
                this.replace_vault(vault_key.try_clone(), secret_key, window, cx)
            }
            VaultEvent::SwitchProfile(id) => this.switch_profile(id.clone(), window, cx),
            VaultEvent::AddProfile => this.ask_new_profile(window, cx),
        }));
    }

    /// Closes the open vault and opens the one staged next to it in its place.
    fn replace_vault(
        &mut self,
        vault_key: keycove_crypto::Key,
        secret_key: Option<keycove_crypto::AccountSecretKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Phase::Open(view) = &self.phase else {
            return;
        };
        let view = view.clone();
        self.settings = view.read(cx).settings().clone();
        drop(view.update(cx, |view, cx| view.take_vault(cx)));
        self.phase = Phase::Broken(Default::default());
        let path = store::vault_path();
        match Vault::finish_replacement(&path, vault_key) {
            Ok(vault) => {
                match &secret_key {
                    // The new vault uses a Secret Key: keep it on this computer.
                    Some(secret_key) => {
                        if let Err(error) = store::save_secret_key(secret_key) {
                            self.error = Some(keycove_i18n::tr!("Couldn’t save your Secret Key: {error}", error).into());
                        }
                    }
                    // A password-only vault: drop any Secret Key the old vault left behind.
                    None => store::forget_secret_key(),
                }
                // The replacement is a different file, with its own count of changes.
                crate::rollback::forget();
                // Hello held the old vault's key.
                crate::hello::disable(crate::hello::Slot::Vault);
                crate::hello::disable(crate::hello::Slot::Section);
                self.open(vault, window, cx);
                if let Phase::Open(view) = &self.phase {
                    view.update(cx, |view, cx| {
                        let provider = view.sync_provider().map_or("", keycove_sync::Provider::name);
                        view.notify_toast(keycove_i18n::tr!("This computer now uses the vault from {provider}", provider), cx)
                    });
                }
            }
            Err(error) => match Vault::open(&path) {
                // The old vault is still there: back to its lock screen.
                Ok(old) => {
                    Vault::cancel_replacement(&path);
                    self.show_unlock(Some(old), window, cx);
                    self.error = Some(error.to_string().into());
                }
                Err(_) => self.phase = Phase::Broken(error.to_string().into()),
            },
        }
        cx.notify();
    }
}

/// Everything on this computer that belongs to the vault that was here, but the vault itself.
fn forget_device_material() {
    store::forget_secret_key();
    crate::hello::disable(crate::hello::Slot::Vault);
    crate::hello::disable(crate::hello::Slot::Section);
    cloud::forget(&store::profile_dir());
    crate::rollback::forget();
    // The reminders still to come were the vault's.
    crate::notify::replace(Vec::new());
}
