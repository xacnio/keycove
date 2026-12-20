//! The root view: first-run setup, unlock, the Emergency Kit, and the open vault.

use keycove_i18n::{t, tr};
use crate::secure_input::{SecureInput, SecureInputEvent};
use crate::store::{self, Settings};
use crate::theme::{self, DANGER, DIM, MUTE, TEXT, icon, primary_button};
use crate::titlebar::titlebar;
use crate::vault_view::VaultView;
use futures::channel::oneshot;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Subscription, Window, div};
use crate::theme::rgb;
use crate::theme::px;
use gpui_component::input::{Input, InputState};
use keycove_bridge::{ErrorCode, Response};
use keycove_core::{lock, strength};
use keycove_core::vault::{UnlockedVault, Vault};
use keycove_crypto::AccountSecretKey;
use std::time::{Duration, Instant};

mod background;
mod browser;
mod join;
pub(crate) mod lock_screen;
mod profiles;
mod quick_host;
mod reset;
mod ssh;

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
        /// The three things the person confirms before leaving this screen (copied it, stored it
        /// safely, understands it can't be recovered). "Go to vault" waits for all three.
        confirmed: [bool; 3],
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
    /// On the setup screen: the new vault will be protected by the master password alone, with no
    /// Secret Key. Off by default (the stronger two-secret vault).
    setup_password_only: bool,
    quick_asks: Option<futures::channel::mpsc::UnboundedSender<crate::quick::QuickAsk>>,
    ssh: ssh::State,
    /// The notification-area icon; without one, closing the window quits.
    tray: Option<crate::shell::Tray>,
    /// A renewal notification was clicked while the vault was locked: its reminders show once it
    /// opens.
    renewals_asked: bool,
    /// The lock screen's list of profiles.
    profile_switcher: crate::profile_switcher::Switcher,
    /// Asking for a new profile's name.
    new_profile: Option<profiles::NewProfile>,
    _subscriptions: Vec<Subscription>,
    _keys: Subscription,
    /// Follows the system between light and dark, for the "System default" theme.
    _appearance: Subscription,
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
        let appearance = cx.observe_window_appearance(window, |_, window, cx| theme::follow(window, cx));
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
            setup_password_only: false,
            quick_asks: None,
            ssh: ssh::State::default(),
            tray: None,
            renewals_asked: false,
            profile_switcher: Default::default(),
            new_profile: None,
            _subscriptions: Vec::new(),
            _keys: keys,
            _appearance: appearance,
        };
        app.start_ticker(window, cx);
        app.start_bridge(window, cx);
        app.start_ssh_agent(window, cx);
        app.start_quick(window, cx);
        app.start_background(launch, window, cx);
        #[cfg(debug_assertions)]
        if crate::demo::enabled() {
            let screen = crate::demo::screen();
            if screen == "setup" || screen == "profile-setup" {
                // A profile just added from the first one: its setup has the way back.
                if screen == "profile-setup" {
                    let root = store::app_dir();
                    let _ = store::change_profiles(|profiles| {
                        if profiles.setup.is_some() {
                            return Ok(());
                        }
                        let added = profiles.add(&root, "Work")?;
                        profiles.begin_setup(&added.id)?;
                        profiles.set_active(&added.id)
                    });
                }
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
                if screen == "lock" || screen.starts_with("profile-") || screen == "ssh-wait" || screen == "quick-locked" || screen.starts_with("browser-unlock") {
                    app.show_unlock(Some(vault.lock()), window, cx);
                    if screen == "ssh-wait" {
                        app.demo_ssh_wait();
                    }
                    if screen == "profile-menu" {
                        app.profile_switcher.toggle();
                    }
                    if screen == "profile-add" {
                        app.ask_new_profile(window, cx);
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
                    // Switching from the open vault to the next profile (its lock screen or setup).
                    if screen == "switch-profile"
                        && let Some(next) = store::profiles().list.iter().find(|profile| profile.id != store::active_profile())
                    {
                        app.switch_profile(next.id.clone(), window, cx);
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
        // A password-only vault never needs a Secret Key; a two-secret one asks for it only on a
        // device that has not stored it yet.
        let needs_key = vault.as_ref().map(|vault| vault.needs_secret_key()).unwrap_or(true);
        let secret_key = (needs_key && store::load_secret_key().is_none()).then(|| {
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

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Phase::Setup { password, confirm } = &self.phase else {
            return;
        };
        if self.busy {
            return;
        }
        let password_only = self.setup_password_only;
        let (first, second) = (password.read(cx), confirm.read(cx));
        // The rule every app asks (`keycove_core::strength`): long enough, and with no Secret Key
        // (the password the only protection) not weak; typed the same twice.
        let checked = strength::check_new_master(first.secret().expose(), second.secret().expose(), password_only);
        if let Err(problem) = checked {
            self.error = Some(problem.message().into());
            if problem == strength::PasswordProblem::Mismatch {
                confirm.update(cx, |field, cx| {
                    field.invalid = true;
                    cx.notify();
                });
            }
            cx.notify();
            return;
        }
        let secret = password.update(cx, |field, _| field.take());
        confirm.update(cx, |field, _| field.clear());
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let created = cx
                .background_executor()
                .spawn(async move {
                    Vault::create_checked(&store::vault_path(), &secret, password_only, keycove_crypto::KdfParams::RECOMMENDED)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match created {
                    // Password-only: nothing to save or show, straight into the vault.
                    Ok((vault, None)) => this.open(vault, window, cx),
                    Ok((vault, Some(secret_key))) => {
                        if let Err(error) = store::save_secret_key(&secret_key) {
                            this.error = Some(tr!("Couldn’t save your Secret Key: {error}", error).into());
                        }
                        this.phase = Phase::Kit {
                            secret_key,
                            vault: Some(vault),
                            confirmed: [false; 3],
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
        // A password-only vault opens with the password alone.
        let password_only = vault.as_ref().map(|vault| !vault.needs_secret_key()).unwrap_or(false);
        let typed_key = secret_key.as_ref().map(|field| field.read(cx).value());
        let key = if password_only {
            None
        } else {
            Some(match typed_key {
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
            })
        };
        let remember_key = !password_only && typed_key_is_new(secret_key.is_some());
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
                    let result = typed.unlock_opt(locked, key.as_ref());
                    (result, key)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    (Ok(vault), key) => {
                        if remember_key && let Some(key) = &key {
                            let _ = store::save_secret_key(key);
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
        // The profile has its vault now: no way back from its setup (noting the vault ends it),
        // and sync knows its id.
        self.profile_switcher.close();
        store::note_vault(vault.header().vault_id);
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
        if std::mem::take(&mut self.renewals_asked) {
            view.update(cx, |view, cx| view.show_renewals(cx));
        }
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
        // A secret copied from the vault does not outlive it on the clipboard (quitting locks too).
        crate::platform::clear_pending_clipboard();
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
        // Locked: screen capture is kept out again ("until lock" ends here; a kept allowance is
        // read again at the next unlock).
        crate::capture::lock();
        crate::platform::apply_capture_protection(window);
        crate::capture::reapply(cx);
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
                        // The rules every app follows (`keycove_core::lock`); a desktop window
                        // is not "left" like a phone app, so only idle time and the system lock count.
                        let policy = view.update(cx, |view, cx| {
                            view.tick(cx);
                            let settings = view.settings();
                            lock::Policy {
                                idle_minutes: settings.auto_lock_minutes,
                                leave_seconds: keycove_core::settings::LOCK_ON_LEAVE_NEVER,
                                with_screen: settings.lock_with_system,
                            }
                        });
                        let idle = policy.should_lock(lock::Event::Idle(this.last_input.elapsed()));
                        let system = (slept || crate::platform::session_locked()) && policy.should_lock(lock::Event::SystemLock);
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
            Phase::Kit { secret_key, confirmed, .. } => self.render_kit(secret_key, *confirmed, cx),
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
        // The item form frosts the whole window, title bar included: the bar turns clear, keeps
        // only the window buttons, and is drawn over the frost.
        let editing = match &self.phase {
            Phase::Open(view) => view.read(cx).editing(),
            _ => false,
        };
        let status = match &self.phase {
            Phase::Open(view) if !editing => Some(view.update(cx, |view, cx| view.status_pill(cx))),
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
        let bar = titlebar(
            open && !editing,
            cx.listener(|this, _, window, cx| this.lock(window, cx)),
            cx.listener(|this, _, window, cx| this.close_button(window, cx)),
            status,
            window,
        )
        .when(locked || editing, |bar| bar.bg(gpui::transparent_black()).border_color(gpui::transparent_black()))
        // Clear over the lock screen and the item form, which frost the window themselves.
        .when(!locked && !editing, |bar| bar.backdrop_blur(px(theme::GLASS_BLUR)));
        // Under the item form the bar is drawn last, over its frost; a spacer keeps its place.
        let (bar, floating_bar) = if editing {
            (div().h(px(40.)).flex_shrink_0(), Some(bar.absolute().top_0().left_0().right_0()))
        } else {
            (bar, None)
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
            .child(bar)
            .child(div().relative().flex_1().min_h_0().child(body))
            .children(floating_bar)
            .children(self.render_new_profile(cx))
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
        let password_only = self.setup_password_only;
        // Another profile's setup can switch away; a profile just added has its way back instead.
        let pill = if Self::setup_return().is_none() { self.render_profile_pill(cx) } else { None };
        let way_back = self.render_setup_return(cx);
        let choice = |label: &'static str, hint: &'static str, on: bool, pw_only: bool| {
            theme::tabbable(
                div()
                    .id(label)
                    .w_full()
                    .p(px(10.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(if on { theme::accent_text() } else { theme::LINE }))
                    .when(on, |d| d.bg(theme::field()))
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().flex().items_center().gap(px(6.))
                        .child(icon(if on { "CircleDot" } else { "Circle" }, if on { theme::accent_text() } else { DIM }, 14.))
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(label)))
                    .child(div().pl(px(20.)).text_size(px(11.)).text_color(rgb(MUTE)).child(hint)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.setup_password_only = pw_only;
                this.error = None;
                cx.notify();
            }))
        };
        card(
            t("Create your vault"),
            t("Only you know your master password. Keycove never sends it anywhere and can’t recover it."),
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.))
                .children(pill)
                .child(choice(
                    t("Highest security — Secret Key + password"),
                    t("A second secret kept on your devices. A stolen vault file can’t be opened even if your password is guessed."),
                    !password_only, false,
                ))
                .child(choice(
                    t("Simpler — password only"),
                    t("Nothing extra to keep. Your master password is the only thing protecting the vault, so make it strong."),
                    password_only, true,
                ))
                .child(div().w_full().flex().child(password.clone()))
                .child(meter(strength, chars >= keycove_core::strength::MIN_MASTER_CHARS))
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
                )
                .children(way_back),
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
                .children(self.render_profile_pill(cx))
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

    fn render_kit(&self, secret_key: &AccountSecretKey, confirmed: [bool; 3], cx: &mut Context<Self>) -> AnyElement {
        let text = secret_key.to_display();
        let shown: SharedString = text.as_str().to_owned().into();
        let all_confirmed = confirmed.iter().all(|&c| c);
        // The three things the person must each confirm, because a lost Secret Key is unrecoverable.
        let checks = [
            t("I copied or wrote down my Secret Key"),
            t("I’m keeping it somewhere safe, not only on this computer"),
            t("I understand no one can recover my vault if I lose it"),
        ];
        let check_row = |index: usize, label: &'static str, on: bool| {
            theme::tabbable(
                div()
                    .id(("kit-check", index))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .text_size(px(12.5))
                    .child(icon(if on { "SquareCheck" } else { "Square" }, if on { theme::accent_text() } else { DIM }, 16.))
                    .child(div().flex_1().whitespace_normal().child(label)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Phase::Kit { confirmed, .. } = &mut this.phase {
                    confirmed[index] = !confirmed[index];
                    cx.notify();
                }
            }))
        };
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
                    theme::secondary_button("copy-kit")
                        .w_full()
                        .child(icon("Copy", DIM, 13.))
                        .child(t("Copy"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Phase::Kit { secret_key, .. } = &this.phase {
                                let text = secret_key.to_display();
                                // Wiped after the set time like every other secret.
                                let token = crate::platform::copy_secret(&text, cx);
                                let seconds = this.settings.clipboard_seconds;
                                cx.spawn(async move |_, cx| {
                                    cx.background_executor().timer(Duration::from_secs(u64::from(seconds))).await;
                                    let _ = cx.update(|cx| crate::platform::clear_clipboard_if_unchanged(token, cx));
                                })
                                .detach();
                            }
                        })),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .pt(px(2.))
                        .children(checks.into_iter().enumerate().map(|(i, label)| check_row(i, label, confirmed[i]))),
                )
                .children(self.error_line())
                .child(
                    primary_button("kit-done", t("Go to vault"))
                        .w_full()
                        .when(!all_confirmed, |button| button.opacity(0.45))
                        .on_click(cx.listener(|this, _, window, cx| {
                            let ready = matches!(this.phase, Phase::Kit { confirmed, .. } if confirmed.iter().all(|&c| c));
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

