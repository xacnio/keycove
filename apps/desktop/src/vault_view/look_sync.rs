// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Desktop side of look sync (accent, background, custom picture). Policy is in `keycove_sync`.

use super::VaultView;
use super::appearance::{read_picture, store_picture};
use super::cloud_sync::ViewLink;
use crate::theme;
use gpui::Context;
use keycove_sync::Look;
use keycove_sync::engine::LocalLook;

/// View settings, profile folder (for pictures) and profile name and colour (the vault's label).
pub(super) struct ViewLook(pub(super) ViewLink, pub(super) std::path::PathBuf, pub(super) Option<(String, Option<u32>)>);

impl LocalLook for ViewLook {
    fn current(&mut self) -> Option<Look> {
        self.0.call(|view, _| view.settings.sync_look.then(|| view.look())).flatten()
    }

    fn picture(&mut self, name: &str) -> Option<Vec<u8>> {
        read_picture(&self.1, name)
    }

    fn save_picture(&mut self, name: &str, bytes: &[u8]) -> bool {
        store_picture(&self.1, name, bytes).is_ok()
    }

    fn adopt(&mut self, look: &Look, picture_ready: bool) {
        let look = look.clone();
        self.0.call(move |view, cx| view.adopt_look(&look, picture_ready, cx));
    }

    fn mark_changed(&mut self, at: i64) {
        self.0.call(move |view, cx| view.set_setting(cx, |settings| settings.look_changed_at = at));
    }

    fn profile_label(&mut self) -> Option<(String, Option<u32>)> {
        self.2.clone()
    }
}

/// Active profile's name and colour for the vault's label (masked by the sync).
pub(super) fn profile_label() -> Option<(String, Option<u32>)> {
    let profiles = crate::store::profiles();
    let profile = profiles.active_profile();
    Some((profile.name.clone(), Some(profile.color)))
}

impl VaultView {
    fn look(&self) -> Look {
        let settings = &self.settings;
        Look {
            accent: settings.accent.clone(),
            wallpaper: settings.backdrop.clone(),
            changed_at: settings.look_changed_at,
            picture_sha256: None,
            picture_blur: Some(settings.picture_blur),
            picture_dim: Some(settings.picture_dim),
            hidden_kinds: Some(settings.hidden_nav.clone()),
            // The never-save list lives in the vault (`UnlockedVault::never_save`).
            never_save: None,
        }
    }

    /// Adopts another device's look (`keycove_sync::look::accept_remote` decides). A custom
    /// background stays as is without its picture; the accent always comes over.
    fn adopt_look(&mut self, look: &Look, picture_ready: bool, cx: &mut Context<Self>) {
        let look = keycove_sync::look::accept_remote(look, &self.look(), picture_ready);
        theme::set_accent(&look.accent);
        theme::set_backdrop(&look.wallpaper);
        self.set_setting(cx, |settings| {
            settings.accent = look.accent;
            settings.backdrop = look.wallpaper;
            if let Some(blur) = look.picture_blur {
                settings.picture_blur = blur;
            }
            if let Some(dim) = look.picture_dim {
                settings.picture_dim = dim;
            }
            // `None` from older devices: keep ours.
            if let Some(hidden) = look.hidden_kinds {
                settings.hidden_nav = hidden;
            }
            settings.look_changed_at = look.changed_at;
        });
        theme::set_picture_look(self.settings.picture_blur, self.settings.picture_dim);
        theme::apply_component_theme(cx);
        cx.refresh_windows();
    }
}
