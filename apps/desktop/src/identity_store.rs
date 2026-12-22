// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Publishes logins, passkeys and codes to macOS's credential identity store (no secrets).
//! Safari asks a provider for codes only if this store has some.

use keycove_core::UnlockedVault;
use keycove_core::matching::SystemIdentity;

/// Changes when an item is added, edited, trashed or removed, or a protected section toggles.
pub fn fingerprint(vault: &UnlockedVault) -> (usize, i64, usize) {
    let entries = vault.entries();
    let newest = entries.iter().map(|entry| entry.overview.updated_at).max().unwrap_or(0);
    let locked = entries.iter().filter(|entry| entry.locked).count();
    (entries.len(), newest, locked)
}

/// Replaces the system store with `identities`, in the background.
#[cfg(target_os = "macos")]
pub fn replace(identities: Vec<SystemIdentity>) {
    let _ = std::thread::Builder::new()
        .name("keycove-identities".into())
        .spawn(move || platform::replace(&identities, None));
}

/// Empties the store before the app is gone; waits a moment for the system to have done it.
#[cfg(target_os = "macos")]
pub fn clear_on_quit() {
    let (done, answer) = std::sync::mpsc::channel();
    platform::replace(&[], Some(done));
    let _ = answer.recv_timeout(std::time::Duration::from_millis(500));
}

#[cfg(not(target_os = "macos"))]
pub fn replace(_identities: Vec<SystemIdentity>) {}

#[cfg(target_os = "macos")]
mod platform {
    use keycove_core::matching::SystemIdentity as Identity;
    use block::ConcreteBlock;
    use objc::runtime::{BOOL, Class, Object};
    use objc::{class, msg_send, sel, sel_impl};

    #[link(name = "AuthenticationServices", kind = "framework")]
    unsafe extern "C" {}

    const DOMAIN: isize = 0;

    unsafe fn string(text: &str) -> *mut Object {
        let text = std::ffi::CString::new(text.replace('\0', "")).unwrap_or_default();
        // SAFETY: a valid C string for the duration of the call.
        unsafe { msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()] }
    }

    unsafe fn data(bytes: &[u8]) -> *mut Object {
        // SAFETY: the bytes are copied by NSData.
        unsafe { msg_send![class!(NSData), dataWithBytes: bytes.as_ptr() length: bytes.len()] }
    }

    /// Retained; the caller releases it.
    unsafe fn service(site: &str) -> *mut Object {
        // SAFETY: plain Objective-C allocation; the caller releases it.
        unsafe {
            let service: *mut Object = msg_send![class!(ASCredentialServiceIdentifier), alloc];
            msg_send![service, initWithIdentifier: string(site) type: DOMAIN]
        }
    }

    pub fn replace(identities: &[Identity], done: Option<std::sync::mpsc::Sender<()>>) {
        objc::rc::autoreleasepool(|| {
            // SAFETY: AuthenticationServices calls; each alloc'd object is released once the array
            // retains it.
            unsafe {
                let store: *mut Object = msg_send![class!(ASCredentialIdentityStore), sharedStore];
                if store.is_null() {
                    return;
                }
                // macOS 14+ takes passkeys (15+ codes) in one list; earlier only passwords.
                let entries_api: BOOL = msg_send![store, respondsToSelector: sel!(replaceCredentialIdentityEntries:completion:)];
                let entries_api = entries_api == objc::runtime::YES;
                let codes = Class::get("ASOneTimeCodeCredentialIdentity");
                let passkeys = Class::get("ASPasskeyCredentialIdentity").filter(|_| entries_api);
                let list: *mut Object = msg_send![class!(NSMutableArray), array];
                for identity in identities {
                    let made: *mut Object = match identity {
                        Identity::Password { site, user, record } => {
                            let service = service(site);
                            let identity: *mut Object = msg_send![class!(ASPasswordCredentialIdentity), alloc];
                            let identity: *mut Object = msg_send![identity,
                                initWithServiceIdentifier: service
                                user: string(user)
                                recordIdentifier: string(&record.to_string())];
                            let _: () = msg_send![service, release];
                            identity
                        }
                        Identity::Code { site, label, record } => {
                            let Some(class) = codes.filter(|_| entries_api) else { continue };
                            let service = service(site);
                            let identity: *mut Object = msg_send![class, alloc];
                            let identity: *mut Object = msg_send![identity,
                                initWithServiceIdentifier: service
                                label: string(label)
                                recordIdentifier: string(&record.to_string())];
                            let _: () = msg_send![service, release];
                            identity
                        }
                        Identity::Passkey { rp, user, credential_id, user_handle, record } => {
                            let Some(class) = passkeys else { continue };
                            let identity: *mut Object = msg_send![class, alloc];
                            msg_send![identity,
                                initWithRelyingPartyIdentifier: string(rp)
                                userName: string(user)
                                credentialID: data(credential_id)
                                userHandle: data(user_handle)
                                recordIdentifier: string(&record.to_string())]
                        }
                    };
                    if !made.is_null() {
                        let _: () = msg_send![list, addObject: made];
                        let _: () = msg_send![made, release];
                    }
                }
                // The store keeps the block until it answers.
                let done = ConcreteBlock::new(move |_success: BOOL, _error: *mut Object| {
                    if let Some(done) = &done {
                        let _ = done.send(());
                    }
                })
                .copy();
                let _: () = if entries_api {
                    msg_send![store, replaceCredentialIdentityEntries: list completion: &*done]
                } else {
                    msg_send![store, replaceCredentialIdentitiesWithIdentities: list completion: &*done]
                };
            }
        });
    }
}
