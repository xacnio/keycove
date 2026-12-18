//! Backups and leaving: a sealed backup file, and a plain CSV behind the master password.
//!
//! The backup is a sync snapshot written to a file: it opens only with the master password and
//! the Secret Key, on this or any other computer ("Restore from a backup" on the setup screen).

use keycove_i18n::{t, tr};
use super::VaultView;
use super::settings_page::section;
use crate::secure_input::{SecureInput, SecureInputEvent};
use crate::store;
use crate::theme::{self, DANGER, DIM, SUCCESS, WARN, icon, primary_button};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, SharedString, Subscription, Window, div, rgb};
use crate::theme::px;
use std::path::PathBuf;

pub(super) struct State {
    password: Entity<SecureInput>,
    message: Option<(SharedString, bool)>,
}

impl State {
    pub(super) fn new(window: &mut Window, cx: &mut Context<VaultView>) -> (Self, Subscription) {
        let password = cx.new(|cx| SecureInput::new(t("Enter your master password to export"), cx));
        let subscription = cx.subscribe_in(&password, window, |this, _, event, window, cx| match event {
            SecureInputEvent::Submit => this.export_csv(window, cx),
            SecureInputEvent::Changed => {
                this.backup.message = None;
                cx.notify();
            }
        });
        (
            Self {
                password,
                message: None,
            },
            subscription,
        )
    }

    pub(super) fn clear(&mut self, cx: &mut Context<VaultView>) {
        self.password.update(cx, |field, _| field.clear());
        self.message = None;
    }
}

pub(super) fn documents() -> PathBuf {
    dirs::document_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// `YYYY-MM-DD` in UTC, for file names.
fn today() -> String {
    date_of(keycove_core::now_ms())
}

pub(super) fn date_of(ms: i64) -> String {
    // Howard Hinnant's civil-from-days.
    let z = ms.div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

impl VaultView {
    fn save_backup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        let snapshot = match vault.export_snapshot() {
            Ok(snapshot) => snapshot,
            Err(error) => {
                self.backup.message = Some((tr!("Couldn’t prepare backup: {error}", error).into(), false));
                cx.notify();
                return;
            }
        };
        let path = cx.prompt_for_new_path(&documents(), Some(&tr!("Keycove-backup-{date}.kcbackup", date = today())));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let written = store::write_private(&path, &snapshot);
            let _ = this.update(cx, |this, cx| {
                this.backup.message = Some(match written {
                    Ok(()) => (
                        t("Encrypted backup saved. You’ll need your master password and Secret Key to open it.").into(),
                        true,
                    ),
                    Err(error) => (tr!("Couldn’t save: {error}", error).into(), false),
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn export_csv(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.section_state() == keycove_core::vault::SectionState::Locked {
            self.backup.message = Some((t("Unlock the protected section first to include technical items in the file.").into(), false));
            cx.notify();
            return;
        }
        if self.backup.password.read(cx).is_empty() {
            self.backup.message = Some((t("Enter your master password first.").into(), false));
            cx.notify();
            return;
        }
        let Some(secret_key) = store::load_secret_key() else {
            self.backup.message = Some((t("Secret Key not found on this device.").into(), false));
            cx.notify();
            return;
        };
        let typed = self.backup.password.update(cx, |field, _| field.take_typed());
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        match typed.verify(vault, &secret_key) {
            Ok(true) => {}
            Ok(false) => {
                self.backup.message = Some((t("Incorrect master password.").into(), false));
                cx.notify();
                return;
            }
            Err(error) => {
                self.backup.message = Some((error.to_string().into(), false));
                cx.notify();
                return;
            }
        }
        let path = cx.prompt_for_new_path(&documents(), Some(&tr!("Keycove-export-{date}.csv", date = today())));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let Some(vault) = this.vault.as_ref() else {
                    return;
                };
                let result = keycove_core::export::to_csv(vault)
                    .map_err(|error| error.to_string())
                    .and_then(|(csv, count)| {
                        // A byte order mark so Excel reads Turkish letters right.
                        let mut bytes = zeroize::Zeroizing::new(Vec::with_capacity(csv.len() + 3));
                        bytes.extend_from_slice(b"\xEF\xBB\xBF");
                        bytes.extend_from_slice(csv.as_bytes());
                        store::write_private(&path, &bytes).map(|()| count)
                    });
                this.backup.message = Some(match result {
                    Ok(count) => (
                        tr!("Exported {count} {count|item|items}. The file is unencrypted. Delete it when you’re done.", count).into(),
                        true,
                    ),
                    Err(error) => (tr!("Couldn’t export: {error}", error).into(), false),
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_backup(&self, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.backup;
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .child(div().text_size(px(12.5)).child(t("Encrypted backup")))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(DIM))
                                    .child(t("An encrypted copy of your entire vault. Choose “Restore from a backup file” during setup to open it on any computer.")),
                            ),
                    )
                    .child(
                        primary_button("save-backup", t("Back up…"))
                            .flex_none()
                            .on_click(cx.listener(|this, _, window, cx| this.save_backup(window, cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(div().text_size(px(12.5)).child(t("Plaintext CSV")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(11.))
                            .text_color(rgb(WARN))
                            .child(icon("Shield", WARN, 13.))
                            .child(t("Your passwords will be saved as plain text. Use this only when switching to another password manager.")),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .max_w(px(520.))
                            .child(div().flex_1().flex().child(state.password.clone()))
                            .child(
                                theme::secondary_button("export-csv")
                                    .flex_none()
                                    .child(icon("Upload", DIM, 13.))
                                    .child(t("Export…"))
                                    .on_click(cx.listener(|this, _, window, cx| this.export_csv(window, cx))),
                            ),
                    ),
            )
            .children(state.message.as_ref().map(|(message, good)| {
                div()
                    .text_size(px(12.))
                    .text_color(rgb(if *good { SUCCESS } else { DANGER }))
                    .child(message.clone())
            }));
        section(
            "Upload",
            t("Backup and export"),
            t("Keep your vault safe even if you don’t use sync."),
            body.into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::date_of;

    #[test]
    fn dates_from_timestamps() {
        assert_eq!(date_of(0), "1970-01-01");
        assert_eq!(date_of(951868740000), "2000-02-29");
        assert_eq!(date_of(1797292800000), "2026-12-15");
        assert_eq!(date_of(1797292800000 - 1), "2026-12-14");
    }
}
