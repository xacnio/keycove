// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Switching and adding profiles. The way back from a new profile's setup is kept in
//! `profiles.json` (`Profiles::setup`) so it survives a restart.

use super::{Keycove, Phase, join};
use crate::profile_switcher::{self, Pick, Switcher};
use crate::store;
use crate::theme::{self, DANGER, DIM, MUTE, icon, primary_button, px, rgb};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Subscription, Window, div};
use gpui_component::input::{Input, InputEvent, InputState};
use keycove_core::vault::Vault;
use keycove_i18n::{t, tr};

pub(super) struct NewProfile {
    name: Entity<InputState>,
    error: Option<SharedString>,
    _subscription: Subscription,
}

impl Keycove {
    pub(super) fn switcher_state(&mut self) -> &mut Switcher {
        &mut self.profile_switcher
    }

    /// Only when the device has more than one profile.
    pub(super) fn render_profile_pill(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let profiles = store::profiles();
        if !profiles.several() {
            return None;
        }
        let open = self.profile_switcher.is_open();
        Some(
            div()
                .w_full()
                .flex()
                .justify_center()
                .child(profile_switcher::switcher(
                    "lock-profile",
                    &profiles,
                    Self::switcher_state,
                    open,
                    |this, pick, window, cx| match pick {
                        Pick::Profile(id) => this.switch_profile(id, window, cx),
                        Pick::Add => this.ask_new_profile(window, cx),
                    },
                    false,
                    cx,
                ))
                .into_any_element(),
        )
    }

    pub(crate) fn switch_profile(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || id == store::active_profile() {
            return;
        }
        if store::profiles().get(&id).is_none() {
            return;
        }
        self.leave_profile(window, cx);
        if let Err(error) = store::change_profiles(|profiles| profiles.set_active(&id)) {
            self.error = Some(error.into());
            cx.notify();
            return;
        }
        self.enter_profile(false, window, cx);
    }

    fn leave_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.lock(window, cx);
        self.cancel_pairing();
        self.cancel_ssh();
        self.profile_switcher.close();
        if let Phase::Join(join::Stage::SignIn { cancel: Some(cancel) }) = &self.phase {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(open) = self.quick_window.take() {
            let _ = open.update(cx, |_, window, _| window.remove_window());
        }
        crate::identity_store::replace(Vec::new());
        self.browser_unlock = Default::default();
    }

    pub(super) fn enter_profile(&mut self, offer_hello: bool, window: &mut Window, cx: &mut Context<Self>) {
        // App settings stay; the look is per profile.
        self.settings = store::load_settings();
        theme::set_accent(&self.settings.accent);
        theme::set_backdrop(&self.settings.backdrop);
        theme::set_picture_look(self.settings.picture_blur, self.settings.picture_dim);
        theme::apply_component_theme(cx);
        self.error = None;
        if store::vault_exists() {
            match Vault::open(&store::vault_path()) {
                Ok(vault) => {
                    self.show_unlock(Some(vault), window, cx);
                    if offer_hello {
                        self.unlock_with_hello(window, cx);
                    }
                }
                Err(error) => self.phase = Phase::Broken(error.to_string().into()),
            }
        } else {
            self.show_setup(window, cx);
        }
        self.sync_tray();
        window.refresh();
        cx.refresh_windows();
        cx.notify();
    }

    pub(crate) fn ask_new_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || store::profiles().list.len() >= keycove_core::profiles::MAX {
            return;
        }
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(t("Profile name")));
        let subscription = cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.add_profile(window, cx),
            InputEvent::Change => {
                if let Some(asking) = this.new_profile.as_mut() {
                    asking.error = None;
                }
                cx.notify();
            }
            _ => {}
        });
        name.update(cx, |field, cx| field.focus(window, cx));
        self.profile_switcher.close();
        self.new_profile = Some(NewProfile { name, error: None, _subscription: subscription });
        cx.notify();
    }

    fn close_new_profile(&mut self, cx: &mut Context<Self>) {
        self.new_profile = None;
        cx.notify();
    }

    fn add_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asking) = self.new_profile.as_mut() else {
            return;
        };
        let name = asking.name.read(cx).value().to_string();
        let root = store::app_dir();
        let added = store::change_profiles(|profiles| profiles.add(&root, &name));
        let profile = match added {
            Ok(profile) => profile,
            Err(error) => {
                asking.error = Some(error.into());
                cx.notify();
                return;
            }
        };
        self.new_profile = None;
        self.leave_profile(window, cx);
        let entered = store::change_profiles(|profiles| {
            profiles.begin_setup(&profile.id)?;
            profiles.set_active(&profile.id)
        });
        if let Err(error) = entered {
            self.error = Some(error.into());
            cx.notify();
            return;
        }
        self.enter_profile(false, window, cx);
    }

    pub(super) fn setup_return() -> Option<keycove_core::profiles::Profile> {
        let profiles = store::profiles();
        let adding = profiles.setup.as_ref().is_some_and(|setup| setup.added == profiles.active);
        adding.then(|| profiles.setup_back().cloned()).flatten()
    }

    /// The new profile is removed if still empty (`Profiles::cancel_setup`).
    fn cancel_profile_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || Self::setup_return().is_none() {
            return;
        }
        let leaving = store::active_profile();
        self.leave_profile(window, cx);
        // The setup screen held no file, so nothing is left open.
        self.phase = Phase::Broken(SharedString::default());
        let root = store::app_dir();
        let has_vault = keycove_core::profiles::Profiles::folder(&root, &leaving).join(store::VAULT_FILE).exists();
        match store::change_profiles(|profiles| profiles.cancel_setup(&root, has_vault)) {
            Ok(cancelled) => {
                if let Some(removed) = cancelled.removed {
                    crate::hello::forget_profile(&removed);
                }
            }
            Err(error) => self.error = Some(error.into()),
        }
        self.enter_profile(false, window, cx);
    }

    pub(super) fn render_setup_return(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let name = Self::setup_return()?.name;
        Some(
            div()
                .id("profile-cancel-setup")
                .mt(px(12.))
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(rgb(MUTE))
                .cursor_pointer()
                .hover(|style| style.text_color(rgb(DIM)))
                .child(icon("ChevronLeft", MUTE, 12.))
                .child(tr!("Back to {name}", name))
                .on_click(cx.listener(|this, _, window, cx| this.cancel_profile_setup(window, cx)))
                .into_any_element(),
        )
    }

    pub(super) fn render_new_profile(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let asking = self.new_profile.as_ref()?;
        let dialog = theme::float_pane()
            .id("new-profile")
            .w(px(380.))
            .rounded(px(12.))
            .p(px(22.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.close_new_profile(cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(icon("Users", DIM, 16.))
                    .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(t("Add profile"))),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .text_color(rgb(DIM))
                    .child(t("Separate vaults on this device, each with its own master password, items, sync and look. Nothing of one shows in another.")),
            )
            .child(Input::new(&asking.name).h(px(36.)))
            .children(asking.error.clone().map(|error| div().text_size(px(12.)).text_color(rgb(DANGER)).child(error)))
            .child(
                div()
                    .mt(px(4.))
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        theme::secondary_button("new-profile-cancel")
                            .child(t("Cancel"))
                            .on_click(cx.listener(|this, _, _, cx| this.close_new_profile(cx))),
                    )
                    .child(
                        primary_button("new-profile-add", t("Add profile"))
                            .on_click(cx.listener(|this, _, window, cx| this.add_profile(window, cx))),
                    ),
            );
        Some(
            div()
                .id("new-profile-layer")
                .absolute()
                .inset_0()
                .occlude()
                .child(theme::veil(false))
                .flex()
                .items_center()
                .justify_center()
                .child(dialog)
                .into_any_element(),
        )
    }
}
