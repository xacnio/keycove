//! Windows Hello unlock; Touch ID on macOS and polkit's authentication on Linux (their `platform`
//! modules at the end of the file) work the same way.
//!
//! Enabling creates a key pair in the TPM through `KeyCredentialManager`. Windows only uses the
//! private key after the user passes Hello (face, fingerprint or PIN), and it never leaves the
//! chip. Keycove has it sign a random challenge; the signature (RSA PKCS#1 v1.5, so the same
//! every time) goes through HKDF into the Hello key.
//!
//! Hello opens the vault only in the Windows session where the password last opened it, like
//! Bitwarden: after a restart or signing out, the password comes first. Two files make that:
//!
//! - `hello.key` (DPAPI, kept): the challenge, and the Hello key sealed by the vault key. Only
//!   someone who already has the vault key can read the Hello key from it.
//! - `hello.session` (this session only): the vault key sealed by the Hello key, encrypted with
//!   `CryptProtectMemory(SAME_LOGON)`. Windows can decrypt that only in the same sign-in, so a
//!   restart turns the file into noise.
//!
//! Opening with the password rewrites the session file from the kept one without asking for
//! Hello ([`arm`]). Opening with Hello signs the challenge (the prompt) and unseals the vault key
//! from the session file. The protected section has files and a TPM key of its own
//! (`hello-section.*`) that work the same way.
//!
//! Every call that signs blocks while the system prompt is up: run it off the UI thread.

use keycove_i18n::t;
use keycove_core::VaultId;
use keycove_crypto::seal::{open_key, seal_key};
use keycove_crypto::{Key, SecretBytes, derive_key};
use sha2::{Digest, Sha256};

/// Version 1 kept the vault key sealed by the Hello key, valid across restarts.
const OLD_VERSION: u8 = 1;
const FILE_VERSION: u8 = 2;
const SESSION_VERSION: u8 = 1;
const CHALLENGE_LEN: usize = 32;
/// The session file starts with this much of the challenge's hash: decrypted in another session
/// it comes out as noise, which shows before asking for Hello.
const SESSION_TAG_LEN: usize = 16;

/// What a Hello key opens: the vault, or the protected section inside it. Each has its own TPM
/// key and files, so turning one off leaves the other working.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Vault,
    Section,
}

impl Slot {
    fn file(self) -> &'static str {
        match self {
            Self::Vault => "hello.key",
            Self::Section => "hello-section.key",
        }
    }

    fn session_file(self) -> &'static str {
        match self {
            Self::Vault => "hello.session",
            Self::Section => "hello-section.session",
        }
    }

    /// The system key's name: the first profile's keep the names they always had, another
    /// profile's carry its id.
    fn credential(self) -> String {
        Self::credential_of(self, crate::store::profile_tag().as_deref())
    }

    fn credential_of(self, profile: Option<&str>) -> String {
        let base = match self {
            Self::Vault => "Keycove",
            Self::Section => "Keycove-section",
        };
        match profile {
            Some(id) => format!("{base}-{id}"),
            None => base.to_owned(),
        }
    }

    /// Binds a sealed key to its slot, vault and role.
    fn context(self, vault_id: VaultId, role: &[u8]) -> Vec<u8> {
        let mut context = match self {
            Self::Vault => b"keycove/v1/hello-vault-key".to_vec(),
            Self::Section => b"keycove/v1/hello-section-key".to_vec(),
        };
        context.extend_from_slice(role);
        context.extend_from_slice(vault_id.as_bytes());
        context
    }

    fn path(self) -> std::path::PathBuf {
        dir().join(self.file())
    }

    fn session_path(self) -> std::path::PathBuf {
        dir().join(self.session_file())
    }
}

fn dir() -> std::path::PathBuf {
    #[cfg(all(test, windows))]
    if let Some(dir) = tests::DIR.with(|dir| dir.borrow().clone()) {
        return dir;
    }
    crate::store::profile_dir()
}

/// The kept file, opened.
struct Kept {
    version: u8,
    challenge: Vec<u8>,
    /// Version 2: the Hello key sealed by the vault key. Version 1: the vault key sealed by
    /// the Hello key.
    sealed: Vec<u8>,
}

fn read_kept(slot: Slot) -> Result<Kept, String> {
    let protected = std::fs::read(slot.path()).map_err(|_| crate::hello::say(t("Windows Hello is off")).to_owned())?;
    let file = crate::platform::unprotect(&protected)?;
    let file = file.expose();
    let version = file.first().copied().unwrap_or_default();
    if !matches!(version, OLD_VERSION | FILE_VERSION) || file.len() < 1 + CHALLENGE_LEN {
        return Err(crate::hello::say(t("Windows Hello data is damaged. Unlock with your password and set up Windows Hello again.")).into());
    }
    Ok(Kept { version, challenge: file[1..1 + CHALLENGE_LEN].to_vec(), sealed: file[1 + CHALLENGE_LEN..].to_vec() })
}

fn session_tag(challenge: &[u8]) -> [u8; SESSION_TAG_LEN] {
    let digest = Sha256::digest([b"keycove/v1/hello-session".as_slice(), challenge].concat());
    let mut tag = [0; SESSION_TAG_LEN];
    tag.copy_from_slice(&digest[..SESSION_TAG_LEN]);
    tag
}

/// Writes the session file: the key sealed by the Hello key, readable in this sign-in only.
fn write_session(slot: Slot, hello_key: &Key, key: &Key, vault_id: VaultId, challenge: &[u8]) -> Result<(), String> {
    let sealed = seal_key(hello_key, key, &slot.context(vault_id, b"/session")).map_err(|error| error.to_string())?;
    let mut plain = vec![SESSION_VERSION];
    plain.extend_from_slice(&session_tag(challenge));
    plain.extend_from_slice(&u16::try_from(sealed.len()).map_err(|error| error.to_string())?.to_le_bytes());
    plain.extend_from_slice(&sealed);
    let protected = platform::protect_for_session(plain)?;
    std::fs::write(slot.session_path(), protected).map_err(|error| error.to_string())
}

/// The sealed key in the session file, when it was written in this sign-in.
fn read_session(slot: Slot, challenge: &[u8]) -> Option<Vec<u8>> {
    let protected = std::fs::read(slot.session_path()).ok()?;
    let plain = platform::unprotect_for_session(protected).ok()?;
    let plain = plain.expose();
    let rest = plain.strip_prefix(&[SESSION_VERSION])?.strip_prefix(session_tag(challenge).as_slice())?;
    let (length, rest) = rest.split_at_checked(2)?;
    let length = usize::from(u16::from_le_bytes([length[0], length[1]]));
    rest.get(..length).map(<[u8]>::to_vec)
}

pub fn is_enabled(slot: Slot) -> bool {
    slot.path().exists()
}

/// Whether Hello can open `slot` now: it is on, and the password opened it in this sign-in.
/// A file from before that rule is ready too: its next Hello unlock moves it to the new format.
/// No prompt; reads two small files.
pub fn is_ready(slot: Slot) -> bool {
    read_kept(slot).is_ok_and(|kept| kept.version == OLD_VERSION || read_session(slot, &kept.challenge).is_some())
}

/// Asks for Hello, then stores the Hello key under `key` and makes Hello ready for this sign-in.
pub fn enable(slot: Slot, key: &Key, vault_id: VaultId) -> Result<(), String> {
    let challenge: [u8; CHALLENGE_LEN] = keycove_crypto::random_array().map_err(|error| error.to_string())?;
    let signature = platform::create_and_sign(&slot.credential(), &challenge)?;
    let hello_key = derive_key(signature.expose(), &challenge, "hello").map_err(|error| error.to_string())?;
    write_kept(slot, &hello_key, key, vault_id, &challenge)?;
    write_session(slot, &hello_key, key, vault_id, &challenge)
}

fn write_kept(slot: Slot, hello_key: &Key, key: &Key, vault_id: VaultId, challenge: &[u8]) -> Result<(), String> {
    let sealed = seal_key(key, hello_key, &slot.context(vault_id, b"/kept")).map_err(|error| error.to_string())?;
    let mut file = vec![FILE_VERSION];
    file.extend_from_slice(challenge);
    file.extend_from_slice(&sealed);
    let protected = crate::platform::protect(&file)?;
    std::fs::write(slot.path(), protected).map_err(|error| error.to_string())
}

/// After the password (or a key from elsewhere) opened `slot`: makes Hello ready for the rest of
/// this sign-in. No prompt. Does nothing when Hello is off or already ready.
pub fn arm(slot: Slot, key: &Key, vault_id: VaultId) {
    let Ok(kept) = read_kept(slot) else {
        return;
    };
    // A version 1 file is upgraded the next time Hello opens the vault, which has the Hello key.
    if kept.version != FILE_VERSION || read_session(slot, &kept.challenge).is_some() {
        return;
    }
    if let Ok(hello_key) = open_key(key, &kept.sealed, &slot.context(vault_id, b"/kept")) {
        let _ = write_session(slot, &hello_key, key, vault_id, &kept.challenge);
    }
}

/// Shows the Hello prompt and returns the key. Refuses before the prompt when the password has
/// not opened `slot` in this sign-in.
pub fn unlock(slot: Slot, vault_id: VaultId) -> Result<Key, String> {
    let kept = read_kept(slot)?;
    let session = match kept.version {
        FILE_VERSION => Some(read_session(slot, &kept.challenge).ok_or_else(|| say(t(NEEDS_PASSWORD)).to_owned())?),
        _ => None,
    };
    let signature = platform::sign(&slot.credential(), &kept.challenge)?;
    let hello_key = derive_key(signature.expose(), &kept.challenge, "hello").map_err(|error| error.to_string())?;
    open_with(slot, vault_id, &kept, session, &hello_key)
}

/// The part of [`unlock`] after the prompt.
fn open_with(slot: Slot, vault_id: VaultId, kept: &Kept, session: Option<Vec<u8>>, hello_key: &Key) -> Result<Key, String> {
    let changed = || crate::hello::say(t("Your Windows Hello key has changed. Unlock with your password and set up Windows Hello again.")).to_owned();
    match session {
        Some(sealed) => open_key(hello_key, &sealed, &slot.context(vault_id, b"/session")).map_err(|_| changed()),
        None => {
            // Version 1: the vault key was sealed by the Hello key itself. Move to version 2.
            let key = open_key(hello_key, &kept.sealed, &slot.context(vault_id, b"")).map_err(|_| changed())?;
            write_kept(slot, hello_key, &key, vault_id, &kept.challenge)?;
            write_session(slot, hello_key, &key, vault_id, &kept.challenge)?;
            Ok(key)
        }
    }
}

/// Why Hello waits: shown on the lock screen and wherever Hello is offered.
pub const NEEDS_PASSWORD: &str = "Your computer restarted. Enter your master password first to use Windows Hello again.";

pub fn disable(slot: Slot) {
    let _ = std::fs::remove_file(slot.path());
    let _ = std::fs::remove_file(slot.session_path());
    platform::delete(&slot.credential());
}

/// Deletes the system keys of a profile being removed (its files go with its folder).
pub fn forget_profile(id: &str) {
    for slot in [Slot::Vault, Slot::Section] {
        platform::delete(&slot.credential_of(Some(id)));
    }
}

pub fn available() -> bool {
    platform::available()
}

/// The icon of unlocking this way: a face for Windows Hello, a fingerprint for Touch ID, a shield
/// for the system's own check on Linux.
pub const GLYPH: &str = if cfg!(windows) {
    "Hello"
} else if cfg!(target_os = "macos") {
    "Fingerprint"
} else {
    "ShieldCheck"
};

/// A translated text about Windows Hello, naming what this system has instead: Touch ID on a Mac,
/// the system's authentication on Linux. Called around `t` with the text inside, so the text stays where the
/// translation check finds it. The texts are made once each and kept: there are a few dozen.
pub fn say(text: &'static str) -> &'static str {
    if cfg!(windows) || !text.contains("Windows Hello") {
        return text;
    }
    static MADE: std::sync::Mutex<Vec<(&'static str, &'static str)>> = std::sync::Mutex::new(Vec::new());
    let mut made = MADE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((_, said)) = made.iter().find(|(from, _)| *from == text) {
        return said;
    }
    let turkish = keycove_i18n::current() == keycove_i18n::Lang::Tr;
    // Turkish suffixes follow the last sound: "Windows Hello'yu", "Touch ID'yi", "parmak izini".
    let replaced = if cfg!(target_os = "macos") {
        text.replace("Windows Hello'yu", "Touch ID'yi").replace("Windows Hello", "Touch ID")
    } else if turkish {
        text.replace("Windows Hello'yu", "sistem doğrulamasını").replace("Windows Hello", "sistem doğrulaması")
    } else {
        text.replace("Windows Hello", "system authentication")
    };
    // "system authentication is off" starts a sentence.
    let mut chars = replaced.chars();
    let replaced = match chars.next() {
        Some(first) if first.is_lowercase() => first.to_uppercase().chain(chars).collect(),
        _ => replaced,
    };
    let said: &'static str = replaced.leak();
    made.push((text, said));
    said
}

/// What unlocking this way is called on its own, as a settings title.
pub fn title() -> &'static str {
    if cfg!(windows) {
        "Windows Hello"
    } else if cfg!(target_os = "macos") {
        "Touch ID"
    } else {
        keycove_i18n::t("System authentication")
    }
}

#[cfg(windows)]
mod platform {
    use super::SecretBytes;
    use keycove_i18n::t;
    use windows::Foundation::IAsyncOperation;
    use windows::Security::Credentials::{
        KeyCredential, KeyCredentialCreationOption, KeyCredentialManager, KeyCredentialStatus,
    };
    use windows::Security::Cryptography::CryptographicBuffer;
    use windows::core::{Array, HSTRING, w};

    fn wait<T: windows::core::RuntimeType + 'static>(operation: windows::core::Result<IAsyncOperation<T>>) -> Result<T, String> {
        operation.and_then(|operation| operation.get()).map_err(|error| error.message())
    }

    pub fn available() -> bool {
        wait(KeyCredentialManager::IsSupportedAsync()).unwrap_or(false)
    }

    fn status_error(status: KeyCredentialStatus) -> String {
        match status {
            KeyCredentialStatus::UserCanceled => t("Canceled").into(),
            KeyCredentialStatus::UserPrefersPassword => t("You chose to unlock with your password").into(),
            KeyCredentialStatus::NotFound => crate::hello::say(t("Windows Hello setup not found. Set it up again.")).into(),
            KeyCredentialStatus::SecurityDeviceLocked => t("Your security device is locked. Try again later.").into(),
            _ => crate::hello::say(t("Windows Hello failed")).into(),
        }
    }

    pub fn create_and_sign(name: &str, challenge: &[u8]) -> Result<SecretBytes, String> {
        bring_prompt_forward();
        let created = wait(KeyCredentialManager::RequestCreateAsync(
            &HSTRING::from(name),
            KeyCredentialCreationOption::ReplaceExisting,
        ))?;
        let status = created.Status().map_err(|error| error.message())?;
        if status != KeyCredentialStatus::Success {
            return Err(status_error(status));
        }
        let credential = created.Credential().map_err(|error| error.message())?;
        sign_with(&credential, challenge)
    }

    pub fn sign(name: &str, challenge: &[u8]) -> Result<SecretBytes, String> {
        let opened = wait(KeyCredentialManager::OpenAsync(&HSTRING::from(name)))?;
        let status = opened.Status().map_err(|error| error.message())?;
        if status != KeyCredentialStatus::Success {
            return Err(status_error(status));
        }
        let credential = opened.Credential().map_err(|error| error.message())?;
        bring_prompt_forward();
        sign_with(&credential, challenge)
    }

    fn sign_with(credential: &KeyCredential, challenge: &[u8]) -> Result<SecretBytes, String> {
        let buffer = CryptographicBuffer::CreateFromByteArray(challenge).map_err(|error| error.message())?;
        let signed = wait(credential.RequestSignAsync(&buffer))?;
        let status = signed.Status().map_err(|error| error.message())?;
        if status != KeyCredentialStatus::Success {
            return Err(status_error(status));
        }
        let result = signed.Result().map_err(|error| error.message())?;
        let mut bytes = Array::<u8>::new();
        CryptographicBuffer::CopyToByteArray(&result, &mut bytes).map_err(|error| error.message())?;
        let secret = SecretBytes::from_slice(&bytes);
        // `Array` frees with CoTaskMemFree; wipe it first.
        for byte in bytes.iter_mut() {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        Ok(secret)
    }

    pub fn delete(name: &str) {
        if let Ok(action) = KeyCredentialManager::DeleteAsync(&HSTRING::from(name)) {
            let _ = action.get();
        }
    }

    /// Encrypts `plain` with a key Windows keeps for this sign-in only. Padded to whole blocks:
    /// the reader finds the length inside.
    pub fn protect_for_session(plain: Vec<u8>) -> Result<Vec<u8>, String> {
        use windows::Win32::Security::Cryptography::{
            CRYPTPROTECTMEMORY_BLOCK_SIZE, CRYPTPROTECTMEMORY_SAME_LOGON, CryptProtectMemory,
        };
        let block = CRYPTPROTECTMEMORY_BLOCK_SIZE as usize;
        let mut buffer = SecretBytes::zeroed(plain.len().div_ceil(block) * block);
        buffer.expose_mut()[..plain.len()].copy_from_slice(&plain);
        let mut plain = plain;
        zeroize::Zeroize::zeroize(&mut plain);
        let data = buffer.expose_mut();
        // SAFETY: `data` is a writable buffer of whole blocks, encrypted in place.
        unsafe {
            CryptProtectMemory(data.as_mut_ptr().cast(), data.len() as u32, CRYPTPROTECTMEMORY_SAME_LOGON)
                .map_err(|error| error.message())?;
        }
        Ok(data.to_vec())
    }

    /// The reverse of [`protect_for_session`]. Data from another sign-in decrypts to noise, not
    /// to an error: the caller checks what comes out.
    pub fn unprotect_for_session(data: Vec<u8>) -> Result<SecretBytes, String> {
        use windows::Win32::Security::Cryptography::{
            CRYPTPROTECTMEMORY_BLOCK_SIZE, CRYPTPROTECTMEMORY_SAME_LOGON, CryptUnprotectMemory,
        };
        if data.is_empty() || !data.len().is_multiple_of(CRYPTPROTECTMEMORY_BLOCK_SIZE as usize) {
            return Err(t("damaged").into());
        }
        let mut buffer = SecretBytes::from_slice(&data);
        let plain = buffer.expose_mut();
        // SAFETY: `plain` is a writable buffer of whole blocks, decrypted in place.
        unsafe {
            CryptUnprotectMemory(plain.as_mut_ptr().cast(), plain.len() as u32, CRYPTPROTECTMEMORY_SAME_LOGON)
                .map_err(|error| error.message())?;
        }
        Ok(buffer)
    }

    /// The Hello prompt of a desktop app can open behind its window. Watch for it for a few
    /// seconds and bring it to the front.
    fn bring_prompt_forward() {
        std::thread::spawn(|| {
            use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow};
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                // SAFETY: plain Win32 calls with static strings.
                unsafe {
                    if let Ok(window) = FindWindowW(w!("Credential Dialog Xaml Host"), None)
                        && !window.is_invalid()
                    {
                        let _ = SetForegroundWindow(window);
                        return;
                    }
                }
            }
        });
    }
}

/// Touch ID, with the same files and rules as Windows Hello.
///
/// There is no TPM key to sign with: the secret the Hello key comes from is 32 random bytes in the
/// login keychain, readable only by Keycove, and handed out after macOS confirms the person with
/// Touch ID (or an Apple Watch, or the login password when Touch ID is locked out). The session
/// file is sealed with this Mac's device key bound to the boot session's id, so a restart makes
/// it unreadable and the master password comes first again, as on Windows.
#[cfg(target_os = "macos")]
mod platform {
    use super::SecretBytes;
    use block::ConcreteBlock;
    use keycove_i18n::t;
    use objc::runtime::{BOOL, Object, YES};
    use objc::{class, msg_send, sel, sel_impl};

    #[link(name = "LocalAuthentication", kind = "framework")]
    unsafe extern "C" {}

    const SERVICE: &str = "Keycove Touch ID";
    /// `LAPolicyDeviceOwnerAuthentication`: Touch ID or a watch, the login password as a fallback.
    const POLICY_OWNER: isize = 2;
    /// `LAPolicyDeviceOwnerAuthenticationWithBiometricsOrWatch`.
    const POLICY_BIOMETRICS_OR_WATCH: isize = 4;

    fn can_evaluate(policy: isize) -> bool {
        // SAFETY: a fresh LAContext, released after one query; a nil error pointer is allowed.
        unsafe {
            let context: *mut Object = msg_send![class!(LAContext), new];
            if context.is_null() {
                return false;
            }
            let error: *mut *mut Object = std::ptr::null_mut();
            let ok: BOOL = msg_send![context, canEvaluatePolicy: policy error: error];
            let _: () = msg_send![context, release];
            ok == YES
        }
    }

    /// Touch ID, or a paired Apple Watch, is set up. A debug build can be told to accept the login
    /// password alone (`KEYCOVE_TOUCH_ID_PASSWORD=1`), for Macs and VMs without a sensor.
    pub fn available() -> bool {
        if cfg!(debug_assertions) && std::env::var_os("KEYCOVE_TOUCH_ID_PASSWORD").is_some() {
            return can_evaluate(POLICY_OWNER);
        }
        can_evaluate(POLICY_BIOMETRICS_OR_WATCH)
    }

    /// Shows the system's Touch ID prompt and waits for it.
    fn confirm() -> Result<(), String> {
        let (sender, receiver) = std::sync::mpsc::channel::<Result<(), isize>>();
        let reply = ConcreteBlock::new(move |success: BOOL, error: *mut Object| {
            let result = if success == YES {
                Ok(())
            } else if error.is_null() {
                Err(0)
            } else {
                // SAFETY: an NSError handed to the reply.
                Err(unsafe { msg_send![error, code] })
            };
            let _ = sender.send(result);
        })
        .copy();
        let reason = std::ffi::CString::new(t("unlock your vault")).unwrap_or_default();
        // SAFETY: plain Objective-C calls; the context lives until the reply has come.
        let context: *mut Object = unsafe {
            let context: *mut Object = msg_send![class!(LAContext), new];
            if context.is_null() {
                return Err(t("Touch ID failed").into());
            }
            let reason: *mut Object = msg_send![class!(NSString), stringWithUTF8String: reason.as_ptr()];
            let _: () = msg_send![context, evaluatePolicy: POLICY_OWNER localizedReason: reason reply: &*reply];
            context
        };
        let result = receiver.recv().unwrap_or(Err(0));
        // SAFETY: the context made above, no longer used.
        unsafe {
            let _: () = msg_send![context, release];
        }
        result.map_err(|code| {
            match code {
                // User, system and app cancel.
                -2 | -4 | -9 => t("Canceled"),
                // The person chose the password.
                -3 => t("You chose to unlock with your password"),
                // Locked out after failed tries.
                -8 => t("Touch ID is locked. Unlock your Mac with its password, then try again."),
                // Not available or not enrolled.
                -6 | -7 => t("Touch ID isn’t set up on this Mac. Add a fingerprint in System Settings › Touch ID & Password."),
                _ => t("Touch ID failed"),
            }
            .to_owned()
        })
    }

    fn read_secret(name: &str) -> Result<SecretBytes, String> {
        match crate::keychain::read(SERVICE, name)? {
            Some(bytes) => Ok(SecretBytes::from_slice(&bytes)),
            None => Err(t("Touch ID setup not found. Set it up again.").into()),
        }
    }

    /// Confirms the person, then makes a new secret (replacing any) and returns it.
    pub fn create_and_sign(name: &str, _challenge: &[u8]) -> Result<SecretBytes, String> {
        confirm()?;
        let secret: zeroize::Zeroizing<[u8; 32]> =
            zeroize::Zeroizing::new(keycove_crypto::random_array().map_err(|error| error.to_string())?);
        crate::keychain::write(SERVICE, name, secret.as_slice())?;
        Ok(SecretBytes::from_slice(secret.as_slice()))
    }

    /// Confirms the person, then returns the secret. The same every time, like Hello's signature.
    pub fn sign(name: &str, _challenge: &[u8]) -> Result<SecretBytes, String> {
        // Missing setup shows before the prompt, not after it.
        read_secret(name)?;
        confirm()?;
        read_secret(name)
    }

    pub fn delete(name: &str) {
        crate::keychain::remove(SERVICE, name);
    }

    /// This boot's id: a new one after every restart.
    pub(super) fn boot_session() -> Result<Vec<u8>, String> {
        let mut buffer = [0u8; 64];
        let mut length = buffer.len();
        // SAFETY: a fixed buffer with its length, read by name.
        let status = unsafe {
            libc::sysctlbyname(c"kern.bootsessionuuid".as_ptr(), buffer.as_mut_ptr().cast(), &mut length, std::ptr::null_mut(), 0)
        };
        if status != 0 || length == 0 {
            return Err(t("damaged").into());
        }
        Ok(buffer[..length].to_vec())
    }

    pub fn protect_for_session(plain: Vec<u8>) -> Result<Vec<u8>, String> {
        let plain = zeroize::Zeroizing::new(plain);
        crate::keychain::seal_bound(&plain, &boot_session()?)
    }

    /// Fails after a restart: the boot's id has changed.
    pub fn unprotect_for_session(data: Vec<u8>) -> Result<SecretBytes, String> {
        crate::keychain::open_bound(&data, &boot_session()?)
    }
}

/// Unlock with the system on Linux through polkit, with the same files and rules as Windows Hello.
///
/// The secret the Hello key comes from is 32 random bytes in the desktop's keyring (as the device
/// key is), handed out after polkit's dialog confirms the person: their password, or a finger
/// where the system's PAM takes fingerprints (fprintd). The session
/// file is sealed with the device key bound to this boot's id, so a restart asks for the master
/// password first, as on Windows.
#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    use super::SecretBytes;
    use keycove_i18n::t;
    use std::collections::HashMap;
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::Value;

    const SERVICE: &str = "Keycove system unlock";
    /// Keycove's polkit action, from `assets/linux/dev.xacnio.keycove.policy`.
    const ACTION: &str = "dev.xacnio.keycove.unlock";
    const POLICY: &str = "/usr/share/polkit-1/actions/dev.xacnio.keycove.policy";

    /// Keycove's polkit action is installed, and there is a keyring to keep the secret in.
    pub fn available() -> bool {
        std::path::Path::new(POLICY).exists() && crate::keychain::available()
    }

    /// The system's own authentication dialog: the person's password, or their fingerprint
    /// where the system's sign-in takes one. polkit runs it and tells whether it went through.
    fn confirm() -> Result<(), String> {
        let bus = Connection::system().map_err(|error| error.to_string())?;
        let authority = Proxy::new(
            &bus,
            "org.freedesktop.PolicyKit1",
            "/org/freedesktop/PolicyKit1/Authority",
            "org.freedesktop.PolicyKit1.Authority",
        )
        .map_err(|error| error.to_string())?;
        let name = bus.unique_name().ok_or("no bus name")?.to_string();
        let subject: (&str, HashMap<&str, Value>) = ("system-bus-name", HashMap::from([("name", Value::from(name))]));
        let details: HashMap<&str, &str> = HashMap::new();
        // 1: the dialog may be shown.
        let (authorized, _, _): (bool, bool, HashMap<String, String>) = authority
            .call("CheckAuthorization", &(subject, ACTION, details, 1u32, ""))
            .map_err(|error| error.to_string())?;
        if authorized { Ok(()) } else { Err(t("The system didn’t confirm it was you").into()) }
    }

    fn read_secret(name: &str) -> Result<SecretBytes, String> {
        match crate::keychain::read(SERVICE, name)? {
            Some(bytes) => Ok(SecretBytes::from_slice(&bytes)),
            None => Err(t("System unlock setup not found. Set it up again.").into()),
        }
    }

    pub fn create_and_sign(name: &str, _challenge: &[u8]) -> Result<SecretBytes, String> {
        confirm()?;
        let secret: zeroize::Zeroizing<[u8; 32]> =
            zeroize::Zeroizing::new(keycove_crypto::random_array().map_err(|error| error.to_string())?);
        crate::keychain::write(SERVICE, name, secret.as_slice())?;
        Ok(SecretBytes::from_slice(secret.as_slice()))
    }

    pub fn sign(name: &str, _challenge: &[u8]) -> Result<SecretBytes, String> {
        read_secret(name)?;
        confirm()?;
        read_secret(name)
    }

    pub fn delete(name: &str) {
        crate::keychain::remove(SERVICE, name);
    }

    /// This boot's id: a new one after every restart.
    pub(super) fn boot_session() -> Result<Vec<u8>, String> {
        let id = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").map_err(|error| error.to_string())?;
        Ok(id.trim().as_bytes().to_vec())
    }

    pub fn protect_for_session(plain: Vec<u8>) -> Result<Vec<u8>, String> {
        let plain = zeroize::Zeroizing::new(plain);
        crate::keychain::seal_bound(&plain, &boot_session()?)
    }

    pub fn unprotect_for_session(data: Vec<u8>) -> Result<SecretBytes, String> {
        crate::keychain::open_bound(&data, &boot_session()?)
    }
}

#[cfg(all(test, unix))]
mod unix_tests {
    #[test]
    fn asks_the_system_without_a_prompt() {
        // Either answer is fine (a Mac without a sensor says no); the call must not fail or hang.
        let _ = super::platform::available();
        let boot = super::platform::boot_session().unwrap();
        assert!(boot.len() >= 32, "a UUID string");
        assert_eq!(boot, super::platform::boot_session().unwrap());
    }
}

#[cfg(not(any(windows, unix)))]
mod platform {
    use super::SecretBytes;
    use keycove_i18n::t;

    pub fn available() -> bool {
        false
    }

    pub fn create_and_sign(_: &str, _: &[u8]) -> Result<SecretBytes, String> {
        Err(t("Not supported on this system").into())
    }

    pub fn sign(_: &str, _: &[u8]) -> Result<SecretBytes, String> {
        Err(t("Not supported on this system").into())
    }

    pub fn delete(_: &str) {}

    pub fn protect_for_session(_: Vec<u8>) -> Result<Vec<u8>, String> {
        Err(t("Not supported on this system").into())
    }

    pub fn unprotect_for_session(_: Vec<u8>) -> Result<SecretBytes, String> {
        Err(t("Not supported on this system").into())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        pub static DIR: RefCell<Option<std::path::PathBuf>> = const { RefCell::new(None) };
    }

    /// Points this thread's Hello files at a fresh folder.
    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("keycove-hello-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        DIR.with(|cell| *cell.borrow_mut() = Some(dir.clone()));
        dir
    }

    #[test]
    fn session_encryption_round_trips() {
        let plain = b"twenty bytes of data".to_vec();
        let sealed = platform::protect_for_session(plain.clone()).unwrap();
        assert_eq!(sealed.len() % 16, 0);
        assert_ne!(&sealed[..plain.len()], plain.as_slice());
        let opened = platform::unprotect_for_session(sealed).unwrap();
        assert_eq!(&opened.expose()[..plain.len()], plain.as_slice());
    }

    #[test]
    fn hello_waits_for_the_password_after_a_restart() {
        let dir = scratch("restart");
        let (slot, vault_id) = (Slot::Vault, VaultId::generate().unwrap());
        let (hello_key, key) = (Key::generate().unwrap(), Key::generate().unwrap());
        let challenge = [7u8; CHALLENGE_LEN];
        write_kept(slot, &hello_key, &key, vault_id, &challenge).unwrap();
        assert!(is_enabled(slot) && !is_ready(slot), "no session yet: like right after a restart");

        // The password opened the vault: Hello is ready, and the session file holds the key.
        arm(slot, &key, vault_id);
        assert!(is_ready(slot));
        let kept = read_kept(slot).unwrap();
        let session = read_session(slot, &kept.challenge);
        let opened = open_with(slot, vault_id, &kept, session, &hello_key).unwrap();
        assert_eq!(opened.as_bytes(), key.as_bytes());

        // Another sign-in decrypts the session file to noise; a wrong key does not arm it.
        std::fs::write(slot.session_path(), [0x5a; 96]).unwrap();
        assert!(!is_ready(slot));
        arm(slot, &Key::generate().unwrap(), vault_id);
        assert!(!is_ready(slot));
        assert_eq!(unlock(slot, vault_id).err().as_deref(), Some(NEEDS_PASSWORD), "refused before any prompt");

        // A Hello key that does not match the session is refused.
        arm(slot, &key, vault_id);
        let kept = read_kept(slot).unwrap();
        let session = read_session(slot, &kept.challenge);
        assert!(open_with(slot, vault_id, &kept, session, &Key::generate().unwrap()).is_err());

        disable_files(slot);
        assert!(!is_enabled(slot) && !slot.session_path().exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn old_files_move_to_the_new_format() {
        let dir = scratch("upgrade");
        let (slot, vault_id) = (Slot::Section, VaultId::generate().unwrap());
        let (hello_key, key) = (Key::generate().unwrap(), Key::generate().unwrap());
        let challenge = [9u8; CHALLENGE_LEN];
        let mut file = vec![OLD_VERSION];
        file.extend_from_slice(&challenge);
        file.extend_from_slice(&seal_key(&hello_key, &key, &slot.context(vault_id, b"")).unwrap());
        std::fs::write(slot.path(), crate::platform::protect(&file).unwrap()).unwrap();
        assert!(is_ready(slot), "offered once, to move it");

        let kept = read_kept(slot).unwrap();
        let opened = open_with(slot, vault_id, &kept, None, &hello_key).unwrap();
        assert_eq!(opened.as_bytes(), key.as_bytes());
        assert_eq!(read_kept(slot).unwrap().version, FILE_VERSION);
        assert!(is_ready(slot));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// `disable` without touching the TPM credential.
    fn disable_files(slot: Slot) {
        let _ = std::fs::remove_file(slot.path());
        let _ = std::fs::remove_file(slot.session_path());
    }
}
