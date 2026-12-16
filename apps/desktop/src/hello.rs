//! Windows Hello unlock.
//!
//! Enabling creates a key pair in the TPM through `KeyCredentialManager`. Windows only uses the
//! private key after the user passes Hello (face, fingerprint or PIN), and it never leaves the
//! chip. Keycove has it sign a random challenge; the signature (RSA PKCS#1 v1.5, so the same
//! every time) goes through HKDF into a key that wraps the vault key. That wrapped key and the
//! challenge are stored with DPAPI in `hello.key`. The protected section has a key and file of its
//! own (`hello-section.key`) that work the same way.
//!
//! Unlocking signs the challenge again, which shows the Hello prompt, and unwraps the vault key.
//! Without the user at the device there is no signature and no key. Turning the feature off, or
//! removing the Hello credential, makes the file useless.
//!
//! Every call here blocks while the system prompt is up: run them off the UI thread.

use keycove_core::VaultId;
use keycove_crypto::{Key, SecretBytes, derive_key};
use keycove_crypto::seal::{open_key, seal_key};

const FILE_VERSION: u8 = 1;
const CHALLENGE_LEN: usize = 32;

/// What a Hello key opens: the vault, or the protected section inside it. Each has its own TPM
/// key and file, so turning one off leaves the other working.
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

    fn credential(self) -> &'static str {
        match self {
            Self::Vault => "Keycove",
            Self::Section => "Keycove-section",
        }
    }

    fn context(self, vault_id: VaultId) -> Vec<u8> {
        let mut context = match self {
            Self::Vault => b"keycove/v1/hello-vault-key".to_vec(),
            Self::Section => b"keycove/v1/hello-section-key".to_vec(),
        };
        context.extend_from_slice(vault_id.as_bytes());
        context
    }

    fn path(self) -> std::path::PathBuf {
        crate::store::data_dir().join(self.file())
    }
}

pub fn is_enabled(slot: Slot) -> bool {
    slot.path().exists()
}

/// Asks for Hello, then stores the key wrapped under the Hello-derived key.
pub fn enable(slot: Slot, key: &Key, vault_id: VaultId) -> Result<(), String> {
    let challenge: [u8; CHALLENGE_LEN] = keycove_crypto::random_array().map_err(|error| error.to_string())?;
    let signature = platform::create_and_sign(slot.credential(), &challenge)?;
    let wrapping = derive_key(signature.expose(), &challenge, "hello").map_err(|error| error.to_string())?;
    let wrapped = seal_key(&wrapping, key, &slot.context(vault_id)).map_err(|error| error.to_string())?;
    let mut file = vec![FILE_VERSION];
    file.extend_from_slice(&challenge);
    file.extend_from_slice(&wrapped);
    let protected = crate::platform::protect(&file)?;
    std::fs::write(slot.path(), protected).map_err(|error| error.to_string())
}

/// Shows the Hello prompt and returns the key.
pub fn unlock(slot: Slot, vault_id: VaultId) -> Result<Key, String> {
    let protected = std::fs::read(slot.path()).map_err(|_| "Windows Hello açık değil".to_owned())?;
    let file = crate::platform::unprotect(&protected)?;
    let file = file.expose();
    if file.first() != Some(&FILE_VERSION) || file.len() < 1 + CHALLENGE_LEN {
        return Err("Windows Hello kaydı bozuk; parolayla aç ve yeniden etkinleştir.".into());
    }
    let challenge = &file[1..1 + CHALLENGE_LEN];
    let signature = platform::sign(slot.credential(), challenge)?;
    let wrapping = derive_key(signature.expose(), challenge, "hello").map_err(|error| error.to_string())?;
    open_key(&wrapping, &file[1 + CHALLENGE_LEN..], &slot.context(vault_id))
        .map_err(|_| "Windows Hello anahtarı değişmiş; parolayla aç ve yeniden etkinleştir.".to_owned())
}

pub fn disable(slot: Slot) {
    let _ = std::fs::remove_file(slot.path());
    platform::delete(slot.credential());
}

pub fn available() -> bool {
    platform::available()
}

#[cfg(windows)]
mod platform {
    use super::SecretBytes;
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
            KeyCredentialStatus::UserCanceled => "İptal edildi".into(),
            KeyCredentialStatus::UserPrefersPassword => "Parolayla açmayı seçtin".into(),
            KeyCredentialStatus::NotFound => "Windows Hello kaydı bulunamadı; yeniden etkinleştir.".into(),
            KeyCredentialStatus::SecurityDeviceLocked => "Güvenlik cihazı kilitli; biraz sonra dene.".into(),
            _ => "Windows Hello başarısız oldu".into(),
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

#[cfg(not(windows))]
mod platform {
    use super::SecretBytes;

    pub fn available() -> bool {
        false
    }

    pub fn create_and_sign(_: &str, _: &[u8]) -> Result<SecretBytes, String> {
        Err("Bu sistemde desteklenmiyor".into())
    }

    pub fn sign(_: &str, _: &[u8]) -> Result<SecretBytes, String> {
        Err("Bu sistemde desteklenmiyor".into())
    }

    pub fn delete(_: &str) {}
}
