// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Generator history (expiring) and templates, synced with the vault. Need the vault unlocked.

use crate::tools::{PasswordOptions, options_of, rules_of};
use crate::{Result, with_vault};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GeneratedPassword {
    /// For [`forget_generated`].
    pub id: String,
    pub password: String,
    /// Made or last copied (Unix ms).
    pub at_ms: i64,
}

/// Passwords copied or used from a generator, newest first; expired ones are left out, so
/// re-listing is the refresh. Empty when history is off.
#[uniffi::export]
pub fn generator_history() -> Result<Vec<GeneratedPassword>> {
    with_vault(|vault| {
        Ok(vault
            .generator_history()
            .into_iter()
            .map(|entry| GeneratedPassword { id: entry.id, password: entry.password.expose().to_owned(), at_ms: entry.at })
            .collect())
    })
}

/// Adds a copied or used password (not one merely shown). Repeating the newest only bumps its
/// time. No-op when history is off or the password is empty. Returns whether it changed.
#[uniffi::export]
pub fn remember_generated(password: String) -> Result<bool> {
    let password = zeroize::Zeroizing::new(password);
    with_vault(|vault| Ok(vault.remember_generated(&password)?))
}

#[uniffi::export]
pub fn forget_generated(id: String) -> Result<bool> {
    with_vault(|vault| Ok(vault.forget_generated(&id)?))
}

#[uniffi::export]
pub fn clear_generated() -> Result<bool> {
    with_vault(|vault| Ok(vault.clear_generated()?))
}

/// Retention hours, one of `SettingsDefaults::generator_history_choices`; 0 = off. 24 while locked.
#[uniffi::export]
pub fn generator_history_hours() -> u32 {
    with_vault(|vault| Ok(vault.generator_history_hours())).unwrap_or(keycove_core::settings::GENERATOR_HISTORY_HOURS)
}

/// Sets retention (synced, snapped to a choice). 0 turns history off and clears it.
#[uniffi::export]
pub fn set_generator_history_hours(hours: u32) -> Result<bool> {
    with_vault(|vault| Ok(vault.set_generator_history_hours(hours)?))
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct GeneratorTemplate {
    /// For renaming, deleting and [`generator_template_matching`].
    pub id: String,
    pub name: String,
    /// Normalized.
    pub options: PasswordOptions,
}

/// Sorted by name.
#[uniffi::export]
pub fn generator_templates() -> Result<Vec<GeneratorTemplate>> {
    with_vault(|vault| {
        Ok(vault
            .generator_templates()
            .into_iter()
            .map(|template| GeneratorTemplate { id: template.id, name: template.name, options: options_of(template.rules) })
            .collect())
    })
}

/// Saves `options` as `name` (trimmed), replacing a same-named template (any case). Fails for an
/// empty name or a new template past 50. Returns its id.
#[uniffi::export]
pub fn save_generator_template(name: String, options: PasswordOptions) -> Result<String> {
    with_vault(|vault| Ok(vault.save_generator_template(&name, &rules_of(&options))?))
}

/// Fails for an empty or duplicate name. Returns whether it changed.
#[uniffi::export]
pub fn rename_generator_template(id: String, name: String) -> Result<bool> {
    with_vault(|vault| Ok(vault.rename_generator_template(&id, &name)?))
}

/// Returns whether it existed.
#[uniffi::export]
pub fn delete_generator_template(id: String) -> Result<bool> {
    with_vault(|vault| Ok(vault.delete_generator_template(&id)?))
}

/// Template matching `options` (same passwords: symbol order ignored, and any symbols when off);
/// `None` for custom options or while locked.
#[uniffi::export]
pub fn generator_template_matching(options: PasswordOptions) -> Option<String> {
    with_vault(|vault| Ok(vault.generator_template_matching(&rules_of(&options)))).ok().flatten()
}
