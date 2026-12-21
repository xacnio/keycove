//! Quick search: a small window over every other program, opened with a shortcut from anywhere.
//! Type to find a login, copy its username, password or 2FA code, and the window goes away and
//! hands the focus back so the copy can be pasted. Esc, or clicking elsewhere, closes it too.
//!
//! The window the shortcut was pressed in decides what comes first: a login linked to that
//! program, or whose site the browser is showing. A login copied from a moment ago stays at the
//! top with its next field ready: username, then password, then the 2FA code.
//!
//! On Windows, Ctrl+Enter (or the keyboard button) types the login into that window instead:
//! see `autotype`. The 2FA code's copy moves to Alt+Enter there.

use keycove_i18n::{t, tr};
use crate::app::Keycove;
use crate::global_key::{self, Pressed};
use crate::secure_input::{SecureInput, SecureInputEvent};
use crate::theme::{self, accent_text, DIM, MUTE, TEXT, icon, px};
use crate::vault_view::VaultView;
use crate::vault_view::quick_api::{QuickField, QuickRow};
use futures::channel::mpsc::UnboundedSender;
use futures::channel::oneshot;
use gpui::prelude::*;
use gpui::{AnyElement, App, Bounds, Context, Entity, FontWeight, KeyDownEvent, SharedString, Subscription, TitlebarOptions, WeakEntity, Window, WindowBounds, WindowKind, WindowOptions, div, point, size};
use crate::theme::rgb;
use gpui_component::input::{Input, InputEvent, InputState};
use keycove_bridge::Response;
use keycove_core::apps::{AppLink, Focus, Reason, app_stem};
use keycove_core::model::ItemKind;
use keycove_core::{ItemId, SecretString};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// What the window asks of the main one, which owns the vault and its window.
pub enum QuickAsk {
    /// The password, and the old reading of its keys when that differs (see `Typed`).
    Unlock(SecretString, Option<keycove_crypto::SecretBytes>, oneshot::Sender<Response>),
    Hello(oneshot::Sender<Response>),
    ShowMain,
}

/// The vault as quick search sees it.
pub enum Vault {
    Open(Entity<VaultView>),
    Locked { password: bool, hello: bool },
    /// No vault yet, or one that must be opened in the main window first.
    Elsewhere,
}

/// The last copy, which keeps its login at the top for a while.
struct Last {
    id: ItemId,
    field: QuickField,
    at: Instant,
}

static LAST: Mutex<Option<Last>> = Mutex::new(None);
const PINNED_FOR: Duration = Duration::from_secs(3 * 60);

/// The glass panel's size; the window is `PAD` larger all round.
const WIDTH: f32 = 480.;
const HEIGHT: f32 = 340.;
/// How far the panel keeps from the edges of the screen's work area, in logical pixels.
const MARGIN: f32 = 20.;
/// See-through room around the panel for its shadow.
const PAD: f32 = 14.;
/// The panel's corners: round enough to read as a pill, and what the search field's (half its
/// height, 10 px in) runs alongside.
const RADIUS: f32 = 30.;

/// Where on the screen quick search opens, chosen in its settings: a corner, or the middle of the
/// top or bottom edge. Kept on this device only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Position {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
    /// Also what a name from a newer Keycove reads as (serde wants that one last).
    #[default]
    #[serde(other)]
    TopCenter,
}

impl Position {
    /// As the picker lays them out: the top row, then the bottom one.
    pub const ALL: [Self; 6] = [Self::TopLeft, Self::TopCenter, Self::TopRight, Self::BottomLeft, Self::BottomCenter, Self::BottomRight];

    pub fn label(self) -> &'static str {
        match self {
            Self::TopLeft => t("Top left"),
            Self::TopCenter => t("Top center"),
            Self::TopRight => t("Top right"),
            Self::BottomLeft => t("Bottom left"),
            Self::BottomCenter => t("Bottom center"),
            Self::BottomRight => t("Bottom right"),
        }
    }

    /// How far across and down the room left in the work area the window sits: 0, ½ or 1.
    pub fn anchor(self) -> (f32, f32) {
        match self {
            Self::TopLeft => (0., 0.),
            Self::TopCenter => (0.5, 0.),
            Self::TopRight => (1., 0.),
            Self::BottomLeft => (0., 1.),
            Self::BottomCenter => (0.5, 1.),
            Self::BottomRight => (1., 1.),
        }
    }
}

/// Opens the window for a press of the shortcut, at `position` on the display the pressed-in
/// window is on.
pub fn open(root: WeakEntity<Keycove>, asks: UnboundedSender<QuickAsk>, pressed: Pressed, position: Position, cx: &mut App) -> Option<gpui::AnyWindowHandle> {
    let display = pressed
        .monitor
        .and_then(|(x, y)| {
            cx.displays().into_iter().find(|display| {
                let origin = display.bounds().origin;
                (f32::from(origin.x) - x).abs() < 2. && (f32::from(origin.y) - y).abs() < 2.
            })
        })
        .or_else(|| cx.primary_display());
    let window_size = size(px(WIDTH + 2. * PAD), px(HEIGHT + 2. * PAD));
    let mut spot = match &display {
        Some(display) => crate::platform::spot_on(display.as_ref(), window_size, position.anchor(), f32::from(px(MARGIN - PAD))),
        None => crate::platform::Spot { bounds: Bounds::centered(None, window_size, cx), physical: None },
    };
    // Demo runs open off screen and never take the focus.
    #[cfg(debug_assertions)]
    let quiet = crate::demo::quiet();
    #[cfg(not(debug_assertions))]
    let quiet = false;
    if quiet {
        spot = crate::platform::Spot { bounds: Bounds::new(point(px(-3000.), px(80.)), window_size), physical: None };
    }
    let bounds = spot.bounds;
    let handle = cx
        .open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some(t("Keycove quick search").into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                kind: WindowKind::PopUp,
                // Outside the rounded panel the desktop shows.
                window_background: gpui::WindowBackgroundAppearance::Transparent,
                focus: !quiet,
                // It shows once placed: see below.
                show: false,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                display_id: display.as_ref().map(|display| display.id()),
                window_decorations: cfg!(target_os = "linux").then_some(gpui::WindowDecorations::Client),
                ..Default::default()
            },
            |window, cx| {
                crate::platform::bare_frame(window);
                crate::platform::hide_window_buttons(window);
                crate::platform::apply_capture_protection(window);
                crate::platform::keep_on_top(window);
                let view = cx.new(|cx| QuickView::new(root, asks, pressed, window, cx));
                cx.new(|cx| gpui_component::Root::new(view, window, cx).see_through())
            },
        )
        .ok()?;
    // GPUI opens pop-ups at the system's default size, and only hears of a new size while the
    // app is not being updated: the window is placed and shown from a task.
    let handle: gpui::AnyWindowHandle = handle.into();
    cx.spawn(async move |cx| {
        if let Ok(Some(placement)) = cx.update_window(handle, |_, window, _| crate::platform::placement(window, spot)) {
            crate::platform::place(placement, !quiet);
        }
        // X11 leaves a window opened hidden unmapped until it is shown (Wayland maps it anyway).
        #[cfg(target_os = "linux")]
        let _ = cx.update_window(handle, |_, window, _| {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let x11 = match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
                Ok(RawWindowHandle::Xcb(x11)) => Some(x11.window.get()),
                Ok(RawWindowHandle::Xlib(x11)) => Some(x11.window as u32),
                _ => None,
            };
            if let Some(x11) = x11 {
                global_key::linux::prepare_x11(x11);
            }
            window.set_window_shown(true);
            if quiet {
                return;
            }
            // X11: asked as the shortcut's press, which the window manager lets take the focus
            // from the program in front. Wayland: with the token the portal handed over.
            match x11 {
                Some(x11) => global_key::linux::activate_x11(x11),
                None => window.activate_window(),
            }
        });
    })
    .detach();
    Some(handle)
}

pub struct QuickView {
    root: WeakEntity<Keycove>,
    asks: UnboundedSender<QuickAsk>,
    focus: Option<Focus>,
    /// The window to hand the focus back to.
    target: isize,
    search: Entity<InputState>,
    password: Entity<SecureInput>,
    selected: usize,
    /// The list's scroll, kept on the selected row.
    scroll: gpui::ScrollHandle,
    /// The rows as last drawn, for the keyboard: each login, the field Enter copies and whether
    /// it is a login (auto-type types its username and password, else its code).
    shown: Vec<(ItemId, QuickField, bool)>,
    error: Option<SharedString>,
    busy: bool,
    /// Set once the window had the focus; only then does losing it close the window.
    was_active: bool,
    /// A login just linked to the window's program, to say so.
    linked: Option<ItemId>,
    /// The window's own focus, for Esc when no field is shown (Touch ID or Hello only, no vault).
    keys: gpui::FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl QuickView {
    fn new(root: WeakEntity<Keycove>, asks: UnboundedSender<QuickAsk>, pressed: Pressed, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search sites, users, apps…")));
        let password = cx.new(|cx| SecureInput::new(t("Master password"), cx));
        let mut subscriptions = vec![
            cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.selected = 0;
                    this.scroll.scroll_to_item(0);
                    this.error = None;
                    cx.notify();
                }
            }),
            cx.subscribe_in(&password, window, |this, _, event, window, cx| match event {
                SecureInputEvent::Submit => this.unlock(window, cx),
                SecureInputEvent::Changed => {
                    this.error = None;
                    cx.notify();
                }
            }),
            // Clicking anywhere else closes it, as a menu would.
            cx.observe_window_activation(window, |this: &mut Self, window, _| {
                #[cfg(debug_assertions)]
                if crate::demo::quiet() {
                    return;
                }
                if window.is_window_active() {
                    this.was_active = true;
                } else if this.was_active {
                    window.remove_window();
                }
            }),
        ];
        if let Some(root) = root.upgrade() {
            subscriptions.push(cx.observe(&root, |_, _, cx| cx.notify()));
        }
        // 2FA codes count down.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
        let view = Self {
            root,
            asks,
            focus: pressed.focus,
            target: pressed.window,
            search,
            password,
            selected: 0,
            scroll: gpui::ScrollHandle::new(),
            shown: Vec::new(),
            error: None,
            busy: false,
            was_active: false,
            linked: None,
            keys: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        view.focus_input(window, cx);
        view
    }

    fn focus_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        match self.vault(cx) {
            Vault::Locked { password: true, .. } => self.password.read(cx).focus(window),
            Vault::Open(_) => self.search.update(cx, |search, cx| search.focus(window, cx)),
            _ => window.focus(&self.keys),
        }
    }

    fn vault(&self, cx: &App) -> Vault {
        self.root.upgrade().map_or(Vault::Elsewhere, |root| root.read(cx).quick_vault())
    }

    fn view(&self, cx: &App) -> Option<Entity<VaultView>> {
        match self.vault(cx) {
            Vault::Open(view) => Some(view),
            _ => None,
        }
    }

    fn close(&mut self, give_back: bool, window: &mut Window) {
        window.remove_window();
        if give_back {
            global_key::restore(self.target);
        }
    }

    fn copy(&mut self, id: ItemId, field: QuickField, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.view(cx) else {
            return;
        };
        match view.update(cx, |view, cx| view.quick_copy(id, field, cx)) {
            Ok(_) => {
                *LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Last { id, field, at: Instant::now() });
                self.close(true, window);
            }
            Err(error) => {
                self.error = Some(error.into());
                cx.notify();
            }
        }
    }

    /// Types the login (`field` none: username, Tab, password) or one field into the window the
    /// shortcut was pressed in: quick search closes, hands that window the focus back, and a
    /// thread of its own types once it is in front again. A refusal known beforehand shows here
    /// and the window stays, so the person can still copy; one found later is a toast.
    fn type_in(&mut self, id: ItemId, field: Option<QuickField>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.view(cx) else {
            return;
        };
        if let Err(refusal) = crate::autotype::check(self.target) {
            self.error = Some(refusal.message().into());
            cx.notify();
            return;
        }
        let enter = view.read(cx).settings().quick_type_enter;
        let (steps, last) = match view.read(cx).quick_type_steps(id, field, enter) {
            Ok(plan) => plan,
            Err(error) => {
                self.error = Some(error.into());
                cx.notify();
                return;
            }
        };
        let target = self.target;
        self.close(true, window);
        let (done, typed) = oneshot::channel();
        let started = std::thread::Builder::new().name("keycove-autotype".into()).spawn(move || {
            let result = crate::autotype::run(target, &steps);
            // The secrets are wiped (`Zeroizing`) as soon as they are typed.
            drop(steps);
            let _ = done.send(result);
        });
        view.update(cx, |_, cx| {
            cx.spawn(async move |view, cx| {
                let result = match started {
                    Ok(_) => typed.await.unwrap_or(Err(crate::autotype::Refusal::Blocked)),
                    Err(_) => Err(crate::autotype::Refusal::Blocked),
                };
                let _ = view.update(cx, |view, cx| match result {
                    Ok(()) => {
                        view.quick_used(id, cx);
                        *LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Last { id, field: last, at: Instant::now() });
                    }
                    Err(refusal) => view.notify_toast(refusal.message(), cx),
                });
            })
            .detach();
        });
    }

    fn link(&mut self, id: ItemId, cx: &mut Context<Self>) {
        let (Some(view), Some(focus)) = (self.view(cx), self.focus.clone()) else {
            return;
        };
        let link = AppLink { platform: focus.platform, id: focus.app.clone(), title: String::new(), name: app_stem(&focus.app) };
        match view.update(cx, |view, cx| view.link_app(id, link, cx)) {
            Ok(()) => self.linked = Some(id),
            Err(error) => self.error = Some(error.into()),
        }
        cx.notify();
    }

    fn unlock(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.password.read(cx).is_empty() {
            return;
        }
        let typed = self.password.update(cx, |field, _| field.take_typed());
        let Ok(text) = std::str::from_utf8(typed.text.expose()).map(SecretString::new) else {
            return;
        };
        let (reply, answer) = oneshot::channel();
        if self.asks.unbounded_send(QuickAsk::Unlock(text, typed.legacy, reply)).is_err() {
            return;
        }
        self.wait_for(answer, cx);
    }

    fn hello(&mut self, cx: &mut Context<Self>) {
        let (reply, answer) = oneshot::channel();
        if !self.busy && self.asks.unbounded_send(QuickAsk::Hello(reply)).is_ok() {
            self.wait_for(answer, cx);
        }
    }

    fn wait_for(&mut self, answer: oneshot::Receiver<Response>, cx: &mut Context<Self>) {
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                if let Ok(Response::Error { message, .. }) = answer {
                    this.error = Some(message.into());
                    this.password.update(cx, |field, cx| {
                        field.invalid = true;
                        cx.notify();
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        if key == "escape" {
            cx.stop_propagation();
            self.close(true, window);
            return;
        }
        if self.shown.is_empty() {
            return;
        }
        let control = modifiers.control || modifiers.platform;
        let moved = match key {
            "down" | "up" | "pagedown" | "pageup" => Some(step(self.selected, self.shown.len(), key, self.page())),
            // Plain Home and End stay the search field's.
            "home" if control => Some(0),
            "end" if control => Some(self.shown.len() - 1),
            _ => None,
        };
        if let Some(selected) = moved {
            self.selected = selected;
            self.scroll.scroll_to_item(selected);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        match key {
            "enter" => {
                let Some(&(id, suggested, login)) = self.shown.get(self.selected.min(self.shown.len() - 1)) else {
                    return;
                };
                cx.stop_propagation();
                match enter_action(modifiers.shift, modifiers.control, modifiers.alt, modifiers.platform, crate::autotype::SUPPORTED) {
                    Enter::Type => self.type_in(id, typed_field(login), window, cx),
                    Enter::Copy(Some(field)) => self.copy(id, field, window, cx),
                    Enter::Copy(None) => self.copy(id, suggested, window, cx),
                }
            }
            _ => {}
        }
    }
}

impl QuickView {
    /// How many rows the list shows at once, for Page Up and Page Down.
    fn page(&self) -> usize {
        let height = f32::from(self.scroll.bounds().size.height);
        ((height / f32::from(px(ROW_HEIGHT + ROW_GAP))) as usize).max(1)
    }
}

/// The row selected after `key` (Down, Up, Page Down, Page Up) from `selected` among `count`
/// rows, `page` of them in view. Stays on the first and last rows rather than wrapping.
fn step(selected: usize, count: usize, key: &str, page: usize) -> usize {
    let last = count.saturating_sub(1);
    match key {
        "down" => (selected + 1).min(last),
        "up" => selected.saturating_sub(1),
        "pagedown" => (selected + page.max(1)).min(last),
        "pageup" => selected.saturating_sub(page.max(1)),
        _ => selected.min(last),
    }
}

/// What Enter does with the selected row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Enter {
    /// Copies this field, or (none) the suggested one.
    Copy(Option<QuickField>),
    Type,
}

/// Enter alone copies the suggestion, Shift+Enter the username. Where auto-type is supported
/// Ctrl+Enter types and Alt+Enter copies the 2FA code; elsewhere Ctrl (Cmd) + Enter copies it.
fn enter_action(shift: bool, control: bool, alt: bool, platform: bool, can_type: bool) -> Enter {
    if shift {
        Enter::Copy(Some(QuickField::Username))
    } else if can_type && control {
        Enter::Type
    } else if (can_type && alt) || (!can_type && (control || platform)) {
        Enter::Copy(Some(QuickField::Code))
    } else {
        Enter::Copy(None)
    }
}

/// What auto-type types for a row: a login's username and password (none), else its code.
fn typed_field(login: bool) -> Option<QuickField> {
    (!login).then_some(QuickField::Code)
}

const ROW_HEIGHT: f32 = 44.;
const ROW_GAP: f32 = 2.;

/// Demo: as if a field of `id` had just been copied.
#[cfg(debug_assertions)]
pub fn demo_pin(id: ItemId, field: QuickField) {
    *LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Last { id, field, at: Instant::now() });
}

/// The last copy, while it still pins its login.
fn last() -> Option<(ItemId, QuickField)> {
    let last = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    last.as_ref().filter(|last| last.at.elapsed() < PINNED_FOR).map(|last| (last.id, last.field))
}

/// The fields a row offers.
fn fields(row: &QuickRow) -> Vec<QuickField> {
    let mut fields = Vec::new();
    if row.overview.kind == ItemKind::Login {
        fields.push(QuickField::Username);
        fields.push(QuickField::Password);
    }
    if row.overview.has_totp {
        fields.push(QuickField::Code);
    }
    fields
}

/// What Enter copies: the field after the one copied last, else the password (or the code).
fn suggested(row: &QuickRow, copied: Option<QuickField>) -> QuickField {
    let offered = fields(row);
    let next = match copied {
        Some(QuickField::Username) => Some(QuickField::Password),
        Some(QuickField::Password) => Some(QuickField::Code),
        Some(QuickField::Code) => Some(QuickField::Code),
        None => None,
    };
    next.filter(|field| offered.contains(field))
        .or_else(|| offered.iter().copied().find(|field| *field == QuickField::Password))
        .or_else(|| offered.first().copied())
        .unwrap_or(QuickField::Password)
}

impl Render for QuickView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.vault(cx) {
            Vault::Open(view) => {
                // Unlocked with Touch ID or Hello: the search field takes the keys now.
                if self.keys.is_focused(window) {
                    self.search.update(cx, |search, cx| search.focus(window, cx));
                }
                self.render_list(view, window, cx)
            }
            Vault::Locked { password, hello } => self.render_locked(password, hello, cx),
            Vault::Elsewhere => self.render_elsewhere(cx),
        };
        // The window is see-through: the panel, a rounded pane of glass, floats in it with room
        // for its shadow.
        div()
            .id("quick-frame")
            .size_full()
            .p(px(PAD))
            .text_color(rgb(TEXT))
            .font_family("Geist")
            .track_focus(&self.keys)
            .capture_key_down(cx.listener(Self::key_down))
            .child(
                div()
                    .id("quick")
                    .size_full()
                    .flex()
                    .flex_col()
                    .rounded(px(RADIUS))
                    .bg(theme::pop_up_fill())
                    .border_1()
                    .border_color(theme::ink(0.14))
                    .shadow(theme::pop_up_shadow())
                    .child(body),
            )
    }
}

impl QuickView {
    fn render_list(&mut self, view: Entity<VaultView>, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let query = self.search.read(cx).value().to_string();
        let mut rows = view.read(cx).quick_rows(self.focus.as_ref(), &query);
        // The login copied a moment ago comes first, whatever the window.
        let pinned = last().filter(|(id, _)| rows.iter().any(|row| row.id == *id));
        if let Some((id, _)) = pinned
            && let Some(at) = rows.iter().position(|row| row.id == id)
        {
            let row = rows.remove(at);
            rows.insert(0, row);
        }
        self.shown = rows
            .iter()
            .map(|row| {
                let copied = pinned.filter(|(id, _)| *id == row.id).map(|(_, field)| field);
                (row.id, suggested(row, copied), row.overview.kind == ItemKind::Login)
            })
            .collect();
        self.selected = self.selected.min(rows.len().saturating_sub(1));
        let fitting = rows.iter().filter(|row| row.reason.is_some()).count();

        let mut list = div()
            .id("quick-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .size_full()
            .px(px(8.))
            .py(px(4.))
            .flex()
            .flex_col()
            .gap(px(ROW_GAP));
        if rows.is_empty() {
            list = list.child(
                div()
                    .py(px(28.))
                    .flex()
                    .justify_center()
                    .text_size(px(12.5))
                    .text_color(rgb(MUTE))
                    .child(if query.trim().is_empty() { t("No logins in this vault") } else { t("No results") }),
            );
        }
        for (index, row) in rows.iter().enumerate() {
            let is_pinned = pinned.is_some_and(|(id, _)| id == row.id);
            list = list.child(self.render_row(index, row, is_pinned, &view, cx));
        }

        let selected_row = rows.get(self.selected);
        let can_link = self.focus.as_ref().is_some_and(|focus| !focus.app.is_empty() && !focus.is_browser())
            && selected_row.is_some_and(|row| row.reason != Some(Reason::App) && row.overview.kind == ItemKind::Login);
        let link_button = selected_row.filter(|_| can_link).map(|row| {
            let id = row.id;
            let app = self.focus.as_ref().map(|focus| app_stem(&focus.app)).unwrap_or_default();
            let done = self.linked == Some(id);
            div()
                .id("quick-link")
                .flex()
                .items_center()
                .gap(px(5.))
                .px(px(6.))
                .h(px(20.))
                .rounded_full()
                .text_size(px(10.5))
                .text_color(rgb(if done { theme::SUCCESS } else { DIM }))
                .when(!done, |button| button.cursor_pointer().hover(|style| style.bg(theme::hover()).text_color(rgb(TEXT))))
                .child(icon(if done { "Check" } else { "Link" }, if done { theme::SUCCESS } else { MUTE }, 12.))
                .child(if done { tr!("Paired with {app}", app) } else { tr!("Pair with {app}", app) })
                .when(!done, |button| button.on_click(cx.listener(move |this, _, _, cx| this.link(id, cx))))
        });

        let crowded = link_button.is_some();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_search(cx))
            .children(self.focus.as_ref().filter(|focus| !focus.title.is_empty() || !focus.app.is_empty()).map(|focus| {
                div()
                    .px(px(20.))
                    .pb(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_size(px(11.))
                    .text_color(rgb(MUTE))
                    .child(icon(if focus.is_browser() { "Globe" } else { "Monitor" }, MUTE, 12.))
                    .child(theme::one_line(focus.label()).text_color(rgb(DIM)).max_w(px(260.)))
                    .when(fitting > 0 && query.trim().is_empty(), |line| {
                        line.child(tr!("· {fitting} {fitting|match|matches}", fitting))
                    })
            }))
            // The results scroll in an area of their own, clipped between a hairline under the
            // header and the hints row, so a row scrolled half out never runs into either.
            .child(div().mx(px(18.)).h(px(1.)).flex_shrink_0().bg(theme::ink(0.08)))
            .child(div().id("quick-results").flex_1().min_h_0().overflow_hidden().child(list))
            .child(
                // Inset, so its line stays clear of the panel's round bottom corners.
                div()
                    .h(px(32.))
                    .mx(px(18.))
                    .mb(px(4.))
                    .border_t_1()
                    .border_color(theme::ink(0.08))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .text_size(px(10.5))
                    .text_color(rgb(MUTE))
                    .children(self.error.clone().map(|error| div().text_color(rgb(theme::DANGER)).child(error)))
                    .when(self.error.is_none(), |footer| {
                        footer
                            .child(hint("↵", t("Copy")))
                            // Four hints and the pairing button do not fit side by side.
                            .when(!(crate::autotype::SUPPORTED && crowded), |footer| footer.child(hint("⇧↵", t("Username"))))
                            .when(crate::autotype::SUPPORTED, |footer| footer.child(hint("Ctrl ↵", t("Auto-type"))).child(hint("Alt ↵", "2FA")))
                            .when(!crate::autotype::SUPPORTED, |footer| {
                                footer.child(hint(if cfg!(target_os = "macos") { "Cmd ↵" } else { "Ctrl ↵" }, "2FA"))
                            })
                    })
                    .child(div().flex_1())
                    .children(link_button),
            )
            .into_any_element()
    }

    /// A pill 10 px in from the panel's edge, its ends round with the panel's corners.
    fn render_search(&self, _: &mut Context<Self>) -> AnyElement {
        div()
            .p(px(10.))
            .child(
                Input::new(&self.search)
                    .h(px(40.))
                    .rounded_full()
                    .pl(px(8.))
                    .bg(theme::field())
                    .text_size(px(13.5))
                    .prefix(div().flex().items_center().gap(px(8.)).child(theme::logo_tile(22.)).child(icon("Search", MUTE, 13.))),
            )
            .into_any_element()
    }

    fn render_row(&self, index: usize, row: &QuickRow, is_pinned: bool, view: &Entity<VaultView>, cx: &mut Context<Self>) -> AnyElement {
        let on = index == self.selected;
        let id = row.id;
        let &(_, suggested_field, login) = self.shown.get(index).unwrap_or(&(id, QuickField::Password, true));
        let mut actions = div().flex().items_center().gap(px(4.)).flex_shrink_0();
        for field in fields(row).into_iter().filter(|_| on) {
            let highlighted = on && field == suggested_field;
            let label: SharedString = match field {
                QuickField::Code if on => view
                    .read(cx)
                    .quick_secret(id, QuickField::Code)
                    .map(|code| {
                        let (left, right) = code.split_at(code.len() / 2);
                        format!("{left} {right}").into()
                    })
                    .unwrap_or_else(|_| "2FA".into()),
                QuickField::Code => "2FA".into(),
                QuickField::Username => t("Username").into(),
                QuickField::Password => t("Password").into(),
            };
            let glyph = match field {
                QuickField::Username => "User",
                QuickField::Password => "Key",
                QuickField::Code => "Clock",
            };
            actions = actions.child(
                div()
                    .id(SharedString::from(format!("copy-{index}-{}", field.label_key())))
                    .h(px(26.))
                    .px(px(9.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .when(field == QuickField::Code && on, |button| button.font_family(theme::MONO))
                    .cursor_pointer()
                    .when(highlighted, |button| button.bg(theme::accent_fill()).shadow(theme::accent_glow()).text_color(rgb(theme::ON_ACCENT)))
                    .when(!highlighted, |button| {
                        button
                            .bg(theme::raised())
                            .border_1()
                            .border_color(theme::edge())
                            .text_color(rgb(if on { TEXT } else { DIM }))
                            .hover(|style| style.bg(theme::hover()).text_color(rgb(TEXT)))
                    })
                    .child(icon(glyph, if highlighted { theme::ON_ACCENT } else { MUTE }, 12.))
                    .when(highlighted || field == QuickField::Code, |button| button.child(label))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.copy(id, field, window, cx);
                    })),
            );
        }
        if on && crate::autotype::SUPPORTED && !fields(row).is_empty() {
            actions = actions.child(
                div()
                    .id(SharedString::from(format!("type-{index}")))
                    .size(px(26.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .bg(theme::raised())
                    .border_1()
                    .border_color(theme::edge())
                    .hover(|style| style.bg(theme::hover()))
                    .child(icon("Keyboard", MUTE, 13.))
                    .tooltip(|window, cx| gpui_component::tooltip::Tooltip::new(t("Auto-type")).build(window, cx))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.type_in(id, typed_field(login), window, cx);
                    })),
            );
        }
        let tag = if is_pinned {
            Some((t("Just now"), accent_text()))
        } else {
            match row.reason {
                Some(Reason::App) => Some((t("This app"), accent_text())),
                Some(Reason::Site | Reason::Title) => Some((t("This window"), DIM)),
                None => None,
            }
        };
        div()
            .id(SharedString::from(format!("quick-row-{index}")))
            .flex_shrink_0()
            .h(px(ROW_HEIGHT))
            .px(px(8.))
            .rounded(px(14.))
            .flex()
            .items_center()
            .gap(px(10.))
            .when(on, |row| row.bg(theme::selected_fill()).border_1().border_color(theme::alpha(theme::accent(), 0.28)))
            .when(!on, |row| row.hover(|style| style.bg(theme::hover())))
            .cursor_pointer()
            .child(crate::vault_view::item_badge(&row.overview, 26.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .min_w_0()
                            .child(theme::one_line(row.overview.title.clone()).text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD))
                            .children(tag.map(|(text, color)| {
                                div()
                                    .flex_shrink_0()
                                    .px(px(6.))
                                    .rounded_full()
                                    .bg(theme::raised())
                                    .text_size(px(9.5))
                                    .text_color(rgb(color))
                                    .child(text)
                            })),
                    )
                    .child(
                        theme::one_line(if row.overview.subtitle.is_empty() { "—".to_owned() } else { row.overview.subtitle.clone() })
                            .text_size(px(11.))
                            .text_color(rgb(DIM)),
                    ),
            )
            .child(actions)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = index;
                cx.notify();
            }))
            .into_any_element()
    }

    fn render_locked(&mut self, password: bool, hello: bool, cx: &mut Context<Self>) -> AnyElement {
        self.shown.clear();
        let busy = self.busy;
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .px(px(90.))
            .child(theme::logo_tile(40.))
            .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(t("Vault locked")))
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(rgb(DIM))
                    .child(if password { t("Unlock with your master password without opening the Keycove window.") } else { t("Open in Keycove.") }),
            )
            .when(password, |column| {
                column.child(div().w_full().child(self.password.clone())).child(
                    theme::primary_button("quick-unlock", if busy { t("Unlocking…") } else { t("Unlock") })
                        .w_full()
                        .rounded_full()
                        .on_click(cx.listener(|this, _, window, cx| this.unlock(window, cx))),
                )
            })
            .when(hello, |column| {
                column.child(
                    theme::secondary_button("quick-hello")
                        .w_full()
                        .h(px(36.))
                        .rounded_full()
                        .child(icon(crate::hello::GLYPH, DIM, 14.))
                        .child(crate::hello::say(t("Unlock with Windows Hello")))
                        .on_click(cx.listener(|this, _, _, cx| this.hello(cx))),
                )
            })
            .when(!password && !hello, |column| {
                column.child(
                    theme::primary_button("quick-main", t("Open Keycove")).rounded_full().on_click(cx.listener(|this, _, window, _| {
                        let _ = this.asks.unbounded_send(QuickAsk::ShowMain);
                        this.close(false, window);
                    })),
                )
            })
            .children(self.error.clone().map(|error| div().text_size(px(12.)).text_color(rgb(theme::DANGER)).child(error)))
            .into_any_element()
    }

    fn render_elsewhere(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.shown.clear();
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .child(theme::logo_tile(40.))
            .child(div().text_size(px(14.)).text_color(rgb(DIM)).child(t("Open your vault in the Keycove window.")))
            .child(theme::primary_button("quick-main", t("Open Keycove")).rounded_full().on_click(cx.listener(|this, _, window, _| {
                let _ = this.asks.unbounded_send(QuickAsk::ShowMain);
                this.close(false, window);
            })))
            .into_any_element()
    }
}

fn hint(keys: &'static str, label: &'static str) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .child(
            div()
                .px(px(6.))
                .h(px(18.))
                .flex()
                .items_center()
                .rounded_full()
                .border_1()
                .border_color(theme::edge())
                .text_size(px(10.))
                .text_color(rgb(DIM))
                .child(keys),
        )
        .child(label)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use keycove_core::model::Overview;

    fn row(kind: ItemKind, totp: bool) -> QuickRow {
        let mut overview = Overview::new(kind, "x");
        overview.has_totp = totp;
        QuickRow { id: ItemId::from_bytes([7; 16]), overview, reason: None }
    }

    #[test]
    fn enter_copies_the_next_field() {
        let login = row(ItemKind::Login, true);
        assert_eq!(suggested(&login, None), QuickField::Password);
        assert_eq!(suggested(&login, Some(QuickField::Username)), QuickField::Password);
        assert_eq!(suggested(&login, Some(QuickField::Password)), QuickField::Code);
        let plain = row(ItemKind::Login, false);
        assert_eq!(suggested(&plain, Some(QuickField::Password)), QuickField::Password);
        let authenticator = row(ItemKind::Authenticator, true);
        assert_eq!(suggested(&authenticator, None), QuickField::Code);
        assert_eq!(fields(&authenticator), vec![QuickField::Code]);
    }

    #[test]
    fn ctrl_enter_types_where_typing_is_supported() {
        // Windows: Ctrl+Enter types, Alt+Enter copies the code.
        assert_eq!(enter_action(false, true, false, false, true), Enter::Type);
        assert_eq!(enter_action(false, false, true, false, true), Enter::Copy(Some(QuickField::Code)));
        assert_eq!(enter_action(true, true, false, false, true), Enter::Copy(Some(QuickField::Username)));
        assert_eq!(enter_action(false, false, false, false, true), Enter::Copy(None));
        // Elsewhere nothing types: Ctrl or Cmd + Enter copies the code as before.
        assert_eq!(enter_action(false, true, false, false, false), Enter::Copy(Some(QuickField::Code)));
        assert_eq!(enter_action(false, false, false, true, false), Enter::Copy(Some(QuickField::Code)));
        assert_eq!(enter_action(false, false, true, false, false), Enter::Copy(None));
        // A login types its username and password; a 2FA-only item its code.
        assert_eq!(typed_field(true), None);
        assert_eq!(typed_field(false), Some(QuickField::Code));
    }

    #[test]
    fn keys_move_the_selection_and_stop_at_the_ends() {
        assert_eq!(step(0, 30, "down", 4), 1);
        assert_eq!(step(29, 30, "down", 4), 29);
        assert_eq!(step(0, 30, "up", 4), 0);
        assert_eq!(step(9, 30, "pagedown", 4), 13);
        assert_eq!(step(28, 30, "pagedown", 4), 29);
        assert_eq!(step(13, 30, "pageup", 4), 9);
        assert_eq!(step(2, 30, "pageup", 4), 0);
        // A list too short to measure still moves a row at a time.
        assert_eq!(step(0, 30, "pagedown", 0), 1);
    }

    #[test]
    fn positions_anchor_where_they_say() {
        assert_eq!(Position::default(), Position::TopCenter);
        assert_eq!(Position::ALL[1], Position::TopCenter);
        assert_eq!(Position::TopLeft.anchor(), (0., 0.));
        assert_eq!(Position::BottomCenter.anchor(), (0.5, 1.));
        assert_eq!(Position::BottomRight.anchor(), (1., 1.));
    }
}
