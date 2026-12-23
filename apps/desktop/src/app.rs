// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Root view: setup, unlock, Emergency Kit and the open vault.

use keycove_i18n::{t, tr};
use crate::attempts::{self, Asked};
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
mod corner_host;
mod join;
pub(crate) mod lock_screen;
mod profiles;
mod quick_host;
mod reset;
mod ssh;
mod updates;

enum Phase {
    Setup {
        password: Entity<SecureInput>,
        confirm: Entity<SecureInput>,
    },
    Unlock {
        vault: Option<Vault>,
        password: Entity<SecureInput>,
        /// Only when this device has no stored Secret Key yet.
        secret_key: Option<Entity<InputState>>,
    },
    Kit {
        secret_key: AccountSecretKey,
        vault: Option<UnlockedVault>,
        /// Copied, stored safely, understands it can't be recovered. "Go to vault" needs all three.
        confirmed: [bool; 3],
        /// Shown after the keys were renewed, not at setup.
        renewed: bool,
    },
    Join(join::Stage),
    /// The locked vault waits behind it for a way back.
    Reset {
        vault: Option<Vault>,
        word: Entity<InputState>,
    },
    Open(Entity<VaultView>),
    /// The vault is away in a background task (key renewal); nothing can lock or open it.
    Working(SharedString),
    Broken(SharedString),
}

pub struct Keycove {
    phase: Phase,
    busy: bool,
    error: Option<SharedString>,
    settings: Settings,
    last_input: Instant,
    /// Asked to lock while the vault was in a background task.
    lock_waits: bool,
    /// The keys were renewed, but the lock came before the new Secret Key was read.
    renewed_unseen: bool,
    /// Set up from the cloud just now: say how new the copy is.
    joined: bool,
    pending_pair: Option<browser::PendingPair>,
    pair_serial: u64,
    /// Consecutive wrong passwords from the browser; they slow the next tries.
    quick_window: Option<gpui::AnyWindowHandle>,
    /// The small window by the clock (`crate::corner`).
    corner_window: Option<gpui::AnyWindowHandle>,
    /// The browser that asked to unlock.
    unlock_asked: Option<String>,
    /// Where a browser's click was (`platform::pointer`): the corner window opens there, not by the clock.
    corner_at: Option<[i32; 2]>,
    /// The corner window shows the update card (`updates.rs`).
    corner_update: bool,
    /// A new version was found: its card opens once the corner window is free.
    update_waiting: bool,
    /// The Keycove window, for updates started elsewhere.
    main_window: Option<gpui::AnyWindowHandle>,
    /// Tray and second-launch requests; updates quit through it.
    commands: Option<futures::channel::mpsc::UnboundedSender<crate::shell::Command>>,
    /// Hello is on and the password opened the vault since boot. Read when the lock screen shows.
    hello_ready: bool,
    /// New vault without a Secret Key. Off by default.
    setup_password_only: bool,
    quick_asks: Option<futures::channel::mpsc::UnboundedSender<crate::quick::QuickAsk>>,
    ssh: ssh::State,
    /// Without a tray, closing the window quits.
    tray: Option<crate::shell::Tray>,
    /// A renewal notification was clicked while locked: show its reminders after unlock.
    renewals_asked: bool,
    profile_switcher: crate::profile_switcher::Switcher,
    new_profile: Option<profiles::NewProfile>,
    /// A vault was just created or joined: the open vault starts with the first-run steps.
    onboarding: bool,
    _subscriptions: Vec<Subscription>,
    _keys: Subscription,
    /// Follows the system theme for "System default".
    _appearance: Subscription,
}

impl Keycove {
    pub fn new(launch: crate::shell::Launch, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hidden = launch.hidden;
        // Bound keys skip key-down listeners: catch Tab here so the new control draws its ring.
        let this = cx.entity().downgrade();
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            this.update(cx, |this, cx| this.touch(cx)).ok();
            if event.keystroke.key != "tab" {
                return;
            }
            if theme::set_keyboard_focus(true) {
                window.refresh();
            }
            // The Tab binding is only on the dispatch path once something has focus.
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
        cx.observe_window_activation(window, |_, window, cx| {
            if window.is_window_active() {
                crate::platform::retry_clipboard_wipe(cx);
            }
        })
        .detach();
        cx.on_app_quit(|this, cx| {
            if let Phase::Open(view) = &this.phase {
                view.read(cx).remember_state();
            }
            async {}
        })
        .detach();
        let mut app = Self {
            phase: Phase::Broken(SharedString::default()),
            busy: false,
            error: None,
            settings,
            last_input: Instant::now(),
            lock_waits: false,
            renewed_unseen: false,
            joined: false,
            pending_pair: None,
            pair_serial: 0,
            quick_window: None,
            corner_window: None,
            unlock_asked: None,
            corner_at: None,
            corner_update: false,
            update_waiting: false,
            main_window: Some(window.window_handle()),
            commands: None,
            hello_ready: false,
            setup_password_only: false,
            quick_asks: None,
            ssh: ssh::State::default(),
            tray: None,
            renewals_asked: false,
            profile_switcher: Default::default(),
            new_profile: None,
            onboarding: false,
            _subscriptions: Vec::new(),
            _keys: keys,
            _appearance: appearance,
        };
        app.start_ticker(window, cx);
        app.start_bridge(window, cx);
        app.start_ssh_agent(window, cx);
        app.start_quick(window, cx);
        app.start_background(launch, window, cx);
        app.start_updates(window, cx);
        #[cfg(debug_assertions)]
        if crate::demo::enabled() {
            let screen = crate::demo::screen();
            crate::update::demo();
            if screen == "setup" || screen == "profile-setup" {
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
                if screen == "lock" || screen.starts_with("profile-") || screen == "ssh-wait" || screen == "corner-lock" || screen == "corner-fill" || screen == "pair-locked" || screen == "update" || screen == "quick-locked" || screen.starts_with("browser-unlock") {
                    app.show_unlock(Some(vault.lock()), window, cx);
                    if screen == "ssh-wait" {
                        app.demo_ssh_wait();
                    }
                    if screen == "pair-locked" {
                        app.demo_pairing(true);
                    }
                    if screen == "ssh-wait" || screen == "corner-lock" || screen == "pair-locked" {
                        app.open_corner(cx);
                    }
                    if screen == "corner-fill" {
                        app.ask_unlock("Google Chrome".into(), cx);
                    }
                    if screen == "update" {
                        app.corner_update = true;
                        app.open_corner(cx);
                    }
                    if screen == "profile-menu" {
                        app.profile_switcher.toggle();
                    }
                    if screen == "profile-add" {
                        app.ask_new_profile(window, cx);
                    }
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
                    if screen == "pair" || screen == "pair-unknown" {
                        app.demo_pairing(screen == "pair");
                        app.open_corner(cx);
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
                    if screen.starts_with("onboarding")
                        && let Phase::Open(view) = &app.phase
                    {
                        view.update(cx, |view, cx| view.demo_onboarding(&screen, cx));
                    }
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
                    // Offer Hello at launch, but not after an idle lock or a hidden start.
                    if !hidden {
                        app.unlock_with_hello(window, cx);
                    } else if app.settings.unlock_at_startup && app.tray.is_some() && !crate::shell::started_for_browser() {
                        app.open_corner(cx);
                    }
                }
                Err(error) => {
                    crate::problems::note_vault("vault", "open", &error);
                    app.phase = Phase::Broken(error.to_string().into());
                }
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
        // A two-secret vault asks for the key only on a device that hasn't stored it.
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
        // Shared rule (`keycove_core::strength`); without a Secret Key a weak password is refused.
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
                if created.is_ok() {
                    this.onboarding = true;
                }
                match created {
                    Ok((vault, None)) => this.open(vault, window, cx),
                    Ok((vault, Some(secret_key))) => {
                        if let Err(error) = store::save_secret_key(&secret_key) {
                            this.error = Some(tr!("Couldn’t save your Secret Key: {error}", error).into());
                        }
                        this.phase = Phase::Kit {
                            secret_key,
                            vault: Some(vault),
                            confirmed: [false; 3],
                            renewed: false,
                        };
                    }
                    Err(error) => {
                        crate::problems::note_vault("vault", "create", &error);
                        this.error = Some(error.to_string().into());
                    }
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
        if let Some(message) = attempts::blocked(Asked::Master) {
            self.error = Some(message.into());
            cx.notify();
            return;
        }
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
                        crate::problems::note_vault("vault", "unlock", &failed.error);
                        if matches!(failed.error, keycove_core::Error::WrongCredentials) {
                            attempts::failed(Asked::Master);
                        }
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

    /// `reply` is set when the browser asked.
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
                        crate::problems::note("hello", "unlock", &error);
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
        // Any unlock (password, Hello, setup) ends a run of failures.
        attempts::succeeded(Asked::Master);
        self._subscriptions.clear();
        self.profile_switcher.close();
        let known = store::knows_vault(vault.header().vault_id);
        store::note_vault(vault.header().vault_id);
        // Opened with the password: Hello works again until reboot.
        crate::hello::arm(crate::hello::Slot::Vault, &vault.export_vault_key(), vault.header().vault_id);
        let settings = self.settings.clone();
        // A lower sealed sequence than this device last saw means an older copy was restored.
        let older = crate::rollback::check(&vault, known);
        let copy_from = std::mem::take(&mut self.joined).then(|| vault.last_change_at()).flatten();
        let view = cx.new(|cx| VaultView::new(vault, settings, window, cx));
        if let Some(changed_at) = copy_from {
            let date = keycove_core::detail::date(changed_at / 1000);
            view.update(cx, |view, cx| {
                view.notify_toast(tr!("The newest change in this copy is from {date}. If another device has newer ones, open Keycove there and let it sync.", date), cx)
            });
        }
        if let Some(notice) = older {
            view.update(cx, |view, cx| view.warn_older_vault(notice, cx));
        }
        if std::mem::take(&mut self.renewed_unseen) {
            view.update(cx, |view, cx| {
                view.notify_toast(t("Your keys were renewed. Write down your new Secret Key: Settings › Master password shows it."), cx)
            });
        }
        self.watch_vault(&view, window, cx);
        if std::mem::take(&mut self.renewals_asked) {
            view.update(cx, |view, cx| view.show_renewals(cx));
        }
        if std::mem::take(&mut self.onboarding) {
            view.update(cx, |view, cx| view.start_onboarding(cx));
        }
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
        // The vault is in a background task; the lock comes when it is back.
        if matches!(self.phase, Phase::Working(_)) {
            self.lock_waits = true;
            return;
        }
        // Copied secrets don't outlive the vault on the clipboard.
        crate::platform::clear_pending_clipboard(cx);
        self.cancel_pairing();
        self.cancel_ssh();
        let vault = match std::mem::replace(&mut self.phase, Phase::Broken(SharedString::default()))
        {
            Phase::Open(view) => {
                self.settings = view.read(cx).settings().without_places();
                view.update(cx, |view, cx| view.take_vault(cx)).map(|vault| {
                    crate::rollback::remember(&vault);
                    vault.lock()
                })
            }
            Phase::Kit { vault, .. } => vault.map(|vault| {
                crate::rollback::remember(&vault);
                vault.lock()
            }),
            other => {
                self.phase = other;
                return;
            }
        };
        // macOS keeps published sites and usernames until replaced; unlocking publishes them again.
        crate::identity_store::replace(Vec::new());
        self.end_capture_allowance(window, cx);
        self.show_unlock(vault, window, cx);
        self.sync_tray();
        // Locked in the tray: the vault's memory was just freed.
        if crate::platform::is_hidden(window) {
            self.trim_soon(window, cx);
        }
        cx.notify();
    }

    /// Blocks screen capture again; "until lock" allowances end here.
    fn end_capture_allowance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::capture::lock();
        crate::platform::apply_capture_protection(window);
        crate::capture::reapply(cx);
    }

    /// TOTP codes, reveal timeouts and the idle lock.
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
                    this.update_tick(cx);
                    // The corner window closed while the Keycove window is in the tray.
                    if let Some(corner) = this.corner_window
                        && corner.update(cx, |_, _, _| ()).is_err()
                    {
                        this.corner_window = None;
                        this.corner_update = false;
                        this.unlock_asked = None;
                        this.corner_at = None;
                        if crate::platform::is_hidden(window) {
                            this.trim_soon(window, cx);
                        }
                    }
                    // `keycove_core::lock` rules; on desktop only idle and system lock count.
                    let policy_of = |settings: &Settings| lock::Policy {
                        idle_minutes: settings.auto_lock_minutes,
                        leave_seconds: keycove_core::settings::LOCK_ON_LEAVE_NEVER,
                        with_screen: settings.lock_with_system,
                    };
                    let policy = match &this.phase {
                        Phase::Open(view) => Some(view.update(cx, |view, cx| {
                            view.tick(cx);
                            policy_of(view.settings())
                        })),
                        // The vault is open behind these too.
                        Phase::Kit { vault: Some(_), .. } | Phase::Working(_) => Some(policy_of(&this.settings)),
                        _ => None,
                    };
                    if let Some(policy) = policy {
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
    fn touch(&mut self, cx: &mut Context<Self>) {
        self.last_input = Instant::now();
        if let Phase::Open(view) = &self.phase {
            view.update(cx, |view, cx| view.section_used(cx));
        }
    }
}

fn typed_key_is_new(asked: bool) -> bool {
    asked
}

impl Render for Keycove {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            Phase::Kit { secret_key, confirmed, renewed, .. } => self.render_kit(secret_key, *confirmed, *renewed, cx),
            Phase::Join(stage) => self.render_join(stage, cx),
            Phase::Reset { word, .. } => self.render_reset(word, cx),
            Phase::Open(view) => view.clone().into_any_element(),
            Phase::Working(message) => centered(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.))
                    .child(theme::logo_tile(48.))
                    .child(div().text_color(rgb(theme::DIM)).child(message.clone())),
            ),
            Phase::Broken(error) => centered(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(16.))
                    .child(div().text_color(rgb(DANGER)).child(tr!("Couldn’t open the vault: {error}", error)))
                    .child(
                        theme::secondary_button("report-broken")
                            .child(icon("Mail", MUTE, 14.))
                            .child(t("Report a problem"))
                            .on_click(|_, _, cx| {
                                crate::problems::send(cx);
                            }),
                    ),
            ),
        };
        let open = matches!(self.phase, Phase::Open(_));
        let locked = matches!(self.phase, Phase::Unlock { .. });
        // The item form frosts the whole window: the bar turns clear and is drawn over the frost.
        let editing = match &self.phase {
            Phase::Open(view) => view.read(cx).editing(),
            _ => false,
        };
        let status = match &self.phase {
            Phase::Open(view) if !editing => Some(view.update(cx, |view, cx| view.status_pill(cx))),
            _ => None,
        };
        let screen = match &self.phase {
            Phase::Setup { .. } => "screen-setup",
            Phase::Unlock { .. } => "screen-unlock",
            Phase::Kit { .. } => "screen-kit",
            Phase::Join(_) => "screen-join",
            Phase::Reset { .. } => "screen-reset",
            Phase::Open(_) => "screen-open",
            Phase::Working(_) => "screen-working",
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
        // Lock screen and item form frost the window themselves.
        .when(!locked && !editing, |bar| bar.backdrop_blur(px(theme::GLASS_BLUR)));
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
                this.touch(cx);
                let modifiers = event.keystroke.modifiers;
                if (modifiers.control || modifiers.platform) && event.keystroke.key == "l" {
                    this.lock(window, cx);
                }
            }))
            .capture_any_mouse_down(cx.listener(|this, _, window, cx| {
                this.touch(cx);
                if theme::set_keyboard_focus(false) {
                    window.refresh();
                }
            }))
            .on_mouse_move(cx.listener(|this, _, _, cx| this.touch(cx)))
            .child(theme::wallpaper_layer(cx))
            .when(locked, |root| root.child(lock_screen::backdrop()))
            .child(bar)
            .child(div().relative().flex_1().min_h_0().child(body))
            .children(floating_bar)
            .children(self.render_new_profile(cx))
            .children(self.render_ssh_waiting())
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
        // A newly added profile has its way back instead of the pill.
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
        step_card(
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
                            .child(div().flex_1().min_w_0().whitespace_normal().child(crate::hello::say(t(crate::hello::NEEDS_PASSWORD)))),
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

    fn render_kit(&self, secret_key: &AccountSecretKey, confirmed: [bool; 3], renewed: bool, cx: &mut Context<Self>) -> AnyElement {
        let text = secret_key.to_display();
        let shown: SharedString = text.as_str().to_owned().into();
        let all_confirmed = confirmed.iter().all(|&c| c);
        // A lost Secret Key is unrecoverable, so each point is confirmed.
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
        let (title, about) = if renewed {
            (
                t("Your new Emergency Kit"),
                t("Your keys were renewed. This new Secret Key and your master password now open your vault; the old Secret Key no longer does. Enter them on your other devices to sync again."),
            )
        } else {
            (
                t("Emergency Kit"),
                t("You need this Secret Key and your master password to open your vault on a new device or if this computer fails. Print it or write it down and keep it safe. No one can recover it if you lose it."),
            )
        };
        let card = if renewed { card } else { step_card };
        card(
            title,
            about,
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
                                crate::platform::set_clipboard_seconds(this.settings.clipboard_seconds);
                                crate::platform::copy_and_wipe(&text, cx);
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

fn card(title: &str, subtitle: &str, body: impl IntoElement) -> AnyElement {
    centered(card_column(title, subtitle, body))
}

/// First-run card under the step bar (`vault_view::onboarding`); scrolls on a short window.
fn step_card(title: &str, subtitle: &str, body: impl IntoElement) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(div().flex_shrink_0().pt(px(16.)).flex().justify_center().child(crate::vault_view::onboarding::progress(0)))
        .child(
            div()
                .id("setup-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(div().min_h_full().py(px(16.)).flex().items_center().justify_center().child(card_column(title, subtitle, body))),
        )
        .into_any_element()
}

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

