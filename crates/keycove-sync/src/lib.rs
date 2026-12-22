// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Platform-independent, network-free sync. A provider is a [`Store`] of sealed
//! files; the [`engine`] runs rounds; the app persists one [`SyncState`]. Network stores live in
//! `keycove-drive`.

use keycove_i18n::{t, tr};
use zeroize::Zeroizing;

pub mod engine;
pub mod label;
pub mod look;
pub mod names;
pub mod progress;
pub mod report;
pub mod state;
pub mod timing;

pub use engine::{Found, LocalLook, LocalVault, OtherVault, Prepared, Round};
pub use label::Label;
pub use look::Look;
pub use progress::{Direction, ProgressView, SyncProgress};
pub use report::RoundReport;
pub use state::SyncState;

/// Every device of a vault must use the same provider to see the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Provider {
    Google,
    ICloud,
}

impl Provider {
    pub const ALL: [Provider; 2] = [Provider::Google, Provider::ICloud];

    /// Stored with the session, the same on every platform.
    pub fn id(self) -> &'static str {
        match self {
            Provider::Google => "google",
            Provider::ICloud => "icloud",
        }
    }

    pub fn from_id(id: &str) -> Option<Provider> {
        Provider::ALL.into_iter().find(|provider| provider.id() == id)
    }

    /// Product name, not localized.
    pub fn name(self) -> &'static str {
        match self {
            Provider::Google => "Google Drive",
            Provider::ICloud => "iCloud",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteFile {
    /// Stable across uploads.
    pub id: String,
    pub name: String,
    /// UTC RFC 3339 with milliseconds; changes on every upload. Text order is time order within
    /// one provider.
    pub modified: String,
    pub size: u64,
}

/// A signed-in provider account. Every call blocks; run off the UI thread.
pub trait Store: Send {
    fn provider(&self) -> Provider;
    /// Email to show, or empty when the provider doesn't say.
    fn account(&self) -> String;
    /// The account's stable id, never shown; `None` when unknown. See [`account_pin`].
    fn account_id(&self) -> Option<String> {
        None
    }
    fn list(&mut self, prefix: &str) -> Result<Vec<RemoteFile>>;
    fn download(&mut self, id: &str) -> Result<Vec<u8>>;
    /// Creates `name` or replaces `existing`; returns it as `list` would.
    fn upload(&mut self, name: &str, existing: Option<&str>, bytes: &[u8]) -> Result<RemoteFile>;
    /// Reports bytes received so far. The default reports the whole size once done.
    fn download_with(&mut self, id: &str, progress: &mut dyn FnMut(u64)) -> Result<Vec<u8>> {
        let bytes = self.download(id)?;
        progress(bytes.len() as u64);
        Ok(bytes)
    }
    /// Reports bytes sent so far. The default reports the whole size once done.
    fn upload_with(&mut self, name: &str, existing: Option<&str>, bytes: &[u8], progress: &mut dyn FnMut(u64)) -> Result<RemoteFile> {
        let file = self.upload(name, existing, bytes)?;
        progress(bytes.len() as u64);
        Ok(file)
    }
    /// Deleting a missing file is not an error.
    fn delete(&mut self, id: &str) -> Result<()>;
    /// True once after the session changed (e.g. a refreshed token).
    fn take_session_changed(&mut self) -> bool;
    /// What to persist (sealed) to reuse the account; empty when the provider keeps it.
    fn session(&self) -> Zeroizing<Vec<u8>>;
    /// Revokes access where the provider allows it. Best effort.
    fn disconnect(self: Box<Self>);
}

/// Sync errors. The first four come from the provider and name it.
#[derive(Debug)]
pub enum Error {
    /// This build lacks provider config (OAuth client, API token).
    NotConfigured(Provider),
    /// Disconnected or access revoked; sign in again.
    SignedOut(Provider),
    /// No connection or no answer.
    Offline(Provider, String),
    Api(Provider, u16, String),
    Locked,
    /// Wrong credentials or a damaged copy.
    Vault(keycove_core::Error),
    /// The requested vault is no longer in the account.
    Gone(Provider),
    /// A copy in the account doesn't match its name.
    Inconsistent(Provider),
    /// A sign-in for another account of the provider came in right after this one's, so one of
    /// the two wasn't the user's. The session is dropped; sign in again.
    OtherAccount(Provider),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotConfigured(provider) => f.write_str(&not_configured(*provider)),
            Error::SignedOut(Provider::Google) => f.write_str(t("Sign in to your Google account again")),
            Error::SignedOut(Provider::ICloud) => f.write_str(t("Sign in to your Apple Account again")),
            Error::Offline(provider, reason) => {
                f.write_str(&tr!("Couldn’t reach {provider} ({reason})", provider = provider.name(), reason))
            }
            Error::Api(provider, status, message) => {
                f.write_str(&tr!("{provider} error {status}: {message}", provider = provider.name(), status, message))
            }
            Error::Locked => f.write_str(t("Keycove is locked")),
            Error::Vault(error) => error.fmt(f),
            Error::Gone(provider) => f.write_str(&tr!("That vault is no longer on {provider}.", provider = provider.name())),
            Error::Inconsistent(provider) => {
                f.write_str(&tr!("The vault file on {provider} is inconsistent", provider = provider.name()))
            }
            Error::OtherAccount(provider) => f.write_str(&tr!(
                "A sign-in to a different {provider} account reached Keycove, so sync stopped. If you didn’t expect it, someone may have sent you a link. Sign in again.",
                provider = provider.name()
            )),
        }
    }
}

/// Fingerprint of the account `store` reaches, kept to notice a later sign-in to a different one.
/// Hashed, so the kept value says nothing about the account.
pub fn account_pin(store: &dyn Store) -> Option<String> {
    use sha2::{Digest, Sha256};
    let id = store.account_id().filter(|id| !id.is_empty())?;
    let digest = Sha256::new()
        .chain_update(store.provider().name().as_bytes())
        .chain_update([0])
        .chain_update(id.as_bytes())
        .finalize();
    Some(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn not_configured(provider: Provider) -> String {
    tr!("{provider} isn’t available in this build", provider = provider.name())
}

impl Error {
    /// Code for the problem log: the provider and a status, never its message. `None` when nothing
    /// is wrong with the app.
    pub fn problem_code(&self) -> Option<String> {
        let of = |provider: &Provider, what: &str| Some(format!("{}-{what}", provider.id()));
        match self {
            Error::NotConfigured(provider) => of(provider, "not-configured"),
            Error::SignedOut(provider) => of(provider, "signed-out"),
            Error::Offline(provider, reason) => {
                let code = keycove_log::code_in(reason);
                of(provider, if code.is_empty() { "offline" } else { &code })
            }
            Error::Api(provider, status, _) => of(provider, &status.to_string()),
            Error::Vault(error) => error.problem_code(),
            Error::Gone(provider) => of(provider, "gone"),
            Error::Inconsistent(provider) => of(provider, "inconsistent"),
            Error::OtherAccount(provider) => of(provider, "other-account"),
            Error::Locked => None,
        }
    }
}

impl std::error::Error for Error {}

impl From<keycove_core::Error> for Error {
    fn from(error: keycove_core::Error) -> Self {
        Error::Vault(error)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests;
