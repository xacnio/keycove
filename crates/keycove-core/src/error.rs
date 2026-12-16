#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The master password or Secret Key is wrong (deliberately not saying which).
    #[error("the master password or Secret Key is wrong")]
    WrongCredentials,
    #[error("this vault was made by a newer Keycove (format {0})")]
    UnsupportedFormat(u32),
    #[error("the vault file is damaged: {0}")]
    Corrupt(&'static str),
    #[error("a vault already exists there")]
    AlreadyExists,
    #[error("item not found")]
    NotFound,
    #[error("the protected section is locked")]
    SectionLocked,
    #[error("invalid authenticator setup: {0}")]
    InvalidTotp(&'static str),
    #[error("sync: {0}")]
    Sync(&'static str),
    #[error("invalid generator settings: {0}")]
    InvalidRules(&'static str),
    #[error(transparent)]
    Crypto(#[from] keycove_crypto::Error),
    #[error("storage: {0}")]
    Storage(#[from] rusqlite::Error),
}

pub type Result<T> = std::result::Result<T, Error>;
