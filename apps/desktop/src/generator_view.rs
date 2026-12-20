//! The password generator page. Like the phones' it fits the window without scrolling: the
//! password with its strength, length and actions on top, then tiles that open the rest
//! (characters, templates, symbols, history, the checker) in a sheet over the page.

use keycove_i18n::{t, tr};
use crate::secure_input::{SecureInput, SecureInputEvent};
use crate::theme::{self, accent_text, DANGER, DIM, MONO, MUTE, SUCCESS, TEXT, WARN, icon, panel, primary_button};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, MouseButton, SharedString, Stateful,
    Subscription, Task, Window, div, relative,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::scroll::Scrollbar;
use crate::theme::rgb;
use crate::theme::px;
use keycove_core::SecretString;
use keycove_core::generator::{PasswordRules, SYMBOL_PRESETS, generate, symbol_chars, symbol_mask};
use keycove_core::strength::{Analysis, Scenario, Strength, analyze, crack_time_text, crack_times_of_bits};
use keycove_core::vault::prefs::{GeneratedEntry, GeneratorTemplate, same_rules};
use std::time::{Duration, Instant};

/// What the page asks of the vault it has no hold of: the vault view does it and hands the
/// lists back through [`GeneratorView::show_prefs`].
pub enum GeneratorEvent {
    /// A password was copied: it joins the history.
    Used(SecretString),
    /// Remove one password from the history, by its id.
    Forget(String),
    ClearHistory,
    /// Keep the history this many hours (0 turns it off).
    KeepFor(u32),
    SaveTemplate(String, PasswordRules),
    DeleteTemplate(String),
    /// How many logins use the password being tried: answer with
    /// [`GeneratorView::show_use_count`], giving back the number.
    CountUses(SecretString, u64),
    /// A copied password was wiped from the clipboard: say so.
    ClipboardCleared,
}

/// The breach check of the password being tried.
enum Breach {
    Idle,
    Checking,
    Found(u64),
    Clear,
    Failed(String),
}

/// What a tile opens: the choices that would make the page long, each in a sheet of its own.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sheet {
    Characters,
    Templates,
    Symbols,
    History,
    Check,
}

impl Sheet {
    fn title(self) -> &'static str {
        match self {
            Self::Characters => t("Characters"),
            Self::Templates => t("Templates"),
            Self::Symbols => t("Special characters"),
            Self::History => t("History"),
            Self::Check => t("Check a password"),
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Self::Characters => "Grid",
            Self::Templates => "Layers",
            Self::Symbols => "Code",
            Self::History => "History",
            Self::Check => "ShieldCheck",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Characters => "characters",
            Self::Templates => "templates",
            Self::Symbols => "symbols",
            Self::History => "history",
            Self::Check => "check",
        }
    }
}

pub struct GeneratorView {
    rules: PasswordRules,
    password: Option<SecretString>,
    clipboard_seconds: u32,
    copied: bool,
    /// When the current password started decoding out of random glyphs.
    scramble: Option<Instant>,
    /// The chosen symbols side by side, to edit by typing.
    symbols_input: Entity<InputState>,
    /// The vault's generator history, newest first, and how many hours it is kept (0 = off).
    history: Vec<GeneratedEntry>,
    history_hours: u32,
    /// The history entry shown in clear, and the one last copied.
    revealed: Option<String>,
    copied_entry: Option<String>,
    /// The vault's templates, by name.
    templates: Vec<GeneratorTemplate>,
    /// The name a new template is saved under.
    template_name: Entity<InputState>,
    /// "Try a password": the text lives only in the field (wiped when its sheet closes, the page
    /// hides or the vault locks); the rest is what was found about it.
    check_input: Entity<SecureInput>,
    check: Option<Analysis>,
    /// How many logins of the vault use it, once the vault has counted.
    check_uses: Option<usize>,
    breach: Breach,
    /// Goes up with every change of the tried text, so an answer about an older text is dropped.
    check_run: u64,
    _check_count: Option<Task<()>>,
    /// The sheet open over the page, how many have opened (each rises in anew), its scroll, and
    /// the focus it holds for Esc to close it.
    sheet: Option<Sheet>,
    sheet_serial: u64,
    sheet_scroll: gpui::ScrollHandle,
    sheet_focus: FocusHandle,
    /// Where the length slider was drawn, for a click on it.
    length_track: crate::slider::Track,
    _ticker: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<GeneratorEvent> for GeneratorView {}

/// The column's widest; a wider window centres it.
const COLUMN_WIDTH: f32 = 680.;

/// A tile's height: its title and what is chosen, one line each.
const TILE_HEIGHT: f32 = 48.;

/// The password box's height: two lines of the biggest type. A longer password takes smaller type
/// instead of a taller box, so nothing under it moves as the length changes.
const PASSWORD_BOX_HEIGHT: f32 = 78.;

/// The type size a password of `length` characters fits the box in (two lines down to 104
/// characters, three lines of the smallest up to the longest, 128, at the narrowest window).
fn password_type_size(length: usize) -> f32 {
    match length {
        0..=80 => 18.,
        81..=104 => 15.,
        _ => 12.5,
    }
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

/// The kinds of character on, in short, as the phones write them: "a–z · A–Z · 0–9 · !@#".
fn characters_summary(rules: &PasswordRules) -> String {
    let mut parts: Vec<String> = Vec::new();
    if rules.lowercase {
        parts.push("a–z".into());
    }
    if rules.uppercase {
        parts.push("A–Z".into());
    }
    if rules.digits {
        parts.push("0–9".into());
    }
    if rules.symbols {
        parts.push(symbol_chars(rules.symbol_mask).chars().take(3).collect());
    }
    parts.join(" · ")
}

impl GeneratorView {
    pub fn new(clipboard_seconds: u32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The profile's options, as the editor's generator and the phones keep them.
        let rules = crate::store::generator_options();
        let (symbols_input, typed) = crate::symbols::field(
            rules.symbol_mask,
            window,
            cx,
            |this: &Self| this.rules.symbol_mask,
            |this: &mut Self, mask, _, cx| this.change(cx, |rules| rules.symbol_mask = mask),
        );
        let template_name = cx.new(|cx| InputState::new(window, cx).placeholder(t("Template name")));
        let named = cx.subscribe_in(&template_name, window, |this: &mut Self, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.save_template(cx);
            }
        });
        let check_input = cx.new(|cx| SecureInput::new(t("Password"), cx));
        let tried = cx.subscribe(&check_input, |this: &mut Self, _, event: &SecureInputEvent, cx| {
            if matches!(event, SecureInputEvent::Changed) {
                this.check_changed(cx);
            }
        });
        Self {
            rules,
            password: generate(&rules).ok(),
            clipboard_seconds,
            copied: false,
            scramble: None,
            symbols_input,
            history: Vec::new(),
            history_hours: keycove_core::settings::GENERATOR_HISTORY_HOURS,
            revealed: None,
            copied_entry: None,
            templates: Vec::new(),
            template_name,
            check_input,
            check: None,
            check_uses: None,
            breach: Breach::Idle,
            check_run: 0,
            _check_count: None,
            sheet: None,
            sheet_serial: 0,
            sheet_scroll: gpui::ScrollHandle::new(),
            sheet_focus: cx.focus_handle(),
            length_track: Default::default(),
            _ticker: None,
            _subscriptions: vec![typed, named, tried],
        }
    }

    /// The vault's history, its keeping time and the templates, as they are now.
    pub fn show_prefs(&mut self, history: Vec<GeneratedEntry>, hours: u32, templates: Vec<GeneratorTemplate>, cx: &mut Context<Self>) {
        if self.revealed.as_ref().is_some_and(|id| !history.iter().any(|entry| &entry.id == id)) {
            self.revealed = None;
        }
        self.history = history;
        self.history_hours = hours;
        self.templates = templates;
        cx.notify();
    }

    /// Drops the history's passwords (the vault is locking).
    pub fn forget_prefs(&mut self, cx: &mut Context<Self>) {
        self.history.clear();
        self.templates.clear();
        self.revealed = None;
        self.copied_entry = None;
        self.sheet = None;
        self.clear_check(cx);
        cx.notify();
    }

    /// The page hides: its sheet closes, and a password being tried goes with it.
    pub fn page_hidden(&mut self, cx: &mut Context<Self>) {
        self.sheet = None;
        self.clear_check(cx);
        cx.notify();
    }

    /// Empties "Try a password" and forgets what was found (its sheet closes, the page hides, or
    /// the vault locks).
    pub fn clear_check(&mut self, cx: &mut Context<Self>) {
        if self.check_input.read(cx).is_empty() && self.check.is_none() {
            return;
        }
        self.check_input.update(cx, |input, cx| {
            input.clear();
            cx.notify();
        });
        self.check_run += 1;
        self.check = None;
        self.check_uses = None;
        self.breach = Breach::Idle;
        self._check_count = None;
        cx.notify();
    }

    /// The vault counted the logins using the tried password (`run` is the one it was asked in).
    pub fn show_use_count(&mut self, run: u64, count: usize, cx: &mut Context<Self>) {
        if run == self.check_run {
            self.check_uses = Some(count);
            cx.notify();
        }
    }

    /// The tried text changed: it is analysed at once (that is cheap and offline), the vault
    /// counts its uses a moment after typing stops, and the breach answer goes away (the check
    /// runs only on the button).
    fn check_changed(&mut self, cx: &mut Context<Self>) {
        self.check_run += 1;
        self.check_uses = None;
        self.breach = Breach::Idle;
        let text = self.check_input.read(cx).secret().expose_str().unwrap_or_default();
        self.check = (!text.is_empty()).then(|| analyze(text));
        self._check_count = self.check.is_some().then(|| {
            let run = self.check_run;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let _ = this.update(cx, |this, cx| {
                    if this.check_run == run {
                        let password = SecretString::new(this.check_input.read(cx).secret().expose_str().unwrap_or_default());
                        cx.emit(GeneratorEvent::CountUses(password, run));
                    }
                });
            })
        });
        cx.notify();
    }

    /// Asks Have I Been Pwned about the tried password, off the UI thread. Only the first five
    /// hex digits of its SHA-1 leave the device; it runs only when the button is pressed.
    fn check_breaches(&mut self, cx: &mut Context<Self>) {
        if matches!(self.breach, Breach::Checking) {
            return;
        }
        let password = SecretString::new(self.check_input.read(cx).secret().expose_str().unwrap_or_default());
        if password.expose().is_empty() {
            return;
        }
        let run = self.check_run;
        self.breach = Breach::Checking;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let count = cx
                .background_executor()
                .spawn(async move { keycove_drive::pwned::count_of(password.expose()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                // The text changed meanwhile: the answer is about something else.
                if this.check_run != run {
                    return;
                }
                this.breach = match count {
                    Ok(0) => Breach::Clear,
                    Ok(count) => Breach::Found(count),
                    Err(error) => Breach::Failed(error.to_string()),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// A template was saved: the name field empties.
    pub fn template_saved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.template_name.update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }

    pub fn set_clipboard_seconds(&mut self, seconds: u32) {
        self.clipboard_seconds = seconds;
    }

    /// Opens a tile's sheet over the page, with the focus in it so Esc closes it (in the checker's
    /// field, for the checker).
    fn open_sheet(&mut self, sheet: Sheet, window: &mut Window, cx: &mut Context<Self>) {
        self.sheet = Some(sheet);
        self.sheet_serial += 1;
        self.sheet_scroll = gpui::ScrollHandle::new();
        match sheet {
            Sheet::Check => self.check_input.read(cx).focus(window),
            _ => window.focus(&self.sheet_focus),
        }
        cx.notify();
    }

    /// Closes the sheet; a password tried in the checker goes with it, as on the phones.
    fn close_sheet(&mut self, cx: &mut Context<Self>) {
        if self.sheet.take() == Some(Sheet::Check) {
            self.clear_check(cx);
        }
        cx.notify();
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
        self.rules.length = PasswordRules::clamp_length(self.rules.length);
        if self.rules != before {
            self.rules = crate::store::save_generator_options(self.rules);
        }
        self.regenerate(cx);
    }

    /// A new length, from the slider, its steps or a preset; the same length changes nothing.
    fn set_length(&mut self, length: usize, cx: &mut Context<Self>) {
        let length = PasswordRules::clamp_length(length);
        if length != self.rules.length {
            self.change(cx, |rules| rules.length = length);
        }
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(password) = &self.password else {
            return;
        };
        let used = SecretString::new(password.expose());
        self.copy_secret(&used, cx);
        self.copied = true;
        self.copied_entry = None;
        cx.emit(GeneratorEvent::Used(used));
        cx.notify();
    }

    /// Puts a password on the clipboard and takes it off again after the set time, unless
    /// something else was copied meanwhile.
    fn copy_secret(&self, password: &SecretString, cx: &mut Context<Self>) {
        let token = crate::platform::copy_secret(password.expose(), cx);
        let seconds = self.clipboard_seconds;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(u64::from(seconds))).await;
            let cleared = cx.update(|cx| crate::platform::clear_clipboard_if_unchanged(token, cx)).unwrap_or(false);
            // The vault view, which holds this page, shows the toast.
            if cleared {
                let _ = this.update(cx, |_, cx| cx.emit(GeneratorEvent::ClipboardCleared));
            }
        })
        .detach();
    }

    /// Copies a password from the history (it stays where it is in the list).
    fn copy_entry(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(entry) = self.history.iter().find(|entry| entry.id == id) else {
            return;
        };
        self.copy_secret(&entry.password, cx);
        self.copied_entry = Some(id.to_owned());
        self.copied = false;
        cx.notify();
    }

    /// Applies a template's rules and makes a password with them.
    fn apply_template(&mut self, rules: PasswordRules, cx: &mut Context<Self>) {
        self.change(cx, |current| *current = rules);
    }

    fn save_template(&mut self, cx: &mut Context<Self>) {
        let name = self.template_name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        cx.emit(GeneratorEvent::SaveTemplate(name, self.rules));
    }

    /// The template whose rules are the ones in use, if any.
    fn matching_template(&self) -> Option<&GeneratorTemplate> {
        self.templates.iter().find(|template| same_rules(&template.rules, &self.rules))
    }

    // The page.

    /// The password, its strength, its length and the two actions: everything a visit needs.
    fn render_password(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let bits = self.rules.entropy_bits();
        let (label, color) = rating(bits);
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
        let password_box = div()
            .h(px(PASSWORD_BOX_HEIGHT))
            .flex_shrink_0()
            .px(px(14.))
            .py(px(10.))
            .rounded(px(8.))
            .bg(theme::sunken_fill())
            .border_1()
            .border_color(rgb(theme::LINE))
            .overflow_hidden()
            .flex()
            .items_center()
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .content_center()
                    .font_family(MONO)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(password_type_size(length)))
                    .line_height(px(password_type_size(length) * 1.4))
                    .children(characters.unwrap_or_default()),
            );
        // "84 bits · centuries": the time to crack it from a fast-hash leak, on the meter's line.
        let crack = crack_time_text(crack_times_of_bits(bits).offline_fast);
        let strength = div()
            .h(px(18.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(40.))
                    .h(px(3.))
                    .rounded_full()
                    .bg(rgb(theme::LINE))
                    .child(
                        div()
                            .h_full()
                            .w(relative(keycove_core::strength::meter_of_bits(bits).clamp(0.02, 1.)))
                            .rounded_full()
                            .bg(rgb(color)),
                    ),
            )
            .child(div().flex_shrink_0().text_size(px(12.)).text_color(rgb(color)).font_weight(FontWeight::MEDIUM).child(label))
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.))
                    .text_color(rgb(MUTE))
                    .font_family(MONO)
                    .child(format!("{} · {crack}", tr!("{bits} {bits|bit|bits}", bits = format!("{bits:.0}")))),
            );
        let (min, max) = (PasswordRules::MIN_LENGTH, PasswordRules::MAX_LENGTH);
        let now = self.rules.length;
        let preset = |length: usize, cx: &mut Context<Self>| {
            theme::choice(SharedString::from(format!("len-{length}")), now == length)
                .font_family(MONO)
                .child(length.to_string())
                .on_click(cx.listener(move |this, _, _, cx| this.set_length(length, cx)))
        };
        let step = |id: &'static str, glyph: &'static str, to: usize, enabled: bool, cx: &mut Context<Self>| {
            theme::icon_button(id, glyph, DIM)
                .when(!enabled, |button| button.opacity(0.35))
                .on_click(cx.listener(move |this, _, _, cx| this.set_length(to, cx)))
        };
        // "Length 20" with the common lengths on its right (never squeezed), and under it the
        // slider over every length, a step either way at its ends.
        let length_rows = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().text_size(px(12.5)).text_color(rgb(DIM)).child(t("Length")))
                    .child(
                        div()
                            .min_w(px(30.))
                            .font_family(MONO)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(17.))
                            .line_height(px(22.))
                            .child(now.to_string()),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .gap(px(6.))
                            .child(preset(16, cx))
                            .child(preset(20, cx))
                            .child(preset(32, cx)),
                    ),
            )
            .child(
                div()
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(step("shorter", "Minus", now.saturating_sub(1), now > min, cx))
                    .child(crate::slider::slider(
                        "gen-length",
                        (now - min) as u32,
                        (max - min) as u32,
                        &self.length_track,
                        cx,
                        move |this: &mut Self, index, _, cx| this.set_length(min + index as usize, cx),
                    ))
                    .child(step("longer", "Plus", now + 1, now < max, cx)),
            );
        let actions = div()
            .flex()
            .gap(px(10.))
            .child(
                theme::secondary_button("regenerate")
                    .flex_1()
                    .h(px(36.))
                    .child(icon("Refresh", DIM, 13.))
                    .child(t("Regenerate"))
                    .on_click(cx.listener(|this, _, _, cx| this.regenerate(cx))),
            )
            .child(
                primary_button("copy-generated", if self.copied { t("Copied") } else { t("Copy") })
                    .flex_1()
                    .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
            );
        panel()
            .rounded(px(10.))
            .px(px(16.))
            .py(px(14.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(password_box)
            .child(strength)
            .child(length_rows)
            .child(actions)
            .into_any_element()
    }

    /// A tile: what it holds, what is chosen in it, and a chevron; a click opens its sheet.
    fn tile(&self, sheet: Sheet, summary: String, cx: &mut Context<Self>) -> Stateful<Div> {
        theme::tabbable(div().id(SharedString::from(format!("gen-tile-{}", sheet.id()))))
            .flex_1()
            .min_w_0()
            .h(px(TILE_HEIGHT))
            .px(px(12.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .cursor_pointer()
            .hover(|style| style.bg(theme::hover()))
            .active(|style| style.bg(theme::pressed()))
            .child(icon(sheet.glyph(), DIM, 15.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(theme::one_line(sheet.title()).text_size(px(13.)).line_height(px(18.)).font_weight(FontWeight::MEDIUM))
                    .child(theme::one_line(summary).text_size(px(11.5)).line_height(px(16.)).text_color(rgb(MUTE))),
            )
            .child(icon("ChevronRight", MUTE, 14.))
            .on_click(cx.listener(move |this, _, window, cx| this.open_sheet(sheet, window, cx)))
    }

    /// The tiles, two by two and then the checker, as on the phones.
    fn render_tiles(&self, cx: &mut Context<Self>) -> AnyElement {
        let characters = characters_summary(&self.rules);
        let template = self.matching_template().map_or_else(|| t("Custom").to_owned(), |template| template.name.clone());
        let templates = match self.templates.len() {
            0 => template,
            count => format!("{template} · {}", tr!("{count} {count|template|templates}", count)),
        };
        let symbols = if self.rules.symbols {
            let mask = self.rules.symbol_mask;
            let count = tr!("{count} {count|character|characters}", count = mask.count_ones());
            match SYMBOL_PRESETS.iter().find(|(_, chars)| symbol_mask(chars) == mask) {
                Some((name, _)) => format!("{} · {count}", t(name)),
                None => count,
            }
        } else {
            t("Off").to_owned()
        };
        let history = match self.history_hours {
            0 => keep_label(0).to_owned(),
            hours => format!("{} · {}", tr!("{count} {count|password|passwords}", count = self.history.len()), keep_label(hours)),
        };
        let line = |first: Stateful<Div>, second: Option<Stateful<Div>>| {
            div()
                .flex()
                .child(first)
                .children(second.map(|second| {
                    div().flex().flex_1().min_w_0().child(div().w(px(1.)).my(px(12.)).mx(px(2.)).bg(rgb(theme::LINE))).child(second)
                }))
        };
        let rule = || div().h(px(1.)).mx(px(10.)).bg(rgb(theme::LINE));
        panel()
            .rounded(px(10.))
            .p(px(4.))
            .flex()
            .flex_col()
            .child(line(self.tile(Sheet::Characters, characters, cx), Some(self.tile(Sheet::Templates, templates, cx))))
            .child(rule())
            .child(line(self.tile(Sheet::Symbols, symbols, cx), Some(self.tile(Sheet::History, history, cx))))
            .child(rule())
            .child(line(self.tile(Sheet::Check, t("Strength, crack time and breaches").to_owned(), cx), None))
            .into_any_element()
    }

    // The sheets.

    /// The sheet over the page: it rises from the bottom only as high as it needs (scrolling
    /// past the page's height), over a light shade so the password above stays readable while
    /// its choices change. Esc, the close button or a click outside closes it.
    fn render_sheet(&self, sheet: Sheet, cx: &mut Context<Self>) -> AnyElement {
        let body = match sheet {
            Sheet::Characters => self.render_characters(cx),
            Sheet::Templates => self.render_templates(cx),
            Sheet::Symbols => self.render_symbols(cx),
            Sheet::History => self.render_history(cx),
            Sheet::Check => self.render_check(cx),
        };
        let header = div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(18.))
            .pr(px(10.))
            .pt(px(12.))
            .pb(px(8.))
            .child(icon(sheet.glyph(), DIM, 15.))
            .child(div().flex_1().min_w_0().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(sheet.title()))
            .child(theme::icon_button("generator-sheet-close", "X", DIM).on_click(cx.listener(|this, _, _, cx| this.close_sheet(cx))));
        let pane = theme::float_pane()
            .w_full()
            .max_w(px(COLUMN_WIDTH))
            .min_h_0()
            .flex_shrink()
            .rounded(px(12.))
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(header)
            .child(
                div()
                    .relative()
                    .min_h_0()
                    .flex_shrink()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("generator-sheet-body")
                            .track_scroll(&self.sheet_scroll)
                            .min_h_0()
                            .flex_shrink()
                            .overflow_y_scroll()
                            .child(div().px(px(18.)).pt(px(4.)).pb(px(18.)).child(body)),
                    )
                    .child(div().absolute().top_0().left_0().right_0().bottom_0().child(Scrollbar::vertical(&self.sheet_scroll))),
            );
        div()
            .id("generator-sheet")
            .absolute()
            // Over the page's margins too (`VaultView::render`'s `page`): the whole content area.
            .top(px(-20.))
            .left(px(-24.))
            .right(px(-24.))
            .bottom(px(-16.))
            .occlude()
            .track_focus(&self.sheet_focus)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.close_sheet(cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.close_sheet(cx);
                }),
            )
            .flex()
            .flex_col()
            .justify_end()
            .items_center()
            .px(px(24.))
            .pt(px(20.))
            .pb(px(16.))
            .child(div().absolute().inset_0().bg(theme::alpha(theme::BG, if theme::is_light() { 0.18 } else { 0.4 })))
            .child(crate::motion::enter(pane, SharedString::from(format!("generator-sheet-{}", self.sheet_serial)), 12.))
            .into_any_element()
    }

    /// A character class on or off, as a row with a switch.
    fn class_toggle(&self, id: &'static str, label: &'static str, on: bool, edit: fn(&mut PasswordRules), cx: &mut Context<Self>) -> Stateful<Div> {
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
        .child(div().flex_1().min_w_0().text_size(px(12.5)).child(label))
        .on_click(cx.listener(move |this, _, _, cx| {
            crate::motion::flipped();
            this.change(cx, edit)
        }))
    }

    fn render_characters(&self, cx: &mut Context<Self>) -> AnyElement {
        let rules = self.rules;
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(self.class_toggle("lower", t("Lowercase letters (a–z)"), rules.lowercase, |r| r.lowercase = !r.lowercase, cx))
            .child(self.class_toggle("upper", t("Uppercase letters (A–Z)"), rules.uppercase, |r| r.uppercase = !r.uppercase, cx))
            .child(self.class_toggle("digits", t("Numbers (0–9)"), rules.digits, |r| r.digits = !r.digits, cx))
            .child(self.class_toggle("symbols", t("Symbols (!@#…)"), rules.symbols, |r| r.symbols = !r.symbols, cx))
            .child(self.class_toggle(
                "ambiguous",
                t("Exclude similar characters (0 O 1 l I)"),
                rules.avoid_ambiguous,
                |r| r.avoid_ambiguous = !r.avoid_ambiguous,
                cx,
            ))
            .into_any_element()
    }

    /// Symbols on or off, and which: presets, the field and one key per symbol.
    fn render_symbols(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(self.class_toggle("symbols-on", t("Symbols (!@#…)"), self.rules.symbols, |r| r.symbols = !r.symbols, cx))
            .when(self.rules.symbols, |column| {
                column.child(crate::symbols::picker(
                    "gen-symbols",
                    self.rules.symbol_mask,
                    &self.symbols_input,
                    cx,
                    |this: &mut Self, mask, _, cx| this.change(cx, |rules| rules.symbol_mask = mask),
                ))
            })
            .into_any_element()
    }

    /// The templates, one per row (a click applies it and closes the sheet; the bin deletes it),
    /// and the rules in use saved under a name.
    fn render_templates(&self, cx: &mut Context<Self>) -> AnyElement {
        let matching = self.matching_template().map(|template| template.id.clone());
        let rows = self.templates.iter().enumerate().map(|(index, template)| {
            let on = matching.as_deref() == Some(template.id.as_str());
            let rules = template.rules;
            let id = template.id.clone();
            theme::tabbable(div().id(SharedString::from(format!("template-{index}"))))
                .h(px(44.))
                .pl(px(10.))
                .pr(px(4.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .gap(px(8.))
                .cursor_pointer()
                .when(on, |row| row.bg(theme::selected()))
                .hover(|style| style.bg(theme::hover()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(theme::one_line(template.name.clone()).text_size(px(13.)).line_height(px(18.)).font_weight(FontWeight::MEDIUM))
                        .child(
                            theme::one_line(format!("{} · {}", rules.length, characters_summary(&rules)))
                                .text_size(px(11.5))
                                .line_height(px(16.))
                                .text_color(rgb(MUTE)),
                        ),
                )
                .when(on, |row| row.child(icon("Check", accent_text(), 14.)))
                .child(
                    theme::icon_button(SharedString::from(format!("template-delete-{index}")), "Trash", DIM).on_click(cx.listener(
                        move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(GeneratorEvent::DeleteTemplate(id.clone()));
                        },
                    )),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.apply_template(rules, cx);
                    this.close_sheet(cx);
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .when(self.templates.is_empty(), |column| {
                column.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(DIM))
                        .child(t("Save the settings a site needs as a template, then bring them back in one tap.")),
                )
            })
            .when(!self.templates.is_empty(), |column| column.child(div().flex().flex_col().gap(px(2.)).children(rows)))
            .child(div().h(px(1.)).bg(rgb(theme::LINE)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().child(Input::new(&self.template_name).h(px(32.)).text_size(px(13.))))
                    .child(
                        primary_button("template-save", t("Save as template"))
                            .h(px(32.))
                            .flex_shrink_0()
                            .on_click(cx.listener(|this, _, _, cx| this.save_template(cx))),
                    ),
            )
            .into_any_element()
    }

    /// The passwords copied or used lately, with how long they are kept.
    fn render_history(&self, cx: &mut Context<Self>) -> AnyElement {
        let keep = |hours: u32| {
            theme::choice(SharedString::from(format!("keep-{hours}")), self.history_hours == hours)
                .child(keep_label(hours))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.history_hours != hours {
                        cx.emit(GeneratorEvent::KeepFor(hours));
                    }
                }))
        };
        let choices: Vec<_> = keycove_core::settings::GENERATOR_HISTORY_CHOICES.into_iter().map(keep).collect();
        let rows = self.history.iter().enumerate().map(|(index, entry)| {
            let shown = self.revealed.as_deref() == Some(entry.id.as_str());
            let copied = self.copied_entry.as_deref() == Some(entry.id.as_str());
            let text: SharedString = if shown { entry.password.expose().to_owned().into() } else { "•".repeat(16).into() };
            let (reveal_id, copy_id, forget_id) = (entry.id.clone(), entry.id.clone(), entry.id.clone());
            div()
                .id(SharedString::from(format!("history-{index}")))
                .h(px(38.))
                .px(px(10.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .gap(px(8.))
                .hover(|style| style.bg(theme::hover()))
                .child(
                    theme::one_line(text)
                        .flex_1()
                        .min_w_0()
                        .font_family(MONO)
                        .text_size(px(12.5))
                        .text_color(rgb(if shown { TEXT } else { DIM })),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.))
                        .text_color(rgb(MUTE))
                        .child(crate::vault_view::relative_time(entry.at)),
                )
                .child(
                    theme::icon_button(SharedString::from(format!("history-reveal-{index}")), if shown { "EyeOff" } else { "Eye" }, DIM)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.revealed = if this.revealed.as_deref() == Some(reveal_id.as_str()) { None } else { Some(reveal_id.clone()) };
                            cx.notify();
                        })),
                )
                .child(
                    theme::icon_button(SharedString::from(format!("history-copy-{index}")), if copied { "Check" } else { "Copy" }, if copied { SUCCESS } else { DIM })
                        .on_click(cx.listener(move |this, _, _, cx| this.copy_entry(&copy_id, cx))),
                )
                .child(
                    theme::icon_button(SharedString::from(format!("history-forget-{index}")), "Trash", DIM)
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(GeneratorEvent::Forget(forget_id.clone())))),
                )
        });
        let count = self.history.len();
        let empty = if self.history_hours == 0 {
            Some(t("History is off"))
        } else if count == 0 {
            Some(t("Passwords you copy or use from the generator appear here."))
        } else {
            None
        };
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(div().text_size(px(12.)).text_color(rgb(DIM)).mr(px(2.)).child(t("Keep for")))
                    .children(choices),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(MUTE))
                    .child(t("Synced with your vault; deleted automatically after the chosen time.")),
            )
            .children(empty.map(|text| div().py(px(6.)).text_size(px(12.)).text_color(rgb(DIM)).child(text)))
            .when(count > 0, |column| {
                column.child(div().flex().flex_col().gap(px(2.)).children(rows)).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(11.5))
                                .text_color(rgb(MUTE))
                                .child(tr!("{count} {count|password|passwords}", count)),
                        )
                        .child(
                            theme::secondary_button("history-clear")
                                .h(px(28.))
                                .child(icon("Trash", DIM, 12.))
                                .child(t("Clear history"))
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(GeneratorEvent::ClearHistory))),
                        ),
                )
            })
            .into_any_element()
    }
}

/// A keeping time's name.
fn keep_label(hours: u32) -> &'static str {
    match hours {
        0 => t("Off"),
        1 => t("1 hour"),
        24 => t("24 hours"),
        168 => t("7 days"),
        _ => t("30 days"),
    }
}

/// A generated password's rating by its entropy (`keycove_core::strength::rating_of_bits`) and
/// the colour it is shown in.
pub(crate) fn rating(bits: f64) -> (&'static str, u32) {
    let strength = keycove_core::strength::rating_of_bits(bits);
    (strength.label(), strength_color(strength))
}

/// The colour a strength is shown in.
fn strength_color(strength: Strength) -> u32 {
    match strength {
        Strength::VeryStrong | Strength::Strong => SUCCESS,
        Strength::Fair => WARN,
        _ => DANGER,
    }
}

/// "Cracked in: …" for passwords of `bits` of entropy: the time against a leaked database with
/// a fast hash, the worst of the cases.
pub(crate) fn crack_line(bits: f64) -> String {
    tr!("Cracked in: {time}", time = crack_time_text(crack_times_of_bits(bits).offline_fast))
}

/// A section's heading in the checker.
fn check_heading(text: &'static str) -> gpui::Div {
    div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(text)
}

/// A line with a coloured icon in front.
fn check_line(glyph: &'static str, color: u32, text: impl Into<SharedString>) -> gpui::Div {
    div()
        .flex()
        .items_start()
        .gap(px(8.))
        .child(div().pt(px(2.)).child(icon(glyph, color, 13.)))
        .child(div().flex_1().min_w_0().text_size(px(12.)).text_color(rgb(if color == MUTE { DIM } else { color })).child(text.into()))
}

impl GeneratorView {
    /// "Try a password": a masked field, then how strong the text is, how long it takes to crack,
    /// what to improve and whether it is reused or breached.
    fn render_check(&self, cx: &mut Context<Self>) -> AnyElement {
        let details = self.check.as_ref().map(|analysis| {
            let estimate = analysis.estimate;
            let color = strength_color(estimate.strength);
            let times = analysis.crack_times();
            let rows = Scenario::ALL.map(|scenario| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(24.))
                    .child(div().flex_1().min_w_0().text_size(px(12.)).text_color(rgb(DIM)).child(scenario.label()))
                    .child(div().flex_shrink_0().font_family(MONO).text_size(px(12.)).child(crack_time_text(times.get(scenario))))
            });
            let findings: Vec<gpui::Div> = if analysis.findings.is_empty() {
                vec![check_line("ShieldCheck", SUCCESS, t("No common patterns found."))]
            } else {
                analysis.findings.iter().map(|finding| check_line("Alert", WARN, finding.message())).collect()
            };
            let uses = self.check_uses.map(|count| match count {
                0 => check_line("Check", SUCCESS, t("Not used in your vault")),
                count => check_line("Layers", WARN, tr!("Used by {count} {count|item|items} in your vault", count)),
            });
            let breach = match &self.breach {
                Breach::Idle | Breach::Checking => None,
                Breach::Found(count) => Some(check_line(
                    "Alert",
                    DANGER,
                    tr!("Seen {count} {count|time|times} in known data breaches", count = crate::vault_view::thousands(*count)),
                )),
                Breach::Clear => Some(check_line("ShieldCheck", SUCCESS, t("Not found in known data breaches"))),
                Breach::Failed(reason) => Some(check_line("Alert", MUTE, tr!("Couldn’t check: {reason}", reason))),
            };
            let checking = matches!(self.breach, Breach::Checking);
            let divider = || div().h(px(1.)).bg(rgb(theme::LINE));
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(theme::bar(estimate.fraction(), color, 120., 3.))
                        .child(div().text_size(px(12.)).text_color(rgb(color)).font_weight(FontWeight::MEDIUM).child(estimate.label()))
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(MUTE))
                                .font_family(MONO)
                                .child(tr!("{bits} {bits|bit|bits}", bits = format!("{:.0}", estimate.bits))),
                        ),
                )
                .child(divider())
                .child(div().flex().flex_col().gap(px(4.)).child(check_heading(t("Time to crack"))).children(rows))
                .child(divider())
                .child(div().flex().flex_col().gap(px(6.)).child(check_heading(t("What to improve"))).children(findings))
                .child(divider())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(check_heading(t("Risk check")))
                        .children(uses)
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(10.))
                                .child(
                                    theme::secondary_button("check-breaches")
                                        .h(px(30.))
                                        .flex_shrink_0()
                                        .when(checking, |button| button.opacity(0.6))
                                        .child(icon("Search", DIM, 12.))
                                        .child(if checking { t("Checking…") } else { t("Check breaches") })
                                        .on_click(cx.listener(|this, _, _, cx| this.check_breaches(cx))),
                                )
                                .children(breach.map(|line| line.flex_1().min_w(px(200.)))),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(MUTE))
                                .child(t("Only the first 5 characters of the password’s SHA-1 hash leave this device.")),
                        ),
                )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(DIM))
                    .child(t("Type a password to see how strong it is. It stays on this device and isn’t saved.")),
            )
            .child(div().flex().child(self.check_input.clone()))
            .children(details)
            .into_any_element()
    }
}

impl Render for GeneratorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::symbols::follow(&self.symbols_input, self.rules.symbol_mask, window, cx);
        // The history hides what expired since it was read, as the vault's own listing would.
        if self.history_hours > 0 {
            let cutoff = keycove_core::now_ms() - i64::from(self.history_hours) * 3_600_000;
            self.history.retain(|entry| entry.at >= cutoff);
        }
        let password = self.render_password(cx);
        let tiles = self.render_tiles(cx);
        let sheet = self.sheet.map(|sheet| self.render_sheet(sheet, cx));
        // Nothing scrolls: the column fits the smallest window (860 × 560: about 564 × 484 here),
        // centred once the window is wider than it.
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .w_full()
                    .max_w(px(COLUMN_WIDTH))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(15.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t("Password generator")),
                    )
                    .child(password)
                    .child(tiles),
            )
            .children(sheet)
    }
}
