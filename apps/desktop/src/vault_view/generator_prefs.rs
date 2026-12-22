// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Generator history and templates, kept in the vault's synced prefs.

use keycove_i18n::{t, tr};
use super::VaultView;
use crate::generator_view::GeneratorEvent;
use gpui::{Context, Window};
use keycove_core::model::ItemKind;
use keycove_core::SecretString;

impl VaultView {
    pub(super) fn refresh_generator(&mut self, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_ref() else {
            return;
        };
        let (history, hours, templates) = (vault.generator_history(), vault.generator_history_hours(), vault.generator_templates());
        self.generator.update(cx, |generator, cx| generator.show_prefs(history, hours, templates, cx));
    }

    /// Adds a used generated password (copied or saved) to history unless history is off.
    pub(super) fn remember_generated(&mut self, password: Option<&SecretString>, cx: &mut Context<Self>) {
        let (Some(password), Some(vault)) = (password, self.vault.as_mut()) else {
            return;
        };
        if let Ok(true) = vault.remember_generated(password.expose()) {
            self.refresh_generator(cx);
        }
    }

    /// After a save. Not for the protected section's items: the history opens without its password.
    pub(super) fn remember_saved(&mut self, kind: ItemKind, password: Option<&SecretString>, cx: &mut Context<Self>) {
        if self.vault.as_ref().is_some_and(|vault| !vault.section_holds(kind)) {
            self.remember_generated(password, cx);
        }
    }

    pub(super) fn generator_event(&mut self, event: &GeneratorEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let GeneratorEvent::Used(password) = event {
            self.remember_generated(Some(password), cx);
            return;
        }
        // "Try a password" only counts the logins using it.
        if let GeneratorEvent::CountUses(password, run) = event {
            let count = self.vault.as_ref().and_then(|vault| vault.password_use_count(password.expose()).ok());
            if let Some(count) = count {
                let run = *run;
                self.generator.update(cx, |generator, cx| generator.show_use_count(run, count, cx));
            }
            return;
        }
        if let GeneratorEvent::ClipboardCleared = event {
            self.clipboard_cleared(cx);
            return;
        }
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        let result = match event {
            GeneratorEvent::Used(_) | GeneratorEvent::CountUses(..) | GeneratorEvent::ClipboardCleared => return,
            GeneratorEvent::Forget(id) => vault.forget_generated(id).map(drop),
            GeneratorEvent::ClearHistory => vault.clear_generated().map(drop),
            GeneratorEvent::KeepFor(hours) => vault.set_generator_history_hours(*hours).map(drop),
            GeneratorEvent::SaveTemplate(name, rules) => vault.save_generator_template(name, rules).map(drop),
            GeneratorEvent::DeleteTemplate(id) => vault.delete_generator_template(id).map(drop),
        };
        match result {
            Ok(()) if matches!(event, GeneratorEvent::SaveTemplate(..)) => {
                self.generator.update(cx, |generator, cx| generator.template_saved(window, cx));
                self.notify_toast(t("Template saved"), cx);
            }
            Ok(()) => {}
            Err(error) => self.notify_toast(tr!("Couldn’t save: {error}", error), cx),
        }
        self.refresh_generator(cx);
    }
}
