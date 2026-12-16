//! Adding and editing items.
//!
//! The form fields are ordinary GPUI text inputs, so values typed here live in their buffers
//! until the form closes. Only the master password has the stricter treatment.

use crate::theme::{self, ACCENT_TEXT, DANGER, DIM, MUTE, icon, primary_button};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Entity, EventEmitter, FontWeight, SharedString, Subscription, Task, Window, div, rgb,
};
use crate::theme::px;
use gpui_component::input::{Input, InputEvent, InputState};
use keycove_core::generator::{PasswordRules, generate};
use keycove_core::model::{BackupCode, Card, Details, Identity, ItemKind, Overview, PastPassword, UrlMatch};
use keycove_core::totp::Totp;
use keycove_core::{ItemId, SecretString};
use std::cell::RefCell;
use std::time::{Duration, Instant};

pub enum EditorEvent {
    Cancel,
    /// The details travel in a cell so the receiver can take them without cloning secrets.
    Save(Option<ItemId>, Box<Overview>, Box<RefCell<Option<Details>>>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Title,
    Username,
    Password,
    Url,
    Totp,
    BackupCodes,
    Notes,
    Account,
    Holder,
    Number,
    Expiry,
    Cvv,
    Pin,
    FullName,
    Email,
    Phone,
    Address,
    City,
    PostalCode,
    Country,
}

impl Field {
    fn label(self) -> &'static str {
        match self {
            Field::Title => "Başlık",
            Field::Username => "Kullanıcı adı veya e-posta",
            Field::Password => "Parola",
            Field::Url => "Web sitesi",
            Field::Totp => "Doğrulayıcı (otpauth:// bağlantısı veya gizli anahtar)",
            Field::BackupCodes => "Yedek kodlar (2FA)",
            Field::Notes => "Notlar",
            Field::Account => "Hesap",
            Field::Holder => "Kart sahibi",
            Field::Number => "Kart numarası",
            Field::Expiry => "Son kullanma (AA/YY)",
            Field::Cvv => "Güvenlik kodu",
            Field::Pin => "PIN",
            Field::FullName => "Ad soyad",
            Field::Email => "E-posta",
            Field::Phone => "Telefon",
            Field::Address => "Adres",
            Field::City => "Şehir",
            Field::PostalCode => "Posta kodu",
            Field::Country => "Ülke",
        }
    }

    fn masked(self) -> bool {
        matches!(self, Field::Password | Field::Cvv | Field::Pin | Field::Totp)
    }
}

fn fields_for(kind: ItemKind) -> &'static [Field] {
    match kind {
        ItemKind::Login => &[Field::Title, Field::Username, Field::Password, Field::Url, Field::Totp, Field::BackupCodes, Field::Notes],
        ItemKind::Authenticator => &[Field::Title, Field::Account, Field::Totp, Field::BackupCodes, Field::Notes],
        // The title comes after the number, which can name the card by itself.
        ItemKind::Card => &[Field::Number, Field::Holder, Field::Expiry, Field::Cvv, Field::Pin, Field::Title, Field::Notes],
        ItemKind::Identity => &[
            Field::Title,
            Field::FullName,
            Field::Email,
            Field::Phone,
            Field::Address,
            Field::City,
            Field::PostalCode,
            Field::Country,
            Field::Notes,
        ],
        _ => &[Field::Title, Field::Notes],
    }
}

const KINDS: [(ItemKind, &str, &str); 5] = [
    (ItemKind::Login, "User", "Giriş"),
    (ItemKind::Authenticator, "Clock", "Doğrulayıcı"),
    (ItemKind::Card, "Card", "Kart"),
    (ItemKind::Identity, "Identity", "Kimlik"),
    (ItemKind::Note, "Note", "Not"),
];

pub struct Editor {
    id: Option<ItemId>,
    kind: ItemKind,
    original: Option<Overview>,
    old_password: Option<SecretString>,
    old_history: Vec<PastPassword>,
    /// The codes as loaded, so the ones marked used stay marked after an edit.
    old_codes: Vec<BackupCode>,
    inputs: Vec<(Field, Entity<InputState>)>,
    error: Option<SharedString>,
    /// The title last filled in from the card number; a title typed by hand is never replaced.
    auto_title: Option<String>,
    /// The card's kind and virtual flag when the person corrected what the number says.
    card_kind: Option<crate::cards::Kind>,
    card_virtual: Option<bool>,
    /// The expiry's length before the last change, to tell typing from deleting.
    expiry_length: usize,
    /// What "Üret" makes, and whether its options are showing.
    rules: PasswordRules,
    rules_open: bool,
    /// In a window of its own (a login added from the browser): no header and no kind picker.
    compact: bool,
    /// How narrowly the browser matches this login's addresses.
    url_match: UrlMatch,
    /// The browser fills this login by itself when its page opens.
    autofill: bool,
    /// The page a login from the browser was started on, for a full-address match.
    page_url: Option<String>,
    /// A generated password decoding into the field, and when it started.
    scramble: Option<(SecretString, Instant)>,
    _scramble_task: Option<Task<()>>,
    /// Redraws the card picture as its fields are typed.
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<EditorEvent> for Editor {}

impl Editor {
    pub fn new(
        existing: Option<(ItemId, Overview, Details)>,
        kind: ItemKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let all = [
            Field::Title,
            Field::Username,
            Field::Password,
            Field::Url,
            Field::Totp,
            Field::BackupCodes,
            Field::Notes,
            Field::Account,
            Field::Holder,
            Field::Number,
            Field::Expiry,
            Field::Cvv,
            Field::Pin,
            Field::FullName,
            Field::Email,
            Field::Phone,
            Field::Address,
            Field::City,
            Field::PostalCode,
            Field::Country,
        ];
        let inputs = all
            .into_iter()
            .map(|field| {
                let input = cx.new(|cx| {
                    let state = InputState::new(window, cx);
                    let state = if field == Field::Notes {
                        state.auto_grow(3, 10)
                    } else if field == Field::BackupCodes {
                        state.auto_grow(2, 10)
                    } else {
                        state.masked(field.masked())
                    };
                    // Card fields only take what fits them; the rest is refused as it is typed.
                    let state = match field {
                        Field::Number => state.validate(|text, _| crate::cards::number_input_ok(text)),
                        Field::Expiry => state.validate(|text, _| crate::cards::expiry_input_ok(text)),
                        Field::Cvv => state.validate(|text, _| crate::cards::code_input_ok(text, 4)),
                        Field::Pin => state.validate(|text, _| crate::cards::code_input_ok(text, 8)),
                        Field::Holder => state.validate(|text, _| crate::cards::holder_input_ok(text)),
                        _ => state,
                    };
                    state.placeholder(match field {
                        Field::Number => "0000 0000 0000 0000",
                        Field::Expiry => "AA/YY",
                        Field::Cvv => "3 ya da 4 rakam",
                        Field::Holder => "Kartın üstündeki gibi",
                        Field::BackupCodes => "Sitenin verdiği kodlar, her satıra bir tane",
                        _ => field.label(),
                    })
                });
                (field, input)
            })
            .collect::<Vec<(Field, Entity<InputState>)>>();
        let subscriptions = inputs
            .iter()
            .filter(|(field, _)| matches!(field, Field::Number | Field::Holder | Field::Expiry | Field::Url))
            .map(|(field, input)| {
                let field = *field;
                cx.subscribe_in(input, window, move |this: &mut Self, _, event: &InputEvent, window, cx| {
                    if !matches!(event, InputEvent::Change) {
                        return;
                    }
                    if field == Field::Number {
                        this.name_card(window, cx);
                    }
                    if field == Field::Expiry {
                        this.tidy_expiry(window, cx);
                    }
                    cx.notify();
                })
            })
            .collect();
        let mut editor = Self {
            id: None,
            kind: existing.as_ref().map_or(kind, |(_, overview, _)| overview.kind),
            original: None,
            old_password: None,
            old_history: Vec::new(),
            old_codes: Vec::new(),
            inputs,
            error: None,
            auto_title: None,
            card_kind: None,
            card_virtual: None,
            expiry_length: 0,
            rules: PasswordRules::default(),
            rules_open: false,
            compact: false,
            url_match: UrlMatch::Domain,
            autofill: true,
            page_url: None,
            scramble: None,
            _scramble_task: None,
            _subscriptions: subscriptions,
        };
        if let Some((id, overview, details)) = existing {
            editor.fill(id, overview, details, window, cx);
        }
        editor.focus_first(window, cx);
        editor
    }

    /// Puts the cursor in the form's first field.
    fn focus_first(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = fields_for(self.kind).first().and_then(|&field| self.input(field)) {
            input.update(cx, |input, cx| input.focus(window, cx));
        }
    }

    /// Puts the slash into the expiry as it is typed, and pads a single-digit month.
    fn tidy_expiry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.value(Field::Expiry, cx);
        let growing = text.len() > self.expiry_length;
        self.expiry_length = text.len();
        if let Some(tidy) = crate::cards::tidy_expiry(&text, growing) {
            self.expiry_length = tidy.len();
            self.set(Field::Expiry, &tidy, window, cx);
        }
    }

    /// Names a card after its bank and program while the title is empty or still our own suggestion.
    fn name_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.kind != ItemKind::Card {
            return;
        }
        let title = self.value(Field::Title, cx);
        if !title.is_empty() && self.auto_title.as_deref() != Some(title.as_str()) {
            return;
        }
        let number = zeroize::Zeroizing::new(self.value(Field::Number, cx));
        let suggestion = crate::cards::suggested_title(&number).unwrap_or_default();
        if suggestion != title {
            self.set(Field::Title, &suggestion, window, cx);
        }
        self.auto_title = (!suggestion.is_empty()).then_some(suggestion);
    }

    fn input(&self, field: Field) -> Option<&Entity<InputState>> {
        self.inputs.iter().find(|(f, _)| *f == field).map(|(_, input)| input)
    }

    fn value(&self, field: Field, cx: &Context<Self>) -> String {
        // While a generated password decodes, the field shows glyphs; the password is this.
        if field == Field::Password
            && let Some((password, _)) = &self.scramble
        {
            return password.expose().to_owned();
        }
        self.input(field)
            .map(|input| input.read(cx).value().trim().to_owned())
            .unwrap_or_default()
    }

    fn secret(&self, field: Field, cx: &Context<Self>) -> Option<SecretString> {
        let value = self.value(field, cx);
        (!value.is_empty()).then(|| SecretString::from_string(value))
    }

    fn set(&self, field: Field, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = self.input(field) {
            let value = value.to_owned();
            input.update(cx, |input, cx| input.set_value(value, window, cx));
        }
    }

    fn fill(&mut self, id: ItemId, overview: Overview, details: Details, window: &mut Window, cx: &mut Context<Self>) {
        self.id = Some(id);
        self.url_match = UrlMatch::of(&overview);
        self.autofill = overview.autofill();
        self.set(Field::Title, &overview.title, window, cx);
        self.set(Field::Url, &overview.urls.join(", "), window, cx);
        if overview.kind == ItemKind::Authenticator {
            self.set(Field::Account, &overview.subtitle, window, cx);
        }
        let text = |value: &Option<SecretString>| value.as_ref().map(|v| v.expose().to_owned()).unwrap_or_default();
        self.set(Field::Username, &text(&details.username), window, cx);
        self.set(Field::Password, &text(&details.password), window, cx);
        self.set(Field::Notes, &text(&details.notes), window, cx);
        self.set(Field::BackupCodes, &BackupCode::text(&details.backup_codes), window, cx);
        if let Some(totp) = &details.totp {
            self.set(Field::Totp, &totp_to_uri(totp, &overview.title), window, cx);
        }
        if let Some(card) = &details.card {
            self.set(Field::Holder, &text(&card.holder), window, cx);
            self.set(Field::Number, &text(&card.number), window, cx);
            self.set(Field::Expiry, &text(&card.expiry), window, cx);
            self.set(Field::Cvv, &text(&card.cvv), window, cx);
            self.set(Field::Pin, &text(&card.pin), window, cx);
            // A title that was our suggestion keeps following the number.
            let suggestion = card.number.as_ref().and_then(|number| crate::cards::suggested_title(number.expose()));
            if suggestion.as_deref() == Some(overview.title.as_str()) {
                self.auto_title = suggestion;
            }
            // Keep earlier corrections; values that match the number stay automatic.
            let info = crate::cards::lookup(&text(&card.number));
            self.card_kind = crate::cards::stamped_kind(&overview.extra).filter(|kind| Some(*kind) != info.kind);
            self.card_virtual = crate::cards::stamped_virtual(&overview.extra).filter(|on| *on != info.virtual_only);
        }
        if let Some(identity) = &details.identity {
            self.set(Field::FullName, &text(&identity.full_name), window, cx);
            self.set(Field::Email, &text(&identity.email), window, cx);
            self.set(Field::Phone, &text(&identity.phone), window, cx);
            self.set(Field::Address, &text(&identity.address), window, cx);
            self.set(Field::City, &text(&identity.city), window, cx);
            self.set(Field::PostalCode, &text(&identity.postal_code), window, cx);
            self.set(Field::Country, &text(&identity.country), window, cx);
        }
        let Details {
            password,
            password_history,
            backup_codes,
            ..
        } = details;
        self.old_password = password;
        self.old_history = password_history;
        self.old_codes = backup_codes;
        self.original = Some(overview);
    }

    /// Makes a password and lets it decode into the field out of random glyphs, left to right,
    /// as on the generator page.
    fn generate_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(password) = generate(&self.rules) else {
            return;
        };
        if let Some(input) = self.input(Field::Password) {
            input.update(cx, |input, cx| input.set_masked(false, window, cx));
        }
        if crate::motion::reduced() {
            self.scramble = None;
            self._scramble_task = None;
            self.set(Field::Password, password.expose(), window, cx);
            return;
        }
        self.scramble = Some((password, Instant::now()));
        self._scramble_task = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(30)).await;
                let running = this.update_in(cx, |this, window, cx| this.scramble_step(window, cx)).unwrap_or(false);
                if !running {
                    break;
                }
            }
        }));
        self.scramble_step(window, cx);
    }

    /// Shows the next frame of the decode; false once the real password is in the field.
    fn scramble_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((password, start)) = &self.scramble else {
            return false;
        };
        let length = password.expose().chars().count();
        let Some((settled, frame)) = crate::generator_view::scramble_progress(start.elapsed(), length) else {
            if let Some((password, _)) = self.scramble.take() {
                self.set(Field::Password, password.expose(), window, cx);
            }
            return false;
        };
        let pool = crate::generator_view::glyph_pool(&self.rules);
        let shown: zeroize::Zeroizing<String> = zeroize::Zeroizing::new(
            password
                .expose()
                .chars()
                .enumerate()
                .map(|(index, c)| if index < settled { c } else { crate::generator_view::glyph(&pool, index, frame) })
                .collect(),
        );
        self.set(Field::Password, &shown, window, cx);
        true
    }

    fn set_url_match(&mut self, mode: UrlMatch, window: &mut Window, cx: &mut Context<Self>) {
        self.url_match = mode;
        // A full-address match needs the path: take the page the login was started on.
        if mode == UrlMatch::Prefix
            && let Some(page) = self.page_url.clone()
        {
            let current = self.value(Field::Url, cx);
            if current.is_empty() || !current[current.find("://").map_or(0, |at| at + 3)..].contains('/') {
                self.set(Field::Url, &page, window, cx);
            }
        }
        cx.notify();
    }

    /// Domain, host or address prefix, under the website field.
    fn render_url_match(&self, cx: &mut Context<Self>) -> AnyElement {
        let url = self.value(Field::Url, cx);
        let url = url.split(',').next().unwrap_or_default().trim();
        let host = keycove_core::model::host_of(url);
        let domain = keycove_core::model::registrable_domain(url);
        let explain = match self.url_match {
            UrlMatch::Domain if !domain.is_empty() => format!("{domain} ve tüm alt alan adlarında önerilir."),
            UrlMatch::Domain => "Sitenin tüm alt alan adlarında önerilir.".to_owned(),
            UrlMatch::Host if !host.is_empty() => format!("Yalnızca {host} üzerinde önerilir."),
            UrlMatch::Host => "Yalnızca bu alt alan adında önerilir.".to_owned(),
            UrlMatch::Prefix => "Yalnızca bu adresle başlayan sayfalarda önerilir.".to_owned(),
        };
        let choice = |mode: UrlMatch, label: &'static str| {
            theme::choice(SharedString::from(format!("match-{}", mode.key())), self.url_match == mode)
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| this.set_url_match(mode, window, cx)))
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .child(div().text_size(px(11.5)).text_color(rgb(DIM)).mr(px(2.)).child("Tarayıcıda eşleşme"))
            .child(choice(UrlMatch::Domain, "Alan adı"))
            .child(choice(UrlMatch::Host, "Alt alan adı"))
            .child(choice(UrlMatch::Prefix, "Tam adres"))
            .child(div().w_full().text_size(px(11.)).text_color(rgb(MUTE)).child(explain))
            .child(
                theme::tabbable(div().id("autofill"))
                    .w_full()
                    .mt(px(4.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .child(theme::toggle(self.autofill))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_size(px(12.5)).child("Otomatik doldur"))
                            .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(if self.autofill {
                                "Sayfa açılınca boş kullanıcı adı ve parola alanları kendiliğinden dolar."
                            } else {
                                "Yalnız Keycove menüsünden seçince doldurulur."
                            })),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        crate::motion::flipped();
                        this.autofill = !this.autofill;
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    /// Changes the generator's rules (keeping one kind of character on) and makes a new password.
    fn change_rules(&mut self, edit: impl FnOnce(&mut PasswordRules), window: &mut Window, cx: &mut Context<Self>) {
        let before = self.rules;
        edit(&mut self.rules);
        if !(self.rules.lowercase || self.rules.uppercase || self.rules.digits || self.rules.symbols) {
            self.rules = before;
            return;
        }
        self.rules.length = self.rules.length.clamp(8, 64);
        self.generate_password(window, cx);
        cx.notify();
    }

    /// Length, kinds of characters and strength, under the password field.
    fn render_rules(&self, cx: &mut Context<Self>) -> AnyElement {
        let rules = self.rules;
        let symbols = rules.symbols.then(|| {
            crate::symbols::picker("editor-symbols", rules.symbol_mask, cx, |this: &mut Self, mask, window, cx| {
                this.change_rules(|rules| rules.symbol_mask = mask, window, cx);
            })
        });
        div()
            .mt(px(2.))
            .p(px(10.))
            .rounded(px(8.))
            .bg(rgb(theme::BG))
            .border_1()
            .border_color(rgb(theme::LINE))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(self.render_rule_row(cx))
            .children(symbols)
            .into_any_element()
    }

    fn render_rule_row(&self, cx: &mut Context<Self>) -> gpui::Div {
        let rules = self.rules;
        let bits = rules.entropy_bits();
        let (label, color) = match bits {
            bits if bits >= 100. => ("Çok güçlü", theme::SUCCESS),
            bits if bits >= 70. => ("Güçlü", theme::SUCCESS),
            bits if bits >= 50. => ("Orta", theme::WARN),
            _ => ("Zayıf", theme::DANGER),
        };
        let step = |id: &'static str, glyph: &'static str, by: isize| {
            theme::icon_button(id, glyph, DIM).on_click(cx.listener(move |this, _, window, cx| {
                this.change_rules(|rules| rules.length = rules.length.saturating_add_signed(by), window, cx);
            }))
        };
        let class = |id: &'static str, text: &'static str, on: bool, flip: fn(&mut PasswordRules)| {
            theme::choice(id, on)
                .font_family(theme::MONO)
                .child(text)
                .on_click(cx.listener(move |this, _, window, cx| this.change_rules(flip, window, cx)))
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(div().text_size(px(11.5)).text_color(rgb(DIM)).child("Uzunluk"))
            .child(step("rules-shorter", "Minus", -2))
            .child(
                div()
                    .w(px(26.))
                    .text_center()
                    .font_family(theme::MONO)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(12.5))
                    .child(rules.length.to_string()),
            )
            .child(step("rules-longer", "Plus", 2))
            .child(div().w(px(6.)))
            .child(class("rules-upper", "A–Z", rules.uppercase, |rules| rules.uppercase = !rules.uppercase))
            .child(class("rules-lower", "a–z", rules.lowercase, |rules| rules.lowercase = !rules.lowercase))
            .child(class("rules-digits", "0–9", rules.digits, |rules| rules.digits = !rules.digits))
            .child(class("rules-symbols", "!@#", rules.symbols, |rules| rules.symbols = !rules.symbols))
            .child(
                theme::choice("rules-ambiguous", rules.avoid_ambiguous)
                    .child("Karışanları çıkar")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.change_rules(|rules| rules.avoid_ambiguous = !rules.avoid_ambiguous, window, cx);
                    })),
            )
            .child(div().flex_1())
            .child(
                div()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(color))
                    .child(format!("{label} · {bits:.0} bit")),
            )
    }

    /// Demo: the generator's options open, with a password made.
    #[cfg(debug_assertions)]
    pub fn demo_rules(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rules_open = true;
        self.generate_password(window, cx);
    }

    /// Demo: matched by the full address of the page.
    #[cfg(debug_assertions)]
    pub fn demo_url_match(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_url_match(UrlMatch::Prefix, window, cx);
    }

    /// A new login for the page the browser is on, in its own small window.
    pub fn prefill_login(
        &mut self,
        title: &str,
        url: &str,
        page: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.compact = true;
        self.page_url = Some(page.to_owned());
        self.set(Field::Title, title, window, cx);
        self.set(Field::Url, url, window, cx);
        // Added from a page: offered on that subdomain only, until widened.
        self.url_match = UrlMatch::Host;
        if let Some(input) = self.input(Field::Username) {
            input.update(cx, |input, cx| input.focus(window, cx));
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let kind = self.kind;
        let mut title = self.value(Field::Title, cx);
        let urls: Vec<String> = self
            .value(Field::Url, cx)
            .split([',', ' '])
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .map(str::to_owned)
            .collect();
        if title.is_empty() {
            title = urls.first().map(|url| site_name(url)).unwrap_or_default();
        }
        if title.is_empty() && kind == ItemKind::Card {
            title = crate::cards::suggested_title(&self.value(Field::Number, cx)).unwrap_or_default();
        }
        if title.is_empty() {
            self.error = Some("Bir başlık gir.".into());
            cx.notify();
            return;
        }

        let totp_text = self.value(Field::Totp, cx);
        let totp = if totp_text.is_empty() {
            None
        } else if totp_text.to_lowercase().starts_with("otpauth://") {
            match Totp::from_uri(&totp_text) {
                Ok(totp) => Some(totp),
                Err(error) => return self.fail(error.to_string(), cx),
            }
        } else {
            match Totp::from_secret(&totp_text) {
                Ok(totp) => Some(totp),
                Err(error) => return self.fail(error.to_string(), cx),
            }
        };
        if kind == ItemKind::Authenticator && totp.is_none() {
            return self.fail("Doğrulayıcı için bir otpauth:// bağlantısı ya da gizli anahtar gerekli.".into(), cx);
        }

        let mut details = Details::default();
        let mut overview = self.original.clone().unwrap_or_else(|| Overview::new(kind, ""));
        overview.title = title;
        // Moved to another site: the old site's icon no longer fits.
        let first_host = |urls: &[String]| urls.first().map(|url| keycove_core::model::host_of(url));
        if first_host(&overview.urls) != first_host(&urls) {
            overview.set_icon(None);
        }
        overview.urls = urls;
        overview.has_totp = totp.is_some();
        details.notes = self.secret(Field::Notes, cx);
        if matches!(kind, ItemKind::Login | ItemKind::Authenticator) {
            details.backup_codes = BackupCode::parse(&zeroize::Zeroizing::new(self.value(Field::BackupCodes, cx)), &self.old_codes);
        }
        match kind {
            ItemKind::Login => {
                self.url_match.stamp(&mut overview.extra);
                overview.set_autofill(self.autofill);
                let username = self.value(Field::Username, cx);
                overview.subtitle = username.clone();
                details.username = (!username.is_empty()).then(|| SecretString::from_string(username));
                details.password = self.secret(Field::Password, cx);
                details.password_history = std::mem::take(&mut self.old_history);
                if let Some(old) = self.old_password.take()
                    && details.password.as_ref() != Some(&old) {
                        details.password_history.push(PastPassword {
                            password: old,
                            replaced_at: keycove_core::now_ms(),
                        });
                    }
            }
            ItemKind::Authenticator => {
                overview.subtitle = self.value(Field::Account, cx);
            }
            ItemKind::Card => {
                // Kept in its printed groups, whatever spacing it was typed with.
                let number = crate::cards::format(&self.value(Field::Number, cx));
                let digits = crate::cards::digits(&number);
                let expiry = self.value(Field::Expiry, cx);
                if !expiry.is_empty() && crate::cards::parse_expiry(&expiry).is_none() {
                    return self.fail("Son kullanma tarihini AA/YY olarak yaz, örneğin 08/29.".into(), cx);
                }
                if let Some(cvv) = self.secret(Field::Cvv, cx)
                    && cvv.len() < 3
                {
                    return self.fail("Güvenlik kodu 3 ya da 4 rakam olur.".into(), cx);
                }
                crate::cards::stamp_expiry(&mut overview.extra, &expiry);
                overview.subtitle = if digits.len() >= 4 {
                    format!("•••• {}", &digits[digits.len() - 4..])
                } else {
                    String::new()
                };
                let info = self.card_info(&number);
                crate::cards::stamp(&mut overview.extra, &info);
                let brand = info.network.map(|network| network.name().to_owned());
                details.card = Some(Card {
                    holder: self.secret(Field::Holder, cx),
                    number: (!number.is_empty()).then(|| SecretString::from_string(number)),
                    expiry: self.secret(Field::Expiry, cx),
                    cvv: self.secret(Field::Cvv, cx),
                    pin: self.secret(Field::Pin, cx),
                    brand,
                    ..Default::default()
                });
            }
            ItemKind::Identity => {
                overview.subtitle = self.value(Field::Email, cx);
                details.identity = Some(Identity {
                    full_name: self.secret(Field::FullName, cx),
                    email: self.secret(Field::Email, cx),
                    phone: self.secret(Field::Phone, cx),
                    address: self.secret(Field::Address, cx),
                    city: self.secret(Field::City, cx),
                    postal_code: self.secret(Field::PostalCode, cx),
                    country: self.secret(Field::Country, cx),
                    ..Default::default()
                });
            }
            _ => {}
        }
        details.totp = totp;
        cx.emit(EditorEvent::Save(self.id, Box::new(overview), Box::new(RefCell::new(Some(details)))));
    }

    /// What the number says about the card, with the person's corrections.
    fn card_info(&self, number: &str) -> crate::cards::Info {
        let mut info = crate::cards::lookup(number);
        info.kind = self.card_kind.or(info.kind);
        info.virtual_only = self.card_virtual.unwrap_or(info.virtual_only);
        info
    }

    /// The card's kind and virtual switch, filled in from the number and open to correction.
    fn render_card_type(&self, cx: &mut Context<Self>) -> AnyElement {
        let number = zeroize::Zeroizing::new(self.value(Field::Number, cx));
        let found = crate::cards::lookup(&number);
        let info = self.card_info(&number);
        let guessed = self.card_kind.is_none() && self.card_virtual.is_none() && (found.kind.is_some() || found.virtual_only);
        let virtual_on = info.virtual_only;
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(DIM)).child("Kart türü"))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .children(crate::cards::Kind::CHOICES.map(|kind| {
                        theme::choice(SharedString::from(format!("card-kind-{}", kind.label())), info.kind == Some(kind))
                            .h(px(30.))
                            .child(kind.label())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.card_kind = Some(kind);
                                cx.notify();
                            }))
                    }))
                    .child(div().w(px(10.)))
                    .child(
                        theme::tabbable(div().id("card-virtual"))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(4.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(px(12.5))
                            .child(theme::toggle(virtual_on))
                            .child("Sanal kart")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                crate::motion::flipped();
                                this.card_virtual = Some(!virtual_on);
                                cx.notify();
                            })),
                    ),
            )
            .when(guessed, |column| {
                column.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgb(MUTE))
                        .child("Kart numarasından bulundu; yanlışsa değiştir."),
                )
            })
            .into_any_element()
    }

    fn fail(&mut self, error: String, cx: &mut Context<Self>) {
        self.error = Some(error.into());
        cx.notify();
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let kind_picker = (self.id.is_none() && !self.compact).then(|| {
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .children(KINDS.iter().map(|&(kind, glyph, label)| {
                    let on = self.kind == kind;
                    theme::choice(SharedString::from(format!("kind-{label}")), on)
                        .h(px(28.))
                        .child(icon(glyph, if on { ACCENT_TEXT } else { MUTE }, 13.))
                        .child(label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.kind = kind;
                            this.focus_first(window, cx);
                            this.name_card(window, cx);
                            cx.notify();
                        }))
                }))
        });
        let preview = (self.kind == ItemKind::Card).then(|| {
            let number = zeroize::Zeroizing::new(self.value(Field::Number, cx));
            let holder = self.value(Field::Holder, cx);
            let expiry = self.value(Field::Expiry, cx);
            let title = self.value(Field::Title, cx);
            let info = self.card_info(&number);
            crate::card_art::face(
                crate::card_art::Face {
                    number: &number,
                    holder: &holder,
                    expiry: &expiry,
                    reveal: true,
                    title: &title,
                    actions: None,
                    kind: info.kind,
                    virtual_only: Some(info.virtual_only),
                },
                320.,
            )
        });
        let mut card_type = (self.kind == ItemKind::Card).then(|| self.render_card_type(cx));
        let number_warning = (self.kind == ItemKind::Card)
            .then(|| zeroize::Zeroizing::new(crate::cards::digits(&self.value(Field::Number, cx))))
            .filter(|digits| {
                // Only once the number is complete for its network, not while it is being typed.
                let full = match crate::cards::network_of(digits) {
                    Some(crate::cards::Network::Amex) => 15,
                    Some(crate::cards::Network::Diners) => 14,
                    _ => 16,
                };
                digits.len() >= full && !crate::cards::luhn_valid(digits)
            })
            .map(|_| "Bu kart numarası geçerli görünmüyor; bir rakam eksik ya da yanlış olabilir.");
        let title_hint = (self.kind == ItemKind::Card
            && self.auto_title.is_some()
            && self.auto_title.as_deref() == Some(self.value(Field::Title, cx).as_str()))
        .then_some("Kart numarasından dolduruldu; istersen değiştir.");
        let fields: Vec<AnyElement> = fields_for(self.kind)
            .iter()
            .filter_map(|&field| {
                let input = self.input(field)?.clone();
                let mut entry = Input::new(&input).text_size(px(13.));
                // Notes grow with their text; a fixed height lets the lines spill out.
                if !matches!(field, Field::Notes | Field::BackupCodes) {
                    entry = entry.h(px(36.));
                }
                if field.masked() {
                    entry = entry.mask_toggle();
                }
                if matches!(field, Field::Totp | Field::BackupCodes | Field::Number | Field::Cvv | Field::Pin) {
                    entry = entry.font_family(theme::MONO);
                }
                Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(DIM))
                                .child(field.label()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(div().flex_1().child(entry))
                                .when(field == Field::Password, |row| {
                                    row.child(
                                        theme::secondary_button("generate")
                                            .h(px(36.))
                                            .child(icon("Sparkle", DIM, 13.))
                                            .child("Üret")
                                            .on_click(cx.listener(|this, _, window, cx| this.generate_password(window, cx))),
                                    )
                                    .child(
                                        theme::secondary_button("generate-options")
                                            .h(px(36.))
                                            .w(px(36.))
                                            .justify_center()
                                            .when(self.rules_open, |button| button.bg(rgb(theme::RAISED)))
                                            .child(icon("Gear", if self.rules_open { theme::ACCENT_TEXT } else { DIM }, 14.))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.rules_open = !this.rules_open;
                                                cx.notify();
                                            })),
                                    )
                                }),
                        )
                        .when(field == Field::Password && self.rules_open, |column| {
                            column.child(crate::motion::enter(div().flex().flex_col().child(self.render_rules(cx)), "rules-open", 6.))
                        })
                        .when(field == Field::Url && self.kind == ItemKind::Login, |column| {
                            column.child(self.render_url_match(cx))
                        })
                        .when(field == Field::Title, |column| {
                            column.children(title_hint.map(|hint| {
                                div().text_size(px(11.5)).text_color(rgb(MUTE)).child(hint)
                            }))
                        })
                        .when(field == Field::Number, |column| {
                            column
                                .children(number_warning.map(|warning| {
                                    div().text_size(px(11.5)).text_color(rgb(theme::WARN)).child(warning)
                                }))
                                .children(card_type.take().map(|row| div().pt(px(9.)).child(row)))
                        })
                        .into_any_element(),
                )
            })
            .collect();
        div()
            .size_full()
            .flex()
            .flex_col()
            .when(self.compact, |column| column.child(div().h(px(16.)).flex_shrink_0()))
            .when(!self.compact, |column| column.child(
                div()
                    .flex()
                    .items_center()
                    .px(px(24.))
                    .pt(px(20.))
                    .pb(px(14.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if self.id.is_some() { "Öğeyi düzenle" } else { "Yeni öğe" }),
                    )
                    .child(
                        theme::icon_button("cancel-edit", "X", DIM)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(EditorEvent::Cancel))),
                    ),
            ))
            .child(
                div()
                    .id("editor-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(24.))
                    .pb(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .children(kind_picker)
                    .children(preview)
                    .children(fields),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(24.))
                    .py(px(12.))
                    .border_t_1()
                    .border_color(rgb(theme::LINE))
                    .children(self.error.clone().map(|error| {
                        div().flex_1().text_size(px(12.)).text_color(rgb(DANGER)).child(error)
                    }))
                    .when(self.error.is_none(), |bar| bar.child(div().flex_1()))
                    .child(
                        theme::secondary_button("cancel")
                            .h(px(34.))
                            .child("Vazgeç")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(EditorEvent::Cancel))),
                    )
                    .child(
                        primary_button("save", "Kaydet")
                            .h(px(34.))
                            .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    ),
            )
    }
}

fn site_name(url: &str) -> String {
    let host = url
        .split("://")
        .last()
        .unwrap_or(url)
        .split(['/', '?', '#', ':'])
        .next()
        .unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    let name = host.split('.').next().unwrap_or(host);
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn totp_to_uri(totp: &Totp, title: &str) -> String {
    let algorithm = match totp.algorithm {
        keycove_core::totp::Algorithm::Sha1 => "SHA1",
        keycove_core::totp::Algorithm::Sha256 => "SHA256",
        keycove_core::totp::Algorithm::Sha512 => "SHA512",
    };
    let issuer = totp.issuer.clone().unwrap_or_else(|| title.to_owned());
    format!(
        "otpauth://totp/{}:{}?secret={}&issuer={}&algorithm={algorithm}&digits={}&period={}",
        encode(&issuer),
        encode(totp.account.as_deref().unwrap_or_default()),
        totp.secret.expose(),
        encode(&issuer),
        totp.digits,
        totp.period
    )
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}
