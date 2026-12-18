//! How hard the master password is to guess, set in the settings: the cost of the key derivation
//! (Argon2id) that turns the password into the key to the vault.
//!
//! A costlier setting makes every guess of an attacker who has the vault file cost more, and every
//! unlock of yours take longer. The setting lives in the vault's header, so every device that
//! unlocks the vault derives with it.

use super::VaultView;
use super::settings_page::section;
use crate::theme::{self, DANGER, DIM, SUCCESS, primary_button};
use gpui::prelude::*;
use gpui::{AnyElement, Context, SharedString, div, rgb};
use crate::theme::px;
use keycove_crypto::KdfParams;
use keycove_i18n::{t, tr};

/// The levels offered, from the cheapest.
const LEVELS: [KdfParams; 3] = [KdfParams::RECOMMENDED, KdfParams::STRONG, KdfParams::MAX_COST];

fn name(level: usize) -> &'static str {
    match level {
        0 => t("Standard"),
        1 => t("Strong"),
        _ => t("Maximum"),
    }
}

fn about(level: usize) -> &'static str {
    match level {
        0 => t("128 MiB of memory for every guess — the default. Quick to unlock, and works on every phone."),
        1 => t("256 MiB a guess: twice the memory an attacker must buy to go fast. A little slower to unlock; older phones may run short of memory."),
        _ => t("512 MiB a guess: costly to attack in bulk. Many phones can’t spare this — pick it only if every device that unlocks this vault is a recent computer."),
    }
}

/// The level whose settings are `kdf`, if it is one of them.
fn level_of(kdf: KdfParams) -> Option<usize> {
    LEVELS.iter().position(|level| *level == kdf)
}

fn describe(kdf: KdfParams) -> String {
    tr!("{memory} MiB of memory, {passes} passes", memory = kdf.memory_kib / 1024, passes = kdf.iterations)
}

impl VaultView {
    pub(super) fn apply_strength(&mut self, cx: &mut Context<Self>) {
        let page = &self.settings_page;
        if page.strength_password.read(cx).is_empty() {
            return;
        }
        let Some(secret_key) = crate::store::load_secret_key() else {
            self.settings_page.strength_message = Some((t("Secret Key not found on this device.").into(), false));
            cx.notify();
            return;
        };
        let typed = self.settings_page.strength_password.update(cx, |field, _| field.take_typed());
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        let level = self.settings_page.strength_level.unwrap_or_else(|| level_of(vault.header().kdf).unwrap_or(0));
        let kdf = LEVELS[level.min(LEVELS.len() - 1)];
        let started = std::time::Instant::now();
        let result = match typed.verify(vault, &secret_key) {
            Ok(true) => vault.rewrap(&typed.text, &secret_key, kdf).map(|()| true),
            other => other,
        };
        let seconds = started.elapsed().as_secs_f32();
        self.settings_page.strength_message = Some(match result {
            Ok(true) => (
                tr!("Done. The new setting reaches your other devices when they sync. (This took {seconds} s.)", seconds = format!("{seconds:.1}")).into(),
                true,
            ),
            Ok(false) => (t("Incorrect master password.").into(), false),
            Err(error) => (tr!("Couldn’t change it: {error}", error).into(), false),
        });
        cx.notify();
    }

    pub(super) fn render_strength(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let vault = self.vault.as_ref()?;
        let current = vault.header().kdf;
        let page = &self.settings_page;
        let chosen = page.strength_level.unwrap_or_else(|| level_of(current).unwrap_or(0));
        let changes = level_of(current) != Some(chosen);
        let levels = (0..LEVELS.len()).map(|level| {
            theme::choice(SharedString::from(format!("strength-{level}")), level == chosen)
                .child(name(level))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings_page.strength_level = Some(level);
                    this.settings_page.strength_message = None;
                    cx.notify();
                }))
        });
        Some(section(
            "Key",
            t("Password strength"),
            t("Makes every guess at your master password cost an attacker more, if they ever get a copy of your vault file. Your items aren’t re-encrypted."),
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .max_w(px(480.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(DIM))
                        .child(tr!("Now: {setting}", setting = describe(current))),
                )
                .child(div().flex().gap(px(8.)).children(levels))
                .child(div().text_size(px(12.)).text_color(rgb(DIM)).child(about(chosen)))
                .when(changes, |body| {
                    body.child(div().w_full().flex().child(page.strength_password.clone()))
                        .children(page.strength_message.as_ref().map(|(message, good)| {
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(if *good { SUCCESS } else { DANGER }))
                                .child(message.clone())
                        }))
                        .child(
                            div().flex().child(
                                primary_button("strength-apply", t("Apply"))
                                    .on_click(cx.listener(|this, _, _, cx| this.apply_strength(cx))),
                            ),
                        )
                })
                .when(!changes, |body| {
                    body.children(page.strength_message.as_ref().map(|(message, good)| {
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(if *good { SUCCESS } else { DANGER }))
                            .child(message.clone())
                    }))
                })
                .into_any_element(),
        ))
    }
}
