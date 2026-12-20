//! Another vault in the synced account: sync stops and the person picks which vault the account
//! keeps.
//!
//! Each vault syncs its own files (`kc-<vault id>-…`), so two vaults in one account would never
//! see each other and only one of them could ever be set up on a new device. That happens after
//! Keycove was reset on one device and a new vault was made there. Keeping this vault removes the
//! other one's files from the account; taking the other one replaces the vault here, after its
//! master password and Secret Key opened it, and removes this vault's files from the account.

use keycove_i18n::{t, tr};
use super::{VaultEvent, VaultView};
use crate::cloud;
use crate::secure_input::{SecureInput, SecureInputEvent};
use crate::store;
use crate::theme::{self, DANGER, DIM, MONO, MUTE, WARN, icon, primary_button};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Window, div};
use crate::theme::rgb;
use crate::theme::px;
use gpui_component::input::{Input, InputState};
use keycove_core::vault::Vault;
use keycove_crypto::AccountSecretKey;
use keycove_sync::engine::{self, OtherVault};
use keycove_sync::Provider;

pub(super) struct Conflict {
    /// The newest other vault: the one offered to take over.
    pub(super) other: OtherVault,
    /// Every other vault in the account, removed when this one is kept.
    pub(super) others: Vec<OtherVault>,
    step: Step,
    busy: bool,
    error: Option<SharedString>,
}

enum Step {
    Choose,
    /// Asked once more before the other vault's files go.
    Keep,
    TakeOver {
        password: Entity<SecureInput>,
        secret_key: Entity<InputState>,
    },
}

impl Conflict {
    pub(super) fn new(others: Vec<OtherVault>) -> Option<Self> {
        Some(Self { other: others.first()?.clone(), others, step: Step::Choose, busy: false, error: None })
    }
}

/// The name of the provider the conflict is in.
fn remote_name(view: &VaultView) -> &'static str {
    view.sync_provider().map_or("", Provider::name)
}

/// `2026-12-17T10:42:01.123Z` → `2026-12-17 10:42` (UTC, as the providers keep it).
fn when(modified: &str) -> String {
    match (modified.get(..10), modified.get(11..16)) {
        (Some(day), Some(time)) => format!("{day} {time}"),
        _ => modified.to_owned(),
    }
}

impl VaultView {
    fn conflict_mut(&mut self) -> Option<&mut Conflict> {
        self.cloud.conflict.as_mut()
    }

    fn conflict_step(&mut self, step: Step, cx: &mut Context<Self>) {
        if let Some(conflict) = self.conflict_mut() {
            conflict.step = step;
            conflict.error = None;
        }
        cx.notify();
    }

    fn start_take_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let password = cx.new(|cx| SecureInput::new(t("That vault’s master password"), cx));
        self._subscriptions.push(cx.subscribe_in(&password, window, |this, _, event, window, cx| match event {
            SecureInputEvent::Submit => this.take_over(window, cx),
            SecureInputEvent::Changed => {
                if let Some(conflict) = this.conflict_mut() {
                    conflict.error = None;
                }
                cx.notify();
            }
        }));
        let secret_key = cx.new(|cx| InputState::new(window, cx).placeholder(t("Secret Key: K1-XXXX-XXXX-…")));
        secret_key.update(cx, |field, cx| field.focus(window, cx));
        self.conflict_step(Step::TakeOver { password, secret_key }, cx);
    }

    /// Keeps this vault: the other vaults' files leave the account, then sync goes on.
    fn keep_this_vault(&mut self, cx: &mut Context<Self>) {
        let Some(conflict) = self.cloud.conflict.as_mut() else {
            return;
        };
        if conflict.busy {
            return;
        }
        let Some(mut remote) = self.cloud.store.take() else {
            return;
        };
        conflict.busy = true;
        conflict.error = None;
        let others: Vec<_> = conflict.others.iter().map(|other| other.vault).collect();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (remote, result) = cx
                .background_executor()
                .spawn(async move {
                    let result = others.into_iter().try_for_each(|vault| engine::remove_vault(remote.as_mut(), vault));
                    (remote, result)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.cloud.store = Some(remote);
                match result {
                    Ok(()) => {
                        this.cloud.conflict = None;
                        let provider = remote_name(this);
                        this.notify_toast(tr!("The other vault was removed from {provider}", provider), cx);
                        this.sync_now(cx);
                    }
                    Err(error) => {
                        if let Some(conflict) = this.conflict_mut() {
                            conflict.busy = false;
                            conflict.error = Some(error.to_string().into());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Opens the other vault with its credentials; once they work, this vault's files leave
    /// the account and the app puts the other vault in this one's place.
    fn take_over(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        // A password-only vault opens with the password alone; a two-secret one needs its key too.
        let needs_key = self.cloud.conflict.as_ref().map(|conflict| conflict.other.needs_secret_key).unwrap_or(true);
        let Some(conflict) = self.cloud.conflict.as_mut() else {
            return;
        };
        let Step::TakeOver { password, secret_key } = &conflict.step else {
            return;
        };
        if conflict.busy || password.read(cx).is_empty() {
            return;
        }
        let key = if needs_key {
            match AccountSecretKey::parse(&secret_key.read(cx).value()) {
                Ok(key) => Some(key),
                Err(_) => {
                    conflict.error = Some(t("Invalid Secret Key. Enter it exactly as shown in your Emergency Kit.").into());
                    cx.notify();
                    return;
                }
            }
        } else {
            None
        };
        let typed = password.update(cx, |field, _| field.take_typed());
        let Some(mut remote) = self.cloud.store.take() else {
            return;
        };
        let Some(own) = self.vault.as_ref().map(|vault| vault.header().vault_id) else {
            self.cloud.store = Some(remote);
            return;
        };
        let other = conflict.other.vault;
        conflict.busy = true;
        conflict.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (remote, result) = cx
                .background_executor()
                .spawn(async move {
                    // An old reading of the keys moves to the typed password at the next unlock.
                    let result = engine::take_over(
                        remote.as_mut(),
                        own,
                        other,
                        |snapshot| {
                            typed
                                .attempt(|password| Vault::stage_replacement_opt(&store::vault_path(), snapshot, password, key.as_ref()))
                                .map(|(vault_key, _)| vault_key)
                                .map_err(keycove_sync::Error::Vault)
                        },
                        || Vault::cancel_replacement(&store::vault_path()),
                    )
                    .map(|vault_key| (vault_key, key))
                    .map_err(|error| error.to_string());
                    (remote, result)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.cloud.store = Some(remote);
                match result {
                    Ok((vault_key, secret_key)) => cx.emit(VaultEvent::Replace { vault_key, secret_key }),
                    Err(error) => {
                        if let Some(conflict) = this.conflict_mut() {
                            conflict.busy = false;
                            conflict.error = Some(error.into());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Keeps both: the other vaults stay in the account next to this one (another profile's) and
    /// sync goes on for each.
    fn keep_both(&mut self, cx: &mut Context<Self>) {
        let Some(conflict) = self.cloud.conflict.take_if(|conflict| !conflict.busy) else {
            return;
        };
        let others: Vec<_> = conflict.others.iter().map(|other| other.vault).collect();
        self.keep_alongside(&others, cx);
        cx.notify();
    }

    /// Stops syncing instead of choosing now. The question comes back on the next connection.
    fn conflict_disconnect(&mut self, cx: &mut Context<Self>) {
        self.cloud.conflict = None;
        self.disconnect(cx);
    }

    /// Demo screens: another vault in the account, at each step of the question.
    #[cfg(debug_assertions)]
    pub(super) fn demo_conflict(&mut self, page: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.cloud.account = Some((Provider::Google, cloud::label(Provider::Google, "ornek@gmail.com").into()));
        self.cloud.conflict = Conflict::new(vec![OtherVault {
            vault: keycove_core::VaultId::from_bytes([0x7a; 16]),
            devices: 2,
            modified: "2026-12-16T21:14:03.120Z".into(),
            size: 48_128,
            needs_secret_key: true,
        }]);
        match page {
            "conflict-keep" => self.conflict_step(Step::Keep, cx),
            "conflict-take" => self.start_take_over(window, cx),
            _ => {}
        }
    }

    pub(super) fn render_conflict(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let conflict = self.cloud.conflict.as_ref()?;
        let other = &conflict.other;
        let busy = conflict.busy;
        let fact = |glyph: &'static str, text: String| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.))
                .text_color(rgb(DIM))
                .child(icon(glyph, MUTE, 13.))
                .child(text)
        };
        let wide = |button: gpui::Stateful<gpui::Div>| button.w_full().h(px(38.)).justify_center();
        let provider = remote_name(self);
        let (title, text, body): (String, String, AnyElement) = match &conflict.step {
            Step::Choose => (
                tr!("Another vault is on {provider}", provider),
                tr!(
                    "{email} already holds a different Keycove vault. Sync is paused until you choose which one this account keeps. Only one vault can sync through it.",
                    email = self.cloud.account.as_ref().map(|(_, account)| account.clone()).unwrap_or_default()
                ),
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        theme::well()
                            .p(px(12.))
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(fact("Cloud", tr!("Synced from {count} {count|device|devices}", count = other.devices)))
                            .child(fact("Clock", tr!("Last copy: {time} (UTC)", time = when(&other.modified))))
                            .child(fact("Database", tr!("Encrypted size: {size}", size = keycove_core::vault::files::size_text(other.size))))
                            .child(fact(
                                "Key",
                                if other.needs_secret_key {
                                    t("Opened by a master password and Secret Key").to_owned()
                                } else {
                                    t("Opened by a master password alone").to_owned()
                                },
                            ))
                            .child(fact("Fingerprint", tr!("Vault {id}", id = other.vault.to_string().get(..8).unwrap_or_default().to_owned())))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(MUTE))
                                    .child(t("Its contents stay encrypted: how many items it holds can’t be seen without its credentials.")),
                            ),
                    )
                    .child(
                        wide(primary_button("conflict-keep", t("Keep the vault on this computer")))
                            .on_click(cx.listener(|this, _, _, cx| this.conflict_step(Step::Keep, cx))),
                    )
                    .child(
                        wide(theme::secondary_button("conflict-take"))
                            .child(icon("Cloud", DIM, 13.))
                            .child(tr!("Use the vault on {provider} instead", provider))
                            .on_click(cx.listener(|this, _, window, cx| this.start_take_over(window, cx))),
                    )
                    .child(
                        wide(theme::secondary_button("conflict-both"))
                            .child(icon("Layers", DIM, 13.))
                            .child(t("Keep both"))
                            .on_click(cx.listener(|this, _, _, cx| this.keep_both(cx))),
                    )
                    .child(
                        div()
                            .px(px(4.))
                            .text_center()
                            .text_size(px(11.))
                            .line_height(px(15.))
                            .text_color(rgb(MUTE))
                            .child(t("Choose this when the other vault is another profile of yours: both keep syncing in this account.")),
                    )
                    .child(
                        wide(theme::secondary_button("conflict-off"))
                            .child(t("Stop syncing for now"))
                            .on_click(cx.listener(|this, _, _, cx| this.conflict_disconnect(cx))),
                    )
                    .into_any_element(),
            ),
            Step::Keep => (
                tr!("Remove the other vault from {provider}?", provider),
                tr!("Its copies are deleted from {provider} and this vault syncs in their place. Devices still using that vault keep their items but will ask the same question. If it may hold items you don’t have anywhere else, open it on such a device first and export them.", provider),
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        wide(theme::secondary_button("conflict-keep-yes"))
                            .border_color(rgb(DANGER))
                            .text_color(rgb(DANGER))
                            .when(busy, |button| button.opacity(0.5))
                            .child(icon("Trash", DANGER, 13.))
                            .child(if busy { t("Removing…") } else { t("Remove it and keep this vault") })
                            .on_click(cx.listener(|this, _, _, cx| this.keep_this_vault(cx))),
                    )
                    .child(
                        wide(theme::secondary_button("conflict-back"))
                            .child(t("Back"))
                            .on_click(cx.listener(|this, _, _, cx| this.conflict_step(Step::Choose, cx))),
                    )
                    .into_any_element(),
            ),
            Step::TakeOver { password, secret_key } => (
                tr!("Use the vault on {provider}", provider),
                if other.needs_secret_key {
                    tr!("Enter that vault’s master password and Secret Key. Once they open it, it replaces the vault on this computer, and this vault’s copies are removed from {provider}. Items that exist only here are lost; export them first if you need them.", provider)
                } else {
                    tr!("Enter that vault’s master password. Once it opens, the vault replaces the one on this computer, and this vault’s copies are removed from {provider}. Items that exist only here are lost; export them first if you need them.", provider)
                },
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .when(other.needs_secret_key, |row| row.child(Input::new(secret_key).h(px(38.)).font_family(MONO)))
                    .child(div().w_full().flex().child(password.clone()))
                    .child(
                        wide(primary_button("conflict-take-yes", if busy { t("Opening…") } else { t("Replace this vault") }))
                            .when(busy, |button| button.opacity(0.6))
                            .on_click(cx.listener(|this, _, window, cx| this.take_over(window, cx))),
                    )
                    .child(
                        wide(theme::secondary_button("conflict-back"))
                            .child(t("Back"))
                            .on_click(cx.listener(|this, _, _, cx| this.conflict_step(Step::Choose, cx))),
                    )
                    .into_any_element(),
            ),
        };
        let dialog = theme::float_pane()
            .w(px(440.))
            .rounded(px(12.))
            .p(px(24.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .size(px(44.))
                    .rounded(px(10.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(theme::alpha(WARN, 0.14))
                    .child(icon("Alert", WARN, 20.)),
            )
            .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).text_center().child(title))
            .child(div().text_center().text_size(px(12.)).line_height(px(18.)).text_color(rgb(DIM)).child(text))
            .children(conflict.error.clone().map(|error| div().text_size(px(12.)).text_color(rgb(DANGER)).child(error)))
            .child(div().mt(px(6.)).w_full().child(body));
        Some(
            div()
                .id("vault-conflict")
                .absolute()
                .inset_0()
                .occlude()
                .child(theme::veil(true))
                .flex()
                .items_center()
                .justify_center()
                .child(dialog)
                .into_any_element(),
        )
    }
}
