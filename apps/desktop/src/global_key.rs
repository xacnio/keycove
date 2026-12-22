// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Global quick search shortcut and the focused window's program and title. Windows uses
//! `RegisterHotKey` (or, if the user gives Keycove priority, a keyboard hook that goes first when
//! another program holds the keys); macOS Carbon (no Accessibility permission), Linux see `global_key/linux.rs`.

use keycove_i18n::t;
use futures::channel::mpsc::UnboundedSender;
use keycove_core::apps::Focus;
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Command on macOS, Super on Linux.
    #[serde(default)]
    pub win: bool,
    /// "Space", or a letter or digit: "A", "7".
    pub key: String,
}

impl Default for Shortcut {
    fn default() -> Self {
        Self { ctrl: true, alt: true, shift: false, win: false, key: "A".into() }
    }
}

impl Shortcut {
    /// Pre-Ctrl+Alt+A default, migrated by `store::move_old_shortcut`.
    pub fn old_default() -> Self {
        Self { key: "X".into(), ..Self::default() }
    }

    /// Needs Ctrl, Alt or Win: Shift alone would steal capitals. `key` is GPUI's key name.
    pub fn from_keys(ctrl: bool, alt: bool, shift: bool, win: bool, key: &str) -> Result<Self, &'static str> {
        let key = match key {
            "space" => "Space".to_owned(),
            key if key.len() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric()) => key.to_ascii_uppercase(),
            _ => return Err(t("Choose Space, a letter (A–Z), or a number.")),
        };
        // macOS: Option (with or without Shift) types a character in every app.
        if cfg!(target_os = "macos") && !(ctrl || win) {
            return Err(t("Also hold down Control or Command. Option alone types special characters."));
        }
        if !(ctrl || alt || win) {
            if cfg!(target_os = "linux") {
                return Err(t("Also hold down Ctrl, Alt, or Super."));
            }
            return Err(t("Also hold down Ctrl, Alt, or the Windows key."));
        }
        Ok(Self { ctrl, alt, shift, win, key })
    }

    /// Key cap labels. macOS uses its own names and order (Control, Option, Shift, Command).
    pub fn parts(&self) -> Vec<&str> {
        let mut parts = Vec::new();
        let names = if cfg!(target_os = "macos") {
            [(self.ctrl, "Control"), (self.alt, "Option"), (self.shift, "Shift"), (self.win, "Command")]
        } else {
            [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift"), (self.win, if cfg!(target_os = "linux") { "Super" } else { "Win" })]
        };
        for (on, name) in names {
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

    /// Ctrl+Alt is AltGr on Windows: the character this would take over on an installed layout
    /// (Turkish Q: AltGr+Q is @).
    pub fn altgr_clash(&self) -> Option<char> {
        (self.ctrl && self.alt && !self.win).then(|| imp::altgr_char(&self.key, self.shift)).flatten()
    }
}

/// `window` gets the focus back after copying so the user can paste right away.
#[derive(Debug, Clone, Default)]
pub struct Pressed {
    pub focus: Option<Focus>,
    pub window: isize,
    /// Logical origin of that window's display, to open quick search there.
    pub monitor: Option<(f32, f32)>,
}

/// Set once at start.
static SENDER: OnceLock<UnboundedSender<Pressed>> = OnceLock::new();
static RUNNING: Mutex<Option<imp::Handle>> = Mutex::new(None);

pub fn connect(sender: UnboundedSender<Pressed>) {
    let _ = SENDER.set(sender);
}

/// Why the last `apply` failed, for Settings: at startup nothing else shows it.
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

/// Replaces the previous one; `None` turns it off. Errors say why (e.g. another program holds it).
pub fn apply(shortcut: Option<&Shortcut>) -> Result<(), String> {
    let mut running = RUNNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // Free the keys before registering the new ones.
    running.take();
    set_taken(false);
    let result = match (shortcut, SENDER.get()) {
        (Some(shortcut), Some(sender)) => imp::register(shortcut, sender.clone()).map(|handle| *running = Some(handle)),
        _ => Ok(()),
    };
    *LAST_ERROR.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = result.as_ref().err().cloned();
    result
}

pub fn last_error() -> Option<String> {
    LAST_ERROR.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
}

/// Windows: when another program holds the keys, take them anyway (a keyboard hook that goes
/// first). Off by default: the other program's shortcut then stops working while Keycove runs.
static PRIORITY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Windows: the last registration found the keys held by another program.
static TAKEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_priority(on: bool) {
    PRIORITY.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn priority() -> bool {
    PRIORITY.load(std::sync::atomic::Ordering::Relaxed)
}

/// Another program holds the shortcut (whether or not Keycove took priority over it).
pub fn taken() -> bool {
    TAKEN.load(std::sync::atomic::Ordering::Relaxed)
}

fn set_taken(on: bool) {
    TAKEN.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// One per program and title, for linking a login.
pub fn open_windows() -> Vec<Focus> {
    imp::open_windows()
}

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
        GetAsyncKeyState, GetKeyboardLayoutList, HKL, HOT_KEY_MODIFIERS, MAPVK_VK_TO_VSC, MOD_ALT, MOD_CONTROL,
        MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, MapVirtualKeyExW, RegisterHotKey, ToUnicodeEx, UnregisterHotKey, VK_CONTROL,
        VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::Foundation::{HINSTANCE, LRESULT};
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, EnumChildWindows, EnumWindows, GA_ROOTOWNER, GW_OWNER, GWL_EXSTYLE, GetAncestor,
        GetClassNameW, GetForegroundWindow, GetMessageW, GetWindow, GetWindowLongW, GetWindowTextLengthW,
        GetWindowTextW, GetWindowThreadProcessId, HHOOK, HC_ACTION, IsWindowVisible, KBDLLHOOKSTRUCT, LLKHF_INJECTED,
        MSG, PostThreadMessageW, SetForegroundWindow, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL,
        WM_HOTKEY, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP, WS_EX_TOOLWINDOW,
    };
    use windows::core::PWSTR;

    const ID: i32 = 0x4b43;

    /// What the keyboard hook looks for, on the thread that installed it.
    struct Watch {
        key: u32,
        modifiers: HOT_KEY_MODIFIERS,
        sender: UnboundedSender<Pressed>,
        /// Held down: one press until the key comes up, like MOD_NOREPEAT.
        held: bool,
    }

    thread_local! {
        static WATCH: std::cell::RefCell<Option<Watch>> = const { std::cell::RefCell::new(None) };
    }

    fn down(key: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) -> bool {
        // SAFETY: a read-only query.
        unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
    }

    /// Runs before other programs' hot keys. Swallows the shortcut so that only Keycove acts on it;
    /// lets everything else, and keys Keycove types itself, through.
    unsafe extern "system" fn keyboard(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            // SAFETY: for HC_ACTION, lparam points to the event's KBDLLHOOKSTRUCT.
            let event = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let message = wparam.0 as u32;
            let pressed = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
            let released = message == WM_KEYUP || message == WM_SYSKEYUP;
            let injected = event.flags.0 & LLKHF_INJECTED.0 != 0;
            let swallow = WATCH.with_borrow_mut(|watch| {
                let Some(watch) = watch.as_mut() else { return false };
                if event.vkCode != watch.key || injected {
                    return false;
                }
                if released {
                    let was = watch.held;
                    watch.held = false;
                    return was;
                }
                if !pressed {
                    return false;
                }
                let wanted = |flag: HOT_KEY_MODIFIERS| watch.modifiers.0 & flag.0 != 0;
                let exact = down(VK_CONTROL) == wanted(MOD_CONTROL)
                    && down(VK_MENU) == wanted(MOD_ALT)
                    && down(VK_SHIFT) == wanted(MOD_SHIFT)
                    && (down(VK_LWIN) || down(VK_RWIN)) == wanted(MOD_WIN);
                if !exact {
                    return false;
                }
                if !watch.held {
                    watch.held = true;
                    let _ = watch.sender.unbounded_send(focused());
                }
                true
            });
            if swallow {
                return LRESULT(1);
            }
        }
        // SAFETY: passes the event on unchanged.
        unsafe { CallNextHookEx(HHOOK::default(), code, wparam, lparam) }
    }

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

    /// Across all installed keyboard layouts.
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
            // SAFETY: plain lookups; flag 4 keeps the keyboard's dead-key state.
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

    /// The registration belongs to the thread that made it, which then waits for presses.
    fn listen(modifiers: HOT_KEY_MODIFIERS, key: u32, sender: UnboundedSender<Pressed>, ready: std::sync::mpsc::Sender<Result<u32, String>>) {
        // SAFETY: the registration and the message loop stay on this thread; it is undone before
        // the thread ends.
        unsafe {
            let mut hook = None;
            if RegisterHotKey(None, ID, modifiers, key).is_err() {
                super::set_taken(true);
                if !super::priority() {
                    let _ = ready.send(Err(t("Another program uses this shortcut. Choose a different key.").into()));
                    return;
                }
                // Priority asked for: go first with a keyboard hook instead.
                WATCH.set(Some(Watch { key, modifiers, sender: sender.clone(), held: false }));
                let module = GetModuleHandleW(None).map(|module| HINSTANCE(module.0)).unwrap_or_default();
                match SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), module, 0) {
                    Ok(installed) => hook = Some(installed),
                    Err(_) => {
                        let _ = ready.send(Err(t("Another program uses this shortcut. Choose a different key.").into()));
                        return;
                    }
                }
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
            match hook {
                Some(hook) => {
                    let _ = UnhookWindowsHookEx(hook);
                    WATCH.set(None);
                }
                None => {
                    let _ = UnregisterHotKey(None, ID);
                }
            }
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

    /// "chrome.exe".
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

    /// GPUI logical pixels: physical divided by that display's scale.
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
        // SAFETY: Windows refuses a stale handle; nothing else happens.
        unsafe {
            let _ = SetForegroundWindow(HWND(window as *mut _));
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{Pressed, Shortcut};
    use futures::channel::mpsc::UnboundedSender;
    use keycove_core::apps::{Focus, Platform};
    use keycove_i18n::t;
    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};
    use std::ffi::{CStr, c_void};

    type OSStatus = i32;
    type EventTargetRef = *mut c_void;
    type EventHandlerRef = *mut c_void;
    type EventHotKeyRef = *mut c_void;
    type EventHandler = extern "C" fn(call: *mut c_void, event: *mut c_void, data: *mut c_void) -> OSStatus;

    #[repr(C)]
    struct EventHotKeyID {
        signature: u32,
        id: u32,
    }

    #[repr(C)]
    struct EventTypeSpec {
        class: u32,
        kind: u32,
    }

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn GetApplicationEventTarget() -> EventTargetRef;
        fn InstallEventHandler(
            target: EventTargetRef,
            handler: EventHandler,
            count: usize,
            types: *const EventTypeSpec,
            data: *mut c_void,
            out: *mut EventHandlerRef,
        ) -> OSStatus;
        fn RemoveEventHandler(handler: EventHandlerRef) -> OSStatus;
        fn RegisterEventHotKey(
            key: u32,
            modifiers: u32,
            id: EventHotKeyID,
            target: EventTargetRef,
            options: u32,
            out: *mut EventHotKeyRef,
        ) -> OSStatus;
        fn UnregisterEventHotKey(hotkey: EventHotKeyRef) -> OSStatus;
    }

    /// 'keyb' and kEventHotKeyPressed.
    const KEYBOARD_EVENTS: u32 = u32::from_be_bytes(*b"keyb");
    const HOT_KEY_PRESSED: u32 = 5;
    /// Carbon's cmdKey, shiftKey, optionKey and controlKey.
    const COMMAND: u32 = 1 << 8;
    const SHIFT: u32 = 1 << 9;
    const OPTION: u32 = 1 << 11;
    const CONTROL: u32 = 1 << 12;
    /// eventHotKeyExistsErr: another app registered the same keys.
    const TAKEN: OSStatus = -9878;

    /// Undone on drop. Made and dropped on the main thread, where Carbon delivers presses.
    pub struct Handle {
        hotkey: EventHotKeyRef,
        handler: EventHandlerRef,
        sender: *mut UnboundedSender<Pressed>,
    }

    // SAFETY: the pointers are only used on the main thread (`apply` runs there); the mutex
    // only moves the handle.
    unsafe impl Send for Handle {}

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: both were made by `register` and are undone once; the handler is gone before
            // the sender it reads is freed.
            unsafe {
                if !self.hotkey.is_null() {
                    UnregisterEventHotKey(self.hotkey);
                }
                if !self.handler.is_null() {
                    RemoveEventHandler(self.handler);
                }
                drop(Box::from_raw(self.sender));
            }
        }
    }

    /// kVK_ANSI_* and kVK_Space.
    fn virtual_key(key: &str) -> Option<u32> {
        let code = match key {
            "Space" => 0x31,
            "A" => 0x00, "S" => 0x01, "D" => 0x02, "F" => 0x03, "H" => 0x04, "G" => 0x05, "Z" => 0x06,
            "X" => 0x07, "C" => 0x08, "V" => 0x09, "B" => 0x0B, "Q" => 0x0C, "W" => 0x0D, "E" => 0x0E,
            "R" => 0x0F, "Y" => 0x10, "T" => 0x11, "O" => 0x1F, "U" => 0x20, "I" => 0x22, "P" => 0x23,
            "L" => 0x25, "J" => 0x26, "K" => 0x28, "N" => 0x2D, "M" => 0x2E,
            "1" => 0x12, "2" => 0x13, "3" => 0x14, "4" => 0x15, "6" => 0x16, "5" => 0x17, "9" => 0x19,
            "7" => 0x1A, "8" => 0x1C, "0" => 0x1D,
            _ => return None,
        };
        Some(code)
    }

    /// Option replaces AltGr on macOS and the shortcut always has Control or Command: no clash.
    pub fn altgr_char(_: &str, _: bool) -> Option<char> {
        None
    }

    extern "C" fn pressed(_: *mut c_void, _: *mut c_void, data: *mut c_void) -> OSStatus {
        // SAFETY: `data` is the handle's sender, freed only after this handler is removed.
        let sender = unsafe { &*(data as *const UnboundedSender<Pressed>) };
        // Read now, before Keycove's own window takes the front.
        let _ = sender.unbounded_send(focused());
        0
    }

    pub fn register(shortcut: &Shortcut, sender: UnboundedSender<Pressed>) -> Result<Handle, String> {
        let key = virtual_key(&shortcut.key).ok_or(t("This key can’t be used."))?;
        let mut modifiers = 0;
        for (on, flag) in [(shortcut.ctrl, CONTROL), (shortcut.alt, OPTION), (shortcut.shift, SHIFT), (shortcut.win, COMMAND)] {
            if on {
                modifiers |= flag;
            }
        }
        if modifiers == 0 {
            return Err(t("At least one modifier key is required.").into());
        }
        let mut handle = Handle { hotkey: std::ptr::null_mut(), handler: std::ptr::null_mut(), sender: Box::into_raw(Box::new(sender)) };
        let types = [EventTypeSpec { class: KEYBOARD_EVENTS, kind: HOT_KEY_PRESSED }];
        // SAFETY: called on the main thread; the handler and its sender live in `handle`, which
        // undoes them in this order on drop (also after a partial failure).
        unsafe {
            let target = GetApplicationEventTarget();
            let status = InstallEventHandler(target, pressed, types.len(), types.as_ptr(), handle.sender.cast(), &mut handle.handler);
            if status != 0 {
                return Err(format!("InstallEventHandler: {status}"));
            }
            let id = EventHotKeyID { signature: u32::from_be_bytes(*b"KcQs"), id: 1 };
            let status = RegisterEventHotKey(key, modifiers, id, target, 0, &mut handle.hotkey);
            if status != 0 {
                handle.hotkey = std::ptr::null_mut();
                return Err(if status == TAKEN {
                    t("Another program uses this shortcut. Choose a different key.").into()
                } else {
                    format!("RegisterEventHotKey: {status}")
                });
            }
        }
        Ok(handle)
    }

    /// nil gives an empty string.
    unsafe fn string(text: *mut Object) -> String {
        if text.is_null() {
            return String::new();
        }
        // SAFETY: UTF8String lives as long as the string, which outlives this copy.
        unsafe {
            let bytes: *const std::ffi::c_char = msg_send![text, UTF8String];
            if bytes.is_null() { String::new() } else { CStr::from_ptr(bytes).to_string_lossy().into_owned() }
        }
    }

    fn own_pid() -> i32 {
        std::process::id() as i32
    }

    /// Bundle id (or name) and, for non-browsers, the name as title. Browser page titles need
    /// Screen Recording, see `window_title`.
    unsafe fn describe(app: *mut Object) -> Option<(Focus, i32)> {
        if app.is_null() {
            return None;
        }
        // SAFETY: plain property reads on an NSRunningApplication.
        unsafe {
            let pid: i32 = msg_send![app, processIdentifier];
            if pid <= 0 || pid == own_pid() {
                return None;
            }
            let name = string(msg_send![app, localizedName]);
            let bundle = string(msg_send![app, bundleIdentifier]);
            let id = if bundle.is_empty() { name.clone() } else { bundle };
            if id.is_empty() {
                return None;
            }
            let mut focus = Focus { platform: Platform::Macos, app: id, title: String::new(), class: String::new() };
            if !focus.is_browser() {
                focus.title = name;
            }
            Some((focus, pid))
        }
    }

    /// Only available with the Screen Recording permission; nothing is requested here.
    fn window_title(pid: i32) -> Option<String> {
        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> *mut Object;
        }
        // kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements
        const ON_SCREEN: u32 = 1 | 16;
        // SAFETY: the array is owned here and released; its dictionaries are read only. CFArray and
        // CFDictionary are toll-free bridged to NSArray and NSDictionary.
        unsafe {
            let windows = CGWindowListCopyWindowInfo(ON_SCREEN, 0);
            if windows.is_null() {
                return None;
            }
            let key = |name: &CStr| -> *mut Object { msg_send![class!(NSString), stringWithUTF8String: name.as_ptr()] };
            let (owner, layer, title) = (key(c"kCGWindowOwnerPID"), key(c"kCGWindowLayer"), key(c"kCGWindowName"));
            let count: usize = msg_send![windows, count];
            let mut found = None;
            for index in 0..count {
                let info: *mut Object = msg_send![windows, objectAtIndex: index];
                let owner: *mut Object = msg_send![info, objectForKey: owner];
                let layer: *mut Object = msg_send![info, objectForKey: layer];
                if owner.is_null() || layer.is_null() {
                    continue;
                }
                let (owner, layer): (i32, i32) = (msg_send![owner, intValue], msg_send![layer, intValue]);
                if owner != pid || layer != 0 {
                    continue;
                }
                // Listed front to back.
                let name: *mut Object = msg_send![info, objectForKey: title];
                found = Some(string(name)).filter(|name| !name.is_empty());
                break;
            }
            let () = msg_send![windows, release];
            found
        }
    }

    pub fn focused() -> Pressed {
        // SAFETY: NSWorkspace reads; the frontmost app is retained by the workspace.
        let described = unsafe {
            let workspace: *mut Object = msg_send![class!(NSWorkspace), sharedWorkspace];
            describe(msg_send![workspace, frontmostApplication])
        };
        let Some((mut focus, pid)) = described else {
            return Pressed::default();
        };
        if let Some(title) = window_title(pid) {
            focus.title = title;
        }
        Pressed { focus: Some(focus), window: pid as isize, monitor: None }
    }

    /// One per regular (Dock) app, Keycove excluded.
    pub fn open_windows() -> Vec<Focus> {
        let mut found: Vec<Focus> = Vec::new();
        // SAFETY: NSWorkspace reads on autoreleased objects, used within this call.
        unsafe {
            let workspace: *mut Object = msg_send![class!(NSWorkspace), sharedWorkspace];
            let apps: *mut Object = msg_send![workspace, runningApplications];
            if apps.is_null() {
                return found;
            }
            let count: usize = msg_send![apps, count];
            for index in 0..count {
                let app: *mut Object = msg_send![apps, objectAtIndex: index];
                // NSApplicationActivationPolicyRegular
                let policy: isize = msg_send![app, activationPolicy];
                if policy != 0 {
                    continue;
                }
                if let Some((focus, _)) = describe(app)
                    && focus.app != "com.apple.finder"
                    && !found.iter().any(|seen| seen.app.eq_ignore_ascii_case(&focus.app))
                {
                    found.push(focus);
                }
            }
        }
        found
    }

    /// `window` is a process id here.
    pub fn restore(window: isize) {
        let Ok(pid) = i32::try_from(window) else {
            return;
        };
        if pid <= 0 || pid == own_pid() {
            return;
        }
        // SAFETY: a lookup that gives nil for an app that has quit; activating is a request.
        unsafe {
            let app: *mut Object = msg_send![class!(NSRunningApplication), runningApplicationWithProcessIdentifier: pid];
            if !app.is_null() {
                // NSApplicationActivateIgnoringOtherApps. macOS 14+ ignores the flag but lets the
                // app come forward because Keycove yields to it.
                let _: objc::runtime::BOOL = msg_send![app, activateWithOptions: 2usize];
            }
        }
    }
}

/// Linux: desktop portal on Wayland, key grab on X11.
#[cfg(target_os = "linux")]
#[path = "global_key/linux.rs"]
pub mod linux;
#[cfg(target_os = "linux")]
use linux as imp;

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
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
    #[cfg(not(target_os = "macos"))]
    fn labels_and_defaults() {
        let shortcut = Shortcut::default();
        assert_eq!(shortcut.label(), "Ctrl + Alt + A");
        assert_eq!(Shortcut::old_default().label(), "Ctrl + Alt + X");
        let other = Shortcut { ctrl: true, alt: false, shift: true, win: false, key: "K".into() };
        assert_eq!(other.label(), "Ctrl + Shift + K");
        assert_eq!(other.altgr_clash(), None);
    }

    #[test]
    #[cfg(not(target_os = "macos"))]
    fn reads_pressed_keys() {
        assert_eq!(Shortcut::from_keys(true, true, false, false, "a").unwrap(), Shortcut::default());
        assert_eq!(Shortcut::from_keys(true, false, true, false, "space").unwrap().label(), "Ctrl + Shift + Space");
        assert_eq!(Shortcut::from_keys(false, true, false, false, "k").unwrap().label(), "Alt + K");
        let super_key = if cfg!(target_os = "linux") { "Super + 7" } else { "Win + 7" };
        assert_eq!(Shortcut::from_keys(false, false, false, true, "7").unwrap().label(), super_key);
        assert!(Shortcut::from_keys(false, false, true, false, "a").is_err(), "Shift alone");
        assert!(Shortcut::from_keys(true, false, false, false, "f5").is_err());
        assert!(Shortcut::from_keys(true, false, false, false, "ş").is_err());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn mac_names_and_option() {
        assert_eq!(Shortcut::default().label(), "Control + Option + A");
        assert_eq!(Shortcut::from_keys(false, false, true, true, "space").unwrap().label(), "Shift + Command + Space");
        assert!(Shortcut::from_keys(false, true, false, false, "k").is_err(), "Option alone types a character");
        assert!(Shortcut::from_keys(false, true, true, false, "k").is_err(), "Option + Shift too");
        assert!(Shortcut::from_keys(true, true, false, false, "x").is_ok());
        assert_eq!(imp::open_windows().iter().filter(|focus| focus.app.is_empty()).count(), 0);
    }
}
