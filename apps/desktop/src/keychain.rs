//! What DPAPI does on Windows, for macOS and Linux. A random key of this device lives in the
//! user's keychain: the login keychain on macOS, the desktop's keyring (GNOME Keyring, KWallet,
//! through the Secret Service API) on Linux. Files that hold secrets — the Secret Key, the sync
//! sign-in — are sealed with it. A copy of the data folder alone, or a backup of it, is then
//! useless without this computer's keychain.
//!
//! Touch ID and Linux's system unlock keep their secret in the same place ([`read`], [`write`]).

use keycove_crypto::seal::{open, seal};
use keycove_crypto::{Key, SecretBytes};
use zeroize::Zeroizing;

#[cfg(not(test))]
const SERVICE: &str = "Keycove";
/// Tests keep their key apart from the app's.
#[cfg(test)]
const SERVICE: &str = "Keycove (test)";
const ACCOUNT: &str = "device-key";
/// Starts every sealed file; anything else is from before the keychain (plain bytes).
const MAGIC: &[u8] = b"KCKC1";
const CONTEXT: &[u8] = b"keycove/v1/macos-keychain";

/// The key once read: the keychain is asked once a run, not for every file. An app the keychain
/// does not know yet (each new unsigned build on macOS) makes it ask for the login password.
static CACHED: std::sync::Mutex<Option<Zeroizing<[u8; Key::LEN]>>> = std::sync::Mutex::new(None);

/// This computer's key, made and kept in the keychain the first time.
fn device_key() -> Result<Key, String> {
    let mut cached = CACHED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if cached.is_none() {
        *cached = Some(read_device_key()?);
    }
    let mut copy = cached.as_ref().map(|bytes| **bytes).unwrap_or_default();
    Ok(Key::from_array(&mut copy))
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

/// Seals `data` with this computer's key, bound to `bound` as well: it opens only with the same.
pub fn seal_bound(data: &[u8], bound: &[u8]) -> Result<Vec<u8>, String> {
    seal(&device_key()?, data, &[CONTEXT, b"/bound/", bound].concat()).map_err(|error| error.to_string())
}

pub fn open_bound(data: &[u8], bound: &[u8]) -> Result<SecretBytes, String> {
    open(&device_key()?, data, &[CONTEXT, b"/bound/", bound].concat()).map_err(|error| error.to_string())
}

/// Whether `data` was written before the keychain and should be sealed again.
pub fn is_plain(data: &[u8]) -> bool {
    !data.starts_with(MAGIC)
}

/// Whether there is a keychain to use. Always on macOS; on Linux, when a keyring answers on the
/// session bus (a desktop without one, or a server, keeps files as they were).
pub fn available() -> bool {
    #[cfg(target_os = "macos")]
    return true;
    #[cfg(not(target_os = "macos"))]
    {
        static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *AVAILABLE.get_or_init(store::reachable)
    }
}

/// A secret kept under `service` and `account`, if there is one.
pub fn read(service: &str, account: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
    store::read(service, account)
}

/// Keeps `secret` under `service` and `account`, replacing what was there.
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

    /// `errSecItemNotFound`.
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

/// The Secret Service API on the session bus. Items carry `application=keycove` and the service
/// and account as attributes; a locked keyring is unlocked through the desktop's own prompt.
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
        // A file from before the keychain is read as it is, and marked to be sealed.
        assert!(is_plain(secret));
        assert_eq!(unprotect(secret).unwrap().expose(), secret);
        // Tampering is refused.
        let mut broken = sealed.clone();
        *broken.last_mut().unwrap() ^= 1;
        assert!(unprotect(&broken).is_err());
        // Bound to a value: opens only with the same one.
        let bound = seal_bound(secret, b"boot-1").unwrap();
        assert_eq!(open_bound(&bound, b"boot-1").unwrap().expose(), secret);
        assert!(open_bound(&bound, b"boot-2").is_err());
        remove(SERVICE, ACCOUNT);
        assert!(read(SERVICE, ACCOUNT).unwrap().is_none());
    }
}
