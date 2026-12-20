//! The generator's history and templates: they live in the vault's prefs (synced with it), and
//! the generator page, which has no hold of the vault, asks for changes through its events.

use keycove_i18n::{t, tr};
use super::VaultView;
use crate::generator_view::GeneratorEvent;
use gpui::{Context, Window};
use keycove_core::SecretString;

impl VaultView {
    /// Hands the generator page the vault's history, keeping time and templates as they are now.
    pub(super) fn refresh_generator(&mut self, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_ref() else {
            return;
        };
        let (history, hours, templates) = (vault.generator_history(), vault.generator_history_hours(), vault.generator_templates());
        self.generator.update(cx, |generator, cx| generator.show_prefs(history, hours, templates, cx));
    }

    /// Notes a generated password that was used (copied, or saved in an item): it joins the
    /// history unless that is off.
    pub(super) fn remember_generated(&mut self, password: Option<&SecretString>, cx: &mut Context<Self>) {
        let (Some(password), Some(vault)) = (password, self.vault.as_mut()) else {
            return;
        };
        if let Ok(true) = vault.remember_generated(password.expose()) {
            self.refresh_generator(cx);
        }
    }

    pub(super) fn generator_event(&mut self, event: &GeneratorEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let GeneratorEvent::Used(password) = event {
            self.remember_generated(Some(password), cx);
            return;
        }
        // "Try a password" asks how many logins use the tried text; nothing changes.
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
