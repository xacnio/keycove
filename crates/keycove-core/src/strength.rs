//! Password strength, estimated from the patterns people actually use.
//!
//! A plain "length × character pool" count rates `Galatasaray1905!` as very strong. This
//! estimator charges what an attacker's guessing tools would: common passwords and words cost a
//! few bits each, years and keyboard walks are cheap, repeats and sequences nearly free. Only
//! random-looking characters earn the full pool rate.
//!
//! It works on a wiped scratch copy of the password and keeps no other copies (unlike zxcvbn,
//! which stores substrings in ordinary strings).

use keycove_i18n::{t, tr};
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

    /// What every app shows for a typed password: [`Strength::label`], except "Very common" for a
    /// very weak one that is a well-known password.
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

/// What a word of [`COMMON`] is, judged from the list's own text (never the password's): a
/// keyboard walk, a run of digits, one character repeated, or an ordinary word.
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

/// The common words found, by [`WordKind`].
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
    let mut by_length: Vec<&str> = COMMON.iter().copied().filter(|word| word.chars().count() >= 3).collect();
    by_length.sort_by_key(|word| std::cmp::Reverse(word.chars().count()));
    for text in by_length {
        let word: Vec<char> = text.chars().collect();
        if word.len() > normalized.len() {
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

/// How a character was charged in [`examine`]'s pass.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Charge {
    /// Not charged here: inside a common word or a year.
    Covered,
    /// Random-looking: the full pool rate.
    Fresh,
    /// The same as the one before.
    Repeat,
    /// One after (or before) the one before: `abc`, `321`.
    Sequence,
    /// Next to the one before on a keyboard row: `qwe`, `asdf`.
    Walk,
}

/// What [`examine`] noticed on the way, for [`analyze`]'s findings: counts and flags only, no
/// part of the password.
#[derive(Default)]
struct Signals {
    chars: usize,
    words: Words,
    years: usize,
    /// The longest runs of characters charged as each pattern (`aaa` is a repeat run of 2: the
    /// first `a` is fresh).
    repeat_run: usize,
    sequence_run: usize,
    walk_run: usize,
    /// Of lowercase, uppercase, digits and other characters, how many kinds appear.
    kinds: usize,
    /// A capital first and none after, with lowercase letters after it.
    first_capital_only: bool,
    /// Letters, then digits or symbols only after the last of them.
    tail_only: bool,
}

/// The one pass both [`estimate`] and [`analyze`] use, so the two can't disagree.
fn examine(password: &str) -> (Estimate, Signals) {
    let chars: Zeroizing<Vec<char>> = Zeroizing::new(password.chars().collect());
    if chars.is_empty() {
        let estimate = Estimate {
            bits: 0.,
            strength: Strength::VeryWeak,
            common: false,
        };
        return (estimate, Signals::default());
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
    let mut bits = words.total() as f64 * 11. + years as f64 * 7.;
    let lowered: Zeroizing<Vec<char>> = Zeroizing::new(chars.iter().map(|c| lower(*c)).collect());
    let mut signals = Signals {
        chars: chars.len(),
        years,
        ..Signals::default()
    };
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
                Some((prev, false)) if adjacent_on_keyboard(prev, current) => Charge::Walk,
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

// ---- Why a password is weak ----

/// Fewer characters than this gets [`Finding::Short`].
pub const SHORT_BELOW: usize = 12;

/// [`analyze`] gives at most this many findings, the most important first.
pub const MAX_FINDINGS: usize = 4;

/// A reason a typed password is easier to guess than it looks, with what to do about it.
/// Declared most important first: [`analyze`] lists them in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Finding {
    /// The whole password is a well-known one ([`Estimate::common`]).
    Common,
    /// Fewer than [`SHORT_BELOW`] characters.
    Short,
    /// Contains a word guessing lists try.
    CommonWord,
    /// Contains a year (1900–2039).
    Year,
    /// Contains a keyboard walk: `qwerty`, `asdf`.
    KeyboardWalk,
    /// Contains a sequence: `abc`, `123`, `987`.
    Sequence,
    /// Contains a character repeated: `aaa`.
    Repeats,
    /// Only one kind of character (and not strong anyway).
    OneKind,
    /// A capital letter at the start and nowhere else (and not strong anyway).
    PredictableCaps,
    /// Digits or symbols only at the end (and not strong anyway).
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

    /// `common`, `short`, `common_word`, `year`, `keyboard_walk`, `sequence`, `repeats`,
    /// `one_kind`, `predictable_caps`, `ending_digits_symbols`.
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

    /// One short line saying what is wrong and what to do, in the language in use.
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

/// A typed password's [`Estimate`] and why it is weak.
#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    /// The same as [`estimate`] gives.
    pub estimate: Estimate,
    /// At most [`MAX_FINDINGS`], most important first; none for a strong random password.
    pub findings: Vec<Finding>,
}

impl Analysis {
    /// [`crack_times_of_bits`] for the estimate's bits.
    pub fn crack_times(&self) -> CrackTimes {
        self.estimate.crack_times()
    }
}

/// [`estimate`], with the findings that explain it. Works on the same wiped scratch copies and
/// keeps no part of the password.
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
        // Patterns of three characters (`abc`, `qwe`, `aaa`) in a weak one; of four in a strong
        // one, where three turn up by chance in a few random passwords out of a hundred.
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

// ---- How long guessing would take ----

/// Guesses a second against a login page without a lockout.
pub const ONLINE_GUESSES_PER_SECOND: f64 = 10.;

/// Guesses a second against a leaked database whose passwords are stored with a slow hash
/// (bcrypt, scrypt, Argon2).
pub const OFFLINE_SLOW_GUESSES_PER_SECOND: f64 = 1e4;

/// Guesses a second against a leaked database whose passwords are stored with a fast hash
/// (MD5, SHA-1), on a rig of GPUs.
pub const OFFLINE_FAST_GUESSES_PER_SECOND: f64 = 1e10;

/// Who is guessing, and how fast.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scenario {
    /// [`ONLINE_GUESSES_PER_SECOND`].
    Online,
    /// [`OFFLINE_SLOW_GUESSES_PER_SECOND`].
    OfflineSlow,
    /// [`OFFLINE_FAST_GUESSES_PER_SECOND`].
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

    /// `online`, `offline_slow`, `offline_fast`.
    pub fn key(self) -> &'static str {
        match self {
            Scenario::Online => "online",
            Scenario::OfflineSlow => "offline_slow",
            Scenario::OfflineFast => "offline_fast",
        }
    }

    /// "Online attack (10 guesses/s)", "Leaked database, slow hash"…, in the language in use.
    pub fn label(self) -> &'static str {
        match self {
            Scenario::Online => t("Online attack (10 guesses/s)"),
            Scenario::OfflineSlow => t("Leaked database, slow hash"),
            Scenario::OfflineFast => t("Leaked database, fast hash"),
        }
    }
}

/// Seconds to find a password on average (half the guesses), per [`Scenario`].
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

/// The crack times of a password worth `bits` (an [`Estimate`]'s, or a generator's entropy):
/// on average 2^(bits − 1) guesses, at least one.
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
    /// [`crack_times_of_bits`] for these bits.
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

/// A crack time in words, in the language in use: "instantly" under a second, then whole
/// seconds, minutes, hours, days, months and years (rounded down), "centuries" from
/// [`CENTURIES_FROM_YEARS`] on.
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
    /// "Very strong" … "Very weak", in the language in use.
    pub fn label(self) -> &'static str {
        match self {
            Strength::VeryStrong => t("Very strong"),
            Strength::Strong => t("Strong"),
            Strength::Fair => t("Fair"),
            Strength::Weak => t("Weak"),
            Strength::VeryWeak => t("Very weak"),
        }
    }

    /// `very_weak`, `weak`, `fair`, `strong`, `very_strong`.
    pub fn key(self) -> &'static str {
        ["very_weak", "weak", "fair", "strong", "very_strong"][self as usize]
    }
}

// ---- The generator's meter ----

/// How strong passwords from the generator's settings are, from their entropy (they are random,
/// so the bits are the whole story): 100 bits and up very strong, 70 strong, 50 fair, below
/// that weak (never "very weak": the generator makes nothing shorter than 4).
pub fn rating_of_bits(bits: f64) -> Strength {
    match bits {
        bits if bits >= 100. => Strength::VeryStrong,
        bits if bits >= 70. => Strength::Strong,
        bits if bits >= 50. => Strength::Fair,
        _ => Strength::Weak,
    }
}

/// How full the generator's meter is (0.05 – 1.0): full at 100 bits, where "very strong"
/// starts, as [`Estimate::fraction`] fills for a typed password. The desktop and the browser
/// extension used to fill it at 128 bits, the phones at 100.
pub fn meter_of_bits(bits: f64) -> f32 {
    (bits / 100.).clamp(0.05, 1.) as f32
}

// ---- New master and section passwords ----

/// The shortest master password a person may choose, in characters (Unicode scalar values, as
/// Rust counts them; not UTF-16 units, not graphemes). Existing vaults with shorter ones still
/// unlock: only a new or changed password is checked.
pub const MIN_MASTER_CHARS: usize = 10;

/// The shortest protected-section password.
pub const MIN_SECTION_CHARS: usize = 8;

/// A password-only vault (no Secret Key) needs a master password at least this strong.
pub const PASSWORD_ONLY_MIN: Strength = Strength::Fair;

/// Why a new password can't be taken, first problem first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordProblem {
    /// Fewer than `min` characters.
    TooShort { min: usize },
    /// A password-only vault's master password below [`PASSWORD_ONLY_MIN`].
    TooWeak,
    /// The confirmation differs.
    Mismatch,
    /// A section password equal to the master password: the second lock would open with the first.
    SameAsMaster,
}

impl PasswordProblem {
    /// `too_short`, `too_weak`, `mismatch`, `same_as_master`.
    pub fn key(self) -> &'static str {
        match self {
            Self::TooShort { .. } => "too_short",
            Self::TooWeak => "too_weak",
            Self::Mismatch => "mismatch",
            Self::SameAsMaster => "same_as_master",
        }
    }

    /// What to show, in the language in use.
    pub fn message(self) -> String {
        match self {
            Self::TooShort { min } if min == MIN_SECTION_CHARS => t("Your section password must be at least 8 characters long.").to_owned(),
            Self::TooShort { min } => tr!("Your master password must be at least {MIN_PASSWORD_CHARS} characters long.", MIN_PASSWORD_CHARS = min),
            Self::TooWeak => t("Without a Secret Key your password is all that protects the vault. Choose a longer, less guessable one — a few unrelated words work well.").to_owned(),
            Self::Mismatch => t("Passwords don’t match.").to_owned(),
            Self::SameAsMaster => t("Choose a password different from your master password.").to_owned(),
        }
    }
}

impl std::fmt::Display for PasswordProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for PasswordProblem {}

/// The characters of a password typed as bytes; text that is not UTF-8 counts its bytes.
fn char_count(password: &[u8]) -> usize {
    std::str::from_utf8(password).map_or(password.len(), |text| text.chars().count())
}

/// What is wrong with a master password the person chose, the confirmation aside: under
/// [`MIN_MASTER_CHARS`], or for a `password_only` vault below [`PASSWORD_ONLY_MIN`] (text that
/// is not UTF-8 counts as too weak there).
pub fn new_master_problem(password: &[u8], password_only: bool) -> Option<PasswordProblem> {
    if char_count(password) < MIN_MASTER_CHARS {
        return Some(PasswordProblem::TooShort { min: MIN_MASTER_CHARS });
    }
    if password_only && std::str::from_utf8(password).map_or(true, |text| estimate(text).strength < PASSWORD_ONLY_MIN) {
        return Some(PasswordProblem::TooWeak);
    }
    None
}

/// The rule for a new master password, as every app's setup and "change master password" ask
/// it: long enough, strong enough for a password-only vault, typed the same twice.
pub fn check_new_master(password: &[u8], confirm: &[u8], password_only: bool) -> Result<(), PasswordProblem> {
    if let Some(problem) = new_master_problem(password, password_only) {
        return Err(problem);
    }
    if password != confirm {
        return Err(PasswordProblem::Mismatch);
    }
    Ok(())
}

/// The rule for a new protected-section password: [`MIN_SECTION_CHARS`], typed the same twice.
/// (That it differs from the master password needs the vault: see
/// [`crate::UnlockedVault::new_section_password`].)
pub fn check_new_section(password: &[u8], confirm: &[u8]) -> Result<(), PasswordProblem> {
    if char_count(password) < MIN_SECTION_CHARS {
        return Err(PasswordProblem::TooShort { min: MIN_SECTION_CHARS });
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
        assert_eq!(check_new_section(b"short", b"short"), Err(PasswordProblem::TooShort { min: 8 }));
        assert_eq!(check_new_section(b"long enough", b"long enougH"), Err(PasswordProblem::Mismatch));
        assert_eq!(check_new_section(b"long enough", b"long enough"), Ok(()));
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
        assert_eq!(findings("qwerty123"), [Finding::Common, Finding::Short, Finding::Sequence, Finding::EndingDigitsSymbols]);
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
