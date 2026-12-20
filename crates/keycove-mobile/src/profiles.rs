//! Profiles: separate vaults on one phone (`keycove_core::profiles`). `root` is the app's data
//! folder (where the first profile's vault always was); each call reads and writes the list
//! there. To switch: lock, [`switch_profile`], then `start` with the profile's `folder`.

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
    /// Its vault's id once known.
    pub vault_id: Option<String>,
    /// The one the app opens.
    pub active: bool,
    /// Where its files are: what to give `start`.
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

/// Reads the list, changes it with `change`, and writes it back.
fn change<T>(root: &str, change: impl FnOnce(&Path, &mut Profiles) -> profiles::Result<T>) -> Result<T> {
    let root = Path::new(root);
    let mut list = Profiles::load(root);
    let result = change(root, &mut list).map_err(failed)?;
    list.save(root).map_err(failed)?;
    Ok(result)
}

/// Every profile, in the order made; the first is the data folder's own.
#[uniffi::export]
pub fn profiles(root: String) -> Vec<ProfileInfo> {
    let root = Path::new(&root);
    let list = Profiles::load(root);
    list.list.iter().map(|profile| info(root, &list, profile)).collect()
}

/// The profile the app opens.
#[uniffi::export]
pub fn active_profile(root: String) -> ProfileInfo {
    let root = Path::new(&root);
    let list = Profiles::load(root);
    info(root, &list, list.active_profile())
}

/// The colours a profile can be given (0xRRGGBB).
#[uniffi::export]
pub fn profile_colors() -> Vec<u32> {
    profiles::COLORS.to_vec()
}

/// Adds a profile (with an empty folder: it gets a vault the way a new install does). It does
/// not become active.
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

/// Makes `id` the profile the app opens. Lock the open vault first, then `start` with the
/// returned profile's folder.
#[uniffi::export]
pub fn switch_profile(root: String, id: String) -> Result<ProfileInfo> {
    change(&root, |root, list| {
        list.set_active(&id)?;
        Ok(info(root, list, list.active_profile()))
    })
}

/// Deletes a profile and everything of it on this phone (its vault, keys, sync state). Not the
/// active one, nor the first.
#[uniffi::export]
pub fn remove_profile(root: String, id: String) -> Result<()> {
    change(&root, |root, list| list.remove(root, &id))
}

/// Notes the vault id of profile `id` (after its vault is made, joined or unlocked), so the other
/// profiles' sync keeps it alongside in a shared account.
#[uniffi::export]
pub fn note_profile_vault(root: String, id: String, vault_id: Option<String>) {
    let root_path = Path::new(&root);
    let mut list = Profiles::load(root_path);
    if list.set_vault_id(&id, vault_id) {
        let _ = list.save(root_path);
    }
}

/// The vault ids of the profiles other than `id`: give them to `SyncEngine::keep_alongside`.
#[uniffi::export]
pub fn sibling_vaults(root: String, id: String) -> Vec<String> {
    Profiles::load(Path::new(&root)).sibling_vaults(&id)
}

/// Notes that `added` (just made with [`add_profile`]) starts its first-run setup, coming from the
/// active profile; kept in `profiles.json`, so the way back survives the app being closed. Call
/// before switching to it.
#[uniffi::export]
pub fn begin_profile_setup(root: String, added: String) -> Result<()> {
    change(&root, |_, list| list.begin_setup(&added))
}

/// Where the active profile's first-run setup can go back to (the profile a new one was added
/// from, else the first other one); `None` with a single profile.
#[uniffi::export]
pub fn profile_setup_back(root: String) -> Option<ProfileInfo> {
    let root = Path::new(&root);
    let list = Profiles::load(root);
    list.setup_back().map(|profile| info(root, &list, profile))
}

/// What [`cancel_profile_setup`] did.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ProfileSetupCancel {
    /// The profile now active: `start` with its folder.
    pub open: ProfileInfo,
    /// The profile left behind and removed (forget its keychain entries), if it was one just added
    /// with nothing in it.
    pub removed: Option<String>,
}

/// Leaves the active profile's first-run setup for [`profile_setup_back`]: that profile becomes
/// active, and the one left is removed when it was added for this setup, is not the first and has
/// no vault (`has_vault`: `has_vault()` asked while still in it). Lock and let sync finish first,
/// then `start` with `open.folder`.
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
