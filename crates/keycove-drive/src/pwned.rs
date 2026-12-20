//! Have I Been Pwned's password range API, with k-anonymity: only the first five hex digits of
//! each password's SHA-1 leave the device, and the service pads its answers so their size does
//! not tell which range was asked for. The comparison of the remaining 35 digits happens here.
//!
//! One policy on every platform: [`PARALLEL`] ranges at a time (the phones' pace; the desktop
//! asked one at a time, slow for a big vault), the connection of [`crate::check_agent`], and
//! the whole check fails at the first range that can't be had, so a partial answer never passes
//! for "none of your passwords was found".

use crate::check_agent;
use keycove_i18n::tr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use zeroize::Zeroizing;

const RANGE: &str = "https://api.pwnedpasswords.com/range/";

/// How many ranges are asked for at once.
pub const PARALLEL: usize = 6;

/// The largest range answer read (they are about 30 KB padded).
const MAX_RANGE: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// No connection, or no answer in time.
    Offline(String),
    /// The service answered with something else than a range (its status; 0 for a prefix that
    /// isn't five hex digits, or a body that isn't text).
    Unreadable(u16),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Offline(reason) => f.write_str(&tr!("Couldn’t reach Have I Been Pwned ({reason})", reason)),
            Error::Unreadable(status) => f.write_str(&tr!("Have I Been Pwned answered with an error ({status})", status)),
        }
    }
}

impl std::error::Error for Error {}

/// Whether `prefix` is what the range API takes: five hex digits.
pub fn valid_prefix(prefix: &str) -> bool {
    prefix.len() == 5 && prefix.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// One range: lines of `SUFFIX:COUNT`, padded.
pub fn range(prefix: &str) -> Result<Zeroizing<String>, Error> {
    fetch(&check_agent(), prefix)
}

fn fetch(agent: &ureq::Agent, prefix: &str) -> Result<Zeroizing<String>, Error> {
    if !valid_prefix(prefix) {
        return Err(Error::Unreadable(0));
    }
    let mut response = agent
        .get(format!("{RANGE}{}", prefix.to_ascii_uppercase()))
        .header("Add-Padding", "true")
        .call()
        .map_err(|error| Error::Offline(error.to_string()))?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(Error::Unreadable(status));
    }
    let body = Zeroizing::new(
        response
            .body_mut()
            .with_config()
            .limit(MAX_RANGE)
            .read_to_vec()
            .map_err(|error| Error::Offline(error.to_string()))?,
    );
    std::str::from_utf8(&body).map(|text| Zeroizing::new(text.to_owned())).map_err(|_| Error::Unreadable(0))
}

/// The ranges of `prefixes`, in their order, [`PARALLEL`] at a time. `done(finished, total)` is
/// called (from the workers' threads) as each one arrives. Blocks until every range is in, or
/// fails at the first that can't be had (the others still in flight are dropped).
pub fn ranges(prefixes: &[String], done: &(dyn Fn(usize, usize) + Sync)) -> Result<Vec<Zeroizing<String>>, Error> {
    let total = prefixes.len();
    if !prefixes.iter().all(|prefix| valid_prefix(prefix)) {
        return Err(Error::Unreadable(0));
    }
    let agent = check_agent();
    let next = AtomicUsize::new(0);
    let finished = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let answers: Mutex<Vec<Option<Zeroizing<String>>>> = Mutex::new(vec![None; total]);
    let error: Mutex<Option<Error>> = Mutex::new(None);
    std::thread::scope(|scope| {
        for _ in 0..PARALLEL.min(total) {
            scope.spawn(|| {
                loop {
                    if failed.load(Ordering::Relaxed) {
                        return;
                    }
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(prefix) = prefixes.get(index) else {
                        return;
                    };
                    match fetch(&agent, prefix) {
                        Ok(body) => {
                            answers.lock().unwrap_or_else(|poisoned| poisoned.into_inner())[index] = Some(body);
                            done(finished.fetch_add(1, Ordering::Relaxed) + 1, total);
                        }
                        Err(failure) => {
                            failed.store(true, Ordering::Relaxed);
                            error.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).get_or_insert(failure);
                            return;
                        }
                    }
                }
            });
        }
    });
    if let Some(error) = error.into_inner().unwrap_or_else(|poisoned| poisoned.into_inner()) {
        return Err(error);
    }
    let answers = answers.into_inner().unwrap_or_else(|poisoned| poisoned.into_inner());
    answers.into_iter().map(|answer| answer.ok_or_else(|| Error::Offline(String::new()))).collect()
}

/// How often each digest appears in known breaches (0 = not found), in the input's order.
pub fn counts(digests: &[[u8; 20]]) -> Result<Vec<u64>, Error> {
    counts_with(digests, &|_, _| {})
}

/// [`counts`], telling `done(finished, total)` as each range arrives.
pub fn counts_with(digests: &[[u8; 20]], done: &(dyn Fn(usize, usize) + Sync)) -> Result<Vec<u64>, Error> {
    let hexes: Vec<Zeroizing<String>> = digests.iter().map(hex).collect();
    let mut prefixes: Vec<String> = hexes.iter().map(|hex| hex[..5].to_owned()).collect();
    prefixes.sort_unstable();
    prefixes.dedup();
    let bodies = ranges(&prefixes, done)?;
    Ok(hexes
        .iter()
        .map(|digest| {
            prefixes
                .binary_search_by(|prefix| prefix.as_str().cmp(&digest[..5]))
                .map_or(0, |at| lookup(&bodies[at], &digest[5..]))
        })
        .collect())
}

/// How often one password appears in known breaches (0 = not found): asks for the one range of
/// its SHA-1 (computed in a wiped buffer), so only five hex digits leave the device. Blocks on
/// the network: call it off the UI thread, and only when the person asks (never as they type).
pub fn count_of(password: &str) -> Result<u64, Error> {
    let digest = keycove_core::audit::breach_digest(password);
    let hex = hex(&digest);
    let body = range(&hex[..5])?;
    Ok(lookup(&body, &hex[5..]))
}

fn lookup(range: &str, suffix: &str) -> u64 {
    keycove_core::audit::range_count(range, suffix)
}

fn hex(digest: &[u8; 20]) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::with_capacity(40));
    for byte in digest {
        out.push_str(&format!("{byte:02X}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ranges_with_padding() {
        let range = "0018A45C4D1DEF81644B54AB7F969B88D65:1\r\n1E4C9B93F3F0682250B6CF8331B7EE68FD8:3861493\r\n\
                     FFFF0000000000000000000000000000000:0\r\n";
        assert_eq!(lookup(range, "1E4C9B93F3F0682250B6CF8331B7EE68FD8"), 3_861_493);
        assert_eq!(lookup(range, "1e4c9b93f3f0682250b6cf8331b7ee68fd8"), 3_861_493);
        assert_eq!(lookup(range, "FFFF0000000000000000000000000000000"), 0);
        assert_eq!(lookup(range, "0000000000000000000000000000000000A"), 0);
    }

    #[test]
    fn asks_only_for_five_hex_digits() {
        assert!(valid_prefix("5BAA6"));
        assert!(valid_prefix("5baa6"));
        assert!(!valid_prefix("5BAA"));
        assert!(!valid_prefix("5BAA61"));
        assert!(!valid_prefix("5BAG6"));
        assert!(!valid_prefix("../x"));
        // Refused before anything goes out.
        assert_eq!(ranges(&["5BAA6".into(), "nope!".into()], &|_, _| {}).unwrap_err(), Error::Unreadable(0));
        assert_eq!(ranges(&[], &|_, _| {}).unwrap(), Vec::<Zeroizing<String>>::new());
        assert_eq!(counts(&[]).unwrap(), Vec::<u64>::new());
    }

    /// Asks the real service about "password" (SHA-1 5BAA6…), sending only `5BAA6`.
    /// Needs the network: `cargo test -p keycove-drive -- --ignored`.
    #[test]
    #[ignore]
    fn finds_a_famous_password() {
        let digest: [u8; 20] = [
            0x5b, 0xaa, 0x61, 0xe4, 0xc9, 0xb9, 0x3f, 0x3f, 0x06, 0x82, 0x25, 0x0b, 0x6c, 0xf8, 0x33, 0x1b, 0x7e,
            0xe6, 0x8f, 0xd8,
        ];
        let calls = AtomicUsize::new(0);
        let counts = counts_with(&[digest, [0x11; 20]], &|_, total| {
            assert_eq!(total, 2);
            calls.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();
        assert!(counts[0] > 1_000_000, "{counts:?}");
        assert_eq!(counts[1], 0);
        assert_eq!(calls.load(Ordering::Relaxed), 2);
        // One password on its own, as the "Try a password" check asks.
        assert!(count_of("password").unwrap() > 1_000_000);
    }

    #[test]
    fn one_password_asks_for_its_own_range() {
        // `password` is SHA-1 5BAA61E4…: the range asked for and the suffix looked up in it.
        let hex = hex(&keycove_core::audit::breach_digest("password"));
        assert_eq!(&hex[..5], "5BAA6");
        assert_eq!(&hex[5..], "1E4C9B93F3F0682250B6CF8331B7EE68FD8");
    }
}
