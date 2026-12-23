// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Browser bridge: extension <-> native host <-> app, JSON envelopes over a user-only channel.
//! Requests need a pairing token; the app stores only its SHA-256.

use keycove_i18n::t;
pub mod browser;
pub mod pipe;

use keycove_core::SecretString;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use zeroize::Zeroizing;

pub const HOST_NAME: &str = "com.keycove.host";
/// Well under the 4 GiB native messaging limit.
pub const MAX_FRAME: usize = 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
pub struct Envelope {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(flatten)]
    pub request: Request,
    #[serde(flatten)]
    pub passkey: PasskeyOptions,
}

/// Optional passkey fields from newer AutoFill extensions, flattened beside the request's own.
/// Credential ids are base64 (standard or URL-safe).
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct PasskeyOptions {
    /// `allowCredentials`; empty means any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed: Vec<String>,
    /// `pubKeyCredParams`; empty means unspecified (WebAuthn reads it as ES256 and RS256).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub algorithms: Vec<i64>,
    /// `excludeCredentials`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded: Vec<String>,
    /// The system's AutoFill asked for a finger or a password for this request.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub user_verified: bool,
}

impl PasskeyOptions {
    /// Non-base64 ids are dropped.
    pub fn allowed_ids(&self) -> Vec<Vec<u8>> {
        self.allowed.iter().filter_map(|id| keycove_core::passkey::decode(id)).collect()
    }

    pub fn excluded_ids(&self) -> Vec<Vec<u8>> {
        self.excluded.iter().filter_map(|id| keycove_core::passkey::decode(id)).collect()
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    /// `code` is shown in both places; empty from a browser the app knows. No own `client`: the envelope's flattened field would win.
    Pair { browser: String, code: String },
    Status,
    Unlock,
    /// Master password typed in the popup. Paired browsers only; wrong guesses are throttled.
    UnlockPassword { password: SecretString },
    UnlockHello,
    /// Answered by the host.
    Launch,
    /// No secrets. `wide` adds `nearby` logins that their own setting keeps off this page.
    List {
        url: String,
        #[serde(default)]
        wide: bool,
    },
    /// `wide` admits a login from elsewhere on the site (picked in the popup).
    /// `icon`: the page's base64 icon, kept if the login has none.
    Fill {
        url: String,
        item: String,
        #[serde(default)]
        wide: bool,
        #[serde(default)]
        icon: Option<String>,
    },
    /// The first-ranked login on `url` that allows it, if filling on page load is on. Never the 2FA code.
    AutoFill { url: String },
    Totp {
        url: String,
        item: String,
        #[serde(default)]
        wide: bool,
    },
    /// Keycove asks in its own window; nothing is drawn on the page or saved unasked.
    OfferSave {
        url: String,
        username: SecretString,
        password: SecretString,
        #[serde(default)]
        icon: Option<String>,
    },
    /// TOTP key shown on a 2FA setup page, as text or an `otpauth://` link.
    OfferTotp {
        url: String,
        #[serde(default)]
        uri: Option<SecretString>,
        #[serde(default)]
        secret: Option<SecretString>,
        #[serde(default)]
        icon: Option<String>,
    },
    /// Backup codes copied on a 2FA setup page, attached to the key from the same site.
    BackupCodes { url: String, codes: SecretString },
    /// Page icon (base64) for that page's logins without one. Nothing is shown.
    SiteIcon { url: String, icon: String },
    NewLogin {
        url: String,
        #[serde(default)]
        icon: Option<String>,
    },
    Generate {
        #[serde(default)]
        rules: Option<GenerateRules>,
    },
    /// Through the app, which keeps it out of clipboard history and clears it on timeout.
    Copy { text: SecretString },
    /// No secrets. Only from the system's AutoFill, which has verified the page's relying party.
    PasskeyList { rp_id: String },
    /// `item`, `credential_id` or both (must match). Standard base64; client data hash is 32 bytes.
    PasskeyAssert {
        rp_id: String,
        #[serde(default)]
        item: Option<String>,
        #[serde(default)]
        credential_id: Option<String>,
        client_data_hash: String,
    },
    /// Refuses sites that take no ES256 key or accounts that already have a passkey.
    PasskeyCreate {
        rp_id: String,
        user_name: String,
        #[serde(default)]
        display_name: String,
        user_handle: String,
        client_data_hash: String,
    },
    CodeList { url: String },
    /// Uses `keycove_core::model::same_site` so the extension and app always agree. Needs no open
    /// vault. Older apps answer with an error, which the extension reads as "not the same site".
    SameSite { url: String, other: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasskeySummary {
    pub id: String,
    pub title: String,
    pub user_name: String,
    pub credential_id: String,
    pub user_handle: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenerateRules {
    pub length: usize,
    pub lowercase: bool,
    pub uppercase: bool,
    pub digits: bool,
    pub symbols: bool,
    /// Default set when absent.
    #[serde(default)]
    pub symbol_set: Option<String>,
    #[serde(default)]
    pub avoid_ambiguous: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Reply {
    pub id: u64,
    #[serde(flatten)]
    pub response: Response,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    Paired { token: String },
    Status {
        state: VaultState,
        paired: bool,
        #[serde(default)]
        reduce_motion: bool,
        /// While locked: the password can be typed in the extension (Secret Key is on this device).
        #[serde(default)]
        password_unlock: bool,
        #[serde(default)]
        hello: bool,
        /// The app knows this browser, so pairing needs no code to compare.
        #[serde(default)]
        known_browser: bool,
    },
    Ok,
    Logins { items: Vec<LoginSummary> },
    Credentials {
        username: Option<SecretString>,
        password: Option<SecretString>,
        totp: Option<SecretString>,
    },
    Code { code: SecretString, remaining: u32 },
    Passkeys { items: Vec<PasskeySummary> },
    /// Binary values in standard base64.
    PasskeyAssertion {
        credential_id: String,
        user_handle: String,
        authenticator_data: String,
        signature: String,
    },
    /// Binary values in standard base64.
    PasskeyRegistration {
        credential_id: String,
        attestation_object: String,
    },
    /// `bits`: entropy of the rules used.
    Generated {
        password: SecretString,
        #[serde(default)]
        bits: u32,
    },
    SameSite { same: bool },
    Error { code: ErrorCode, message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultState {
    Setup,
    Locked,
    Unlocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    NotRunning,
    NotPaired,
    Denied,
    Locked,
    NotFound,
    WrongSite,
    BadRequest,
    Failed,
    WrongPassword,
    TryLater,
}

impl Response {
    pub fn error(code: ErrorCode, message: impl Into<String>) -> Self {
        Response::Error {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginSummary {
    pub id: String,
    pub title: String,
    pub username: String,
    pub has_totp: bool,
    pub favorite: bool,
    /// On the site but outside the address the login is limited to.
    #[serde(default)]
    pub nearby: bool,
    #[serde(default)]
    pub host: String,
    /// Small PNG, base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// `light` (dark logo, light tile), `full` (fills the tile) or empty (inset on the dark tile).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon_style: String,
}

/// u32 little-endian length prefix, as native messaging uses on x86. `Ok(None)` at clean EOF.
pub fn read_frame(reader: &mut impl Read) -> std::io::Result<Option<Zeroizing<Vec<u8>>>> {
    let mut length = [0u8; 4];
    match reader.read_exact(&mut length) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let length = u32::from_le_bytes(length) as usize;
    if length > MAX_FRAME {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, t("Message too large")));
    }
    let mut frame = Zeroizing::new(vec![0u8; length]);
    reader.read_exact(&mut frame)?;
    Ok(Some(frame))
}

pub fn write_frame(writer: &mut impl Write, frame: &[u8]) -> std::io::Result<()> {
    let length = u32::try_from(frame.len())
        .ok()
        .filter(|length| *length as usize <= MAX_FRAME)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, t("Message too large")))?;
    writer.write_all(&length.to_le_bytes())?;
    writer.write_all(frame)?;
    writer.flush()
}

pub fn encode(reply: &Reply) -> Zeroizing<Vec<u8>> {
    // Size first so the buffer never reallocates and leaves copies of secrets behind.
    let mut counter = Counter(0);
    let _ = serde_json::to_writer(&mut counter, reply);
    let mut out = Zeroizing::new(Vec::with_capacity(counter.0));
    let _ = serde_json::to_writer(&mut *out, reply);
    out
}

struct Counter(usize);

impl Write for Counter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 += buf.len();
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let mut buffer = Vec::new();
        write_frame(&mut buffer, b"{\"id\":1}").unwrap();
        write_frame(&mut buffer, b"").unwrap();
        let mut reader = &buffer[..];
        assert_eq!(&read_frame(&mut reader).unwrap().unwrap()[..], b"{\"id\":1}");
        assert_eq!(&read_frame(&mut reader).unwrap().unwrap()[..], b"");
        assert!(read_frame(&mut reader).unwrap().is_none());
    }

    #[test]
    fn rejects_huge_frames() {
        let mut buffer = (MAX_FRAME as u32 + 1).to_le_bytes().to_vec();
        buffer.extend_from_slice(&[0; 8]);
        assert!(read_frame(&mut &buffer[..]).is_err());
    }

    #[test]
    fn parses_copy_requests() {
        let envelope: Envelope =
            serde_json::from_str(r#"{"id":4,"client":"c1","token":"ab","type":"copy","text":"123456"}"#).unwrap();
        match envelope.request {
            Request::Copy { text } => assert_eq!(text.expose(), "123456"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn asks_whether_two_pages_are_one_site() {
        let envelope: Envelope = serde_json::from_str(
            r#"{"id":9,"client":"c1","token":"ab","type":"same_site","url":"https://a.github.io/x","other":"https://b.github.io"}"#,
        )
        .unwrap();
        let Request::SameSite { url, other } = envelope.request else { panic!("not a same_site request") };
        assert!(!keycove_core::model::same_site(&url, &other));
        let reply = Reply { id: 9, response: Response::SameSite { same: false } };
        let text = String::from_utf8(encode(&reply).to_vec()).unwrap();
        assert!(text.contains(r#""type":"same_site""#) && text.contains(r#""same":false"#), "{text}");
    }

    #[test]
    fn parses_generate_requests() {
        let plain: Envelope = serde_json::from_str(r#"{"id":1,"type":"generate"}"#).unwrap();
        assert!(matches!(plain.request, Request::Generate { rules: None }));
        let ruled: Envelope = serde_json::from_str(
            r#"{"id":2,"type":"generate","rules":{"length":32,"lowercase":true,"uppercase":false,"digits":true,"symbols":false}}"#,
        )
        .unwrap();
        let Request::Generate { rules: Some(rules) } = ruled.request else { panic!() };
        assert_eq!(rules.length, 32);
        assert!(!rules.uppercase && !rules.avoid_ambiguous);
    }

    #[test]
    fn parses_unlock_requests() {
        let envelope: Envelope =
            serde_json::from_str(r#"{"id":5,"client":"c1","token":"ab","type":"unlock_password","password":"ana parola"}"#)
                .unwrap();
        let Request::UnlockPassword { password } = envelope.request else {
            panic!("not an unlock request");
        };
        assert_eq!(password.expose(), "ana parola");
        let hello: Envelope = serde_json::from_str(r#"{"id":6,"type":"unlock_hello"}"#).unwrap();
        assert!(matches!(hello.request, Request::UnlockHello));

        let status = Reply {
            id: 7,
            response: Response::Status {
                state: VaultState::Locked,
                paired: true,
                reduce_motion: false,
                password_unlock: true,
                hello: false,
                known_browser: false,
            },
        };
        let text = String::from_utf8(encode(&status).to_vec()).unwrap();
        assert!(text.contains(r#""password_unlock":true"#) && text.contains(r#""hello":false"#), "{text}");
        let wrong = Reply { id: 8, response: Response::error(ErrorCode::WrongPassword, "Incorrect master password.") };
        assert!(String::from_utf8(encode(&wrong).to_vec()).unwrap().contains(r#""code":"wrong_password""#));
    }

    #[test]
    fn parses_pair_requests() {
        let envelope: Envelope = serde_json::from_str(
            r#"{"id":1,"client":"c1","type":"pair","browser":"Google Chrome","code":"491 340"}"#,
        )
        .unwrap();
        assert_eq!(envelope.client.as_deref(), Some("c1"));
        assert!(matches!(envelope.request, Request::Pair { ref code, .. } if code == "491 340"));
    }


    #[test]
    fn parses_extension_messages() {
        let envelope: Envelope = serde_json::from_str(
            r#"{"id":3,"client":"c1","token":"ab","type":"fill","url":"https://github.com","item":"00ff"}"#,
        )
        .unwrap();
        assert_eq!(envelope.id, 3);
        assert!(matches!(envelope.request, Request::Fill { ref item, .. } if item == "00ff"));

        let offer: Envelope = serde_json::from_str(
            r#"{"id":4,"type":"offer_save","url":"https://x.com","username":"me","password":"p\"w"}"#,
        )
        .unwrap();
        let Request::OfferSave { password, icon, .. } = offer.request else { panic!() };
        assert_eq!(password.expose(), "p\"w");
        assert!(icon.is_none());

        let added: Envelope =
            serde_json::from_str(r#"{"id":5,"type":"new_login","url":"https://x.com","icon":"iVBORw0KGgo="}"#).unwrap();
        assert!(matches!(added.request, Request::NewLogin { icon: Some(ref icon), .. } if icon == "iVBORw0KGgo="));
        let icon: Envelope =
            serde_json::from_str(r#"{"id":6,"type":"site_icon","url":"https://x.com","icon":"iVBORw0KGgo="}"#).unwrap();
        assert!(matches!(icon.request, Request::SiteIcon { ref url, ref icon } if url == "https://x.com" && icon == "iVBORw0KGgo="));

        let auto: Envelope = serde_json::from_str(r#"{"id":6,"type":"auto_fill","url":"https://x.com/login"}"#).unwrap();
        assert!(matches!(auto.request, Request::AutoFill { ref url } if url == "https://x.com/login"));

        let setup: Envelope =
            serde_json::from_str(r#"{"id":7,"type":"offer_totp","url":"https://x.com/2fa","secret":"JBSW Y3DP"}"#).unwrap();
        let Request::OfferTotp { secret, uri, .. } = setup.request else { panic!() };
        assert_eq!(secret.map(|secret| secret.expose().to_owned()).as_deref(), Some("JBSW Y3DP"));
        assert!(uri.is_none());
    }

    #[test]
    fn passkey_options_are_optional() {
        let old: Envelope = serde_json::from_str(r#"{"id":1,"type":"passkey_list","rp_id":"example.com"}"#).unwrap();
        assert!(matches!(old.request, Request::PasskeyList { ref rp_id } if rp_id == "example.com"));
        assert!(old.passkey.allowed.is_empty());
        let listed: Envelope =
            serde_json::from_str(r#"{"id":2,"type":"passkey_list","rp_id":"example.com","allowed":["AQI=","not base64!"]}"#).unwrap();
        assert_eq!(listed.passkey.allowed_ids(), [vec![1u8, 2]]);
        let created: Envelope = serde_json::from_str(
            r#"{"id":3,"type":"passkey_create","rp_id":"example.com","user_name":"ada","user_handle":"dQ==","client_data_hash":"","algorithms":[-257,-7],"excluded":["_w"]}"#,
        )
        .unwrap();
        assert!(matches!(created.request, Request::PasskeyCreate { ref user_name, .. } if user_name == "ada"));
        assert_eq!(created.passkey.algorithms, [-257, -7]);
        assert_eq!(created.passkey.excluded_ids(), [vec![0xffu8]]);
        let text = serde_json::to_string(&old).unwrap();
        assert!(!text.contains("allowed") && !text.contains("excluded"), "{text}");
    }

    #[test]
    fn encodes_replies() {
        let reply = Reply {
            id: 9,
            response: Response::Credentials {
                username: Some(SecretString::new("me")),
                password: Some(SecretString::new("s3cr\"et")),
                totp: None,
            },
        };
        let json = encode(&reply);
        let text = std::str::from_utf8(&json).unwrap();
        assert_eq!(
            text,
            r#"{"id":9,"type":"credentials","username":"me","password":"s3cr\"et","totp":null}"#
        );
        assert_eq!(json.len(), json.capacity());
    }
}
