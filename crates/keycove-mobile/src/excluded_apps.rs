// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Android apps Keycove stays out of, per feature (save offer, floating button, autofill). Synced.
//! Locked-state checks use keyed hints the app keeps, as for never-save sites.

use crate::{Result, with_vault};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ExcludedAppInfo {
    /// Lowercase.
    pub package: String,
    /// No offer to save a new login (a changed password is still offered).
    pub save: bool,
    pub bubble: bool,
    pub fill: bool,
}

/// Excluded apps by package (lowercase), sorted; each excludes at least one feature.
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

/// Sets the exclusions for `package` (any case). All off removes it. Ignores invalid packages and
/// new apps past the cap (300). Returns whether anything changed.
#[uniffi::export]
pub fn set_excluded_app(package: String, save: bool, bubble: bool, fill: bool) -> Result<bool> {
    with_vault(|vault| Ok(vault.set_excluded_app(&package, save, bubble, fill)?))
}

/// Removes `package` (any case). Returns whether it changed.
#[uniffi::export]
pub fn remove_excluded_app(package: String) -> Result<bool> {
    with_vault(|vault| Ok(vault.remove_excluded_app(&package)?))
}
