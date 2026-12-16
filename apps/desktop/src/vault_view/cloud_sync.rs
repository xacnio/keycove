//! Keeping the open vault in step with the user's other devices through Google Drive.
//!
//! A round trip: download the snapshots other devices uploaded since the last look, merge them,
//! then upload this device's snapshot if anything changed. It runs a few seconds after a local
//! change, every few minutes, and once right after unlocking. Network calls run in the
//! background; merging and sealing happen here, where the vault lives.

use super::VaultView;
use crate::cloud;
use crate::theme::{self, ACCENT_TEXT, DANGER, DIM, MUTE, icon, primary_button, well};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, div, rgb};
use crate::theme::px;
use keycove_drive::{AuthError, Drive};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How long a local change waits before it is uploaded, so a burst of edits goes up once.
const SETTLE: Duration = Duration::from_secs(4);
const PULL_EVERY: Duration = Duration::from_secs(180);
const RETRY_AFTER: Duration = Duration::from_secs(60);

pub(super) struct State {
    /// Held here between round trips; moved into the background during one.
    drive: Option<Drive>,
    email: Option<SharedString>,
    busy: bool,
    signing_in: Option<Arc<AtomicBool>>,
    /// Remote file id → modified time already merged.
    seen: HashMap<String, String>,
    uploaded: Option<[u8; 32]>,
    changed_since: Option<Instant>,
    next_pull: Instant,
    last_sync: Option<i64>,
    devices: usize,
    error: Option<SharedString>,
}

impl State {
    pub(super) fn load() -> Self {
        let drive = cloud::load();
        Self {
            email: drive.as_ref().map(|drive| drive.email().to_owned().into()),
            drive,
            busy: false,
            signing_in: None,
            seen: HashMap::new(),
            uploaded: None,
            changed_since: None,
            next_pull: Instant::now(),
            last_sync: None,
            devices: 0,
            error: None,
        }
    }
}

/// One round trip's network result.
struct Pulled {
    drive: Drive,
    result: keycove_drive::Result<cloud::Pulled>,
}

impl VaultView {
    /// Called every second: starts a round trip when one is due.
    pub(super) fn cloud_tick(&mut self, cx: &mut Context<Self>) {
        let (Some(vault), Some(_)) = (self.vault.as_ref(), self.cloud.drive.as_ref()) else {
            return;
        };
        if self.cloud.busy {
            return;
        }
        let dirty = self.cloud.uploaded != Some(vault.sync_fingerprint());
        let settled = match (dirty, self.cloud.changed_since) {
            (false, _) => {
                self.cloud.changed_since = None;
                false
            }
            (true, None) => {
                self.cloud.changed_since = Some(Instant::now());
                // Nothing uploaded yet this session: no reason to wait.
                self.cloud.uploaded.is_none()
            }
            (true, Some(since)) => since.elapsed() >= SETTLE,
        };
        if settled || Instant::now() >= self.cloud.next_pull {
            self.sync_now(cx);
        }
    }

    pub(super) fn sync_now(&mut self, cx: &mut Context<Self>) {
        if self.cloud.busy {
            return;
        }
        let Some(vault) = self.vault.as_ref() else {
            return;
        };
        let device = match vault.device_id() {
            Ok(device) => device,
            Err(error) => {
                self.cloud.error = Some(error.to_string().into());
                return;
            }
        };
        let Some(mut drive) = self.cloud.drive.take() else {
            return;
        };
        let vault_id = vault.header().vault_id;
        let own = cloud::file_name(vault_id, device);
        let seen = self.cloud.seen.clone();
        self.cloud.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let own_name = own.clone();
            let pulled = cx
                .background_executor()
                .spawn(async move {
                    let result = cloud::pull(&mut drive, vault_id, &own_name, &seen);
                    Pulled { drive, result }
                })
                .await;
            let upload = this.update(cx, |this, cx| this.merge_pulled(pulled, &own, cx));
            let Ok(Some((mut drive, existing, snapshot, fingerprint))) = upload else {
                return;
            };
            let pushed = cx
                .background_executor()
                .spawn(async move {
                    let result = drive.upload(&own, existing.as_deref(), &snapshot);
                    (drive, result)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (drive, result) = pushed;
                match result {
                    Ok(file) => {
                        this.cloud.seen.insert(file.id, file.modified);
                        this.cloud.uploaded = Some(fingerprint);
                        this.finish_round(drive, None, cx);
                    }
                    Err(error) => this.finish_round(drive, Some(error), cx),
                }
            });
        })
        .detach();
    }

    /// Merges what came down. Returns what to upload, or `None` when the round ends here.
    #[allow(clippy::type_complexity)]
    fn merge_pulled(
        &mut self,
        pulled: Pulled,
        own: &str,
        cx: &mut Context<Self>,
    ) -> Option<(Drive, Option<String>, Vec<u8>, [u8; 32])> {
        let Pulled { drive, result } = pulled;
        let pulled = match result {
            Ok(pulled) => pulled,
            Err(error) => {
                self.finish_round(drive, Some(error), cx);
                return None;
            }
        };
        let Some(vault) = self.vault.as_mut() else {
            // Locked meanwhile; the view is going away.
            self.cloud.drive = Some(drive);
            self.cloud.busy = false;
            return None;
        };
        let mut changed = false;
        let mut problem = None;
        for (file, bytes) in &pulled.fresh {
            match vault.merge_snapshot(bytes) {
                Ok(report) => {
                    changed |= report.changed_items() || report.section_changed;
                    if report.header_changed {
                        self.toast = Some((
                            "Ana parola başka bir cihazda değiştirildi; bir sonraki açılışta yenisini kullan".into(),
                            Instant::now(),
                        ));
                    }
                    self.cloud.seen.insert(file.id.clone(), file.modified.clone());
                }
                // Keep going: one bad file must not stop the rest from syncing.
                Err(error) => problem = Some(format!("Bir cihazın kopyası birleştirilemedi: {error}")),
            }
        }
        self.cloud.devices = pulled.files.iter().filter(|file| file.name != own).count();
        if changed {
            self.after_remote_change(cx);
        }
        let vault = self.vault.as_mut()?;
        let existing = pulled.files.iter().find(|file| file.name == own).map(|file| file.id.clone());
        let fingerprint = vault.sync_fingerprint();
        if existing.is_some() && self.cloud.uploaded == Some(fingerprint) {
            self.finish_round(drive, None, cx);
            self.cloud.error = problem.map(Into::into);
            return None;
        }
        self.cloud.error = problem.map(Into::into);
        match vault.export_snapshot() {
            Ok(snapshot) => Some((drive, existing, snapshot, fingerprint)),
            Err(error) => {
                self.cloud.drive = Some(drive);
                self.cloud.busy = false;
                self.cloud.error = Some(format!("Kopya hazırlanamadı: {error}").into());
                cx.notify();
                None
            }
        }
    }

    fn finish_round(&mut self, mut drive: Drive, error: Option<keycove_drive::Error>, cx: &mut Context<Self>) {
        self.cloud.busy = false;
        self.cloud.changed_since = None;
        if drive.take_refreshed() {
            let _ = cloud::save(drive.tokens());
        }
        match error {
            None => {
                self.cloud.last_sync = Some(keycove_core::now_ms());
                self.cloud.next_pull = Instant::now() + PULL_EVERY;
                self.cloud.error = None;
                self.cloud.drive = Some(drive);
            }
            Some(keycove_drive::Error::SignedOut) => {
                cloud::forget();
                self.cloud.email = None;
                self.cloud.error = Some("Google oturumu sona erdi; eşitlemeye devam etmek için yeniden bağlan.".into());
            }
            Some(error) => {
                self.cloud.next_pull = Instant::now() + RETRY_AFTER;
                self.cloud.error = Some(error.to_string().into());
                self.cloud.drive = Some(drive);
            }
        }
        cx.notify();
    }

    /// Items changed underneath the view: reload what it shows.
    fn after_remote_change(&mut self, cx: &mut Context<Self>) {
        if self.editor.is_none() {
            let selected = self.selected.filter(|id| self.vault().entry(*id).is_some_and(|entry| !entry.locked));
            self.selected = None;
            match selected {
                Some(id) => self.select(Some(id), cx),
                None => self.select_first_visible(cx),
            }
        }
        if self.category == super::Category::Authenticator {
            self.load_authenticators(cx);
        }
        cx.notify();
    }

    /// Uploads a last change on the way to locking, without holding the lock up.
    pub(super) fn flush_cloud(&mut self, cx: &mut Context<Self>) {
        if self.cloud.busy {
            return;
        }
        let (Some(vault), Some(_)) = (self.vault.as_mut(), self.cloud.drive.as_ref()) else {
            return;
        };
        if self.cloud.uploaded == Some(vault.sync_fingerprint()) {
            return;
        }
        let (Ok(device), Ok(snapshot)) = (vault.device_id(), vault.export_snapshot()) else {
            return;
        };
        let own = cloud::file_name(vault.header().vault_id, device);
        let vault_id = vault.header().vault_id;
        let Some(mut drive) = self.cloud.drive.take() else {
            return;
        };
        cx.background_executor()
            .spawn(async move {
                let existing = drive
                    .list(&cloud::prefix(vault_id))
                    .ok()
                    .and_then(|files| files.into_iter().find(|file| file.name == own))
                    .map(|file| file.id);
                let _ = drive.upload(&own, existing.as_deref(), &snapshot);
                if drive.take_refreshed() {
                    let _ = cloud::save(drive.tokens());
                }
            })
            .detach();
    }

    /// One line for the sidebar, and whether sync is on.
    pub(super) fn sync_status(&self) -> (String, bool) {
        let state = &self.cloud;
        if state.email.is_none() {
            return ("Eşitleme kapalı".into(), false);
        }
        let text = if state.busy {
            "Eşitleniyor…".into()
        } else if state.error.is_some() {
            "Eşitleme bekliyor".into()
        } else if let Some(at) = state.last_sync {
            format!("Eşitlendi · {}", super::relative_time(at).to_lowercase())
        } else {
            "Drive'a bağlı".into()
        };
        (text, true)
    }

    fn connect_drive(&mut self, cx: &mut Context<Self>) {
        if self.cloud.signing_in.is_some() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.cloud.signing_in = Some(cancel.clone());
        self.cloud.error = None;
        cx.notify();
        let (url_sender, url) = futures::channel::oneshot::channel::<String>();
        let signing_in = cx.background_executor().spawn(async move {
            keycove_drive::authorize(
                move |url| {
                    let _ = url_sender.send(url);
                },
                &cancel,
            )
        });
        cx.spawn(async move |this, cx| {
            if let Ok(url) = url.await {
                let _ = this.update(cx, |_, cx| cx.open_url(&url));
            }
            let result = signing_in.await;
            let _ = this.update(cx, |this, cx| {
                this.cloud.signing_in = None;
                match result {
                    Ok(tokens) => {
                        if let Err(error) = cloud::save(&tokens) {
                            this.cloud.error = Some(format!("Oturum kaydedilemedi: {error}").into());
                        }
                        this.cloud.email = Some(tokens.email.clone().into());
                        this.cloud.drive = Some(Drive::new(tokens));
                        this.cloud.seen.clear();
                        this.cloud.uploaded = None;
                        this.sync_now(cx);
                    }
                    Err(AuthError::Cancelled) => {}
                    Err(error) => this.cloud.error = Some(error.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn cancel_sign_in(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = self.cloud.signing_in.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        cx.notify();
    }

    fn disconnect_drive(&mut self, cx: &mut Context<Self>) {
        if self.cloud.busy {
            return;
        }
        cloud::forget();
        if let Some(drive) = self.cloud.drive.take() {
            cx.background_executor().spawn(async move { drive.revoke() }).detach();
        }
        self.cloud.email = None;
        self.cloud.error = None;
        self.cloud.last_sync = None;
        self.cloud.devices = 0;
        self.notify_toast("Google Drive bağlantısı kesildi", cx);
    }

    pub(super) fn render_sync(&self, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.cloud;
        let mut body = div().flex().flex_col().gap(px(10.));
        if !keycove_drive::configured() {
            body = body.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTE))
                    .child("Bu Keycove derlemesinde Google bağlantısı ayarlanmamış (KEYCOVE_GOOGLE_CLIENT_ID)."),
            );
        } else if let Some(email) = &state.email {
            let status = if state.busy {
                "Eşitleniyor…".to_owned()
            } else {
                match state.last_sync {
                    Some(at) => format!("Son eşitleme: {}", super::relative_time(at).to_lowercase()),
                    None => "Henüz eşitlenmedi".to_owned(),
                }
            };
            let devices = match state.devices {
                0 => "Başka cihaz yok: diğer cihazında Keycove'u kurup “Mevcut kasaya bağlan”ı seç.".to_owned(),
                count => format!("{count} başka cihazla eşitleniyor"),
            };
            body = body
                .child(
                    well()
                        .p(px(12.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(icon("Cloud", ACCENT_TEXT, 16.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(email.clone()))
                                .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(status))
                                .child(div().text_size(px(11.)).text_color(rgb(DIM)).child(devices)),
                        )
                        .child(
                            theme::secondary_button("sync-now")
                                .child(icon("Refresh", DIM, 13.))
                                .child("Şimdi eşitle")
                                .when(state.busy, |button| button.opacity(0.45))
                                .on_click(cx.listener(|this, _, _, cx| this.sync_now(cx))),
                        )
                        .child(
                            theme::secondary_button("drive-off")
                                .child("Bağlantıyı kes")
                                .when(state.busy, |button| button.opacity(0.45))
                                .on_click(cx.listener(|this, _, _, cx| this.disconnect_drive(cx))),
                        ),
                );
        } else if state.signing_in.is_some() {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(12.))
                            .text_color(rgb(DIM))
                            .child("Tarayıcıda Google hesabını seçip izin ver; sonra buraya dön."),
                    )
                    .child(
                        theme::secondary_button("drive-cancel")
                            .child("Vazgeç")
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_sign_in(cx))),
                    ),
            );
        } else {
            body = body.child(
                div().flex().child(
                    primary_button("drive-on", "Google Drive'a bağlan")
                        .on_click(cx.listener(|this, _, _, cx| this.connect_drive(cx))),
                ),
            );
        }
        if let Some(error) = &state.error {
            body = body.child(div().text_size(px(12.)).text_color(rgb(DANGER)).child(error.clone()));
        }
        body = body.child(
            div()
                .text_size(px(11.))
                .text_color(rgb(MUTE))
                .child("Drive'a yalnızca kasa anahtarınla mühürlenmiş kopya gider; Google içeriği okuyamaz. Keycove de Drive'ındaki diğer dosyaları göremez: yalnızca gizli uygulama klasörünü kullanır."),
        );
        super::settings_page::section(
            "Cloud",
            "Eşitleme",
            "Kasanı diğer cihazlarınla Google Drive üzerinden ücretsiz eşitle.",
            body.into_any_element(),
        )
    }
}
