//! Authenticated encryption with XChaCha20-Poly1305 and 256-bit keys.
//!
//! Sealed layout: `version (1) | suite (1) | nonce (24) | ciphertext | tag (16)`.
//!
//! The 192-bit nonce is random, so there is no counter to keep in sync between devices and no
//! practical chance of reuse. The version and suite bytes are authenticated together with the
//! caller's context, so a sealed blob cannot be replayed under another id, revision or format.
//! With 256-bit keys the cipher keeps 128-bit security even against Grover's algorithm.

use crate::{Error, Key, Result, SecretBytes};
use chacha20poly1305::aead::{AeadInOut, KeyInit};
use chacha20poly1305::{Tag, XChaCha20Poly1305, XNonce};

const VERSION: u8 = 1;
const SUITE_XCHACHA20_POLY1305: u8 = 1;
const HEADER_LEN: usize = 2;
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;

/// Bytes a sealed message adds to its plaintext.
pub const OVERHEAD: usize = HEADER_LEN + NONCE_LEN + TAG_LEN;

/// Encrypts `plaintext`, binding it to `context` (ids, revision, purpose).
pub fn seal(key: &Key, plaintext: &[u8], context: &[u8]) -> Result<Vec<u8>> {
    let header = [VERSION, SUITE_XCHACHA20_POLY1305];
    let nonce: [u8; NONCE_LEN] = crate::random_array()?;
    let mut out = Vec::with_capacity(plaintext.len() + OVERHEAD);
    out.extend_from_slice(&header);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(plaintext);
    let aad = associated_data(&header, context);
    let tag = cipher(key)
        .encrypt_inout_detached(
            &XNonce::from(nonce),
            &aad,
            (&mut out[HEADER_LEN + NONCE_LEN..]).into(),
        )
        .map_err(|_| Error::Malformed)?;
    out.extend_from_slice(&tag);
    Ok(out)
}

/// Decrypts straight into protected memory. Fails the same way for a wrong key, wrong context
/// or tampered data.
pub fn open(key: &Key, sealed: &[u8], context: &[u8]) -> Result<SecretBytes> {
    if sealed.len() < OVERHEAD {
        return Err(Error::Malformed);
    }
    let (header, rest) = sealed.split_at(HEADER_LEN);
    if header[0] != VERSION {
        return Err(Error::Version(header[0]));
    }
    if header[1] != SUITE_XCHACHA20_POLY1305 {
        return Err(Error::Malformed);
    }
    let (nonce, rest) = rest.split_at(NONCE_LEN);
    let (ciphertext, tag) = rest.split_at(rest.len() - TAG_LEN);
    let mut plaintext = SecretBytes::from_slice(ciphertext);
    let aad = associated_data(header, context);
    cipher(key)
        .decrypt_inout_detached(
            &XNonce::try_from(nonce).map_err(|_| Error::Malformed)?,
            &aad,
            plaintext.expose_mut().into(),
            &Tag::try_from(tag).map_err(|_| Error::Malformed)?,
        )
        .map_err(|_| Error::Decrypt)?;
    Ok(plaintext)
}

/// Wraps one key under another (vault key under the unlock key, item key under the vault key).
pub fn seal_key(wrapping: &Key, key: &Key, context: &[u8]) -> Result<Vec<u8>> {
    seal(wrapping, &key.as_bytes(), context)
}

pub fn open_key(wrapping: &Key, sealed: &[u8], context: &[u8]) -> Result<Key> {
    Key::from_secret(open(wrapping, sealed, context)?)
}

fn cipher(key: &Key) -> XChaCha20Poly1305 {
    XChaCha20Poly1305::new_from_slice(&key.as_bytes()).expect("keys are 32 bytes")
}

fn associated_data(header: &[u8], context: &[u8]) -> Vec<u8> {
    let mut aad = Vec::with_capacity(header.len() + context.len());
    aad.extend_from_slice(header);
    aad.extend_from_slice(context);
    aad
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let key = Key::generate().unwrap();
        let sealed = seal(&key, b"secret note", b"item:1|rev:3").unwrap();
        assert_eq!(sealed.len(), 11 + OVERHEAD);
        assert_eq!(open(&key, &sealed, b"item:1|rev:3").unwrap().expose(), b"secret note");
    }

    #[test]
    fn empty_plaintext() {
        let key = Key::generate().unwrap();
        let sealed = seal(&key, b"", b"").unwrap();
        assert!(open(&key, &sealed, b"").unwrap().is_empty());
    }

    #[test]
    fn nonces_differ() {
        let key = Key::generate().unwrap();
        assert_ne!(seal(&key, b"x", b"").unwrap(), seal(&key, b"x", b"").unwrap());
    }

    #[test]
    fn wrong_key_context_or_tampering_fails() {
        let key = Key::generate().unwrap();
        let sealed = seal(&key, b"secret", b"item:1").unwrap();
        assert_eq!(open(&Key::generate().unwrap(), &sealed, b"item:1").unwrap_err(), Error::Decrypt);
        assert_eq!(open(&key, &sealed, b"item:2").unwrap_err(), Error::Decrypt);
        for index in 0..sealed.len() {
            let mut bad = sealed.clone();
            bad[index] ^= 1;
            assert!(open(&key, &bad, b"item:1").is_err(), "flip at {index} went unnoticed");
        }
        assert_eq!(open(&key, &sealed[..OVERHEAD - 1], b"item:1").unwrap_err(), Error::Malformed);
    }

    #[test]
    fn rejects_unknown_versions() {
        let key = Key::generate().unwrap();
        let mut sealed = seal(&key, b"x", b"").unwrap();
        sealed[0] = 9;
        assert_eq!(open(&key, &sealed, b"").unwrap_err(), Error::Version(9));
    }

    #[test]
    fn key_wrapping() {
        let wrapping = Key::generate().unwrap();
        let key = Key::generate().unwrap();
        let sealed = seal_key(&wrapping, &key, b"vault-key").unwrap();
        assert_eq!(open_key(&wrapping, &sealed, b"vault-key").unwrap(), key);
        assert!(open_key(&wrapping, &sealed, b"item-key").is_err());
    }
}
