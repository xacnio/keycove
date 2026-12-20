//! Cloud sync for the phone apps: the same engine as the desktop (`keycove_sync`), driving the
//! vault held here, through a provider store the app hands in.
//!
//! A store is a [`RemoteStore`]: one the app writes natively (iCloud through CloudKit on the
//! iPhone), or one made here ([`google_drive_store`] with access tokens from the system's Google
//! sign-in, [`icloud_store`] for CloudKit Web Services after a [`CloudKitSignIn`]).
//!
//! Every call blocks, the app's own store methods included when the engine calls them: run the
//! engine on one background thread (a serial queue, an executor), never on the main thread nor
//! from Swift concurrency's shared pool. Errors come back as kinds, for the app to put in its
//! own words; only [`SyncError::Failed`] carries text, already in the person's language.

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

/// Where a vault syncs.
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

/// The id kept with the session, the same on every platform: `google`, `icloud`.
#[uniffi::export]
pub fn sync_provider_id(provider: SyncProvider) -> String {
    Provider::from(provider).id().into()
}

#[uniffi::export]
pub fn sync_provider_from_id(id: String) -> Option<SyncProvider> {
    Provider::from_id(&id).map(Into::into)
}

/// Whether this build carries the CloudKit API token [`CloudKitSignIn`] and [`icloud_store`] need.
#[uniffi::export]
pub fn icloud_configured() -> bool {
    Provider::ICloud.configured()
}

/// A file as a store lists it. `modified` is UTC RFC 3339 with milliseconds
/// (`2026-12-18T03:21:56.599Z`): text order is time order, and it changes on every upload.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RemoteFile {
    /// The store's handle for the file; it stays the same across uploads.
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

/// Why a store call failed.
#[derive(Debug, uniffi::Error)]
pub enum StoreError {
    /// The session ended: the person has to sign in again.
    SignedOut,
    /// The provider couldn't be reached; the next round tries again.
    Offline { reason: String },
    /// The provider answered with an error. (`detail`, not `message`: Kotlin exceptions already have a `message`.)
    Api { status: u16, detail: String },
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::SignedOut => f.write_str("signed out"),
            StoreError::Offline { reason } => write!(f, "offline: {reason}"),
            StoreError::Api { status, detail } => write!(f, "{status}: {detail}"),
        }
    }
}

impl std::error::Error for StoreError {}

/// A store written in Swift or Kotlin that broke off.
impl From<uniffi::UnexpectedUniFFICallbackError> for StoreError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        StoreError::Offline { reason: error.reason }
    }
}

impl From<Error> for StoreError {
    fn from(error: Error) -> Self {
        match error {
            Error::SignedOut(_) => StoreError::SignedOut,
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
        }
    }
}

/// A signed-in account at a provider, a mailbox of sealed files (`docs/sync.md`). The app can
/// write its own (the iPhone's CloudKit) or use one made here. Every method blocks.
#[uniffi::export(with_foreign)]
pub trait RemoteStore: Send + Sync {
    fn provider(&self) -> SyncProvider;
    /// Who is signed in, to show: an email, or empty when the provider doesn't say.
    fn account(&self) -> String;
    /// Files whose names start with `prefix`.
    fn list(&self, prefix: String) -> Result<Vec<RemoteFile>, StoreError>;
    fn download(&self, id: String) -> Result<Vec<u8>, StoreError>;
    /// Writes `name`, replacing the file `existing` when given, and returns it as listed.
    fn upload(&self, name: String, existing: Option<String>, bytes: Vec<u8>) -> Result<RemoteFile, StoreError>;
    /// Removes a file; one already gone is no error.
    fn delete(&self, id: String) -> Result<(), StoreError>;
    /// What to keep (sealed) to make the store again, or `None` when the system keeps the
    /// sign-in itself.
    fn session(&self) -> Option<Vec<u8>>;
    /// True once after the session changed and should be kept again.
    fn take_session_changed(&self) -> bool;
    /// Withdraws Keycove's access where the provider allows it. Best effort.
    fn disconnect(&self);
}

/// A store made here, as the app sees it.
struct RustStore(Mutex<Option<Box<dyn Store>>>);

/// The stores made here, so one the app hands back ([`SyncEngine::connect`]) is reached directly
/// by the engine, its byte-by-byte progress too ([`Store::upload_with`]).
static MADE_HERE: Mutex<Vec<Weak<RustStore>>> = Mutex::new(Vec::new());

impl RustStore {
    fn wrap(store: impl Store + 'static) -> Arc<dyn RemoteStore> {
        let made = Arc::new(RustStore(Mutex::new(Some(Box::new(store)))));
        let mut known = lock(&MADE_HERE);
        known.retain(|store| store.strong_count() > 0);
        known.push(Arc::downgrade(&made));
        made
    }

    /// The store made here behind `store`, if it is one. (A `Weak` kept in [`MADE_HERE`] keeps
    /// its address from being reused, so the same address is the same store.)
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

    /// [`RustStore::with`] for the engine, the store's own errors kept.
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

/// Any [`RemoteStore`] as the engine uses it.
struct Remote {
    store: Arc<dyn RemoteStore>,
    provider: Provider,
    /// The same store when it was made here: transfers go to it directly, with their progress.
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

/// Hands out Google access tokens from the system's Google sign-in (Play services, Google
/// Sign-In), which keeps the grant.
#[uniffi::export(with_foreign)]
pub trait GoogleTokens: Send + Sync {
    /// An access token with the `drive.appdata` scope. `refused` is one Google just turned
    /// down: hand out a fresh one. [`StoreError::SignedOut`] when the person has to sign in again.
    fn access_token(&self, refused: Option<String>) -> Result<String, StoreError>;
}

struct SystemTokens(Arc<dyn GoogleTokens>);

impl keycove_drive::AccessTokens for SystemTokens {
    fn token(&mut self, refused: Option<&str>) -> keycove_sync::Result<String> {
        self.0.access_token(refused.map(Into::into)).map_err(|error| error.into_sync(Provider::Google))
    }
}

/// Google Drive's hidden app folder with tokens from `tokens`. `email` as kept from before; without
/// it Google is asked (over the network), and the store's `account()` gives it.
#[uniffi::export]
pub fn google_drive_store(tokens: Arc<dyn GoogleTokens>, email: Option<String>) -> Result<Arc<dyn RemoteStore>, SyncError> {
    let mut drive = GoogleDrive::with_access_tokens(Box::new(SystemTokens(tokens.clone())), email.clone().unwrap_or_default());
    if email.is_none() {
        let email = drive.email()?;
        drive = GoogleDrive::with_access_tokens(Box::new(SystemTokens(tokens)), email);
    }
    Ok(RustStore::wrap(drive))
}

/// iCloud through CloudKit Web Services, from the session a store made here gave
/// (`RemoteStore.session()`); `None` for one that isn't.
#[uniffi::export]
pub fn icloud_store(session: Vec<u8>) -> Option<Arc<dyn RemoteStore>> {
    CloudKit::from_session(&session).map(RustStore::wrap)
}

/// The session for a bare CloudKit web auth token, as the apps kept it before; `None` for an
/// empty one.
#[uniffi::export]
pub fn icloud_session_from_token(token: String) -> Option<Vec<u8>> {
    CloudKit::from_token(&token).map(|store| store.session().to_vec())
}

/// Signing in to iCloud without Apple's frameworks: [`CloudKitSignIn::page`] opens in a browser
/// tab, and Apple sends the session back to `http://127.0.0.1:53682/cloudkit`, where this
/// object's one-shot server takes it.
#[derive(uniffi::Object)]
pub struct CloudKitSignIn {
    sign_in: SignIn,
    cancel: AtomicBool,
}

#[uniffi::export]
impl CloudKitSignIn {
    /// Starts the local server and asks Apple for its sign-in page. Blocks for the request.
    #[uniffi::constructor]
    pub fn new() -> Result<Arc<Self>, SyncError> {
        Ok(Arc::new(CloudKitSignIn { sign_in: SignIn::start()?, cancel: AtomicBool::new(false) }))
    }

    /// Apple's sign-in page, to open in a browser.
    pub fn page(&self) -> String {
        self.sign_in.page().into()
    }

    /// Blocks until the browser comes back with a session that works (then a store with it),
    /// [`CloudKitSignIn::cancel`] is called, or five minutes pass. Not `wait`: Kotlin would clash with `Object.wait()`.
    pub fn finish(&self) -> Result<Arc<dyn RemoteStore>, SyncError> {
        Ok(RustStore::wrap(self.sign_in.finish(&self.cancel)?))
    }

    /// Ends a [`CloudKitSignIn::wait`] with [`SyncError::Cancelled`].
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// What went wrong, for the app to say in its own words.
#[derive(Debug, uniffi::Error)]
pub enum SyncError {
    /// This build lacks what the provider needs (the CloudKit API token).
    NotConfigured { provider: SyncProvider },
    /// The session ended: the person has to sign in again.
    SignedOut { provider: SyncProvider },
    /// The provider couldn't be reached; try later.
    Offline { provider: SyncProvider, reason: String },
    /// The provider answered with an error.
    Api { provider: SyncProvider, status: u16, detail: String },
    /// The vault is locked.
    Locked,
    /// The master password or Secret Key is wrong.
    WrongCredentials,
    /// The vault asked for is no longer in the account.
    Gone { provider: SyncProvider },
    /// A copy in the account isn't what its name says.
    Inconsistent { provider: SyncProvider },
    /// No store connected.
    NotConnected,
    /// The sign-in was cancelled.
    Cancelled,
    /// Nobody came back from the browser within five minutes.
    TimedOut,
    /// Anything else, already in words for the person.
    Failed { detail: String },
}

impl std::fmt::Display for SyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self, f)
    }
}

impl std::error::Error for SyncError {}

impl From<Error> for SyncError {
    fn from(error: Error) -> Self {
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
        }
    }
}

impl From<AuthError> for SyncError {
    fn from(error: AuthError) -> Self {
        match error {
            AuthError::NotConfigured(provider) => SyncError::NotConfigured { provider: provider.into() },
            AuthError::Cancelled => SyncError::Cancelled,
            AuthError::TimedOut => SyncError::TimedOut,
            other => SyncError::Failed { detail: other.to_string() },
        }
    }
}

/// The vault's look as the look file carries it (see `keycove_sync::Look`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncLook {
    /// An accent id: "indigo", "rose"…
    pub accent: String,
    /// As the settings keep it: "violet", "photo:nebula", "custom:<file name>".
    pub wallpaper: String,
    /// Unix ms of the change; 0 for a look never changed since the install.
    pub changed_at: i64,
    /// Lowercase hex SHA-256 of the custom picture. Not needed from the app.
    pub picture_sha256: Option<String>,
    /// Blur and dim of a picture, in percent; `None` in files from before they synced (keep
    /// this device's then).
    pub picture_blur: Option<u8>,
    pub picture_dim: Option<u8>,
    /// Item kinds hidden from the lists and the add menu (ids like "server", "ssh_key"); `None`
    /// in files from before they synced (keep this device's then).
    pub hidden_kinds: Option<Vec<String>>,
    /// Sites (registrable domains) where saving a login is never offered; `None` in files from
    /// before it synced (keep this device's then).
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

/// The app's look settings and background pictures, as a round reaches them (from the engine's
/// thread: hop to the main thread where the app needs to).
#[uniffi::export(with_foreign)]
pub trait LookHost: Send + Sync {
    /// The look here, or `None` when the person turned off syncing it.
    fn current(&self) -> Option<SyncLook>;
    /// The custom picture `name` as it is here.
    fn picture(&self, name: String) -> Option<Vec<u8>>;
    /// Keeps a picture from another device under `name`; false if it couldn't.
    fn save_picture(&self, name: String, bytes: Vec<u8>) -> bool;
    /// Takes over the vault's look, its `changed_at` too. When `picture_ready` is false the
    /// custom picture it names isn't here: keep this device's background, take the rest.
    fn adopt(&self, look: SyncLook, picture_ready: bool);
    /// The look here counts as changed at `changed_at` (Unix ms): one chosen before it synced.
    fn mark_changed(&self, changed_at: i64);
}

/// The app's look, and the active profile's name and colour for the vault's label
/// ([`SyncEngine::set_profile_label`]).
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

/// The vault held here, for the engine.
struct HeldVault;

/// Runs `work` on the unlocked vault.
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

/// Another vault in the account next to this one.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OtherVault {
    pub vault_id: String,
    /// How many devices uploaded a copy of it.
    pub devices: u32,
    /// When its newest copy was uploaded (UTC RFC 3339).
    pub modified: String,
    /// The size in bytes of its newest encrypted snapshot (the database, not the item count).
    pub size: u64,
    /// Whether it needs a Secret Key (false for a password-only vault); read without its credentials.
    pub needs_secret_key: bool,
}

/// What a round did (the tests' view of [`SyncEngine::round_report`]).
#[cfg(test)]
#[derive(Debug, Clone)]
pub struct RoundOutcome {
    /// Other vaults in the account, newest first. When there is one, the round stopped before
    /// merging anything: ask the person which vault the account keeps.
    pub others: Vec<OtherVault>,
    /// Items changed here: reload what the screens show.
    pub changed: bool,
    /// The master password changed on another device; the next unlock needs the new one.
    pub password_changed: bool,
    /// A copy from another device that couldn't be merged, in words; the round went on.
    pub merge_problem: Option<String>,
    /// How many other devices have a copy in the account.
    pub devices: u32,
}

/// What to do after a round, the same on every platform (`keycove_sync::RoundReport`).
#[derive(Debug, Clone, uniffi::Record)]
pub struct SyncRoundReport {
    /// Other vaults in the account (not this device's profiles): the round stopped before merging
    /// anything; ask the person which vault the account keeps. Empty otherwise.
    pub conflict: Vec<OtherVault>,
    /// Items changed here (merged, or the master password changed): reload what is shown.
    pub reload: bool,
    /// The master password changed on another device: show `notice`.
    pub password_changed: bool,
    /// The vault's settings changed (merged from another device): refresh what shows the
    /// generator's history and templates, or the never-save list.
    #[uniffi(default = false)]
    pub prefs_changed: bool,
    /// "Your master password changed on another device…" when `password_changed`, in the
    /// person's language.
    pub notice: Option<String>,
    /// The sync's problem to show, in the person's language; `None` clears it (also for a vault
    /// that locked during the round).
    pub error: Option<String>,
    /// The session ended (any provider), or no store is connected: offer to sign in again.
    pub needs_sign_in: bool,
    /// The stored session no longer works: delete the one the app keeps (a Google token; iCloud on
    /// iOS keeps none). The engine keeps its store, so an iCloud account signed in again later
    /// works without reconnecting.
    pub forget_session: bool,
    /// Start the next round right away (only this device's other profiles were found; they are
    /// now kept alongside).
    pub run_again_now: bool,
    /// Seconds until the next round goes by itself; `None` until the person acts. Same as
    /// [`SyncEngine::next_round_in`] afterwards.
    pub next_in: Option<u64>,
    /// How many other devices have a copy in the account, when the round got that far.
    pub devices: Option<u32>,
    /// When the last round went through (Unix ms), after this one.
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

/// What a [`SyncError`] says to the person, in their language (the same words the round
/// reports use). Empty for a sign-in the person cancelled: nothing to show.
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
        SyncError::NotConnected => t("Sync isn’t connected. Connect it again in Settings.").to_owned(),
        SyncError::Cancelled => String::new(),
        SyncError::TimedOut => AuthError::TimedOut.to_string(),
        SyncError::Failed { detail } => detail,
    }
}

/// A vault found in an account, to set a device up from.
#[derive(Debug, Clone, uniffi::Record)]
pub struct FoundVault {
    pub vault_id: String,
    /// How many devices sync it.
    pub devices: u32,
    /// When its newest copy was uploaded (UTC RFC 3339).
    pub modified: String,
    /// Its newest copy, for `join_from_backup`.
    pub snapshot: Vec<u8>,
    /// Its profile's name, already masked ("K•••••l"); `None` when the account has no label for
    /// it (last synced by an older build): show "Unnamed vault" then.
    #[uniffi(default = None)]
    pub label: Option<String>,
    /// Its profile's colour, 0xRRGGBB, from the same label.
    #[uniffi(default = None)]
    pub color: Option<u32>,
    /// Whether opening it takes the Secret Key as well as the master password; read from its
    /// newest copy without credentials. Try a password-only vault without the key.
    #[uniffi(default = true)]
    pub needs_secret_key: bool,
}

/// Every vault in the store's account with its newest copy, the most recently synced first.
/// Setting up tries each with the credentials given, so the one they open is taken.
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

/// The sync prefs the apps kept before the engine, each as stored (`None` when missing).
#[derive(Debug, Clone, uniffi::Record)]
pub struct LegacySyncPrefs {
    /// `sync_provider`.
    pub provider: Option<String>,
    /// `drive_seen` (JSON).
    pub seen: Option<String>,
    /// `drive_uploaded` (base64).
    pub uploaded: Option<String>,
    /// `drive_last_sync`.
    pub last_sync: Option<i64>,
    /// `look_seen`.
    pub look_seen: Option<String>,
    /// `look_remote` (JSON).
    pub look_remote: Option<String>,
    /// `look_remote_changed_at`.
    pub look_remote_changed_at: Option<i64>,
    /// `look_remote_sha`.
    pub look_remote_sha: Option<String>,
}

/// The engine state for a phone that synced before the engine, from its old prefs. Once.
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

/// Sync for the vault held here, through one store at a time. Keep [`SyncEngine::state`] (and
/// a new [`SyncEngine::take_session`]) after each call that changes them; hand the state back
/// when the app starts again.
#[derive(uniffi::Object)]
pub struct SyncEngine {
    inner: Mutex<Inner>,
    look: Arc<dyn LookHost>,
    /// How the last round ended, for [`SyncEngine::next_round_in`].
    last: Mutex<Option<timing::Outcome>>,
    /// The provider of the store last given (or named by [`SyncEngine::signed_out_of`]), for
    /// the needs-sign-in text while there is no store.
    provider: Mutex<Option<Provider>>,
    /// The active profile's name and colour, for the vault's label ([`SyncEngine::set_profile_label`]).
    profile_label: Mutex<Option<(String, Option<u32>)>>,
    /// The attachments a round moves, outside `inner` (a round holds that lock) so the app can
    /// poll it meanwhile ([`SyncEngine::progress`]).
    progress: Arc<SyncProgress>,
}

/// The attachments a running round moves (`keycove_sync::ProgressView`), in the person's language.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SyncProgressView {
    /// Going up (else coming down).
    pub uploading: bool,
    /// Attachments done so far, of `files_total`.
    pub files_done: u32,
    pub files_total: u32,
    /// Bytes moved so far, of `bytes_total`.
    pub bytes_done: u64,
    pub bytes_total: u64,
    /// 0 to 1, for a progress bar.
    pub fraction: f32,
    /// Short, for a status line: "Uploading attachments… 42%".
    pub text: String,
    /// Longer, for the sync settings: "Uploading attachment 2 of 5 · 3,1 MB of 8,4 MB".
    pub detail: String,
}

/// When rounds run, the same on every platform (`keycove_sync::timing`), in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct SyncTiming {
    /// How long a change waits before a round sends it (a burst of edits goes up once).
    pub settle_seconds: u64,
    /// Between two rounds while the vault is open.
    pub every_seconds: u64,
    /// After a round that failed.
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
    /// Opens the other vault (with or without a Secret Key) next to this one, stages it in this
    /// vault's place and drops this vault's files from the account.
    fn take_over_vault(&self, other: String, password: Vec<u8>, secret_key: Option<AccountSecretKey>) -> Result<(), SyncError> {
        let password = crate::secret(password);
        let other = names::parse_vault_id(&other).ok_or(SyncError::Gone { provider: self.provider()? })?;
        let own = HeldVault.vault_id()?;
        self.with_store(|store, state| {
            engine::take_over(store, own, other, |snapshot| stage(snapshot, &password, secret_key.as_ref()), crate::cancel_vault_replacement)?;
            // Another vault from here on.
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
    /// `state` as [`SyncEngine::state`] gave it before (or [`migrate_sync_state`]); `None` for
    /// a device that never synced.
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

    /// Where the attachments of the running round are, or `None` while none move. Cheap: poll it
    /// (a few times a second) from any thread while a round runs; it never waits for the round.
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

    /// The active profile's name and colour (0xRRGGBB), for the vault's label in the account: a
    /// device joining from it sees the name masked ("K•••••l") and the colour, to pick the
    /// vault. Call it before rounds, again after a rename or recolour (the next round sends the
    /// change); `name` `None` (the default until called) writes no label.
    pub fn set_profile_label(&self, name: Option<String>, color: Option<u32>) {
        *lock(&self.profile_label) = name.map(|name| (name, color));
    }

    /// Syncs through `store` from now on, as a new connection: the device joins the vault's
    /// look, and everything is looked at afresh.
    pub fn connect(&self, store: Arc<dyn RemoteStore>) {
        *lock(&self.provider) = Some(store.provider().into());
        *lock(&self.inner) = Inner { store: Some(Remote::new(store)), state: SyncState::default() };
    }

    /// Syncs through `store` again after the app started, going on from the kept state.
    pub fn resume(&self, store: Arc<dyn RemoteStore>) {
        *lock(&self.provider) = Some(store.provider().into());
        lock(&self.inner).store = Some(Remote::new(store));
    }

    /// The app syncs through `provider` but couldn't resume its session (no store to give): the
    /// next [`SyncEngine::round_report`] says to sign in to it again, in the core's words.
    pub fn signed_out_of(&self, provider: SyncProvider) {
        *lock(&self.provider) = Some(provider.into());
        lock(&self.inner).store = None;
    }

    /// Stops syncing and forgets how far it got. Withdraws the access where the provider allows
    /// it (blocks for that).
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

    /// Seconds until the next round after the last one (whether it returned or failed): 180 after
    /// one that went through, 60 after one that failed, `None` when the person must act first
    /// (signed out, another vault in the account, no store). Before any round: 180.
    pub fn next_round_in(&self) -> Option<u64> {
        let outcome = lock(&self.last).unwrap_or(timing::Outcome::Done);
        timing::next_round_in(outcome).map(|wait| wait.as_secs())
    }

    pub fn is_connected(&self) -> bool {
        lock(&self.inner).store.is_some()
    }

    /// One round trip and what to do after it (`keycove_sync::RoundReport`): `siblings` are the
    /// vault ids of this device's other profiles, kept alongside before the round and again when
    /// it finds them (then `run_again_now`). Never fails: a problem is in `error`.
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
            // No store: the session couldn't be resumed. The same words as a session that ran out.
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
            run_again_now: report.run_again_now,
            next_in: report.next_in.map(|wait| wait.as_secs()),
            devices: report.devices.map(|devices| devices as u32),
            last_sync: self.last_sync(),
        }
    }

    /// This device's snapshot to upload before the vault locks, when a round checked the account
    /// in this run and something changed since. Call it while the vault is still unlocked, lock,
    /// then [`PendingUpload::send`] it in the background.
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

    /// Keeps the vaults `others` (vault ids: another profile's, or from [`RoundOutcome::others`]
    /// when the person keeps both) in the account next to this one: rounds no longer stop for
    /// them. Kept in [`SyncEngine::state`].
    pub fn keep_alongside(&self, others: Vec<String>) {
        let mut inner = lock(&self.inner);
        for other in others.iter().filter_map(|id| names::parse_vault_id(id)) {
            inner.state.keep_alongside(other);
        }
    }

    /// Keeps this vault: the files of `others` (vault ids from [`RoundOutcome::others`]) leave
    /// the account, and the next round goes on.
    pub fn keep_this_vault(&self, others: Vec<String>) -> Result<(), SyncError> {
        let others: Vec<VaultId> = others.iter().filter_map(|id| names::parse_vault_id(id)).collect();
        self.with_store(|store, _| others.into_iter().try_for_each(|other| engine::remove_vault(store, other)))
    }

    /// Deletes this vault's files (every device's copy, the look and the picture) from the
    /// account, so other devices can't join or restore it from there. Then disconnect: the next
    /// round would put this device's copy back.
    pub fn remove_cloud_copy(&self) -> Result<(), SyncError> {
        let own = HeldVault.vault_id()?;
        self.with_store(|store, state| {
            engine::remove_vault(store, own)?;
            *state = SyncState::default();
            Ok(())
        })
    }

    /// Takes the vault `other` from the account in this one's place: opens its newest copy with
    /// its master password and Secret Key next to this vault, then removes this vault's files
    /// from the account. Then call `finish_vault_replacement` and keep the new Secret Key.
    pub fn use_other_vault(&self, other: String, password: Vec<u8>, secret_key: String) -> Result<(), SyncError> {
        let secret_key = AccountSecretKey::parse(&secret_key).map_err(|_| SyncError::WrongCredentials)?;
        self.take_over_vault(other, password, Some(secret_key))
    }

    /// Like [`SyncEngine::use_other_vault`], but for a password-only vault: opens it with its
    /// master password and no Secret Key.
    pub fn use_other_vault_password_only(&self, other: String, password: Vec<u8>) -> Result<(), SyncError> {
        self.take_over_vault(other, password, None)
    }

    /// What to keep for the next start, after any call.
    pub fn state(&self) -> Vec<u8> {
        lock(&self.inner).state.to_bytes()
    }

    /// When the last round went through (Unix ms).
    pub fn last_sync(&self) -> Option<i64> {
        lock(&self.inner).state.last_sync()
    }

    /// The store's session, once after it changed (a fresh token): keep it sealed in place of the
    /// old one.
    pub fn take_session(&self) -> Option<Vec<u8>> {
        let mut inner = lock(&self.inner);
        let store = inner.store.as_mut()?;
        store.take_session_changed().then(|| store.session().to_vec()).filter(|session| !session.is_empty())
    }
}

#[cfg(test)]
impl SyncEngine {
    /// One round trip; the vault must be unlocked. Then set the timer by [`SyncEngine::next_round_in`].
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

/// Builds the other vault next to this one, as `stage_vault_replacement` does. A password-only
/// vault is staged with no Secret Key (`secret_key` is `None`).
fn stage(snapshot: &[u8], password: &SecretBytes, secret_key: Option<&AccountSecretKey>) -> keycove_sync::Result<()> {
    let path = crate::with_state(|state| Ok(crate::vault_path(state))).map_err(|_| Error::Locked)?;
    let key = Vault::stage_replacement_opt(&path, snapshot, password, secret_key)?;
    crate::with_state(|state| {
        state.staged = Some(key);
        Ok(())
    })
    .map_err(|_| Error::Locked)
}

/// This device's snapshot, waiting to go up after the vault locked.
#[derive(uniffi::Object)]
pub struct PendingUpload {
    engine: Arc<SyncEngine>,
    prepared: Mutex<Option<Prepared>>,
}

#[uniffi::export]
impl PendingUpload {
    /// Uploads it (once); works with the vault locked.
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

    /// A Rust store noting which calls reach it, reporting its transfers in two steps.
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

    /// The app's own store, here one that only passes calls on.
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

        // The app's own store: one report when each is done.
        seen.clear();
        let mut foreign = Remote::new(Arc::new(Foreign(made.clone())));
        foreign.download_with("a", &mut |bytes| seen.push(bytes)).unwrap();
        foreign.upload_with("b", None, &[0; 6], &mut |bytes| seen.push(bytes)).unwrap();
        assert_eq!(seen, [4, 6]);
        assert_eq!(*lock(&calls), ["download", "upload", "download", "upload"]);

        // A store gone leaves the list of those made here.
        let gone = RustStore::behind(&made).map(|store| Arc::downgrade(&store)).unwrap();
        drop((remote, foreign, made));
        let _other = RustStore::wrap(Noting(calls));
        assert!(!lock(&MADE_HERE).iter().any(|made| made.ptr_eq(&gone)));
    }
}
