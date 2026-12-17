//! Keeping the open vault in step with the user's other devices through Google Drive.
//!
//! A round trip: download the snapshots other devices uploaded since the last look, merge them,
//! then upload this device's snapshot if anything changed. It runs a few seconds after a local
//! change, every few minutes, and once right after unlocking. Network calls run in the
//! background; merging and sealing happen here, where the vault lives. The look (accent and
//! background) rides along, see `look_sync`.

use keycove_i18n::{t, tr};
use super::VaultView;
use super::look_sync;
use crate::cloud;
use crate::theme::{self, accent_text, DANGER, DIM, MUTE, icon, primary_button, well};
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
    pub(super) drive: Option<Drive>,
    pub(super) email: Option<SharedString>,
    busy: bool,
    signing_in: Option<Arc<AtomicBool>>,
    /// Remote file id → modified time already merged.
    pub(super) seen: HashMap<String, String>,
    /// The look on Drive as last read or written, kept while its file stays unchanged.
    pub(super) look_remote: Option<look_sync::Look>,
    /// The `changed_at` of the look on Drive; `None` until a round has looked.
    pub(super) look_synced_at: Option<i64>,
    uploaded: Option<[u8; 32]>,
    changed_since: Option<Instant>,
    next_pull: Instant,
    last_sync: Option<i64>,
    devices: usize,
    error: Option<SharedString>,
    /// Another vault in the account: rounds stop until the person chooses.
    pub(super) conflict: Option<super::vault_conflict::Conflict>,
    /// A round has looked at the account since sign-in and found no other vault, so a copy
    /// may go up without one.
    checked: bool,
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
            look_remote: None,
            look_synced_at: None,
            uploaded: None,
            changed_since: None,
            next_pull: Instant::now(),
            last_sync: None,
            devices: 0,
            error: None,
            conflict: None,
            checked: false,
        }
    }
}

/// One round trip's network result.
struct Pulled {
    drive: Drive,
    result: keycove_drive::Result<cloud::Pulled>,
}

/// What a round still has to send after merging.
struct Outgoing {
    drive: Drive,
    /// The existing file's id, this device's snapshot and its fingerprint.
    snapshot: Option<(Option<String>, Vec<u8>, [u8; 32])>,
    look: look_sync::Plan,
    /// A copy from another device that couldn't be merged.
    problem: Option<String>,
}

impl VaultView {
    /// Called every second: starts a round trip when one is due.
    pub(super) fn cloud_tick(&mut self, cx: &mut Context<Self>) {
        let (Some(vault), Some(_)) = (self.vault.as_ref(), self.cloud.drive.as_ref()) else {
            return;
        };
        if self.cloud.busy || self.cloud.conflict.is_some() {
            return;
        }
        let look_dirty = self.settings.sync_look
            && self.cloud.look_synced_at.is_some_and(|at| self.settings.look_changed_at > at);
        let dirty = self.cloud.uploaded != Some(vault.sync_fingerprint()) || look_dirty;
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
        let fetch_look = self.settings.sync_look;
        self.cloud.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let own_name = own.clone();
            let pulled = cx
                .background_executor()
                .spawn(async move {
                    let result = cloud::pull(&mut drive, vault_id, &own_name, &seen, fetch_look);
                    Pulled { drive, result }
                })
                .await;
            let outgoing = this.update(cx, |this, cx| this.merge_pulled(pulled, &own, cx));
            let Ok(Some(Outgoing { mut drive, snapshot, look, problem })) = outgoing else {
                return;
            };
            if let Some((existing, snapshot, fingerprint)) = snapshot {
                let (back, result) = cx
                    .background_executor()
                    .spawn(async move {
                        let result = drive.upload(&own, existing.as_deref(), &snapshot);
                        (drive, result)
                    })
                    .await;
                drive = back;
                match result {
                    Ok(file) => {
                        let _ = this.update(cx, |this, _| {
                            this.cloud.seen.insert(file.id, file.modified);
                            this.cloud.uploaded = Some(fingerprint);
                        });
                    }
                    Err(error) => {
                        let _ = this.update(cx, |this, cx| this.finish_round(drive, Some(error), cx));
                        return;
                    }
                }
            }
            let (drive, error) = look_sync::run(this.clone(), cx, drive, look).await;
            let _ = this.update(cx, |this, cx| {
                let failed = error.is_some();
                this.finish_round(drive, error, cx);
                if !failed && let Some(problem) = problem {
                    this.cloud.error = Some(problem.into());
                }
            });
        })
        .detach();
    }

    /// Merges what came down. Returns what to send, or `None` when the round ends here.
    fn merge_pulled(&mut self, pulled: Pulled, own: &str, cx: &mut Context<Self>) -> Option<Outgoing> {
        let Pulled { drive, result } = pulled;
        let pulled = match result {
            Ok(pulled) => pulled,
            Err(error) => {
                self.finish_round(drive, Some(error), cx);
                return None;
            }
        };
        if !pulled.others.is_empty() {
            // Another vault in the account: nothing merges or goes up until the person chooses.
            if self.cloud.conflict.is_none() {
                self.cloud.conflict = super::vault_conflict::Conflict::new(pulled.others);
            }
            self.cloud.drive = Some(drive);
            self.cloud.busy = false;
            self.cloud.changed_since = None;
            cx.notify();
            return None;
        }
        self.cloud.checked = true;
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
                            t("Your master password changed on another device. Use the new one next time you unlock.").into(),
                            Instant::now(),
                        ));
                    }
                    self.cloud.seen.insert(file.id.clone(), file.modified.clone());
                }
                // Keep going: one bad file must not stop the rest from syncing.
                Err(error) => problem = Some(tr!("Couldn’t merge a copy from another device: {error}", error)),
            }
        }
        self.cloud.devices = pulled.files.iter().filter(|file| file.name != own).count();
        if changed {
            self.after_remote_change(cx);
        }
        let existing = pulled.files.iter().find(|file| file.name == own).map(|file| file.id.clone());
        let look = self.plan_look(pulled.look, pulled.picture, pulled.look_bytes, cx);
        let vault = self.vault.as_mut()?;
        let fingerprint = vault.sync_fingerprint();
        let snapshot = if existing.is_some() && self.cloud.uploaded == Some(fingerprint) {
            None
        } else {
            match vault.export_snapshot() {
                Ok(snapshot) => Some((existing, snapshot, fingerprint)),
                Err(error) => {
                    self.cloud.drive = Some(drive);
                    self.cloud.busy = false;
                    self.cloud.error = Some(tr!("Couldn’t prepare a copy: {error}", error).into());
                    cx.notify();
                    return None;
                }
            }
        };
        if snapshot.is_none() && matches!(look, look_sync::Plan::Nothing) {
            self.finish_round(drive, None, cx);
            self.cloud.error = problem.map(Into::into);
            return None;
        }
        Some(Outgoing { drive, snapshot, look, problem })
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
                self.cloud.error = Some(t("Your Google session expired. Reconnect to keep syncing.").into());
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
        if self.cloud.busy || self.cloud.conflict.is_some() || !self.cloud.checked {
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
            return (t("Sync off").into(), false);
        }
        let text = if state.busy {
            t("Syncing…").into()
        } else if state.conflict.is_some() {
            t("Sync paused").into()
        } else if state.error.is_some() {
            t("Sync pending").into()
        } else if let Some(at) = state.last_sync {
            tr!("Synced · {time}", time = super::relative_time(at).to_lowercase())
        } else {
            t("Connected to Drive").into()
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
                            this.cloud.error = Some(tr!("Couldn’t save session: {error}", error).into());
                        }
                        this.cloud.email = Some(tokens.email.clone().into());
                        this.cloud.drive = Some(Drive::new(tokens));
                        this.cloud.seen.clear();
                        this.cloud.look_remote = None;
                        this.cloud.look_synced_at = None;
                        this.cloud.uploaded = None;
                        this.cloud.conflict = None;
                        this.cloud.checked = false;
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

    pub(super) fn disconnect_drive(&mut self, cx: &mut Context<Self>) {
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
        self.cloud.checked = false;
        self.notify_toast(t("Disconnected from Google Drive"), cx);
    }

    pub(super) fn render_sync(&self, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.cloud;
        let mut body = div().flex().flex_col().gap(px(10.));
        if !keycove_drive::configured() {
            body = body.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTE))
                    .child(t("Google sign-in isn’t configured in this build of Keycove (KEYCOVE_GOOGLE_CLIENT_ID).")),
            );
        } else if let Some(email) = &state.email {
            let status = if state.busy {
                t("Syncing…").to_owned()
            } else {
                match state.last_sync {
                    Some(at) => tr!("Last sync: {time}", time = super::relative_time(at).to_lowercase()),
                    None => t("Not synced yet").to_owned(),
                }
            };
            let devices = match state.devices {
                0 => t("No other devices. Install Keycove on another device and choose “Connect to your existing vault”.").to_owned(),
                count => tr!("Syncing with {count} other {count|device|devices}", count),
            };
            body = body
                .child(
                    well()
                        .p(px(12.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(icon("Cloud", accent_text(), 16.))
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
                                .child(t("Sync now"))
                                .when(state.busy, |button| button.opacity(0.45))
                                .on_click(cx.listener(|this, _, _, cx| this.sync_now(cx))),
                        )
                        .child(
                            theme::secondary_button("drive-off")
                                .child(t("Disconnect"))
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
                            .child(t("Choose your Google account in the browser, grant access, then return here.")),
                    )
                    .child(
                        theme::secondary_button("drive-cancel")
                            .child(t("Cancel"))
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_sign_in(cx))),
                    ),
            );
        } else {
            body = body.child(
                div().flex().child(
                    primary_button("drive-on", t("Connect to Google Drive"))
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
                .child(t("Only a copy encrypted with your vault key goes to Drive. Google can’t read it. Keycove uses a hidden app folder and can’t see your other Drive files.")),
        );
        super::settings_page::section(
            "Cloud",
            t("Sync"),
            t("Sync your vault across devices for free with Google Drive."),
            body.into_any_element(),
        )
    }
}
