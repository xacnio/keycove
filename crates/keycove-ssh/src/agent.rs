//! The SSH agent protocol (draft-miller-ssh-agent), the part a client needs to sign in with a
//! key: listing the keys and signing with one. Adding, removing and locking keys from the
//! outside is refused; the vault decides which keys there are.
//!
//! Every message is a 32-bit big-endian length, then a type byte and its contents.

use crate::{KeyError, Unlocked, unlock};
use ssh_encoding::Encode;
use ssh_key::{Algorithm, HashAlg, Signature};

const FAILURE: u8 = 5;
const REQUEST_IDENTITIES: u8 = 11;
const IDENTITIES_ANSWER: u8 = 12;
const SIGN_REQUEST: u8 = 13;
const SIGN_RESPONSE: u8 = 14;

/// Asks for an RSA signature with SHA-256 or SHA-512 instead of SHA-1.
const RSA_SHA2_256: u32 = 2;
const RSA_SHA2_512: u32 = 4;

/// The longest message accepted; real ones are a few kilobytes.
pub const MAX_MESSAGE: usize = 256 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    List,
    Sign { key: Vec<u8>, data: Vec<u8>, flags: u32 },
    /// Anything else, answered with a failure.
    Other(u8),
}

/// Reads one message, without its length prefix.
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
        other => Request::Other(other),
    }
}

/// What a client wants signed, as far as the data tells, to show in the approval.
#[derive(Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Signing in to a server as `user`.
    Login { user: String },
    /// A signature on a file or a commit (`ssh-keygen -Y sign`), in `namespace` ("git", "file").
    Signature { namespace: String },
    Unknown,
}

const USERAUTH_REQUEST: u8 = 50;

pub fn purpose(data: &[u8]) -> Purpose {
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).ok().filter(|text| text.len() <= 256);
    // An SSHSIG blob is signed as the magic preamble, then the namespace.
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
        let service = take_string(&mut rest)?;
        (service == b"ssh-connection").then_some(user)
    })();
    login.map_or(Purpose::Unknown, |user| Purpose::Login { user })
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

/// A message with its length prefix, ready to write.
fn framed(body: Vec<u8>) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 4);
    put_string(&mut out, &body);
    out
}

pub fn failure() -> Vec<u8> {
    framed(vec![FAILURE])
}

/// The keys on offer: each public key's wire form and the name shown beside it.
pub fn identities(keys: &[(Vec<u8>, String)]) -> Vec<u8> {
    let mut body = vec![IDENTITIES_ANSWER];
    body.extend_from_slice(&(keys.len() as u32).to_be_bytes());
    for (blob, comment) in keys {
        put_string(&mut body, blob);
        put_string(&mut body, comment.as_bytes());
    }
    framed(body)
}

/// Signs `data` with the key, the way the client asked, and returns the framed answer.
pub fn sign(private_key: &str, passphrase: Option<&str>, data: &[u8], flags: u32) -> Result<Vec<u8>, KeyError> {
    let key = match unlock(private_key, passphrase)? {
        Unlocked::Classic(key) => key,
        // The hybrid signature comes back already in its wire form.
        Unlocked::Hybrid(key) => return Ok(response(&key.sign(data))),
    };
    let signature = match key.key_data() {
        ssh_key::private::KeypairData::Rsa(rsa) => {
            use rsa::signature::{SignatureEncoding, Signer};
            let private = rsa_private(rsa).ok_or(KeyError::Unsupported)?;
            let (hash, bytes) = if flags & RSA_SHA2_512 != 0 {
                (HashAlg::Sha512, rsa::pkcs1v15::SigningKey::<sha2::Sha512>::new(private).try_sign(data).map(|s| s.to_vec()))
            } else if flags & RSA_SHA2_256 != 0 {
                (HashAlg::Sha256, rsa::pkcs1v15::SigningKey::<sha2::Sha256>::new(private).try_sign(data).map(|s| s.to_vec()))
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

/// The RSA key for signing. Built here because ssh-key 0.6's own conversion passes the first
/// prime twice and so refuses every real key.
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

/// Reads one framed message from a stream: `None` at the end or on a malformed length.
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
        assert_eq!(unframe(&failure()), &[FAILURE]);
    }

    #[test]
    fn tells_what_is_signed() {
        let mut login = Vec::new();
        put_string(&mut login, &[7; 32]);
        login.push(USERAUTH_REQUEST);
        put_string(&mut login, b"git");
        put_string(&mut login, b"ssh-connection");
        put_string(&mut login, b"publickey");
        assert_eq!(purpose(&login), Purpose::Login { user: "git".into() });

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
