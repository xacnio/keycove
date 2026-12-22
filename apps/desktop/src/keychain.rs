// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! DPAPI equivalent for macOS and Linux: secret files are sealed with a per-device key kept
//! in the OS keychain (Secret Service on Linux), so a copied data folder is useless elsewhere.

use keycove_crypto::seal::{open, seal};
use keycove_crypto::{Key, SecretBytes};
use zeroize::Zeroizing;

#[cfg(not(test))]
const SERVICE: &str = "Keycove";
#[cfg(test)]
const SERVICE: &str = "Keycove (test)";
const ACCOUNT: &str = "device-key";
/// Header of every sealed file; anything else predates the keychain (plain bytes).
const MAGIC: &[u8] = b"KCKC1";
const CONTEXT: &[u8] = b"keycove/v1/macos-keychain";

/// Read once per run: an unknown app (each unsigned macOS build) makes the keychain prompt.
static CACHED: std::sync::Mutex<Option<Key>> = std::sync::Mutex::new(None);

/// Created in the keychain on first use.
fn device_key() -> Result<Key, String> {
    let mut cached = CACHED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(key) = cached.as_ref() {
        return Ok(key.try_clone());
    }
    let key = Key::from_array(&mut *read_device_key()?);
    *cached = Some(key.try_clone());
    Ok(key)
}

fn read_device_key() -> Result<Zeroizing<[u8; Key::LEN]>, String> {
    match read(SERVICE, ACCOUNT)? {
        Some(bytes) => <[u8; Key::LEN]>::try_from(bytes.as_slice())
            .map(Zeroizing::new)
            .map_err(|_| keycove_i18n::t("The keychain entry is damaged").to_owned()),
        None => {
            let bytes = Zeroizing::new(keycove_crypto::random_array::<{ Key::LEN }>().map_err(|error| error.to_string())?);
            write(SERVICE, ACCOUNT, bytes.as_slice())?;
            Ok(bytes)
        }
    }
}

pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    let sealed = seal(&device_key()?, data, CONTEXT).map_err(|error| error.to_string())?;
    Ok([MAGIC, &sealed].concat())
}

pub fn unprotect(data: &[u8]) -> Result<SecretBytes, String> {
    match data.strip_prefix(MAGIC) {
        Some(sealed) => open(&device_key()?, sealed, CONTEXT).map_err(|error| error.to_string()),
        None => Ok(SecretBytes::from_slice(data)),
    }
}

/// Also bound to `bound`: opens only with the same value.
#[cfg(any(target_os = "macos", test))]
pub fn seal_bound(data: &[u8], bound: &[u8]) -> Result<Vec<u8>, String> {
    seal(&device_key()?, data, &[CONTEXT, b"/bound/", bound].concat()).map_err(|error| error.to_string())
}

#[cfg(any(target_os = "macos", test))]
pub fn open_bound(data: &[u8], bound: &[u8]) -> Result<SecretBytes, String> {
    open(&device_key()?, data, &[CONTEXT, b"/bound/", bound].concat()).map_err(|error| error.to_string())
}

/// Written before the keychain and due for resealing.
pub fn is_plain(data: &[u8]) -> bool {
    !data.starts_with(MAGIC)
}

/// On Linux, only when a keyring answers on the session bus; otherwise files stay plain.
pub fn available() -> bool {
    #[cfg(target_os = "macos")]
    return true;
    #[cfg(not(target_os = "macos"))]
    {
        static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *AVAILABLE.get_or_init(store::reachable)
    }
}

pub fn read(service: &str, account: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
    store::read(service, account)
}

/// Replaces any existing value.
pub fn write(service: &str, account: &str, secret: &[u8]) -> Result<(), String> {
    store::write(service, account, secret)
}

pub fn remove(service: &str, account: &str) {
    store::remove(service, account);
}

#[cfg(target_os = "macos")]
mod store {
    use security_framework::passwords::{delete_generic_password, get_generic_password, set_generic_password};
    use zeroize::Zeroizing;

    const NOT_FOUND: i32 = -25300;

    pub fn read(service: &str, account: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
        match get_generic_password(service, account) {
            Ok(bytes) => Ok(Some(Zeroizing::new(bytes))),
            Err(error) if error.code() == NOT_FOUND => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    pub fn write(service: &str, account: &str, secret: &[u8]) -> Result<(), String> {
        set_generic_password(service, account, secret).map_err(|error| error.to_string())
    }

    pub fn remove(service: &str, account: &str) {
        let _ = delete_generic_password(service, account);
    }
}

/// Items in the data protection keychain that open only after Touch ID (or a paired watch) on this
/// Mac: the system checks the finger before it hands the bytes out, so code running as the user
/// can't read them without it. Needs a signed build with the app's identifier (`macos-app.sh`).
#[cfg(target_os = "macos")]
pub mod biometric {
    use core_foundation::base::{CFType, CFTypeRef, TCFType};
    use core_foundation::string::CFString;
    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};
    use security_framework::access_control::{ProtectionMode, SecAccessControl};
    use security_framework::passwords::{
        AccessControlOptions, PasswordOptions, delete_generic_password_options, generic_password,
        set_generic_password_options,
    };
    use security_framework_sys::item::kSecUseAuthenticationContext;
    use zeroize::Zeroizing;

    pub enum Problem {
        NotFound,
        Canceled,
        Failed,
        /// Not signed for the data protection keychain (a local build without a team).
        Unsigned,
        Other(String),
    }

    fn problem(error: security_framework::base::Error) -> Problem {
        match error.code() {
            -25300 => Problem::NotFound,
            // User canceled; interaction not allowed.
            -128 | -25308 => Problem::Canceled,
            -25293 => Problem::Failed,
            // errSecMissingEntitlement.
            -34018 => Problem::Unsigned,
            _ => Problem::Other(error.to_string()),
        }
    }

    fn options(service: &str, account: &str) -> PasswordOptions {
        let mut options = PasswordOptions::new_generic_password(service, account);
        options.use_protected_keychain();
        options
    }

    /// Replaces any existing value. `presence` also takes the login password (debug, no sensor).
    pub fn write(service: &str, account: &str, secret: &[u8], presence: bool) -> Result<(), Problem> {
        let _ = delete_generic_password_options(options(service, account));
        let flags = if presence {
            AccessControlOptions::USER_PRESENCE
        } else {
            // Fingers enrolled now: one added later doesn't open it.
            AccessControlOptions::BIOMETRY_CURRENT_SET | AccessControlOptions::OR | AccessControlOptions::WATCH
        };
        let control = SecAccessControl::create_with_protection(Some(ProtectionMode::AccessibleWhenPasscodeSetThisDeviceOnly), flags.bits())
            .map_err(|error| Problem::Other(error.to_string()))?;
        let mut options = options(service, account);
        options.set_access_control(control);
        set_generic_password_options(secret, options).map_err(problem)
    }

    /// Shows the system's Touch ID prompt with `reason`. Blocks until it is answered.
    pub fn read(service: &str, account: &str, reason: &str) -> Result<Zeroizing<Vec<u8>>, Problem> {
        let mut options = options(service, account);
        let reason = std::ffi::CString::new(reason).unwrap_or_default();
        // SAFETY: a fresh LAContext (+1) handed to the query, which releases it; NSString is
        // autoreleased and copied by the setter.
        unsafe {
            let context: *mut Object = msg_send![class!(LAContext), new];
            if !context.is_null() {
                let text: *mut Object = msg_send![class!(NSString), stringWithUTF8String: reason.as_ptr()];
                let _: () = msg_send![context, setLocalizedReason: text];
                #[allow(deprecated)]
                options.query.push((
                    CFString::wrap_under_get_rule(kSecUseAuthenticationContext),
                    CFType::wrap_under_create_rule(context as CFTypeRef),
                ));
            }
        }
        generic_password(options).map(Zeroizing::new).map_err(problem)
    }

    pub fn remove(service: &str, account: &str) {
        let _ = delete_generic_password_options(options(service, account));
    }
}

/// Secret Service API. Items carry `application=keycove`; locked keyrings use the desktop prompt.
#[cfg(not(target_os = "macos"))]
mod store {
    use secret_service::EncryptionType;
    use secret_service::blocking::SecretService;
    use std::collections::HashMap;
    use zeroize::Zeroizing;

    fn connect() -> Result<SecretService<'static>, String> {
        SecretService::connect(EncryptionType::Dh).map_err(|error| error.to_string())
    }

    fn attributes<'a>(service: &'a str, account: &'a str) -> HashMap<&'a str, &'a str> {
        HashMap::from([("application", "keycove"), ("service", service), ("account", account)])
    }

    pub fn reachable() -> bool {
        connect().is_ok_and(|keyring| keyring.get_default_collection().or_else(|_| keyring.get_any_collection()).is_ok())
    }

    pub fn read(service: &str, account: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
        let keyring = connect()?;
        let found = keyring.search_items(attributes(service, account)).map_err(|error| error.to_string())?;
        let Some(item) = found.unlocked.into_iter().chain(found.locked).next() else {
            return Ok(None);
        };
        item.ensure_unlocked().map_err(|error| error.to_string())?;
        item.get_secret().map(|secret| Some(Zeroizing::new(secret))).map_err(|error| error.to_string())
    }

    pub fn write(service: &str, account: &str, secret: &[u8]) -> Result<(), String> {
        let keyring = connect()?;
        let collection = keyring
            .get_default_collection()
            .or_else(|_| keyring.get_any_collection())
            .map_err(|error| error.to_string())?;
        collection.ensure_unlocked().map_err(|error| error.to_string())?;
        collection
            .create_item(&format!("{service} ({account})"), attributes(service, account), secret, true, "application/octet-stream")
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    pub fn remove(service: &str, account: &str) {
        let Ok(keyring) = connect() else {
            return;
        };
        if let Ok(found) = keyring.search_items(attributes(service, account)) {
            for item in found.unlocked.into_iter().chain(found.locked) {
                let _ = item.delete();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seals_with_the_keychain_and_reads_old_plain_files() {
        if !available() {
            eprintln!("no keychain here; skipped");
            return;
        }
        let secret = b"0123456789abcdef";
        let sealed = protect(secret).unwrap();
        assert!(!is_plain(&sealed));
        assert!(!sealed.windows(secret.len()).any(|window| window == secret));
        assert_eq!(unprotect(&sealed).unwrap().expose(), secret);
        assert!(is_plain(secret));
        assert_eq!(unprotect(secret).unwrap().expose(), secret);
        let mut broken = sealed.clone();
        *broken.last_mut().unwrap() ^= 1;
        assert!(unprotect(&broken).is_err());
        let bound = seal_bound(secret, b"boot-1").unwrap();
        assert_eq!(open_bound(&bound, b"boot-1").unwrap().expose(), secret);
        assert!(open_bound(&bound, b"boot-2").is_err());
        remove(SERVICE, ACCOUNT);
        assert!(read(SERVICE, ACCOUNT).unwrap().is_none());
    }
}
