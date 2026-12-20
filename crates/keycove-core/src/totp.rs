//! Time-based one-time passwords (RFC 6238) and `otpauth://` setup links.

use keycove_i18n::t;
use crate::{Error, Result, SecretString};
use hmac::{Hmac, KeyInit, Mac};
use keycove_crypto::SecretBytes;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Algorithm {
    #[default]
    Sha1,
    Sha256,
    Sha512,
}

impl Algorithm {
    /// As links and the apps write it: `SHA1`, `SHA256`, `SHA512`.
    pub fn key(self) -> &'static str {
        match self {
            Algorithm::Sha1 => "SHA1",
            Algorithm::Sha256 => "SHA256",
            Algorithm::Sha512 => "SHA512",
        }
    }
}

/// Percent-encodes all but the RFC 3986 unreserved characters.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Totp {
    /// Base32 as the service gave it, normalised to upper case without spaces or padding.
    pub secret: SecretString,
    #[serde(default)]
    pub algorithm: Algorithm,
    #[serde(default = "default_digits")]
    pub digits: u8,
    #[serde(default = "default_period")]
    pub period: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issuer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

fn default_digits() -> u8 {
    6
}

fn default_period() -> u32 {
    30
}

impl Totp {
    /// A secret typed in by hand, with the usual defaults (SHA-1, 6 digits, 30 seconds).
    pub fn from_secret(base32: &str) -> Result<Self> {
        let secret = normalize_secret(base32)?;
        Ok(Self {
            secret,
            algorithm: Algorithm::Sha1,
            digits: 6,
            period: 30,
            issuer: None,
            account: None,
        })
    }

    /// A second copy, the secret in wiped memory of its own.
    pub fn duplicate(&self) -> Self {
        Self {
            secret: self.secret.try_clone(),
            algorithm: self.algorithm,
            digits: self.digits,
            period: self.period,
            issuer: self.issuer.clone(),
            account: self.account.clone(),
        }
    }

    /// The `otpauth://` setup link, for moving the secret to another app (see [`Totp::link`]),
    /// with no title to stand in for a missing issuer.
    pub fn to_uri(&self) -> Zeroizing<String> {
        self.link("")
    }

    /// The `otpauth://` setup link every app shows, puts in a QR code and fills the editor with:
    /// `otpauth://totp/Issuer:account?secret=…&issuer=Issuer&algorithm=SHA1&digits=6&period=30`.
    ///
    /// The item's `title` stands in for a missing issuer (authenticator apps group codes by it).
    /// The algorithm, digits and period are always written, even the defaults: some apps read a
    /// missing one wrongly. Text is percent-encoded but for the RFC 3986 unreserved characters.
    pub fn link(&self, title: &str) -> Zeroizing<String> {
        let issuer = self
            .issuer
            .as_deref()
            .map(str::trim)
            .filter(|issuer| !issuer.is_empty())
            .unwrap_or(title.trim());
        let mut uri = Zeroizing::new(String::from("otpauth://totp/"));
        if !issuer.is_empty() {
            uri.push_str(&encode(issuer));
            uri.push(':');
        }
        uri.push_str(&encode(self.account.as_deref().unwrap_or_default()));
        uri.push_str("?secret=");
        uri.push_str(self.secret.expose());
        if !issuer.is_empty() {
            uri.push_str("&issuer=");
            uri.push_str(&encode(issuer));
        }
        uri.push_str("&algorithm=");
        uri.push_str(self.algorithm.key());
        uri.push_str(&format!("&digits={}&period={}", self.digits, self.period));
        uri
    }

    /// Parses `otpauth://totp/Issuer:account?secret=...&issuer=...&algorithm=...&digits=...&period=...`.
    pub fn from_uri(uri: &str) -> Result<Self> {
        let url = url::Url::parse(uri.trim()).map_err(|_| Error::InvalidTotp(t("not a link")))?;
        if url.scheme() != "otpauth" {
            return Err(Error::InvalidTotp(t("not an otpauth link")));
        }
        if url.host_str().map(str::to_ascii_lowercase).as_deref() != Some("totp") {
            return Err(Error::InvalidTotp(t("only time-based codes are supported")));
        }

        let label = percent_decode(url.path().trim_start_matches('/'));
        let (label_issuer, account) = match label.split_once(':') {
            Some((issuer, account)) => (Some(issuer.trim().to_owned()), account.trim().to_owned()),
            None => (None, label.trim().to_owned()),
        };

        let mut secret = None;
        let mut totp_issuer = None;
        let mut algorithm = Algorithm::Sha1;
        let mut digits = 6;
        let mut period = 30;
        for (key, value) in url.query_pairs() {
            match key.to_ascii_lowercase().as_str() {
                "secret" => secret = Some(normalize_secret(&value)?),
                "issuer" => totp_issuer = Some(value.into_owned()),
                "algorithm" => {
                    algorithm = match value.to_ascii_uppercase().as_str() {
                        "SHA1" => Algorithm::Sha1,
                        "SHA256" => Algorithm::Sha256,
                        "SHA512" => Algorithm::Sha512,
                        _ => return Err(Error::InvalidTotp(t("unknown algorithm"))),
                    }
                }
                "digits" => digits = value.parse().map_err(|_| Error::InvalidTotp(t("bad digits")))?,
                "period" => period = value.parse().map_err(|_| Error::InvalidTotp(t("bad period")))?,
                _ => {}
            }
        }

        let totp = Self {
            secret: secret.ok_or(Error::InvalidTotp(t("no secret")))?,
            algorithm,
            digits,
            period,
            issuer: totp_issuer.or(label_issuer).filter(|issuer| !issuer.is_empty()),
            account: Some(account).filter(|account| !account.is_empty()),
        };
        totp.validate()?;
        Ok(totp)
    }

    fn validate(&self) -> Result<()> {
        if !(6..=10).contains(&self.digits) {
            return Err(Error::InvalidTotp(t("digits must be 6 to 10")));
        }
        if !(1..=3600).contains(&self.period) {
            return Err(Error::InvalidTotp(t("period out of range")));
        }
        Ok(())
    }

    /// The code for a moment, e.g. `"482913"`.
    pub fn code_at(&self, unix_seconds: u64) -> Result<Zeroizing<String>> {
        self.validate()?;
        let key = decode_base32(self.secret.expose())?;
        let counter = (unix_seconds / u64::from(self.period)).to_be_bytes();
        let mut digest = match self.algorithm {
            Algorithm::Sha1 => hmac::<Hmac<sha1::Sha1>>(&key, &counter),
            Algorithm::Sha256 => hmac::<Hmac<sha2::Sha256>>(&key, &counter),
            Algorithm::Sha512 => hmac::<Hmac<sha2::Sha512>>(&key, &counter),
        };
        // RFC 4226 dynamic truncation.
        let offset = usize::from(digest[digest.len() - 1] & 0x0f);
        let mut binary = u32::from_be_bytes(digest[offset..offset + 4].try_into().expect("4 bytes"))
            & 0x7fff_ffff;
        digest.zeroize();
        let mut value = u64::from(binary) % 10u64.pow(u32::from(self.digits));
        binary.zeroize();
        let code = Zeroizing::new(format!("{value:0width$}", width = usize::from(self.digits)));
        value.zeroize();
        Ok(code)
    }

    pub fn code_now(&self) -> Result<Zeroizing<String>> {
        self.code_at(unix_seconds())
    }

    /// Seconds until the code shown at `unix_seconds` changes.
    pub fn remaining_at(&self, unix_seconds: u64) -> u32 {
        let period = u64::from(self.period.max(1));
        (period - unix_seconds % period) as u32
    }
}

/// A code as every screen shows it, in groups to read at a glance: two for 5 to 8 characters
/// (`482 913`, `123 4567`, `1234 5678`), three for 9 or more (`123 456 789`, `123 456 7890`).
/// The groups are as even as they can be, the longer ones last; a code of 4 or fewer stays whole.
///
/// The lists used to cut every 3 (4 for 8 digits), leaving a lone digit at 7 and 10; the detail
/// views and the watches cut in half. Both agreed for 6 and 8 digits, the usual lengths.
pub fn group_code(code: &str) -> String {
    let chars: Vec<char> = code.chars().collect();
    let count = chars.len();
    if count <= 4 {
        return code.to_owned();
    }
    let groups = count.div_ceil(4);
    let (size, longer) = (count / groups, count % groups);
    let mut out = String::with_capacity(count + groups);
    let mut at = 0;
    for group in 0..groups {
        if group > 0 {
            out.push(' ');
        }
        let take = size + usize::from(group >= groups - longer);
        out.extend(&chars[at..at + take]);
        at += take;
    }
    out
}

pub fn unix_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn hmac<M: KeyInit + Mac>(key: &SecretBytes, message: &[u8]) -> Vec<u8> {
    let mut mac = <M as KeyInit>::new_from_slice(key.expose()).expect("HMAC takes any key length");
    mac.update(message);
    mac.finalize().into_bytes().to_vec()
}

fn normalize_secret(text: &str) -> Result<SecretString> {
    let mut cleaned = Zeroizing::new(String::with_capacity(text.len()));
    for c in text.chars() {
        match c {
            ' ' | '-' | '=' | '\t' => {}
            c if c.is_ascii_alphanumeric() => cleaned.push(c.to_ascii_uppercase()),
            _ => return Err(Error::InvalidTotp(t("secret is not base32"))),
        }
    }
    let decoded = decode_base32(&cleaned)?;
    if decoded.len() < 10 {
        return Err(Error::InvalidTotp(t("secret is too short")));
    }
    Ok(SecretString::new(&cleaned))
}

/// RFC 4648 base32, case-insensitive, padding optional. Decodes into protected memory.
fn decode_base32(text: &str) -> Result<SecretBytes> {
    let symbols: Zeroizing<Vec<u8>> = Zeroizing::new(text.bytes().filter(|&b| b != b'=').collect());
    let mut out = SecretBytes::zeroed(symbols.len() * 5 / 8);
    let mut buffer: u64 = 0;
    let mut bits = 0;
    let mut at = 0;
    for &symbol in symbols.iter() {
        let value = match symbol.to_ascii_uppercase() {
            c @ b'A'..=b'Z' => c - b'A',
            c @ b'2'..=b'7' => c - b'2' + 26,
            _ => return Err(Error::InvalidTotp(t("secret is not base32"))),
        };
        buffer = (buffer << 5) | u64::from(value);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            if at < out.len() {
                out.expose_mut()[at] = (buffer >> bits) as u8;
                at += 1;
            }
        }
    }
    buffer.zeroize();
    if at == 0 {
        return Err(Error::InvalidTotp(t("empty secret")));
    }
    out.truncate(at);
    Ok(out)
}

fn percent_decode(text: &str) -> String {
    url::form_urlencoded::parse(format!("x={}", text.replace('+', "%2B")).as_bytes())
        .next()
        .map(|(_, value)| value.into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_codes_for_reading() {
        assert_eq!(group_code("482913"), "482 913");
        assert_eq!(group_code("12345678"), "1234 5678");
        assert_eq!(group_code("1234567"), "123 4567");
        assert_eq!(group_code("12345"), "12 345");
        assert_eq!(group_code("123456789"), "123 456 789");
        assert_eq!(group_code("1234567890"), "123 456 7890");
        assert_eq!(group_code("1234"), "1234");
        assert_eq!(group_code(""), "");
    }

    fn base32(bytes: &[u8]) -> String {
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
        let mut out = String::new();
        let (mut buffer, mut bits) = (0u64, 0);
        for &byte in bytes {
            buffer = (buffer << 8) | u64::from(byte);
            bits += 8;
            while bits >= 5 {
                bits -= 5;
                out.push(ALPHABET[((buffer >> bits) & 31) as usize] as char);
            }
        }
        if bits > 0 {
            out.push(ALPHABET[((buffer << (5 - bits)) & 31) as usize] as char);
        }
        out
    }

    fn rfc(algorithm: Algorithm, seed: &[u8]) -> Totp {
        let mut totp = Totp::from_secret(&base32(seed)).unwrap();
        totp.algorithm = algorithm;
        totp.digits = 8;
        totp
    }

    /// RFC 6238 appendix B.
    #[test]
    fn setup_links_round_trip() {
        let original = Totp::from_uri(
            "otpauth://totp/My%20Bank:ali%40example.com?secret=JBSWY3DPEHPK3PXP&issuer=My%20Bank&algorithm=SHA256&digits=8&period=60",
        )
        .unwrap();
        let back = Totp::from_uri(&original.to_uri()).unwrap();
        assert_eq!(back, original);
        let plain = Totp::from_secret("JBSWY3DPEHPK3PXP").unwrap();
        assert_eq!(plain.to_uri().as_str(), "otpauth://totp/?secret=JBSWY3DPEHPK3PXP&algorithm=SHA1&digits=6&period=30");
        // The title stands in for a missing issuer; an issuer of its own wins.
        assert_eq!(
            plain.link("My Bank").as_str(),
            "otpauth://totp/My%20Bank:?secret=JBSWY3DPEHPK3PXP&issuer=My%20Bank&algorithm=SHA1&digits=6&period=30"
        );
        assert_eq!(Totp::from_uri(&plain.link("My Bank")).unwrap().issuer.as_deref(), Some("My Bank"));
        assert!(original.link("Other").starts_with("otpauth://totp/My%20Bank:ali%40example.com?"));
        assert_eq!(Totp::from_uri(&original.link("Other")).unwrap(), original);
    }

    #[test]
    fn rfc_6238_vectors() {
        let sha1 = rfc(Algorithm::Sha1, b"12345678901234567890");
        let sha256 = rfc(Algorithm::Sha256, b"12345678901234567890123456789012");
        let sha512 = rfc(
            Algorithm::Sha512,
            b"1234567890123456789012345678901234567890123456789012345678901234",
        );
        let cases: [(u64, &str, &str, &str); 6] = [
            (59, "94287082", "46119246", "90693936"),
            (1111111109, "07081804", "68084774", "25091201"),
            (1111111111, "14050471", "67062674", "99943326"),
            (1234567890, "89005924", "91819424", "93441116"),
            (2000000000, "69279037", "90698825", "38618901"),
            (20000000000, "65353130", "77737706", "47863826"),
        ];
        for (time, one, two_five_six, five_twelve) in cases {
            assert_eq!(sha1.code_at(time).unwrap().as_str(), one, "SHA-1 at {time}");
            assert_eq!(sha256.code_at(time).unwrap().as_str(), two_five_six, "SHA-256 at {time}");
            assert_eq!(sha512.code_at(time).unwrap().as_str(), five_twelve, "SHA-512 at {time}");
        }
    }

    #[test]
    fn parses_setup_links() {
        let totp = Totp::from_uri(
            "otpauth://totp/Discord:alperen%40example.com?secret=JBSWY3DPEHPK3PXP&issuer=Discord",
        )
        .unwrap();
        assert_eq!(totp.issuer.as_deref(), Some("Discord"));
        assert_eq!(totp.account.as_deref(), Some("alperen@example.com"));
        assert_eq!(totp.secret.expose(), "JBSWY3DPEHPK3PXP");
        assert_eq!((totp.digits, totp.period, totp.algorithm), (6, 30, Algorithm::Sha1));

        let custom = Totp::from_uri(
            "otpauth://totp/acct?secret=jbsw%20y3dp%20ehpk%203pxp&algorithm=SHA256&digits=8&period=60",
        )
        .unwrap();
        assert_eq!(custom.secret.expose(), "JBSWY3DPEHPK3PXP");
        assert_eq!((custom.digits, custom.period, custom.algorithm), (8, 60, Algorithm::Sha256));
        assert_eq!(custom.issuer, None);
    }

    #[test]
    fn rejects_bad_links() {
        for bad in [
            "https://example.com",
            "otpauth://hotp/x?secret=JBSWY3DPEHPK3PXP&counter=1",
            "otpauth://totp/x",
            "otpauth://totp/x?secret=not-base32!",
            "otpauth://totp/x?secret=JBSW",
            "otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&digits=3",
            "otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&algorithm=MD5",
        ] {
            assert!(Totp::from_uri(bad).is_err(), "{bad} was accepted");
        }
    }

    #[test]
    fn remaining_seconds() {
        let totp = Totp::from_secret("JBSWY3DPEHPK3PXP").unwrap();
        assert_eq!(totp.remaining_at(0), 30);
        assert_eq!(totp.remaining_at(29), 1);
        assert_eq!(totp.remaining_at(30), 30);
    }

    #[test]
    fn round_trips_through_json() {
        let totp = Totp::from_uri("otpauth://totp/A:b?secret=JBSWY3DPEHPK3PXP").unwrap();
        let json = serde_json::to_string(&totp).unwrap();
        let back: Totp = serde_json::from_str(&json).unwrap();
        assert_eq!(back, totp);
        assert!(!format!("{totp:?}").contains("JBSW"));
    }
}
