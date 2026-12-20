//! The vault's label: its profile's name (masked) and colour, so a device joining from an account
//! that holds several vaults can tell them apart before typing a password.
//!
//! One small file per vault (`names::label`), PLAINTEXT JSON readable without the vault key:
//! `{ "name": "K•••••l", "color": 8150271, "changed_at": 1797564116599 }`. The name is masked
//! before it is written ([`mask`]), so the account never holds it whole. A device writes the file
//! when its profile's name or colour changed since it last wrote it (or when there is none); the
//! last writer wins. Builds from before it ignore the file: they only read snapshots, the look and
//! the picture by name.

use serde::{Deserialize, Serialize};

/// How many characters a masked name shows at most.
pub const MAX_SHOWN: usize = 24;
/// What stands for each hidden character.
const HIDDEN: char = '•';

/// The label file's JSON, the same on every platform.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Label {
    /// The profile's name, already masked ([`mask`]).
    pub name: String,
    /// The profile's colour, 0xRRGGBB; `None` when the device doesn't have one.
    #[serde(default)]
    pub color: Option<u32>,
    /// Unix ms of the write.
    #[serde(default)]
    pub changed_at: i64,
}

impl Label {
    /// The label for a profile named `name` (masked here) with `color`; `None` for an empty name.
    pub fn of(name: &str, color: Option<u32>) -> Option<Label> {
        let name = mask(name);
        (!name.is_empty()).then_some(Label { name, color, changed_at: 0 })
    }

    pub fn parse(bytes: &[u8]) -> Option<Label> {
        serde_json::from_slice(bytes).ok()
    }

    pub fn to_json(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// Whether `other` says the same, whenever it was written.
    pub(crate) fn same(&self, other: &Label) -> bool {
        self.name == other.name && self.color == other.color
    }
}

/// `name` with its first and last character kept and each one between them hidden:
/// "Kişisel" → "K•••••l". Trimmed first; one character stays as it is, two become the first and
/// one "•"; at most [`MAX_SHOWN`] characters come out (a longer name hides fewer of its middle
/// ones, so its length isn't told either).
pub fn mask(name: &str) -> String {
    let chars: Vec<char> = name.trim().chars().collect();
    match chars.as_slice() {
        [] => String::new(),
        [only] => only.to_string(),
        [first, _] => format!("{first}{HIDDEN}"),
        [first, middle @ .., last] => {
            let hidden = middle.len().min(MAX_SHOWN - 2);
            let mut masked = String::with_capacity(hidden * HIDDEN.len_utf8() + 8);
            masked.push(*first);
            masked.extend(std::iter::repeat_n(HIDDEN, hidden));
            masked.push(*last);
            masked
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_all_but_the_ends() {
        assert_eq!(mask("Kişisel"), "K•••••l");
        assert_eq!(mask("  İş  "), "İ•");
        assert_eq!(mask("Ö"), "Ö");
        assert_eq!(mask("abc"), "a•c");
        assert_eq!(mask("   "), "");
        assert_eq!(mask(""), "");
        assert_eq!(mask("Şirket hesabı"), "Ş•••••••••••ı");
        let long = mask(&"x".repeat(60));
        assert_eq!(long.chars().count(), MAX_SHOWN);
        assert!(long.starts_with('x') && long.ends_with('x'));
        assert_eq!(mask(&"y".repeat(24)).chars().count(), 24);
        assert_eq!(mask(&"y".repeat(25)).chars().count(), 24);
    }

    #[test]
    fn reads_what_it_writes_and_forgives_missing_fields() {
        let label = Label { changed_at: 5, ..Label::of("Work", Some(0x10B981)).unwrap() };
        assert_eq!(label.name, "W••k");
        assert_eq!(Label::parse(&label.to_json()), Some(label));
        assert_eq!(Label::parse(br#"{"name":"A"}"#), Some(Label { name: "A".into(), color: None, changed_at: 0 }));
        assert_eq!(Label::parse(br#"{"name":"A","color":null,"changed_at":1,"later":true}"#).unwrap().changed_at, 1);
        assert_eq!(Label::parse(b"not json"), None);
        assert_eq!(Label::of(" ", Some(1)), None);
    }
}
