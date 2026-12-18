//! Setting up this device from a vault the user already has on another device.
//!
//! Sign in to the sync provider (Google Drive or iCloud), find the newest sealed snapshot there,
//! then open it here with the master password and the Secret Key from the Emergency Kit. Neither
//! ever leaves this computer; the snapshot is useless without both. A backup file from Settings
//! works the same way, without the cloud.

use keycove_i18n::{t, tr};
use super::{Keycove, Phase, card};
use crate::cloud;
use crate::secure_input::SecureInput;
use crate::store;
use crate::theme::{self, accent_text, DIM, MUTE, icon, primary_button};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Window, div, rgb};
use crate::theme::px;
use gpui_component::input::{Input, InputState};
use keycove_core::Error as CoreError;
use keycove_core::vault::Vault;
use keycove_crypto::AccountSecretKey;
use keycove_drive::{AuthError, Connect};
use keycove_sync::{Provider, Store};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// A vault to set this device up from: the newest copy in the account, or a backup file.
pub(super) struct Found {
    /// How many devices sync it; 0 for a backup file.
    devices: usize,
    /// Whether this vault is protected by a Secret Key as well as the master password.
    needs_secret_key: bool,
    snapshot: Vec<u8>,
}

// Lives once, briefly, on the setup screen.
#[allow(clippy::large_enum_variant)]
pub(super) enum Stage {
    /// Waiting for the user to start (or finish) the sign-in.
    SignIn { cancel: Option<Arc<AtomicBool>> },
    Found {
        /// `None` when restoring from a backup file.
        remote: Option<Box<dyn Store>>,
        found: Found,
        /// The synced account, or the backup file's name.
        origin: String,
        password: Entity<SecureInput>,
        /// Shown only for a two-secret vault; a password-only vault has none.
        secret_key: Option<Entity<InputState>>,
    },
}

impl Keycove {
    pub(super) fn show_join(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self._subscriptions.clear();
        self.error = None;
        self.phase = Phase::Join(Stage::SignIn { cancel: None });
        cx.notify();
    }

    fn join_sign_in(&mut self, provider: Provider, window: &mut Window, cx: &mut Context<Self>) {
        let Phase::Join(Stage::SignIn { cancel }) = &mut self.phase else {
            return;
        };
        if cancel.is_some() {
            return;
        }
        let flag = Arc::new(AtomicBool::new(false));
        *cancel = Some(flag.clone());
        self.error = None;
        cx.notify();
        let (url_sender, url) = futures::channel::oneshot::channel::<String>();
        let work = cx.background_executor().spawn(async move {
            // `Err(None)`: cancelled, nothing to say.
            type Outcome = Result<(Box<dyn Store>, Option<Found>), Option<String>>;
            let mut remote = provider
                .sign_in(
                    move |url| {
                        let _ = url_sender.send(url);
                    },
                    &flag,
                )
                .map_err(|error| match error {
                    AuthError::Cancelled => None,
                    other => Some(other.to_string()),
                })?;
            // The most recently synced vault, when the account holds more than one.
            let found = keycove_sync::engine::find_vaults(remote.as_mut())
                .map_err(|error| Some(error.to_string()))?
                .into_iter()
                .next()
                .map(|found| Found {
                    devices: found.devices,
                    needs_secret_key: keycove_core::vault::sync::snapshot_needs_secret_key(&found.snapshot).unwrap_or(true),
                    snapshot: found.snapshot,
                });
            Outcome::Ok((remote, found))
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(url) = url.await {
                let _ = this.update(cx, |_, cx| cx.open_url(&url));
            }
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if !matches!(this.phase, Phase::Join(Stage::SignIn { .. })) {
                    return;
                }
                this.phase = Phase::Join(Stage::SignIn { cancel: None });
                match result {
                    Ok((remote, Some(found))) => {
                        let origin = cloud::label(provider, &remote.account());
                        this.show_found(Some(remote), found, origin, window, cx);
                    }
                    Ok((remote, None)) => {
                        this.error = Some(
                            tr!(
                                "No Keycove vault found in {account}. On your other device, go to Settings › Sync and connect to {provider} first.",
                                account = cloud::label(provider, &remote.account()),
                                provider = provider.name()
                            )
                            .into(),
                        );
                    }
                    Err(None) => {}
                    Err(Some(error)) => this.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn show_found(
        &mut self,
        remote: Option<Box<dyn Store>>,
        found: Found,
        origin: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self._subscriptions.clear();
        let password = self.password_field(t("Master password"), window, cx, Self::join);
        let secret_key = found.needs_secret_key.then(|| {
            let field = cx.new(|cx| InputState::new(window, cx).placeholder(t("Secret Key: K1-XXXX-XXXX-…")));
            field.update(cx, |field, cx| field.focus(window, cx));
            field
        });
        if secret_key.is_none() {
            password.read(cx).focus(window);
        }
        self.error = None;
        self.phase = Phase::Join(Stage::Found {
            remote,
            found,
            origin,
            password,
            secret_key,
        });
        cx.notify();
    }

    fn restore_from_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Restore").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let read = std::fs::read(&path).map_err(|error| error.to_string()).and_then(|bytes| {
                keycove_core::vault::sync::peek(&bytes)
                    .map(|_| bytes)
                    .map_err(|_| t("This isn’t a Keycove backup.").to_owned())
            });
            let _ = this.update_in(cx, |this, window, cx| {
                match read {
                    Ok(snapshot) => {
                        let name = path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let found = Found {
                            devices: 0,
                            needs_secret_key: keycove_core::vault::sync::snapshot_needs_secret_key(&snapshot).unwrap_or(true),
                            snapshot,
                        };
                        this.show_found(None, found, name, window, cx);
                    }
                    Err(error) => this.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn cancel_join_sign_in(&mut self, cx: &mut Context<Self>) {
        if let Phase::Join(Stage::SignIn { cancel }) = &mut self.phase
            && let Some(flag) = cancel.take()
        {
            flag.store(true, Ordering::Relaxed);
        }
        cx.notify();
    }

    fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Phase::Join(Stage::Found {
            remote,
            found,
            password,
            secret_key,
            ..
        }) = &mut self.phase
        else {
            return;
        };
        if password.read(cx).is_empty() {
            return;
        }
        // A password-only vault has no Secret Key field; a two-secret one must parse.
        let key = match secret_key.as_ref() {
            Some(field) => match AccountSecretKey::parse(&field.read(cx).value()) {
                Ok(key) => Some(key),
                Err(_) => {
                    self.error = Some(t("Invalid Secret Key. Enter it exactly as shown in your Emergency Kit.").into());
                    cx.notify();
                    return;
                }
            },
            None => None,
        };
        let remote = remote.take();
        let snapshot = found.snapshot.clone();
        let typed = password.update(cx, |field, _| field.take_typed());
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let (result, key) = cx
                .background_executor()
                .spawn(async move {
                    let result = typed
                        .attempt(|password| Vault::join_opt(&store::vault_path(), &snapshot, password, key.as_ref()))
                        .map(|(mut vault, old_reading)| {
                            // Made with the old reading of the keys: the typed password from now on.
                            if old_reading {
                                let _ = vault.change_password_opt(&typed.text, key.as_ref());
                            }
                            vault
                        });
                    (result, key)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(vault) => {
                        if let Some(key) = &key {
                            let _ = store::save_secret_key(key);
                        }
                        if let Some(remote) = &remote
                            && let Err(error) = cloud::save(remote.as_ref())
                        {
                            this.error = Some(tr!("Couldn’t save session: {error}", error).into());
                        }
                        this.open(vault, window, cx);
                    }
                    Err(error) => {
                        if let Phase::Join(Stage::Found { remote: slot, password, .. }) = &mut this.phase {
                            *slot = remote;
                            password.update(cx, |field, cx| {
                                field.invalid = true;
                                cx.notify();
                            });
                            password.read(cx).focus(window);
                        }
                        this.error = Some(match error {
                            CoreError::WrongCredentials => t("Incorrect master password or Secret Key.").into(),
                            CoreError::AlreadyExists => t("There’s already a vault on this computer.").into(),
                            other => tr!("Couldn’t set up the vault: {other}", other).into(),
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn leave_join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_join_sign_in(cx);
        self.error = None;
        self.show_setup(window, cx);
        cx.notify();
    }

    pub(super) fn render_join(&self, stage: &Stage, cx: &mut Context<Self>) -> AnyElement {
        let back = theme::secondary_button("join-back")
            .w_full()
            .h(px(38.))
            .justify_center()
            .child(t("Back"))
            .on_click(cx.listener(|this, _, window, cx| this.leave_join(window, cx)));
        match stage {
            Stage::SignIn { cancel } => {
                let waiting = cancel.is_some();
                let restore = theme::secondary_button("join-file")
                    .w_full()
                    .h(px(38.))
                    .justify_center()
                    .child(icon("File", DIM, 13.))
                    .child(t("Restore from a backup file"))
                    .on_click(cx.listener(|this, _, window, cx| this.restore_from_file(window, cx)));
                card(
                    t("Connect to your existing vault"),
                    t("If you turned on sync under Settings › Sync on your other device, an encrypted copy of your vault is in your Google Drive or iCloud. Sign in to it or choose your backup file. You’ll need your master password and Secret Key to open the vault here."),
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .children(self.error_line())
                        .child(if waiting {
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(DIM))
                                        .text_center()
                                        .child(t("Choose your account in the browser, grant access, then return here…")),
                                )
                                .child(
                                    theme::secondary_button("join-cancel")
                                        .w_full()
                                        .h(px(38.))
                                        .justify_center()
                                        .child(t("Cancel sign-in"))
                                        .on_click(cx.listener(|this, _, _, cx| this.cancel_join_sign_in(cx))),
                                )
                                .into_any_element()
                        } else if !Provider::ALL.into_iter().any(Provider::configured) {
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(MUTE))
                                .child(t("Cloud sync isn’t configured in this build of Keycove."))
                                .into_any_element()
                        } else {
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(8.))
                                .children(Provider::ALL.into_iter().filter(|provider| provider.configured()).map(|provider| {
                                    let label = match provider {
                                        Provider::Google => t("Sign in with Google"),
                                        Provider::ICloud => t("Sign in with iCloud"),
                                    };
                                    primary_button(SharedString::from(format!("join-{}", provider.id())), label)
                                        .w_full()
                                        .on_click(cx.listener(move |this, _, window, cx| this.join_sign_in(provider, window, cx)))
                                }))
                                .into_any_element()
                        })
                        .when(!waiting, |column| column.child(restore))
                        .child(back),
                )
            }
            Stage::Found {
                found,
                origin,
                password,
                secret_key,
                remote,
            } => {
                let (glyph, detail) = match (remote, found.devices) {
                    (None, _) => ("File", t("Encrypted backup file").to_owned()),
                    (Some(_), count) => ("Cloud", tr!("Vault syncing on {count} {count|device|devices}", count)),
                };
                let subtitle = if secret_key.is_some() {
                    t("Enter the Secret Key from your Emergency Kit and your master password to open your vault on this device.")
                } else {
                    t("Enter your master password to open your vault on this device.")
                };
                card(
                    t("Vault found"),
                    subtitle,
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(
                            div()
                                .p(px(12.))
                                .rounded(px(8.))
                                .bg(rgb(theme::PANEL))
                                .border_1()
                                .border_color(rgb(theme::LINE))
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(icon(glyph, accent_text(), 16.))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            theme::one_line(origin.clone())
                                                .text_size(px(12.5))
                                                .font_weight(FontWeight::MEDIUM),
                                        )
                                        .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(detail)),
                                ),
                        )
                        .children(secret_key.as_ref().map(|field| Input::new(field).h(px(38.)).font_family(theme::MONO)))
                        .child(div().w_full().flex().child(password.clone()))
                        .children(self.error_line())
                        .child(
                            primary_button("join-open", if self.busy { t("Unlocking…") } else { t("Open on this device") })
                                .w_full()
                                .on_click(cx.listener(|this, _, window, cx| this.join(window, cx))),
                        )
                        .child(back),
                )
            }
        }
    }
}
