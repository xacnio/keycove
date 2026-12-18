//! Adding and editing items.
//!
//! The form fields are ordinary GPUI text inputs, so values typed here live in their buffers
//! until the form closes. Only the master password has the stricter treatment.

use keycove_i18n::{t, tr};
use crate::theme::{self, accent_text, DANGER, DIM, MUTE, icon, primary_button};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Entity, EventEmitter, FontWeight, SharedString, Subscription, Task, Window, div, rgb,
};
use crate::theme::px;
use gpui_component::input::{Input, InputEvent, InputState};
use keycove_core::generator::{PasswordRules, generate};
use keycove_core::model::{BackupCode, Card, Details, Identity, ItemKind, Overview, PastPassword, UrlMatch};
use keycove_core::kinds;
use keycove_core::totp::Totp;
use keycove_core::{ItemId, SecretString};
use std::collections::BTreeMap;
use std::cell::RefCell;
use std::time::{Duration, Instant};

mod app_links;
pub(crate) use app_links::{describe, platform_glyph};
mod custom_fields;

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
    /// One of the named values of a server, SSH key, wallet… (see `keycove_core::kinds`).
    Value(&'static str),
}

/// The spec of a kind's value, also for the username, password and address it keeps in the
/// common fields.
fn spec_of(kind: ItemKind, key: &str) -> Option<&'static kinds::Spec> {
    kinds::specs(kind).iter().find(|spec| spec.key == key)
}

/// The keys of every named value any kind has, each once.
fn value_keys() -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = Vec::new();
    for kind in crate::item_kinds::TECHNICAL {
        for spec in kinds::specs(kind) {
            if ![kinds::USERNAME, kinds::PASSWORD, kinds::URL].contains(&spec.key)
                && !matches!(spec.style, kinds::Style::Choice(_))
                && !keys.contains(&spec.key)
            {
                keys.push(spec.key);
            }
        }
    }
    keys
}

/// The style a value's field has, the same in every kind that has it.
fn value_style(key: &str) -> kinds::Style {
    crate::item_kinds::TECHNICAL
        .iter()
        .find_map(|&kind| spec_of(kind, key))
        .map_or(kinds::Style::Text, |spec| spec.style)
}

impl Field {
    /// The same field can have a different label and hint for each kind.
    fn spec_in(self, kind: ItemKind) -> Option<&'static kinds::Spec> {
        let key = match self {
            Field::Username => kinds::USERNAME,
            Field::Password => kinds::PASSWORD,
            Field::Url => kinds::URL,
            Field::Value(key) => key,
            _ => return None,
        };
        spec_of(kind, key)
    }

    /// The text in the empty field, in a form for `kind`.
    fn hint_in(self, kind: ItemKind) -> &'static str {
        match self.spec_in(kind) {
            Some(spec) if !spec.hint.is_empty() => t(spec.hint),
            Some(spec) => t(spec.label),
            None => self.hint(),
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Field::Number => "0000 0000 0000 0000",
            Field::Expiry => t("MM/YY"),
            Field::Cvv => t("3 or 4 digits"),
            Field::Holder => t("As shown on the card"),
            Field::BackupCodes => t("Codes from the site, one per line"),
            Field::Value(key) => crate::item_kinds::TECHNICAL
                .iter()
                .find_map(|&kind| spec_of(kind, key))
                .map_or("", |spec| if spec.hint.is_empty() { t(spec.label) } else { t(spec.hint) }),
            other => other.label(),
        }
    }

    fn multiline(self) -> bool {
        match self {
            Field::Notes | Field::BackupCodes => true,
            Field::Value(key) => value_style(key).multiline(),
            _ => false,
        }
    }

    fn mono(self) -> bool {
        match self {
            Field::Totp | Field::BackupCodes | Field::Number | Field::Cvv | Field::Pin => true,
            Field::Value(key) => value_style(key).mono(),
            _ => false,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Field::Title => t("Title"),
            Field::Username => t("Username or email"),
            Field::Password => t("Password"),
            Field::Url => t("Website"),
            Field::Totp => t("Authenticator (otpauth:// link or secret key)"),
            Field::BackupCodes => t("Backup codes (2FA)"),
            Field::Notes => t("Notes"),
            Field::Account => t("Account"),
            Field::Holder => t("Cardholder"),
            Field::Number => t("Card number"),
            Field::Expiry => t("Expiration (MM/YY)"),
            Field::Cvv => t("Security code"),
            Field::Pin => "PIN",
            Field::FullName => t("Full name"),
            Field::Email => t("Email"),
            Field::Phone => t("Phone"),
            Field::Address => t("Address"),
            Field::City => t("City"),
            Field::PostalCode => t("Postal code"),
            Field::Country => t("Country"),
            Field::Value(key) => crate::item_kinds::TECHNICAL
                .iter()
                .find_map(|&kind| spec_of(kind, key))
                .map_or(key, |spec| t(spec.label)),
        }
    }

    fn masked(self) -> bool {
        match self {
            Field::Value(key) => value_style(key) == kinds::Style::Secret,
            _ => matches!(self, Field::Password | Field::Cvv | Field::Pin | Field::Totp),
        }
    }
}

fn fields_for(kind: ItemKind) -> Vec<Field> {
    if kind.has_values() {
        let mut fields = vec![Field::Title];
        fields.extend(kinds::specs(kind).iter().map(|spec| match spec.key {
            kinds::USERNAME => Field::Username,
            kinds::PASSWORD => Field::Password,
            kinds::URL => Field::Url,
            key => Field::Value(key),
        }));
        fields.push(Field::Notes);
        return fields;
    }
    let fields: &[Field] = match kind {
        ItemKind::Login => &[Field::Title, Field::Username, Field::Password, Field::Url, Field::Totp, Field::BackupCodes, Field::Notes],
        ItemKind::Other => &[Field::Title, Field::Username, Field::Password, Field::Url, Field::Notes],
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
    };
    fields.to_vec()
}

pub struct Editor {
    id: Option<ItemId>,
    kind: ItemKind,
    original: Option<Overview>,
    old_password: Option<SecretString>,
    old_history: Vec<PastPassword>,
    /// The codes as loaded, so the ones marked used stay marked after an edit.
    old_codes: Vec<BackupCode>,
    /// The custom fields, values and unknown data of the item being edited, kept as they were.
    kept: Details,
    inputs: Vec<(Field, Entity<InputState>)>,
    /// The options picked for a kind's choices: a server's protocol, a network's security.
    choices: BTreeMap<&'static str, &'static str>,
    error: Option<SharedString>,
    /// The title last filled in from the card number; a title typed by hand is never replaced.
    auto_title: Option<String>,
    /// The card's kind and virtual flag when the person corrected what the number says.
    card_kind: Option<crate::cards::Kind>,
    card_virtual: Option<bool>,
    /// The expiry's length before the last change, to tell typing from deleting.
    expiry_length: usize,
    /// What "Generate" makes, and whether its options are showing.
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
    /// Kinds the person hid from the menu; the picker leaves them out too.
    hidden_kinds: Vec<ItemKind>,
    /// The sites the vault has logins for, offered under a new login's title.
    sites: Vec<SiteChoice>,
    /// The long choice (a server's protocol) whose options are spread open.
    open_choice: Option<&'static str>,
    /// A new item whose kind is still to be picked: the form waits behind a grid of kinds.
    choosing_kind: bool,
    /// The person's own fields, and whether the menu of their kinds is open.
    custom: Vec<custom_fields::CustomRow>,
    custom_serial: usize,
    field_menu: bool,
    /// A login's apps, and the open window list or the form for adding one.
    apps: Vec<keycove_core::apps::AppLink>,
    app_windows: Option<Vec<keycove_core::apps::Focus>>,
    app_form: Option<app_links::AppForm>,
    /// What the form held when it was first shown, to tell whether closing it loses anything.
    baseline: Option<u64>,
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
        let kind = existing.as_ref().map_or(kind, |(_, overview, _)| overview.kind);
        let mut all = vec![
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
        all.extend(value_keys().into_iter().map(Field::Value));
        let inputs = all
            .into_iter()
            .map(|field| {
                let input = cx.new(|cx| {
                    let state = InputState::new(window, cx);
                    let state = if field == Field::Notes {
                        state.auto_grow(3, 10)
                    } else if field == Field::BackupCodes {
                        state.auto_grow(2, 10)
                    } else if field.multiline() {
                        state.auto_grow(2, 14)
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
                    state.placeholder(field.hint_in(kind))
                });
                (field, input)
            })
            .collect::<Vec<(Field, Entity<InputState>)>>();
        let subscriptions = inputs
            .iter()
            // The title too: a new login's title offers the sites it may belong to.
            .filter(|(field, _)| matches!(field, Field::Title | Field::Number | Field::Holder | Field::Expiry | Field::Url))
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
            kind,
            original: None,
            old_password: None,
            old_history: Vec::new(),
            old_codes: Vec::new(),
            kept: Details::default(),
            inputs,
            choices: BTreeMap::new(),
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
            hidden_kinds: Vec::new(),
            sites: Vec::new(),
            choosing_kind: false,
            open_choice: None,
            custom: Vec::new(),
            custom_serial: 0,
            field_menu: false,
            apps: Vec::new(),
            app_windows: None,
            app_form: None,
            baseline: None,
            _subscriptions: subscriptions,
        };
        if let Some((id, overview, details)) = existing {
            editor.fill(id, overview, details, window, cx);
        }
        editor.refresh_hints(window, cx);
        editor.focus_first(window, cx);
        editor
    }

    pub fn hide_kinds(&mut self, kinds: Vec<ItemKind>) {
        self.hidden_kinds = kinds;
    }

    /// Opens a new item on the grid of kinds rather than straight on a form.
    pub fn choose_kind(&mut self) {
        self.choosing_kind = self.id.is_none() && !self.compact;
    }

    /// The vault's sites, so a new login can join one by its name instead of a typed address.
    pub fn offer_sites(&mut self, sites: Vec<SiteChoice>) {
        self.sites = sites;
    }

    /// The first step of a new item: every kind as a card, everyday ones apart from technical.
    fn render_kind_grid(&self, cx: &mut Context<Self>) -> gpui::Div {
        let shown = |kind: &ItemKind| *kind == self.kind || !self.hidden_kinds.contains(kind);
        let everyday: Vec<ItemKind> =
            crate::item_kinds::ADDABLE.into_iter().filter(|kind| !crate::item_kinds::TECHNICAL.contains(kind)).filter(shown).collect();
        let technical: Vec<ItemKind> =
            crate::item_kinds::ADDABLE.into_iter().filter(|kind| crate::item_kinds::TECHNICAL.contains(kind)).filter(shown).collect();
        let group = |title: &'static str, kinds: Vec<ItemKind>, cx: &mut Context<Self>| {
            let count = kinds.len();
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(div().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(MUTE)).child(t(title).to_uppercase()))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x(px(8.))
                        .children(kinds.into_iter().map(|kind| {
                            theme::tabbable(div().id(SharedString::from(format!("pick-{kind:?}"))))
                                .flex_grow()
                                .flex_basis(px(KIND_CARD))
                                .min_w(px(KIND_CARD))
                                .mb(px(8.))
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .p(px(10.))
                                .rounded(px(9.))
                                .bg(theme::raised())
                                .cursor_pointer()
                                .hover(|style| style.bg(theme::hover()))
                                .child(
                                    div()
                                        .size(px(32.))
                                        .flex_shrink_0()
                                        .rounded(px(8.))
                                        .bg(theme::field())
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(icon(crate::item_kinds::glyph(kind), accent_text(), 15.)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(crate::item_kinds::name(kind)))
                                        .child(div().text_size(px(11.5)).text_color(rgb(MUTE)).child(crate::item_kinds::blurb(kind))),
                                )
                                .on_click(cx.listener(move |this, _, window, cx| this.set_kind(kind, window, cx)))
                        }))
                        // Empty, flat cards: the last row keeps the others' widths.
                        .children((0..count.min(4)).map(|_| div().flex_grow().flex_basis(px(KIND_CARD)).min_w(px(KIND_CARD)).h(px(0.)))),
                )
        };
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
                            .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(t("New item")))
                            .child(div().mt(px(2.)).text_size(px(12.)).text_color(rgb(MUTE)).child(t("What are you saving?"))),
                    )
                    .child(theme::icon_button("cancel-pick", "X", DIM).on_click(cx.listener(|_, _, _, cx| cx.emit(EditorEvent::Cancel)))),
            )
            .child(
                div()
                    .id("kind-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(24.))
                    .pb(px(20.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(group("Everyday", everyday, cx))
                    .when(!technical.is_empty(), |column| column.child(group("Technical", technical, cx))),
            )
    }

    /// The sites a new login's title points at, unless its address already names one.
    fn site_matches(&self, cx: &Context<Self>) -> Vec<SiteChoice> {
        if self.id.is_some() || self.kind != ItemKind::Login || self.compact {
            return Vec::new();
        }
        let typed = self.value(Field::Title, cx).trim().to_lowercase();
        let url = self.value(Field::Url, cx);
        let current = url.split([',', ' ']).map(keycove_core::model::registrable_domain).find(|site| !site.is_empty());
        if typed.chars().count() < 2 || current.as_deref().is_some_and(|current| self.sites.iter().any(|site| site.site == current)) {
            return Vec::new();
        }
        self.sites
            .iter()
            .filter(|site| site.name.to_lowercase().contains(&typed) || site.site.contains(&typed))
            .take(4)
            .cloned()
            .collect()
    }

    fn join_site(&mut self, site: SiteChoice, window: &mut Window, cx: &mut Context<Self>) {
        self.prefill_site(&site.name, &site.url, window, cx);
        cx.notify();
    }

    /// The option picked for one of the kind's choices, or its first.
    fn choice(&self, key: &str) -> &'static str {
        if let Some(picked) = self.choices.get(key) {
            return picked;
        }
        spec_of(self.kind, key).map_or("", kinds::default_choice)
    }

    /// Everything the person can change in the form, folded into one number.
    fn snapshot(&self, cx: &gpui::App) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        format!("{:?}", self.kind).hash(&mut hash);
        for (_, input) in &self.inputs {
            input.read(cx).value().as_ref().hash(&mut hash);
        }
        if let Some((password, _)) = &self.scramble {
            password.expose().hash(&mut hash);
        }
        self.choices.hash(&mut hash);
        for row in &self.custom {
            row.fingerprint(cx).hash(&mut hash);
        }
        format!("{:?}{:?}{}", self.apps, self.url_match, self.autofill).hash(&mut hash);
        hash.finish()
    }

    /// Whether closing the form now would lose something typed or changed in it.
    pub fn is_dirty(&self, cx: &gpui::App) -> bool {
        self.baseline.is_some_and(|baseline| baseline != self.snapshot(cx))
    }

    fn set_kind(&mut self, kind: ItemKind, window: &mut Window, cx: &mut Context<Self>) {
        // Picking the kind of a new item is not an edit: the blank form of that kind is the start.
        if !self.is_dirty(cx) {
            self.baseline = None;
        }
        self.kind = kind;
        self.choosing_kind = false;
        self.refresh_hints(window, cx);
        self.focus_first(window, cx);
        self.name_card(window, cx);
        cx.notify();
    }

    /// The fields the kinds share say what they hold in this kind, and a server's port shows the
    /// protocol's own.
    fn refresh_hints(&self, window: &mut Window, cx: &mut Context<Self>) {
        let kind = self.kind;
        // Kinds share a field per key (a private key, a password): its hint follows the kind.
        let values = kinds::specs(kind).iter().map(|spec| Field::Value(spec.key));
        for field in [Field::Username, Field::Password, Field::Url].into_iter().chain(values) {
            if let Some(input) = self.input(field) {
                input.update(cx, |input, cx| input.set_placeholder(field.hint_in(kind), window, cx));
            }
        }
        if let Some(input) = self.input(Field::Value("port")) {
            let hint = kinds::default_port(self.choice("protocol")).map_or_else(|| "Port".to_owned(), |port| port.to_string());
            input.update(cx, |input, cx| input.set_placeholder(hint, window, cx));
        }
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
        self.apps = overview.apps.clone();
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
        for spec in kinds::specs(overview.kind) {
            let value = details.value(spec.key);
            match spec.style {
                kinds::Style::Choice(options) => {
                    if let Some((key, _)) = options.iter().find(|(key, _)| *key == value) {
                        self.choices.insert(spec.key, key);
                    }
                }
                _ if matches!(spec.key, kinds::USERNAME | kinds::PASSWORD | kinds::URL) => {}
                _ => self.set(Field::Value(spec.key), value, window, cx),
            }
        }
        let Details {
            password,
            password_history,
            backup_codes,
            fields,
            values,
            files,
            extra,
            ..
        } = details;
        self.old_password = password;
        self.old_history = password_history;
        self.old_codes = backup_codes;
        // What the form has no field for is written back as it was.
        self.kept = Details {
            values,
            files,
            extra,
            ..Details::default()
        };
        self.custom.clear();
        for field in &fields {
            self.add_custom(field.kind, Some(field), window, cx);
        }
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
            UrlMatch::Domain if !domain.is_empty() => tr!("Suggest on {domain} and all its subdomains.", domain),
            UrlMatch::Domain => t("Suggest on all subdomains of this site.").to_owned(),
            UrlMatch::Host if !host.is_empty() => tr!("Suggest only on {host}.", host),
            UrlMatch::Host => t("Suggest only on this subdomain.").to_owned(),
            UrlMatch::Prefix => t("Suggest only on pages that start with this address.").to_owned(),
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
            .child(div().text_size(px(11.5)).text_color(rgb(DIM)).mr(px(2.)).child(t("Browser matching")))
            .child(choice(UrlMatch::Domain, t("Domain")))
            .child(choice(UrlMatch::Host, t("Subdomain")))
            .child(choice(UrlMatch::Prefix, t("Exact URL")))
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
                            .child(div().text_size(px(12.5)).child(t("Autofill")))
                            .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(if self.autofill {
                                t("Fill empty username and password fields when the page loads.")
                            } else {
                                t("Fill only when you select this login from the Keycove menu.")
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
            .bg(theme::sunken_fill())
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
            bits if bits >= 100. => (t("Very strong"), theme::SUCCESS),
            bits if bits >= 70. => (t("Strong"), theme::SUCCESS),
            bits if bits >= 50. => (t("Fair"), theme::WARN),
            _ => (t("Weak"), theme::DANGER),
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
            .child(div().text_size(px(11.5)).text_color(rgb(DIM)).child(t("Length")))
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
                    .child(t("Exclude similar characters"))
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
                    .child(tr!("{label} · {bits} {bits|bit|bits}", label, bits = format!("{bits:.0}"))),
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

    /// A new login for a site the vault already has: its name and address are filled in, the
    /// username is next.
    pub fn prefill_site(&mut self, title: &str, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.set(Field::Title, title, window, cx);
        self.set(Field::Url, url, window, cx);
        if let Some(input) = self.input(Field::Username) {
            input.update(cx, |input, cx| input.focus(window, cx));
        }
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

    /// The named values of a server, SSH key, wallet… as typed, with what the list shows under
    /// the title and a title to fall back on.
    fn collect_values(&self, cx: &Context<Self>) -> Result<Collected, String> {
        let kind = self.kind;
        let protocol = self.choice("protocol");
        let mut values = Vec::new();
        for spec in kinds::specs(kind) {
            if matches!(spec.key, kinds::USERNAME | kinds::PASSWORD | kinds::URL) || !kinds::applies(spec.key, protocol) {
                continue;
            }
            let value = match spec.style {
                kinds::Style::Choice(_) => self.choice(spec.key).to_owned(),
                style if style.multiline() => {
                    let text = zeroize::Zeroizing::new(self.value(Field::Value(spec.key), cx));
                    text.lines().map(str::trim_end).collect::<Vec<_>>().join("\n").trim().to_owned()
                }
                _ => self.value(Field::Value(spec.key), cx),
            };
            if spec.key == "port" && !value.is_empty() && !value.parse::<u16>().is_ok_and(|port| port > 0) {
                return Err(t("Port must be a number from 1 to 65535.").into());
            }
            if !value.is_empty() {
                values.push((spec.key, SecretString::from_string(value)));
            }
        }
        let mut derived: Vec<(&'static str, SecretString)> = Vec::new();
        let value = |key: &str| values.iter().find(|(k, _)| *k == key).map_or("", |(_, value)| value.expose());
        let username = self.value(Field::Username, cx);
        let mut expires = None;
        let mut found_username = None;
        let (subtitle, title) = match kind {
            ItemKind::Server => {
                let connection = kinds::Connection {
                    protocol,
                    host: value("host"),
                    port: value("port").parse().ok(),
                    username: &username,
                    database: value("database"),
                };
                (connection.summary(), value("host").to_owned())
            }
            ItemKind::SshKey => {
                let private_key = value("private_key");
                let passphrase = zeroize::Zeroizing::new(self.value(Field::Password, cx));
                match (!private_key.is_empty()).then(|| keycove_ssh::inspect(private_key, Some(&passphrase))) {
                    Some(Ok(info)) => {
                        let short: String = info.fingerprint.trim_start_matches("SHA256:").chars().take(12).collect();
                        let subtitle = format!("{} · {short}…", info.kind);
                        let title = if info.comment.is_empty() { t("SSH key").to_owned() } else { info.comment.clone() };
                        derived.push(("public_key", SecretString::from_string(info.public_key)));
                        derived.push(("key_type", SecretString::from_string(info.kind)));
                        derived.push(("fingerprint", SecretString::from_string(info.fingerprint)));
                        (subtitle, title)
                    }
                    // A wrong passphrase would leave a key the agent cannot use.
                    Some(Err(keycove_ssh::KeyError::WrongPassphrase)) => {
                        return Err(keycove_ssh::KeyError::WrongPassphrase.to_string());
                    }
                    // A kind Keycove cannot read yet is kept all the same.
                    Some(Err(_)) => (t("Unrecognized key type").to_owned(), t("SSH key").to_owned()),
                    None => (String::new(), t("SSH key").to_owned()),
                }
            }
            ItemKind::Wallet => {
                let network = value("network");
                let title = if network.is_empty() { t("Crypto wallet").to_owned() } else { tr!("{network} wallet", network) };
                (network.to_owned(), title)
            }
            ItemKind::ApiKey => match value("json") {
                "" => (username.clone(), String::new()),
                json => match kinds::read_json_key(json) {
                    Err(kinds::NotJson) => return Err(t("Couldn’t read the JSON key file. Paste the entire file or load it from disk.").into()),
                    Ok(None) => (username.clone(), String::new()),
                    Ok(Some(key)) => {
                        if username.is_empty() {
                            found_username = Some(key.account.clone());
                        }
                        let title = if key.project.is_empty() { key.kind.to_owned() } else { format!("{} · Google Cloud", key.project) };
                        (key.account, title)
                    }
                },
            },
            ItemKind::License => (value("licensed_to").to_owned(), String::new()),
            ItemKind::Certificate => {
                let password = zeroize::Zeroizing::new(self.value(Field::Password, cx));
                let read = keycove_cert::prepare(value("certificate"), value("chain"), value("private_key"), &password)?;
                expires = Some(read.not_after);
                derived.push(("certificate", SecretString::from_string(read.leaf)));
                derived.push(("chain", SecretString::from_string(read.chain)));
                (read.subtitle, read.title)
            }
            ItemKind::Wifi => {
                let security = spec_of(kind, "security").map_or("", |spec| kinds::choice_label(spec, value("security")));
                (security.to_owned(), value("ssid").to_owned())
            }
            _ => (String::new(), String::new()),
        };
        // What was worked out from the values replaces what was typed for it.
        values.retain(|(key, _)| !derived.iter().any(|(derived, _)| derived == key));
        values.extend(derived);
        // An emptied chain goes rather than staying as an empty value.
        values.retain(|(_, value)| !value.expose().is_empty());
        Ok(Collected { values, subtitle, title, expires, username: found_username })
    }

    /// The password as typed, with the one it replaces added to the history.
    fn take_password(&mut self, details: &mut Details, cx: &Context<Self>) {
        details.password = self.secret(Field::Password, cx);
        details.password_history = std::mem::take(&mut self.old_history);
        if let Some(old) = self.old_password.take()
            && details.password.as_ref() != Some(&old)
        {
            details.password_history.push(PastPassword {
                password: old,
                replaced_at: keycove_core::now_ms(),
            });
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let kind = self.kind;
        let mut title = self.value(Field::Title, cx);
        let mut urls: Vec<String> = self
            .value(Field::Url, cx)
            .split([',', ' '])
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .map(str::to_owned)
            .collect();
        // A kind with no address field keeps none, whatever an earlier kind left in it.
        if kind.has_values() && spec_of(kind, kinds::URL).is_none() {
            urls.clear();
        }
        let collected = if kind.has_values() {
            match self.collect_values(cx) {
                Ok(collected) => Some(collected),
                Err(error) => return self.fail(error, cx),
            }
        } else {
            None
        };
        let custom = match self.custom_fields(cx) {
            Ok(custom) => custom,
            Err(error) => return self.fail(error, cx),
        };
        if title.is_empty() {
            title = urls.first().map(|url| site_name(url)).unwrap_or_default();
        }
        if title.is_empty()
            && let Some(collected) = &collected
        {
            title = collected.title.clone();
        }
        if title.is_empty() && kind == ItemKind::Card {
            title = crate::cards::suggested_title(&self.value(Field::Number, cx)).unwrap_or_default();
        }
        if title.is_empty() {
            self.error = Some(t("Enter a title.").into());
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
            return self.fail(t("Enter an otpauth:// link or secret key for the Authenticator.").into(), cx);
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
                overview.apps = self.apps.clone();
                let username = self.value(Field::Username, cx);
                overview.subtitle = username.clone();
                details.username = (!username.is_empty()).then(|| SecretString::from_string(username));
                self.take_password(&mut details, cx);
            }
            ItemKind::Other => {
                let username = self.value(Field::Username, cx);
                overview.subtitle = username.clone();
                details.username = (!username.is_empty()).then(|| SecretString::from_string(username));
                self.take_password(&mut details, cx);
            }
            kind if kind.has_values() => {
                if spec_of(kind, kinds::USERNAME).is_some() {
                    details.username = self.secret(Field::Username, cx);
                }
                if spec_of(kind, kinds::PASSWORD).is_some() {
                    self.take_password(&mut details, cx);
                }
                // Values of the kind that were emptied go; anything else stays as it was.
                details.values = std::mem::take(&mut self.kept.values);
                for key in kinds::specs(kind).iter().map(|spec| spec.key).chain(kinds::DERIVED.iter().copied()) {
                    details.values.remove(key);
                }
                if let Some(collected) = collected {
                    overview.subtitle = collected.subtitle;
                    if let Some(username) = collected.username {
                        details.username = Some(SecretString::from_string(username));
                    }
                    if kind == ItemKind::Certificate {
                        crate::item_kinds::stamp_cert_expiry(&mut overview.extra, collected.expires);
                    }
                    for (key, value) in collected.values {
                        details.values.insert(key.to_owned(), value);
                    }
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
                    return self.fail(t("Enter the expiration date as MM/YY, for example 08/29.").into(), cx);
                }
                if let Some(cvv) = self.secret(Field::Cvv, cx)
                    && cvv.len() < 3
                {
                    return self.fail(t("The security code must be 3 or 4 digits.").into(), cx);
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
        details.fields = custom;
        details.extra = std::mem::take(&mut self.kept.extra);
        details.files = std::mem::take(&mut self.kept.files);
        if !kind.has_values() {
            details.values = std::mem::take(&mut self.kept.values);
        }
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
            .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(DIM)).child(t("Card type")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .children(crate::cards::Kind::CHOICES.map(|kind| {
                        theme::choice(SharedString::from(format!("card-kind-{}", kind.label_key())), info.kind == Some(kind))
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
                            .child(t("Virtual card"))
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
                        .child(t("Detected from the card number. Change it if it’s incorrect.")),
                )
            })
            .into_any_element()
    }

    /// Makes a key, encrypted with the passphrase typed below it, named after the title.
    fn generate_ssh_key(&mut self, kind: keycove_ssh::NewKey, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.value(Field::Title, cx);
        let comment = if title.is_empty() { "keycove".to_owned() } else { title };
        let passphrase = zeroize::Zeroizing::new(self.value(Field::Password, cx));
        match keycove_ssh::generate(kind, &comment, Some(&passphrase)) {
            Ok((private_key, info)) => {
                self.set(Field::Value("private_key"), &private_key, window, cx);
                self.set(Field::Value("public_key"), &info.public_key, window, cx);
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string().into()),
        }
        cx.notify();
    }

    /// Fills a PEM or JSON field from a file: a certificate, a key, a service account.
    fn load_file(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Load").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let text = read_key_file(&path, field == Field::Value("certificate") || field == Field::Value("chain"));
            let _ = this.update_in(cx, |this, window, cx| {
                match text {
                    Ok(text) => {
                        this.set(field, &text, window, cx);
                        this.error = None;
                    }
                    Err(error) => this.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A kind's choice as a row of buttons: a server's protocol, a network's security.
    fn render_choice(&self, spec: &kinds::Spec, options: &'static [(&'static str, &'static str)], cx: &mut Context<Self>) -> AnyElement {
        let key = spec.key;
        let picked = self.choice(key);
        let label = div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(DIM)).child(t(spec.label));
        // A few options sit side by side; a long list is a select that opens onto them, grouped.
        if options.len() <= 4 {
            return div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .child(label)
                .child(div().flex().flex_wrap().gap(px(6.)).children(options.iter().map(|&(option, label)| {
                    theme::choice(SharedString::from(format!("choice-{key}-{option}")), picked == option)
                        .h(px(28.))
                        .child(t(label))
                        .on_click(cx.listener(move |this, _, window, cx| this.pick_choice(key, option, window, cx)))
                })))
                .into_any_element();
        }
        let open = self.open_choice == Some(key);
        let picked_label = options.iter().find(|(option, _)| *option == picked).map_or(picked, |(_, label)| t(label));
        let port = (key == "protocol").then(|| kinds::default_port(picked)).flatten();
        let select = theme::tabbable(div().id(SharedString::from(format!("select-{key}"))))
            .h(px(36.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(7.))
            .bg(theme::field())
            .border_1()
            .border_color(if open { rgb(accent_text()) } else { rgb(theme::LINE) })
            .cursor_pointer()
            .hover(|style| style.border_color(rgb(theme::LINE_STRONG)))
            .child(icon(choice_glyph(key, picked), accent_text(), 14.))
            .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(picked_label))
            .children(port.map(|port| div().text_size(px(12.)).text_color(rgb(MUTE)).child(tr!("port {port}", port))))
            .child(div().flex_1())
            .child(icon("ChevronDown", MUTE, 13.))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_choice = if this.open_choice == Some(key) { None } else { Some(key) };
                cx.notify();
            }));
        let mut groups: Vec<(&'static str, Vec<(&'static str, &'static str)>)> = Vec::new();
        for &(option, label) in options {
            let group = choice_group(key, option);
            match groups.iter_mut().find(|(name, _)| *name == group) {
                Some((_, members)) => members.push((option, label)),
                None => groups.push((group, vec![(option, label)])),
            }
        }
        let panel = open.then(|| {
            div()
                .p(px(10.))
                .rounded(px(8.))
                .bg(theme::raised())
                .flex()
                .flex_col()
                .gap(px(10.))
                .children(groups.into_iter().map(|(group, members)| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .when(!group.is_empty(), |column| {
                            column.child(div().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(MUTE)).child(t(group).to_uppercase()))
                        })
                        .child(div().flex().flex_wrap().gap(px(6.)).children(members.into_iter().map(|(option, label)| {
                            let on = picked == option;
                            theme::choice(SharedString::from(format!("choice-{key}-{option}")), on)
                                .h(px(30.))
                                .child(icon(choice_glyph(key, option), if on { accent_text() } else { MUTE }, 13.))
                                .child(t(label))
                                .on_click(cx.listener(move |this, _, window, cx| this.pick_choice(key, option, window, cx)))
                        })))
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(label)
            .child(select)
            .children(panel.map(|panel| crate::motion::enter(panel, SharedString::from(format!("choices-{key}")), 4.)))
            .into_any_element()
    }

    fn pick_choice(&mut self, key: &'static str, option: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.choices.insert(key, option);
        self.open_choice = None;
        self.refresh_hints(window, cx);
        cx.notify();
    }

    fn fail(&mut self, error: String, cx: &mut Context<Self>) {
        self.error = Some(error.into());
        cx.notify();
    }
}

/// What the form makes of a kind's named values.
/// The fields a file can be loaded into.
fn loads_file(kind: ItemKind, field: Field) -> bool {
    matches!(
        (kind, field),
        (ItemKind::Certificate, Field::Value("certificate" | "private_key" | "chain"))
            | (ItemKind::SshKey, Field::Value("private_key"))
            | (ItemKind::ApiKey, Field::Value("json"))
    )
}

/// A key or certificate file's text. A binary (DER) certificate is turned into PEM.
fn read_key_file(path: &std::path::Path, certificate: bool) -> Result<String, String> {
    let size = std::fs::metadata(path).map_err(|error| error.to_string())?.len();
    if size > keycove_cert::MAX_FILE {
        return Err(t("This file is too large for a key or certificate.").into());
    }
    let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
    let bytes = zeroize::Zeroizing::new(std::fs::read(path).map_err(|error| error.to_string())?);
    keycove_cert::file_text(&bytes, extension, certificate)
}

struct Collected {
    values: Vec<(&'static str, SecretString)>,
    subtitle: String,
    title: String,
    /// A certificate's end, Unix seconds.
    expires: Option<i64>,
    /// Read from a key file when the username was left empty.
    username: Option<String>,
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.choosing_kind {
            return self.render_kind_grid(cx).into_any_element();
        }
        if self.baseline.is_none() {
            self.baseline = Some(self.snapshot(cx));
        }
        // A new item names its kind in the header, with the way back to the grid.
        let kind_switch = (self.id.is_none() && !self.compact).then(|| {
            theme::tabbable(div().id("change-kind"))
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(28.))
                .px(px(10.))
                .rounded(px(7.))
                .bg(theme::raised())
                .cursor_pointer()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .hover(|style| style.bg(theme::hover()))
                .child(icon(crate::item_kinds::glyph(self.kind), accent_text(), 13.))
                .child(crate::item_kinds::name(self.kind))
                .child(div().text_color(rgb(MUTE)).font_weight(FontWeight::NORMAL).child(t("Change type")))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.choosing_kind = true;
                    cx.notify();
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
            .map(|_| t("This card number looks invalid. A digit may be missing or incorrect."));
        let title_hint = (self.kind == ItemKind::Card
            && self.auto_title.is_some()
            && self.auto_title.as_deref() == Some(self.value(Field::Title, cx).as_str()))
        .then_some(t("Filled in from the card number. You can change it."));
        let site_matches = self.site_matches(cx);
        let kind = self.kind;
        let protocol = self.choice("protocol");
        let key_empty = kind == ItemKind::SshKey && self.value(Field::Value("private_key"), cx).is_empty();
        let fields: Vec<AnyElement> = fields_for(self.kind)
            .iter()
            .filter(|field| !matches!(field, Field::Value(key) if !kinds::applies(key, protocol)))
            .filter_map(|&field| {
                let spec = field.spec_in(kind);
                if let Some(spec) = spec
                    && let kinds::Style::Choice(options) = spec.style
                {
                    return Some(self.render_choice(spec, options, cx));
                }
                let input = self.input(field)?.clone();
                let mut entry = Input::new(&input).text_size(px(13.));
                // Notes grow with their text; a fixed height lets the lines spill out.
                if !field.multiline() {
                    entry = entry.h(px(36.));
                }
                if field.masked() {
                    entry = entry.mask_toggle();
                }
                if field.mono() {
                    entry = entry.font_family(theme::MONO);
                }
                Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .child(
                                    div()
                                        .flex_1()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(DIM))
                                        .child(spec.map_or_else(|| field.label(), |spec| t(spec.label))),
                                )
                                .when_some(spec.filter(|_| loads_file(kind, field)), |label, spec| {
                                    label.child(
                                        theme::tabbable(div().id(SharedString::from(format!("load-{}", spec.label))))
                                            .flex()
                                            .items_center()
                                            .gap(px(5.))
                                            .px(px(6.))
                                            .h(px(20.))
                                            .rounded(px(5.))
                                            .cursor_pointer()
                                            .text_size(px(11.))
                                            .text_color(rgb(accent_text()))
                                            .hover(|style| style.bg(theme::hover()))
                                            .child(icon("Folder", accent_text(), 11.))
                                            .child(t("Load from file"))
                                            .on_click(cx.listener(move |this, _, window, cx| this.load_file(field, window, cx))),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(div().flex_1().child(entry))
                                // A certificate's key already has its password: nothing to make up.
                                .when(field == Field::Password && kind != ItemKind::Certificate, |row| {
                                    row.child(
                                        theme::secondary_button("generate")
                                            .h(px(36.))
                                            .child(icon("Sparkle", DIM, 13.))
                                            .child(t("Generate"))
                                            .on_click(cx.listener(|this, _, window, cx| this.generate_password(window, cx))),
                                    )
                                    .child(
                                        theme::secondary_button("generate-options")
                                            .h(px(36.))
                                            .w(px(36.))
                                            .justify_center()
                                            .when(self.rules_open, |button| button.bg(rgb(theme::RAISED)))
                                            .child(icon("Gear", if self.rules_open { theme::accent_text() } else { DIM }, 14.))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.rules_open = !this.rules_open;
                                                cx.notify();
                                            })),
                                    )
                                }),
                        )
                        .when(field == Field::Title && !site_matches.is_empty(), |column| {
                            column.child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(t("Add to a site you have:")))
                                    .children(site_matches.iter().map(|site| {
                                        let choice = site.clone();
                                        theme::choice(SharedString::from(format!("join-{}", site.site)), false)
                                            .h(px(24.))
                                            .child(icon("Globe", MUTE, 12.))
                                            .child(if site.name.to_lowercase() == site.site {
                                                site.site.clone()
                                            } else {
                                                format!("{} · {}", site.name, site.site)
                                            })
                                            .child(div().text_color(rgb(MUTE)).child(tr!("{count} {count|account|accounts}", count = site.count)))
                                            .on_click(cx.listener(move |this, _, window, cx| this.join_site(choice.clone(), window, cx)))
                                    })),
                            )
                        })
                        .when(field == Field::Password && self.rules_open, |column| {
                            column.child(crate::motion::enter(div().flex().flex_col().child(self.render_rules(cx)), "rules-open", 6.))
                        })
                        .when(field == Field::Value("private_key") && kind == ItemKind::SshKey && key_empty, |column| {
                            column.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(7.))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .child(
                                                theme::secondary_button("generate-ssh-key")
                                                    .h(px(30.))
                                                    .child(icon("Sparkle", DIM, 13.))
                                                    .child(t("Generate Ed25519 key"))
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.generate_ssh_key(keycove_ssh::NewKey::Ed25519, window, cx)
                                                    })),
                                            )
                                            .child(
                                                theme::secondary_button("generate-ssh-key-pq")
                                                    .h(px(30.))
                                                    .child(icon("Atom", DIM, 13.))
                                                    .child(t("Generate post-quantum key"))
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.generate_ssh_key(keycove_ssh::NewKey::PostQuantum, window, cx)
                                                    })),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(rgb(MUTE))
                                            .child(t("Post-quantum keys combine ML-DSA-44 and Ed25519. Both the server and client need OpenSSH 10.6 or later. Enter a passphrase below to encrypt the key.")),
                                    ),
                            )
                        })
                        .when(field == Field::Url && self.kind == ItemKind::Login, |column| {
                            column.child(self.render_url_match(cx)).child(div().pt(px(6.)).child(self.render_apps(cx)))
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
        // The person's own fields come before the notes, which close every form.
        let mut fields = fields;
        let notes = fields.pop();
        fields.push(self.render_custom(cx));
        fields.extend(notes);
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
                            .child(if self.id.is_some() { t("Edit item") } else { t("New item") }),
                    )
                    .children(kind_switch)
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
                            .child(t("Cancel"))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(EditorEvent::Cancel))),
                    )
                    .child(
                        primary_button("save", t("Save"))
                            .h(px(34.))
                            .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    ),
            )
            .into_any_element()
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

/// A site of the vault's logins, to add a new login to.
#[derive(Clone)]
pub struct SiteChoice {
    /// The registrable domain the list groups by.
    pub site: String,
    /// What its logins are called.
    pub name: String,
    /// The address of one of them, for the new one.
    pub url: String,
    pub count: usize,
}

/// A kind's card in the new item grid at its narrowest; the cards share out the rest.
const KIND_CARD: f32 = 210.;

/// The heading a long choice's option is listed under: a protocol's use.
fn choice_group(key: &str, option: &str) -> &'static str {
    if key != "protocol" {
        return "";
    }
    match option {
        "ssh" | "telnet" => "Command line",
        "sftp" | "ftp" | "ftps" | "smb" => "File transfer",
        "rdp" | "vnc" => "Remote desktop",
        "mysql" | "postgresql" | "mongodb" | "redis" | "mssql" => "Database",
        _ => "Other",
    }
}

/// The icon of a choice's option.
fn choice_glyph(key: &str, option: &str) -> &'static str {
    match choice_group(key, option) {
        "Command line" => "Terminal",
        "File transfer" => "Folder",
        "Remote desktop" => "Monitor",
        "Database" => "Database",
        _ => "Server",
    }
}
