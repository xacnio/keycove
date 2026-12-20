//! Card networks and issuers, offline.
//!
//! The network comes from the number's leading digits (public IIN ranges). The issuer comes from
//! `data/cards.bin`, built by `scripts/build_card_data.py` from open BIN lists (see
//! THIRD_PARTY_NOTICES.md). Nothing about a card ever leaves the machine.

use keycove_i18n::{t, tr};
use std::io::Read;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    Visa,
    Mastercard,
    Amex,
    Troy,
    Discover,
    Diners,
    Jcb,
    UnionPay,
    Maestro,
    Mir,
    RuPay,
    Elo,
}

impl Network {
    fn from_code(code: u8) -> Option<Self> {
        Some(match code {
            1 => Self::Visa,
            2 => Self::Mastercard,
            3 => Self::Amex,
            4 => Self::Troy,
            5 => Self::Discover,
            6 => Self::Diners,
            7 => Self::Jcb,
            8 => Self::UnionPay,
            9 => Self::Maestro,
            10 => Self::Mir,
            11 => Self::RuPay,
            12 => Self::Elo,
            _ => return None,
        })
    }

    pub const ALL: [Network; 12] = [
        Self::Visa,
        Self::Mastercard,
        Self::Amex,
        Self::Troy,
        Self::Discover,
        Self::Diners,
        Self::Jcb,
        Self::UnionPay,
        Self::Maestro,
        Self::Mir,
        Self::RuPay,
        Self::Elo,
    ];

    /// The network a stored text names. Overviews keep [`Network::name`]; the phone apps and older
    /// builds also wrote keys (`amex`) or other spellings (`MIR`, `Master Card`), so any of them,
    /// in any case, is read.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::parse(name)
    }

    /// Reads a network from its name, its key or a common other spelling, ignoring case, spaces
    /// and dashes: `American Express`, `amex`, `AMEX`, `MIR`, `Master-Card`, `Diners`.
    pub fn parse(text: &str) -> Option<Self> {
        let squashed: String = text
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-' && *c != '_' && *c != '.')
            .flat_map(char::to_lowercase)
            .collect();
        if squashed.is_empty() {
            return None;
        }
        let aliases: &[(&str, Network)] = &[
            ("americanexpress", Self::Amex),
            ("dinersclub", Self::Diners),
            ("dinersclubinternational", Self::Diners),
            ("chinaunionpay", Self::UnionPay),
            ("cup", Self::UnionPay),
            ("мир", Self::Mir),
        ];
        Self::ALL
            .into_iter()
            .find(|network| squashed == network.key() || squashed == network.name().to_lowercase().replace(' ', ""))
            .or_else(|| aliases.iter().find(|(alias, _)| squashed == *alias).map(|(_, network)| *network))
    }

    /// A short key that stays the same in every language and build, for code that draws the
    /// network's mark: `visa`, `mastercard`, `amex`, `troy`, `discover`, `diners`, `jcb`,
    /// `unionpay`, `maestro`, `mir`, `rupay`, `elo`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Visa => "visa",
            Self::Mastercard => "mastercard",
            Self::Amex => "amex",
            Self::Troy => "troy",
            Self::Discover => "discover",
            Self::Diners => "diners",
            Self::Jcb => "jcb",
            Self::UnionPay => "unionpay",
            Self::Maestro => "maestro",
            Self::Mir => "mir",
            Self::RuPay => "rupay",
            Self::Elo => "elo",
        }
    }

    /// The brand as the network spells it, which is also what overviews store: "American
    /// Express" (its mark may say AMEX; the name is the full one), "Mir" (not "MIR"), "RuPay",
    /// "JCB", "UnionPay", "Diners Club".
    pub fn name(self) -> &'static str {
        match self {
            Self::Visa => "Visa",
            Self::Mastercard => "Mastercard",
            Self::Amex => "American Express",
            Self::Troy => "Troy",
            Self::Discover => "Discover",
            Self::Diners => "Diners Club",
            Self::Jcb => "JCB",
            Self::UnionPay => "UnionPay",
            Self::Maestro => "Maestro",
            Self::Mir => "Mir",
            Self::RuPay => "RuPay",
            Self::Elo => "Elo",
        }
    }

    /// The digit groups the number is printed in.
    pub fn groups(self, length: usize) -> &'static [usize] {
        match (self, length) {
            (Self::Amex, _) => &[4, 6, 5],
            (Self::Diners, 14) => &[4, 6, 4],
            (_, 19) => &[4, 4, 4, 4, 3],
            _ => &[4, 4, 4, 4],
        }
    }
}

/// The network from the leading digits alone. Needs at least one digit; more digits, better answer.
pub fn network_of(digits: &str) -> Option<Network> {
    let prefix = |count: usize| digits.get(..count).and_then(|head| head.parse::<u32>().ok());
    let within = |count: usize, low: u32, high: u32| prefix(count).is_some_and(|value| (low..=high).contains(&value));
    if within(4, 9792, 9792) {
        return Some(Network::Troy);
    }
    if within(2, 34, 34) || within(2, 37, 37) {
        return Some(Network::Amex);
    }
    if within(4, 2200, 2204) {
        return Some(Network::Mir);
    }
    if within(2, 51, 55) || within(4, 2221, 2720) {
        return Some(Network::Mastercard);
    }
    if within(1, 4, 4) {
        return Some(Network::Visa);
    }
    if within(4, 6011, 6011) || within(3, 644, 649) || within(2, 65, 65) {
        return Some(Network::Discover);
    }
    if within(4, 3528, 3589) {
        return Some(Network::Jcb);
    }
    if within(2, 36, 36) || within(3, 300, 305) || within(2, 38, 39) {
        return Some(Network::Diners);
    }
    if within(2, 62, 62) {
        return Some(Network::UnionPay);
    }
    if within(2, 50, 50) || within(2, 56, 69) {
        return Some(Network::Maestro);
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Credit,
    Debit,
    Prepaid,
    Charge,
}

impl Kind {
    /// The kinds a person picks between in the form.
    pub const CHOICES: [Kind; 3] = [Kind::Credit, Kind::Debit, Kind::Prepaid];

    pub fn key(self) -> &'static str {
        match self {
            Self::Credit => "credit",
            Self::Debit => "debit",
            Self::Prepaid => "prepaid",
            Self::Charge => "charge",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        [Self::Credit, Self::Debit, Self::Prepaid, Self::Charge].into_iter().find(|kind| kind.key() == key)
    }

    pub fn label(self) -> &'static str {
        t(self.label_key())
    }

    // Also used in element IDs, which stay the same in every language.
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Credit => "Credit card",
            Self::Debit => "Debit card",
            Self::Prepaid => "Prepaid card",
            Self::Charge => "Charge card",
        }
    }
}

/// What the number tells about a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Info {
    pub network: Option<Network>,
    /// The issuing bank, shortened for display: "Garanti BBVA", "Chase Bank".
    pub issuer: Option<&'static str>,
    /// The card programme or tier: "Bonus", "Maximum", "Platinum".
    pub product: Option<&'static str>,
    pub kind: Option<Kind>,
    pub business: bool,
    pub virtual_only: bool,
}

impl Info {
    /// What the card is, in one line: "Maximum · Credit card · Business · Virtual" (the parts
    /// known, in that order; empty when none is).
    pub fn product_line(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if let Some(product) = self.product {
            parts.push(product);
        }
        if let Some(kind) = self.kind {
            parts.push(kind.label());
        }
        if self.business {
            parts.push(t("Business"));
        }
        if self.virtual_only {
            parts.push(t("Virtual"));
        }
        parts.join(" · ")
    }
}

/// How many digits a complete number of its network has: 15 for Amex, 14 for Diners, else 16.
pub fn full_length(digits: &str) -> usize {
    match network_of(digits) {
        Some(Network::Amex) => 15,
        Some(Network::Diners) => 14,
        _ => 16,
    }
}

/// Whether the number has all its digits ([`full_length`]): only then is a failed Luhn check
/// worth a word, not while it is being typed.
pub fn number_complete(number: &str) -> bool {
    digits(number).len() >= full_length(&digits(number))
}

/// The warning under a card number that is complete but fails the Luhn check; `None` while it
/// is being typed or when it is fine.
pub fn number_warning(number: &str) -> Option<&'static str> {
    (number_complete(number) && !luhn_valid(number)).then(|| t("This card number looks invalid. A digit may be missing or incorrect."))
}

/// The digits of a card number, without spaces or dashes.
pub fn digits(number: &str) -> String {
    number.chars().filter(char::is_ascii_digit).collect()
}

/// Everything known about a number; the issuer needs its first six digits.
pub fn lookup(number: &str) -> Info {
    let digits = digits(number);
    let mut info = Info { network: network_of(&digits), ..Info::default() };
    if digits.len() < 6 {
        return info;
    }
    let Some(table) = table() else { return info };
    let head = &digits[..digits.len().min(8)];
    let scale = 10u32.pow(8 - head.len() as u32);
    let Ok(value) = head.parse::<u32>() else { return info };
    let (low, high) = (value * scale, value * scale + scale - 1);
    if let Some(index) = table.find(low, high) {
        let network = table.network[index];
        if let Some(network) = Network::from_code(network) {
            info.network = Some(network);
        }
        info.issuer = table.text(table.issuer[index]);
        info.product = table.text(table.label[index]);
        info.kind = match table.kind[index] {
            1 => Some(Kind::Credit),
            2 => Some(Kind::Debit),
            3 => Some(Kind::Prepaid),
            4 => Some(Kind::Charge),
            _ => None,
        };
        info.business = table.flags[index] & 1 != 0;
        info.virtual_only = table.flags[index] & 2 != 0;
    }
    info
}

/// A name for a new card from its number: "Garanti BBVA Bonus", "Akbank Visa", "Mastercard card".
pub fn suggested_title(number: &str) -> Option<String> {
    let info = lookup(number);
    let network = info.network.map(Network::name);
    match (info.issuer, info.product, network) {
        (Some(issuer), Some(product), _) if !issuer.contains(product) => Some(format!("{issuer} {product}")),
        (Some(issuer), _, Some(network)) => Some(format!("{issuer} {network}")),
        (Some(issuer), _, None) => Some(issuer.to_owned()),
        (None, _, Some(network)) if digits(number).len() >= 4 => Some(tr!("{network} card", network)),
        _ => None,
    }
}

/// What may be typed into the number field: digits, with spaces or dashes between groups.
pub fn number_input_ok(text: &str) -> bool {
    text.chars().all(|c| c.is_ascii_digit() || c == ' ' || c == '-') && digits(text).len() <= 19
}

/// What may be typed into a code field (security code, PIN): up to `max` digits.
pub fn code_input_ok(text: &str, max: usize) -> bool {
    text.len() <= max && text.chars().all(|c| c.is_ascii_digit())
}

/// What may be typed into the holder field: a name, without digits or symbols.
pub fn holder_input_ok(text: &str) -> bool {
    text.chars().count() <= 40 && text.chars().all(|c| c.is_alphabetic() || matches!(c, ' ' | '.' | '\'' | '-'))
}

/// What may be typed into the expiry field on the way to `MM/YY`: no month above 12.
pub fn expiry_input_ok(text: &str) -> bool {
    let (month, year) = match text.split_once('/') {
        Some((month, year)) => (month, Some(year)),
        None => (text, None),
    };
    let numeric = |part: &str| part.chars().all(|c| c.is_ascii_digit());
    if !numeric(month) || !year.is_none_or(numeric) {
        return false;
    }
    if year.is_some() && month.len() != 2 || year.is_some_and(|year| year.len() > 2) {
        return false;
    }
    // Typed or pasted without the slash: "0829".
    let (month, year_len) = if year.is_none() && month.len() > 2 { (&month[..2], month.len() - 2) } else { (month, 0) };
    if month.len() > 2 || year_len > 2 {
        return false;
    }
    month.len() < 2 || matches!(month.parse::<u32>(), Ok(1..=12))
}

/// The expiry field tidied while typing: "8" → "08/", "08" → "08/", "0829" → "08/29".
/// `growing` is whether the text just got longer, so deleting the slash is left alone.
pub fn tidy_expiry(text: &str, growing: bool) -> Option<String> {
    let digits = digits(text);
    let tidy = match digits.len() {
        1 if growing && digits.as_str() > "1" => format!("0{digits}/"),
        2 if growing && !text.contains('/') => format!("{digits}/"),
        3 | 4 if !text.contains('/') => format!("{}/{}", &digits[..2], &digits[2..]),
        _ => return None,
    };
    (tidy != text).then_some(tidy)
}

/// `(year, month)` of a card's expiry, with the full year. The month and year may be split by
/// `/`, `-`, `.` or spaces (`08/29`, `08-29`, `08.29`, `08 29`, `8 / 2029`), and the year may
/// have two digits or four: cards print it either way and people type what they see.
pub fn parse_expiry(text: &str) -> Option<(i32, u32)> {
    let mut parts = text.split(['/', '-', '.', ' ', '\t']).map(str::trim).filter(|part| !part.is_empty());
    let (month, year) = (parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let numeric = |part: &str| part.chars().all(|c| c.is_ascii_digit());
    if !numeric(month) || !numeric(year) || month.len() > 2 {
        return None;
    }
    let month: u32 = month.parse().ok().filter(|month| (1..=12).contains(month))?;
    let year: i32 = match year.len() {
        2 => 2000 + year.parse::<i32>().ok()?,
        4 => year.parse().ok()?,
        _ => return None,
    };
    Some((year, month))
}

/// Where a card stands against its expiry. One state for every app: the list's badge, the card
/// picture's "expired" mark and the filters all read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expiry {
    Valid,
    /// Its last month is this month or next.
    Soon,
    Expired,
}

impl Expiry {
    /// `valid`, `soon` or `expired`, as the phone apps receive it.
    pub fn key(self) -> &'static str {
        match self {
            Self::Valid => "valid",
            Self::Soon => "soon",
            Self::Expired => "expired",
        }
    }
}

/// Where a card with this typed expiry stands this month; `None` when the text isn't an expiry.
/// The month is the UTC one ([`this_month`]): a few hours either side of midnight on the last
/// day of a month make no difference to a card, and every device then agrees.
pub fn expiry_of(text: &str) -> Option<Expiry> {
    parse_expiry(text).map(|expiry| expiry_state(expiry, this_month()))
}

/// A card works through the last day of its expiry month.
pub fn expiry_state(expiry: (i32, u32), today: (i32, u32)) -> Expiry {
    let months = |(year, month): (i32, u32)| year * 12 + month as i32;
    match months(expiry) - months(today) {
        ..0 => Expiry::Expired,
        0 | 1 => Expiry::Soon,
        _ => Expiry::Valid,
    }
}

/// The current `(year, month)`, in UTC.
pub fn this_month() -> (i32, u32) {
    // Howard Hinnant's days-to-civil.
    let days = crate::now_ms().div_euclid(86_400_000) + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year as i32, month as u32)
}

/// The number in its printed groups: `4242 4242 4242 4242`, `3782 822463 10005`.
pub fn format(number: &str) -> String {
    let digits = digits(number);
    let groups = network_of(&digits).unwrap_or(Network::Visa).groups(digits.len());
    let mut out = String::with_capacity(digits.len() + groups.len());
    let mut rest = digits.as_str();
    for &size in groups {
        if rest.is_empty() {
            break;
        }
        let (group, tail) = rest.split_at(size.min(rest.len()));
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(group);
        rest = tail;
    }
    if !rest.is_empty() {
        out.push(' ');
        out.push_str(rest);
    }
    out
}

/// The number as the card picture prints it: `•••• •••• •••• 4242`, or all of it when
/// `reveal`. `formatted` is the number in its printed groups ([`format`]), made from `digits`
/// when empty; only its digits are hidden, so the groups stay where they are. Four digits or
/// fewer are never hidden (they are what a list shows anyway), and no number at all prints as
/// four groups of dots.
pub fn printed_number(digits: &str, formatted: &str, reveal: bool) -> String {
    let digits = self::digits(digits);
    if digits.is_empty() {
        return "•••• •••• •••• ••••".into();
    }
    let formatted = if formatted.trim().is_empty() { format(&digits) } else { formatted.to_owned() };
    if reveal || digits.len() <= 4 {
        return formatted;
    }
    let keep = digits.len() - 4;
    let mut seen = 0;
    formatted
        .chars()
        .map(|c| {
            if c.is_ascii_digit() {
                seen += 1;
                if seen <= keep { '•' } else { c }
            } else {
                c
            }
        })
        .collect()
}

/// Whether the number passes the Luhn check every card number carries.
pub fn luhn_valid(number: &str) -> bool {
    let digits = digits(number);
    if digits.len() < 12 {
        return false;
    }
    let sum: u32 = digits
        .bytes()
        .rev()
        .enumerate()
        .map(|(index, byte)| {
            let digit = u32::from(byte - b'0');
            if index % 2 == 1 {
                let doubled = digit * 2;
                if doubled > 9 { doubled - 9 } else { doubled }
            } else {
                digit
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

/// Overview keys for what the list shows of a card. The number itself stays in the details.
pub const ISSUER_KEY: &str = "card_issuer";
pub const NETWORK_KEY: &str = "card_network";
const KIND_KEY: &str = "card_kind";
const VIRTUAL_KEY: &str = "card_virtual";

/// Records a card's bank, network, kind and whether it is virtual in its overview, for the list
/// picture and its filters. `info` is the lookup with any corrections the person made.
pub fn stamp(extra: &mut crate::model::Extra, info: &Info) {
    let mut set = |key: &str, value: Option<&str>| match value {
        Some(value) => {
            extra.insert(key.to_owned(), serde_json::Value::String(value.to_owned()));
        }
        None => {
            extra.remove(key);
        }
    };
    set(ISSUER_KEY, info.issuer);
    set(NETWORK_KEY, info.network.map(Network::name));
    set(KIND_KEY, info.kind.map(Kind::key));
    extra.insert(VIRTUAL_KEY.to_owned(), serde_json::Value::Bool(info.virtual_only));
}

const EXPIRY_KEY: &str = "card_expiry";

/// Records the expiry month in the overview, so the list can flag expired cards.
pub fn stamp_expiry(extra: &mut crate::model::Extra, expiry: &str) {
    match parse_expiry(expiry) {
        Some((year, month)) => {
            extra.insert(EXPIRY_KEY.to_owned(), serde_json::Value::String(format!("{year:04}-{month:02}")));
        }
        None => {
            extra.remove(EXPIRY_KEY);
        }
    }
}

/// Where the card recorded in `extra` stands against its expiry, if it has one.
pub fn stamped_expiry(extra: &crate::model::Extra) -> Option<Expiry> {
    let (year, month) = extra.get(EXPIRY_KEY)?.as_str()?.split_once('-')?;
    Some(expiry_state((year.parse().ok()?, month.parse().ok()?), this_month()))
}

/// The kind recorded by `stamp`.
pub fn stamped_kind(extra: &crate::model::Extra) -> Option<Kind> {
    Kind::from_key(extra.get(KIND_KEY)?.as_str()?)
}

/// Whether `stamp` recorded the card as virtual; `None` for cards stamped before this was kept.
pub fn stamped_virtual(extra: &crate::model::Extra) -> Option<bool> {
    extra.get(VIRTUAL_KEY)?.as_bool()
}

/// The colour a bank's cards are known by, for the card picture.
pub fn bank_color(issuer: &str) -> Option<u32> {
    Some(match issuer {
        "Garanti BBVA" => 0x00845a,
        "İş Bankası" => 0x0b4ea2,
        "Ziraat Bankası" | "Ziraat Katılım" => 0xd5121b,
        "Akbank" => 0xd8131b,
        "Yapı Kredi" => 0x0a3d91,
        "VakıfBank" | "Vakıf Katılım" => 0xc79a12,
        "Halkbank" => 0x0a63b0,
        "QNB" => 0x6b1f6e,
        "DenizBank" => 0x0b4a8f,
        "TEB" => 0x009a4a,
        "ING" => 0xe8590c,
        "Kuveyt Türk" => 0x00894a,
        "HSBC" => 0xc8102e,
        "Papara" => 0x4b2bd6,
        _ => return None,
    })
}

struct Table {
    text: Vec<String>,
    start: Vec<u32>,
    span: Vec<u16>,
    issuer: Vec<u16>,
    label: Vec<u16>,
    network: Vec<u8>,
    kind: Vec<u8>,
    flags: Vec<u8>,
}

impl Table {
    fn text(&'static self, index: u16) -> Option<&'static str> {
        let text = self.text.get(usize::from(index))?.as_str();
        (!text.is_empty()).then_some(text)
    }

    /// The first segment overlapping `low..=high`, preferring one that names an issuer.
    fn find(&self, low: u32, high: u32) -> Option<usize> {
        let end = |index: usize| self.start[index] + u32::from(self.span[index]);
        let first = self.start.partition_point(|&start| start <= low).saturating_sub(1);
        let mut found = None;
        for index in first..self.start.len() {
            if self.start[index] > high {
                break;
            }
            if end(index) < low {
                continue;
            }
            if self.issuer[index] != 0 {
                return Some(index);
            }
            found.get_or_insert(index);
        }
        found
    }

    fn parse(bytes: &[u8]) -> Option<Self> {
        let payload = bytes.strip_prefix(b"KCC1")?;
        let mut data = Vec::new();
        flate2::read::ZlibDecoder::new(payload).read_to_end(&mut data).ok()?;
        let mut rest = data.as_slice();
        let mut take = |count: usize| -> Option<&[u8]> {
            let (head, tail) = rest.split_at_checked(count)?;
            rest = tail;
            Some(head)
        };
        let u32_at = |slice: &[u8]| u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
        let u16s = |slice: &[u8]| slice.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        let strings = u32_at(take(4)?) as usize;
        let mut text = Vec::with_capacity(strings);
        for _ in 0..strings {
            let length = usize::from(take(1)?[0]);
            text.push(String::from_utf8_lossy(take(length)?).into_owned());
        }
        let count = u32_at(take(4)?) as usize;
        let start = take(count * 4)?.as_chunks::<4>().0.iter().map(|quad| u32::from_le_bytes(*quad)).collect();
        let span = u16s(take(count * 2)?);
        let issuer = u16s(take(count * 2)?);
        let label = u16s(take(count * 2)?);
        let network = take(count)?.to_vec();
        let kind = take(count)?.to_vec();
        let flags = take(count)?.to_vec();
        Some(Self { text, start, span, issuer, label, network, kind, flags })
    }
}

fn table() -> Option<&'static Table> {
    static TABLE: OnceLock<Option<Table>> = OnceLock::new();
    TABLE.get_or_init(|| Table::parse(include_bytes!("../data/cards.bin"))).as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_networks_from_digits() {
        assert_eq!(network_of("4242424242424242"), Some(Network::Visa));
        assert_eq!(network_of("5555555555554444"), Some(Network::Mastercard));
        assert_eq!(network_of("2223003122003222"), Some(Network::Mastercard));
        assert_eq!(network_of("378282246310005"), Some(Network::Amex));
        assert_eq!(network_of("9792040000000000"), Some(Network::Troy));
        assert_eq!(network_of("6011111111111117"), Some(Network::Discover));
        assert_eq!(network_of("3530111333300000"), Some(Network::Jcb));
        assert_eq!(network_of("4"), Some(Network::Visa));
        assert_eq!(network_of(""), None);
    }

    #[test]
    fn finds_turkish_issuers() {
        let info = lookup("4543 6000 0000 0000");
        assert_eq!(info.issuer, Some("İş Bankası"));
        assert_eq!(info.product, Some("Maximum"));
        assert_eq!(info.network, Some(Network::Visa));
        assert_eq!(info.kind, Some(Kind::Credit));
        let troy = lookup("979204");
        assert_eq!(troy.issuer, Some("İş Bankası"));
        assert_eq!(troy.network, Some(Network::Troy));
        assert_eq!(lookup("5400 61").issuer, Some("Yapı Kredi"));
    }

    #[test]
    fn keeps_fields_to_their_shape() {
        assert!(number_input_ok("4543 6000-0000"));
        assert!(!number_input_ok("4543a"));
        assert!(!number_input_ok("12345678901234567890"));
        assert!(code_input_ok("123", 4) && !code_input_ok("12a", 4) && !code_input_ok("12345", 4));
        assert!(holder_input_ok("Ayşe O'Neil-Çetin") && !holder_input_ok("Ali 2"));
        for good in ["", "0", "1", "08", "12", "08/", "08/2", "08/29", "0829"] {
            assert!(expiry_input_ok(good), "{good}");
        }
        for bad in ["13", "00", "8/29", "08/295", "08/2a", "a", "08299"] {
            assert!(!expiry_input_ok(bad), "{bad}");
        }
        assert_eq!(tidy_expiry("8", true).as_deref(), Some("08/"));
        assert_eq!(tidy_expiry("1", true), None);
        assert_eq!(tidy_expiry("08", true).as_deref(), Some("08/"));
        assert_eq!(tidy_expiry("08", false), None);
        assert_eq!(tidy_expiry("0829", true).as_deref(), Some("08/29"));
    }

    #[test]
    fn knows_expired_cards() {
        assert_eq!(parse_expiry("08/29"), Some((2029, 8)));
        assert_eq!(parse_expiry("13/29"), None);
        assert_eq!(expiry_state((2026, 11), (2026, 12)), Expiry::Expired);
        assert_eq!(expiry_state((2026, 12), (2026, 12)), Expiry::Soon);
        assert_eq!(expiry_state((2027, 1), (2026, 12)), Expiry::Soon);
        assert_eq!(expiry_state((2027, 2), (2026, 12)), Expiry::Valid);
        let (year, month) = this_month();
        assert!((2024..2100).contains(&year) && (1..=12).contains(&month));
    }

    #[test]
    fn reads_expiry_in_the_ways_cards_print_it() {
        for (text, want) in [
            ("08/29", (2029, 8)),
            ("08/2029", (2029, 8)),
            ("08-29", (2029, 8)),
            ("08.29", (2029, 8)),
            ("08 29", (2029, 8)),
            (" 8 / 2029 ", (2029, 8)),
            ("12-2031", (2031, 12)),
        ] {
            assert_eq!(parse_expiry(text), Some(want), "{text}");
        }
        for bad in ["", "08", "0829", "13/29", "00/29", "08/295", "08/2a", "08/29/30", "123/29", "-08/29x"] {
            assert_eq!(parse_expiry(bad), None, "{bad}");
        }
        assert_eq!(expiry_of("01/2000"), Some(Expiry::Expired));
        assert_eq!(expiry_of("01.99"), Some(Expiry::Valid));
        assert_eq!(expiry_of("soon"), None);
        assert_eq!(Expiry::Soon.key(), "soon");
    }

    #[test]
    fn names_networks_one_way() {
        assert_eq!(Network::Amex.name(), "American Express");
        assert_eq!(Network::Mir.name(), "Mir");
        assert_eq!(Network::RuPay.name(), "RuPay");
        for text in ["American Express", "amex", "AMEX", "american-express"] {
            assert_eq!(Network::parse(text), Some(Network::Amex), "{text}");
        }
        assert_eq!(Network::parse("MIR"), Some(Network::Mir));
        assert_eq!(Network::parse("Master Card"), Some(Network::Mastercard));
        assert_eq!(Network::parse("Diners"), Some(Network::Diners));
        assert_eq!(Network::parse(""), None);
        assert_eq!(Network::parse("Bonus"), None);
        // Every stored name and every key reads back.
        for network in Network::ALL {
            assert_eq!(Network::from_name(network.name()), Some(network));
            assert_eq!(Network::parse(network.key()), Some(network));
        }
    }

    #[test]
    fn prints_numbers_with_the_last_four_shown() {
        assert_eq!(printed_number("4242424242424242", "4242 4242 4242 4242", false), "•••• •••• •••• 4242");
        assert_eq!(printed_number("4242424242424242", "4242 4242 4242 4242", true), "4242 4242 4242 4242");
        assert_eq!(printed_number("378282246310005", "", false), "•••• •••••• •0005");
        assert_eq!(printed_number("4242", "4242", false), "4242");
        assert_eq!(printed_number("", "", false), "•••• •••• •••• ••••");
        assert_eq!(printed_number("4242 4242 4242 4242", "4242 4242 4242 4242", false), "•••• •••• •••• 4242");
    }

    #[test]
    fn suggests_titles() {
        assert_eq!(suggested_title("4543 6000 0000 0000").as_deref(), Some("İş Bankası Maximum"));
        assert_eq!(suggested_title("5555").as_deref(), Some("Mastercard card"));
        assert_eq!(suggested_title("55"), None);
    }

    #[test]
    fn finds_foreign_issuers() {
        let info = lookup("424242");
        assert_eq!(info.network, Some(Network::Visa));
        assert!(info.issuer.is_some());
        assert_eq!(lookup("42").issuer, None);
    }

    #[test]
    fn formats_and_checks() {
        assert_eq!(format("4242424242424242"), "4242 4242 4242 4242");
        assert_eq!(format("378282246310005"), "3782 822463 10005");
        assert_eq!(format("42424"), "4242 4");
        assert!(luhn_valid("4242 4242 4242 4242"));
        assert!(!luhn_valid("4242 4242 4242 4241"));
    }

    #[test]
    fn product_line_and_number_warning() {
        let info = Info { product: Some("Maximum"), kind: Some(Kind::Credit), business: true, virtual_only: true, ..Info::default() };
        assert_eq!(info.product_line(), format!("Maximum · {} · Business · Virtual", Kind::Credit.label()));
        assert_eq!(Info::default().product_line(), "");
        assert_eq!(number_warning("4111 1111 1111 1112"), Some("This card number looks invalid. A digit may be missing or incorrect."));
        assert_eq!(number_warning("4111 1111 1111 111"), None, "still being typed");
        assert_eq!(number_warning("4111 1111 1111 1111"), None);
        // Amex is complete at 15.
        assert!(number_complete("3782 822463 10005") && number_warning("3782 822463 10005").is_none());
    }
}
