//! The kinds kept as a set of named values (servers, SSH keys, wallets, API keys, licences,
//! Wi-Fi networks): which values each has, how they are shown, and what Keycove makes of them.
//!
//! The username and the password stay in [`Details::username`](crate::model::Details) and
//! [`Details::password`](crate::model::Details) like a login's, and the address in the overview's
//! URLs; everything else lives in [`Details::values`](crate::model::Details) under the keys below.

use keycove_i18n::t;
use crate::model::ItemKind;

/// Stand-in keys for the values a kind keeps in the common fields.
pub const USERNAME: &str = "username";
pub const PASSWORD: &str = "password";
pub const URL: &str = "url";

/// Values Keycove works out from the others on saving (an SSH key's type and fingerprint), not
/// typed by anyone.
pub const DERIVED: &[&str] = &["key_type", "fingerprint"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// Plain text, shown.
    Text,
    /// Shown, in a fixed-width font: addresses, hosts, ports.
    Mono,
    /// Hidden until revealed: passwords, tokens, licence keys.
    Secret,
    /// Several lines, shown: public keys, wallet addresses.
    Block,
    /// Several lines, hidden until revealed: private keys, recovery phrases.
    SecretBlock,
    /// One of a few options, picked with buttons; the value is the option's key.
    Choice(&'static [(&'static str, &'static str)]),
}

impl Style {
    pub fn hidden(self) -> bool {
        matches!(self, Style::Secret | Style::SecretBlock)
    }

    pub fn multiline(self) -> bool {
        matches!(self, Style::Block | Style::SecretBlock)
    }

    pub fn mono(self) -> bool {
        !matches!(self, Style::Text | Style::Choice(_))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spec {
    pub key: &'static str,
    pub label: &'static str,
    pub style: Style,
    /// Shown in the empty field.
    pub hint: &'static str,
}

const fn spec(key: &'static str, label: &'static str, style: Style, hint: &'static str) -> Spec {
    Spec { key, label, style, hint }
}

/// Connection protocols, the ones people use most.
pub const PROTOCOLS: &[(&str, &str)] = &[
    ("ssh", "SSH"),
    ("sftp", "SFTP"),
    ("ftp", "FTP"),
    ("ftps", "FTPS"),
    ("rdp", "RDP"),
    ("vnc", "VNC"),
    ("mysql", "MySQL"),
    ("postgresql", "PostgreSQL"),
    ("mongodb", "MongoDB"),
    ("redis", "Redis"),
    ("mssql", "SQL Server"),
    ("smb", "SMB"),
    ("telnet", "Telnet"),
    ("other", "Other"),
];

pub const WIFI_SECURITY: &[(&str, &str)] = &[("wpa", "WPA / WPA2 / WPA3"), ("wep", "WEP"), ("open", "Open")];

pub const WIFI_HIDDEN: &[(&str, &str)] = &[("no", "Visible"), ("yes", "Hidden network")];

const SERVER: &[Spec] = &[
    spec("protocol", "Protocol", Style::Choice(PROTOCOLS), ""),
    spec("host", "Server", Style::Mono, "IP address or domain"),
    spec("port", "Port", Style::Mono, ""),
    spec(USERNAME, "Username", Style::Text, "root, admin…"),
    spec(PASSWORD, "Password", Style::Secret, "Password"),
    spec("database", "Database", Style::Mono, "Database name"),
];

const SSH_KEY: &[Spec] = &[
    spec("private_key", "Private key", Style::SecretBlock, "-----BEGIN OPENSSH PRIVATE KEY-----"),
    spec(PASSWORD, "Passphrase", Style::Secret, "If the key is encrypted"),
    spec("public_key", "Public key", Style::Block, "ssh-ed25519 AAAA… (derived from the private key)"),
];

const WALLET: &[Spec] = &[
    spec("network", "Network", Style::Text, "Bitcoin, Ethereum, Solana…"),
    spec("seed", "Recovery phrase", Style::SecretBlock, "12 or 24 words separated by spaces"),
    spec("seed_passphrase", "Extra passphrase (25th word)", Style::Secret, "If you use one"),
    spec(PASSWORD, "Wallet password / PIN", Style::Secret, "Unlocks your app or device"),
    spec("addresses", "Addresses", Style::Block, "One address per line"),
    // A block like an SSH key's: the editor keeps one field per key.
    spec("private_key", "Private key", Style::SecretBlock, "If available"),
];

const API_KEY: &[Spec] = &[
    spec(USERNAME, "Key ID / Client ID", Style::Mono, "If available"),
    spec(PASSWORD, "Secret key / Token", Style::Secret, "sk-…, ghp_…"),
    spec(URL, "Service URL", Style::Text, "https://…"),
    spec("expires", "Valid until", Style::Text, "If it expires"),
    spec("json", "JSON key file", Style::SecretBlock, "Paste a JSON key such as a Google service account key, or load it from a file"),
];

const LICENSE: &[Spec] = &[
    spec("license_key", "License key", Style::SecretBlock, "XXXXX-XXXXX-XXXXX-XXXXX"),
    spec("licensed_to", "Licensed to", Style::Text, "Name or company"),
    spec("email", "Email", Style::Text, "Email address registered with the license"),
    spec("version", "Version", Style::Text, ""),
    spec("order", "Order number", Style::Mono, ""),
    spec("expires", "Valid until", Style::Text, "Leave blank if it never expires"),
    spec(URL, "Product website", Style::Text, "https://…"),
];

const WIFI: &[Spec] = &[
    spec("ssid", "Network name (SSID)", Style::Text, "Home, Office…"),
    spec(PASSWORD, "Password", Style::Secret, "Network password"),
    spec("security", "Security", Style::Choice(WIFI_SECURITY), ""),
    spec("hidden", "Visibility", Style::Choice(WIFI_HIDDEN), ""),
];

const CERTIFICATE: &[Spec] = &[
    spec("certificate", "Certificate", Style::Block, "-----BEGIN CERTIFICATE----- (fullchain.pem also works)"),
    spec("private_key", "Private key", Style::SecretBlock, "-----BEGIN PRIVATE KEY-----"),
    spec(PASSWORD, "Key password", Style::Secret, "If the key is encrypted"),
    spec("chain", "Intermediate certificates (chain)", Style::Block, "Intermediate certificates from your provider"),
];

/// A passkey Keycove made or keeps (see [`crate::passkey`]): what the site and the account are,
/// and the key it signs in with.
const PASSKEY: &[Spec] = &[
    spec(crate::passkey::RP_ID, "Relying party", Style::Mono, "example.com"),
    spec(USERNAME, "Username", Style::Text, ""),
    spec(crate::passkey::DISPLAY_NAME, "Display name", Style::Text, ""),
    spec(crate::passkey::CREDENTIAL_ID, "Credential ID", Style::Mono, ""),
    spec(crate::passkey::USER_HANDLE, "User handle", Style::Secret, ""),
    spec(crate::passkey::PRIVATE_KEY, "Private key", Style::SecretBlock, ""),
];

/// Every kind a person can add, in the order the "new item" picker shows them.
pub const ADDABLE: [ItemKind; 13] = [
    ItemKind::Login,
    ItemKind::Authenticator,
    ItemKind::Card,
    ItemKind::Identity,
    ItemKind::Note,
    ItemKind::Other,
    ItemKind::Server,
    ItemKind::SshKey,
    ItemKind::Wallet,
    ItemKind::ApiKey,
    ItemKind::License,
    ItemKind::Wifi,
    ItemKind::Certificate,
];

/// The technical kinds, as the sidebar lists them. Kept in the protected section once there is one.
pub const TECHNICAL: [ItemKind; 7] = [
    ItemKind::Server,
    ItemKind::SshKey,
    ItemKind::Certificate,
    ItemKind::Wallet,
    ItemKind::ApiKey,
    ItemKind::License,
    ItemKind::Wifi,
];

/// One item of the kind: "Server".
pub fn name(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Login => t("Login"),
        ItemKind::Card => t("Card"),
        ItemKind::Identity => t("Identity"),
        ItemKind::Note => t("Secure note"),
        ItemKind::Authenticator => t("Authenticator"),
        ItemKind::Passkey => "Passkey",
        ItemKind::Document => t("File"),
        ItemKind::Server => t("Server"),
        ItemKind::SshKey => t("SSH key"),
        ItemKind::Wallet => t("Crypto wallet"),
        ItemKind::ApiKey => t("API key"),
        ItemKind::License => t("License"),
        ItemKind::Wifi => "Wi-Fi",
        ItemKind::Certificate => t("SSL certificate"),
        ItemKind::Other => t("Other"),
    }
}

/// The kind's list: "Servers".
pub fn plural(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Login => t("Logins"),
        ItemKind::Card => t("Cards"),
        ItemKind::Identity => t("Identities"),
        ItemKind::Note => t("Notes"),
        ItemKind::Authenticator => t("Authenticator"),
        ItemKind::Passkey => "Passkey",
        ItemKind::Document => t("Files"),
        ItemKind::Server => t("Servers"),
        ItemKind::SshKey => t("SSH keys"),
        ItemKind::Wallet => t("Crypto wallets"),
        ItemKind::ApiKey => t("API keys"),
        ItemKind::License => t("Licenses"),
        ItemKind::Wifi => t("Wi-Fi networks"),
        ItemKind::Certificate => t("SSL certificates"),
        ItemKind::Other => t("Other"),
    }
}

/// The word the "new item" picker uses, short enough for a button.
pub fn short(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Note => t("Note"),
        ItemKind::Wallet => t("Wallet"),
        ItemKind::SshKey => t("SSH key"),
        ItemKind::Certificate => t("Certificate"),
        other => name(other),
    }
}

/// The icon a kind is drawn with, by name: "Server" (the apps' icon sets use these names).
pub fn glyph(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Login => "User",
        ItemKind::Card => "Card",
        ItemKind::Identity => "Identity",
        ItemKind::Note => "Note",
        ItemKind::Authenticator => "Clock",
        ItemKind::Passkey => "Passkey",
        ItemKind::Document => "File",
        ItemKind::Server => "Server",
        ItemKind::SshKey => "Terminal",
        ItemKind::Wallet => "Wallet",
        ItemKind::ApiKey => "Code",
        ItemKind::License => "License",
        ItemKind::Wifi => "Wifi",
        ItemKind::Certificate => "Certificate",
        ItemKind::Other => "Tag",
    }
}

/// The tile's tint (a hue, 0.0 – 1.0), so the kinds tell apart at a glance in a mixed list.
pub fn hue(kind: ItemKind) -> f32 {
    match kind {
        ItemKind::Server => 0.58,
        ItemKind::SshKey => 0.38,
        ItemKind::Wallet => 0.11,
        ItemKind::ApiKey => 0.78,
        ItemKind::License => 0.92,
        ItemKind::Wifi => 0.5,
        ItemKind::Certificate => 0.27,
        _ => 0.7,
    }
}

/// Where a certificate's end date (Unix seconds) is kept in its overview, for the list to flag it.
const CERT_EXPIRES_KEY: &str = "cert_expires";

pub fn stamp_cert_expiry(extra: &mut crate::model::Extra, not_after: Option<i64>) {
    match not_after {
        Some(seconds) => {
            extra.insert(CERT_EXPIRES_KEY.to_owned(), serde_json::Value::from(seconds));
        }
        None => {
            extra.remove(CERT_EXPIRES_KEY);
        }
    }
}

/// The end date `stamp_cert_expiry` recorded, Unix seconds.
pub fn stamped_cert_expiry(extra: &crate::model::Extra) -> Option<i64> {
    extra.get(CERT_EXPIRES_KEY)?.as_i64()
}

/// The values a kind keeps, in the order they are asked for. Empty for the kinds with forms of
/// their own (logins, cards, identities…).
pub fn specs(kind: ItemKind) -> &'static [Spec] {
    match kind {
        ItemKind::Server => SERVER,
        ItemKind::SshKey => SSH_KEY,
        ItemKind::Wallet => WALLET,
        ItemKind::ApiKey => API_KEY,
        ItemKind::License => LICENSE,
        ItemKind::Wifi => WIFI,
        ItemKind::Certificate => CERTIFICATE,
        ItemKind::Passkey => PASSKEY,
        _ => &[],
    }
}

/// The first option of a choice, taken when nothing was picked.
pub fn default_choice(spec: &Spec) -> &'static str {
    match spec.style {
        Style::Choice(options) => options.first().map_or("", |(key, _)| key),
        _ => "",
    }
}

/// The label of a choice's option, or the key itself when it is not one of them.
pub fn choice_label<'a>(spec: &Spec, key: &'a str) -> &'a str {
    match spec.style {
        Style::Choice(options) => options.iter().find(|(option, _)| *option == key).map_or(key, |(_, label)| t(label)),
        _ => key,
    }
}

pub fn protocol_label(key: &str) -> &str {
    PROTOCOLS.iter().find(|(option, _)| *option == key).map_or(key, |(_, label)| t(label))
}

/// Whether a value belongs to the protocol: a database name only to databases.
pub fn applies(key: &str, protocol: &str) -> bool {
    match key {
        "database" => is_database(protocol),
        _ => true,
    }
}

pub fn is_database(protocol: &str) -> bool {
    matches!(protocol, "mysql" | "postgresql" | "mongodb" | "redis" | "mssql")
}

/// The port a protocol listens on unless told otherwise.
pub fn default_port(protocol: &str) -> Option<u16> {
    Some(match protocol {
        "ssh" | "sftp" => 22,
        "ftp" | "ftps" => 21,
        "rdp" => 3389,
        "vnc" => 5900,
        "mysql" => 3306,
        "postgresql" => 5432,
        "mongodb" => 27017,
        "redis" => 6379,
        "mssql" => 1433,
        "smb" => 445,
        "telnet" => 23,
        _ => return None,
    })
}

/// What is needed to reach a server; the password is never part of it.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Connection<'a> {
    pub protocol: &'a str,
    pub host: &'a str,
    pub port: Option<u16>,
    pub username: &'a str,
    pub database: &'a str,
}

impl Connection<'_> {
    /// The port, when it is not the protocol's own.
    fn custom_port(&self) -> Option<u16> {
        self.port.filter(|port| Some(*port) != default_port(self.protocol))
    }

    fn user_at(&self) -> String {
        if self.username.is_empty() {
            self.host.to_owned()
        } else {
            format!("{}@{}", self.username, self.host)
        }
    }

    /// `host:port`, with the port only when it is not the usual one.
    fn host_port(&self) -> String {
        match self.custom_port() {
            Some(port) => format!("{}:{port}", bracketed(self.host)),
            None => self.host.to_owned(),
        }
    }

    fn url(&self, scheme: &str) -> String {
        let user = if self.username.is_empty() { String::new() } else { format!("{}@", url_encode(self.username)) };
        let port = self.port.map(|port| format!(":{port}")).unwrap_or_default();
        let path = if self.database.is_empty() { String::new() } else { format!("/{}", url_encode(self.database)) };
        format!("{scheme}://{user}{}{port}{path}", bracketed(self.host))
    }

    /// The link a phone opens the connection with, for the protocols terminal apps take links
    /// for: `ssh://user@host:port`, `sftp://…`, `telnet://…` (the port as typed, the user
    /// percent-encoded, an IPv6 host in brackets). `None` for the others or without a host.
    pub fn open_link(&self) -> Option<String> {
        if self.host.is_empty() || !matches!(self.protocol, "ssh" | "sftp" | "telnet") {
            return None;
        }
        Some(Connection { database: "", ..self.clone() }.url(self.protocol))
    }

    /// The command (or address) that opens the connection, for the person to paste.
    pub fn command(&self) -> Option<String> {
        if self.host.is_empty() {
            return None;
        }
        let port = self.custom_port();
        let database = (!self.database.is_empty()).then_some(self.database);
        Some(match self.protocol {
            "ssh" => match port {
                Some(port) => format!("ssh -p {port} {}", self.user_at()),
                None => format!("ssh {}", self.user_at()),
            },
            "sftp" => match port {
                Some(port) => format!("sftp -P {port} {}", self.user_at()),
                None => format!("sftp {}", self.user_at()),
            },
            "ftp" | "ftps" | "vnc" | "postgresql" | "mongodb" | "redis" => self.url(self.protocol),
            "rdp" => format!("mstsc /v:{}", self.host_port()),
            "mysql" => {
                let mut command = format!("mysql -h {}", self.host);
                if let Some(port) = self.port {
                    command.push_str(&format!(" -P {port}"));
                }
                if !self.username.is_empty() {
                    command.push_str(&format!(" -u {}", self.username));
                }
                command.push_str(" -p");
                if let Some(database) = database {
                    command.push_str(&format!(" {database}"));
                }
                command
            }
            "mssql" => {
                let mut command = match self.port {
                    Some(port) => format!("sqlcmd -S {},{port}", self.host),
                    None => format!("sqlcmd -S {}", self.host),
                };
                if !self.username.is_empty() {
                    command.push_str(&format!(" -U {}", self.username));
                }
                if let Some(database) = database {
                    command.push_str(&format!(" -d {database}"));
                }
                command
            }
            "smb" => format!(r"\\{}", self.host),
            "telnet" => match self.port {
                Some(port) => format!("telnet {} {port}", self.host),
                None => format!("telnet {}", self.host),
            },
            _ => self.host_port(),
        })
    }

    /// What the list shows under the title: `root@203.0.113.7`.
    pub fn summary(&self) -> String {
        match (self.username.is_empty(), self.custom_port()) {
            (_, Some(port)) if !self.host.is_empty() => format!("{}:{port}", self.user_at()),
            _ if self.host.is_empty() => String::new(),
            _ => self.user_at(),
        }
    }
}

/// IPv6 addresses go in brackets before a port or in a URL.
fn bracketed(host: &str) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_owned()
    }
}

fn url_encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// What Keycove recognises in a JSON key file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonKey {
    /// "Google service account".
    pub kind: &'static str,
    /// The account the key signs in as.
    pub account: String,
    pub project: String,
    pub key_id: String,
}

/// The text of a JSON key field is not JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotJson;

/// Reads a JSON key file. `Err` when the text is not JSON at all, `Ok(None)` for JSON Keycove
/// does not know the shape of.
pub fn read_json_key(text: &str) -> Result<Option<JsonKey>, NotJson> {
    let value: serde_json::Value = serde_json::from_str(text.trim()).map_err(|_| NotJson)?;
    let field = |name: &str| value.get(name).and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
    if field("type") == "service_account" && !field("client_email").is_empty() {
        return Ok(Some(JsonKey {
            kind: t("Google service account"),
            account: field("client_email"),
            project: field("project_id"),
            key_id: field("private_key_id"),
        }));
    }
    Ok(None)
}

/// What a wallet's recovery phrase looks like against the BIP39 English word list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeedCheck {
    Valid,
    /// None of the words is English: a phrase in another language, not checked.
    NotEnglish,
    WordCount(usize),
    /// The first word not on the list, counted from 0.
    UnknownWord(usize),
    /// Every word is on the list but the last bits don't add up: a word or the order is wrong.
    Checksum,
}

impl SeedCheck {
    /// `valid`, `not_english`, `word_count`, `unknown_word` or `checksum`.
    pub fn key(self) -> &'static str {
        match self {
            SeedCheck::Valid => "valid",
            SeedCheck::NotEnglish => "not_english",
            SeedCheck::WordCount(_) => "word_count",
            SeedCheck::UnknownWord(_) => "unknown_word",
            SeedCheck::Checksum => "checksum",
        }
    }

    /// What every app says under the words; `None` for a phrase in another language (not checked).
    pub fn message(self) -> Option<String> {
        Some(match self {
            SeedCheck::Valid => t("Valid BIP39 recovery phrase").to_owned(),
            SeedCheck::NotEnglish => return None,
            SeedCheck::WordCount(count) => {
                keycove_i18n::tr!("{count} {count|word|words}: BIP39 phrases must have 12, 15, 18, 21, or 24 words", count)
            }
            SeedCheck::UnknownWord(index) => {
                keycove_i18n::tr!("Word {index} isn’t in the BIP39 list. Check the spelling", index = index + 1)
            }
            SeedCheck::Checksum => {
                t("All words are on the list, but the checksum doesn’t match. Check the words and their order").to_owned()
            }
        })
    }
}

pub fn check_seed(words: &[&str]) -> SeedCheck {
    use bip39::Language;
    let english = Language::English;
    let lower: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
    let unknown: Vec<usize> =
        lower.iter().enumerate().filter(|(_, word)| english.find_word(word).is_none()).map(|(index, _)| index).collect();
    if !words.is_empty() && unknown.len() == words.len() {
        return SeedCheck::NotEnglish;
    }
    if !matches!(words.len(), 12 | 15 | 18 | 21 | 24) {
        return SeedCheck::WordCount(words.len());
    }
    if let Some(&index) = unknown.first() {
        return SeedCheck::UnknownWord(index);
    }
    match bip39::Mnemonic::parse_in_normalized(english, &lower.join(" ")) {
        Ok(_) => SeedCheck::Valid,
        Err(_) => SeedCheck::Checksum,
    }
}

/// The text a phone camera reads to join a Wi-Fi network. A network without a password is
/// written as open (`T:nopass`) whatever its security says: a phone told WPA with an empty `P:`
/// fails to join.
pub fn wifi_qr_text(ssid: &str, password: &str, security: &str, hidden: bool) -> String {
    let escape = |text: &str| {
        let mut out = String::new();
        for c in text.chars() {
            if matches!(c, '\\' | ';' | ',' | ':' | '"') {
                out.push('\\');
            }
            out.push(c);
        }
        out
    };
    let kind = match security {
        _ if password.is_empty() => "nopass",
        "wep" => "WEP",
        "open" => "nopass",
        _ => "WPA",
    };
    let mut text = format!("WIFI:T:{kind};S:{};", escape(ssid));
    if kind != "nopass" {
        text.push_str(&format!("P:{};", escape(password)));
    }
    if hidden {
        text.push_str("H:true;");
    }
    text.push(';');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server<'a>(protocol: &'a str, port: Option<u16>, username: &'a str, database: &'a str) -> Connection<'a> {
        Connection {
            protocol,
            host: "203.0.113.7",
            port,
            username,
            database,
        }
    }

    #[test]
    fn makes_the_command_for_each_protocol() {
        assert_eq!(server("ssh", None, "root", "").command().unwrap(), "ssh root@203.0.113.7");
        assert_eq!(server("ssh", Some(22), "root", "").command().unwrap(), "ssh root@203.0.113.7");
        assert_eq!(server("ssh", Some(2222), "root", "").command().unwrap(), "ssh -p 2222 root@203.0.113.7");
        assert_eq!(server("sftp", Some(2222), "", "").command().unwrap(), "sftp -P 2222 203.0.113.7");
        assert_eq!(server("rdp", Some(3390), "x", "").command().unwrap(), "mstsc /v:203.0.113.7:3390");
        assert_eq!(
            server("postgresql", Some(5432), "app user", "shop").command().unwrap(),
            "postgresql://app%20user@203.0.113.7:5432/shop"
        );
        assert_eq!(server("mysql", None, "root", "shop").command().unwrap(), "mysql -h 203.0.113.7 -u root -p shop");
        assert_eq!(server("smb", None, "", "").command().unwrap(), r"\\203.0.113.7");
        let ipv6 = Connection { protocol: "ssh", host: "2001:db8::1", port: Some(2200), ..Default::default() };
        assert_eq!(ipv6.command().unwrap(), "ssh -p 2200 2001:db8::1");
        assert!(Connection { protocol: "ssh", ..Default::default() }.command().is_none());
    }

    #[test]
    fn sums_up_the_server_for_the_list() {
        assert_eq!(server("ssh", None, "root", "").summary(), "root@203.0.113.7");
        assert_eq!(server("ssh", Some(2222), "", "").summary(), "203.0.113.7:2222");
        assert_eq!(Connection::default().summary(), "");
    }

    #[test]
    fn writes_the_wifi_join_code() {
        assert_eq!(wifi_qr_text("Ev;1", "p:w", "wpa", false), r"WIFI:T:WPA;S:Ev\;1;P:p\:w;;");
        assert_eq!(wifi_qr_text("Kafe", "", "open", true), "WIFI:T:nopass;S:Kafe;H:true;;");
        assert_eq!(wifi_qr_text("Kafe", "", "wpa", false), "WIFI:T:nopass;S:Kafe;;");
    }

    #[test]
    fn checks_recovery_phrases() {
        let words = |text: &'static str| text.split_whitespace().collect::<Vec<_>>();
        // The BIP39 test vector of all-zero entropy.
        let valid = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
        assert_eq!(check_seed(&words(valid)), SeedCheck::Valid);
        let upper = valid.to_uppercase();
        assert_eq!(check_seed(&upper.split_whitespace().collect::<Vec<_>>()), SeedCheck::Valid);
        let swapped = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about abandon";
        assert_eq!(check_seed(&words(swapped)), SeedCheck::Checksum);
        assert_eq!(SeedCheck::UnknownWord(2).message().unwrap(), "Word 3 isn’t in the BIP39 list. Check the spelling");
        assert_eq!(SeedCheck::WordCount(1).message().unwrap(), "1 word: BIP39 phrases must have 12, 15, 18, 21, or 24 words");
        assert_eq!((SeedCheck::NotEnglish.key(), SeedCheck::NotEnglish.message()), ("not_english", None));
        let typo = "abandon abandon abandon abandn abandon abandon abandon abandon abandon abandon abandon about";
        assert_eq!(check_seed(&words(typo)), SeedCheck::UnknownWord(3));
        assert_eq!(check_seed(&words("abandon about")), SeedCheck::WordCount(2));
        assert_eq!(check_seed(&words("ありがとう ございます")), SeedCheck::NotEnglish);
    }

    #[test]
    fn a_key_has_one_style_in_every_kind() {
        let all = [ItemKind::Server, ItemKind::SshKey, ItemKind::Wallet, ItemKind::ApiKey, ItemKind::License, ItemKind::Wifi];
        for kind in all {
            for spec in specs(kind).iter().filter(|spec| ![USERNAME, PASSWORD, URL].contains(&spec.key)) {
                for other in all {
                    if let Some(same) = specs(other).iter().find(|other| other.key == spec.key) {
                        assert_eq!(same.style, spec.style, "{} in {kind:?} and {other:?}", spec.key);
                    }
                }
            }
        }
    }

    #[test]
    fn reads_a_google_service_account() {
        let json = r#"{
  "type": "service_account",
  "project_id": "keycove-demo",
  "private_key_id": "0123abcd",
  "private_key": "-----BEGIN PRIVATE KEY-----\nMII…\n-----END PRIVATE KEY-----\n",
  "client_email": "deploy@keycove-demo.iam.gserviceaccount.com"
}"#;
        let key = read_json_key(json).unwrap().unwrap();
        assert_eq!(key.account, "deploy@keycove-demo.iam.gserviceaccount.com");
        assert_eq!(key.project, "keycove-demo");
        assert_eq!(key.key_id, "0123abcd");
        assert_eq!(read_json_key(r#"{"token": "x"}"#), Ok(None));
        assert_eq!(read_json_key("not json"), Err(NotJson));
    }

    #[test]
    fn every_kind_of_its_own_has_values() {
        for kind in [ItemKind::Server, ItemKind::SshKey, ItemKind::Wallet, ItemKind::ApiKey, ItemKind::License, ItemKind::Wifi] {
            let specs = specs(kind);
            assert!(!specs.is_empty());
            let mut keys: Vec<_> = specs.iter().map(|spec| spec.key).collect();
            keys.dedup();
            assert_eq!(keys.len(), specs.len(), "{kind:?}");
        }
        assert!(specs(ItemKind::Login).is_empty());
    }
}
