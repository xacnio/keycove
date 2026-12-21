// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Profiles: separate vaults on one device, each with its own password, items, sync and look.
//! The first profile is the data folder itself; others live in `profiles/<id>/`.

use keycove_i18n::t;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Errors as user-facing text.
pub type Result<T> = std::result::Result<T, String>;

fn io(error: std::io::Error) -> String {
    error.to_string()
}

fn missing() -> String {
    t("Profile not found").to_owned()
}

/// The first profile's id: its files are the data folder's own.
pub const FIRST: &str = "default";

pub const FILE: &str = "profiles.json";

pub const FOLDER: &str = "profiles";

pub const MAX: usize = 10;

/// Badge colours (0xRRGGBB), the desktop's accents.
pub const COLORS: [u32; 8] = [0x7C5CFF, 0x3B82F6, 0x10B981, 0xF59E0B, 0xEF4444, 0xEC4899, 0x06B6D4, 0x84CC16];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// [`FIRST`], or 32 lowercase hex characters.
    pub id: String,
    pub name: String,
    /// 0xRRGGBB, one of [`COLORS`].
    pub color: u32,
    /// Hex vault id once known, so sync can tell this device's profiles from strangers'.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_id: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profiles {
    pub active: String,
    pub list: Vec<Profile>,
    /// Profile in first-run setup and the one it was added from. Persisted to survive a restart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<SetupReturn>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupReturn {
    pub added: String,
    pub back: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CancelSetup {
    /// The profile now active: open it.
    pub open: String,
    /// The just-added empty profile, removed with its folder. Drop its per-profile secrets too.
    pub removed: Option<String>,
}

impl Profiles {
    /// Just the first profile when the list is missing or unreadable.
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

    /// Writes the whole list through a temporary file.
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

    /// More than the first profile (apps show the switcher only then).
    pub fn several(&self) -> bool {
        self.list.len() > 1
    }

    /// `id`'s folder under the data folder `root`. Not created here.
    pub fn folder(root: &Path, id: &str) -> PathBuf {
        if id == FIRST {
            root.to_path_buf()
        } else {
            root.join(FOLDER).join(id)
        }
    }

    /// Adds `name` (trimmed, non-empty, unique ignoring case) and makes its folder. Not made active.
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

    /// Records `id`'s vault id. A vault for the profile in setup ends the setup.
    /// Returns whether anything changed (save then).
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

    /// Marks `added` as in setup, coming from the active profile. Call before switching to it.
    pub fn begin_setup(&mut self, added: &str) -> Result<()> {
        if self.get(added).is_none() || added == self.active {
            return Err(missing());
        }
        self.setup = Some(SetupReturn { added: added.to_owned(), back: self.active.clone() });
        Ok(())
    }

    /// Where setup can go back to: the profile it was added from, else the first other one.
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

    /// Leaves setup for [`Self::setup_back`]. The left profile and its folder go if it was added
    /// for this setup, is not the first and has no vault. Lock the vault and let sync finish first.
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

    pub fn set_active(&mut self, id: &str) -> Result<()> {
        if self.get(id).is_none() {
            return Err(missing());
        }
        self.active = id.to_owned();
        Ok(())
    }

    /// Removes a profile and its folder. Not the active one, nor the first (reset that instead).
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

    /// Vault ids of the other profiles, which `id`'s sync keeps alongside.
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
