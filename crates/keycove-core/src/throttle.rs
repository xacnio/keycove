// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Waits after wrong passwords, the same on every app. After a few free tries each wait doubles, up
//! to 15 minutes. The app keeps [`Throttle::encode`] in a file, so a restart doesn't start over.

use keycove_i18n::tr;
use std::time::Duration;

pub const FREE_TRIES: u32 = 3;
const FIRST_WAIT: Duration = Duration::from_secs(30);
const LONGEST_WAIT: Duration = Duration::from_secs(15 * 60);
const LEN: usize = 4 + 8;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Throttle {
    failures: u32,
    /// Unix ms.
    until: i64,
}

impl Throttle {
    pub const NONE: Self = Self { failures: 0, until: 0 };

    /// For a record that can't be read: the next wrong password waits.
    pub const USED_UP: Self = Self { failures: FREE_TRIES, until: 0 };

    pub fn wait(&self, now_ms: i64) -> Option<Duration> {
        let left = self.until.saturating_sub(now_ms);
        // A clock turned back can't stretch a wait past the longest one.
        (left > 0).then(|| Duration::from_millis(left as u64).min(LONGEST_WAIT))
    }

    pub fn failed(&mut self, now_ms: i64) {
        self.failures = self.failures.saturating_add(1);
        if self.failures >= FREE_TRIES {
            let doublings = (self.failures - FREE_TRIES).min(8);
            let wait = (FIRST_WAIT * 2u32.pow(doublings)).min(LONGEST_WAIT);
            self.until = now_ms.saturating_add(wait.as_millis() as i64);
        }
    }

    pub fn stricter(self, other: Self) -> Self {
        Self { failures: self.failures.max(other.failures), until: self.until.max(other.until) }
    }

    pub fn encode(&self) -> [u8; LEN] {
        let mut out = [0; LEN];
        out[..4].copy_from_slice(&self.failures.to_le_bytes());
        out[4..].copy_from_slice(&self.until.to_le_bytes());
        out
    }

    pub fn decode(bytes: &[u8]) -> Self {
        let Ok(bytes) = <[u8; LEN]>::try_from(bytes) else {
            return Self::USED_UP;
        };
        Self {
            failures: u32::from_le_bytes(bytes[..4].try_into().unwrap_or_default()),
            until: i64::from_le_bytes(bytes[4..].try_into().unwrap_or_default()),
        }
    }
}

pub fn message(wait: Duration) -> String {
    tr!("Too many failed attempts. Try again in {seconds} {seconds|second|seconds}.", seconds = wait.as_secs() + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_double_after_the_free_tries() {
        let mut throttle = Throttle::default();
        let mut waits = Vec::new();
        for _ in 0..10 {
            throttle.failed(1_000);
            waits.push(throttle.wait(1_000).map_or(0, |wait| wait.as_secs()));
        }
        assert_eq!(waits, [0, 0, 30, 60, 120, 240, 480, 900, 900, 900]);
        assert_eq!(Throttle::decode(&throttle.encode()), throttle);
        assert_eq!(throttle.wait(1_000 + 900_000), None);
        // The clock turned back, or the record damaged.
        assert_eq!(throttle.wait(-1_000_000_000).unwrap().as_secs(), 900);
        let mut damaged = Throttle::decode(b"x");
        assert_eq!(damaged.wait(0), None);
        damaged.failed(0);
        assert!(damaged.wait(0).is_some());
    }
}
