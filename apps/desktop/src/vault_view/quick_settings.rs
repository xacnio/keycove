//! Settings for quick search: on or off, and the shortcut, recorded by pressing it.

use keycove_i18n::{t, tr};
use super::VaultView;
use super::settings_page::section;
use crate::global_key::{self, Shortcut};
use crate::theme::{self, accent_text, DANGER, DIM, LINE_STRONG, MUTE, RAISED, TEXT, WARN, px, toggle};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, KeyDownEvent, SharedString, Window, div, rgb};

/// Registers `shortcut` with the system, or takes it away. Demo runs never touch the real one.
fn register(shortcut: Option<&Shortcut>) -> Result<(), String> {
    #[cfg(debug_assertions)]
    if crate::demo::enabled() {
        return Ok(());
    }
    global_key::apply(shortcut)
}

impl VaultView {
    fn toggle_quick_search(&mut self, cx: &mut Context<Self>) {
        crate::motion::flipped();
        let on = !self.settings.quick_search;
        let shortcut = self.settings.quick_shortcut.clone();
        match register(on.then_some(&shortcut)) {
            Ok(()) => {
                self.settings_page.shortcut_error = None;
                self.set_setting(cx, |settings| settings.quick_search = on);
            }
            Err(error) => {
                self.settings_page.shortcut_error = Some(error.into());
                cx.notify();
            }
        }
    }

    /// Waits for the next key press. The current shortcut lets go meanwhile, or pressing it
    /// would open quick search instead of reaching this page.
    fn record_shortcut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = register(None);
        self.settings_page.recording = true;
        self.settings_page.shortcut_error = None;
        window.focus(&self.settings_page.shortcut_focus);
        cx.notify();
    }

    /// Stops recording and puts back the shortcut in the settings.
    pub(super) fn stop_recording(&mut self, cx: &mut Context<Self>) {
        if !self.settings_page.recording {
            return;
        }
        self.settings_page.recording = false;
        if self.settings.quick_search {
            let _ = register(Some(&self.settings.quick_shortcut));
        }
        cx.notify();
    }

    fn recorded_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if !self.settings_page.recording {
            return;
        }
        cx.stop_propagation();
        let keys = &event.keystroke;
        if keys.key == "escape" && !keys.modifiers.modified() {
            self.stop_recording(cx);
            return;
        }
        let modifiers = keys.modifiers;
        let shortcut = match Shortcut::from_keys(modifiers.control, modifiers.alt, modifiers.shift, modifiers.platform, &keys.key) {
            Ok(shortcut) => shortcut,
            Err(problem) => {
                self.settings_page.shortcut_error = Some(problem.into());
                cx.notify();
                return;
            }
        };
        self.settings_page.recording = false;
        let on = self.settings.quick_search;
        match register(on.then_some(&shortcut)) {
            Ok(()) => {
                self.settings_page.shortcut_error = None;
                self.set_setting(cx, |settings| settings.quick_shortcut = shortcut);
            }
            Err(error) => {
                // Keep the one that worked.
                if on {
                    let _ = register(Some(&self.settings.quick_shortcut));
                }
                self.settings_page.shortcut_error = Some(error.into());
                cx.notify();
            }
        }
    }

    pub(super) fn render_quick_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.settings_page;
        let on = self.settings.quick_search;
        let shortcut = &self.settings.quick_shortcut;
        let caps = div().flex().items_center().gap(px(4.)).children(shortcut.parts().into_iter().map(key_cap));
        let recorder = theme::tabbable(div().id("shortcut-recorder"))
            .track_focus(&page.shortcut_focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.recorded_key(event, cx)))
            .h(px(36.))
            .px(px(10.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .border_1()
            .bg(rgb(RAISED))
            .border_color(rgb(if page.recording { theme::accent() } else { theme::LINE }))
            .when(page.recording, |field| {
                field.child(div().flex_1().text_size(px(12.5)).text_color(rgb(accent_text())).child(t("Press a new shortcut… (Esc to cancel)")))
            })
            .when(!page.recording, |field| {
                field
                    .child(div().flex_1().child(caps))
                    .child(
                        theme::secondary_button("shortcut-change")
                            .h(px(26.))
                            .child(t("Change"))
                            .on_click(cx.listener(|this, _, window, cx| this.record_shortcut(window, cx))),
                    )
            });
        let warning = shortcut.altgr_clash().filter(|_| !page.recording).map(|typed| {
            let key = shortcut.key.clone();
            note(WARN, tr!("Ctrl + Alt is AltGr on your keyboard: AltGr + {key} types {typed}. With this shortcut it opens quick search instead.", key, typed))
        });
        section(
            "Search",
            t("Quick search"),
            t("Use this shortcut in any app to open a small search window. Copy a username, password, or 2FA code. The window closes so you can paste it. Logins that match the current app or page appear first."),
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    theme::tabbable(div().id("quick-search-toggle"))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .child(toggle(on))
                        .child(
                            div()
                                .flex_1()
                                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(t("Open with a shortcut")))
                                .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(t("Works even when Keycove is running in the background. You can unlock your vault in the search window."))),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_quick_search(cx))),
                )
                .when(on, |column| column.child(recorder))
                .children(warning)
                .children(page.shortcut_error.clone().map(|error| note(DANGER, error)))
                .when(on, |column| {
                    column.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_x(px(14.))
                            .gap_y(px(4.))
                            .text_size(px(11.))
                            .text_color(rgb(MUTE))
                            .child(hint("Enter", t("copy suggestion")))
                            .child(hint("Shift + Enter", t("username")))
                            .child(hint("Ctrl + Enter", t("2FA code")))
                            .child(hint("Esc", t("close"))),
                    )
                })
                .into_any_element(),
        )
    }
}

fn key_cap(text: &str) -> AnyElement {
    div()
        .px(px(7.))
        .h(px(22.))
        .flex()
        .items_center()
        .rounded(px(5.))
        .border_1()
        .border_color(rgb(LINE_STRONG))
        .bg(rgb(theme::PANEL))
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(TEXT))
        .child(SharedString::from(text.to_owned()))
        .into_any_element()
}

fn hint(keys: &'static str, label: &'static str) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .child(div().text_color(rgb(DIM)).font_weight(FontWeight::MEDIUM).child(keys))
        .child(label)
        .into_any_element()
}

fn note(color: u32, text: impl Into<SharedString>) -> AnyElement {
    div().text_size(px(12.)).text_color(rgb(color)).child(text.into()).into_any_element()
}

impl VaultView {
    /// System, Turkish or English. Texts drawn from now on change at once; a few made earlier
    /// (an open form's hints) follow after Keycove starts again.
    fn set_language(&mut self, code: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.set_setting(cx, |settings| settings.language = code.to_owned());
        keycove_i18n::set(self.settings.lang());
        window.refresh();
        cx.refresh_windows();
    }

    pub(super) fn render_language(&self, cx: &mut Context<Self>) -> AnyElement {
        let chosen = self.settings.language.as_str();
        let system = keycove_i18n::Lang::system();
        let option = |code: &'static str, label: String| {
            theme::choice(SharedString::from(format!("language-{}", if code.is_empty() { "system" } else { code })), chosen == code)
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| this.set_language(code, window, cx)))
        };
        section(
            "Globe",
            t("Language"),
            t("Keycove uses English unless your system language is Turkish."),
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .child(option("", tr!("System ({name})", name = system.name())))
                .children(keycove_i18n::Lang::ALL.map(|lang| option(lang.code(), lang.name().to_owned())))
                .into_any_element(),
        )
    }
}
