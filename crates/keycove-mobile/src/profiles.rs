// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Separate vaults on one phone (`keycove_core::profiles`). `root` is the app's data folder.
//! To switch: lock, [`switch_profile`], then `start` with the profile's `folder`.

use crate::{KeycoveError, Result};
use keycove_core::profiles::{self, Profiles};
use std::path::Path;

#[derive(Debug, Clone, uniffi::Record)]
pub struct ProfileInfo {
    /// `default` for the first profile, else 32 hex characters.
    pub id: String,
    pub name: String,
    /// 0xRRGGBB.
    pub color: u32,
    /// Once known.
    pub vault_id: Option<String>,
    pub active: bool,
    /// Pass to `start`.
    pub folder: String,
}

fn failed(message: String) -> KeycoveError {
    KeycoveError::Failed(message)
}

fn info(root: &Path, list: &Profiles, profile: &profiles::Profile) -> ProfileInfo {
    ProfileInfo {
        id: profile.id.clone(),
        name: profile.name.clone(),
        color: profile.color,
        vault_id: profile.vault_id.clone(),
        active: profile.id == list.active,
        folder: Profiles::folder(root, &profile.id).to_string_lossy().into_owned(),
    }
}

fn change<T>(root: &str, change: impl FnOnce(&Path, &mut Profiles) -> profiles::Result<T>) -> Result<T> {
    let root = Path::new(root);
    let mut list = Profiles::load(root);
    let result = change(root, &mut list).map_err(failed)?;
    list.save(root).map_err(failed)?;
    Ok(result)
}

/// In creation order; the first lives in the data folder itself.
#[uniffi::export]
pub fn profiles(root: String) -> Vec<ProfileInfo> {
    let root = Path::new(&root);
    let list = Profiles::load(root);
    list.list.iter().map(|profile| info(root, &list, profile)).collect()
}

#[uniffi::export]
pub fn active_profile(root: String) -> ProfileInfo {
    let root = Path::new(&root);
    let list = Profiles::load(root);
    info(root, &list, list.active_profile())
}

/// Profile colours (0xRRGGBB).
#[uniffi::export]
pub fn profile_colors() -> Vec<u32> {
    profiles::COLORS.to_vec()
}

/// Adds an inactive profile with an empty folder (set up like a fresh install).
#[uniffi::export]
pub fn add_profile(root: String, name: String) -> Result<ProfileInfo> {
    change(&root, |root, list| {
        let profile = list.add(root, &name)?;
        Ok(info(root, list, &profile))
    })
}

#[uniffi::export]
pub fn rename_profile(root: String, id: String, name: String) -> Result<()> {
    change(&root, |_, list| list.rename(&id, &name))
}

#[uniffi::export]
pub fn set_profile_color(root: String, id: String, color: u32) -> Result<()> {
    change(&root, |_, list| list.set_color(&id, color))
}

/// Activates `id`. Lock first, then `start` with the returned folder.
#[uniffi::export]
pub fn switch_profile(root: String, id: String) -> Result<ProfileInfo> {
    change(&root, |root, list| {
        list.set_active(&id)?;
        Ok(info(root, list, list.active_profile()))
    })
}

/// Deletes a profile's vault, keys and sync state. Not the active or the first one.
#[uniffi::export]
pub fn remove_profile(root: String, id: String) -> Result<()> {
    change(&root, |root, list| list.remove(root, &id))
}

/// Records profile `id`'s vault id so other profiles' sync keeps it alongside in a shared account.
#[uniffi::export]
pub fn note_profile_vault(root: String, id: String, vault_id: Option<String>) {
    let root_path = Path::new(&root);
    let mut list = Profiles::load(root_path);
    if list.set_vault_id(&id, vault_id) {
        let _ = list.save(root_path);
    }
}

/// Other profiles' vault ids, for `SyncEngine::keep_alongside`.
#[uniffi::export]
pub fn sibling_vaults(root: String, id: String) -> Vec<String> {
    Profiles::load(Path::new(&root)).sibling_vaults(&id)
}

/// Records that `added` starts setup from the active profile, in `profiles.json` so "back" survives
/// a restart. Call before switching.
#[uniffi::export]
pub fn begin_profile_setup(root: String, added: String) -> Result<()> {
    change(&root, |_, list| list.begin_setup(&added))
}

/// Where the active profile's setup goes back to; `None` with a single profile.
#[uniffi::export]
pub fn profile_setup_back(root: String) -> Option<ProfileInfo> {
    let root = Path::new(&root);
    let list = Profiles::load(root);
    list.setup_back().map(|profile| info(root, &list, profile))
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ProfileSetupCancel {
    /// Now active: `start` with its folder.
    pub open: ProfileInfo,
    /// Removed empty profile just added for setup (forget its keychain entries).
    pub removed: Option<String>,
}

/// Leaves setup for [`profile_setup_back`]. The left profile is removed if it was added for this
/// setup, isn't the first and has no vault. Lock and let sync finish first.
#[uniffi::export]
pub fn cancel_profile_setup(root: String, has_vault: bool) -> Result<ProfileSetupCancel> {
    let mut removed = None;
    let open = change(&root, |root, list| {
        let cancelled = list.cancel_setup(root, has_vault)?;
        removed = cancelled.removed;
        Ok(info(root, list, list.active_profile()))
    })?;
    Ok(ProfileSetupCancel { open, removed })
}
