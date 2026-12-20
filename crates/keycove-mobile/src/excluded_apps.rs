//! The Android apps Keycove stays out of, each part on its own (`keycove_core::vault::prefs`,
//! synced with the vault): no offer to save a new login there (a changed password is still
//! offered), no floating button, no autofill suggestions. All need the vault unlocked; for the
//! checks made while it is locked the app keeps keyed hints of the list, as it does for the
//! never-save sites.

use crate::{Result, with_vault};

/// An app Keycove stays out of, and in what.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ExcludedAppInfo {
    /// The app's package, lowercase.
    pub package: String,
    /// No offer to save a new login in it.
    pub save: bool,
    /// No floating button in it.
    pub bubble: bool,
    /// No autofill suggestions in it.
    pub fill: bool,
}

/// The apps Keycove stays out of, by package (lowercase), sorted; each excludes at least one part.
#[uniffi::export]
pub fn excluded_apps() -> Result<Vec<ExcludedAppInfo>> {
    with_vault(|vault| {
        Ok(vault
            .excluded_apps()
            .into_iter()
            .map(|(package, app)| ExcludedAppInfo { package, save: app.save, bubble: app.bubble, fill: app.fill })
            .collect())
    })
}

/// Sets what Keycove stays out of in the app `package` (any case; synced). All three off removes
/// it. Nothing for a package that can't be one, or a new app past the cap (300). Returns whether
/// anything changed (then refresh what the app keeps for its locked checks).
#[uniffi::export]
pub fn set_excluded_app(package: String, save: bool, bubble: bool, fill: bool) -> Result<bool> {
    with_vault(|vault| Ok(vault.set_excluded_app(&package, save, bubble, fill)?))
}

/// Takes the app `package` (any case) off the list. Returns whether it changed.
#[uniffi::export]
pub fn remove_excluded_app(package: String) -> Result<bool> {
    with_vault(|vault| Ok(vault.remove_excluded_app(&package)?))
}
