//! Keycove's networking: the sync providers behind [`keycove_sync::Store`] (Google Drive here,
//! iCloud in [`cloudkit`]), and the breach checks and site icons.
//!
//! Google Drive is used as a dumb mailbox for sealed vault snapshots. Only the hidden app folder
//! is used (`drive.appdata` scope): Keycove cannot see the user's files, and the user does not see
//! Keycove's in their Drive. Everything put there is already sealed by the vault key; Google holds
//! ciphertext and a refresh token's worth of trust.
//!
//! TLS is rustls with one of two crypto providers, by feature: `aws-lc` (the default, with the
//! hybrid post-quantum key exchange) or `ring` (builds for Android and iOS without extra tools).
//!
//! Every call blocks. Run them off the UI thread.

pub mod cloudkit;
pub mod favicon;
mod loopback;
mod oauth;
pub mod pwned;
mod resumable;
pub mod site_icon;
pub mod store;
pub mod xposed;

pub use oauth::{AuthError, authorize};
pub use store::Connect;

use keycove_core::SecretString;
use keycove_sync::{Error, Provider, RemoteFile, Result, Store};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use zeroize::Zeroizing;

#[cfg(not(any(feature = "aws-lc", feature = "ring")))]
compile_error!("keycove-drive needs a TLS crypto provider: the `aws-lc` or the `ring` feature");

const API: &str = "https://www.googleapis.com/drive/v3";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";
const SCOPE: &str = "https://www.googleapis.com/auth/drive.appdata";
const MAX_DOWNLOAD: u64 = 256 * 1024 * 1024;

include!(concat!(env!("OUT_DIR"), "/credentials.rs"));

/// The OAuth client built into this copy of Keycove, unmasked for one use and wiped after.
pub(crate) struct ClientId {
    pub(crate) id: Zeroizing<String>,
    pub(crate) secret: Zeroizing<String>,
}

/// XORs the pad back off. `black_box` keeps the optimiser from folding the two constant arrays
/// into the plain text at compile time.
fn unmask(pad: &[u8], masked: &[u8]) -> Zeroizing<String> {
    let pad = std::hint::black_box(pad);
    let bytes: Zeroizing<Vec<u8>> = Zeroizing::new(pad.iter().zip(masked).map(|(key, byte)| key ^ byte).collect());
    Zeroizing::new(String::from_utf8_lossy(&bytes).into_owned())
}

pub(crate) fn client() -> Option<ClientId> {
    configured().then(|| ClientId {
        id: unmask(&CLIENT_ID_PAD, &CLIENT_ID_MASKED),
        secret: unmask(&CLIENT_SECRET_PAD, &CLIENT_SECRET_MASKED),
    })
}

/// Whether this build can talk to Google Drive at all.
pub(crate) fn configured() -> bool {
    !CLIENT_ID_MASKED.is_empty()
}

/// What the app keeps between runs. Store it encrypted (DPAPI on Windows).
#[derive(Serialize, Deserialize)]
pub struct Tokens {
    access: SecretString,
    refresh: SecretString,
    /// Unix seconds when `access` stops working (a minute early).
    expires_at: i64,
    pub email: String,
}

impl std::fmt::Debug for Tokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tokens").field("email", &self.email).finish_non_exhaustive()
    }
}

impl Tokens {
    pub fn to_json(&self) -> zeroize::Zeroizing<Vec<u8>> {
        zeroize::Zeroizing::new(serde_json::to_vec(self).unwrap_or_default())
    }

    pub fn from_json(bytes: &[u8]) -> Option<Self> {
        serde_json::from_slice(bytes).ok()
    }
}

/// A file as Drive's JSON describes it.
#[derive(Deserialize)]
struct DriveFile {
    id: String,
    name: String,
    #[serde(rename = "modifiedTime", default)]
    modified: String,
    #[serde(default, deserialize_with = "number_string")]
    size: u64,
}

impl From<DriveFile> for RemoteFile {
    fn from(file: DriveFile) -> Self {
        RemoteFile { id: file.id, name: file.name, modified: file.modified, size: file.size }
    }
}

fn number_string<'de, D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<u64, D::Error> {
    let text = String::deserialize(deserializer)?;
    text.parse().map_err(serde::de::Error::custom)
}

pub(crate) fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::WebPki)
        .unversioned_rustls_crypto_provider(crypto())
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(120)))
        .user_agent("Keycove")
        .build()
        .into()
}

/// The breach checks' connection, one policy on every platform (the phones used to ask with
/// their own timeouts and a User-Agent naming the platform): a generic User-Agent that says
/// nothing about the device or the person, no cookies, 10 s to connect and 20 s for a whole
/// answer (a range is a few kilobytes; a stuck request fails rather than hang the check).
pub(crate) fn check_agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::WebPki)
        .unversioned_rustls_crypto_provider(crypto())
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .timeout_connect(Some(CHECK_CONNECT))
        .timeout_global(Some(CHECK_ANSWER))
        .user_agent(CHECK_USER_AGENT)
        .build()
        .into()
}

/// The breach checks' User-Agent: the app's name only.
pub const CHECK_USER_AGENT: &str = "Keycove";
const CHECK_CONNECT: Duration = Duration::from_secs(10);
const CHECK_ANSWER: Duration = Duration::from_secs(20);

/// The rustls crypto provider the build chose.
pub(crate) fn crypto() -> Arc<rustls::crypto::CryptoProvider> {
    #[cfg(feature = "aws-lc")]
    return Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    // rustls marks ring as lacking the post-quantum key exchange; the phones take classic
    // X25519 for a build without extra tools.
    #[cfg(not(feature = "aws-lc"))]
    #[allow(deprecated)]
    return Arc::new(rustls::crypto::ring::default_provider());
}

pub(crate) fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or_default()
}

pub(crate) fn offline(error: ureq::Error) -> Error {
    Error::Offline(Provider::Google, error.to_string())
}

/// A response's status and body, at most [`MAX_DOWNLOAD`] of it.
pub(crate) fn body(mut response: ureq::http::Response<ureq::Body>) -> std::result::Result<(u16, Vec<u8>), ureq::Error> {
    let status = response.status().as_u16();
    let body = response.body_mut().with_config().limit(MAX_DOWNLOAD).read_to_vec()?;
    Ok((status, body))
}

/// Reads a response, turning Google's error JSON into [`Error::Api`].
pub(crate) fn read(response: ureq::http::Response<ureq::Body>) -> Result<Vec<u8>> {
    let (status, body) = body(response).map_err(offline)?;
    if (200..300).contains(&status) {
        return Ok(body);
    }
    Err(api_error(status, &body))
}

/// Google's error JSON (or the start of whatever came) as [`Error::Api`].
fn api_error(status: u16, body: &[u8]) -> Error {
    #[derive(Deserialize)]
    struct Wrapper {
        error: Option<serde_json::Value>,
        error_description: Option<String>,
    }
    let message = serde_json::from_slice::<Wrapper>(body)
        .ok()
        .and_then(|wrapper| {
            wrapper.error_description.or_else(|| {
                wrapper.error.map(|error| match error {
                    serde_json::Value::String(text) => text,
                    other => other
                        .get("message")
                        .and_then(|message| message.as_str())
                        .unwrap_or_default()
                        .to_owned(),
                })
            })
        })
        .unwrap_or_else(|| String::from_utf8_lossy(body).chars().take(200).collect());
    Error::Api(Provider::Google, status, message)
}

/// Reads a successful response's body a piece at a time (at most [`MAX_DOWNLOAD`]), telling
/// `progress` the bytes received so far; an error answer as [`read`] does.
fn read_with(response: ureq::http::Response<ureq::Body>, progress: &mut dyn FnMut(u64)) -> Result<Vec<u8>> {
    use std::io::Read;
    if !response.status().is_success() {
        return read(response);
    }
    let expected = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0)
        .min(MAX_DOWNLOAD);
    let mut reader = response.into_body().into_with_config().limit(MAX_DOWNLOAD).reader();
    let mut bytes = Vec::with_capacity(expected as usize);
    let mut piece = vec![0; 64 * 1024];
    loop {
        match reader.read(&mut piece) {
            Ok(0) => return Ok(bytes),
            Ok(read) => {
                bytes.extend_from_slice(&piece[..read]);
                progress(bytes.len() as u64);
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(Error::Offline(Provider::Google, error.to_string())),
        }
    }
}

pub(crate) fn urlencode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Hands out Google access tokens where the system keeps the Google sign-in (the phones' Play
/// services and Google Sign-In), so Keycove keeps no refresh token there.
pub trait AccessTokens: Send {
    /// A token for Drive. `refused` is one Google just turned down: hand out a fresh one.
    /// [`Error::SignedOut`] when the person has to sign in again.
    fn token(&mut self, refused: Option<&str>) -> Result<String>;
}

/// How a [`GoogleDrive`] gets its access tokens.
enum Auth {
    /// Keycove's own sign-in (the desktop): refreshed with the refresh token it keeps.
    Refresh(Tokens),
    /// From the system, the latest one kept.
    Provided { source: Box<dyn AccessTokens>, current: Option<SecretString>, email: String },
}

/// A signed-in Google Drive account.
pub struct GoogleDrive {
    auth: Auth,
    agent: ureq::Agent,
    /// Set when the access token was refreshed, so the caller can store the new tokens.
    refreshed: bool,
}

impl GoogleDrive {
    pub fn new(tokens: Tokens) -> Self {
        Self { auth: Auth::Refresh(tokens), agent: agent(), refreshed: false }
    }

    /// An account the system signed in to, `email` as [`GoogleDrive::email`] found it.
    pub fn with_access_tokens(source: Box<dyn AccessTokens>, email: String) -> Self {
        Self { auth: Auth::Provided { source, current: None, email }, agent: agent(), refreshed: false }
    }

    /// Asks Google for the signed-in account's address.
    pub fn email(&mut self) -> Result<String> {
        #[derive(Deserialize)]
        struct About {
            user: Option<User>,
        }
        #[derive(Deserialize)]
        struct User {
            #[serde(rename = "emailAddress")]
            email: Option<String>,
        }
        let url = format!("{API}/about?fields={}", urlencode("user(emailAddress)"));
        let body = self.call(|agent, bearer| agent.get(&url).header("Authorization", bearer).call())?;
        let about: About = serde_json::from_slice(&body).map_err(|error| Error::Offline(Provider::Google, error.to_string()))?;
        Ok(about.user.and_then(|user| user.email).unwrap_or_default())
    }

    fn bearer(&mut self) -> Result<String> {
        let token = match &mut self.auth {
            Auth::Refresh(tokens) if tokens.expires_at > now() => tokens.access.expose().to_owned(),
            Auth::Refresh(_) => {
                self.renew()?;
                return self.bearer();
            }
            Auth::Provided { source, current, .. } => match current {
                Some(token) => token.expose().to_owned(),
                None => {
                    let token = source.token(None)?;
                    *current = Some(SecretString::new(&token));
                    token
                }
            },
        };
        Ok(format!("Bearer {token}"))
    }

    /// A new access token: refreshed, or a fresh one from the system for the one Google refused.
    fn renew(&mut self) -> Result<()> {
        let tokens = match &mut self.auth {
            Auth::Refresh(tokens) => tokens,
            Auth::Provided { source, current, .. } => {
                let refused = current.take();
                *current = Some(SecretString::new(&source.token(refused.as_ref().map(SecretString::expose))?));
                return Ok(());
            }
        };
        let client = client().ok_or(Error::NotConfigured(Provider::Google))?;
        let response = self
            .agent
            .post(TOKEN_URL)
            .send_form([
                ("client_id", client.id.as_str()),
                ("client_secret", client.secret.as_str()),
                ("refresh_token", tokens.refresh.expose()),
                ("grant_type", "refresh_token"),
            ])
            .map_err(offline)?;
        let body = match read(response) {
            Ok(body) => zeroize::Zeroizing::new(body),
            // invalid_grant: revoked, expired or the password changed.
            Err(Error::Api(_, 400 | 401, _)) => return Err(Error::SignedOut(Provider::Google)),
            Err(error) => return Err(error),
        };
        let fresh: oauth::TokenResponse =
            serde_json::from_slice(&body).map_err(|error| Error::Offline(Provider::Google, error.to_string()))?;
        tokens.access = fresh.access_token;
        tokens.expires_at = now() + fresh.expires_in - 60;
        if let Some(refresh) = fresh.refresh_token {
            tokens.refresh = refresh;
        }
        self.refreshed = true;
        Ok(())
    }

    /// Sends a request, renewing the access token once if Google says it expired early.
    fn call(
        &mut self,
        send: impl Fn(&ureq::Agent, &str) -> std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<Vec<u8>> {
        read(self.respond(send)?)
    }

    /// Sends a request and gives its answer unread, renewing the access token once if Google
    /// says it expired early.
    fn respond(
        &mut self,
        send: impl Fn(&ureq::Agent, &str) -> std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<ureq::http::Response<ureq::Body>> {
        let bearer = self.bearer()?;
        let response = send(&self.agent, &bearer).map_err(offline)?;
        if response.status() != 401 {
            return Ok(response);
        }
        self.renew()?;
        let bearer = self.bearer()?;
        let response = send(&self.agent, &bearer).map_err(offline)?;
        if response.status() == 401 {
            return Err(self.refused_twice(read(response).err()));
        }
        Ok(response)
    }

    /// The error for a token refused again after renewing it: a fresh token from the system
    /// refused too means the grant is gone.
    fn refused_twice(&self, error: Option<Error>) -> Error {
        match self.auth {
            Auth::Provided { .. } => Error::SignedOut(Provider::Google),
            Auth::Refresh(_) => error.unwrap_or_else(|| Error::Api(Provider::Google, 401, String::new())),
        }
    }

    /// Uploads `bytes` through a resumable session (`docs/sync.md`): created as `name` in the
    /// app folder, or replacing the file `existing`. Returns Drive's answer, the file's JSON.
    fn upload_resumable(&mut self, name: &str, existing: Option<&str>, bytes: &[u8], progress: &mut dyn FnMut(u64)) -> Result<Vec<u8>> {
        let fields = urlencode("id,name,modifiedTime,size");
        let (url, metadata) = match existing {
            Some(id) => (format!("{UPLOAD}/files/{}?uploadType=resumable&fields={fields}", urlencode(id)), None),
            None => (
                format!("{UPLOAD}/files?uploadType=resumable&fields={fields}"),
                Some(serde_json::json!({ "name": name, "parents": ["appDataFolder"] }).to_string()),
            ),
        };
        let mut session = DriveSession { drive: self, url, metadata, total: bytes.len() as u64 };
        match resumable::upload(&mut session, bytes, progress) {
            Err(Error::Api(_, 401, message)) => Err(self.refused_twice(Some(Error::Api(Provider::Google, 401, message)))),
            other => other,
        }
    }
}

/// One resumable upload's requests, through the drive's connection and tokens.
struct DriveSession<'a> {
    drive: &'a mut GoogleDrive,
    /// Where the session opens.
    url: String,
    /// The new file's metadata (POST); `None` replaces the file the URL names (PATCH).
    metadata: Option<String>,
    total: u64,
}

/// A response as the resumable protocol reads it.
fn answer(response: ureq::http::Response<ureq::Body>) -> Result<resumable::Answer> {
    let header = |name: &str| response.headers().get(name).and_then(|value| value.to_str().ok()).map(str::to_owned);
    let (range, location) = (header("range"), header("location"));
    let (status, body) = body(response).map_err(offline)?;
    Ok(resumable::Answer { status, range, location, body })
}

impl resumable::Transport for DriveSession<'_> {
    fn open(&mut self) -> Result<resumable::Answer> {
        let bearer = self.drive.bearer()?;
        let length = self.total.to_string();
        let agent = &self.drive.agent;
        let request = match self.metadata {
            Some(_) => agent.post(&self.url),
            None => agent.patch(&self.url),
        };
        let response = request
            .header("Authorization", &bearer)
            .header("Content-Type", "application/json; charset=UTF-8")
            .header("X-Upload-Content-Type", "application/octet-stream")
            .header("X-Upload-Content-Length", &length)
            .send(self.metadata.as_deref().unwrap_or("{}").as_bytes())
            .map_err(offline)?;
        answer(response)
    }

    fn put(&mut self, session: &str, range: &str, chunk: &[u8]) -> Result<resumable::Answer> {
        let bearer = self.drive.bearer()?;
        // 308 is Drive's "resume incomplete", not a redirect to follow.
        let response = self
            .drive
            .agent
            .put(session)
            .config()
            .max_redirects(0)
            .build()
            .header("Authorization", &bearer)
            .header("Content-Range", range)
            .send(chunk)
            .map_err(offline)?;
        answer(response)
    }

    fn renew(&mut self) -> Result<()> {
        self.drive.renew()
    }

    fn pause(&mut self, attempt: u32) {
        std::thread::sleep(Duration::from_millis(500 * u64::from(attempt)));
    }

    fn refused(&self, answer: resumable::Answer) -> Error {
        api_error(answer.status, &answer.body)
    }
}

impl Store for GoogleDrive {
    fn provider(&self) -> Provider {
        Provider::Google
    }

    fn account(&self) -> String {
        match &self.auth {
            Auth::Refresh(tokens) => tokens.email.clone(),
            Auth::Provided { email, .. } => email.clone(),
        }
    }

    fn take_session_changed(&mut self) -> bool {
        std::mem::take(&mut self.refreshed)
    }

    /// The tokens; nothing when the system keeps the sign-in.
    fn session(&self) -> Zeroizing<Vec<u8>> {
        match &self.auth {
            Auth::Refresh(tokens) => tokens.to_json(),
            Auth::Provided { .. } => Zeroizing::new(Vec::new()),
        }
    }

    /// Files in the app folder whose names start with `prefix`.
    fn list(&mut self, prefix: &str) -> Result<Vec<RemoteFile>> {
        #[derive(Deserialize)]
        struct Page {
            #[serde(default)]
            files: Vec<DriveFile>,
            #[serde(rename = "nextPageToken")]
            next: Option<String>,
        }
        let query = format!("name contains '{}' and trashed = false", prefix.replace(['\'', '\\'], ""));
        let mut files = Vec::new();
        let mut page_token: Option<String> = None;
        loop {
            let mut url = format!(
                "{API}/files?spaces=appDataFolder&pageSize=200&fields={}&q={}",
                urlencode("nextPageToken,files(id,name,modifiedTime,size)"),
                urlencode(&query)
            );
            if let Some(token) = &page_token {
                url.push_str(&format!("&pageToken={}", urlencode(token)));
            }
            let body = self.call(|agent, bearer| agent.get(&url).header("Authorization", bearer).call())?;
            let page: Page = serde_json::from_slice(&body).map_err(|error| Error::Offline(Provider::Google, error.to_string()))?;
            files.extend(page.files.into_iter().filter(|file| file.name.starts_with(prefix)).map(RemoteFile::from));
            match page.next {
                Some(next) => page_token = Some(next),
                None => return Ok(files),
            }
        }
    }

    fn download(&mut self, id: &str) -> Result<Vec<u8>> {
        self.download_with(id, &mut |_| {})
    }

    /// Read in 64 KiB pieces, each one reported.
    fn download_with(&mut self, id: &str, progress: &mut dyn FnMut(u64)) -> Result<Vec<u8>> {
        let url = format!("{API}/files/{}?alt=media", urlencode(id));
        let response = self.respond(|agent, bearer| agent.get(&url).header("Authorization", bearer).call())?;
        read_with(response, progress)
    }

    /// Creates `name`, or overwrites the file `existing` in place.
    fn upload(&mut self, name: &str, existing: Option<&str>, bytes: &[u8]) -> Result<RemoteFile> {
        self.upload_with(name, existing, bytes, &mut |_| {})
    }

    /// A file over 4 MiB goes up in 1 MiB pieces through a resumable session, each piece
    /// reported; a smaller one in one request, reported once it is up.
    fn upload_with(&mut self, name: &str, existing: Option<&str>, bytes: &[u8], progress: &mut dyn FnMut(u64)) -> Result<RemoteFile> {
        let fields = urlencode("id,name,modifiedTime,size");
        let body = match existing {
            _ if resumable::resumable_for(bytes.len() as u64) => self.upload_resumable(name, existing, bytes, progress)?,
            Some(id) => {
                let url = format!("{UPLOAD}/files/{}?uploadType=media&fields={fields}", urlencode(id));
                self.call(|agent, bearer| {
                    agent
                        .patch(&url)
                        .header("Authorization", bearer)
                        .header("Content-Type", "application/octet-stream")
                        .send(bytes)
                })?
            }
            None => {
                let url = format!("{UPLOAD}/files?uploadType=multipart&fields={fields}");
                let boundary = format!("keycove-{:032x}", u128::from_le_bytes(keycove_crypto::random_array().map_err(|error| Error::Offline(Provider::Google, error.to_string()))?));
                let metadata = serde_json::json!({ "name": name, "parents": ["appDataFolder"] });
                let mut multipart = Vec::with_capacity(bytes.len() + 512);
                multipart.extend_from_slice(
                    format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{metadata}\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes(),
                );
                multipart.extend_from_slice(bytes);
                multipart.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
                let content_type = format!("multipart/related; boundary={boundary}");
                self.call(|agent, bearer| {
                    agent
                        .post(&url)
                        .header("Authorization", bearer)
                        .header("Content-Type", &content_type)
                        .send(&multipart[..])
                })?
            }
        };
        progress(bytes.len() as u64);
        serde_json::from_slice::<DriveFile>(&body)
            .map(RemoteFile::from)
            .map_err(|error| Error::Offline(Provider::Google, error.to_string()))
    }

    fn delete(&mut self, id: &str) -> Result<()> {
        let url = format!("{API}/files/{}", urlencode(id));
        match self.call(|agent, bearer| agent.delete(&url).header("Authorization", bearer).call()) {
            Ok(_) | Err(Error::Api(_, 404, _)) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Withdraws Keycove's access at Google: revoking either token ends the whole grant.
    fn disconnect(mut self: Box<Self>) {
        let token = match &mut self.auth {
            Auth::Refresh(tokens) => tokens.refresh.expose().to_owned(),
            Auth::Provided { source, current, .. } => match current.take() {
                Some(token) => token.expose().to_owned(),
                None => match source.token(None) {
                    Ok(token) => token,
                    Err(_) => return,
                },
            },
        };
        let url = Zeroizing::new(format!("{REVOKE_URL}?token={}", urlencode(&token)));
        let _ = self
            .agent
            .post(url.as_str())
            .header("Content-Type", "application/x-www-form-urlencoded")
            .send_empty();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_queries() {
        assert_eq!(urlencode("name contains 'kc-'"), "name%20contains%20%27kc-%27");
        assert_eq!(urlencode("a~b.c_d-e"), "a~b.c_d-e");
    }

    #[test]
    fn reads_file_lists() {
        let json = br#"{"files":[{"id":"1","name":"kc-a","modifiedTime":"2026-01-01T00:00:00.000Z","size":"42"}]}"#;
        #[derive(Deserialize)]
        struct Page {
            files: Vec<DriveFile>,
        }
        let page: Page = serde_json::from_slice(json).unwrap();
        let file = RemoteFile::from(page.files.into_iter().next().unwrap());
        assert_eq!(file.size, 42);
        assert_eq!(file.modified, "2026-01-01T00:00:00.000Z");
    }

    #[test]
    fn system_tokens_keep_no_session() {
        struct Fixed;
        impl AccessTokens for Fixed {
            fn token(&mut self, refused: Option<&str>) -> Result<String> {
                match refused {
                    None => Ok("ya29.first".into()),
                    Some(_) => Err(Error::SignedOut(Provider::Google)),
                }
            }
        }
        let mut drive = GoogleDrive::with_access_tokens(Box::new(Fixed), "me@example.com".into());
        assert_eq!(drive.account(), "me@example.com");
        assert!(drive.session().is_empty());
        assert_eq!(drive.bearer().unwrap(), "Bearer ya29.first");
        assert!(matches!(drive.renew(), Err(Error::SignedOut(Provider::Google))));
        assert!(!drive.take_session_changed());
    }

    #[test]
    fn tokens_round_trip_without_debug_leaks() {
        let tokens = Tokens {
            access: SecretString::new("ya29.access"),
            refresh: SecretString::new("1//refresh"),
            expires_at: 5,
            email: "user@example.com".into(),
        };
        let json = tokens.to_json();
        let back = Tokens::from_json(&json).unwrap();
        assert_eq!(back.refresh.expose(), "1//refresh");
        assert!(!format!("{back:?}").contains("refresh\""));
        assert!(!format!("{back:?}").contains("ya29"));
    }

    /// Needs the network: `cargo test -p keycove-drive -- --ignored`.
    #[test]
    #[ignore]
    #[cfg(feature = "aws-lc")]
    fn google_handshake_is_post_quantum() {
        use std::io::Write;
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let mut connection =
            rustls::ClientConnection::new(Arc::new(config), "www.googleapis.com".try_into().unwrap()).unwrap();
        let mut socket = std::net::TcpStream::connect("www.googleapis.com:443").unwrap();
        while connection.is_handshaking() {
            connection.complete_io(&mut socket).unwrap();
        }
        let _ = connection.writer().flush();
        let group = connection.negotiated_key_exchange_group().unwrap().name();
        assert_eq!(group, rustls::NamedGroup::X25519MLKEM768, "negotiated {group:?}");
    }

    #[test]
    fn unmasks_what_the_build_masked() {
        // Compared with the environment at run time, so the test binary holds no plain copy.
        match std::env::var("KEYCOVE_GOOGLE_CLIENT_ID") {
            Ok(expected) if configured() => assert_eq!(client().unwrap().id.as_str(), expected),
            _ => {}
        }
        let pad = [0x5a, 0x01, 0xff];
        let masked: Vec<u8> = b"abc".iter().zip(pad).map(|(byte, key)| byte ^ key).collect();
        assert_eq!(unmask(&pad, &masked).as_str(), "abc");
    }

    #[test]
    fn builds_a_tls_agent() {
        let _ = agent();
    }
}
