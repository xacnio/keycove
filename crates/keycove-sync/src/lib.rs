//! Keycove's sync, the part every platform shares and that needs no network (see `docs/sync.md`).
//!
//! A provider (Google Drive, iCloud, any later one) is a [`Store`]: a dumb mailbox of sealed
//! files, listed by name prefix. The [`engine`] does the rest the same way whichever provider
//! carries the files: a round merges the other devices' snapshots, sends this device's, shares
//! the look, and stops when another vault turns up in the account. What a round has to remember
//! between runs is one [`SyncState`] the app keeps as bytes.
//!
//! The vault and the look stay where the app keeps them: the engine reaches them through
//! [`LocalVault`] and [`LocalLook`]. The network stores live in `keycove-drive`.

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

/// Where a vault syncs. A device uses one at a time; every device of a vault must use the same
/// one to see the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Provider {
    Google,
    ICloud,
}

impl Provider {
    pub const ALL: [Provider; 2] = [Provider::Google, Provider::ICloud];

    /// The id stored with the session, the same on every platform.
    pub fn id(self) -> &'static str {
        match self {
            Provider::Google => "google",
            Provider::ICloud => "icloud",
        }
    }

    pub fn from_id(id: &str) -> Option<Provider> {
        Provider::ALL.into_iter().find(|provider| provider.id() == id)
    }

    /// The product's name, the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            Provider::Google => "Google Drive",
            Provider::ICloud => "iCloud",
        }
    }
}

/// A file at the provider, as [`Store::list`] gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteFile {
    /// The provider's handle for the file; it stays the same across uploads.
    pub id: String,
    pub name: String,
    /// UTC RFC 3339 with milliseconds; changes on every upload, so it tells whether a download
    /// is needed. Text order is time order within one provider.
    pub modified: String,
    pub size: u64,
}

/// A signed-in account at a provider. Every call blocks; run them off the UI thread.
pub trait Store: Send {
    fn provider(&self) -> Provider;
    /// Who is signed in, for the person to recognise: an email, or empty when the provider
    /// doesn't say.
    fn account(&self) -> String;
    /// Files whose names start with `prefix`.
    fn list(&mut self, prefix: &str) -> Result<Vec<RemoteFile>>;
    fn download(&mut self, id: &str) -> Result<Vec<u8>>;
    /// Creates `name`, or replaces the file `existing`; returns it as `list` would.
    fn upload(&mut self, name: &str, existing: Option<&str>, bytes: &[u8]) -> Result<RemoteFile>;
    /// [`Store::download`], telling `progress` the bytes received so far as they come (for the
    /// attachments' progress). The default reports the whole size once it is in.
    fn download_with(&mut self, id: &str, progress: &mut dyn FnMut(u64)) -> Result<Vec<u8>> {
        let bytes = self.download(id)?;
        progress(bytes.len() as u64);
        Ok(bytes)
    }
    /// [`Store::upload`], telling `progress` the bytes sent so far as they go. The default
    /// reports the whole size once it is up.
    fn upload_with(&mut self, name: &str, existing: Option<&str>, bytes: &[u8], progress: &mut dyn FnMut(u64)) -> Result<RemoteFile> {
        let file = self.upload(name, existing, bytes)?;
        progress(bytes.len() as u64);
        Ok(file)
    }
    /// Removes a file; one already gone is no error.
    fn delete(&mut self, id: &str) -> Result<()>;
    /// True once after the session changed (a refreshed token) and should be saved again.
    fn take_session_changed(&mut self) -> bool;
    /// What to keep between runs to use the account again; empty when the provider keeps it
    /// itself. Store it sealed.
    fn session(&self) -> Zeroizing<Vec<u8>>;
    /// Withdraws Keycove's access where the provider allows it. Best effort: the app drops the
    /// stored session anyway.
    fn disconnect(self: Box<Self>);
}

/// What went wrong in sync. The first four come from the provider and name it, so the message
/// can say which; the rest from this device's side.
#[derive(Debug)]
pub enum Error {
    /// This build lacks what the provider needs (an OAuth client, an API token).
    NotConfigured(Provider),
    /// The account was disconnected or the access revoked; sign in again.
    SignedOut(Provider),
    /// No connection (or the provider did not answer).
    Offline(Provider, String),
    /// The provider answered with an error.
    Api(Provider, u16, String),
    /// The vault here is locked.
    Locked,
    /// The vault here refused: wrong credentials, a damaged copy.
    Vault(keycove_core::Error),
    /// The vault asked for is no longer in the account.
    Gone(Provider),
    /// A copy in the account isn't what its name says.
    Inconsistent(Provider),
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
        }
    }
}

/// "Google Drive isn’t available in this build".
pub fn not_configured(provider: Provider) -> String {
    tr!("{provider} isn’t available in this build", provider = provider.name())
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
