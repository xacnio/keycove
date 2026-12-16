//! OpenSSH's private key file (`PROTOCOL.key`), read and written here for the key types ssh-key
//! 0.6 cannot name: it only accepts unknown algorithms as `name@domain`, and the hybrid
//! post-quantum names have no domain.
//!
//! ```text
//! "openssh-key-v1\0"
//! string ciphername, string kdfname, string kdfoptions
//! uint32 number of keys (1)
//! string public key
//! string private section (encrypted unless the cipher is "none")
//! [16-byte tag for AEAD ciphers]
//! ```
//!
//! The private section is two equal check numbers, the key type, the key's own fields, the
//! comment, then padding 1, 2, 3… to the cipher's block size.

use crate::KeyError;
use base64ct::{Base64, Encoding};
use ssh_encoding::{Decode, Encode};
use ssh_key::{Cipher, Kdf, KdfAlg};
use ssh_key::rand_core::{OsRng, RngCore};
use zeroize::Zeroizing;

const MAGIC: &[u8] = b"openssh-key-v1\0";
const BEGIN: &str = "-----BEGIN OPENSSH PRIVATE KEY-----";
const END: &str = "-----END OPENSSH PRIVATE KEY-----";
const LINE: usize = 70;
const TAG: usize = 16;

pub(crate) struct File {
    cipher: Cipher,
    kdf: Kdf,
    public: Vec<u8>,
    secret: Vec<u8>,
    tag: Option<[u8; TAG]>,
}

/// What the private section holds, once opened.
pub(crate) struct Opened {
    pub kind: String,
    /// The key's own fields, each an SSH string.
    pub fields: Vec<Zeroizing<Vec<u8>>>,
    pub comment: String,
}

pub(crate) fn read(text: &str) -> Option<File> {
    let text = text.trim();
    let body = text.strip_prefix(BEGIN)?.trim_end().strip_suffix(END)?;
    let base64: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = Base64::decode_vec(&base64).ok()?;
    let mut rest = bytes.strip_prefix(MAGIC)?;
    let cipher = Cipher::new(std::str::from_utf8(&take_string(&mut rest)?).ok()?).ok()?;
    let kdf = Kdf::decode(&mut rest).ok()?;
    if take_u32(&mut rest)? != 1 {
        return None;
    }
    let public = take_string(&mut rest)?;
    let secret = take_string(&mut rest)?;
    let tag = match cipher.has_tag() {
        true => Some(rest.split_first_chunk::<TAG>()?.0.to_owned()),
        false => None,
    };
    Some(File { cipher, kdf, public, secret, tag })
}

impl File {
    pub fn public(&self) -> &[u8] {
        &self.public
    }

    /// The key type the public key names.
    pub fn algorithm(&self) -> Option<String> {
        let mut rest = self.public.as_slice();
        String::from_utf8(take_string(&mut rest)?).ok()
    }

    pub fn encrypted(&self) -> bool {
        self.cipher.is_some()
    }

    /// Decrypts the private section and reads it: a key type with `count` fields of its own.
    pub fn open(&self, passphrase: Option<&str>, count: usize) -> Result<Opened, KeyError> {
        let mut secret = Zeroizing::new(self.secret.clone());
        if self.encrypted() {
            let passphrase = passphrase.filter(|passphrase| !passphrase.is_empty()).ok_or(KeyError::NeedsPassphrase)?;
            let (key, iv) = self.kdf.derive_key_and_iv(self.cipher, passphrase).map_err(|_| KeyError::Unsupported)?;
            self.cipher.decrypt(&key, &iv, &mut secret, self.tag).map_err(|_| KeyError::WrongPassphrase)?;
        }
        let mut rest = secret.as_slice();
        let (first, second) = (take_u32(&mut rest), take_u32(&mut rest));
        if first.is_none() || first != second {
            // Without an authentication tag, a wrong passphrase shows only here.
            return Err(if self.encrypted() { KeyError::WrongPassphrase } else { KeyError::NotAKey });
        }
        let kind = take_string(&mut rest).and_then(|kind| String::from_utf8(kind).ok()).ok_or(KeyError::NotAKey)?;
        let fields = (0..count).map(|_| take_string(&mut rest).map(Zeroizing::new)).collect::<Option<Vec<_>>>().ok_or(KeyError::NotAKey)?;
        let comment = take_string(&mut rest).and_then(|comment| String::from_utf8(comment).ok()).ok_or(KeyError::NotAKey)?;
        let padded = rest.len() < self.cipher.block_size().max(8) && rest.iter().enumerate().all(|(index, &byte)| byte as usize == index + 1);
        if !padded {
            return Err(KeyError::NotAKey);
        }
        Ok(Opened { kind, fields, comment })
    }
}

/// A private key file for one key, encrypted with aes256-ctr and bcrypt like `ssh-keygen` does
/// when a passphrase is given.
pub(crate) fn write(public: &[u8], kind: &str, fields: &[&[u8]], comment: &str, passphrase: Option<&str>) -> Result<Zeroizing<String>, KeyError> {
    let passphrase = passphrase.filter(|passphrase| !passphrase.is_empty());
    let (cipher, kdf) = match passphrase {
        Some(_) => (Cipher::Aes256Ctr, Kdf::new(KdfAlg::Bcrypt, &mut OsRng).map_err(|_| KeyError::Unsupported)?),
        None => (Cipher::None, Kdf::None),
    };
    let check = OsRng.next_u32();
    let mut secret = Zeroizing::new(Vec::new());
    secret.extend_from_slice(&check.to_be_bytes());
    secret.extend_from_slice(&check.to_be_bytes());
    put_string(&mut secret, kind.as_bytes());
    for field in fields {
        put_string(&mut secret, field);
    }
    put_string(&mut secret, comment.as_bytes());
    let padding = cipher.padding_len(secret.len());
    secret.extend((1..=padding as u8).collect::<Vec<_>>());
    let mut tag = None;
    if let Some(passphrase) = passphrase {
        let (key, iv) = kdf.derive_key_and_iv(cipher, passphrase).map_err(|_| KeyError::Unsupported)?;
        tag = cipher.encrypt(&key, &iv, &mut secret).map_err(|_| KeyError::Unsupported)?;
    }

    let mut bytes = Zeroizing::new(MAGIC.to_vec());
    put_string(&mut bytes, cipher.as_str().as_bytes());
    kdf.encode(&mut *bytes).map_err(|_| KeyError::Unsupported)?;
    bytes.extend_from_slice(&1u32.to_be_bytes());
    put_string(&mut bytes, public);
    put_string(&mut bytes, &secret);
    if let Some(tag) = tag {
        bytes.extend_from_slice(&tag);
    }

    let base64 = Zeroizing::new(Base64::encode_string(&bytes));
    let mut text = Zeroizing::new(String::with_capacity(base64.len() + base64.len() / LINE + 80));
    text.push_str(BEGIN);
    text.push('\n');
    for line in base64.as_bytes().chunks(LINE) {
        text.push_str(std::str::from_utf8(line).map_err(|_| KeyError::Unsupported)?);
        text.push('\n');
    }
    text.push_str(END);
    text.push('\n');
    Ok(text)
}

pub(crate) fn take_u32(input: &mut &[u8]) -> Option<u32> {
    let (head, rest) = input.split_first_chunk::<4>()?;
    *input = rest;
    Some(u32::from_be_bytes(*head))
}

pub(crate) fn take_string(input: &mut &[u8]) -> Option<Vec<u8>> {
    let length = take_u32(input)? as usize;
    let (head, rest) = input.split_at_checked(length)?;
    *input = rest;
    Some(head.to_vec())
}

pub(crate) fn put_string(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(bytes);
}
