//! SSH keys kept in the vault: reading what a pasted private key is, making new ones, and
//! answering SSH clients as their agent.
//!
//! Private keys arrive as text (OpenSSH's own format, or the older PEM RSA ones) and leave this
//! crate only as signatures. Nothing here touches the disk or the network.

pub mod agent;

use ssh_key::{Algorithm, HashAlg, LineEnding, PrivateKey, PublicKey};
use zeroize::Zeroizing;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum KeyError {
    #[error("Bu bir SSH özel anahtarı gibi görünmüyor.")]
    NotAKey,
    #[error("PuTTY anahtarı: PuTTYgen'de Conversions → Export OpenSSH key ile dışa aktarıp yapıştır.")]
    Putty,
    #[error("Şifreli PEM anahtarı okunamıyor; `ssh-keygen -p -f anahtar` ile OpenSSH biçimine çevir.")]
    EncryptedPem,
    #[error("Anahtar şifreli; parola cümlesini gir.")]
    NeedsPassphrase,
    #[error("Parola cümlesi bu anahtarı açmıyor.")]
    WrongPassphrase,
    #[error("Bu anahtar türü desteklenmiyor.")]
    Unsupported,
}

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
    let key = read(private_key)?;
    if key.is_encrypted()
        && let Some(passphrase) = passphrase.filter(|passphrase| !passphrase.is_empty())
    {
        key.decrypt(passphrase).map_err(|_| KeyError::WrongPassphrase)?;
    }
    info(&key)
}

/// The private key ready to sign: decrypted with the passphrase when it needs one.
pub(crate) fn unlock(private_key: &str, passphrase: Option<&str>) -> Result<PrivateKey, KeyError> {
    let key = read(private_key)?;
    if !key.is_encrypted() {
        return Ok(key);
    }
    let passphrase = passphrase.filter(|passphrase| !passphrase.is_empty()).ok_or(KeyError::NeedsPassphrase)?;
    key.decrypt(passphrase).map_err(|_| KeyError::WrongPassphrase)
}

fn read(private_key: &str) -> Result<PrivateKey, KeyError> {
    let text = private_key.trim();
    if text.starts_with("PuTTY-User-Key-File") {
        return Err(KeyError::Putty);
    }
    if text.contains("BEGIN OPENSSH PRIVATE KEY") {
        return PrivateKey::from_openssh(text).map_err(|_| KeyError::NotAKey);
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
        return PrivateKey::new(ssh_key::private::KeypairData::Rsa(keypair), "").map_err(|_| KeyError::Unsupported);
    }
    Err(KeyError::NotAKey)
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

/// A new Ed25519 key, in OpenSSH's format, protected by `passphrase` when one is given.
pub fn generate(comment: &str, passphrase: Option<&str>) -> Result<(Zeroizing<String>, KeyInfo), KeyError> {
    let mut rng = ssh_key::rand_core::OsRng;
    let mut key = PrivateKey::random(&mut rng, Algorithm::Ed25519).map_err(|_| KeyError::Unsupported)?;
    key.set_comment(comment);
    let info = info(&key)?;
    let key = match passphrase.filter(|passphrase| !passphrase.is_empty()) {
        Some(passphrase) => key.encrypt(&mut rng, passphrase).map_err(|_| KeyError::Unsupported)?,
        None => key,
    };
    let text = key.to_openssh(LineEnding::LF).map_err(|_| KeyError::Unsupported)?;
    Ok((text, KeyInfo { encrypted: key.is_encrypted(), ..info }))
}

/// The public key in the agent protocol's wire form, from its `authorized_keys` line.
pub fn public_blob(public_key: &str) -> Option<Vec<u8>> {
    PublicKey::from_openssh(public_key.trim()).ok()?.to_bytes().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_and_reads_back_a_key() {
        let (private, made) = generate("alperen@laptop", None).unwrap();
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
        let (private, made) = generate("x", Some("doğru parola")).unwrap();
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
}
