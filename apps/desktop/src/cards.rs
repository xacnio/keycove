//! Card networks and issuers, offline.
//!
//! The network comes from the number's leading digits (public IIN ranges). The issuer comes from
//! `data/cards.bin`, built by `scripts/build_card_data.py` from open BIN lists (see
//! THIRD_PARTY_NOTICES.md). Nothing about a card ever leaves the machine.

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

    pub fn from_name(name: &str) -> Option<Self> {
        (1..=12).filter_map(Self::from_code).find(|network| network.name() == name)
    }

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

    fn key(self) -> &'static str {
        match self {
            Self::Credit => "credit",
            Self::Debit => "debit",
            Self::Prepaid => "prepaid",
            Self::Charge => "charge",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        [Self::Credit, Self::Debit, Self::Prepaid, Self::Charge].into_iter().find(|kind| kind.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Credit => "Kredi kartı",
            Self::Debit => "Banka kartı",
            Self::Prepaid => "Ön ödemeli",
            Self::Charge => "Charge kart",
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

/// A name for a new card from its number: "Garanti BBVA Bonus", "Akbank Visa", "Mastercard kart".
pub fn suggested_title(number: &str) -> Option<String> {
    let info = lookup(number);
    let network = info.network.map(Network::name);
    match (info.issuer, info.product, network) {
        (Some(issuer), Some(product), _) if !issuer.contains(product) => Some(format!("{issuer} {product}")),
        (Some(issuer), _, Some(network)) => Some(format!("{issuer} {network}")),
        (Some(issuer), _, None) => Some(issuer.to_owned()),
        (None, _, Some(network)) if digits(number).len() >= 4 => Some(format!("{network} kart")),
        _ => None,
    }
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
pub fn stamp(extra: &mut keycove_core::model::Extra, info: &Info) {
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

/// The kind recorded by `stamp`.
pub fn stamped_kind(extra: &keycove_core::model::Extra) -> Option<Kind> {
    Kind::from_key(extra.get(KIND_KEY)?.as_str()?)
}

/// Whether `stamp` recorded the card as virtual; `None` for cards stamped before this was kept.
pub fn stamped_virtual(extra: &keycove_core::model::Extra) -> Option<bool> {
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
    fn suggests_titles() {
        assert_eq!(suggested_title("4543 6000 0000 0000").as_deref(), Some("İş Bankası Maximum"));
        assert_eq!(suggested_title("5555").as_deref(), Some("Mastercard kart"));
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
}
