//! Profiles: separate vaults on one device (personal, work…), each with its own master
//! password, items, sync and look, switched between from the lock screen or the app. Nothing of
//! one shows in another.
//!
//! The list lives in `profiles.json` in the app's data folder, the same file on every platform.
//! The first profile is the folder itself (where the vault always was), so a device that never
//! made a second profile has nothing new on disk; every other profile has a folder of its own,
//! `profiles/<id>/`, holding what the app keeps next to a vault (the vault, the device's Secret
//! Key, the sync session and state, the look).

use keycove_i18n::t;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// What went wrong, in words for the person.
pub type Result<T> = std::result::Result<T, String>;

fn io(error: std::io::Error) -> String {
    error.to_string()
}

fn missing() -> String {
    t("Profile not found").to_owned()
}

/// The first profile's id: its files are the data folder's own.
pub const FIRST: &str = "default";

/// The list's file in the data folder.
pub const FILE: &str = "profiles.json";

/// Where the other profiles' folders are, in the data folder.
pub const FOLDER: &str = "profiles";

/// How many profiles a device may have.
pub const MAX: usize = 10;

/// The colours a profile can have (its badge), as 0xRRGGBB: the desktop's accents.
pub const COLORS: [u32; 8] = [0x7C5CFF, 0x3B82F6, 0x10B981, 0xF59E0B, 0xEF4444, 0xEC4899, 0x06B6D4, 0x84CC16];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// [`FIRST`], or 32 lowercase hex characters.
    pub id: String,
    pub name: String,
    /// 0xRRGGBB, one of [`COLORS`] as made.
    pub color: u32,
    /// Its vault's id once known (hex), so sync can tell the vaults of this device's profiles
    /// apart from a stranger's in the same account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_id: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profiles {
    /// The profile the app opens.
    pub active: String,
    pub list: Vec<Profile>,
    /// A profile just added and still in its first-run setup, and the one it was added from.
    /// Kept in the file, so the way back survives the app being closed meanwhile; absent in files
    /// from before it existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<SetupReturn>,
}

/// The way back from a new profile's setup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupReturn {
    /// The profile being set up.
    pub added: String,
    /// The profile it was added from.
    pub back: String,
}

/// What [`Profiles::cancel_setup`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CancelSetup {
    /// The profile now active: open it.
    pub open: String,
    /// The profile left behind and removed with its folder, if it was one just added with nothing
    /// in it (`hello`, keychain and other per-profile secrets of it can go too).
    pub removed: Option<String>,
}

impl Profiles {
    /// The list kept in `root`; just the first profile when there is none yet (or it can't be read).
    pub fn load(root: &Path) -> Profiles {
        let loaded = std::fs::read(root.join(FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Profiles>(&bytes).ok())
            .filter(|profiles| !profiles.list.is_empty());
        let mut profiles = loaded.unwrap_or_else(Profiles::first_only);
        if !profiles.list.iter().any(|profile| profile.id == profiles.active) {
            profiles.active = profiles.list[0].id.clone();
        }
        profiles
    }

    fn first_only() -> Profiles {
        Profiles {
            active: FIRST.to_owned(),
            list: vec![Profile {
                id: FIRST.to_owned(),
                name: t("Personal").to_owned(),
                color: COLORS[0],
                vault_id: None,
                created_at: 0,
            }],
            setup: None,
        }
    }

    /// Writes the list to `root` (whole, through a temporary file).
    pub fn save(&self, root: &Path) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(self).map_err(|error| error.to_string())?;
        let temporary = root.join(format!("{FILE}.tmp"));
        std::fs::write(&temporary, bytes).map_err(io)?;
        std::fs::rename(&temporary, root.join(FILE)).map_err(io)?;
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&Profile> {
        self.list.iter().find(|profile| profile.id == id)
    }

    pub fn active_profile(&self) -> &Profile {
        self.get(&self.active).unwrap_or(&self.list[0])
    }

    /// Whether there is more than the first profile (the apps show the switcher only then).
    pub fn several(&self) -> bool {
        self.list.len() > 1
    }

    /// The folder holding `id`'s files, under the data folder `root`. Not made here.
    pub fn folder(root: &Path, id: &str) -> PathBuf {
        if id == FIRST {
            root.to_path_buf()
        } else {
            root.join(FOLDER).join(id)
        }
    }

    /// Adds a profile named `name` (trimmed; must not be empty or taken, in any case) and makes
    /// its folder. It is not made active.
    pub fn add(&mut self, root: &Path, name: &str) -> Result<Profile> {
        let name = self.check_name(name, None)?;
        if self.list.len() >= MAX {
            return Err(t("You can’t add more profiles").to_owned());
        }
        let id = crate::ItemId::generate().map_err(|error| error.to_string())?.to_string();
        let used: Vec<u32> = self.list.iter().map(|profile| profile.color).collect();
        let color = COLORS.iter().copied().find(|color| !used.contains(color)).unwrap_or(COLORS[self.list.len() % COLORS.len()]);
        let profile = Profile { id: id.clone(), name, color, vault_id: None, created_at: crate::now_ms() };
        std::fs::create_dir_all(Self::folder(root, &id)).map_err(io)?;
        self.list.push(profile.clone());
        Ok(profile)
    }

    pub fn rename(&mut self, id: &str, name: &str) -> Result<()> {
        let name = self.check_name(name, Some(id))?;
        let profile = self.list.iter_mut().find(|profile| profile.id == id).ok_or_else(missing)?;
        profile.name = name;
        Ok(())
    }

    pub fn set_color(&mut self, id: &str, color: u32) -> Result<()> {
        let profile = self.list.iter_mut().find(|profile| profile.id == id).ok_or_else(missing)?;
        profile.color = color & 0xFF_FFFF;
        Ok(())
    }

    /// Notes `id`'s vault id (when its vault is made, joined or opened). A vault for the profile
    /// being set up ends its setup ([`Self::setup`]): it is no longer removed on the way back.
    /// Returns whether anything changed (save the list then).
    pub fn set_vault_id(&mut self, id: &str, vault_id: Option<String>) -> bool {
        let mut changed = false;
        if vault_id.is_some() && self.setup.as_ref().is_some_and(|setup| setup.added == id) {
            self.setup = None;
            changed = true;
        }
        match self.list.iter_mut().find(|profile| profile.id == id) {
            Some(profile) if profile.vault_id != vault_id => {
                profile.vault_id = vault_id;
                true
            }
            _ => changed,
        }
    }

    /// Notes that `added` (just made with [`Self::add`]) starts its setup, coming from the active
    /// profile. Call before switching to it.
    pub fn begin_setup(&mut self, added: &str) -> Result<()> {
        if self.get(added).is_none() || added == self.active {
            return Err(missing());
        }
        self.setup = Some(SetupReturn { added: added.to_owned(), back: self.active.clone() });
        Ok(())
    }

    /// Where the active profile's first-run setup can go back to: the profile a new one was added
    /// from, else (a profile whose vault was removed) the first other profile. `None` with a
    /// single profile.
    pub fn setup_back(&self) -> Option<&Profile> {
        if !self.several() {
            return None;
        }
        let recorded = self
            .setup
            .as_ref()
            .filter(|setup| setup.added == self.active)
            .and_then(|setup| self.get(&setup.back))
            .filter(|profile| profile.id != self.active);
        recorded.or_else(|| self.list.iter().find(|profile| profile.id != self.active))
    }

    /// Leaves the active profile's first-run setup for [`Self::setup_back`]: that one becomes
    /// active, and the profile left goes with its folder when it was added for this setup, is not
    /// the first and has no vault (`has_vault`: whether the library found one in its folder). A
    /// profile whose vault was removed stays, with its name and colour. Lock the open vault and
    /// let sync finish first; then open [`CancelSetup::open`].
    pub fn cancel_setup(&mut self, root: &Path, has_vault: bool) -> Result<CancelSetup> {
        let back = self.setup_back().ok_or_else(missing)?.id.clone();
        let leaving = self.active.clone();
        let added = self.setup.as_ref().is_some_and(|setup| setup.added == leaving);
        self.active = back.clone();
        self.setup = None;
        let removed = if added && leaving != FIRST && !has_vault {
            self.remove(root, &leaving)?;
            Some(leaving)
        } else {
            None
        };
        Ok(CancelSetup { open: back, removed })
    }

    /// Makes `id` the one the app opens.
    pub fn set_active(&mut self, id: &str) -> Result<()> {
        if self.get(id).is_none() {
            return Err(missing());
        }
        self.active = id.to_owned();
        Ok(())
    }

    /// Takes a profile off the list and deletes its folder with everything in it. Not the active
    /// one (switch first) nor the first (its files are the data folder's own: reset it instead).
    pub fn remove(&mut self, root: &Path, id: &str) -> Result<()> {
        if id == self.active || id == FIRST {
            return Err(t("This profile can’t be removed").to_owned());
        }
        let index = self.list.iter().position(|profile| profile.id == id).ok_or_else(missing)?;
        let folder = Self::folder(root, id);
        if folder.exists() {
            std::fs::remove_dir_all(&folder).map_err(io)?;
        }
        self.list.remove(index);
        if self.setup.as_ref().is_some_and(|setup| setup.added == id || setup.back == id) {
            self.setup = None;
        }
        Ok(())
    }

    /// The vault ids of the profiles other than `id`: what `id`'s sync keeps alongside.
    pub fn sibling_vaults(&self, id: &str) -> Vec<String> {
        self.list
            .iter()
            .filter(|profile| profile.id != id)
            .filter_map(|profile| profile.vault_id.clone())
            .collect()
    }

    fn check_name(&self, name: &str, except: Option<&str>) -> Result<String> {
        let name = name.trim();
        if name.is_empty() {
            return Err(t("Enter a name").to_owned());
        }
        let name: String = name.chars().take(40).collect();
        let taken = self
            .list
            .iter()
            .any(|profile| Some(profile.id.as_str()) != except && profile.name.to_lowercase() == name.to_lowercase());
        if taken {
            return Err(t("A profile with this name already exists").to_owned());
        }
        Ok(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_with_the_first_profile_in_the_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        let profiles = Profiles::load(dir.path());
        assert_eq!(profiles.active, FIRST);
        assert_eq!(profiles.list.len(), 1);
        assert!(!profiles.several());
        assert_eq!(Profiles::folder(dir.path(), FIRST), dir.path());
    }

    #[test]
    fn adds_switches_renames_and_removes() {
        let dir = tempfile::tempdir().unwrap();
        let mut profiles = Profiles::load(dir.path());
        let work = profiles.add(dir.path(), " Work ").unwrap();
        assert_eq!(work.name, "Work");
        assert_ne!(work.color, profiles.list[0].color);
        assert!(Profiles::folder(dir.path(), &work.id).is_dir());
        assert!(profiles.add(dir.path(), "work").is_err());
        assert!(profiles.add(dir.path(), "  ").is_err());
        profiles.set_active(&work.id).unwrap();
        profiles.set_vault_id(FIRST, Some("aa".into()));
        assert_eq!(profiles.sibling_vaults(&work.id), ["aa"]);
        profiles.save(dir.path()).unwrap();

        let mut back = Profiles::load(dir.path());
        assert_eq!(back, profiles);
        assert_eq!(back.active_profile().name, "Work");
        assert!(back.remove(dir.path(), &work.id).is_err(), "not the active one");
        back.set_active(FIRST).unwrap();
        assert!(back.remove(dir.path(), FIRST).is_err(), "not the first");
        back.rename(&work.id, "Job").unwrap();
        back.remove(dir.path(), &work.id).unwrap();
        assert!(!Profiles::folder(dir.path(), &work.id).exists());
        assert_eq!(back.list.len(), 1);
    }

    #[test]
    fn a_lost_active_profile_falls_back_to_the_first() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), r#"{"active":"gone","list":[{"id":"default","name":"Me","color":1,"created_at":0}]}"#).unwrap();
        assert_eq!(Profiles::load(dir.path()).active, FIRST);
    }

    #[test]
    fn going_back_from_a_new_profiles_setup() {
        let dir = tempfile::tempdir().unwrap();
        let mut profiles = Profiles::load(dir.path());
        assert!(profiles.setup_back().is_none(), "one profile: nowhere to go");
        let work = profiles.add(dir.path(), "Work").unwrap();
        profiles.begin_setup(&work.id).unwrap();
        profiles.set_active(&work.id).unwrap();
        profiles.save(dir.path()).unwrap();
        // The way back survives a restart.
        let mut profiles = Profiles::load(dir.path());
        assert_eq!(profiles.setup_back().map(|profile| profile.id.as_str()), Some(FIRST));
        let cancelled = profiles.cancel_setup(dir.path(), false).unwrap();
        assert_eq!(cancelled, CancelSetup { open: FIRST.into(), removed: Some(work.id.clone()) });
        assert_eq!((profiles.active.as_str(), profiles.list.len(), profiles.setup.clone()), (FIRST, 1, None));
        assert!(!Profiles::folder(dir.path(), &work.id).exists());

        // A vault made during the setup keeps the profile.
        let home = profiles.add(dir.path(), "Home").unwrap();
        profiles.begin_setup(&home.id).unwrap();
        profiles.set_active(&home.id).unwrap();
        assert!(profiles.set_vault_id(&home.id, Some("bb".into())));
        assert!(profiles.setup.is_none());
        let kept = profiles.cancel_setup(dir.path(), true).unwrap();
        assert_eq!(kept, CancelSetup { open: FIRST.into(), removed: None });

        // Recorded but the vault is there (the app saw it): kept too; never the first profile.
        profiles.set_active(&home.id).unwrap();
        profiles.setup = Some(SetupReturn { added: home.id.clone(), back: FIRST.into() });
        assert_eq!(profiles.cancel_setup(dir.path(), true).unwrap().removed, None);
        profiles.setup = Some(SetupReturn { added: FIRST.into(), back: home.id.clone() });
        assert_eq!(profiles.cancel_setup(dir.path(), false).unwrap(), CancelSetup { open: home.id.clone(), removed: None });
    }

    #[test]
    fn files_without_a_setup_still_load() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), r#"{"active":"default","list":[{"id":"default","name":"Me","color":1,"created_at":0}]}"#).unwrap();
        let profiles = Profiles::load(dir.path());
        assert_eq!(profiles.setup, None);
        profiles.save(dir.path()).unwrap();
        assert!(!std::fs::read_to_string(dir.path().join(FILE)).unwrap().contains("setup"));
    }
}
