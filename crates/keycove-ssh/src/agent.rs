// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! SSH agent protocol (draft-miller-ssh-agent): list and sign only; add/remove/lock are refused.
//! Framing: u32 big-endian length, type byte, contents.

use crate::{KeyError, Unlocked, unlock};
use ssh_encoding::Encode;
use ssh_key::{Algorithm, HashAlg, Signature};

const FAILURE: u8 = 5;
const REQUEST_IDENTITIES: u8 = 11;
const IDENTITIES_ANSWER: u8 = 12;
const SIGN_REQUEST: u8 = 13;
const SIGN_RESPONSE: u8 = 14;
const EXTENSION: u8 = 27;
const SUCCESS: u8 = 6;

/// Requests RSA SHA-256 or SHA-512 instead of SHA-1.
const RSA_SHA2_256: u32 = 2;
const RSA_SHA2_512: u32 = 4;

/// Real messages are a few KB.
pub const MAX_MESSAGE: usize = 256 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    List,
    Sign { key: Vec<u8>, data: Vec<u8>, flags: u32 },
    /// `session-bind@openssh.com`: ssh says the connection is for a session. `forwarded`: it passes on
    /// requests of the server the user is on (`ssh -A`).
    Bind { forwarded: bool },
    /// Answered with a failure.
    Other(u8),
}

/// Without the length prefix.
pub fn parse(message: &[u8]) -> Request {
    let Some((&kind, mut rest)) = message.split_first() else {
        return Request::Other(0);
    };
    match kind {
        REQUEST_IDENTITIES => Request::List,
        SIGN_REQUEST => {
            let parsed = (|| {
                let key = take_string(&mut rest)?;
                let data = take_string(&mut rest)?;
                let flags = take_u32(&mut rest)?;
                Some(Request::Sign { key, data, flags })
            })();
            parsed.unwrap_or(Request::Other(kind))
        }
        EXTENSION => {
            // Name, host key, session id, signature, then whether it forwards.
            let forwarded = (|| {
                if take_string(&mut rest)? != b"session-bind@openssh.com" {
                    return None;
                }
                for _ in 0..3 {
                    take_string(&mut rest)?;
                }
                rest.first().map(|flag| *flag != 0)
            })();
            forwarded.map_or(Request::Other(kind), |forwarded| Request::Bind { forwarded })
        }
        other => Request::Other(other),
    }
}

/// Shown in the approval prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Purpose {
    /// `host_key`: the server's, in the requests of OpenSSH 8.9 and newer.
    Login { user: String, host_key: Option<Vec<u8>> },
    /// `ssh-keygen -Y sign` in `namespace` ("git", "file").
    Signature { namespace: String },
    Unknown,
}

const USERAUTH_REQUEST: u8 = 50;

pub fn purpose(data: &[u8]) -> Purpose {
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).ok().filter(|text| text.len() <= 256);
    // SSHSIG blobs: magic preamble, then the namespace.
    if let Some(mut rest) = data.strip_prefix(b"SSHSIG") {
        return take_string(&mut rest).and_then(text).map_or(Purpose::Unknown, |namespace| Purpose::Signature { namespace });
    }
    let mut rest = data;
    let login = (|| {
        take_string(&mut rest)?;
        let (&kind, after) = rest.split_first()?;
        rest = after;
        if kind != USERAUTH_REQUEST {
            return None;
        }
        let user = text(take_string(&mut rest)?)?;
        if take_string(&mut rest)? != b"ssh-connection" {
            return None;
        }
        let host_key = (|| {
            if take_string(&mut rest)? != b"publickey-hostbound-v00@openssh.com" {
                return None;
            }
            // "true", the algorithm and the user's key come first.
            rest = rest.get(1..)?;
            take_string(&mut rest)?;
            take_string(&mut rest)?;
            take_string(&mut rest)
        })();
        Some(Purpose::Login { user, host_key })
    })();
    login.unwrap_or(Purpose::Unknown)
}

fn take_u32(input: &mut &[u8]) -> Option<u32> {
    let (head, rest) = input.split_at_checked(4)?;
    *input = rest;
    Some(u32::from_be_bytes(head.try_into().ok()?))
}

fn take_string(input: &mut &[u8]) -> Option<Vec<u8>> {
    let length = take_u32(input)? as usize;
    let (head, rest) = input.split_at_checked(length)?;
    *input = rest;
    Some(head.to_vec())
}

fn put_string(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(bytes);
}

fn framed(body: Vec<u8>) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 4);
    put_string(&mut out, &body);
    out
}

pub fn failure() -> Vec<u8> {
    framed(vec![FAILURE])
}

pub fn success() -> Vec<u8> {
    framed(vec![SUCCESS])
}

/// Each public key's wire form and display name.
pub fn identities(keys: &[(Vec<u8>, String)]) -> Vec<u8> {
    let mut body = vec![IDENTITIES_ANSWER];
    body.extend_from_slice(&(keys.len() as u32).to_be_bytes());
    for (blob, comment) in keys {
        put_string(&mut body, blob);
        put_string(&mut body, comment.as_bytes());
    }
    framed(body)
}

/// Returns the framed answer.
pub fn sign(private_key: &str, passphrase: Option<&str>, data: &[u8], flags: u32) -> Result<Vec<u8>, KeyError> {
    let key = match unlock(private_key, passphrase)? {
        Unlocked::Classic(key) => key,
        // Hybrid signatures are already in wire form.
        Unlocked::Hybrid(key) => return Ok(response(&key.sign(data))),
    };
    let signature = match key.key_data() {
        ssh_key::private::KeypairData::Rsa(rsa) => {
            // Blinded with random numbers, so how long it takes says nothing about the key.
            use rsa::signature::{RandomizedSigner, SignatureEncoding};
            let mut rng = rsa::rand_core::OsRng;
            let private = rsa_private(rsa).ok_or(KeyError::Unsupported)?;
            let (hash, bytes) = if flags & RSA_SHA2_512 != 0 {
                (HashAlg::Sha512, rsa::pkcs1v15::SigningKey::<sha2::Sha512>::new(private).try_sign_with_rng(&mut rng, data).map(|s| s.to_vec()))
            } else if flags & RSA_SHA2_256 != 0 {
                (HashAlg::Sha256, rsa::pkcs1v15::SigningKey::<sha2::Sha256>::new(private).try_sign_with_rng(&mut rng, data).map(|s| s.to_vec()))
            } else {
                // Plain `ssh-rsa` means SHA-1, which no current client asks for.
                return Err(KeyError::Unsupported);
            };
            let bytes = bytes.map_err(|_| KeyError::Unsupported)?;
            Signature::new(Algorithm::Rsa { hash: Some(hash) }, bytes).map_err(|_| KeyError::Unsupported)?
        }
        _ => {
            use signature::Signer;
            key.try_sign(data).map_err(|_| KeyError::Unsupported)?
        }
    };
    let mut encoded = Vec::new();
    signature.encode(&mut encoded).map_err(|_| KeyError::Unsupported)?;
    Ok(response(&encoded))
}

fn response(signature: &[u8]) -> Vec<u8> {
    let mut body = vec![SIGN_RESPONSE];
    put_string(&mut body, signature);
    framed(body)
}

/// Built by hand: ssh-key 0.6's conversion passes the first prime twice and rejects real keys.
fn rsa_private(key: &ssh_key::private::RsaKeypair) -> Option<rsa::RsaPrivateKey> {
    let number = |mpint: &ssh_key::Mpint| mpint.as_positive_bytes().map(rsa::BigUint::from_bytes_be);
    let mut private = rsa::RsaPrivateKey::from_components(
        number(&key.public.n)?,
        number(&key.public.e)?,
        number(&key.private.d)?,
        vec![number(&key.private.p)?, number(&key.private.q)?],
    )
    .ok()?;
    private.precompute().ok()?;
    Some(private)
}

/// `None` at EOF or on a malformed length.
pub fn read_message(reader: &mut impl std::io::Read) -> Option<Vec<u8>> {
    let mut length = [0u8; 4];
    reader.read_exact(&mut length).ok()?;
    let length = u32::from_be_bytes(length) as usize;
    if length == 0 || length > MAX_MESSAGE {
        return None;
    }
    let mut message = vec![0u8; length];
    reader.read_exact(&mut message).ok()?;
    Some(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NewKey, generate, public_blob};
    use ssh_encoding::Decode;

    fn unframe(message: &[u8]) -> &[u8] {
        let length = u32::from_be_bytes(message[..4].try_into().unwrap()) as usize;
        assert_eq!(length, message.len() - 4);
        &message[4..]
    }

    #[test]
    fn lists_and_signs_like_an_agent() {
        let (private, info) = generate(NewKey::Ed25519, "test", None).unwrap();
        let blob = public_blob(&info.public_key).unwrap();

        let list = identities(&[(blob.clone(), "GitHub".into())]);
        let body = unframe(&list);
        assert_eq!(body[0], IDENTITIES_ANSWER);
        assert_eq!(&body[1..5], &1u32.to_be_bytes());

        let mut request = vec![SIGN_REQUEST];
        put_string(&mut request, &blob);
        put_string(&mut request, b"session data");
        request.extend_from_slice(&0u32.to_be_bytes());
        let Request::Sign { key, data, flags } = parse(&request) else {
            panic!("not a sign request");
        };
        assert_eq!((key, flags), (blob, 0));

        let answer = sign(&private, None, &data, flags).unwrap();
        let body = unframe(&answer);
        assert_eq!(body[0], SIGN_RESPONSE);
        let mut rest = &body[1..];
        let encoded = take_string(&mut rest).unwrap();
        let signature = Signature::decode(&mut encoded.as_slice()).unwrap();
        let public = ssh_key::PublicKey::from_openssh(&info.public_key).unwrap();
        use signature::Verifier;
        public.key_data().verify(b"session data", &signature).unwrap();
    }

    #[test]
    fn signs_rsa_with_the_hash_asked_for() {
        use rsa::pkcs1::EncodeRsaPrivateKey;
        let rsa = rsa::RsaPrivateKey::new(&mut ssh_key::rand_core::OsRng, 2048).unwrap();
        let pem = rsa.to_pkcs1_pem(rsa::pkcs1::LineEnding::LF).unwrap();
        let answer = sign(&pem, None, b"x", RSA_SHA2_256).unwrap();
        let mut rest = &unframe(&answer)[1..];
        let encoded = take_string(&mut rest).unwrap();
        let signature = Signature::decode(&mut encoded.as_slice()).unwrap();
        assert_eq!(signature.algorithm(), Algorithm::Rsa { hash: Some(HashAlg::Sha256) });
        let public = ssh_key::PublicKey::from_openssh(&crate::inspect(&pem, None).unwrap().public_key).unwrap();
        use signature::Verifier;
        public.key_data().verify(b"x", &signature).unwrap();
        assert!(sign(&pem, None, b"x", 0).is_err());
    }

    #[test]
    fn signs_with_a_post_quantum_key() {
        let (private, info) = generate(NewKey::PostQuantum, "pq", Some("parola")).unwrap();
        let blob = public_blob(&info.public_key).unwrap();
        assert!(sign(&private, None, b"session", 0).is_err());
        let answer = sign(&private, Some("parola"), b"session", 0).unwrap();
        let body = unframe(&answer);
        assert_eq!(body[0], SIGN_RESPONSE);
        let mut rest = &body[1..];
        let signature = take_string(&mut rest).unwrap();
        assert!(crate::hybrid::verify(&blob, b"session", &signature));
    }

    #[test]
    fn refuses_what_it_does_not_do() {
        assert_eq!(parse(&[17]), Request::Other(17));
        assert_eq!(parse(&[SIGN_REQUEST, 0, 0]), Request::Other(SIGN_REQUEST));
        assert_eq!(parse(&[]), Request::Other(0));
        let bind = |name: &[u8], forwarded: u8| {
            let mut message = vec![EXTENSION];
            put_string(&mut message, name);
            for part in [b"host".as_slice(), b"session", b"signature"] {
                put_string(&mut message, part);
            }
            message.push(forwarded);
            parse(&message)
        };
        assert_eq!(bind(b"session-bind@openssh.com", 1), Request::Bind { forwarded: true });
        assert_eq!(bind(b"session-bind@openssh.com", 0), Request::Bind { forwarded: false });
        assert_eq!(bind(b"restrict-destination-v00@openssh.com", 1), Request::Other(EXTENSION));
        assert_eq!(unframe(&failure()), &[FAILURE]);
    }

    #[test]
    fn tells_what_is_signed() {
        let mut login = Vec::new();
        put_string(&mut login, &[7; 32]);
        login.push(USERAUTH_REQUEST);
        put_string(&mut login, b"git");
        put_string(&mut login, b"ssh-connection");
        let mut bound = login.clone();
        put_string(&mut login, b"publickey");
        assert_eq!(purpose(&login), Purpose::Login { user: "git".into(), host_key: None });
        put_string(&mut bound, b"publickey-hostbound-v00@openssh.com");
        bound.push(1);
        put_string(&mut bound, b"ssh-ed25519");
        put_string(&mut bound, b"user key");
        put_string(&mut bound, b"server key");
        assert_eq!(purpose(&bound), Purpose::Login { user: "git".into(), host_key: Some(b"server key".to_vec()) });

        let mut commit = b"SSHSIG".to_vec();
        put_string(&mut commit, b"git");
        assert_eq!(purpose(&commit), Purpose::Signature { namespace: "git".into() });

        assert_eq!(purpose(b"random bytes"), Purpose::Unknown);
        assert_eq!(purpose(&[]), Purpose::Unknown);
    }

    #[test]
    fn reads_framed_messages() {
        let mut stream: &[u8] = &[0, 0, 0, 1, REQUEST_IDENTITIES, 0, 0, 0];
        assert_eq!(read_message(&mut stream), Some(vec![REQUEST_IDENTITIES]));
        assert_eq!(read_message(&mut stream), None);
        let mut huge: &[u8] = &[0xff, 0xff, 0xff, 0xff];
        assert_eq!(read_message(&mut huge), None);
    }
}
