//! The root view: first-run setup, unlock, the Emergency Kit, and the open vault.

use keycove_i18n::{t, tr};
use crate::secure_input::{SecureInput, SecureInputEvent};
use crate::store::{self, Settings};
use crate::theme::{self, DANGER, DIM, MUTE, TEXT, icon, primary_button};
use crate::titlebar::titlebar;
use crate::vault_view::VaultView;
use futures::channel::oneshot;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Subscription, Window, div, rgb};
use crate::theme::px;
use gpui_component::input::{Input, InputState};
use keycove_bridge::{ErrorCode, Response};
use keycove_core::vault::{UnlockedVault, Vault};
use keycove_crypto::AccountSecretKey;
use std::time::{Duration, Instant};

mod background;
mod browser;
mod join;
mod lock_screen;
mod quick_host;
mod reset;
mod ssh;

pub const MIN_PASSWORD_CHARS: usize = 10;

enum Phase {
    Setup {
        password: Entity<SecureInput>,
        confirm: Entity<SecureInput>,
    },
    Unlock {
        vault: Option<Vault>,
        password: Entity<SecureInput>,
        /// Asked for only when this device has no stored Secret Key yet.
        secret_key: Option<Entity<InputState>>,
    },
    Kit {
        secret_key: AccountSecretKey,
        vault: Option<UnlockedVault>,
        saved: bool,
    },
    /// Setting this device up from a vault synced through Google Drive or iCloud.
    Join(join::Stage),
    /// Asking before Keycove is reset on this computer; the locked vault waits for a way back.
    Reset {
        vault: Option<Vault>,
        word: Entity<InputState>,
    },
    Open(Entity<VaultView>),
    /// The vault file could not be read.
    Broken(SharedString),
}

pub struct Keycove {
    phase: Phase,
    busy: bool,
    error: Option<SharedString>,
    settings: Settings,
    last_input: Instant,
    pending_pair: Option<browser::PendingPair>,
    pair_serial: u64,
    /// Wrong master passwords typed in the browser in a row, which slow the next tries down.
    browser_unlock: browser::Attempts,
    /// Quick search's window while it is open, and its way to ask for an unlock.
    quick_window: Option<gpui::AnyWindowHandle>,
    /// Whether Hello can open the vault on the lock screen: on, and the password opened the
    /// vault since Windows started. Read when the lock screen shows.
    hello_ready: bool,
    quick_asks: Option<futures::channel::mpsc::UnboundedSender<crate::quick::QuickAsk>>,
    ssh: ssh::State,
    /// The notification-area icon; without one, closing the window quits.
    tray: Option<crate::shell::Tray>,
    _subscriptions: Vec<Subscription>,
    _keys: Subscription,
}

impl Keycove {
    pub fn new(launch: crate::shell::Launch, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hidden = launch.hidden;
        // Tab is bound to focus_next, and a bound key never reaches key-down listeners:
        // watch it here, before it moves the focus, so the new control draws its ring.
        let this = cx.entity().downgrade();
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            this.update(cx, |this, _| this.touch()).ok();
            if event.keystroke.key != "tab" {
                return;
            }
            if theme::set_keyboard_focus(true) {
                window.refresh();
            }
            // The Tab binding lives in the root's key context, which is only on the
            // dispatch path once something has focus: start the cycle here.
            if window.focused(cx).is_none() {
                if event.keystroke.modifiers.shift {
                    window.focus_prev();
                } else {
                    window.focus_next();
                }
            }
        });
        let settings = store::load_settings();
        crate::motion::apply(settings.motion);
        let mut app = Self {
            phase: Phase::Broken(SharedString::default()),
            busy: false,
            error: None,
            settings,
            last_input: Instant::now(),
            pending_pair: None,
            pair_serial: 0,
            browser_unlock: browser::Attempts::default(),
            quick_window: None,
            hello_ready: false,
            quick_asks: None,
            ssh: ssh::State::default(),
            tray: None,
            _subscriptions: Vec::new(),
            _keys: keys,
        };
        app.start_ticker(window, cx);
        app.start_bridge(window, cx);
        app.start_ssh_agent(window, cx);
        app.start_quick(window, cx);
        app.start_background(launch, window, cx);
        #[cfg(debug_assertions)]
        if crate::demo::enabled() {
            let screen = crate::demo::screen();
            if screen == "setup" {
                app.show_setup(window, cx);
                return app;
            }
            if screen == "join" {
                app.show_join(window, cx);
                return app;
            }
            if let Some(vault) = crate::demo::open() {
                if screen == "reset" {
                    app.show_unlock(Some(vault.lock()), window, cx);
                    app.show_reset(window, cx);
                    return app;
                }
                if screen == "lock" || screen == "ssh-wait" || screen == "quick-locked" || screen.starts_with("browser-unlock") {
                    app.show_unlock(Some(vault.lock()), window, cx);
                    if screen == "ssh-wait" {
                        app.demo_ssh_wait();
                    }
                    // Wrong passwords, then the right one; or wrong ones until the waits start.
                    let wrong = || "yanlis-parola-1".to_owned();
                    let attempts = match screen.as_str() {
                        "browser-unlock" => Some(vec![wrong(), crate::demo::PASSWORD.to_owned()]),
                        "browser-unlock-slow" => Some(vec![wrong(), wrong(), wrong(), crate::demo::PASSWORD.to_owned()]),
                        _ => None,
                    };
                    if let Some(attempts) = attempts {
                        app.demo_browser_unlock(attempts, window, cx);
                    }
                    if screen == "quick-locked" {
                        app.demo_quick(&screen, cx);
                    }
                } else {
                    app.open(vault, window, cx);
                    if screen == "pair" {
                        app.demo_pairing();
                    }
                    if screen == "ssh" {
                        app.demo_ssh(cx);
                    }
                    if let Phase::Open(view) = &app.phase {
                        view.update(cx, |view, cx| view.show_page(&screen, window, cx));
                    }
                    if screen.starts_with("quick") {
                        app.demo_quick(&screen, cx);
                    }
                }
                return app;
            }
        }
        if store::vault_exists() {
            match Vault::open(&store::vault_path()) {
                Ok(vault) => {
                    app.show_unlock(Some(vault), window, cx);
                    // At launch, offer Hello right away (not after an idle lock, nor when starting
                    // hidden with Windows: it comes when the window is opened from the tray).
                    if !hidden {
                        app.unlock_with_hello(window, cx);
                    }
                }
                Err(error) => app.phase = Phase::Broken(error.to_string().into()),
            }
        } else {
            app.show_setup(window, cx);
        }
        app
    }

    fn password_field(
        &mut self,
        placeholder: &'static str,
        window: &Window,
        cx: &mut Context<Self>,
        submit: fn(&mut Self, &mut Window, &mut Context<Self>),
    ) -> Entity<SecureInput> {
        let field = cx.new(|cx| SecureInput::new(placeholder, cx));
        self._subscriptions.push(cx.subscribe_in(
            &field,
            window,
            move |this, _, event, window, cx| match event {
                SecureInputEvent::Submit => submit(this, window, cx),
                SecureInputEvent::Changed => {
                    this.error = None;
                    cx.notify();
                }
            },
        ));
        field
    }

    fn show_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._subscriptions.clear();
        let password = self.password_field(t("Master password (at least 10 characters)"), window, cx, Self::create);
        let confirm = self.password_field(t("Confirm master password"), window, cx, Self::create);
        password.read(cx).focus(window);
        self.phase = Phase::Setup { password, confirm };
    }

    fn show_unlock(&mut self, vault: Option<Vault>, window: &mut Window, cx: &mut Context<Self>) {
        self._subscriptions.clear();
        let password = self.password_field(t("Master password"), window, cx, Self::unlock);
        let secret_key = store::load_secret_key().is_none().then(|| {
            cx.new(|cx| {
                InputState::new(window, cx).placeholder(t("Secret Key: K1-XXXX-XXXX-…"))
            })
        });
        password.read(cx).focus(window);
        self.hello_ready = crate::hello::is_ready(crate::hello::Slot::Vault);
        self.phase = Phase::Unlock {
            vault,
            password,
            secret_key,
        };
    }

    fn create(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Phase::Setup { password, confirm } = &self.phase else {
            return;
        };
        if self.busy {
            return;
        }
        let (first, second) = (password.read(cx), confirm.read(cx));
        if first.chars() < MIN_PASSWORD_CHARS {
            self.error = Some(tr!("Your master password must be at least {MIN_PASSWORD_CHARS} characters long.", MIN_PASSWORD_CHARS).into());
            cx.notify();
            return;
        }
        if first.secret() != second.secret() {
            self.error = Some(t("Passwords don’t match.").into());
            confirm.update(cx, |field, cx| {
                field.invalid = true;
                cx.notify();
            });
            cx.notify();
            return;
        }
        let secret = password.update(cx, |field, _| field.take());
        confirm.update(cx, |field, _| field.clear());
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let created = cx
                .background_executor()
                .spawn(async move { Vault::create(&store::vault_path(), &secret) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match created {
                    Ok((vault, secret_key)) => {
                        if let Err(error) = store::save_secret_key(&secret_key) {
                            this.error = Some(tr!("Couldn’t save your Secret Key: {error}", error).into());
                        }
                        this.phase = Phase::Kit {
                            secret_key,
                            vault: Some(vault),
                            saved: false,
                        };
                    }
                    Err(error) => this.error = Some(error.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Phase::Unlock {
            vault,
            password,
            secret_key,
        } = &mut self.phase
        else {
            return;
        };
        if password.read(cx).is_empty() {
            return;
        }
        let typed_key = secret_key.as_ref().map(|field| field.read(cx).value());
        let key = match typed_key {
            Some(text) => match AccountSecretKey::parse(&text) {
                Ok(key) => key,
                Err(_) => {
                    self.error = Some(t("Invalid Secret Key. Enter it exactly as shown in your Emergency Kit.").into());
                    cx.notify();
                    return;
                }
            },
            None => match store::load_secret_key() {
                Some(key) => key,
                None => return,
            },
        };
        let remember_key = typed_key_is_new(secret_key.is_some());
        let Some(locked) = vault.take() else {
            return;
        };
        let typed = password.update(cx, |field, _| field.take_typed());
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let result = typed.unlock(locked, &key);
                    (result, key)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    (Ok(vault), key) => {
                        if remember_key {
                            let _ = store::save_secret_key(&key);
                        }
                        this.open(vault, window, cx);
                    }
                    (Err(failed), _) => {
                        if let Phase::Unlock { vault, password, .. } = &mut this.phase {
                            *vault = Some(*failed.vault);
                            password.update(cx, |field, cx| {
                                field.invalid = true;
                                cx.notify();
                            });
                            password.read(cx).focus(window);
                        }
                        this.error = Some(failed.error.to_string().into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn unlock_with_hello(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hello_unlock(None, window, cx);
    }

    /// Unlocks with Windows Hello; `reply`, when the browser asked, hears how it went.
    fn hello_unlock(&mut self, reply: Option<oneshot::Sender<Response>>, window: &mut Window, cx: &mut Context<Self>) {
        let refuse = |reply: Option<oneshot::Sender<Response>>, code, message: &str| {
            if let Some(reply) = reply {
                let _ = reply.send(Response::error(code, message));
            }
        };
        if !crate::hello::is_enabled(crate::hello::Slot::Vault) {
            return refuse(reply, ErrorCode::Failed, crate::hello::say(t("Windows Hello is off")));
        }
        if !self.hello_ready {
            return refuse(reply, ErrorCode::Failed, crate::hello::say(t(crate::hello::NEEDS_PASSWORD)));
        }
        if self.busy {
            return refuse(reply, ErrorCode::Failed, t("Keycove is unlocking"));
        }
        let Phase::Unlock { vault: vault @ Some(_), .. } = &mut self.phase else {
            return refuse(reply, ErrorCode::Failed, t("Can’t open the vault right now"));
        };
        let Some(locked) = vault.take() else {
            return;
        };
        let vault_id = locked.header().vault_id;
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match crate::hello::unlock(crate::hello::Slot::Vault, vault_id) {
                        Ok(key) => locked
                            .unlock_with_key(key)
                            .map_err(|failed| (*failed.vault, failed.error.to_string())),
                        Err(error) => Err((locked, error)),
                    }
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                let answer = match result {
                    Ok(vault) => {
                        this.open(vault, window, cx);
                        Response::Ok
                    }
                    Err((locked, error)) => {
                        if let Phase::Unlock { vault, password, .. } = &mut this.phase {
                            *vault = Some(locked);
                            password.read(cx).focus(window);
                        }
                        this.error = Some(error.clone().into());
                        Response::error(ErrorCode::Failed, error)
                    }
                };
                if let Some(reply) = reply {
                    let _ = reply.send(answer);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open(&mut self, vault: UnlockedVault, window: &mut Window, cx: &mut Context<Self>) {
        self._subscriptions.clear();
        // Opened with the password: Hello works again until Windows restarts.
        crate::hello::arm(crate::hello::Slot::Vault, &vault.export_vault_key(), vault.header().vault_id);
        let settings = self.settings.clone();
        // A file with fewer changes than this device last saw is an older copy put back.
        let older = match vault.writes().map(|writes| crate::rollback::check(vault.header().vault_id, writes)) {
            Ok(crate::rollback::Verdict::Older { was, now }) => Some((was, now)),
            _ => None,
        };
        let view = cx.new(|cx| VaultView::new(vault, settings, window, cx));
        if let Some((was, now)) = older {
            view.update(cx, |view, cx| view.warn_older_vault(was, now, cx));
        }
        self.watch_vault(&view, window, cx);
        // The title bar shows the vault's sync state: it draws again when the vault does.
        // The system's AutoFill suggestions follow the vault too (macOS).
        view.update(cx, |view, _| view.sync_identities());
        self._subscriptions.push(cx.observe(&view, |_, view, cx| {
            view.update(cx, |view, _| view.sync_identities());
            cx.notify();
        }));
        self.last_input = Instant::now();
        self.phase = Phase::Open(view);
        self.sync_tray();
        cx.notify();
    }

    pub fn lock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_pairing();
        self.cancel_ssh();
        let vault = match std::mem::replace(&mut self.phase, Phase::Broken(SharedString::default()))
        {
            Phase::Open(view) => {
                self.settings = view.read(cx).settings().clone();
                view.update(cx, |view, cx| view.take_vault(cx)).map(|vault| vault.lock())
            }
            Phase::Kit { vault, .. } => vault.map(UnlockedVault::lock),
            other => {
                self.phase = other;
                return;
            }
        };
        if let Some(vault) = &vault
            && let Ok(writes) = vault.writes()
        {
            crate::rollback::remember(vault.header().vault_id, writes);
        }
        self.show_unlock(vault, window, cx);
        self.sync_tray();
        cx.notify();
    }

    /// One tick a second: TOTP codes, reveal timeouts and the idle lock.
    fn start_ticker(&self, window: &Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let mut last_tick = std::time::SystemTime::now();
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                // A long gap between ticks means the computer was asleep.
                let now = std::time::SystemTime::now();
                let slept = now.duration_since(last_tick).is_ok_and(|gap| gap > Duration::from_secs(30));
                last_tick = now;
                let alive = this.update_in(cx, |this, window, cx| {
                    this.sync_tray();
                    this.ssh_tick(cx);
                    if let Phase::Open(view) = &this.phase {
                        let (limit, with_system) = view.update(cx, |view, cx| {
                            view.tick(cx);
                            let settings = view.settings();
                            (u64::from(settings.auto_lock_minutes), settings.lock_with_system)
                        });
                        let idle = limit > 0 && this.last_input.elapsed() > Duration::from_secs(limit * 60);
                        let system = with_system && (slept || crate::platform::session_locked());
                        if idle || system {
                            this.lock(window, cx);
                        }
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }
    fn touch(&mut self) {
        self.last_input = Instant::now();
    }
}

fn typed_key_is_new(asked: bool) -> bool {
    asked
}

impl Render for Keycove {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The app icon may have just changed in the settings.
        if let Some(tray) = self.tray.as_mut() {
            tray.follow_app_icon();
        }
        let body: AnyElement = match &self.phase {
            Phase::Setup { password, confirm } => self.render_setup(password, confirm, cx),
            Phase::Unlock {
                password,
                secret_key,
                ..
            } => self.render_unlock(password, secret_key.as_ref(), cx),
            Phase::Kit { secret_key, saved, .. } => self.render_kit(secret_key, *saved, cx),
            Phase::Join(stage) => self.render_join(stage, cx),
            Phase::Reset { word, .. } => self.render_reset(word, cx),
            Phase::Open(view) => view.clone().into_any_element(),
            Phase::Broken(error) => centered(
                div()
                    .text_color(rgb(DANGER))
                    .child(tr!("Couldn’t open the vault: {error}", error)),
            ),
        };
        let open = matches!(self.phase, Phase::Open(_));
        let locked = matches!(self.phase, Phase::Unlock { .. });
        // The vault's state and sync, in the title bar while it is open.
        let status = match &self.phase {
            Phase::Open(view) => Some(view.update(cx, |view, cx| view.status_pill(cx))),
            _ => None,
        };
        // Each screen (setup, unlock, the open vault…) fades in when it takes over.
        let screen = match &self.phase {
            Phase::Setup { .. } => "screen-setup",
            Phase::Unlock { .. } => "screen-unlock",
            Phase::Kit { .. } => "screen-kit",
            Phase::Join(_) => "screen-join",
            Phase::Reset { .. } => "screen-reset",
            Phase::Open(_) => "screen-open",
            Phase::Broken(_) => "screen-broken",
        };
        let body = if open {
            crate::motion::reveal(div().size_full().child(body), screen)
        } else {
            crate::motion::fade(div().size_full().child(body), screen)
        };
        div()
            .id("root")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::backdrop())
            .text_color(rgb(TEXT))
            .font_family("Geist")
            .text_size(px(13.))
            .capture_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                this.touch();
                let modifiers = event.keystroke.modifiers;
                if (modifiers.control || modifiers.platform) && event.keystroke.key == "l" {
                    this.lock(window, cx);
                }
            }))
            .capture_any_mouse_down(cx.listener(|this, _, window, _| {
                this.touch();
                // A mouse press hides the keyboard focus ring again.
                if theme::set_keyboard_focus(false) {
                    window.refresh();
                }
            }))
            .on_mouse_move(cx.listener(|this, _, _, _| this.touch()))
            // Behind everything, for the glass surfaces to show.
            .child(theme::wallpaper_layer(cx))
            // Locked, the out-of-focus app sits behind the title bar too, which turns clear.
            .when(locked, |root| root.child(lock_screen::backdrop()))
            .child(
                titlebar(
                    open,
                    cx.listener(|this, _, window, cx| this.lock(window, cx)),
                    cx.listener(|this, _, window, cx| this.close_button(window, cx)),
                    status,
                    window,
                )
                .when(locked, |bar| bar.bg(gpui::transparent_black()).border_color(gpui::transparent_black())),
            )
            .child(div().relative().flex_1().min_h_0().child(body))
            .children(self.render_ssh_waiting())
            .children(self.render_pairing(cx))
            .children(self.render_ssh_request(cx))
    }
}

impl Keycove {
    fn render_setup(
        &self,
        password: &Entity<SecureInput>,
        confirm: &Entity<SecureInput>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chars = password.read(cx).chars();
        let strength = (chars as f32 / 20.).min(1.);
        card(
            t("Create your vault"),
            t("Only you know your master password. Keycove never sends it anywhere and can’t recover it."),
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(div().w_full().flex().child(password.clone()))
                .child(meter(strength, chars >= MIN_PASSWORD_CHARS))
                .child(div().w_full().flex().child(confirm.clone()))
                .children(self.error_line())
                .child(
                    primary_button("create", if self.busy { t("Creating…") } else { t("Create vault") })
                        .w_full()
                        .mt(px(4.))
                        .on_click(cx.listener(|this, _, window, cx| this.create(window, cx))),
                )
                .child(
                    theme::secondary_button("join")
                        .w_full()
                        .h(px(36.))
                        .child(icon("Cloud", DIM, 14.))
                        .child(t("I already have a vault"))
                        .on_click(cx.listener(|this, _, window, cx| this.show_join(window, cx))),
                ),
        )
    }

    fn render_unlock(
        &self,
        password: &Entity<SecureInput>,
        secret_key: Option<&Entity<InputState>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let subtitle = if secret_key.is_some() {
            t("This is your first time unlocking on this device. Enter the Secret Key from your Emergency Kit too.")
        } else {
            t("Personal vault")
        };
        lock_screen::lock_screen(card_column(
            t("Welcome back"),
            subtitle,
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.))
                .children(secret_key.map(|field| Input::new(field).h(px(38.)).font_family(theme::MONO)))
                .child(div().w_full().flex().child(password.clone()))
                .children(self.error_line())
                .child(
                    primary_button("unlock", if self.busy { t("Unlocking…") } else { t("Unlock") })
                        .w_full()
                        .on_click(cx.listener(|this, _, window, cx| this.unlock(window, cx))),
                )
                .when(secret_key.is_none() && self.hello_ready, |column| {
                    column.child(
                        theme::secondary_button("hello")
                            .w_full()
                            .h(px(36.))
                            .child(icon(crate::hello::GLYPH, DIM, 15.))
                            .child(crate::hello::say(t("Unlock with Windows Hello")))
                            .on_click(cx.listener(|this, _, window, cx| this.unlock_with_hello(window, cx))),
                    )
                })
                .when(secret_key.is_none() && !self.hello_ready && crate::hello::is_enabled(crate::hello::Slot::Vault), |column| {
                    column.child(
                        div()
                            .w_full()
                            .flex()
                            .items_start()
                            .gap(px(8.))
                            .text_size(px(12.))
                            .text_color(rgb(DIM))
                            .child(icon(crate::hello::GLYPH, DIM, 14.))
                            // min_w_0: the line wraps inside the column instead of running past it.
                            .child(div().flex_1().min_w_0().whitespace_normal().child(crate::hello::say(t("Your computer restarted. Unlock once with your master password to use Windows Hello again.")))),
                    )
                })
                .child(
                    div()
                        .id("forgot")
                        .mt(px(6.))
                        .text_center()
                        .text_size(px(11.5))
                        .text_color(rgb(MUTE))
                        .cursor_pointer()
                        .hover(|style| style.text_color(rgb(DIM)))
                        .child(t("Forgot your master password or Secret Key? Reset Keycove"))
                        .on_click(cx.listener(|this, _, window, cx| this.show_reset(window, cx))),
                ),
        ).into_any_element())
    }

    fn render_kit(&self, secret_key: &AccountSecretKey, saved: bool, cx: &mut Context<Self>) -> AnyElement {
        let text = secret_key.to_display();
        let shown: SharedString = text.as_str().to_owned().into();
        card(
            t("Emergency Kit"),
            t("You need this Secret Key and your master password to open your vault on a new device or if this computer fails. Print it or write it down and keep it safe. No one can recover it if you lose it."),
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(
                    div()
                        .p(px(14.))
                        .rounded(px(8.))
                        .bg(theme::field())
                        .border_1()
                        .border_color(rgb(theme::LINE))
                        .text_center()
                        .font_family(theme::MONO)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(15.))
                        .text_color(rgb(theme::accent_text()))
                        .child(shown),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            theme::secondary_button("copy-kit")
                                .child(icon("Copy", DIM, 13.))
                                .child(t("Copy"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Phase::Kit { secret_key, .. } = &this.phase {
                                        let text = secret_key.to_display();
                                        crate::platform::copy_secret(&text, cx);
                                    }
                                })),
                        )
                        .child(
                            theme::secondary_button("saved-kit")
                                .child(icon(if saved { "Check" } else { "Square" }, if saved { theme::accent_text() } else { DIM }, 13.))
                                .child(t("I’ve saved it somewhere safe"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Phase::Kit { saved, .. } = &mut this.phase {
                                        *saved = !*saved;
                                        cx.notify();
                                    }
                                })),
                        ),
                )
                .children(self.error_line())
                .child(
                    primary_button("kit-done", t("Go to vault"))
                        .w_full()
                        .when(!saved, |button| button.opacity(0.45))
                        .on_click(cx.listener(|this, _, window, cx| {
                            let ready = matches!(this.phase, Phase::Kit { saved: true, .. });
                            if !ready {
                                return;
                            }
                            if let Phase::Kit { vault, .. } = &mut this.phase
                                && let Some(vault) = vault.take() {
                                    this.open(vault, window, cx);
                                }
                        })),
                ),
        )
    }

    fn error_line(&self) -> Option<AnyElement> {
        self.error.clone().map(|error| {
            div()
                .text_size(px(12.))
                .text_color(rgb(DANGER))
                .child(error)
                .into_any_element()
        })
    }
}

fn centered(content: impl IntoElement) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(content)
        .into_any_element()
}

/// The centred column used by setup, unlock and the Emergency Kit.
fn card(title: &str, subtitle: &str, body: impl IntoElement) -> AnyElement {
    centered(card_column(title, subtitle, body))
}

/// The column of [`card`] without the centring, for a screen that places it itself.
fn card_column(title: &str, subtitle: &str, body: impl IntoElement) -> gpui::Div {
    div()
        .w(px(360.))
        .pb(px(30.))
        .flex()
        .flex_col()
        .child(header(title, subtitle))
        .child(body)
}

fn header(title: &str, subtitle: &str) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .items_center()
            .child(theme::logo_tile(48.).mb(px(18.)))
            .child(
                div()
                    .text_size(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title.to_owned()),
            )
            .child(
                div()
                    .mt(px(6.))
                    .mb(px(22.))
                    .text_center()
                    .text_size(px(12.5))
                    .line_height(px(18.))
                    .text_color(rgb(DIM))
                    .child(subtitle.to_owned()),
            )
}

fn meter(fraction: f32, enough: bool) -> impl IntoElement {
    let color = if enough { theme::SUCCESS } else { theme::WARN };
    div()
        .h(px(3.))
        .w_full()
        .rounded_full()
        .bg(rgb(theme::LINE))
        .child(
            div()
                .h_full()
                .w(gpui::relative(fraction.max(0.02)))
                .rounded_full()
                .bg(rgb(color)),
        )
}

