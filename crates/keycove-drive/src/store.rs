//! Signing in to a provider and coming back to it, for the apps that do it in Rust (the desktop
//! app). The provider interface itself is `keycove_sync::Store`.

use crate::AuthError;
use keycove_sync::{Provider, Store};
use std::sync::atomic::AtomicBool;

/// What this crate adds to a [`Provider`].
pub trait Connect {
    /// Whether this build carries what the provider needs (an OAuth client, an API token).
    fn configured(self) -> bool;
    /// Signs in through the browser: `open_browser` gets the page to show, then the call blocks
    /// until the browser comes back, `cancel` is set, or five minutes pass.
    fn sign_in(self, open_browser: impl FnOnce(String), cancel: &AtomicBool) -> Result<Box<dyn Store>, AuthError>;
    /// The signed-in account from a session [`Store::session`] gave earlier.
    fn restore(self, session: &[u8]) -> Option<Box<dyn Store>>;
}

impl Connect for Provider {
    fn configured(self) -> bool {
        match self {
            Provider::Google => crate::configured(),
            Provider::ICloud => crate::cloudkit::configured(),
        }
    }

    fn sign_in(self, open_browser: impl FnOnce(String), cancel: &AtomicBool) -> Result<Box<dyn Store>, AuthError> {
        Ok(match self {
            Provider::Google => Box::new(crate::GoogleDrive::new(crate::authorize(open_browser, cancel)?)),
            Provider::ICloud => Box::new(crate::cloudkit::authorize(open_browser, cancel)?),
        })
    }

    fn restore(self, session: &[u8]) -> Option<Box<dyn Store>> {
        Some(match self {
            Provider::Google => Box::new(crate::GoogleDrive::new(crate::Tokens::from_json(session)?)),
            Provider::ICloud => Box::new(crate::cloudkit::CloudKit::from_session(session)?),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_only_real_sessions() {
        assert!(Provider::Google.restore(b"not json").is_none());
        assert!(Provider::ICloud.restore(b"{}").is_none());
        let store = Provider::ICloud.restore(br#"{"token":"abc"}"#).unwrap();
        assert_eq!(store.provider(), Provider::ICloud);
        assert_eq!(&store.session()[..], br#"{"token":"abc"}"#);
    }
}
