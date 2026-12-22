// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Windows Hello unlock (Touch ID and polkit at the end; Touch ID's key opens only after Touch ID). A TPM key signs a random challenge;
//! the deterministic PKCS#1 v1.5 signature goes through HKDF into the Hello key. `hello.key`
//! keeps it sealed by the vault key; `hello.session` (CryptProtectMemory SAME_LOGON) keeps the
//! vault key sealed by it, so the password is needed once per sign-in. Linux keeps the vault key in
//! this process only. Signing blocks the caller.

// Linux uses only the parts that say it is on.
#![cfg_attr(all(unix, not(target_os = "macos")), allow(dead_code))]

use keycove_i18n::t;
use keycove_core::VaultId;
#[cfg(not(all(unix, not(target_os = "macos"))))]
use keycove_crypto::derive_key;
#[cfg(not(all(unix, not(target_os = "macos"))))]
use keycove_crypto::seal::open_key;
use keycove_crypto::seal::seal_key;
#[cfg(not(all(unix, not(target_os = "macos"))))]
use keycove_crypto::SecretBytes;
use keycove_crypto::Key;
use sha2::{Digest, Sha256};

/// Version 1 sealed the vault key with the Hello key, valid across restarts.
const OLD_VERSION: u8 = 1;
const FILE_VERSION: u8 = 2;
const SESSION_VERSION: u8 = 1;
const CHALLENGE_LEN: usize = 32;
/// Challenge hash prefix: another session decrypts it to noise, caught before the prompt.
const SESSION_TAG_LEN: usize = 16;

/// Separate TPM key and files per slot, so disabling one leaves the other.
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

    /// The first profile keeps its original names; others carry their id.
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

struct Kept {
    version: u8,
    challenge: Vec<u8>,
    /// v2: Hello key sealed by the vault key. v1: vault key sealed by the Hello key.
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

/// The key sealed by the Hello key, readable in this sign-in only.
#[cfg(not(all(unix, not(target_os = "macos"))))]
fn write_session(slot: Slot, hello_key: &Key, key: &Key, vault_id: VaultId, challenge: &[u8]) -> Result<(), String> {
    let sealed = seal_key(hello_key, key, &slot.context(vault_id, b"/session")).map_err(|error| error.to_string())?;
    let mut plain = vec![SESSION_VERSION];
    plain.extend_from_slice(&session_tag(challenge));
    plain.extend_from_slice(&u16::try_from(sealed.len()).map_err(|error| error.to_string())?.to_le_bytes());
    plain.extend_from_slice(&sealed);
    let protected = platform::protect_for_session(plain)?;
    std::fs::write(slot.session_path(), protected).map_err(|error| error.to_string())
}

/// `None` unless written in this sign-in.
#[cfg(not(all(unix, not(target_os = "macos"))))]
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

/// Linux has no keyring item that only one program can read, nor one bound to polkit's answer. The key
/// waits in this process instead, until it quits: unlocking after that takes the password.
#[cfg(all(unix, not(target_os = "macos")))]
mod held {
    use super::{Key, Slot, VaultId};
    use std::sync::Mutex;

    static KEYS: Mutex<Vec<(String, VaultId, Key)>> = Mutex::new(Vec::new());

    fn with<T>(run: impl FnOnce(&mut Vec<(String, VaultId, Key)>) -> T) -> T {
        run(&mut KEYS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
    }

    pub fn put(slot: Slot, vault_id: VaultId, key: &Key) {
        let name = slot.credential();
        with(|keys| {
            keys.retain(|(kept, ..)| *kept != name);
            keys.push((name, vault_id, key.try_clone()));
        });
    }

    pub fn get(slot: Slot, vault_id: Option<VaultId>) -> Option<Key> {
        let name = slot.credential();
        with(|keys| {
            keys.iter().find(|(kept, id, _)| *kept == name && vault_id.is_none_or(|wanted| wanted == *id)).map(|(.., key)| key.try_clone())
        })
    }

    pub fn forget(name: &str) {
        with(|keys| keys.retain(|(kept, ..)| kept != name));
    }
}

/// On, and the password opened it this sign-in (v1 files count as ready). No prompt.
pub fn is_ready(slot: Slot) -> bool {
    #[cfg(all(unix, not(target_os = "macos")))]
    return is_enabled(slot) && held::get(slot, None).is_some();
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    read_kept(slot).is_ok_and(|kept| kept.version == OLD_VERSION || read_session(slot, &kept.challenge).is_some())
}

/// Prompts for Hello.
pub fn enable(slot: Slot, key: &Key, vault_id: VaultId) -> Result<(), String> {
    let challenge: [u8; CHALLENGE_LEN] = keycove_crypto::random_array().map_err(|error| error.to_string())?;
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        platform::confirm()?;
        // The file only says it is on; nothing on disk opens the vault.
        write_kept(slot, &Key::generate().map_err(|error| error.to_string())?, key, vault_id, &challenge)?;
        held::put(slot, vault_id, key);
        return Ok(());
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        let signature = platform::create_and_sign(&slot.credential(), &challenge)?;
        let hello_key = derive_key(signature.expose(), &challenge, "hello").map_err(|error| error.to_string())?;
        write_kept(slot, &hello_key, key, vault_id, &challenge)?;
        write_session(slot, &hello_key, key, vault_id, &challenge)
    }
}

fn write_kept(slot: Slot, hello_key: &Key, key: &Key, vault_id: VaultId, challenge: &[u8]) -> Result<(), String> {
    let sealed = seal_key(key, hello_key, &slot.context(vault_id, b"/kept")).map_err(|error| error.to_string())?;
    let mut file = vec![FILE_VERSION];
    file.extend_from_slice(challenge);
    file.extend_from_slice(&sealed);
    let protected = crate::platform::protect(&file)?;
    std::fs::write(slot.path(), protected).map_err(|error| error.to_string())
}

/// After the password opened `slot`: readies Hello for this sign-in. No prompt; no-op if off.
pub fn arm(slot: Slot, key: &Key, vault_id: VaultId) {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if is_enabled(slot) {
            held::put(slot, vault_id, key);
            // Older versions kept enough on the computer to open the vault without polkit.
            if slot.session_path().exists() {
                platform::delete(&slot.credential());
                let _ = std::fs::remove_file(slot.session_path());
            }
        }
        return;
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        let Ok(kept) = read_kept(slot) else {
            return;
        };
        // A v1 file is upgraded on the next Hello unlock, which has the Hello key.
        if kept.version != FILE_VERSION || read_session(slot, &kept.challenge).is_some() {
            return;
        }
        if let Ok(hello_key) = open_key(key, &kept.sealed, &slot.context(vault_id, b"/kept")) {
            let _ = write_session(slot, &hello_key, key, vault_id, &kept.challenge);
        }
    }
}

/// Refuses before the prompt if the password hasn't opened `slot` this sign-in.
pub fn unlock(slot: Slot, vault_id: VaultId) -> Result<Key, String> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let key = held::get(slot, Some(vault_id)).ok_or_else(|| say(t(NEEDS_PASSWORD)).to_owned())?;
        platform::confirm()?;
        return Ok(key);
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        let kept = read_kept(slot)?;
        let session = match kept.version {
            FILE_VERSION => Some(read_session(slot, &kept.challenge).ok_or_else(|| say(t(NEEDS_PASSWORD)).to_owned())?),
            _ => None,
        };
        let signature = platform::sign(&slot.credential(), &kept.challenge)?;
        let hello_key = derive_key(signature.expose(), &kept.challenge, "hello").map_err(|error| error.to_string())?;
        open_with(slot, vault_id, &kept, session, &hello_key)
    }
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn open_with(slot: Slot, vault_id: VaultId, kept: &Kept, session: Option<Vec<u8>>, hello_key: &Key) -> Result<Key, String> {
    let changed = || crate::hello::say(t("Your Windows Hello key has changed. Unlock with your password and set up Windows Hello again.")).to_owned();
    match session {
        Some(sealed) => open_key(hello_key, &sealed, &slot.context(vault_id, b"/session")).map_err(|_| changed()),
        None => {
            // v1: migrate to v2.
            let key = open_key(hello_key, &kept.sealed, &slot.context(vault_id, b"")).map_err(|_| changed())?;
            write_kept(slot, hello_key, &key, vault_id, &kept.challenge)?;
            write_session(slot, hello_key, &key, vault_id, &kept.challenge)?;
            Ok(key)
        }
    }
}

pub const NEEDS_PASSWORD: &str = if cfg!(target_os = "linux") {
    "Keycove was restarted. Enter your master password first to use Windows Hello again."
} else {
    "Your computer restarted. Enter your master password first to use Windows Hello again."
};

pub fn disable(slot: Slot) {
    let _ = std::fs::remove_file(slot.path());
    let _ = std::fs::remove_file(slot.session_path());
    #[cfg(all(unix, not(target_os = "macos")))]
    held::forget(&slot.credential());
    platform::delete(&slot.credential());
}

/// Its files go with its folder.
pub fn forget_profile(id: &str) {
    for slot in [Slot::Vault, Slot::Section] {
        #[cfg(all(unix, not(target_os = "macos")))]
        held::forget(&slot.credential_of(Some(id)));
        platform::delete(&slot.credential_of(Some(id)));
    }
}

pub fn available() -> bool {
    platform::available()
}

/// Face for Hello, fingerprint for Touch ID, shield for polkit.
pub const GLYPH: &str = if cfg!(windows) {
    "Hello"
} else if cfg!(target_os = "macos") {
    "Fingerprint"
} else {
    "ShieldCheck"
};

/// Swaps in the platform's name (Touch ID, system authentication). Wraps `t` so the i18n check
/// finds the text. Cached: a few dozen strings.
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
    // Turkish suffixes follow the last sound ("Hello'yu", "Touch ID'yi").
    let replaced = if cfg!(target_os = "macos") && !mac_password() {
        text.replace("Windows Hello'yu", "Touch ID'yi").replace("Windows Hello", "Touch ID")
    } else if cfg!(target_os = "macos") && turkish {
        text.replace("Windows Hello'yu", "Mac parolasını").replace("Windows Hello", "Mac parolası")
    } else if cfg!(target_os = "macos") {
        text.replace("Windows Hello", "Mac password")
    } else if turkish {
        text.replace("Windows Hello'yu", "sistem doğrulamasını").replace("Windows Hello", "sistem doğrulaması")
    } else {
        text.replace("Windows Hello", "system authentication")
    };
    // Starts a sentence.
    let mut chars = replaced.chars();
    let replaced = match chars.next() {
        Some(first) if first.is_lowercase() => first.to_uppercase().chain(chars).collect(),
        _ => replaced,
    };
    let said: &'static str = replaced.leak();
    made.push((text, said));
    said
}

/// macOS without Touch ID or a watch: the login password stands in for it.
pub fn mac_password() -> bool {
    #[cfg(target_os = "macos")]
    return !platform::sensor();
    #[cfg(not(target_os = "macos"))]
    false
}

/// Settings title.
pub fn title() -> &'static str {
    if cfg!(windows) {
        "Windows Hello"
    } else if mac_password() {
        keycove_i18n::t("Mac password")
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

    /// Key valid for this sign-in only. Padded to whole blocks; the length is stored inside.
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

    /// Data from another sign-in decrypts to noise, not an error: the caller validates it.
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

    /// A desktop app's Hello prompt can open behind its window: bring it forward for a few seconds.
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

/// Touch ID. The secret is 32 random bytes in the data protection keychain under a biometry access
/// control: the system releases it only after Touch ID (or a paired watch) on this Mac, with the
/// fingers enrolled when it was set up. A build without a team can't use that keychain and keeps the
/// secret in the login keychain behind a LocalAuthentication prompt instead, with a digest of the
/// fingers enrolled then: others don't pass. One set up that way moves over at its next use. The session file is sealed with the
/// device key bound to the boot session id, so a reboot requires the master password.
#[cfg(target_os = "macos")]
mod platform {
    use super::SecretBytes;
    use crate::keychain::biometric::{self, Problem};
    use block::ConcreteBlock;
    use keycove_i18n::t;
    use objc::runtime::{BOOL, Object, YES};
    use objc::{class, msg_send, sel, sel_impl};

    #[link(name = "LocalAuthentication", kind = "framework")]
    unsafe extern "C" {}

    /// Login keychain, behind the prompt only: older builds and unsigned local ones.
    const SERVICE: &str = "Keycove Touch ID";
    /// Data protection keychain, opened by Touch ID itself.
    const BOUND_SERVICE: &str = "Keycove Touch ID key";
    /// Touch ID or watch, login password as fallback.
    const POLICY_OWNER: isize = 2;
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

    /// Touch ID or a paired watch. Checked once a run: names and texts follow it.
    pub fn sensor() -> bool {
        static SENSOR: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *SENSOR.get_or_init(|| {
            !(cfg!(debug_assertions) && std::env::var_os("KEYCOVE_TOUCH_ID_PASSWORD").is_some())
                && can_evaluate(POLICY_BIOMETRICS_OR_WATCH)
        })
    }

    /// A Mac without Touch ID (or a watch) unlocks with its login password instead. Debug builds
    /// force that with `KEYCOVE_TOUCH_ID_PASSWORD=1`.
    fn password_allowed() -> bool {
        !sensor()
    }

    pub fn available() -> bool {
        if password_allowed() {
            return can_evaluate(POLICY_OWNER);
        }
        can_evaluate(POLICY_BIOMETRICS_OR_WATCH)
    }

    /// Asks for the finger (the login password only without a sensor). A digest of the fingers enrolled.
    fn confirm() -> Result<[u8; 32], String> {
        let policy = if password_allowed() { POLICY_OWNER } else { POLICY_BIOMETRICS_OR_WATCH };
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
            let _: () = msg_send![context, evaluatePolicy: policy localizedReason: reason reply: &*reply];
            context
        };
        let result = receiver.recv().unwrap_or(Err(0));
        // SAFETY: the context made above; NSData or nil (without a sensor), copied before the release.
        let enrolled: [u8; 32] = unsafe {
            let state: *mut Object = msg_send![context, evaluatedPolicyDomainState];
            let mut bytes: &[u8] = &[];
            if !state.is_null() {
                let length: usize = msg_send![state, length];
                let start: *const u8 = msg_send![state, bytes];
                if !start.is_null() {
                    bytes = std::slice::from_raw_parts(start, length);
                }
            }
            <sha2::Sha256 as sha2::Digest>::digest(bytes).into()
        };
        // SAFETY: the context made above, no longer used.
        unsafe {
            let _: () = msg_send![context, release];
        }
        result.map(|()| enrolled).map_err(|code| {
            match code {
                // User, system and app cancel.
                -2 | -4 | -9 => t("Canceled"),
                -3 => t("You chose to unlock with your password"),
                -8 => t("Touch ID is locked. Unlock your Mac with its password, then try again."),
                // Not available or not enrolled.
                -6 | -7 => t("Touch ID isn’t set up on this Mac. Add a fingerprint in System Settings › Touch ID & Password."),
                _ => t("Touch ID failed"),
            }
            .to_owned()
        })
    }

    const SECRET_LEN: usize = 32;

    /// The secret, then the digest of the fingers it was kept for.
    fn read_kept(name: &str) -> Result<SecretBytes, String> {
        match crate::keychain::read(SERVICE, name)? {
            Some(bytes) => Ok(SecretBytes::from_slice(&bytes)),
            None => Err(t("Touch ID setup not found. Set it up again.").into()),
        }
    }

    fn said(problem: Problem) -> String {
        match problem {
            Problem::Canceled => t("Canceled").to_owned(),
            Problem::NotFound => t("Touch ID setup not found. Set it up again.").to_owned(),
            Problem::Failed | Problem::Unsigned => t("Touch ID failed").to_owned(),
            Problem::Other(error) => error,
        }
    }

    /// Under Touch ID's own lock when the build may use it; otherwise behind the prompt.
    fn keep(name: &str, secret: &[u8], enrolled: &[u8; 32]) -> Result<(), String> {
        match biometric::write(BOUND_SERVICE, name, secret, password_allowed()) {
            Ok(()) => {
                crate::keychain::remove(SERVICE, name);
                Ok(())
            }
            Err(Problem::Unsigned) => {
                let kept = zeroize::Zeroizing::new([secret, enrolled].concat());
                crate::keychain::write(SERVICE, name, &kept)
            }
            Err(problem) => Err(said(problem)),
        }
    }

    /// Replaces any existing secret.
    pub fn create_and_sign(name: &str, _challenge: &[u8]) -> Result<SecretBytes, String> {
        let enrolled = confirm()?;
        let secret: zeroize::Zeroizing<[u8; SECRET_LEN]> =
            zeroize::Zeroizing::new(keycove_crypto::random_array().map_err(|error| error.to_string())?);
        keep(name, secret.as_slice(), &enrolled)?;
        Ok(SecretBytes::from_slice(secret.as_slice()))
    }

    /// Same every time, like Hello's signature.
    pub fn sign(name: &str, _challenge: &[u8]) -> Result<SecretBytes, String> {
        match biometric::read(BOUND_SERVICE, name, t("unlock your vault")) {
            Ok(secret) => Ok(SecretBytes::from_slice(&secret)),
            // Set up behind the prompt (older or unsigned build): confirm, then move it under Touch ID.
            Err(Problem::NotFound | Problem::Unsigned) => {
                // Missing setup shows before the prompt.
                read_kept(name)?;
                let enrolled = confirm()?;
                let kept = read_kept(name)?;
                let same = kept.expose().get(SECRET_LEN..) == Some(enrolled.as_slice());
                if !same && !password_allowed() {
                    delete(name);
                    return Err(t("The fingerprints on this Mac changed. Unlock with your password and set up Touch ID again.").into());
                }
                let secret = SecretBytes::from_slice(kept.expose().get(..SECRET_LEN).ok_or(t("damaged"))?);
                let _ = keep(name, secret.expose(), &enrolled);
                Ok(secret)
            }
            Err(problem) => Err(said(problem)),
        }
    }

    pub fn delete(name: &str) {
        biometric::remove(BOUND_SERVICE, name);
        crate::keychain::remove(SERVICE, name);
    }

    /// Changes on every boot and every sign-in to the Mac.
    fn login_session() -> Result<Vec<u8>, String> {
        #[link(name = "Security", kind = "framework")]
        unsafe extern "C" {
            fn SecuritySessionGetInfo(session: u32, id: *mut u32, attributes: *mut u32) -> i32;
        }
        const CALLER: u32 = u32::MAX;
        let (mut id, mut attributes) = (0, 0);
        // SAFETY: both are written by the call.
        if unsafe { SecuritySessionGetInfo(CALLER, &mut id, &mut attributes) } != 0 {
            return Err(t("damaged").into());
        }
        let mut session = boot_session()?;
        session.extend_from_slice(&id.to_le_bytes());
        Ok(session)
    }

    /// Changes on every boot.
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
        crate::keychain::seal_bound(&plain, &login_session()?)
    }

    /// Fails after a reboot or a sign-out: the session changed.
    pub fn unprotect_for_session(data: Vec<u8>) -> Result<SecretBytes, String> {
        crate::keychain::open_bound(&data, &login_session()?)
    }
}

/// polkit unlock: its dialog (password, or fingerprint via PAM) comes before the key [`held`] in this
/// process is used again.
#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    use keycove_i18n::t;
    use std::collections::HashMap;
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::Value;

    /// Keyring items of older versions.
    const SERVICE: &str = "Keycove system unlock";
    /// From `assets/linux/dev.xacnio.keycove.policy`.
    const ACTION: &str = "dev.xacnio.keycove.unlock";
    const POLICY: &str = "/usr/share/polkit-1/actions/dev.xacnio.keycove.policy";

    /// Needs the polkit action installed and a keyring.
    pub fn available() -> bool {
        std::path::Path::new(POLICY).exists() && crate::keychain::available()
    }

    pub fn confirm() -> Result<(), String> {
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

    pub fn delete(name: &str) {
        crate::keychain::remove(SERVICE, name);
    }
}

#[cfg(all(test, unix))]
mod unix_tests {
    #[test]
    fn asks_the_system_without_a_prompt() {
        // Either answer is fine; the call must not fail or hang.
        let _ = super::platform::available();
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn the_key_waits_in_memory_for_its_vault() {
        use super::{Key, Slot, VaultId, held};
        let (vault, other) = (VaultId::from_bytes([1; 16]), VaultId::from_bytes([2; 16]));
        assert!(held::get(Slot::Section, None).is_none());
        let key = Key::generate().unwrap();
        held::put(Slot::Section, vault, &key);
        assert!(held::get(Slot::Section, Some(vault)).is_some());
        assert!(held::get(Slot::Section, Some(other)).is_none());
        held::forget(&Slot::Section.credential());
        assert!(held::get(Slot::Section, Some(vault)).is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_boot_has_an_id() {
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

        arm(slot, &key, vault_id);
        assert!(is_ready(slot));
        let kept = read_kept(slot).unwrap();
        let session = read_session(slot, &kept.challenge);
        let opened = open_with(slot, vault_id, &kept, session, &hello_key).unwrap();
        assert_eq!(opened.as_bytes(), key.as_bytes());

        // Another sign-in decrypts to noise; a wrong key does not arm.
        std::fs::write(slot.session_path(), [0x5a; 96]).unwrap();
        assert!(!is_ready(slot));
        arm(slot, &Key::generate().unwrap(), vault_id);
        assert!(!is_ready(slot));
        assert_eq!(unlock(slot, vault_id).err().as_deref(), Some(NEEDS_PASSWORD), "refused before any prompt");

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

    /// Without touching the TPM credential.
    fn disable_files(slot: Slot) {
        let _ = std::fs::remove_file(slot.path());
        let _ = std::fs::remove_file(slot.session_path());
    }
}
