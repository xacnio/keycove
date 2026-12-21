// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Setting defaults and choices shared by every app. Each app stores them under its own keys.

/// Minutes idle before the vault locks; 0 = only on leave or by hand.
pub const AUTO_LOCK_MINUTES: u32 = 5;
/// In display order, 0 ("Off") last.
pub const AUTO_LOCK_CHOICES: [u32; 5] = [1, 5, 15, 60, 0];

/// Seconds before a copied secret is cleared from the clipboard.
pub const CLIPBOARD_SECONDS: u32 = 30;
pub const CLIPBOARD_CHOICES: [u32; 4] = [10, 30, 60, 90];

/// Seconds before a shown password is hidden again.
pub const REVEAL_SECONDS: u32 = 15;
pub const REVEAL_CHOICES: [u32; 4] = [10, 15, 30, 60];

/// Seconds after leaving the app before the vault locks; -1 = off.
pub const LOCK_ON_LEAVE_SECONDS: i32 = 60;
pub const LOCK_ON_LEAVE_NEVER: i32 = -1;
pub const LOCK_ON_LEAVE_CHOICES: [i32; 5] = [0, 30, 60, 300, LOCK_ON_LEAVE_NEVER];

/// Minutes idle before the open protected section locks; 0 = with the vault.
pub const SECTION_LOCK_MINUTES: u32 = 5;
/// In display order, 0 ("With the vault") first.
pub const SECTION_LOCK_CHOICES: [u32; 5] = [0, 1, 5, 15, 60];

/// Show due renewal reminders as notifications.
pub const RENEWAL_NOTIFICATIONS: bool = true;
/// Local hour of renewal notifications.
pub const RENEWAL_HOUR: u32 = 10;
/// In display order.
pub const RENEWAL_HOUR_CHOICES: [u32; 6] = [8, 9, 10, 12, 18, 20];

/// Hours the generator history keeps a password; 0 = off.
pub const GENERATOR_HISTORY_HOURS: u32 = 24;
/// In display order: 1 h, 24 h, 7 days, 30 days, off.
pub const GENERATOR_HISTORY_CHOICES: [u32; 5] = [1, 24, 168, 720, 0];
/// Older passwords drop past this.
pub const GENERATOR_HISTORY_MAX: usize = 100;

/// `value` if it is one of `choices`, else `default` (old or hand-edited values).
pub fn choose<T: Copy + PartialEq>(value: T, choices: &[T], default: T) -> T {
    if choices.contains(&value) { value } else { default }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_among_the_choices() {
        assert!(AUTO_LOCK_CHOICES.contains(&AUTO_LOCK_MINUTES));
        assert!(CLIPBOARD_CHOICES.contains(&CLIPBOARD_SECONDS));
        assert!(REVEAL_CHOICES.contains(&REVEAL_SECONDS));
        assert!(LOCK_ON_LEAVE_CHOICES.contains(&LOCK_ON_LEAVE_SECONDS));
        assert!(SECTION_LOCK_CHOICES.contains(&SECTION_LOCK_MINUTES));
        assert!(RENEWAL_HOUR_CHOICES.contains(&RENEWAL_HOUR));
        assert!(RENEWAL_HOUR_CHOICES.iter().all(|hour| *hour < 24));
        assert!(GENERATOR_HISTORY_CHOICES.contains(&GENERATOR_HISTORY_HOURS));
        assert_eq!(choose(15, &AUTO_LOCK_CHOICES, AUTO_LOCK_MINUTES), 15);
        assert_eq!(choose(7, &AUTO_LOCK_CHOICES, AUTO_LOCK_MINUTES), 5);
        assert_eq!(choose(0, &AUTO_LOCK_CHOICES, AUTO_LOCK_MINUTES), 0);
    }
}
