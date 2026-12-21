// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

use keycove_crypto::SecretBytes;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use zeroize::Zeroize;

/// Text that must not linger in memory. Deserialises straight into `SecretBytes`.
pub struct SecretString(SecretBytes);

impl SecretString {
    pub fn new(text: &str) -> Self {
        Self(SecretBytes::from_slice(text.as_bytes()))
    }

    /// Takes ownership of `text` and wipes it.
    pub fn from_string(mut text: String) -> Self {
        let secret = Self::new(&text);
        text.zeroize();
        secret
    }

    pub fn from_secret(bytes: SecretBytes) -> crate::Result<Self> {
        bytes.expose_str()?;
        Ok(Self(bytes))
    }

    pub fn expose(&self) -> &str {
        // Only ever built from valid UTF-8.
        self.0.expose_str().unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn try_clone(&self) -> Self {
        Self(self.0.try_clone())
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretString([REDACTED])")
    }
}

impl PartialEq for SecretString {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl Eq for SecretString {}

impl Serialize for SecretString {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.expose())
    }
}

impl<'de> Deserialize<'de> for SecretString {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SecretVisitor;

        impl Visitor<'_> for SecretVisitor {
            type Value = SecretString;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a string")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<SecretString, E> {
                Ok(SecretString::new(value))
            }

            fn visit_string<E: de::Error>(self, value: String) -> Result<SecretString, E> {
                Ok(SecretString::from_string(value))
            }
        }

        deserializer.deserialize_str(SecretVisitor)
    }
}
