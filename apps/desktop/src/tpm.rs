//! Windows: the key of this computer that seals Keycove's device files (the Secret Key, the sync
//! sign-in, the Hello files) lives in the TPM, where it cannot be copied.
//!
//! DPAPI, which sealed these files before, opens them for any program running as the user, and
//! anything that can copy the files can copy the key DPAPI needs along with them (a program that
//! steals a browser's passwords does exactly that). Here a random key of this device is wrapped by
//! an RSA key made in the TPM and is kept in `device-tpm.key`. The TPM key never leaves the chip, so
//! the sealed files are useless anywhere but on this computer, whoever copies them.
//!
//! It does not stop a program that keeps running on this computer from asking the TPM to unwrap the
//! key: that takes a prompt Windows Hello can give (see `hello.rs`), which Keycove asks for only
//! where the person chose it.
//!
//! A computer without a TPM (or one that will not make the key) keeps DPAPI, as before, and the
//! About page says which one is in use. A TPM that was cleared, or a profile moved to another computer,
//! leaves the files unreadable; Keycove then asks for the Secret Key from the Emergency Kit, as on a new
//! device.

use keycove_crypto::seal::{open, seal};
use keycove_crypto::{Key, SecretBytes};
use std::sync::Mutex;
use windows::Win32::Security::Cryptography::{
    BCRYPT_OAEP_PADDING_INFO, BCRYPT_RSA_ALGORITHM, BCRYPT_SHA256_ALGORITHM, MS_PLATFORM_CRYPTO_PROVIDER, NCRYPT_ALLOW_DECRYPT_FLAG,
    NCRYPT_FLAGS, NCRYPT_HANDLE, NCRYPT_KEY_HANDLE, NCRYPT_KEY_USAGE_PROPERTY, NCRYPT_LENGTH_PROPERTY, NCRYPT_PAD_OAEP_FLAG,
    NCRYPT_PROV_HANDLE, NCRYPT_SILENT_FLAG, NCryptCreatePersistedKey, NCryptDecrypt, NCryptEncrypt, NCryptFinalizeKey, NCryptFreeObject,
    NCryptOpenKey, NCryptOpenStorageProvider, NCryptSetProperty,
};
use windows::Win32::Security::Cryptography::CERT_KEY_SPEC;
use windows::core::{PCWSTR, w};
use zeroize::Zeroizing;

/// Starts every file sealed with this key; anything else is DPAPI's.
pub const MAGIC: &[u8] = b"KCTP1";
const CONTEXT: &[u8] = b"keycove/v1/tpm-device";
/// Starts `device-tpm.key`.
const WRAP_MAGIC: &[u8] = b"KCTW1";
const KEY_BITS: u32 = 2048;

/// The TPM key's name. Tests use their own so that they never touch the real one.
#[cfg(not(test))]
const KEY_NAME: PCWSTR = w!("Keycove-Device-v1");
#[cfg(test)]
const KEY_NAME: PCWSTR = w!("Keycove-Device-v1-test");

/// The key once unwrapped: the TPM is asked once a run, not for every file.
static CACHED: Mutex<Option<Zeroizing<[u8; Key::LEN]>>> = Mutex::new(None);
/// `Some(false)` after the TPM refused: asked again only at the next start.
static USABLE: Mutex<Option<bool>> = Mutex::new(None);

struct Provider(NCRYPT_PROV_HANDLE);
struct TpmKey(NCRYPT_KEY_HANDLE);

impl Drop for Provider {
    fn drop(&mut self) {
        // SAFETY: the handle came from NCryptOpenStorageProvider and is freed once.
        unsafe {
            let _ = NCryptFreeObject(NCRYPT_HANDLE(self.0.0));
        }
    }
}

impl Drop for TpmKey {
    fn drop(&mut self) {
        // SAFETY: the handle came from NCryptOpenKey or NCryptCreatePersistedKey and is freed once.
        unsafe {
            let _ = NCryptFreeObject(NCRYPT_HANDLE(self.0.0));
        }
    }
}

fn error(what: &str, error: windows::core::Error) -> String {
    format!("TPM: {what}: {error}")
}

fn provider() -> Result<Provider, String> {
    let mut handle = NCRYPT_PROV_HANDLE::default();
    // SAFETY: `handle` is written by the call; the provider name is a constant.
    unsafe { NCryptOpenStorageProvider(&mut handle, MS_PLATFORM_CRYPTO_PROVIDER, 0) }.map_err(|e| error("open the provider", e))?;
    Ok(Provider(handle))
}

/// The TPM's wrapping key, made the first time.
fn tpm_key(provider: &Provider, create: bool) -> Result<TpmKey, String> {
    let mut handle = NCRYPT_KEY_HANDLE::default();
    // SAFETY: as above.
    let opened = unsafe { NCryptOpenKey(provider.0, &mut handle, KEY_NAME, CERT_KEY_SPEC(0), NCRYPT_SILENT_FLAG) };
    if opened.is_ok() {
        return Ok(TpmKey(handle));
    }
    if !create {
        return Err("TPM: the key is gone".to_owned());
    }
    // SAFETY: as above; the properties are set before the key is finalised.
    unsafe {
        NCryptCreatePersistedKey(provider.0, &mut handle, BCRYPT_RSA_ALGORITHM, KEY_NAME, CERT_KEY_SPEC(0), NCRYPT_FLAGS(0))
            .map_err(|e| error("create the key", e))?;
        let key = TpmKey(handle);
        NCryptSetProperty(NCRYPT_HANDLE(key.0.0), NCRYPT_LENGTH_PROPERTY, &KEY_BITS.to_le_bytes(), NCRYPT_FLAGS(0))
            .map_err(|e| error("set the length", e))?;
        NCryptSetProperty(
            NCRYPT_HANDLE(key.0.0),
            NCRYPT_KEY_USAGE_PROPERTY,
            &NCRYPT_ALLOW_DECRYPT_FLAG.to_le_bytes(),
            NCRYPT_FLAGS(0),
        )
        .map_err(|e| error("set the usage", e))?;
        NCryptFinalizeKey(key.0, NCRYPT_SILENT_FLAG).map_err(|e| error("finalise the key", e))?;
        Ok(key)
    }
}

fn oaep() -> BCRYPT_OAEP_PADDING_INFO {
    BCRYPT_OAEP_PADDING_INFO { pszAlgId: BCRYPT_SHA256_ALGORITHM, pbLabel: std::ptr::null_mut(), cbLabel: 0 }
}

fn wrap(key: &TpmKey, secret: &[u8]) -> Result<Vec<u8>, String> {
    let padding = oaep();
    let mut size = 0u32;
    // SAFETY: the first call asks for the size, the second fills a buffer of that size.
    unsafe {
        NCryptEncrypt(key.0, Some(secret), Some((&padding as *const BCRYPT_OAEP_PADDING_INFO).cast()), None, &mut size, NCRYPT_PAD_OAEP_FLAG)
            .map_err(|e| error("wrap", e))?;
        let mut out = vec![0u8; size as usize];
        NCryptEncrypt(
            key.0,
            Some(secret),
            Some((&padding as *const BCRYPT_OAEP_PADDING_INFO).cast()),
            Some(&mut out),
            &mut size,
            NCRYPT_PAD_OAEP_FLAG,
        )
        .map_err(|e| error("wrap", e))?;
        out.truncate(size as usize);
        Ok(out)
    }
}

fn unwrap(key: &TpmKey, wrapped: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
    let padding = oaep();
    let mut size = 0u32;
    // SAFETY: as in `wrap`.
    unsafe {
        NCryptDecrypt(key.0, Some(wrapped), Some((&padding as *const BCRYPT_OAEP_PADDING_INFO).cast()), None, &mut size, NCRYPT_PAD_OAEP_FLAG)
            .map_err(|e| error("unwrap", e))?;
        let mut out = Zeroizing::new(vec![0u8; size as usize]);
        NCryptDecrypt(
            key.0,
            Some(wrapped),
            Some((&padding as *const BCRYPT_OAEP_PADDING_INFO).cast()),
            Some(&mut out),
            &mut size,
            NCRYPT_PAD_OAEP_FLAG,
        )
        .map_err(|e| error("unwrap", e))?;
        out.truncate(size as usize);
        Ok(out)
    }
}

fn wrap_path() -> std::path::PathBuf {
    #[cfg(not(test))]
    return crate::store::data_dir().join("device-tpm.key");
    #[cfg(test)]
    return std::env::temp_dir().join(format!("keycove-test-device-tpm-{}.key", std::process::id()));
}

/// This computer's key, unwrapped by the TPM (made and wrapped the first time).
fn read_device_key() -> Result<Zeroizing<[u8; Key::LEN]>, String> {
    let provider = provider()?;
    let path = wrap_path();
    match std::fs::read(&path) {
        Ok(file) => {
            let wrapped = file.strip_prefix(WRAP_MAGIC).ok_or("TPM: device-tpm.key is damaged")?;
            let key = tpm_key(&provider, false)?;
            let plain = unwrap(&key, wrapped)?;
            <[u8; Key::LEN]>::try_from(plain.as_slice()).map(Zeroizing::new).map_err(|_| "TPM: device-tpm.key is damaged".to_owned())
        }
        Err(missing) if missing.kind() == std::io::ErrorKind::NotFound => {
            let bytes = Zeroizing::new(keycove_crypto::random_array::<{ Key::LEN }>().map_err(|e| e.to_string())?);
            let key = tpm_key(&provider, true)?;
            let wrapped = wrap(&key, bytes.as_slice())?;
            crate::store::write_private(&path, &[WRAP_MAGIC, &wrapped].concat())?;
            Ok(bytes)
        }
        Err(other) => Err(other.to_string()),
    }
}

fn device_key() -> Result<Key, String> {
    let mut cached = CACHED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if cached.is_none() {
        *cached = Some(read_device_key()?);
    }
    let mut copy = cached.as_ref().map(|bytes| **bytes).unwrap_or_default();
    Ok(Key::from_array(&mut copy))
}

/// Whether the TPM makes and keeps this computer's key: false without a TPM, or when it refuses.
pub fn available() -> bool {
    let mut usable = USABLE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    *usable.get_or_insert_with(|| match device_key() {
        Ok(_) => true,
        Err(reason) => {
            eprintln!("keycove: the TPM is not used ({reason})");
            false
        }
    })
}

pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    let sealed = seal(&device_key()?, data, CONTEXT).map_err(|e| e.to_string())?;
    Ok([MAGIC, &sealed].concat())
}

/// `data` must start with [`MAGIC`].
pub fn unprotect(data: &[u8]) -> Result<SecretBytes, String> {
    let sealed = data.strip_prefix(MAGIC).ok_or("not sealed by the TPM key")?;
    open(&device_key()?, sealed, CONTEXT).map_err(|e| e.to_string())
}

pub fn is_sealed(data: &[u8]) -> bool {
    data.starts_with(MAGIC)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Security::Cryptography::NCryptDeleteKey;

    #[test]
    fn seals_and_opens_with_the_tpm_key_when_there_is_one() {
        if !available() {
            eprintln!("no TPM here: the DPAPI fallback is what runs");
            return;
        }
        let sealed = protect(b"secret key bytes").unwrap();
        assert!(is_sealed(&sealed));
        assert_ne!(&sealed[MAGIC.len()..], b"secret key bytes");
        assert_eq!(unprotect(&sealed).unwrap().expose(), b"secret key bytes");
        // Another file of the same sealed bytes opens the same; a damaged one does not.
        let mut damaged = sealed.clone();
        *damaged.last_mut().unwrap() ^= 1;
        assert!(unprotect(&damaged).is_err());
        // Leaves nothing behind: the test's key, and its file.
        let _ = std::fs::remove_file(wrap_path());
        let provider = provider().unwrap();
        let key = tpm_key(&provider, false).unwrap();
        // SAFETY: the call frees the handle itself, so the guard must not free it again.
        unsafe {
            let handle = key.0;
            std::mem::forget(key);
            NCryptDeleteKey(handle, 0).unwrap();
        }
    }
}
