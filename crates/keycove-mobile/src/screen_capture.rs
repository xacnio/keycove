//! Allowing screenshots / screen recording on this phone (see
//! `keycove_core::vault::screen_capture`): only the unlocked vault seals or opens an allowance, so
//! nothing that rewrites the app's preferences can turn the protection off by itself.
//!
//! The app keeps the sealed bytes in its private storage (Android: app-private preferences, in
//! base64; iOS: the app container or `UserDefaults`). Before unlocking, and whenever they are
//! missing or [`open_capture_allowance`] says `None`, the protection is on. "Until the vault
//! locks" is never sealed: the app keeps it in memory, after [`revoke_capture_allowances`].

use crate::{KeycoveError, Result, with_vault};
use keycove_core::vault::screen_capture::CaptureAllowance as Allowance;
use keycove_i18n::t;

/// Screen capture allowed on this device.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CaptureAllowance {
    /// `timed` or `permanent`.
    pub mode: String,
    /// When a `timed` allowance runs out (ms since the Unix epoch); `None` when `permanent`.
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

/// Seals an allowance for this vault on this phone, voiding every one sealed before: `mode`
/// `timed` with `until_ms` (after now, within 24 hours), or `permanent` (`until_ms` ignored). Ask
/// the person to confirm (biometrics, device credential or master password) before calling it.
/// **Throws** `Locked`, or `Failed` for another mode or a time out of range.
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

/// The allowance in `sealed`, if it is the one sealed last on this phone for this vault and still
/// runs; `None` (protection on) when locked, run out, voided, forged, changed or not one at all.
#[uniffi::export]
pub fn open_capture_allowance(sealed: Vec<u8>) -> Option<CaptureAllowance> {
    with_vault(|vault| Ok(vault.open_capture_allowance(&sealed, keycove_core::now_ms())))
        .ok()
        .flatten()
        .map(Into::into)
}

/// Voids every allowance sealed so far: call it when the protection is turned back on, or set
/// to "until the vault locks", and drop the stored bytes. **Throws** `Locked`.
#[uniffi::export]
pub fn revoke_capture_allowances() -> Result<()> {
    with_vault(|vault| Ok(vault.revoke_capture_allowances()?))
}
