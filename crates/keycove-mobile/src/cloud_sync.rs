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
use keycove_core::vault::sync::{DeviceId, MergeReport};
use keycove_core::{UnlockedVault, Vault, VaultId};
use keycove_crypto::{AccountSecretKey, SecretBytes};
use keycove_drive::cloudkit::{CloudKit, SignIn};
use keycove_drive::{AuthError, Connect, GoogleDrive};
use keycove_sync::engine::{self, LocalLook, LocalVault, Prepared};
use keycove_sync::state::Legacy;
use keycove_sync::{Error, Look, Provider, Store, SyncState, names};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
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

impl RustStore {
    fn wrap(store: impl Store + 'static) -> Arc<dyn RemoteStore> {
        Arc::new(RustStore(Mutex::new(Some(Box::new(store)))))
    }

    fn with<T>(&self, work: impl FnOnce(&mut dyn Store) -> keycove_sync::Result<T>) -> Result<T, StoreError> {
        match lock(&self.0).as_mut() {
            Some(store) => work(store.as_mut()).map_err(Into::into),
            None => Err(StoreError::SignedOut),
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
}

impl Remote {
    fn new(store: Arc<dyn RemoteStore>) -> Box<dyn Store> {
        let provider = store.provider().into();
        Box::new(Remote { store, provider })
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

struct HostLook(Arc<dyn LookHost>);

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
        open(|vault| LocalVault::vault_id(vault))
    }

    fn device_id(&mut self) -> keycove_sync::Result<DeviceId> {
        open(|vault| LocalVault::device_id(vault))
    }

    fn fingerprint(&mut self) -> keycove_sync::Result<[u8; 32]> {
        open(|vault| LocalVault::fingerprint(vault))
    }

    fn export_snapshot(&mut self) -> keycove_sync::Result<Vec<u8>> {
        open(|vault| LocalVault::export_snapshot(vault))
    }

    fn merge_snapshot(&mut self, snapshot: &[u8]) -> keycove_sync::Result<MergeReport> {
        open(|vault| LocalVault::merge_snapshot(vault, snapshot))
    }

    fn seal_shared(&mut self, label: &str, plain: &[u8]) -> keycove_sync::Result<Vec<u8>> {
        open(|vault| LocalVault::seal_shared(vault, label, plain))
    }

    fn open_shared(&mut self, label: &str, sealed: &[u8]) -> keycove_sync::Result<Zeroizing<Vec<u8>>> {
        open(|vault| LocalVault::open_shared(vault, label, sealed))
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

/// What a round did.
#[derive(Debug, Clone, uniffi::Record)]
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
        Arc::new(SyncEngine { inner: Mutex::new(Inner { store: None, state }), look })
    }

    /// Syncs through `store` from now on, as a new connection: the device joins the vault's
    /// look, and everything is looked at afresh.
    pub fn connect(&self, store: Arc<dyn RemoteStore>) {
        *lock(&self.inner) = Inner { store: Some(Remote::new(store)), state: SyncState::default() };
    }

    /// Syncs through `store` again after the app started, going on from the kept state.
    pub fn resume(&self, store: Arc<dyn RemoteStore>) {
        lock(&self.inner).store = Some(Remote::new(store));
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

    pub fn is_connected(&self) -> bool {
        lock(&self.inner).store.is_some()
    }

    /// One round trip; the vault must be unlocked.
    pub fn round(&self) -> Result<RoundOutcome, SyncError> {
        let mut look = HostLook(self.look.clone());
        let round = self.with_store(|store, state| engine::round(store, &mut HeldVault, &mut look, state))?;
        Ok(RoundOutcome {
            others: round
                .others
                .into_iter()
                .map(|other| OtherVault {
                    vault_id: other.vault.to_string(),
                    devices: other.devices as u32,
                    modified: other.modified,
                    size: other.size,
                    needs_secret_key: other.needs_secret_key,
                })
                .collect(),
            changed: round.changed,
            password_changed: round.password_changed,
            merge_problem: round.problem.map(|error| error.to_string()),
            devices: round.devices as u32,
        })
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

impl SyncEngine {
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
        self.engine.with_store(|store, state| prepared.send(store, state))
    }
}
