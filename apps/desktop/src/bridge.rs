//! The app's end of the browser bridge: the pipe server, paired browsers, and registering the
//! native host with the browsers.

use keycove_i18n::{t, tr};
use futures::channel::{mpsc, oneshot};
use keycove_bridge::pipe::{HOST_EXE, Server, sibling};
use keycove_bridge::{Envelope, ErrorCode, HOST_NAME, Reply, Response, encode, read_frame, write_frame};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Chromium derives the extension ID from the public key in its manifest (`extension/manifest.json`).
pub const EXTENSION_ID: &str = include_str!("../../../extension/id.txt");

pub struct Incoming {
    pub envelope: Envelope,
    pub reply: oneshot::Sender<Response>,
    /// From the system's AutoFill (macOS: Keycove's own extension inside its app bundle), which
    /// needs no pairing: the system shows its list only for the field the person is filling.
    pub system: bool,
}

/// Serves the pipe on background threads, handing each request to the UI thread.
pub fn start(sender: mpsc::UnboundedSender<Incoming>) {
    #[cfg(target_os = "macos")]
    autofill::start(sender.clone());
    std::thread::Builder::new()
        .name("keycove-bridge".into())
        .spawn(move || {
            let mut server = match Server::new() {
                Ok(server) => server,
                Err(_) => return,
            };
            let mut failures = 0u32;
            loop {
                match server.accept() {
                    Ok(connection) => {
                        failures = 0;
                        let sender = sender.clone();
                        let _ = std::thread::Builder::new()
                            .name("keycove-bridge-client".into())
                            .spawn(move || serve(connection, sender, false));
                    }
                    // Another Keycove already owns the pipe: leave it to that one.
                    Err(_) if !server.owns_name() => return,
                    // A passing failure (or a client that is not our host): keep listening, so the
                    // browser never finds Keycove deaf while it runs.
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

fn serve(mut connection: keycove_bridge::pipe::Stream, sender: mpsc::UnboundedSender<Incoming>, system: bool) {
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
                if sender.unbounded_send(Incoming { envelope, reply, system }).is_err() {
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedBrowser {
    pub client: String,
    pub browser: String,
    /// SHA-256 of the token, hex.
    pub token_hash: String,
    pub paired_at: i64,
}

fn paired_path() -> std::path::PathBuf {
    crate::store::data_dir().join("browsers.json")
}

pub fn paired() -> Vec<PairedBrowser> {
    std::fs::read(paired_path())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save_paired(list: &[PairedBrowser]) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(list).map_err(|error| error.to_string())?;
    std::fs::write(paired_path(), bytes).map_err(|error| error.to_string())
}

fn hash(token: &str) -> String {
    keycove_bridge::to_hex(&Sha256::digest(token.as_bytes()))
}

/// Creates a token for a newly approved browser and remembers its hash.
pub fn pair(client: &str, browser: &str) -> Result<String, String> {
    let bytes: [u8; 32] = keycove_crypto::random_array().map_err(|error| error.to_string())?;
    let token = keycove_bridge::to_hex(&bytes);
    let mut list = paired();
    list.retain(|entry| entry.client != client);
    list.push(PairedBrowser {
        client: client.to_owned(),
        browser: browser.to_owned(),
        token_hash: hash(&token),
        paired_at: keycove_core::now_ms(),
    });
    save_paired(&list)?;
    Ok(token)
}

/// Where the unpacked extension is: next to the executable when installed (in a macOS app,
/// `Contents/Resources/extension`), in the source tree during development.
pub fn extension_dir() -> std::path::PathBuf {
    sibling("extension")
        .filter(|dir| dir.join("manifest.json").exists())
        .or_else(|| sibling("../Resources/extension").filter(|dir| dir.join("manifest.json").exists()))
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("extension"))
}

pub fn unpair(client: &str) {
    let mut list = paired();
    list.retain(|entry| entry.client != client);
    let _ = save_paired(&list);
}

/// Whether the envelope carries the token of a paired browser.
pub fn is_paired(envelope: &Envelope) -> bool {
    let (Some(client), Some(token)) = (&envelope.client, &envelope.token) else {
        return false;
    };
    let presented = hash(token);
    paired().iter().any(|entry| {
        entry.client == *client && constant_time_eq(entry.token_hash.as_bytes(), presented.as_bytes())
    })
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Tells Chrome, Edge, Brave and Chromium where the native host is (per user, no admin): in the
/// registry on Windows, in each browser's `NativeMessagingHosts` folder on macOS and Linux.
pub fn register_native_host() -> Result<(), String> {
    let host = sibling(HOST_EXE).ok_or(t("Couldn’t find the executable path"))?;
    if !host.exists() {
        return Err(tr!("{path} not found", path = host.display()));
    }
    let manifest = serde_json::json!({
        "name": HOST_NAME,
        "description": "Keycove",
        "path": host,
        "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{}/", EXTENSION_ID.trim())],
    });
    let manifest_path = crate::store::data_dir().join("native-host.json");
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
    // macOS and Linux read the manifest from a folder of each browser's, under the host's name.
    // Every browser gets one, installed or not: a browser installed later finds it there.
    #[cfg(unix)]
    for browser in browser_dirs() {
        let dir = browser.join("NativeMessagingHosts");
        std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        std::fs::write(dir.join(format!("{HOST_NAME}.json")), serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// The profile folders of the Chromium browsers, where each looks for native hosts.
#[cfg(unix)]
fn browser_dirs() -> Vec<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    let (base, names) = (
        dirs::home_dir().unwrap_or_default().join("Library/Application Support"),
        ["Google/Chrome", "Google/Chrome Beta", "Microsoft Edge", "BraveSoftware/Brave-Browser", "Chromium", "Vivaldi", "Arc/User Data"].as_slice(),
    );
    #[cfg(not(target_os = "macos"))]
    let (base, names) = (
        dirs::config_dir().unwrap_or_default(),
        ["google-chrome", "google-chrome-beta", "microsoft-edge", "BraveSoftware/Brave-Browser", "chromium", "vivaldi"].as_slice(),
    );
    names.iter().map(|name| base.join(name)).collect()
}

/// macOS: the socket Keycove's AutoFill extension talks to. The extension runs in the sandbox, so
/// the socket sits in the App Group folder the two share (`~/Library/Group Containers/group.dev.
/// xacnio.keycove`, the iPhone app's group too). The group is in both provisioning profiles, so
/// macOS lets the app into the extension's folder without asking the person. Only the extension inside this app's own bundle may connect; it needs
/// no pairing. Without a team (a build signed ad hoc) there is no App Group and no extension.
#[cfg(target_os = "macos")]
mod autofill {
    use super::{Incoming, serve};
    use futures::channel::mpsc;
    use keycove_bridge::pipe::Server;
    use std::path::PathBuf;

    /// The Apple developer team the app is signed by, given when building (`KEYCOVE_TEAM_ID`).
    const TEAM: Option<&str> = option_env!("KEYCOVE_TEAM_ID");

    /// The App Group in both entitlements files, registered with the team (an iOS-style
    /// `group.` ID). Only a build signed by a team has it.
    pub fn group() -> Option<String> {
        TEAM.filter(|team| !team.is_empty()).map(|_| "group.dev.xacnio.keycove".to_owned())
    }

    pub fn socket_path() -> Option<PathBuf> {
        Some(container(&group()?)?.join("autofill.sock"))
    }

    /// The App Group's folder, asked of macOS rather than made by hand: the system then creates it with its own
    /// records, as this app's data. A folder made with a plain `mkdir` has none, and macOS asks the person whether
    /// Keycove may "access data from other apps" each time it is touched.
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

    /// The extensions folder of the app bundle this copy runs from (`Contents/PlugIns`).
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
                            .spawn(move || serve(connection, sender, true));
                    }
                    Err(_) if !server.owns_name() => return,
                    Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
                }
            }
        });
    }
}
