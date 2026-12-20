//! What the vault keeps for the password generator, synced with it (`keycove_core::vault::prefs`):
//! the history of passwords copied or used from a generator, which expire after a chosen time,
//! and the person's templates. All need the vault unlocked.

use crate::tools::{PasswordOptions, options_of, rules_of};
use crate::{Result, with_vault};

/// One password of the generator's history.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GeneratedPassword {
    /// Its id, for [`forget_generated`].
    pub id: String,
    pub password: String,
    /// When it was made or last copied (Unix ms).
    pub at_ms: i64,
}

/// The generator's history: the passwords copied or used from a generator that are still kept,
/// newest first. Empty when the history is off. Expired ones are left out, so listing again (on
/// showing it, and after a sync round whose `prefs_changed` is set) is all the refresh it needs.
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

/// Puts a password copied or used from a generator into the history (not one merely shown: the
/// slider makes a new one each step). The same password as the newest one only moves that one to
/// now. Nothing when the history is off or the password empty. Returns whether it changed.
#[uniffi::export]
pub fn remember_generated(password: String) -> Result<bool> {
    let password = zeroize::Zeroizing::new(password);
    with_vault(|vault| Ok(vault.remember_generated(&password)?))
}

/// Removes one password from the history. Returns whether it changed.
#[uniffi::export]
pub fn forget_generated(id: String) -> Result<bool> {
    with_vault(|vault| Ok(vault.forget_generated(&id)?))
}

/// Removes every password from the history. Returns whether it changed.
#[uniffi::export]
pub fn clear_generated() -> Result<bool> {
    with_vault(|vault| Ok(vault.clear_generated()?))
}

/// Hours the history keeps a password, one of `SettingsDefaults::generator_history_choices`;
/// 0 = off. The default (24) while locked.
#[uniffi::export]
pub fn generator_history_hours() -> u32 {
    with_vault(|vault| Ok(vault.generator_history_hours())).unwrap_or(keycove_core::settings::GENERATOR_HISTORY_HOURS)
}

/// Sets how long the history keeps a password (synced; snapped to a choice). 0 turns it off and
/// removes every password in it. Returns whether anything changed.
#[uniffi::export]
pub fn set_generator_history_hours(hours: u32) -> Result<bool> {
    with_vault(|vault| Ok(vault.set_generator_history_hours(hours)?))
}

/// One of the generator's templates: a named set of options.
#[derive(Debug, Clone, uniffi::Record)]
pub struct GeneratorTemplate {
    /// Its id, for renaming, deleting and [`generator_template_matching`].
    pub id: String,
    pub name: String,
    /// Normalized.
    pub options: PasswordOptions,
}

/// The generator's templates, sorted by name.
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

/// Saves `options` as a template called `name` (trimmed): over the template of that name (any
/// case) when there is one. Fails for an empty name, or a new template past 50. Returns its id.
#[uniffi::export]
pub fn save_generator_template(name: String, options: PasswordOptions) -> Result<String> {
    with_vault(|vault| Ok(vault.save_generator_template(&name, &rules_of(&options))?))
}

/// Renames a template. Fails for an empty name or one another template has. Returns whether it
/// changed.
#[uniffi::export]
pub fn rename_generator_template(id: String, name: String) -> Result<bool> {
    with_vault(|vault| Ok(vault.rename_generator_template(&id, &name)?))
}

/// Deletes a template. Returns whether it was there.
#[uniffi::export]
pub fn delete_generator_template(id: String) -> Result<bool> {
    with_vault(|vault| Ok(vault.delete_generator_template(&id)?))
}

/// The template `options` are, to show it chosen (the same passwords: symbols in any order, and
/// any symbols when symbols are off); `None` for custom options, or while locked.
#[uniffi::export]
pub fn generator_template_matching(options: PasswordOptions) -> Option<String> {
    with_vault(|vault| Ok(vault.generator_template_matching(&rules_of(&options)))).ok().flatten()
}
