// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Screen capture allowances, sealed by the unlocked vault so rewriting app prefs can't disable
//! the protection. Missing or invalid bytes mean protection on. "Until lock" is never sealed.

use crate::{KeycoveError, Result, with_vault};
use keycove_core::vault::screen_capture::CaptureAllowance as Allowance;
use keycove_i18n::t;

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CaptureAllowance {
    /// `timed` or `permanent`.
    pub mode: String,
    /// Ms since epoch, for `timed`.
    pub until_ms: Option<i64>,
}

impl From<Allowance> for CaptureAllowance {
    fn from(allowance: Allowance) -> Self {
        let mode = match allowance {
            Allowance::Timed { .. } => "timed",
            Allowance::Permanent => "permanent",
        };
        CaptureAllowance { mode: mode.into(), until_ms: allowance.until_ms() }
    }
}

/// Seals an allowance, voiding earlier ones. `timed` needs `until_ms` within 24 hours; `permanent`
/// ignores it. Confirm the user first. Throws `Locked`, or `Failed` for a bad mode or time.
#[uniffi::export]
pub fn seal_capture_allowance(mode: String, until_ms: Option<i64>) -> Result<Vec<u8>> {
    let allowance = match (mode.as_str(), until_ms) {
        ("timed", Some(until_ms)) => Allowance::Timed { until_ms },
        ("timed", None) => return Err(keycove_core::Error::InvalidAllowance.into()),
        ("permanent", _) => Allowance::Permanent,
        _ => return Err(KeycoveError::Failed(t("Unknown screen capture setting").into())),
    };
    with_vault(|vault| Ok(vault.seal_capture_allowance(allowance, keycove_core::now_ms())?))
}

/// The allowance if it is the latest sealed here and still valid; `None` (protection on) otherwise.
#[uniffi::export]
pub fn open_capture_allowance(sealed: Vec<u8>) -> Option<CaptureAllowance> {
    with_vault(|vault| Ok(vault.open_capture_allowance(&sealed, keycove_core::now_ms())))
        .ok()
        .flatten()
        .map(Into::into)
}

/// Voids every allowance; drop the stored bytes too. Throws `Locked`.
#[uniffi::export]
pub fn revoke_capture_allowances() -> Result<()> {
    with_vault(|vault| Ok(vault.revoke_capture_allowances()?))
}
