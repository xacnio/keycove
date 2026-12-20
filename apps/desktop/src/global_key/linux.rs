//! Quick search's shortcut on Linux.
//!
//! On Wayland no program may watch the keyboard, so the shortcut goes through the desktop
//! portal's GlobalShortcuts (GNOME 48 and later, KDE Plasma, Hyprland): Keycove suggests its keys,
//! the desktop asks the person to confirm them, keeps them in its own keyboard settings and
//! tells Keycove when they are pressed. The desktop has the last word on the keys, so
//! [`status`] reports what it actually bound. Which window was in front is not shared there.
//!
//! On X11 the keys are grabbed on the root window with `XGrabKey`, and the window in front is
//! read from `_NET_ACTIVE_WINDOW`.

use super::{Pressed, Shortcut};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use keycove_core::apps::Focus;
use keycove_i18n::t;
use std::sync::Mutex;

/// What the desktop made of the shortcut, on Wayland. X11 grabs the keys as asked and stays
/// [`Status::Off`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Off,
    /// The desktop's dialog is asking the person to confirm the keys.
    Waiting,
    /// Bound: the keys as the desktop describes them ("Ctrl+Alt+X"), empty when it assigned none.
    Bound(String),
    /// The person cancelled the dialog, or the desktop refused.
    Failed(String),
}

static STATUS: Mutex<Status> = Mutex::new(Status::Off);
static WATCHERS: Mutex<Vec<UnboundedSender<()>>> = Mutex::new(Vec::new());

/// The shortcut as the desktop has it (Wayland).
pub fn status() -> Status {
    STATUS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
}

fn set_status(status: Status) {
    *STATUS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = status;
    WATCHERS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).retain(|watcher| watcher.unbounded_send(()).is_ok());
}

/// A message whenever [`status`] changes.
pub fn watch() -> UnboundedReceiver<()> {
    let (sender, receiver) = unbounded();
    WATCHERS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).push(sender);
    receiver
}

/// The desktop, not Keycove, decides the keys: a Wayland session.
pub fn system_keys() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|display| !display.is_empty())
}

/// Held only to be dropped: dropping it lets the shortcut go.
#[allow(dead_code)]
pub enum Handle {
    Portal(portal::Session),
    X11(x11::Grab),
}

/// Ctrl+Alt is not AltGr on Linux: AltGr is a key of its own there.
pub fn altgr_char(_: &str, _: bool) -> Option<char> {
    None
}

pub fn register(shortcut: &Shortcut, sender: UnboundedSender<Pressed>) -> Result<Handle, String> {
    if system_keys() {
        // Kept for the settings page too: the start-up registration has no one to tell.
        return portal::register(shortcut, sender).map(Handle::Portal).inspect_err(|error| set_status(Status::Failed(error.clone())));
    }
    if std::env::var_os("DISPLAY").is_some() {
        return x11::register(shortcut, sender).map(Handle::X11);
    }
    Err(t("Quick search shortcuts aren’t available on this system yet.").into())
}

/// Opens the desktop's own place for changing the shortcut (Wayland, portal version 2).
pub fn configure() -> Result<(), String> {
    portal::configure()
}

pub fn open_windows() -> Vec<Focus> {
    if system_keys() { Vec::new() } else { x11::open_windows() }
}

pub fn restore(window: isize) {
    if !system_keys() {
        x11::restore(window);
    }
}

/// Before quick search's X11 window first shows: GPUI makes pop-ups notifications, which window
/// managers never give the keyboard; a dialog that stays on top and out of the taskbar gets it.
pub fn prepare_x11(window: u32) {
    x11::make_dialog(window);
}

/// Brings one of Keycove's own X11 windows (quick search) to the front. GPUI's own request is
/// refused by window managers that prevent focus stealing while another program is in front.
pub fn activate_x11(window: u32) {
    // The window manager ignores the request until it has taken the new window on: wait for it
    // to show, off the UI thread.
    std::thread::spawn(move || {
        x11::wait_until_shown(window);
        x11::activate(window);
    });
}

mod portal {
    use super::{Pressed, Shortcut, Status, set_status};
    use futures::channel::mpsc::UnboundedSender;
    use keycove_i18n::t;
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::Duration;
    use zbus::blocking::{Connection, MessageIterator};
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

    const DESKTOP: &str = "org.freedesktop.portal.Desktop";
    const PATH: &str = "/org/freedesktop/portal/desktop";
    const SHORTCUTS: &str = "org.freedesktop.portal.GlobalShortcuts";
    const ID: &str = "quick-search";
    /// keycove.desktop: the portal finds the app, its name and icon by it. It is also the
    /// Wayland app id the windows carry (see main.rs).
    const APP_ID: &str = "keycove";

    /// The session that holds the shortcut, closed on drop.
    pub struct Session {
        bus: Connection,
        path: OwnedObjectPath,
    }

    /// The live session, for [`configure`].
    static ACTIVE: Mutex<Option<(Connection, OwnedObjectPath)>> = Mutex::new(None);

    impl Drop for Session {
        fn drop(&mut self) {
            ACTIVE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
            // The portal answers with Closed, which ends the listening thread.
            let _ = self.bus.call_method(Some(DESKTOP), self.path.as_str(), Some("org.freedesktop.portal.Session"), "Close", &());
            set_status(Status::Off);
        }
    }

    /// The shortcuts spec's trigger: "CTRL+ALT+x", with xkb's key names.
    fn trigger(shortcut: &Shortcut) -> String {
        let mut parts = Vec::new();
        for (on, name) in [(shortcut.ctrl, "CTRL"), (shortcut.alt, "ALT"), (shortcut.shift, "SHIFT"), (shortcut.win, "LOGO")] {
            if on {
                parts.push(name.to_owned());
            }
        }
        parts.push(if shortcut.key == "Space" { "space".to_owned() } else { shortcut.key.to_ascii_lowercase() });
        parts.join("+")
    }

    fn token() -> String {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        format!("keycove{}_{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
    }

    /// Where the portal puts a request or session made with `token`.
    fn handle_path(bus: &Connection, kind: &str, token: &str) -> String {
        let sender = bus.unique_name().map(|name| name.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
        format!("{PATH}/{kind}/{sender}/{token}")
    }

    pub fn register(shortcut: &Shortcut, sender: UnboundedSender<Pressed>) -> Result<Session, String> {
        let preferred = trigger(shortcut);
        let (ready, outcome) = std::sync::mpsc::channel::<Result<Session, String>>();
        std::thread::Builder::new()
            .name("keycove-shortcut".into())
            .spawn(move || {
                if let Err(error) = listen(&preferred, &sender, &ready) {
                    eprintln!("keycove: global shortcut: {error}");
                    // Before the session stood, the caller still waits for this.
                    let _ = ready.send(Err(error));
                }
            })
            .map_err(|error| error.to_string())?;
        match outcome.recv_timeout(Duration::from_secs(15)) {
            Ok(result) => result,
            Err(_) => Err(t("The desktop didn’t answer. Try again.").into()),
        }
    }

    pub fn configure() -> Result<(), String> {
        let active = ACTIVE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
        let Some((bus, path)) = active else {
            return Err(t("Turn the shortcut on first.").into());
        };
        // GNOME's Settings drops ConfigureShortcuts from an app id without a dot ("keycove"),
        // without an error; its page for the app has the same shortcut editor.
        let gnome = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| desktop.split(':').any(|name| name.eq_ignore_ascii_case("GNOME")));
        if gnome && !APP_ID.contains('.') {
            return std::process::Command::new("gnome-control-center").args(["applications", APP_ID]).spawn().map(|mut settings| {
                // Reaped when it closes, so it leaves no zombie behind.
                std::thread::spawn(move || settings.wait());
            }).map_err(|error| {
                eprintln!("keycove: gnome-control-center: {error}");
                t("Your desktop can’t change the shortcut from here. Change it in your system’s keyboard settings.").into()
            });
        }
        let options: HashMap<&str, Value> = HashMap::new();
        bus.call_method(Some(DESKTOP), PATH, Some(SHORTCUTS), "ConfigureShortcuts", &(&path, "", options))
            .map(|_| ())
            .map_err(|error| {
                eprintln!("keycove: ConfigureShortcuts: {error}");
                t("Your desktop can’t change the shortcut from here. Change it in your system’s keyboard settings.").into()
            })
    }

    /// A variant's content: the portal's dictionaries hold their values as variants.
    fn inner<'a>(value: &'a Value<'a>) -> &'a Value<'a> {
        match value {
            Value::Value(boxed) => inner(boxed),
            value => value,
        }
    }

    /// The trigger the portal reports for quick search in a list of shortcuts, a(sa{sv}), as
    /// "Ctrl+Alt+X". Empty when the person left it without keys.
    fn bound_keys(shortcuts: &Value) -> Option<String> {
        let Value::Array(list) = inner(shortcuts) else {
            return None;
        };
        list.iter().find_map(|entry| {
            let Value::Structure(entry) = inner(entry) else {
                return None;
            };
            let [id, Value::Dict(details)] = entry.fields() else {
                return None;
            };
            if !matches!(inner(id), Value::Str(id) if id.as_str() == ID) {
                return None;
            }
            let description = details.get::<&str, Value>(&"trigger_description").ok().flatten();
            Some(match description.as_ref().map(inner) {
                Some(Value::Str(text)) => readable(text.as_str()),
                _ => String::new(),
            })
        })
    }

    /// GNOME describes the keys as "Press <Control><Alt>x", in the desktop's language; KDE as
    /// "Ctrl+Alt+X". Both come out as "Ctrl+Alt+X".
    fn readable(description: &str) -> String {
        let Some(start) = description.find('<') else {
            // No accelerator: drop a "Press:"-like lead-in, keep the rest.
            return description.rsplit(": ").next().unwrap_or(description).trim().to_owned();
        };
        let mut rest = &description[start..];
        let mut parts = Vec::new();
        while let Some(stripped) = rest.strip_prefix('<') {
            let Some(end) = stripped.find('>') else {
                break;
            };
            let name = match stripped[..end].to_ascii_lowercase().as_str() {
                "control" | "primary" | "ctrl" => "Ctrl".to_owned(),
                "alt" | "mod1" => "Alt".to_owned(),
                "shift" => "Shift".to_owned(),
                "super" | "logo" | "meta" | "hyper" | "mod4" => "Super".to_owned(),
                other => other.to_owned(),
            };
            parts.push(name);
            rest = &stripped[end + 1..];
        }
        let key = rest.trim();
        if !key.is_empty() {
            parts.push(match key {
                "space" => "Space".to_owned(),
                key if key.chars().count() == 1 => key.to_uppercase(),
                key => key.to_owned(),
            });
        }
        parts.join("+")
    }

    /// Waits for the Response of the request at `path`: its code and results.
    fn response(messages: &mut MessageIterator, path: &str) -> Result<(u32, HashMap<String, OwnedValue>), String> {
        for message in messages.by_ref() {
            let message = message.map_err(|error| error.to_string())?;
            let header = message.header();
            if header.path().is_some_and(|at| at.as_str() == path) && header.member().is_some_and(|member| member.as_str() == "Response") {
                return message.body().deserialize().map_err(|error| error.to_string());
            }
        }
        Err("the portal connection closed".into())
    }

    /// Opens the session, binds the shortcut and passes on its presses until the session closes.
    /// Errors before the session stands go to `ready` through the caller.
    fn listen(preferred: &str, sender: &UnboundedSender<Pressed>, ready: &std::sync::mpsc::Sender<Result<Session, String>>) -> Result<(), String> {
        let unavailable = || -> String { t("Your desktop doesn’t let apps set shortcuts, so quick search can’t have one here.").into() };
        let bus = Connection::session().map_err(|error| error.to_string())?;
        // A program outside Flatpak tells the portal which app it is, before any other call.
        if let Err(error) = bus.call_method(Some(DESKTOP), PATH, Some("org.freedesktop.host.portal.Registry"), "Register", &(APP_ID, HashMap::<&str, Value>::new())) {
            eprintln!("keycove: portal Register: {error}");
        }
        let version: Result<OwnedValue, _> = bus
            .call_method(Some(DESKTOP), PATH, Some("org.freedesktop.DBus.Properties"), "Get", &(SHORTCUTS, "version"))
            .and_then(|reply| reply.body().deserialize::<OwnedValue>());
        if version.is_err() {
            return Err(unavailable());
        }
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .path_namespace(PATH)
            .map_err(|error| error.to_string())?
            .build();
        let mut messages = MessageIterator::for_match_rule(rule, &bus, Some(64)).map_err(|error| error.to_string())?;

        let (request, session_token) = (token(), token());
        let options = HashMap::from([("handle_token", Value::from(request.as_str())), ("session_handle_token", Value::from(session_token.as_str()))]);
        bus.call_method(Some(DESKTOP), PATH, Some(SHORTCUTS), "CreateSession", &(options,)).map_err(|error| {
            eprintln!("keycove: CreateSession: {error}");
            unavailable()
        })?;
        let (code, results) = response(&mut messages, &handle_path(&bus, "request", &request))?;
        if code != 0 {
            return Err(unavailable());
        }
        let session = results
            .get("session_handle")
            .and_then(|value| String::try_from(value.clone()).ok())
            .unwrap_or_else(|| handle_path(&bus, "session", &session_token));
        let session = OwnedObjectPath::try_from(session).map_err(|error| error.to_string())?;
        *ACTIVE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((bus.clone(), session.clone()));
        if ready.send(Ok(Session { bus: bus.clone(), path: session.clone() })).is_err() {
            return Ok(());
        }
        set_status(Status::Waiting);

        let request = token();
        let details = HashMap::from([("description", Value::from(t("Open Keycove quick search"))), ("preferred_trigger", Value::from(preferred))]);
        let options = HashMap::from([("handle_token", Value::from(request.as_str()))]);
        if let Err(error) = bus.call_method(Some(DESKTOP), PATH, Some(SHORTCUTS), "BindShortcuts", &(&session, vec![(ID, details)], "", options)) {
            eprintln!("keycove: BindShortcuts: {error}");
            set_status(Status::Failed(t("Your desktop refused the shortcut. Try again.").into()));
        }
        let bind_path = handle_path(&bus, "request", &request);
        for message in messages {
            let Ok(message) = message else {
                break;
            };
            let header = message.header();
            let (Some(path), Some(member)) = (header.path(), header.member()) else {
                continue;
            };
            match member.as_str() {
                "Response" if path.as_str() == bind_path => {
                    let Ok((code, results)) = message.body().deserialize::<(u32, HashMap<String, OwnedValue>)>() else {
                        continue;
                    };
                    let keys = results.get("shortcuts").and_then(|list| bound_keys(list));
                    eprintln!("keycove: quick search shortcut: portal answered {code}, keys {keys:?}");
                    set_status(match code {
                        0 => Status::Bound(keys.unwrap_or_default()),
                        // GNOME answers a cancelled dialog with 2, not 1.
                        _ => Status::Failed(t("The shortcut wasn’t added. Choose Try again to see the dialog again.").into()),
                    });
                }
                "Activated" if header.interface().is_some_and(|name| name.as_str() == SHORTCUTS) => {
                    let Ok((at, id, _, options)) = message.body().deserialize::<(OwnedObjectPath, String, u64, HashMap<String, OwnedValue>)>() else {
                        continue;
                    };
                    if at != session || id != ID {
                        continue;
                    }
                    // Lets the compositor bring quick search to the front.
                    if let Some(token) = options.get("activation_token").and_then(|value| String::try_from(value.clone()).ok()) {
                        gpui::set_activation_token(token);
                    }
                    if sender.unbounded_send(Pressed::default()).is_err() {
                        break;
                    }
                }
                "ShortcutsChanged" if header.interface().is_some_and(|name| name.as_str() == SHORTCUTS) => {
                    type Shortcuts = Vec<(String, HashMap<String, OwnedValue>)>;
                    let Ok((at, shortcuts)) = message.body().deserialize::<(OwnedObjectPath, Shortcuts)>() else {
                        continue;
                    };
                    if at != session {
                        continue;
                    }
                    if let Some((_, details)) = shortcuts.iter().find(|(id, _)| id == ID) {
                        let keys = match details.get("trigger_description").map(|value| inner(value)) {
                            Some(Value::Str(text)) => readable(text.as_str()),
                            _ => String::new(),
                        };
                        set_status(Status::Bound(keys));
                    }
                }
                "Closed" if path.as_str() == session.as_str() => break,
                _ => {}
            }
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn triggers_in_the_spec_format() {
            assert_eq!(trigger(&Shortcut::default()), "CTRL+ALT+a");
            let other = Shortcut { ctrl: false, alt: false, shift: true, win: true, key: "Space".into() };
            assert_eq!(trigger(&other), "SHIFT+LOGO+space");
        }

        #[test]
        fn reads_the_bound_keys() {
            assert_eq!(readable("Press <Control><Alt>x"), "Ctrl+Alt+X");
            assert_eq!(readable("Bas: <Shift><Super>space"), "Shift+Super+Space");
            assert_eq!(readable("Ctrl+Alt+X"), "Ctrl+Alt+X");
            assert_eq!(readable(""), "");
        }
    }
}

mod x11 {
    use super::{Pressed, Shortcut};
    use futures::channel::mpsc::UnboundedSender;
    use keycove_core::apps::{Focus, Platform};
    use keycove_i18n::t;
    use std::sync::Arc;
    use x11rb::connection::Connection;
    use x11rb::errors::ReplyError;
    use x11rb::protocol::ErrorKind;
    use x11rb::protocol::Event;
    use x11rb::protocol::xproto::{
        AtomEnum, ClientMessageEvent, ConnectionExt as _, CreateWindowAux, EventMask, GrabMode, ModMask, PropMode, Window, WindowClass,
    };
    use std::sync::atomic::{AtomicU32, Ordering};
    use x11rb::rust_connection::RustConnection;

    /// The server time of the last press: window managers take a request to bring a window
    /// forward with it as one the person made.
    static LAST_PRESS: AtomicU32 = AtomicU32::new(0);

    /// The grab, released by the thread that waits for presses once told to stop.
    pub struct Grab {
        conn: Arc<RustConnection>,
        /// An unmapped window of our own that the stop message goes to.
        wake: Window,
    }

    impl Drop for Grab {
        fn drop(&mut self) {
            let message = ClientMessageEvent::new(32, self.wake, AtomEnum::NOTICE, [0u32; 5]);
            let _ = self.conn.send_event(false, self.wake, EventMask::NO_EVENT, message);
            let _ = self.conn.flush();
        }
    }

    const NUM_LOCK: u32 = 0xff7f;
    const SUPER_L: u32 = 0xffeb;
    const SUPER_R: u32 = 0xffec;

    /// The keysym of Keycove's key name: lowercase letters, digits, space.
    fn keysym(key: &str) -> Option<u32> {
        match key {
            "Space" => Some(0x20),
            single if single.len() == 1 => {
                let c = single.chars().next()?.to_ascii_lowercase();
                (c.is_ascii_lowercase() || c.is_ascii_digit()).then_some(c as u32)
            }
            _ => None,
        }
    }

    struct Keyboard {
        min: u8,
        per_code: usize,
        syms: Vec<u32>,
    }

    impl Keyboard {
        fn read(conn: &RustConnection) -> Option<Self> {
            let setup = conn.setup();
            let (min, max) = (setup.min_keycode, setup.max_keycode);
            let reply = conn.get_keyboard_mapping(min, max - min + 1).ok()?.reply().ok()?;
            Some(Self { min, per_code: reply.keysyms_per_keycode as usize, syms: reply.keysyms })
        }

        /// Every keycode whose first two keysyms (plain, Shift) include `sym`.
        fn codes(&self, sym: u32) -> Vec<u8> {
            if self.per_code == 0 {
                return Vec::new();
            }
            let upper = if (0x61..=0x7a).contains(&sym) { sym - 0x20 } else { sym };
            self.syms
                .chunks(self.per_code)
                .enumerate()
                .filter(|(_, syms)| syms.iter().take(2).any(|&s| s == sym || s == upper))
                .map(|(index, _)| self.min + index as u8)
                .collect()
        }
    }

    /// The modifier bit that holds a key with one of `syms` (NumLock is usually Mod2, Super Mod4).
    fn modifier_of(conn: &RustConnection, keyboard: &Keyboard, syms: &[u32], fallback: u16) -> u16 {
        let codes: Vec<u8> = syms.iter().flat_map(|&sym| keyboard.codes(sym)).collect();
        let Some(map) = conn.get_modifier_mapping().ok().and_then(|cookie| cookie.reply().ok()) else {
            return fallback;
        };
        let per = map.keycodes_per_modifier() as usize;
        if per == 0 {
            return fallback;
        }
        map.keycodes
            .chunks(per)
            .position(|keys| keys.iter().any(|code| *code != 0 && codes.contains(code)))
            .map_or(fallback, |index| 1 << index)
    }

    pub fn register(shortcut: &Shortcut, sender: UnboundedSender<Pressed>) -> Result<Grab, String> {
        let failed = |error: &dyn std::fmt::Display| format!("X11: {error}");
        let sym = keysym(&shortcut.key).ok_or(t("This key can’t be used."))?;
        let (conn, screen) = x11rb::connect(None).map_err(|error| failed(&error))?;
        let root = conn.setup().roots[screen].root;
        let keyboard = Keyboard::read(&conn).ok_or_else(|| failed(&"keyboard mapping"))?;
        let codes = keyboard.codes(sym);
        if codes.is_empty() {
            return Err(t("This key can’t be used.").into());
        }
        let super_mask = modifier_of(&conn, &keyboard, &[SUPER_L, SUPER_R], u16::from(ModMask::M4));
        let num_lock = modifier_of(&conn, &keyboard, &[NUM_LOCK], u16::from(ModMask::M2));
        let mut modifiers = 0u16;
        for (on, mask) in [
            (shortcut.ctrl, u16::from(ModMask::CONTROL)),
            (shortcut.alt, u16::from(ModMask::M1)),
            (shortcut.shift, u16::from(ModMask::SHIFT)),
            (shortcut.win, super_mask),
        ] {
            if on {
                modifiers |= mask;
            }
        }
        if modifiers == 0 {
            return Err(t("At least one modifier key is required.").into());
        }
        // The same keys with Caps Lock or Num Lock on are other combinations to X.
        let lock = u16::from(ModMask::LOCK);
        let variants = [0, lock, num_lock, lock | num_lock].map(|extra| modifiers | extra);
        let mut grabbed = Vec::new();
        for &code in &codes {
            for &mask in &variants {
                let result = conn
                    .grab_key(false, root, ModMask::from(mask), code, GrabMode::ASYNC, GrabMode::ASYNC)
                    .map_err(ReplyError::from)
                    .and_then(|cookie| cookie.check());
                match result {
                    Ok(()) => grabbed.push((code, mask)),
                    Err(error) => {
                        for &(code, mask) in &grabbed {
                            let _ = conn.ungrab_key(code, root, ModMask::from(mask));
                        }
                        let _ = conn.flush();
                        return Err(match error {
                            ReplyError::X11Error(error) if error.error_kind == ErrorKind::Access => {
                                t("Another program uses this shortcut. Choose a different key.").into()
                            }
                            error => failed(&error),
                        });
                    }
                }
            }
        }
        let wake = conn.generate_id().map_err(|error| failed(&error))?;
        conn.create_window(0, wake, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new())
            .map_err(|error| failed(&error))?;
        conn.flush().map_err(|error| failed(&error))?;
        let conn = Arc::new(conn);
        let listening = conn.clone();
        std::thread::Builder::new()
            .name("keycove-shortcut".into())
            .spawn(move || listen(&listening, root, wake, &codes, &variants, &sender))
            .map_err(|error| error.to_string())?;
        Ok(Grab { conn, wake })
    }

    fn listen(conn: &RustConnection, root: Window, wake: Window, codes: &[u8], variants: &[u16], sender: &UnboundedSender<Pressed>) {
        let relevant = variants.iter().fold(0u16, |all, mask| all | mask);
        // Holding the keys repeats them as release + press at the same moment: not a new press.
        let mut released: Option<(u8, u32)> = None;
        while let Ok(event) = conn.wait_for_event() {
            match event {
                Event::KeyPress(press) if codes.contains(&press.detail) && variants.contains(&(u16::from(press.state) & relevant)) => {
                    if released == Some((press.detail, press.time)) {
                        continue;
                    }
                    LAST_PRESS.store(press.time, Ordering::Relaxed);
                    if sender.unbounded_send(focused(conn, root)).is_err() {
                        break;
                    }
                }
                Event::KeyRelease(release) => released = Some((release.detail, release.time)),
                Event::ClientMessage(message) if message.window == wake => break,
                _ => {}
            }
        }
        for &code in codes {
            for &mask in variants {
                let _ = conn.ungrab_key(code, root, ModMask::from(mask));
            }
        }
        let _ = conn.destroy_window(wake);
        let _ = conn.flush();
    }

    fn atom(conn: &RustConnection, name: &str) -> Option<u32> {
        Some(conn.intern_atom(false, name.as_bytes()).ok()?.reply().ok()?.atom)
    }

    fn property(conn: &RustConnection, window: Window, name: u32, kind: u32) -> Option<Vec<u8>> {
        let reply = conn.get_property(false, window, name, kind, 0, 1024).ok()?.reply().ok()?;
        (reply.format != 0).then_some(reply.value)
    }

    fn cardinal(conn: &RustConnection, window: Window, name: &str, kind: AtomEnum) -> Option<u32> {
        let value = property(conn, window, atom(conn, name)?, kind.into())?;
        Some(u32::from_ne_bytes(value.get(..4)?.try_into().ok()?))
    }

    /// A window as a Focus: WM_CLASS's class in lower case ("firefox", "google-chrome") and its
    /// title. Keycove's own windows give none.
    fn describe(conn: &RustConnection, window: Window) -> Option<Focus> {
        if window == 0 {
            return None;
        }
        if cardinal(conn, window, "_NET_WM_PID", AtomEnum::CARDINAL) == Some(std::process::id()) {
            return None;
        }
        let class = property(conn, window, AtomEnum::WM_CLASS.into(), AtomEnum::STRING.into()).unwrap_or_default();
        let mut names = class.split(|byte| *byte == 0).map(|part| String::from_utf8_lossy(part).into_owned());
        let instance = names.next().unwrap_or_default();
        let class = names.next().filter(|class| !class.is_empty()).unwrap_or(instance);
        let title = atom(conn, "UTF8_STRING")
            .zip(atom(conn, "_NET_WM_NAME"))
            .and_then(|(utf8, name)| property(conn, window, name, utf8))
            .or_else(|| property(conn, window, AtomEnum::WM_NAME.into(), AtomEnum::STRING.into()))
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default();
        if class.is_empty() && title.is_empty() {
            return None;
        }
        Some(Focus { platform: Platform::Linux, app: class.to_lowercase(), title, class })
    }

    fn focused(conn: &RustConnection, root: Window) -> Pressed {
        let window = cardinal(conn, root, "_NET_ACTIVE_WINDOW", AtomEnum::WINDOW).unwrap_or(0);
        let focus = describe(conn, window);
        Pressed { window: if focus.is_some() { window as isize } else { 0 }, focus, monitor: None }
    }

    pub fn open_windows() -> Vec<Focus> {
        let Ok((conn, screen)) = x11rb::connect(None) else {
            return Vec::new();
        };
        let root = conn.setup().roots[screen].root;
        let Some(list) = atom(&conn, "_NET_CLIENT_LIST").and_then(|name| property(&conn, root, name, AtomEnum::WINDOW.into())) else {
            return Vec::new();
        };
        let mut found: Vec<Focus> = Vec::new();
        for window in list.chunks_exact(4).map(|bytes| u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])) {
            if let Some(focus) = describe(&conn, window)
                && !focus.title.is_empty()
                && !found.iter().any(|seen| seen.app == focus.app && seen.title == focus.title)
            {
                found.push(focus);
            }
        }
        found
    }

    /// Asks the window manager to bring the window back to the front.
    pub fn restore(window: isize) {
        if let Ok(window) = u32::try_from(window) {
            activate(window);
        }
    }

    pub fn make_dialog(window: u32) {
        let Ok((conn, _)) = x11rb::connect(None) else {
            return;
        };
        let atoms: Vec<u32> = ["_NET_WM_WINDOW_TYPE", "_NET_WM_WINDOW_TYPE_DIALOG", "_NET_WM_STATE", "_NET_WM_STATE_ABOVE", "_NET_WM_STATE_SKIP_TASKBAR", "_NET_WM_STATE_SKIP_PAGER"]
            .iter()
            .filter_map(|name| atom(&conn, name))
            .collect();
        let [kind, dialog, state, above, skip_taskbar, skip_pager] = atoms[..] else {
            return;
        };
        use x11rb::wrapper::ConnectionExt as _;
        let _ = conn.change_property32(PropMode::REPLACE, window, kind, AtomEnum::ATOM, &[dialog]);
        let _ = conn.change_property32(PropMode::REPLACE, window, state, AtomEnum::ATOM, &[above, skip_taskbar, skip_pager]);
        let _ = conn.flush();
    }

    /// Waits up to a second for `window` to be on screen.
    pub fn wait_until_shown(window: u32) {
        let Ok((conn, _)) = x11rb::connect(None) else {
            return;
        };
        for _ in 0..50 {
            let viewable = conn
                .get_window_attributes(window)
                .ok()
                .and_then(|cookie| cookie.reply().ok())
                .is_some_and(|attributes| attributes.map_state == x11rb::protocol::xproto::MapState::VIEWABLE);
            if viewable {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    pub fn activate(window: u32) {
        let Ok((conn, screen)) = x11rb::connect(None) else {
            return;
        };
        let root = conn.setup().roots[screen].root;
        let Some(active) = atom(&conn, "_NET_ACTIVE_WINDOW") else {
            return;
        };
        // 2: the request comes from a pager-like tool, which window managers honour.
        let message = ClientMessageEvent::new(32, window, active, [2, LAST_PRESS.load(Ordering::Relaxed), 0, 0, 0]);
        let _ = conn.send_event(false, root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, message);
        let _ = conn.flush();
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn keysyms() {
            assert_eq!(keysym("X"), Some(0x78));
            assert_eq!(keysym("7"), Some(0x37));
            assert_eq!(keysym("Space"), Some(0x20));
            assert_eq!(keysym("F5"), None);
        }
    }
}
