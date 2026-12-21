// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! JSON tree that wipes its text on drop. `serde_json::Value` would leave secrets in freed memory.

use crate::SecretString;
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use std::fmt;
use zeroize::Zeroizing;

pub(super) enum Loose {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(Zeroizing<String>),
    List(Vec<Loose>),
    Map(Vec<(String, Loose)>),
}

impl Loose {
    /// `None` when it isn't JSON.
    pub(super) fn parse(bytes: &[u8]) -> Option<Loose> {
        serde_json::from_slice(bytes).ok()
    }

    pub(super) fn get(&self, key: &str) -> Option<&Loose> {
        match self {
            Loose::Map(entries) => entries.iter().find(|(name, _)| name == key).map(|(_, value)| value),
            _ => None,
        }
    }

    /// Empty for non-objects.
    pub(super) fn entries(&self) -> &[(String, Loose)] {
        match self {
            Loose::Map(entries) => entries,
            _ => &[],
        }
    }

    pub(super) fn is_map(&self) -> bool {
        matches!(self, Loose::Map(_))
    }

    /// Trimmed; `None` when empty or not text.
    pub(super) fn str(&self) -> Option<&str> {
        match self {
            Loose::Text(text) => Some(text.trim()).filter(|text| !text.is_empty()),
            _ => None,
        }
    }

    pub(super) fn text(&self, key: &str) -> Option<&str> {
        self.get(key)?.str()
    }

    pub(super) fn secret(&self, key: &str) -> Option<SecretString> {
        self.text(key).map(SecretString::new)
    }

    /// Numbers and booleans as written. `None` when empty.
    pub(super) fn scalar(&self) -> Option<Zeroizing<String>> {
        let text = match self {
            Loose::Text(text) => return self.str().is_some().then(|| Zeroizing::new(text.trim().to_owned())),
            Loose::Bool(value) => value.to_string(),
            Loose::Int(value) => value.to_string(),
            Loose::Float(value) => value.to_string(),
            _ => return None,
        };
        Some(Zeroizing::new(text))
    }

    /// Also accepts numbers written as text.
    pub(super) fn int(&self) -> Option<i64> {
        match self {
            Loose::Int(value) => Some(*value),
            Loose::Float(value) if value.is_finite() => Some(*value as i64),
            Loose::Text(text) => text.trim().parse().ok(),
            _ => None,
        }
    }

    /// `true`, also when written as text.
    pub(super) fn truthy(&self) -> bool {
        match self {
            Loose::Bool(value) => *value,
            Loose::Int(value) => *value != 0,
            Loose::Text(text) => text.trim().eq_ignore_ascii_case("true"),
            _ => false,
        }
    }

    /// Empty when missing.
    pub(super) fn list(&self, key: &str) -> &[Loose] {
        match self.get(key) {
            Some(Loose::List(items)) => items,
            _ => &[],
        }
    }
}

impl<'de> Deserialize<'de> for Loose {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct LooseVisitor;

        impl<'de> Visitor<'de> for LooseVisitor {
            type Value = Loose;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("JSON")
            }

            fn visit_bool<E: de::Error>(self, value: bool) -> Result<Loose, E> {
                Ok(Loose::Bool(value))
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Loose, E> {
                Ok(Loose::Int(value))
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Loose, E> {
                Ok(i64::try_from(value).map_or(Loose::Float(value as f64), Loose::Int))
            }

            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Loose, E> {
                Ok(Loose::Float(value))
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Loose, E> {
                Ok(Loose::Text(Zeroizing::new(value.to_owned())))
            }

            fn visit_string<E: de::Error>(self, value: String) -> Result<Loose, E> {
                Ok(Loose::Text(Zeroizing::new(value)))
            }

            fn visit_unit<E: de::Error>(self) -> Result<Loose, E> {
                Ok(Loose::Null)
            }

            fn visit_none<E: de::Error>(self) -> Result<Loose, E> {
                Ok(Loose::Null)
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Loose, A::Error> {
                let mut items = Vec::new();
                while let Some(item) = seq.next_element()? {
                    items.push(item);
                }
                Ok(Loose::List(items))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Loose, A::Error> {
                let mut entries = Vec::new();
                while let Some((key, value)) = map.next_entry::<String, Loose>()? {
                    entries.push((key, value));
                }
                Ok(Loose::Map(entries))
            }
        }

        deserializer.deserialize_any(LooseVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::Loose;

    #[test]
    fn reads_json_with_secret_text() {
        let doc = Loose::parse(br#"{"a": " x ", "n": 3, "b": true, "l": [1, "2"], "o": {"k": null}}"#).unwrap();
        assert_eq!(doc.text("a"), Some("x"));
        assert_eq!(doc.get("n").and_then(Loose::int), Some(3));
        assert!(doc.get("b").unwrap().truthy());
        assert_eq!(doc.list("l").len(), 2);
        assert_eq!(doc.list("l")[1].int(), Some(2));
        assert!(doc.get("o").unwrap().is_map());
        assert!(doc.text("missing").is_none());
        assert!(Loose::parse(b"not json").is_none());
    }
}
