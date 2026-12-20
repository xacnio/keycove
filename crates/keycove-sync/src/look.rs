//! The vault's look (accent and background, a custom picture too), shared by its devices.
//!
//! The provider holds one look file and one picture file per vault (see `names`), each sealed by
//! the vault key (`keycove_core::vault::shared`). Whichever side changed the look last, by
//! `changed_at`, wins, except that a device joining the vault takes the look its devices already
//! share. The picture goes up before the look that names it, so a device that sees the look can
//! always find its picture.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The largest picture taken from another device.
pub const MAX_PICTURE: u64 = keycove_core::look::MAX_PICTURE;
/// The accent a fresh install starts with.
const DEFAULT_ACCENT: &str = keycove_core::look::DEFAULT_ACCENT;
/// The background a fresh install starts with: Violet now, Aurora before it.
const DEFAULT_BACKDROPS: [&str; 2] = ["violet", "aurora"];
const CUSTOM: &str = "custom:";

/// The look file's JSON, the same on every platform.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Look {
    /// An accent id: "indigo", "rose"…
    pub accent: String,
    /// As the settings keep it: "violet", "photo:nebula", "custom:<file name>".
    pub wallpaper: String,
    /// Unix ms of the change; 0 for a look never changed since its install.
    pub changed_at: i64,
    /// Lowercase hex SHA-256 of the custom picture's bytes; only for a custom wallpaper.
    #[serde(default)]
    pub picture_sha256: Option<String>,
    /// How much a picture is blurred and darkened, in percent. Missing from files written
    /// before they synced: the device keeps its own then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture_blur: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture_dim: Option<u8>,
    /// Item kinds the person hid from the category/sidebar lists and the add menu (ids like
    /// "server", "ssh_key"): the technical kinds, hidden by default so most people never see
    /// them. `None` = never set (missing from files written before this synced); the device
    /// keeps its own then. The items stay in All and in search.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden_kinds: Option<Vec<String>>,
    /// Sites (registrable domains, like "bank.example") where the person never wants to be
    /// offered to save a login. `None` = never set (missing from files written before this
    /// synced); the device keeps its own then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub never_save: Option<Vec<String>>,
}

impl Look {
    pub fn parse(bytes: &[u8]) -> Option<Look> {
        serde_json::from_slice(bytes).ok()
    }

    pub fn to_json(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// The look a fresh install starts with.
    pub fn is_default(&self) -> bool {
        self.accent == DEFAULT_ACCENT && DEFAULT_BACKDROPS.contains(&self.wallpaper.as_str())
    }

    /// The custom picture's file name, if the background is one (and the name is safe).
    pub fn custom_picture(&self) -> Option<&str> {
        self.wallpaper.strip_prefix(CUSTOM).filter(|name| is_plain_file_name(name))
    }
}

/// A file name without a path in it.
fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\', ':']) && name != "." && name != ".."
}

/// The look to keep here when taking over `remote`, another device's, given this device's
/// `current` one (what `LocalLook::adopt` stores). Ids this build doesn't know fall back as the
/// settings read them (an unknown accent to the first, an unknown background to the default
/// clouds), as the desktop always did; the phones used to keep the raw id. Without its picture
/// here (`picture_ready` false) a custom background stays as it is on this device. Fields the
/// file doesn't carry (from before they synced) keep this device's; blur and dim are capped at
/// 100. `changed_at` is the remote's, so the look doesn't go straight back up.
pub fn accept_remote(remote: &Look, current: &Look, picture_ready: bool) -> Look {
    use keycove_core::look::{Wallpaper, known_accent, parse_wallpaper};
    let wallpaper = match parse_wallpaper(&remote.wallpaper) {
        Wallpaper::Custom(_) if !picture_ready => current.wallpaper.clone(),
        wallpaper => wallpaper.id(),
    };
    Look {
        accent: known_accent(&remote.accent).to_owned(),
        wallpaper,
        changed_at: remote.changed_at,
        picture_sha256: remote.picture_sha256.clone(),
        picture_blur: remote.picture_blur.or(current.picture_blur).map(|blur| blur.min(100)),
        picture_dim: remote.picture_dim.or(current.picture_dim).map(|dim| dim.min(100)),
        hidden_kinds: remote.hidden_kinds.clone().or_else(|| current.hidden_kinds.clone()),
        never_save: remote.never_save.clone().or_else(|| current.never_save.clone()),
    }
}

/// What a round does with the look.
#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    /// The cloud's look is newer: take it over here.
    Adopt,
    /// This device's look is newer, or the cloud has none: put it up.
    Upload,
    Nothing,
}

/// Newest change wins, between this device's look and the one in the cloud.
pub fn decide(local: &Look, remote: Option<&Look>) -> Decision {
    let Some(remote) = remote else {
        return Decision::Upload;
    };
    if remote.changed_at > local.changed_at {
        Decision::Adopt
    } else if local.changed_at > remote.changed_at {
        Decision::Upload
    } else if local.changed_at == 0 && remote.is_default() && !local.is_default() {
        // Neither side changed its look since the look started syncing: one somebody chose beats
        // the one a fresh install starts with.
        Decision::Upload
    } else {
        Decision::Nothing
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn look(accent: &str, wallpaper: &str, changed_at: i64) -> Look {
        Look { accent: accent.into(), wallpaper: wallpaper.into(), changed_at, picture_sha256: None, picture_blur: None, picture_dim: None, hidden_kinds: None, never_save: None }
    }

    #[test]
    fn reads_and_writes_the_shared_json() {
        let parsed = Look::parse(
            br#"{"accent":"indigo","wallpaper":"custom:background-1.jpg","changed_at":1734300000000,"picture_sha256":"ab01"}"#,
        )
        .unwrap();
        assert_eq!(parsed.accent, "indigo");
        assert_eq!(parsed.custom_picture(), Some("background-1.jpg"));
        assert_eq!(parsed.changed_at, 1_734_300_000_000);
        assert_eq!(parsed.picture_sha256.as_deref(), Some("ab01"));
        assert_eq!(Look::parse(&parsed.to_json()).unwrap(), parsed);

        let plain = look("indigo", "photo:nebula", 5);
        let json: serde_json::Value = serde_json::from_slice(&plain.to_json()).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"accent": "indigo", "wallpaper": "photo:nebula", "changed_at": 5, "picture_sha256": null})
        );
        // Without the hash, and with fields a newer app adds.
        let older = Look::parse(br#"{"accent":"x","wallpaper":"aurora","changed_at":1,"extra":true}"#).unwrap();
        assert_eq!(older.picture_sha256, None);
        assert!(Look::parse(br#"{"accent":"x"}"#).is_none());
        assert!(Look::parse(b"not json").is_none());
    }

    #[test]
    fn the_never_save_sites_ride_along_only_when_set() {
        let unset = look("indigo", "violet", 1);
        assert!(!String::from_utf8(unset.to_json()).unwrap().contains("never_save"));
        let set = Look { never_save: Some(vec!["bank.example".into()]), ..unset };
        let back = Look::parse(&set.to_json()).unwrap();
        assert_eq!(back.never_save.as_deref(), Some(&["bank.example".to_owned()][..]));
        // Files from before it synced leave this device's list alone.
        let older = Look::parse(br#"{"accent":"x","wallpaper":"aurora","changed_at":1}"#).unwrap();
        assert_eq!(older.never_save, None);
    }

    #[test]
    fn unsafe_picture_names_are_not_pictures() {
        assert_eq!(look("a", "custom:../evil.jpg", 1).custom_picture(), None);
        assert_eq!(look("a", "custom:C:\\x.jpg", 1).custom_picture(), None);
        assert_eq!(look("a", "custom:", 1).custom_picture(), None);
        assert_eq!(look("a", "photo:nebula", 1).custom_picture(), None);
    }

    #[test]
    fn the_newer_look_wins() {
        let default = |at| look(DEFAULT_ACCENT, "violet", at);
        let chosen = |at| look("rose", "photo:dusk", at);
        assert_eq!(decide(&chosen(5), None), Decision::Upload);
        assert_eq!(decide(&default(0), None), Decision::Upload);
        assert_eq!(decide(&chosen(5), Some(&default(9))), Decision::Adopt);
        assert_eq!(decide(&default(9), Some(&chosen(5))), Decision::Upload);
        assert_eq!(decide(&chosen(5), Some(&chosen(5))), Decision::Nothing);
        assert_eq!(decide(&default(0), Some(&default(0))), Decision::Nothing);
        // Never changed on either side: a chosen look beats the default one, not another chosen one.
        assert_eq!(decide(&chosen(0), Some(&default(0))), Decision::Upload);
        assert_eq!(decide(&default(0), Some(&chosen(0))), Decision::Nothing);
        assert_eq!(decide(&chosen(0), Some(&look("blue", "ocean", 0))), Decision::Nothing);
        // A device from before Violet still has Aurora as its untouched default.
        let old_default = look(DEFAULT_ACCENT, "aurora", 0);
        assert_eq!(decide(&default(0), Some(&old_default)), Decision::Nothing);
    }

    #[test]
    fn takes_another_devices_look_as_the_desktop_did() {
        let here = Look {
            picture_blur: Some(10),
            picture_dim: Some(40),
            hidden_kinds: Some(vec!["server".into()]),
            ..look("blue", "custom:background-1.jpg", 5)
        };
        // Known ids come over; what the file lacks stays.
        let taken = accept_remote(&look("pink", "photo:dusk", 9), &here, true);
        assert_eq!((taken.accent.as_str(), taken.wallpaper.as_str(), taken.changed_at), ("pink", "photo:dusk", 9));
        assert_eq!((taken.picture_blur, taken.picture_dim), (Some(10), Some(40)));
        assert_eq!(taken.hidden_kinds, here.hidden_kinds);
        // Ids from a newer app fall back like the settings read them.
        let newer = accept_remote(&look("rose", "photo:mars", 9), &here, true);
        assert_eq!((newer.accent.as_str(), newer.wallpaper.as_str()), ("indigo", "violet"));
        assert_eq!(accept_remote(&look("red", "custom:../x", 9), &here, true).wallpaper, "violet");
        // Without its picture the background here stays; the rest comes over.
        let waiting = accept_remote(&look("red", "custom:background-2.jpg", 9), &here, false);
        assert_eq!((waiting.accent.as_str(), waiting.wallpaper.as_str()), ("red", "custom:background-1.jpg"));
        assert_eq!(accept_remote(&look("red", "custom:background-2.jpg", 9), &here, true).wallpaper, "custom:background-2.jpg");
        // A pre-picture look (clouds) is taken whether or not a picture is ready.
        assert_eq!(accept_remote(&look("red", "ocean", 9), &here, false).wallpaper, "ocean");
        // Synced values are kept in range, and win over this device's.
        let set = Look { picture_blur: Some(250), picture_dim: Some(0), hidden_kinds: Some(Vec::new()), ..look("red", "ocean", 9) };
        let taken = accept_remote(&set, &here, true);
        assert_eq!((taken.picture_blur, taken.picture_dim), (Some(100), Some(0)));
        assert_eq!(taken.hidden_kinds, Some(Vec::new()));
    }

    #[test]
    fn hashes_in_lowercase_hex() {
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
