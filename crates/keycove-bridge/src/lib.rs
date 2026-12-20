//! The browser bridge.
//!
//! ```text
//! extension ⇄ (native messaging) ⇄ keycove-host ⇄ (named pipe / Unix socket) ⇄ Keycove app
//! ```
//!
//! The extension speaks JSON [`Envelope`]s. The host relays them unchanged to the app over a
//! channel only the current user can open (a named pipe on Windows, a Unix socket on macOS and
//! Linux), after each end has checked that the other is the Keycove executable from the same
//! folder. The app answers with a [`Reply`].
//!
//! An extension must be paired first: it asks with [`Request::Pair`], the app shows the code
//! the extension displays, and if the user approves, the extension receives a random token.
//! The app keeps only the token's SHA-256 and refuses every other request without it.

use keycove_i18n::t;
pub mod pipe;

use keycove_core::SecretString;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use zeroize::Zeroizing;

/// Name the browsers know the native host by.
pub const HOST_NAME: &str = "com.keycove.host";
/// Largest message accepted (the native messaging limit towards the host is 4 GiB; nothing we
/// send comes close to this).
pub const MAX_FRAME: usize = 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
pub struct Envelope {
    /// Echoed back so the extension can match replies.
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(flatten)]
    pub request: Request,
    /// The passkey requests' newer optional fields (see [`PasskeyOptions`]).
    #[serde(flatten)]
    pub passkey: PasskeyOptions,
}

/// Optional fields of [`Request::PasskeyList`] and [`Request::PasskeyCreate`] that a newer
/// AutoFill extension sends. On the wire they sit beside the request's own fields like any other
/// (`{"type":"passkey_create", …, "algorithms":[-7], "excluded":["…"]}`); they live here rather
/// than in the variants so the variants' fields stay as they were. Missing, they are empty and
/// the requests behave as before. Credential ids are base64 (standard or URL-safe).
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct PasskeyOptions {
    /// `passkey_list`: only these credential ids (the site's `allowCredentials`; empty: any).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed: Vec<String>,
    /// `passkey_create`: the COSE algorithms the site takes (`pubKeyCredParams`; empty: it did
    /// not say, which WebAuthn reads as ES256 and RS256).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub algorithms: Vec<i64>,
    /// `passkey_create`: credential ids the site already has for the account (`excludeCredentials`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded: Vec<String>,
}

impl PasskeyOptions {
    /// [`Self::allowed`] decoded; ids that aren't base64 are dropped.
    pub fn allowed_ids(&self) -> Vec<Vec<u8>> {
        self.allowed.iter().filter_map(|id| keycove_core::passkey::decode(id)).collect()
    }

    /// [`Self::excluded`] decoded; ids that aren't base64 are dropped.
    pub fn excluded_ids(&self) -> Vec<Vec<u8>> {
        self.excluded.iter().filter_map(|id| keycove_core::passkey::decode(id)).collect()
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    /// Ask the user to pair this extension (the envelope's `client`). `code` is shown in both
    /// places. No `client` of its own: the envelope's flattened fields would take it first.
    Pair { browser: String, code: String },
    /// Locked or unlocked, and whether this client is paired.
    Status,
    /// Bring Keycove to the front so the user can unlock it.
    Unlock,
    /// Unlock with the master password typed in the extension's popup, without showing
    /// Keycove's window. Paired browsers only; repeated wrong passwords are slowed down.
    UnlockPassword { password: SecretString },
    /// Unlock with Windows Hello, whose prompt Windows shows by itself; Keycove's window stays
    /// where it is.
    UnlockHello,
    /// Start Keycove in the background, in the tray, if it is not running (answered by the host).
    Launch,
    /// Logins for a page, without secrets.
    /// `wide`: also the logins elsewhere on the site that their own setting keeps off this page
    /// (marked `nearby`); only the popup asks, when the person wants to see them.
    List {
        url: String,
        #[serde(default)]
        wide: bool,
    },
    /// Username, password and current code of one login, for filling `url`. `wide` lets a login
    /// from elsewhere on the same site through: the person picked it in the popup.
    /// `icon`: the page's icon as the browser shows it (base64), kept if the login has none.
    Fill {
        url: String,
        item: String,
        #[serde(default)]
        wide: bool,
        #[serde(default)]
        icon: Option<String>,
    },
    /// Username and password to fill by themselves when a page with login fields opens: only
    /// when exactly one login belongs on `url` and that login allows it. Never the 2FA code.
    AutoFill { url: String },
    /// The current authenticator code of one item.
    Totp {
        url: String,
        item: String,
        #[serde(default)]
        wide: bool,
    },
    /// A login typed on a page. If it is new or a changed password, Keycove asks in its own
    /// window whether to save it; nothing is drawn on the page and nothing is saved unasked.
    /// `icon`: the page's icon as the browser shows it (base64), saved with the login.
    OfferSave {
        url: String,
        username: SecretString,
        password: SecretString,
        #[serde(default)]
        icon: Option<String>,
    },
    /// A page setting up two-factor sign-in showed its key, as the key to type by hand or as an
    /// `otpauth://` link. Keycove asks in its own window whether to keep it, with the site's
    /// login or on its own.
    OfferTotp {
        url: String,
        #[serde(default)]
        uri: Option<SecretString>,
        #[serde(default)]
        secret: Option<SecretString>,
        #[serde(default)]
        icon: Option<String>,
    },
    /// Backup codes the person copied on a two-factor setup page, for the key from the same
    /// site: filled into its open offer, or offered for the item that just got it.
    BackupCodes { url: String, codes: SecretString },
    /// The icon the browser shows for a page the person opened (base64). The page's logins that
    /// have no icon yet take it; a login with one keeps its own. Nothing is shown.
    SiteIcon { url: String, icon: String },
    /// Open Keycove's editor on a new login for `url`; the person types and saves it there.
    NewLogin {
        url: String,
        #[serde(default)]
        icon: Option<String>,
    },
    /// A new password, with the default rules unless the extension sends its own.
    Generate {
        #[serde(default)]
        rules: Option<GenerateRules>,
    },
    /// Puts text on the clipboard through the app, which keeps it out of clipboard history and
    /// clears it after the user's timeout.
    Copy { text: SecretString },
    /// The passkeys saved for a site (the relying party, `example.com`), without secrets. Only
    /// from the system's AutoFill, which has checked the page belongs to that site. Optional
    /// [`PasskeyOptions::allowed`] limits them to the site's credential ids.
    PasskeyList { rp_id: String },
    /// Signs in with a passkey: the one with `item` (from `PasskeyList`), with `credential_id`
    /// (what the site asked for), or both (then both must name the same passkey). Binary values
    /// are standard base64; the client data hash must be 32 bytes.
    PasskeyAssert {
        rp_id: String,
        #[serde(default)]
        item: Option<String>,
        #[serde(default)]
        credential_id: Option<String>,
        client_data_hash: String,
    },
    /// Makes a new passkey for an account on a site and saves it in the vault. Optional
    /// [`PasskeyOptions::algorithms`] / [`PasskeyOptions::excluded`] let the app refuse a site
    /// that takes no ES256 key or an account it already has a passkey for.
    PasskeyCreate {
        rp_id: String,
        user_name: String,
        #[serde(default)]
        display_name: String,
        user_handle: String,
        client_data_hash: String,
    },
    /// The logins with an authenticator for a page, for one-time code AutoFill.
    CodeList { url: String },
    /// Whether two addresses are on the same site, as Keycove's own matching decides it
    /// (`keycove_core::model::same_site`: the registrable domain, with the shared hosting
    /// suffixes, so `alice.github.io` and `bob.github.io` are not). The extension asks rather
    /// than working it out itself, so both always agree. Needs no open vault. An app too old to
    /// know it answers with an error, which the extension takes as "not the same site".
    SameSite { url: String, other: String },
}

/// A saved passkey, as the AutoFill list shows it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasskeySummary {
    pub id: String,
    pub title: String,
    pub user_name: String,
    /// Standard base64.
    pub credential_id: String,
    /// Standard base64.
    pub user_handle: String,
}

/// The generator options the extension's popup offers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenerateRules {
    pub length: usize,
    pub lowercase: bool,
    pub uppercase: bool,
    pub digits: bool,
    pub symbols: bool,
    /// The punctuation symbols may use; the default set when absent.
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
    /// `reduce_motion`: the extension's pages follow Keycove's animation setting.
    Status {
        state: VaultState,
        paired: bool,
        #[serde(default)]
        reduce_motion: bool,
        /// While locked: the master password can be typed in the extension (this device keeps
        /// its Secret Key), and Windows Hello is set up.
        #[serde(default)]
        password_unlock: bool,
        #[serde(default)]
        hello: bool,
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
    /// A passkey sign-in; binary values in standard base64.
    PasskeyAssertion {
        credential_id: String,
        user_handle: String,
        authenticator_data: String,
        signature: String,
    },
    /// A new passkey, made and saved; binary values in standard base64.
    PasskeyRegistration {
        credential_id: String,
        attestation_object: String,
    },
    /// `bits`: the strength of the rules used, in bits of entropy.
    Generated {
        password: SecretString,
        #[serde(default)]
        bits: u32,
    },
    /// The answer to [`Request::SameSite`].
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
    /// Too many wrong passwords from the browser; try again after a while.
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
    /// On the same site but outside the address the login is limited to.
    #[serde(default)]
    pub nearby: bool,
    /// Where the login is saved, for telling nearby ones apart (`mail.example.com`).
    #[serde(default)]
    pub host: String,
    /// The site's icon, a small PNG in base64, when the login has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// How to draw the icon: `light` (a dark logo, on a light tile), `full` (it has its own
    /// background and fills the tile) or empty (inset on the dark tile).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon_style: String,
}

/// Reads one length-prefixed frame (u32, little-endian, as native messaging uses on x86).
/// The buffer is wiped when dropped. `Ok(None)` at a clean end of stream.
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

/// Serialises a reply into a buffer that is wiped after use.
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

/// Lowercase hex, for tokens.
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

        // The popup reads these to offer the password field and the Hello button.
        let status = Reply {
            id: 7,
            response: Response::Status {
                state: VaultState::Locked,
                paired: true,
                reduce_motion: false,
                password_unlock: true,
                hello: false,
            },
        };
        let text = String::from_utf8(encode(&status).to_vec()).unwrap();
        assert!(text.contains(r#""password_unlock":true"#) && text.contains(r#""hello":false"#), "{text}");
        let wrong = Reply { id: 8, response: Response::error(ErrorCode::WrongPassword, "Incorrect master password.") };
        assert!(String::from_utf8(encode(&wrong).to_vec()).unwrap().contains(r#""code":"wrong_password""#));
    }

    #[test]
    fn parses_pair_requests() {
        // As the extension sends it: no token yet, the client id at the top.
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
        // Written back unchanged; nothing extra when empty.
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
