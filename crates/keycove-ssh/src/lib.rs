//! SSH keys kept in the vault: reading what a pasted private key is, making new ones, and
//! answering SSH clients as their agent.
//!
//! Private keys arrive as text (OpenSSH's own format, or the older PEM RSA ones) and leave this
//! crate only as signatures. Nothing here touches the disk or the network.

use keycove_i18n::t;
pub mod agent;
mod container;
mod hybrid;

use base64ct::{Base64, Base64Unpadded, Encoding};
use sha2::{Digest, Sha256};
use ssh_key::{Algorithm, HashAlg, LineEnding, PrivateKey, PublicKey};
use zeroize::Zeroizing;

#[derive(Debug, PartialEq, Eq)]
pub enum KeyError {
    NotAKey,
    Putty,
    EncryptedPem,
    NeedsPassphrase,
    WrongPassphrase,
    Unsupported,
    OldHybrid,
}

impl std::fmt::Display for KeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAKey => f.write_str(t("This doesn’t look like an SSH private key.")),
            Self::Putty => f.write_str(t("This is a PuTTY key. In PuTTYgen, choose Conversions → Export OpenSSH key, then paste the exported key.")),
            Self::EncryptedPem => f.write_str(t("Can’t read this encrypted PEM key. Convert it to OpenSSH format with `ssh-keygen -p -f key`.")),
            Self::NeedsPassphrase => f.write_str(t("This key is encrypted. Enter its passphrase.")),
            Self::WrongPassphrase => f.write_str(t("Incorrect passphrase for this key.")),
            Self::Unsupported => f.write_str(t("This key type isn’t supported.")),
            Self::OldHybrid => f.write_str(t("This experimental ML-DSA key from OpenSSH 10.4 is no longer accepted by OpenSSH 10.6. Generate a new key.")),
        }
    }
}

impl std::error::Error for KeyError {}

/// What a private key is, shown with it and kept beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyInfo {
    /// "ED25519", "RSA 4096", "ECDSA P-256".
    pub kind: String,
    /// `SHA256:…`, as `ssh-keygen -l` prints it.
    pub fingerprint: String,
    /// The line for `authorized_keys`: `ssh-ed25519 AAAA… comment`.
    pub public_key: String,
    pub comment: String,
    /// Protected by a passphrase.
    pub encrypted: bool,
}

/// Reads a pasted private key. An OpenSSH key shows its public half even while encrypted; the
/// passphrase, when given, is checked.
pub fn inspect(private_key: &str, passphrase: Option<&str>) -> Result<KeyInfo, KeyError> {
    let passphrase = passphrase.filter(|passphrase| !passphrase.is_empty());
    match read(private_key)? {
        Read::Classic(key) => {
            if key.is_encrypted()
                && let Some(passphrase) = passphrase
            {
                key.decrypt(passphrase).map_err(|_| KeyError::WrongPassphrase)?;
            }
            info(&key)
        }
        Read::Hybrid(file) => {
            let comment = match (file.encrypted(), passphrase) {
                (true, None) => String::new(),
                _ => hybrid::open(&file, passphrase)?.1,
            };
            Ok(KeyInfo {
                kind: HYBRID_KIND.into(),
                fingerprint: fingerprint(file.public()),
                public_key: authorized_key(hybrid::NAME, file.public(), &comment),
                comment,
                encrypted: file.encrypted(),
            })
        }
    }
}

const HYBRID_KIND: &str = "ML-DSA-44 + ED25519";

/// A private key ready to sign.
#[derive(Debug)]
pub(crate) enum Unlocked {
    Classic(Box<PrivateKey>),
    /// ML-DSA-44 and Ed25519 together, post-quantum.
    Hybrid(hybrid::Keypair),
}

/// The private key ready to sign: decrypted with the passphrase when it needs one.
pub(crate) fn unlock(private_key: &str, passphrase: Option<&str>) -> Result<Unlocked, KeyError> {
    let passphrase = passphrase.filter(|passphrase| !passphrase.is_empty());
    match read(private_key)? {
        Read::Hybrid(file) => Ok(Unlocked::Hybrid(hybrid::open(&file, passphrase)?.0)),
        Read::Classic(key) if !key.is_encrypted() => Ok(Unlocked::Classic(key)),
        Read::Classic(key) => {
            let passphrase = passphrase.ok_or(KeyError::NeedsPassphrase)?;
            key.decrypt(passphrase).map(|key| Unlocked::Classic(Box::new(key))).map_err(|_| KeyError::WrongPassphrase)
        }
    }
}

enum Read {
    Classic(Box<PrivateKey>),
    Hybrid(container::File),
}

fn read(private_key: &str) -> Result<Read, KeyError> {
    let text = private_key.trim();
    if text.starts_with("PuTTY-User-Key-File") {
        return Err(KeyError::Putty);
    }
    if text.contains("BEGIN OPENSSH PRIVATE KEY") {
        if let Ok(key) = PrivateKey::from_openssh(text) {
            return Ok(Read::Classic(Box::new(key)));
        }
        let file = container::read(text).ok_or(KeyError::NotAKey)?;
        return match file.algorithm().as_deref() {
            Some(hybrid::NAME) => Ok(Read::Hybrid(file)),
            Some(hybrid::OLD_NAME) => Err(KeyError::OldHybrid),
            Some(_) => Err(KeyError::Unsupported),
            None => Err(KeyError::NotAKey),
        };
    }
    if text.contains("BEGIN ENCRYPTED PRIVATE KEY") || text.contains("Proc-Type: 4,ENCRYPTED") {
        return Err(KeyError::EncryptedPem);
    }
    if text.contains("BEGIN RSA PRIVATE KEY") || text.contains("BEGIN PRIVATE KEY") {
        use rsa::pkcs1::DecodeRsaPrivateKey;
        use rsa::pkcs8::DecodePrivateKey;
        let rsa = rsa::RsaPrivateKey::from_pkcs1_pem(text)
            .or_else(|_| rsa::RsaPrivateKey::from_pkcs8_pem(text))
            .map_err(|_| KeyError::Unsupported)?;
        let keypair = ssh_key::private::RsaKeypair::try_from(rsa).map_err(|_| KeyError::Unsupported)?;
        return PrivateKey::new(ssh_key::private::KeypairData::Rsa(keypair), "").map(|key| Read::Classic(Box::new(key))).map_err(|_| KeyError::Unsupported);
    }
    Err(KeyError::NotAKey)
}

/// `SHA256:…`, as `ssh-keygen -l` prints it.
fn fingerprint(blob: &[u8]) -> String {
    format!("SHA256:{}", Base64Unpadded::encode_string(&Sha256::digest(blob)))
}

/// The `authorized_keys` line: `type base64 comment`.
fn authorized_key(kind: &str, blob: &[u8], comment: &str) -> String {
    let mut line = format!("{kind} {}", Base64::encode_string(blob));
    if !comment.is_empty() {
        line.push(' ');
        line.push_str(comment);
    }
    line
}

fn info(key: &PrivateKey) -> Result<KeyInfo, KeyError> {
    let public = key.public_key();
    Ok(KeyInfo {
        kind: kind_name(public),
        fingerprint: public.fingerprint(HashAlg::Sha256).to_string(),
        public_key: public.to_openssh().map_err(|_| KeyError::Unsupported)?,
        comment: key.comment().to_owned(),
        encrypted: key.is_encrypted(),
    })
}

fn kind_name(public: &PublicKey) -> String {
    match public.algorithm() {
        Algorithm::Ed25519 => "ED25519".into(),
        Algorithm::Rsa { .. } => match public.key_data().rsa() {
            Some(rsa) => format!("RSA {}", rsa.n.as_positive_bytes().map_or(0, |bytes| bytes.len() * 8)),
            None => "RSA".into(),
        },
        Algorithm::Ecdsa { curve } => format!("ECDSA {}", curve.as_str().trim_start_matches("nist").to_uppercase()),
        other => other.as_str().to_uppercase(),
    }
}

/// The kinds of key Keycove makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewKey {
    Ed25519,
    /// ML-DSA-44 with Ed25519 (`ssh-mldsa44-ed25519`): safe against quantum computers too, but
    /// only OpenSSH 10.6 and later know it.
    PostQuantum,
}

/// The comment a new key gets from its item's title: the title trimmed, `keycove` when blank.
pub fn comment_for(title: &str) -> String {
    let title = title.trim();
    if title.is_empty() { "keycove".to_owned() } else { title.to_owned() }
}

/// A new key, in OpenSSH's format, protected by `passphrase` when one is given.
pub fn generate(kind: NewKey, comment: &str, passphrase: Option<&str>) -> Result<(Zeroizing<String>, KeyInfo), KeyError> {
    let passphrase = passphrase.filter(|passphrase| !passphrase.is_empty());
    if kind == NewKey::PostQuantum {
        let key = hybrid::Keypair::random();
        let text = key.to_openssh(comment, passphrase)?;
        let blob = key.public_blob();
        let info = KeyInfo {
            kind: HYBRID_KIND.into(),
            fingerprint: fingerprint(&blob),
            public_key: authorized_key(hybrid::NAME, &blob, comment),
            comment: comment.to_owned(),
            encrypted: passphrase.is_some(),
        };
        return Ok((text, info));
    }
    let mut rng = ssh_key::rand_core::OsRng;
    let mut key = PrivateKey::random(&mut rng, Algorithm::Ed25519).map_err(|_| KeyError::Unsupported)?;
    key.set_comment(comment);
    let info = info(&key)?;
    let key = match passphrase {
        Some(passphrase) => key.encrypt(&mut rng, passphrase).map_err(|_| KeyError::Unsupported)?,
        None => key,
    };
    let text = key.to_openssh(LineEnding::LF).map_err(|_| KeyError::Unsupported)?;
    Ok((text, KeyInfo { encrypted: key.is_encrypted(), ..info }))
}

/// The public key in the agent protocol's wire form, from its `authorized_keys` line.
pub fn public_blob(public_key: &str) -> Option<Vec<u8>> {
    if let Ok(key) = PublicKey::from_openssh(public_key.trim()) {
        return key.to_bytes().ok();
    }
    // Types ssh-key cannot name: the blob must start with the type the line names.
    let mut parts = public_key.split_whitespace();
    let (kind, base64) = (parts.next()?, parts.next()?);
    if kind != hybrid::NAME {
        return None;
    }
    let blob = Base64::decode_vec(base64).ok()?;
    let mut rest = blob.as_slice();
    (container::take_string(&mut rest)? == kind.as_bytes()).then_some(blob)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_comment_is_the_trimmed_title() {
        assert_eq!(comment_for("  Prod server 
"), "Prod server");
        assert_eq!(comment_for(" "), "keycove");
    }

    #[test]
    fn makes_and_reads_back_a_key() {
        let (private, made) = generate(NewKey::Ed25519, "alperen@laptop", None).unwrap();
        assert!(private.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----"));
        let read = inspect(&private, None).unwrap();
        assert_eq!(read, made);
        assert_eq!(read.kind, "ED25519");
        assert!(read.fingerprint.starts_with("SHA256:"));
        assert!(read.public_key.starts_with("ssh-ed25519 AAAA") && read.public_key.ends_with(" alperen@laptop"));
        assert!(public_blob(&read.public_key).is_some());
    }

    #[test]
    fn an_encrypted_key_shows_itself_and_checks_the_passphrase() {
        let (private, made) = generate(NewKey::Ed25519, "x", Some("doğru parola")).unwrap();
        assert!(made.encrypted);
        let shown = inspect(&private, None).unwrap();
        assert_eq!(shown.fingerprint, made.fingerprint);
        assert_eq!(inspect(&private, Some("yanlış")), Err(KeyError::WrongPassphrase));
        assert!(inspect(&private, Some("doğru parola")).is_ok());
        assert_eq!(unlock(&private, None).unwrap_err(), KeyError::NeedsPassphrase);
        assert!(unlock(&private, Some("doğru parola")).is_ok());
    }

    #[test]
    fn says_what_is_wrong_with_other_text() {
        assert_eq!(inspect("merhaba", None), Err(KeyError::NotAKey));
        assert_eq!(inspect("PuTTY-User-Key-File-3: ssh-ed25519\n", None), Err(KeyError::Putty));
        assert_eq!(
            inspect("-----BEGIN RSA PRIVATE KEY-----\nProc-Type: 4,ENCRYPTED\n-----END RSA PRIVATE KEY-----", None),
            Err(KeyError::EncryptedPem)
        );
    }

    #[test]
    fn reads_an_old_pem_rsa_key() {
        use rsa::pkcs1::EncodeRsaPrivateKey;
        let mut rng = ssh_key::rand_core::OsRng;
        let rsa = rsa::RsaPrivateKey::new(&mut rng, 2048).unwrap();
        let pem = rsa.to_pkcs1_pem(rsa::pkcs1::LineEnding::LF).unwrap();
        let read = inspect(&pem, None).unwrap();
        assert_eq!(read.kind, "RSA 2048");
        assert!(read.public_key.starts_with("ssh-rsa AAAA"));
    }

    const PLAIN: &str = include_str!("testdata/mldsa_plain");
    const PLAIN_PUB: &str = include_str!("testdata/mldsa_plain.pub");
    const ENCRYPTED: &str = include_str!("testdata/mldsa_encrypted");

    /// Keys made by `ssh-keygen -t mldsa44-ed25519` (OpenSSH 10.6p2).
    #[test]
    fn reads_openssh_post_quantum_keys() {
        let read = inspect(PLAIN, None).unwrap();
        assert_eq!(read.kind, "ML-DSA-44 + ED25519");
        assert_eq!(read.fingerprint, "SHA256:cUkwZP5ciiH8KTh8cmuYlD2dpyWPlj7EO0p/9+rZdeI");
        assert_eq!(read.public_key, PLAIN_PUB.trim());
        assert_eq!(read.comment, "plain@test");
        assert!(!read.encrypted);
        assert!(matches!(unlock(PLAIN, None), Ok(Unlocked::Hybrid(_))));

        let shown = inspect(ENCRYPTED, None).unwrap();
        assert!(shown.encrypted);
        assert_eq!(shown.fingerprint, "SHA256:nxCro/d9jIS6aG8/Ddil4TLSCEgsMm2WHUxYOik2m6U");
        assert_eq!(inspect(ENCRYPTED, Some("yanlış")), Err(KeyError::WrongPassphrase));
        assert_eq!(unlock(ENCRYPTED, None).unwrap_err(), KeyError::NeedsPassphrase);
        assert_eq!(inspect(ENCRYPTED, Some("parola cümlesi")).unwrap().comment, "enc@test");
        assert!(unlock(ENCRYPTED, Some("parola cümlesi")).is_ok());
        assert_eq!(public_blob(&read.public_key).map(|blob| blob.len()), Some(1371));
    }

    #[test]
    fn makes_post_quantum_keys() {
        for passphrase in [None, Some("gizli")] {
            let (private, made) = generate(NewKey::PostQuantum, "pq@laptop", passphrase).unwrap();
            assert!(made.public_key.starts_with("ssh-mldsa44-ed25519 AAAAE3NzaC1tbGRzYTQ0LWVkMjU1MTkAAAVA"));
            assert!(made.public_key.ends_with(" pq@laptop"));
            assert_eq!(inspect(&private, passphrase).unwrap(), made);
            assert_eq!(made.encrypted, passphrase.is_some());
            assert!(private.lines().all(|line| line.len() <= 70));
        }
    }

    #[test]
    fn the_experimental_name_is_explained() {
        let (private, _) = generate(NewKey::PostQuantum, "", None).unwrap();
        // Rename the key type in the public half, as OpenSSH 10.4 wrote it.
        let file = container::read(&private).unwrap();
        let mut blob = Vec::new();
        container::put_string(&mut blob, hybrid::OLD_NAME.as_bytes());
        blob.extend_from_slice(&file.public()[4 + hybrid::NAME.len()..]);
        let old = container::write(&blob, hybrid::OLD_NAME, &[], "", None).unwrap();
        assert_eq!(inspect(&old, None), Err(KeyError::OldHybrid));
    }
}
