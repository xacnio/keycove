//! The password generator page.

use crate::theme::{self, ACCENT_TEXT, DIM, MONO, MUTE, SUCCESS, TEXT, WARN, icon, panel, primary_button};
use gpui::prelude::*;
use gpui::{Context, FontWeight, SharedString, Window, div, px, rgb};
use keycove_core::SecretString;
use keycove_core::generator::{PasswordRules, generate};
use std::time::Duration;

pub struct GeneratorView {
    rules: PasswordRules,
    password: Option<SecretString>,
    clipboard_seconds: u32,
    copied: bool,
}

impl GeneratorView {
    pub fn new(clipboard_seconds: u32, _: &mut Context<Self>) -> Self {
        let mut view = Self {
            rules: PasswordRules::default(),
            password: None,
            clipboard_seconds,
            copied: false,
        };
        view.regenerate();
        view
    }

    pub fn set_clipboard_seconds(&mut self, seconds: u32) {
        self.clipboard_seconds = seconds;
    }

    fn regenerate(&mut self) {
        self.password = generate(&self.rules).ok();
        self.copied = false;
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
        self.regenerate();
        cx.notify();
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
            bits if bits >= 100. => ("Çok güçlü", SUCCESS),
            bits if bits >= 70. => ("Güçlü", SUCCESS),
            bits if bits >= 50. => ("Orta", WARN),
            _ => ("Zayıf", theme::DANGER),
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
                    .hover(|style| style.bg(rgb(theme::HOVER))),
            )
            .child(theme::toggle(on))
            .child(div().text_size(px(12.5)).child(label))
            .on_click(cx.listener(move |this, _, _, cx| this.change(cx, edit)))
        };
        let preset = |length: usize| {
            let on = self.rules.length == length;
            theme::choice(SharedString::from(format!("len-{length}")), on)
                .font_family(MONO)
                .child(length.to_string())
                .on_click(cx.listener(move |this, _, _, cx| this.change(cx, |rules| rules.length = length)))
        };
        let characters = self.password.as_ref().map(|password| {
            password
                .expose()
                .chars()
                .map(|c| {
                    let color = if c.is_ascii_digit() {
                        ACCENT_TEXT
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
            .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child("Parola üretici"))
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
                            .bg(rgb(theme::BG))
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
                            .child(div().text_size(px(11.)).text_color(rgb(MUTE)).font_family(MONO).child(format!("{bits:.0} bit")))
                            .child(div().flex_1())
                            .child(
                                theme::secondary_button("regenerate")
                                    .h(px(34.))
                                    .child(icon("Refresh", DIM, 13.))
                                    .child("Yenile")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.regenerate();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                primary_button("copy-generated", if self.copied { "Kopyalandı" } else { "Kopyala" })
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
                            .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).mr(px(4.)).child("Uzunluk"))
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
                            .child(toggle("lower", "Küçük harf (a–z)", self.rules.lowercase, |r| r.lowercase = !r.lowercase))
                            .child(toggle("upper", "Büyük harf (A–Z)", self.rules.uppercase, |r| r.uppercase = !r.uppercase))
                            .child(toggle("digits", "Rakam (0–9)", self.rules.digits, |r| r.digits = !r.digits))
                            .child(toggle("symbols", "Sembol (!@#…)", self.rules.symbols, |r| r.symbols = !r.symbols))
                            .child(toggle(
                                "ambiguous",
                                "Karışan karakterleri çıkar (0 O 1 l I)",
                                self.rules.avoid_ambiguous,
                                |r| r.avoid_ambiguous = !r.avoid_ambiguous,
                            )),
                    ),
            )
    }
}
