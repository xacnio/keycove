// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Password strength estimated from real patterns (words, years, walks, repeats), not pool size.
//! Works on a wiped scratch copy and keeps no other copies, unlike zxcvbn.

use keycove_i18n::{t, tr};
use crate::encoding::{SecretText, secret_chars};
use zeroize::Zeroizing;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Strength {
    VeryWeak,
    Weak,
    Fair,
    Strong,
    VeryStrong,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Estimate {
    pub bits: f64,
    pub strength: Strength,
    /// The whole password (give or take trailing digits and symbols) is well known.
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

    /// [`Strength::label`], or "Very common" for a very weak well-known password.
    pub fn label(&self) -> &'static str {
        match self.strength {
            Strength::VeryWeak if self.common => t("Very common"),
            other => other.label(),
        }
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

/// More of what guessing lists try first, whole or as part of a password.
const MORE_COMMON: &[&str] = &[
    "1q2w3e4r5t6y", "1q2w3e4r5t", "1q2w3e", "q1w2e3r4t5", "q1w2e3", "qazwsxedc", "qazwsx", "wsxedc", "1qazxsw2", "zxcvbn",
    "qweasdzxc", "qweasd", "asdzxc", "qweqwe", "asdasd", "zxczxc", "147258369", "147258", "159753", "159357", "741852963",
    "789456123", "789456", "456789", "987654321", "87654321", "7654321", "112233", "121212", "131313", "123321", "123654",
    "696969", "666666", "777777", "888888", "999999", "555555", "222222", "333333", "444444", "102030", "101010", "a1b2c3",
    "abcd1234", "abcdef", "abcdefg", "abcdefgh", "aa123456", "pass", "pass123", "passwort", "contrasena", "motdepasse",
    "changeme", "administrator", "temp", "guest123", "letmein1", "welcome1", "hunter", "hunter2", "biteme", "fuckyou",
    "fuckoff", "asshole", "bitch", "pussy", "sexy", "babygirl", "lovely", "loveyou", "lover", "sweetheart", "butterfly",
    "liverpool", "arsenal", "chelsea", "barcelona", "juventus", "manchester", "realmadrid", "ronaldo", "messi", "cowboys",
    "eagles", "yankees", "lakers", "steelers", "patriots", "basketball", "softball", "volleyball", "maverick", "phoenix",
    "spiderman", "ironman", "naruto", "sasuke", "minecraft", "fortnite", "roblox", "warcraft", "counterstrike", "playstation",
    "nintendo", "zelda", "mario", "gandalf", "frodo", "hogwarts", "harrypotter", "snoopy", "garfield", "tigger", "scooby",
    "jessica", "jennifer", "ashley", "amanda", "nicole", "michelle", "elizabeth", "samantha", "stephanie", "melissa",
    "christian", "christopher", "matthew", "anthony", "william", "alexander", "alexandra", "victoria", "vanessa", "natasha",
    "george", "harley", "jackson", "justin", "brandon", "nathan", "patrick", "richard", "steven", "taylor", "austin",
    "dallas", "london", "paris", "berlin", "america", "canada", "mexico", "brazil", "russia", "germany", "australia",
    "correcthorsebatterystaple", "tobeornottobe", "blink182", "metallica", "nirvana",
    "slipknot", "eminem", "rockyou", "monkey1", "tiger", "lion", "eagle", "falcon", "panther", "wolf", "bear",
    "dolphin", "rabbit", "kitty", "doggy", "puppy", "chicken", "cheese", "pizza", "coffee", "whiskey", "marlboro",
    "corvette", "ferrari", "porsche", "mercedes", "toyota", "honda", "yamaha", "kawasaki", "bmw", "audi", "money", "dollar",
    "lucky", "jesus", "christ", "heaven", "blessed", "god", "peace", "rainbow", "unicorn", "crystal", "midnight", "thunder",
    "lightning", "hacker", "security", "system", "server", "windows", "linux", "android", "iphone", "gmail", "yahoo",
    "hotmail", "youtube", "twitter", "netflix", "spotify", "linkedin", "adobe", "dropbox", "monday", "friday", "sunday",
    "january", "december", "november", "october", "september", "august",
    // Turkish
    "sifre123", "parola123", "deneme", "turkiyem", "türkiyem", "karakartal", "sarikirmizi", "ultraslan", "trabzon", "bursa",
    "antalya", "adana", "konya", "samsun", "kayseri", "eskisehir", "diyarbakir", "seniseviyorum", "seviyorum", "askimsin",
    "hayatim", "hayatım", "birtanem", "melegim", "meleğim", "prenses", "kralice", "yusuf", "omer", "ömer", "yasin", "serkan",
    "hakan", "volkan", "gokhan", "gökhan", "furkan", "onur", "ugur", "uğur", "selin", "esra", "kubra", "kübra", "busra",
    "büşra", "gamze", "tugba", "tuğba", "asdqwe", "bismillah", "muhammed", "besmele", "kurtlar", "polat", "vatan", "bayrak",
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

/// Neighbours in any direction: `1` and `q`, `q` and `a`.
fn touching_on_keyboard(a: char, b: char) -> bool {
    let place = |c: char| {
        ["1234567890", "qwertyuiop", "asdfghjkl;", "zxcvbnm,./"]
            .iter()
            .enumerate()
            .find_map(|(row, keys)| keys.chars().position(|key| key == c).map(|column| (row as i32, column as i32)))
    };
    match (place(a), place(b)) {
        (Some(a), Some(b)) => a != b && (a.0 - b.0).abs() <= 1 && (a.1 - b.1).abs() <= 1,
        _ => false,
    }
}

/// Characters reached by a walk of at least four keys in any direction (`1qaz`, `1q2w`). Shorter
/// ones turn up in random passwords too often to count.
fn keyboard_walks(lowered: &[char]) -> Vec<bool> {
    let mut walked = vec![false; lowered.len()];
    let mut start = 1;
    while start < lowered.len() {
        let mut end = start;
        while end < lowered.len() && touching_on_keyboard(lowered[end - 1], lowered[end]) {
            end += 1;
        }
        if end - start >= 3 {
            walked[start..end].fill(true);
        }
        start = end + 1;
    }
    walked
}

fn adjacent_on_keyboard(a: char, b: char) -> bool {
    KEYBOARD_ROWS.iter().any(|row| {
        let row: Vec<char> = row.chars().collect();
        row.windows(2).any(|pair| (pair[0] == a && pair[1] == b) || (pair[0] == b && pair[1] == a))
    })
}

/// Kind of a [`COMMON`] word, judged from the list's text, never the password's.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WordKind {
    Plain,
    Walk,
    Sequence,
    Repeat,
}

fn word_kind(word: &str) -> WordKind {
    let first = word.chars().next();
    if word.chars().all(|c| Some(c) == first) {
        WordKind::Repeat
    } else if word.chars().all(|c| c.is_ascii_digit()) && ("01234567890".contains(word) || "09876543210".contains(word)) {
        WordKind::Sequence
    } else if word.chars().count() >= 4 && KEYBOARD_ROWS.iter().any(|row| row.contains(word)) {
        WordKind::Walk
    } else {
        WordKind::Plain
    }
}

#[derive(Default)]
struct Words {
    plain: usize,
    walks: usize,
    sequences: usize,
    repeats: usize,
}

impl Words {
    fn total(&self) -> usize {
        self.plain + self.walks + self.sequences + self.repeats
    }
}

/// Marks the characters covered by common words (longest first), counting the words.
fn cover_words(normalized: &[char], covered: &mut [bool]) -> Words {
    let mut words = Words::default();
    let mut by_length: Vec<&str> = COMMON.iter().chain(MORE_COMMON).copied().filter(|word| word.chars().count() >= 3).collect();
    by_length.sort_by_key(|word| std::cmp::Reverse(word.chars().count()));
    for text in by_length {
        // Read as the password was: `1q2w3e4r` would never be found otherwise.
        let word: Vec<char> = text.chars().map(leet).collect();
        // One repeated character is cheaper as a repeat; `444444` would also read as `aaaaaa`.
        if word.len() > normalized.len() || word.iter().all(|ch| *ch == word[0]) {
            continue;
        }
        let mut start = 0;
        while start + word.len() <= normalized.len() {
            let span = start..start + word.len();
            if normalized[span.clone()] == word[..] && covered[span.clone()].iter().all(|c| !c) {
                covered[span].iter_mut().for_each(|c| *c = true);
                match word_kind(text) {
                    WordKind::Plain => words.plain += 1,
                    WordKind::Walk => words.walks += 1,
                    WordKind::Sequence => words.sequences += 1,
                    WordKind::Repeat => words.repeats += 1,
                }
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Charge {
    /// Inside a common word or a year.
    Covered,
    /// Charged the full pool rate.
    Fresh,
    Repeat,
    /// `abc`, `321`.
    Sequence,
    /// Keyboard row neighbours: `qwe`, `asdf`.
    Walk,
}

/// Counts and flags only, never part of the password.
#[derive(Default)]
struct Signals {
    chars: usize,
    words: Words,
    years: usize,
    /// Longest runs per pattern (`aaa` is a repeat run of 2: the first `a` is fresh).
    repeat_run: usize,
    sequence_run: usize,
    walk_run: usize,
    /// How many of lowercase, uppercase, digits and other appear.
    kinds: usize,
    /// Capital first, none after, lowercase present.
    first_capital_only: bool,
    /// Letters, then digits or symbols only after the last of them.
    tail_only: bool,
}

/// The one pass both [`estimate`] and [`analyze`] use, so the two can't disagree.
fn examine(password: &str) -> (Estimate, Signals) {
    let chars = secret_chars(password.chars());
    if chars.is_empty() {
        let estimate = Estimate {
            bits: 0.,
            strength: Strength::VeryWeak,
            common: false,
        };
        return (estimate, Signals::default());
    }
    let normalized = secret_chars(chars.iter().map(|c| leet(lower(*c))));
    let common = {
        let trimmed: &[char] = {
            let mut end = normalized.len();
            while end > 0 && !normalized[end - 1].is_alphabetic() {
                end -= 1;
            }
            if end == 0 { &normalized[..] } else { &normalized[..end] }
        };
        let text = |chars: &mut dyn Iterator<Item = char>| {
            let mut out = SecretText::default();
            chars.for_each(|c| out.push(c));
            out
        };
        let raw = text(&mut chars.iter().map(|c| lower(*c)));
        let trimmed = text(&mut trimmed.iter().copied());
        let known = |text: &str| COMMON.contains(&text) || MORE_COMMON.contains(&text);
        known(&raw) || known(&trimmed)
    };

    let per_char = pool_bits(&chars);
    let mut covered = Zeroizing::new(vec![false; normalized.len()]);
    let words = cover_words(&normalized, &mut covered);
    let years = cover_years(&chars, &mut covered);
    let mut bits = words.total() as f64 * 11. + years as f64 * 7.;
    let lowered = secret_chars(chars.iter().map(|c| lower(*c)));
    let mut signals = Signals {
        chars: chars.len(),
        years,
        ..Signals::default()
    };
    let walked = keyboard_walks(&lowered);
    let mut run = (Charge::Covered, 0);
    for index in 0..chars.len() {
        let charge = if covered[index] {
            Charge::Covered
        } else {
            let previous = index.checked_sub(1).map(|i| (lowered[i], covered[i]));
            let current = lowered[index];
            match previous {
                Some((prev, false)) if prev == current => Charge::Repeat,
                Some((prev, false)) if (prev as i64 - current as i64).abs() == 1 => Charge::Sequence,
                Some((prev, false)) if adjacent_on_keyboard(prev, current) || walked[index] => Charge::Walk,
                _ => Charge::Fresh,
            }
        };
        bits += match charge {
            Charge::Covered => 0.,
            Charge::Fresh => per_char,
            Charge::Repeat => 1.,
            Charge::Sequence => 2.,
            Charge::Walk => 2.5,
        };
        run = if run.0 == charge { (charge, run.1 + 1) } else { (charge, 1) };
        let longest = match charge {
            Charge::Repeat => &mut signals.repeat_run,
            Charge::Sequence => &mut signals.sequence_run,
            Charge::Walk => &mut signals.walk_run,
            Charge::Covered | Charge::Fresh => continue,
        };
        *longest = (*longest).max(run.1);
    }
    // Capitals only at the start and symbols/digits only at the end are what everyone does.
    let first_capital_only = chars[0].is_uppercase() && chars[1..].iter().all(|c| !c.is_uppercase());
    if first_capital_only && words.total() > 0 {
        bits -= 2.;
    }
    signals.first_capital_only = first_capital_only && chars[1..].iter().any(|c| c.is_lowercase());
    signals.kinds = [
        chars.iter().any(|c| c.is_lowercase()),
        chars.iter().any(|c| c.is_uppercase()),
        chars.iter().any(|c| c.is_ascii_digit()),
        chars.iter().any(|c| !c.is_alphabetic() && !c.is_ascii_digit()),
    ]
    .into_iter()
    .filter(|kind| *kind)
    .count();
    signals.tail_only = match chars.iter().rposition(|c| c.is_alphabetic()) {
        Some(last) => last + 1 < chars.len() && chars[..last].iter().all(|c| c.is_alphabetic()),
        None => false,
    };
    signals.words = words;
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
    let estimate = Estimate {
        bits,
        strength,
        common,
    };
    (estimate, signals)
}

pub fn estimate(password: &str) -> Estimate {
    examine(password).0
}

/// Fewer characters than this gets [`Finding::Short`].
pub const SHORT_BELOW: usize = 12;

/// [`analyze`] gives at most this many findings, the most important first.
pub const MAX_FINDINGS: usize = 4;

/// Why a typed password is easier to guess than it looks. Declared most important first.
/// The last three (style) are only flagged on passwords that aren't strong anyway.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Finding {
    Common,
    Short,
    CommonWord,
    /// 1900–2039.
    Year,
    KeyboardWalk,
    Sequence,
    Repeats,
    OneKind,
    PredictableCaps,
    EndingDigitsSymbols,
}

impl Finding {
    pub const ALL: [Finding; 10] = [
        Finding::Common,
        Finding::Short,
        Finding::CommonWord,
        Finding::Year,
        Finding::KeyboardWalk,
        Finding::Sequence,
        Finding::Repeats,
        Finding::OneKind,
        Finding::PredictableCaps,
        Finding::EndingDigitsSymbols,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Finding::Common => "common",
            Finding::Short => "short",
            Finding::CommonWord => "common_word",
            Finding::Year => "year",
            Finding::KeyboardWalk => "keyboard_walk",
            Finding::Sequence => "sequence",
            Finding::Repeats => "repeats",
            Finding::OneKind => "one_kind",
            Finding::PredictableCaps => "predictable_caps",
            Finding::EndingDigitsSymbols => "ending_digits_symbols",
        }
    }

    /// One short localized line: what is wrong and what to do.
    pub fn message(self) -> String {
        match self {
            Finding::Common => t("One of the most common passwords: it’s guessed almost at once.").to_owned(),
            Finding::Short => tr!("Shorter than {min} characters.", min = SHORT_BELOW),
            Finding::CommonWord => t("Contains a common word: guessing tools try these first.").to_owned(),
            Finding::Year => t("Contains a year: years are among the first things tried.").to_owned(),
            Finding::KeyboardWalk => t("Contains a keyboard pattern like qwerty: easy to guess.").to_owned(),
            Finding::Sequence => t("Contains a sequence like abc or 123: easy to guess.").to_owned(),
            Finding::Repeats => t("Repeated characters add almost nothing: avoid runs like aaa.").to_owned(),
            Finding::OneKind => t("Uses only one kind of character: mix in others or make it longer.").to_owned(),
            Finding::PredictableCaps => t("A capital letter only at the start is predictable: add capitals elsewhere too.").to_owned(),
            Finding::EndingDigitsSymbols => t("Digits or symbols only at the end are predictable: spread them through it.").to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    pub estimate: Estimate,
    /// At most [`MAX_FINDINGS`], most important first.
    pub findings: Vec<Finding>,
}

impl Analysis {
    pub fn crack_times(&self) -> CrackTimes {
        self.estimate.crack_times()
    }
}

/// [`estimate`] plus findings. Keeps no part of the password.
pub fn analyze(password: &str) -> Analysis {
    let (estimate, signals) = examine(password);
    let mut findings = Vec::new();
    // Nothing to improve in a very strong password: the odd `ab` or `aa` of a random one is luck.
    if signals.chars > 0 && estimate.strength < Strength::VeryStrong {
        let common = estimate.common;
        // Words inside a well-known password say nothing more than "well-known".
        let words = |count: usize| !common && count > 0;
        // Advice on style only for a password that isn't strong anyway.
        let style = estimate.strength < Strength::Strong;
        // Runs of 3 in weak passwords; 4 in strong ones, where 3 turn up by chance in a few percent.
        let run = |longest: usize| longest >= if style { 2 } else { 3 };
        let found = [
            (Finding::Common, common),
            (Finding::Short, signals.chars < SHORT_BELOW),
            (Finding::CommonWord, words(signals.words.plain)),
            (Finding::Year, signals.years > 0),
            (Finding::KeyboardWalk, run(signals.walk_run) || words(signals.words.walks)),
            (Finding::Sequence, run(signals.sequence_run) || words(signals.words.sequences)),
            (Finding::Repeats, run(signals.repeat_run) || words(signals.words.repeats)),
            (Finding::OneKind, style && signals.kinds == 1),
            (Finding::PredictableCaps, style && signals.first_capital_only),
            (Finding::EndingDigitsSymbols, style && signals.tail_only),
        ];
        findings.extend(found.into_iter().filter(|(_, present)| *present).map(|(finding, _)| finding).take(MAX_FINDINGS));
    }
    Analysis { estimate, findings }
}

/// Guesses a second against a login page without a lockout.
pub const ONLINE_GUESSES_PER_SECOND: f64 = 10.;

/// Guesses a second on a leak with a slow hash (bcrypt, scrypt, Argon2).
pub const OFFLINE_SLOW_GUESSES_PER_SECOND: f64 = 1e4;

/// Guesses a second on a leak with a fast hash (MD5, SHA-1) on a GPU rig.
pub const OFFLINE_FAST_GUESSES_PER_SECOND: f64 = 1e10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scenario {
    Online,
    OfflineSlow,
    OfflineFast,
}

impl Scenario {
    pub const ALL: [Scenario; 3] = [Scenario::Online, Scenario::OfflineSlow, Scenario::OfflineFast];

    pub fn guesses_per_second(self) -> f64 {
        match self {
            Scenario::Online => ONLINE_GUESSES_PER_SECOND,
            Scenario::OfflineSlow => OFFLINE_SLOW_GUESSES_PER_SECOND,
            Scenario::OfflineFast => OFFLINE_FAST_GUESSES_PER_SECOND,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Scenario::Online => "online",
            Scenario::OfflineSlow => "offline_slow",
            Scenario::OfflineFast => "offline_fast",
        }
    }

    /// Localized, e.g. "Online attack (10 guesses/s)".
    pub fn label(self) -> &'static str {
        match self {
            Scenario::Online => t("Online attack (10 guesses/s)"),
            Scenario::OfflineSlow => t("Leaked database, slow hash"),
            Scenario::OfflineFast => t("Leaked database, fast hash"),
        }
    }
}

/// Average seconds to find a password (half the guesses), per [`Scenario`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CrackTimes {
    pub online: f64,
    pub offline_slow: f64,
    pub offline_fast: f64,
}

impl CrackTimes {
    pub fn get(&self, scenario: Scenario) -> f64 {
        match scenario {
            Scenario::Online => self.online,
            Scenario::OfflineSlow => self.offline_slow,
            Scenario::OfflineFast => self.offline_fast,
        }
    }
}

/// 2^(bits − 1) guesses on average, at least one.
pub fn crack_times_of_bits(bits: f64) -> CrackTimes {
    let guesses = 2f64.powf(bits.max(1.) - 1.);
    let at = |scenario: Scenario| guesses / scenario.guesses_per_second();
    CrackTimes {
        online: at(Scenario::Online),
        offline_slow: at(Scenario::OfflineSlow),
        offline_fast: at(Scenario::OfflineFast),
    }
}

impl Estimate {
    pub fn crack_times(&self) -> CrackTimes {
        crack_times_of_bits(self.bits)
    }
}

const MINUTE: f64 = 60.;
const HOUR: f64 = 60. * MINUTE;
const DAY: f64 = 24. * HOUR;
const YEAR: f64 = 365.25 * DAY;
const MONTH: f64 = YEAR / 12.;
/// From this many years on, [`crack_time_text`] says "centuries".
pub const CENTURIES_FROM_YEARS: f64 = 1000.;

/// Localized: "instantly" under a second, then whole units rounded down, "centuries" from
/// [`CENTURIES_FROM_YEARS`].
pub fn crack_time_text(seconds: f64) -> String {
    // NaN reads as "instantly", infinity as "centuries".
    if seconds.is_nan() || seconds < 1. {
        return t("instantly").to_owned();
    }
    let whole = |unit: f64| (seconds / unit).floor() as u64;
    if seconds < MINUTE {
        tr!("{count} {count|second|seconds}", count = whole(1.))
    } else if seconds < HOUR {
        tr!("{count} {count|minute|minutes}", count = whole(MINUTE))
    } else if seconds < DAY {
        tr!("{count} {count|hour|hours}", count = whole(HOUR))
    } else if seconds < MONTH {
        tr!("{count} {count|day|days}", count = whole(DAY))
    } else if seconds < YEAR {
        tr!("{count} {count|month|months}", count = whole(MONTH))
    } else if seconds < CENTURIES_FROM_YEARS * YEAR {
        tr!("{years} {years|year|years}", years = whole(YEAR))
    } else {
        t("centuries").to_owned()
    }
}

impl Strength {
    pub fn label(self) -> &'static str {
        match self {
            Strength::VeryStrong => t("Very strong"),
            Strength::Strong => t("Strong"),
            Strength::Fair => t("Fair"),
            Strength::Weak => t("Weak"),
            Strength::VeryWeak => t("Very weak"),
        }
    }

    pub fn key(self) -> &'static str {
        ["very_weak", "weak", "fair", "strong", "very_strong"][self as usize]
    }
}

/// Generator strength from entropy: 100+ bits very strong, 70 strong, 50 fair, else weak
/// (never "very weak": the generator makes nothing shorter than 4).
pub fn rating_of_bits(bits: f64) -> Strength {
    match bits {
        bits if bits >= 100. => Strength::VeryStrong,
        bits if bits >= 70. => Strength::Strong,
        bits if bits >= 50. => Strength::Fair,
        _ => Strength::Weak,
    }
}

/// Generator meter fill (0.05–1.0), full at 100 bits where "very strong" starts.
pub fn meter_of_bits(bits: f64) -> f32 {
    (bits / 100.).clamp(0.05, 1.) as f32
}

/// In Unicode scalar values, not UTF-16 units or graphemes. Only new or changed passwords are
/// checked; existing shorter ones still unlock.
pub const MIN_MASTER_CHARS: usize = 10;

pub const MIN_SECTION_CHARS: usize = 8;

/// A password-only vault (no Secret Key) needs a master password at least this strong.
pub const PASSWORD_ONLY_MIN: Strength = Strength::Fair;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordProblem {
    TooShort { min: usize },
    /// Password-only vault below [`PASSWORD_ONLY_MIN`].
    TooWeak,
    Mismatch,
    /// The second lock would open with the first.
    SameAsMaster,
    /// And the first with the second.
    SameAsSection,
    /// Among the first ones anybody tries.
    TooCommon,
}

impl PasswordProblem {
    pub fn key(self) -> &'static str {
        match self {
            Self::TooShort { .. } => "too_short",
            Self::TooWeak => "too_weak",
            Self::Mismatch => "mismatch",
            Self::SameAsMaster => "same_as_master",
            Self::SameAsSection => "same_as_section",
            Self::TooCommon => "too_common",
        }
    }

    pub fn message(self) -> String {
        match self {
            Self::TooShort { min } if min == MIN_SECTION_CHARS => t("Your section password must be at least 8 characters long.").to_owned(),
            Self::TooShort { min } => tr!("Your master password must be at least {MIN_PASSWORD_CHARS} characters long.", MIN_PASSWORD_CHARS = min),
            Self::TooWeak => t("Without a Secret Key your password is all that protects the vault. Choose a longer, less guessable one — a few unrelated words work well.").to_owned(),
            Self::Mismatch => t("Passwords don’t match.").to_owned(),
            Self::SameAsMaster => t("Choose a password different from your master password.").to_owned(),
            Self::SameAsSection => t("Choose a password different from your section password.").to_owned(),
            Self::TooCommon => t("This password is too easy to guess. Choose a longer, less common one.").to_owned(),
        }
    }
}

impl std::fmt::Display for PasswordProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for PasswordProblem {}

/// Non-UTF-8 text counts bytes.
fn char_count(password: &[u8]) -> usize {
    std::str::from_utf8(password).map_or(password.len(), |text| text.chars().count())
}

/// Under [`MIN_MASTER_CHARS`], or below [`PASSWORD_ONLY_MIN`] for a password-only vault
/// (non-UTF-8 counts as too weak there). The confirmation is not checked.
pub fn new_master_problem(password: &[u8], password_only: bool) -> Option<PasswordProblem> {
    if char_count(password) < MIN_MASTER_CHARS {
        return Some(PasswordProblem::TooShort { min: MIN_MASTER_CHARS });
    }
    if password_only && std::str::from_utf8(password).map_or(true, |text| estimate(text).strength < PASSWORD_ONLY_MIN) {
        return Some(PasswordProblem::TooWeak);
    }
    None
}

/// Long enough, strong enough for a password-only vault, typed the same twice.
pub fn check_new_master(password: &[u8], confirm: &[u8], password_only: bool) -> Result<(), PasswordProblem> {
    if let Some(problem) = new_master_problem(password, password_only) {
        return Err(problem);
    }
    if password != confirm {
        return Err(PasswordProblem::Mismatch);
    }
    Ok(())
}

/// [`MIN_SECTION_CHARS`], not a very weak one (nor below [`PASSWORD_ONLY_MIN`] for a password-only
/// vault), typed the same twice. Differing from the master password is checked by
/// [`crate::UnlockedVault::new_section_password`].
pub fn check_new_section(password: &[u8], confirm: &[u8], password_only: bool) -> Result<(), PasswordProblem> {
    if char_count(password) < MIN_SECTION_CHARS {
        return Err(PasswordProblem::TooShort { min: MIN_SECTION_CHARS });
    }
    let strength = std::str::from_utf8(password).map_or(Strength::VeryWeak, |text| estimate(text).strength);
    if password_only && strength < PASSWORD_ONLY_MIN {
        return Err(PasswordProblem::TooWeak);
    }
    if strength == Strength::VeryWeak {
        return Err(PasswordProblem::TooCommon);
    }
    if password != confirm {
        return Err(PasswordProblem::Mismatch);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_label_says_very_common() {
        assert_eq!(estimate("password").label(), "Very common");
        assert_eq!(estimate("zq").label(), "Very weak");
        assert_eq!(estimate("correct horse battery staple 9!Q").label(), estimate("correct horse battery staple 9!Q").strength.label());
    }

    #[test]
    fn a_password_only_vault_refuses_well_known_passwords() {
        for password in [
            "1q2w3e4r5t", "1qaz2wsx3edc", "1q2w3e4r5t6y", "q1w2e3r4t5", "zaq12wsxcde3", "qazwsxedcrfv", "Galatasaray1905", "Fenerbahce1907!",
            "iloveyou123", "Password2024!", "abcd1234efgh", "147258369000", "correcthorsebatterystaple", "liverpool123!", "minecraft2015",
        ] {
            assert!(new_master_problem(password.as_bytes(), true).is_some(), "{password}: {:?}", estimate(password));
        }
        // Random ones and long phrases still pass.
        for password in ["vN8#kQ2z!Lw7", "lantern-gravel-seventeen-moss", "Tz8!qW3#nM6$rB1@"] {
            assert_eq!(new_master_problem(password.as_bytes(), true), None, "{password}: {:?}", estimate(password));
        }
    }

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

    #[test]
    fn new_master_passwords() {
        assert_eq!(check_new_master(b"short", b"short", false), Err(PasswordProblem::TooShort { min: 10 }));
        // Characters, not bytes or UTF-16 units: ten Turkish letters are enough.
        let turkish = "çğıöşüÇĞİÖ".as_bytes();
        assert_eq!(new_master_problem(turkish, false), None);
        assert_eq!(new_master_problem("çğıöşüÇĞİ".as_bytes(), false), Some(PasswordProblem::TooShort { min: 10 }));
        assert_eq!(check_new_master(b"aaaaaaaaaaaa", b"aaaaaaaaaaaa", true), Err(PasswordProblem::TooWeak));
        assert_eq!(check_new_master(b"aaaaaaaaaaaa", b"aaaaaaaaaaaa", false), Ok(()));
        assert_eq!(check_new_master(b"correct horse battery staple", b"correct horse battery", true), Err(PasswordProblem::Mismatch));
        assert_eq!(check_new_master(b"correct horse battery staple", b"correct horse battery staple", true), Ok(()));
        assert_eq!(check_new_master(&[0xff; 12], &[0xff; 12], true), Err(PasswordProblem::TooWeak));
    }

    #[test]
    fn new_section_passwords() {
        assert_eq!(check_new_section(b"password", b"password", false), Err(PasswordProblem::TooCommon));
        assert_eq!(check_new_section(b"password12", b"password12", true), Err(PasswordProblem::TooWeak));
        assert_eq!(check_new_section(b"short", b"short", false), Err(PasswordProblem::TooShort { min: 8 }));
        assert_eq!(check_new_section(b"long enough", b"long enougH", false), Err(PasswordProblem::Mismatch));
        assert_eq!(check_new_section(b"long enough", b"long enough", false), Ok(()));
        assert_eq!(PasswordProblem::TooShort { min: 8 }.message(), "Your section password must be at least 8 characters long.");
        assert_eq!(PasswordProblem::TooShort { min: 10 }.message(), "Your master password must be at least 10 characters long.");
    }

    #[test]
    fn generator_meter() {
        assert_eq!(rating_of_bits(130.), Strength::VeryStrong);
        assert_eq!(rating_of_bits(99.9), Strength::Strong);
        assert_eq!(rating_of_bits(50.), Strength::Fair);
        assert_eq!(rating_of_bits(10.), Strength::Weak);
        assert_eq!(meter_of_bits(0.), 0.05);
        assert_eq!(meter_of_bits(50.), 0.5);
        assert_eq!(meter_of_bits(200.), 1.);
        assert_eq!(Strength::Fair.key(), "fair");
    }

    fn findings(password: &str) -> Vec<Finding> {
        analyze(password).findings
    }

    #[test]
    fn analysis_agrees_with_the_estimate() {
        for password in [
            "", "a", "password", "Password1", "Galatasaray1905!", "qwerty123", "aaaaaaa", "Şifre123", "P@ssw0rd",
            "correct horse battery staple", "kX9#mQ2$vL7!pR4w", "v7#Lq9!xT2@mR5$kW8^zP3&n", "1234567890123456",
        ] {
            assert_eq!(analyze(password).estimate, estimate(password), "{password}");
        }
    }

    #[test]
    fn weak_passwords_say_why() {
        assert_eq!(
            findings("Galatasaray1905!"),
            [Finding::CommonWord, Finding::Year, Finding::PredictableCaps, Finding::EndingDigitsSymbols]
        );
        assert_eq!(findings("qwerty123"), [Finding::Common, Finding::Short, Finding::EndingDigitsSymbols]);
        assert_eq!(findings("aaaaaaa"), [Finding::Short, Finding::Repeats, Finding::OneKind]);
        assert_eq!(
            findings("Password1"),
            [Finding::Short, Finding::CommonWord, Finding::PredictableCaps, Finding::EndingDigitsSymbols]
        );
        assert_eq!(findings("password"), [Finding::Common, Finding::Short, Finding::OneKind]);
        assert!(findings("xmqasdfzk7Lp").contains(&Finding::KeyboardWalk), "{:?}", findings("xmqasdfzk7Lp"));
        assert!(findings("Xmabcdzk7Lp!").contains(&Finding::Sequence));
        assert!(findings("hunter2asdfghjkl").contains(&Finding::KeyboardWalk));
        assert!(findings("kitten123456").contains(&Finding::Sequence));
        // At most four, the most important first.
        let many = findings("Qwerty1990abc");
        assert!(many.len() <= MAX_FINDINGS && many.windows(2).all(|pair| pair[0] < pair[1]), "{many:?}");
        assert!(findings("").is_empty());
    }

    #[test]
    fn random_passwords_have_no_findings() {
        for password in ["FJg0L7g2kZi89oGayKtJ", "v7#Lq9!xT2@mR5$kW8^z", "Tq4@hZ8m!rW2kN6pX3$b"] {
            assert_eq!(password.chars().count(), 20);
            assert_eq!(findings(password), [], "{password}");
        }
        // A long random lowercase password is strong: one kind of character is no problem then.
        assert_eq!(findings("aetdgatxcydlxmynfslr"), []);
    }

    #[test]
    fn findings_have_keys_and_messages() {
        let keys: Vec<&str> = Finding::ALL.iter().map(|finding| finding.key()).collect();
        assert_eq!(keys.len(), 10);
        assert!(Finding::ALL.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(Finding::Short.message(), "Shorter than 12 characters.");
        assert_eq!(Finding::CommonWord.message(), "Contains a common word: guessing tools try these first.");
        assert_eq!(keycove_i18n::Lang::Tr.translate("Contains a common word: guessing tools try these first."), "Yaygın bir kelime içeriyor: tahmin araçları önce bunları dener.");
        let short = keycove_i18n::fill(keycove_i18n::Lang::Tr.translate("Shorter than {min} characters."), &[("min", &SHORT_BELOW)]);
        assert_eq!(short, "12 karakterden kısa.");
    }

    #[test]
    fn crack_times_follow_the_bits() {
        let times = crack_times_of_bits(11.);
        // 2^10 guesses.
        assert_eq!(times.online, 102.4);
        assert_eq!(times.offline_slow, 0.1024);
        assert_eq!(times.get(Scenario::OfflineFast), 1024e-10);
        assert_eq!(crack_times_of_bits(0.).online, 0.1);
        assert_eq!(analyze("password").crack_times(), estimate("password").crack_times());
        assert!(crack_times_of_bits(128.).offline_fast > CENTURIES_FROM_YEARS * YEAR);
        assert_eq!(Scenario::ALL.map(Scenario::key), ["online", "offline_slow", "offline_fast"]);
        assert_eq!(Scenario::Online.label(), "Online attack (10 guesses/s)");
    }

    #[test]
    fn crack_time_words() {
        assert_eq!(crack_time_text(0.), "instantly");
        assert_eq!(crack_time_text(0.999), "instantly");
        assert_eq!(crack_time_text(f64::NAN), "instantly");
        assert_eq!(crack_time_text(1.), "1 second");
        assert_eq!(crack_time_text(59.9), "59 seconds");
        assert_eq!(crack_time_text(60.), "1 minute");
        assert_eq!(crack_time_text(3599.), "59 minutes");
        assert_eq!(crack_time_text(3600.), "1 hour");
        assert_eq!(crack_time_text(DAY - 1.), "23 hours");
        assert_eq!(crack_time_text(DAY), "1 day");
        assert_eq!(crack_time_text(MONTH - 1.), "30 days");
        assert_eq!(crack_time_text(MONTH), "1 month");
        assert_eq!(crack_time_text(YEAR - 1.), "11 months");
        assert_eq!(crack_time_text(YEAR), "1 year");
        assert_eq!(crack_time_text(12. * YEAR), "12 years");
        assert_eq!(crack_time_text(999.9 * YEAR), "999 years");
        assert_eq!(crack_time_text(1000. * YEAR), "centuries");
        assert_eq!(crack_time_text(f64::INFINITY), "centuries");
        // Turkish has no plural after a number.
        let turkish = |key: &'static str, count: u64| keycove_i18n::fill(keycove_i18n::Lang::Tr.translate(key), &[("count", &count), ("years", &count)]);
        assert_eq!(turkish("{count} {count|minute|minutes}", 5), "5 dakika");
        assert_eq!(turkish("{count} {count|day|days}", 3), "3 gün");
        assert_eq!(turkish("{years} {years|year|years}", 12), "12 yıl");
        assert_eq!(keycove_i18n::Lang::Tr.translate("instantly"), "anında");
        assert_eq!(keycove_i18n::Lang::Tr.translate("centuries"), "yüzyıllar");
    }
}
