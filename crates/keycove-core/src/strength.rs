//! Password strength, estimated from the patterns people actually use.
//!
//! A plain "length × character pool" count rates `Galatasaray1905!` as very strong. This
//! estimator charges what an attacker's guessing tools would: common passwords and words cost a
//! few bits each, years and keyboard walks are cheap, repeats and sequences nearly free. Only
//! random-looking characters earn the full pool rate.
//!
//! It works on a wiped scratch copy of the password and keeps no other copies (unlike zxcvbn,
//! which stores substrings in ordinary strings).

use zeroize::Zeroizing;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Strength {
    VeryWeak,
    Weak,
    Fair,
    Strong,
    VeryStrong,
}

#[derive(Debug, Clone, Copy)]
pub struct Estimate {
    pub bits: f64,
    pub strength: Strength,
    /// The whole password (give or take digits and symbols at the end) is a well-known one.
    pub common: bool,
}

impl Estimate {
    /// Weak enough to flag in the security audit.
    pub fn is_weak(&self) -> bool {
        self.strength <= Strength::Weak
    }

    /// 0.0 – 1.0 for meters.
    pub fn fraction(&self) -> f32 {
        (self.bits / 100.).clamp(0.05, 1.) as f32
    }
}

/// Passwords and words that guessing lists try first (English and Turkish).
const COMMON: &[&str] = &[
    "password", "passw0rd", "123456", "12345678", "123456789", "1234567890", "qwerty", "qwertyuiop",
    "asdfgh", "asdfghjkl", "zxcvbnm", "abc123", "111111", "000000", "123123", "654321", "iloveyou",
    "admin", "welcome", "login", "letmein", "monkey", "dragon", "master", "sunshine", "princess",
    "football", "baseball", "superman", "batman", "shadow", "michael", "jordan", "trustno1", "secret",
    "freedom", "whatever", "starwars", "pokemon", "computer", "internet", "samsung", "google",
    "apple", "microsoft", "facebook", "instagram", "summer", "winter", "spring", "autumn", "love",
    "hello", "charlie", "killer", "soccer", "hockey", "ranger", "buster", "thomas", "robert",
    "daniel", "andrew", "joshua", "matrix", "mustang", "access", "flower", "cookie", "chocolate",
    "pepper", "ginger", "orange", "banana", "purple", "silver", "golden", "diamond", "angel",
    "family", "forever", "friend", "change", "default", "guest", "root", "user", "test", "demo",
    // Turkish
    "sifre", "şifre", "parola", "sifrem", "şifrem", "parolam", "galatasaray", "fenerbahce",
    "fenerbahçe", "besiktas", "beşiktaş", "trabzonspor", "turkiye", "türkiye", "istanbul", "ankara",
    "izmir", "askim", "aşkım", "canim", "canım", "bebegim", "bebeğim", "sevgilim", "annem", "babam",
    "kardesim", "kardeşim", "mehmet", "ahmet", "mustafa", "ali", "ayse", "ayşe", "fatma", "emre",
    "murat", "huseyin", "hüseyin", "ibrahim", "hasan", "zeynep", "elif", "merve", "burak", "can",
    "deniz", "yildiz", "yıldız", "gunes", "güneş", "kalem", "kitap", "okul", "bilgisayar",
    "merhaba", "selam", "kartal", "aslan", "kanarya", "cimbom", "ataturk", "atatürk", "allah",
    "qwerty123", "asd123", "a123456", "q1w2e3r4", "1q2w3e4r", "1qaz2wsx", "zaq12wsx",
];

const KEYBOARD_ROWS: &[&str] = &["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm", "qwertyuıopğü", "asdfghjklşi"];

fn leet(ch: char) -> char {
    match ch {
        '0' => 'o',
        '1' | '!' => 'i',
        '3' => 'e',
        '4' | '@' => 'a',
        '5' | '$' => 's',
        '7' => 't',
        '8' => 'b',
        '9' => 'g',
        _ => ch,
    }
}

/// One lowercase character per character, so positions line up (`İ` would otherwise become two).
fn lower(ch: char) -> char {
    ch.to_lowercase().next().unwrap_or(ch)
}

fn pool_bits(password: &[char]) -> f64 {
    let mut pool: f64 = 0.;
    if password.iter().any(|c| c.is_lowercase()) {
        pool += 26.;
    }
    if password.iter().any(|c| c.is_uppercase()) {
        pool += 26.;
    }
    if password.iter().any(|c| c.is_ascii_digit()) {
        pool += 10.;
    }
    if password.iter().any(|c| !c.is_alphanumeric()) {
        pool += 33.;
    }
    if password.iter().any(|c| !c.is_ascii()) {
        pool += 20.;
    }
    f64::log2(pool.max(10.))
}

fn adjacent_on_keyboard(a: char, b: char) -> bool {
    KEYBOARD_ROWS.iter().any(|row| {
        let row: Vec<char> = row.chars().collect();
        row.windows(2).any(|pair| (pair[0] == a && pair[1] == b) || (pair[0] == b && pair[1] == a))
    })
}

/// Marks the characters covered by common words (longest first), returning how many words.
fn cover_words(normalized: &[char], covered: &mut [bool]) -> usize {
    let mut words = 0;
    let mut by_length: Vec<&str> = COMMON.iter().copied().filter(|word| word.chars().count() >= 3).collect();
    by_length.sort_by_key(|word| std::cmp::Reverse(word.chars().count()));
    for word in by_length {
        let word: Vec<char> = word.chars().collect();
        if word.len() > normalized.len() {
            continue;
        }
        let mut start = 0;
        while start + word.len() <= normalized.len() {
            let span = start..start + word.len();
            if normalized[span.clone()] == word[..] && covered[span.clone()].iter().all(|c| !c) {
                covered[span].iter_mut().for_each(|c| *c = true);
                words += 1;
                start += word.len();
            } else {
                start += 1;
            }
        }
    }
    words
}

/// Marks four-digit years 1900–2039, returning how many.
fn cover_years(chars: &[char], covered: &mut [bool]) -> usize {
    let mut years = 0;
    let mut start = 0;
    while start + 4 <= chars.len() {
        let span = &chars[start..start + 4];
        let is_year = span.iter().all(|c| c.is_ascii_digit())
            && matches!((span[0], span[1]), ('1', '9') | ('2', '0'))
            && !covered[start..start + 4].iter().any(|c| *c);
        if is_year {
            covered[start..start + 4].iter_mut().for_each(|c| *c = true);
            years += 1;
            start += 4;
        } else {
            start += 1;
        }
    }
    years
}

pub fn estimate(password: &str) -> Estimate {
    let chars: Zeroizing<Vec<char>> = Zeroizing::new(password.chars().collect());
    if chars.is_empty() {
        return Estimate {
            bits: 0.,
            strength: Strength::VeryWeak,
            common: false,
        };
    }
    let normalized: Zeroizing<Vec<char>> =
        Zeroizing::new(chars.iter().map(|c| leet(lower(*c))).collect());
    let common = {
        let trimmed: &[char] = {
            let mut end = normalized.len();
            while end > 0 && !normalized[end - 1].is_alphabetic() {
                end -= 1;
            }
            if end == 0 { &normalized[..] } else { &normalized[..end] }
        };
        let raw: Zeroizing<String> = Zeroizing::new(chars.iter().map(|c| lower(*c)).collect());
        let trimmed: Zeroizing<String> = Zeroizing::new(trimmed.iter().collect());
        COMMON.contains(&raw.as_str()) || COMMON.contains(&trimmed.as_str())
    };

    let per_char = pool_bits(&chars);
    let mut covered = Zeroizing::new(vec![false; normalized.len()]);
    let words = cover_words(&normalized, &mut covered);
    let years = cover_years(&chars, &mut covered);
    let mut bits = words as f64 * 11. + years as f64 * 7.;
    let lowered: Zeroizing<Vec<char>> = Zeroizing::new(chars.iter().map(|c| lower(*c)).collect());
    for index in 0..chars.len() {
        if covered[index] {
            continue;
        }
        let previous = index.checked_sub(1).map(|i| (lowered[i], covered[i]));
        let current = lowered[index];
        bits += match previous {
            Some((prev, false)) if prev == current => 1.,
            Some((prev, false)) if (prev as i64 - current as i64).abs() == 1 => 2.,
            Some((prev, false)) if adjacent_on_keyboard(prev, current) => 2.5,
            _ => per_char,
        };
    }
    // Capitals only at the start and symbols/digits only at the end are what everyone does.
    let first_capital_only = chars[0].is_uppercase() && chars[1..].iter().all(|c| !c.is_uppercase());
    if first_capital_only && words > 0 {
        bits -= 2.;
    }
    if common {
        bits = bits.min(12.);
    }
    let bits = bits.max(0.);
    let strength = match bits {
        b if b < 28. => Strength::VeryWeak,
        b if b < 45. => Strength::Weak,
        b if b < 64. => Strength::Fair,
        b if b < 85. => Strength::Strong,
        _ => Strength::VeryStrong,
    };
    Estimate {
        bits,
        strength,
        common,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_passwords_are_very_weak() {
        for password in ["123456", "password", "Password1!", "qwerty123", "galatasaray", "Şifre123", "P@ssw0rd"] {
            let estimate = estimate(password);
            assert_eq!(estimate.strength, Strength::VeryWeak, "{password}: {estimate:?}");
        }
    }

    #[test]
    fn patterns_are_cheap() {
        assert!(estimate("aaaaaaaaaaaaaaaa").is_weak());
        assert!(estimate("abcdefghijklmnop").is_weak());
        assert!(estimate("1234567890123456").is_weak());
        assert!(estimate("Galatasaray1905!").is_weak());
        assert!(estimate("qwertyuiopasdfgh").is_weak());
    }

    #[test]
    fn random_passwords_are_strong() {
        assert!(estimate("kX9#mQ2$vL7!pR4w").strength >= Strength::Strong);
        assert!(estimate("FJg0L7g2kZi89oGayKtJ").strength >= Strength::Strong);
        assert_eq!(estimate("v7#Lq9!xT2@mR5$kW8^zP3&n").strength, Strength::VeryStrong);
    }

    #[test]
    fn passphrases_earn_some_credit() {
        assert!(estimate("correct horse battery staple").strength >= Strength::Fair);
    }

    #[test]
    fn empty_is_very_weak() {
        assert_eq!(estimate("").strength, Strength::VeryWeak);
    }
}
