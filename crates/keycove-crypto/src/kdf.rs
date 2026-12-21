// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! AUK = HKDF-SHA-512(salt, Argon2id(NFKD(password)) || HKDF-SHA-512(salt, secret_key,
//! "keycove/v1/secret-key")). The AUK only wraps vault keys; a password change re-wraps one key.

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
    /// 128 MiB, 3 passes, 4 lanes. Memory is the attacker's cost; phones must derive it too.
    pub const RECOMMENDED: Self = Self {
        memory_kib: 128 * 1024,
        iterations: 3,
        parallelism: 4,
    };

    /// 256 MiB. Every unlocking device, phones included, needs the memory.
    pub const STRONG: Self = Self {
        memory_kib: 256 * 1024,
        iterations: 4,
        parallelism: 4,
    };

    /// 512 MiB. Many phones cannot spare this.
    pub const MAX_COST: Self = Self {
        memory_kib: 512 * 1024,
        iterations: 6,
        parallelism: 4,
    };

    /// Floor for stored params, so a tampered header cannot weaken the next password change.
    pub const MINIMUM: Self = Self {
        memory_kib: 64 * 1024,
        iterations: 2,
        parallelism: 1,
    };

    /// Caps keep a hostile header from exhausting memory or time.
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

/// Slow (up to ~1 s on a phone with RECOMMENDED); call off the UI thread.
pub fn derive_unlock_key(
    password: &SecretBytes,
    secret_key: &AccountSecretKey,
    salt: &[u8; SALT_LEN],
    params: KdfParams,
) -> Result<Key> {
    derive_unlock_key_opt(password, Some(secret_key), salt, params)
}

/// `secret_key: None` is a password-only vault: the password alone then protects the file.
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
    // IKM = stretched password, plus the Secret Key derivative if present. Lengths differ, so the
    // two vault kinds never collide.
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

/// NFKD so the same password gives the same key on every platform. Sized up front so no
/// reallocation leaves a copy behind.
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
        // Adding a Secret Key changes the key.
        let with_key = derive_unlock_key_opt(&password, Some(&secret_key(1)), &salt, FAST).unwrap();
        assert_ne!(a, with_key);
        let other = derive_unlock_key_opt(&SecretBytes::from_slice(b"different"), None, &salt, FAST).unwrap();
        assert_ne!(a, other);
    }

    #[test]
    fn unicode_forms_agree() {
        // U+015F precomposed vs s + U+0327 decomposed.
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

/// HKDF for high-entropy non-password input. Info `keycove/v1/{purpose}` separates uses.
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
