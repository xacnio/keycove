// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

use keycove_i18n::{t, tr};

/// No secret material; a failed open never says whether key, data or context was wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Decrypt,
    Version(u8),
    Malformed,
    KdfParams,
    Kdf,
    InvalidSecretKey,
    InvalidPublicKey,
    Rng,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Decrypt => f.write_str(t("decryption failed")),
            Self::Version(version) => f.write_str(&tr!("unsupported format version {version}", version)),
            Self::Malformed => f.write_str(t("malformed data")),
            Self::KdfParams => f.write_str(t("key derivation parameters are out of the allowed range")),
            Self::Kdf => f.write_str(t("key derivation failed")),
            Self::InvalidSecretKey => f.write_str(t("invalid Secret Key")),
            Self::InvalidPublicKey => f.write_str(t("invalid public key")),
            Self::Rng => f.write_str(t("the system random number generator failed")),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
