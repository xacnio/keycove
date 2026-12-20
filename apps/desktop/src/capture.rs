//! Screenshot protection: whether Keycove's windows stay out of screenshots, recordings and screen
//! sharing (`platform::apply_capture_protection`), and the person's choice to turn it off for a
//! while. That choice is kept in the profile's folder sealed by the vault
//! (`keycove_core::vault::screen_capture`): a file the vault didn't seal, or one it voided, opens
//! as nothing and the protection stays on. Before the vault is unlocked it is always on.

use keycove_core::vault::UnlockedVault;
use keycove_core::vault::screen_capture::CaptureAllowance;
use keycove_i18n::{t, tr};
use std::sync::Mutex;

/// What is in force now, in this process.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Protected,
    /// Off until this time (ms since the Unix epoch); `minutes` is the choice it came from.
    Until { until_ms: i64, minutes: u32 },
    /// Off until the vault locks: never stored.
    UntilLock,
    /// Off until the person turns it back on.
    Always,
}

/// The choices the settings offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    On,
    Off15,
    Off60,
    OffUntilLock,
    OffAlways,
}

impl Choice {
    pub const ALL: [Choice; 5] = [Self::On, Self::Off15, Self::Off60, Self::OffUntilLock, Self::OffAlways];

    pub fn label(self) -> &'static str {
        match self {
            Self::On => t("On"),
            Self::Off15 => t("Off for 15 minutes"),
            Self::Off60 => t("Off for 1 hour"),
            Self::OffUntilLock => t("Off until the vault locks"),
            Self::OffAlways => t("Off"),
        }
    }

    /// The choice `state` came from.
    pub fn of(state: State) -> Self {
        match state {
            State::Protected => Self::On,
            State::Until { minutes, .. } if minutes > 15 => Self::Off60,
            State::Until { .. } => Self::Off15,
            State::UntilLock => Self::OffUntilLock,
            State::Always => Self::OffAlways,
        }
    }
}

static STATE: Mutex<State> = Mutex::new(State::Protected);

fn kept() -> State {
    *STATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn set(state: State) {
    *STATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = state;
}

/// What is in force now: a timed allowance that ran out is protection again, even before the
/// tick notices.
pub fn state() -> State {
    match kept() {
        State::Until { until_ms, .. } if keycove_core::now_ms() >= until_ms => State::Protected,
        state => state,
    }
}

/// Whether screen capture may see Keycove's windows now.
pub fn allowed() -> bool {
    state() != State::Protected
}

/// The protection's state in words: "On", "Off · 12 min left", "Off until lock", "Off".
pub fn status(state: State) -> String {
    match state {
        State::Protected => t("On").to_owned(),
        State::Until { until_ms, .. } => {
            let minutes = minutes_left(until_ms, keycove_core::now_ms());
            tr!("Off · {minutes} min left", minutes)
        }
        State::UntilLock => t("Off until lock").to_owned(),
        State::Always => t("Off").to_owned(),
    }
}

/// Whole minutes left until `until_ms`, rounded up so the last seconds still say 1.
fn minutes_left(until_ms: i64, now_ms: i64) -> i64 {
    ((until_ms - now_ms).max(0) + 59_999) / 60_000
}

/// Where the sealed allowance is kept: the profile's folder.
fn path() -> std::path::PathBuf {
    crate::store::profile_dir().join("capture.kcallow")
}

fn forget_file() {
    let _ = std::fs::remove_file(path());
}

/// The kept allowance opened by `vault` (after unlocking, and before a window of the vault's
/// opens). What doesn't open turns the protection on and its file goes. "Until lock" lives in
/// memory only and stays. True when the state changed.
pub fn load(vault: &UnlockedVault) -> bool {
    let before = kept();
    if before == State::UntilLock {
        return false;
    }
    let now = keycove_core::now_ms();
    let opened = std::fs::read(path()).ok().and_then(|sealed| vault.open_capture_allowance(&sealed, now));
    let next = match opened {
        Some(CaptureAllowance::Timed { until_ms }) => {
            // The same choice again, or the one it must have been.
            let minutes = match before {
                State::Until { until_ms: was, minutes } if was == until_ms => minutes,
                _ if minutes_left(until_ms, now) > 15 => 60,
                _ => 15,
            };
            State::Until { until_ms, minutes }
        }
        Some(CaptureAllowance::Permanent) => State::Always,
        None => {
            forget_file();
            State::Protected
        }
    };
    set(next);
    next != before
}

/// Applies `choice`, which the person confirmed (an Off one with their master password or Windows
/// Hello). Every change voids the allowances sealed before.
pub fn choose(vault: &UnlockedVault, choice: Choice) -> Result<(), String> {
    let now = keycove_core::now_ms();
    let timed = |minutes: u32| -> Result<State, String> {
        let until_ms = now + i64::from(minutes) * 60_000;
        let sealed = vault.seal_capture_allowance(CaptureAllowance::Timed { until_ms }, now).map_err(|error| error.to_string())?;
        crate::store::write_private(&path(), &sealed)?;
        Ok(State::Until { until_ms, minutes })
    };
    let next = match choice {
        Choice::Off15 => timed(15)?,
        Choice::Off60 => timed(60)?,
        Choice::OffAlways => {
            let sealed = vault.seal_capture_allowance(CaptureAllowance::Permanent, now).map_err(|error| error.to_string())?;
            crate::store::write_private(&path(), &sealed)?;
            State::Always
        }
        Choice::OffUntilLock => {
            forget_file();
            vault.revoke_capture_allowances().map_err(|error| error.to_string())?;
            State::UntilLock
        }
        Choice::On => {
            // On in this process whatever the vault answers.
            set(State::Protected);
            forget_file();
            return vault.revoke_capture_allowances().map_err(|error| error.to_string());
        }
    };
    set(next);
    Ok(())
}

/// The vault locked: protection is back on until the next unlock reads the kept allowance.
pub fn lock() {
    set(State::Protected);
}

/// A timed allowance ran out: protection is back on and its file goes. True when it just did.
pub fn expire() -> bool {
    if let State::Until { until_ms, .. } = kept()
        && keycove_core::now_ms() >= until_ms
    {
        set(State::Protected);
        forget_file();
        return true;
    }
    false
}

/// Applies the state in force to every open Keycove window, once no window is being drawn.
pub fn reapply(cx: &mut gpui::App) {
    cx.defer(|cx| {
        for handle in cx.windows() {
            let _ = handle.update(cx, |_, window, _| crate::platform::apply_capture_protection(window));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_round_up() {
        assert_eq!(minutes_left(60_000, 0), 1);
        assert_eq!(minutes_left(60_001, 0), 2);
        assert_eq!(minutes_left(15 * 60_000, 1), 15);
        assert_eq!(minutes_left(0, 5), 0);
    }

    #[test]
    fn a_timed_state_names_its_choice() {
        assert_eq!(Choice::of(State::Until { until_ms: 0, minutes: 60 }), Choice::Off60);
        assert_eq!(Choice::of(State::Until { until_ms: 0, minutes: 15 }), Choice::Off15);
        assert_eq!(Choice::of(State::Protected), Choice::On);
    }
}
