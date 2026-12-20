//! Files: the Files category's items (one picked file each, with its picture shown) and the
//! files added to any other item. Listed under the details, saved out or removed one by one, and
//! added from disk. They are sealed in the vault with the item's key; a saved copy is plain, so
//! the toast says so.

use keycove_i18n::{t, tr};
use super::{VaultView, group};
use crate::theme::{self, DIM, MUTE, icon, icon_button, one_line, px};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, PathPromptOptions, SharedString, Window, div};
use crate::theme::rgb;
use keycove_core::model::{Attachment, ItemKind};
use keycove_core::ItemId;
use keycove_core::vault::files::MAX_FILE_SIZE;

impl VaultView {
    /// The files group, when the item has any (a file item always has one).
    pub(super) fn files_group(&self, id: ItemId, kind: ItemKind, files: &[Attachment], trashed: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        if files.is_empty() && kind != ItemKind::Document {
            return None;
        }
        let mut rows: Vec<AnyElement> = Vec::new();
        // Each file's name, size and actions first; the shown one's preview right under it.
        for file in files {
            rows.push(self.file_row(file, trashed, cx));
            if self.file_preview.as_ref().is_some_and(|preview| preview.file_id == file.id) {
                rows.extend(self.render_file_preview(cx));
            }
        }
        if !trashed {
            rows.push(
                div()
                    .id("add-file")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(16.))
                    .py(px(10.))
                    .cursor_pointer()
                    .text_size(px(12.5))
                    .text_color(rgb(DIM))
                    .child(icon("Plus", DIM, 13.))
                    .child(t("Add file"))
                    .on_click(cx.listener(move |this, _, window, cx| this.pick_files(id, window, cx)))
                    .into_any_element(),
            );
        }
        Some(group(rows))
    }

    fn file_row(&self, file: &Attachment, trashed: bool, cx: &mut Context<Self>) -> AnyElement {
        let file_id = file.id.clone();
        let removing = self.removing_file.as_deref() == Some(file.id.as_str());
        let mut actions: Vec<AnyElement> = Vec::new();
        if removing {
            actions.push(
                theme::secondary_button(SharedString::from(format!("remove-file-{file_id}")))
                    .h(px(28.))
                    .text_color(rgb(theme::DANGER))
                    .child(t("Remove"))
                    .on_click(cx.listener({
                        let file_id = file_id.clone();
                        move |this, _, _, cx| this.remove_file(&file_id, cx)
                    }))
                    .into_any_element(),
            );
            actions.push(
                icon_button(SharedString::from(format!("keep-file-{file_id}")), "X", DIM)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.removing_file = None;
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        } else {
            if super::file_preview::can_show(&file.name) {
                let shown = self.file_preview.as_ref().is_some_and(|preview| preview.file_id == file.id);
                actions.push(
                    icon_button(SharedString::from(format!("view-file-{file_id}")), if shown { "EyeOff" } else { "Eye" }, DIM)
                        .on_click(cx.listener({
                            let file_id = file_id.clone();
                            move |this, _, window, cx| this.view_file(&file_id, window, cx)
                        }))
                        .into_any_element(),
                );
            }
            actions.push(
                icon_button(SharedString::from(format!("save-file-{file_id}")), "Download", DIM)
                    .on_click(cx.listener({
                        let file_id = file_id.clone();
                        move |this, _, window, cx| this.save_file(&file_id, window, cx)
                    }))
                    .into_any_element(),
            );
            if !trashed {
                actions.push(
                    icon_button(SharedString::from(format!("ask-remove-file-{file_id}")), "Trash", DIM)
                        .on_click(cx.listener({
                            let file_id = file_id.clone();
                            move |this, _, _, cx| {
                                this.removing_file = Some(file_id.clone());
                                cx.notify();
                            }
                        }))
                        .into_any_element(),
                );
            }
        }
        let glyph = if is_image(&file.name) { "Image" } else { "File" };
        let mut about = size_text(file.size);
        if file.added_at > 0 {
            about = format!("{about} · {}", super::relative_time(file.added_at));
        }
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(16.))
            .py(px(10.))
            .child(
                div()
                    .size(px(30.))
                    .flex_shrink_0()
                    .rounded(px(7.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(theme::field())
                    .child(icon(glyph, DIM, 15.)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(one_line(file.name.clone()).text_size(px(13.)).font_weight(FontWeight::MEDIUM))
                    .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(about)),
            )
            .children(actions)
            .into_any_element()
    }

    /// For "New" in the Files category: each picked file becomes an item of its own.
    pub(super) fn pick_new_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(t("Add").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| this.add_file_items(&paths, cx));
        })
        .detach();
    }

    fn add_file_items(&mut self, paths: &[std::path::PathBuf], cx: &mut Context<Self>) {
        let mut last = None;
        let mut added = 0usize;
        let mut failed = None;
        for path in paths {
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            let result = (|| -> Result<ItemId, String> {
                let bytes = read_picked(path)?;
                let vault = self.vault.as_mut().ok_or_else(|| t("Keycove is locked").to_owned())?;
                add_file_item(vault, &file_title(&name), &name, &bytes, None).map_err(|error| error.to_string())
            })();
            match result {
                Ok(id) => {
                    added += 1;
                    last = Some(id);
                }
                Err(error) => failed = Some(format!("{name}: {error}")),
            }
        }
        if let Some(id) = last {
            self.search.update(cx, |_, _| {});
            self.select(Some(id), cx);
        }
        if let Some(error) = failed {
            self.notify_toast(error, cx);
        } else if added > 0 {
            self.notify_toast(tr!("Added {count} {count|file|files}", count = added), cx);
        }
        cx.notify();
    }

    /// Asks for files and seals them into the item.
    pub(super) fn pick_files(&mut self, id: ItemId, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(t("Add").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| this.attach_paths(id, &paths, cx));
        })
        .detach();
    }

    fn attach_paths(&mut self, id: ItemId, paths: &[std::path::PathBuf], cx: &mut Context<Self>) {
        let mut added = 0usize;
        let mut failed = None;
        for path in paths {
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            let result = (|| -> Result<(), String> {
                let bytes = read_picked(path)?;
                let vault = self.vault.as_mut().ok_or_else(|| t("Keycove is locked").to_owned())?;
                vault.attach(id, &name, &bytes).map_err(|error| error.to_string())?;
                Ok(())
            })();
            match result {
                Ok(()) => added += 1,
                Err(error) => failed = Some(format!("{name}: {error}")),
            }
        }
        self.reload_details(id, cx);
        if let Some(error) = failed {
            self.notify_toast(error, cx);
        } else if added > 0 {
            self.notify_toast(tr!("Added {count} {count|file|files}", count = added), cx);
        }
    }

    /// Saves a plain copy where the user picks.
    fn save_file(&mut self, file_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, details)) = self.details.as_ref() else {
            return;
        };
        let id = *id;
        let Some(file) = details.files.iter().find(|file| file.id == file_id) else {
            return;
        };
        let path = cx.prompt_for_new_path(&super::backup_page::documents(), Some(&file.name));
        let file_id = file_id.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let result = this
                    .vault()
                    .file(id, &file_id)
                    .map_err(|error| error.to_string())
                    .and_then(|bytes| crate::store::write_private(&path, bytes.expose()));
                match result {
                    Ok(()) => this.notify_toast(t("Saved an unencrypted copy to a file · Delete it when you’re done"), cx),
                    Err(error) => this.notify_toast(tr!("Couldn’t save: {error}", error), cx),
                }
            });
        })
        .detach();
    }

    fn remove_file(&mut self, file_id: &str, cx: &mut Context<Self>) {
        self.removing_file = None;
        let Some((id, _)) = self.details.as_ref() else {
            return;
        };
        let id = *id;
        let result = match self.vault.as_mut() {
            Some(vault) => vault.detach(id, file_id),
            None => return,
        };
        self.reload_details(id, cx);
        match result {
            Ok(()) => self.notify_toast(t("File removed"), cx),
            Err(error) => self.notify_toast(tr!("Couldn’t remove: {error}", error), cx),
        }
    }

    /// Reads the item's details again after its files changed, keeping the rest of the view.
    fn reload_details(&mut self, id: ItemId, cx: &mut Context<Self>) {
        if self.selected == Some(id)
            && let Ok(details) = self.vault().details(id)
        {
            self.details = Some((id, details));
        }
        cx.notify();
    }
}

/// A picked file's bytes, refused before reading when it is too large.
fn read_picked(path: &std::path::Path) -> Result<zeroize::Zeroizing<Vec<u8>>, String> {
    let size = std::fs::metadata(path).map_err(|error| error.to_string())?.len();
    if size > MAX_FILE_SIZE as u64 {
        return Err(keycove_core::Error::FileTooLarge.to_string());
    }
    Ok(zeroize::Zeroizing::new(std::fs::read(path).map_err(|error| error.to_string())?))
}

use keycove_core::vault::files::{file_title, size_text};

/// Makes a file item holding one file; see [`UnlockedVault::add_file_item`].
pub(crate) fn add_file_item(
    vault: &mut keycove_core::vault::UnlockedVault,
    title: &str,
    name: &str,
    bytes: &[u8],
    notes: Option<keycove_core::SecretString>,
) -> keycove_core::Result<ItemId> {
    vault.add_file_item(title, name, bytes, notes)
}

/// For the list's icon only, by the name (`keycove_core::files::kind_of`).
fn is_image(name: &str) -> bool {
    keycove_core::files::kind_of(name, &[]) == keycove_core::files::FileKind::Image
}
