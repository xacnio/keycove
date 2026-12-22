// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Resets this computer's vault data, swaps in another vault from the synced account, or renews
//! the vault's keys.

use keycove_i18n::t;
use super::{Keycove, Phase, card};
use crate::cloud;
use crate::store;
use crate::theme::{self, DANGER, DIM, icon};
use crate::vault_view::{RotateRequest, VaultEvent, VaultView};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, Window, div};
use crate::theme::rgb;
use crate::theme::px;
use gpui_component::input::{Input, InputEvent, InputState};
use keycove_core::vault::Vault;
use keycove_core::vault::rotate::Rotation;
use keycove_core::UnlockedVault;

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
        // The file must be closed before it can be deleted.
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

    /// Settings > Danger zone: locks as usual, then deletes the vault like [`Self::reset`]. The
    /// view already signed out of sync and asked for the confirmation word.
    fn remove_vault(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.phase, Phase::Open(_)) {
            return;
        }
        self.lock(window, cx);
        let Phase::Unlock { vault, .. } = &mut self.phase else {
            return;
        };
        // The file must be closed before it can be deleted.
        drop(vault.take());
        let path = store::vault_path();
        Vault::cancel_replacement(&path);
        if let Err(error) = Vault::remove_files(&path) {
            match Vault::open(&path) {
                Ok(vault) => self.show_unlock(Some(vault), window, cx),
                Err(_) => self.show_unlock(None, window, cx),
            }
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

    pub(super) fn watch_vault(&mut self, view: &Entity<VaultView>, window: &mut Window, cx: &mut Context<Self>) {
        self._subscriptions.push(cx.subscribe_in(view, window, |this, _, event: &VaultEvent, window, cx| match event {
            VaultEvent::Replace { vault_key, secret_key } => {
                // `SecretKey` isn't `Clone`; a password-only vault has none.
                let secret_key = secret_key.as_ref().and_then(|key| {
                    <&[u8; 16]>::try_from(key.as_bytes()).ok().map(keycove_crypto::AccountSecretKey::from_bytes)
                });
                this.replace_vault(vault_key.try_clone(), secret_key, window, cx)
            }
            VaultEvent::RotateKeys(request) => {
                if let Some(request) = request.borrow_mut().take() {
                    this.rotate_keys(request, window, cx);
                }
            }
            VaultEvent::SwitchProfile(id) => this.switch_profile(id.clone(), window, cx),
            VaultEvent::AddProfile => this.ask_new_profile(window, cx),
            VaultEvent::CheckUpdates => this.check_updates(true, cx),
            VaultEvent::InstallUpdate => this.install_update(false, cx),
            VaultEvent::RemoveVault => this.remove_vault(window, cx),
        }));
    }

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
        self.settings = view.read(cx).settings().without_places();
        let old_key = view.update(cx, |view, cx| view.take_replaced_vault(cx)).and_then(|vault| vault.device_files_key().ok());
        cloud::renew_connection(&store::profile_dir());
        self.end_capture_allowance(window, cx);
        self.phase = Phase::Broken(Default::default());
        let path = store::vault_path();
        match Vault::finish_replacement(&path, vault_key) {
            Ok(vault) => {
                reseal_device_files(old_key.as_ref(), &vault);
                match &secret_key {
                    Some(secret_key) => {
                        if let Err(error) = store::save_secret_key(secret_key) {
                            self.error = Some(keycove_i18n::tr!("Couldn’t save your Secret Key: {error}", error).into());
                        }
                    }
                    // Password-only vault: drop any Secret Key the old one left.
                    None => store::forget_secret_key(),
                }
                // Different file, its own change counter.
                crate::rollback::forget();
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

impl Keycove {
    /// Builds the vault again under new keys off the UI thread, swaps it in and shows the new
    /// Emergency Kit. The passwords were checked by the vault view.
    fn rotate_keys(&mut self, request: RotateRequest, window: &mut Window, cx: &mut Context<Self>) {
        let Phase::Open(view) = &self.phase else {
            return;
        };
        let view = view.clone();
        self.settings = view.read(cx).settings().without_places();
        let Some(mut vault) = view.update(cx, |view, cx| view.take_replaced_vault(cx)) else {
            return;
        };
        self.end_capture_allowance(window, cx);
        self.lock_waits = false;
        self.phase = Phase::Working(t("Encrypting your vault again under new keys…").into());
        cx.notify();
        let secret_key = store::load_secret_key();
        let path = store::vault_path();
        cx.spawn_in(window, async move |this, cx| {
            let (vault, result) = cx
                .background_executor()
                .spawn(async move {
                    let result =
                        vault.stage_rotation(&path, &request.password, secret_key.as_ref(), request.section_password.as_ref());
                    (vault, result)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| this.finish_rotation(vault, result, window, cx));
        })
        .detach();
    }

    /// A lock asked for while the keys were being renewed (sleep, screen lock, Ctrl+L) comes now.
    fn finish_rotation(
        &mut self,
        vault: UnlockedVault,
        result: keycove_core::Result<Rotation>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let renewed = result.is_ok();
        self.swap_in_rotation(vault, result, window, cx);
        if std::mem::take(&mut self.lock_waits) {
            self.renewed_unseen = renewed && matches!(self.phase, Phase::Kit { .. });
            self.lock(window, cx);
        }
    }

    fn swap_in_rotation(
        &mut self,
        vault: UnlockedVault,
        result: keycove_core::Result<Rotation>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rotation = match result {
            Ok(rotation) => rotation,
            Err(error) => {
                // Nothing changed: the vault opens again as it was.
                self.open(vault, window, cx);
                if let Phase::Open(view) = &self.phase {
                    view.update(cx, |view, cx| view.notify_toast(keycove_i18n::tr!("Couldn’t renew the keys: {error}", error), cx));
                }
                return;
            }
        };
        let old = vault.header().vault_id;
        let old_key = vault.device_files_key().ok();
        drop(vault);
        let path = store::vault_path();
        let renewed = match Vault::finish_replacement(&path, rotation.vault_key) {
            Ok(renewed) => renewed,
            Err(error) => {
                match Vault::open(&path) {
                    Ok(old) => {
                        Vault::cancel_replacement(&path);
                        self.show_unlock(Some(old), window, cx);
                        self.error = Some(error.to_string().into());
                    }
                    Err(_) => self.phase = Phase::Broken(error.to_string().into()),
                }
                cx.notify();
                return;
            }
        };
        self.error = None;
        if let Some(secret_key) = &rotation.secret_key
            && let Err(error) = store::save_secret_key(secret_key)
        {
            self.error = Some(keycove_i18n::tr!("Couldn’t save your Secret Key: {error}", error).into());
        }
        // The old vault's keys and marks go; its copies leave the synced account in the next round.
        crate::rollback::forget();
        crate::hello::disable(crate::hello::Slot::Vault);
        crate::hello::disable(crate::hello::Slot::Section);
        let dir = store::profile_dir();
        cloud::renew_connection(&dir);
        reseal_device_files(old_key.as_ref(), &renewed);
        let connected = cloud::is_connected(&dir);
        let mut state = cloud::load_state(&dir, connected);
        state.retire(old);
        cloud::save_state(&dir, &state);
        match rotation.secret_key {
            Some(secret_key) => {
                self.phase = Phase::Kit { secret_key, vault: Some(renewed), confirmed: [false; 3], renewed: true };
            }
            None => {
                self.open(renewed, window, cx);
                if let Phase::Open(view) = &self.phase {
                    view.update(cx, |view, cx| {
                        view.notify_toast(t("Your keys were renewed. Set up your other devices again with your master password."), cx)
                    });
                }
            }
        }
        cx.notify();
    }
}

/// The sync sign-in and the lists beside it open only with the vault's key: they move to the new one's.
fn reseal_device_files(old: Option<&keycove_crypto::Key>, vault: &UnlockedVault) {
    if let (Some(old), Ok(new)) = (old, vault.device_files_key()) {
        cloud::reseal(&store::profile_dir(), old, &new);
        store::reseal(&store::place_paths(), old, &new);
    }
}

/// Everything device-side for the old vault except the vault file.
fn forget_device_material() {
    store::forget_secret_key();
    crate::hello::disable(crate::hello::Slot::Vault);
    crate::hello::disable(crate::hello::Slot::Section);
    cloud::forget(&store::profile_dir());
    crate::bridge::forget_pairings();
    crate::rollback::forget();
    crate::notify::replace(Vec::new());
}
