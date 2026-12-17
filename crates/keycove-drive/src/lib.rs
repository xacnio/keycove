//! Google Drive as a dumb mailbox for sealed vault snapshots.
//!
//! Only the hidden app folder is used (`drive.appdata` scope): Keycove cannot see the user's
//! files, and the user does not see Keycove's in their Drive. Everything put there is already
//! sealed by the vault key; Google holds ciphertext and a refresh token's worth of trust.
//!
//! Every call blocks. Run them off the UI thread.

use keycove_i18n::{t, tr};
pub mod favicon;
mod oauth;
pub mod pwned;
pub mod xposed;

pub use oauth::{AuthError, authorize};

use keycove_core::SecretString;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use zeroize::Zeroizing;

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
pub fn configured() -> bool {
    !CLIENT_ID_MASKED.is_empty()
}

#[derive(Debug)]
pub enum Error {
    /// This build has no Google OAuth client.
    NotConfigured,
    /// The account was disconnected or the access revoked; sign in again.
    SignedOut,
    /// No connection (or Google did not answer).
    Offline(String),
    /// Google answered with an error.
    Api(u16, String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotConfigured => f.write_str(t("Google Drive isn’t available in this build")),
            Error::SignedOut => f.write_str(t("Sign in to your Google account again")),
            Error::Offline(reason) => f.write_str(&tr!("Couldn’t reach Google Drive ({reason})", reason)),
            Error::Api(status, message) => f.write_str(&tr!("Google Drive error {status}: {message}", status, message)),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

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

/// A file in the hidden app folder.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct RemoteFile {
    pub id: String,
    pub name: String,
    /// RFC 3339; changes on every upload, so it tells whether a download is needed.
    #[serde(rename = "modifiedTime", default)]
    pub modified: String,
    #[serde(default, deserialize_with = "number_string")]
    pub size: u64,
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
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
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

pub(crate) fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or_default()
}

pub(crate) fn offline(error: ureq::Error) -> Error {
    Error::Offline(error.to_string())
}

/// Reads a response, turning Google's error JSON into [`Error::Api`].
pub(crate) fn read(mut response: ureq::http::Response<ureq::Body>) -> Result<Vec<u8>> {
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_DOWNLOAD)
        .read_to_vec()
        .map_err(offline)?;
    if (200..300).contains(&status) {
        return Ok(body);
    }
    #[derive(Deserialize)]
    struct Wrapper {
        error: Option<serde_json::Value>,
        error_description: Option<String>,
    }
    let message = serde_json::from_slice::<Wrapper>(&body)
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
        .unwrap_or_else(|| String::from_utf8_lossy(&body).chars().take(200).collect());
    Err(Error::Api(status, message))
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

/// A signed-in Drive account.
pub struct Drive {
    tokens: Tokens,
    agent: ureq::Agent,
    /// Set when the access token was refreshed, so the caller can store the new tokens.
    refreshed: bool,
}

impl Drive {
    pub fn new(tokens: Tokens) -> Self {
        Self {
            tokens,
            agent: agent(),
            refreshed: false,
        }
    }

    pub fn email(&self) -> &str {
        &self.tokens.email
    }

    pub fn tokens(&self) -> &Tokens {
        &self.tokens
    }

    /// True once after the tokens changed and should be saved again.
    pub fn take_refreshed(&mut self) -> bool {
        std::mem::take(&mut self.refreshed)
    }

    fn bearer(&mut self) -> Result<String> {
        if self.tokens.expires_at <= now() {
            self.refresh()?;
        }
        Ok(format!("Bearer {}", self.tokens.access.expose()))
    }

    fn refresh(&mut self) -> Result<()> {
        let client = client().ok_or(Error::NotConfigured)?;
        let response = self
            .agent
            .post(TOKEN_URL)
            .send_form([
                ("client_id", client.id.as_str()),
                ("client_secret", client.secret.as_str()),
                ("refresh_token", self.tokens.refresh.expose()),
                ("grant_type", "refresh_token"),
            ])
            .map_err(offline)?;
        let body = match read(response) {
            Ok(body) => zeroize::Zeroizing::new(body),
            // invalid_grant: revoked, expired or the password changed.
            Err(Error::Api(400 | 401, _)) => return Err(Error::SignedOut),
            Err(error) => return Err(error),
        };
        let fresh: oauth::TokenResponse =
            serde_json::from_slice(&body).map_err(|error| Error::Offline(error.to_string()))?;
        self.tokens.access = fresh.access_token;
        self.tokens.expires_at = now() + fresh.expires_in - 60;
        if let Some(refresh) = fresh.refresh_token {
            self.tokens.refresh = refresh;
        }
        self.refreshed = true;
        Ok(())
    }

    /// Sends a request, refreshing the access token once if Google says it expired early.
    fn call(
        &mut self,
        send: impl Fn(&ureq::Agent, &str) -> std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<Vec<u8>> {
        let bearer = self.bearer()?;
        match read(send(&self.agent, &bearer).map_err(offline)?) {
            Err(Error::Api(401, _)) => {
                self.refresh()?;
                let bearer = self.bearer()?;
                read(send(&self.agent, &bearer).map_err(offline)?)
            }
            other => other,
        }
    }

    /// Files in the app folder whose names start with `prefix`.
    pub fn list(&mut self, prefix: &str) -> Result<Vec<RemoteFile>> {
        #[derive(Deserialize)]
        struct Page {
            #[serde(default)]
            files: Vec<RemoteFile>,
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
            let page: Page = serde_json::from_slice(&body).map_err(|error| Error::Offline(error.to_string()))?;
            files.extend(page.files.into_iter().filter(|file| file.name.starts_with(prefix)));
            match page.next {
                Some(next) => page_token = Some(next),
                None => return Ok(files),
            }
        }
    }

    pub fn download(&mut self, id: &str) -> Result<Vec<u8>> {
        let url = format!("{API}/files/{}?alt=media", urlencode(id));
        self.call(|agent, bearer| agent.get(&url).header("Authorization", bearer).call())
    }

    /// Creates `name`, or overwrites the file `existing` in place.
    pub fn upload(&mut self, name: &str, existing: Option<&str>, bytes: &[u8]) -> Result<RemoteFile> {
        let fields = urlencode("id,name,modifiedTime,size");
        let body = match existing {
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
                let boundary = format!("keycove-{:032x}", u128::from_le_bytes(keycove_crypto::random_array().map_err(|error| Error::Offline(error.to_string()))?));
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
        serde_json::from_slice(&body).map_err(|error| Error::Offline(error.to_string()))
    }

    pub fn delete(&mut self, id: &str) -> Result<()> {
        let url = format!("{API}/files/{}", urlencode(id));
        match self.call(|agent, bearer| agent.delete(&url).header("Authorization", bearer).call()) {
            Ok(_) | Err(Error::Api(404, _)) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Withdraws Keycove's access at Google. Best effort: the local tokens are dropped anyway.
    pub fn revoke(self) {
        let url = format!("{REVOKE_URL}?token={}", urlencode(self.tokens.refresh.expose()));
        let _ = self
            .agent
            .post(&url)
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
            files: Vec<RemoteFile>,
        }
        let page: Page = serde_json::from_slice(json).unwrap();
        assert_eq!(page.files[0].size, 42);
        assert_eq!(page.files[0].modified, "2026-01-01T00:00:00.000Z");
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
