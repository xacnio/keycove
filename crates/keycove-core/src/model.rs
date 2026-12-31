// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Items split into [`Overview`] (decrypted at unlock, for lists and matching) and [`Details`]
//! (secrets, decrypted per item and wiped). Unknown fields round-trip through `extra`.

use keycove_i18n::t;
use crate::SecretString;
use crate::totp::Totp;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use zeroize::{Zeroize, Zeroizing};

pub type Extra = BTreeMap<String, serde_json::Value>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Login,
    Card,
    Identity,
    Note,
    Authenticator,
    Passkey,
    Document,
    Server,
    SshKey,
    Wallet,
    ApiKey,
    License,
    Wifi,
    Certificate,
    Other,
}

impl ItemKind {
    /// In declaration order.
    pub const ALL: [ItemKind; 15] = [
        ItemKind::Login,
        ItemKind::Card,
        ItemKind::Identity,
        ItemKind::Note,
        ItemKind::Authenticator,
        ItemKind::Passkey,
        ItemKind::Document,
        ItemKind::Server,
        ItemKind::SshKey,
        ItemKind::Wallet,
        ItemKind::ApiKey,
        ItemKind::License,
        ItemKind::Wifi,
        ItemKind::Certificate,
        ItemKind::Other,
    ];

    /// Kinds kept as named values ([`crate::kinds`]).
    pub fn has_values(self) -> bool {
        !crate::kinds::specs(self).is_empty()
    }

    /// Kept in the protected section once there is one: every kind of named values but Wi-Fi, which
    /// people look up daily.
    pub fn goes_in_section(self) -> bool {
        self.has_values() && self != ItemKind::Wifi
    }

    /// Stored name, same as the serde form: `login`, `ssh_key`, `api_key`.
    pub fn key(self) -> &'static str {
        match self {
            ItemKind::Login => "login",
            ItemKind::Card => "card",
            ItemKind::Identity => "identity",
            ItemKind::Note => "note",
            ItemKind::Authenticator => "authenticator",
            ItemKind::Passkey => "passkey",
            ItemKind::Document => "document",
            ItemKind::Server => "server",
            ItemKind::SshKey => "ssh_key",
            ItemKind::Wallet => "wallet",
            ItemKind::ApiKey => "api_key",
            ItemKind::License => "license",
            ItemKind::Wifi => "wifi",
            ItemKind::Certificate => "certificate",
            ItemKind::Other => "other",
        }
    }

    pub fn from_key(key: &str) -> Option<ItemKind> {
        let key = key.trim();
        Self::ALL.into_iter().find(|kind| kind.key() == key)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Overview {
    pub kind: ItemKind,
    pub title: String,
    /// Shown under the title: username, card holder and last digits, account name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subtitle: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub urls: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub favorite: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub has_totp: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub trashed: bool,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_at: Option<i64>,
    /// Programs and phone apps the login is used in besides its sites.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<crate::apps::AppLink>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Overview {
    /// Site icon: small base64 PNG from the browser or the site, never a third-party icon service.
    pub const ICON_KEY: &'static str = "icon";

    pub fn icon(&self) -> Option<&str> {
        self.extra
            .get(Self::ICON_KEY)
            .and_then(serde_json::Value::as_str)
            .filter(|icon| !icon.is_empty())
    }

    pub fn set_icon(&mut self, icon: Option<&str>) {
        match icon {
            Some(icon) => self.extra.insert(Self::ICON_KEY.to_owned(), serde_json::Value::String(icon.to_owned())),
            None => self.extra.remove(Self::ICON_KEY),
        };
    }

    /// Position among the site's logins (0 first), synced in the overview. Unranked logins come last.
    pub const SITE_RANK_KEY: &'static str = "site_rank";

    pub fn site_rank(&self) -> Option<u32> {
        self.extra.get(Self::SITE_RANK_KEY).and_then(serde_json::Value::as_u64).and_then(|rank| u32::try_from(rank).ok())
    }

    pub fn set_site_rank(&mut self, rank: Option<u32>) {
        match rank {
            Some(rank) => self.extra.insert(Self::SITE_RANK_KEY.to_owned(), serde_json::Value::from(rank)),
            None => self.extra.remove(Self::SITE_RANK_KEY),
        };
    }

    /// Ranked logins first, by rank.
    pub fn rank_key(&self) -> u32 {
        self.site_rank().unwrap_or(u32::MAX)
    }

    /// Set (to `false`) only on logins the browser must not fill on page load.
    pub const AUTOFILL_KEY: &'static str = "autofill";

    /// Whether the browser may fill on page load. On unless turned off for this login.
    pub fn autofill(&self) -> bool {
        self.extra.get(Self::AUTOFILL_KEY).and_then(serde_json::Value::as_bool) != Some(false)
    }

    /// The default (on) leaves no trace.
    pub fn set_autofill(&mut self, on: bool) {
        if on {
            self.extra.remove(Self::AUTOFILL_KEY);
        } else {
            self.extra.insert(Self::AUTOFILL_KEY.to_owned(), serde_json::Value::Bool(false));
        }
    }

    /// What the vault key shows of a protected-section item: kind and times for sync, nothing else.
    pub fn stub(&self) -> Self {
        let mut stub = Self::new(self.kind, "");
        stub.created_at = self.created_at;
        stub.updated_at = self.updated_at;
        stub.trashed = self.trashed;
        stub
    }

    pub fn new(kind: ItemKind, title: impl Into<String>) -> Self {
        let now = crate::now_ms();
        Self {
            kind,
            title: title.into(),
            subtitle: String::new(),
            urls: Vec::new(),
            tags: Vec::new(),
            favorite: false,
            has_totp: false,
            trashed: false,
            created_at: now,
            updated_at: now,
            used_at: None,
            apps: Vec::new(),
            extra: Extra::new(),
        }
    }
}

/// Hosting suffixes kept even if the bundled Public Suffix List lacks them: `alice.github.io` and
/// `evil.github.io` are different sites, so a login for one is never offered on the other.
const SHARED_SUFFIXES: &[&str] = &[
    "github.io",
    "gitlab.io",
    "pages.dev",
    "workers.dev",
    "netlify.app",
    "vercel.app",
    "web.app",
    "firebaseapp.com",
    "appspot.com",
    "herokuapp.com",
    "onrender.com",
    "fly.dev",
    "glitch.me",
    "replit.app",
    "repl.co",
    "ngrok.io",
    "ngrok-free.app",
    "azurewebsites.net",
    "azurestaticapps.net",
    "cloudfront.net",
    "amazonaws.com",
    "s3.amazonaws.com",
    "blogspot.com",
    "wixsite.com",
    "myshopify.com",
    "webflow.io",
    "surge.sh",
    "neocities.org",
    "duckdns.org",
    "no-ip.org",
];

/// What follows the scheme, or the whole text when it has none. Only the first `://` counts:
/// `https://evil.example/?u=https://bank.com` is on `evil.example`.
pub fn after_scheme(url: &str) -> &str {
    let url = url.trim();
    match url.find("://") {
        Some(at) if !url[..at].contains(['/', '?', '#', '@']) => &url[at + 3..],
        _ => url,
    }
}

/// The host of a URL, lowercased, without `www.`, port or credentials.
pub fn host_of(url: &str) -> String {
    let rest = after_scheme(url);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let host = if authority.starts_with('[') {
        authority.split(']').next().map(|h| format!("{h}]")).unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default().to_owned()
    };
    let host = host.trim_end_matches('.').to_lowercase();
    host.strip_prefix("www.").map(str::to_owned).unwrap_or(host)
}

/// The port written in a URL, if any: `http://192.168.1.1:8080` → 8080.
pub fn explicit_port(url: &str) -> Option<u16> {
    let rest = after_scheme(url);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let after_host = match authority.strip_prefix('[') {
        Some(inner) => inner.split_once(']').map(|(_, after)| after).unwrap_or_default(),
        None => authority.find(':').map_or("", |at| &authority[at..]),
    };
    after_host.strip_prefix(':')?.parse().ok()
}

/// The written port, else the scheme's: 443 for https, 80 for http. None without either.
pub fn effective_port(url: &str) -> Option<u16> {
    explicit_port(url).or_else(|| {
        let url = url.trim_start();
        let scheme = url.split_once("://").map(|(scheme, _)| scheme.to_ascii_lowercase());
        match scheme.as_deref() {
            Some("https") => Some(443),
            Some("http") => Some(80),
            _ => None,
        }
    })
}

/// The part of a host that one owner controls, by the Public Suffix List: `accounts.google.com` →
/// `google.com`, `giris.example.com.tr` → `example.com.tr`, `alice.github.io` stays whole. IP addresses
/// and single labels are kept whole.
pub fn registrable_domain(url: &str) -> String {
    let host = host_of(url);
    if host.parse::<std::net::IpAddr>().is_ok() || host.starts_with('[') || !host.contains('.') {
        return host;
    }
    let by_list = psl::domain_str(&host).unwrap_or(&host);
    // Hosting suffixes the list may not name yet; the longer (more specific) answer wins.
    let by_shared = SHARED_SUFFIXES
        .iter()
        .filter(|suffix| host.strip_suffix(**suffix).is_some_and(|rest| rest.ends_with('.')))
        .max_by_key(|suffix| suffix.len())
        .map(|suffix| {
            let labels: Vec<&str> = host.split('.').collect();
            let keep = suffix.split('.').count() + 1;
            labels[labels.len().saturating_sub(keep)..].join(".")
        });
    match by_shared {
        Some(tenant) if tenant.len() > by_list.len() => tenant,
        _ => by_list.to_owned(),
    }
}

/// Registrable domain of a login's first address, for grouping. None for other kinds.
pub fn site_of(overview: &Overview) -> Option<String> {
    if overview.kind != ItemKind::Login {
        return None;
    }
    overview.urls.iter().map(|url| registrable_domain(url).to_lowercase()).find(|site| !site.is_empty())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SiteRow<T> {
    One(T),
    Site { site: String, members: Vec<T> },
}

/// A group sits where its first login was, logins in order. A single-login site stays a plain row.
pub fn group_by_site<T>(items: Vec<T>, site: impl Fn(&T) -> Option<String>) -> Vec<SiteRow<T>> {
    group_by_site_with(items, site, false)
}

/// With `keep_single`, a one-login site is a group too (phones open every site on its own screen).
pub fn group_by_site_with<T>(items: Vec<T>, site: impl Fn(&T) -> Option<String>, keep_single: bool) -> Vec<SiteRow<T>> {
    let rows = group_all_by_site(items, site);
    if keep_single {
        return rows;
    }
    rows.into_iter()
        .map(|row| match row {
            SiteRow::Site { mut members, .. } if members.len() == 1 => SiteRow::One(members.remove(0)),
            row => row,
        })
        .collect()
}

/// The title all logins share ("Kick"), else the domain.
pub fn site_group_name<'a>(site: &str, titles: impl IntoIterator<Item = &'a str>) -> String {
    let mut titles = titles.into_iter().map(str::trim);
    let Some(first) = titles.next().filter(|first| !first.is_empty()) else {
        return site.to_owned();
    };
    let folded = first.to_lowercase();
    if titles.all(|title| title.to_lowercase() == folded) { first.to_owned() } else { site.to_owned() }
}

fn group_all_by_site<T>(items: Vec<T>, site: impl Fn(&T) -> Option<String>) -> Vec<SiteRow<T>> {
    let mut rows: Vec<SiteRow<T>> = Vec::new();
    let mut at: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for item in items {
        match site(&item) {
            Some(key) => match at.get(&key) {
                Some(&index) => {
                    if let SiteRow::Site { members, .. } = &mut rows[index] {
                        members.push(item);
                    }
                }
                None => {
                    at.insert(key.clone(), rows.len());
                    rows.push(SiteRow::Site { site: key, members: vec![item] });
                }
            },
            None => rows.push(SiteRow::One(item)),
        }
    }
    rows
}

pub fn same_site(a: &str, b: &str) -> bool {
    let a = registrable_domain(a);
    !a.is_empty() && a == registrable_domain(b)
}

/// How narrowly a login's addresses must match the page. The vault still groups by domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UrlMatch {
    /// Any page of the site: `mail.example.com` for a login saved on `example.com`.
    #[default]
    Domain,
    /// Only the same host: `mail.example.com` but not `shop.example.com`.
    Host,
    /// Only pages under the saved address: `example.com/admin/…`.
    Prefix,
}

impl UrlMatch {
    pub const KEY: &'static str = "url_match";
    pub const ALL: [UrlMatch; 3] = [UrlMatch::Domain, UrlMatch::Host, UrlMatch::Prefix];

    pub fn key(self) -> &'static str {
        match self {
            UrlMatch::Domain => "domain",
            UrlMatch::Host => "host",
            UrlMatch::Prefix => "url",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.key() == key)
    }

    /// The domain when none was chosen.
    pub fn of(overview: &Overview) -> Self {
        overview
            .extra
            .get(Self::KEY)
            .and_then(serde_json::Value::as_str)
            .and_then(Self::from_key)
            .unwrap_or_default()
    }

    /// The default leaves no trace.
    pub fn stamp(self, extra: &mut Extra) {
        if self == UrlMatch::Domain {
            extra.remove(Self::KEY);
        } else {
            extra.insert(Self::KEY.to_owned(), serde_json::Value::String(self.key().to_owned()));
        }
    }

    pub fn matches(self, saved: &str, page: &str) -> bool {
        match self {
            UrlMatch::Domain => same_site(saved, page),
            UrlMatch::Host => {
                let host = host_of(saved);
                !host.is_empty() && host == host_of(page)
            }
            UrlMatch::Prefix => {
                let host = host_of(saved);
                if host.is_empty() || host != host_of(page) {
                    return false;
                }
                let base = path_of(saved);
                let base = base.trim_end_matches('/');
                let path = path_of(page);
                base.is_empty() || path == base || path.starts_with(&format!("{base}/"))
            }
        }
    }
}

/// Commas and whitespace percent-encoded. The editors write a login's addresses as one list split
/// at them, so a raw one would turn part of a page's path into a second site.
pub fn clean_address(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for c in url.trim().chars() {
        match c {
            ',' => out.push_str("%2C"),
            c if c.is_whitespace() => out.push_str("%20"),
            c => out.push(c),
        }
    }
    out
}

/// Scheme, host and path only: query and fragment can carry session or reset tokens.
/// `https://a.com/login?next=x#y` → `https://a.com/login`.
pub fn page_address(url: &str) -> String {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://").unwrap_or(("https", url));
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (authority, path) = rest.find('/').map_or((rest, ""), |slash| (&rest[..slash], &rest[slash..]));
    let authority = authority.rsplit('@').next().unwrap_or(authority).to_lowercase();
    let path = if path == "/" { "" } else { path };
    clean_address(&format!("{}://{authority}{path}", scheme.to_lowercase()))
}

/// The path of a URL, without query or fragment: `https://a.com/x/y?q` → `/x/y`.
fn path_of(url: &str) -> String {
    let rest = url.trim().split_once("://").map_or(url.trim(), |(_, rest)| rest);
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    // As saved addresses are, so the two compare.
    rest.find('/').map(|slash| clean_address(&rest[slash..])).unwrap_or_default()
}

/// `https://accounts.google.com/x` → `Google`, `www.example.co.uk` → `Example`.
pub fn site_name(url: &str) -> String {
    let host = host_of(url);
    if host.parse::<std::net::IpAddr>().is_ok() || !host.contains('.') {
        return host;
    }
    let domain = registrable_domain(url);
    let name = domain.split('.').next().unwrap_or(&domain);
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Usernames and URLs are personal too: wipe them on lock.
impl Drop for Overview {
    fn drop(&mut self) {
        self.title.zeroize();
        self.subtitle.zeroize();
        self.urls.zeroize();
        self.tags.zeroize();
    }
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Details {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<SecretString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<SecretString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub totp: Option<Totp>,
    /// Two-factor backup codes, kept apart from the notes and shown only when asked for.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "backup_codes_or_text")]
    pub backup_codes: Vec<BackupCode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<SecretString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<Card>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<Identity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<CustomField>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub password_history: Vec<PastPassword>,
    /// Named values of the kinds in [`crate::kinds`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, SecretString>,
    /// Names and sizes only; the bytes are sealed apart ([`crate::vault::files`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<Attachment>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    /// 32 hex digits.
    pub id: String,
    pub name: String,
    pub size: u64,
    /// ms since the Unix epoch.
    #[serde(default)]
    pub added_at: i64,
}

impl Details {
    /// Empty when not set.
    pub fn value(&self, key: &str) -> &str {
        self.values.get(key).map(SecretString::expose).unwrap_or_default()
    }

    /// Copy with each secret in its own wiped memory.
    /// Details aren't `Clone` so secrets are never copied by accident.
    pub fn duplicate(&self) -> Self {
        Self {
            username: copy(&self.username),
            password: copy(&self.password),
            totp: self.totp.as_ref().map(Totp::duplicate),
            backup_codes: self.backup_codes.iter().map(BackupCode::duplicate).collect(),
            notes: copy(&self.notes),
            card: self.card.as_ref().map(Card::duplicate),
            identity: self.identity.as_ref().map(Identity::duplicate),
            fields: self.fields.iter().map(CustomField::duplicate).collect(),
            password_history: self.password_history.iter().map(PastPassword::duplicate).collect(),
            values: self.values.iter().map(|(key, value)| (key.clone(), value.try_clone())).collect(),
            files: self.files.clone(),
            extra: self.extra.clone(),
        }
    }
}

fn copy(value: &Option<SecretString>) -> Option<SecretString> {
    value.as_ref().map(SecretString::try_clone)
}

/// Accepts a list or the legacy plain-text form.
fn backup_codes_or_text<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<BackupCode>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        List(Vec<BackupCode>),
        Text(SecretString),
    }
    Ok(match Stored::deserialize(deserializer)? {
        Stored::List(codes) => codes,
        Stored::Text(text) => BackupCode::parse(text.expose(), &[]),
    })
}

/// Each works once; a used one stays listed, marked.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct BackupCode {
    pub code: SecretString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_at: Option<i64>,
}

impl BackupCode {
    /// One per line (numbering, bullets dropped) or comma-separated. Codes in `before` keep "used".
    pub fn parse(text: &str, before: &[BackupCode]) -> Vec<BackupCode> {
        let strip = |line: &str| -> Zeroizing<String> {
            let line = line.trim();
            let unnumbered = line
                .split_once(['.', ')'])
                .filter(|(number, rest)| !number.is_empty() && number.len() <= 2 && number.chars().all(|c| c.is_ascii_digit()) && rest.starts_with(' '))
                .map_or(line, |(_, rest)| rest);
            Zeroizing::new(unnumbered.trim_start_matches(['-', '•', '*', '·']).trim().to_owned())
        };
        let lines: Vec<Zeroizing<String>> = text.lines().map(strip).filter(|line| !line.is_empty()).collect();
        let items: Vec<Zeroizing<String>> = match lines.as_slice() {
            [single] if single.contains([',', ';']) => {
                single.split([',', ';']).map(|code| Zeroizing::new(code.trim().to_owned())).filter(|code| !code.is_empty()).collect()
            }
            _ => lines,
        };
        let mut codes: Vec<BackupCode> = Vec::new();
        for item in items {
            if codes.iter().any(|code| code.code.expose() == item.as_str()) {
                continue;
            }
            let used_at = before.iter().find(|code| code.code.expose() == item.as_str()).and_then(|code| code.used_at);
            codes.push(BackupCode {
                code: SecretString::new(&item),
                used_at,
            });
        }
        codes
    }

    pub fn duplicate(&self) -> Self {
        Self { code: self.code.try_clone(), used_at: self.used_at }
    }

    /// One per line.
    pub fn text(codes: &[BackupCode]) -> zeroize::Zeroizing<String> {
        let mut text = zeroize::Zeroizing::new(String::new());
        for (index, code) in codes.iter().enumerate() {
            if index > 0 {
                text.push('\n');
            }
            text.push_str(code.code.expose());
        }
        text
    }
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Card {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<SecretString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<SecretString>,
    /// `MM/YY`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expiry: Option<SecretString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cvv: Option<SecretString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<SecretString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brand: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Card {
    pub fn duplicate(&self) -> Self {
        Self {
            holder: copy(&self.holder),
            number: copy(&self.number),
            expiry: copy(&self.expiry),
            cvv: copy(&self.cvv),
            pin: copy(&self.pin),
            brand: self.brand.clone(),
            extra: self.extra.clone(),
        }
    }
}

impl Identity {
    pub fn duplicate(&self) -> Self {
        Self {
            full_name: copy(&self.full_name),
            email: copy(&self.email),
            phone: copy(&self.phone),
            address: copy(&self.address),
            city: copy(&self.city),
            postal_code: copy(&self.postal_code),
            country: copy(&self.country),
            birth_date: copy(&self.birth_date),
            national_id: copy(&self.national_id),
            extra: self.extra.clone(),
        }
    }
}

impl CustomField {
    pub fn duplicate(&self) -> Self {
        Self { name: self.name.clone(), value: self.value.try_clone(), kind: self.kind }
    }
}

impl PastPassword {
    pub fn duplicate(&self) -> Self {
        Self { password: self.password.try_clone(), replaced_at: self.replaced_at }
    }
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Identity {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_name: Option<SecretString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<SecretString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<SecretString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<SecretString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub city: Option<SecretString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub postal_code: Option<SecretString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<SecretString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub birth_date: Option<SecretString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub national_id: Option<SecretString>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    #[default]
    Text,
    Hidden,
    /// Several lines, shown.
    Multiline,
    /// Several lines, hidden until revealed.
    MultilineHidden,
    Url,
    Email,
    Phone,
}

impl FieldKind {
    /// In "add a field" menu order.
    pub const ALL: [FieldKind; 7] = [
        Self::Text,
        Self::Hidden,
        Self::Multiline,
        Self::MultilineHidden,
        Self::Url,
        Self::Email,
        Self::Phone,
    ];

    pub fn hidden(self) -> bool {
        matches!(self, Self::Hidden | Self::MultilineHidden)
    }

    pub fn multiline(self) -> bool {
        matches!(self, Self::Multiline | Self::MultilineHidden)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Text => t("Text"),
            Self::Hidden => t("Concealed"),
            Self::Multiline => t("Multiline"),
            Self::MultilineHidden => t("Concealed multiline"),
            Self::Url => t("Web address"),
            Self::Email => t("Email"),
            Self::Phone => t("Phone"),
        }
    }

    /// What is wrong with a value of this kind, if anything.
    pub fn check(self, value: &str) -> Option<&'static str> {
        let value = value.trim();
        if value.is_empty() {
            return None;
        }
        match self {
            Self::Email if !value.contains('@') || value.contains(char::is_whitespace) => {
                Some(t("doesn’t look like an email address"))
            }
            Self::Url if value.contains(char::is_whitespace) => Some(t("a web address can’t contain spaces")),
            Self::Phone if !value.chars().all(|c| c.is_ascii_digit() || " +-()./".contains(c)) => {
                Some(t("only digits, spaces, and + - ( ) are allowed"))
            }
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomField {
    pub name: String,
    pub value: SecretString,
    #[serde(default)]
    pub kind: FieldKind,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct PastPassword {
    pub password: SecretString,
    pub replaced_at: i64,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[cfg(test)]
mod field_kind_tests {
    use super::FieldKind;

    #[test]
    fn checks_values_by_kind() {
        assert!(FieldKind::Email.check("destek@example.com").is_none());
        assert!(FieldKind::Email.check("destek").is_some());
        assert!(FieldKind::Url.check("https://example.com/a b").is_some());
        assert!(FieldKind::Phone.check("+90 (216) 555-01-01").is_none());
        assert!(FieldKind::Phone.check("ara beni").is_some());
        // Empty is fine for every kind, and text takes anything.
        assert!(FieldKind::ALL.iter().all(|kind| kind.check("  ").is_none()));
        assert!(FieldKind::Text.check("her şey olur @ ").is_none());
    }

    #[test]
    fn old_fields_read_as_text() {
        let field: super::CustomField = serde_json::from_str(r#"{"name":"a","value":"b"}"#).unwrap();
        assert_eq!(field.kind, FieldKind::Text);
        let field: super::CustomField = serde_json::from_str(r#"{"name":"a","value":"b","kind":"multiline_hidden"}"#).unwrap();
        assert!(field.kind.hidden() && field.kind.multiline());
    }
}

#[cfg(test)]
mod site_name_tests {
    use super::{effective_port, explicit_port, registrable_domain, same_site, site_name};

    #[test]
    fn names_sites() {
        assert_eq!(site_name("https://accounts.google.com/signin"), "Google");
        assert_eq!(site_name("https://www.example.co.uk/login"), "Example");
        assert_eq!(site_name("https://www.turkiye.gov.tr"), "Turkiye");
        assert_eq!(site_name("github.com"), "Github");
        assert_eq!(site_name("http://192.168.1.1:8080/"), "192.168.1.1");
        assert_eq!(site_name("localhost"), "localhost");
    }

    #[test]
    fn matches_sites() {
        use super::{registrable_domain, same_site};
        assert_eq!(registrable_domain("https://user:pw@Accounts.Google.com:443/x"), "google.com");
        assert_eq!(registrable_domain("giris.hepsiburada.com"), "hepsiburada.com");
        assert_eq!(registrable_domain("https://www.turkiye.gov.tr/"), "turkiye.gov.tr");
        assert!(same_site("https://github.com/login", "https://gist.github.com"));
        assert!(!same_site("https://github.com", "https://github.com.evil.io"));
        assert!(!same_site("https://notgithub.com", "https://github.com"));
        assert!(same_site("http://192.168.1.1:8080", "192.168.1.1"));
        assert!(!same_site("", ""));
    }

    #[test]
    fn sites_follow_the_public_suffix_list() {
        assert_eq!(registrable_domain("https://shop.alice.me.uk"), "alice.me.uk");
        assert!(!same_site("https://alice.me.uk", "https://bob.me.uk"));
        assert!(!same_site("https://a.ne.jp", "https://b.ne.jp"));
        assert!(!same_site("https://alice.pythonanywhere.com", "https://bob.pythonanywhere.com"));
        assert_eq!(registrable_domain("https://giris.example.com.tr"), "example.com.tr");
        assert_eq!(registrable_domain("https://accounts.google.com"), "google.com");
        assert_eq!(registrable_domain("https://alice.github.io/blog"), "alice.github.io");
        assert_eq!(registrable_domain("https://bucket.s3.amazonaws.com"), "bucket.s3.amazonaws.com");
        // A public suffix on its own stays whole rather than matching its tenants.
        assert_eq!(registrable_domain("https://github.io"), "github.io");
        assert_eq!(registrable_domain("http://192.168.1.1:8080"), "192.168.1.1");
        assert_eq!(registrable_domain("http://localhost:3000"), "localhost");
    }

    #[test]
    fn reads_ports() {
        assert_eq!(explicit_port("http://192.168.1.1:8080/admin"), Some(8080));
        assert_eq!(explicit_port("https://user:pw@example.com:8443"), Some(8443));
        assert_eq!(explicit_port("http://[::1]:3000/"), Some(3000));
        assert_eq!(explicit_port("localhost:3000"), Some(3000));
        assert_eq!(explicit_port("https://example.com"), None);
        assert_eq!(explicit_port("http://[::1]/"), None);
        assert_eq!(effective_port("https://example.com"), Some(443));
        assert_eq!(effective_port("http://example.com"), Some(80));
        assert_eq!(effective_port("example.com"), None);
    }

    #[test]
    fn reads_the_host_before_any_embedded_url() {
        use super::{host_of, same_site};
        assert_eq!(host_of("https://evil.example/?next=https://github.com"), "evil.example");
        assert_eq!(host_of("https://evil.example/#https://github.com"), "evil.example");
        assert_eq!(host_of("https://evil.example/r/https://github.com/login"), "evil.example");
        assert_eq!(host_of("evil.example/?u=https://github.com"), "evil.example");
        assert_eq!(host_of("https://user@evil.example/https://github.com"), "evil.example");
        assert!(!same_site("https://evil.example/?x=https://github.com", "https://github.com"));
    }

    #[test]
    fn matches_by_the_chosen_width() {
        use super::UrlMatch;
        let saved = "https://example.com/admin";
        assert!(UrlMatch::Domain.matches(saved, "https://mail.example.com/x"));
        assert!(!UrlMatch::Host.matches(saved, "https://mail.example.com/x"));
        assert!(UrlMatch::Host.matches(saved, "https://www.example.com/x"));
        assert!(UrlMatch::Prefix.matches(saved, "https://example.com/admin"));
        assert!(UrlMatch::Prefix.matches(saved, "https://example.com/admin/users?id=1"));
        assert!(!UrlMatch::Prefix.matches(saved, "https://example.com/administrator"));
        assert!(!UrlMatch::Prefix.matches(saved, "https://example.com/"));
        assert!(UrlMatch::Prefix.matches("https://example.com", "https://example.com/anything"));
        assert!(!UrlMatch::Prefix.matches(saved, "https://other.example.com/admin"));
        assert_eq!(UrlMatch::from_key(UrlMatch::Host.key()), Some(UrlMatch::Host));
    }

    #[test]
    fn keeps_the_page_address() {
        use super::page_address;
        assert_eq!(page_address("https://Accounts.Example.com/login/step?next=%2F&t=abc#top"), "https://accounts.example.com/login/step");
        assert_eq!(page_address("https://example.com/"), "https://example.com");
        assert_eq!(page_address("http://user:pw@example.com:8080/admin"), "http://example.com:8080/admin");
        assert_eq!(page_address("https://example.com?x=1"), "https://example.com");
        assert_eq!(page_address("https://a.com/x,https://b.com/ c"), "https://a.com/x%2Chttps://b.com/%20c");
        assert!(super::UrlMatch::Prefix.matches("https://a.com/x%2Cy", "https://a.com/x,y/z"));
    }

    #[test]
    fn autofill_is_on_unless_turned_off() {
        use super::{ItemKind, Overview};
        let mut login = Overview::new(ItemKind::Login, "x");
        assert!(login.autofill());
        login.set_autofill(false);
        assert!(!login.autofill());
        assert_eq!(login.extra.get(Overview::AUTOFILL_KEY), Some(&serde_json::Value::Bool(false)));
        login.set_autofill(true);
        assert!(login.autofill() && login.extra.is_empty());
    }

    #[test]
    fn backup_codes_are_their_own_field() {
        use super::{BackupCode, Details};
        use crate::SecretString;
        let mut codes = BackupCode::parse("1234 5678\n8765 4321", &[]);
        codes[1].used_at = Some(5);
        let details = Details {
            backup_codes: codes,
            notes: Some(SecretString::new("note")),
            ..Default::default()
        };
        let json = serde_json::to_string(&details).unwrap();
        let back: Details = serde_json::from_str(&json).unwrap();
        assert_eq!(back.backup_codes.len(), 2);
        assert_eq!(back.backup_codes[1].code.expose(), "8765 4321");
        assert_eq!((back.backup_codes[0].used_at, back.backup_codes[1].used_at), (None, Some(5)));
        assert_eq!(back.notes.unwrap().expose(), "note");
        // Items saved before the field existed read as having none.
        let old: Details = serde_json::from_str(r#"{"notes":"x"}"#).unwrap();
        assert!(old.backup_codes.is_empty() && old.extra.is_empty());
        // Legacy plain-text form.
        let text: Details = serde_json::from_str(r#"{"backup_codes":"a1b2\nc3d4"}"#).unwrap();
        assert_eq!(text.backup_codes.len(), 2);
        assert_eq!(text.backup_codes[1].code.expose(), "c3d4");
    }

    #[test]
    fn reads_backup_codes_as_sites_list_them() {
        use super::BackupCode;
        let codes = |text: &str| BackupCode::parse(text, &[]).iter().map(|code| code.code.expose().to_owned()).collect::<Vec<_>>();
        assert_eq!(codes("1. 1234 5678\n2. 2345 6789\n\n - abcd-ef12 "), ["1234 5678", "2345 6789", "abcd-ef12"]);
        assert_eq!(codes("a1b2, c3d4; e5f6"), ["a1b2", "c3d4", "e5f6"]);
        assert_eq!(codes("x1\nx1"), ["x1"]);
        // Edited by hand: codes still there keep their mark, removed ones go.
        let mut before = BackupCode::parse("a1\nb2\nc3", &[]);
        before[1].used_at = Some(9);
        let after = BackupCode::parse("b2\nc3\nd4", &before);
        let marks: Vec<_> = after.iter().map(|code| code.used_at).collect();
        assert_eq!(marks, [Some(9), None, None]);
        assert_eq!(BackupCode::text(&after).as_str(), "b2\nc3\nd4");
    }

    #[test]
    fn keeps_shared_hosting_tenants_apart() {
        use super::{registrable_domain, same_site};
        assert_eq!(registrable_domain("https://alice.github.io/blog"), "alice.github.io");
        assert_eq!(registrable_domain("https://docs.alice.github.io"), "alice.github.io");
        assert_eq!(registrable_domain("https://github.io"), "github.io");
        assert!(!same_site("https://alice.github.io", "https://evil.github.io"));
        assert!(same_site("https://alice.github.io", "https://docs.alice.github.io"));
        assert!(!same_site("https://shop-a.myshopify.com", "https://shop-b.myshopify.com"));
        assert!(!same_site("https://a.s3.amazonaws.com", "https://b.s3.amazonaws.com"));
        // A name that only ends like a shared suffix is an ordinary site.
        assert_eq!(registrable_domain("https://login.notgithub.io"), "notgithub.io");
    }
}

#[cfg(test)]
mod site_group_tests {
    use super::{ItemKind, Overview, SiteRow, group_by_site, group_by_site_with, site_group_name, site_of};

    fn login(title: &str, url: &str) -> Overview {
        let mut overview = Overview::new(ItemKind::Login, title);
        overview.urls = vec![url.to_owned()];
        overview
    }

    #[test]
    fn subdomains_are_one_site() {
        assert_eq!(site_of(&login("a", "https://id.kick.com/login")).as_deref(), Some("kick.com"));
        assert_eq!(site_of(&login("a", "Kick.com")).as_deref(), Some("kick.com"));
        assert_eq!(site_of(&Overview::new(ItemKind::Login, "no address")), None);
        assert_eq!(site_of(&Overview::new(ItemKind::Note, "note")), None);
    }

    #[test]
    fn groups_sit_where_their_first_login_was() {
        let items = vec![("kick", Some("kick.com")), ("note", None), ("gh", Some("github.com")), ("kick2", Some("kick.com"))];
        let rows = group_by_site(items, |item| item.1.map(str::to_owned));
        assert_eq!(
            rows,
            vec![
                SiteRow::Site { site: "kick.com".into(), members: vec![("kick", Some("kick.com")), ("kick2", Some("kick.com"))] },
                SiteRow::One(("note", None)),
                SiteRow::One(("gh", Some("github.com"))),
            ]
        );
        // The phones keep a site of one login as a group.
        let items = vec![("gh", Some("github.com")), ("note", None)];
        assert_eq!(
            group_by_site_with(items, |item| item.1.map(str::to_owned), true),
            vec![SiteRow::Site { site: "github.com".into(), members: vec![("gh", Some("github.com"))] }, SiteRow::One(("note", None))]
        );
    }

    #[test]
    fn a_site_is_named_by_its_shared_title() {
        assert_eq!(site_group_name("kick.com", ["Kick", " kick "]), "Kick");
        assert_eq!(site_group_name("kick.com", ["Kick", "Kick (work)"]), "kick.com");
        assert_eq!(site_group_name("kick.com", [" "]), "kick.com");
        assert_eq!(site_group_name("kick.com", []), "kick.com");
    }
}
