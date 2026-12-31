// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! The chosen app icon on this copy's Windows shortcuts: Start menu, desktop and taskbar pins. The taskbar
//! shows a running program under its Start menu shortcut's icon, not the window's.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_PublicDesktop, FOLDERID_UserPinned, IShellLinkW, ITaskbarList,
    KF_FLAG_DEFAULT, SHCNE_UPDATEITEM, SHCNF_FLUSH, SHCNF_PATHW, SHChangeNotify, SHGetKnownFolderPath, ShellLink, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindowVisible};
use windows::core::{HSTRING, Interface};

/// Folders below a shortcut folder that are looked into: Start menu groups.
const DEPTH: usize = 2;

/// Puts the current icon on the shortcuts, off the UI thread. `window` is Keycove's own (0: none).
pub fn follow_app_icon(window: isize) {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    // Demo runs must leave the real shortcuts alone.
    #[cfg(debug_assertions)]
    if crate::demo::enabled() {
        return;
    }
    // The Store's Start menu entry is no shortcut: its icon is the package's.
    if crate::platform::package_family().is_some() {
        return;
    }
    std::thread::spawn(move || {
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        // SAFETY: this thread's own apartment, left again below once every COM object is gone.
        let entered = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        if let Err(error) = follow(HWND(window as *mut _)) {
            crate::problems::note("app", "shortcut-icon", error);
        }
        if entered {
            // SAFETY: pairs with the call above.
            unsafe { CoUninitialize() };
        }
    });
}

fn follow(window: HWND) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let icon = crate::app_icon::current();
    // The program's own icon is the default one; the others go by resource id.
    let index = if icon.id == crate::app_icon::DEFAULT { 0 } else { -i32::from(icon.resource) };
    let mut changed = false;
    let mut problem = None;
    for folder in [FOLDERID_Programs, FOLDERID_CommonPrograms, FOLDERID_Desktop, FOLDERID_PublicDesktop, FOLDERID_UserPinned] {
        // SAFETY: a query; Windows allocates the string and we free it.
        let folder = unsafe {
            let Ok(path) = SHGetKnownFolderPath(&folder, KF_FLAG_DEFAULT, None) else { continue };
            let folder = path.to_string().map(PathBuf::from);
            CoTaskMemFree(Some(path.0 as *const _));
            folder
        };
        let Ok(folder) = folder else { continue };
        for shortcut in shortcuts_in(&folder, DEPTH) {
            match dress(&shortcut, &exe, index) {
                Ok(done) => changed |= done,
                // One in a shared folder may need an administrator; the rest still follow.
                Err(error) => problem = Some(error.message()),
            }
        }
    }
    if changed {
        renew_taskbar_button(window);
    }
    problem.map_or(Ok(()), Err)
}

fn shortcuts_in(folder: &Path, depth: usize) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() && depth > 0 => found.extend(shortcuts_in(&path, depth - 1)),
            Ok(kind) if kind.is_file() && path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("lnk")) => found.push(path),
            _ => {}
        }
    }
    found
}

/// Sets icon `index` of `exe` on a shortcut to `exe`. Others, and one the user gave an icon from elsewhere,
/// stay as they are. True when it changed.
fn dress(shortcut: &Path, exe: &Path, index: i32) -> windows::core::Result<bool> {
    let file = HSTRING::from(shortcut);
    let mut text = [0u16; 1024];
    // SAFETY: COM calls on this thread; buffers and strings outlive them.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let stored: IPersistFile = link.cast()?;
        // A broken shortcut is not ours to report.
        if stored.Load(&file, STGM_READ).is_err() || link.GetPath(&mut text, std::ptr::null_mut(), 0).is_err() || !same_file(&read(&text), exe) {
            return Ok(false);
        }
        let mut now = 0;
        text.fill(0);
        link.GetIconLocation(&mut text, &mut now)?;
        let source = read(&text);
        let unset = source.as_os_str().is_empty();
        if (!unset && !same_file(&source, exe)) || now == index {
            return Ok(false);
        }
        link.SetIconLocation(&HSTRING::from(exe), index)?;
        stored.Save(&file, true)?;
        SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW | SHCNF_FLUSH, Some(file.as_ptr().cast()), None);
    }
    Ok(true)
}

fn read(text: &[u16]) -> PathBuf {
    let end = text.iter().position(|unit| *unit == 0).unwrap_or(text.len());
    PathBuf::from(String::from_utf16_lossy(&text[..end]))
}

fn same_file(one: &Path, other: &Path) -> bool {
    if one.file_name().map(|name| name.to_ascii_lowercase()) != other.file_name().map(|name| name.to_ascii_lowercase()) {
        return false;
    }
    match (one.canonicalize(), other.canonicalize()) {
        (Ok(one), Ok(other)) => one == other,
        _ => one.as_os_str().eq_ignore_ascii_case(other),
    }
}

/// The taskbar reads a button's icon when it adds the button: take ours off and put it back.
fn renew_taskbar_button(window: HWND) {
    // Explorer first takes in the changed shortcut.
    std::thread::sleep(Duration::from_millis(400));
    // SAFETY: only the taskbar's list changes; a stale handle is refused.
    unsafe {
        if window.is_invalid() || !IsWindowVisible(window).as_bool() {
            return;
        }
        let Ok(list) = CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_INPROC_SERVER) else { return };
        if list.HrInit().is_ok() && list.DeleteTab(window).is_ok() {
            let _ = list.AddTab(window);
            if GetForegroundWindow() == window {
                let _ = list.ActivateTab(window);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(path: &Path, target: &Path, icon: Option<(&Path, i32)>) {
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(&HSTRING::from(target)).unwrap();
            link.SetArguments(&HSTRING::from("--kept")).unwrap();
            if let Some((file, index)) = icon {
                link.SetIconLocation(&HSTRING::from(file), index).unwrap();
            }
            link.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(path), true).unwrap();
        }
    }

    fn icon_of(path: &Path) -> (PathBuf, i32, PathBuf) {
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.cast::<IPersistFile>().unwrap().Load(&HSTRING::from(path), STGM_READ).unwrap();
            let (mut text, mut index) = ([0u16; 1024], 0);
            link.GetIconLocation(&mut text, &mut index).unwrap();
            let source = read(&text);
            text.fill(0);
            link.GetArguments(&mut text).unwrap();
            (source, index, read(&text))
        }
    }

    #[test]
    fn only_our_shortcuts_follow_the_icon() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let folder = std::env::temp_dir().join(format!("keycove-shortcuts-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("Group")).unwrap();
        let exe = std::env::current_exe().unwrap();
        let other = PathBuf::from(r"C:\Windows\System32\notepad.exe");
        let (ours, custom, foreign) = (folder.join("Group").join("Renamed.lnk"), folder.join("Custom.lnk"), folder.join("Notepad.lnk"));
        make(&ours, &exe, None);
        make(&custom, &exe, Some((&other, 0)));
        make(&foreign, &other, None);
        assert_eq!(shortcuts_in(&folder, DEPTH).len(), 3);

        // The default on an untouched shortcut writes nothing.
        assert!(!dress(&ours, &exe, 0).unwrap());
        assert!(dress(&ours, &exe, -105).unwrap());
        assert!(!dress(&ours, &exe, -105).unwrap());
        let (source, index, arguments) = icon_of(&ours);
        assert!(same_file(&source, &exe) && index == -105 && arguments == Path::new("--kept"));
        assert!(dress(&ours, &exe, 0).unwrap());
        assert_eq!(icon_of(&ours).1, 0);

        assert!(!dress(&custom, &exe, -105).unwrap());
        assert!(!dress(&foreign, &exe, -105).unwrap());
        assert_eq!(icon_of(&custom).0, other);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
