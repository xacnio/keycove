// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Master password field backed by [`SecretBytes`]; text reaches GPUI only per character while
//! revealed. Hidden: no copy/cut and word jumps go to the ends, as in Windows password boxes.

use crate::theme::{self, DIM, MUTE, TEXT, alpha, icon, icon_button};
use crate::theme::px;
use gpui::prelude::*;
use gpui::{Animation, AnimationExt, Bounds, Context, ElementInputHandler, EntityInputHandler, EventEmitter, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, SharedString, TextRun, UTF16Selection, Window, canvas, div};
use crate::theme::rgb;
use keycove_crypto::SecretBytes;
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;
use zeroize::{Zeroize, Zeroizing};

pub enum SecureInputEvent {
    Submit,
    Changed,
}

const FONT_SIZE: f32 = 14.;

pub struct SecureInput {
    secret: SecretBytes,
    chars: usize,
    focus: FocusHandle,
    placeholder: SharedString,
    pub invalid: bool,
    revealed: bool,
    /// Legacy key-to-character reading per character of `secret` (see [`Typed::legacy`]). It missed
    /// Caps Lock and spaces.
    legacy: Vec<Zeroizing<String>>,
    /// Legacy reading of keys pressed since the last system-typed character.
    pending: Zeroizing<String>,
    /// Caret, in characters; the selection runs from `anchor` to it.
    cursor: usize,
    anchor: usize,
    /// Horizontal scroll that keeps the caret in view.
    scroll: f32,
    /// Character widths as last drawn (bullets while hidden), for hit-testing.
    widths: Vec<f32>,
    text_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    dragging: bool,
    /// Caret move counter; restarts the blink.
    moves: usize,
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
            legacy: Vec::new(),
            pending: Zeroizing::new(String::new()),
            cursor: 0,
            anchor: 0,
            scroll: 0.,
            widths: Vec::new(),
            text_bounds: Rc::new(Cell::new(None)),
            dragging: false,
            moves: 0,
        }
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>) {
        self.placeholder = placeholder.into();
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

    /// Returns the secret and empties the field.
    pub fn take(&mut self) -> SecretBytes {
        self.legacy.clear();
        self.pending.clear();
        self.chars = 0;
        self.cursor = 0;
        self.anchor = 0;
        self.scroll = 0.;
        self.revealed = false;
        std::mem::replace(&mut self.secret, SecretBytes::zeroed(0))
    }

    /// Returns the secret with its legacy reading, then empties the field.
    pub fn take_typed(&mut self) -> Typed {
        let old: Zeroizing<String> = Zeroizing::new(self.legacy.iter().map(|piece| piece.as_str()).collect());
        let legacy = (old.as_bytes() != self.secret.expose() && !old.is_empty()).then(|| SecretBytes::from_slice(old.as_bytes()));
        Typed { text: self.take(), legacy }
    }

    pub fn clear(&mut self) {
        drop(self.take());
    }

    fn text(&self) -> &str {
        self.secret.expose_str().unwrap_or_default()
    }

    fn selection(&self) -> Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }

    fn byte_at(&self, index: usize) -> usize {
        let text = self.text();
        text.char_indices().nth(index).map_or(text.len(), |(at, _)| at)
    }

    /// Replaces `range` with `text` in a new locked buffer; the old one is wiped on drop.
    fn splice(&mut self, range: Range<usize>, text: &str) {
        // Pasted text is the same in the legacy reading.
        let pieces = text.chars().map(|c| Zeroizing::new(c.to_string())).collect();
        self.splice_with(range, text, pieces);
    }

    fn splice_with(&mut self, range: Range<usize>, text: &str, pieces: Vec<Zeroizing<String>>) {
        let end_char = range.end.min(self.legacy.len());
        let start_char = range.start.min(end_char);
        self.legacy.splice(start_char..end_char, pieces);
        let (start, end) = (self.byte_at(range.start), self.byte_at(range.end));
        let old = self.secret.expose();
        let mut next = SecretBytes::zeroed(old.len() - (end - start) + text.len());
        {
            let out = next.expose_mut();
            out[..start].copy_from_slice(&old[..start]);
            out[start..start + text.len()].copy_from_slice(text.as_bytes());
            out[start + text.len()..].copy_from_slice(&old[end..]);
        }
        self.secret = next;
        self.chars = self.chars - (range.end - range.start) + text.chars().count();
        self.cursor = range.start + text.chars().count();
        self.anchor = self.cursor;
        self.moves += 1;
    }

    fn insert(&mut self, text: &str) {
        // Single line: a pasted line break ends it.
        let text = text.trim_matches(['\r', '\n']);
        let text = text.split(['\r', '\n']).next().unwrap_or_default();
        if text.is_empty() || text.chars().any(char::is_control) {
            return;
        }
        self.splice(self.selection(), text);
    }

    fn move_to(&mut self, index: usize, select: bool) {
        self.cursor = index.min(self.chars);
        if !select {
            self.anchor = self.cursor;
        }
        self.moves += 1;
    }

    /// Hidden text jumps to the end, as Windows password boxes do.
    fn word_left(&self) -> usize {
        if !self.revealed {
            return 0;
        }
        let chars: Vec<char> = self.text().chars().collect();
        let mut at = self.cursor;
        while at > 0 && !chars[at - 1].is_alphanumeric() {
            at -= 1;
        }
        while at > 0 && chars[at - 1].is_alphanumeric() {
            at -= 1;
        }
        at
    }

    fn word_right(&self) -> usize {
        if !self.revealed {
            return self.chars;
        }
        let chars: Vec<char> = self.text().chars().collect();
        let mut at = self.cursor;
        while at < chars.len() && !chars[at].is_alphanumeric() {
            at += 1;
        }
        while at < chars.len() && chars[at].is_alphanumeric() {
            at += 1;
        }
        at
    }

    /// Word around `index` (everything while hidden), for double click.
    fn word_at(&self, index: usize) -> Range<usize> {
        if !self.revealed {
            return 0..self.chars;
        }
        let chars: Vec<char> = self.text().chars().collect();
        let Some(&c) = chars.get(index.min(chars.len().saturating_sub(1))) else {
            return 0..0;
        };
        let same = |other: &char| other.is_alphanumeric() == c.is_alphanumeric() && !other.is_whitespace() == !c.is_whitespace();
        let index = index.min(chars.len() - 1);
        let mut start = index;
        while start > 0 && same(&chars[start - 1]) {
            start -= 1;
        }
        let mut end = index + 1;
        while end < chars.len() && same(&chars[end]) {
            end += 1;
        }
        start..end
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        let mac = cfg!(target_os = "macos");
        // Ctrl+Alt is AltGr on Windows.
        let shortcut = if mac { modifiers.platform } else { modifiers.control && !modifiers.alt };
        let word = if mac { modifiers.alt && !modifiers.platform } else { modifiers.control && !modifiers.alt };
        let line = mac && modifiers.platform;
        let shift = modifiers.shift;
        let had_selection = self.cursor != self.anchor;
        let mut changed = false;
        match keystroke.key.as_str() {
            "enter" => {
                cx.emit(SecureInputEvent::Submit);
                return;
            }
            "left" => {
                let target = if line {
                    0
                } else if word {
                    self.word_left()
                } else if had_selection && !shift {
                    self.selection().start
                } else {
                    self.cursor.saturating_sub(1)
                };
                self.move_to(target, shift);
            }
            "right" => {
                let target = if line {
                    self.chars
                } else if word {
                    self.word_right()
                } else if had_selection && !shift {
                    self.selection().end
                } else {
                    self.cursor + 1
                };
                self.move_to(target, shift);
            }
            "home" => self.move_to(0, shift),
            "end" => self.move_to(self.chars, shift),
            // macOS moves a single-line caret to its ends; elsewhere up/down move focus.
            "up" if mac => self.move_to(0, shift),
            "down" if mac => self.move_to(self.chars, shift),
            "a" if shortcut && !shift => {
                self.anchor = 0;
                self.cursor = self.chars;
                self.moves += 1;
            }
            "backspace" => {
                if had_selection {
                    self.splice(self.selection(), "");
                } else if self.cursor > 0 {
                    let from = if line { 0 } else if word { self.word_left() } else { self.cursor - 1 };
                    self.splice(from..self.cursor, "");
                }
                changed = true;
            }
            "delete" => {
                if had_selection {
                    self.splice(self.selection(), "");
                } else if self.cursor < self.chars {
                    let to = if word { self.word_right() } else { self.cursor + 1 };
                    self.splice(self.cursor..to, "");
                }
                changed = true;
            }
            "v" if shortcut => {
                if let Some(mut text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.insert(&text);
                    text.zeroize();
                    changed = true;
                }
            }
            "c" | "x" if shortcut => {}
            "escape" | "tab" => return,
            _ if shortcut || (mac && modifiers.control) => return,
            // The system types it (Caps Lock, dead keys) via `replace_text_in_range`; legacy reading kept.
            _ => {
                if let Some(typed) = keystroke.key_char.as_ref()
                    && !typed.chars().any(char::is_control)
                {
                    self.pending.push_str(typed);
                }
                return;
            }
        }
        cx.stop_propagation();
        if changed {
            self.invalid = false;
            cx.emit(SecureInputEvent::Changed);
        }
        cx.notify();
    }

    fn index_at(&self, position: Point<Pixels>) -> usize {
        let Some(bounds) = self.text_bounds.get() else {
            return self.chars;
        };
        let x = f32::from(position.x - bounds.origin.x) + self.scroll;
        let mut left = 0.;
        for (index, width) in self.widths.iter().enumerate() {
            if x < left + width / 2. {
                return index;
            }
            left += width;
        }
        self.chars
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus(window);
        let index = self.index_at(event.position);
        match event.click_count {
            2 => {
                let word = self.word_at(index);
                self.anchor = word.start;
                self.cursor = word.end;
            }
            count if count >= 3 => {
                self.anchor = 0;
                self.cursor = self.chars;
            }
            _ => {
                self.move_to(index, event.modifiers.shift);
                self.dragging = true;
            }
        }
        self.moves += 1;
        cx.stop_propagation();
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.dragging {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.dragging = false;
            return;
        }
        let index = self.index_at(event.position);
        if index != self.cursor {
            self.move_to(index, true);
            cx.notify();
        }
    }

    fn measure(&self, window: &Window) -> Vec<f32> {
        let font = gpui::font("Geist");
        let width = |text: &str| {
            let run = TextRun {
                len: text.len(),
                font: font.clone(),
                color: gpui::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            f32::from(window.text_system().shape_line(SharedString::from(text.to_owned()), px(FONT_SIZE), &[run], None).width)
        };
        if self.revealed {
            self.text().chars().map(|c| width(c.encode_utf8(&mut [0; 4]))).collect()
        } else {
            vec![width("•"); self.chars]
        }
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
        let ring = if self.invalid { theme::DANGER } else { theme::accent() };

        self.widths = self.measure(window);
        let caret_x: f32 = self.widths[..self.cursor.min(self.widths.len())].iter().sum();
        let total: f32 = self.widths.iter().sum();
        if let Some(bounds) = self.text_bounds.get() {
            let visible = (f32::from(bounds.size.width) - 3.).max(0.);
            if caret_x - self.scroll > visible {
                self.scroll = caret_x - visible;
            }
            if caret_x < self.scroll {
                self.scroll = caret_x;
            }
            self.scroll = self.scroll.min((total - visible).max(0.)).max(0.);
        }

        // One text piece per character so the whole password never sits in a GPUI buffer or cache.
        let selection = self.selection();
        let highlight = alpha(theme::accent(), 0.35);
        let glyphs: Vec<gpui::AnyElement> = if self.revealed {
            self.text()
                .chars()
                .enumerate()
                .map(|(index, c)| {
                    // Exactly the measured width so caret and mouse agree.
                    div()
                        .w(px(self.widths.get(index).copied().unwrap_or_default()))
                        .flex_shrink_0()
                        .when(selection.contains(&index), |glyph| glyph.bg(highlight))
                        .child(SharedString::from(c.to_string()))
                        .into_any_element()
                })
                .collect()
        } else {
            // Bullet runs before, inside and after the selection.
            let bullets = |count: usize| SharedString::from("•".repeat(count));
            [
                (0..selection.start, false),
                (selection.clone(), true),
                (selection.end..self.chars, false),
            ]
            .into_iter()
            .filter(|(range, _)| !range.is_empty())
            .map(|(range, selected)| {
                let width: f32 = self.widths.get(range.clone()).map_or(0., |widths| widths.iter().sum());
                div()
                    .w(px(width))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .when(selected, |run| run.bg(highlight))
                    .child(bullets(range.len()))
                    .into_any_element()
            })
            .collect()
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
        let probe = {
            let (focus, entity, bounds_cell) = (self.focus.clone(), cx.entity(), self.text_bounds.clone());
            canvas(
                |_, _, _| {},
                move |bounds, _, window, cx| {
                    bounds_cell.set(Some(bounds));
                    window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                },
            )
            .absolute()
            .size_full()
        };
        let caret = (focused && self.cursor == self.anchor).then(|| {
            div()
                .absolute()
                .top(px(10.))
                .left(px(caret_x - self.scroll - 0.75))
                .w(px(1.5))
                .h(px(18.))
                .bg(rgb(theme::accent_text()))
                .with_animation(
                    SharedString::from(format!("caret-{}", self.moves)),
                    Animation::new(Duration::from_millis(1060)).repeat(),
                    |caret, delta| caret.opacity(if delta < 0.55 { 1. } else { 0. }),
                )
        });
        let text_area = div()
            .relative()
            .flex_1()
            .h_full()
            .overflow_hidden()
            .child(probe)
            .when(self.chars > 0, |area| {
                area.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(-self.scroll))
                        .flex()
                        .items_center()
                        .whitespace_nowrap()
                        .text_color(rgb(TEXT))
                        .font_family("Geist")
                        .text_size(px(FONT_SIZE))
                        .children(glyphs),
                )
            })
            .when(self.chars == 0, |area| {
                area.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .text_color(rgb(MUTE))
                        .text_size(px(13.))
                        .whitespace_nowrap()
                        .child(self.placeholder.clone()),
                )
            })
            .children(caret);

        div()
            .id("secure-input")
            .track_focus(&self.focus)
            .key_context("SecureInput")
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.dragging = false))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, _| this.dragging = false))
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
            .child(text_area)
            .when(self.chars > 0, |field| field.child(reveal))
    }
}

/// The field never returns its text and marks nothing, so a dead key waits for its character.
impl EntityInputHandler for SecureInput {
    fn text_for_range(&mut self, _: Range<usize>, _: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        None
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let utf16 = |index: usize| self.text().chars().take(index).map(char::len_utf16).sum::<usize>();
        Some(UTF16Selection {
            range: utf16(self.selection().start)..utf16(self.selection().end),
            reversed: self.cursor < self.anchor,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        if text.is_empty() || text.chars().any(char::is_control) {
            return;
        }
        // Legacy reading of the keys: dead key plus letter, no Caps Lock, nothing for a space.
        let pending = std::mem::replace(&mut self.pending, Zeroizing::new(String::new()));
        let mut pieces: Vec<Zeroizing<String>> = text.chars().map(|_| Zeroizing::new(String::new())).collect();
        pieces[0] = pending;
        self.splice_with(self.selection(), text, pieces);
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


/// Password as typed, plus the legacy reading when it differs (it missed Caps Lock and spaces).
/// Unlock tries the typed text, then the legacy one; a legacy unlock rekeys to the typed text.
pub struct Typed {
    pub text: SecretBytes,
    pub legacy: Option<SecretBytes>,
}

impl Typed {
    /// One key derivation per try, two more to rekey.
    pub fn unlock(
        &self,
        locked: keycove_core::Vault,
        secret_key: &keycove_crypto::AccountSecretKey,
    ) -> Result<keycove_core::UnlockedVault, keycove_core::vault::UnlockError> {
        self.unlock_opt(locked, Some(secret_key))
    }

    /// For a vault that may be password-only (`secret_key` is `None`).
    pub fn unlock_opt(
        &self,
        locked: keycove_core::Vault,
        secret_key: Option<&keycove_crypto::AccountSecretKey>,
    ) -> Result<keycove_core::UnlockedVault, keycove_core::vault::UnlockError> {
        match locked.unlock_opt(&self.text, secret_key) {
            Err(failed) if matches!(failed.error, keycove_core::Error::WrongCredentials) && self.legacy.is_some() => {
                let legacy = self.legacy.as_ref().expect("checked");
                let mut vault = failed.vault.unlock_opt(legacy, secret_key)?;
                // Best effort: the legacy reading keeps working if this fails.
                let _ = vault.change_password_opt(&self.text, secret_key);
                Ok(vault)
            }
            other => other,
        }
    }

    pub fn verify(
        &self,
        vault: &mut keycove_core::UnlockedVault,
        secret_key: Option<&keycove_crypto::AccountSecretKey>,
    ) -> keycove_core::Result<bool> {
        if vault.verify_password_opt(&self.text, secret_key)? {
            return Ok(true);
        }
        let Some(legacy) = &self.legacy else {
            return Ok(false);
        };
        if !vault.verify_password_opt(legacy, secret_key)? {
            return Ok(false);
        }
        let _ = vault.change_password_opt(&self.text, secret_key);
        Ok(true)
    }

    /// Tries the typed text, then the legacy reading on wrong credentials. `true`: legacy worked.
    pub fn attempt<T>(
        &self,
        mut attempt: impl FnMut(&SecretBytes) -> keycove_core::Result<T>,
    ) -> keycove_core::Result<(T, bool)> {
        match attempt(&self.text) {
            Err(keycove_core::Error::WrongCredentials) if self.legacy.is_some() => {
                attempt(self.legacy.as_ref().expect("checked")).map(|value| (value, true))
            }
            other => other.map(|value| (value, false)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Typed;
    use keycove_core::Vault;
    use keycove_crypto::SecretBytes;

    #[test]
    fn a_vault_saved_with_the_old_reading_opens_and_moves_to_the_typed_password() {
        let dir = std::env::temp_dir().join(format!("keycove-typed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vault.kcvault");
        // Caps Lock on plus a space: the legacy reading made "correct horse" into "correcthorse".
        let (vault, key) = Vault::create(&path, &SecretBytes::from_slice(b"correcthorse")).unwrap();
        drop(vault);
        let typed = Typed {
            text: SecretBytes::from_slice(b"CORRECT HORSE"),
            legacy: Some(SecretBytes::from_slice(b"correcthorse")),
        };
        let vault = typed.unlock(Vault::open(&path).unwrap(), &key).unwrap();
        drop(vault);
        let plain = Typed { text: SecretBytes::from_slice(b"CORRECT HORSE"), legacy: None };
        let mut vault = plain.unlock(Vault::open(&path).unwrap(), &key).unwrap();
        assert!(!vault.verify_password(&SecretBytes::from_slice(b"correcthorse"), &key).unwrap());
        assert!(plain.verify(&mut vault, Some(&key)).unwrap());
        drop(vault);
        let wrong = Typed { text: SecretBytes::from_slice(b"nope"), legacy: Some(SecretBytes::from_slice(b"nope2")) };
        assert!(wrong.unlock(Vault::open(&path).unwrap(), &key).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
