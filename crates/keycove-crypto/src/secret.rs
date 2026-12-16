//! Memory for secrets.
//!
//! Every [`SecretBytes`] owns whole pages of its own, so locking and unlocking one secret never
//! touches another's pages. The pages are locked into RAM (never written to the page file or
//! swap) when the OS allows it, and wiped before they are freed. Contents never appear in
//! `Debug` output, and copying requires an explicit [`SecretBytes::try_clone`].
//!
//! This narrows the window in which secrets exist; it cannot stop malware that already runs
//! with the user's rights and reads the process memory directly.

use crate::{Error, Result};
use std::alloc::{Layout, alloc_zeroed, dealloc, handle_alloc_error};
use std::fmt;
use std::ptr::NonNull;
use subtle::ConstantTimeEq;
use zeroize::Zeroize;

pub struct SecretBytes {
    ptr: NonNull<u8>,
    len: usize,
    layout: Layout,
    locked: bool,
}

// SAFETY: SecretBytes uniquely owns its allocation, like Box<[u8]>.
unsafe impl Send for SecretBytes {}
// SAFETY: shared access only hands out `&[u8]`.
unsafe impl Sync for SecretBytes {}

impl SecretBytes {
    /// A zero-filled secret of `len` bytes.
    pub fn zeroed(len: usize) -> Self {
        let page = region::page::size();
        let capacity = len.max(1).div_ceil(page) * page;
        let layout = Layout::from_size_align(capacity, page).expect("page-sized layout");
        // SAFETY: the layout has a non-zero size.
        let raw = unsafe { alloc_zeroed(layout) };
        let ptr = NonNull::new(raw).unwrap_or_else(|| handle_alloc_error(layout));
        // Best effort: the working-set quota can refuse. The secret is still wiped on drop.
        let locked = region::lock(ptr.as_ptr(), capacity)
            .map(std::mem::forget)
            .is_ok();
        Self {
            ptr,
            len,
            layout,
            locked,
        }
    }

    /// Copies `bytes` in. The caller is responsible for wiping its own copy.
    pub fn from_slice(bytes: &[u8]) -> Self {
        let mut secret = Self::zeroed(bytes.len());
        secret.expose_mut().copy_from_slice(bytes);
        secret
    }

    /// Moves `bytes` in and wipes the source.
    pub fn from_vec(mut bytes: Vec<u8>) -> Self {
        let secret = Self::from_slice(&bytes);
        bytes.zeroize();
        secret
    }

    pub fn random(len: usize) -> Result<Self> {
        let mut secret = Self::zeroed(len);
        crate::random_fill(secret.expose_mut())?;
        Ok(secret)
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Whether the pages are locked into RAM.
    pub fn is_locked(&self) -> bool {
        self.locked
    }

    pub fn expose(&self) -> &[u8] {
        // SAFETY: ptr is valid for `len` initialised bytes for the life of self.
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr(), self.len) }
    }

    pub fn expose_mut(&mut self) -> &mut [u8] {
        // SAFETY: as above, and &mut self guarantees exclusivity.
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }

    /// The contents as UTF-8 text, if they are.
    pub fn expose_str(&self) -> Result<&str> {
        std::str::from_utf8(self.expose()).map_err(|_| Error::Malformed)
    }

    /// An independent copy in its own protected pages.
    pub fn try_clone(&self) -> Self {
        Self::from_slice(self.expose())
    }

    /// Shortens the secret, wiping the bytes that are cut off.
    pub fn truncate(&mut self, len: usize) {
        if len < self.len {
            self.expose_mut()[len..].zeroize();
            self.len = len;
        }
    }
}

impl Drop for SecretBytes {
    fn drop(&mut self) {
        let capacity = self.layout.size();
        // SAFETY: the whole allocation is ours; wipe all of it, not only `len`.
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), capacity) }.zeroize();
        if self.locked {
            // SAFETY: exactly the range locked in `zeroed`, owned only by this secret.
            let _ = unsafe { region::unlock(self.ptr.as_ptr(), capacity) };
        }
        // SAFETY: allocated in `zeroed` with this layout.
        unsafe { dealloc(self.ptr.as_ptr(), self.layout) };
    }
}

impl fmt::Debug for SecretBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecretBytes([REDACTED; {}])", self.len)
    }
}

impl PartialEq for SecretBytes {
    /// Constant time in the contents (the length is not secret).
    fn eq(&self, other: &Self) -> bool {
        self.expose().ct_eq(other.expose()).into()
    }
}

impl Eq for SecretBytes {}

/// A 256-bit symmetric key in protected memory.
///
/// On Windows the key also stays encrypted in place (`CryptProtectMemory`, same process) and is
/// decrypted into a short-lived copy only while it is used: a dump or a read of this process's
/// memory from outside finds noise, since the key for that lives in the kernel and works only
/// inside this process.
pub struct Key {
    stored: SecretBytes,
    /// Whether `stored` is encrypted; false where the system cannot do it.
    sealed: bool,
}

impl Key {
    pub const LEN: usize = 32;

    pub fn generate() -> Result<Self> {
        SecretBytes::random(Self::LEN).map(Self::store)
    }

    /// Takes the bytes and wipes `bytes`.
    pub fn from_array(bytes: &mut [u8; Self::LEN]) -> Self {
        let key = Self::store(SecretBytes::from_slice(bytes));
        bytes.zeroize();
        key
    }

    pub fn from_secret(secret: SecretBytes) -> Result<Self> {
        if secret.len() == Self::LEN {
            Ok(Self::store(secret))
        } else {
            Err(Error::Malformed)
        }
    }

    fn store(mut stored: SecretBytes) -> Self {
        let sealed = in_process::protect(stored.expose_mut());
        Self { stored, sealed }
    }

    /// The key, in a copy wiped when it is dropped. Keep it only as long as it is needed.
    pub fn as_bytes(&self) -> KeyBytes {
        let mut copy = self.stored.try_clone();
        if self.sealed {
            in_process::unprotect(copy.expose_mut());
        }
        KeyBytes(copy)
    }

    pub fn try_clone(&self) -> Self {
        Self::store(self.as_bytes().0)
    }
}

/// A key's bytes, decrypted for a moment; wiped on drop.
#[derive(Debug, PartialEq, Eq)]
pub struct KeyBytes(SecretBytes);

impl std::ops::Deref for KeyBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.0.expose()
    }
}

#[cfg(windows)]
mod in_process {
    use windows::Win32::Security::Cryptography::{
        CRYPTPROTECTMEMORY_BLOCK_SIZE, CRYPTPROTECTMEMORY_SAME_PROCESS, CryptProtectMemory, CryptUnprotectMemory,
    };

    /// Encrypts `data` in place for this process only. False if it stayed as it was.
    pub fn protect(data: &mut [u8]) -> bool {
        if data.is_empty() || !data.len().is_multiple_of(CRYPTPROTECTMEMORY_BLOCK_SIZE as usize) {
            return false;
        }
        // SAFETY: `data` is a writable buffer of whole blocks.
        unsafe { CryptProtectMemory(data.as_mut_ptr().cast(), data.len() as u32, CRYPTPROTECTMEMORY_SAME_PROCESS).is_ok() }
    }

    pub fn unprotect(data: &mut [u8]) {
        // SAFETY: as in `protect`; the buffer was encrypted there.
        let decrypted = unsafe {
            CryptUnprotectMemory(data.as_mut_ptr().cast(), data.len() as u32, CRYPTPROTECTMEMORY_SAME_PROCESS)
        };
        // Cannot fail for a buffer `protect` accepted; a wrong key would only fail to open blobs.
        debug_assert!(decrypted.is_ok());
    }
}

#[cfg(not(windows))]
mod in_process {
    pub fn protect(_: &mut [u8]) -> bool {
        false
    }

    pub fn unprotect(_: &mut [u8]) {}
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key([REDACTED])")
    }
}

impl PartialEq for Key {
    /// Constant time in the key bytes.
    fn eq(&self, other: &Self) -> bool {
        self.as_bytes().ct_eq(&other.as_bytes()).into()
    }
}

impl Eq for Key {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_never_shows_contents() {
        let secret = SecretBytes::from_slice(b"hunter2");
        let shown = format!("{secret:?}");
        assert!(!shown.contains("hunter2"));
        assert_eq!(shown, "SecretBytes([REDACTED; 7])");
        assert_eq!(format!("{:?}", Key::generate().unwrap()), "Key([REDACTED])");
    }

    #[test]
    fn each_secret_owns_its_pages() {
        let page = region::page::size();
        let a = SecretBytes::zeroed(10);
        let b = SecretBytes::zeroed(10);
        assert_eq!(a.ptr.as_ptr() as usize % page, 0);
        assert_eq!(b.ptr.as_ptr() as usize % page, 0);
        assert_ne!(a.ptr, b.ptr);
    }

    #[test]
    fn truncate_wipes_the_tail() {
        let mut secret = SecretBytes::from_slice(b"abcdef");
        secret.truncate(2);
        assert_eq!(secret.expose(), b"ab");
        // SAFETY: still within our allocation.
        let tail = unsafe { std::slice::from_raw_parts(secret.ptr.as_ptr().add(2), 4) };
        assert_eq!(tail, &[0, 0, 0, 0]);
    }

    #[test]
    fn empty_secret_is_valid() {
        let secret = SecretBytes::zeroed(0);
        assert!(secret.is_empty());
        assert_eq!(secret.expose(), b"");
    }

    #[test]
    fn equality_compares_contents() {
        assert_eq!(SecretBytes::from_slice(b"abc"), SecretBytes::from_slice(b"abc"));
        assert_ne!(SecretBytes::from_slice(b"abc"), SecretBytes::from_slice(b"abd"));
        assert_ne!(Key::generate().unwrap(), Key::generate().unwrap());
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;

    #[test]
    fn keys_stay_encrypted_in_memory() {
        let mut bytes = [42u8; Key::LEN];
        let key = Key::from_array(&mut bytes);
        assert_eq!(bytes, [0; Key::LEN], "the source is wiped");
        assert_eq!(&*key.as_bytes(), &[42u8; Key::LEN]);
        assert_eq!(&*key.try_clone().as_bytes(), &[42u8; Key::LEN]);
        if cfg!(windows) {
            assert!(key.sealed);
            assert_ne!(key.stored.expose(), &[42u8; Key::LEN], "stored encrypted");
        }
    }
}
