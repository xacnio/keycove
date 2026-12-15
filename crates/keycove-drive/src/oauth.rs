//! Google sign-in for a desktop app: the system browser, a one-shot loopback listener and PKCE
//! (RFC 8252), so no password ever passes through Keycove and an intercepted code is useless.

use crate::{API, SCOPE, TOKEN_URL, Tokens, agent, client, now, offline, read, urlencode};
use keycove_core::SecretString;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const WAIT: Duration = Duration::from_secs(300);

#[derive(Debug)]
pub enum AuthError {
    NotConfigured,
    Cancelled,
    TimedOut,
    /// The user declined in the browser.
    Denied,
    Failed(String),
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AuthError::NotConfigured => f.write_str("bu sürümde Google Drive desteği yok"),
            AuthError::Cancelled => f.write_str("giriş iptal edildi"),
            AuthError::TimedOut => f.write_str("tarayıcıda onay beklenirken süre doldu"),
            AuthError::Denied => f.write_str("Google erişimi reddedildi"),
            AuthError::Failed(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for AuthError {}

impl From<crate::Error> for AuthError {
    fn from(error: crate::Error) -> Self {
        AuthError::Failed(error.to_string())
    }
}

#[derive(Deserialize)]
pub(crate) struct TokenResponse {
    pub access_token: SecretString,
    pub expires_in: i64,
    pub refresh_token: Option<SecretString>,
}

/// Signs in to Google. `open_browser` gets the consent URL; the call then blocks until the
/// browser comes back, `cancel` is set, or five minutes pass.
pub fn authorize(
    open_browser: impl FnOnce(String),
    cancel: &AtomicBool,
) -> Result<Tokens, AuthError> {
    let client = client().ok_or(AuthError::NotConfigured)?;
    let failed = |error: &dyn std::fmt::Display| AuthError::Failed(error.to_string());

    let verifier = Zeroizing::new(base64url(&keycove_crypto::random_array::<32>().map_err(|e| failed(&e))?));
    let challenge = base64url(&Sha256::digest(verifier.as_bytes()));
    let state = base64url(&keycove_crypto::random_array::<16>().map_err(|e| failed(&e))?);

    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| failed(&e))?;
    listener.set_nonblocking(true).map_err(|e| failed(&e))?;
    let port = listener.local_addr().map_err(|e| failed(&e))?.port();
    let redirect = format!("http://127.0.0.1:{port}");

    open_browser(format!(
        "{AUTH_URL}?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={challenge}\
         &code_challenge_method=S256&state={state}&access_type=offline&prompt=consent",
        urlencode(&client.id),
        urlencode(&redirect),
        urlencode(&format!("{SCOPE} email")),
    ));

    let code = wait_for_code(&listener, &state, cancel)?;

    let agent = agent();
    let response = agent
        .post(TOKEN_URL)
        .send_form([
            ("client_id", client.id.as_str()),
            ("client_secret", client.secret.as_str()),
            ("code", code.as_str()),
            ("code_verifier", verifier.as_str()),
            ("grant_type", "authorization_code"),
            ("redirect_uri", redirect.as_str()),
        ])
        .map_err(|e| AuthError::from(offline(e)))?;
    let body = Zeroizing::new(read(response)?);
    let tokens: TokenResponse = serde_json::from_slice(&body).map_err(|e| failed(&e))?;
    let refresh = tokens
        .refresh_token
        .ok_or_else(|| AuthError::Failed("Google kalıcı erişim vermedi; yeniden deneyin".into()))?;

    #[derive(Deserialize)]
    struct About {
        user: Option<User>,
    }
    #[derive(Deserialize)]
    struct User {
        #[serde(rename = "emailAddress")]
        email: Option<String>,
    }
    let email = agent
        .get(format!("{API}/about?fields={}", urlencode("user(emailAddress)")))
        .header("Authorization", format!("Bearer {}", tokens.access_token.expose()))
        .call()
        .ok()
        .and_then(|response| read(response).ok())
        .and_then(|body| serde_json::from_slice::<About>(&body).ok())
        .and_then(|about| about.user?.email)
        .unwrap_or_default();

    Ok(Tokens {
        access: tokens.access_token,
        refresh,
        expires_at: now() + tokens.expires_in - 60,
        email,
    })
}

/// Serves the loopback redirect. Requests without the right `state` (a favicon, another local
/// program guessing the port) are answered and ignored.
fn wait_for_code(listener: &TcpListener, state: &str, cancel: &AtomicBool) -> Result<Zeroizing<String>, AuthError> {
    let deadline = Instant::now() + WAIT;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(AuthError::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(AuthError::TimedOut);
        }
        let mut stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(150));
                continue;
            }
            Err(error) => return Err(AuthError::Failed(error.to_string())),
        };
        let Some(query) = read_query(&mut stream) else {
            respond(&mut stream, "404 Not Found", "");
            continue;
        };
        let mut code = None;
        let mut error = None;
        let mut got_state = None;
        for pair in query.split('&') {
            match pair.split_once('=') {
                Some(("code", value)) => code = Some(Zeroizing::new(urldecode(value))),
                Some(("error", value)) => error = Some(urldecode(value)),
                Some(("state", value)) => got_state = Some(urldecode(value)),
                _ => {}
            }
        }
        if got_state.as_deref() != Some(state) {
            respond(&mut stream, "400 Bad Request", "");
            continue;
        }
        if let Some(code) = code {
            respond(&mut stream, "200 OK", PAGE_DONE);
            return Ok(code);
        }
        respond(&mut stream, "200 OK", PAGE_DENIED);
        return Err(match error.as_deref() {
            Some("access_denied") | None => AuthError::Denied,
            Some(other) => AuthError::Failed(other.to_owned()),
        });
    }
}

fn read_query(stream: &mut TcpStream) -> Option<String> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    let mut buffer = Zeroizing::new(vec![0u8; 8192]);
    let mut filled = 0;
    while filled < buffer.len() {
        let read = stream.read(&mut buffer[filled..]).ok()?;
        if read == 0 {
            break;
        }
        filled += read;
        if buffer[..filled].windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
    }
    let request = std::str::from_utf8(&buffer[..filled]).ok()?;
    let target = request.lines().next()?.strip_prefix("GET ")?.split(' ').next()?;
    let (path, query) = target.split_once('?')?;
    (path == "/").then(|| query.to_owned())
}

fn respond(stream: &mut TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
}

const PAGE_DONE: &str = "<!doctype html><meta charset=utf-8><title>Keycove</title>\
<body style=\"margin:0;height:100vh;display:grid;place-items:center;background:#0d1117;color:#e6edf3;font-family:system-ui\">\
<div style=\"text-align:center\"><h2>Keycove Google Drive'a bağlandı \u{2713}</h2><p style=\"opacity:.7\">Bu sekmeyi kapatıp Keycove'a dönebilirsiniz.</p></div>";

const PAGE_DENIED: &str = "<!doctype html><meta charset=utf-8><title>Keycove</title>\
<body style=\"margin:0;height:100vh;display:grid;place-items:center;background:#0d1117;color:#e6edf3;font-family:system-ui\">\
<div style=\"text-align:center\"><h2>Bağlantı yapılmadı</h2><p style=\"opacity:.7\">Keycove'a dönüp yeniden deneyebilirsiniz.</p></div>";

fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for index in 0..=chunk.len() {
            out.push(ALPHABET[(n >> (18 - 6 * index) & 63) as usize] as char);
        }
    }
    out
}

fn urldecode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = |at: usize| bytes.get(at).and_then(|byte| (*byte as char).to_digit(16));
        match bytes[index] {
            b'%' => match (hex(index + 1), hex(index + 2)) {
                (Some(high), Some(low)) => {
                    out.push((high * 16 + low) as u8);
                    index += 3;
                    continue;
                }
                _ => out.push(b'%'),
            },
            b'+' => out.push(b' '),
            byte => out.push(byte),
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_base64url_like_rfc_7636() {
        // RFC 7636 appendix B.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            base64url(&Sha256::digest(verifier.as_bytes())),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(base64url(b"f"), "Zg");
        assert_eq!(base64url(b"fo"), "Zm8");
        assert_eq!(base64url(b"foo"), "Zm9v");
    }

    #[test]
    fn decodes_redirect_values() {
        assert_eq!(urldecode("4%2F0Ab_cd"), "4/0Ab_cd");
        assert_eq!(urldecode("a+b%"), "a b%");
        assert_eq!(urldecode("%zz"), "%zz");
    }

    #[test]
    fn loopback_ignores_strangers_and_takes_the_right_code() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let sender = std::thread::spawn(move || {
            for request in [
                "GET /favicon.ico HTTP/1.1\r\n\r\n".to_owned(),
                "GET /?code=evil&state=wrong HTTP/1.1\r\n\r\n".to_owned(),
                "GET /?state=s3&code=4%2Fgood&scope=x HTTP/1.1\r\nHost: x\r\n\r\n".to_owned(),
            ] {
                let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
                stream.write_all(request.as_bytes()).unwrap();
                let mut reply = String::new();
                let _ = stream.read_to_string(&mut reply);
            }
        });
        let code = wait_for_code(&listener, "s3", &AtomicBool::new(false)).unwrap();
        assert_eq!(code.as_str(), "4/good");
        sender.join().unwrap();
    }

    #[test]
    fn loopback_reports_denial_and_cancel() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            stream.write_all(b"GET /?error=access_denied&state=s HTTP/1.1\r\n\r\n").unwrap();
            let _ = stream.read_to_string(&mut String::new());
        });
        assert!(matches!(
            wait_for_code(&listener, "s", &AtomicBool::new(false)),
            Err(AuthError::Denied)
        ));
        assert!(matches!(
            wait_for_code(&listener, "s", &AtomicBool::new(true)),
            Err(AuthError::Cancelled)
        ));
    }
}
