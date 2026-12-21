// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keycove's crypto: Argon2id, HKDF-SHA-512, XChaCha20-Poly1305 and X-Wing. No new primitives.
//! Design: `docs/security.md`.

mod error;
pub mod kdf;
pub mod kem;
pub mod seal;
pub mod secret;
pub mod secret_key;

pub use error::{Error, Result};
pub use kdf::{KdfParams, derive_key, derive_unlock_key, derive_unlock_key_opt};
pub use kem::{KemKeyPair, KemPublicKey};
pub use secret::{Key, SecretBytes};
pub use secret_key::AccountSecretKey;

pub fn random_fill(buffer: &mut [u8]) -> Result<()> {
    getrandom::fill(buffer).map_err(|_| Error::Rng)
}

/// For non-secret values (salts, nonces, ids).
pub fn random_array<const N: usize>() -> Result<[u8; N]> {
    let mut out = [0u8; N];
    random_fill(&mut out)?;
    Ok(out)
}
