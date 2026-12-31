// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! OS calls GPUI lacks: backdrop, capture exclusion, crash-dump opt-out, DPAPI, secret clipboard.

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

/// GPUI's own view, the one that takes keys and text.
#[cfg(target_os = "macos")]
fn ns_view(window: &Window) -> Option<*mut objc::runtime::Object> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw() else {
        return None;
    };
    Some(handle.ns_view.as_ptr().cast())
}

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

/// Dark frame; on Windows 11 the border uses the app's line colour instead of the accent.
pub fn dark_frame(window: &Window) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window) {
        use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
        let dark = i32::from(!crate::theme::is_light());
        // COLORREF is 0x00BBGGRR.
        let line = crate::theme::paint(crate::theme::LINE);
        let border = ((line & 0xff) << 16) | (line & 0xff00) | ((line >> 16) & 0xff);
        // SAFETY: values outlive the calls; window belongs to this thread. Older Windows ignores it.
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

/// No system frame, corners or shadow (Windows 11, macOS), for windows that draw their own shape.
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
        // SAFETY: values outlive the calls; window belongs to this thread.
        unsafe {
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_NCRENDERING_POLICY, std::ptr::from_ref(&policy).cast(), size_of_val(&policy) as u32);
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, std::ptr::from_ref(&corners).cast(), size_of_val(&corners) as u32);
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, std::ptr::from_ref(&border).cast(), size_of_val(&border) as u32);
        }
    }
    // macOS: GPUI always gives the window a titled frame, which draws a light rim and a shadow around the
    // whole transparent window. Borderless keeps only the panel's own edge and shadow.
    #[cfg(target_os = "macos")]
    if let Some(ns_window) = ns_window(window) {
        use objc::runtime::NO;
        use objc::{msg_send, sel, sel_impl};
        const TITLED: u64 = 1 << 0;
        // SAFETY: AppKit calls on the main thread on this live window. GPUI's window classes answer
        // canBecomeKeyWindow themselves, so a borderless panel still takes the keyboard.
        unsafe {
            let mask: u64 = msg_send![ns_window, styleMask];
            let () = msg_send![ns_window, setStyleMask: mask & !TITLED];
            let () = msg_send![ns_window, setHasShadow: NO];
            // A new style mask rebuilds the frame view and drops the first responder; without this,
            // typing goes nowhere.
            if let Some(view) = ns_view(window) {
                let _: objc::runtime::BOOL = msg_send![ns_window, makeFirstResponder: view];
            }
        }
    }
    let _ = window;
}

/// Windows 11 Acrylic backdrop when transparency effects are on. Returns whether it applied.
pub fn frost(window: &Window) -> bool {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window).filter(|_| transparency_enabled()) {
        use windows::Win32::Graphics::Dwm::{
            DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
        };
        use windows::Win32::UI::Controls::MARGINS;
        let backdrop = DWMSBT_TRANSIENTWINDOW;
        let everywhere = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        // SAFETY: values outlive the calls; window belongs to this thread. Windows 10 reports an error.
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

/// Blacks the window out in screenshots and recordings unless `capture::allowed` says otherwise.
pub fn apply_capture_protection(window: &Window) {
    // Demo runs stay capturable unless `KEYCOVE_DEMO_PROTECT` is set.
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
    #[cfg(target_os = "macos")]
    if let Some(ns_window) = ns_window(window) {
        use objc::{msg_send, sel, sel_impl};
        // NSWindowSharingNone keeps the window out of screenshots, recordings and screen sharing.
        const SHARING_NONE: u64 = 0;
        const SHARING_READ_ONLY: u64 = 1;
        let sharing = if crate::capture::allowed() { SHARING_READ_ONLY } else { SHARING_NONE };
        // SAFETY: AppKit call on the main thread for a window this app owns.
        unsafe {
            let () = msg_send![ns_window, setSharingType: sharing];
        }
    }
    let _ = window;
}

/// macOS: hides the traffic lights of a small window that draws its own close button.
pub fn hide_window_buttons(window: &Window) {
    #[cfg(target_os = "macos")]
    if let Some(ns_window) = ns_window(window) {
        use objc::runtime::{Object, YES};
        use objc::{msg_send, sel, sel_impl};
        // SAFETY: AppKit calls on the main thread; the standard buttons belong to this window.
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

pub struct Placement {
    #[cfg(windows)]
    hwnd: windows::Win32::Foundation::HWND,
    #[cfg(target_os = "macos")]
    ns_window: *mut objc::runtime::Object,
    rect: [i32; 4],
}

/// Pop-up position: logical bounds and, on Windows, the physical rect from the monitor's work area.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub bounds: gpui::Bounds<gpui::Pixels>,
    pub physical: Option<[i32; 4]>,
}

/// Places a `size` (logical px) window in `display`'s work area, `margin` in from the edges.
/// `anchor` is the fraction across and down (0, 0.5 or 1). Auto-hidden taskbars are kept clear.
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

/// Window rect in `area` (units of `scale` per logical px). Too-small areas split the margin
/// evenly; oversized windows pin to the top-left.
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

/// Where the pointer is, physical px. Windows only: elsewhere small windows keep to their corner.
pub fn pointer() -> Option<[i32; 2]> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::POINT;
        let mut at = POINT::default();
        // SAFETY: a plain query into a local.
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut at) }.ok()?;
        Some([at.x, at.y])
    }
    #[cfg(not(windows))]
    None
}

/// A `size` (logical px) window beside `at` (from `pointer`), inside that monitor's work area.
pub fn spot_beside(at: [i32; 2], size: gpui::Size<gpui::Pixels>, gap: f32, margin: f32) -> Option<Spot> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
        // SAFETY: a plain query; the nearest monitor is always there.
        let monitor = unsafe { MonitorFromPoint(POINT { x: at[0], y: at[1] }, MONITOR_DEFAULTTONEAREST) };
        let (_, work, scale) = monitor_area(monitor)?;
        let rect = beside(work.map(|value| value as f32), scale, [f32::from(size.width), f32::from(size.height)], at.map(|value| value as f32), gap, margin);
        let [x, y, width, height] = rect.map(|value| gpui::px(value / scale));
        Some(Spot { bounds: gpui::Bounds::new(gpui::point(x, y), gpui::size(width, height)), physical: Some(rect.map(|value| value.round() as i32)) })
    }
    #[cfg(not(windows))]
    {
        let _ = (at, size, gap, margin);
        None
    }
}

/// Window rect to the right of `at`, or to its left when there is no room, as in `spot`.
#[cfg(any(windows, test))]
fn beside(area: [f32; 4], scale: f32, size: [f32; 2], at: [f32; 2], gap: f32, margin: f32) -> [f32; 4] {
    let [x, y, width, height] = area;
    let (window_width, window_height) = (size[0] * scale, size[1] * scale);
    let (gap, margin) = (gap * scale, margin * scale);
    let within = |wanted: f32, start: f32, room: f32, length: f32| wanted.min(start + room - length - margin).max(start + margin);
    let right = at[0] + gap;
    let left = if right + window_width + margin <= x + width { right } else { at[0] - gap - window_width };
    [within(left, x, width, window_width), within(at[1] + gap, y, height, window_height), window_width, window_height]
}

/// Work area (physical px) and scale of the monitor whose origin / scale is `display`'s origin.
#[cfg(windows)]
fn work_area(display: gpui::Bounds<gpui::Pixels>) -> Option<([i32; 4], f32)> {
    use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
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
        let (full, work, scale) = monitor_area(monitor)?;
        let here = (full.left as f32 / scale - x).abs() < 2. && (full.top as f32 / scale - y).abs() < 2.;
        here.then_some((work, scale))
    })
}

/// A monitor's full rect, its work area as x, y, w, h (physical px) and its scale.
#[cfg(windows)]
fn monitor_area(monitor: windows::Win32::Graphics::Gdi::HMONITOR) -> Option<(windows::Win32::Foundation::RECT, [i32; 4], f32)> {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFO};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
    // SAFETY: plain queries; the struct is sized as Windows expects.
    unsafe {
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
    }
    let full = info.rcMonitor;
    let mut work = [info.rcWork.left, info.rcWork.top, info.rcWork.right, info.rcWork.bottom];
    for (edge, thickness) in hidden_taskbars(full) {
        work = keep_clear([full.left, full.top, full.right, full.bottom], work, edge, thickness);
    }
    Some((full, [work[0], work[1], work[2] - work[0], work[3] - work[1]], dpi_x.max(1) as f32 / 96.))
}

/// Taskbar edge, numbered like `ABE_LEFT`..`ABE_BOTTOM`.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edge {
    Left,
    Top,
    Right,
    Bottom,
}

/// Auto-hidden taskbars on `monitor` and their thickness (physical px). They overlap the work area.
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

/// Keeps `thickness` free along `edge` of `work`. Zero or >= half the screen changes nothing.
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

/// macOS: the screen's visible frame as x, y, w, h from its top-left, as GPUI places windows.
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
            // AppKit counts from the bottom; GPUI from the top.
            let top = (frame.y + frame.height) - (visible.y + visible.height);
            return Some([(visible.x - frame.x) as f32, top as f32, visible.width as f32, visible.height as f32]);
        }
    }
    None
}

/// Physical position and size for `spot`. GPUI opens pop-ups at the default size on Windows.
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

/// Moves, sizes and shows the window. Call outside any app update or GPUI misses the new size.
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
        // SAFETY: the window belongs to this thread.
        unsafe {
            let _ = SetWindowPos(placement.hwnd, None, x, y, width, height, flags);
            // WM_DPICHANGED resized it after a move across monitors: restore the computed rect.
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
    // macOS opens it at the requested size. Pop-ups are non-activating panels.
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

#[cfg(windows)]
pub fn set_registry_default(key: &str, value: &str) -> Result<(), String> {
    set_registry_value(key, "", value)
}

/// A string value under HKCU; an empty `name` sets the key's default value.
#[cfg(windows)]
pub fn set_registry_value(key: &str, name: &str, value: &str) -> Result<(), String> {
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
        let name = HSTRING::from(name);
        let value_name = if name.is_empty() { PCWSTR::null() } else { PCWSTR(name.as_ptr()) };
        let status = RegSetValueExW(handle, value_name, 0, REG_SZ, Some(bytes));
        let _ = RegCloseKey(handle);
        if status.is_err() {
            return Err(tr!("Registry: {key}", key));
        }
    }
    Ok(())
}

#[cfg(windows)]
pub fn remove_registry_value(key: &str, name: &str) {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteKeyValueW};
    use windows::core::HSTRING;
    // SAFETY: valid strings.
    let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name)) };
}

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

/// Only the foreground program may raise a window. Attaching to the foreground thread's input
/// queue lifts that lock; otherwise the taskbar button flashes.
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

pub fn show(window: &Window) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window) {
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, SW_RESTORE, SW_SHOW, ShowWindowAsync};
        // SAFETY: the window belongs to this thread. Async: a sync show repaints while GPUI holds it.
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
    // Linux: unmapped (X11) or toplevel dropped (Wayland); minimizes if that fails.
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

/// Linux: the window was hidden by closing it and not shown since.
#[cfg(all(unix, not(target_os = "macos")))]
static TUCKED_AWAY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// macOS: toggles the Dock icon. Hidden while only the menu-bar icon remains.
pub fn show_in_dock(shown: bool) {
    #[cfg(target_os = "macos")]
    {
        use objc::runtime::Object;
        use objc::{class, msg_send, sel, sel_impl};
        // Regular and Accessory activation policies.
        let policy: isize = if shown { 0 } else { 1 };
        // SAFETY: AppKit calls on the main thread.
        unsafe {
            let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
            let current: isize = msg_send![app, activationPolicy];
            if current != policy {
                let _: objc::runtime::BOOL = msg_send![app, setActivationPolicy: policy];
                // Back in the Dock it shows the bundle's icon again: put the chosen one back.
                if shown {
                    set_dock_icon();
                }
            }
        }
    }
    let _ = shown;
}

/// macOS: the chosen app icon in the Dock and the app switcher while Keycove runs.
#[cfg(target_os = "macos")]
fn set_dock_icon() {
    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};
    let picture = crate::app_icon::current().picture;
    // SAFETY: AppKit calls on the main thread; NSData copies the bytes, the dock keeps the image.
    unsafe {
        let data: *mut Object = msg_send![class!(NSData), dataWithBytes: picture.as_ptr() length: picture.len()];
        let image: *mut Object = msg_send![class!(NSImage), alloc];
        let image: *mut Object = msg_send![image, initWithData: data];
        if !image.is_null() {
            let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
            let () = msg_send![app, setApplicationIconImage: image];
            let () = msg_send![image, release];
        }
    }
}

/// macOS: the chosen icon on the app itself, so Finder, Launchpad and a Dock icon kept while
/// Keycove is closed show it too. A custom icon is a Finder icon file (`Icon\r`) at the bundle's
/// root: the app still launches, though a strict `codesign --verify` then reports it as unsealed.
/// An update (a fresh bundle) comes back with the default until the next launch puts the choice back. `changed`: the user just picked one; otherwise only a missing one is set.
/// Skipped when the app folder isn't writable. Elsewhere a no-op.
pub fn set_bundle_icon(changed: bool) {
    #[cfg(target_os = "macos")]
    {
        use objc::runtime::{BOOL, Object};
        use objc::{class, msg_send, sel, sel_impl};
        let icon = crate::app_icon::current();
        let default = icon.id == crate::app_icon::DEFAULT;
        // SAFETY: AppKit calls on the main thread; strings and images are released after use.
        unsafe {
            let bundle: *mut Object = msg_send![class!(NSBundle), mainBundle];
            let path: *mut Object = msg_send![bundle, bundlePath];
            if path.is_null() {
                return;
            }
            let utf8: *const std::os::raw::c_char = msg_send![path, UTF8String];
            if utf8.is_null() {
                return;
            }
            let folder = std::path::PathBuf::from(std::ffi::CStr::from_ptr(utf8).to_string_lossy().into_owned());
            if folder.extension().is_none_or(|extension| extension != "app") {
                return;
            }
            let custom = folder.join("Icon\r").exists();
            if !changed && (default || custom) {
                return;
            }
            let workspace: *mut Object = msg_send![class!(NSWorkspace), sharedWorkspace];
            let image: *mut Object = if default {
                std::ptr::null_mut()
            } else {
                let data: *mut Object =
                    msg_send![class!(NSData), dataWithBytes: icon.picture.as_ptr() length: icon.picture.len()];
                let image: *mut Object = msg_send![class!(NSImage), alloc];
                msg_send![image, initWithData: data]
            };
            if !default && image.is_null() {
                return;
            }
            let _: BOOL = msg_send![workspace, setIcon: image forFile: path options: 0usize];
            if !image.is_null() {
                let () = msg_send![image, release];
            }
        }
    }
    let _ = changed;
}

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

/// Closes like Alt+F4 so the close handler decides between tray and quit.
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

/// Sets the chosen app icon: the window's (small and large, at its DPI) and the shortcuts' on Windows, the dock's on macOS,
/// the launcher's on Linux.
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
        // SAFETY: the window belongs to this thread; the id names an icon embedded by build.rs.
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
        crate::shortcuts::follow_app_icon(hwnd.0 as isize);
    }
    #[cfg(target_os = "macos")]
    set_dock_icon();
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Err(error) = launcher_icon() {
        crate::problems::note("app", "launcher-icon", error);
    }
    #[cfg(not(windows))]
    let _ = window;
}

/// Linux: docks, the app grid and the taskbar take the icon named in keycove.desktop (the window's
/// app id), `keycove`, from the icon theme, not from the window. Puts the chosen picture under that
/// name in the user's icon theme, which wins over a package's, then refreshes the theme cache: GNOME
/// Shell then reloads every `keycove` icon it shows, the running window's included.
#[cfg(all(unix, not(target_os = "macos")))]
fn launcher_icon() -> Result<(), String> {
    use base64::Engine;
    // Demo runs use a throwaway profile and must leave the real launcher alone.
    #[cfg(debug_assertions)]
    if crate::demo::enabled() {
        return Ok(());
    }
    let icon = crate::app_icon::current();
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).ok_or("home folder")?;
    let data = std::env::var_os("XDG_DATA_HOME").map(std::path::PathBuf::from).filter(|dir| dir.is_absolute());
    let data = data.unwrap_or_else(|| home.join(".local/share"));
    let theme = data.join("icons/hicolor");
    let png = theme.join("128x128/apps/keycove.png");
    // A package also installs a scalable keycove.svg, which beats any PNG size: the user's copy has to
    // be an SVG too. It wraps the PNG.
    let svg = theme.join("scalable/apps/keycove.svg");
    if std::fs::read(&png).is_ok_and(|bytes| bytes == icon.picture) && svg.exists() {
        return Ok(());
    }
    let wrapped = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"128\" height=\"128\" viewBox=\"0 0 128 128\"><image width=\"128\" height=\"128\" xlink:href=\"data:image/png;base64,{}\"/></svg>\n",
        base64::engine::general_purpose::STANDARD.encode(icon.picture)
    );
    for (path, bytes) in [(&png, icon.picture.to_vec()), (&svg, wrapped.into_bytes())] {
        let folder = path.parent().ok_or("icon folder")?;
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        let temp = path.with_extension("tmp");
        std::fs::write(&temp, bytes).map_err(|error| error.to_string())?;
        std::fs::rename(&temp, path).map_err(|error| error.to_string())?;
    }
    // Other sizes would still show the old picture.
    if let Ok(sizes) = std::fs::read_dir(&theme) {
        for size in sizes.flatten() {
            let old = size.path().join("apps/keycove.png");
            if old != png && old.exists() {
                let _ = std::fs::remove_file(old);
            }
        }
    }
    // Earlier builds pointed the entry at a file of their own.
    let _ = std::fs::remove_dir_all(data.join("keycove/app-icons"));
    // A stale cache hides the new files; without the tool, no cache is better than an old one.
    let cached = std::process::Command::new("gtk-update-icon-cache")
        .args(["--force", "--quiet", "--ignore-theme-index"])
        .arg(&theme)
        .status()
        .is_ok_and(|status| status.success());
    if !cached {
        let _ = std::fs::remove_file(theme.join("icon-theme.cache"));
    }
    entry_named_keycove(&data)
}

/// The user's keycove.desktop with `Icon=keycove`, rewritten so the shell rereads it (and with it the
/// icon theme) now rather than at the next login.
#[cfg(all(unix, not(target_os = "macos")))]
fn entry_named_keycove(data: &std::path::Path) -> Result<(), String> {
    let path = data.join("applications/keycove.desktop");
    let entry = match std::fs::read_to_string(&path) {
        Ok(entry) => entry,
        // Installed by a package: its entry already says Icon=keycove; a copy would only go stale.
        Err(_) if std::path::Path::new("/usr/share/applications/keycove.desktop").exists() => return Ok(()),
        Err(_) => {
            let exe = std::env::current_exe().map_err(|error| error.to_string())?;
            let exe = exe.to_str().ok_or("app path")?;
            let quoted: String =
                exe.chars().flat_map(|c| if matches!(c, '"' | '`' | '$' | '\\') { vec!['\\', c] } else { vec![c] }).collect();
            format!(
                "[Desktop Entry]\nType=Application\nName=Keycove\nComment=Password manager and authenticator\nExec=\"{quoted}\"\nIcon=keycove\nTerminal=false\nCategories=Utility;Security;\nStartupWMClass=keycove\n"
            )
        }
    };
    let mut done = false;
    let mut lines: Vec<String> = Vec::new();
    for line in entry.lines() {
        // The first Icon= belongs to [Desktop Entry]; actions keep theirs.
        if !done && line.starts_with("Icon=") {
            lines.push("Icon=keycove".to_owned());
            done = true;
        } else {
            lines.push(line.to_owned());
        }
    }
    if !done {
        let at = lines.iter().position(|line| line.trim() == "[Desktop Entry]").map_or(lines.len(), |at| at + 1);
        lines.insert(at, "Icon=keycove".to_owned());
    }
    std::fs::create_dir_all(path.parent().ok_or("applications folder")?).map_err(|error| error.to_string())?;
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, lines.join("\n") + "\n").map_err(|error| error.to_string())?;
    std::fs::rename(&temp, &path).map_err(|error| error.to_string())
}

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

/// Native (tray) menus follow the dark theme.
#[cfg(windows)]
pub fn dark_menus() {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::core::{PCSTR, w};
    // SAFETY: uxtheme exports SetPreferredAppMode (135) and FlushMenuThemes (136) since 1903.
    // Earlier builds have AllowDarkModeForApp(BOOL) at 135, which a non-zero argument also enables.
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

/// The family name of the MSIX package (the Microsoft Store) this copy runs from.
#[cfg(windows)]
pub fn package_family() -> Option<String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentPackageFamilyName(length: *mut u32, name: *mut u16) -> i32;
    }
    let mut name = [0u16; 128];
    let mut length = name.len() as u32;
    // SAFETY: the buffer holds `length` units; family names have at most 64 and a NUL.
    let status = unsafe { GetCurrentPackageFamilyName(&mut length, name.as_mut_ptr()) };
    (status == 0).then(|| String::from_utf16_lossy(&name[..(length as usize).saturating_sub(1)]))
}

/// Where browsers should look for `exe`, a program beside this one. A Store package's folder changes
/// with every update; its execution alias (scripts/msix) stays.
#[cfg(windows)]
pub fn lasting_path(exe: std::path::PathBuf) -> std::path::PathBuf {
    let alias = || execution_alias(&dirs::data_local_dir()?, &package_family()?, &exe);
    alias().unwrap_or(exe)
}

/// `None` when the alias is switched off in Windows' settings.
#[cfg(windows)]
fn execution_alias(local: &std::path::Path, family: &str, exe: &std::path::Path) -> Option<std::path::PathBuf> {
    let alias = local.join(r"Microsoft\WindowsApps").join(family).join(exe.file_name()?);
    // Aliases can't be opened as files, so `exists` would miss them.
    alias.symlink_metadata().is_ok().then_some(alias)
}

/// Sign-in command: this executable, hidden in the tray.
#[cfg(windows)]
fn autostart_command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\" {}", exe.display(), crate::shell::BACKGROUND_ARGUMENT))
}

#[cfg(windows)]
fn read_run_value() -> Option<String> {
    registry_value(RUN_KEY, RUN_VALUE)
}

/// A string value under HKCU.
#[cfg(windows)]
pub fn registry_value(key: &str, name: &str) -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::HSTRING;
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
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

/// e.g. "Windows 11 Pro 24H2 (build 26100.2605) · x64".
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

/// Windows version from the registry. `ProductName` says "Windows 10" on 11, so the build decides.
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

pub fn autostart_enabled() -> bool {
    #[cfg(debug_assertions)]
    if crate::demo::enabled() {
        return false;
    }
    #[cfg(windows)]
    return if package_family().is_some() { crate::startup_task::enabled() } else { read_run_value().is_some() };
    #[cfg(not(windows))]
    autostart_file().is_some_and(|file| file.exists())
}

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
        // Exec key quoting: escape backslashes, quotes, dollars and backticks.
        let quoted: String = exe.chars().flat_map(|c| if matches!(c, '"' | '`' | '$' | '\\') { vec!['\\', c] } else { vec![c] }).collect();
        Some(format!(
            "[Desktop Entry]\nType=Application\nName=Keycove\nExec=\"{quoted}\" {}\nX-GNOME-Autostart-enabled=true\nNoDisplay=true\n",
            crate::shell::BACKGROUND_ARGUMENT
        ))
    }
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    // A debug build would register a file in target/debug.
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
        if package_family().is_some() {
            return crate::startup_task::set(on);
        }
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

/// Points the sign-in entry at this copy after the folder moved.
pub fn refresh_autostart() {
    // The first Store version wrote a Run entry too. An installed copy's entry stays.
    #[cfg(all(windows, not(debug_assertions)))]
    if let Some(family) = package_family() {
        let folder = format!(r"\WindowsApps\{}_", family.split('_').next().unwrap_or_default());
        if read_run_value().is_some_and(|current| current.contains(&folder)) && crate::startup_task::set(true).is_ok() {
            remove_registry_value(RUN_KEY, RUN_VALUE);
        }
        return;
    }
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

/// Gives memory back while nothing is shown: free heap blocks are released and the working set
/// is emptied, so pages come back only when used. Locked pages (secrets) stay in RAM.
pub fn trim_memory() {
    #[cfg(windows)]
    {
        use windows::Win32::System::Memory::{GetProcessHeap, HeapCompact, HEAP_FLAGS};
        use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
        // SAFETY: the process heap and pseudo-handle are always valid; (-1, -1) empties the working set.
        unsafe {
            if let Ok(heap) = GetProcessHeap() {
                HeapCompact(heap, HEAP_FLAGS(0));
            }
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: glibc call with no pointers.
    unsafe {
        libc::malloc_trim(0);
    }
}

/// True while the lock screen is up (Win+L, screen saver lock, user switch).
pub fn session_locked() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::System::StationsAndDesktops::{
            CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_SWITCHDESKTOP, OpenInputDesktop, SwitchDesktop,
        };
        // SAFETY: the handle is closed before returning. The secure desktop cannot be opened.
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

/// macOS: the screen is locked or another user has it.
#[cfg(target_os = "macos")]
fn mac_session_locked() -> bool {
    use objc::runtime::{BOOL, NO, Object, YES};
    use objc::{class, msg_send, sel, sel_impl};
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGSessionCopyCurrentDictionary() -> *mut Object;
    }
    // SAFETY: the dictionary is owned (Copy) and released; toll-free bridged, values are NSNumbers.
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

/// Linux: logind, the desktop's screen saver, or `loginctl lock-session`.
#[cfg(all(unix, not(target_os = "macos")))]
fn linux_session_locked() -> bool {
    session_lock::locked()
}

/// Linux: false when nothing here says whether the screen is locked.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn lock_is_noticed() -> bool {
    session_lock::noticed()
}

/// Match rules don't stop a signal sent straight to us: only what the owner of `service` sent counts.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn sent_by(bus: &zbus::blocking::Connection, header: &zbus::message::Header<'_>, service: &str) -> bool {
    let Some(sender) = header.sender() else {
        return false;
    };
    let owner = zbus::blocking::fdo::DBusProxy::new(bus)
        .ok()
        .and_then(|proxy| proxy.get_name_owner(zbus::names::BusName::try_from(service).ok()?).ok());
    owner.is_some_and(|owner| owner.as_str() == sender.as_str())
}

/// Asked on threads of their own: a service that hangs must not hold up the window.
#[cfg(all(unix, not(target_os = "macos")))]
mod session_lock {
    use std::sync::Once;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use zbus::blocking::{Connection, MessageIterator, Proxy};

    const LOGIND: &str = "org.freedesktop.login1";
    const SESSION: &str = "org.freedesktop.login1.Session";
    /// KDE and others, then GNOME.
    const SAVERS: [(&str, &str); 2] = [
        ("org.freedesktop.ScreenSaver", "/org/freedesktop/ScreenSaver"),
        ("org.gnome.ScreenSaver", "/org/gnome/ScreenSaver"),
    ];
    const POLL: Duration = Duration::from_secs(1);
    const RETRY: Duration = Duration::from_secs(30);

    static HINT: AtomicBool = AtomicBool::new(false);
    static SAVER: AtomicBool = AtomicBool::new(false);
    /// Someone asked for a lock; screen lockers that follow it don't always tell logind.
    static ASKED: AtomicBool = AtomicBool::new(false);
    static LOGIND_ANSWERS: AtomicBool = AtomicBool::new(false);
    static SAVER_ANSWERS: AtomicBool = AtomicBool::new(false);

    pub fn locked() -> bool {
        static START: Once = Once::new();
        START.call_once(|| {
            for (name, work) in [("keycove-logind", logind as fn()), ("keycove-saver", saver), ("keycove-lock", requests)] {
                let _ = std::thread::Builder::new().name(name.into()).spawn(move || {
                    loop {
                        work();
                        std::thread::sleep(RETRY);
                    }
                });
            }
        });
        let asked = ASKED.swap(false, Ordering::SeqCst);
        asked || HINT.load(Ordering::SeqCst) || SAVER.load(Ordering::SeqCst)
    }

    pub fn noticed() -> bool {
        LOGIND_ANSWERS.load(Ordering::SeqCst) || SAVER_ANSWERS.load(Ordering::SeqCst)
    }

    /// Returns when the bus or logind is gone.
    fn logind() {
        if let Ok(bus) = Connection::system()
            && let Ok(session) = Proxy::new(&bus, LOGIND, "/org/freedesktop/login1/session/auto", SESSION)
        {
            while let Ok(hint) = session.get_property::<bool>("LockedHint") {
                HINT.store(hint, Ordering::SeqCst);
                LOGIND_ANSWERS.store(true, Ordering::SeqCst);
                std::thread::sleep(POLL);
            }
        }
        HINT.store(false, Ordering::SeqCst);
        LOGIND_ANSWERS.store(false, Ordering::SeqCst);
    }

    fn saver() {
        let Ok(bus) = Connection::session() else {
            return;
        };
        let Ok(names) = zbus::blocking::fdo::DBusProxy::new(&bus) else {
            return;
        };
        // Only one that runs: asking would start the others.
        let running = SAVERS
            .into_iter()
            .filter(|(name, _)| zbus::names::BusName::try_from(*name).is_ok_and(|name| names.name_has_owner(name).unwrap_or(false)));
        for (name, path) in running {
            let Ok(proxy) = Proxy::new(&bus, name, path, name) else {
                continue;
            };
            while let Ok(active) = proxy.call::<_, _, bool>("GetActive", &()) {
                SAVER.store(active, Ordering::SeqCst);
                SAVER_ANSWERS.store(true, Ordering::SeqCst);
                std::thread::sleep(POLL);
            }
        }
        SAVER.store(false, Ordering::SeqCst);
        SAVER_ANSWERS.store(false, Ordering::SeqCst);
    }

    /// `loginctl lock-session`.
    fn requests() {
        let Ok(bus) = Connection::system() else {
            return;
        };
        let own = Proxy::new(&bus, LOGIND, "/org/freedesktop/login1/session/auto", SESSION)
            .and_then(|session| session.get_property::<String>("Id"))
            .and_then(|id| {
                let manager = Proxy::new(&bus, LOGIND, "/org/freedesktop/login1", "org.freedesktop.login1.Manager")?;
                manager.call::<_, _, zbus::zvariant::OwnedObjectPath>("GetSession", &(id,))
            });
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(LOGIND)
            .and_then(|rule| rule.interface(SESSION))
            .and_then(|rule| rule.member("Lock"))
            .map(|rule| rule.build());
        let (Ok(own), Ok(rule)) = (own, rule) else {
            return;
        };
        let Ok(messages) = MessageIterator::for_match_rule(rule, &bus, Some(8)) else {
            return;
        };
        for message in messages.flatten() {
            let header = message.header();
            if header.path().is_some_and(|path| path.as_str() == own.as_str()) && super::sent_by(&bus, &header, LOGIND) {
                ASKED.store(true, Ordering::SeqCst);
            }
        }
    }
}

/// Blocks crash dumps (they hold decrypted memory) and same-user memory reads of this process.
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
        crate::problems::note("harden", "process-access", error);
    }
    #[cfg(windows)]
    block_injection();
    #[cfg(unix)]
    {
        // Linux ignores 0 when a program collects the dumps (systemd-coredump, apport); 1 stops those too.
        let limit = if cfg!(target_os = "linux") { 1 } else { 0 };
        let none = libc::rlimit { rlim_cur: limit, rlim_max: limit };
        // SAFETY: plain calls about this process. No core files, which would hold decrypted memory.
        // Linux stays dumpable: keycove-host checks this app through /proc/<pid>/exe.
        unsafe {
            let _ = libc::setrlimit(libc::RLIMIT_CORE, &none);
        }
        // Should a dump be piped to a crash handler anyway, it holds no memory.
        #[cfg(target_os = "linux")]
        let _ = std::fs::write("/proc/self/coredump_filter", "0");
        // No debugger can attach to a release build.
        #[cfg(all(target_os = "macos", not(debug_assertions)))]
        // SAFETY: PT_DENY_ATTACH takes no address or data.
        unsafe {
            let _ = libc::ptrace(libc::PT_DENY_ATTACH, 0, std::ptr::null_mut(), 0);
        }
    }
}

/// Blocks code injection: no hook/AppInit/LSP/legacy IME DLLs, and DLLs load only from System32
/// and the app folder (not cwd, PATH, shares or low-integrity paths). Best effort per step.
#[cfg(windows)]
fn block_injection() {
    use windows::Win32::System::LibraryLoader::{
        LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
    };
    use windows::Win32::System::Threading::{
        PROCESS_MITIGATION_POLICY, ProcessExtensionPointDisablePolicy, ProcessImageLoadPolicy,
        SetProcessMitigationPolicy,
    };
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
            crate::problems::note("harden", name, error);
        }
    };
    // SAFETY: plain call; only changes where later loads look.
    if let Err(error) = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_APPLICATION_DIR) } {
        crate::problems::note("harden", "dll-search", error);
    }
    set(ProcessExtensionPointDisablePolicy, DISABLE_EXTENSION_POINTS, "extension point policy");
    set(ProcessImageLoadPolicy, NO_REMOTE_IMAGES | NO_LOW_LABEL_IMAGES | PREFER_SYSTEM32_IMAGES, "image load policy");
}

/// Process DACL: user may only query, wait and terminate; SYSTEM keeps full access. Blocks
/// same-user memory access and injection. The owner can still rewrite the DACL.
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

    // Terminate and query rights let Task Manager end it and the bridge identify the pipe owner.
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

/// Seals `data` to this computer: TPM key if present (`tpm.rs`), else DPAPI (any same-user app).
#[cfg(windows)]
pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    if crate::tpm::available() {
        match crate::tpm::protect(data) {
            Ok(sealed) => return Ok(sealed),
            Err(reason) => crate::problems::note("tpm", "seal", reason),
        }
    }
    dpapi_protect(data)
}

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

/// macOS seals with a device key kept in the keychain (`keychain.rs`).
#[cfg(target_os = "macos")]
pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    crate::keychain::protect(data)
}

#[cfg(target_os = "macos")]
pub fn unprotect(data: &[u8]) -> Result<keycove_crypto::SecretBytes, String> {
    crate::keychain::unprotect(data)
}

/// The file was written unsealed and should be sealed now.
pub fn is_unprotected(data: &[u8]) -> bool {
    #[cfg(unix)]
    return crate::keychain::is_plain(data) && crate::keychain::available();
    // DPAPI-sealed before the TPM key existed or while it was unavailable.
    #[cfg(windows)]
    return !crate::tpm::is_sealed(data) && crate::tpm::available();
    #[cfg(not(any(unix, windows)))]
    {
        let _ = data;
        false
    }
}

/// Linux seals with a device key in the desktop keyring. Without one nothing is kept: the Secret Key
/// is typed at each unlock and sync signs in again, rather than lying on disk in the clear.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    if crate::keychain::available() {
        crate::keychain::protect(data)
    } else {
        Err(keycove_i18n::t("No desktop keyring is running, so Keycove keeps nothing secret on this computer").into())
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn unprotect(data: &[u8]) -> Result<keycove_crypto::SecretBytes, String> {
    crate::keychain::unprotect(data)
}

/// Seconds a copied secret stays (the setting), for [`copy_and_wipe`].
static CLIPBOARD_SECONDS: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(keycove_core::settings::CLIPBOARD_SECONDS);

pub fn set_clipboard_seconds(seconds: u32) {
    CLIPBOARD_SECONDS.store(seconds, std::sync::atomic::Ordering::Relaxed);
}

/// [`copy_secret`] with the wipe planned, for text fields that hold secrets.
pub fn copy_and_wipe(text: &str, cx: &mut gpui::App) {
    let Some(token) = copy_secret(text, cx) else {
        return;
    };
    let seconds = CLIPBOARD_SECONDS.load(std::sync::atomic::Ordering::Relaxed);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_secs(u64::from(seconds))).await;
        let _ = cx.update(|cx| clear_clipboard_if_unchanged(token, cx));
    })
    .detach();
}

/// Copies a secret excluded from clipboard history and cloud clipboard (Windows) or marked concealed
/// for clipboard managers (macOS). Returns a wipe token; `None` when another program holds the
/// clipboard, which must not end in a plain copy.
pub fn copy_secret(text: &str, cx: &mut gpui::App) -> Option<u32> {
    #[cfg(windows)]
    {
        let _ = &cx;
        let sequence = windows_clipboard::copy(text)?;
        PENDING_CLIPBOARD.store(sequence, std::sync::atomic::Ordering::SeqCst);
        Some(sequence)
    }
    #[cfg(not(windows))]
    {
        #[cfg(target_os = "macos")]
        {
            let _ = &cx;
            mac_pasteboard::copy(text);
        }
        // With the hint clipboard managers honour where the session allows it; else as plain text.
        #[cfg(not(target_os = "macos"))]
        {
            WIPE_WAITS.store(false, std::sync::atomic::Ordering::SeqCst);
            if !linux_clipboard::copy(text) {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_owned()));
            }
        }
        let token = NEXT_COPY.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if let Ok(mut pending) = PENDING_COPY.lock() {
            *pending = Some((token, copy_digest(text)));
        }
        Some(token)
    }
}

/// Token of the last unwiped secret copy (0: none).
#[cfg(windows)]
static PENDING_CLIPBOARD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The last unwiped copy: its token and a digest of the text, to tell it is still on the clipboard.
#[cfg(not(windows))]
static PENDING_COPY: std::sync::Mutex<Option<(u32, [u8; 32])>> = std::sync::Mutex::new(None);
#[cfg(not(windows))]
static NEXT_COPY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

#[cfg(not(windows))]
fn copy_digest(text: &str) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    // Read back from Wayland, line breaks come without the CR.
    let text = zeroize::Zeroizing::new(text.replace("\r\n", "\n"));
    Sha256::digest(text.as_bytes()).into()
}

/// A wipe came due while Wayland let us neither read nor write the clipboard ([`retry_clipboard_wipe`]).
#[cfg(all(unix, not(target_os = "macos")))]
static WIPE_WAITS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Wayland gives the clipboard only to a focused window. The copy stays pending until one of ours is.
#[cfg(not(windows))]
fn must_wait(cx: &gpui::App) -> bool {
    #[cfg(not(target_os = "macos"))]
    {
        let waits = std::env::var_os("WAYLAND_DISPLAY").is_some() && cx.active_window().is_none() && !linux_clipboard::serving();
        WIPE_WAITS.store(waits, std::sync::atomic::Ordering::SeqCst);
        waits
    }
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        false
    }
}

/// A Keycove window got the focus: does the wipe that had to wait.
pub fn retry_clipboard_wipe(cx: &mut gpui::App) {
    #[cfg(all(unix, not(target_os = "macos")))]
    if WIPE_WAITS.load(std::sync::atomic::Ordering::SeqCst) {
        clear_pending_clipboard(cx);
    }
    let _ = cx;
}

/// Empties the clipboard if it still holds the copy `digest` was made from.
#[cfg(not(windows))]
fn clear_if_holds(digest: [u8; 32], cx: &mut gpui::App) -> bool {
    // Our own wl-copy serves it: ending that empties the clipboard, focused or not.
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(held) = linux_clipboard::stop_serving() {
        return held;
    }
    let current = cx.read_from_clipboard().and_then(|item| item.text());
    let holds = current.as_deref().is_some_and(|text| copy_digest(text) == digest);
    if let Some(mut text) = current {
        zeroize::Zeroize::zeroize(&mut text);
    }
    if !holds {
        return false;
    }
    #[cfg(target_os = "macos")]
    mac_pasteboard::clear();
    #[cfg(not(target_os = "macos"))]
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new()));
    true
}

/// The copy stays pending while another program holds the clipboard, and is tried again.
#[cfg(windows)]
fn wipe_windows(token: u32, cx: &mut gpui::App) -> bool {
    use std::sync::atomic::Ordering;
    const TRIES: u32 = 60;
    let done = move |cleared: Option<bool>| {
        if cleared.is_some() {
            let _ = PENDING_CLIPBOARD.compare_exchange(token, 0, Ordering::SeqCst, Ordering::SeqCst);
        }
        cleared
    };
    if let Some(cleared) = done(windows_clipboard::clear_if(token)) {
        return cleared;
    }
    cx.spawn(async move |cx| {
        for _ in 0..TRIES {
            cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
            if PENDING_CLIPBOARD.load(Ordering::SeqCst) != token || done(windows_clipboard::clear_if(token)).is_some() {
                break;
            }
        }
    })
    .detach();
    false
}

/// Empties the clipboard if it still holds our copy. Returns whether it did.
pub fn clear_clipboard_if_unchanged(token: u32, cx: &mut gpui::App) -> bool {
    #[cfg(windows)]
    if token != 0 {
        return wipe_windows(token, cx);
    }
    #[cfg(not(windows))]
    if PENDING_COPY.lock().is_ok_and(|pending| pending.is_some_and(|(kept, _)| kept == token)) && must_wait(cx) {
        return false;
    }
    #[cfg(not(windows))]
    {
        let digest = match PENDING_COPY.lock() {
            Ok(mut pending) => match *pending {
                Some((pending_token, digest)) if pending_token == token => {
                    *pending = None;
                    Some(digest)
                }
                _ => None,
            },
            Err(_) => None,
        };
        if let Some(digest) = digest {
            return clear_if_holds(digest, cx);
        }
    }
    let _ = (token, cx);
    false
}

/// Wipes the last copied secret if still on the clipboard. Used on lock and quit.
pub fn clear_pending_clipboard(cx: &mut gpui::App) -> bool {
    #[cfg(windows)]
    {
        let token = PENDING_CLIPBOARD.load(std::sync::atomic::Ordering::SeqCst);
        if token != 0 {
            return wipe_windows(token, cx);
        }
    }
    #[cfg(not(windows))]
    if PENDING_COPY.lock().is_ok_and(|pending| pending.is_some()) && must_wait(cx) {
        return false;
    }
    #[cfg(not(windows))]
    {
        let digest = PENDING_COPY.lock().ok().and_then(|mut pending| pending.take()).map(|(_, digest)| digest);
        if let Some(digest) = digest {
            return clear_if_holds(digest, cx);
        }
    }
    false
}

/// The clipboard with `x-kde-passwordManagerHint: secret`, which Klipper and other clipboard
/// managers take as "keep out of the history". GPUI can't add a type, so: `wl-copy` on Wayland
/// (`--sensitive` from wl-clipboard 2.3), kept as a child so ending it wipes the clipboard, and a
/// selection owner of our own on X11, which GPUI reads and clears.
#[cfg(all(unix, not(target_os = "macos")))]
mod linux_clipboard {
    use std::io::Write;
    use std::process::{Command, Stdio};

    const HINT: &str = "x-kde-passwordManagerHint";

    /// `false` when neither way is open; the caller copies plainly then.
    pub fn copy(text: &str) -> bool {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            return wayland(text);
        }
        #[cfg(target_os = "linux")]
        if std::env::var_os("DISPLAY").is_some() {
            return x11::copy(text);
        }
        false
    }

    /// Asked once: older wl-copy builds don't know the flag.
    fn sensitive_wl_copy() -> bool {
        static KNOWN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *KNOWN.get_or_init(|| {
            Command::new("wl-copy").arg("--help").stdin(Stdio::null()).output().is_ok_and(|output| {
                let said = [output.stdout, output.stderr].concat();
                String::from_utf8_lossy(&said).contains("--sensitive")
            })
        })
    }

    /// The wl-copy that serves our last copy. It ends by itself once something else is copied.
    static SERVING: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);

    fn wayland(text: &str) -> bool {
        let mut command = Command::new("wl-copy");
        command.arg("--foreground");
        if sensitive_wl_copy() {
            command.arg("--sensitive");
        }
        let Ok(mut child) = command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else {
            return false;
        };
        let written = child.stdin.take().is_some_and(|mut stdin| stdin.write_all(text.as_bytes()).is_ok());
        // One that can't reach the clipboard ends right away.
        std::thread::sleep(std::time::Duration::from_millis(40));
        if !written || !matches!(child.try_wait(), Ok(None)) {
            let _ = child.kill();
            let _ = child.wait();
            return false;
        }
        let before = SERVING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).replace(child);
        if let Some(mut before) = before {
            let _ = before.kill();
            let _ = before.wait();
        }
        true
    }

    pub fn serving() -> bool {
        SERVING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).is_some()
    }

    /// `None` when the last copy wasn't served by wl-copy, else whether it was still on the clipboard.
    pub fn stop_serving() -> Option<bool> {
        let mut child = SERVING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take()?;
        let held = matches!(child.try_wait(), Ok(None));
        let _ = child.kill();
        let _ = child.wait();
        Some(held)
    }

    #[cfg(target_os = "linux")]
    mod x11 {
        use super::HINT;
        use x11rb::connection::Connection;
        use x11rb::protocol::Event;
        use x11rb::protocol::xproto::{
            AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, PropMode, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent,
            WindowClass,
        };
        use x11rb::wrapper::ConnectionExt as _;
        use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME, NONE};
        use zeroize::Zeroizing;

        const TEXT_TYPES: [&str; 4] = ["UTF8_STRING", "STRING", "TEXT", "text/plain;charset=utf-8"];

        /// Owns CLIPBOARD from a hidden window on a thread of its own until another owner takes it.
        pub fn copy(text: &str) -> bool {
            let text = Zeroizing::new(text.as_bytes().to_vec());
            let Ok((conn, screen)) = x11rb::connect(None) else {
                return false;
            };
            let atom = |name: &str| conn.intern_atom(false, name.as_bytes()).ok()?.reply().ok().map(|reply| reply.atom);
            let (Some(clipboard), Some(targets), Some(hint), Some(utf8)) = (atom("CLIPBOARD"), atom("TARGETS"), atom(HINT), atom("UTF8_STRING"))
            else {
                return false;
            };
            let Some(text_types) = TEXT_TYPES.iter().map(|name| atom(name)).collect::<Option<Vec<_>>>() else {
                return false;
            };
            let root = conn.setup().roots[screen].root;
            let Ok(window) = conn.generate_id() else {
                return false;
            };
            let made = conn
                .create_window(COPY_DEPTH_FROM_PARENT, window, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new())
                .is_ok();
            let owned = made
                && conn.set_selection_owner(window, clipboard, CURRENT_TIME).is_ok()
                && conn.get_selection_owner(clipboard).ok().and_then(|cookie| cookie.reply().ok()).is_some_and(|reply| reply.owner == window);
            if !owned {
                let _ = conn.destroy_window(window);
                let _ = conn.flush();
                return false;
            }
            std::thread::spawn(move || {
                while let Ok(event) = conn.wait_for_event() {
                    match event {
                        Event::SelectionRequest(request) => {
                            // Old clients leave the property out: the target names it then.
                            let property = if request.property == NONE { request.target } else { request.property };
                            let answered = if request.target == targets {
                                let mut offered = vec![targets, hint];
                                offered.extend(&text_types);
                                conn.change_property32(PropMode::REPLACE, request.requestor, property, AtomEnum::ATOM, &offered).is_ok()
                            } else if request.target == hint {
                                conn.change_property8(PropMode::REPLACE, request.requestor, property, utf8, b"secret").is_ok()
                            } else if text_types.contains(&request.target) {
                                let kind = if request.target == text_types[1] { AtomEnum::STRING.into() } else { utf8 };
                                conn.change_property8(PropMode::REPLACE, request.requestor, property, kind, &text).is_ok()
                            } else {
                                false
                            };
                            let notify = SelectionNotifyEvent {
                                response_type: SELECTION_NOTIFY_EVENT,
                                sequence: 0,
                                time: request.time,
                                requestor: request.requestor,
                                selection: request.selection,
                                target: request.target,
                                property: if answered { property } else { NONE },
                            };
                            let _ = conn.send_event(false, request.requestor, EventMask::NO_EVENT, notify);
                            let _ = conn.flush();
                        }
                        // Someone else copied (or our own clear did): the text goes with this thread.
                        Event::SelectionClear(_) => break,
                        _ => {}
                    }
                }
                let _ = conn.destroy_window(window);
                let _ = conn.flush();
            });
            true
        }
    }
}

/// The general pasteboard, with the nspasteboard.org markers clipboard managers honour.
#[cfg(target_os = "macos")]
mod mac_pasteboard {
    use objc::runtime::{BOOL, Object};
    use objc::{class, msg_send, sel, sel_impl};
    use zeroize::Zeroize;

    /// Autoreleased.
    unsafe fn ns_string(text: &str) -> *mut Object {
        let mut bytes: Vec<u8> = text.bytes().filter(|byte| *byte != 0).collect();
        bytes.push(0);
        // SAFETY: a NUL-terminated buffer that outlives the call; NSString copies it.
        let string: *mut Object = unsafe { msg_send![class!(NSString), stringWithUTF8String: bytes.as_ptr()] };
        bytes.zeroize();
        string
    }

    pub fn copy(text: &str) {
        // SAFETY: AppKit calls on the main thread; every object is autoreleased or owned by AppKit.
        unsafe {
            let board: *mut Object = msg_send![class!(NSPasteboard), generalPasteboard];
            // NSPasteboardContentsCurrentHostOnly: not to other devices through Universal Clipboard.
            let _: isize = msg_send![board, prepareForNewContentsWithOptions: 1usize];
            let _: BOOL = msg_send![board, setString: ns_string(text) forType: ns_string("public.utf8-plain-text")];
            // Clipboard managers skip concealed and transient items instead of keeping them.
            for marker in ["org.nspasteboard.ConcealedType", "org.nspasteboard.TransientType"] {
                let _: BOOL = msg_send![board, setString: ns_string("") forType: ns_string(marker)];
            }
        }
    }

    pub fn clear() {
        // SAFETY: AppKit call on the main thread.
        unsafe {
            let board: *mut Object = msg_send![class!(NSPasteboard), generalPasteboard];
            let _: isize = msg_send![board, clearContents];
        }
    }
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

    /// Retries a busy clipboard: a secret must not fall back to the plain copy Win+V keeps.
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
                // Excludes the entry from Win+V history, cloud clipboard and monitors. The "Can…" formats hold
                // DWORD 0; the exclusion format's data is ignored. Listeners hear only on CloseClipboard.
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

    /// Empties the clipboard if its sequence is still `sequence`, and says whether it was. `None`: another
    /// app held it all along.
    pub fn clear_if(sequence: u32) -> Option<bool> {
        for attempt in 0..5 {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            // SAFETY: plain clipboard calls on this thread; the clipboard is closed again.
            unsafe {
                if GetClipboardSequenceNumber() != sequence {
                    return Some(false);
                }
                if OpenClipboard(HWND::default()).is_err() {
                    continue;
                }
                // Rechecked while the clipboard is held.
                let cleared = GetClipboardSequenceNumber() == sequence && EmptyClipboard().is_ok();
                let _ = CloseClipboard();
                return Some(cleared);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [f32; 2] = [480., 340.];
    const MARGIN: f32 = 20.;

    #[test]
    fn spots_in_a_plain_work_area() {
        // 1920x1080 at 100 %, 48 px taskbar at the bottom.
        let area = [0., 0., 1920., 1032.];
        assert_eq!(spot(area, 1., SIZE, (0., 0.), MARGIN), [20., 20., 480., 340.]);
        assert_eq!(spot(area, 1., SIZE, (0.5, 0.), MARGIN), [720., 20., 480., 340.]);
        assert_eq!(spot(area, 1., SIZE, (1., 0.), MARGIN), [1420., 20., 480., 340.]);
        assert_eq!(spot(area, 1., SIZE, (0., 1.), MARGIN), [20., 672., 480., 340.]);
        assert_eq!(spot(area, 1., SIZE, (1., 1.), MARGIN), [1420., 672., 480., 340.]);
    }

    #[test]
    fn keeps_clear_of_a_taskbar_on_the_left_or_top() {
        let left = [62., 0., 1858., 1080.];
        assert_eq!(spot(left, 1., SIZE, (0., 0.), MARGIN)[..2], [82., 20.]);
        assert_eq!(spot(left, 1., SIZE, (1., 1.), MARGIN)[..2], [1420., 720.]);
        let top = [0., 48., 1920., 1032.];
        assert_eq!(spot(top, 1., SIZE, (0.5, 0.), MARGIN)[..2], [720., 68.]);
        assert_eq!(spot(top, 1., SIZE, (0.5, 1.), MARGIN)[..2], [720., 720.]);
    }

    #[test]
    fn scales_on_a_monitor_left_of_and_above_the_main_one() {
        // 4K at 150 % left of and above the main monitor, 72 px taskbar on the right.
        let area = [-3840., -400., 3768., 2160.];
        let scale = 1.5;
        let [x, y, width, height] = spot(area, scale, SIZE, (1., 0.), MARGIN);
        assert_eq!([width, height], [720., 510.]);
        assert_eq!(x, -3840. + 3768. - 30. - 720.);
        assert_eq!(y, -400. + 30.);
        let [x, y, ..] = spot(area, scale, SIZE, (0., 1.), MARGIN);
        assert_eq!([x, y], [-3840. + 30., -400. + 2160. - 30. - 510.]);
        let [x, ..] = spot(area, scale, SIZE, (0.5, 0.), MARGIN);
        assert_eq!(x, -3840. + (3768. - 720.) / 2.);
    }

    #[test]
    fn pop_ups_open_beside_the_pointer() {
        let area = [0., 0., 1920., 1032.];
        let at = |x, y| beside(area, 1., [388., 208.], [x, y], 2., -2.);
        assert_eq!(at(400., 300.), [402., 302., 388., 208.]);
        // No room on the right, then none below.
        assert_eq!(at(1800., 300.)[..2], [1410., 302.]);
        assert_eq!(at(400., 1000.)[..2], [402., 826.]);
        // A second monitor to the left at 150%.
        assert_eq!(beside([-2880., 0., 2880., 1560.], 1.5, [388., 208.], [-2000., 90.], 2., -2.), [-1997., 93., 582., 312.]);
    }

    #[test]
    fn a_small_area_gives_up_the_margin_first() {
        // 500 px across: 10 px margins instead of 20.
        assert_eq!(spot([0., 0., 500., 360.], 1., SIZE, (1., 1.), MARGIN), [10., 10., 480., 340.]);
        assert_eq!(spot([100., 50., 300., 200.], 1., SIZE, (1., 1.), MARGIN)[..2], [100., 50.]);
    }

    #[cfg(windows)]
    #[test]
    fn a_store_package_is_named_by_its_alias() {
        let local = std::env::temp_dir().join(format!("keycove-alias-{}", std::process::id()));
        let exe = std::path::Path::new(r"C:\Program Files\WindowsApps\Keycove_1.1.2.0_x64__id\keycove-host.exe");
        assert_eq!(execution_alias(&local, "Keycove_id", exe), None);
        let folder = local.join(r"Microsoft\WindowsApps\Keycove_id");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("keycove-host.exe"), "").unwrap();
        assert_eq!(execution_alias(&local, "Keycove_id", exe), Some(folder.join("keycove-host.exe")));
        std::fs::remove_dir_all(&local).unwrap();
        // The tests run from no package.
        assert_eq!(lasting_path(exe.to_owned()), exe);
    }

    #[test]
    fn leaves_room_for_auto_hidden_taskbars() {
        let monitor = [0, 0, 1920, 1080];
        assert_eq!(keep_clear(monitor, monitor, Edge::Bottom, 48), [0, 0, 1920, 1032]);
        assert_eq!(keep_clear(monitor, monitor, Edge::Left, 62), [62, 0, 1920, 1080]);
        assert_eq!(keep_clear(monitor, monitor, Edge::Top, 48), [0, 48, 1920, 1080]);
        assert_eq!(keep_clear(monitor, monitor, Edge::Right, 62), [0, 0, 1858, 1080]);
        assert_eq!(keep_clear(monitor, [0, 0, 1920, 1000], Edge::Bottom, 48), [0, 0, 1920, 1000]);
        assert_eq!(keep_clear([-1920, -200, 0, 880], [-1920, -200, 0, 880], Edge::Left, 48), [-1872, -200, 0, 880]);
        assert_eq!(keep_clear(monitor, monitor, Edge::Bottom, 0), monitor);
        assert_eq!(keep_clear(monitor, monitor, Edge::Bottom, 900), monitor);
    }
}
