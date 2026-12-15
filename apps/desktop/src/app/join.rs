//! Setting up this device from a vault the user already has on another device.
//!
//! Sign in to Google, find the newest sealed snapshot in the hidden app folder, then open it
//! here with the master password and the Secret Key from the Emergency Kit. Neither ever leaves
//! this computer; the snapshot is useless without both. A backup file from Settings works the
//! same way, without Google.

use super::{Keycove, Phase, card};
use crate::cloud;
use crate::secure_input::SecureInput;
use crate::store;
use crate::theme::{self, ACCENT, DIM, MUTE, icon, primary_button};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, FontWeight, Window, div, px, rgb, rgba};
use gpui_component::input::{Input, InputState};
use keycove_core::Error as CoreError;
use keycove_core::vault::Vault;
use keycove_crypto::AccountSecretKey;
use keycove_drive::{AuthError, Drive};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

// Lives once, briefly, on the setup screen.
#[allow(clippy::large_enum_variant)]
pub(super) enum Stage {
    /// Waiting for the user to start (or finish) the Google sign-in.
    SignIn { cancel: Option<Arc<AtomicBool>> },
    Found {
        /// `None` when restoring from a backup file.
        drive: Option<Drive>,
        found: cloud::Found,
        /// The Google account, or the backup file's name.
        origin: String,
        password: Entity<SecureInput>,
        secret_key: Entity<InputState>,
    },
}

impl Keycove {
    pub(super) fn show_join(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self._subscriptions.clear();
        self.error = None;
        self.phase = Phase::Join(Stage::SignIn { cancel: None });
        cx.notify();
    }

    fn join_sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
            type Outcome = Result<(Drive, Option<cloud::Found>), Option<String>>;
            let tokens = keycove_drive::authorize(
                move |url| {
                    let _ = url_sender.send(url);
                },
                &flag,
            )
            .map_err(|error| match error {
                AuthError::Cancelled => None,
                other => Some(other.to_string()),
            })?;
            let mut drive = Drive::new(tokens);
            let found = cloud::find_vault(&mut drive).map_err(Some)?;
            Outcome::Ok((drive, found))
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
                    Ok((drive, Some(found))) => {
                        let origin = drive.email().to_owned();
                        this.show_found(Some(drive), found, origin, window, cx);
                    }
                    Ok((drive, None)) => {
                        this.error = Some(
                            format!("{} hesabında Keycove kasası bulunamadı. Önce diğer cihazında Ayarlar › Eşitleme'den Google Drive'a bağlan.", drive.email())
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
        drive: Option<Drive>,
        found: cloud::Found,
        origin: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self._subscriptions.clear();
        let password = self.password_field("Ana parola", window, cx, Self::join);
        let secret_key =
            cx.new(|cx| InputState::new(window, cx).placeholder("Gizli Anahtar: K1-XXXX-XXXX-…"));
        secret_key.update(cx, |field, cx| field.focus(window, cx));
        self.error = None;
        self.phase = Phase::Join(Stage::Found {
            drive,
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
            prompt: Some("Geri yükle".into()),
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
                    .map_err(|_| "Bu bir Keycove yedeği değil.".to_owned())
            });
            let _ = this.update_in(cx, |this, window, cx| {
                match read {
                    Ok(snapshot) => {
                        let name = path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let found = cloud::Found { devices: 0, snapshot };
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
            drive,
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
        let Ok(key) = AccountSecretKey::parse(&secret_key.read(cx).value()) else {
            self.error = Some("Gizli Anahtar geçersiz. Acil Durum Kiti'ndeki gibi yaz.".into());
            cx.notify();
            return;
        };
        let drive = drive.take();
        let snapshot = found.snapshot.clone();
        let secret = password.update(cx, |field, _| field.take());
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let (result, key) = cx
                .background_executor()
                .spawn(async move {
                    let result = Vault::join(&store::vault_path(), &snapshot, &secret, &key);
                    (result, key)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(vault) => {
                        let _ = store::save_secret_key(&key);
                        if let Some(drive) = &drive
                            && let Err(error) = cloud::save(drive.tokens())
                        {
                            this.error = Some(format!("Google oturumu kaydedilemedi: {error}").into());
                        }
                        this.open(vault, window, cx);
                    }
                    Err(error) => {
                        if let Phase::Join(Stage::Found { drive: slot, password, .. }) = &mut this.phase {
                            *slot = drive;
                            password.update(cx, |field, cx| {
                                field.invalid = true;
                                cx.notify();
                            });
                            password.read(cx).focus(window);
                        }
                        this.error = Some(match error {
                            CoreError::WrongCredentials => "Ana parola ya da Gizli Anahtar yanlış.".into(),
                            CoreError::AlreadyExists => "Bu bilgisayarda zaten bir kasa var.".into(),
                            other => format!("Kasa kurulamadı: {other}").into(),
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
        let back = theme::ghost_button("join-back")
            .w_full()
            .h(px(38.))
            .justify_center()
            .child("Geri")
            .on_click(cx.listener(|this, _, window, cx| this.leave_join(window, cx)));
        match stage {
            Stage::SignIn { cancel } => {
                let waiting = cancel.is_some();
                let restore = theme::ghost_button("join-file")
                    .w_full()
                    .h(px(38.))
                    .justify_center()
                    .child(icon("File", DIM, 13.))
                    .child("Yedek dosyasından geri yükle")
                    .on_click(cx.listener(|this, _, window, cx| this.restore_from_file(window, cx)));
                card(
                    "Mevcut kasana bağlan",
                    "Diğer cihazında Ayarlar › Eşitleme'den Google Drive'ı açtıysan, kasanın mühürlü kopyası oradadır. Google hesabınla giriş yap ya da aldığın yedek dosyasını seç; kasayı burada ana parolan ve Gizli Anahtar'ınla açacaksın.",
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
                                        .child("Tarayıcıda hesabını seçip izin ver, sonra buraya dön…"),
                                )
                                .child(
                                    theme::ghost_button("join-cancel")
                                        .w_full()
                                        .h(px(38.))
                                        .justify_center()
                                        .child("Girişi iptal et")
                                        .on_click(cx.listener(|this, _, _, cx| this.cancel_join_sign_in(cx))),
                                )
                                .into_any_element()
                        } else if !keycove_drive::configured() {
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(MUTE))
                                .child("Bu Keycove derlemesinde Google bağlantısı ayarlanmamış.")
                                .into_any_element()
                        } else {
                            primary_button("join-google", "Google ile giriş yap")
                                .w_full()
                                .on_click(cx.listener(|this, _, window, cx| this.join_sign_in(window, cx)))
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
                drive,
            } => {
                let (glyph, detail) = match (drive, found.devices) {
                    (None, _) => ("File", "Şifreli yedek dosyası".to_owned()),
                    (Some(_), 1) => ("Cloud", "Kasa 1 cihazda eşitleniyor".to_owned()),
                    (Some(_), count) => ("Cloud", format!("Kasa {count} cihazda eşitleniyor")),
                };
                card(
                    "Kasan bulundu",
                    "Bu cihazda açmak için Acil Durum Kiti'ndeki Gizli Anahtar'ı ve ana parolanı gir.",
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(
                            div()
                                .p(px(12.))
                                .rounded(px(12.))
                                .bg(rgba(0x00000040))
                                .border_1()
                                .border_color(theme::alpha(ACCENT, 0.3))
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(icon(glyph, ACCENT, 16.))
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
                        .child(
                            div()
                                .h(px(44.))
                                .px(px(6.))
                                .rounded(px(12.))
                                .bg(rgba(0x00000040))
                                .border_1()
                                .border_color(rgba(0xffffff24))
                                .flex()
                                .items_center()
                                .child(Input::new(secret_key).appearance(false).font_family(theme::MONO)),
                        )
                        .child(div().w_full().flex().child(password.clone()))
                        .children(self.error_line())
                        .child(
                            primary_button("join-open", if self.busy { "Açılıyor…" } else { "Bu cihazda aç" })
                                .w_full()
                                .on_click(cx.listener(|this, _, window, cx| this.join(window, cx))),
                        )
                        .child(back),
                )
            }
        }
    }
}
