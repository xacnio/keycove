//! Operating-system calls GPUI does not offer: window backdrop and capture exclusion, crash-dump
//! opt-out, DPAPI for the device-held Secret Key, and a clipboard that keeps secrets out of
//! clipboard history.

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

/// Lets Windows 11 frost the desktop behind the window. Returns whether it did.
pub fn frost(window: &Window) -> bool {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window).filter(|_| transparency_enabled()) {
        use windows::Win32::Graphics::Dwm::{
            DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
            DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
        };
        use windows::Win32::UI::Controls::MARGINS;
        let dark = 1i32;
        let backdrop = DWMSBT_TRANSIENTWINDOW;
        let everywhere = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        // SAFETY: the values outlive the calls; the window belongs to this thread.
        return unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                std::ptr::from_ref(&dark).cast(),
                size_of_val(&dark) as u32,
            );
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

/// Screenshots, screen recordings and screen sharing see a black window.
pub fn exclude_from_capture(window: &Window) {
    // Demo runs are for looking at (and screenshotting) the interface.
    #[cfg(debug_assertions)]
    if crate::demo::enabled() {
        return;
    }
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window) {
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE,
        };
        // SAFETY: the window belongs to this thread.
        unsafe {
            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        }
    }
    let _ = window;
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
            return Err(format!("kayıt defteri: {key}"));
        }
        let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
        let bytes = std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2);
        let status = RegSetValueExW(handle, PCWSTR::null(), 0, REG_SZ, Some(bytes));
        let _ = RegCloseKey(handle);
        if status.is_err() {
            return Err(format!("kayıt defteri: {key}"));
        }
    }
    Ok(())
}

/// Brings the window to the front (for the browser asking to unlock or pair).
pub fn bring_to_front(window: &gpui::Window) {
    window.activate_window();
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
    #[cfg(not(windows))]
    false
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

/// Encrypts `data` so only this Windows user on this machine can decrypt it.
#[cfg(windows)]
pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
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
pub fn unprotect(data: &[u8]) -> Result<keycove_crypto::SecretBytes, String> {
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

/// Without DPAPI the key file relies on the user's file permissions alone.
#[cfg(not(windows))]
pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

#[cfg(not(windows))]
pub fn unprotect(data: &[u8]) -> Result<keycove_crypto::SecretBytes, String> {
    Ok(keycove_crypto::SecretBytes::from_slice(data))
}

/// Puts a secret on the clipboard, marked so Windows keeps it out of clipboard history and
/// cloud clipboard. Returns a token for [`clear_clipboard_if_unchanged`].
pub fn copy_secret(text: &str, cx: &mut gpui::App) -> u32 {
    #[cfg(windows)]
    if let Some(sequence) = windows_clipboard::copy(text) {
        return sequence;
    }
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_owned()));
    0
}

/// Empties the clipboard if it still holds what we put there.
pub fn clear_clipboard_if_unchanged(token: u32, cx: &mut gpui::App) {
    #[cfg(windows)]
    if token != 0 {
        windows_clipboard::clear_if(token);
        return;
    }
    let _ = (token, cx);
}

#[cfg(windows)]
mod windows_clipboard {
    use windows::Win32::Foundation::{HANDLE, HWND};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard,
        RegisterClipboardFormatW, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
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

    pub fn copy(text: &str) -> Option<u32> {
        let mut wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
        // SAFETY: each byte view covers exactly the vector it was made from.
        let text_bytes =
            unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };
        let zero = 0u32.to_le_bytes();
        let result = unsafe {
            if OpenClipboard(HWND::default()).is_err() {
                None
            } else {
                let _ = EmptyClipboard();
                let text_block = global(text_bytes);
                if let Some(block) = text_block {
                    let _ = SetClipboardData(u32::from(CF_UNICODETEXT.0), block);
                }
                // Keeps the entry out of Win+V history, cloud clipboard and clipboard monitors.
                for name in [
                    w!("ExcludeClipboardContentFromMonitorProcessing"),
                    w!("CanIncludeInClipboardHistory"),
                    w!("CanUploadToCloudClipboard"),
                ] {
                    let format = RegisterClipboardFormatW(name);
                    if format != 0
                        && let Some(block) = global(&zero) {
                            let _ = SetClipboardData(format, block);
                        }
                }
                let _ = CloseClipboard();
                text_block.map(|_| GetClipboardSequenceNumber())
            }
        };
        wide.zeroize();
        result
    }

    pub fn clear_if(sequence: u32) {
        // SAFETY: plain clipboard calls on this thread.
        unsafe {
            if GetClipboardSequenceNumber() != sequence {
                return;
            }
            if OpenClipboard(HWND::default()).is_ok() {
                let _ = EmptyClipboard();
                let _ = CloseClipboard();
            }
        }
    }
}
