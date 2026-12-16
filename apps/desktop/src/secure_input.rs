//! Master password entry that never touches an ordinary string.
//!
//! Every keystroke goes straight into a [`SecretBytes`]; the field renders bullets, so the text
//! reaches GPUI's text buffers and layout caches only while the person reveals it with the eye.

use crate::theme::{self, DIM, MUTE, TEXT, alpha, icon, icon_button};
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, Bounds, Context, ElementInputHandler, EntityInputHandler, EventEmitter, FocusHandle,
    KeyDownEvent, Pixels, Point, SharedString, UTF16Selection, Window, canvas, div, rgb,
};
use std::ops::Range;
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
    /// Shown as text instead of bullets (the eye button).
    revealed: bool,
    /// Takes typed text from the system (Windows' own character for the key) instead of
    /// working it out from the key, so Caps Lock, AltGr and dead keys type what they show.
    /// Off for the fields whose passwords may already have been saved through the old reading.
    pub system_text: bool,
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
            revealed: false,
            system_text: false,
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
        self.revealed = false;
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
            // The system types it and hands it to `replace_text_in_range`.
            _ if self.system_text => return,
            _ => match keystroke.key_char.as_ref() {
                Some(typed) if !typed.chars().any(char::is_control) => self.insert(typed),
                _ => return,
            },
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
        // Revealed, each character is its own piece of text, so the whole password never sits
        // in one of GPUI's text buffers or layout caches.
        let shown: Vec<SharedString> = if self.revealed {
            let text = self.secret.expose_str().unwrap_or_default();
            text.chars().map(|c| SharedString::from(c.to_string())).collect()
        } else {
            vec!["•".repeat(self.chars.min(48)).into()]
        };
        let eye = if self.revealed { "EyeOff" } else { "Eye" };
        let reveal = icon_button("secure-input-reveal", eye, DIM)
            .size(px(26.))
            .mr(px(-6.))
            .on_click(cx.listener(|this, _, window, cx| {
                this.revealed = !this.revealed;
                this.focus(window);
                cx.notify();
            }));
        let input = self.system_text.then(|| {
            let (focus, entity) = (self.focus.clone(), cx.entity());
            canvas(
                |_, _, _| {},
                move |bounds, _, window, cx| window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx),
            )
            .absolute()
            .size_full()
        });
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
            .children(input)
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
                            .child(div().flex().whitespace_nowrap().children(shown))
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
            .when(self.chars > 0, |field| field.child(reveal))
    }
}

/// Typed text from the system, for fields with `system_text`. The field never hands its text
/// back: there is no selection to read and nothing is marked, so a dead key waits for the
/// character it makes.
impl EntityInputHandler for SecureInput {
    fn text_for_range(&mut self, _: Range<usize>, _: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        None
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let end = self.secret.expose_str().map_or(0, |text| text.encode_utf16().count());
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        if !self.system_text || text.is_empty() || text.chars().any(char::is_control) {
            return;
        }
        self.insert(text);
        self.invalid = false;
        cx.emit(SecureInputEvent::Changed);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        _: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
    }

    fn bounds_for_range(&mut self, _: Range<usize>, bounds: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        Some(bounds)
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}
