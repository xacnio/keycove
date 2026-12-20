//! Tells the system which logins, passkeys and authenticator codes Keycove has (macOS), so Safari
//! and apps suggest them: in password fields, for passkey sign-ins and in one-time code fields.
//! Picking one calls Keycove's AutoFill extension for it. Only sites, names and ids go to the
//! system's store, never a password, key or code. Safari reads codes from this store alone: a
//! provider with nothing in it is never asked for a code. What goes there is the rule every app
//! shares (`keycove_core::matching::system_identities`): never an item of a locked protected
//! section, the trash or the archive; web addresses only, each site (registrable domain) once.

use keycove_core::UnlockedVault;
use keycove_core::matching::SystemIdentity;

/// What the store holds, cheaply: changes when an item is added, edited, trashed or removed, and
/// when a protected section opens or locks.
pub fn fingerprint(vault: &UnlockedVault) -> (usize, i64, usize) {
    let entries = vault.entries();
    let newest = entries.iter().map(|entry| entry.overview.updated_at).max().unwrap_or(0);
    let locked = entries.iter().filter(|entry| entry.locked).count();
    (entries.len(), newest, locked)
}

/// Replaces what the system knows with `identities`, in the background.
#[cfg(target_os = "macos")]
pub fn replace(identities: Vec<SystemIdentity>) {
    let _ = std::thread::Builder::new()
        .name("keycove-identities".into())
        .spawn(move || platform::replace(&identities));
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

    /// `ASCredentialServiceIdentifierTypeDomain`.
    const DOMAIN: isize = 0;

    /// An autoreleased NSString.
    unsafe fn string(text: &str) -> *mut Object {
        let text = std::ffi::CString::new(text.replace('\0', "")).unwrap_or_default();
        // SAFETY: a valid C string for the duration of the call.
        unsafe { msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()] }
    }

    /// An autoreleased NSData.
    unsafe fn data(bytes: &[u8]) -> *mut Object {
        // SAFETY: the bytes are copied by NSData.
        unsafe { msg_send![class!(NSData), dataWithBytes: bytes.as_ptr() length: bytes.len()] }
    }

    /// A retained ASCredentialServiceIdentifier for a domain.
    unsafe fn service(site: &str) -> *mut Object {
        // SAFETY: plain Objective-C allocation; the caller releases it.
        unsafe {
            let service: *mut Object = msg_send![class!(ASCredentialServiceIdentifier), alloc];
            msg_send![service, initWithIdentifier: string(site) type: DOMAIN]
        }
    }

    pub fn replace(identities: &[Identity]) {
        objc::rc::autoreleasepool(|| {
            // SAFETY: Objective-C calls on AuthenticationServices objects made here; every object made
            // with alloc is released after the array (which retains it) has it.
            unsafe {
                let store: *mut Object = msg_send![class!(ASCredentialIdentityStore), sharedStore];
                if store.is_null() {
                    return;
                }
                // macOS 14 and later take passkeys (and, from 15, codes) in one list; before that only
                // passwords.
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
                // The store keeps the block until it answers; nothing waits for that.
                let done = ConcreteBlock::new(|_success: BOOL, _error: *mut Object| {}).copy();
                let _: () = if entries_api {
                    msg_send![store, replaceCredentialIdentityEntries: list completion: &*done]
                } else {
                    msg_send![store, replaceCredentialIdentitiesWithIdentities: list completion: &*done]
                };
            }
        });
    }
}
