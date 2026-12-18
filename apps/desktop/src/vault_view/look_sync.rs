//! The look (accent and background, a custom picture too) as sync rounds reach it on the
//! desktop. What goes up and what is taken over is decided in `keycove_sync`; this is where the
//! settings and the pictures are.

use super::VaultView;
use super::appearance::{read_picture, store_picture};
use super::cloud_sync::ViewLink;
use crate::theme::{self, Wallpaper};
use gpui::Context;
use keycove_sync::Look;
use keycove_sync::engine::LocalLook;

/// The view's look settings and the pictures folder, for a round in the background.
pub(super) struct ViewLook(pub(super) ViewLink);

impl LocalLook for ViewLook {
    fn current(&mut self) -> Option<Look> {
        self.0
            .call(|view, _| {
                let settings = &view.settings;
                settings.sync_look.then(|| Look {
                    accent: settings.accent.clone(),
                    wallpaper: settings.backdrop.clone(),
                    changed_at: settings.look_changed_at,
                    picture_sha256: None,
                    picture_blur: Some(settings.picture_blur),
                    picture_dim: Some(settings.picture_dim),
                    hidden_kinds: Some(settings.hidden_nav.clone()),
                })
            })
            .flatten()
    }

    fn picture(&mut self, name: &str) -> Option<Vec<u8>> {
        read_picture(name)
    }

    fn save_picture(&mut self, name: &str, bytes: &[u8]) -> bool {
        store_picture(name, bytes).is_ok()
    }

    fn adopt(&mut self, look: &Look, picture_ready: bool) {
        let look = look.clone();
        self.0.call(move |view, cx| view.adopt_look(&look, picture_ready, cx));
    }

    fn mark_changed(&mut self, at: i64) {
        self.0.call(move |view, cx| view.set_setting(cx, |settings| settings.look_changed_at = at));
    }
}

impl VaultView {
    /// Takes over the vault's look from another device. Without its picture a custom background
    /// stays as it is here; the accent comes over either way.
    fn adopt_look(&mut self, look: &Look, picture_ready: bool, cx: &mut Context<Self>) {
        // Ids this build doesn't know fall back like the settings do.
        let accent = theme::ACCENTS
            .iter()
            .find(|(id, _)| *id == look.accent)
            .map_or(theme::ACCENTS[0].0, |(id, _)| *id);
        let backdrop = match Wallpaper::from_id(&look.wallpaper) {
            Wallpaper::Custom(_) if !picture_ready => None,
            wallpaper => Some(wallpaper.id()),
        };
        theme::set_accent(accent);
        if let Some(id) = &backdrop {
            theme::set_backdrop(id);
        }
        let changed_at = look.changed_at;
        let (blur, dim) = (look.picture_blur, look.picture_dim);
        let hidden_kinds = look.hidden_kinds.clone();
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
            // The technical kinds hidden elsewhere (missing from older devices: keep ours).
            if let Some(hidden) = hidden_kinds {
                settings.hidden_nav = hidden;
            }
            settings.look_changed_at = changed_at;
        });
        theme::set_picture_look(self.settings.picture_blur, self.settings.picture_dim);
        theme::apply_component_theme(cx);
        cx.refresh_windows();
    }
}
