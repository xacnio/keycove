//! Adding and editing items.
//!
//! The form fields are ordinary GPUI text inputs, so values typed here live in their buffers
//! until the form closes. Only the master password has the stricter treatment.

use keycove_i18n::{t, tr};
use crate::theme::{self, accent_text, DANGER, DIM, MUTE, icon, primary_button};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, EventEmitter, FontWeight, SharedString, Subscription, Task, Window, div};
use crate::theme::rgb;
use crate::theme::px;
use gpui_component::input::{Input, InputEvent, InputState};
use keycove_core::editor::{self as form, FormError, ItemForm};
use keycove_core::generator::{PasswordRules, generate};
use keycove_core::model::{Details, ItemKind, Overview, UrlMatch};
use keycove_core::kinds;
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

/// A field of the form: the core's parts of an item (`keycove_core::editor::Part`), each with
/// one input here whatever the kind.
use keycove_core::editor::Part as Field;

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

/// How the desktop shows each field.
trait FieldLook: Copy {
    fn spec_in(self, kind: ItemKind) -> Option<&'static kinds::Spec>;
    fn hint_in(self, kind: ItemKind) -> &'static str;
    fn hint(self) -> &'static str;
    fn multiline(self) -> bool;
    fn mono(self) -> bool;
    fn label(self) -> &'static str;
    fn masked(self) -> bool;
}

impl FieldLook for Field {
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
            Field::BirthDate => t("Date of birth"),
            Field::NationalId => t("ID number"),
            Field::Value(key) => crate::item_kinds::TECHNICAL
                .iter()
                .find_map(|&kind| spec_of(kind, key))
                .map_or(key, |spec| t(spec.label)),
        }
    }

    fn masked(self) -> bool {
        match self {
            Field::Value(key) => value_style(key) == kinds::Style::Secret,
            _ => matches!(self, Field::Password | Field::Cvv | Field::Pin | Field::Totp | Field::NationalId),
        }
    }
}

pub struct Editor {
    id: Option<ItemId>,
    kind: ItemKind,
    /// The item being edited as it was: saving starts from it, so what the form has no field for
    /// (an identity's extra data, a note's backup codes, unknown values) is kept.
    original: Option<(Overview, Details)>,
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
    /// The chosen symbols side by side, to edit by typing.
    symbols_input: Entity<InputState>,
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
    /// The last password "Generate" put in the field: saved as it is, it joins the generator's history.
    generated: Option<SecretString>,
    /// The vault's generator templates, offered as chips over the rules.
    templates: Vec<keycove_core::vault::prefs::GeneratorTemplate>,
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
    /// The item's tags (paths like `Work/Servers`), shown as chips above the field that adds one.
    tags: Vec<String>,
    tag_input: Entity<InputState>,
    /// Every tag the vault uses, offered while a tag is typed.
    known_tags: Vec<String>,
    /// How the tags' icons are drawn (picture and colour), for their chips.
    tag_looks: crate::tag_icons::Looks,
    /// Every how many days the item asks to be renewed; `None` while it doesn't.
    renew_every: Option<u32>,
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
            Field::BirthDate,
            Field::NationalId,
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
            .collect::<Vec<Subscription>>();
        let tag_input = cx.new(|cx| InputState::new(window, cx).placeholder(t("Use / to nest: Work/Servers")));
        let mut subscriptions = subscriptions;
        // A comma or Enter ends a tag: it joins the chips and the field empties for the next one.
        subscriptions.push(cx.subscribe_in(&tag_input, window, |this: &mut Self, _, event: &InputEvent, window, cx| {
            match event {
                InputEvent::PressEnter { .. } => this.take_typed_tags(true, window, cx),
                InputEvent::Change => this.take_typed_tags(false, window, cx),
                _ => {}
            }
        }));
        let rules = crate::store::generator_options();
        let (symbols_input, typed_symbols) = crate::symbols::field(
            rules.symbol_mask,
            window,
            cx,
            |this: &Self| this.rules.symbol_mask,
            |this: &mut Self, mask, window, cx| this.change_rules(|rules| rules.symbol_mask = mask, window, cx),
        );
        subscriptions.push(typed_symbols);
        let mut editor = Self {
            id: None,
            kind,
            original: None,
            inputs,
            choices: BTreeMap::new(),
            error: None,
            auto_title: None,
            card_kind: None,
            card_virtual: None,
            expiry_length: 0,
            rules,
            symbols_input,
            rules_open: false,
            compact: false,
            url_match: UrlMatch::Domain,
            autofill: true,
            page_url: None,
            scramble: None,
            _scramble_task: None,
            generated: None,
            templates: Vec::new(),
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
            tags: Vec::new(),
            tag_input,
            known_tags: Vec::new(),
            tag_looks: crate::tag_icons::Looks::default(),
            renew_every: None,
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

    /// The vault's tags, suggested as one is typed.
    pub fn offer_tags(&mut self, tags: Vec<String>) {
        self.known_tags = tags;
    }

    /// The tags' icons and colours (`UnlockedVault::tag_icons`, `tag_colors`), drawn on their
    /// chips.
    pub fn offer_tag_looks(&mut self, looks: crate::tag_icons::Looks) {
        self.tag_looks = looks;
    }

    /// The vault's generator templates, to apply to "Generate" in one click.
    pub fn offer_templates(&mut self, templates: Vec<keycove_core::vault::prefs::GeneratorTemplate>) {
        self.templates = templates;
    }

    /// The generated password the form is saving, when the password field still holds what
    /// "Generate" put there (so it was used): it joins the generator's history.
    pub fn used_generated(&self, cx: &gpui::App) -> Option<SecretString> {
        let generated = self.generated.as_ref()?;
        let typed = self.input(Field::Password)?.read(cx).value();
        let used = self.scramble.is_some() || typed.trim() == generated.expose();
        used.then(|| SecretString::new(generated.expose()))
    }

    /// Starts a new item with these tags (made from a tag's list, it carries that tag).
    pub fn preset_tags(&mut self, tags: Vec<String>) {
        self.add_tags(tags.iter().map(String::as_str));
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
                        .children(kinds.into_iter().map(|kind| self.kind_card(kind, cx)))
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

    /// One cover card in the new-item grid: a full-bleed cover (the kind's bundled image, or an
    /// accent wash until one is dropped into `assets/covers`) under a dark foot, with the kind's
    /// name in large caps over it.
    fn kind_card(&self, kind: ItemKind, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let id = crate::item_kinds::id(kind);
        let blurb = crate::item_kinds::blurb(kind);
        theme::tabbable(div().id(SharedString::from(format!("pick-{kind:?}"))))
            .flex_grow()
            .flex_basis(px(KIND_CARD))
            .min_w(px(KIND_CARD))
            .h(px(92.))
            .mb(px(8.))
            .relative()
            .overflow_hidden()
            .rounded(px(12.))
            .border_1()
            .border_color(theme::edge())
            // A dark glass card.
            .bg(gpui::linear_gradient(
                160.,
                gpui::linear_color_stop(theme::sheen(0.05), 0.),
                gpui::linear_color_stop(theme::sheen(0.02), 1.),
            ))
            .cursor_pointer()
            .hover(|style| style.border_color(theme::ink(0.18)))
            // A faint accent glow, strongest at the right edge where the icon sits.
            .child(div().absolute().inset_0().bg(gpui::linear_gradient(
                90.,
                gpui::linear_color_stop(theme::alpha(theme::accent(), 0.), 0.5),
                gpui::linear_color_stop(theme::alpha(theme::accent(), 0.15), 1.),
            )))
            // The kind's icon, large, on the right and vertically centred.
            .child(
                div()
                    .absolute()
                    .right(px(16.))
                    .top_0()
                    .bottom_0()
                    .flex()
                    .items_center()
                    .child(theme::illustration(id, accent_text(), 46.)),
            )
            // The name in big caps, bottom-left, clear of the icon.
            .child(
                div()
                    .absolute()
                    .left(px(14.))
                    .bottom(px(12.))
                    .right(px(72.))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .child(SharedString::from(crate::item_kinds::name(kind).to_uppercase())),
                    )
                    .when(!blurb.is_empty(), |text| {
                        text.child(div().mt(px(3.)).text_size(px(10.5)).text_color(rgb(MUTE)).child(blurb))
                    }),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.set_kind(kind, window, cx)))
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
        self.set(Field::Title, &site.name, window, cx);
        self.set(Field::Url, &site.url, window, cx);
        if let Some(input) = self.input(Field::Username) {
            input.update(cx, |input, cx| input.focus(window, cx));
        }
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
        self.tags.hash(&mut hash);
        self.tag_input.read(cx).value().as_ref().hash(&mut hash);
        self.renew_every.hash(&mut hash);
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
        // What the new kind has no field for is left behind (`keycove_core::editor::switch_kind`).
        if self.id.is_none() && kind != self.kind {
            let next = form::switch_kind(&self.form(cx), kind);
            // The tag chips stay as they are, with what is still being typed beside them.
            let tags = std::mem::take(&mut self.tags);
            self.show_form(&next, window, cx);
            self.tags = tags;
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
        if let Some(input) = form::parts(self.kind).first().and_then(|&field| self.input(field)) {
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

    fn set(&self, field: Field, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = self.input(field) {
            let value = value.to_owned();
            input.update(cx, |input, cx| input.set_value(value, window, cx));
        }
    }

    fn fill(&mut self, id: ItemId, overview: Overview, details: Details, window: &mut Window, cx: &mut Context<Self>) {
        self.id = Some(id);
        let filled = form::form_of(&overview, &details);
        self.show_form(&filled, window, cx);
        // A title that was our suggestion keeps following the number.
        let suggestion = crate::cards::suggested_title(&filled.card.number);
        if overview.kind == ItemKind::Card && suggestion.as_deref() == Some(overview.title.as_str()) {
            self.auto_title = suggestion;
        }
        self.custom.clear();
        for field in &filled.custom_fields {
            self.add_custom(field.kind, Some(field), window, cx);
        }
        self.original = Some((overview, details));
    }

    /// Puts a form into the inputs and choices (the person's own fields aside).
    fn show_form(&mut self, shown: &ItemForm, window: &mut Window, cx: &mut Context<Self>) {
        self.url_match = shown.url_match;
        self.autofill = shown.autofill;
        self.apps = shown.apps.clone();
        self.tags = shown.tags.clone();
        self.renew_every = shown.renew_every_days;
        self.card_kind = shown.card.kind;
        self.card_virtual = shown.card.virtual_card;
        let card = &shown.card;
        let identity = &shown.identity;
        let urls = form::split_urls(&shown.urls).join(", ");
        for (field, value) in [
            (Field::Title, shown.title.as_str()),
            (Field::Username, &shown.username),
            (Field::Password, &shown.password),
            (Field::Url, &urls),
            (Field::Totp, &shown.totp),
            (Field::BackupCodes, &shown.backup_codes),
            (Field::Notes, &shown.notes),
            (Field::Account, &shown.account),
            (Field::Holder, &card.holder),
            (Field::Number, &card.number),
            (Field::Expiry, &card.expiry),
            (Field::Cvv, &card.cvv),
            (Field::Pin, &card.pin),
            (Field::FullName, &identity.full_name),
            (Field::Email, &identity.email),
            (Field::Phone, &identity.phone),
            (Field::Address, &identity.address),
            (Field::City, &identity.city),
            (Field::PostalCode, &identity.postal_code),
            (Field::Country, &identity.country),
            (Field::BirthDate, &identity.birth_date),
            (Field::NationalId, &identity.national_id),
        ] {
            self.set(field, value, window, cx);
        }
        self.choices.clear();
        for key in value_keys() {
            self.set(Field::Value(key), shown.value(key), window, cx);
        }
        for spec in kinds::specs(shown.kind) {
            if let kinds::Style::Choice(options) = spec.style
                && let Some((option, _)) = options.iter().find(|(option, _)| *option == shown.value(spec.key))
            {
                self.choices.insert(spec.key, option);
            }
        }
    }

    /// The form as filled in: the item as it was (or an empty one of the kind), with what the
    /// inputs, choices and chips hold.
    fn form(&self, cx: &Context<Self>) -> ItemForm {
        let mut filled = match &self.original {
            Some((overview, details)) => form::form_of(overview, details),
            None => ItemForm::new(self.kind),
        };
        filled.kind = self.kind;
        let value = |field: Field| self.value(field, cx);
        filled.title = value(Field::Title);
        filled.username = value(Field::Username);
        filled.password = value(Field::Password);
        filled.urls = vec![value(Field::Url)];
        filled.totp = value(Field::Totp);
        filled.backup_codes = value(Field::BackupCodes);
        filled.notes = value(Field::Notes);
        filled.account = value(Field::Account);
        filled.card = form::CardForm {
            holder: value(Field::Holder),
            number: value(Field::Number),
            expiry: value(Field::Expiry),
            cvv: value(Field::Cvv),
            pin: value(Field::Pin),
            kind: self.card_kind,
            virtual_card: self.card_virtual,
        };
        filled.identity = form::IdentityForm {
            full_name: value(Field::FullName),
            email: value(Field::Email),
            phone: value(Field::Phone),
            address: value(Field::Address),
            city: value(Field::City),
            postal_code: value(Field::PostalCode),
            country: value(Field::Country),
            birth_date: value(Field::BirthDate),
            national_id: value(Field::NationalId),
        };
        filled.values = kinds::specs(self.kind)
            .iter()
            .filter(|spec| !matches!(spec.key, kinds::USERNAME | kinds::PASSWORD | kinds::URL))
            .map(|spec| {
                let typed = match spec.style {
                    kinds::Style::Choice(_) => self.choice(spec.key).to_owned(),
                    _ => value(Field::Value(spec.key)),
                };
                (spec.key.to_owned(), typed)
            })
            .collect();
        filled.custom_fields = self.custom_fields(cx);
        // A tag typed but not yet ended with Enter is meant all the same.
        filled.tags = self.tags.clone();
        filled.tags.push(self.tag_input.read(cx).value().to_string());
        filled.url_match = self.url_match;
        filled.autofill = self.autofill;
        filled.apps = self.apps.clone();
        filled.renew_every_days = self.renew_every;
        filled
    }

    /// Makes a password and lets it decode into the field out of random glyphs, left to right,
    /// as on the generator page.
    fn generate_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(password) = generate(&self.rules) else {
            return;
        };
        self.generated = Some(SecretString::new(password.expose()));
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
        self.rules.length = PasswordRules::clamp_length(self.rules.length);
        // Kept for the profile, so the next generator starts from them.
        if self.rules != before {
            self.rules = crate::store::save_generator_options(self.rules);
        }
        self.generate_password(window, cx);
        cx.notify();
    }

    /// Length, kinds of characters and strength, under the password field.
    fn render_rules(&self, cx: &mut Context<Self>) -> AnyElement {
        let rules = self.rules;
        let symbols = rules.symbols.then(|| {
            crate::symbols::picker("editor-symbols", rules.symbol_mask, &self.symbols_input, cx, |this: &mut Self, mask, window, cx| {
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
            .children(self.render_templates(cx))
            .child(self.render_rule_row(cx))
            .children(symbols)
            .into_any_element()
    }

    /// The vault's templates as chips ("Custom" while the rules match none): a click applies one.
    fn render_templates(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if self.templates.is_empty() {
            return None;
        }
        let matching = self
            .templates
            .iter()
            .position(|template| keycove_core::vault::prefs::same_rules(&template.rules, &self.rules));
        let chips = self.templates.iter().enumerate().map(|(index, template)| {
            let rules = template.rules;
            theme::choice(SharedString::from(format!("rules-template-{index}")), matching == Some(index))
                .child(template.name.clone())
                .on_click(cx.listener(move |this, _, window, cx| this.change_rules(|current| *current = rules, window, cx)))
        });
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .child(div().text_size(px(11.5)).text_color(rgb(DIM)).mr(px(2.)).child(t("Templates")))
                .child(theme::choice("rules-template-custom", matching.is_none()).child(t("Custom")))
                .children(chips),
        )
    }

    fn render_rule_row(&self, cx: &mut Context<Self>) -> gpui::Div {
        let rules = self.rules;
        let bits = rules.entropy_bits();
        let (label, color) = crate::generator_view::rating(bits);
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
            .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(crate::generator_view::crack_line(bits)))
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

    /// Demo: `kind` picked in the new-item grid, as a click on its card does.
    #[cfg(debug_assertions)]
    pub fn demo_pick_kind(&mut self, kind: ItemKind, window: &mut Window, cx: &mut Context<Self>) {
        self.set_kind(kind, window, cx);
    }

    /// Demo: a tag half typed, its suggestions showing.
    #[cfg(debug_assertions)]
    pub fn demo_tag_typing(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_owned();
        self.tag_input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.focus(window, cx);
        });
    }

    /// A new login for a site the vault already has (`keycove_core::editor::prefill_for_site`):
    /// its name and address are filled in, the username is next.
    pub fn prefill_site(&mut self, prefilled: &ItemForm, window: &mut Window, cx: &mut Context<Self>) {
        self.set(Field::Title, &prefilled.title, window, cx);
        self.set(Field::Url, &form::split_urls(&prefilled.urls).join(", "), window, cx);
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

    /// Saves through the one rule every app follows (`keycove_core::editor::build`): the item
    /// starts as it was and only what the form shows is replaced.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let filled = self.form(cx);
        let original = self.original.as_ref().map(|(overview, details)| (overview, details));
        match form::build(&filled, original) {
            Ok((overview, details)) => {
                cx.emit(EditorEvent::Save(self.id, Box::new(overview), Box::new(RefCell::new(Some(details)))));
            }
            Err(error) => self.fail(error, window, cx),
        }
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
        let comment = keycove_ssh::comment_for(&self.value(Field::Title, cx));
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

    /// Turns what is typed in the tag field into chips: the parts before a comma as they are
    /// typed, and the rest too on Enter (`all`).
    fn take_typed_tags(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.tag_input.read(cx).value().to_string();
        if !all && !typed.contains(',') {
            cx.notify();
            return;
        }
        let mut parts: Vec<&str> = typed.split(',').collect();
        let rest = if all { "" } else { parts.pop().unwrap_or_default() };
        self.add_tags(parts.iter().copied());
        let rest = rest.trim_start().to_owned();
        self.tag_input.update(cx, |input, cx| input.set_value(rest, window, cx));
        cx.notify();
    }

    fn add_tags<'a>(&mut self, tags: impl IntoIterator<Item = &'a str>) {
        let mut all = std::mem::take(&mut self.tags);
        all.extend(tags.into_iter().map(str::to_owned));
        self.tags = keycove_core::organize::clean_tags(&all);
    }

    /// A suggested tag picked: it joins the chips and the field empties.
    fn pick_tag(&mut self, tag: String, window: &mut Window, cx: &mut Context<Self>) {
        self.add_tags([tag.as_str()]);
        self.tag_input.update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }

    /// The tags as chips, the field that adds one, and the vault's tags that match what is typed.
    fn render_tags(&self, cx: &mut Context<Self>) -> AnyElement {
        let typed = self.tag_input.read(cx).value().trim().to_lowercase();
        let suggestions: Vec<String> = if typed.is_empty() {
            Vec::new()
        } else {
            self.known_tags
                .iter()
                .filter(|tag| tag.to_lowercase().contains(&typed))
                .filter(|tag| !self.tags.iter().any(|have| have.to_lowercase() == tag.to_lowercase()))
                .take(8)
                .cloned()
                .collect()
        };
        let chips = self.tags.iter().enumerate().map(|(index, tag)| {
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .h(px(26.))
                .pl(px(8.))
                .pr(px(3.))
                .rounded(px(6.))
                .bg(theme::selected())
                .border_1()
                .border_color(rgb(theme::LINE_STRONG))
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .child(self.tag_looks.of(tag).icon(accent_text(), 11.))
                .child(tag.clone())
                .child(
                    theme::tabbable(div().id(SharedString::from(format!("tag-remove-{index}"))))
                        .size(px(18.))
                        .rounded(px(4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|style| style.bg(theme::hover()))
                        .child(icon("X", MUTE, 11.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if index < this.tags.len() {
                                this.tags.remove(index);
                            }
                            cx.notify();
                        })),
                )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(DIM)).child(t("Tags")))
            .when(!self.tags.is_empty(), |column| column.child(div().flex().flex_wrap().gap(px(6.)).children(chips)))
            .child(Input::new(&self.tag_input).h(px(36.)).text_size(px(13.)).prefix(icon("Tag", MUTE, 13.)))
            .when(!suggestions.is_empty(), |column| {
                column.child(div().flex().flex_wrap().gap(px(6.)).children(suggestions.into_iter().map(|tag| {
                    let picked = tag.clone();
                    theme::choice(SharedString::from(format!("tag-suggest-{tag}")), false)
                        .h(px(24.))
                        .child(self.tag_looks.of(&tag).icon(MUTE, 11.))
                        .child(tag)
                        .on_click(cx.listener(move |this, _, window, cx| this.pick_tag(picked.clone(), window, cx)))
                })))
            })
            .into_any_element()
    }

    /// Off, or every so many days: when the item asks to be renewed.
    fn render_renewal(&self, cx: &mut Context<Self>) -> AnyElement {
        let choices = std::iter::once(None).chain(keycove_core::organize::RENEWAL_CHOICES.into_iter().map(Some));
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(DIM)).child(t("Renewal reminder")))
            .child(div().flex().flex_wrap().gap(px(6.)).children(choices.map(|days| {
                let label = match days {
                    Some(days) => tr!("Every {days} days", days),
                    None => t("Off").to_owned(),
                };
                theme::choice(SharedString::from(format!("renew-{}", days.unwrap_or(0))), self.renew_every == days)
                    .h(px(28.))
                    .when(days.is_some(), |chip| chip.child(icon("Clock", if self.renew_every == days { accent_text() } else { MUTE }, 12.)))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.renew_every = days;
                        cx.notify();
                    }))
            })))
            .child(
                div()
                    .text_size(px(11.))
                    .line_height(px(16.))
                    .text_color(rgb(MUTE))
                    .child(t("Reminds you to change the password (or key) on a schedule. Changing the password starts it over.")),
            )
            .into_any_element()
    }

    /// Shows why the form can't be saved and puts the cursor in the field it is about.
    fn fail(&mut self, error: FormError, window: &mut Window, cx: &mut Context<Self>) {
        let input = match error.key.strip_prefix("field.").and_then(|index| index.parse::<usize>().ok()) {
            Some(index) => self.custom_value_input(index),
            None => form::parts(self.kind).into_iter().find(|part| part.key() == error.key).and_then(|part| self.input(part)).cloned(),
        };
        if let Some(input) = input {
            input.update(cx, |input, cx| input.focus(window, cx));
        }
        self.error = Some(error.message.into());
        cx.notify();
    }
}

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

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::symbols::follow(&self.symbols_input, self.rules.symbol_mask, window, cx);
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
        // Only once the number is complete for its network, not while it is being typed.
        let number_warning = (self.kind == ItemKind::Card)
            .then(|| zeroize::Zeroizing::new(self.value(Field::Number, cx)))
            .and_then(|number| crate::cards::number_warning(&number));
        let title_hint = (self.kind == ItemKind::Card
            && self.auto_title.is_some()
            && self.auto_title.as_deref() == Some(self.value(Field::Title, cx).as_str()))
        .then_some(t("Filled in from the card number. You can change it."));
        let site_matches = self.site_matches(cx);
        let kind = self.kind;
        let protocol = self.choice("protocol");
        let key_empty = kind == ItemKind::SshKey && self.value(Field::Value("private_key"), cx).is_empty();
        let fields: Vec<AnyElement> = form::parts(self.kind)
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
        // How the item is put in order, last before the notes; the small browser form leaves it out.
        if !self.compact {
            fields.push(self.render_tags(cx));
            fields.push(self.render_renewal(cx));
        }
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
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
            .into_any_element()
    }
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
