// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Provider sign-in and session restore for the desktop. Provider API: `keycove_sync::Store`.

use crate::AuthError;
use keycove_sync::{Provider, Store};
use std::sync::atomic::AtomicBool;

pub trait Connect {
    /// Whether this build carries the provider's OAuth client or API token.
    fn configured(self) -> bool;
    /// Blocks until the browser returns, `cancel` is set, or five minutes pass.
    fn sign_in(self, open_browser: impl FnOnce(String), cancel: &AtomicBool) -> Result<Box<dyn Store>, AuthError>;
    /// From a session [`Store::session`] returned earlier.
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
