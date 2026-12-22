// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Quick search settings: on/off, the shortcut (recorded by pressing it) and window position.

use keycove_i18n::{t, tr};
use super::VaultView;
use super::settings_page::section;
use crate::global_key::{self, Shortcut};
use crate::quick::Position;
use crate::theme::{self, accent_text, DANGER, DIM, MUTE, TEXT, WARN, px, toggle};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, KeyDownEvent, SharedString, Window, div};
use crate::theme::rgb;

/// Registers or unregisters `shortcut` system-wide. Demo runs never touch the real one.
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

    /// Waits for the next key press. The current shortcut is released meanwhile, or pressing it
    /// would open quick search.
    fn record_shortcut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = register(None);
        self.settings_page.recording = true;
        self.settings_page.shortcut_error = None;
        window.focus(&self.settings_page.shortcut_focus);
        cx.notify();
    }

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
                if on {
                    let _ = register(Some(&self.settings.quick_shortcut));
                }
                self.settings_page.shortcut_error = Some(error.into());
                cx.notify();
            }
        }
    }

    /// On Wayland the desktop answers about the shortcut later; updates the page then.
    pub(super) fn watch_system_keys(cx: &mut Context<Self>) {
        #[cfg(target_os = "linux")]
        {
            use futures::StreamExt;
            let mut changes = global_key::linux::watch();
            cx.spawn(async move |this, cx| {
                while changes.next().await.is_some() {
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        #[cfg(not(target_os = "linux"))]
        let _ = cx;
    }

    /// Opens the desktop's shortcut dialog, or asks again after a cancelled one.
    fn change_system_keys(&mut self, failed: bool, cx: &mut Context<Self>) {
        let result = if failed { register(Some(&self.settings.quick_shortcut)) } else { configure_system_keys() };
        self.settings_page.shortcut_error = result.err().map(Into::into);
        cx.notify();
    }

    /// `None` where there is no system-wide shortcut (other Unix systems).
    pub(super) fn render_quick_settings(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !cfg!(any(windows, target_os = "macos", target_os = "linux")) {
            return None;
        }
        let page = &self.settings_page;
        let on = self.settings.quick_search;
        let shortcut = &self.settings.quick_shortcut;
        let caps = div().flex().items_center().gap(px(4.)).children(shortcut.parts().into_iter().map(key_cap));
        let system = system_keys();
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
            .bg(theme::field())
            .border_color(if page.recording { rgb(theme::accent()).into() } else { theme::edge() })
            .when(page.recording, |field| {
                field.child(div().flex_1().min_w_0().text_size(px(12.5)).text_color(rgb(accent_text())).child(t("Press a new shortcut… (Esc to cancel)")))
            })
            .when_some(system.clone().filter(|_| !page.recording), |field, system| {
                let failed = matches!(system, SystemKeys::Failed(_));
                let shown = match system {
                    SystemKeys::Bound(keys) if !keys.trim().is_empty() => {
                        div().flex().items_center().gap(px(4.)).children(keys.split('+').map(|key| key_cap(key.trim()))).into_any_element()
                    }
                    SystemKeys::Bound(_) => note(MUTE, t("No keys assigned. Choose Change to set them.")),
                    SystemKeys::Waiting => note(accent_text(), t("Confirm the shortcut in your desktop’s dialog…")),
                    SystemKeys::Failed(_) => note(MUTE, t("Not set")),
                };
                field.child(div().flex_1().min_w_0().child(shown)).child(
                    theme::secondary_button("shortcut-change")
                        .h(px(26.))
                        .child(if failed { t("Try again") } else { t("Change") })
                        .on_click(cx.listener(move |this, _, _, cx| this.change_system_keys(failed, cx))),
                )
            })
            .when(!page.recording && system.is_none(), |field| {
                field
                    .child(div().flex_1().min_w_0().child(caps))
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
        Some(section(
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
                            // min_w_0 lets the description wrap instead of overflowing the card.
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(t("Open with a shortcut")))
                                .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(t("Works even when Keycove is running in the background. You can unlock your vault in the search window."))),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_quick_search(cx))),
                )
                .when(on, |column| column.child(recorder))
                .children(warning)
                .when(on, |column| column.child(self.render_quick_position(cx)))
                .when(on && crate::autotype::SUPPORTED, |column| column.child(self.render_type_enter(cx)))
                .children(
                    page.shortcut_error
                        .clone()
                        // A failure at startup shows here too.
                        .or_else(|| global_key::last_error().filter(|_| on && !page.recording).map(Into::into))
                        .or_else(|| match &system {
                            Some(SystemKeys::Failed(error)) if on => Some(error.clone().into()),
                            _ => None,
                        })
                        .map(|error| note(DANGER, error)),
                )
                .when(on && cfg!(windows) && (global_key::taken() || self.settings.quick_priority), |column| {
                    column.child(self.render_priority(cx))
                })
                .when(on && system.is_some(), |column| {
                    column.child(note(MUTE, t("Your desktop keeps this shortcut. You can also change it in your system’s keyboard settings.")))
                })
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
                            .when(crate::autotype::SUPPORTED, |hints| {
                                hints.child(hint("Ctrl + Enter", t("type into the window"))).child(hint("Alt + Enter", t("2FA code")))
                            })
                            .when(!crate::autotype::SUPPORTED, |hints| {
                                hints.child(hint(if cfg!(target_os = "macos") { "Command + Enter" } else { "Ctrl + Enter" }, t("2FA code")))
                            })
                            .child(hint("Esc", t("close"))),
                    )
                })
                .into_any_element(),
        ))
    }
}

impl VaultView {
    /// Windows, when another program holds the shortcut: let Keycove go first, by choice only.
    fn render_priority(&self, cx: &mut Context<Self>) -> AnyElement {
        let on = self.settings.quick_priority;
        theme::tabbable(div().id("quick-priority-toggle"))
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
                    .min_w_0()
                    .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(t("Give Keycove priority")))
                    .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(t(
                        "Another program also uses this shortcut. On: the shortcut opens Keycove and stops working in that program while Keycove runs. Off: choose a different key.",
                    ))),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                crate::motion::flipped();
                global_key::set_priority(!on);
                let result = register(this.settings.quick_search.then_some(&this.settings.quick_shortcut));
                this.settings_page.shortcut_error = result.err().map(Into::into);
                this.set_setting(cx, |settings| settings.quick_priority = !on);
            }))
            .into_any_element()
    }

    /// Enter after auto-type: on by default, per device.
    fn render_type_enter(&self, cx: &mut Context<Self>) -> AnyElement {
        let on = self.settings.quick_type_enter;
        theme::tabbable(div().id("quick-type-enter-toggle"))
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
                    .min_w_0()
                    .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(t("Press Enter after typing")))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(MUTE))
                            .child(t("Ctrl + Enter in the search window types the username, Tab and the password into the window you were in.")),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                crate::motion::flipped();
                this.set_setting(cx, |settings| settings.quick_type_enter = !on);
            }))
            .into_any_element()
    }

    /// Six cells laid out like the screen. Takes effect the next time the window opens.
    fn render_quick_position(&self, cx: &mut Context<Self>) -> AnyElement {
        let chosen = self.settings.quick_position;
        let cell = |position: Position| {
            let on = position == chosen;
            theme::tabbable(div().id(SharedString::from(format!("quick-position-{position:?}"))))
                .w(px(22.))
                .h(px(13.))
                .rounded(px(4.))
                .border_1()
                .cursor_pointer()
                .when(on, |cell| cell.bg(theme::accent_fill()).border_color(rgb(theme::accent())))
                .when(!on, |cell| {
                    cell.bg(theme::sheen(0.06))
                        .border_color(theme::ink(0.16))
                        .hover(|style| style.bg(theme::hover()).border_color(rgb(theme::accent())))
                })
                .tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(position.label()).build(window, cx))
                .on_click(cx.listener(move |this, _, _, cx| this.set_setting(cx, |settings| settings.quick_position = position)))
        };
        let row = |positions: &[Position]| div().flex().justify_between().children(positions.iter().map(|&position| cell(position)));
        let screen = div()
            .id("quick-position")
            .w(px(96.))
            .h(px(60.))
            .flex_shrink_0()
            .p(px(5.))
            .rounded(px(9.))
            .border_1()
            .border_color(theme::edge())
            .bg(theme::field())
            .flex()
            .flex_col()
            .justify_between()
            .child(row(&Position::ALL[..3]))
            .child(row(&Position::ALL[3..]));
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(t("Position")))
                    .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(chosen.label())),
            )
            .child(screen)
            .into_any_element()
    }
}

/// On Wayland the desktop, not Keycove, owns the shortcut: its current binding.
#[derive(Clone)]
enum SystemKeys {
    Waiting,
    Bound(String),
    Failed(String),
}

#[cfg(target_os = "linux")]
fn system_keys() -> Option<SystemKeys> {
    use global_key::linux::{self, Status};
    if !linux::system_keys() {
        return None;
    }
    Some(match linux::status() {
        Status::Off | Status::Waiting => SystemKeys::Waiting,
        Status::Bound(keys) => SystemKeys::Bound(keys),
        Status::Failed(error) => SystemKeys::Failed(error),
    })
}

#[cfg(not(target_os = "linux"))]
fn system_keys() -> Option<SystemKeys> {
    None
}

fn configure_system_keys() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return global_key::linux::configure();
    #[cfg(not(target_os = "linux"))]
    Ok(())
}

fn key_cap(text: &str) -> AnyElement {
    div()
        .px(px(7.))
        .h(px(22.))
        .flex()
        .items_center()
        .rounded(px(5.))
        .border_1()
        .border_color(theme::ink(0.18))
        .bg(theme::sheen(0.08))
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
    /// System, Turkish or English. Most text updates at once; a few (an open form's hints) only
    /// after a restart.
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
