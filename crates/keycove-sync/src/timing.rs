// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! When rounds run: shortly after a change (bursts go up once), every few minutes while open, and
//! sooner after a failure. Rounds that need the user (signed out, conflict) schedule none.

use crate::engine::Round;
use crate::{Error, Result};
use std::time::Duration;

/// Debounce before a change goes up.
pub const SETTLE: Duration = Duration::from_secs(4);
/// Between rounds while the vault is open and nothing changes here.
pub const EVERY: Duration = Duration::from_secs(180);
/// After a failed round (no connection, provider error).
pub const RETRY: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// Stopped at another vault in the account.
    Conflict,
    SignedOut,
    /// Transient: no connection, a provider error, a copy that didn't open.
    Failed,
}

impl Outcome {
    pub fn of(result: &Result<Round>) -> Outcome {
        match result {
            Ok(round) if !round.others.is_empty() => Outcome::Conflict,
            Ok(_) => Outcome::Done,
            Err(error) => Outcome::of_error(error),
        }
    }

    pub fn of_error(error: &Error) -> Outcome {
        match error {
            Error::SignedOut(_) | Error::OtherAccount(_) | Error::NotConfigured(_) => Outcome::SignedOut,
            _ => Outcome::Failed,
        }
    }
}

/// Delay to the next automatic round; `None` when none should start by itself.
pub fn next_round_in(outcome: Outcome) -> Option<Duration> {
    match outcome {
        Outcome::Done => Some(EVERY),
        Outcome::Failed => Some(RETRY),
        Outcome::Conflict | Outcome::SignedOut => None,
    }
}

/// Unix ms of a provider `modified` time: UTC RFC 3339 (`2026-12-18T03:21:56.599Z`, fraction
/// optional). `None` for anything else.
pub fn unix_ms(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() < 20 || bytes[4] != b'-' || bytes[7] != b'-' || !matches!(bytes[10], b'T' | b't') || bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let number = |from: usize, to: usize| -> Option<i64> {
        let part = text.get(from..to)?;
        part.bytes().all(|byte| byte.is_ascii_digit()).then(|| part.parse().ok()).flatten()
    };
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let mut rest = &text[19..];
    let mut millis = 0;
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits = fraction.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        let first: String = fraction[..digits].chars().chain("00".chars()).take(3).collect();
        millis = first.parse::<i64>().ok()?;
        rest = &fraction[digits..];
    }
    if !matches!(rest, "Z" | "z" | "+00:00") {
        return None;
    }
    // Days since 1970-01-01 (Howard Hinnant's days_from_civil).
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let of_cycle = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    let days = era * 146_097 + of_cycle - 719_468;
    Some(((days * 24 + hour) * 60 + minute) * 60_000 + second * 1000 + millis)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Provider;

    #[test]
    fn retries_sooner_after_a_failure_and_not_without_the_person() {
        assert_eq!(next_round_in(Outcome::Done), Some(Duration::from_secs(180)));
        assert_eq!(next_round_in(Outcome::Failed), Some(Duration::from_secs(60)));
        assert_eq!(next_round_in(Outcome::Conflict), None);
        assert_eq!(next_round_in(Outcome::SignedOut), None);
        assert_eq!(Outcome::of(&Err(Error::Offline(Provider::Google, "x".into()))), Outcome::Failed);
        assert_eq!(Outcome::of(&Err(Error::Api(Provider::ICloud, 500, "x".into()))), Outcome::Failed);
        assert_eq!(Outcome::of(&Err(Error::Locked)), Outcome::Failed);
        assert_eq!(Outcome::of(&Err(Error::SignedOut(Provider::Google))), Outcome::SignedOut);
        assert_eq!(SETTLE, Duration::from_secs(4));
    }

    #[test]
    fn reads_provider_times() {
        assert_eq!(unix_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix_ms("1970-01-01T00:00:01.5Z"), Some(1500));
        assert_eq!(unix_ms("2026-12-18T03:21:56.599Z"), Some(1_797_564_116_599));
        assert_eq!(unix_ms("2000-02-29T12:00:00.000Z"), Some(951_825_600_000));
        assert_eq!(unix_ms("2026-12-18T03:21:56.599+00:00"), Some(1_797_564_116_599));
        for bad in ["", "2026-12-18", "2026-13-18T03:21:56Z", "2026-12-18T03:21:56", "2026-12-18T03:21:56+03:00", "x026-12-18T03:21:56Z"] {
            assert_eq!(unix_ms(bad), None, "{bad}");
        }
    }
}
