// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Updates for copies downloaded from GitHub: https://keycove.xacnio.dev/updates/desktop.json names the
//! newest desktop release and its files (`scripts/release-manifest.py`). The setup (Windows) or package
//! (Linux .deb and .rpm) is downloaded, checked against its size and SHA-256, and installed. An Ed25519
//! signature made with the release key covers both, with the version and the kind of file they are for; Keycove quits and the setup opens it again. Portable copies and
//! macOS get the release page. Microsoft Store copies leave updates to the Store.

use base64::Engine;
use keycove_i18n::t;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

const MANIFEST: &str = "https://keycove.xacnio.dev/updates/desktop.json";
/// Public half of the release key (`KEYCOVE_UPDATE_KEY` in the release workflow).
const PUBLIC_KEY: &str = "Uqy19BZsmV133oedC9xDDZS3totwTA7JOVyr/J9Vtpc=";
/// A day between automatic checks.
pub const CHECK_EVERY_SECS: i64 = 24 * 60 * 60;
const MANIFEST_LIMIT: u64 = 256 * 1024;
const FILE_LIMIT: u64 = 400 * 1024 * 1024;

/// How this copy was installed, which decides how it updates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Install {
    /// Windows setup; `all_users` when it went to Program Files.
    #[cfg_attr(not(windows), allow(dead_code))]
    Setup { all_users: bool },
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Deb,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Rpm,
    /// Zip, tar.gz, macOS: the release page.
    Manual,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct File {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
    /// Over [`statement`].
    #[serde(default)]
    pub release_signature: String,
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    page: String,
    #[serde(default)]
    platforms: HashMap<String, File>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub page: String,
    /// What this copy installs; `None` sends it to the release page.
    pub file: Option<File>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    /// The newest is this one.
    Current,
    Available(Release),
    /// Downloaded fraction.
    Downloading(Release, f32),
    Installing(Release),
    Failed(Option<Release>, String),
}

impl Status {
    pub fn release(&self) -> Option<&Release> {
        match self {
            Self::Available(release) | Self::Downloading(release, _) | Self::Installing(release) => Some(release),
            Self::Failed(release, _) => release.as_ref(),
            _ => None,
        }
    }
}

static STATE: Mutex<(Status, u64)> = Mutex::new((Status::Idle, 0));

pub fn status() -> Status {
    STATE.lock().map(|state| state.0.clone()).unwrap_or_default()
}

/// Goes up with every change, for views that redraw on it.
pub fn generation() -> u64 {
    STATE.lock().map(|state| state.1).unwrap_or(0)
}

fn set(status: Status) {
    if let Ok(mut state) = STATE.lock() {
        state.0 = status;
        state.1 += 1;
    }
}

/// Why this copy doesn't update itself, or `None` when it does.
pub fn managed_by() -> Option<&'static str> {
    if store_package() {
        return Some("store");
    }
    if cfg!(debug_assertions) && override_url().is_none() && std::env::var_os("KEYCOVE_DEMO_UPDATE").is_none() {
        return Some("debug");
    }
    None
}

/// Debug builds check `KEYCOVE_UPDATE_URL` instead, for testing.
fn override_url() -> Option<String> {
    #[cfg(debug_assertions)]
    return std::env::var("KEYCOVE_UPDATE_URL").ok().filter(|url| !url.is_empty());
    #[cfg(not(debug_assertions))]
    None
}

/// Runs from an MSIX package (the Microsoft Store).
fn store_package() -> bool {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentPackageFullName(length: *mut u32, name: *mut u16) -> i32;
        }
        const APPMODEL_ERROR_NO_PACKAGE: i32 = 15700;
        let mut length = 0u32;
        // SAFETY: with a null buffer the call only reports the length it needs.
        unsafe { GetCurrentPackageFullName(&mut length, std::ptr::null_mut()) != APPMODEL_ERROR_NO_PACKAGE }
    }
    #[cfg(not(windows))]
    false
}

pub fn install_kind() -> Install {
    let Ok(exe) = std::env::current_exe() else {
        return Install::Manual;
    };
    #[cfg(windows)]
    {
        let folder = exe.parent().map(PathBuf::from).unwrap_or_default();
        if !folder.join("unins000.exe").is_file() {
            return Install::Manual;
        }
        let program_files = ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"]
            .iter()
            .filter_map(std::env::var_os)
            .map(|path| PathBuf::from(path).to_string_lossy().to_lowercase());
        let here = folder.to_string_lossy().to_lowercase();
        let all_users = program_files.into_iter().any(|path| !path.is_empty() && here.starts_with(&path));
        Install::Setup { all_users }
    }
    #[cfg(target_os = "linux")]
    {
        let owned_by = |program: &str, args: &[&str]| {
            std::process::Command::new(program)
                .args(args)
                .arg(&exe)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
        };
        if !exe.starts_with("/usr") {
            Install::Manual
        } else if owned_by("dpkg-query", &["-S"]) {
            Install::Deb
        } else if owned_by("rpm", &["-qf"]) {
            Install::Rpm
        } else {
            Install::Manual
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = exe;
        Install::Manual
    }
}

/// The manifest's key for this copy's file.
fn file_key(install: Install) -> String {
    let arch = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" };
    let os = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        return "macos-universal-dmg".to_owned();
    } else {
        "linux"
    };
    let kind = match install {
        Install::Setup { .. } => "setup",
        Install::Deb => "deb",
        Install::Rpm => "rpm",
        Install::Manual if cfg!(windows) => "zip",
        Install::Manual => "tar",
    };
    format!("{os}-{arch}-{kind}")
}

/// `a` is newer than `b` (three numbers; anything else counts as zero).
pub fn newer(a: &str, b: &str) -> bool {
    let parts = |version: &str| -> Vec<u64> {
        version.trim_start_matches('v').split(['.', '-', '+']).take(3).map(|part| part.parse().unwrap_or(0)).collect()
    };
    parts(a) > parts(b)
}

/// Blocking. `Ok(None)` when this copy is the newest (or no release exists yet).
fn fetch_release() -> Result<Option<Release>, String> {
    let url = override_url().unwrap_or_else(|| MANIFEST.to_owned());
    let Some(body) = keycove_drive::download::fetch(&url, MANIFEST_LIMIT)? else {
        return Ok(None);
    };
    let manifest: Manifest = serde_json::from_slice(&body).map_err(|error| error.to_string())?;
    if !newer(&manifest.version, env!("CARGO_PKG_VERSION")) {
        return Ok(None);
    }
    let install = install_kind();
    let file = match install {
        Install::Manual => None,
        _ => manifest.platforms.get(&file_key(install)).cloned(),
    };
    // Before it is offered: the version shown is the one the release key signed.
    if let Some(file) = &file {
        check_statement(&manifest.version, &file_key(install), file)?;
    }
    let page = if known_page(&manifest.page) { manifest.page } else { RELEASES.to_owned() };
    Ok(Some(Release { version: manifest.version, notes: manifest.notes, page, file }))
}

const RELEASES: &str = "https://github.com/xacnio/keycove/releases";

/// The page comes unsigned and opens on a click: only our own two places, over https.
fn known_page(page: &str) -> bool {
    let plain = page.bytes().all(|byte| byte.is_ascii_graphic() && !matches!(byte, b'\\' | b'"' | b'\'' | b'<' | b'>' | b'`'));
    plain && (page == RELEASES || ["https://github.com/xacnio/keycove/", "https://keycove.xacnio.dev/"].iter().any(|start| page.starts_with(start)))
}

/// Checks in the background, then calls `done` with the release when there is a newer one.
pub fn check(cx: &mut gpui::App, done: impl FnOnce(Option<Release>, &mut gpui::App) + 'static) {
    if matches!(status(), Status::Checking | Status::Downloading(..) | Status::Installing(_)) {
        return;
    }
    set(Status::Checking);
    let task = cx.background_executor().spawn(async move { fetch_release() });
    cx.spawn(async move |cx| {
        let result = task.await;
        let _ = save_checked();
        let found = match result {
            Ok(Some(release)) => {
                set(Status::Available(release.clone()));
                Some(release)
            }
            Ok(None) => {
                set(Status::Current);
                None
            }
            Err(error) => {
                crate::problems::note("update", "check", &error);
                set(Status::Failed(None, error));
                None
            }
        };
        let _ = cx.update(|cx| done(found, cx));
    })
    .detach();
}

/// Downloads, checks and starts the update; `ready` then quits the app. Without a file for this
/// copy it opens the release page instead. `hidden`: open again in the tray afterwards.
pub fn install(hidden: bool, cx: &mut gpui::App, ready: impl FnOnce(&mut gpui::App) + 'static) {
    let Some(release) = status().release().cloned() else {
        return;
    };
    if matches!(status(), Status::Downloading(..) | Status::Installing(_)) {
        return;
    }
    let Some(file) = release.file.clone() else {
        cx.open_url(&release.page);
        return;
    };
    set(Status::Downloading(release.clone(), 0.));
    let progress_release = release.clone();
    let task = cx.background_executor().spawn(async move {
        let (path, checked) = fetch_file(&progress_release.version, &file, &mut |done| {
            let fraction = (done as f32 / file.size.max(1) as f32).min(1.);
            if let Ok(mut state) = STATE.lock() {
                // Whole percents only, so views don't redraw for every chunk.
                let shown = matches!(&state.0, Status::Downloading(_, was) if (fraction - was).abs() < 0.01);
                if !shown {
                    state.0 = Status::Downloading(progress_release.clone(), fraction);
                    state.1 += 1;
                }
            }
        })?;
        launch(&path, checked, hidden)
    });
    cx.spawn(async move |cx| match task.await {
        Ok(()) => {
            set(Status::Installing(release));
            let _ = cx.update(ready);
        }
        Err(error) => {
            crate::problems::note("update", "install", &error);
            set(Status::Failed(Some(release), error));
        }
    })
    .detach();
}

const FOLDER: &str = "update-";

/// A new folder only this user can open, inside Keycove's own: in a shared temporary folder someone
/// else could own it and swap the checked file before root installs it. Earlier ones are removed.
fn private_folder(parent: &std::path::Path) -> Result<PathBuf, String> {
    for old in std::fs::read_dir(parent).into_iter().flatten().flatten() {
        if old.file_name().to_string_lossy().starts_with(FOLDER) && old.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = std::fs::remove_dir_all(old.path());
        }
    }
    let random: [u8; 16] = keycove_crypto::random_array().map_err(|error| error.to_string())?;
    let name: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    let folder = parent.join(format!("{FOLDER}{name}"));
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    // Fails when it exists.
    builder.create(&folder).map_err(|error| error.to_string())?;
    Ok(folder)
}

fn fetch_file(version: &str, file: &File, progress: &mut dyn FnMut(u64)) -> Result<(PathBuf, std::fs::File), String> {
    if file.size > FILE_LIMIT {
        return Err("unexpected file".to_owned());
    }
    let install = install_kind();
    check_statement(version, &file_key(install), file)?;
    // Our own name: the manifest's could hold a drive or a path.
    let name = match install {
        Install::Setup { .. } => "keycove-setup.exe",
        Install::Deb => "keycove.deb",
        Install::Rpm => "keycove.rpm",
        Install::Manual => return Err("this copy can’t install updates".to_owned()),
    };
    let path = private_folder(&crate::store::app_dir())?.join(name);
    keycove_drive::download::save(&file.url, &path, file.size, progress)?;
    let mut held = hold(&path)?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut held, &mut bytes).map_err(|error| error.to_string())?;
    let checked = verify(&bytes, file);
    drop(bytes);
    if let Err(error) = checked {
        drop(held);
        let _ = std::fs::remove_file(&path);
        return Err(error);
    }
    Ok((path, held))
}

/// Opens the download so that, on Windows, nobody can write to it, delete it or put another file in
/// its place while the handle is open.
fn hold(path: &std::path::Path) -> Result<std::fs::File, String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        const FILE_SHARE_READ: u32 = 1;
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, FILE_SHARE_READ);
    }
    options.open(path).map_err(|error| error.to_string())
}

/// What the release key signs (`scripts/release-manifest.py`): an old release can't be offered as a
/// new one, nor a file of another platform.
fn statement(version: &str, key: &str, file: &File) -> String {
    format!("keycove-desktop-update-v1\n{version}\n{key}\n{}\n{}\n", file.size, file.sha256.to_ascii_lowercase())
}

fn check_statement(version: &str, key: &str, file: &File) -> Result<(), String> {
    check_statement_with(PUBLIC_KEY, version, key, file)
}

fn check_statement_with(public_key: &str, version: &str, key: &str, file: &File) -> Result<(), String> {
    let engine = base64::engine::general_purpose::STANDARD;
    let public_key: [u8; 32] = engine.decode(public_key).ok().and_then(|key| key.try_into().ok()).ok_or("bad key")?;
    let signature: [u8; 64] =
        engine.decode(&file.release_signature).ok().and_then(|signature| signature.try_into().ok()).ok_or(t("The update isn’t signed."))?;
    ed25519_dalek::VerifyingKey::from_bytes(&public_key)
        .map_err(|error| error.to_string())?
        .verify_strict(statement(version, key, file).as_bytes(), &ed25519_dalek::Signature::from_bytes(&signature))
        .map_err(|_| t("The update’s signature doesn’t match.").to_owned())
}

/// Size and SHA-256, which [`check_statement`] found signed.
fn verify(bytes: &[u8], file: &File) -> Result<(), String> {
    if bytes.len() as u64 != file.size {
        return Err(t("The download is incomplete.").to_owned());
    }
    if !sha256_hex(bytes).eq_ignore_ascii_case(&file.sha256) {
        return Err(t("The download is damaged.").to_owned());
    }
    Ok(())
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Starts the installer; Keycove quits right after.
/// `checked`: the open file [`fetch_file`] checked.
fn launch(path: &std::path::Path, checked: std::fs::File, hidden: bool) -> Result<(), String> {
    let reopen = if hidden { crate::shell::BACKGROUND_ARGUMENT } else { "--show" };
    match install_kind() {
        #[cfg(windows)]
        Install::Setup { all_users } => {
            use std::os::windows::process::CommandExt;
            const DETACHED_PROCESS: u32 = 0x0000_0008;
            // The setup inherits the handle: this app quits, and the setup is read again when it
            // asks for administrator rights.
            // SAFETY: the handle is open for as long as `checked` lives.
            unsafe {
                use std::os::windows::io::AsRawHandle;
                use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
                SetHandleInformation(HANDLE(checked.as_raw_handle()), HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)
                    .map_err(|error| error.to_string())?;
            }
            std::process::Command::new(path)
                .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS", "/NOCANCEL"])
                .arg(if all_users { "/ALLUSERS" } else { "/CURRENTUSER" })
                .arg(format!("/RELAUNCH={reopen}"))
                .creation_flags(DETACHED_PROCESS)
                .spawn()
                .map(drop)
                .map_err(|error| error.to_string())
        }
        #[cfg(target_os = "linux")]
        kind @ (Install::Deb | Install::Rpm) => {
            let mut command = std::process::Command::new("pkexec");
            if kind == Install::Deb {
                command.args(["dpkg", "-i"]);
            } else {
                command.args(["rpm", "-U", "--replacepkgs"]);
            }
            let status = command.arg(path).status().map_err(|error| error.to_string())?;
            if !status.success() {
                return Err(t("The package wasn’t installed.").to_owned());
            }
            // Once this copy has quit, so the new one doesn't hand itself over to it.
            let exe = std::env::current_exe().map_err(|error| error.to_string())?;
            std::process::Command::new("sh")
                .arg("-c")
                .arg("sleep 1; exec \"$0\" \"$1\"")
                .arg(exe)
                .arg(reopen)
                .spawn()
                .map(drop)
                .map_err(|error| error.to_string())
        }
        _ => {
            let _ = (path, &checked, reopen);
            Err("this copy can’t install updates".to_owned())
        }
    }
}

/// Demo runs: `KEYCOVE_DEMO_UPDATE` = available, downloading or failed shows a made-up 1.1.0.
#[cfg(debug_assertions)]
pub fn demo() {
    let Ok(kind) = std::env::var("KEYCOVE_DEMO_UPDATE") else {
        return;
    };
    let release = Release {
        version: "1.1.0".to_owned(),
        notes: "- SSH requests ask in a small window by the clock
- **Faster** start and less memory in the tray
- Updates install themselves
- Fixes for the tray icon after sleep
- Turkish translation updates".to_owned(),
        page: "https://github.com/xacnio/keycove/releases".to_owned(),
        file: Some(File { name: "Keycove-windows-x64-setup.exe".to_owned(), url: String::new(), size: 1, sha256: String::new(), release_signature: String::new() }),
    };
    set(match kind.as_str() {
        "downloading" => Status::Downloading(release, 0.42),
        "failed" => Status::Failed(Some(release), keycove_i18n::t("The download is damaged.").to_owned()),
        _ => Status::Available(release),
    });
}

/// When the last check ran and which version was last offered without asking.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Seen {
    checked_at: i64,
    offered: String,
}

fn seen_path() -> PathBuf {
    crate::store::app_dir().join("updates.json")
}

fn load_seen() -> Seen {
    std::fs::read(seen_path()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn save_seen(seen: &Seen) -> Result<(), String> {
    let bytes = serde_json::to_vec(seen).map_err(|error| error.to_string())?;
    crate::store::write_private(&seen_path(), &bytes)
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|elapsed| elapsed.as_secs() as i64).unwrap_or(0)
}

fn save_checked() -> Result<(), String> {
    let mut seen = load_seen();
    seen.checked_at = now();
    save_seen(&seen)
}

/// A day passed since the last check.
pub fn due() -> bool {
    now() - load_seen().checked_at >= CHECK_EVERY_SECS
}

/// True the first time `version` is offered on its own.
pub fn first_offer(version: &str) -> bool {
    let mut seen = load_seen();
    if seen.offered == version {
        return false;
    }
    seen.offered = version.to_owned();
    let _ = save_seen(&seen);
    true
}

/// Notes as short plain lines for the small card: no Markdown marks, at most `lines`.
pub fn short_notes(notes: &str, lines: usize) -> Vec<String> {
    notes
        .lines()
        .map(|line| line.trim().trim_start_matches(['-', '*', '#', ' ']).replace("**", "").replace('`', ""))
        .filter(|line| !line.is_empty())
        .take(lines)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("1.0.1", "1.0.0"));
        assert!(newer("1.10.0", "1.9.9"));
        assert!(newer("v2.0.0", "1.99.99"));
        assert!(!newer("1.0.0", "1.0.0"));
        assert!(!newer("0.9.0", "1.0.0"));
    }

    #[test]
    fn notes_lose_markdown() {
        assert_eq!(short_notes("- **Fast** unlock\n\n* `ssh` keys\n# x\n- four", 3), vec!["Fast unlock", "ssh keys", "x"]);
    }

    #[test]
    fn signature_covers_the_version_and_the_file() {
        use ed25519_dalek::Signer;
        let engine = base64::engine::general_purpose::STANDARD;
        let private = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
        let public = engine.encode(private.verifying_key().to_bytes());
        let mut file = File { name: "a".into(), url: String::new(), size: 3, sha256: sha256_hex(b"abc"), release_signature: String::new() };
        assert!(check_statement_with(&public, "1.2.0", "windows-x86_64-setup", &file).is_err(), "unsigned");
        file.release_signature = engine.encode(private.sign(statement("1.2.0", "windows-x86_64-setup", &file).as_bytes()).to_bytes());
        assert_eq!(check_statement_with(&public, "1.2.0", "windows-x86_64-setup", &file), Ok(()));
        // An old release shown as newer, another platform's file, other bytes.
        assert!(check_statement_with(&public, "9.0.0", "windows-x86_64-setup", &file).is_err());
        assert!(check_statement_with(&public, "1.2.0", "linux-x86_64-deb", &file).is_err());
        let other = File { sha256: sha256_hex(b"abd"), ..file.clone() };
        assert!(check_statement_with(&public, "1.2.0", "windows-x86_64-setup", &other).is_err());
        assert!(check_statement("1.2.0", "windows-x86_64-setup", &file).is_err(), "not our key");
        assert_eq!(verify(b"abc", &file), Ok(()));
        assert!(verify(b"abd", &file).is_err());
        assert!(verify(b"ab", &file).is_err());
    }

    /// Signed by `scripts/release-manifest.py` with the private key `[7; 32]`: both write the same text.
    #[test]
    fn statement_is_the_release_scripts() {
        let file = File { name: String::new(), url: String::new(), size: 3, sha256: sha256_hex(b"abc").to_uppercase(), release_signature: String::new() };
        assert_eq!(
            statement("1.2.0", "linux-x86_64-deb", &file),
            "keycove-desktop-update-v1\n1.2.0\nlinux-x86_64-deb\n3\nba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad\n"
        );
    }

    #[test]
    fn only_our_pages_open() {
        for page in [RELEASES, "https://github.com/xacnio/keycove/releases/tag/desktop-v1.2.0", "https://keycove.xacnio.dev/changelog/"] {
            assert!(known_page(page), "{page}");
        }
        for page in [
            "", "file:///C:/Windows/System32/calc.exe", r"\\evil\share\a.exe", "http://github.com/xacnio/keycove/", "https://github.com/xacnio/keycove-evil",
            "https://github.com.evil.example/", "https://keycove.xacnio.dev.evil.example/", "https://keycove.xacnio.dev/a b",
        ] {
            assert!(!known_page(page), "{page}");
        }
    }

    #[test]
    fn the_folder_is_new_each_time() {
        let parent = std::env::temp_dir().join(format!("keycove-update-test-{}", std::process::id()));
        std::fs::create_dir_all(&parent).unwrap();
        let first = private_folder(&parent).unwrap();
        std::fs::write(first.join("a"), b"x").unwrap();
        let second = private_folder(&parent).unwrap();
        assert_ne!(first, second);
        assert!(!first.exists() && second.exists());
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&second).unwrap().permissions()) & 0o777, 0o700);
        std::fs::remove_dir_all(&parent).unwrap();
    }
}
