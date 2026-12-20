//! Operating-system calls GPUI does not offer: window backdrop and capture exclusion, crash-dump
//! opt-out, DPAPI for the device-held Secret Key, and a clipboard that keeps secrets out of
//! clipboard history.

use keycove_i18n::{t, tr};
use gpui::Window;

#[cfg(windows)]
fn hwnd(window: &Window) -> Option<windows::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => {
            Some(windows::Win32::Foundation::HWND(handle.hwnd.get() as *mut _))
        }
        _ => None,
    }
}

/// macOS: the NSWindow behind a GPUI window.
#[cfg(target_os = "macos")]
fn ns_window(window: &Window) -> Option<*mut objc::runtime::Object> {
    use objc::runtime::Object;
    use objc::{msg_send, sel, sel_impl};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw() else {
        return None;
    };
    // SAFETY: the view is this window's live NSView; asking for its window has no effect.
    let ns_window: *mut Object = unsafe { msg_send![handle.ns_view.as_ptr().cast::<Object>(), window] };
    (!ns_window.is_null()).then_some(ns_window)
}

/// Dark window frame, and on Windows 11 a border in the app's line colour instead of the accent
/// colour Windows would pick.
pub fn dark_frame(window: &Window) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window) {
        use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
        let dark = i32::from(!crate::theme::is_light());
        // COLORREF is 0x00BBGGRR.
        let line = crate::theme::paint(crate::theme::LINE);
        let border = ((line & 0xff) << 16) | (line & 0xff00) | ((line >> 16) & 0xff);
        // SAFETY: the values outlive the calls; the window belongs to this thread. Older Windows
        // ignores the border attribute.
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                std::ptr::from_ref(&dark).cast(),
                size_of_val(&dark) as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                std::ptr::from_ref(&border).cast(),
                size_of_val(&border) as u32,
            );
        }
    }
    let _ = window;
}

/// No frame of the system's at all: no border, no rounded corners clipping the window and no
/// shadow, on Windows 11. For a window that draws its own shape on a see-through background.
pub fn bare_frame(window: &Window) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window) {
        use windows::Win32::Graphics::Dwm::{
            DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE,
            DWMWCP_DONOTROUND, DwmSetWindowAttribute,
        };
        let policy = DWMNCRP_DISABLED;
        let corners = DWMWCP_DONOTROUND;
        let border = DWMWA_COLOR_NONE;
        // SAFETY: the values outlive the calls; the window belongs to this thread. Older Windows
        // ignores what it does not know.
        unsafe {
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_NCRENDERING_POLICY, std::ptr::from_ref(&policy).cast(), size_of_val(&policy) as u32);
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, std::ptr::from_ref(&corners).cast(), size_of_val(&corners) as u32);
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, std::ptr::from_ref(&border).cast(), size_of_val(&border) as u32);
        }
    }
    let _ = window;
}

/// Lets Windows 11 frost what is behind the window (Acrylic), when "Transparency effects" are on.
/// Returns whether it did.
pub fn frost(window: &Window) -> bool {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window).filter(|_| transparency_enabled()) {
        use windows::Win32::Graphics::Dwm::{
            DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
        };
        use windows::Win32::UI::Controls::MARGINS;
        let backdrop = DWMSBT_TRANSIENTWINDOW;
        let everywhere = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        // SAFETY: the values outlive the calls; the window belongs to this thread. Windows 10 has
        // no system backdrop and says so.
        return unsafe {
            DwmExtendFrameIntoClientArea(hwnd, &everywhere).is_ok()
                && DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    std::ptr::from_ref(&backdrop).cast(),
                    size_of_val(&backdrop) as u32,
                )
                .is_ok()
        };
    }
    let _ = window;
    false
}

#[cfg(windows)]
fn transparency_enabled() -> bool {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::w;
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: buffer and size describe the same DWORD.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            None,
            Some(std::ptr::from_mut(&mut value).cast()),
            Some(&mut size),
        )
    };
    status.is_ok() && value != 0
}

/// Screenshots, screen recordings and screen sharing see a black window, unless the person turned
/// the protection off for now (`capture::allowed`). Called as each window opens and again on
/// every window when the choice changes or runs out.
pub fn apply_capture_protection(window: &Window) {
    // Demo runs are for looking at (and screenshotting) the interface, unless
    // `KEYCOVE_DEMO_PROTECT` asks to see the protection itself.
    #[cfg(debug_assertions)]
    if crate::demo::enabled() && std::env::var_os("KEYCOVE_DEMO_PROTECT").is_none() {
        return;
    }
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window) {
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
        };
        let affinity = if crate::capture::allowed() { WDA_NONE } else { WDA_EXCLUDEFROMCAPTURE };
        // SAFETY: the window belongs to this thread.
        unsafe {
            let _ = SetWindowDisplayAffinity(hwnd, affinity);
        }
    }
    let _ = window;
}

/// macOS: hides the system's window buttons (the traffic lights) of a small window that draws
/// its own close button, so they do not sit over its header. Elsewhere there are none to hide.
pub fn hide_window_buttons(window: &Window) {
    #[cfg(target_os = "macos")]
    if let Some(ns_window) = ns_window(window) {
        use objc::runtime::{Object, YES};
        use objc::{msg_send, sel, sel_impl};
        // SAFETY: AppKit calls on the main thread; the standard buttons (close, minimise, zoom)
        // belong to this window.
        unsafe {
            for kind in 0u64..3 {
                let button: *mut Object = msg_send![ns_window, standardWindowButton: kind];
                if !button.is_null() {
                    let () = msg_send![button, setHidden: YES];
                }
            }
        }
    }
    let _ = window;
}

/// Keeps the window above other programs' windows, the browser included.
pub fn keep_on_top(window: &Window) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window) {
        use windows::Win32::UI::WindowsAndMessaging::{
            HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
        };
        // SAFETY: the window belongs to this thread; only its z-order changes.
        unsafe {
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
    let _ = window;
}

/// Where a window should go, in physical pixels: see [`place`].
pub struct Placement {
    #[cfg(windows)]
    hwnd: windows::Win32::Foundation::HWND,
    #[cfg(target_os = "macos")]
    ns_window: *mut objc::runtime::Object,
    rect: [i32; 4],
}

/// Where a pop-up window opens: the logical bounds to open it with (GPUI's, on the display it
/// belongs on) and, on Windows, the physical rectangle worked out from that display's own work
/// area and scale, which [`placement`] then takes as it is.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub bounds: gpui::Bounds<gpui::Pixels>,
    pub physical: Option<[i32; 4]>,
}

/// Where a window `size` big (logical pixels) goes on `display`: in its work area (the screen
/// without the taskbar, the Dock or the menu bar), `margin` logical pixels in from its edges,
/// `anchor` of the way across and down the room left over (0, ½ or 1 each: left or top, middle,
/// right or bottom).
///
/// Windows: the monitor's work area in physical pixels, at that monitor's own scale, with room
/// kept for auto-hidden taskbars. macOS: the screen's visible frame. Elsewhere: the display's
/// bounds.
pub fn spot_on(display: &dyn gpui::PlatformDisplay, size: gpui::Size<gpui::Pixels>, anchor: (f32, f32), margin: f32) -> Spot {
    let logical = [f32::from(size.width), f32::from(size.height)];
    let to_bounds = |[x, y, width, height]: [f32; 4]| gpui::Bounds::new(gpui::point(gpui::px(x), gpui::px(y)), gpui::size(gpui::px(width), gpui::px(height)));
    #[cfg(windows)]
    if let Some((work, scale)) = work_area(display.bounds()) {
        let rect = spot(work.map(|value| value as f32), scale, logical, anchor, margin);
        return Spot { bounds: to_bounds(rect.map(|value| value / scale)), physical: Some(rect.map(|value| value.round() as i32)) };
    }
    #[cfg(target_os = "macos")]
    let area = visible_frame(display);
    #[cfg(not(target_os = "macos"))]
    let area: Option<[f32; 4]> = None;
    let area = area.unwrap_or_else(|| {
        let bounds = display.bounds();
        [bounds.origin.x, bounds.origin.y, bounds.size.width, bounds.size.height].map(f32::from)
    });
    Spot { bounds: to_bounds(spot(area, 1., logical, anchor, margin)), physical: None }
}

/// The rectangle (x, y, width, height) for a window `size` logical pixels big in `area`, whose
/// units are `scale` to the logical pixel (physical pixels on Windows). `margin` and `anchor` are
/// [`spot_on`]'s. A window with no room for the margins keeps what room there is on both sides;
/// one bigger than the area keeps to its top-left corner.
fn spot(area: [f32; 4], scale: f32, size: [f32; 2], anchor: (f32, f32), margin: f32) -> [f32; 4] {
    let [x, y, width, height] = area;
    let (window_width, window_height) = (size[0] * scale, size[1] * scale);
    let along = |start: f32, room: f32, length: f32, at: f32| {
        let spare = (room - length).max(0.);
        let margin = (margin * scale).min(spare / 2.);
        start + margin + (spare - 2. * margin) * at.clamp(0., 1.)
    };
    [along(x, width, window_width, anchor.0), along(y, height, window_height, anchor.1), window_width, window_height]
}

/// The work area (left, top, width, height in physical pixels) and scale of the monitor GPUI
/// places at `display`: the one whose top-left corner, divided by its own scale, is that
/// display's origin.
#[cfg(windows)]
fn work_area(display: gpui::Bounds<gpui::Pixels>) -> Option<([i32; 4], f32)> {
    use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the vector below, alive for the whole enumeration.
        unsafe { (*(data.0 as *mut Vec<HMONITOR>)).push(monitor) };
        BOOL(1)
    }
    let mut monitors: Vec<HMONITOR> = Vec::new();
    // SAFETY: the callback only pushes onto `monitors`, which outlives the call.
    unsafe {
        let _ = EnumDisplayMonitors(HDC::default(), None, Some(collect), LPARAM(&mut monitors as *mut Vec<HMONITOR> as isize));
    }
    let (x, y) = (f32::from(display.origin.x), f32::from(display.origin.y));
    monitors.into_iter().find_map(|monitor| {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
        // SAFETY: plain queries; the struct is sized as Windows expects.
        unsafe {
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return None;
            }
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        }
        let scale = dpi_x.max(1) as f32 / 96.;
        let full = info.rcMonitor;
        let here = (full.left as f32 / scale - x).abs() < 2. && (full.top as f32 / scale - y).abs() < 2.;
        here.then(|| {
            let mut work = [info.rcWork.left, info.rcWork.top, info.rcWork.right, info.rcWork.bottom];
            for (edge, thickness) in hidden_taskbars(full) {
                work = keep_clear([full.left, full.top, full.right, full.bottom], work, edge, thickness);
            }
            ([work[0], work[1], work[2] - work[0], work[3] - work[1]], scale)
        })
    })
}

/// A screen edge, as Windows numbers them for taskbars (`ABE_LEFT`…`ABE_BOTTOM`).
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edge {
    Left,
    Top,
    Right,
    Bottom,
}

/// The auto-hidden taskbars on `monitor`'s edges and how thick each is (physical pixels). Hidden,
/// a taskbar leaves the work area whole, yet it slides out over whatever is at its edge.
#[cfg(windows)]
fn hidden_taskbars(monitor: windows::Win32::Foundation::RECT) -> Vec<(Edge, i32)> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::Shell::{ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, APPBARDATA, SHAppBarMessage};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let mut found = Vec::new();
    for (edge, code) in [(Edge::Left, ABE_LEFT), (Edge::Top, ABE_TOP), (Edge::Right, ABE_RIGHT), (Edge::Bottom, ABE_BOTTOM)] {
        let mut data = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, uEdge: code, rc: monitor, ..Default::default() };
        let mut bar = RECT::default();
        // SAFETY: plain queries; the struct is sized as Windows expects.
        let shown = unsafe {
            let handle = SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut data);
            handle != 0 && GetWindowRect(HWND(handle as *mut _), &mut bar).is_ok()
        };
        if shown {
            let thickness = match edge {
                Edge::Left | Edge::Right => bar.right - bar.left,
                Edge::Top | Edge::Bottom => bar.bottom - bar.top,
            };
            found.push((edge, thickness));
        }
    }
    found
}

/// `work` (left, top, right, bottom) with `thickness` kept free along `edge` of `monitor`, as far
/// as the work area does not already leave it. A thickness that is none (or half the screen or
/// more, which no taskbar is) changes nothing.
#[cfg(any(windows, test))]
fn keep_clear(monitor: [i32; 4], mut work: [i32; 4], edge: Edge, thickness: i32) -> [i32; 4] {
    let [left, top, right, bottom] = monitor;
    let across = match edge {
        Edge::Left | Edge::Right => right - left,
        Edge::Top | Edge::Bottom => bottom - top,
    };
    if thickness <= 0 || thickness * 2 >= across {
        return work;
    }
    match edge {
        Edge::Left => work[0] = work[0].max(left + thickness),
        Edge::Top => work[1] = work[1].max(top + thickness),
        Edge::Right => work[2] = work[2].min(right - thickness),
        Edge::Bottom => work[3] = work[3].min(bottom - thickness),
    }
    work
}

/// macOS: the visible frame of the screen behind `display` (without the menu bar and the Dock),
/// as x, y, width, height from the screen's top-left corner: how GPUI places a window on it.
#[cfg(target_os = "macos")]
fn visible_frame(display: &dyn gpui::PlatformDisplay) -> Option<[f32; 4]> {
    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    }
    let wanted = u32::from(display.id());
    // SAFETY: AppKit queries on the main thread; every object is the screens' own.
    unsafe {
        let screens: *mut Object = msg_send![class!(NSScreen), screens];
        let count: usize = msg_send![screens, count];
        let key: *mut Object = msg_send![class!(NSString), stringWithUTF8String: c"NSScreenNumber".as_ptr()];
        for index in 0..count {
            let screen: *mut Object = msg_send![screens, objectAtIndex: index];
            let description: *mut Object = msg_send![screen, deviceDescription];
            let number: *mut Object = msg_send![description, objectForKey: key];
            if number.is_null() {
                continue;
            }
            let id: u32 = msg_send![number, unsignedIntValue];
            if id != wanted {
                continue;
            }
            let frame: Rect = msg_send![screen, frame];
            let visible: Rect = msg_send![screen, visibleFrame];
            // AppKit counts up from the bottom; GPUI places windows from the screen's top.
            let top = (frame.y + frame.height) - (visible.y + visible.height);
            return Some([(visible.x - frame.x) as f32, top as f32, visible.width as f32, visible.height as f32]);
        }
    }
    None
}

/// Works out the physical position and size for `spot`: its physical rectangle when it has one,
/// else its logical bounds at the window's scale. GPUI opens pop-up windows at the system's
/// default size on Windows, so they are placed by hand.
pub fn placement(window: &Window, spot: Spot) -> Option<Placement> {
    let scale = window.scale_factor();
    let physical = |value: gpui::Pixels| (f32::from(value) * scale).round() as i32;
    let bounds = spot.bounds;
    let rect = spot.physical.unwrap_or_else(|| [physical(bounds.origin.x), physical(bounds.origin.y), physical(bounds.size.width), physical(bounds.size.height)]);
    #[cfg(windows)]
    return hwnd(window).map(|hwnd| Placement { hwnd, rect });
    #[cfg(target_os = "macos")]
    return ns_window(window).map(|ns_window| Placement { ns_window, rect });
    #[cfg(all(unix, not(target_os = "macos")))]
    return Some(Placement { rect });
}

/// Moves, sizes and shows the window, taking the focus when `activate` is set. Call it outside
/// any update of the app, or GPUI misses the new size.
pub fn place(placement: Placement, activate: bool) {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SetForegroundWindow, SetWindowPos,
        };
        let [x, y, width, height] = placement.rect;
        let mut flags = SWP_NOZORDER | SWP_SHOWWINDOW;
        if !activate {
            flags |= SWP_NOACTIVATE;
        }
        // SAFETY: the window belongs to this thread; it moves, shows and may take the focus.
        unsafe {
            let _ = SetWindowPos(placement.hwnd, None, x, y, width, height, flags);
            // Moved onto a display with another scale, Windows resized it for that scale
            // (WM_DPICHANGED), on top of a rectangle already worked out for it: put it back.
            let mut now = windows::Win32::Foundation::RECT::default();
            if windows::Win32::UI::WindowsAndMessaging::GetWindowRect(placement.hwnd, &mut now).is_ok()
                && [now.left, now.top, now.right - now.left, now.bottom - now.top] != placement.rect
            {
                let _ = SetWindowPos(placement.hwnd, None, x, y, width, height, flags);
            }
            if activate {
                let _ = SetForegroundWindow(placement.hwnd);
            }
        }
    }
    // macOS opens it at the size asked for; it only has to be shown. A pop-up is a
    // non-activating panel: it takes the keys while the app below stays the active one.
    #[cfg(target_os = "macos")]
    {
        use objc::runtime::Object;
        use objc::{msg_send, sel, sel_impl};
        let nil = std::ptr::null_mut::<Object>();
        // SAFETY: AppKit calls on the main thread with this app's own window.
        unsafe {
            if activate {
                let () = msg_send![placement.ns_window, makeKeyAndOrderFront: nil];
            } else {
                let () = msg_send![placement.ns_window, orderFront: nil];
            }
        }
    }
    let _ = (placement.rect, activate);
}

/// Sets the default value of `HKEY_CURRENT_USER\<key>` to a string, creating the key.
#[cfg(windows)]
pub fn set_registry_default(key: &str, value: &str) -> Result<(), String> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey, RegCreateKeyExW,
        RegSetValueExW,
    };
    use windows::core::{HSTRING, PCWSTR};
    let mut handle = HKEY::default();
    // SAFETY: valid strings; the key handle is closed.
    unsafe {
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut handle,
            None,
        );
        if status.is_err() {
            return Err(tr!("Registry: {key}", key));
        }
        let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
        let bytes = std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2);
        let status = RegSetValueExW(handle, PCWSTR::null(), 0, REG_SZ, Some(bytes));
        let _ = RegCloseKey(handle);
        if status.is_err() {
            return Err(tr!("Registry: {key}", key));
        }
    }
    Ok(())
}

/// Shows the window if it was hidden in the tray or minimized, and brings it to the front.
pub fn bring_to_front(window: &gpui::Window) {
    show(window);
    #[cfg(debug_assertions)]
    if crate::demo::quiet() {
        return;
    }
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window) {
        take_foreground(hwnd);
        return;
    }
    window.activate_window();
}

/// Windows lets only the foreground program raise a window; a request coming through the
/// browser bridge arrives while the browser is in front. Sharing the foreground thread's input
/// queue for a moment lifts that lock. If Windows still refuses, the taskbar button flashes.
#[cfg(windows)]
fn take_foreground(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, FLASHW_ALL, FLASHW_TIMERNOFG, FLASHWINFO, FlashWindowEx, GetForegroundWindow,
        GetWindowThreadProcessId, SetForegroundWindow,
    };
    // SAFETY: plain window calls; the input queues are detached again before returning.
    unsafe {
        let current = GetCurrentThreadId();
        let foreground = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let attached =
            foreground != 0 && foreground != current && AttachThreadInput(current, foreground, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if attached {
            let _ = AttachThreadInput(current, foreground, false);
        }
        if GetForegroundWindow() != hwnd {
            let flash = FLASHWINFO {
                cbSize: size_of::<FLASHWINFO>() as u32,
                hwnd,
                dwFlags: FLASHW_ALL | FLASHW_TIMERNOFG,
                uCount: 0,
                dwTimeout: 0,
            };
            let _ = FlashWindowEx(&flash);
        }
    }
}

/// Shows a hidden or minimized window without taking the foreground.
pub fn show(window: &Window) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window) {
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, SW_RESTORE, SW_SHOW, ShowWindowAsync};
        // SAFETY: the window belongs to this thread. Asynchronous, because a synchronous show
        // repaints while GPUI holds the window.
        unsafe {
            let command = if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW };
            let _ = ShowWindowAsync(hwnd, command);
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(ns_window) = ns_window(window) {
        use objc::runtime::{NO, Object};
        use objc::{class, msg_send, sel, sel_impl};
        // SAFETY: AppKit calls on the main thread with this app's own window.
        unsafe {
            let () = msg_send![ns_window, deminiaturize: std::ptr::null_mut::<Object>()];
            let () = msg_send![ns_window, makeKeyAndOrderFront: std::ptr::null_mut::<Object>()];
            let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
            let () = msg_send![app, activateIgnoringOtherApps: NO];
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    if TUCKED_AWAY.swap(false, std::sync::atomic::Ordering::Relaxed) {
        window.set_window_shown(true);
        window.activate_window();
    }
    let _ = window;
}

/// Hides the window to the tray. Returns false where that is not possible.
pub fn hide(window: &Window) -> bool {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window) {
        use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};
        // SAFETY: the window belongs to this thread.
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        return true;
    }
    #[cfg(target_os = "macos")]
    if let Some(ns_window) = ns_window(window) {
        use objc::runtime::Object;
        use objc::{msg_send, sel, sel_impl};
        // SAFETY: AppKit call on the main thread with this app's own window.
        unsafe {
            let () = msg_send![ns_window, orderOut: std::ptr::null_mut::<Object>()];
        }
        return true;
    }
    // Linux: the window is unmapped (X11) or loses its toplevel (Wayland), which takes it out of
    // the taskbar and dock; the tray icon brings it back. Should that fail, it goes down to the
    // dock instead.
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if !window.set_window_shown(false) {
            window.minimize_window();
        }
        TUCKED_AWAY.store(true, std::sync::atomic::Ordering::Relaxed);
        return true;
    }
    #[allow(unreachable_code)]
    {
        let _ = window;
        false
    }
}

/// Linux: the window was sent down by closing it, and not brought back since.
#[cfg(all(unix, not(target_os = "macos")))]
static TUCKED_AWAY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// macOS: whether Keycove has a Dock icon (and a place in the app switcher). It leaves the Dock
/// while only the menu-bar icon is left, and comes back with the main window. Quick search and
/// the other small windows open without it. Elsewhere nothing changes.
pub fn show_in_dock(shown: bool) {
    #[cfg(target_os = "macos")]
    {
        use objc::runtime::Object;
        use objc::{class, msg_send, sel, sel_impl};
        // NSApplicationActivationPolicyRegular and NSApplicationActivationPolicyAccessory.
        let policy: isize = if shown { 0 } else { 1 };
        // SAFETY: AppKit calls on the main thread.
        unsafe {
            let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
            let current: isize = msg_send![app, activationPolicy];
            if current != policy {
                let _: objc::runtime::BOOL = msg_send![app, setActivationPolicy: policy];
            }
        }
    }
    let _ = shown;
}

/// True while the window sits in the tray.
pub fn is_hidden(window: &Window) -> bool {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window) {
        use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
        // SAFETY: a read-only query.
        return unsafe { !IsWindowVisible(hwnd).as_bool() };
    }
    #[cfg(target_os = "macos")]
    if let Some(ns_window) = ns_window(window) {
        use objc::runtime::BOOL;
        use objc::{msg_send, sel, sel_impl};
        // SAFETY: a read-only AppKit query on the main thread.
        let visible: BOOL = unsafe { msg_send![ns_window, isVisible] };
        return visible == objc::runtime::NO;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    return TUCKED_AWAY.load(std::sync::atomic::Ordering::Relaxed) && !window.is_window_active();
    #[allow(unreachable_code)]
    {
        let _ = window;
        false
    }
}

/// Closes the window the way Alt+F4 does, so the close handler decides (tray or quit).
pub fn request_close(window: &mut Window) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window) {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
        // SAFETY: posting to our own window.
        unsafe {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        return;
    }
    window.remove_window();
}

/// Gives the window the app icon chosen in the settings: the title bar's small one and the
/// taskbar's large one, at the window's DPI.
pub fn set_window_icon(window: &Window) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window) {
        use windows::Win32::Foundation::{HINSTANCE, LPARAM, WPARAM};
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::HiDpi::GetDpiForWindow;
        use windows::Win32::UI::WindowsAndMessaging::{
            ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, SendMessageW, WM_SETICON,
        };
        use windows::core::PCWSTR;
        let resource = crate::app_icon::current().resource;
        // SAFETY: the window belongs to this thread; the resource id names an icon build.rs
        // embedded (MAKEINTRESOURCE). The icons stay alive with the window.
        unsafe {
            let Ok(module) = GetModuleHandleW(None) else {
                return;
            };
            let dpi = GetDpiForWindow(hwnd).max(96) as i32;
            for (kind, side) in [(ICON_BIG, 32), (ICON_SMALL, 16)] {
                let side = side * dpi / 96;
                let Ok(icon) = LoadImageW(
                    HINSTANCE(module.0),
                    PCWSTR(resource as usize as *const u16),
                    IMAGE_ICON,
                    side,
                    side,
                    LR_DEFAULTCOLOR,
                ) else {
                    continue;
                };
                SendMessageW(hwnd, WM_SETICON, WPARAM(kind as usize), LPARAM(icon.0 as isize));
            }
        }
    }
    #[cfg(not(windows))]
    let _ = window;
}

/// Side of a small icon (the notification area's) at the system DPI.
pub fn small_icon_size() -> u32 {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
        // SAFETY: a read-only query.
        let side = unsafe { GetSystemMetrics(SM_CXSMICON) };
        u32::try_from(side).ok().filter(|side| *side > 0).unwrap_or(16)
    }
    #[cfg(not(windows))]
    16
}

/// Native menus (the tray's) follow the app's dark look instead of the light default.
#[cfg(windows)]
pub fn dark_menus() {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::core::{PCSTR, w};
    // SAFETY: uxtheme exports SetPreferredAppMode (ordinal 135) and FlushMenuThemes (136) since
    // Windows 10 1903 with these signatures; earlier builds have AllowDarkModeForApp(BOOL) at 135,
    // which a non-zero argument also turns on.
    unsafe {
        let Ok(uxtheme) = LoadLibraryW(w!("uxtheme.dll")) else {
            return;
        };
        if let Some(set_mode) = GetProcAddress(uxtheme, PCSTR(135 as *const u8)) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
            const FORCE_DARK: i32 = 2;
            set_mode(FORCE_DARK);
        }
        if let Some(flush) = GetProcAddress(uxtheme, PCSTR(136 as *const u8)) {
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            flush();
        }
    }
}

#[cfg(windows)]
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const RUN_VALUE: &str = "Keycove";

/// The command Windows runs at sign-in: this executable, hidden in the tray.
#[cfg(windows)]
fn autostart_command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\" {}", exe.display(), crate::shell::BACKGROUND_ARGUMENT))
}

#[cfg(windows)]
fn read_run_value() -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::HSTRING;
    let (key, name) = (HSTRING::from(RUN_KEY), HSTRING::from(RUN_VALUE));
    let mut size = 0u32;
    // SAFETY: the first call asks for the size, the second fills a buffer of that size.
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &key, &name, RRF_RT_REG_SZ, None, None, Some(&mut size)).ok().ok()?;
        let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
        RegGetValueW(
            HKEY_CURRENT_USER,
            &key,
            &name,
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
        .ok()
        .ok()?;
        let end = buffer.iter().position(|unit| *unit == 0).unwrap_or(buffer.len());
        Some(String::from_utf16_lossy(&buffer[..end]))
    }
}

/// The system and processor for the About page: "Windows 11 Pro 24H2 (build 26100.2605) · x64".
pub fn system_name() -> String {
    let processor = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "ARM64",
        "x86" => "x86",
        other => other,
    };
    #[cfg(windows)]
    let system = windows_version().unwrap_or_else(|| "Windows".to_owned());
    #[cfg(target_os = "macos")]
    let system = "macOS".to_owned();
    #[cfg(all(unix, not(target_os = "macos")))]
    let system = "Linux".to_owned();
    format!("{system} · {processor}")
}

/// What Windows says about itself in the registry. `ProductName` still reads "Windows 10" on
/// Windows 11 (the number never changed), so the build number decides which it is.
#[cfg(windows)]
fn windows_version() -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::HSTRING;
    const KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let text = |name: &str| -> Option<String> {
        let (key, name) = (HSTRING::from(KEY), HSTRING::from(name));
        let mut size = 0u32;
        // SAFETY: the first call asks for the size, the second fills a buffer of that size.
        unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, &key, &name, RRF_RT_REG_SZ, None, None, Some(&mut size)).ok().ok()?;
            let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
            RegGetValueW(HKEY_LOCAL_MACHINE, &key, &name, RRF_RT_REG_SZ, None, Some(buffer.as_mut_ptr().cast()), Some(&mut size))
                .ok()
                .ok()?;
            let end = buffer.iter().position(|unit| *unit == 0).unwrap_or(buffer.len());
            Some(String::from_utf16_lossy(&buffer[..end]))
        }
    };
    let revision = || -> Option<u32> {
        let (key, name) = (HSTRING::from(KEY), HSTRING::from("UBR"));
        let (mut value, mut size) = (0u32, 4u32);
        // SAFETY: `value` is the four bytes a DWORD needs.
        unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, &key, &name, RRF_RT_REG_DWORD, None, Some((&mut value as *mut u32).cast()), Some(&mut size))
                .ok()
                .ok()?;
        }
        Some(value)
    };
    let build: u32 = text("CurrentBuildNumber")?.trim().parse().ok()?;
    let product = text("ProductName").unwrap_or_default();
    // "Windows 10 Pro" -> "Pro".
    let edition = product.trim_start_matches("Windows").trim().trim_start_matches(|c: char| c.is_ascii_digit()).trim();
    let release = text("DisplayVersion").or_else(|| text("ReleaseId")).unwrap_or_default();
    let mut name = String::from(if build >= 22_000 { "Windows 11" } else { "Windows 10" });
    for part in [edition, release.trim()] {
        if !part.is_empty() {
            name.push(' ');
            name.push_str(part);
        }
    }
    let build = match revision() {
        Some(revision) => format!("{build}.{revision}"),
        None => build.to_string(),
    };
    Some(format!("{name} (build {build})"))
}

/// Whether Keycove starts when the user signs in.
pub fn autostart_enabled() -> bool {
    #[cfg(debug_assertions)]
    if crate::demo::enabled() {
        return false;
    }
    #[cfg(windows)]
    return read_run_value().is_some();
    #[cfg(not(windows))]
    autostart_file().is_some_and(|file| file.exists())
}

/// macOS: a LaunchAgent of the user's. Linux: an XDG autostart entry.
#[cfg(not(windows))]
fn autostart_file() -> Option<std::path::PathBuf> {
    let home = std::path::PathBuf::from(std::env::var_os("HOME")?);
    #[cfg(target_os = "macos")]
    return Some(home.join("Library/LaunchAgents/dev.xacnio.keycove.plist"));
    #[cfg(not(target_os = "macos"))]
    {
        let config = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from).filter(|dir| dir.is_absolute());
        Some(config.unwrap_or_else(|| home.join(".config")).join("autostart/keycove.desktop"))
    }
}

/// What starts Keycove at sign-in, in the background.
#[cfg(not(windows))]
fn autostart_entry() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let exe = exe.to_str()?;
    let escape = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    #[cfg(target_os = "macos")]
    return Some(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n\
         \t<key>Label</key>\n\t<string>dev.xacnio.keycove</string>\n\
         \t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>{}</string>\n\t\t<string>{}</string>\n\t</array>\n\
         \t<key>RunAtLoad</key>\n\t<true/>\n\
         \t<key>ProcessType</key>\n\t<string>Interactive</string>\n\
         </dict>\n</plist>\n",
        escape(exe),
        crate::shell::BACKGROUND_ARGUMENT
    ));
    #[cfg(not(target_os = "macos"))]
    {
        let _ = escape;
        // The Exec key quotes arguments with double quotes; backslashes, quotes, dollars and
        // backticks inside are escaped.
        let quoted: String = exe.chars().flat_map(|c| if matches!(c, '"' | '`' | '$' | '\\') { vec!['\\', c] } else { vec![c] }).collect();
        Some(format!(
            "[Desktop Entry]\nType=Application\nName=Keycove\nExec=\"{quoted}\" {}\nX-GNOME-Autostart-enabled=true\nNoDisplay=true\n",
            crate::shell::BACKGROUND_ARGUMENT
        ))
    }
}

/// Adds or removes the sign-in entry under HKCU\…\Run.
pub fn set_autostart(on: bool) -> Result<(), String> {
    // A development build would leave the system starting a file in target/debug.
    if cfg!(debug_assertions) {
        return Err(if cfg!(windows) {
            t("Start with Windows is disabled in development builds")
        } else {
            t("Starting at sign-in is disabled in development builds")
        }
        .into());
    }
    #[cfg(windows)]
    {
        use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW};
        use windows::core::HSTRING;
        let (key, name) = (HSTRING::from(RUN_KEY), HSTRING::from(RUN_VALUE));
        if !on {
            // SAFETY: valid strings. A missing value already means off.
            let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &name) };
            return Ok(());
        }
        let command = autostart_command().ok_or(t("Couldn’t find the app path"))?;
        let wide: Vec<u16> = command.encode_utf16().chain([0]).collect();
        // SAFETY: the buffer and its byte length describe the same NUL-terminated string.
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &key,
                &name,
                REG_SZ.0,
                Some(wide.as_ptr().cast()),
                (wide.len() * 2) as u32,
            )
        };
        status.ok().map_err(|error| tr!("Couldn’t save the startup entry: {error}", error = error.message()))
    }
    #[cfg(not(windows))]
    {
        let file = autostart_file().ok_or(t("Couldn’t find the home folder"))?;
        if !on {
            return match std::fs::remove_file(&file) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
                _ => Ok(()),
            };
        }
        let entry = autostart_entry().ok_or(t("Couldn’t find the app path"))?;
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
        }
        std::fs::write(&file, entry).map_err(|error| tr!("Couldn’t save the startup entry: {error}", error))
    }
}

/// After the folder moved, points the sign-in entry at this copy.
pub fn refresh_autostart() {
    #[cfg(all(windows, not(debug_assertions)))]
    if let (Some(current), Some(wanted)) = (read_run_value(), autostart_command())
        && current != wanted
    {
        let _ = set_autostart(true);
    }
    #[cfg(all(not(windows), not(debug_assertions)))]
    if let (Some(file), Some(wanted)) = (autostart_file(), autostart_entry())
        && std::fs::read_to_string(&file).is_ok_and(|current| current != wanted)
    {
        let _ = set_autostart(true);
    }
}

/// True while Windows shows the lock screen (Win+L, screen saver lock, switching user).
pub fn session_locked() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::System::StationsAndDesktops::{
            CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_SWITCHDESKTOP, OpenInputDesktop, SwitchDesktop,
        };
        // SAFETY: the handle is closed before returning. When the secure desktop is active the
        // input desktop cannot be opened or switched to.
        unsafe {
            let Ok(desktop) = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) else {
                return true;
            };
            let switched = SwitchDesktop(desktop).is_ok();
            let _ = CloseDesktop(desktop);
            !switched
        }
    }
    #[cfg(target_os = "macos")]
    return mac_session_locked();
    #[cfg(all(unix, not(target_os = "macos")))]
    return linux_session_locked();
}

/// macOS: the screen is locked (Control-Command-Q, the screen saver with a password, sleep), or
/// another user has the screen.
#[cfg(target_os = "macos")]
fn mac_session_locked() -> bool {
    use objc::runtime::{BOOL, NO, Object, YES};
    use objc::{class, msg_send, sel, sel_impl};
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGSessionCopyCurrentDictionary() -> *mut Object;
    }
    // SAFETY: the dictionary is owned here (Copy) and released; it is toll-free bridged to
    // NSDictionary, whose values for these keys are NSNumbers.
    unsafe {
        let session = CGSessionCopyCurrentDictionary();
        if session.is_null() {
            return false;
        }
        let flag = |key: &std::ffi::CStr| -> Option<bool> {
            let key: *mut Object = msg_send![class!(NSString), stringWithUTF8String: key.as_ptr()];
            let value: *mut Object = msg_send![session, objectForKey: key];
            (!value.is_null()).then(|| {
                let on: BOOL = msg_send![value, boolValue];
                on == YES
            })
        };
        let locked = flag(c"CGSSessionScreenIsLocked") == Some(true) || flag(c"kCGSSessionOnConsoleKey") == Some(NO == YES);
        let _: () = msg_send![session, release];
        locked
    }
}

/// Linux: logind's word on this session (GNOME, KDE and others tell it when they lock).
#[cfg(all(unix, not(target_os = "macos")))]
fn linux_session_locked() -> bool {
    static BUS: std::sync::OnceLock<Option<zbus::blocking::Connection>> = std::sync::OnceLock::new();
    let Some(bus) = BUS.get_or_init(|| zbus::blocking::Connection::system().ok()) else {
        return false;
    };
    let Ok(session) = zbus::blocking::Proxy::new(
        bus,
        "org.freedesktop.login1",
        "/org/freedesktop/login1/session/auto",
        "org.freedesktop.login1.Session",
    ) else {
        return false;
    };
    session.get_property::<bool>("LockedHint").unwrap_or(false)
}

/// Keeps crash dumps (which would hold decrypted memory) from being written or sent, and stops
/// other programs of the same user from opening this process to read its memory.
pub fn harden_process() {
    #[cfg(windows)]
    if let Ok(exe) = std::env::current_exe() {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::System::ErrorReporting::WerAddExcludedApplication;
        let wide: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: `wide` is NUL-terminated and outlives the call.
        unsafe {
            let _ = WerAddExcludedApplication(windows::core::PCWSTR(wide.as_ptr()), false);
        }
    }
    #[cfg(windows)]
    if let Err(error) = restrict_process_access() {
        eprintln!("keycove: process access not restricted: {error}");
    }
    #[cfg(windows)]
    block_injection();
}

/// Closes the ways other programs push code into Keycove without opening it:
///
/// - legacy extension points: global window hooks (`SetWindowsHookEx` DLLs), AppInit DLLs,
///   Winsock LSPs and legacy IMEs no longer load here. Keyboard layouts and modern (TSF) input
///   methods keep working.
/// - DLLs come only from System32 and Keycove's own folder, never from the working directory
///   or `PATH`, and never from a network share or a low-integrity location (a file a browser
///   download or sandbox could write).
///
/// Each step is best effort: an older Windows that lacks one keeps the rest.
#[cfg(windows)]
fn block_injection() {
    use windows::Win32::System::LibraryLoader::{
        LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
    };
    use windows::Win32::System::Threading::{
        PROCESS_MITIGATION_POLICY, ProcessExtensionPointDisablePolicy, ProcessImageLoadPolicy,
        SetProcessMitigationPolicy,
    };
    // Both policies are a DWORD of flags.
    const DISABLE_EXTENSION_POINTS: u32 = 1;
    const NO_REMOTE_IMAGES: u32 = 1;
    const NO_LOW_LABEL_IMAGES: u32 = 1 << 1;
    const PREFER_SYSTEM32_IMAGES: u32 = 1 << 2;
    let set = |policy: PROCESS_MITIGATION_POLICY, flags: u32, name: &str| {
        // SAFETY: the buffer is the policy's DWORD, alive for the call.
        let result = unsafe {
            SetProcessMitigationPolicy(policy, std::ptr::from_ref(&flags).cast(), std::mem::size_of::<u32>())
        };
        if let Err(error) = result {
            eprintln!("keycove: {name} not set: {}", error.message());
        }
    };
    // SAFETY: plain call; only changes where later loads look.
    if let Err(error) = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_APPLICATION_DIR) } {
        eprintln!("keycove: DLL search not narrowed: {}", error.message());
    }
    set(ProcessExtensionPointDisablePolicy, DISABLE_EXTENSION_POINTS, "extension point policy");
    set(ProcessImageLoadPolicy, NO_REMOTE_IMAGES | NO_LOW_LABEL_IMAGES | PREFER_SYSTEM32_IMAGES, "image load policy");
}

/// Replaces the process DACL: the user may only query, wait for and end Keycove; SYSTEM keeps
/// full access. A program running as the same user can no longer open it with memory read or
/// write rights, inject a thread or duplicate its handles (KeePass does the same). The owner can
/// still rewrite the DACL, so this raises the bar rather than closing the door.
#[cfg(windows)]
fn restrict_process_access() -> Result<(), String> {
    use windows::Win32::Foundation::{BOOL, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1, SE_KERNEL_OBJECT,
        SetSecurityInfo,
    };
    use windows::Win32::Security::{
        ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, PROTECTED_DACL_SECURITY_INFORMATION,
        PSECURITY_DESCRIPTOR,
    };
    use windows::Win32::System::Threading::GetCurrentProcess;
    use windows::core::HSTRING;

    // PROCESS_TERMINATE | PROCESS_QUERY_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION |
    // SYNCHRONIZE: taskkill and Task Manager can still end Keycove, and the browser bridge can
    // check which program owns the pipe. None of these reach memory.
    let sid = keycove_bridge::pipe::user_sid().map_err(|error| error.to_string())?;
    let sddl = HSTRING::from(format!("D:P(A;;0x101401;;;{sid})(A;;GA;;;SY)"));
    // SAFETY: the descriptor is freed with LocalFree; the DACL points into it and is used before.
    unsafe {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut descriptor, None)
            .map_err(|error| error.message())?;
        let mut present = BOOL::default();
        let mut defaulted = BOOL::default();
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let result = GetSecurityDescriptorDacl(descriptor, &mut present, &mut dacl, &mut defaulted)
            .map_err(|error| error.message())
            .and_then(|()| {
                SetSecurityInfo(
                    GetCurrentProcess(),
                    SE_KERNEL_OBJECT,
                    DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                    None,
                    None,
                    Some(dacl),
                    None,
                )
                .ok()
                .map_err(|error| error.message())
            });
        let _ = LocalFree(HLOCAL(descriptor.0));
        result
    }
}

const DPAPI_ENTROPY: &[u8] = b"keycove/v1/device-secret-key";

/// Seals `data` so only this computer opens it: with a key kept in the TPM when there is one
/// (`tpm.rs`), else with DPAPI, which any program of this Windows user can ask to open it.
#[cfg(windows)]
pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    if crate::tpm::available() {
        match crate::tpm::protect(data) {
            Ok(sealed) => return Ok(sealed),
            Err(reason) => eprintln!("keycove: sealing with the TPM failed, using DPAPI ({reason})"),
        }
    }
    dpapi_protect(data)
}

/// Opens what [`protect`] sealed, whichever way it was sealed.
#[cfg(windows)]
pub fn unprotect(data: &[u8]) -> Result<keycove_crypto::SecretBytes, String> {
    if crate::tpm::is_sealed(data) {
        crate::tpm::unprotect(data)
    } else {
        dpapi_unprotect(data)
    }
}

#[cfg(windows)]
fn dpapi_protect(data: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData,
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr().cast_mut(),
    };
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: DPAPI_ENTROPY.len() as u32,
        pbData: DPAPI_ENTROPY.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: the blobs point at live buffers; DPAPI allocates `output`, freed below.
    unsafe {
        CryptProtectData(
            &input,
            windows::core::w!("Keycove"),
            Some(&entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|error| error.to_string())?;
        let protected = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        free_blob(output);
        Ok(protected)
    }
}

/// Decrypts straight into protected memory.
#[cfg(windows)]
fn dpapi_unprotect(data: &[u8]) -> Result<keycove_crypto::SecretBytes, String> {
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData,
    };
    use zeroize::Zeroize;
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr().cast_mut(),
    };
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: DPAPI_ENTROPY.len() as u32,
        pbData: DPAPI_ENTROPY.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: as in `protect`; the plaintext is wiped before DPAPI's buffer is freed.
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            Some(&entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|error| error.to_string())?;
        let plain = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let secret = keycove_crypto::SecretBytes::from_slice(plain);
        plain.zeroize();
        free_blob(output);
        Ok(secret)
    }
}

#[cfg(windows)]
unsafe fn free_blob(blob: windows::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB) {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    // SAFETY: DPAPI allocated the buffer with LocalAlloc.
    unsafe {
        let _ = LocalFree(HLOCAL(blob.pbData.cast()));
    }
}

/// macOS seals with a key of this device kept in the keychain (`keychain.rs`).
#[cfg(target_os = "macos")]
pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    crate::keychain::protect(data)
}

#[cfg(target_os = "macos")]
pub fn unprotect(data: &[u8]) -> Result<keycove_crypto::SecretBytes, String> {
    crate::keychain::unprotect(data)
}

/// Whether a file was written unsealed (before the keychain was used) and should be sealed now.
pub fn is_unprotected(data: &[u8]) -> bool {
    #[cfg(unix)]
    return crate::keychain::is_plain(data) && crate::keychain::available();
    // Sealed by DPAPI before this computer's TPM key was made (or while it was out of reach).
    #[cfg(windows)]
    return !crate::tpm::is_sealed(data) && crate::tpm::available();
    #[cfg(not(any(unix, windows)))]
    {
        let _ = data;
        false
    }
}

/// Linux seals with a key of this device kept in the desktop's keyring (`keychain.rs`). Without a
/// keyring (a server, a bare window manager) the file relies on its permissions alone.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    if crate::keychain::available() {
        crate::keychain::protect(data)
    } else {
        Ok(data.to_vec())
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn unprotect(data: &[u8]) -> Result<keycove_crypto::SecretBytes, String> {
    crate::keychain::unprotect(data)
}

/// Puts a secret on the clipboard, marked so Windows keeps it out of clipboard history and
/// cloud clipboard. Returns a token for [`clear_clipboard_if_unchanged`].
pub fn copy_secret(text: &str, cx: &mut gpui::App) -> u32 {
    #[cfg(windows)]
    if let Some(sequence) = windows_clipboard::copy(text) {
        PENDING_CLIPBOARD.store(sequence, std::sync::atomic::Ordering::SeqCst);
        return sequence;
    }
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_owned()));
    0
}

/// The token of the last secret copied and not yet wiped (0: none), for the wipe on lock and quit.
#[cfg(windows)]
static PENDING_CLIPBOARD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Empties the clipboard if it still holds what we put there. Returns whether it did.
pub fn clear_clipboard_if_unchanged(token: u32, cx: &mut gpui::App) -> bool {
    let _ = cx;
    #[cfg(windows)]
    if token != 0 {
        use std::sync::atomic::Ordering;
        // This copy is no longer waiting, whatever happens to it here.
        let _ = PENDING_CLIPBOARD.compare_exchange(token, 0, Ordering::SeqCst, Ordering::SeqCst);
        return windows_clipboard::clear_if(token);
    }
    let _ = token;
    false
}

/// Wipes the last copied secret now if it is still on the clipboard: on lock and on quit.
pub fn clear_pending_clipboard() -> bool {
    #[cfg(windows)]
    {
        let token = PENDING_CLIPBOARD.swap(0, std::sync::atomic::Ordering::SeqCst);
        if token != 0 {
            return windows_clipboard::clear_if(token);
        }
    }
    false
}

#[cfg(windows)]
mod windows_clipboard {
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard,
        RegisterClipboardFormatW, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    use windows::core::w;
    use zeroize::Zeroize;

    /// Copies `bytes` into a movable global block the clipboard can own.
    unsafe fn global(bytes: &[u8]) -> Option<HANDLE> {
        // SAFETY: the block is at least `bytes.len()` long and locked while written.
        unsafe {
            let block = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)).ok()?;
            let target = GlobalLock(block).cast::<u8>();
            if target.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
            let _ = GlobalUnlock(block);
            Some(HANDLE(block.0))
        }
    }

    /// Opens the clipboard, waiting a little if another program has it open: a secret must not
    /// fall back to the plain copy (which Win+V history keeps) only because of a busy moment.
    unsafe fn open() -> bool {
        for attempt in 0..5 {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            // SAFETY: closed again by the caller.
            if unsafe { OpenClipboard(HWND::default()) }.is_ok() {
                return true;
            }
        }
        false
    }

    /// Zeroes and frees a block from [`global`] the clipboard did not take.
    unsafe fn discard(block: HANDLE) {
        let block = HGLOBAL(block.0);
        // SAFETY: the block came from `global` and nobody else owns it.
        unsafe {
            let size = GlobalSize(block);
            let target = GlobalLock(block).cast::<u8>();
            if !target.is_null() {
                std::ptr::write_bytes(target, 0, size);
                let _ = GlobalUnlock(block);
            }
            let _ = GlobalFree(block);
        }
    }

    pub fn copy(text: &str) -> Option<u32> {
        let mut wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
        // SAFETY: each byte view covers exactly the vector it was made from.
        let text_bytes =
            unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };
        let zero = 0u32.to_le_bytes();
        let result = unsafe {
            if !open() {
                None
            } else {
                let _ = EmptyClipboard();
                // Keeps the entry out of Win+V history, cloud clipboard and clipboard monitors:
                // the two "Can…" formats hold a DWORD 0, the exclusion one only has to be there
                // (its data is ignored). Listeners hear of the change only on CloseClipboard.
                for name in [
                    w!("ExcludeClipboardContentFromMonitorProcessing"),
                    w!("CanIncludeInClipboardHistory"),
                    w!("CanUploadToCloudClipboard"),
                ] {
                    let format = RegisterClipboardFormatW(name);
                    if format != 0
                        && let Some(block) = global(&zero)
                        && SetClipboardData(format, block).is_err()
                    {
                        discard(block);
                    }
                }
                let placed = global(text_bytes).is_some_and(|block| {
                    let placed = SetClipboardData(u32::from(CF_UNICODETEXT.0), block).is_ok();
                    if !placed {
                        // Still ours when the clipboard refused it: wiped and freed here.
                        discard(block);
                    }
                    placed
                });
                let _ = CloseClipboard();
                placed.then(|| GetClipboardSequenceNumber())
            }
        };
        wide.zeroize();
        result
    }

    /// Empties the clipboard if its contents are still the ones of `sequence`. Returns whether
    /// it did. Another program may hold the clipboard open for a moment: tried a few times.
    pub fn clear_if(sequence: u32) -> bool {
        for attempt in 0..5 {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            // SAFETY: plain clipboard calls on this thread; the clipboard is closed again.
            unsafe {
                if GetClipboardSequenceNumber() != sequence {
                    return false;
                }
                if OpenClipboard(HWND::default()).is_err() {
                    continue;
                }
                // Checked again now that nobody else can change it.
                let cleared = GetClipboardSequenceNumber() == sequence && EmptyClipboard().is_ok();
                let _ = CloseClipboard();
                return cleared;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [f32; 2] = [480., 340.];
    const MARGIN: f32 = 20.;

    #[test]
    fn spots_in_a_plain_work_area() {
        // 1920 × 1080 at 100 %, taskbar 48 px at the bottom.
        let area = [0., 0., 1920., 1032.];
        assert_eq!(spot(area, 1., SIZE, (0., 0.), MARGIN), [20., 20., 480., 340.]);
        assert_eq!(spot(area, 1., SIZE, (0.5, 0.), MARGIN), [720., 20., 480., 340.]);
        assert_eq!(spot(area, 1., SIZE, (1., 0.), MARGIN), [1420., 20., 480., 340.]);
        // Bottom: above the taskbar, never on it.
        assert_eq!(spot(area, 1., SIZE, (0., 1.), MARGIN), [20., 672., 480., 340.]);
        assert_eq!(spot(area, 1., SIZE, (1., 1.), MARGIN), [1420., 672., 480., 340.]);
    }

    #[test]
    fn keeps_clear_of_a_taskbar_on_the_left_or_top() {
        // Taskbar 62 px on the left: the work area starts after it.
        let left = [62., 0., 1858., 1080.];
        assert_eq!(spot(left, 1., SIZE, (0., 0.), MARGIN)[..2], [82., 20.]);
        assert_eq!(spot(left, 1., SIZE, (1., 1.), MARGIN)[..2], [1420., 720.]);
        // Taskbar 48 px on top.
        let top = [0., 48., 1920., 1032.];
        assert_eq!(spot(top, 1., SIZE, (0.5, 0.), MARGIN)[..2], [720., 68.]);
        assert_eq!(spot(top, 1., SIZE, (0.5, 1.), MARGIN)[..2], [720., 720.]);
    }

    #[test]
    fn scales_on_a_monitor_left_of_and_above_the_main_one() {
        // A 4K monitor at 150 % to the left of and above the main one: negative physical origin,
        // its taskbar (72 physical px) on the right.
        let area = [-3840., -400., 3768., 2160.];
        let scale = 1.5;
        let [x, y, width, height] = spot(area, scale, SIZE, (1., 0.), MARGIN);
        assert_eq!([width, height], [720., 510.]);
        assert_eq!(x, -3840. + 3768. - 30. - 720.);
        assert_eq!(y, -400. + 30.);
        let [x, y, ..] = spot(area, scale, SIZE, (0., 1.), MARGIN);
        assert_eq!([x, y], [-3840. + 30., -400. + 2160. - 30. - 510.]);
        // Centered stays inside, whatever the origin.
        let [x, ..] = spot(area, scale, SIZE, (0.5, 0.), MARGIN);
        assert_eq!(x, -3840. + (3768. - 720.) / 2.);
    }

    #[test]
    fn a_small_area_gives_up_the_margin_first() {
        // 500 logical px across: 10 px each side instead of 20.
        assert_eq!(spot([0., 0., 500., 360.], 1., SIZE, (1., 1.), MARGIN), [10., 10., 480., 340.]);
        // Smaller than the window: its top-left corner.
        assert_eq!(spot([100., 50., 300., 200.], 1., SIZE, (1., 1.), MARGIN)[..2], [100., 50.]);
    }

    #[test]
    fn leaves_room_for_auto_hidden_taskbars() {
        let monitor = [0, 0, 1920, 1080];
        // Auto-hidden, the taskbar leaves the work area the whole monitor.
        assert_eq!(keep_clear(monitor, monitor, Edge::Bottom, 48), [0, 0, 1920, 1032]);
        assert_eq!(keep_clear(monitor, monitor, Edge::Left, 62), [62, 0, 1920, 1080]);
        assert_eq!(keep_clear(monitor, monitor, Edge::Top, 48), [0, 48, 1920, 1080]);
        assert_eq!(keep_clear(monitor, monitor, Edge::Right, 62), [0, 0, 1858, 1080]);
        // A work area that already leaves the room keeps it as it is.
        assert_eq!(keep_clear(monitor, [0, 0, 1920, 1000], Edge::Bottom, 48), [0, 0, 1920, 1000]);
        // On a monitor with a negative origin.
        assert_eq!(keep_clear([-1920, -200, 0, 880], [-1920, -200, 0, 880], Edge::Left, 48), [-1872, -200, 0, 880]);
        // No thickness, or an absurd one: nothing changes.
        assert_eq!(keep_clear(monitor, monitor, Edge::Bottom, 0), monitor);
        assert_eq!(keep_clear(monitor, monitor, Edge::Bottom, 900), monitor);
    }
}
