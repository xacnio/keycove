//! The account Secret Key: 128 random bits generated on the first device and kept only on
//! the user's devices and Emergency Kit, never in the synced vault.
//!
//! It is mixed into key derivation together with the master password, so a stolen vault file
//! cannot be attacked by guessing passwords alone: the attacker would also have to guess 128
//! random bits. This is the same two-secret design 1Password uses.
//!
//! Text form: `K1-` followed by 28 Crockford base32 characters in groups of four. The 28
//! characters encode the 16 key bytes plus one checksum byte, so typos are caught before an
//! expensive unlock attempt.

use crate::{Error, Result, SecretBytes};
use sha2::{Digest, Sha256};
use std::fmt;
use zeroize::{Zeroize, Zeroizing};

const PREFIX: &str = "K1";
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const KEY_LEN: usize = 16;
const ENCODED_LEN: usize = 28;
const CHECKSUM_LABEL: &[u8] = b"keycove/v1/secret-key-checksum";

pub struct AccountSecretKey(SecretBytes);

impl AccountSecretKey {
    pub fn generate() -> Result<Self> {
        SecretBytes::random(KEY_LEN).map(Self)
    }

    /// Restores a key kept in the device's protected store.
    pub fn from_bytes(bytes: &[u8; KEY_LEN]) -> Self {
        Self(SecretBytes::from_slice(bytes))
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.expose()
    }

    /// Formats as `K1-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX` for the Emergency Kit.
    pub fn to_display(&self) -> Zeroizing<String> {
        let mut raw = Zeroizing::new([0u8; KEY_LEN + 1]);
        raw[..KEY_LEN].copy_from_slice(self.as_bytes());
        raw[KEY_LEN] = checksum(self.as_bytes());
        let chars = Zeroizing::new(encode(&raw[..]));
        let mut out = Zeroizing::new(String::with_capacity(PREFIX.len() + ENCODED_LEN + 7));
        out.push_str(PREFIX);
        for group in chars.chunks(4) {
            out.push('-');
            for &c in group {
                out.push(c as char);
            }
        }
        out
    }

    /// Accepts any case, with or without dashes and spaces, and the usual Crockford
    /// confusions (O for 0, I and L for 1).
    pub fn parse(text: &str) -> Result<Self> {
        let text = text.trim();
        let body = text
            .strip_prefix(PREFIX)
            .or_else(|| text.strip_prefix(&PREFIX.to_ascii_lowercase()))
            .ok_or(Error::InvalidSecretKey)?;
        let mut digits = Zeroizing::new(Vec::with_capacity(ENCODED_LEN));
        for c in body.chars() {
            if c == '-' || c.is_whitespace() {
                continue;
            }
            let value = decode_char(c).ok_or(Error::InvalidSecretKey)?;
            if digits.len() == ENCODED_LEN {
                return Err(Error::InvalidSecretKey);
            }
            digits.push(value);
        }
        if digits.len() != ENCODED_LEN {
            return Err(Error::InvalidSecretKey);
        }
        let raw = decode(&digits).ok_or(Error::InvalidSecretKey)?;
        let (key, check) = raw.split_at(KEY_LEN);
        if checksum(key) != check[0] {
            return Err(Error::InvalidSecretKey);
        }
        Ok(Self(SecretBytes::from_slice(key)))
    }
}

impl fmt::Debug for AccountSecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AccountSecretKey([REDACTED])")
    }
}

fn checksum(key: &[u8]) -> u8 {
    let mut hash = Sha256::new();
    hash.update(CHECKSUM_LABEL);
    hash.update(key);
    hash.finalize()[0]
}

/// 17 bytes (136 bits) to 28 five-bit symbols; the last 4 bits are zero padding.
fn encode(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(ENCODED_LEN);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for &byte in bytes {
        buffer = (buffer << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[((buffer >> bits) & 31) as usize]);
        }
    }
    if bits > 0 {
        out.push(ALPHABET[((buffer << (5 - bits)) & 31) as usize]);
    }
    buffer.zeroize();
    out
}

fn decode(digits: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let mut out = Zeroizing::new(Vec::with_capacity(KEY_LEN + 1));
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for &digit in digits {
        buffer = (buffer << 5) | u32::from(digit);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    // The padding bits must be zero, so every key has exactly one spelling.
    let padding_clear = buffer & ((1 << bits) - 1) == 0;
    buffer.zeroize();
    (padding_clear && out.len() == KEY_LEN + 1).then_some(out)
}

fn decode_char(c: char) -> Option<u8> {
    let c = match c.to_ascii_uppercase() {
        'O' => '0',
        'I' | 'L' => '1',
        other => other,
    };
    ALPHABET.iter().position(|&a| a as char == c).map(|i| i as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_text() {
        let key = AccountSecretKey::generate().unwrap();
        let text = key.to_display();
        assert!(text.starts_with("K1-"));
        assert_eq!(text.len(), 3 + 28 + 6);
        let parsed = AccountSecretKey::parse(&text).unwrap();
        assert_eq!(parsed.as_bytes(), key.as_bytes());
    }

    #[test]
    fn forgives_case_spacing_and_lookalikes() {
        let key = AccountSecretKey(SecretBytes::from_slice(&[0u8; 16]));
        let text = key.to_display().to_string();
        let loose = text.to_lowercase().replace('-', " ").replace('0', "o");
        assert_eq!(AccountSecretKey::parse(&loose).unwrap().as_bytes(), &[0u8; 16]);
    }

    #[test]
    fn catches_typos() {
        let key = AccountSecretKey::generate().unwrap();
        let text = key.to_display().to_string();
        let mut chars: Vec<char> = text.chars().collect();
        let last = chars.len() - 2;
        chars[last] = if chars[last] == 'A' { 'B' } else { 'A' };
        let typo: String = chars.into_iter().collect();
        assert_eq!(AccountSecretKey::parse(&typo).unwrap_err(), Error::InvalidSecretKey);
        assert!(AccountSecretKey::parse("K1-ABC").is_err());
        assert!(AccountSecretKey::parse("").is_err());
        assert!(AccountSecretKey::parse(&format!("{text}AAAA")).is_err());
    }

    #[test]
    fn debug_is_redacted() {
        let key = AccountSecretKey::generate().unwrap();
        assert_eq!(format!("{key:?}"), "AccountSecretKey([REDACTED])");
    }
}
