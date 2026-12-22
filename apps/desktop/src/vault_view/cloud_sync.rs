// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Background sync rounds for the open vault (`keycove_sync::engine`).
//! A round reaches the vault and settings through a `ViewLink` on the main thread.

use keycove_i18n::{t, tr};
use super::VaultView;
use super::look_sync::ViewLook;
use crate::cloud;
use crate::theme::{self, accent_text, DANGER, DIM, MUTE, icon, primary_button, well};
use futures::StreamExt;
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, div, relative};
use crate::theme::rgb;
use crate::theme::px;
use keycove_core::UnlockedVault;
use keycove_core::vault::sync::{BlobRef, DeviceId, MergeReport};
use keycove_drive::{AuthError, Connect};
use keycove_sync::engine::{self, LocalVault, Round};
use keycove_sync::timing;
use keycove_sync::{Error, ProgressView, Provider, RoundReport, Store, SyncProgress, SyncState};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

pub(super) struct State {
    /// Moved into the background task during a round.
    pub(super) store: Option<Box<dyn Store>>,
    /// Provider and account label; stays set while `store` is away.
    pub(super) account: Option<(Provider, SharedString)>,
    busy: bool,
    signing_in: Option<(Provider, Arc<AtomicBool>)>,
    /// Signed in, but maybe not to the user's account; gets nothing until they confirm.
    other_account: Option<(Provider, Box<dyn Store>, cloud::AccountDoubt)>,
    /// Persisted between runs; a round works on a copy.
    sync: SyncState,
    changed_since: Option<Instant>,
    /// `None` after a round that needs the user (provider unreachable), until they start one.
    next_pull: Option<Instant>,
    devices: usize,
    error: Option<SharedString>,
    /// Another vault in the account; rounds pause until the user chooses.
    pub(super) conflict: Option<super::vault_conflict::Conflict>,
    dir: std::path::PathBuf,
    /// `UnlockedVault::device_files_key`, for the sign-in and the lists kept beside it.
    pub(super) key: Option<keycove_crypto::Key>,
    /// Attachment transfer progress; poll while `busy`.
    pub(super) progress: Arc<SyncProgress>,
    /// Final upload before lock is running; `progress` may still move.
    flushing: bool,
    watching: bool,
}

impl State {
    pub(super) fn load(key: Option<keycove_crypto::Key>) -> Self {
        let dir = crate::store::profile_dir();
        let store = key.as_ref().and_then(|key| cloud::load(&dir, key));
        Self {
            account: store.as_ref().map(|store| (store.provider(), cloud::label(store.provider(), &store.account()).into())),
            sync: cloud::load_state(&dir, store.is_some()),
            store,
            busy: false,
            signing_in: None,
            other_account: None,
            changed_since: None,
            next_pull: Some(Instant::now()),
            devices: 0,
            error: None,
            conflict: None,
            dir,
            key,
            progress: Arc::new(SyncProgress::new()),
            flushing: false,
            watching: false,
        }
    }
}

type Job = Box<dyn FnOnce(&mut VaultView, &mut Context<VaultView>) + Send>;

/// Each call runs on the main thread between frames; the round blocks on the answer.
#[derive(Clone)]
pub(super) struct ViewLink(futures::channel::mpsc::UnboundedSender<Job>);

impl ViewLink {
    /// Served while any clone is held.
    fn serve(cx: &mut Context<VaultView>) -> ViewLink {
        let (sender, mut jobs) = futures::channel::mpsc::unbounded::<Job>();
        cx.spawn(async move |this, cx| {
            while let Some(job) = jobs.next().await {
                if this.update(cx, |view, cx| job(view, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        ViewLink(sender)
    }

    pub(super) fn call<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut VaultView, &mut Context<VaultView>) -> T + Send + 'static,
    ) -> Option<T> {
        let (answer, answered) = std::sync::mpsc::sync_channel(1);
        let job: Job = Box::new(move |view, cx| {
            let _ = answer.send(work(view, cx));
        });
        self.0.unbounded_send(job).ok()?;
        answered.recv().ok()
    }
}

struct ViewVault(ViewLink);

impl ViewVault {
    fn with<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut UnlockedVault) -> keycove_sync::Result<T> + Send + 'static,
    ) -> keycove_sync::Result<T> {
        // Locked or view dropped meanwhile.
        self.0.call(move |view, _| view.vault.as_mut().map(work)).flatten().unwrap_or(Err(Error::Locked))
    }
}

impl LocalVault for ViewVault {
    fn vault_id(&mut self) -> keycove_sync::Result<keycove_core::VaultId> {
        self.with(<UnlockedVault as LocalVault>::vault_id)
    }

    fn device_id(&mut self) -> keycove_sync::Result<DeviceId> {
        self.with(<UnlockedVault as LocalVault>::device_id)
    }

    fn fingerprint(&mut self) -> keycove_sync::Result<[u8; 32]> {
        self.with(<UnlockedVault as LocalVault>::fingerprint)
    }

    fn export_snapshot(&mut self) -> keycove_sync::Result<Vec<u8>> {
        self.with(<UnlockedVault as LocalVault>::export_snapshot)
    }

    fn export_snapshot_v5(&mut self) -> keycove_sync::Result<(Vec<u8>, Vec<BlobRef>)> {
        self.with(<UnlockedVault as LocalVault>::export_snapshot_v5)
    }

    fn merge_snapshot(&mut self, snapshot: &[u8]) -> keycove_sync::Result<MergeReport> {
        let snapshot = snapshot.to_vec();
        self.with(move |vault| LocalVault::merge_snapshot(vault, &snapshot))
    }

    fn blob_refs(&mut self) -> keycove_sync::Result<Vec<BlobRef>> {
        self.with(<UnlockedVault as LocalVault>::blob_refs)
    }

    fn sealed_blob(&mut self, sha256: &str) -> keycove_sync::Result<Option<Vec<u8>>> {
        let sha256 = sha256.to_owned();
        self.with(move |vault| LocalVault::sealed_blob(vault, &sha256))
    }

    fn store_blob(&mut self, sha256: &str, sealed: &[u8]) -> keycove_sync::Result<bool> {
        let (sha256, sealed) = (sha256.to_owned(), sealed.to_vec());
        self.with(move |vault| LocalVault::store_blob(vault, &sha256, &sealed))
    }

    fn seal_shared(&mut self, label: &str, plain: &[u8]) -> keycove_sync::Result<Vec<u8>> {
        let (label, plain) = (label.to_owned(), Zeroizing::new(plain.to_vec()));
        self.with(move |vault| LocalVault::seal_shared(vault, &label, &plain))
    }

    fn open_shared(&mut self, label: &str, sealed: &[u8]) -> keycove_sync::Result<Zeroizing<Vec<u8>>> {
        let (label, sealed) = (label.to_owned(), sealed.to_vec());
        self.with(move |vault| LocalVault::open_shared(vault, &label, &sealed))
    }

    fn import_never_save(&mut self, sites: &[String]) -> keycove_sync::Result<bool> {
        let sites = sites.to_vec();
        self.with(move |vault| Ok(vault.import_never_save(&sites)?))
    }
}

/// Marks this device's other profiles' vaults so rounds skip them. Re-sent each round since
/// the state resets on a new connection. Returns whether anything was added.
fn keep_profiles_alongside(sync: &mut SyncState) -> bool {
    let mut added = false;
    for vault in crate::store::sibling_vaults() {
        if !sync.is_alongside(vault) {
            sync.keep_alongside(vault);
            added = true;
        }
    }
    added
}

const PROGRESS_POLL: Duration = Duration::from_millis(250);

struct Finished {
    store: Box<dyn Store>,
    sync: SyncState,
    result: keycove_sync::Result<Round>,
}

fn progress_bar(progress: &ProgressView) -> AnyElement {
    div()
        .pt(px(6.))
        .pb(px(2.))
        .flex()
        .flex_col()
        .gap(px(5.))
        .child(
            div()
                .w_full()
                .h(px(4.))
                .rounded_full()
                .bg(theme::alpha(theme::TEXT, 0.12))
                .child(div().h_full().w(relative(progress.fraction().clamp(0., 1.))).rounded_full().bg(theme::accent_fill())),
        )
        .child(div().text_size(px(11.)).text_color(rgb(DIM)).child(progress.detail()))
        .into_any_element()
}

impl VaultView {
    pub(super) fn cloud_tick(&mut self, cx: &mut Context<Self>) {
        let (Some(vault), Some(_)) = (self.vault.as_ref(), self.cloud.store.as_ref()) else {
            return;
        };
        if self.cloud.busy || self.cloud.conflict.is_some() {
            return;
        }
        let Some(next_pull) = self.cloud.next_pull else {
            return;
        };
        let look_dirty = self.settings.sync_look
            && self.cloud.sync.look_synced_at().is_some_and(|at| self.settings.look_changed_at > at);
        let dirty = !self.cloud.sync.is_uploaded(&vault.sync_fingerprint()) || look_dirty;
        let settled = match (dirty, self.cloud.changed_since) {
            (false, _) => {
                self.cloud.changed_since = None;
                false
            }
            (true, None) => {
                self.cloud.changed_since = Some(Instant::now());
                // First sync this session: no reason to wait.
                self.cloud.sync.last_sync().is_none()
            }
            (true, Some(since)) => since.elapsed() >= timing::SETTLE,
        };
        if settled || Instant::now() >= next_pull {
            self.sync_now(cx);
        }
    }

    pub(super) fn sync_now(&mut self, cx: &mut Context<Self>) {
        if self.cloud.busy || self.vault.is_none() {
            return;
        }
        let Some(mut store) = self.cloud.store.take() else {
            return;
        };
        if keep_profiles_alongside(&mut self.cloud.sync) {
            cloud::save_state(&self.cloud.dir, &self.cloud.sync);
        }
        let mut sync = self.cloud.sync.clone();
        let link = ViewLink::serve(cx);
        let dir = self.cloud.dir.clone();
        // Read now so a profile switched meanwhile can't relabel this vault.
        let label = super::look_sync::profile_label();
        let progress = self.cloud.progress.clone();
        self.cloud.busy = true;
        cx.notify();
        self.watch_progress(cx);
        let round = cx.background_executor().spawn(async move {
            let (mut vault, mut look) = (ViewVault(link.clone()), ViewLook(link, dir, label));
            let result = engine::round(store.as_mut(), &mut vault, &mut look, &mut sync, &progress);
            Finished { store, sync, result }
        });
        cx.spawn(async move |this, cx| {
            let finished = round.await;
            let _ = this.update(cx, |this, cx| this.finish_round(finished, cx));
        })
        .detach();
    }

    fn finish_round(&mut self, finished: Finished, cx: &mut Context<Self>) {
        let Finished { mut store, sync, result } = finished;
        self.cloud.busy = false;
        self.cloud.changed_since = None;
        if sync != self.cloud.sync {
            cloud::save_state(&self.cloud.dir, &sync);
        }
        self.cloud.sync = sync;
        if store.take_session_changed() {
            let _ = self.save_session(store.as_ref());
        }
        let report = RoundReport::of(result, &crate::store::sibling_vaults());
        if report.forget_account {
            cloud::doubt_pin(&self.cloud.dir);
        } else if !report.forget_session
            && cloud::load_pin(&self.cloud.dir).is_none()
            && let Some(pin) = keycove_sync::account_pin(store.as_ref())
        {
            cloud::save_pin(&self.cloud.dir, &pin);
        }
        let mut kept = false;
        for vault in &report.keep_alongside {
            if !self.cloud.sync.is_alongside(*vault) {
                self.cloud.sync.keep_alongside(*vault);
                kept = true;
            }
        }
        if kept {
            cloud::save_state(&self.cloud.dir, &self.cloud.sync);
        }
        if report.forget_session {
            cloud::forget(&self.cloud.dir);
            self.cloud.account = None;
        } else {
            self.cloud.store = Some(store);
        }
        self.cloud.error = report.error.map(Into::into);
        if let Some(devices) = report.devices {
            self.cloud.devices = devices;
        }
        if report.conflict.is_empty() {
            self.cloud.next_pull = report.next_in.map(|wait| Instant::now() + wait);
        } else if self.cloud.conflict.is_none() {
            // Another vault in the account: nothing merges or uploads until the user chooses.
            self.cloud.conflict = super::vault_conflict::Conflict::new(report.conflict);
        }
        if report.password_changed {
            self.toast = Some((RoundReport::password_changed_text().into(), Instant::now()));
        }
        if report.reload {
            self.after_remote_change(cx);
        }
        if report.prefs_changed {
            self.refresh_generator(cx);
        }
        cx.notify();
    }

    fn after_remote_change(&mut self, cx: &mut Context<Self>) {
        if self.vault.is_none() {
            return;
        }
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

    /// Uploads pending changes on lock without blocking it.
    pub(super) fn flush_cloud(&mut self, cx: &mut Context<Self>) {
        if self.cloud.busy || self.cloud.conflict.is_some() || self.cloud.store.is_none() {
            return;
        }
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        let Ok(Some(prepared)) = engine::prepare_flush(vault, &self.cloud.sync) else {
            return;
        };
        let (Some(mut store), mut sync) = (self.cloud.store.take(), self.cloud.sync.clone()) else {
            return;
        };
        let dir = self.cloud.dir.clone();
        let progress = self.cloud.progress.clone();
        let connection = cloud::connection(&dir);
        let key = self.cloud.key.as_ref().map(keycove_crypto::Key::try_clone);
        let flush = cx.background_executor().spawn(async move {
            let _running = cloud::FLUSH.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            if cloud::connection(&dir) != connection {
                return;
            }
            let sent = prepared.send(store.as_mut(), &mut sync, &progress).is_ok();
            cloud::if_connected(&dir, connection, || {
                if sent {
                    cloud::save_state(&dir, &sync);
                }
                if store.take_session_changed()
                    && let Some(key) = &key
                {
                    let _ = cloud::save(&dir, store.as_ref(), key);
                }
            });
        });
        self.cloud.flushing = true;
        self.watch_progress(cx);
        cx.spawn(async move |this, cx| {
            flush.await;
            let _ = this.update(cx, |this, cx| {
                this.cloud.flushing = false;
                cx.notify();
            });
        })
        .detach();
    }

    /// Polls attachment progress 4 times a second while a round runs; idle between rounds.
    fn watch_progress(&mut self, cx: &mut Context<Self>) {
        if self.cloud.watching {
            return;
        }
        self.cloud.watching = true;
        let progress = self.cloud.progress.clone();
        cx.spawn(async move |this, cx| {
            let mut shown = None;
            loop {
                cx.background_executor().timer(PROGRESS_POLL).await;
                let now = progress.view();
                let running = this.update(cx, |this, cx| {
                    if now != shown {
                        cx.notify();
                    }
                    let running = this.cloud.busy || this.cloud.flushing;
                    this.cloud.watching = running;
                    running
                });
                if !matches!(running, Ok(true)) {
                    break;
                }
                shown = now;
            }
        })
        .detach();
    }

    pub(super) fn sync_status(&self) -> (String, bool) {
        let state = &self.cloud;
        let Some((provider, _)) = state.account else {
            return (t("Sync off").into(), false);
        };
        let text = if let Some(progress) = state.progress.view() {
            progress.text()
        } else if state.busy {
            t("Syncing…").into()
        } else if state.conflict.is_some() {
            t("Sync paused").into()
        } else if state.error.is_some() {
            t("Sync pending").into()
        } else if let Some(at) = state.sync.last_sync() {
            tr!("Synced · {time}", time = super::relative_time(at).to_lowercase())
        } else {
            tr!("Connected to {provider}", provider = provider.name())
        };
        (text, true)
    }

    fn connect(&mut self, provider: Provider, cx: &mut Context<Self>) {
        if self.cloud.signing_in.is_some() {
            return;
        }
        if provider == Provider::ICloud
            && let Err(error) = crate::sign_in_link::register()
        {
            self.cloud.error = Some(error.into());
            cx.notify();
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.cloud.signing_in = Some((provider, cancel.clone()));
        self.cloud.error = None;
        cx.notify();
        let (url_sender, url) = futures::channel::oneshot::channel::<String>();
        let signing_in = cx.background_executor().spawn(async move {
            provider.sign_in(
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
                    Ok(store) => match cloud::account_doubt(&this.cloud.dir, store.as_ref()) {
                        Some(doubt) => this.cloud.other_account = Some((provider, store, doubt)),
                        None => this.adopt(provider, store, cx),
                    },
                    Err(AuthError::Cancelled) => {}
                    Err(error) => {
                        if let Some(code) = error.problem_code() {
                            keycove_log::problem("sync", "sign-in", code);
                        }
                        this.cloud.error = Some(error.to_string().into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_session(&self, store: &dyn Store) -> Result<(), String> {
        let key = self.cloud.key.as_ref().ok_or("no key")?;
        cloud::save(&self.cloud.dir, store, key)
    }

    /// Starts syncing with a store just signed in to.
    fn adopt(&mut self, provider: Provider, store: Box<dyn Store>, cx: &mut Context<Self>) {
        cloud::renew_connection(&self.cloud.dir);
        if let Err(error) = self.save_session(store.as_ref()) {
            crate::problems::note("sync", "save-session", &error);
            self.cloud.error = Some(tr!("Couldn’t save session: {error}", error).into());
        }
        match keycove_sync::account_pin(store.as_ref()) {
            Some(pin) => cloud::save_pin(&self.cloud.dir, &pin),
            None => cloud::forget_pin(&self.cloud.dir),
        }
        self.cloud.account = Some((provider, cloud::label(provider, &store.account()).into()));
        self.cloud.store = Some(store);
        // A renewal's old copies are still to be deleted, also after signing in again.
        self.cloud.sync = self.cloud.sync.signed_out();
        cloud::save_state(&self.cloud.dir, &self.cloud.sync);
        self.cloud.conflict = None;
        self.sync_now(cx);
    }

    /// The user says the account is theirs.
    fn use_other_account(&mut self, cx: &mut Context<Self>) {
        if let Some((provider, store, _)) = self.cloud.other_account.take() {
            self.adopt(provider, store, cx);
        }
        cx.notify();
    }

    fn refuse_other_account(&mut self, cx: &mut Context<Self>) {
        self.cloud.other_account = None;
        cx.notify();
    }

    fn cancel_sign_in(&mut self, cx: &mut Context<Self>) {
        if let Some((_, cancel)) = self.cloud.signing_in.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        cx.notify();
    }

    /// Keeps `vaults` alongside this one in the account so rounds don't stop for them.
    pub(super) fn keep_alongside(&mut self, vaults: &[keycove_core::VaultId], cx: &mut Context<Self>) {
        for vault in vaults {
            self.cloud.sync.keep_alongside(*vault);
        }
        cloud::save_state(&self.cloud.dir, &self.cloud.sync);
        self.sync_now(cx);
    }

    pub(super) fn disconnect(&mut self, cx: &mut Context<Self>) {
        if self.cloud.busy {
            return;
        }
        cloud::forget(&self.cloud.dir);
        cloud::forget_pin(&self.cloud.dir);
        self.cloud.other_account = None;
        if let Some(store) = self.cloud.store.take() {
            cx.background_executor().spawn(async move { store.disconnect() }).detach();
        }
        let provider = self.cloud.account.take().map(|(provider, _)| provider);
        self.cloud.error = None;
        self.cloud.sync = self.cloud.sync.signed_out();
        self.cloud.devices = 0;
        let left = self.cloud.sync.has_retired();
        if left {
            cloud::save_state(&self.cloud.dir, &self.cloud.sync);
        }
        if let Some(provider) = provider {
            let provider = provider.name();
            let text = if left {
                tr!("Disconnected from {provider}. The copy under your old keys is still there: connect to it again to have it deleted.", provider)
            } else {
                tr!("Disconnected from {provider}", provider)
            };
            self.notify_toast(text, cx);
        }
    }

    /// A round, sign-in or deletion is running; the account can't be changed meanwhile.
    pub(super) fn cloud_busy(&self) -> bool {
        self.cloud.busy
    }

    /// Deletes every copy of this vault from the account, then disconnects (the next round would
    /// upload it again). Other devices keep their own copies.
    pub(super) fn delete_cloud_copy(&mut self, cx: &mut Context<Self>) {
        if self.cloud.busy {
            return;
        }
        let Some(own) = self.vault.as_ref().map(|vault| vault.header().vault_id) else {
            return;
        };
        let Some(mut remote) = self.cloud.store.take() else {
            return;
        };
        self.cloud.busy = true;
        self.cloud.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (remote, result) = cx
                .background_executor()
                .spawn(async move {
                    // An upload from before the last lock would bring the copy back.
                    drop(cloud::FLUSH.lock().unwrap_or_else(|poisoned| poisoned.into_inner()));
                    let result = engine::remove_vault(remote.as_mut(), own);
                    (remote, result)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.cloud.store = Some(remote);
                this.cloud.busy = false;
                let provider = this.sync_provider().map_or("", Provider::name);
                match result {
                    Ok(()) => {
                        this.disconnect(cx);
                        this.notify_toast(tr!("The copy on {provider} is deleted", provider), cx);
                    }
                    Err(error) => {
                        this.cloud.error = Some(tr!("Couldn’t delete: {error}", error).into());
                        this.notify_toast(tr!("Couldn’t delete: {error}", error), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn sync_provider(&self) -> Option<Provider> {
        self.cloud.account.as_ref().map(|(provider, _)| *provider)
    }

    pub(super) fn render_sync(&self, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.cloud;
        let mut body = div().flex().flex_col().gap(px(10.));
        let offered: Vec<Provider> = Provider::ALL.into_iter().filter(|provider| provider.configured()).collect();
        if let Some((_, account)) = &state.account {
            let progress = state.progress.view();
            let status = if let Some(progress) = &progress {
                progress.text()
            } else if state.busy {
                t("Syncing…").to_owned()
            } else {
                match state.sync.last_sync() {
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
                                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(account.clone()))
                                .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(status))
                                .when_some(progress, |column, progress| column.child(progress_bar(&progress)))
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
                            theme::secondary_button("sync-off")
                                .child(t("Disconnect"))
                                .when(state.busy, |button| button.opacity(0.45))
                                .on_click(cx.listener(|this, _, _, cx| this.disconnect(cx))),
                        ),
                );
        } else if let Some((provider, _, doubt)) = &state.other_account {
            let provider = provider.name();
            let first = *doubt == cloud::AccountDoubt::First;
            let (title, text) = if first {
                (
                    tr!("Did you just sign in to {provider}?", provider),
                    tr!("{provider} answered the sign-in, but doesn’t say whose account it is. Go on only if you finished signing in yourself in the browser just now. If its page is still waiting for you, someone may have sent you a sign-in link: cancel.", provider),
                )
            } else {
                (
                    tr!("Another {provider} account", provider),
                    tr!("You signed in to a different {provider} account than the one this vault synced with before. If you didn’t mean to switch, someone may have sent you a sign-in link: don’t use it.", provider),
                )
            };
            body = body.child(
                well()
                    .p(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(icon("Alert", DANGER, 14.))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(title),
                            ),
                    )
                    .child(div().text_size(px(12.)).text_color(rgb(DIM)).child(text))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(
                                primary_button("sync-other-account", if first { t("Yes, it was me") } else { t("Use this account") })
                                    .on_click(cx.listener(|this, _, _, cx| this.use_other_account(cx))),
                            )
                            .child(
                                theme::secondary_button("sync-other-account-no")
                                    .child(t("Cancel"))
                                    .on_click(cx.listener(|this, _, _, cx| this.refuse_other_account(cx))),
                            ),
                    ),
            );
        } else if let Some((provider, _)) = &state.signing_in {
            let waiting = match provider {
                Provider::Google => t("Choose your Google account in the browser, grant access, then return here."),
                Provider::ICloud => t("Sign in with your Apple Account in the browser, then return here."),
            };
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().flex_1().text_size(px(12.)).text_color(rgb(DIM)).child(waiting))
                    .child(
                        theme::secondary_button("sync-cancel")
                            .child(t("Cancel"))
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_sign_in(cx))),
                    ),
            );
        } else if offered.is_empty() {
            body = body.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTE))
                    .child(t("Cloud sync isn’t configured in this build of Keycove.")),
            );
        } else {
            body = body.child(div().flex().gap(px(8.)).children(offered.into_iter().map(|provider| {
                primary_button(
                    SharedString::from(format!("sync-on-{}", provider.id())),
                    tr!("Connect to {provider}", provider = provider.name()),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.connect(provider, cx)))
            })));
        }
        if let Some(error) = &state.error {
            body = body.child(div().text_size(px(12.)).text_color(rgb(DANGER)).child(error.clone()));
        }
        body = body.child(
            div()
                .text_size(px(11.))
                .text_color(rgb(MUTE))
                .child(t("Only a copy encrypted with your vault key leaves this device; Google and Apple can’t read it. Keycove keeps its files apart from yours: a hidden app folder on Google Drive, its own container on iCloud. Your devices sync through one of them at a time.")),
        );
        super::settings_page::section(
            "Cloud",
            t("Sync"),
            t("Sync your vault across devices for free with Google Drive or iCloud."),
            body.into_any_element(),
        )
    }
}
