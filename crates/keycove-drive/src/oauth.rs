// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Google desktop sign-in: system browser, loopback redirect and PKCE (RFC 8252).

use keycove_i18n::t;
use crate::loopback::{self, Answer, param};
use crate::{API, SCOPE, TOKEN_URL, Tokens, agent, client, now, offline, read, urlencode};
use keycove_sync::Provider;
use keycove_core::SecretString;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use zeroize::Zeroizing;

const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";

#[derive(Debug)]
pub enum AuthError {
    NotConfigured(Provider),
    Cancelled,
    TimedOut,
    Denied,
    Failed(String),
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AuthError::NotConfigured(provider) => f.write_str(&keycove_sync::not_configured(*provider)),
            AuthError::Cancelled => f.write_str(t("Sign-in canceled")),
            AuthError::TimedOut => f.write_str(t("Timed out waiting for approval in the browser")),
            AuthError::Denied => f.write_str(t("Google denied access")),
            AuthError::Failed(reason) => f.write_str(reason),
        }
    }
}

impl AuthError {
    /// For the problem log. `None` for what the user did on purpose.
    pub fn problem_code(&self) -> Option<&'static str> {
        match self {
            AuthError::Cancelled => None,
            AuthError::NotConfigured(_) => Some("not-configured"),
            AuthError::TimedOut => Some("timed-out"),
            AuthError::Denied => Some("denied"),
            AuthError::Failed(_) => Some("failed"),
        }
    }
}

impl std::error::Error for AuthError {}

impl From<keycove_sync::Error> for AuthError {
    fn from(error: keycove_sync::Error) -> Self {
        AuthError::Failed(error.to_string())
    }
}

#[derive(Deserialize)]
pub(crate) struct TokenResponse {
    pub access_token: SecretString,
    pub expires_in: i64,
    pub refresh_token: Option<SecretString>,
}

/// Blocks until the browser returns, `cancel` is set, or five minutes pass.
pub fn authorize(
    open_browser: impl FnOnce(String),
    cancel: &AtomicBool,
) -> Result<Tokens, AuthError> {
    let client = client().ok_or(AuthError::NotConfigured(Provider::Google))?;
    let failed = |error: &dyn std::fmt::Display| AuthError::Failed(error.to_string());

    let verifier = Zeroizing::new(base64url(&keycove_crypto::random_array::<32>().map_err(|e| failed(&e))?));
    let challenge = base64url(&Sha256::digest(verifier.as_bytes()));
    let state = base64url(&keycove_crypto::random_array::<16>().map_err(|e| failed(&e))?);

    let listener = loopback::listen("127.0.0.1:0")?;
    let port = listener.local_addr().map_err(|e| failed(&e))?.port();
    let redirect = format!("http://127.0.0.1:{port}");

    open_browser(format!(
        "{AUTH_URL}?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={challenge}\
         &code_challenge_method=S256&state={state}&access_type=offline&prompt=select_account%20consent",
        urlencode(&client.id),
        urlencode(&redirect),
        urlencode(SCOPE),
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
        .ok_or_else(|| AuthError::Failed(t("Google didn’t grant ongoing access. Try again").into()))?;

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

/// Requests without the right `state` are answered and ignored.
fn wait_for_code(listener: &TcpListener, state: &str, cancel: &AtomicBool) -> Result<Zeroizing<String>, AuthError> {
    loopback::wait(listener, "/", Provider::Google, cancel, |query| {
        if param(query, "state").as_deref().map(String::as_str) != Some(state) {
            return Answer::Ignore;
        }
        Answer::Done(match (param(query, "code"), param(query, "error")) {
            (Some(code), _) => Ok(code),
            (None, Some(error)) if error.as_str() != "access_denied" => Err(AuthError::Failed(error.to_string())),
            (None, _) => Err(AuthError::Denied),
        })
    })
}

pub(crate) fn base64url(bytes: &[u8]) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loopback::tests::send;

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
    fn loopback_ignores_strangers_and_takes_the_right_code() {
        let listener = loopback::listen("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let sender = send(
            port,
            vec![
                "GET /favicon.ico HTTP/1.1\r\n\r\n".to_owned(),
                "GET /?code=evil&state=wrong HTTP/1.1\r\n\r\n".to_owned(),
                "GET /?state=s3&code=4%2Fgood&scope=x HTTP/1.1\r\nHost: x\r\n\r\n".to_owned(),
            ],
        );
        let code = wait_for_code(&listener, "s3", &AtomicBool::new(false)).unwrap();
        assert_eq!(code.as_str(), "4/good");
        sender.join().unwrap();
    }

    #[test]
    fn loopback_reports_denial_and_cancel() {
        let listener = loopback::listen("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        send(port, vec!["GET /?error=access_denied&state=s HTTP/1.1\r\n\r\n".to_owned()]);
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
