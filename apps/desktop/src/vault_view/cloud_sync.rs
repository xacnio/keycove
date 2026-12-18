//! Keeping the open vault in step with the user's other devices through the sync provider the
//! person connected (Google Drive or iCloud).
//!
//! The rounds are `keycove_sync::engine`'s, the same as on the phones: download the snapshots
//! other devices uploaded since the last round, merge them, upload this device's snapshot if
//! anything changed, and share the look. A round runs a few seconds after a local change, every
//! few minutes, and once right after unlocking. It runs in the background and reaches the vault
//! and the settings through a [`ViewLink`], so they stay with the view on the main thread.

use keycove_i18n::{t, tr};
use super::VaultView;
use super::look_sync::ViewLook;
use crate::cloud;
use crate::theme::{self, accent_text, DANGER, DIM, MUTE, icon, primary_button, well};
use futures::StreamExt;
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, div, rgb};
use crate::theme::px;
use keycove_core::UnlockedVault;
use keycove_core::vault::sync::{DeviceId, MergeReport};
use keycove_drive::{AuthError, Connect};
use keycove_sync::engine::{self, LocalVault, Round};
use keycove_sync::{Error, Provider, Store, SyncState};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// How long a local change waits before it is uploaded, so a burst of edits goes up once.
const SETTLE: Duration = Duration::from_secs(4);
const PULL_EVERY: Duration = Duration::from_secs(180);
const RETRY_AFTER: Duration = Duration::from_secs(60);

pub(super) struct State {
    /// Held here between round trips; moved into the background during one.
    pub(super) store: Option<Box<dyn Store>>,
    /// The provider and the account as shown, while connected (also while `store` is away).
    pub(super) account: Option<(Provider, SharedString)>,
    busy: bool,
    /// The provider being signed in to, and the flag that cancels it.
    signing_in: Option<(Provider, Arc<AtomicBool>)>,
    /// How far the rounds got, kept between runs; a round works on a copy.
    sync: SyncState,
    changed_since: Option<Instant>,
    next_pull: Instant,
    devices: usize,
    error: Option<SharedString>,
    /// Another vault in the account: rounds stop until the person chooses.
    pub(super) conflict: Option<super::vault_conflict::Conflict>,
}

impl State {
    pub(super) fn load() -> Self {
        let store = cloud::load();
        Self {
            account: store.as_ref().map(|store| (store.provider(), cloud::label(store.provider(), &store.account()).into())),
            sync: cloud::load_state(store.is_some()),
            store,
            busy: false,
            signing_in: None,
            changed_since: None,
            next_pull: Instant::now(),
            devices: 0,
            error: None,
            conflict: None,
        }
    }
}

/// Work for the view, sent from a round in the background.
type Job = Box<dyn FnOnce(&mut VaultView, &mut Context<VaultView>) + Send>;

/// The view as a round in the background reaches it: each call runs on the main thread between
/// frames, and the round waits for its answer.
#[derive(Clone)]
pub(super) struct ViewLink(futures::channel::mpsc::UnboundedSender<Job>);

impl ViewLink {
    /// A link to the view, served while any copy of it is held.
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

    /// Runs `work` on the view; `None` once the view is gone.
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

/// The view's vault, for a round.
struct ViewVault(ViewLink);

impl ViewVault {
    fn with<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut UnlockedVault) -> keycove_sync::Result<T> + Send + 'static,
    ) -> keycove_sync::Result<T> {
        // Locked meanwhile, or the view went away.
        self.0.call(move |view, _| view.vault.as_mut().map(work)).flatten().unwrap_or(Err(Error::Locked))
    }
}

impl LocalVault for ViewVault {
    fn vault_id(&mut self) -> keycove_sync::Result<keycove_core::VaultId> {
        self.with(|vault| LocalVault::vault_id(vault))
    }

    fn device_id(&mut self) -> keycove_sync::Result<DeviceId> {
        self.with(|vault| LocalVault::device_id(vault))
    }

    fn fingerprint(&mut self) -> keycove_sync::Result<[u8; 32]> {
        self.with(|vault| LocalVault::fingerprint(vault))
    }

    fn export_snapshot(&mut self) -> keycove_sync::Result<Vec<u8>> {
        self.with(|vault| LocalVault::export_snapshot(vault))
    }

    fn merge_snapshot(&mut self, snapshot: &[u8]) -> keycove_sync::Result<MergeReport> {
        let snapshot = snapshot.to_vec();
        self.with(move |vault| LocalVault::merge_snapshot(vault, &snapshot))
    }

    fn seal_shared(&mut self, label: &str, plain: &[u8]) -> keycove_sync::Result<Vec<u8>> {
        let (label, plain) = (label.to_owned(), Zeroizing::new(plain.to_vec()));
        self.with(move |vault| LocalVault::seal_shared(vault, &label, &plain))
    }

    fn open_shared(&mut self, label: &str, sealed: &[u8]) -> keycove_sync::Result<Zeroizing<Vec<u8>>> {
        let (label, sealed) = (label.to_owned(), sealed.to_vec());
        self.with(move |vault| LocalVault::open_shared(vault, &label, &sealed))
    }
}

/// What a round in the background gives back.
struct Finished {
    store: Box<dyn Store>,
    sync: SyncState,
    result: keycove_sync::Result<Round>,
}

impl VaultView {
    /// Called every second: starts a round trip when one is due.
    pub(super) fn cloud_tick(&mut self, cx: &mut Context<Self>) {
        let (Some(vault), Some(_)) = (self.vault.as_ref(), self.cloud.store.as_ref()) else {
            return;
        };
        if self.cloud.busy || self.cloud.conflict.is_some() {
            return;
        }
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
                // Nothing uploaded yet this session: no reason to wait.
                self.cloud.sync.last_sync().is_none()
            }
            (true, Some(since)) => since.elapsed() >= SETTLE,
        };
        if settled || Instant::now() >= self.cloud.next_pull {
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
        let mut sync = self.cloud.sync.clone();
        let link = ViewLink::serve(cx);
        self.cloud.busy = true;
        cx.notify();
        let round = cx.background_executor().spawn(async move {
            let (mut vault, mut look) = (ViewVault(link.clone()), ViewLook(link));
            let result = engine::round(store.as_mut(), &mut vault, &mut look, &mut sync);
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
            cloud::save_state(&sync);
        }
        self.cloud.sync = sync;
        if store.take_session_changed() {
            let _ = cloud::save(store.as_ref());
        }
        match result {
            Ok(round) if !round.others.is_empty() => {
                // Another vault in the account: nothing merges or goes up until the person chooses.
                if self.cloud.conflict.is_none() {
                    self.cloud.conflict = super::vault_conflict::Conflict::new(round.others);
                }
                self.cloud.store = Some(store);
            }
            Ok(round) => {
                self.cloud.next_pull = Instant::now() + PULL_EVERY;
                self.cloud.devices = round.devices;
                self.cloud.error = round
                    .problem
                    .map(|error| tr!("Couldn’t merge a copy from another device: {error}", error).into());
                self.cloud.store = Some(store);
                if round.password_changed {
                    self.toast = Some((
                        t("Your master password changed on another device. Use the new one next time you unlock.").into(),
                        Instant::now(),
                    ));
                }
                if round.changed || round.password_changed {
                    self.after_remote_change(cx);
                }
            }
            Err(Error::SignedOut(provider)) => {
                cloud::forget();
                self.cloud.account = None;
                self.cloud.error =
                    Some(tr!("Your {provider} session expired. Reconnect to keep syncing.", provider = provider.name()).into());
            }
            Err(error) => {
                self.cloud.next_pull = Instant::now() + RETRY_AFTER;
                self.cloud.error = Some(error.to_string().into());
                self.cloud.store = Some(store);
            }
        }
        cx.notify();
    }

    /// Items changed underneath the view: reload what it shows.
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

    /// Uploads a last change on the way to locking, without holding the lock up.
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
        cx.background_executor()
            .spawn(async move {
                if prepared.send(store.as_mut(), &mut sync).is_ok() {
                    cloud::save_state(&sync);
                }
                if store.take_session_changed() {
                    let _ = cloud::save(store.as_ref());
                }
            })
            .detach();
    }

    /// One line for the sidebar, and whether sync is on.
    pub(super) fn sync_status(&self) -> (String, bool) {
        let state = &self.cloud;
        let Some((provider, _)) = state.account else {
            return (t("Sync off").into(), false);
        };
        let text = if state.busy {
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
                    Ok(store) => {
                        if let Err(error) = cloud::save(store.as_ref()) {
                            this.cloud.error = Some(tr!("Couldn’t save session: {error}", error).into());
                        }
                        this.cloud.account = Some((provider, cloud::label(provider, &store.account()).into()));
                        this.cloud.store = Some(store);
                        this.cloud.sync = SyncState::default();
                        cloud::save_state(&this.cloud.sync);
                        this.cloud.conflict = None;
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
        if let Some((_, cancel)) = self.cloud.signing_in.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        cx.notify();
    }

    /// Signs out of the provider. Connecting to another one starts from here.
    pub(super) fn disconnect(&mut self, cx: &mut Context<Self>) {
        if self.cloud.busy {
            return;
        }
        cloud::forget();
        if let Some(store) = self.cloud.store.take() {
            cx.background_executor().spawn(async move { store.disconnect() }).detach();
        }
        let provider = self.cloud.account.take().map(|(provider, _)| provider);
        self.cloud.error = None;
        self.cloud.sync = SyncState::default();
        self.cloud.devices = 0;
        if let Some(provider) = provider {
            self.notify_toast(tr!("Disconnected from {provider}", provider = provider.name()), cx);
        }
    }

    /// The provider sync runs through, while connected.
    pub fn sync_provider(&self) -> Option<Provider> {
        self.cloud.account.as_ref().map(|(provider, _)| *provider)
    }

    pub(super) fn render_sync(&self, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.cloud;
        let mut body = div().flex().flex_col().gap(px(10.));
        let offered: Vec<Provider> = Provider::ALL.into_iter().filter(|provider| provider.configured()).collect();
        if let Some((_, account)) = &state.account {
            let status = if state.busy {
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
