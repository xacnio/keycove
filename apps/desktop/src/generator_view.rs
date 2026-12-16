//! The password generator page.

use keycove_i18n::{t, tr};
use crate::theme::{self, accent_text, DIM, MONO, MUTE, SUCCESS, TEXT, WARN, icon, panel, primary_button};
use gpui::prelude::*;
use gpui::{Context, FontWeight, SharedString, Task, Window, div, rgb};
use crate::theme::px;
use keycove_core::SecretString;
use keycove_core::generator::{PasswordRules, generate};
use std::time::{Duration, Instant};

pub struct GeneratorView {
    rules: PasswordRules,
    password: Option<SecretString>,
    clipboard_seconds: u32,
    copied: bool,
    /// When the current password started decoding out of random glyphs.
    scramble: Option<Instant>,
    _ticker: Option<Task<()>>,
}

/// How long a new password takes to settle, for one of `length` characters.
pub(crate) fn scramble_time(length: usize) -> Duration {
    Duration::from_millis((160 + 10 * length as u64).min(560))
}

/// The characters a scramble may show, from the classes the rules allow.
pub(crate) fn glyph_pool(rules: &PasswordRules) -> Vec<u8> {
    let mut pool = Vec::new();
    if rules.lowercase {
        pool.extend_from_slice(b"abcdefghijkmnopqrstuvwxyz");
    }
    if rules.uppercase {
        pool.extend_from_slice(b"ABCDEFGHJKLMNPQRSTUVWXYZ");
    }
    if rules.digits {
        pool.extend_from_slice(b"23456789");
    }
    if rules.symbols {
        pool.extend_from_slice(keycove_core::generator::symbol_chars(rules.symbol_mask).as_bytes());
    }
    if pool.is_empty() {
        pool.extend_from_slice(b"#");
    }
    pool
}

/// How far a scramble that started `elapsed` ago has settled, and its glyph frame.
pub(crate) fn scramble_progress(elapsed: Duration, length: usize) -> Option<(usize, u64)> {
    let total = scramble_time(length);
    if elapsed >= total {
        return None;
    }
    let progress = elapsed.as_secs_f32() / total.as_secs_f32();
    let eased = 1. - (1. - progress).powi(2);
    Some(((eased * length as f32) as usize, elapsed.as_millis() as u64 / 45))
}

/// A throwaway glyph for position `index` at `frame`: decoration only, never part of the password.
pub(crate) fn glyph(pool: &[u8], index: usize, frame: u64) -> char {
    let mut x = (frame << 20) ^ (index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    char::from(pool[(x % pool.len() as u64) as usize])
}

impl GeneratorView {
    pub fn new(clipboard_seconds: u32, _: &mut Context<Self>) -> Self {
        Self {
            rules: PasswordRules::default(),
            password: generate(&PasswordRules::default()).ok(),
            clipboard_seconds,
            copied: false,
            scramble: None,
            _ticker: None,
        }
    }

    pub fn set_clipboard_seconds(&mut self, seconds: u32) {
        self.clipboard_seconds = seconds;
    }

    /// Makes a new password and lets it decode out of random glyphs, left to right.
    fn regenerate(&mut self, cx: &mut Context<Self>) {
        self.password = generate(&self.rules).ok();
        self.copied = false;
        if crate::motion::reduced() {
            self.scramble = None;
            cx.notify();
            return;
        }
        self.scramble = Some(Instant::now());
        self._ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(30)).await;
                let running = this
                    .update(cx, |this, cx| {
                        cx.notify();
                        this.scramble.is_some()
                    })
                    .unwrap_or(false);
                if !running {
                    break;
                }
            }
        }));
        cx.notify();
    }

    fn change(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut PasswordRules)) {
        let before = self.rules;
        edit(&mut self.rules);
        let any_class = self.rules.lowercase || self.rules.uppercase || self.rules.digits || self.rules.symbols;
        if !any_class {
            self.rules = before;
        }
        self.rules.length = self
            .rules
            .length
            .clamp(PasswordRules::MIN_LENGTH, PasswordRules::MAX_LENGTH);
        self.regenerate(cx);
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(password) = &self.password else {
            return;
        };
        let token = crate::platform::copy_secret(password.expose(), cx);
        let seconds = self.clipboard_seconds;
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(Duration::from_secs(u64::from(seconds))).await;
            let _ = cx.update(|cx| crate::platform::clear_clipboard_if_unchanged(token, cx));
        })
        .detach();
        self.copied = true;
        cx.notify();
    }
}

impl Render for GeneratorView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bits = self.rules.entropy_bits();
        let (label, color) = match bits {
            bits if bits >= 100. => (t("Very strong"), SUCCESS),
            bits if bits >= 70. => (t("Strong"), SUCCESS),
            bits if bits >= 50. => (t("Fair"), WARN),
            _ => (t("Weak"), theme::DANGER),
        };
        let toggle = |id: &'static str, label: &'static str, on: bool, edit: fn(&mut PasswordRules)| {
            theme::tabbable(
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(12.))
                    .h(px(40.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(theme::LINE))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme::hover())),
            )
            .child(theme::toggle(on))
            .child(div().text_size(px(12.5)).child(label))
            .on_click(cx.listener(move |this, _, _, cx| {
                crate::motion::flipped();
                this.change(cx, edit)
            }))
        };
        let preset = |length: usize| {
            let on = self.rules.length == length;
            theme::choice(SharedString::from(format!("len-{length}")), on)
                .font_family(MONO)
                .child(length.to_string())
                .on_click(cx.listener(move |this, _, _, cx| this.change(cx, |rules| rules.length = length)))
        };
        // While a new password decodes, characters past `settled` show random glyphs.
        let length = self.password.as_ref().map_or(0, |password| password.expose().chars().count());
        let (settled, frame) = match self.scramble.and_then(|start| scramble_progress(start.elapsed(), length)) {
            Some(progress) => progress,
            None => {
                self.scramble = None;
                (length, 0)
            }
        };
        let pool = glyph_pool(&self.rules);
        let characters = self.password.as_ref().map(|password| {
            password
                .expose()
                .chars()
                .enumerate()
                .map(|(index, c)| {
                    if index >= settled {
                        let mut buffer = [0u8; 4];
                        let shown = glyph(&pool, index, frame);
                        return div()
                            .text_color(rgb(MUTE))
                            .child(SharedString::from(shown.encode_utf8(&mut buffer).to_owned()));
                    }
                    let color = if c.is_ascii_digit() {
                        accent_text()
                    } else if c.is_alphabetic() {
                        TEXT
                    } else {
                        WARN
                    };
                    let mut buffer = [0u8; 4];
                    div().text_color(rgb(color)).child(SharedString::from(c.encode_utf8(&mut buffer).to_owned()))
                })
                .collect::<Vec<_>>()
        });
        div()
            .flex_1()
            .max_w(px(760.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(t("Password generator")))
            .child(
                panel()
                    .rounded(px(10.))
                    .p(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(
                        div()
                            .min_h(px(60.))
                            .px(px(14.))
                            .py(px(12.))
                            .rounded(px(8.))
                            .bg(theme::sunken_fill())
                            .border_1()
                            .border_color(rgb(theme::LINE))
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .font_family(MONO)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(18.))
                            .children(characters.unwrap_or_default()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(theme::bar((bits / 128.).min(1.) as f32, color, 120., 3.))
                            .child(div().text_size(px(12.)).text_color(rgb(color)).font_weight(FontWeight::MEDIUM).child(label))
                            .child(div().text_size(px(11.)).text_color(rgb(MUTE)).font_family(MONO).child(tr!("{bits} {bits|bit|bits}", bits = format!("{bits:.0}"))))
                            .child(div().flex_1())
                            .child(
                                theme::secondary_button("regenerate")
                                    .h(px(34.))
                                    .child(icon("Refresh", DIM, 13.))
                                    .child(t("Regenerate"))
                                    .on_click(cx.listener(|this, _, _, cx| this.regenerate(cx))),
                            )
                            .child(
                                primary_button("copy-generated", if self.copied { t("Copied") } else { t("Copy") })
                                    .h(px(34.))
                                    .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
                            ),
                    ),
            )
            .child(
                panel()
                    .rounded(px(10.))
                    .p(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).mr(px(4.)).child(t("Length")))
                            .child(
                                theme::icon_button("shorter", "Minus", DIM)
                                    .on_click(cx.listener(|this, _, _, cx| this.change(cx, |rules| rules.length -= 1))),
                            )
                            .child(
                                div()
                                    .w(px(34.))
                                    .text_center()
                                    .font_family(MONO)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(15.))
                                    .child(self.rules.length.to_string()),
                            )
                            .child(
                                theme::icon_button("longer", "Plus", DIM)
                                    .on_click(cx.listener(|this, _, _, cx| this.change(cx, |rules| rules.length += 1))),
                            )
                            .child(div().flex_1())
                            .child(preset(16))
                            .child(preset(20))
                            .child(preset(32))
                            .child(preset(64)),
                    )
                    .child(
                        div()
                            .grid()
                            .grid_cols(2)
                            .gap(px(8.))
                            .child(toggle("lower", t("Lowercase letters (a–z)"), self.rules.lowercase, |r| r.lowercase = !r.lowercase))
                            .child(toggle("upper", t("Uppercase letters (A–Z)"), self.rules.uppercase, |r| r.uppercase = !r.uppercase))
                            .child(toggle("digits", t("Numbers (0–9)"), self.rules.digits, |r| r.digits = !r.digits))
                            .child(toggle("symbols", t("Symbols (!@#…)"), self.rules.symbols, |r| r.symbols = !r.symbols))
                            .child(toggle(
                                "ambiguous",
                                t("Exclude similar characters (0 O 1 l I)"),
                                self.rules.avoid_ambiguous,
                                |r| r.avoid_ambiguous = !r.avoid_ambiguous,
                            )),
                    )
                    .when(self.rules.symbols, |panel| {
                        panel.child(div().h(px(1.)).bg(rgb(theme::LINE))).child(crate::symbols::picker(
                            "gen-symbols",
                            self.rules.symbol_mask,
                            cx,
                            |this: &mut Self, mask, _, cx| this.change(cx, |rules| rules.symbol_mask = mask),
                        ))
                    }),
            )
    }
}
