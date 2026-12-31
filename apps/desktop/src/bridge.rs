// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! App side of the browser bridge: pipe server, paired browsers, native host registration.

use keycove_i18n::{t, tr};
use futures::channel::{mpsc, oneshot};
use keycove_bridge::browser::{self, Browser};
use keycove_bridge::pipe::{HOST_EXE, Server, sibling};
use keycove_bridge::{Envelope, ErrorCode, HOST_NAME, Reply, Response, encode, read_frame, write_frame};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Chromium derives this from the public key in `extension/manifest.json`.
pub const EXTENSION_ID: &str = include_str!("../../../extension/id.txt");
/// The Firefox build's `browser_specific_settings.gecko.id`.
pub const GECKO_ID: &str = include_str!("../../../extension/gecko-id.txt");

pub struct Incoming {
    pub envelope: Envelope,
    pub reply: oneshot::Sender<Response>,
    /// macOS AutoFill (our bundled extension). No pairing: it only offers the focused field.
    pub system: bool,
    /// The browser that started the host. `None`: another program did.
    pub browser: Option<Browser>,
}

/// Requests are handed to the UI thread.
pub fn start(sender: mpsc::UnboundedSender<Incoming>) {
    #[cfg(target_os = "macos")]
    autofill::start(sender.clone());
    std::thread::Builder::new()
        .name("keycove-bridge".into())
        .spawn(move || {
            let mut server = match Server::new() {
                Ok(server) => server,
                Err(error) => {
                    crate::problems::note("browser", "listen", error);
                    return;
                }
            };
            let mut failures = 0u32;
            loop {
                match server.accept() {
                    Ok((connection, host)) => {
                        failures = 0;
                        let sender = sender.clone();
                        let _ = std::thread::Builder::new()
                            .name("keycove-bridge-client".into())
                            .spawn(move || serve(connection, sender, false, browser::behind(host)));
                    }
                    // Another Keycove owns the pipe.
                    Err(_) if !server.owns_name() => return,
                    // Transient failure or foreign client: keep listening.
                    Err(error) => {
                        if error.raw_os_error().is_some() {
                            failures = failures.saturating_add(1);
                            std::thread::sleep(std::time::Duration::from_millis(200.min(20 * u64::from(failures))));
                        }
                    }
                }
            }
        })
        .ok();
}

fn serve(mut connection: keycove_bridge::pipe::Stream, sender: mpsc::UnboundedSender<Incoming>, system: bool, browser: Option<Browser>) {
    #[derive(Deserialize)]
    struct Head {
        #[serde(default)]
        id: u64,
    }
    while let Ok(Some(frame)) = read_frame(&mut connection) {
        let reply = match serde_json::from_slice::<Envelope>(&frame) {
            Ok(envelope) => {
                let id = envelope.id;
                let (reply, answer) = oneshot::channel();
                if sender.unbounded_send(Incoming { envelope, reply, system, browser: browser.clone() }).is_err() {
                    return;
                }
                let response = futures::executor::block_on(answer)
                    .unwrap_or_else(|_| Response::error(ErrorCode::Failed, t("Keycove is closing")));
                Reply { id, response }
            }
            Err(_) => Reply {
                id: serde_json::from_slice::<Head>(&frame).map(|head| head.id).unwrap_or(0),
                response: Response::error(ErrorCode::BadRequest, t("Invalid request")),
            },
        };
        if write_frame(&mut connection, &encode(&reply)).is_err() {
            return;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PairedBrowser {
    pub client: String,
    pub browser: String,
    pub token_hash: String,
    pub paired_at: i64,
    /// [`Browser::key`]: the token works only from the browser it was given to. Empty in pairings made
    /// before this was kept.
    #[serde(default)]
    pub key: String,
    /// For its icon.
    #[serde(default)]
    pub program: std::path::PathBuf,
}

/// Sealed with the device key, so a program can't pair itself by writing the file, and a copy is useless
/// on another computer. Per profile: a browser approved for one vault gets nothing from another.
fn paired_path() -> std::path::PathBuf {
    crate::store::profile_dir().join("browsers.sealed")
}

/// The former plain list. Not carried over: anything could have written it, so browsers pair again.
fn legacy_paired_path() -> std::path::PathBuf {
    crate::store::app_dir().join("browsers.json")
}

/// Names the file's purpose inside the seal, so another sealed device file can't stand in for it.
const PAIRED_MAGIC: &[u8] = b"KCBR1";

pub fn paired() -> Vec<PairedBrowser> {
    let Ok(sealed) = std::fs::read(paired_path()) else {
        return Vec::new();
    };
    // Never written without the device key: a plain file is someone else's.
    if crate::platform::is_unprotected(&sealed) {
        return Vec::new();
    }
    let Ok(plain) = crate::platform::unprotect(&sealed) else {
        return Vec::new();
    };
    plain
        .expose()
        .strip_prefix(PAIRED_MAGIC)
        .and_then(|json| serde_json::from_slice(json).ok())
        .unwrap_or_default()
}

fn save_paired(list: &[PairedBrowser]) -> Result<(), String> {
    let _ = std::fs::remove_file(legacy_paired_path());
    let mut plain = zeroize::Zeroizing::new(PAIRED_MAGIC.to_vec());
    plain.extend_from_slice(&serde_json::to_vec(list).map_err(|error| error.to_string())?);
    crate::store::write_private(&paired_path(), &crate::platform::protect(&plain)?)
}

/// The vault was removed from this computer.
pub fn forget_pairings() {
    let _ = std::fs::remove_file(paired_path());
}

/// Removes the plain list left by older versions.
pub fn forget_legacy_pairings() {
    let _ = std::fs::remove_file(legacy_paired_path());
}

fn hash(token: &str) -> String {
    keycove_bridge::to_hex(&Sha256::digest(token.as_bytes()))
}

pub fn pair(client: &str, browser: &Browser) -> Result<String, String> {
    let bytes: [u8; 32] = keycove_crypto::random_array().map_err(|error| error.to_string())?;
    let token = keycove_bridge::to_hex(&bytes);
    let mut list = paired();
    list.retain(|entry| entry.client != client);
    list.push(PairedBrowser {
        client: client.to_owned(),
        browser: browser.name.clone(),
        token_hash: hash(&token),
        paired_at: keycove_core::now_ms(),
        key: browser.key.clone(),
        program: browser.program.clone(),
    });
    save_paired(&list)?;
    Ok(token)
}

/// macOS AutoFill extension is in this build (team-signed builds only).
pub fn system_autofill() -> bool {
    #[cfg(target_os = "macos")]
    return autofill::group().is_some();
    #[cfg(not(target_os = "macos"))]
    false
}

/// The extension's Chrome Web Store page; Edge and Brave install from it too.
pub fn store_url() -> String {
    format!("https://chromewebstore.google.com/detail/{}", EXTENSION_ID.trim())
}

/// The listing on addons.mozilla.org, by the slug chosen when it is submitted.
pub const FIREFOX_STORE_URL: &str = "https://addons.mozilla.org/firefox/addon/keycove/";

pub fn unpair(client: &str) {
    let mut list = paired();
    list.retain(|entry| entry.client != client);
    let _ = save_paired(&list);
}

/// The token must be right and come from the browser it was given to, so a copied one is of no use.
pub fn is_paired(envelope: &Envelope, browser: &Browser) -> bool {
    let (Some(client), Some(token)) = (&envelope.client, &envelope.token) else {
        return false;
    };
    let mut list = paired();
    let before = list.clone();
    let admitted = admit(&mut list, client, &hash(token), browser);
    if admitted && list != before {
        let _ = save_paired(&list);
    }
    admitted
}

fn admit(list: &mut [PairedBrowser], client: &str, presented: &str, browser: &Browser) -> bool {
    let Some(entry) = list
        .iter_mut()
        .find(|entry| entry.client == client && constant_time_eq(entry.token_hash.as_bytes(), presented.as_bytes()))
    else {
        return false;
    };
    // An older pairing gets tied to its browser now, if that is one we know for sure.
    if entry.key.is_empty() && browser.verified {
        entry.key.clone_from(&browser.key);
        entry.browser.clone_from(&browser.name);
    }
    if entry.key != browser.key {
        return false;
    }
    if entry.program != browser.program && !entry.program.exists() {
        entry.program.clone_from(&browser.program);
    }
    true
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Per user, no admin: the registry on Windows, `NativeMessagingHosts` folders elsewhere.
pub fn register_native_host() -> Result<(), String> {
    let host = sibling(HOST_EXE).ok_or(t("Couldn’t find the executable path"))?;
    if !host.exists() {
        return Err(tr!("{path} not found", path = host.display()));
    }
    #[cfg(windows)]
    let host = crate::platform::lasting_path(host);
    let manifest = serde_json::json!({
        "name": HOST_NAME,
        "description": "Keycove",
        "path": host,
        "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{}/", EXTENSION_ID.trim())],
    });
    let manifest_path = crate::store::app_dir().join("native-host.json");
    std::fs::write(&manifest_path, serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?)
        .map_err(|error| error.to_string())?;
    #[cfg(windows)]
    for browser in [
        r"Software\Google\Chrome",
        r"Software\Microsoft\Edge",
        r"Software\BraveSoftware\Brave-Browser",
        r"Software\Chromium",
    ] {
        crate::platform::set_registry_default(
            &format!(r"{browser}\NativeMessagingHosts\{HOST_NAME}"),
            &manifest_path.to_string_lossy(),
        )?;
    }
    // Written for every browser, installed or not, so later installs find it.
    #[cfg(unix)]
    for browser in browser_dirs() {
        let dir = browser.join("NativeMessagingHosts");
        std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        std::fs::write(dir.join(format!("{HOST_NAME}.json")), serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?)
            .map_err(|error| error.to_string())?;
    }
    register_firefox_host(&host)?;
    Ok(())
}

/// Firefox names the extension by ID (`allowed_extensions`) and has its own locations.
fn register_firefox_host(host: &std::path::Path) -> Result<(), String> {
    let manifest = serde_json::json!({
        "name": HOST_NAME,
        "description": "Keycove",
        "path": host,
        "type": "stdio",
        "allowed_extensions": [GECKO_ID.trim()],
    });
    let bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        let manifest_path = crate::store::app_dir().join("native-host-firefox.json");
        std::fs::write(&manifest_path, &bytes).map_err(|error| error.to_string())?;
        crate::platform::set_registry_default(
            &format!(r"Software\Mozilla\NativeMessagingHosts\{HOST_NAME}"),
            &manifest_path.to_string_lossy(),
        )?;
    }
    #[cfg(unix)]
    {
        #[cfg(target_os = "macos")]
        let dir = dirs::home_dir().unwrap_or_default().join("Library/Application Support/Mozilla/NativeMessagingHosts");
        // Snap Firefox reads this one too, through the native messaging portal.
        #[cfg(not(target_os = "macos"))]
        let dir = dirs::home_dir().unwrap_or_default().join(".mozilla/native-messaging-hosts");
        std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        std::fs::write(dir.join(format!("{HOST_NAME}.json")), &bytes).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(unix)]
fn browser_dirs() -> Vec<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    let (base, names) = (
        dirs::home_dir().unwrap_or_default().join("Library/Application Support"),
        ["Google/Chrome", "Google/Chrome Beta", "Microsoft Edge", "BraveSoftware/Brave-Browser", "Chromium", "Vivaldi", "Arc/User Data"],
    );
    #[cfg(not(target_os = "macos"))]
    let (base, names) = (
        dirs::config_dir().unwrap_or_default(),
        ["google-chrome", "google-chrome-beta", "microsoft-edge", "BraveSoftware/Brave-Browser", "chromium", "vivaldi"],
    );
    let mut dirs: Vec<_> = names.iter().map(|name| base.join(name)).collect();
    for dir in chromium_profiles(&base) {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

/// Profile folders of other Chromium browsers in use here. Electron apps have a `Local State` too, but
/// no `Default` profile.
#[cfg(unix)]
fn chromium_profiles(base: &std::path::Path) -> Vec<std::path::PathBuf> {
    let inside = |dir: &std::path::Path| -> Vec<std::path::PathBuf> {
        let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
        entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())).map(|entry| entry.path()).collect()
    };
    let first = inside(base);
    let second: Vec<_> = first.iter().flat_map(|dir| inside(dir)).collect();
    let mut found: Vec<_> = first.into_iter().chain(second).collect();
    found.retain(|dir| dir.join("Local State").is_file() && dir.join("Default").is_dir());
    found
}

/// macOS AutoFill extension socket. The sandboxed extension reaches it via the shared App Group
/// folder; only the extension in this bundle may connect. Ad hoc builds have no group or extension.
#[cfg(target_os = "macos")]
mod autofill {
    use super::{Incoming, serve};
    use futures::channel::mpsc;
    use keycove_bridge::pipe::Server;
    use std::path::PathBuf;

    /// Signing team, set at build time.
    const TEAM: Option<&str> = option_env!("KEYCOVE_TEAM_ID");

    /// iOS-style `group.` id in both entitlements; only team-signed builds have it.
    pub fn group() -> Option<String> {
        TEAM.filter(|team| !team.is_empty()).map(|_| "group.dev.xacnio.keycove".to_owned())
    }

    pub fn socket_path() -> Option<PathBuf> {
        Some(container(&group()?)?.join("autofill.sock"))
    }

    /// Asked of macOS, not mkdir'd: a hand-made folder makes macOS prompt about
    /// "access data from other apps" on every touch.
    fn container(group: &str) -> Option<PathBuf> {
        use objc::runtime::Object;
        use objc::{class, msg_send, sel, sel_impl};
        let name = std::ffi::CString::new(group).ok()?;
        unsafe {
            let manager: *mut Object = msg_send![class!(NSFileManager), defaultManager];
            let id: *mut Object = msg_send![class!(NSString), stringWithUTF8String: name.as_ptr()];
            let url: *mut Object = msg_send![manager, containerURLForSecurityApplicationGroupIdentifier: id];
            if url.is_null() {
                return None;
            }
            let path: *mut Object = msg_send![url, path];
            let text: *const std::os::raw::c_char = if path.is_null() { std::ptr::null() } else { msg_send![path, UTF8String] };
            if text.is_null() {
                return None;
            }
            Some(PathBuf::from(std::ffi::CStr::from_ptr(text).to_string_lossy().into_owned()))
        }
    }

    /// `Contents/PlugIns` of the running bundle.
    fn plugins() -> Option<PathBuf> {
        let executable = std::env::current_exe().ok()?.canonicalize().ok()?;
        Some(executable.parent()?.parent()?.join("PlugIns"))
    }

    pub fn start(sender: mpsc::UnboundedSender<Incoming>) {
        let (Some(path), Some(plugins)) = (socket_path(), plugins()) else {
            return;
        };
        let _ = std::thread::Builder::new().name("keycove-autofill".into()).spawn(move || {
            let Ok(mut server) = Server::named(path.to_string_lossy().into_owned()) else {
                return;
            };
            loop {
                match server.accept_any() {
                    Ok((connection, client)) => {
                        let inside = client.canonicalize().is_ok_and(|client| client.starts_with(&plugins));
                        if !inside {
                            continue;
                        }
                        let sender = sender.clone();
                        let _ = std::thread::Builder::new()
                            .name("keycove-autofill-client".into())
                            .spawn(move || serve(connection, sender, true, None));
                    }
                    Err(_) if !server.owns_name() => return,
                    Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn browser(name: &str, folder: &str, verified: bool) -> Browser {
        Browser {
            name: name.into(),
            program: format!("{folder}/{name}").into(),
            signer: None,
            verified,
            key: format!("{name}|{folder}"),
        }
    }

    fn entry(key: &str) -> PairedBrowser {
        PairedBrowser {
            client: "c".into(),
            browser: "Google Chrome".into(),
            token_hash: hash("token"),
            paired_at: 0,
            key: key.into(),
            program: Default::default(),
        }
    }

    #[test]
    fn a_copied_token_is_of_no_use_elsewhere() {
        let chrome = browser("Google Chrome", "/apps/chrome", true);
        let mut list = [entry(&chrome.key)];
        assert!(admit(&mut list, "c", &hash("token"), &chrome));
        assert!(!admit(&mut list, "c", &hash("wrong"), &chrome));
        assert!(!admit(&mut list, "other", &hash("token"), &chrome));
        assert!(!admit(&mut list, "c", &hash("token"), &browser("Brave", "/apps/brave", true)));
        assert!(!admit(&mut list, "c", &hash("token"), &browser("Google Chrome", "/tmp/copy", true)));
    }

    #[test]
    fn an_older_pairing_is_tied_to_a_known_browser_only() {
        let mut list = [entry("")];
        assert!(!admit(&mut list, "c", &hash("token"), &browser("odd", "/tmp", false)));
        assert!(!admit(&mut list, "c", &hash("wrong"), &browser("Brave", "/apps/brave", true)));
        assert!(list[0].key.is_empty());
        let brave = browser("Brave", "/apps/brave", true);
        assert!(admit(&mut list, "c", &hash("token"), &brave));
        assert_eq!((list[0].key.as_str(), list[0].browser.as_str(), &list[0].program), (brave.key.as_str(), "Brave", &brave.program));
        assert!(!admit(&mut list, "c", &hash("token"), &browser("Google Chrome", "/apps/chrome", true)));
    }

    #[test]
    fn reads_pairings_saved_before_browsers_were_kept() {
        let old = r#"[{"client":"c","browser":"Chromium","token_hash":"ab","paired_at":5}]"#;
        let list: Vec<PairedBrowser> = serde_json::from_str(old).unwrap();
        assert!(list[0].key.is_empty() && list[0].program.as_os_str().is_empty());
    }
}
