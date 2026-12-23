// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Corner window: a small card by the clock, like a notification, or beside the pointer when a browser asks. It asks for the master password
//! when Keycove starts at sign-in, answers SSH requests, connects browsers and offers updates, without
//! opening the Keycove window.

use keycove_i18n::{t, tr};
use crate::app::Keycove;
use crate::quick::QuickAsk;
use crate::secure_input::{SecureInput, SecureInputEvent};
use crate::theme::{self, accent_text, alpha, icon, px, rgb, DANGER, DIM, MONO, MUTE, SUCCESS, TEXT};
use futures::channel::mpsc::UnboundedSender;
use futures::channel::oneshot;
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, Context, Entity, FocusHandle, FontWeight, KeyDownEvent, SharedString, Subscription,
    TitlebarOptions, WeakEntity, Window, WindowBounds, WindowKind, WindowOptions, div, size,
};
use keycove_bridge::Response;
use keycove_core::SecretString;
use std::future::Future;
use std::time::Duration;

const WIDTH: f32 = 360.;
/// Distance from the work area edges, logical px.
const MARGIN: f32 = 12.;
/// Distance from the pointer when opened beside it.
const BESIDE: f32 = 16.;
/// Transparent room for the shadow.
const PAD: f32 = 14.;
const RADIUS: f32 = 18.;
/// The unlock card stays this long before the window closes.
const DONE_FOR: Duration = Duration::from_millis(1250);

/// What the card asks for, from the Keycove window's state.
#[derive(Clone, PartialEq)]
pub enum Need {
    /// Master password. `app` is asking for SSH keys, `browser` wants to connect, `fill` wants logins.
    Vault { hello: bool, app: Option<String>, browser: Option<String>, fill: Option<String> },
    /// SSH keys wait in the locked protected section.
    Section { hello: bool, app: Option<String> },
    Sign(SignCard),
    Pair(PairCard),
    Update(UpdateCard),
    /// Only the Keycove window can go on (no Secret Key on this device, a damaged vault…).
    Elsewhere,
    Nothing,
}

/// The first SSH signature waiting for an answer.
#[derive(Clone, PartialEq)]
pub struct SignCard {
    pub serial: u64,
    pub app: String,
    pub path: String,
    pub title: String,
    pub what: &'static str,
    pub detail: String,
    /// Behind this one.
    pub waiting: usize,
    /// `None`: this one is asked every time.
    pub remember: Option<bool>,
}

/// A browser that wants to connect.
#[derive(Clone, PartialEq)]
pub struct PairCard {
    pub serial: u64,
    pub browser: keycove_bridge::browser::Browser,
    /// Empty from a known browser.
    pub code: SharedString,
}

/// A newer Keycove, from `crate::update`'s state.
#[derive(Clone, PartialEq)]
pub struct UpdateCard {
    pub version: String,
    pub notes: Vec<String>,
    /// Downloaded fraction while downloading.
    pub progress: Option<f32>,
    pub installing: bool,
    pub error: Option<String>,
    /// No file for this copy: the button opens the release page.
    pub manual: bool,
}

impl UpdateCard {
    pub fn now() -> Option<Self> {
        use crate::update::Status;
        let status = crate::update::status();
        let release = status.release()?.clone();
        let mut card = Self {
            version: release.version.clone(),
            notes: crate::update::short_notes(&release.notes, 4),
            progress: None,
            installing: false,
            error: None,
            manual: release.file.is_none(),
        };
        match status {
            Status::Downloading(_, fraction) => card.progress = Some(fraction),
            Status::Installing(_) => card.installing = true,
            Status::Failed(_, error) => card.error = Some(error),
            _ => {}
        }
        Some(card)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Password,
    Section,
    Sign,
    Pair,
    Update,
    Elsewhere,
    Nothing,
}

impl Need {
    fn kind(&self) -> Kind {
        match self {
            Self::Vault { .. } => Kind::Password,
            Self::Section { .. } => Kind::Section,
            Self::Sign(_) => Kind::Sign,
            Self::Pair(_) => Kind::Pair,
            Self::Update(_) => Kind::Update,
            Self::Elsewhere => Kind::Elsewhere,
            Self::Nothing => Kind::Nothing,
        }
    }
}

impl Kind {
    /// First guess at the card height, logical px; the drawn card then sets it.
    fn height(self) -> f32 {
        match self {
            Self::Password | Self::Section | Self::Nothing => 180.,
            Self::Sign => 290.,
            Self::Update | Self::Pair => 230.,
            Self::Elsewhere => 120.,
        }
    }
}

/// Beside `at` (a click in the browser), or bottom right of the primary display's work area, above the clock.
fn spot(height: f32, at: Option<[i32; 2]>, cx: &App) -> crate::platform::Spot {
    let window_size = size(px(WIDTH + 2. * PAD), px(height + 2. * PAD));
    #[cfg(debug_assertions)]
    if crate::demo::quiet() {
        return crate::platform::Spot { bounds: Bounds::new(gpui::point(px(-3000.), px(80.)), window_size), physical: None };
    }
    if let Some(spot) = at.and_then(|at| crate::platform::spot_beside(at, window_size, BESIDE - PAD, MARGIN - PAD)) {
        return spot;
    }
    match cx.primary_display() {
        Some(display) => crate::platform::spot_on(display.as_ref(), window_size, (1., 1.), MARGIN - PAD),
        None => crate::platform::Spot { bounds: Bounds::centered(None, window_size, cx), physical: None },
    }
}

fn quiet() -> bool {
    #[cfg(debug_assertions)]
    return crate::demo::quiet();
    #[cfg(not(debug_assertions))]
    false
}

pub fn open(root: WeakEntity<Keycove>, asks: UnboundedSender<QuickAsk>, need: &Need, at: Option<[i32; 2]>, cx: &mut App) -> Option<gpui::AnyWindowHandle> {
    let kind = need.kind();
    let spot = spot(kind.height(), at, cx);
    let handle = cx
        .open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(spot.bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some(t("Keycove unlock").into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                kind: WindowKind::PopUp,
                window_background: gpui::WindowBackgroundAppearance::Transparent,
                focus: !quiet(),
                // Shown once placed.
                show: false,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                window_decorations: cfg!(target_os = "linux").then_some(gpui::WindowDecorations::Client),
                ..Default::default()
            },
            |window, cx| {
                crate::platform::bare_frame(window);
                crate::platform::hide_window_buttons(window);
                crate::platform::apply_capture_protection(window);
                crate::platform::keep_on_top(window);
                let view = cx.new(|cx| CornerView::new(root, asks, kind, at, window, cx));
                cx.new(|cx| gpui_component::Root::new(view, window, cx).see_through())
            },
        )
        .ok()?;
    let handle: gpui::AnyWindowHandle = handle.into();
    crate::quick::show_placed(handle, spot, !quiet(), cx);
    Some(handle)
}

pub struct CornerView {
    root: WeakEntity<Keycove>,
    asks: UnboundedSender<QuickAsk>,
    password: Entity<SecureInput>,
    error: Option<SharedString>,
    busy: bool,
    settled: crate::settled::Settled,
    /// Wrong passwords so far; each one shakes the field again.
    wrong: usize,
    /// This window opened the vault or section, so its last card shows the unlock.
    unlocked: bool,
    done: bool,
    closing: bool,
    /// Kind as last drawn: a new one resets the field.
    shown: Kind,
    /// Card height the window was last sized for.
    fitted: f32,
    /// Where it was placed for (`Keycove::corner_at`).
    at: Option<[i32; 2]>,
    keys: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl CornerView {
    fn new(root: WeakEntity<Keycove>, asks: UnboundedSender<QuickAsk>, kind: Kind, at: Option<[i32; 2]>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let password = cx.new(|cx| SecureInput::new(placeholder(kind), cx));
        let mut subscriptions = vec![cx.subscribe_in(&password, window, |this, _, event, window, cx| match event {
            SecureInputEvent::Submit => this.submit(window, cx),
            SecureInputEvent::Changed => {
                this.error = None;
                cx.notify();
            }
        })];
        if let Some(root) = root.upgrade() {
            subscriptions.push(cx.observe(&root, |_, _, cx| cx.notify()));
        }
        // The section and the SSH queue change inside the vault view too.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(400)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
        let view = Self {
            root,
            asks,
            password,
            error: None,
            busy: false,
            settled: Default::default(),
            wrong: 0,
            unlocked: false,
            done: false,
            closing: false,
            shown: kind,
            fitted: kind.height(),
            at,
            keys: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        view.focus(kind, window, cx);
        view
    }

    fn need(&self, cx: &App) -> Need {
        self.root.upgrade().map_or(Need::Nothing, |root| root.read(cx).corner_need(cx))
    }

    fn focus(&self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        match kind {
            Kind::Password | Kind::Section => self.password.read(cx).focus(window),
            _ => window.focus(&self.keys),
        }
    }

    /// A new kind of card: fit the window to it and start the field over.
    fn switch_to(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = kind;
        // The answer is what counts then, not the unlock before it.
        self.unlocked &= kind != Kind::Pair;
        self.error = None;
        self.wrong = 0;
        self.password.update(cx, |field, _| {
            field.clear();
            field.invalid = false;
            field.set_placeholder(placeholder(kind));
        });
        self.focus(kind, window, cx);
    }

    /// Sizes the window to the card as drawn, and moves it when a browser asks from elsewhere.
    fn fit(&mut self, height: f32, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.root.upgrade().and_then(|root| root.read(cx).corner_at());
        if self.done || self.closing || ((height - self.fitted).abs() < 1. && at == self.at) {
            return;
        }
        self.fitted = height;
        self.at = at;
        crate::quick::show_placed(window.window_handle(), spot(height, at, cx), false, cx);
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        self.closing = true;
        // Not from inside a draw.
        cx.spawn_in(window, async move |_, cx| {
            let _ = cx.update(|window, _| window.remove_window());
        })
        .detach();
    }

    /// Closed by hand: anything still waiting on SSH is turned down.
    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(root) = self.root.upgrade() {
            root.update(cx, |root, cx| root.corner_closed(cx));
        }
        self.close(window, cx);
    }

    fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.done = true;
        let wait = if crate::motion::reduced() { Duration::from_millis(600) } else { DONE_FOR };
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update_in(cx, |this, window, cx| this.close(window, cx));
        })
        .detach();
    }

    fn submit(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.password.read(cx).is_empty() {
            return;
        }
        let kind = self.need(cx).kind();
        let typed = self.password.update(cx, |field, _| field.take_typed());
        match kind {
            Kind::Password => {
                let Ok(text) = std::str::from_utf8(typed.text.expose()).map(SecretString::new) else {
                    return;
                };
                let (reply, answer) = oneshot::channel();
                if self.asks.unbounded_send(QuickAsk::Unlock(text, typed.legacy, reply)).is_ok() {
                    self.wait(from_response(answer), true, cx);
                }
            }
            Kind::Section => {
                let (reply, answer) = oneshot::channel();
                if let Some(root) = self.root.upgrade() {
                    root.update(cx, |root, cx| root.corner_section(typed, reply, cx));
                    self.wait(async move { answer.await.unwrap_or_else(|_| Err(t("Couldn’t unlock").into())) }, true, cx);
                }
            }
            _ => {}
        }
    }

    fn hello(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        match self.need(cx).kind() {
            Kind::Password => {
                let (reply, answer) = oneshot::channel();
                if self.asks.unbounded_send(QuickAsk::Hello(reply)).is_ok() {
                    self.wait(from_response(answer), false, cx);
                }
            }
            Kind::Section => {
                let (reply, answer) = oneshot::channel();
                if let Some(root) = self.root.upgrade() {
                    root.update(cx, |root, cx| root.corner_section_hello(reply, cx));
                    self.wait(async move { answer.await.unwrap_or_else(|_| Err(t("Couldn’t unlock").into())) }, false, cx);
                }
            }
            _ => {}
        }
    }

    /// `typed`: a password was tried, so a refusal shakes the field.
    fn wait(&mut self, outcome: impl Future<Output = Result<(), SharedString>> + 'static, typed: bool, cx: &mut Context<Self>) {
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome = outcome.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match outcome {
                    Ok(()) => this.unlocked = true,
                    Err(message) => {
                        this.error = Some(message);
                        if typed {
                            this.wrong += 1;
                            this.password.update(cx, |field, cx| {
                                field.invalid = true;
                                cx.notify();
                            });
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// `serial`: the card the button or key was for.
    fn answer(&mut self, serial: u64, allow: bool, cx: &mut Context<Self>) {
        if allow && !self.settled.ready() {
            return;
        }
        if let Some(root) = self.root.upgrade() {
            root.update(cx, |root, cx| root.corner_answer(serial, allow, cx));
        }
    }

    fn answer_pair(&mut self, serial: u64, approve: bool, cx: &mut Context<Self>) {
        if approve && !self.settled.ready() {
            return;
        }
        if let Some(root) = self.root.upgrade() {
            root.update(cx, |root, cx| root.corner_pair(serial, approve, cx));
        }
    }

    fn update_now(&mut self, cx: &mut Context<Self>) {
        if let Some(root) = self.root.upgrade() {
            root.update(cx, |root, cx| root.corner_update_now(cx));
        }
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            match self.shown {
                // One request at a time; the next one shows.
                Kind::Sign => {
                    if let Need::Sign(card) = self.need(cx) {
                        self.answer(card.serial, false, cx);
                    }
                }
                Kind::Pair => {
                    if let Need::Pair(card) = self.need(cx) {
                        self.answer_pair(card.serial, false, cx);
                    }
                }
                _ => self.dismiss(window, cx),
            }
        }
    }
}

fn placeholder(kind: Kind) -> &'static str {
    if kind == Kind::Section { t("Section password") } else { t("Master password") }
}

async fn from_response(answer: oneshot::Receiver<Response>) -> Result<(), SharedString> {
    match answer.await {
        Ok(Response::Error { message, .. }) => Err(message.into()),
        Ok(_) => Ok(()),
        Err(_) => Err(t("Couldn’t unlock").into()),
    }
}

impl Render for CornerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let need = self.need(cx);
        if !self.done && !self.closing {
            match need.kind() {
                Kind::Nothing if self.unlocked => self.finish(window, cx),
                Kind::Nothing => self.close(window, cx),
                kind if kind != self.shown => self.switch_to(kind, window, cx),
                _ => {}
            }
        }
        let body = if self.done {
            self.render_done()
        } else {
            match need {
                Need::Vault { hello, app, browser, fill } => {
                    let line = match (browser, fill) {
                        (Some(browser), _) => tr!("The Keycove extension in {browser} wants to connect to your vault.", browser),
                        (_, Some(browser)) => tr!("Your logins will then appear in {browser}.", browser),
                        _ => t("Keycove started with your computer. Unlock it to use your passwords.").to_owned(),
                    };
                    self.render_password(Kind::Password, hello, app, line, cx)
                }
                Need::Section { hello, app } => {
                    self.render_password(Kind::Section, hello, app, t("Your SSH keys are in the protected section.").to_owned(), cx)
                }
                Need::Sign(card) => self.render_sign(card, cx),
                Need::Pair(card) => self.render_pair(card, cx),
                Need::Update(card) => self.render_update(card, window, cx),
                Need::Elsewhere => self.render_elsewhere(cx),
                Need::Nothing => div().into_any_element(),
            }
        };
        let card = div()
            .id("corner")
            .w_full()
            .flex_shrink_0()
            .when(self.done, |card| card.h(px(self.fitted)))
            .flex()
            .flex_col()
            .p(px(16.))
            .rounded(px(RADIUS))
            .bg(theme::pop_up_fill())
            .border_1()
            .border_color(theme::ink(0.14))
            .shadow(theme::pop_up_shadow())
            .child(body);
        let card = if self.done { fade_out(card) } else { crate::motion::enter(card, "corner-in", 16.) };
        let this = cx.entity().downgrade();
        div()
            .on_children_prepainted(move |children, window, cx| {
                if let Some(card) = children.first() {
                    let height = f32::from(card.size.height);
                    let _ = this.update(cx, |this, cx| this.fit(height, window, cx));
                }
            })
            .id("corner-frame")
            .size_full()
            .p(px(PAD))
            .flex()
            .flex_col()
            .justify_end()
            .text_color(rgb(TEXT))
            .font_family("Geist")
            .track_focus(&self.keys)
            .capture_key_down(cx.listener(Self::key_down))
            .child(card)
    }
}

/// Holds, then fades just before the window closes.
fn fade_out(card: gpui::Stateful<gpui::Div>) -> AnyElement {
    if crate::motion::reduced() {
        return card.into_any_element();
    }
    let hold = DONE_FOR.as_secs_f32();
    let fall = 0.22 / hold;
    card.with_animation("corner-out", Animation::new(DONE_FOR), move |card, t| {
        let left = ((1. - t) / fall).clamp(0., 1.);
        card.opacity(left).relative().top(px((1. - left) * 10.))
    })
    .into_any_element()
}

/// Icon tile, title and a line under it, with the close button.
fn header(tile: AnyElement, title: impl Into<SharedString>, line: impl Into<SharedString>, cx: &mut Context<CornerView>) -> AnyElement {
    div()
        .flex()
        .items_start()
        .gap(px(12.))
        .child(tile)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(title.into()))
                .child(div().text_size(px(12.)).line_height(px(16.)).text_color(rgb(DIM)).child(line.into())),
        )
        .child(
            theme::icon_button("corner-close", "X", MUTE)
                .size(px(24.))
                .on_click(cx.listener(|this, _, window, cx| this.dismiss(window, cx))),
        )
        .into_any_element()
}

fn glyph_tile(glyph: &str, color: u32) -> AnyElement {
    glyph_tile_with(icon(glyph, color, 16.).into_any_element())
}

fn glyph_tile_with(picture: AnyElement) -> AnyElement {
    div()
        .size(px(34.))
        .flex_shrink_0()
        .rounded(px(10.))
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(theme::RAISED))
        .border_1()
        .border_color(rgb(theme::LINE))
        .child(picture)
        .into_any_element()
}

impl CornerView {
    fn render_password(&mut self, kind: Kind, hello: bool, app: Option<String>, line: String, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.busy;
        let (tile, title, line) = match (kind, app) {
            (Kind::Section, Some(app)) => (glyph_tile("Lock", accent_text()), t("Unlock SSH keys"), tr!("{app} is asking for your SSH keys. They’re in the protected section.", app)),
            (Kind::Section, None) => (glyph_tile("Lock", accent_text()), t("Unlock SSH keys"), line),
            (_, Some(app)) => (theme::logo_tile(34.).into_any_element(), t("Unlock Keycove"), tr!("{app} is asking for your SSH keys.", app)),
            (_, None) => (theme::logo_tile(34.).into_any_element(), t("Unlock Keycove"), line),
        };
        let field = div().w_full().child(self.password.clone());
        let field = if self.wrong > 0 && !crate::motion::reduced() {
            field
                .with_animation(("corner-shake", self.wrong), Animation::new(Duration::from_millis(380)), |field, t| {
                    let swing = (t * std::f32::consts::PI * 6.).sin() * (1. - t) * 7.;
                    field.relative().left(px(swing))
                })
                .into_any_element()
        } else {
            field.into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .child(header(tile, title, line, cx))
            .child(div().mt(px(14.)).child(field))
            .children(self.error.clone().map(|error| {
                div().mt(px(8.)).px(px(2.)).text_size(px(12.)).line_height(px(16.)).text_color(rgb(DANGER)).child(error)
            }))
            .child(
                div()
                    .mt(px(14.))
                    .flex()
                    .gap(px(8.))
                    .when(hello, |row| {
                        row.child(
                            theme::secondary_button("corner-hello")
                                .w(px(44.))
                                .h(px(36.))
                                .justify_center()
                                .child(icon(crate::hello::GLYPH, DIM, 16.))
                                .on_click(cx.listener(|this, _, _, cx| this.hello(cx))),
                        )
                    })
                    .child(
                        theme::primary_button("corner-unlock", if busy { t("Unlocking…") } else { t("Unlock") })
                            .flex_1()
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
            .into_any_element()
    }

    fn render_sign(&mut self, card: SignCard, cx: &mut Context<Self>) -> AnyElement {
        let serial = card.serial;
        self.settled.drawn(serial);
        let note = if card.waiting > 0 {
            tr!("Decline if you didn’t initiate this. {waiting} more {waiting|request|requests} waiting.", waiting = card.waiting)
        } else {
            t("Decline if you didn’t initiate this.").to_owned()
        };
        let key = div()
            .mt(px(14.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(10.))
            .bg(theme::field())
            .border_1()
            .border_color(rgb(theme::LINE))
            .flex()
            .flex_col()
            .gap(px(3.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(icon("Key", accent_text(), 13.))
                    .child(div().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(card.title.clone())),
            )
            .when(!card.detail.is_empty(), |key| key.child(div().text_size(px(11.5)).text_color(rgb(DIM)).truncate().child(card.detail.clone())))
            .child(div().text_size(px(10.5)).font_family(MONO).text_color(rgb(MUTE)).truncate().child(card.path.clone()));
        let body = div()
            .flex()
            .flex_col()
            .child(header(
                glyph_tile("Terminal", DIM),
                t("Use SSH key?"),
                tr!("{app} wants to use this key to {what}.", app = card.app, what = card.what),
                cx,
            ))
            .child(key)
            .children(card.remember.map(|remember| {
                theme::tabbable(div().id("corner-remember"))
                    .mt(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .cursor_pointer()
                    .child(theme::toggle(remember))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.5))
                            .line_height(px(15.))
                            .text_color(rgb(DIM))
                            .child(t("Allow this program to use this key for 10 minutes without asking")),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        crate::motion::flipped();
                        if let Some(root) = this.root.upgrade() {
                            root.update(cx, |root, cx| root.corner_remember(cx));
                        }
                    }))
            }))
            .child(div().mt(px(10.)).text_size(px(11.)).text_color(rgb(MUTE)).child(note))
            .child(
                div()
                    .mt(px(14.))
                    .flex()
                    .gap(px(8.))
                    .child(
                        theme::secondary_button("corner-deny")
                            .flex_1()
                            .h(px(36.))
                            .justify_center()
                            .child(t("Decline"))
                            .on_click(cx.listener(move |this, _, _, cx| this.answer(serial, false, cx))),
                    )
                    .child(theme::primary_button("corner-allow", t("Allow")).flex_1().on_click(cx.listener(move |this, _, _, cx| this.answer(serial, true, cx)))),
            );
        crate::motion::fade(body, SharedString::from(format!("corner-sign-{}", card.serial)))
    }

    fn render_pair(&mut self, card: PairCard, cx: &mut Context<Self>) -> AnyElement {
        let PairCard { serial, browser, code } = card;
        // Apart from the SSH requests' numbers.
        self.settled.drawn(serial | 1 << 63);
        let tile = match crate::program_icon::of(&browser.program) {
            Some(logo) => glyph_tile_with(gpui::img(logo).size(px(22.)).into_any_element()),
            None => glyph_tile("Globe", DIM),
        };
        let line = if code.is_empty() {
            tr!("The Keycove extension in {browser} wants to connect to your vault.", browser = browser.name)
        } else {
            tr!("The Keycove extension in {browser} wants to connect to your vault. Approve only if this code matches the one in the extension.", browser = browser.name)
        };
        let signer = browser.signer.as_ref().map(|signer| SharedString::from(tr!("Signed by {signer}", signer = signer)));
        let origin = if browser.verified {
            div()
                .mt(px(12.))
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(rgb(SUCCESS))
                .child(icon("ShieldCheck", SUCCESS, 13.))
                .child(signer.unwrap_or_else(|| t("Installed by your system").into()))
        } else {
            div()
                .mt(px(14.))
                .px(px(12.))
                .py(px(10.))
                .rounded(px(10.))
                .bg(theme::field())
                .border_1()
                .border_color(rgb(theme::LINE))
                .flex()
                .flex_col()
                .gap(px(4.))
                .text_size(px(11.5))
                .line_height(px(15.))
                .child(div().text_color(rgb(theme::WARN)).child(t("Keycove doesn’t know this browser. Approve only if you installed it.")))
                .child(div().text_color(rgb(MUTE)).child(browser.program.display().to_string()))
                .child(div().text_color(rgb(MUTE)).child(signer.unwrap_or_else(|| t("Not signed").into())))
        };
        let body = div()
            .flex()
            .flex_col()
            .child(header(tile, t("Connect browser"), line, cx))
            .child(origin)
            .when(!code.is_empty(), |body| {
                body.child(
                    div()
                        .mt(px(10.))
                        .py(px(8.))
                        .rounded(px(10.))
                        .bg(theme::field())
                        .border_1()
                        .border_color(rgb(theme::LINE))
                        .flex()
                        .justify_center()
                        .font_family(MONO)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(22.))
                        .text_color(rgb(accent_text()))
                        .child(code),
                )
            })
            .child(div().mt(px(10.)).text_size(px(11.)).text_color(rgb(MUTE)).child(t("Decline if you didn’t make this request.")))
            .child(
                div()
                    .mt(px(14.))
                    .flex()
                    .gap(px(8.))
                    .child(
                        theme::secondary_button("corner-pair-deny")
                            .flex_1()
                            .h(px(36.))
                            .justify_center()
                            .child(t("Decline"))
                            .on_click(cx.listener(move |this, _, _, cx| this.answer_pair(serial, false, cx))),
                    )
                    .child(
                        theme::primary_button("corner-pair-allow", t("Approve"))
                            .flex_1()
                            .on_click(cx.listener(move |this, _, _, cx| this.answer_pair(serial, true, cx))),
                    ),
            );
        crate::motion::fade(body, SharedString::from(format!("corner-pair-{serial}")))
    }

    fn render_update(&mut self, card: UpdateCard, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let _ = window;
        let busy = card.progress.is_some() || card.installing;
        let line = tr!("You have {current}. Keycove closes for a moment and opens again.", current = env!("CARGO_PKG_VERSION"));
        let line = if card.manual { tr!("You have {current}. Download the new version from its release page.", current = env!("CARGO_PKG_VERSION")) } else { line };
        let notes = (!card.notes.is_empty()).then(|| {
            div()
                .mt(px(12.))
                .px(px(12.))
                .py(px(10.))
                .rounded(px(10.))
                .bg(theme::field())
                .border_1()
                .border_color(rgb(theme::LINE))
                .flex()
                .flex_col()
                .gap(px(4.))
                .children(card.notes.iter().map(|note| {
                    div()
                        .flex()
                        .gap(px(8.))
                        .text_size(px(11.5))
                        .line_height(px(15.))
                        .text_color(rgb(DIM))
                        .child(div().flex_shrink_0().text_color(rgb(accent_text())).child("•"))
                        .child(div().flex_1().min_w_0().child(note.clone()))
                }))
        });
        let progress = card.progress.map(|fraction| {
            div()
                .mt(px(14.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .h(px(6.))
                        .w_full()
                        .rounded_full()
                        .bg(theme::ink(0.08))
                        .child(div().h_full().rounded_full().bg(rgb(accent_text())).w(gpui::relative(fraction.clamp(0.02, 1.)))),
                )
                .child(div().text_size(px(11.5)).text_color(rgb(DIM)).child(tr!("Downloading… {percent}%", percent = (fraction * 100.).round() as u32)))
        });
        let buttons = (!busy).then(|| {
            div()
                .mt(px(14.))
                .flex()
                .gap(px(8.))
                .child(
                    theme::secondary_button("corner-later")
                        .flex_1()
                        .h(px(36.))
                        .justify_center()
                        .child(t("Later"))
                        .on_click(cx.listener(|this, _, window, cx| this.dismiss(window, cx))),
                )
                .child(
                    theme::primary_button(
                        "corner-update",
                        if card.manual {
                            t("Download")
                        } else if card.error.is_some() {
                            t("Try again")
                        } else {
                            t("Update")
                        },
                    )
                    .flex_1()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.update_now(cx);
                        if card.manual {
                            this.dismiss(window, cx);
                        }
                    })),
                )
        });
        div()
            .flex()
            .flex_col()
            .child(header(theme::logo_tile(34.).into_any_element(), tr!("Keycove {version} is available", version = card.version), line, cx))
            .children(notes)
            .children(progress)
            .when(card.installing, |body| {
                body.child(div().mt(px(14.)).text_size(px(12.)).text_color(rgb(DIM)).child(t("Starting the update…")))
            })
            .children(card.error.map(|error| {
                div()
                    .mt(px(10.))
                    .px(px(2.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(rgb(DANGER))
                    .child(tr!("Couldn’t update: {error}", error))
            }))
            .children(buttons)
            .into_any_element()
    }

    fn render_elsewhere(&mut self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .child(header(theme::logo_tile(34.).into_any_element(), t("Open Keycove to continue"), t("This vault can only be opened in the Keycove window."), cx))
            .child(
                div().mt(px(14.)).flex().justify_end().child(
                    theme::primary_button("corner-main", t("Open Keycove")).px(px(18.)).on_click(cx.listener(|this, _, window, cx| {
                        let _ = this.asks.unbounded_send(QuickAsk::ShowMain);
                        this.close(window, cx);
                    })),
                ),
            )
            .into_any_element()
    }

    /// Padlock opening, a ring going out, then the window closes.
    fn render_done(&self) -> AnyElement {
        const STAGE: f32 = 76.;
        let still = crate::motion::reduced();
        let ripple = div().absolute().rounded_full().border_2().border_color(alpha(SUCCESS, 0.6));
        let ripple = if still {
            div().into_any_element()
        } else {
            ripple
                .with_animation("corner-ripple", Animation::new(Duration::from_millis(900)).with_easing(ease_out), |ring, t| {
                    let side = 44. + t * (STAGE - 44.);
                    let at = (STAGE - side) / 2.;
                    ring.size(px(side)).left(px(at)).top(px(at)).opacity((1. - t) * 0.9)
                })
                .into_any_element()
        };
        let lock = div().absolute().inset_0().flex().items_center().justify_center().child(icon("Lock", SUCCESS, 20.));
        let open = div().absolute().inset_0().flex().items_center().justify_center().child(icon("Unlock", SUCCESS, 20.));
        let (lock, open) = if still {
            (div().into_any_element(), open.into_any_element())
        } else {
            (
                lock.with_animation("corner-lock", Animation::new(Duration::from_millis(420)), |lock, t| lock.opacity(if t < 0.55 { 1. } else { 0. }))
                    .into_any_element(),
                open.with_animation("corner-open", Animation::new(Duration::from_millis(420)).with_easing(ease_out), |open, t| {
                    let shown = ((t - 0.5) / 0.5).clamp(0., 1.);
                    open.opacity(if t < 0.5 { 0. } else { 1. }).top(px((1. - shown) * -3.))
                })
                .into_any_element(),
            )
        };
        let badge = div()
            .relative()
            .size(px(STAGE))
            .flex()
            .items_center()
            .justify_center()
            .child(ripple)
            .child(
                div()
                    .relative()
                    .size(px(44.))
                    .rounded_full()
                    .bg(alpha(SUCCESS, 0.14))
                    .border_1()
                    .border_color(alpha(SUCCESS, 0.35))
                    .child(lock)
                    .child(open),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .child(badge)
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(t("Vault unlocked")))
            .child(div().text_size(px(12.)).text_color(rgb(DIM)).child(t("Your vault is open.")))
            .into_any_element()
    }
}

fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}
