// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Auto-lock rules shared by every app: idle, leaving the app, screen off or system lock.
//! Apps keep their own timers and ask [`Policy::should_lock`] what an event means.

use crate::settings::{self, LOCK_ON_LEAVE_NEVER};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    /// Minutes without use before locking; 0: no idle lock.
    pub idle_minutes: u32,
    /// Seconds after leaving the app before locking; 0 at once, -1 never.
    pub leave_seconds: i32,
    /// Lock when the screen turns off or the system locks or sleeps.
    pub with_screen: bool,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            idle_minutes: settings::AUTO_LOCK_MINUTES,
            leave_seconds: settings::LOCK_ON_LEAVE_SECONDS,
            with_screen: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Idle(Duration),
    /// Time since the app went to the background; `Duration::ZERO` as it leaves.
    Left(Duration),
    /// Screen turned off (phones).
    ScreenOff,
    /// System locked or slept (desktops).
    SystemLock,
}

impl Policy {
    /// `None`: no idle lock.
    pub fn idle_limit(&self) -> Option<Duration> {
        (self.idle_minutes > 0).then(|| Duration::from_secs(u64::from(self.idle_minutes) * 60))
    }

    /// `None`: never.
    pub fn leave_limit(&self) -> Option<Duration> {
        u64::try_from(self.leave_seconds).ok().map(Duration::from_secs)
    }

    pub fn should_lock(&self, event: Event) -> bool {
        match event {
            Event::Idle(elapsed) => self.idle_limit().is_some_and(|limit| elapsed >= limit),
            Event::Left(elapsed) => self.leave_limit().is_some_and(|limit| elapsed >= limit),
            Event::ScreenOff | Event::SystemLock => self.with_screen,
        }
    }
}

/// Stored value snapped to the choices, else derived from the iPhone's legacy `lock_with_screen`
/// (off means never). Android passes `None` and starts at the default.
pub fn leave_seconds_of(stored: Option<i32>, old_lock_with_screen: Option<bool>) -> i32 {
    match (stored, old_lock_with_screen) {
        (Some(seconds), _) => settings::choose(seconds, &settings::LOCK_ON_LEAVE_CHOICES, settings::LOCK_ON_LEAVE_SECONDS),
        (None, Some(false)) => LOCK_ON_LEAVE_NEVER,
        (None, _) => settings::LOCK_ON_LEAVE_SECONDS,
    }
}

/// `minutes` from [`settings::SECTION_LOCK_CHOICES`]; 0 keeps it open until the vault locks.
pub fn section_due(minutes: u32, unused: Duration) -> bool {
    minutes > 0 && unused >= Duration::from_secs(u64::from(minutes) * 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn each_rule() {
        let policy = Policy { idle_minutes: 5, leave_seconds: 30, with_screen: false };
        assert!(!policy.should_lock(Event::Idle(secs(299))));
        assert!(policy.should_lock(Event::Idle(secs(300))));
        assert!(!policy.should_lock(Event::Left(secs(29))));
        assert!(policy.should_lock(Event::Left(secs(30))));
        assert!(!policy.should_lock(Event::ScreenOff));
        assert!(!policy.should_lock(Event::SystemLock));

        let at_once = Policy { idle_minutes: 0, leave_seconds: 0, with_screen: true };
        assert!(!at_once.should_lock(Event::Idle(secs(100_000))));
        assert!(at_once.should_lock(Event::Left(Duration::ZERO)));
        assert!(at_once.should_lock(Event::ScreenOff));

        let never = Policy { leave_seconds: LOCK_ON_LEAVE_NEVER, ..Policy::default() };
        assert!(!never.should_lock(Event::Left(secs(100_000))));
    }

    #[test]
    fn leave_setting_and_its_migration() {
        assert_eq!(leave_seconds_of(Some(300), None), 300);
        assert_eq!(leave_seconds_of(Some(7), Some(false)), settings::LOCK_ON_LEAVE_SECONDS);
        assert_eq!(leave_seconds_of(None, Some(false)), LOCK_ON_LEAVE_NEVER);
        assert_eq!(leave_seconds_of(None, Some(true)), 60);
        assert_eq!(leave_seconds_of(None, None), 60);
    }

    #[test]
    fn section_timer() {
        assert!(!section_due(0, secs(100_000)));
        assert!(!section_due(5, secs(299)));
        assert!(section_due(5, secs(300)));
    }
}
