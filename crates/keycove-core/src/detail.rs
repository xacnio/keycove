//! What an item's detail view shows, row by row, the same on every app: the kind's own values
//! (or the username and password), a card's and an identity's, the person's own fields, then
//! the addresses and the notes.
//!
//! Each row also says what the apps used to work out each for themselves:
//!
//! * [`Row::action_uri`]: what tapping it opens. `https://` for an address without a scheme,
//!   `mailto:` for an e-mail, `tel:` with only `+0-9*#,;` for a phone (the dialers' characters),
//!   `ssh://user@host:port` (`sftp://`, `telnet://`) for a server's connection, the user
//!   percent-encoded but for the RFC 3986 unreserved characters and an IPv6 host in brackets.
//! * [`Row::save_as`]: the file name to save it under (`privkey.pem`, a JSON key's own name).
//! * [`Row::panel`]: which part of the view it goes in.
//! * [`Row::secret`]: masked until revealed, and cleared from the clipboard after a copy. Only
//!   secret copies are cleared, on every app (the desktop used to clear every copy, the phones
//!   decided by the row's style).
//!
//! The one-time code, backup codes, password history, files and renewal are not rows: each app
//! draws them in its own way, after [`Panel::Values`].

use crate::model::{Details, FieldKind, ItemKind, Overview};
use crate::kinds::{self, Spec, Style};
use crate::SecretString;
use keycove_i18n::{t, tr};
use zeroize::Zeroize;

/// The part of the detail view a row belongs in, in the order the view shows them. The first
/// two share the upper card, the last two the lower.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Panel {
    /// The item's own values: username, password, a kind's values, a card's, an identity's.
    Values,
    /// The person's own fields.
    Fields,
    /// The web addresses (the apps put a login's app links after them).
    Addresses,
    Notes,
}

impl Panel {
    pub fn key(self) -> &'static str {
        match self {
            Panel::Values => "values",
            Panel::Fields => "fields",
            Panel::Addresses => "addresses",
            Panel::Notes => "notes",
        }
    }

    /// 1: the upper card; 2: the lower.
    pub fn group(self) -> u8 {
        match self {
            Panel::Values | Panel::Fields => 1,
            Panel::Addresses | Panel::Notes => 2,
        }
    }
}

/// One row of the detail view. Wiped when dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// Stable within an item: `username`, `password`, `notes`, `card.number`, `value.host`,
    /// `identity.birth_date`, `field.0`, `url.0`, `connection`, `cert.names`, …
    pub key: String,
    pub label: String,
    /// What a copy button copies.
    pub value: String,
    /// What to show when revealed, when it differs from the value: a choice's label, a PEM's
    /// summary, a long key's two ends. Otherwise the value.
    pub display: String,
    /// Hidden until revealed.
    pub hidden: bool,
    /// `text`, `password`, `url`, `multiline`, `email`, `phone`, `mono`, `secret_block`,
    /// `lines` (one copyable entry a line), `choice`, `pem`, `qr` (show as a QR code).
    pub style: &'static str,
    /// In the fixed-width font.
    pub mono: bool,
    /// Has a copy button.
    pub copyable: bool,
    pub panel: Panel,
    /// Masked, and cleared from the clipboard a while after it is copied.
    pub secret: bool,
    /// What tapping it opens (see the module's notes).
    pub action_uri: Option<String>,
    /// The file name to save the value under.
    pub save_as: Option<String>,
}

impl Drop for Row {
    fn drop(&mut self) {
        self.value.zeroize();
        self.display.zeroize();
    }
}

/// The rows being made.
struct Rows(Vec<Row>);

impl Rows {
    #[allow(clippy::too_many_arguments)]
    fn push(&mut self, key: &str, label: &str, value: &str, display: Option<String>, style: &'static str, hidden: bool, mono: bool, copyable: bool) {
        if value.trim().is_empty() {
            return;
        }
        self.0.push(Row {
            key: key.to_owned(),
            label: label.to_owned(),
            value: value.to_owned(),
            display: display.unwrap_or_else(|| value.to_owned()),
            hidden,
            style,
            mono,
            copyable,
            panel: Panel::Values,
            secret: hidden || matches!(style, "password" | "secret_block"),
            action_uri: action_uri(style, value),
            save_as: None,
        });
    }

    fn plain(&mut self, key: &str, label: &str, value: Option<&SecretString>, hidden: bool, style: &'static str) {
        if let Some(value) = value {
            self.push(key, label, value.expose(), None, style, hidden, style == "password", true);
        }
    }

    /// Sets something on the row just pushed (if it was: empty values are not).
    fn last(&mut self, key: &str, change: impl FnOnce(&mut Row)) {
        if let Some(row) = self.0.last_mut().filter(|row| row.key == key) {
            change(row);
        }
    }
}

/// What tapping a row of this style opens.
fn action_uri(style: &str, value: &str) -> Option<String> {
    let value = value.trim();
    match style {
        "url" => Some(with_scheme(value)),
        "email" => Some(format!("mailto:{value}")),
        "phone" => {
            let number: String = value.chars().filter(|c| "+0123456789*#,;".contains(*c)).collect();
            (!number.is_empty()).then(|| format!("tel:{number}"))
        }
        _ => None,
    }
}

/// An address as a browser opens it: `https://` put before one without a scheme.
pub fn with_scheme(url: &str) -> String {
    let url = url.trim();
    if url.contains("://") { url.to_owned() } else { format!("https://{url}") }
}

/// A long one-line value (a post-quantum public key is 1.8 KB) shown by its two ends:
/// `first 96 … last 48  (1,8 KB)`. Several lines, or up to 400 characters, stay whole.
pub fn shortened(text: &str) -> String {
    const LONG: usize = 400;
    const END: usize = 48;
    let length = text.chars().count();
    if length <= LONG || text.contains('\n') {
        return text.to_owned();
    }
    let start: String = text.chars().take(2 * END).collect();
    let end: String = text.chars().skip(length - END).collect();
    let size = format!("{:.1}", text.len() as f64 / 1024.).replace('.', ",");
    format!("{start} … {end}  ({size} KB)")
}

/// A date of Unix seconds in the language's own order (UTC): `2026-12-19`, `19.12.2026`.
pub fn date(seconds: i64) -> String {
    let [year, month, day] = {
        let text = crate::export::date_text(seconds * 1000, 0);
        let mut parts = text.split('-').map(str::to_owned);
        [(); 3].map(|()| parts.next().unwrap_or_default())
    };
    tr!("{year}-{month}-{day}", day, month, year)
}

/// What is needed to reach a server item.
pub fn connection(details: &Details) -> kinds::Connection<'_> {
    kinds::Connection {
        protocol: details.value("protocol"),
        host: details.value("host"),
        port: details.value("port").parse().ok(),
        username: details.username.as_ref().map(SecretString::expose).unwrap_or_default(),
        database: details.value("database"),
    }
}

/// The text a phone camera reads to join a Wi-Fi item's network; `None` without a name.
pub fn wifi_qr(details: &Details) -> Option<String> {
    let ssid = details.value("ssid");
    if ssid.is_empty() {
        return None;
    }
    let password = details.password.as_ref().map(SecretString::expose).unwrap_or_default();
    Some(kinds::wifi_qr_text(ssid, password, details.value("security"), details.value("hidden") == "yes"))
}

/// What a tool would call a JSON key file: `project-0123abcd0123.json` (the key id's first
/// 12 characters), `project.json`, or "key.json" (translated) without a project.
pub fn json_key_file_name(key: &kinds::JsonKey) -> String {
    if key.project.is_empty() {
        return t("key.json").to_owned();
    }
    let id: String = key.key_id.chars().take(12).collect();
    if id.is_empty() { format!("{}.json", key.project) } else { format!("{}-{id}.json", key.project) }
}

/// The rows of an item's detail view, in order, without the empty ones.
pub fn rows(overview: &Overview, details: &Details) -> Vec<Row> {
    let kind = overview.kind;
    let mut rows = Rows(Vec::new());
    if kind.has_values() {
        value_rows(kind, details, &mut rows);
    } else {
        rows.plain("username", t("Username"), details.username.as_ref(), false, "text");
        rows.plain("password", t("Password"), details.password.as_ref(), true, "password");
    }
    if let Some(card) = &details.card {
        rows.plain("card.holder", t("Cardholder"), card.holder.as_ref(), false, "text");
        if let Some(number) = &card.number {
            rows.push("card.number", t("Card number"), number.expose(), None, "text", true, true, true);
        }
        rows.plain("card.expiry", t("Expiration date"), card.expiry.as_ref(), false, "text");
        rows.plain("card.cvv", t("Security code"), card.cvv.as_ref(), true, "password");
        rows.plain("card.pin", "PIN", card.pin.as_ref(), true, "password");
    }
    if let Some(identity) = &details.identity {
        rows.plain("identity.full_name", t("Full name"), identity.full_name.as_ref(), false, "text");
        rows.plain("identity.email", t("Email"), identity.email.as_ref(), false, "email");
        rows.plain("identity.phone", t("Phone"), identity.phone.as_ref(), false, "phone");
        rows.plain("identity.address", t("Address"), identity.address.as_ref(), false, "multiline");
        rows.plain("identity.city", t("City"), identity.city.as_ref(), false, "text");
        rows.plain("identity.postal_code", t("Postal code"), identity.postal_code.as_ref(), false, "text");
        rows.plain("identity.country", t("Country"), identity.country.as_ref(), false, "text");
        rows.plain("identity.birth_date", t("Date of birth"), identity.birth_date.as_ref(), false, "text");
        rows.plain("identity.national_id", t("ID number"), identity.national_id.as_ref(), true, "text");
    }
    let start = rows.0.len();
    for (index, field) in details.fields.iter().enumerate() {
        let style = match field.kind {
            FieldKind::Url => "url",
            FieldKind::Email => "email",
            FieldKind::Phone => "phone",
            kind if kind.multiline() && kind.hidden() => "secret_block",
            kind if kind.multiline() => "multiline",
            FieldKind::Hidden => "password",
            _ => "text",
        };
        rows.push(&format!("field.{index}"), &field.name, field.value.expose(), None, style, field.kind.hidden(), false, true);
    }
    rows.0[start..].iter_mut().for_each(|row| row.panel = Panel::Fields);
    let start = rows.0.len();
    let url_label = kinds::specs(kind).iter().find(|spec| spec.key == kinds::URL).map_or(t("Website"), |spec| t(spec.label));
    for (index, url) in overview.urls.iter().enumerate() {
        rows.push(&format!("url.{index}"), url_label, url, None, "url", false, false, true);
    }
    rows.0[start..].iter_mut().for_each(|row| row.panel = Panel::Addresses);
    rows.plain("notes", t("Notes"), details.notes.as_ref(), false, "multiline");
    rows.last("notes", |row| row.panel = Panel::Notes);
    rows.0
}

fn value_rows(kind: ItemKind, details: &Details, rows: &mut Rows) {
    if kind == ItemKind::Server {
        let connection = connection(details);
        if let Some(command) = connection.command() {
            rows.push("connection", t("Connection"), &command, None, "mono", false, true, true);
            let link = connection.open_link();
            rows.last("connection", |row| row.action_uri = link);
        }
    }
    if kind == ItemKind::SshKey {
        let fingerprint = details.value("fingerprint");
        if !fingerprint.is_empty() {
            let shown = format!("{} · {fingerprint}", details.value("key_type"));
            rows.push("value.fingerprint", t("Type and fingerprint"), fingerprint, Some(shown), "mono", false, true, true);
        } else if !details.value("private_key").is_empty() {
            let text = t("Keycove can’t read this key type yet. It’s stored in your vault but can’t be used with the SSH agent.");
            rows.push("key_type", t("Type"), text, None, "text", false, false, false);
        }
    }
    if kind == ItemKind::Certificate {
        certificate_rows(details, rows);
    }
    let json_key = (kind == ItemKind::ApiKey).then(|| kinds::read_json_key(details.value("json")).ok().flatten()).flatten();
    if let Some(key) = &json_key {
        let mut parts = vec![key.kind.to_owned()];
        if !key.project.is_empty() {
            parts.push(tr!("Project: {project}", project = key.project));
        }
        if !key.key_id.is_empty() {
            let short: String = key.key_id.chars().take(10).collect();
            parts.push(tr!("Key: {short}…", short));
        }
        rows.push("json_key", t("JSON key"), &parts.join(" · "), None, "text", false, false, false);
    }
    let protocol = details.value("protocol");
    for spec in kinds::specs(kind) {
        if !kinds::applies(spec.key, protocol) {
            continue;
        }
        match spec.key {
            kinds::USERNAME => rows.plain("username", t(spec.label), details.username.as_ref(), false, "text"),
            kinds::PASSWORD => rows.plain("password", t(spec.label), details.password.as_ref(), true, "password"),
            kinds::URL => {}
            key => {
                if let Some(value) = details.values.get(key) {
                    value_row(kind, spec, value.expose(), rows);
                }
            }
        }
    }
    if let Some(key) = &json_key {
        let name = json_key_file_name(key);
        rows.last("value.json", |row| row.save_as = Some(name));
    }
    if kind == ItemKind::Certificate {
        rows.0.iter_mut().filter(|row| row.key == "value.private_key").for_each(|row| row.save_as = Some("privkey.pem".into()));
        rows.0.iter_mut().filter(|row| row.key == "value.certificate").for_each(|row| row.save_as = Some("fullchain.pem".into()));
    }
    if kind == ItemKind::Wifi
        && let Some(text) = wifi_qr(details)
    {
        rows.push("wifi_qr", t("QR code"), &text, None, "qr", false, false, false);
        rows.last("wifi_qr", |row| row.secret = true);
    }
}

fn certificate_rows(details: &Details, rows: &mut Rows) {
    let pem = details.value("certificate");
    if pem.is_empty() {
        return;
    }
    let cert = match keycove_cert::read(pem) {
        Ok(certs) => certs.into_iter().next().ok_or_else(|| keycove_cert::CertError::NotACertificate.to_string()),
        Err(error) => Err(error.to_string()),
    };
    match cert {
        Err(error) => rows.push("cert.status", t("Status"), &error, None, "text", false, false, false),
        Ok(cert) => {
            rows.push("cert.names", t("Domains"), &cert.names().join("\n"), None, "lines", false, true, true);
            rows.push("cert.issuer", t("Issued by"), &cert.issuer, None, "text", false, false, false);
            let validity = format!("{} – {}", date(cert.not_before), date(cert.not_after));
            rows.push("cert.validity", t("Validity"), &validity, None, "text", false, false, false);
            rows.push("cert.fingerprint", t("SHA-256 fingerprint"), &cert.fingerprint, None, "mono", false, true, true);
        }
    }
}

fn value_row(kind: ItemKind, spec: &Spec, value: &str, rows: &mut Rows) {
    let key = format!("value.{}", spec.key);
    let label = t(spec.label);
    if kind == ItemKind::Certificate && matches!(spec.key, "certificate" | "chain") {
        let names: Vec<String> = keycove_cert::read(value).map(|certs| certs.iter().map(|cert| cert.subject.clone()).collect()).unwrap_or_default();
        let summary = match (spec.key, names.len()) {
            ("chain", 0) => t("Couldn’t read").to_owned(),
            ("chain", _) => names.join(" → "),
            _ => tr!("PEM · {lines} {lines|line|lines}", lines = value.lines().count()),
        };
        rows.push(&key, label, value, Some(summary), "pem", false, true, true);
        return;
    }
    match spec.style {
        Style::Choice(_) => {
            let shown = kinds::choice_label(spec, value).to_owned();
            rows.push(&key, label, value, Some(shown), "choice", false, false, false);
        }
        Style::Text => rows.push(&key, label, value, None, "text", false, false, true),
        Style::Secret => rows.push(&key, label, value, None, "password", true, true, true),
        Style::Mono => rows.push(&key, label, value, None, "mono", false, true, true),
        Style::Block if spec.key == "addresses" => rows.push(&key, label, value, None, "lines", false, true, true),
        Style::Block => rows.push(&key, label, value, Some(shortened(value)), "multiline", false, true, true),
        Style::SecretBlock => {
            let summary = if spec.key == "seed" {
                let count = value.split_whitespace().count();
                tr!("{count} {count|word|words}", count)
            } else {
                let lines = value.lines().count();
                if lines > 1 { tr!("{lines} {lines|line|lines}", lines) } else { String::new() }
            };
            rows.push(&key, label, value, Some(summary), "secret_block", true, true, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CustomField, Identity};

    fn s(text: &str) -> Option<SecretString> {
        Some(SecretString::new(text))
    }

    fn row<'a>(rows: &'a [Row], key: &str) -> &'a Row {
        rows.iter().find(|row| row.key == key).unwrap_or_else(|| panic!("no row {key}"))
    }

    #[test]
    fn identity_rows_link_and_hide() {
        let overview = Overview::new(ItemKind::Identity, "Me");
        let details = Details {
            identity: Some(Identity {
                email: s(" ada@example.com "),
                phone: s("+90 (216) 555-01-01 ext"),
                birth_date: s("1815-12-10"),
                national_id: s("12345678901"),
                ..Identity::default()
            }),
            fields: vec![CustomField { name: "Site".into(), value: SecretString::new("example.com"), kind: FieldKind::Url }],
            notes: s("n"),
            ..Details::default()
        };
        let rows = rows(&overview, &details);
        assert_eq!(row(&rows, "identity.email").action_uri.as_deref(), Some("mailto:ada@example.com"));
        assert_eq!(row(&rows, "identity.phone").action_uri.as_deref(), Some("tel:+902165550101"));
        assert!(!row(&rows, "identity.birth_date").secret);
        assert!(row(&rows, "identity.national_id").secret);
        let field = row(&rows, "field.0");
        assert_eq!((field.panel, field.action_uri.as_deref()), (Panel::Fields, Some("https://example.com")));
        assert_eq!(row(&rows, "notes").panel, Panel::Notes);
        assert_eq!(row(&rows, "notes").panel.group(), 2);
    }

    #[test]
    fn server_connection_link() {
        let overview = Overview::new(ItemKind::Server, "db");
        let mut details = Details { username: s("ali veli"), ..Details::default() };
        for (key, value) in [("protocol", "ssh"), ("host", "fe80::1"), ("port", "22")] {
            details.values.insert(key.into(), SecretString::new(value));
        }
        let rows = rows(&overview, &details);
        assert_eq!(row(&rows, "connection").action_uri.as_deref(), Some("ssh://ali%20veli@[fe80::1]:22"));
    }

    #[test]
    fn json_key_and_certificate_file_names() {
        let overview = Overview::new(ItemKind::ApiKey, "k");
        let mut details = Details::default();
        let json = r#"{"type":"service_account","project_id":"demo","private_key_id":"0123456789abcdef","client_email":"a@demo.iam.gserviceaccount.com"}"#;
        details.values.insert("json".into(), SecretString::new(json));
        let rows = rows(&overview, &details);
        assert_eq!(row(&rows, "value.json").save_as.as_deref(), Some("demo-0123456789ab.json"));
        assert!(row(&rows, "value.json").secret);
    }

    #[test]
    fn long_values_are_shortened() {
        let long = "a".repeat(500);
        assert!(shortened(&long).starts_with(&"a".repeat(96)));
        assert!(shortened(&long).ends_with("  (0,5 KB)"));
        assert_eq!(shortened("short"), "short");
    }
}
