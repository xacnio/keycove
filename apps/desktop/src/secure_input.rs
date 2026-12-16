//! Master password entry that never touches an ordinary string.
//!
//! Every keystroke goes straight into a [`SecretBytes`]; the field only ever renders bullets,
//! so the text never reaches GPUI's text buffers or layout caches.

use crate::theme::{self, MUTE, TEXT, alpha, icon};
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, Context, EventEmitter, FocusHandle, KeyDownEvent, SharedString, Window, div, rgb,
};
use crate::theme::px;
use keycove_crypto::SecretBytes;
use std::time::Duration;
use zeroize::Zeroize;

pub enum SecureInputEvent {
    Submit,
    Changed,
}

pub struct SecureInput {
    secret: SecretBytes,
    chars: usize,
    focus: FocusHandle,
    placeholder: SharedString,
    pub invalid: bool,
    /// Reads AltGr characters as Windows types them (see [`altgr_char`]). Off for the fields
    /// whose passwords may already have been saved through the old reading.
    pub altgr: bool,
}

impl EventEmitter<SecureInputEvent> for SecureInput {}

impl SecureInput {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            secret: SecretBytes::zeroed(0),
            chars: 0,
            focus: cx.focus_handle().tab_stop(true),
            placeholder: placeholder.into(),
            invalid: false,
            altgr: false,
        }
    }

    pub fn focus(&self, window: &mut Window) {
        self.focus.focus(window);
    }

    pub fn is_empty(&self) -> bool {
        self.secret.is_empty()
    }

    pub fn chars(&self) -> usize {
        self.chars
    }

    pub fn secret(&self) -> &SecretBytes {
        &self.secret
    }

    /// Hands the entered secret over and empties the field.
    pub fn take(&mut self) -> SecretBytes {
        self.chars = 0;
        std::mem::replace(&mut self.secret, SecretBytes::zeroed(0))
    }

    pub fn clear(&mut self) {
        drop(self.take());
    }

    fn insert(&mut self, text: &str) {
        let text = text.trim_matches(['\r', '\n']);
        if text.is_empty() {
            return;
        }
        let mut grown = SecretBytes::zeroed(self.secret.len() + text.len());
        grown.expose_mut()[..self.secret.len()].copy_from_slice(self.secret.expose());
        grown.expose_mut()[self.secret.len()..].copy_from_slice(text.as_bytes());
        self.secret = grown;
        self.chars += text.chars().count();
    }

    fn delete_last(&mut self) {
        let Ok(text) = self.secret.expose_str() else {
            return self.clear();
        };
        if let Some((at, _)) = text.char_indices().next_back() {
            self.secret.truncate(at);
            self.chars -= 1;
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let shortcut = keystroke.modifiers.platform
            || (keystroke.modifiers.control && !keystroke.modifiers.alt);
        match keystroke.key.as_str() {
            "enter" => {
                cx.emit(SecureInputEvent::Submit);
                return;
            }
            "backspace" if shortcut => self.clear(),
            "backspace" => self.delete_last(),
            "escape" => self.clear(),
            "v" if shortcut => {
                if let Some(mut text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.insert(&text);
                    text.zeroize();
                }
            }
            _ if shortcut => return,
            _ => {
                let altgr = if self.altgr { altgr_char(&keystroke.key, keystroke.modifiers.shift) } else { None };
                match altgr.as_ref().or(keystroke.key_char.as_ref()) {
                    Some(typed) if !typed.chars().any(char::is_control) => self.insert(typed),
                    _ => return,
                }
            }
        }
        self.invalid = false;
        cx.stop_propagation();
        cx.emit(SecureInputEvent::Changed);
        cx.notify();
    }
}

impl Drop for SecureInput {
    fn drop(&mut self) {
        self.clear();
    }
}

impl Render for SecureInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        let border = if self.invalid {
            rgb(theme::DANGER)
        } else if focused {
            rgb(theme::accent())
        } else {
            rgb(theme::LINE)
        };
        let ring = if self.invalid {
            theme::DANGER
        } else {
            theme::accent()
        };
        let dots = "•".repeat(self.chars.min(48));
        div()
            .id("secure-input")
            .track_focus(&self.focus)
            .key_context("SecureInput")
            .on_key_down(cx.listener(Self::key_down))
            .on_click(cx.listener(|this, _, window, _| this.focus(window)))
            .h(px(38.))
            .w_full()
            .flex_1()
            .px(px(12.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .gap(px(9.))
            .bg(theme::field())
            .border_1()
            .border_color(border)
            .when(focused || self.invalid, |field| {
                field.shadow(vec![gpui::BoxShadow {
                    color: alpha(ring, 0.22),
                    offset: gpui::point(px(0.), px(0.)),
                    // Never zero: the shadow shader divides by the blur.
                    blur_radius: px(0.6),
                    spread_radius: px(3.),
                }])
            })
            .cursor_text()
            .child(icon("Key", MUTE, 14.))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .when(self.chars > 0, |row| {
                        row.text_color(rgb(TEXT))
                            .text_size(px(14.))
                            .child(div().child(dots))
                    })
                    .when(focused, |row| {
                        row.child(
                            div()
                                .ml(px(2.))
                                .mr(px(4.))
                                .w(px(1.5))
                                .h(px(16.))
                                .flex_shrink_0()
                                .bg(rgb(theme::accent_text()))
                                .with_animation(
                                    "caret",
                                    Animation::new(Duration::from_millis(1000)).repeat(),
                                    |caret, delta| caret.opacity(if delta < 0.5 { 1. } else { 0. }),
                                ),
                        )
                    })
                    .when(self.chars == 0, |row| {
                        row.text_color(rgb(MUTE))
                            .text_size(px(13.))
                            .child(self.placeholder.clone())
                    }),
            )
    }
}

/// The character a key types with AltGr held, on Windows.
///
/// GPUI drops AltGr (left Ctrl + right Alt) from a keystroke's modifiers and asks Windows for
/// the key's character without it, so AltGr+Q on a Turkish keyboard arrives as "q" instead of
/// "@". This asks again with AltGr down. `None` when AltGr is not held or the key types nothing
/// with it.
#[cfg(windows)]
fn altgr_char(key: &str, shift: bool) -> Option<String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, MAPVK_VK_TO_VSC, MapVirtualKeyW, ToUnicode, VK_CONTROL, VK_LCONTROL, VK_MENU, VK_RMENU, VK_SHIFT,
        VkKeyScanW,
    };
    let mut chars = key.chars();
    let (Some(base), None) = (chars.next(), chars.next()) else {
        return None;
    };
    let mut unit = [0u16; 2];
    let [unit] = base.encode_utf16(&mut unit) else {
        return None;
    };
    // SAFETY: plain Win32 keyboard queries on this thread's layout, with buffers we own.
    unsafe {
        if GetKeyState(i32::from(VK_RMENU.0)) >= 0 || GetKeyState(i32::from(VK_LCONTROL.0)) >= 0 {
            return None;
        }
        let scan = VkKeyScanW(*unit);
        if scan == -1 {
            return None;
        }
        let vk = u32::from(scan as u16 & 0xff);
        let mut state = [0u8; 256];
        for down in [VK_CONTROL, VK_LCONTROL, VK_MENU, VK_RMENU] {
            state[usize::from(down.0)] = 0x80;
        }
        if shift || scan as u16 & 0x100 != 0 {
            state[usize::from(VK_SHIFT.0)] = 0x80;
        }
        let mut typed = [0u16; 8];
        // Flag 4: leave the keyboard's dead-key state alone.
        let len = ToUnicode(vk, MapVirtualKeyW(vk, MAPVK_VK_TO_VSC), Some(&state), &mut typed, 4);
        let text = String::from_utf16(&typed[..usize::try_from(len).ok()?]).ok()?;
        (!text.is_empty() && !text.chars().any(char::is_control)).then_some(text)
    }
}

#[cfg(not(windows))]
fn altgr_char(_: &str, _: bool) -> Option<String> {
    None
}
