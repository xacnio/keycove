//! Credential Exchange (FIDO CXF 1.0): what Apple's Passwords app or another password manager
//! hands over straight to Keycove, without a file. On iOS 26 the app receives Apple's
//! `ASImportableAccount`s and encodes them back to CXF JSON with `JSONEncoder` (Apple's types
//! are CXF's, field for field), so the mapping is done here, once, for every platform.
//!
//! Accepted: a CXF header (`{"version", "exporterRpId", "accounts": […]}`), a list of accounts,
//! or one account (`{"items": […]}`). Each item holds credentials told apart by `type`:
//! * `basic-auth` (username, password), `totp` and `note` make one login: an authenticator when
//!   there is no password, a secure note when there is only a note. A second `basic-auth` or
//!   `totp` in the same item becomes a login or authenticator of its own.
//! * `passkey`: a passkey item of its own, when its key is one Keycove signs with (P-256).
//! * `custom-fields`: fields of the item's login, authenticator or note.
//! * Everything else (cards, addresses, Wi-Fi, files, …) is counted as skipped.
//!
//! Values are `EditableField`s (`{"fieldType": "string", "value": "…"}`); binary values are
//! base64url, the TOTP secret base32, times Unix seconds.

use super::loose::Loose;
use super::{Format, Imported, OpenError, field};
use crate::SecretString;
use crate::model::{CustomField, Details, FieldKind, ItemKind, Overview, site_name};
use crate::passkey::{CREDENTIAL_ID, DISPLAY_NAME, PRIVATE_KEY, Passkey, RP_ID, USER_HANDLE, decode, normalize_rp_id};
use crate::totp::{Algorithm, Totp};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use keycove_i18n::t;
use zeroize::Zeroizing;

/// Reads the CXF JSON; [`OpenError::Unrecognised`] when it is not CXF at all.
pub(super) fn read(raw: &[u8]) -> Result<Imported, OpenError> {
    let doc = Loose::parse(raw).ok_or(OpenError::Unrecognised)?;
    let accounts: Vec<&Loose> = match &doc {
        Loose::List(accounts) => accounts.iter().collect(),
        Loose::Map(_) if doc.get("accounts").is_some() => doc.list("accounts").iter().collect(),
        Loose::Map(_) if doc.get("items").is_some() => vec![&doc],
        _ => return Err(OpenError::Unrecognised),
    };
    let mut items = Vec::new();
    let mut skipped = 0;
    for account in accounts {
        for item in account.list("items") {
            if item.is_map() {
                skipped += read_item(item, &mut items);
            } else {
                skipped += 1;
            }
        }
    }
    Ok(Imported {
        format: Format::CredentialExchange,
        items,
        skipped,
        files: 0,
        attachments: Vec::new(),
    })
}

/// What an item has in common for every Keycove item made from it.
struct Common {
    title: String,
    urls: Vec<String>,
    tags: Vec<String>,
    favorite: bool,
    /// Unix ms.
    created: Option<i64>,
    modified: Option<i64>,
}

impl Common {
    fn overview(&self, kind: ItemKind, title: String) -> Overview {
        let mut overview = Overview::new(kind, title);
        overview.urls = self.urls.clone();
        overview.tags = self.tags.clone();
        overview.favorite = self.favorite;
        if let Some(created) = self.created {
            overview.created_at = created;
            overview.updated_at = overview.updated_at.max(created);
        }
        if let Some(modified) = self.modified {
            overview.updated_at = modified.max(overview.created_at);
        }
        overview
    }

    /// The item's title, else its site's name, else `fallback` (a username, an issuer), else `last`.
    fn title_or(&self, fallback: Option<&str>, last: &str) -> String {
        if !self.title.is_empty() {
            return self.title.clone();
        }
        self.urls
            .first()
            .map(|url| site_name(url))
            .filter(|name| !name.is_empty())
            .or_else(|| fallback.filter(|text| !text.is_empty()).map(str::to_owned))
            .unwrap_or_else(|| last.to_owned())
    }
}

/// Adds the Keycove items one CXF item makes. Returns how many of its credentials were left out.
fn read_item(item: &Loose, out: &mut Vec<(Overview, Details)>) -> usize {
    let seconds = |key: &str| item.get(key).and_then(Loose::int).filter(|seconds| *seconds > 0).map(|seconds| seconds.saturating_mul(1000));
    let common = Common {
        title: item.text("title").unwrap_or_default().to_owned(),
        urls: item
            .get("scope")
            .map_or(&[][..], |scope| scope.list("urls"))
            .iter()
            .filter_map(Loose::str)
            .map(str::to_owned)
            .collect(),
        tags: item.list("tags").iter().filter_map(Loose::str).map(str::to_owned).collect(),
        favorite: item.get("favorite").is_some_and(Loose::truthy),
        created: seconds("creationAt"),
        modified: seconds("modifiedAt"),
    };

    let mut logins: Vec<(Option<SecretString>, Option<SecretString>)> = Vec::new();
    let mut codes: Vec<Totp> = Vec::new();
    let mut notes: Vec<SecretString> = Vec::new();
    let mut fields: Vec<CustomField> = Vec::new();
    let mut passkeys: Vec<&Loose> = Vec::new();
    let mut skipped = 0;
    for credential in item.list("credentials") {
        match credential.text("type") {
            Some("basic-auth") => {
                let (username, password) = (value(credential, "username"), value(credential, "password"));
                if username.is_some() || password.is_some() {
                    logins.push((username, password));
                }
            }
            Some("totp") => match totp(credential) {
                Some(code) => codes.push(code),
                None => skipped += 1,
            },
            Some("note") => notes.extend(value(credential, "content")),
            Some("passkey") => passkeys.push(credential),
            Some("custom-fields") => custom_fields(credential, &mut fields),
            _ => skipped += 1,
        }
    }

    // The notes and fields go with the first item made from this one.
    let joined = (!notes.is_empty()).then(|| {
        let text = Zeroizing::new(notes.iter().map(SecretString::expose).collect::<Vec<_>>().join("\n\n"));
        SecretString::new(&text)
    });
    let mut extras = Some((joined, fields));
    let mut codes = codes.into_iter();
    for (username, password) in logins {
        let name = username.as_ref().map(SecretString::expose);
        let mut overview = common.overview(ItemKind::Login, common.title_or(name, t("Untitled")));
        overview.subtitle = name.unwrap_or_default().to_owned();
        let mut details = Details {
            username,
            password,
            ..Details::default()
        };
        if let Some((notes, fields)) = extras.take() {
            details.notes = notes;
            details.fields = fields;
            details.totp = codes.next();
            overview.has_totp = details.totp.is_some();
        }
        out.push((overview, details));
    }
    for code in codes {
        let fallback = code.issuer.as_deref().or(code.account.as_deref());
        let mut overview = common.overview(ItemKind::Authenticator, common.title_or(fallback, t("Authenticator")));
        overview.subtitle = code.account.clone().unwrap_or_default();
        overview.has_totp = true;
        let mut details = Details {
            totp: Some(code),
            ..Details::default()
        };
        if let Some((notes, fields)) = extras.take() {
            details.notes = notes;
            details.fields = fields;
        }
        out.push((overview, details));
    }
    if let Some((notes, fields)) = extras.take()
        && (notes.is_some() || !fields.is_empty())
    {
        let overview = common.overview(ItemKind::Note, common.title_or(None, t("Note")));
        out.push((
            overview,
            Details {
                notes,
                fields,
                ..Details::default()
            },
        ));
    }
    for credential in passkeys {
        match passkey(credential, &common) {
            Some(item) => out.push(item),
            None => skipped += 1,
        }
    }
    skipped
}

/// An `EditableField`'s value (or a bare text, which some exporters write).
fn value(credential: &Loose, key: &str) -> Option<SecretString> {
    let field = credential.get(key)?;
    match field {
        Loose::Text(_) => field.str(),
        _ => field.text("value"),
    }
    .map(SecretString::new)
}

/// A TOTP generator, when Keycove can make its codes (base32 secret, SHA-1/256/512, 6–10 digits).
fn totp(credential: &Loose) -> Option<Totp> {
    let mut code = Totp::from_secret(credential.text("secret")?).ok()?;
    code.algorithm = match credential.text("algorithm").unwrap_or("sha1").to_ascii_lowercase().as_str() {
        "sha1" => Algorithm::Sha1,
        "sha256" => Algorithm::Sha256,
        "sha512" => Algorithm::Sha512,
        // Steam codes and whatever comes later.
        _ => return None,
    };
    if let Some(digits) = credential.get("digits").and_then(Loose::int) {
        code.digits = u8::try_from(digits).ok().filter(|digits| (6..=10).contains(digits))?;
    }
    if let Some(period) = credential.get("period").and_then(Loose::int) {
        code.period = u32::try_from(period).ok().filter(|period| (1..=3600).contains(period))?;
    }
    code.issuer = credential.text("issuer").map(str::to_owned);
    code.account = credential.text("username").map(str::to_owned);
    Some(code)
}

/// A `custom-fields` credential's fields: concealed ones hidden, the rest as text.
fn custom_fields(credential: &Loose, out: &mut Vec<CustomField>) {
    for entry in credential.list("fields") {
        let Some(text) = entry.get("value").and_then(Loose::scalar) else {
            continue;
        };
        let concealed = entry.text("fieldType").is_some_and(|kind| kind == "concealed-string");
        let kind = match (concealed, text.contains('\n')) {
            (true, true) => FieldKind::MultilineHidden,
            (true, false) => FieldKind::Hidden,
            (false, true) => FieldKind::Multiline,
            (false, false) => FieldKind::Text,
        };
        out.push(field(entry.text("label").unwrap_or(t("Field")), &text, kind));
    }
}

/// A passkey as a passkey item, when it is one Keycove can sign with (a P-256 key).
fn passkey(credential: &Loose, common: &Common) -> Option<(Overview, Details)> {
    let rp_id = normalize_rp_id(credential.text("rpId")?)?;
    let id = decode(credential.text("credentialId")?)?;
    let key = Zeroizing::new(decode(credential.text("key")?)?);
    let user_name = credential.text("username");
    let display_name = credential.text("userDisplayName");
    let title = if common.title.is_empty() { rp_id.clone() } else { common.title.clone() };
    let mut overview = common.overview(ItemKind::Passkey, title);
    overview.urls = vec![format!("https://{rp_id}")];
    overview.subtitle = user_name.or(display_name).unwrap_or_default().to_owned();
    let mut details = Details {
        username: user_name.map(SecretString::new),
        ..Details::default()
    };
    details.values.insert(RP_ID.to_owned(), SecretString::new(&rp_id));
    details.values.insert(CREDENTIAL_ID.to_owned(), SecretString::from_string(URL_SAFE_NO_PAD.encode(&id)));
    details.values.insert(PRIVATE_KEY.to_owned(), SecretString::from_string(STANDARD.encode(&key[..])));
    if let Some(handle) = credential.text("userHandle").and_then(decode) {
        details.values.insert(USER_HANDLE.to_owned(), SecretString::from_string(URL_SAFE_NO_PAD.encode(handle)));
    }
    if let Some(display_name) = display_name {
        details.values.insert(DISPLAY_NAME.to_owned(), SecretString::new(display_name));
    }
    // Only a key Keycove can sign with (ES256): the vault reads it back the way a sign-in will.
    Passkey::from_item(&overview, &details)?;
    Some((overview, details))
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::pkcs8::EncodePrivateKey;

    /// A P-256 key as CXF carries it: PKCS#8 DER, base64url.
    fn p256_key() -> String {
        let key = p256::ecdsa::SigningKey::from_slice(&[7u8; 32]).unwrap();
        URL_SAFE_NO_PAD.encode(key.to_pkcs8_der().unwrap().as_bytes())
    }

    fn account() -> String {
        let key = p256_key();
        format!(
            r#"{{
          "id": "YWNjb3VudA", "username": "", "email": "jo@example.com", "collections": [],
          "items": [
            {{"id": "aXRlbTE", "creationAt": 1704164645, "modifiedAt": 1706933106, "title": "GitHub", "favorite": true,
              "tags": ["Work"],
              "scope": {{"urls": ["https://github.com/login"], "androidApps": []}},
              "credentials": [
                {{"type": "basic-auth", "username": {{"fieldType": "string", "value": "octo"}},
                  "password": {{"fieldType": "concealed-string", "value": "dummy-pass"}}}},
                {{"type": "totp", "secret": "JBSWY3DPEHPK3PXP", "period": 30, "digits": 6, "algorithm": "sha256",
                  "issuer": "GitHub", "username": "octo"}},
                {{"type": "note", "content": {{"fieldType": "string", "value": "dummy note"}}}},
                {{"type": "custom-fields", "fields": [{{"fieldType": "concealed-string", "value": "1234", "label": "PIN"}}]}},
                {{"type": "passkey", "credentialId": "-27S8xw7Sl6bagEjRWeJqw", "rpId": "github.com", "username": "octo",
                  "userDisplayName": "Octo Cat", "userHandle": "dXNlcg", "key": "{key}"}},
                {{"type": "credit-card", "number": {{"fieldType": "concealed-string", "value": "4111111111111111"}}}}
              ]}},
            {{"id": "aXRlbTI", "title": "", "scope": {{"urls": ["https://example.org"], "androidApps": []}},
              "credentials": [{{"type": "totp", "secret": "JBSWY3DPEHPK3PXP", "period": 30, "digits": 6, "algorithm": "sha1",
                "issuer": "Example", "username": "jo"}}]}},
            {{"id": "aXRlbTM", "title": "Recovery", "credentials": [
              {{"type": "note", "content": {{"fieldType": "string", "value": "dummy codes"}}}}]}},
            {{"id": "aXRlbTQ", "title": "Wi-Fi", "credentials": [{{"type": "wifi", "ssid": {{"fieldType": "string", "value": "Home"}}}}]}},
            {{"id": "aXRlbTU", "title": "Bad key", "credentials": [
              {{"type": "passkey", "credentialId": "AQID", "rpId": "example.com", "username": "jo", "userDisplayName": "Jo",
                "userHandle": "dXNlcg", "key": "AQID"}},
              {{"type": "totp", "secret": "JBSWY3DPEHPK3PXP", "period": 30, "digits": 6, "algorithm": "steam"}}]}}
          ]
        }}"#
        )
    }

    #[test]
    fn reads_logins_codes_notes_and_passkeys() {
        let imported = read(account().as_bytes()).unwrap();
        assert_eq!(imported.format, Format::CredentialExchange);
        let kinds: Vec<ItemKind> = imported.items.iter().map(|(overview, _)| overview.kind).collect();
        assert_eq!(kinds, [ItemKind::Login, ItemKind::Passkey, ItemKind::Authenticator, ItemKind::Note]);
        // The card, the Wi-Fi network, the passkey without a usable key and the Steam code.
        assert_eq!(imported.skipped, 4);

        let (login, details) = &imported.items[0];
        assert_eq!(login.title, "GitHub");
        assert_eq!(login.subtitle, "octo");
        assert_eq!(login.urls, ["https://github.com/login"]);
        assert_eq!(login.tags, ["Work"]);
        assert!(login.favorite && login.has_totp);
        assert_eq!(login.created_at, 1_704_164_645_000);
        assert_eq!(login.updated_at, 1_706_933_106_000);
        assert_eq!(details.username.as_ref().unwrap().expose(), "octo");
        assert_eq!(details.password.as_ref().unwrap().expose(), "dummy-pass");
        assert_eq!(details.notes.as_ref().unwrap().expose(), "dummy note");
        let code = details.totp.as_ref().unwrap();
        assert_eq!(code.algorithm, Algorithm::Sha256);
        assert_eq!(code.secret.expose(), "JBSWY3DPEHPK3PXP");
        assert_eq!(details.fields.len(), 1);
        assert_eq!((details.fields[0].name.as_str(), details.fields[0].kind), ("PIN", FieldKind::Hidden));

        let (passkey, details) = &imported.items[1];
        assert_eq!(passkey.title, "GitHub");
        assert_eq!(passkey.urls, ["https://github.com"]);
        assert_eq!(details.values[CREDENTIAL_ID].expose(), "-27S8xw7Sl6bagEjRWeJqw");
        assert_eq!(details.values[USER_HANDLE].expose(), "dXNlcg");
        assert!(Passkey::from_item(passkey, details).is_some());

        let (code, details) = &imported.items[2];
        assert_eq!(code.title, "Example");
        assert_eq!(code.subtitle, "jo");
        assert!(code.has_totp && details.totp.is_some());

        let (note, details) = &imported.items[3];
        assert_eq!(note.title, "Recovery");
        assert_eq!(details.notes.as_ref().unwrap().expose(), "dummy codes");
    }

    #[test]
    fn takes_a_header_a_list_or_one_account() {
        let account = account();
        let header = format!(
            r#"{{"version": {{"major": 1, "minor": 0}}, "exporterRpId": "apple.com", "exporterDisplayName": "Passwords",
                "timestamp": 1706933106, "accounts": [{account}]}}"#
        );
        for json in [account.clone(), format!("[{account}, {account}]"), header] {
            let imported = read(json.as_bytes()).unwrap();
            assert!(imported.items.len() >= 4);
        }
        assert!(matches!(read(b"not json"), Err(OpenError::Unrecognised)));
        assert!(matches!(read(br#"{"name": "x"}"#), Err(OpenError::Unrecognised)));
    }

    #[test]
    fn a_second_password_or_code_is_an_item_of_its_own() {
        let json = r#"{"items": [{"id": "aQ", "title": "", "scope": {"urls": ["https://mail.example.com"], "androidApps": []},
          "credentials": [
            {"type": "basic-auth", "username": {"fieldType": "string", "value": "first"}},
            {"type": "basic-auth", "username": {"fieldType": "string", "value": "second"},
             "password": {"fieldType": "concealed-string", "value": "dummy"}},
            {"type": "basic-auth"},
            {"type": "totp", "secret": "JBSWY3DPEHPK3PXP", "period": 30, "digits": 8, "algorithm": "sha1"},
            {"type": "totp", "secret": "JBSWY3DPEHPK3PXP", "period": 60, "digits": 6, "algorithm": "sha512", "issuer": "Mail"}]}]}"#;
        let imported = read(json.as_bytes()).unwrap();
        assert_eq!(imported.skipped, 0);
        let items = &imported.items;
        assert_eq!(items.len(), 3);
        assert_eq!((items[0].0.kind, items[0].0.subtitle.as_str()), (ItemKind::Login, "first"));
        assert_eq!(items[0].1.totp.as_ref().unwrap().digits, 8);
        assert!(items[0].0.title.to_lowercase().contains("example"));
        assert_eq!((items[1].0.kind, items[1].0.has_totp), (ItemKind::Login, false));
        assert_eq!(items[2].0.kind, ItemKind::Authenticator);
        assert_eq!(items[2].1.totp.as_ref().unwrap().period, 60);
    }
}
