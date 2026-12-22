// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the app does after a round, the same on every platform. This device's other profiles
//! are kept alongside, not a conflict. A vault that locked mid-round reports nothing.

use crate::engine::{OtherVault, Round};
use crate::timing::{self, Outcome};
use crate::{Error, Result};
use keycove_core::VaultId;
use keycove_i18n::{t, tr};
use std::time::Duration;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoundReport {
    /// Other vaults (not this device's profiles): the round stopped before merging; the user picks
    /// which one the account keeps.
    pub conflict: Vec<OtherVault>,
    /// This device's other profiles' vaults: keep alongside; without `conflict`, run again now.
    pub keep_alongside: Vec<VaultId>,
    /// Reload what is shown.
    pub reload: bool,
    /// Show [`RoundReport::password_changed_text`].
    pub password_changed: bool,
    /// Vault settings merged: refresh generator history, templates and the never-save list.
    pub prefs_changed: bool,
    /// Localized; `None` clears it.
    pub error: Option<String>,
    /// Session ended (any provider): sign in again.
    pub needs_sign_in: bool,
    /// The stored session no longer works.
    pub forget_session: bool,
    /// Unsure which account is the user's: forget the kept [`crate::account_pin`] too, unless it was
    /// there before this sign-in and matched it.
    pub forget_account: bool,
    /// Only this device's profiles were found.
    pub run_again_now: bool,
    /// See [`crate::timing`]; `None`: only when the user acts.
    pub next_in: Option<Duration>,
    /// Other devices with a copy, when the round got that far.
    pub devices: Option<usize>,
}

impl RoundReport {
    /// `siblings`: vault ids of this device's other profiles.
    pub fn of(result: Result<Round>, siblings: &[VaultId]) -> RoundReport {
        let next_in = timing::next_round_in(Outcome::of(&result));
        match result {
            Ok(round) if !round.others.is_empty() => {
                let (kept, strangers): (Vec<OtherVault>, Vec<OtherVault>) =
                    round.others.into_iter().partition(|other| siblings.contains(&other.vault));
                let keep_alongside = kept.into_iter().map(|other| other.vault).collect();
                if strangers.is_empty() {
                    RoundReport { keep_alongside, run_again_now: true, next_in: Some(Duration::ZERO), ..RoundReport::default() }
                } else {
                    RoundReport { conflict: strangers, keep_alongside, next_in: None, ..RoundReport::default() }
                }
            }
            Ok(round) => RoundReport {
                reload: round.changed || round.password_changed,
                password_changed: round.password_changed,
                prefs_changed: round.prefs_changed,
                error: round.problem.map(|error| {
                    if let Some(code) = error.problem_code() {
                        keycove_log::problem("sync", "merge", &code);
                    }
                    tr!("Couldn’t merge a copy from another device: {error}", error)
                }),
                devices: Some(round.devices),
                next_in,
                ..RoundReport::default()
            },
            Err(error) => RoundReport::of_error(&error),
        }
    }

    pub fn of_error(error: &Error) -> RoundReport {
        let next_in = timing::next_round_in(Outcome::of_error(error));
        if let Some(code) = error.problem_code() {
            keycove_log::problem("sync", "round", &code);
        }
        match error {
            Error::SignedOut(provider) => RoundReport {
                error: Some(tr!("Your {provider} session expired. Reconnect to keep syncing.", provider = provider.name())),
                needs_sign_in: true,
                forget_session: true,
                next_in,
                ..RoundReport::default()
            },
            Error::OtherAccount(_) => RoundReport {
                error: Some(error.to_string()),
                needs_sign_in: true,
                forget_session: true,
                forget_account: true,
                next_in,
                ..RoundReport::default()
            },
            // Locked mid-round: nothing to tell.
            Error::Locked => RoundReport { next_in, ..RoundReport::default() },
            other => RoundReport { error: Some(other.to_string()), next_in, ..RoundReport::default() },
        }
    }

    pub fn password_changed_text() -> &'static str {
        t("Your master password changed on another device. Use the new one next time you unlock.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Provider;

    fn other(vault: VaultId) -> OtherVault {
        OtherVault { vault, devices: 1, modified: String::new(), size: 0, needs_secret_key: true }
    }

    fn round(others: Vec<OtherVault>) -> Round {
        Round { others, changed: true, password_changed: false, prefs_changed: false, problem: None, devices: 2 }
    }

    #[test]
    fn a_round_that_went_through_reloads_and_waits() {
        let mut done = round(Vec::new());
        done.password_changed = true;
        done.problem = Some(Error::Inconsistent(Provider::Google));
        let report = RoundReport::of(Ok(done), &[]);
        assert!(report.reload && report.password_changed && !report.needs_sign_in && !report.run_again_now);
        assert!(report.error.unwrap().starts_with("Couldn’t merge a copy from another device: "));
        assert_eq!(report.next_in, Some(timing::EVERY));
        assert_eq!(report.devices, Some(2));
        assert!(RoundReport::password_changed_text().contains("master password"));
    }

    #[test]
    fn sibling_profiles_are_kept_and_strangers_stop_the_round() {
        let (sibling, stranger) = (VaultId::generate().unwrap(), VaultId::generate().unwrap());
        let only_siblings = RoundReport::of(Ok(round(vec![other(sibling)])), &[sibling]);
        assert_eq!(only_siblings.keep_alongside, [sibling]);
        assert!(only_siblings.conflict.is_empty() && only_siblings.run_again_now && !only_siblings.reload);
        assert_eq!(only_siblings.next_in, Some(Duration::ZERO));

        let mixed = RoundReport::of(Ok(round(vec![other(stranger), other(sibling)])), &[sibling]);
        assert_eq!(mixed.conflict, [other(stranger)]);
        assert_eq!(mixed.keep_alongside, [sibling]);
        // Nothing merged: no reload, no timer until the user chooses.
        assert!(!mixed.reload && !mixed.run_again_now && mixed.next_in.is_none());
    }

    #[test]
    fn failures_say_what_to_do() {
        let signed_out = RoundReport::of(Err(Error::SignedOut(Provider::ICloud)), &[]);
        assert!(signed_out.needs_sign_in && signed_out.forget_session && signed_out.next_in.is_none());
        assert!(!signed_out.forget_account);
        let other = RoundReport::of(Err(Error::OtherAccount(Provider::ICloud)), &[]);
        assert!(other.needs_sign_in && other.forget_session && other.forget_account && other.next_in.is_none());
        assert!(signed_out.error.unwrap().contains("iCloud"));
        let locked = RoundReport::of(Err(Error::Locked), &[]);
        assert_eq!(locked.error, None);
        let offline = RoundReport::of(Err(Error::Offline(Provider::Google, "dns".into())), &[]);
        assert!(offline.error.unwrap().contains("Google Drive") && !offline.needs_sign_in);
        assert_eq!(offline.next_in, Some(timing::RETRY));
        let unconfigured = RoundReport::of(Err(Error::NotConfigured(Provider::ICloud)), &[]);
        assert!(!unconfigured.needs_sign_in && unconfigured.next_in.is_none() && unconfigured.error.is_some());
    }
}
