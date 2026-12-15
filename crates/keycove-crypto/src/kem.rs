//! Post-quantum public-key encryption for moving keys between devices.
//!
//! The KEM is X-Wing (draft-connolly-cfrg-xwing-kem): ML-KEM-768 (FIPS 203) combined with
//! X25519. The shared secret stays safe while *either* half holds, so a future quantum computer
//! (which breaks X25519) or a flaw found in the young ML-KEM (which X25519 covers) alone is not
//! enough. This protects against "harvest now, decrypt later": recorded pairing traffic stays
//! sealed.
//!
//! [`seal_to`] is a small HPKE-style construction: X-Wing encapsulation, HKDF-SHA-512 to a
//! one-time key, then [`crate::seal`] with the recipient key and KEM ciphertext authenticated.
//!
//! Sealed layout: `version (1) | X-Wing ciphertext (1120) | sealed payload`.

use crate::{Error, Key, Result, SecretBytes, seal};
use hkdf::Hkdf;
use sha2::{Digest, Sha256, Sha512};
use std::fmt;
use x_wing::{
    CIPHERTEXT_SIZE, Ciphertext, DecapsulationKeyRejectNonContrib, Decapsulator,
    ENCAPSULATION_KEY_SIZE, Encapsulate, EncapsulationKey, KeyExport, TryDecapsulate,
};
use zeroize::Zeroize;

const VERSION: u8 = 1;
const LABEL: &[u8] = b"keycove/v1/kem-seal";
pub const SEED_LEN: usize = 32;

/// A device's long-term X-Wing key pair. Only the 32-byte seed needs storing.
pub struct KemKeyPair {
    decapsulation: DecapsulationKeyRejectNonContrib,
}

impl KemKeyPair {
    pub fn generate() -> Result<Self> {
        let seed = SecretBytes::random(SEED_LEN)?;
        Self::from_seed(&seed)
    }

    pub fn from_seed(seed: &SecretBytes) -> Result<Self> {
        let mut bytes: [u8; SEED_LEN] = seed.expose().try_into().map_err(|_| Error::Malformed)?;
        let decapsulation = DecapsulationKeyRejectNonContrib::from(bytes);
        bytes.zeroize();
        Ok(Self { decapsulation })
    }

    pub fn seed(&self) -> SecretBytes {
        let mut bytes = self.decapsulation.to_bytes();
        let seed = SecretBytes::from_slice(&bytes);
        bytes.as_mut_slice().zeroize();
        seed
    }

    pub fn public_key(&self) -> KemPublicKey {
        KemPublicKey(self.decapsulation.encapsulation_key().to_bytes().to_vec())
    }

    /// Opens a message from [`seal_to`] addressed to this key pair.
    pub fn open(&self, sealed: &[u8], context: &[u8]) -> Result<SecretBytes> {
        let (&version, rest) = sealed.split_first().ok_or(Error::Malformed)?;
        if version != VERSION {
            return Err(Error::Version(version));
        }
        if rest.len() < CIPHERTEXT_SIZE {
            return Err(Error::Malformed);
        }
        let (kem_ciphertext, payload) = rest.split_at(CIPHERTEXT_SIZE);
        let ciphertext = Ciphertext::try_from(kem_ciphertext).map_err(|_| Error::Malformed)?;
        let mut shared = self
            .decapsulation
            .try_decapsulate(&ciphertext)
            .map_err(|_| Error::Decrypt)?;
        let key = one_time_key(&shared);
        shared.as_mut_slice().zeroize();
        let aad = associated_data(&self.public_key(), kem_ciphertext, context);
        seal::open(&key?, payload, &aad)
    }
}

impl fmt::Debug for KemKeyPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KemKeyPair")
            .field("public", &self.public_key())
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct KemPublicKey(Vec<u8>);

impl KemPublicKey {
    pub const LEN: usize = ENCAPSULATION_KEY_SIZE;

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        EncapsulationKey::try_from(bytes).map_err(|_| Error::InvalidPublicKey)?;
        Ok(Self(bytes.to_vec()))
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Short hash for comparing keys by eye during pairing (both screens show the same words).
    pub fn fingerprint(&self) -> [u8; 16] {
        let digest = Sha256::new()
            .chain_update(b"keycove/v1/fingerprint")
            .chain_update(&self.0)
            .finalize();
        digest[..16].try_into().expect("16 of 32 bytes")
    }
}

impl fmt::Debug for KemPublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let fingerprint = self.fingerprint();
        write!(f, "KemPublicKey(")?;
        for byte in &fingerprint[..8] {
            write!(f, "{byte:02x}")?;
        }
        write!(f, ")")
    }
}

/// Encrypts `plaintext` so only the holder of `recipient`'s key pair can read it.
pub fn seal_to(recipient: &KemPublicKey, plaintext: &[u8], context: &[u8]) -> Result<Vec<u8>> {
    let encapsulation =
        EncapsulationKey::try_from(recipient.as_bytes()).map_err(|_| Error::InvalidPublicKey)?;
    let (ciphertext, mut shared) = encapsulation.encapsulate();
    let key = one_time_key(&shared);
    shared.as_mut_slice().zeroize();
    let aad = associated_data(recipient, &ciphertext, context);
    let payload = seal::seal(&key?, plaintext, &aad)?;

    let mut out = Vec::with_capacity(1 + CIPHERTEXT_SIZE + payload.len());
    out.push(VERSION);
    out.extend_from_slice(&ciphertext);
    out.extend_from_slice(&payload);
    Ok(out)
}

fn one_time_key(shared: &[u8]) -> Result<Key> {
    let mut key = SecretBytes::zeroed(Key::LEN);
    Hkdf::<Sha512>::new(None, shared)
        .expand(LABEL, key.expose_mut())
        .map_err(|_| Error::Kdf)?;
    Key::from_secret(key)
}

/// Binds the payload to this recipient and this encapsulation.
fn associated_data(recipient: &KemPublicKey, kem_ciphertext: &[u8], context: &[u8]) -> Vec<u8> {
    let mut aad =
        Vec::with_capacity(LABEL.len() + recipient.0.len() + kem_ciphertext.len() + context.len());
    aad.extend_from_slice(LABEL);
    aad.extend_from_slice(&recipient.0);
    aad.extend_from_slice(kem_ciphertext);
    aad.extend_from_slice(context);
    aad
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let device = KemKeyPair::generate().unwrap();
        let sealed = seal_to(&device.public_key(), b"vault key bytes", b"pairing").unwrap();
        assert_eq!(device.open(&sealed, b"pairing").unwrap().expose(), b"vault key bytes");
    }

    #[test]
    fn seed_restores_the_same_pair() {
        let device = KemKeyPair::generate().unwrap();
        let restored = KemKeyPair::from_seed(&device.seed()).unwrap();
        assert_eq!(device.public_key(), restored.public_key());
        let sealed = seal_to(&device.public_key(), b"x", b"").unwrap();
        assert_eq!(restored.open(&sealed, b"").unwrap().expose(), b"x");
    }

    #[test]
    fn other_recipient_or_context_fails() {
        let device = KemKeyPair::generate().unwrap();
        let stranger = KemKeyPair::generate().unwrap();
        let sealed = seal_to(&device.public_key(), b"x", b"pairing").unwrap();
        assert!(stranger.open(&sealed, b"pairing").is_err());
        assert!(device.open(&sealed, b"other").is_err());
    }

    #[test]
    fn tampering_fails() {
        let device = KemKeyPair::generate().unwrap();
        let sealed = seal_to(&device.public_key(), b"x", b"").unwrap();
        for index in [1, 600, CIPHERTEXT_SIZE, CIPHERTEXT_SIZE + 1, sealed.len() - 1] {
            let mut bad = sealed.clone();
            bad[index] ^= 1;
            assert!(device.open(&bad, b"").is_err(), "flip at {index} went unnoticed");
        }
        assert_eq!(device.open(&sealed[..100], b"").unwrap_err(), Error::Malformed);
    }

    #[test]
    fn public_keys_are_validated() {
        assert_eq!(KemPublicKey::from_bytes(&[0u8; 10]).unwrap_err(), Error::InvalidPublicKey);
        let device = KemKeyPair::generate().unwrap();
        let public = device.public_key();
        assert_eq!(public.as_bytes().len(), KemPublicKey::LEN);
        assert_eq!(KemPublicKey::from_bytes(public.as_bytes()).unwrap(), public);
    }

    #[test]
    fn debug_shows_only_a_fingerprint() {
        let device = KemKeyPair::generate().unwrap();
        let shown = format!("{device:?}");
        assert!(shown.starts_with("KemKeyPair { public: KemPublicKey("));
        assert!(shown.len() < 80);
    }
}
