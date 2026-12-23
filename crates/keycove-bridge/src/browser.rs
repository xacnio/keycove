// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which browser is behind a `keycove-host`. Any program of the user can start the host, so the app
//! looks at the program that did: a well-known browser is told by its signature (Windows, macOS) or by
//! being installed by the system (Linux), another Chromium or Firefox build by its files, and anything
//! else is no browser and gets nothing.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Browser {
    /// "Google Chrome"; the program's file name if we don't know it.
    pub name: String,
    pub program: PathBuf,
    /// Who signed the program, if anyone the system trusts did.
    pub signer: Option<String>,
    /// We know this browser and it is the real one.
    pub verified: bool,
    /// Same across updates of the same installation. A pairing is tied to it.
    pub key: String,
}

/// The browser that started the host with this process id. `None` if that wasn't a browser.
pub fn behind(host: u32) -> Option<Browser> {
    let (_, program) = imp::starter(host)?;
    let known = imp::known(&program);
    let (name, signer, verified) = match known {
        Known::Browser { name, signer } => (name, signer, true),
        Known::Sandboxed => (keycove_i18n::t("A sandboxed browser").to_owned(), None, false),
        Known::Signed(signer) if is_browser_build(&program.path) => (file_name(&program.path), Some(signer), false),
        Known::No if is_browser_build(&program.path) => (file_name(&program.path), None, false),
        _ => return None,
    };
    Some(Browser { key: key(&name, &program.path, verified), name, program: program.path, signer, verified })
}

/// The host's own check, which a program giving itself a browser as its parent fails: the messages must
/// come from the browser too. Only Windows can tell.
pub fn feeds_this_host() -> bool {
    #[cfg(windows)]
    return imp::starter(std::process::id()).is_some_and(|(browser, _)| imp::stdin_owner() == Some(browser));
    #[cfg(not(windows))]
    true
}

struct Program {
    path: PathBuf,
    #[cfg(target_os = "macos")]
    pid: u32,
}

enum Known {
    Browser { name: String, signer: Option<String> },
    #[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
    Signed(String),
    /// Linux: a browser in a sandbox, started by the desktop's portal, which doesn't tell for whom.
    #[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
    Sandboxed,
    No,
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// macOS seals the whole bundle, so there a known browser may sit anywhere. Elsewhere its folder counts:
/// a signed program copied beside someone else's library is not the installed one.
fn key(name: &str, program: &Path, verified: bool) -> String {
    if verified && cfg!(target_os = "macos") {
        return name.to_owned();
    }
    let folder = program.parent().unwrap_or(program).to_string_lossy();
    let folder: Vec<String> = folder.split(['/', '\\']).map(without_version).collect();
    let folder = folder.join("/");
    format!("{name}|{}", if cfg!(windows) { folder.to_lowercase() } else { folder })
}

/// `142.0.6098.52` and `Mozilla.Firefox_134.0.0.0_x64` change with every update.
fn without_version(part: &str) -> String {
    if !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()) {
        return "*".into();
    }
    let mut out = String::new();
    let mut rest = part;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        let run = &rest[start..];
        let end = run.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(run.len());
        out.push_str(&rest[..start]);
        out.push_str(if run[..end].contains('.') { "*" } else { &run[..end] });
        rest = &run[end..];
    }
    out + rest
}

/// Files every Chromium or Firefox build comes with. Electron apps have Chromium's too, but aren't browsers.
fn is_browser_build(program: &Path) -> bool {
    let Some(dir) = program.parent() else { return false };
    let mut dirs = vec![dir.to_path_buf()];
    let inner = if cfg!(target_os = "macos") { dir.join("../Frameworks") } else { dir.to_path_buf() };
    // Windows keeps them in a folder named by version, macOS in a framework.
    for entry in std::fs::read_dir(inner).into_iter().flatten().flatten().take(64) {
        let path = entry.path();
        if path.is_dir() {
            dirs.push(if cfg!(target_os = "macos") { path.join("Resources") } else { path });
        }
    }
    let resources = if cfg!(target_os = "macos") { dir.join("../Resources") } else { dir.join("resources") };
    if resources.join("app.asar").exists() || resources.join("app").is_dir() {
        return false;
    }
    let firefox = ["xul.dll", "libxul.so", "XUL"].iter().any(|file| dir.join(file).is_file());
    firefox
        || dirs.iter().any(|dir| {
            dir.join("icudtl.dat").is_file()
                && ["resources.pak", "chrome_100_percent.pak"].iter().any(|file| dir.join(file).is_file())
        })
}

#[cfg(windows)]
mod imp {
    use super::{Known, Program};
    use crate::pipe::{process_path, same_path};
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HWND};
    use windows::Win32::Security::Cryptography::{CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW};
    use windows::Win32::Security::WinTrust::*;
    use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    use windows::Win32::System::Console::{GetStdHandle, STD_INPUT_HANDLE};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
    use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::core::{HSTRING, PCWSTR, PWSTR};

    /// Signer, the signed file's own name for itself, its product, our name. The publisher alone won't
    /// do: Microsoft signs PowerShell too. Opera leaves the file name empty, so its product tells.
    const BROWSERS: &[(&str, &str, &str, &str)] = &[
        ("Google LLC", "chrome.exe", "Google Chrome", "Google Chrome"),
        ("Microsoft Corporation", "msedge.exe", "Microsoft Edge", "Microsoft Edge"),
        ("Mozilla Corporation", "firefox.exe", "Firefox", "Firefox"),
        ("Brave Software, Inc.", "brave.exe", "Brave Browser", "Brave"),
        ("Opera Norway AS", "opera.exe", "Opera GX Internet Browser", "Opera GX"),
        ("Opera Norway AS", "opera.exe", "Opera Internet Browser", "Opera"),
        ("Vivaldi Technologies AS", "vivaldi.exe", "Vivaldi", "Vivaldi"),
        ("YANDEX LLC", "browser.exe", "Yandex", "Yandex Browser"),
    ];

    fn parent(pid: u32) -> Option<u32> {
        // SAFETY: the snapshot is closed; the entry's size is set as the API asks.
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
            let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
            let mut found = None;
            while more && found.is_none() {
                if entry.th32ProcessID == pid {
                    found = Some(entry.th32ParentProcessID);
                }
                more = Process32NextW(snapshot, &mut entry).is_ok();
            }
            let _ = CloseHandle(snapshot);
            // A parent's id can go to a new process once it exits.
            found.filter(|parent| started(*parent).zip(started(pid)).is_some_and(|(parent, child)| parent <= child))
        }
    }

    fn started(pid: u32) -> Option<u64> {
        // SAFETY: the process handle is closed; the out pointers are valid.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
            let result = GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user);
            let _ = CloseHandle(process);
            result.ok()?;
            Some(u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime))
        }
    }

    /// Chromium may start the host through `cmd.exe`, which only connects the pipes.
    pub fn starter(host: u32) -> Option<(u32, Program)> {
        let mut pid = parent(host)?;
        let mut path = process_path(pid).ok()?;
        if is_cmd(&path) {
            pid = parent(pid)?;
            path = process_path(pid).ok()?;
        }
        Some((pid, Program { path }))
    }

    fn is_cmd(path: &Path) -> bool {
        let mut buffer = [0u16; 260];
        // SAFETY: the buffer's length is passed with it.
        let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
        length > 0
            && length < buffer.len()
            && same_path(path, &Path::new(&String::from_utf16_lossy(&buffer[..length])).join("cmd.exe"))
    }

    /// The process that made the pipe our messages come through.
    pub fn stdin_owner() -> Option<u32> {
        let mut pid = 0u32;
        // SAFETY: a failed call leaves `pid` unused.
        unsafe {
            let stdin = GetStdHandle(STD_INPUT_HANDLE).ok()?;
            GetNamedPipeServerProcessId(stdin, &mut pid).ok()?;
        }
        Some(pid)
    }

    pub fn known(program: &Program) -> Known {
        let Some(signer) = signer(&program.path) else { return Known::No };
        let [file, product] = signed_names(&program.path);
        BROWSERS
            .iter()
            .find(|(by, its_file, its_product, _)| {
                signer.eq_ignore_ascii_case(by)
                    && if file.is_empty() { product == *its_product } else { file.eq_ignore_ascii_case(its_file) }
            })
            .map(|(.., name)| Known::Browser { name: (*name).to_owned(), signer: Some(signer.clone()) })
            .unwrap_or(Known::Signed(signer))
    }

    /// The certificate's name if Windows trusts the file's signature. Nothing is fetched to check it.
    pub fn signer(path: &Path) -> Option<String> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut file = WINTRUST_FILE_INFO {
            cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
            pcwszFilePath: PCWSTR(wide.as_ptr()),
            ..Default::default()
        };
        let mut data = WINTRUST_DATA {
            cbStruct: size_of::<WINTRUST_DATA>() as u32,
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
            dwStateAction: WTD_STATEACTION_VERIFY,
            pwszURLReference: PWSTR::null(),
            dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_DISABLE_MD2_MD4,
            ..Default::default()
        };
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        // SAFETY: `file` and `wide` outlive both calls; the provider's data is read before it is closed.
        unsafe {
            let status = WinVerifyTrust(HWND::default(), &mut action, (&raw mut data).cast());
            let name = if status == 0 { signer_name(data.hWVTStateData) } else { None };
            data.dwStateAction = WTD_STATEACTION_CLOSE;
            WinVerifyTrust(HWND::default(), &mut action, (&raw mut data).cast());
            name
        }
    }

    /// # Safety
    /// `state` is the open state of a finished `WinVerifyTrust`.
    unsafe fn signer_name(state: HANDLE) -> Option<String> {
        // SAFETY: the pointers belong to `state` and are checked; the buffer's length is passed with it.
        unsafe {
            let provider = WTHelperProvDataFromStateData(state);
            if provider.is_null() {
                return None;
            }
            let signer = WTHelperGetProvSignerFromChain(provider, 0, false, 0).as_ref()?;
            let leaf = signer.pasCertChain.as_ref().filter(|_| signer.csCertChain > 0)?;
            let mut buffer = [0u16; 256];
            let length = CertGetNameStringW(leaf.pCert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut buffer)) as usize;
            (length > 1).then(|| String::from_utf16_lossy(&buffer[..length - 1]))
        }
    }

    /// `OriginalFilename` and `ProductName` of the version resource, which the signature covers.
    pub fn signed_names(path: &Path) -> [String; 2] {
        let path = HSTRING::from(path.as_os_str());
        // SAFETY: the block has the size asked for; the pointers VerQueryValueW returns point into it.
        unsafe {
            let size = GetFileVersionInfoSizeW(&path, None);
            let mut block = vec![0u8; size as usize];
            if size == 0 || GetFileVersionInfoW(&path, 0, size, block.as_mut_ptr().cast()).is_err() {
                return Default::default();
            }
            let query = |name: &str| {
                let (mut value, mut length) = (std::ptr::null_mut(), 0u32);
                let found = VerQueryValueW(block.as_ptr().cast(), &HSTRING::from(name), &mut value, &mut length);
                (found.as_bool() && !value.is_null() && length > 0).then_some((value, length as usize))
            };
            let Some((languages, bytes)) = query(r"\VarFileInfo\Translation") else { return Default::default() };
            if bytes < 4 {
                return Default::default();
            }
            let [language, page] = languages.cast::<[u16; 2]>().read_unaligned();
            ["OriginalFilename", "ProductName"].map(|name| {
                query(&format!(r"\StringFileInfo\{language:04x}{page:04x}\{name}"))
                    .map(|(text, length)| {
                        let text = std::slice::from_raw_parts(text.cast::<u16>(), length);
                        String::from_utf16_lossy(text).trim_end_matches('\0').trim().to_owned()
                    })
                    .unwrap_or_default()
            })
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{Known, Program};
    use crate::pipe::process_path;
    use std::ffi::{CString, c_char, c_void};
    use std::ptr::null;

    /// Signing team, bundle, our name, who that team is.
    const BROWSERS: &[(&str, &[&str], &str, &str)] = &[
        (
            "EQHXZ8M8AV",
            &["com.google.Chrome", "com.google.Chrome.beta", "com.google.Chrome.dev", "com.google.Chrome.canary"],
            "Google Chrome",
            "Google LLC",
        ),
        (
            "UBF8T346G9",
            &["com.microsoft.edgemac", "com.microsoft.edgemac.Beta", "com.microsoft.edgemac.Dev", "com.microsoft.edgemac.Canary"],
            "Microsoft Edge",
            "Microsoft Corporation",
        ),
        (
            "43AQ936H96",
            &["org.mozilla.firefox", "org.mozilla.firefoxdeveloperedition", "org.mozilla.nightly"],
            "Firefox",
            "Mozilla Corporation",
        ),
        (
            "KL8N8XSYF4",
            &["com.brave.Browser", "com.brave.Browser.beta", "com.brave.Browser.nightly"],
            "Brave",
            "Brave Software, Inc.",
        ),
        ("4XF3XNRN6Y", &["com.vivaldi.Vivaldi", "com.vivaldi.Vivaldi.snapshot"], "Vivaldi", "Vivaldi Technologies AS"),
        ("A2P9LX4JPN", &["com.operasoftware.Opera"], "Opera", "Opera Software AS"),
        ("A2P9LX4JPN", &["com.operasoftware.OperaGX"], "Opera GX", "Opera Software AS"),
        ("S6N382Y83G", &["company.thebrowser.Browser"], "Arc", "The Browser Company"),
    ];

    type Ref = *const c_void;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;
        fn CFNumberCreate(allocator: Ref, kind: isize, value: Ref) -> Ref;
        fn CFDictionaryCreate(allocator: Ref, keys: *const Ref, values: *const Ref, count: isize, key_calls: Ref, value_calls: Ref) -> Ref;
        fn CFStringCreateWithCString(allocator: Ref, text: *const c_char, encoding: u32) -> Ref;
        fn CFRelease(object: Ref);
    }

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        static kSecGuestAttributePid: Ref;
        fn SecCodeCopyGuestWithAttributes(host: Ref, attributes: Ref, flags: u32, guest: *mut Ref) -> i32;
        fn SecRequirementCreateWithString(text: Ref, flags: u32, requirement: *mut Ref) -> i32;
        fn SecCodeCheckValidity(code: Ref, flags: u32, requirement: Ref) -> i32;
    }

    struct Owned(Ref);

    impl Owned {
        fn new(object: Ref) -> Option<Self> {
            (!object.is_null()).then_some(Self(object))
        }
    }

    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: created by a Create or Copy call and released once.
            unsafe { CFRelease(self.0) }
        }
    }

    fn info(pid: u32) -> Option<libc::proc_bsdinfo> {
        // SAFETY: a plain C struct; the size passed is its own.
        unsafe {
            let mut info: libc::proc_bsdinfo = std::mem::zeroed();
            let size = size_of::<libc::proc_bsdinfo>() as i32;
            let read = libc::proc_pidinfo(pid as i32, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size);
            (read == size).then_some(info)
        }
    }

    pub fn starter(host: u32) -> Option<(u32, Program)> {
        let host = info(host)?;
        let pid = host.pbi_ppid;
        let parent = info(pid)?;
        // A parent's id can go to a new process once it exits.
        if (parent.pbi_start_tvsec, parent.pbi_start_tvusec) > (host.pbi_start_tvsec, host.pbi_start_tvusec) {
            return None;
        }
        Some((pid, Program { path: process_path(pid as i32).ok()?, pid }))
    }

    fn running_code(pid: u32) -> Option<Owned> {
        const INT32: isize = 3;
        let pid = pid as i32;
        // SAFETY: each object is checked and released; the dictionary retains its own.
        unsafe {
            let number = Owned::new(CFNumberCreate(null(), INT32, (&raw const pid).cast()))?;
            let attributes = Owned::new(CFDictionaryCreate(
                null(),
                &kSecGuestAttributePid,
                &number.0,
                1,
                &raw const kCFTypeDictionaryKeyCallBacks,
                &raw const kCFTypeDictionaryValueCallBacks,
            ))?;
            let mut code = null();
            let status = SecCodeCopyGuestWithAttributes(null(), attributes.0, 0, &mut code);
            Owned::new(code).filter(|_| status == 0)
        }
    }

    fn meets(code: &Owned, requirement: &str) -> bool {
        const UTF8: u32 = 0x0800_0100;
        let Ok(text) = CString::new(requirement) else { return false };
        // SAFETY: as above.
        unsafe {
            let Some(text) = Owned::new(CFStringCreateWithCString(null(), text.as_ptr(), UTF8)) else { return false };
            let mut requirement = null();
            let status = SecRequirementCreateWithString(text.0, 0, &mut requirement);
            Owned::new(requirement).is_some_and(|requirement| status == 0 && SecCodeCheckValidity(code.0, 0, requirement.0) == 0)
        }
    }

    pub fn known(program: &Program) -> Known {
        let Some(code) = running_code(program.pid).filter(|code| meets(code, "anchor apple generic")) else {
            return Known::No;
        };
        for (team, bundles, name, signer) in BROWSERS {
            for bundle in *bundles {
                let requirement =
                    format!("anchor apple generic and certificate leaf[subject.OU] = \"{team}\" and identifier \"{bundle}\"");
                if meets(&code, &requirement) {
                    return Known::Browser { name: (*name).to_owned(), signer: Some((*signer).to_owned()) };
                }
            }
        }
        Known::Signed("Apple Developer ID".into())
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use super::{Known, Program, file_name, is_browser_build};
    use crate::pipe::process_path;
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    const BROWSERS: &[(&[&str], &str)] = &[
        (&["chrome", "google-chrome"], "Google Chrome"),
        (&["chromium", "chromium-browser"], "Chromium"),
        (&["msedge", "microsoft-edge"], "Microsoft Edge"),
        (&["firefox", "firefox-bin", "firefox-esr"], "Firefox"),
        (&["brave", "brave-browser"], "Brave"),
        (&["vivaldi", "vivaldi-bin"], "Vivaldi"),
        (&["opera"], "Opera"),
        (&["yandex_browser"], "Yandex Browser"),
        (&["librewolf"], "LibreWolf"),
    ];

    /// Parent and start time. The name before them may hold spaces and brackets.
    fn stat(pid: u32) -> Option<(u32, u64)> {
        let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let fields: Vec<&str> = text.rsplit_once(')')?.1.split_whitespace().collect();
        Some((fields.get(1)?.parse().ok()?, fields.get(19)?.parse().ok()?))
    }

    pub fn starter(host: u32) -> Option<(u32, Program)> {
        let (pid, started) = stat(host)?;
        // A parent's id can go to a new process once it exits.
        if stat(pid)?.1 > started {
            return None;
        }
        Some((pid, Program { path: process_path(pid as i32).ok()? }))
    }

    /// Linux programs aren't signed. What counts is that only an administrator could have put it there.
    pub fn known(program: &Program) -> Known {
        if !only_root_writes(&program.path) {
            return Known::No;
        }
        let file = file_name(&program.path);
        if file == "xdg-desktop-portal" {
            return Known::Sandboxed;
        }
        BROWSERS
            .iter()
            .find(|(files, _)| files.contains(&file.as_str()))
            .filter(|_| is_browser_build(&program.path))
            .map(|(_, name)| Known::Browser { name: (*name).to_owned(), signer: None })
            .unwrap_or(Known::No)
    }

    fn only_root_writes(path: &Path) -> bool {
        path.ancestors().all(|part| {
            std::fs::symlink_metadata(part).is_ok_and(|meta| meta.uid() == 0 && (meta.is_symlink() || meta.mode() & 0o022 == 0))
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reads_the_starter_and_trusts_only_system_programs() {
            let (parent, _) = stat(std::process::id()).unwrap();
            assert_eq!(parent, std::os::unix::process::parent_id());
            assert!(only_root_writes(Path::new("/usr/bin/env")));
            assert!(!only_root_writes(&std::env::current_exe().unwrap()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pairing_outlives_updates_but_not_another_folder() {
        assert_eq!(without_version("142.0.6098.52"), "*");
        assert_eq!(without_version("1234"), "*");
        assert_eq!(without_version("Mozilla.Firefox_134.0.0.0_x64__n80"), "Mozilla.Firefox_*_x64__n80");
        assert_eq!(without_version("Program Files (x86)"), "Program Files (x86)");
        let at = |path: &str| key("Opera", Path::new(path), false);
        assert_eq!(at("/opt/opera/120.1/opera"), at("/opt/opera/121.0.3/opera"));
        assert_ne!(at("/opt/opera/opera"), at("/tmp/opera/opera"));
    }

    #[test]
    fn tells_browsers_from_other_programs_by_their_files() {
        let root = std::env::temp_dir().join(format!("keycove-browser-{}", std::process::id()));
        let make = |app: &str, files: &[&str]| {
            for file in files {
                let path = root.join(app).join(file);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, b"").unwrap();
            }
            root.join(app).join(files[0])
        };
        if cfg!(target_os = "macos") {
            assert!(is_browser_build(&make("C.app/Contents", &["MacOS/C", "Frameworks/C.framework/Resources/icudtl.dat", "Frameworks/C.framework/Resources/resources.pak"])));
        } else {
            assert!(is_browser_build(&make("flat", &["thorium", "icudtl.dat", "resources.pak"])));
            assert!(is_browser_build(&make("versioned", &["thorium.exe", "130.0.1/icudtl.dat", "130.0.1/resources.pak"])));
            assert!(is_browser_build(&make("fox", &["librewolf", "libxul.so"])));
            assert!(!is_browser_build(&make("electron", &["chat", "icudtl.dat", "resources.pak", "resources/app.asar"])));
        }
        assert!(!is_browser_build(&make("tool", &["tool", "readme.txt"])));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_program_that_is_no_browser_gets_nothing() {
        // Cargo started this one.
        assert_eq!(behind(std::process::id()), None);
        #[cfg(windows)]
        assert!(!feeds_this_host());
    }

    /// Microsoft signs PowerShell as it signs Edge.
    #[cfg(windows)]
    #[test]
    fn a_signature_alone_makes_no_browser() {
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let shell = system.join(r"WindowsPowerShell\v1.0\powershell.exe");
        assert!(!matches!(imp::known(&Program { path: shell }), Known::Browser { .. }));
        assert!(imp::signer(&std::env::current_exe().unwrap()).is_none());
        let edge = PathBuf::from(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe");
        if edge.exists() {
            let Known::Browser { name, signer } = imp::known(&Program { path: edge }) else { panic!("Edge is not known") };
            assert_eq!((name.as_str(), signer.as_deref()), ("Microsoft Edge", Some("Microsoft Corporation")));
        }
    }
}
