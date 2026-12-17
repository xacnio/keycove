//! Sharing the look (accent and background, a custom picture too) with the vault's other devices
//! through Google Drive, as part of the sync round trip.
//!
//! Drive holds one look file and one picture file per vault, shared by all devices (see
//! `keycove_core::vault::shared`). Whichever side changed the look last, by `changed_at`, wins:
//! a newer look on Drive is taken over here, a newer one here goes up. The picture goes up before
//! the look that names it, so a device that sees the look can always find its picture.

use super::VaultView;
use super::appearance::{MAX_PICTURE, read_picture, store_picture};
use crate::cloud;
use crate::theme::{self, Backdrop, Wallpaper};
use gpui::{AsyncApp, Context, WeakEntity};
use keycove_core::vault::shared;
use keycove_drive::{Drive, RemoteFile};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The look file's JSON, the same on every platform.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Look {
    /// An id from `theme::ACCENTS`.
    pub accent: String,
    /// As the settings keep it: "aurora", "photo:nebula", "custom:<file name>".
    pub wallpaper: String,
    /// Unix ms of the change.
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
}

impl Look {
    pub(super) fn parse(bytes: &[u8]) -> Option<Look> {
        serde_json::from_slice(bytes).ok()
    }

    pub(super) fn to_json(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// The look a fresh install starts with: Violet now, Aurora before it.
    fn is_default(&self) -> bool {
        self.accent == theme::ACCENTS[0].0 && [Backdrop::Violet.id(), Backdrop::Aurora.id()].contains(&self.wallpaper.as_str())
    }

    /// The custom picture's file name, if the background is one (and the name is safe).
    fn custom_picture(&self) -> Option<String> {
        match Wallpaper::from_id(&self.wallpaper) {
            Wallpaper::Custom(name) => Some(name),
            _ => None,
        }
    }
}

/// What a round does with the look.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Decision {
    /// Drive's look is newer: take it over here.
    Adopt,
    /// This device's look is newer, or Drive has none: put it up.
    Upload,
    Nothing,
}

pub(super) fn decide(local: &Look, remote: Option<&Look>) -> Decision {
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

pub(super) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The look part of a round, worked out on the main thread and carried out after the snapshots.
pub(super) enum Plan {
    Nothing,
    Adopt {
        look: Look,
        /// The picture file on Drive, for a custom background.
        picture: Option<String>,
    },
    Upload {
        /// This device's look; the picture's hash is filled in once it is read.
        look: Look,
        existing: Option<String>,
        picture: Option<RemoteFile>,
        /// The hash Drive's look names, to skip a picture that is already up.
        remote_sha: Option<String>,
    },
}

impl VaultView {
    /// Reads what the listing found about the look and decides what to do with it.
    pub(super) fn plan_look(
        &mut self,
        file: Option<RemoteFile>,
        picture: Option<RemoteFile>,
        bytes: Option<Vec<u8>>,
        cx: &mut Context<Self>,
    ) -> Plan {
        if !self.settings.sync_look {
            return Plan::Nothing;
        }
        let Some(vault) = self.vault.as_ref() else {
            return Plan::Nothing;
        };
        match (&file, bytes) {
            (Some(file), Some(bytes)) => {
                // Seen whatever it holds: a file this device can't read is replaced, not fetched
                // again and again.
                self.cloud.look_remote = vault
                    .open_shared(shared::LOOK, &bytes)
                    .ok()
                    .and_then(|plain| Look::parse(plain.expose()));
                self.cloud.seen.insert(file.id.clone(), file.modified.clone());
            }
            (None, _) => self.cloud.look_remote = None,
            // Unchanged since the last look: the one kept from then holds.
            (Some(_), None) => {}
        }
        let remote = self.cloud.look_remote.clone();
        let mut local = Look {
            accent: self.settings.accent.clone(),
            wallpaper: self.settings.backdrop.clone(),
            changed_at: self.settings.look_changed_at,
            picture_sha256: None,
            picture_blur: Some(self.settings.picture_blur),
            picture_dim: Some(self.settings.picture_dim),
        };
        match decide(&local, remote.as_ref()) {
            Decision::Nothing => {
                self.cloud.look_synced_at = Some(local.changed_at);
                Plan::Nothing
            }
            Decision::Adopt => Plan::Adopt {
                look: remote.unwrap_or_else(|| local.clone()),
                picture: picture.map(|file| file.id),
            },
            Decision::Upload => {
                if local.changed_at == 0 && !local.is_default() {
                    // A look chosen before syncing it existed: from now on it counts as changed.
                    let now = keycove_core::now_ms();
                    local.changed_at = now;
                    self.set_setting(cx, |settings| settings.look_changed_at = now);
                }
                Plan::Upload {
                    look: local,
                    existing: file.map(|file| file.id),
                    picture,
                    remote_sha: remote.and_then(|remote| remote.picture_sha256),
                }
            }
        }
    }

    /// Takes over a look from another device, unless the look changed here meanwhile. Without
    /// its picture a custom background stays as it is here; the accent comes over either way.
    fn adopt_look(&mut self, look: &Look, picture_ready: bool, cx: &mut Context<Self>) {
        if !self.settings.sync_look || self.settings.look_changed_at >= look.changed_at {
            return;
        }
        // Ids this build doesn't know fall back like the settings do.
        let accent = theme::ACCENTS
            .iter()
            .find(|(id, _)| *id == look.accent)
            .map_or(theme::ACCENTS[0].0, |(id, _)| *id);
        let wallpaper = Wallpaper::from_id(&look.wallpaper);
        let backdrop = match wallpaper {
            Wallpaper::Custom(_) if !picture_ready => None,
            wallpaper => Some(wallpaper.id()),
        };
        theme::set_accent(accent);
        if let Some(id) = &backdrop {
            theme::set_backdrop(id);
        }
        let changed_at = look.changed_at;
        let (blur, dim) = (look.picture_blur, look.picture_dim);
        self.set_setting(cx, |settings| {
            settings.accent = accent.to_owned();
            if let Some(id) = backdrop {
                settings.backdrop = id;
            }
            if let Some(blur) = blur {
                settings.picture_blur = blur.min(100);
            }
            if let Some(dim) = dim {
                settings.picture_dim = dim.min(100);
            }
            settings.look_changed_at = changed_at;
        });
        theme::set_picture_look(self.settings.picture_blur, self.settings.picture_dim);
        self.cloud.look_synced_at = Some(changed_at);
        theme::apply_component_theme(cx);
        cx.refresh_windows();
    }
}

/// Carries out a [`Plan`]: network and file work in the background, the vault key here.
pub(super) async fn run(
    this: WeakEntity<VaultView>,
    cx: &mut AsyncApp,
    mut drive: Drive,
    plan: Plan,
) -> (Drive, Option<keycove_drive::Error>) {
    match plan {
        Plan::Nothing => (drive, None),
        Plan::Adopt { look, picture } => {
            let mut ready = true;
            if let Some(name) = look.custom_picture() {
                let expected = look.picture_sha256.clone();
                let have = {
                    let name = name.clone();
                    cx.background_executor()
                        .spawn(async move { read_picture(&name).map(|bytes| sha256_hex(&bytes)) })
                        .await
                };
                ready = match (have, expected, picture) {
                    (Some(have), Some(expected), _) if have == expected => true,
                    // Nothing to check against: the picture of that name here will do.
                    (Some(_), None, _) => true,
                    (_, Some(expected), Some(id)) => {
                        let (back, result) = cx
                            .background_executor()
                            .spawn(async move {
                                let result = drive.download(&id);
                                (drive, result)
                            })
                            .await;
                        drive = back;
                        let sealed = match result {
                            Ok(sealed) => sealed,
                            Err(error) => return (drive, Some(error)),
                        };
                        let plain = this.update(cx, |this, _| {
                            let vault = this.vault.as_ref()?;
                            let plain = vault.open_shared(shared::PICTURE, &sealed).ok()?;
                            Some(plain.expose().to_vec())
                        });
                        match plain {
                            Ok(Some(bytes)) => cx
                                .background_executor()
                                .spawn(async move {
                                    bytes.len() as u64 <= MAX_PICTURE
                                        && sha256_hex(&bytes) == expected
                                        && store_picture(&name, &bytes).is_ok()
                                })
                                .await,
                            _ => false,
                        }
                    }
                    _ => false,
                };
            }
            let _ = this.update(cx, |this, cx| this.adopt_look(&look, ready, cx));
            (drive, None)
        }
        Plan::Upload { mut look, existing, picture, remote_sha } => {
            let mut picture_bytes = None;
            if let Some(name) = look.custom_picture() {
                let read = cx
                    .background_executor()
                    .spawn(async move {
                        read_picture(&name).map(|bytes| {
                            let sha = sha256_hex(&bytes);
                            (bytes, sha)
                        })
                    })
                    .await;
                if let Some((bytes, sha)) = read {
                    if picture.is_none() || remote_sha.as_deref() != Some(sha.as_str()) {
                        picture_bytes = Some(bytes);
                    }
                    look.picture_sha256 = Some(sha);
                }
            }
            let sealed = this.update(cx, |this, _| {
                let vault = this.vault.as_ref()?;
                let picture = match &picture_bytes {
                    Some(bytes) => Some(vault.seal_shared(shared::PICTURE, bytes).ok()?),
                    None => None,
                };
                let sealed = vault.seal_shared(shared::LOOK, &look.to_json()).ok()?;
                Some((vault.header().vault_id, picture, sealed))
            });
            drop(picture_bytes);
            let Ok(Some((vault_id, sealed_picture, sealed_look))) = sealed else {
                return (drive, None);
            };
            let picture_id = picture.map(|file| file.id);
            let (back, result) = cx
                .background_executor()
                .spawn(async move {
                    let result = upload(&mut drive, vault_id, picture_id, sealed_picture, existing, sealed_look);
                    (drive, result)
                })
                .await;
            drive = back;
            match result {
                Ok(file) => {
                    let _ = this.update(cx, |this, _| {
                        this.cloud.seen.insert(file.id, file.modified);
                        this.cloud.look_synced_at = Some(look.changed_at);
                        this.cloud.look_remote = Some(look);
                    });
                    (drive, None)
                }
                Err(error) => (drive, Some(error)),
            }
        }
    }
}

/// The picture first, then the look that names it.
fn upload(
    drive: &mut Drive,
    vault: keycove_core::VaultId,
    picture_id: Option<String>,
    picture: Option<Vec<u8>>,
    look_id: Option<String>,
    look: Vec<u8>,
) -> keycove_drive::Result<RemoteFile> {
    if let Some(bytes) = picture {
        drive.upload(&cloud::picture_name(vault), picture_id.as_deref(), &bytes)?;
    }
    drive.upload(&cloud::look_name(vault), look_id.as_deref(), &look)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(accent: &str, wallpaper: &str, changed_at: i64) -> Look {
        Look { accent: accent.into(), wallpaper: wallpaper.into(), changed_at, picture_sha256: None, picture_blur: None, picture_dim: None }
    }

    #[test]
    fn reads_and_writes_the_shared_json() {
        let parsed = Look::parse(
            br#"{"accent":"indigo","wallpaper":"custom:background-1.jpg","changed_at":1734300000000,"picture_sha256":"ab01"}"#,
        )
        .unwrap();
        assert_eq!(parsed.accent, "indigo");
        assert_eq!(parsed.custom_picture().as_deref(), Some("background-1.jpg"));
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
    fn unsafe_picture_names_are_not_pictures() {
        assert_eq!(look("a", "custom:../evil.jpg", 1).custom_picture(), None);
        assert_eq!(look("a", "custom:C:\\x.jpg", 1).custom_picture(), None);
        assert_eq!(look("a", "photo:nebula", 1).custom_picture(), None);
    }

    #[test]
    fn the_newer_look_wins() {
        let default = |at| look(theme::ACCENTS[0].0, Backdrop::Violet.id(), at);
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
        let old_default = look(theme::ACCENTS[0].0, Backdrop::Aurora.id(), 0);
        assert_eq!(decide(&default(0), Some(&old_default)), Decision::Nothing);
    }

    #[test]
    fn hashes_in_lowercase_hex() {
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
