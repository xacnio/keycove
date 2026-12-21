//! Auto-type: quick search types a login into the window that was in front when its shortcut was
//! pressed, as KeePass does. Username, Tab, password, then Enter (a setting); a login with only
//! one of the two types that one, and a 2FA-only item types its code.
//!
//! Only ever on the person's explicit action, once. Before anything is sent the target window
//! must be the foreground one again and the person's keys (the modifiers, and Enter from
//! Ctrl+Enter) let go; the foreground is checked again before every character, so nothing is
//! typed into a window that took its place. Full-screen windows without a caption (most likely a
//! game) and programs running as administrator (Windows drops input sent to them) are refused
//! before quick search closes.
//!
//! Windows only: characters go through `SendInput` as Unicode (independent of the keyboard
//! layout), Tab and Enter as virtual keys. Elsewhere the action is hidden.

#![cfg_attr(not(windows), allow(dead_code))]

use keycove_i18n::t;
use std::time::Duration;
use zeroize::Zeroizing;

/// Whether this system can type into other programs.
pub const SUPPORTED: bool = cfg!(windows);

/// One thing to type.
pub enum Step {
    Text(Zeroizing<String>),
    Tab,
    Enter,
}

impl std::fmt::Debug for Step {
    // The text never reaches a log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Step::Text(text) => write!(f, "Text({} chars)", text.chars().count()),
            Step::Tab => f.write_str("Tab"),
            Step::Enter => f.write_str("Enter"),
        }
    }
}

/// A login's sequence: the username, Tab and the password, then Enter when `enter` is set. An
/// empty or missing value is left out with its Tab; with neither there is nothing to type.
pub fn login_steps(username: Option<Zeroizing<String>>, password: Option<Zeroizing<String>>, enter: bool) -> Vec<Step> {
    let username = username.filter(|text| !text.is_empty());
    let password = password.filter(|text| !text.is_empty());
    let mut steps = Vec::new();
    match (username, password) {
        (None, None) => return steps,
        (Some(username), Some(password)) => {
            steps.push(Step::Text(username));
            steps.push(Step::Tab);
            steps.push(Step::Text(password));
        }
        (Some(only), None) | (None, Some(only)) => steps.push(Step::Text(only)),
    }
    if enter {
        steps.push(Step::Enter);
    }
    steps
}

/// One value on its own (a 2FA code), then Enter when `enter` is set.
pub fn field_steps(value: Zeroizing<String>, enter: bool) -> Vec<Step> {
    if value.is_empty() {
        return Vec::new();
    }
    let mut steps = vec![Step::Text(value)];
    if enter {
        steps.push(Step::Enter);
    }
    steps
}

/// The key events typing `c` takes: each UTF-16 unit pressed and let go (`true`: up). A
/// character outside the Basic Multilingual Plane is its surrogate pair, high unit first.
pub fn char_events(c: char) -> ([(u16, bool); 4], usize) {
    let mut units = [0u16; 2];
    let units = c.encode_utf16(&mut units);
    let mut events = [(0u16, false); 4];
    for (index, unit) in units.iter().enumerate() {
        events[index * 2] = (*unit, false);
        events[index * 2 + 1] = (*unit, true);
    }
    (events, units.len() * 2)
}

/// Why Keycove did not type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// No window was in front, or it was one of Keycove's own.
    NoWindow,
    /// It covers its whole display and has no title bar: most likely a game.
    FullScreen,
    /// It runs as administrator and Keycove does not: Windows would drop the keys.
    Elevated,
    /// Another window came to the front.
    WindowChanged,
    /// A key (Ctrl, Alt, Shift, Win or Enter) stayed down.
    KeysHeld,
    /// Windows refused the keys.
    Blocked,
}

impl Refusal {
    pub fn message(self) -> &'static str {
        match self {
            Refusal::NoWindow => t("Keycove didn’t type: no other window was in front"),
            Refusal::FullScreen => t("Keycove doesn’t type into full-screen windows"),
            Refusal::Elevated => t("Keycove can’t type into a program running as administrator"),
            Refusal::WindowChanged => t("Keycove didn’t type: the window changed"),
            Refusal::KeysHeld => t("Keycove didn’t type: a key was still held down"),
            Refusal::Blocked => t("Keycove couldn’t type: Windows blocked the keys"),
        }
    }
}

/// What is known of the target window before typing.
#[derive(Debug, Clone, Copy, Default)]
pub struct Facts {
    /// A window still there, and not one of Keycove's.
    pub other_window: bool,
    pub full_screen: bool,
    pub elevated_above_us: bool,
}

/// Whether to type into a window with these facts.
pub fn verdict(facts: Facts) -> Result<(), Refusal> {
    if !facts.other_window {
        Err(Refusal::NoWindow)
    } else if facts.full_screen {
        Err(Refusal::FullScreen)
    } else if facts.elevated_above_us {
        Err(Refusal::Elevated)
    } else {
        Ok(())
    }
}

/// A window `window` (left, top, right, bottom) that covers all of its `monitor`, has no title
/// bar and is not merely maximized: an exclusive-looking full-screen window, most likely a game.
pub fn looks_full_screen(window: [i32; 4], monitor: [i32; 4], caption: bool, maximized: bool) -> bool {
    let covers = window[0] <= monitor[0] && window[1] <= monitor[1] && window[2] >= monitor[2] && window[3] >= monitor[3];
    covers && !caption && !maximized
}

/// What Keycove could read of the target program's elevation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Elevation {
    Elevated,
    Normal,
    /// Its token could not be opened: a program with more rights than Keycove.
    Denied,
    /// Its process could not be asked at all.
    Unknown,
}

/// Whether Windows would drop keys sent to a program at `theirs` from Keycove (elevated or not).
/// Unknown goes ahead: if Windows drops them, `SendInput` says so and typing stops.
pub fn above_us(ours_elevated: bool, theirs: Elevation) -> bool {
    !ours_elevated && matches!(theirs, Elevation::Elevated | Elevation::Denied)
}

/// How long the target has to come back to the front.
pub const FOCUS_WAIT: Duration = Duration::from_millis(1000);
/// How long the person has to let go of the shortcut's keys.
pub const KEYS_WAIT: Duration = Duration::from_millis(2500);

/// What waiting for the target says, `elapsed` after quick search closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    Go,
    Again,
    Stop(Refusal),
}

pub fn wait(elapsed: Duration, in_front: bool, keys_held: bool) -> Wait {
    if in_front && !keys_held {
        Wait::Go
    } else if !in_front && elapsed >= FOCUS_WAIT {
        Wait::Stop(Refusal::WindowChanged)
    } else if keys_held && elapsed >= KEYS_WAIT {
        Wait::Stop(Refusal::KeysHeld)
    } else {
        Wait::Again
    }
}

/// Checks the window the shortcut was pressed in (`target`, a window handle) before quick search
/// closes, so a refusal can show there.
pub fn check(target: isize) -> Result<(), Refusal> {
    imp::check(target)
}

/// Waits for `target` to be in front and the keys to be let go, then types `steps`. Blocks for
/// as long as that takes (a second or two): call it off the UI thread.
pub fn run(target: isize, steps: &[Step]) -> Result<(), Refusal> {
    // A demo run never sends keys.
    #[cfg(debug_assertions)]
    if crate::demo::enabled() {
        return Err(Refusal::NoWindow);
    }
    imp::run(target, steps)
}

#[cfg(windows)]
mod imp {
    use super::{Elevation, Facts, Refusal, Step, Wait};
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{CloseHandle, E_ACCESSDENIED, HANDLE, HWND, RECT};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
    use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput,
        VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RETURN, VK_RWIN, VK_SHIFT, VK_TAB,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GWL_STYLE, GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsWindow, IsZoomed, WS_CAPTION};

    /// Between polls of the foreground window.
    const POLL: Duration = Duration::from_millis(15);
    /// After the target is back in front, for it to put the caret in its field again.
    const SETTLE: Duration = Duration::from_millis(60);
    /// Between characters, so slow programs keep up.
    const BETWEEN: Duration = Duration::from_millis(8);

    fn hwnd(target: isize) -> HWND {
        HWND(target as *mut _)
    }

    pub fn check(target: isize) -> Result<(), Refusal> {
        if target == 0 {
            return Err(Refusal::NoWindow);
        }
        let window = hwnd(target);
        // SAFETY: plain queries on a window handle; a stale one is refused by Windows.
        let (exists, pid) = unsafe {
            let mut pid = 0u32;
            let exists = IsWindow(window).as_bool();
            GetWindowThreadProcessId(window, Some(&mut pid));
            (exists, pid)
        };
        // SAFETY: plain query.
        let own = pid == unsafe { GetCurrentProcessId() };
        let other_window = exists && pid != 0 && !own;
        let facts = Facts {
            other_window,
            full_screen: other_window && full_screen(window),
            elevated_above_us: other_window && super::above_us(elevation(None) == Elevation::Elevated, elevation(Some(pid))),
        };
        super::verdict(facts)
    }

    fn full_screen(window: HWND) -> bool {
        // SAFETY: plain queries; the structs are sized as Windows expects.
        unsafe {
            let mut rect = RECT::default();
            if GetWindowRect(window, &mut rect).is_err() {
                return false;
            }
            let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return false;
            }
            let style = GetWindowLongW(window, GWL_STYLE) as u32;
            let caption = style & WS_CAPTION.0 == WS_CAPTION.0;
            let screen = info.rcMonitor;
            super::looks_full_screen(
                [rect.left, rect.top, rect.right, rect.bottom],
                [screen.left, screen.top, screen.right, screen.bottom],
                caption,
                IsZoomed(window).as_bool(),
            )
        }
    }

    /// The elevation of process `pid`, or of Keycove's own (`None`).
    fn elevation(pid: Option<u32>) -> Elevation {
        // SAFETY: the handles opened here are closed before returning; the struct is sized as
        // Windows expects.
        unsafe {
            let process = match pid {
                Some(pid) => match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                    Ok(process) => process,
                    Err(_) => return Elevation::Unknown,
                },
                None => GetCurrentProcess(),
            };
            let mut token = HANDLE::default();
            let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
            if pid.is_some() {
                let _ = CloseHandle(process);
            }
            if let Err(error) = opened {
                return if error.code() == E_ACCESSDENIED { Elevation::Denied } else { Elevation::Unknown };
            }
            let mut elevated = TOKEN_ELEVATION::default();
            let mut length = 0u32;
            let read = GetTokenInformation(
                token,
                TokenElevation,
                Some((&mut elevated as *mut TOKEN_ELEVATION).cast()),
                size_of::<TOKEN_ELEVATION>() as u32,
                &mut length,
            );
            let _ = CloseHandle(token);
            match read {
                Ok(()) if elevated.TokenIsElevated != 0 => Elevation::Elevated,
                Ok(()) => Elevation::Normal,
                Err(_) => Elevation::Unknown,
            }
        }
    }

    fn in_front(window: HWND) -> bool {
        // SAFETY: plain query.
        unsafe { GetForegroundWindow() == window }
    }

    /// Whether the person still holds a modifier, or Enter (from Ctrl+Enter).
    fn keys_held() -> bool {
        [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN, VK_RETURN]
            .into_iter()
            // SAFETY: plain query.
            .any(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) } as u16 & 0x8000 != 0)
    }

    /// Stops when another window came in front, or the person pressed a key that would turn the
    /// characters into shortcuts.
    fn guard(window: HWND) -> Result<(), Refusal> {
        if !in_front(window) {
            Err(Refusal::WindowChanged)
        } else if keys_held() {
            Err(Refusal::KeysHeld)
        } else {
            Ok(())
        }
    }

    pub fn run(target: isize, steps: &[Step]) -> Result<(), Refusal> {
        if target == 0 {
            return Err(Refusal::NoWindow);
        }
        let window = hwnd(target);
        let start = Instant::now();
        loop {
            match super::wait(start.elapsed(), in_front(window), keys_held()) {
                Wait::Go => break,
                Wait::Again => std::thread::sleep(POLL),
                Wait::Stop(refusal) => return Err(refusal),
            }
        }
        std::thread::sleep(SETTLE);
        for step in steps {
            match step {
                Step::Text(text) => {
                    for c in text.chars() {
                        guard(window)?;
                        let (events, count) = super::char_events(c);
                        let mut inputs = [INPUT::default(); 4];
                        for (input, &(unit, up)) in inputs.iter_mut().zip(&events[..count]) {
                            *input = key(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE, up);
                        }
                        let sent = send(&mut inputs[..count]);
                        // The character's code stays in no buffer of Keycove's.
                        wipe(&mut inputs);
                        sent?;
                        std::thread::sleep(BETWEEN);
                    }
                }
                Step::Tab | Step::Enter => {
                    guard(window)?;
                    let virtual_key = if matches!(step, Step::Tab) { VK_TAB } else { VK_RETURN };
                    // The scan code too, for programs that read it rather than the virtual key.
                    // SAFETY: plain query.
                    let scan = unsafe { MapVirtualKeyW(u32::from(virtual_key.0), MAPVK_VK_TO_VSC) } as u16;
                    let mut inputs = [key(virtual_key, scan, KEYBD_EVENT_FLAGS(0), false), key(virtual_key, scan, KEYBD_EVENT_FLAGS(0), true)];
                    send(&mut inputs)?;
                    std::thread::sleep(BETWEEN);
                }
            }
        }
        Ok(())
    }

    fn key(virtual_key: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS, up: bool) -> INPUT {
        let flags = if up { flags | KEYEVENTF_KEYUP } else { flags };
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: virtual_key, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
        }
    }

    /// Sends the events at once, so nothing comes between them; fewer taken than sent means
    /// Windows refused them (an elevated window, or the secure desktop).
    fn send(inputs: &mut [INPUT]) -> Result<(), Refusal> {
        // SAFETY: the slice holds initialised keyboard inputs of the size given.
        let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
        if sent as usize == inputs.len() { Ok(()) } else { Err(Refusal::Blocked) }
    }

    fn wipe(inputs: &mut [INPUT]) {
        for input in inputs {
            // SAFETY: a valid, aligned element of the slice; volatile so the write stays.
            unsafe { std::ptr::write_volatile(input, INPUT::default()) };
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{Refusal, Step};

    pub fn check(_: isize) -> Result<(), Refusal> {
        Err(Refusal::NoWindow)
    }

    pub fn run(_: isize, _: &[Step]) -> Result<(), Refusal> {
        Err(Refusal::NoWindow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secret(text: &str) -> Option<Zeroizing<String>> {
        Some(Zeroizing::new(text.to_owned()))
    }

    fn shape(steps: &[Step]) -> Vec<String> {
        steps
            .iter()
            .map(|step| match step {
                Step::Text(text) => text.to_string(),
                Step::Tab => "<tab>".into(),
                Step::Enter => "<enter>".into(),
            })
            .collect()
    }

    #[test]
    fn a_login_types_username_tab_password_and_enter() {
        assert_eq!(shape(&login_steps(secret("ayşe"), secret("şifre"), true)), ["ayşe", "<tab>", "şifre", "<enter>"]);
        assert_eq!(shape(&login_steps(secret("ayşe"), secret("şifre"), false)), ["ayşe", "<tab>", "şifre"]);
    }

    #[test]
    fn a_missing_value_is_left_out_with_its_tab() {
        assert_eq!(shape(&login_steps(None, secret("pw"), true)), ["pw", "<enter>"]);
        assert_eq!(shape(&login_steps(secret(""), secret("pw"), false)), ["pw"]);
        assert_eq!(shape(&login_steps(secret("me"), None, true)), ["me", "<enter>"]);
        assert!(login_steps(None, secret(""), true).is_empty());
        assert!(login_steps(None, None, true).is_empty());
    }

    #[test]
    fn a_field_types_alone() {
        assert_eq!(shape(&field_steps(Zeroizing::new("123456".into()), true)), ["123456", "<enter>"]);
        assert_eq!(shape(&field_steps(Zeroizing::new("123456".into()), false)), ["123456"]);
        assert!(field_steps(Zeroizing::new(String::new()), true).is_empty());
    }

    #[test]
    fn steps_never_print_their_text() {
        let steps = login_steps(secret("me"), secret("hunter2"), false);
        assert!(!format!("{steps:?}").contains("hunter2"));
    }

    #[test]
    fn characters_become_unicode_key_events() {
        let (events, count) = char_events('ş');
        assert_eq!(&events[..count], &[(0x015F, false), (0x015F, true)]);
        let (events, count) = char_events('I');
        assert_eq!(&events[..count], &[(0x0049, false), (0x0049, true)]);
        // A surrogate pair: both halves, high first, each pressed and let go.
        let (events, count) = char_events('𝄞');
        assert_eq!(&events[..count], &[(0xD834, false), (0xD834, true), (0xDD1E, false), (0xDD1E, true)]);
    }

    #[test]
    fn refusals_before_typing() {
        let fine = Facts { other_window: true, ..Facts::default() };
        assert_eq!(verdict(fine), Ok(()));
        assert_eq!(verdict(Facts::default()), Err(Refusal::NoWindow));
        assert_eq!(verdict(Facts { full_screen: true, ..fine }), Err(Refusal::FullScreen));
        assert_eq!(verdict(Facts { elevated_above_us: true, ..fine }), Err(Refusal::Elevated));
        // No window wins over what a gone window looked like.
        assert_eq!(verdict(Facts { other_window: false, full_screen: true, elevated_above_us: true }), Err(Refusal::NoWindow));
    }

    #[test]
    fn full_screen_means_the_whole_display_and_no_title_bar() {
        let screen = [0, 0, 1920, 1080];
        assert!(looks_full_screen([0, 0, 1920, 1080], screen, false, false));
        // A borderless window spilling past the edges still covers it.
        assert!(looks_full_screen([-8, -8, 1928, 1088], screen, false, false));
        assert!(!looks_full_screen([0, 0, 1920, 1080], screen, true, false));
        // Maximized with the taskbar hidden: an ordinary window.
        assert!(!looks_full_screen([0, 0, 1920, 1080], screen, false, true));
        assert!(!looks_full_screen([0, 0, 1920, 1040], screen, false, false));
        // On a second display.
        assert!(looks_full_screen([1920, 0, 4480, 1440], [1920, 0, 4480, 1440], false, false));
        assert!(!looks_full_screen([0, 0, 1920, 1080], [1920, 0, 4480, 1440], false, false));
    }

    #[test]
    fn administrators_windows_are_out_of_reach_unless_keycove_is_one() {
        assert!(above_us(false, Elevation::Elevated));
        assert!(above_us(false, Elevation::Denied));
        assert!(!above_us(false, Elevation::Normal));
        assert!(!above_us(false, Elevation::Unknown));
        assert!(!above_us(true, Elevation::Elevated));
        assert!(!above_us(true, Elevation::Denied));
    }

    #[test]
    fn typing_waits_for_the_window_and_the_keys() {
        let ms = Duration::from_millis;
        assert_eq!(wait(ms(0), true, false), Wait::Go);
        assert_eq!(wait(ms(0), false, false), Wait::Again);
        assert_eq!(wait(ms(0), true, true), Wait::Again);
        assert_eq!(wait(ms(999), false, false), Wait::Again);
        assert_eq!(wait(FOCUS_WAIT, false, false), Wait::Stop(Refusal::WindowChanged));
        assert_eq!(wait(FOCUS_WAIT, false, true), Wait::Stop(Refusal::WindowChanged));
        // Ctrl still down after the window is back: a little longer to let go.
        assert_eq!(wait(ms(1500), true, true), Wait::Again);
        assert_eq!(wait(KEYS_WAIT, true, true), Wait::Stop(Refusal::KeysHeld));
        assert_eq!(wait(ms(3000), true, false), Wait::Go);
    }
}
