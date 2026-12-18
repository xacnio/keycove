//! Turning the master password and Secret Key into the Account Unlock Key (AUK).
//!
//! ```text
//! password  --NFKD--> Argon2id(salt, params) --------------------\
//!                                                                 HKDF-SHA-512 --> AUK
//! Secret Key --HKDF-SHA-512(salt, "keycove/v1/secret-key")------/
//! ```
//!
//! The AUK only wraps the vault's random keys; it never encrypts items directly, so changing
//! the password re-wraps one key instead of re-encrypting the vault.

use crate::{AccountSecretKey, Error, Key, Result, SecretBytes};
use argon2::{Algorithm, Argon2, Params, Version};
use hkdf::Hkdf;
use sha2::Sha512;
use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

pub const SALT_LEN: usize = 32;

const SECRET_KEY_INFO: &[u8] = b"keycove/v1/secret-key";
const UNLOCK_KEY_INFO: &[u8] = b"keycove/v1/account-unlock-key";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KdfParams {
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
}

impl KdfParams {
    /// 128 MiB, 3 passes, 4 lanes. The memory is the real cost to an attacker; the time is tens of
    /// milliseconds on a fast desktop and up to a second on a phone that must derive the same key.
    pub const RECOMMENDED: Self = Self {
        memory_kib: 128 * 1024,
        iterations: 3,
        parallelism: 4,
    };

    /// 256 MiB for a vault that is worth more to attack. Every device that unlocks the vault derives
    /// the same key, so a phone must have the memory for it.
    pub const STRONG: Self = Self {
        memory_kib: 256 * 1024,
        iterations: 4,
        parallelism: 4,
    };

    /// 512 MiB of memory on every device that unlocks the vault: for a vault worth a sustained,
    /// well-funded attack. Many phones cannot spare this much.
    pub const MAX_COST: Self = Self {
        memory_kib: 512 * 1024,
        iterations: 6,
        parallelism: 4,
    };

    /// Stored parameters below this are refused, so a tampered vault header cannot quietly
    /// weaken the next password change.
    pub const MINIMUM: Self = Self {
        memory_kib: 64 * 1024,
        iterations: 2,
        parallelism: 1,
    };

    /// Upper bounds keep a hostile header from exhausting memory or time.
    pub const MAXIMUM: Self = Self {
        memory_kib: 4 * 1024 * 1024,
        iterations: 64,
        parallelism: 16,
    };

    pub fn validate(&self) -> Result<()> {
        let within = |value: u32, min: u32, max: u32| (min..=max).contains(&value);
        let ok = within(self.memory_kib, Self::MINIMUM.memory_kib, Self::MAXIMUM.memory_kib)
            && within(self.iterations, Self::MINIMUM.iterations, Self::MAXIMUM.iterations)
            && within(self.parallelism, Self::MINIMUM.parallelism, Self::MAXIMUM.parallelism);
        ok.then_some(()).ok_or(Error::KdfParams)
    }
}

/// Derives the Account Unlock Key from the password and the Secret Key. With
/// [`KdfParams::RECOMMENDED`] this is tens of milliseconds on a fast desktop and up to about a
/// second on a phone; call it off the UI thread.
pub fn derive_unlock_key(
    password: &SecretBytes,
    secret_key: &AccountSecretKey,
    salt: &[u8; SALT_LEN],
    params: KdfParams,
) -> Result<Key> {
    derive_unlock_key_opt(password, Some(secret_key), salt, params)
}

/// Derives the Account Unlock Key. With a Secret Key the file cannot be attacked by guessing the
/// password alone (its 128 bits join the key). A password-only vault (`secret_key` is `None`) drops
/// that second secret: the master password is then the only thing between an attacker who holds the
/// file and its contents, so its strength is all that protects it.
pub fn derive_unlock_key_opt(
    password: &SecretBytes,
    secret_key: Option<&AccountSecretKey>,
    salt: &[u8; SALT_LEN],
    params: KdfParams,
) -> Result<Key> {
    params.validate()?;
    let normalized = normalize(password)?;

    let argon = Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(
            params.memory_kib,
            params.iterations,
            params.parallelism,
            Some(Key::LEN),
        )
        .map_err(|_| Error::KdfParams)?,
    );
    // With a Secret Key the input keying material is the stretched password followed by a key
    // derived from the Secret Key; without one it is the stretched password alone. The two can
    // never collide: a vault is one kind or the other, and the lengths differ.
    let mut ikm = SecretBytes::zeroed(if secret_key.is_some() { Key::LEN * 2 } else { Key::LEN });
    argon
        .hash_password_into(normalized.expose(), salt, &mut ikm.expose_mut()[..Key::LEN])
        .map_err(|_| Error::Kdf)?;
    if let Some(secret_key) = secret_key {
        Hkdf::<Sha512>::new(Some(salt), secret_key.as_bytes())
            .expand(SECRET_KEY_INFO, &mut ikm.expose_mut()[Key::LEN..])
            .map_err(|_| Error::Kdf)?;
    }

    let mut unlock = SecretBytes::zeroed(Key::LEN);
    Hkdf::<Sha512>::new(Some(salt), ikm.expose())
        .expand(UNLOCK_KEY_INFO, unlock.expose_mut())
        .map_err(|_| Error::Kdf)?;
    Key::from_secret(unlock)
}

/// NFKD, so the same password typed on a phone and on Windows gives the same key. Written
/// straight into protected memory, sized up front so no reallocation leaves a copy behind.
fn normalize(password: &SecretBytes) -> Result<SecretBytes> {
    let text = password.expose_str()?;
    let len: usize = text.nfkd().map(char::len_utf8).sum();
    let mut out = SecretBytes::zeroed(len);
    let mut at = 0;
    let mut scratch = Zeroizing::new([0u8; 4]);
    for c in text.nfkd() {
        let encoded = c.encode_utf8(&mut scratch[..]);
        out.expose_mut()[at..at + encoded.len()].copy_from_slice(encoded.as_bytes());
        at += encoded.len();
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimum-cost parameters keep the tests fast; production never accepts less.
    const FAST: KdfParams = KdfParams::MINIMUM;

    fn secret_key(byte: u8) -> AccountSecretKey {
        AccountSecretKey::from_bytes(&[byte; 16])
    }

    #[test]
    fn same_inputs_same_key() {
        let password = SecretBytes::from_slice(b"correct horse");
        let salt = [7u8; SALT_LEN];
        let a = derive_unlock_key(&password, &secret_key(1), &salt, FAST).unwrap();
        let b = derive_unlock_key(&password, &secret_key(1), &salt, FAST).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn every_input_matters() {
        let password = SecretBytes::from_slice(b"correct horse");
        let salt = [7u8; SALT_LEN];
        let base = derive_unlock_key(&password, &secret_key(1), &salt, FAST).unwrap();
        let other_password = SecretBytes::from_slice(b"correct horsE");
        assert_ne!(base, derive_unlock_key(&other_password, &secret_key(1), &salt, FAST).unwrap());
        assert_ne!(base, derive_unlock_key(&password, &secret_key(2), &salt, FAST).unwrap());
        assert_ne!(base, derive_unlock_key(&password, &secret_key(1), &[8u8; SALT_LEN], FAST).unwrap());
        let slower = KdfParams { iterations: 3, ..FAST };
        assert_ne!(base, derive_unlock_key(&password, &secret_key(1), &salt, slower).unwrap());
    }

    #[test]
    fn password_only_derives_without_a_secret_key_and_differs_from_the_two_secret_key() {
        let password = SecretBytes::from_slice(b"correct horse battery staple");
        let salt = [5u8; SALT_LEN];
        let a = derive_unlock_key_opt(&password, None, &salt, FAST).unwrap();
        let b = derive_unlock_key_opt(&password, None, &salt, FAST).unwrap();
        assert_eq!(a, b, "password-only derivation must be stable");
        // Same password, now with a Secret Key, yields a different key: the two kinds never collide.
        let with_key = derive_unlock_key_opt(&password, Some(&secret_key(1)), &salt, FAST).unwrap();
        assert_ne!(a, with_key);
        // A different password still matters without a Secret Key.
        let other = derive_unlock_key_opt(&SecretBytes::from_slice(b"different"), None, &salt, FAST).unwrap();
        assert_ne!(a, other);
    }

    #[test]
    fn unicode_forms_agree() {
        // "ş" precomposed (U+015F) and decomposed (s + U+0327).
        let composed = SecretBytes::from_slice("parola\u{015F}".as_bytes());
        let decomposed = SecretBytes::from_slice("parolas\u{0327}".as_bytes());
        let salt = [1u8; SALT_LEN];
        assert_eq!(
            derive_unlock_key(&composed, &secret_key(3), &salt, FAST).unwrap(),
            derive_unlock_key(&decomposed, &secret_key(3), &salt, FAST).unwrap()
        );
    }

    #[test]
    fn refuses_weak_or_hostile_parameters() {
        let password = SecretBytes::from_slice(b"x");
        let salt = [0u8; SALT_LEN];
        for params in [
            KdfParams { memory_kib: 1024, ..FAST },
            KdfParams { iterations: 1, ..FAST },
            KdfParams { memory_kib: u32::MAX, ..FAST },
            KdfParams { parallelism: 0, ..FAST },
        ] {
            assert_eq!(
                derive_unlock_key(&password, &secret_key(0), &salt, params).unwrap_err(),
                Error::KdfParams
            );
        }
        KdfParams::RECOMMENDED.validate().unwrap();
    }

    /// `cargo test -p keycove-crypto --release -- --ignored --nocapture recommended_cost`
    #[test]
    #[ignore = "timing only"]
    fn recommended_cost() {
        let password = SecretBytes::from_slice(b"timing");
        let started = std::time::Instant::now();
        derive_unlock_key(&password, &secret_key(0), &[0u8; SALT_LEN], KdfParams::RECOMMENDED)
            .unwrap();
        println!("RECOMMENDED unlock took {:?}", started.elapsed());
    }

    #[test]
    fn rejects_invalid_utf8() {
        let password = SecretBytes::from_slice(&[0xff, 0xfe]);
        assert_eq!(
            derive_unlock_key(&password, &secret_key(0), &[0u8; SALT_LEN], FAST).unwrap_err(),
            Error::Malformed
        );
    }
}

/// Derives a key from high-entropy input that is not a password (a device secret, a signature
/// from a hardware-held key). `purpose` keeps keys for different uses apart.
pub fn derive_key(input: &[u8], salt: &[u8], purpose: &str) -> Result<Key> {
    let mut out = SecretBytes::zeroed(Key::LEN);
    Hkdf::<Sha512>::new(Some(salt), input)
        .expand(format!("keycove/v1/{purpose}").as_bytes(), out.expose_mut())
        .map_err(|_| Error::Kdf)?;
    Key::from_secret(out)
}

#[cfg(test)]
mod derive_key_tests {
    use super::derive_key;

    #[test]
    fn separates_purposes_and_inputs() {
        let a = derive_key(b"input", b"salt", "hello").unwrap();
        let b = derive_key(b"input", b"salt", "other").unwrap();
        let c = derive_key(b"input2", b"salt", "hello").unwrap();
        let again = derive_key(b"input", b"salt", "hello").unwrap();
        assert_ne!(a.as_bytes(), b.as_bytes());
        assert_ne!(a.as_bytes(), c.as_bytes());
        assert_eq!(a.as_bytes(), again.as_bytes());
    }
}
