//! `ssh-mldsa44-ed25519`: a post-quantum ML-DSA-44 key and a classic Ed25519 key that sign
//! together, so the signature holds as long as either of them does (draft-ietf-sshm-composite-sigs,
//! OpenSSH 10.6 and later).
//!
//! - Public key: the 1312-byte ML-DSA public key followed by the 32-byte Ed25519 one.
//! - Private key: the two 32-byte seeds, ML-DSA's first. The expanded keys are rebuilt from them.
//! - Signature: both sign `M' = Prefix || Label || 0 || SHA-512(M)`, ML-DSA with the label as its
//!   context; the 2420-byte ML-DSA signature is followed by the 64-byte Ed25519 one.

use crate::KeyError;
use crate::container::{self, put_string, take_string};
use ml_dsa::{EncodedSignature, EncodedVerifyingKey, ExpandedSigningKey, MlDsa44, VerifyingKey, B32};
use sha2::{Digest, Sha512};
use ssh_key::rand_core::{OsRng, RngCore};
use zeroize::Zeroizing;

pub const NAME: &str = "ssh-mldsa44-ed25519";
/// The name the experimental support in OpenSSH 10.4 used; those keys must be made again.
pub const OLD_NAME: &str = "ssh-mldsa44-ed25519@openssh.com";

const PREFIX: &[u8] = b"CompositeAlgorithmSignatures2025";
const LABEL: &[u8] = b"COMPSIG-MLDSA44-Ed25519-SHA512";
const MLDSA_PUBLIC: usize = 1312;
const ED25519_PUBLIC: usize = 32;
const MLDSA_SIGNATURE: usize = 2420;
const SEED: usize = 32;

pub(crate) struct Keypair {
    /// The ML-DSA seed, then the Ed25519 one.
    seed: Zeroizing<[u8; 2 * SEED]>,
    /// The two public keys, side by side.
    public: Vec<u8>,
}

impl std::fmt::Debug for Keypair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Keypair").finish_non_exhaustive()
    }
}

impl Keypair {
    pub fn random() -> Self {
        let mut seed = Zeroizing::new([0u8; 2 * SEED]);
        OsRng.fill_bytes(seed.as_mut());
        Self::from_seed(seed)
    }

    fn from_seed(seed: Zeroizing<[u8; 2 * SEED]>) -> Self {
        let mut public = Vec::with_capacity(MLDSA_PUBLIC + ED25519_PUBLIC);
        public.extend_from_slice(&mldsa(&seed).verifying_key().encode());
        public.extend_from_slice(ed25519(&seed).verifying_key().as_bytes());
        Self { seed, public }
    }

    /// The public key in SSH's wire form.
    pub fn public_blob(&self) -> Vec<u8> {
        let mut blob = Vec::with_capacity(4 + NAME.len() + 4 + self.public.len());
        put_string(&mut blob, NAME.as_bytes());
        put_string(&mut blob, &self.public);
        blob
    }

    /// Signs `data` and returns the signature in SSH's wire form: the name, then both signatures.
    pub fn sign(&self, data: &[u8]) -> Vec<u8> {
        let message = composite_message(data);
        // Hedged signing, as FIPS 204 recommends: fresh randomness besides the key.
        let mut random = Zeroizing::new([0u8; 32]);
        OsRng.fill_bytes(random.as_mut());
        let random = B32::from(*random);
        // ML-DSA.Sign with a context is Sign_internal over 0 || len(ctx) || ctx || M.
        let mldsa = mldsa(&self.seed).sign_internal(&[&[0, LABEL.len() as u8], LABEL, &message], &random);
        use ed25519_dalek::Signer as _;
        let ed25519 = ed25519(&self.seed).sign(&message);

        let mut signature = Vec::with_capacity(MLDSA_SIGNATURE + 64);
        signature.extend_from_slice(&mldsa.encode());
        signature.extend_from_slice(&ed25519.to_bytes());
        let mut blob = Vec::new();
        put_string(&mut blob, NAME.as_bytes());
        put_string(&mut blob, &signature);
        blob
    }

    /// The private key file, as `ssh-keygen -t mldsa44-ed25519` writes it.
    pub fn to_openssh(&self, comment: &str, passphrase: Option<&str>) -> Result<Zeroizing<String>, KeyError> {
        container::write(&self.public_blob(), NAME, &[&self.public, self.seed.as_ref()], comment, passphrase)
    }
}

/// Reads the key out of its file: the key and its comment.
pub(crate) fn open(file: &container::File, passphrase: Option<&str>) -> Result<(Keypair, String), KeyError> {
    let opened = file.open(passphrase, 2)?;
    if opened.kind != NAME {
        return Err(KeyError::NotAKey);
    }
    let seed: [u8; 2 * SEED] = opened.fields[1].as_slice().try_into().map_err(|_| KeyError::NotAKey)?;
    let key = Keypair::from_seed(Zeroizing::new(seed));
    // The seeds must give the public key the file shows, or the file is damaged.
    if key.public != *opened.fields[0] || key.public_blob() != file.public() {
        return Err(KeyError::NotAKey);
    }
    Ok((key, opened.comment))
}

/// Checks a signature in SSH's wire form against a public key blob.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn verify(public_blob: &[u8], data: &[u8], signature_blob: &[u8]) -> bool {
    (|| {
        let mut rest = public_blob;
        (take_string(&mut rest)? == NAME.as_bytes()).then_some(())?;
        let public = take_string(&mut rest)?;
        let mut rest = signature_blob;
        (take_string(&mut rest)? == NAME.as_bytes()).then_some(())?;
        let signature = take_string(&mut rest)?;
        let (mldsa_public, ed25519_public) = public.split_at_checked(MLDSA_PUBLIC)?;
        let (mldsa_signature, ed25519_signature) = signature.split_at_checked(MLDSA_SIGNATURE)?;

        let message = composite_message(data);
        let mldsa_public = VerifyingKey::<MlDsa44>::decode(&EncodedVerifyingKey::<MlDsa44>::try_from(mldsa_public).ok()?);
        let mldsa_signature = ml_dsa::Signature::<MlDsa44>::decode(&EncodedSignature::<MlDsa44>::try_from(mldsa_signature).ok()?)?;
        let ed25519_public = ed25519_dalek::VerifyingKey::from_bytes(ed25519_public.try_into().ok()?).ok()?;
        let ed25519_signature = ed25519_dalek::Signature::from_bytes(ed25519_signature.try_into().ok()?);
        let both = mldsa_public.verify_with_context(&message, LABEL, &mldsa_signature)
            && ed25519_public.verify_strict(&message, &ed25519_signature).is_ok();
        Some(both)
    })()
    .unwrap_or(false)
}

/// `M' = Prefix || Label || len(ctx) || ctx || SHA-512(M)`, with SSH's context always empty.
fn composite_message(data: &[u8]) -> Vec<u8> {
    let mut message = Vec::with_capacity(PREFIX.len() + LABEL.len() + 1 + 64);
    message.extend_from_slice(PREFIX);
    message.extend_from_slice(LABEL);
    message.push(0);
    message.extend_from_slice(&Sha512::digest(data));
    message
}

fn mldsa(seed: &[u8; 2 * SEED]) -> ExpandedSigningKey<MlDsa44> {
    let mut first = Zeroizing::new([0u8; SEED]);
    first.copy_from_slice(&seed[..SEED]);
    ExpandedSigningKey::<MlDsa44>::from_seed(&B32::from(*first))
}

fn ed25519(seed: &[u8; 2 * SEED]) -> ed25519_dalek::SigningKey {
    let mut second = Zeroizing::new([0u8; SEED]);
    second.copy_from_slice(&seed[SEED..]);
    ed25519_dalek::SigningKey::from_bytes(&second)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> Vec<u8> {
        let digits: Vec<u8> = text.bytes().filter(u8::is_ascii_hexdigit).collect();
        digits.chunks(2).map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()).collect()
    }

    /// The example key in draft-ietf-sshm-composite-sigs-01, Appendix B.
    #[test]
    fn matches_the_drafts_example_key() {
        let seed: [u8; 64] = Sha512::digest(b"Astride of a grave and a difficult birth").into();
        assert_eq!(&seed[..4], &hex("2f0fd808")[..]);
        let key = Keypair::from_seed(Zeroizing::new(seed));
        let blob = key.public_blob();
        assert_eq!(blob.len(), 1371);
        assert_eq!(&blob[..0x20], &hex("0000 0013 7373 682d 6d6c 6473 6134 342d 6564 3235 3531 3900 0005 4010 b668 2b47")[..]);
        assert_eq!(&blob[0x550..], &hex("4a25 403f 4776 c7f8 01e6 ee")[..]);
        // The draft's SSHFP record: SHA-256 of the whole public key.
        use sha2::Sha256;
        assert_eq!(Sha256::digest(&blob).to_vec(), hex("2eb99bdc32f68032042d5e9865fac1b6a90496ffe7f5f1099c46822fa2287928"));
    }

    #[test]
    fn signs_and_checks() {
        let key = Keypair::random();
        let signature = key.sign(b"session");
        assert_eq!(signature.len(), 4 + NAME.len() + 4 + MLDSA_SIGNATURE + 64);
        assert!(verify(&key.public_blob(), b"session", &signature));
        assert!(!verify(&key.public_blob(), b"other", &signature));
        // Either half alone failing breaks the whole signature.
        for at in [signature.len() - 10, 4 + NAME.len() + 4 + 10] {
            let mut broken = signature.clone();
            broken[at] ^= 1;
            assert!(!verify(&key.public_blob(), b"session", &broken));
        }
    }

    /// What `ssh-keygen -Y sign` signs: the SSHSIG preamble, then the message's SHA-512.
    fn sshsig_data(namespace: &str, message: &[u8]) -> Vec<u8> {
        let mut data = b"SSHSIG".to_vec();
        put_string(&mut data, namespace.as_bytes());
        put_string(&mut data, b"");
        put_string(&mut data, b"sha512");
        put_string(&mut data, &Sha512::digest(message));
        data
    }

    /// A signature `ssh-keygen -Y sign -n git` (OpenSSH 10.6p2) made on "hello\n".
    #[test]
    fn checks_a_signature_openssh_made() {
        use base64ct::{Base64, Encoding};
        let armored = include_str!("testdata/mldsa_hello.sig");
        let base64: String = armored.lines().filter(|line| !line.starts_with("-----")).collect();
        let bytes = Base64::decode_vec(&base64).unwrap();
        let mut rest = bytes.strip_prefix(b"SSHSIG").unwrap();
        assert_eq!(container::take_u32(&mut rest), Some(1));
        let public = take_string(&mut rest).unwrap();
        assert_eq!(take_string(&mut rest).unwrap(), b"git");
        take_string(&mut rest).unwrap();
        assert_eq!(take_string(&mut rest).unwrap(), b"sha512");
        let signature = take_string(&mut rest).unwrap();

        let file = container::read(include_str!("testdata/mldsa_plain")).unwrap();
        assert_eq!(public, file.public());
        assert!(verify(&public, &sshsig_data("git", b"hello\n"), &signature));
        assert!(!verify(&public, &sshsig_data("file", b"hello\n"), &signature));
        // And the same key, read from its file, makes signatures that check the same way.
        let (key, _) = open(&file, None).unwrap();
        assert!(verify(&public, b"x", &key.sign(b"x")));
    }

    /// Writes a key and a `ssh-keygen -Y` signature made here into `KEYCOVE_PQ_OUT`, for
    /// `ssh-keygen -Y check-novalidate -n git -f key.pub -s hello.sig < hello` to check.
    #[test]
    #[ignore]
    fn writes_a_signature_for_openssh() {
        use base64ct::{Base64, Encoding};
        let dir = std::path::PathBuf::from(std::env::var("KEYCOVE_PQ_OUT").unwrap());
        let key = Keypair::random();
        let signature = key.sign(&sshsig_data("git", b"hello\n"));
        let mut bytes = b"SSHSIG".to_vec();
        bytes.extend_from_slice(&1u32.to_be_bytes());
        put_string(&mut bytes, &key.public_blob());
        put_string(&mut bytes, b"git");
        put_string(&mut bytes, b"");
        put_string(&mut bytes, b"sha512");
        put_string(&mut bytes, &signature);
        let base64 = Base64::encode_string(&bytes);
        let lines: Vec<&str> = base64.as_bytes().chunks(70).map(|line| std::str::from_utf8(line).unwrap()).collect();
        let armored = format!("-----BEGIN SSH SIGNATURE-----\n{}\n-----END SSH SIGNATURE-----\n", lines.join("\n"));
        std::fs::write(dir.join("hello.sig"), armored).unwrap();
        std::fs::write(dir.join("hello"), b"hello\n").unwrap();
        let public = format!("{NAME} {} keycove\n", Base64::encode_string(&key.public_blob()));
        std::fs::write(dir.join("key.pub"), public).unwrap();
        // The private key files too, for `ssh-keygen -y` to read.
        std::fs::write(dir.join("key"), key.to_openssh("keycove", None).unwrap().as_bytes()).unwrap();
        std::fs::write(dir.join("key_enc"), key.to_openssh("keycove", Some("parola")).unwrap().as_bytes()).unwrap();
    }
}

