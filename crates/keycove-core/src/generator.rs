//! Random passwords from the OS CSPRNG, built directly in protected memory.

use crate::{Error, Result, SecretString};
use keycove_crypto::SecretBytes;
use zeroize::Zeroize;

const LOWER: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
const UPPER: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &[u8] = b"0123456789";
const SYMBOLS: &[u8] = b"!@#$%^&*()-_=+[]{};:,.?/~";
/// Characters that are easy to misread when typed from a screen.
const AMBIGUOUS: &[u8] = b"0O1lI|`'\"";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasswordRules {
    pub length: usize,
    pub lowercase: bool,
    pub uppercase: bool,
    pub digits: bool,
    pub symbols: bool,
    pub avoid_ambiguous: bool,
}

impl Default for PasswordRules {
    fn default() -> Self {
        Self {
            length: 20,
            lowercase: true,
            uppercase: true,
            digits: true,
            symbols: true,
            avoid_ambiguous: false,
        }
    }
}

impl PasswordRules {
    pub const MIN_LENGTH: usize = 4;
    pub const MAX_LENGTH: usize = 128;

    fn classes(&self) -> Vec<Vec<u8>> {
        [
            (self.lowercase, LOWER),
            (self.uppercase, UPPER),
            (self.digits, DIGITS),
            (self.symbols, SYMBOLS),
        ]
        .into_iter()
        .filter(|(enabled, _)| *enabled)
        .map(|(_, set)| {
            set.iter()
                .copied()
                .filter(|c| !(self.avoid_ambiguous && AMBIGUOUS.contains(c)))
                .collect()
        })
        .collect()
    }

    /// Bits of entropy, ignoring the small loss from requiring one of each class.
    pub fn entropy_bits(&self) -> f64 {
        let pool: usize = self.classes().iter().map(Vec::len).sum();
        if pool == 0 {
            return 0.;
        }
        self.length as f64 * (pool as f64).log2()
    }
}

/// A password with at least one character from every enabled class, every position uniform.
pub fn generate(rules: &PasswordRules) -> Result<SecretString> {
    if !(PasswordRules::MIN_LENGTH..=PasswordRules::MAX_LENGTH).contains(&rules.length) {
        return Err(Error::InvalidRules("length out of range"));
    }
    let classes = rules.classes();
    if classes.is_empty() {
        return Err(Error::InvalidRules("no character classes"));
    }
    let pool: Vec<u8> = classes.concat();
    let mut out = SecretBytes::zeroed(rules.length);
    let bytes = out.expose_mut();
    // One from each class first, the rest from the whole pool, then shuffle the positions.
    for (slot, class) in bytes.iter_mut().zip(&classes) {
        *slot = class[uniform(class.len())?];
    }
    for slot in bytes.iter_mut().skip(classes.len()) {
        *slot = pool[uniform(pool.len())?];
    }
    for index in (1..bytes.len()).rev() {
        bytes.swap(index, uniform(index + 1)?);
    }
    SecretString::from_secret(out)
}

/// Uniform in `0..bound` by rejection sampling (no modulo bias).
fn uniform(bound: usize) -> Result<usize> {
    debug_assert!(bound > 0 && bound <= u32::MAX as usize);
    let bound = bound as u32;
    let zone = u32::MAX - (u32::MAX % bound);
    loop {
        let mut value = u32::from_le_bytes(keycove_crypto::random_array()?);
        if value < zone {
            let result = (value % bound) as usize;
            value.zeroize();
            return Ok(result);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_length_and_classes() {
        for length in [4, 20, 128] {
            let password = generate(&PasswordRules { length, ..Default::default() }).unwrap();
            let text = password.expose();
            assert_eq!(text.len(), length);
            assert!(text.bytes().any(|c| LOWER.contains(&c)));
            assert!(text.bytes().any(|c| UPPER.contains(&c)));
            assert!(text.bytes().any(|c| DIGITS.contains(&c)));
            assert!(text.bytes().any(|c| SYMBOLS.contains(&c)));
        }
    }

    #[test]
    fn digits_only_and_ambiguous() {
        let rules = PasswordRules {
            length: 64,
            lowercase: false,
            uppercase: false,
            symbols: false,
            avoid_ambiguous: true,
            ..Default::default()
        };
        let password = generate(&rules).unwrap();
        assert!(password.expose().bytes().all(|c| c.is_ascii_digit() && c != b'0' && c != b'1'));
    }

    #[test]
    fn rejects_bad_rules() {
        assert!(generate(&PasswordRules { length: 3, ..Default::default() }).is_err());
        assert!(generate(&PasswordRules { length: 129, ..Default::default() }).is_err());
        let none = PasswordRules {
            lowercase: false,
            uppercase: false,
            digits: false,
            symbols: false,
            ..Default::default()
        };
        assert!(generate(&none).is_err());
    }

    #[test]
    fn passwords_differ_and_look_uniform() {
        assert_ne!(
            generate(&PasswordRules::default()).unwrap(),
            generate(&PasswordRules::default()).unwrap()
        );
        // Rough check that every pool character appears: 26 digits-only passwords of length 100.
        let rules = PasswordRules {
            length: 100,
            lowercase: false,
            uppercase: false,
            symbols: false,
            ..Default::default()
        };
        let mut seen = [0usize; 10];
        for _ in 0..26 {
            for c in generate(&rules).unwrap().expose().bytes() {
                seen[usize::from(c - b'0')] += 1;
            }
        }
        assert!(seen.iter().all(|&count| count > 150), "{seen:?}");
    }

    #[test]
    fn entropy() {
        let bits = PasswordRules::default().entropy_bits();
        assert!(bits > 120. && bits < 130., "{bits}");
    }
}
