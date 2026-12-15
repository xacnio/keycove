//! Adding and editing items.
//!
//! The form fields are ordinary GPUI text inputs, so values typed here live in their buffers
//! until the form closes. Only the master password has the stricter treatment.

use crate::theme::{self, ACCENT_TEXT, DANGER, DIM, MUTE, icon, primary_button};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Entity, EventEmitter, FontWeight, SharedString, Subscription, Window, div, px, rgb,
};
use gpui_component::input::{Input, InputEvent, InputState};
use keycove_core::generator::{PasswordRules, generate};
use keycove_core::model::{Card, Details, Identity, ItemKind, Overview, PastPassword};
use keycove_core::totp::Totp;
use keycove_core::{ItemId, SecretString};
use std::cell::RefCell;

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
        ItemKind::Login => &[Field::Title, Field::Username, Field::Password, Field::Url, Field::Totp, Field::Notes],
        ItemKind::Authenticator => &[Field::Title, Field::Account, Field::Totp, Field::Notes],
        ItemKind::Card => &[Field::Title, Field::Holder, Field::Number, Field::Expiry, Field::Cvv, Field::Pin, Field::Notes],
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
    inputs: Vec<(Field, Entity<InputState>)>,
    error: Option<SharedString>,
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
                    } else {
                        state.masked(field.masked())
                    };
                    state.placeholder(field.label())
                });
                (field, input)
            })
            .collect::<Vec<(Field, Entity<InputState>)>>();
        let subscriptions = inputs
            .iter()
            .filter(|(field, _)| matches!(field, Field::Number | Field::Holder | Field::Expiry))
            .map(|(_, input)| {
                cx.subscribe(input, |_, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                })
            })
            .collect();
        let mut editor = Self {
            id: None,
            kind: existing.as_ref().map_or(kind, |(_, overview, _)| overview.kind),
            original: None,
            old_password: None,
            old_history: Vec::new(),
            inputs,
            error: None,
            _subscriptions: subscriptions,
        };
        if let Some((id, overview, details)) = existing {
            editor.fill(id, overview, details, window, cx);
        }
        if let Some(title) = editor.input(Field::Title) {
            title.update(cx, |input, cx| input.focus(window, cx));
        }
        editor
    }

    fn input(&self, field: Field) -> Option<&Entity<InputState>> {
        self.inputs.iter().find(|(f, _)| *f == field).map(|(_, input)| input)
    }

    fn value(&self, field: Field, cx: &Context<Self>) -> String {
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
        self.set(Field::Title, &overview.title, window, cx);
        self.set(Field::Url, &overview.urls.join(", "), window, cx);
        if overview.kind == ItemKind::Authenticator {
            self.set(Field::Account, &overview.subtitle, window, cx);
        }
        let text = |value: &Option<SecretString>| value.as_ref().map(|v| v.expose().to_owned()).unwrap_or_default();
        self.set(Field::Username, &text(&details.username), window, cx);
        self.set(Field::Password, &text(&details.password), window, cx);
        self.set(Field::Notes, &text(&details.notes), window, cx);
        if let Some(totp) = &details.totp {
            self.set(Field::Totp, &totp_to_uri(totp, &overview.title), window, cx);
        }
        if let Some(card) = &details.card {
            self.set(Field::Holder, &text(&card.holder), window, cx);
            self.set(Field::Number, &text(&card.number), window, cx);
            self.set(Field::Expiry, &text(&card.expiry), window, cx);
            self.set(Field::Cvv, &text(&card.cvv), window, cx);
            self.set(Field::Pin, &text(&card.pin), window, cx);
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
            ..
        } = details;
        self.old_password = password;
        self.old_history = password_history;
        self.original = Some(overview);
    }

    fn generate_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Ok(password) = generate(&PasswordRules::default()) {
            self.set(Field::Password, password.expose(), window, cx);
            if let Some(input) = self.input(Field::Password) {
                input.update(cx, |input, cx| input.set_masked(false, window, cx));
            }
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
        overview.urls = urls;
        overview.has_totp = totp.is_some();
        details.notes = self.secret(Field::Notes, cx);
        match kind {
            ItemKind::Login => {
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
                let number = self.value(Field::Number, cx);
                let digits: String = number.chars().filter(char::is_ascii_digit).collect();
                overview.subtitle = if digits.len() >= 4 {
                    format!("•••• {}", &digits[digits.len() - 4..])
                } else {
                    String::new()
                };
                crate::cards::stamp(&mut overview.extra, &number);
                let brand = crate::cards::lookup(&number).network.map(|network| network.name().to_owned());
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

    fn fail(&mut self, error: String, cx: &mut Context<Self>) {
        self.error = Some(error.into());
        cx.notify();
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let kind_picker = self.id.is_none().then(|| {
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
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.kind = kind;
                            cx.notify();
                        }))
                }))
        });
        let preview = (self.kind == ItemKind::Card).then(|| {
            let number = zeroize::Zeroizing::new(self.value(Field::Number, cx));
            let holder = self.value(Field::Holder, cx);
            let expiry = self.value(Field::Expiry, cx);
            let title = self.value(Field::Title, cx);
            crate::card_art::face(
                crate::card_art::Face { number: &number, holder: &holder, expiry: &expiry, reveal: true, title: &title, actions: None },
                320.,
            )
        });
        let number_warning = (self.kind == ItemKind::Card)
            .then(|| zeroize::Zeroizing::new(crate::cards::digits(&self.value(Field::Number, cx))))
            .filter(|digits| digits.len() >= 12 && !crate::cards::luhn_valid(digits))
            .map(|_| "Bu kart numarası geçerli görünmüyor; bir rakam eksik ya da yanlış olabilir.");
        let fields: Vec<AnyElement> = fields_for(self.kind)
            .iter()
            .filter_map(|&field| {
                let input = self.input(field)?.clone();
                let mut entry = Input::new(&input).text_size(px(13.));
                // Notes grow with their text; a fixed height lets the lines spill out.
                if field != Field::Notes {
                    entry = entry.h(px(36.));
                }
                if field.masked() {
                    entry = entry.mask_toggle();
                }
                if matches!(field, Field::Totp | Field::Number | Field::Cvv | Field::Pin) {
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
                                }),
                        )
                        .when(field == Field::Number, |column| {
                            column.children(number_warning.map(|warning| {
                                div().text_size(px(11.5)).text_color(rgb(theme::WARN)).child(warning)
                            }))
                        })
                        .into_any_element(),
                )
            })
            .collect();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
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
            )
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
