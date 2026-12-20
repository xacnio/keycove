//! The settings every app offers alike: their defaults and the choices the settings show, kept
//! here once (each app wrote them out itself). Each app still stores them under its own keys.

/// Minutes without use before the vault locks; 0 = only when left or by hand.
pub const AUTO_LOCK_MINUTES: u32 = 5;
/// The auto-lock choices, in the order shown: "Off" last, as the phones had it (the desktop
/// showed it first).
pub const AUTO_LOCK_CHOICES: [u32; 5] = [1, 5, 15, 60, 0];

/// Seconds before a copied secret is cleared from the clipboard.
pub const CLIPBOARD_SECONDS: u32 = 30;
pub const CLIPBOARD_CHOICES: [u32; 4] = [10, 30, 60, 90];

/// Seconds before a shown password is hidden again.
pub const REVEAL_SECONDS: u32 = 15;
pub const REVEAL_CHOICES: [u32; 4] = [10, 15, 30, 60];

/// Seconds after leaving the app before the vault locks (the iPhone's setting); -1 = only by
/// the other rules.
pub const LOCK_ON_LEAVE_SECONDS: i32 = 60;
pub const LOCK_ON_LEAVE_NEVER: i32 = -1;
pub const LOCK_ON_LEAVE_CHOICES: [i32; 5] = [0, 30, 60, 300, LOCK_ON_LEAVE_NEVER];

/// Minutes the open protected section stays open without being used; 0 = until the vault locks.
pub const SECTION_LOCK_MINUTES: u32 = 5;
/// The section's choices, in the order shown: "With the vault" first.
pub const SECTION_LOCK_CHOICES: [u32; 5] = [0, 1, 5, 15, 60];

/// Whether due renewal reminders show as notifications (scheduled while the vault is open; see
/// `organize::renewal_schedule`).
pub const RENEWAL_NOTIFICATIONS: bool = true;
/// The local hour renewal notifications come at.
pub const RENEWAL_HOUR: u32 = 10;
/// The hours offered, in the order shown.
pub const RENEWAL_HOUR_CHOICES: [u32; 6] = [8, 9, 10, 12, 18, 20];

/// Hours the password generator's history keeps a password (the vault keeps it, synced; see
/// `vault::prefs`); 0 = off: nothing is kept.
pub const GENERATOR_HISTORY_HOURS: u32 = 24;
/// The history's choices, in the order shown: 1 hour, 24 hours, 7 days, 30 days, off.
pub const GENERATOR_HISTORY_CHOICES: [u32; 5] = [1, 24, 168, 720, 0];
/// The most passwords the history keeps; older ones drop.
pub const GENERATOR_HISTORY_MAX: usize = 100;

/// A kept value as one of `choices`: itself when it is one, else the default (a value from an
/// older app, or edited by hand, shows a choice the settings can mark).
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
