// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

use keycove_i18n::{t, tr};

#[derive(Debug)]
pub enum Error {
    /// Wrong master password or Secret Key (deliberately not saying which).
    WrongCredentials,
    UnsupportedFormat(u32),
    Corrupt(&'static str),
    AlreadyExists,
    NotFound,
    SectionLocked,
    InvalidTotp(&'static str),
    Sync(&'static str),
    InvalidRules(&'static str),
    /// Passkey data that can't be used: no relying party, a bad key.
    InvalidPasskey(&'static str),
    /// A file larger than [`crate::vault::files::MAX_FILE_SIZE`].
    FileTooLarge,
    /// A new master or section password breaks the rules ([`crate::strength`]).
    NewPassword(crate::strength::PasswordProblem),
    /// A screen capture allowance that ends in the past or too far ahead.
    InvalidAllowance,
    /// Attached files another device added haven't downloaded yet.
    FilesNotDownloaded,
    Crypto(keycove_crypto::Error),
    Storage(rusqlite::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WrongCredentials => f.write_str(t("Incorrect master password or Secret Key.")),
            Self::UnsupportedFormat(version) => f.write_str(&tr!("This vault was created with a newer version of Keycove (format {version})", version)),
            Self::Corrupt(reason) => f.write_str(&tr!("Damaged vault file: {reason}", reason)),
            Self::AlreadyExists => f.write_str(t("A vault already exists here")),
            Self::NotFound => f.write_str(t("Item not found")),
            Self::SectionLocked => f.write_str(t("Protected section is locked")),
            Self::InvalidTotp(reason) => f.write_str(&tr!("Invalid Authenticator settings: {reason}", reason)),
            Self::Sync(reason) => f.write_str(&tr!("Sync: {reason}", reason)),
            Self::InvalidRules(reason) => f.write_str(&tr!("Invalid generator settings: {reason}", reason)),
            Self::InvalidPasskey(reason) => f.write_str(&tr!("Invalid passkey: {reason}", reason)),
            Self::FileTooLarge => f.write_str(t("The file is too large. Files can be up to 10 MB.")),
            Self::NewPassword(problem) => f.write_str(&problem.message()),
            Self::InvalidAllowance => f.write_str(t("Screen capture can only be allowed until a time within the next 24 hours")),
            Self::FilesNotDownloaded => f.write_str(t("Some attached files haven’t downloaded yet. Sync, then try again.")),
            Self::Crypto(error) => error.fmt(f),
            Self::Storage(reason) => f.write_str(&tr!("Storage: {reason}", reason)),
        }
    }
}

impl Error {
    /// Code for the problem log, without any text from the vault. `None` for what the user can put
    /// right (a wrong password, a file too large): that is no fault of the app.
    pub fn problem_code(&self) -> Option<String> {
        match self {
            Self::UnsupportedFormat(version) => Some(format!("vault-format-{version}")),
            Self::Corrupt(reason) => Some(format!("vault-corrupt:{reason}")),
            Self::Sync(reason) => Some(format!("vault-sync:{reason}")),
            Self::InvalidPasskey(reason) => Some(format!("passkey:{reason}")),
            Self::Crypto(error) => Some(format!("crypto-{error:?}")),
            Self::Storage(rusqlite::Error::SqliteFailure(failure, _)) => Some(format!("sqlite-{}", failure.extended_code)),
            Self::Storage(_) => Some("sqlite".to_owned()),
            Self::WrongCredentials
            | Self::AlreadyExists
            | Self::NotFound
            | Self::SectionLocked
            | Self::InvalidTotp(_)
            | Self::InvalidRules(_)
            | Self::FileTooLarge
            | Self::NewPassword(_)
            | Self::InvalidAllowance
            | Self::FilesNotDownloaded => None,
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Crypto(error) => error.source(),
            Self::Storage(error) => Some(error),
            _ => None,
        }
    }
}

impl From<keycove_crypto::Error> for Error {
    fn from(error: keycove_crypto::Error) -> Self {
        Self::Crypto(error)
    }
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
