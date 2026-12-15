/// Errors carry no secret material and deliberately say little: a failed open never
/// reveals whether the key, the data or the context was wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("decryption failed")]
    Decrypt,
    #[error("unsupported format version {0}")]
    Version(u8),
    #[error("malformed data")]
    Malformed,
    #[error("key derivation parameters are out of the allowed range")]
    KdfParams,
    #[error("key derivation failed")]
    Kdf,
    #[error("invalid secret key")]
    InvalidSecretKey,
    #[error("invalid public key")]
    InvalidPublicKey,
    #[error("the system random number generator failed")]
    Rng,
}

pub type Result<T> = std::result::Result<T, Error>;
