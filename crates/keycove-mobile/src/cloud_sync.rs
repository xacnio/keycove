// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Cloud sync for the phones: the desktop's `keycove_sync` engine over an app-provided store.
//! Every call blocks: run the engine on one background thread, never on the main thread.

use crate::with_vault;
use keycove_core::vault::sync::{BlobRef, DeviceId, MergeReport};
use keycove_core::{UnlockedVault, Vault, VaultId};
use keycove_crypto::{AccountSecretKey, SecretBytes};
use keycove_drive::cloudkit::{CloudKit, SignIn};
use keycove_drive::{AuthError, Connect, GoogleDrive};
use keycove_sync::engine::{self, LocalLook, LocalVault, Prepared};
use keycove_sync::state::Legacy;
use keycove_sync::{Error, Look, Provider, Store, SyncProgress, SyncState, names, timing};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use zeroize::Zeroizing;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SyncProvider {
    Google,
    ICloud,
}

impl From<Provider> for SyncProvider {
    fn from(provider: Provider) -> Self {
        match provider {
            Provider::Google => SyncProvider::Google,
            Provider::ICloud => SyncProvider::ICloud,
        }
    }
}

impl From<SyncProvider> for Provider {
    fn from(provider: SyncProvider) -> Self {
        match provider {
            SyncProvider::Google => Provider::Google,
            SyncProvider::ICloud => Provider::ICloud,
        }
    }
}

/// Provider id kept with the session, the same on every platform: `google`, `icloud`.
#[uniffi::export]
pub fn sync_provider_id(provider: SyncProvider) -> String {
    Provider::from(provider).id().into()
}

#[uniffi::export]
pub fn sync_provider_from_id(id: String) -> Option<SyncProvider> {
    Provider::from_id(&id).map(Into::into)
}

/// Whether this build has the CloudKit API token.
#[uniffi::export]
pub fn icloud_configured() -> bool {
    Provider::ICloud.configured()
}

/// `modified` is UTC RFC 3339 with milliseconds: text order is time order, and it changes on
/// every upload.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RemoteFile {
    /// Stable across uploads.
    pub id: String,
    pub name: String,
    pub modified: String,
    pub size: u64,
}

impl From<keycove_sync::RemoteFile> for RemoteFile {
    fn from(file: keycove_sync::RemoteFile) -> Self {
        RemoteFile { id: file.id, name: file.name, modified: file.modified, size: file.size }
    }
}

impl From<RemoteFile> for keycove_sync::RemoteFile {
    fn from(file: RemoteFile) -> Self {
        keycove_sync::RemoteFile { id: file.id, name: file.name, modified: file.modified, size: file.size }
    }
}

#[derive(Debug, uniffi::Error)]
pub enum StoreError {
    /// The session ended; sign in again.
    SignedOut,
    /// Provider unreachable; the next round retries.
    Offline { reason: String },
    /// `detail`, not `message`: Kotlin exceptions already have a `message`.
    Api { status: u16, detail: String },
    /// A sign-in for another account came in right after this one's; sign in again.
    OtherAccount,
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::SignedOut => f.write_str("signed out"),
            StoreError::Offline { reason } => write!(f, "offline: {reason}"),
            StoreError::Api { status, detail } => write!(f, "{status}: {detail}"),
            StoreError::OtherAccount => f.write_str("another account signed in"),
        }
    }
}

impl std::error::Error for StoreError {}

/// A Swift/Kotlin store call that failed unexpectedly.
impl From<uniffi::UnexpectedUniFFICallbackError> for StoreError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        StoreError::Offline { reason: error.reason }
    }
}

impl From<Error> for StoreError {
    fn from(error: Error) -> Self {
        match error {
            Error::SignedOut(_) => StoreError::SignedOut,
            Error::OtherAccount(_) => StoreError::OtherAccount,
            Error::Offline(_, reason) => StoreError::Offline { reason },
            Error::Api(_, status, message) => StoreError::Api { status, detail: message },
            other => StoreError::Api { status: 0, detail: other.to_string() },
        }
    }
}

impl StoreError {
    fn into_sync(self, provider: Provider) -> Error {
        match self {
            StoreError::SignedOut => Error::SignedOut(provider),
            StoreError::Offline { reason } => Error::Offline(provider, reason),
            StoreError::Api { status, detail } => Error::Api(provider, status, detail),
            StoreError::OtherAccount => Error::OtherAccount(provider),
        }
    }
}

/// A signed-in provider account holding sealed files. Every method blocks.
#[uniffi::export(with_foreign)]
pub trait RemoteStore: Send + Sync {
    fn provider(&self) -> SyncProvider;
    /// Email to show, or empty when the provider doesn't say.
    fn account(&self) -> String;
    fn list(&self, prefix: String) -> Result<Vec<RemoteFile>, StoreError>;
    fn download(&self, id: String) -> Result<Vec<u8>, StoreError>;
    /// Writes `name`, replacing `existing` when given.
    fn upload(&self, name: String, existing: Option<String>, bytes: Vec<u8>) -> Result<RemoteFile, StoreError>;
    /// Deleting a missing file is not an error.
    fn delete(&self, id: String) -> Result<(), StoreError>;
    /// What to keep (sealed) to recreate the store; `None` when the system keeps the sign-in.
    fn session(&self) -> Option<Vec<u8>>;
    /// True once after the session changed.
    fn take_session_changed(&self) -> bool;
    /// Revokes access where the provider allows it. Best effort.
    fn disconnect(&self);
}

struct RustStore(Mutex<Option<Box<dyn Store>>>);

/// Stores made here, so the engine reaches them directly (with byte progress) when the app hands
/// one back.
static MADE_HERE: Mutex<Vec<Weak<RustStore>>> = Mutex::new(Vec::new());

impl RustStore {
    fn wrap(store: impl Store + 'static) -> Arc<dyn RemoteStore> {
        let made = Arc::new(RustStore(Mutex::new(Some(Box::new(store)))));
        let mut known = lock(&MADE_HERE);
        known.retain(|store| store.strong_count() > 0);
        known.push(Arc::downgrade(&made));
        made
    }

    /// A `Weak` in [`MADE_HERE`] keeps the address from being reused, so same address = same store.
    fn behind(store: &Arc<dyn RemoteStore>) -> Option<Arc<RustStore>> {
        let address = Arc::as_ptr(store) as *const ();
        lock(&MADE_HERE).iter().find(|made| made.as_ptr() as *const () == address).and_then(Weak::upgrade)
    }

    fn with<T>(&self, work: impl FnOnce(&mut dyn Store) -> keycove_sync::Result<T>) -> Result<T, StoreError> {
        match lock(&self.0).as_mut() {
            Some(store) => work(store.as_mut()).map_err(Into::into),
            None => Err(StoreError::SignedOut),
        }
    }

    fn with_sync<T>(&self, provider: Provider, work: impl FnOnce(&mut dyn Store) -> keycove_sync::Result<T>) -> keycove_sync::Result<T> {
        match lock(&self.0).as_mut() {
            Some(store) => work(store.as_mut()),
            None => Err(Error::SignedOut(provider)),
        }
    }
}

impl RemoteStore for RustStore {
    fn provider(&self) -> SyncProvider {
        lock(&self.0).as_ref().map_or(SyncProvider::ICloud, |store| store.provider().into())
    }

    fn account(&self) -> String {
        lock(&self.0).as_ref().map(|store| store.account()).unwrap_or_default()
    }

    fn list(&self, prefix: String) -> Result<Vec<RemoteFile>, StoreError> {
        self.with(|store| store.list(&prefix)).map(|files| files.into_iter().map(Into::into).collect())
    }

    fn download(&self, id: String) -> Result<Vec<u8>, StoreError> {
        self.with(|store| store.download(&id))
    }

    fn upload(&self, name: String, existing: Option<String>, bytes: Vec<u8>) -> Result<RemoteFile, StoreError> {
        self.with(|store| store.upload(&name, existing.as_deref(), &bytes)).map(Into::into)
    }

    fn delete(&self, id: String) -> Result<(), StoreError> {
        self.with(|store| store.delete(&id))
    }

    fn session(&self) -> Option<Vec<u8>> {
        let session = lock(&self.0).as_ref()?.session();
        (!session.is_empty()).then(|| session.to_vec())
    }

    fn take_session_changed(&self) -> bool {
        lock(&self.0).as_mut().is_some_and(|store| store.take_session_changed())
    }

    fn disconnect(&self) {
        if let Some(store) = lock(&self.0).take() {
            store.disconnect();
        }
    }
}

struct Remote {
    store: Arc<dyn RemoteStore>,
    provider: Provider,
    /// Set when made here: transfers go to it directly, with progress.
    rust: Option<Arc<RustStore>>,
}

impl Remote {
    #[allow(clippy::new_ret_no_self)]
    fn new(store: Arc<dyn RemoteStore>) -> Box<dyn Store> {
        let provider = store.provider().into();
        let rust = RustStore::behind(&store);
        Box::new(Remote { store, provider, rust })
    }
}

impl Store for Remote {
    fn provider(&self) -> Provider {
        self.provider
    }

    fn account(&self) -> String {
        self.store.account()
    }

    fn list(&mut self, prefix: &str) -> keycove_sync::Result<Vec<keycove_sync::RemoteFile>> {
        let files = self.store.list(prefix.into()).map_err(|error| error.into_sync(self.provider))?;
        Ok(files.into_iter().map(Into::into).collect())
    }

    fn download(&mut self, id: &str) -> keycove_sync::Result<Vec<u8>> {
        self.store.download(id.into()).map_err(|error| error.into_sync(self.provider))
    }

    fn upload(&mut self, name: &str, existing: Option<&str>, bytes: &[u8]) -> keycove_sync::Result<keycove_sync::RemoteFile> {
        let file = self
            .store
            .upload(name.into(), existing.map(Into::into), bytes.to_vec())
            .map_err(|error| error.into_sync(self.provider))?;
        Ok(file.into())
    }

    fn download_with(&mut self, id: &str, progress: &mut dyn FnMut(u64)) -> keycove_sync::Result<Vec<u8>> {
        match &self.rust {
            Some(rust) => rust.with_sync(self.provider, |store| store.download_with(id, progress)),
            None => {
                let bytes = self.download(id)?;
                progress(bytes.len() as u64);
                Ok(bytes)
            }
        }
    }

    fn upload_with(
        &mut self,
        name: &str,
        existing: Option<&str>,
        bytes: &[u8],
        progress: &mut dyn FnMut(u64),
    ) -> keycove_sync::Result<keycove_sync::RemoteFile> {
        match &self.rust {
            Some(rust) => rust.with_sync(self.provider, |store| store.upload_with(name, existing, bytes, progress)),
            None => {
                let file = self.upload(name, existing, bytes)?;
                progress(bytes.len() as u64);
                Ok(file)
            }
        }
    }

    fn delete(&mut self, id: &str) -> keycove_sync::Result<()> {
        self.store.delete(id.into()).map_err(|error| error.into_sync(self.provider))
    }

    fn take_session_changed(&mut self) -> bool {
        self.store.take_session_changed()
    }

    fn session(&self) -> Zeroizing<Vec<u8>> {
        Zeroizing::new(self.store.session().unwrap_or_default())
    }

    fn disconnect(self: Box<Self>) {
        self.store.disconnect();
    }
}

/// Google access tokens from the system sign-in, which keeps the grant.
#[uniffi::export(with_foreign)]
pub trait GoogleTokens: Send + Sync {
    /// A `drive.appdata` token. `refused` is one Google just rejected: return a fresh one.
    fn access_token(&self, refused: Option<String>) -> Result<String, StoreError>;
}

struct SystemTokens(Arc<dyn GoogleTokens>);

impl keycove_drive::AccessTokens for SystemTokens {
    fn token(&mut self, refused: Option<&str>) -> keycove_sync::Result<String> {
        self.0.access_token(refused.map(Into::into)).map_err(|error| error.into_sync(Provider::Google))
    }
}

/// Google Drive's hidden app folder. Without `email`, Google is asked over the network.
#[uniffi::export]
pub fn google_drive_store(tokens: Arc<dyn GoogleTokens>, email: Option<String>) -> Result<Arc<dyn RemoteStore>, SyncError> {
    let mut drive = GoogleDrive::with_access_tokens(Box::new(SystemTokens(tokens.clone())), email.clone().unwrap_or_default());
    if email.is_none() {
        let email = drive.email()?;
        drive = GoogleDrive::with_access_tokens(Box::new(SystemTokens(tokens)), email);
    }
    Ok(RustStore::wrap(drive))
}

/// CloudKit Web Services from a session a store made here gave; `None` for any other.
#[uniffi::export]
pub fn icloud_store(session: Vec<u8>) -> Option<Arc<dyn RemoteStore>> {
    CloudKit::from_session(&session).map(RustStore::wrap)
}

/// Session for a bare CloudKit web auth token (older app storage); `None` when empty.
#[uniffi::export]
pub fn icloud_session_from_token(token: String) -> Option<Vec<u8>> {
    CloudKit::from_token(&token).map(|store| store.session().to_vec())
}

/// iCloud sign-in without Apple's frameworks: [`CloudKitSignIn::page`] opens in a browser and
/// Apple sends it back to `cloudkit-icloud.dev.xacnio.keycove://`, which the app passes to
/// [`cloudkit_deliver`].
#[derive(uniffi::Object)]
pub struct CloudKitSignIn {
    sign_in: SignIn,
    cancel: AtomicBool,
}

#[uniffi::export]
impl CloudKitSignIn {
    /// Requests the sign-in page. Blocking.
    #[uniffi::constructor]
    pub fn new() -> Result<Arc<Self>, SyncError> {
        Ok(Arc::new(CloudKitSignIn { sign_in: SignIn::start()?, cancel: AtomicBool::new(false) }))
    }

    pub fn page(&self) -> String {
        self.sign_in.page().into()
    }

    /// Blocks until a working session arrives, [`CloudKitSignIn::cancel`], or five minutes pass.
    /// Not `wait`: it would clash with Kotlin's `Object.wait()`.
    pub fn finish(&self) -> Result<Arc<dyn RemoteStore>, SyncError> {
        Ok(RustStore::wrap(self.sign_in.finish(&self.cancel)?))
    }

    /// Ends a pending [`CloudKitSignIn::finish`] with [`SyncError::Cancelled`].
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// [`keycove_sync::account_pin`] of an iCloud session; `None` when it doesn't know its account.
#[uniffi::export]
pub fn icloud_account_pin(session: Vec<u8>) -> Option<String> {
    CloudKit::from_session(&session).and_then(|store| keycove_sync::account_pin(&store))
}

/// Hands Apple's sign-in link to the waiting [`CloudKitSignIn`]. False when it isn't one or none waits.
#[uniffi::export]
pub fn cloudkit_deliver(link: String) -> bool {
    keycove_drive::cloudkit::deliver(&link)
}

#[derive(Debug, uniffi::Error)]
pub enum SyncError {
    /// This build lacks the CloudKit API token.
    NotConfigured { provider: SyncProvider },
    /// The session ended; sign in again.
    SignedOut { provider: SyncProvider },
    Offline { provider: SyncProvider, reason: String },
    Api { provider: SyncProvider, status: u16, detail: String },
    Locked,
    WrongCredentials,
    /// The requested vault is no longer in the account.
    Gone { provider: SyncProvider },
    /// A copy in the account doesn't match its name.
    Inconsistent { provider: SyncProvider },
    /// A sign-in for another account came in right after this one's; sign in again.
    OtherAccount { provider: SyncProvider },
    NotConnected,
    Cancelled,
    /// No browser redirect within five minutes.
    TimedOut,
    /// Already localized.
    Failed { detail: String },
}

impl std::fmt::Display for SyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self, f)
    }
}

impl std::error::Error for SyncError {}

impl From<Error> for SyncError {
    #[track_caller]
    fn from(error: Error) -> Self {
        if let Some(code) = error.problem_code() {
            keycove_log::problem("sync", "call", &code);
        }
        match error {
            Error::NotConfigured(provider) => SyncError::NotConfigured { provider: provider.into() },
            Error::SignedOut(provider) => SyncError::SignedOut { provider: provider.into() },
            Error::Offline(provider, reason) => SyncError::Offline { provider: provider.into(), reason },
            Error::Api(provider, status, message) => SyncError::Api { provider: provider.into(), status, detail: message },
            Error::Locked => SyncError::Locked,
            Error::Vault(keycove_core::Error::WrongCredentials) => SyncError::WrongCredentials,
            Error::Vault(other) => SyncError::Failed { detail: other.to_string() },
            Error::Gone(provider) => SyncError::Gone { provider: provider.into() },
            Error::Inconsistent(provider) => SyncError::Inconsistent { provider: provider.into() },
            Error::OtherAccount(provider) => SyncError::OtherAccount { provider: provider.into() },
        }
    }
}

impl From<AuthError> for SyncError {
    #[track_caller]
    fn from(error: AuthError) -> Self {
        if let Some(code) = error.problem_code() {
            keycove_log::problem("sync", "sign-in", code);
        }
        match error {
            AuthError::NotConfigured(provider) => SyncError::NotConfigured { provider: provider.into() },
            AuthError::Cancelled => SyncError::Cancelled,
            AuthError::TimedOut => SyncError::TimedOut,
            other => SyncError::Failed { detail: other.to_string() },
        }
    }
}

/// Mirrors `keycove_sync::Look`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncLook {
    /// "indigo", "rose"…
    pub accent: String,
    /// "violet", "photo:nebula", "custom:<file name>".
    pub wallpaper: String,
    /// Unix ms; 0 if never changed since install.
    pub changed_at: i64,
    /// Lowercase hex SHA-256 of the custom picture. Not needed from the app.
    pub picture_sha256: Option<String>,
    /// Percent. `None` in older files: keep this device's value.
    pub picture_blur: Option<u8>,
    pub picture_dim: Option<u8>,
    /// Kind ids hidden from lists and the add menu. `None` in older files: keep this device's.
    pub hidden_kinds: Option<Vec<String>>,
    /// Never-save sites (registrable domains). `None` in older files: keep this device's.
    #[uniffi(default = None)]
    pub never_save: Option<Vec<String>>,
}

impl From<SyncLook> for Look {
    fn from(look: SyncLook) -> Self {
        Look {
            accent: look.accent,
            wallpaper: look.wallpaper,
            changed_at: look.changed_at,
            picture_sha256: look.picture_sha256,
            picture_blur: look.picture_blur,
            picture_dim: look.picture_dim,
            hidden_kinds: look.hidden_kinds,
            never_save: look.never_save,
        }
    }
}

impl From<Look> for SyncLook {
    fn from(look: Look) -> Self {
        SyncLook {
            accent: look.accent,
            wallpaper: look.wallpaper,
            changed_at: look.changed_at,
            picture_sha256: look.picture_sha256,
            picture_blur: look.picture_blur,
            picture_dim: look.picture_dim,
            hidden_kinds: look.hidden_kinds,
            never_save: look.never_save,
        }
    }
}

/// App look settings and pictures. Called from the engine's thread.
#[uniffi::export(with_foreign)]
pub trait LookHost: Send + Sync {
    /// `None` when look sync is off.
    fn current(&self) -> Option<SyncLook>;
    fn picture(&self, name: String) -> Option<Vec<u8>>;
    /// Stores a picture from another device; false on failure.
    fn save_picture(&self, name: String, bytes: Vec<u8>) -> bool;
    /// Takes the vault's look. If `picture_ready` is false the custom picture is missing: keep
    /// this device's background.
    fn adopt(&self, look: SyncLook, picture_ready: bool);
    /// Marks the local look as changed at `changed_at` (Unix ms).
    fn mark_changed(&self, changed_at: i64);
}

/// The app's look plus the profile name and colour for the vault label.
struct HostLook(Arc<dyn LookHost>, Option<(String, Option<u32>)>);

impl LocalLook for HostLook {
    fn current(&mut self) -> Option<Look> {
        self.0.current().map(Into::into)
    }

    fn picture(&mut self, name: &str) -> Option<Vec<u8>> {
        self.0.picture(name.into())
    }

    fn save_picture(&mut self, name: &str, bytes: &[u8]) -> bool {
        self.0.save_picture(name.into(), bytes.to_vec())
    }

    fn adopt(&mut self, look: &Look, picture_ready: bool) {
        self.0.adopt(look.clone().into(), picture_ready);
    }

    fn mark_changed(&mut self, at: i64) {
        self.0.mark_changed(at);
    }

    fn profile_label(&mut self) -> Option<(String, Option<u32>)> {
        self.1.clone()
    }
}

struct HeldVault;

fn open<T>(work: impl FnOnce(&mut UnlockedVault) -> keycove_sync::Result<T>) -> keycove_sync::Result<T> {
    let mut outcome = Err(Error::Locked);
    let _ = with_vault(|vault| {
        outcome = work(vault);
        Ok(())
    });
    outcome
}

impl LocalVault for HeldVault {
    fn vault_id(&mut self) -> keycove_sync::Result<VaultId> {
        open(<UnlockedVault as LocalVault>::vault_id)
    }

    fn device_id(&mut self) -> keycove_sync::Result<DeviceId> {
        open(<UnlockedVault as LocalVault>::device_id)
    }

    fn fingerprint(&mut self) -> keycove_sync::Result<[u8; 32]> {
        open(<UnlockedVault as LocalVault>::fingerprint)
    }

    fn export_snapshot(&mut self) -> keycove_sync::Result<Vec<u8>> {
        open(<UnlockedVault as LocalVault>::export_snapshot)
    }

    fn export_snapshot_v5(&mut self) -> keycove_sync::Result<(Vec<u8>, Vec<BlobRef>)> {
        open(<UnlockedVault as LocalVault>::export_snapshot_v5)
    }

    fn merge_snapshot(&mut self, snapshot: &[u8]) -> keycove_sync::Result<MergeReport> {
        open(|vault| LocalVault::merge_snapshot(vault, snapshot))
    }

    fn blob_refs(&mut self) -> keycove_sync::Result<Vec<BlobRef>> {
        open(<UnlockedVault as LocalVault>::blob_refs)
    }

    fn sealed_blob(&mut self, sha256: &str) -> keycove_sync::Result<Option<Vec<u8>>> {
        open(|vault| LocalVault::sealed_blob(vault, sha256))
    }

    fn store_blob(&mut self, sha256: &str, sealed: &[u8]) -> keycove_sync::Result<bool> {
        open(|vault| LocalVault::store_blob(vault, sha256, sealed))
    }

    fn seal_shared(&mut self, label: &str, plain: &[u8]) -> keycove_sync::Result<Vec<u8>> {
        open(|vault| LocalVault::seal_shared(vault, label, plain))
    }

    fn open_shared(&mut self, label: &str, sealed: &[u8]) -> keycove_sync::Result<Zeroizing<Vec<u8>>> {
        open(|vault| LocalVault::open_shared(vault, label, sealed))
    }
    fn import_never_save(&mut self, sites: &[String]) -> keycove_sync::Result<bool> {
        open(|vault| LocalVault::import_never_save(vault, sites))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OtherVault {
    pub vault_id: String,
    /// Devices that uploaded a copy.
    pub devices: u32,
    /// Newest copy's upload time (UTC RFC 3339).
    pub modified: String,
    /// Newest encrypted snapshot size in bytes.
    pub size: u64,
    /// Read without credentials.
    pub needs_secret_key: bool,
}

/// Test view of [`SyncEngine::round_report`].
#[cfg(test)]
#[derive(Debug, Clone)]
pub struct RoundOutcome {
    /// Newest first. When non-empty, the round stopped before merging.
    pub others: Vec<OtherVault>,
    /// Reload what the screens show.
    pub changed: bool,
    pub password_changed: bool,
    /// A copy that couldn't be merged; the round went on.
    pub merge_problem: Option<String>,
    pub devices: u32,
}

/// What to do after a round (`keycove_sync::RoundReport`).
#[derive(Debug, Clone, uniffi::Record)]
pub struct SyncRoundReport {
    /// Other vaults in the account (not this device's profiles): the round stopped before
    /// merging; ask which vault to keep.
    pub conflict: Vec<OtherVault>,
    /// Reload what is shown.
    pub reload: bool,
    /// Show `notice`.
    pub password_changed: bool,
    /// Vault settings merged from another device: refresh generator history, templates and the
    /// never-save list.
    #[uniffi(default = false)]
    pub prefs_changed: bool,
    /// Localized notice when `password_changed`.
    pub notice: Option<String>,
    /// Localized sync error; `None` clears it (also when the vault locked mid-round).
    pub error: Option<String>,
    /// Session ended or no store connected: offer to sign in again.
    pub needs_sign_in: bool,
    /// Delete the session the app keeps (a Google token). The engine keeps its store, so iCloud
    /// works again after a later sign-in without reconnecting.
    pub forget_session: bool,
    /// Unsure which account is the user's: forget the kept account pin too.
    #[uniffi(default = false)]
    pub forget_account: bool,
    /// Only this device's other profiles were found (now kept alongside): run again now.
    pub run_again_now: bool,
    /// Seconds until the next automatic round; `None` until the user acts.
    pub next_in: Option<u64>,
    /// Other devices with a copy, when the round got that far.
    pub devices: Option<u32>,
    /// Last successful round (Unix ms).
    pub last_sync: Option<i64>,
}

fn other_vault(other: keycove_sync::OtherVault) -> OtherVault {
    OtherVault {
        vault_id: other.vault.to_string(),
        devices: other.devices as u32,
        modified: other.modified,
        size: other.size,
        needs_secret_key: other.needs_secret_key,
    }
}

/// Localized text for a [`SyncError`]. Empty for a cancelled sign-in.
#[uniffi::export]
pub fn sync_error_text(error: SyncError) -> String {
    use keycove_i18n::t;
    match error {
        SyncError::NotConfigured { provider } => Error::NotConfigured(provider.into()).to_string(),
        SyncError::SignedOut { provider } => Error::SignedOut(provider.into()).to_string(),
        SyncError::Offline { provider, reason } => Error::Offline(provider.into(), reason).to_string(),
        SyncError::Api { provider, status, detail } => Error::Api(provider.into(), status, detail).to_string(),
        SyncError::Locked => Error::Locked.to_string(),
        SyncError::WrongCredentials => keycove_core::Error::WrongCredentials.to_string(),
        SyncError::Gone { provider } => Error::Gone(provider.into()).to_string(),
        SyncError::Inconsistent { provider } => Error::Inconsistent(provider.into()).to_string(),
        SyncError::OtherAccount { provider } => Error::OtherAccount(provider.into()).to_string(),
        SyncError::NotConnected => t("Sync isn’t connected. Connect it again in Settings.").to_owned(),
        SyncError::Cancelled => String::new(),
        SyncError::TimedOut => AuthError::TimedOut.to_string(),
        SyncError::Failed { detail } => detail,
    }
}

/// A vault found in an account, to set up a device from.
#[derive(Debug, Clone, uniffi::Record)]
pub struct FoundVault {
    pub vault_id: String,
    pub devices: u32,
    /// Newest copy's upload time (UTC RFC 3339).
    pub modified: String,
    /// Newest copy, for `join_from_backup`.
    pub snapshot: Vec<u8>,
    /// Profile name, already masked ("K•••••l"); `None` without a label: show "Unnamed vault".
    #[uniffi(default = None)]
    pub label: Option<String>,
    /// Profile colour, 0xRRGGBB.
    #[uniffi(default = None)]
    pub color: Option<u32>,
    /// Needs the Secret Key too; read from the newest copy without credentials.
    #[uniffi(default = true)]
    pub needs_secret_key: bool,
}

/// Every vault in the account, most recently synced first. Setup tries each with the credentials.
#[uniffi::export]
pub fn find_vaults(store: Arc<dyn RemoteStore>) -> Result<Vec<FoundVault>, SyncError> {
    let found = engine::find_vaults(Remote::new(store).as_mut())?;
    Ok(found
        .into_iter()
        .map(|found| FoundVault {
            vault_id: found.vault.to_string(),
            devices: found.devices as u32,
            modified: found.modified,
            snapshot: found.snapshot,
            label: found.label,
            color: found.color,
            needs_secret_key: found.needs_secret_key,
        })
        .collect())
}

/// Pre-engine sync prefs, each as stored (`None` when missing).
#[derive(Debug, Clone, uniffi::Record)]
pub struct LegacySyncPrefs {
    pub provider: Option<String>,
    /// `drive_seen` (JSON).
    pub seen: Option<String>,
    /// `drive_uploaded` (base64).
    pub uploaded: Option<String>,
    pub last_sync: Option<i64>,
    pub look_seen: Option<String>,
    /// `look_remote` (JSON).
    pub look_remote: Option<String>,
    pub look_remote_changed_at: Option<i64>,
    pub look_remote_sha: Option<String>,
}

/// Engine state migrated from pre-engine prefs. Call once.
#[uniffi::export]
pub fn migrate_sync_state(legacy: LegacySyncPrefs) -> Vec<u8> {
    SyncState::from_legacy(Legacy {
        provider: legacy.provider,
        seen: legacy.seen,
        uploaded: legacy.uploaded,
        last_sync: legacy.last_sync,
        look_seen: legacy.look_seen,
        look_remote: legacy.look_remote,
        look_remote_changed_at: legacy.look_remote_changed_at,
        look_remote_sha: legacy.look_remote_sha,
    })
    .to_bytes()
}

struct Inner {
    store: Option<Box<dyn Store>>,
    state: SyncState,
}

/// Sync for the vault held here, one store at a time. Persist [`SyncEngine::state`] and
/// [`SyncEngine::take_session`] after each call that changes them.
#[derive(uniffi::Object)]
pub struct SyncEngine {
    inner: Mutex<Inner>,
    look: Arc<dyn LookHost>,
    last: Mutex<Option<timing::Outcome>>,
    /// Provider of the last store (or [`SyncEngine::signed_out_of`]), for the sign-in text.
    provider: Mutex<Option<Provider>>,
    profile_label: Mutex<Option<(String, Option<u32>)>>,
    /// Outside `inner` (a round holds that lock) so the app can poll it.
    progress: Arc<SyncProgress>,
}

/// Attachment transfer progress of a running round, localized.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SyncProgressView {
    /// Uploading, else downloading.
    pub uploading: bool,
    pub files_done: u32,
    pub files_total: u32,
    pub bytes_done: u64,
    pub bytes_total: u64,
    /// 0 to 1.
    pub fraction: f32,
    /// Status line: "Uploading attachments… 42%".
    pub text: String,
    /// Settings detail: "Uploading attachment 2 of 5 · 3,1 MB of 8,4 MB".
    pub detail: String,
}

/// Round timing in seconds (`keycove_sync::timing`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct SyncTiming {
    /// Debounce before a change is sent.
    pub settle_seconds: u64,
    /// Between rounds while the vault is open.
    pub every_seconds: u64,
    pub retry_seconds: u64,
}

#[uniffi::export]
pub fn sync_timing() -> SyncTiming {
    SyncTiming {
        settle_seconds: timing::SETTLE.as_secs(),
        every_seconds: timing::EVERY.as_secs(),
        retry_seconds: timing::RETRY.as_secs(),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl SyncEngine {
    /// Opens `other`, stages it in this vault's place and drops this vault's files from the account.
    fn take_over_vault(&self, other: String, password: Vec<u8>, secret_key: Option<AccountSecretKey>) -> Result<(), SyncError> {
        let password = crate::secret(password);
        let other = names::parse_vault_id(&other).ok_or(SyncError::Gone { provider: self.provider()? })?;
        let own = HeldVault.vault_id()?;
        self.with_store(|store, state| {
            engine::take_over(store, own, other, |snapshot| stage(snapshot, &password, secret_key.as_ref()), crate::cancel_vault_replacement)?;
            *state = SyncState::default();
            Ok(())
        })
    }

    fn with_store<T>(&self, work: impl FnOnce(&mut dyn Store, &mut SyncState) -> keycove_sync::Result<T>) -> Result<T, SyncError> {
        let mut inner = lock(&self.inner);
        let Inner { store, state } = &mut *inner;
        let store = store.as_mut().ok_or(SyncError::NotConnected)?;
        Ok(work(store.as_mut(), state)?)
    }
}

#[uniffi::export]
impl SyncEngine {
    /// `state` from [`SyncEngine::state`] (or [`migrate_sync_state`]); `None` if never synced.
    #[uniffi::constructor]
    pub fn new(state: Option<Vec<u8>>, look: Arc<dyn LookHost>) -> Arc<Self> {
        let state = state.map_or_else(SyncState::default, |bytes| SyncState::from_bytes(&bytes));
        Arc::new(SyncEngine {
            inner: Mutex::new(Inner { store: None, state }),
            look,
            last: Mutex::new(None),
            provider: Mutex::new(None),
            profile_label: Mutex::new(None),
            progress: Arc::new(SyncProgress::new()),
        })
    }

    /// Attachment progress, `None` when idle. Never waits on the round: poll from any thread.
    pub fn progress(&self) -> Option<SyncProgressView> {
        self.progress.view().map(|view| SyncProgressView {
            uploading: view.uploading(),
            files_done: view.files_done,
            files_total: view.files_total,
            bytes_done: view.bytes_done,
            bytes_total: view.bytes_total,
            fraction: view.fraction(),
            text: view.text(),
            detail: view.detail(),
        })
    }

    /// Name and colour (0xRRGGBB) for the vault label; joining devices see the name masked.
    /// Call before rounds and after a rename. `None` name writes no label.
    pub fn set_profile_label(&self, name: Option<String>, color: Option<u32>) {
        *lock(&self.profile_label) = name.map(|name| (name, color));
    }

    /// New connection: joins the vault's look and rescans everything.
    pub fn connect(&self, store: Arc<dyn RemoteStore>) {
        *lock(&self.provider) = Some(store.provider().into());
        *lock(&self.inner) = Inner { store: Some(Remote::new(store)), state: SyncState::default() };
    }

    /// Reconnects after an app restart, continuing from the kept state.
    pub fn resume(&self, store: Arc<dyn RemoteStore>) {
        *lock(&self.provider) = Some(store.provider().into());
        lock(&self.inner).store = Some(Remote::new(store));
    }

    /// No session to resume: the next [`SyncEngine::round_report`] asks to sign in again.
    pub fn signed_out_of(&self, provider: SyncProvider) {
        *lock(&self.provider) = Some(provider.into());
        lock(&self.inner).store = None;
    }

    /// Stops syncing and resets state. Revokes access where possible (blocking).
    pub fn disconnect(&self) {
        let store = {
            let mut inner = lock(&self.inner);
            inner.state = SyncState::default();
            inner.store.take()
        };
        if let Some(store) = store {
            store.disconnect();
        }
    }

    /// Seconds to the next round: 180 after success, 60 after failure, `None` when the user must
    /// act first. 180 before any round.
    pub fn next_round_in(&self) -> Option<u64> {
        let outcome = lock(&self.last).unwrap_or(timing::Outcome::Done);
        timing::next_round_in(outcome).map(|wait| wait.as_secs())
    }

    pub fn is_connected(&self) -> bool {
        lock(&self.inner).store.is_some()
    }

    /// One round trip. `siblings` are vault ids of this device's other profiles, kept alongside.
    /// Never fails: problems go in `error`.
    pub fn round_report(&self, siblings: Vec<String>) -> SyncRoundReport {
        let siblings: Vec<VaultId> = siblings.iter().filter_map(|id| names::parse_vault_id(id)).collect();
        let mut look = self.host_look();
        let result = {
            let mut inner = lock(&self.inner);
            let Inner { store, state } = &mut *inner;
            for sibling in &siblings {
                state.keep_alongside(*sibling);
            }
            store.as_mut().map(|store| engine::round(store.as_mut(), &mut HeldVault, &mut look, state, &self.progress))
        };
        let Some(result) = result else {
            *lock(&self.last) = Some(timing::Outcome::SignedOut);
            // No store: same text as an expired session.
            let error = match *lock(&self.provider) {
                Some(provider) => keycove_sync::RoundReport::of_error(&Error::SignedOut(provider)).error,
                None => Some(keycove_i18n::t("Sign in again to keep syncing.").to_owned()),
            };
            return SyncRoundReport {
                conflict: Vec::new(),
                reload: false,
                password_changed: false,
                prefs_changed: false,
                notice: None,
                error,
                needs_sign_in: true,
                forget_session: false,
                forget_account: false,
                run_again_now: false,
                next_in: None,
                devices: None,
                last_sync: self.last_sync(),
            };
        };
        *lock(&self.last) = Some(timing::Outcome::of(&result));
        let report = keycove_sync::RoundReport::of(result, &siblings);
        {
            let mut inner = lock(&self.inner);
            for kept in &report.keep_alongside {
                inner.state.keep_alongside(*kept);
            }
        }
        if report.run_again_now {
            *lock(&self.last) = Some(timing::Outcome::Done);
        }
        SyncRoundReport {
            conflict: report.conflict.into_iter().map(other_vault).collect(),
            reload: report.reload,
            password_changed: report.password_changed,
            prefs_changed: report.prefs_changed,
            notice: report.password_changed.then(|| keycove_sync::RoundReport::password_changed_text().to_owned()),
            error: report.error,
            needs_sign_in: report.needs_sign_in,
            forget_session: report.forget_session,
            forget_account: report.forget_account,
            run_again_now: report.run_again_now,
            next_in: report.next_in.map(|wait| wait.as_secs()),
            devices: report.devices.map(|devices| devices as u32),
            last_sync: self.last_sync(),
        }
    }

    /// Snapshot to upload before locking, if something changed since a round this run. Call while
    /// unlocked, lock, then [`PendingUpload::send`] in the background.
    pub fn prepare_flush(self: Arc<Self>) -> Result<Option<Arc<PendingUpload>>, SyncError> {
        let prepared = {
            let inner = lock(&self.inner);
            if inner.store.is_none() {
                return Ok(None);
            }
            engine::prepare_flush(&mut HeldVault, &inner.state)?
        };
        Ok(prepared.map(|prepared| Arc::new(PendingUpload { engine: self, prepared: Mutex::new(Some(prepared)) })))
    }

    /// Keeps `others` (vault ids) in the account next to this one; rounds no longer stop for them.
    pub fn keep_alongside(&self, others: Vec<String>) {
        let mut inner = lock(&self.inner);
        for other in others.iter().filter_map(|id| names::parse_vault_id(id)) {
            inner.state.keep_alongside(other);
        }
    }

    /// Keeps this vault: the files of `others` leave the account.
    pub fn keep_this_vault(&self, others: Vec<String>) -> Result<(), SyncError> {
        let others: Vec<VaultId> = others.iter().filter_map(|id| names::parse_vault_id(id)).collect();
        self.with_store(|store, _| others.into_iter().try_for_each(|other| engine::remove_vault(store, other)))
    }

    /// Deletes every copy of this vault, its look and picture from the account. Disconnect after:
    /// the next round would upload this device's copy again.
    pub fn remove_cloud_copy(&self) -> Result<(), SyncError> {
        let own = HeldVault.vault_id()?;
        self.with_store(|store, state| {
            engine::remove_vault(store, own)?;
            *state = SyncState::default();
            Ok(())
        })
    }

    /// Replaces this vault with `other` from the account, then removes this vault's files. Then
    /// call `finish_vault_replacement` and keep the new Secret Key.
    pub fn use_other_vault(&self, other: String, password: Vec<u8>, secret_key: String) -> Result<(), SyncError> {
        let secret_key = AccountSecretKey::parse(&secret_key).map_err(|_| SyncError::WrongCredentials)?;
        self.take_over_vault(other, password, Some(secret_key))
    }

    /// [`SyncEngine::use_other_vault`] for a password-only vault.
    pub fn use_other_vault_password_only(&self, other: String, password: Vec<u8>) -> Result<(), SyncError> {
        self.take_over_vault(other, password, None)
    }

    /// Persist after any call.
    pub fn state(&self) -> Vec<u8> {
        lock(&self.inner).state.to_bytes()
    }

    /// Last successful round (Unix ms).
    pub fn last_sync(&self) -> Option<i64> {
        lock(&self.inner).state.last_sync()
    }

    /// The session once after it changed; keep it sealed in place of the old one.
    pub fn take_session(&self) -> Option<Vec<u8>> {
        let mut inner = lock(&self.inner);
        let store = inner.store.as_mut()?;
        store.take_session_changed().then(|| store.session().to_vec()).filter(|session| !session.is_empty())
    }
}

#[cfg(test)]
impl SyncEngine {
    /// One round trip; the vault must be unlocked.
    pub fn round(&self) -> Result<RoundOutcome, SyncError> {
        let mut look = self.host_look();
        let result = self.with_store(|store, state| {
            let result = engine::round(store, &mut HeldVault, &mut look, state, &self.progress);
            *lock(&self.last) = Some(timing::Outcome::of(&result));
            result
        });
        if matches!(result, Err(SyncError::NotConnected)) {
            *lock(&self.last) = Some(timing::Outcome::SignedOut);
        }
        let round = result?;
        Ok(RoundOutcome {
            others: round.others.into_iter().map(other_vault).collect(),
            changed: round.changed,
            password_changed: round.password_changed,
            merge_problem: round.problem.map(|error| error.to_string()),
            devices: round.devices as u32,
        })
    }

}

impl SyncEngine {
    fn host_look(&self) -> HostLook {
        HostLook(self.look.clone(), lock(&self.profile_label).clone())
    }

    fn provider(&self) -> Result<SyncProvider, SyncError> {
        lock(&self.inner).store.as_ref().map(|store| store.provider().into()).ok_or(SyncError::NotConnected)
    }
}

/// Stages the other vault, as `stage_vault_replacement` does; no Secret Key if password-only.
fn stage(snapshot: &[u8], password: &SecretBytes, secret_key: Option<&AccountSecretKey>) -> keycove_sync::Result<()> {
    let path = crate::with_state(|state| Ok(crate::vault_path(state))).map_err(|_| Error::Locked)?;
    let key = Vault::stage_replacement_opt(&path, snapshot, password, secret_key)?;
    crate::with_state(|state| {
        state.staged = Some(key);
        Ok(())
    })
    .map_err(|_| Error::Locked)
}

/// Snapshot waiting to upload after the vault locked.
#[derive(uniffi::Object)]
pub struct PendingUpload {
    engine: Arc<SyncEngine>,
    prepared: Mutex<Option<Prepared>>,
}

#[uniffi::export]
impl PendingUpload {
    /// Uploads once; works while locked.
    pub fn send(&self) -> Result<(), SyncError> {
        let Some(prepared) = lock(&self.prepared).take() else {
            return Ok(());
        };
        let progress = self.engine.progress.clone();
        self.engine.with_store(|store, state| prepared.send(store, state, &progress))
    }
}

#[cfg(test)]
mod forwarding {
    use super::*;

    /// Records calls; reports transfers in two steps.
    struct Noting(Arc<Mutex<Vec<&'static str>>>);

    impl Store for Noting {
        fn provider(&self) -> Provider {
            Provider::Google
        }

        fn account(&self) -> String {
            String::new()
        }

        fn list(&mut self, _prefix: &str) -> keycove_sync::Result<Vec<keycove_sync::RemoteFile>> {
            Ok(Vec::new())
        }

        fn download(&mut self, _id: &str) -> keycove_sync::Result<Vec<u8>> {
            lock(&self.0).push("download");
            Ok(vec![0; 4])
        }

        fn upload(&mut self, name: &str, _existing: Option<&str>, bytes: &[u8]) -> keycove_sync::Result<keycove_sync::RemoteFile> {
            lock(&self.0).push("upload");
            Ok(keycove_sync::RemoteFile { id: name.into(), name: name.into(), modified: String::new(), size: bytes.len() as u64 })
        }

        fn download_with(&mut self, id: &str, progress: &mut dyn FnMut(u64)) -> keycove_sync::Result<Vec<u8>> {
            progress(2);
            let bytes = self.download(id)?;
            progress(4);
            Ok(bytes)
        }

        fn upload_with(
            &mut self,
            name: &str,
            existing: Option<&str>,
            bytes: &[u8],
            progress: &mut dyn FnMut(u64),
        ) -> keycove_sync::Result<keycove_sync::RemoteFile> {
            progress(1);
            let file = self.upload(name, existing, bytes)?;
            progress(bytes.len() as u64);
            Ok(file)
        }

        fn delete(&mut self, _id: &str) -> keycove_sync::Result<()> {
            Ok(())
        }

        fn take_session_changed(&mut self) -> bool {
            false
        }

        fn session(&self) -> Zeroizing<Vec<u8>> {
            Zeroizing::new(Vec::new())
        }

        fn disconnect(self: Box<Self>) {}
    }

    /// A pass-through foreign store.
    struct Foreign(Arc<dyn RemoteStore>);

    impl RemoteStore for Foreign {
        fn provider(&self) -> SyncProvider {
            self.0.provider()
        }
        fn account(&self) -> String {
            self.0.account()
        }
        fn list(&self, prefix: String) -> Result<Vec<RemoteFile>, StoreError> {
            self.0.list(prefix)
        }
        fn download(&self, id: String) -> Result<Vec<u8>, StoreError> {
            self.0.download(id)
        }
        fn upload(&self, name: String, existing: Option<String>, bytes: Vec<u8>) -> Result<RemoteFile, StoreError> {
            self.0.upload(name, existing, bytes)
        }
        fn delete(&self, id: String) -> Result<(), StoreError> {
            self.0.delete(id)
        }
        fn session(&self) -> Option<Vec<u8>> {
            None
        }
        fn take_session_changed(&self) -> bool {
            false
        }
        fn disconnect(&self) {}
    }

    #[test]
    fn transfers_reach_a_store_made_here_with_their_progress() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let made = RustStore::wrap(Noting(calls.clone()));
        let mut seen = Vec::new();
        let mut remote = Remote::new(made.clone());
        remote.download_with("a", &mut |bytes| seen.push(bytes)).unwrap();
        remote.upload_with("b", None, &[0; 6], &mut |bytes| seen.push(bytes)).unwrap();
        assert_eq!(seen, [2, 4, 1, 6]);

        // Foreign store: one report per transfer.
        seen.clear();
        let mut foreign = Remote::new(Arc::new(Foreign(made.clone())));
        foreign.download_with("a", &mut |bytes| seen.push(bytes)).unwrap();
        foreign.upload_with("b", None, &[0; 6], &mut |bytes| seen.push(bytes)).unwrap();
        assert_eq!(seen, [4, 6]);
        assert_eq!(*lock(&calls), ["download", "upload", "download", "upload"]);

        // Dropped stores leave MADE_HERE.
        let gone = RustStore::behind(&made).map(|store| Arc::downgrade(&store)).unwrap();
        drop((remote, foreign, made));
        let _other = RustStore::wrap(Noting(calls));
        assert!(!lock(&MADE_HERE).iter().any(|made| made.ptr_eq(&gone)));
    }
}
