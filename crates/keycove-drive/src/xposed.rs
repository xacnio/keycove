//! XposedOrNot's breach analytics, asked about one email address at a time. Unlike the password
//! check, the address itself is sent: the service has no hashed lookup for emails. Its free tier
//! allows 2 requests a second, 25 an hour and 100 a day for each IP, so callers pace themselves
//! ([`PAUSE`]) and stop at [`Error::Limited`]. Its terms ask that the data be credited to it.
//!
//! The connection is the one every breach check uses ([`crate::check_agent`]): the same on
//! every platform, a generic User-Agent, 20 s for an answer.

use crate::{check_agent, urlencode};
use keycove_core::emails::{Breach, parse_breaches};
use keycove_i18n::{t, tr};
use std::time::Duration;

const ANALYTICS: &str = "https://api.xposedornot.com/v1/breach-analytics?email=";

/// How long to wait between two addresses, to stay under 2 requests a second.
pub const PAUSE: Duration = Duration::from_millis(700);

#[derive(Debug)]
pub enum Error {
    /// No connection, or no answer.
    Offline(String),
    /// Too many checks for now; try again after this many seconds (when the service said).
    Limited(Option<u64>),
    /// The service answered with something else than breach data.
    Unreadable(u16),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Offline(reason) => f.write_str(&tr!("Couldn’t reach XposedOrNot ({reason})", reason)),
            Error::Limited(Some(seconds)) => {
                f.write_str(&tr!("XposedOrNot’s limit was reached. Try again in {minutes} {minutes|minute|minutes}.", minutes = retry_minutes(*seconds)))
            }
            Error::Limited(None) => f.write_str(t("XposedOrNot’s limit was reached. Try again later.")),
            Error::Unreadable(status) => f.write_str(&tr!("XposedOrNot answered with an error ({status})", status)),
        }
    }
}

impl std::error::Error for Error {}

/// The longest wait a limit is taken to ask for: a day (the free tier's longest window). A
/// service asking for more is read as a day.
pub const MAX_RETRY: Duration = Duration::from_secs(24 * 60 * 60);

/// Minutes to wait after a limit that asked for `seconds`: rounded up once, at least 1, at most a
/// day ([`MAX_RETRY`]).
pub fn retry_minutes(seconds: u64) -> u64 {
    seconds.min(MAX_RETRY.as_secs()).div_ceil(60).max(1)
}

/// How a run of checks ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    /// Every address was asked about (some may have failed).
    Done,
    /// The service's limit was reached: the addresses after this one were not asked about (every
    /// one would hit it too). `retry_minutes` when it said how long ([`retry_minutes`]).
    Limited { retry_minutes: Option<u64> },
    /// The caller stopped it.
    Cancelled,
}

/// Asks about `addresses` one at a time, [`PAUSE`] apart, as the desktop and both phones do.
/// `on_each(index, address, answer)` gets each answer (a limit included) and returns whether to
/// go on. Stops at the first limit. Blocks: run it off the main thread.
pub fn check_all<S: AsRef<str>>(addresses: &[S], on_each: impl FnMut(usize, &str, &Result<Vec<Breach>, Error>) -> bool) -> Stopped {
    check_all_with(addresses, PAUSE, breaches, on_each)
}

fn check_all_with<S: AsRef<str>>(
    addresses: &[S],
    pause: Duration,
    mut check: impl FnMut(&str) -> Result<Vec<Breach>, Error>,
    mut on_each: impl FnMut(usize, &str, &Result<Vec<Breach>, Error>) -> bool,
) -> Stopped {
    for (index, address) in addresses.iter().enumerate() {
        if index > 0 {
            std::thread::sleep(pause);
        }
        let address = address.as_ref();
        let answer = check(address);
        let go_on = on_each(index, address, &answer);
        if let Err(Error::Limited(seconds)) = answer {
            return Stopped::Limited { retry_minutes: seconds.map(retry_minutes) };
        }
        if !go_on {
            return Stopped::Cancelled;
        }
    }
    Stopped::Done
}

/// What a page of addresses knows from its checks while the app runs: each address's last answer,
/// and how the latest run went. One for the desktop's page and the phones' (each kept per vault):
/// the results, what is left to check, and the message after a run.
#[derive(Debug, Clone, Default)]
pub struct Run {
    /// Each address asked about, its last answer: the breaches, or `None` when it couldn't be
    /// checked. In the order they came.
    results: Vec<(String, Option<Vec<Breach>>)>,
    /// The latest run: how many addresses it was given, asked about, found in a breach, and the
    /// last problem (not a limit).
    total: usize,
    checked: usize,
    found: usize,
    problem: Option<String>,
}

/// How a run ended, in words for the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ending {
    /// What to show, in the person's language: the limit, a failure, or how it went.
    pub message: String,
    /// Whether it is a problem (a limit or an address that couldn't be checked: show it where
    /// errors go) rather than news (a toast).
    pub problem: bool,
    /// Several addresses were checked, none failed and none is in a breach.
    pub none_found: bool,
}

impl Run {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every address asked about and its last answer (`None`: couldn't be checked), in order.
    pub fn results(&self) -> &[(String, Option<Vec<Breach>>)] {
        &self.results
    }

    /// One address's last answer: `None` never asked; `Some(None)` couldn't be checked.
    pub fn result(&self, address: &str) -> Option<Option<&[Breach]>> {
        self.results.iter().find(|(known, _)| known == address).map(|(_, answer)| answer.as_deref())
    }

    /// The addresses among `addresses` still to check: never asked about, or that couldn't be
    /// checked, in their order. Non-empty: "Check the rest"; empty: "Check again" (all of them).
    pub fn remaining<S: AsRef<str>>(&self, addresses: &[S]) -> Vec<String> {
        addresses
            .iter()
            .map(AsRef::as_ref)
            .filter(|address| !matches!(self.result(address), Some(Some(_))))
            .map(str::to_owned)
            .collect()
    }

    /// A run of `total` addresses begins (the answers so far stay).
    pub fn start(&mut self, total: usize) {
        (self.total, self.checked, self.found, self.problem) = (total, 0, 0, None);
    }

    /// Keeps one answer of the run (from [`check_all`]'s `on_each`). A limit is no answer: the
    /// address is asked again next time.
    pub fn record(&mut self, address: &str, answer: &Result<Vec<Breach>, Error>) {
        let kept = match answer {
            Err(Error::Limited(_)) => return,
            Ok(breaches) => {
                self.found += usize::from(!breaches.is_empty());
                Some(breaches.clone())
            }
            Err(error) => {
                self.problem = Some(error.to_string());
                None
            }
        };
        self.checked += 1;
        self.results.retain(|(known, _)| known != address);
        self.results.push((address.to_owned(), kept));
    }

    /// How many addresses the latest run asked about.
    pub fn checked(&self) -> usize {
        self.checked
    }

    /// The latest run checked several addresses, none failed and none is in a breach.
    pub fn none_found(&self, stopped: Stopped) -> bool {
        stopped == Stopped::Done && self.found == 0 && self.problem.is_none() && self.total > 1
    }

    /// What to say once the run `stopped`: always a text, the same on every platform.
    pub fn ending(&self, stopped: Stopped) -> Ending {
        let none_found = self.none_found(stopped);
        let (message, problem) = match (stopped, &self.problem) {
            (Stopped::Limited { retry_minutes: Some(minutes) }, _) => (
                tr!("XposedOrNot’s limit was reached. Try again in {minutes} {minutes|minute|minutes}.", minutes),
                true,
            ),
            (Stopped::Limited { retry_minutes: None }, _) => (t("XposedOrNot’s limit was reached. Try again later.").to_owned(), true),
            (_, Some(problem)) => (tr!("Couldn’t check: {problem}", problem), true),
            (Stopped::Cancelled, None) => (tr!("Stopped after {count} {count|address|addresses}.", count = self.checked), false),
            (Stopped::Done, None) if none_found => (t("None of your addresses appeared in known breaches").to_owned(), false),
            (Stopped::Done, None) if self.found == 0 => {
                (tr!("{checked} {checked|address|addresses} checked · none found in known breaches", checked = self.checked), false)
            }
            (Stopped::Done, None) => (
                tr!("{checked} {checked|address|addresses} checked · {breached} found in known breaches", checked = self.checked, breached = self.found),
                false,
            ),
        };
        Ending { message, problem, none_found }
    }
}

/// The breaches `email` appears in, newest first; empty when none.
pub fn breaches(email: &str) -> Result<Vec<Breach>, Error> {
    let mut response = check_agent()
        .get(format!("{ANALYTICS}{}", urlencode(email.trim())))
        .header("Accept", "application/json")
        .call()
        .map_err(|error| Error::Offline(error.to_string()))?;
    let status = response.status().as_u16();
    let retry_after = response
        .headers()
        .get("Retry-After")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    let body = response
        .body_mut()
        .with_config()
        .limit(4 * 1024 * 1024)
        .read_to_string()
        .map_err(|error| Error::Offline(error.to_string()))?;
    if status == 429 {
        let in_body = serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|value| value.get("retry_after").and_then(serde_json::Value::as_u64));
        return Err(Error::Limited(retry_after.or(in_body)));
    }
    // 404 is how it says "no data found".
    if status == 404 {
        return Ok(Vec::new());
    }
    if !(200..300).contains(&status) {
        return Err(Error::Unreadable(status));
    }
    parse_breaches(&body).ok_or(Error::Unreadable(status))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_are_minutes_capped_at_a_day() {
        assert_eq!(retry_minutes(0), 1);
        assert_eq!(retry_minutes(61), 2);
        assert_eq!(retry_minutes(10 * 24 * 3600), 24 * 60);
        assert!(Error::Limited(Some(90)).to_string().contains('2'));
    }

    #[test]
    fn a_run_keeps_answers_and_says_how_it_went() {
        let addresses = ["a@x", "b@x", "c@x", "d@x"];
        let mut run = Run::new();
        run.start(addresses.len());
        let stopped = check_all_with(
            &addresses,
            Duration::ZERO,
            |address| match address {
                "b@x" => Err(Error::Offline("dns".into())),
                "c@x" => Err(Error::Limited(Some(60))),
                _ => Ok(Vec::new()),
            },
            |_, address, answer| {
                run.record(address, answer);
                true
            },
        );
        assert_eq!(run.checked(), 2);
        assert_eq!(run.result("a@x"), Some(Some(&[][..])));
        assert_eq!(run.result("b@x"), Some(None));
        assert_eq!(run.result("c@x"), None);
        assert_eq!(run.remaining(&addresses), ["b@x", "c@x", "d@x"]);
        let ending = run.ending(stopped);
        assert!(ending.problem && !ending.none_found);
        assert_eq!(ending.message, "XposedOrNot’s limit was reached. Try again in 1 minute.");

        // The rest, later: all clean, so "none found".
        run.start(3);
        for address in ["b@x", "c@x", "d@x"] {
            run.record(address, &Ok(Vec::new()));
        }
        let ending = run.ending(Stopped::Done);
        assert!(ending.none_found && !ending.problem);
        assert!(run.remaining(&addresses).is_empty());
        // One address alone: no "none found" toast, but still a text.
        run.start(1);
        run.record("a@x", &Ok(Vec::new()));
        assert_eq!(run.ending(Stopped::Done).message, "1 address checked · none found in known breaches");
        run.start(1);
        run.record("a@x", &Err(Error::Unreadable(500)));
        let failed = run.ending(Stopped::Done);
        assert!(failed.problem && failed.message.starts_with("Couldn’t check: "));
        assert_eq!(run.ending(Stopped::Limited { retry_minutes: Some(5) }).message, "XposedOrNot’s limit was reached. Try again in 5 minutes.");
    }

    #[test]
    fn a_run_stops_at_the_first_limit_or_when_told() {
        let addresses = ["a@x", "b@x", "c@x", "d@x"];
        let mut seen = Vec::new();
        let stopped = check_all_with(
            &addresses,
            Duration::ZERO,
            |address| match address {
                "b@x" => Err(Error::Offline("dns".into())),
                "c@x" => Err(Error::Limited(Some(3601))),
                _ => Ok(Vec::new()),
            },
            |index, address, answer| {
                seen.push((index, address.to_owned(), answer.is_ok()));
                true
            },
        );
        assert_eq!(stopped, Stopped::Limited { retry_minutes: Some(61) });
        assert_eq!(seen, [(0, "a@x".into(), true), (1, "b@x".into(), false), (2, "c@x".into(), false)]);
        let cancelled = check_all_with(&addresses, Duration::ZERO, |_| Ok(Vec::new()), |index, _, _| index < 1);
        assert_eq!(cancelled, Stopped::Cancelled);
        assert_eq!(check_all_with(&addresses, Duration::ZERO, |_| Ok(Vec::new()), |_, _, _| true), Stopped::Done);
    }
}
