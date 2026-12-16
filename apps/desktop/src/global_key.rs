//! The shortcut that opens quick search from any program, and what the system tells about the
//! window the person was in: its program and title, for putting that program's logins first.
//!
//! Windows registers the shortcut with `RegisterHotKey` on a thread of its own. macOS and Linux
//! come later; there the shortcut reports itself unavailable.

use keycove_i18n::t;
use futures::channel::mpsc::UnboundedSender;
use keycove_core::apps::Focus;
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, OnceLock};

/// A key with modifiers, as the settings keep it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The Windows key (Command on macOS, Super on Linux).
    #[serde(default)]
    pub win: bool,
    /// "Space", or a letter or digit: "A", "7".
    pub key: String,
}

impl Default for Shortcut {
    fn default() -> Self {
        Self { ctrl: true, alt: true, shift: false, win: false, key: "X".into() }
    }
}

impl Shortcut {
    /// A pressed key as a shortcut: Space, a letter or a digit, with Ctrl, Alt or Win (Shift alone
    /// would take a capital letter from every program). `key` is GPUI's name for the key.
    pub fn from_keys(ctrl: bool, alt: bool, shift: bool, win: bool, key: &str) -> Result<Self, &'static str> {
        let key = match key {
            "space" => "Space".to_owned(),
            key if key.len() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric()) => key.to_ascii_uppercase(),
            _ => return Err(t("Choose Space, a letter (A–Z), or a number.")),
        };
        if !(ctrl || alt || win) {
            return Err(t("Also hold down Ctrl, Alt, or the Windows key."));
        }
        Ok(Self { ctrl, alt, shift, win, key })
    }

    /// The keys one by one, for drawing them as key caps: "Ctrl", "Shift", "Space".
    pub fn parts(&self) -> Vec<&str> {
        let mut parts = Vec::new();
        for (on, name) in [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift"), (self.win, "Win")] {
            if on {
                parts.push(name);
            }
        }
        parts.push(if self.key == "Space" { t("Space") } else { &self.key });
        parts
    }

    #[cfg(test)]
    fn label(&self) -> String {
        self.parts().join(" + ")
    }

    /// Ctrl+Alt is AltGr on Windows. When this shortcut is Ctrl+Alt+key and AltGr+key types a
    /// character on one of the person's keyboards (Turkish Q: AltGr+Q is @), the character it
    /// would take over.
    pub fn altgr_clash(&self) -> Option<char> {
        (self.ctrl && self.alt && !self.win).then(|| imp::altgr_char(&self.key, self.shift)).flatten()
    }
}

/// The program and window the shortcut was pressed in. `window` is a handle to give the focus
/// back to after copying, so the person can paste right away.
#[derive(Debug, Clone, Default)]
pub struct Pressed {
    pub focus: Option<Focus>,
    pub window: isize,
    /// The logical origin of the display that window is on, to open quick search there.
    pub monitor: Option<(f32, f32)>,
}

/// Where presses go, set once at start.
static SENDER: OnceLock<UnboundedSender<Pressed>> = OnceLock::new();
static RUNNING: Mutex<Option<imp::Handle>> = Mutex::new(None);

pub fn connect(sender: UnboundedSender<Pressed>) {
    let _ = SENDER.set(sender);
}

/// Registers `shortcut`, replacing the one before; `None` turns quick search's shortcut off.
/// An error says why the shortcut could not be had (another program holds it, say).
pub fn apply(shortcut: Option<&Shortcut>) -> Result<(), String> {
    let mut running = RUNNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // Dropping the old registration first frees the keys for the new one.
    running.take();
    let (Some(shortcut), Some(sender)) = (shortcut, SENDER.get()) else {
        return Ok(());
    };
    *running = Some(imp::register(shortcut, sender.clone())?);
    Ok(())
}

/// The programs with windows open now (one per program and title), for linking a login to one.
pub fn open_windows() -> Vec<Focus> {
    imp::open_windows()
}

/// Gives the focus back to the window the shortcut was pressed in.
pub fn restore(window: isize) {
    if window != 0 {
        imp::restore(window);
    }
}

#[cfg(windows)]
mod imp {
    use super::{Pressed, Shortcut};
    use keycove_i18n::t;
    use futures::channel::mpsc::UnboundedSender;
    use keycove_core::apps::{Focus, Platform};
    use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM, WPARAM};
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    use windows::Win32::System::Threading::{
        GetCurrentProcessId, GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyboardLayoutList, HKL, HOT_KEY_MODIFIERS, MAPVK_VK_TO_VSC, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
        MOD_WIN, MapVirtualKeyExW, RegisterHotKey, ToUnicodeEx, UnregisterHotKey,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumChildWindows, EnumWindows, GA_ROOTOWNER, GW_OWNER, GWL_EXSTYLE, GetAncestor, GetClassNameW,
        GetForegroundWindow, GetMessageW, GetWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsWindowVisible, MSG, PostThreadMessageW, SetForegroundWindow, WM_HOTKEY, WM_QUIT,
        WS_EX_TOOLWINDOW,
    };
    use windows::core::PWSTR;

    const ID: i32 = 0x4b43;

    pub struct Handle {
        thread: u32,
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: posting to a thread id; a thread that already ended ignores it.
            unsafe {
                let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn virtual_key(key: &str) -> Option<u32> {
        match key {
            "Space" => Some(0x20),
            single if single.len() == 1 => {
                let c = single.chars().next()?.to_ascii_uppercase();
                (c.is_ascii_uppercase() || c.is_ascii_digit()).then_some(c as u32)
            }
            _ => None,
        }
    }

    /// What AltGr+`key` (with Shift when `shift`) types on any of the installed keyboard layouts.
    pub fn altgr_char(key: &str, shift: bool) -> Option<char> {
        let vk = virtual_key(key)?;
        let mut state = [0u8; 256];
        // Ctrl, Alt, left Ctrl and right Alt down: AltGr as Windows sees it.
        for down in [0x11, 0x12, 0xA2, 0xA5] {
            state[down] = 0x80;
        }
        if shift {
            state[0x10] = 0x80;
            state[0xA0] = 0x80;
        }
        let mut layouts = [HKL::default(); 32];
        // SAFETY: reads the installed layouts into a buffer of the given length.
        let count = unsafe { GetKeyboardLayoutList(Some(&mut layouts)) }.clamp(0, 32) as usize;
        layouts[..count].iter().find_map(|&layout| {
            let mut typed = [0u16; 8];
            // SAFETY: plain lookups; flag 4 keeps the keyboard's dead-key state as it is.
            let written = unsafe {
                let scan = MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC, layout);
                ToUnicodeEx(vk, scan, &state, &mut typed, 4, layout)
            };
            // A negative count is a dead key, which types a character too.
            let length = (written.unsigned_abs() as usize).min(typed.len());
            char::decode_utf16(typed[..length].iter().copied()).next()?.ok().filter(|c| !c.is_control())
        })
    }

    pub fn register(shortcut: &Shortcut, sender: UnboundedSender<Pressed>) -> Result<Handle, String> {
        let key = virtual_key(&shortcut.key).ok_or(t("This key can’t be used."))?;
        let mut modifiers = MOD_NOREPEAT;
        for (on, flag) in [(shortcut.ctrl, MOD_CONTROL), (shortcut.alt, MOD_ALT), (shortcut.shift, MOD_SHIFT), (shortcut.win, MOD_WIN)] {
            if on {
                modifiers |= flag;
            }
        }
        if modifiers == MOD_NOREPEAT {
            return Err(t("At least one modifier key is required.").into());
        }
        let (ready, outcome) = std::sync::mpsc::channel::<Result<u32, String>>();
        std::thread::Builder::new()
            .name("keycove-shortcut".into())
            .spawn(move || listen(HOT_KEY_MODIFIERS(modifiers.0), key, sender, ready))
            .map_err(|error| error.to_string())?;
        let thread = outcome.recv().map_err(|error| error.to_string())??;
        Ok(Handle { thread })
    }

    /// Owns the registration: it belongs to the thread that made it, which waits for presses.
    fn listen(modifiers: HOT_KEY_MODIFIERS, key: u32, sender: UnboundedSender<Pressed>, ready: std::sync::mpsc::Sender<Result<u32, String>>) {
        // SAFETY: the registration and the message loop stay on this thread; it is undone before
        // the thread ends.
        unsafe {
            if RegisterHotKey(None, ID, modifiers, key).is_err() {
                let _ = ready.send(Err(t("Another program uses this shortcut. Choose a different key.").into()));
                return;
            }
            let _ = ready.send(Ok(GetCurrentThreadId()));
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                if message.message == WM_HOTKEY && message.wParam.0 == ID as usize {
                    // Read now, before Keycove's own window takes the front.
                    if sender.unbounded_send(focused()).is_err() {
                        break;
                    }
                }
            }
            let _ = UnregisterHotKey(None, ID);
        }
    }

    fn text(hwnd: HWND) -> String {
        // SAFETY: the buffer is as long as the length passed.
        unsafe {
            let length = GetWindowTextLengthW(hwnd).clamp(0, 1024) as usize;
            let mut buffer = vec![0u16; length + 1];
            let read = GetWindowTextW(hwnd, &mut buffer).max(0) as usize;
            String::from_utf16_lossy(&buffer[..read])
        }
    }

    fn class(hwnd: HWND) -> String {
        let mut buffer = [0u16; 256];
        // SAFETY: as above.
        let read = unsafe { GetClassNameW(hwnd, &mut buffer) }.max(0) as usize;
        String::from_utf16_lossy(&buffer[..read])
    }

    fn process(hwnd: HWND) -> u32 {
        let mut pid = 0;
        // SAFETY: plain query.
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        pid
    }

    /// The executable's file name: "chrome.exe".
    fn program(pid: u32) -> String {
        // SAFETY: the handle is closed; the buffer length is passed and updated.
        unsafe {
            let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return String::new();
            };
            let mut buffer = vec![0u16; 1024];
            let mut length = buffer.len() as u32;
            let read = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length);
            let _ = CloseHandle(handle);
            if read.is_err() {
                return String::new();
            }
            let path = String::from_utf16_lossy(&buffer[..length as usize]);
            path.rsplit('\\').next().unwrap_or(&path).to_owned()
        }
    }

    /// Store apps run inside ApplicationFrameHost; their own process owns a child window.
    fn store_app(frame: HWND, host: u32) -> Option<u32> {
        struct Search {
            host: u32,
            found: u32,
        }
        unsafe extern "system" fn visit(child: HWND, data: LPARAM) -> BOOL {
            // SAFETY: `data` is the `Search` below, alive for the whole enumeration.
            let search = unsafe { &mut *(data.0 as *mut Search) };
            let pid = process(child);
            if pid != search.host && pid != 0 {
                search.found = pid;
                return BOOL(0);
            }
            BOOL(1)
        }
        let mut search = Search { host, found: 0 };
        // SAFETY: the callback only reads windows and writes `search`.
        unsafe {
            let _ = EnumChildWindows(frame, Some(visit), LPARAM(&mut search as *mut Search as isize));
        }
        (search.found != 0).then_some(search.found)
    }

    fn describe(hwnd: HWND) -> Option<Focus> {
        let mut pid = process(hwnd);
        // SAFETY: plain query.
        if pid == 0 || pid == unsafe { GetCurrentProcessId() } {
            return None;
        }
        let mut app = program(pid);
        if app.eq_ignore_ascii_case("ApplicationFrameHost.exe")
            && let Some(inner) = store_app(hwnd, pid)
        {
            pid = inner;
            app = program(pid);
        }
        Some(Focus { platform: Platform::Windows, app, title: text(hwnd), class: class(hwnd) })
    }

    pub fn focused() -> Pressed {
        // SAFETY: plain query.
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.0.is_null() {
            return Pressed::default();
        }
        // A dialog's owner says more than the dialog.
        let root = unsafe { GetAncestor(hwnd, GA_ROOTOWNER) };
        let shown = if root.0.is_null() { hwnd } else { root };
        let focus = describe(hwnd).map(|mut focus| {
            if shown != hwnd && focus.title.is_empty() {
                focus.title = text(shown);
            }
            focus
        });
        Pressed { window: if focus.is_some() { hwnd.0 as isize } else { 0 }, focus, monitor: monitor(hwnd) }
    }

    /// The top-left corner of the window's display in GPUI's logical pixels: physical pixels
    /// divided by that display's scale, as GPUI places its displays.
    fn monitor(hwnd: HWND) -> Option<(f32, f32)> {
        use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
        use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
        // SAFETY: plain queries; the struct is sized as Windows expects.
        unsafe {
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return None;
            }
            let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
            let scale = dpi_x.max(1) as f32 / 96.;
            Some((info.rcMonitor.left as f32 / scale, info.rcMonitor.top as f32 / scale))
        }
    }

    pub fn open_windows() -> Vec<Focus> {
        unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
            // SAFETY: `data` is the vector below, alive for the whole enumeration.
            let found = unsafe { &mut *(data.0 as *mut Vec<Focus>) };
            // SAFETY: plain queries on a window handle Windows gave.
            unsafe {
                let tool = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
                let owned = !GetWindow(hwnd, GW_OWNER).map(|owner| owner.0.is_null()).unwrap_or(true);
                let mut cloaked = 0u32;
                let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
                if !IsWindowVisible(hwnd).as_bool() || tool || owned || cloaked != 0 || GetWindowTextLengthW(hwnd) == 0 {
                    return BOOL(1);
                }
            }
            if let Some(focus) = describe(hwnd)
                && !found.iter().any(|seen| seen.app.eq_ignore_ascii_case(&focus.app) && seen.title == focus.title)
                && !focus.app.eq_ignore_ascii_case("explorer.exe")
            {
                found.push(focus);
            }
            BOOL(1)
        }
        let mut found: Vec<Focus> = Vec::new();
        // SAFETY: the callback only reads windows and pushes to `found`.
        unsafe {
            let _ = EnumWindows(Some(visit), LPARAM(&mut found as *mut Vec<Focus> as isize));
        }
        found
    }

    pub fn restore(window: isize) {
        // SAFETY: a stale handle is refused by Windows; nothing else happens.
        unsafe {
            let _ = SetForegroundWindow(HWND(window as *mut _));
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{Pressed, Shortcut};
    use keycove_i18n::t;
    use futures::channel::mpsc::UnboundedSender;
    use keycove_core::apps::Focus;

    pub struct Handle;

    pub fn altgr_char(_: &str, _: bool) -> Option<char> {
        None
    }

    pub fn register(_: &Shortcut, _: UnboundedSender<Pressed>) -> Result<Handle, String> {
        Err(t("Quick search shortcuts aren’t available on this system yet.").into())
    }

    pub fn focused() -> Pressed {
        Pressed::default()
    }

    pub fn open_windows() -> Vec<Focus> {
        Vec::new()
    }

    pub fn restore(_: isize) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_and_defaults() {
        let shortcut = Shortcut::default();
        assert_eq!(shortcut.label(), "Ctrl + Alt + X");
        let other = Shortcut { ctrl: true, alt: false, shift: true, win: false, key: "K".into() };
        assert_eq!(other.label(), "Ctrl + Shift + K");
        // Without Ctrl+Alt there is no AltGr to clash with.
        assert_eq!(other.altgr_clash(), None);
    }

    #[test]
    fn reads_pressed_keys() {
        assert_eq!(Shortcut::from_keys(true, true, false, false, "x").unwrap(), Shortcut::default());
        assert_eq!(Shortcut::from_keys(true, false, true, false, "space").unwrap().label(), "Ctrl + Shift + Space");
        assert_eq!(Shortcut::from_keys(false, true, false, false, "k").unwrap().label(), "Alt + K");
        assert_eq!(Shortcut::from_keys(false, false, false, true, "7").unwrap().label(), "Win + 7");
        assert!(Shortcut::from_keys(false, false, true, false, "a").is_err(), "Shift alone");
        assert!(Shortcut::from_keys(true, false, false, false, "f5").is_err());
        assert!(Shortcut::from_keys(true, false, false, false, "ş").is_err());
    }
}
