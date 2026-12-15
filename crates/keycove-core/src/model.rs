//! Items are split in two:
//!
//! * [`Overview`] holds what lists, search and site matching need (title, username, URLs). All
//!   overviews are decrypted when the vault unlocks.
//! * [`Details`] holds the secrets (password, TOTP secret, card number, notes). They are
//!   decrypted one item at a time, only when needed, and wiped afterwards.
//!
//! Unknown fields from newer Keycove versions are kept in `extra` and written back unchanged,
//! so an older device never drops data a newer one added.

use crate::SecretString;
use crate::totp::Totp;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use zeroize::Zeroize;

pub type Extra = BTreeMap<String, serde_json::Value>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Login,
    Card,
    Identity,
    Note,
    Authenticator,
    Passkey,
    Document,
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
    #[serde(flatten)]
    pub extra: Extra,
}

impl Overview {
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
            extra: Extra::new(),
        }
    }
}

/// A display name for a site: `https://accounts.google.com/x` → `Google`,
/// `www.example.co.uk` → `Example`.
pub fn site_name(url: &str) -> String {
    let host = url
        .split("://")
        .last()
        .unwrap_or(url)
        .split(['/', '?', '#', ':', '@'])
        .next()
        .unwrap_or_default()
        .trim_end_matches('.');
    if host.parse::<std::net::Ipv4Addr>().is_ok() || !host.contains('.') {
        return host.to_owned();
    }
    let labels: Vec<&str> = host.split('.').collect();
    const SECOND_LEVEL: &[&str] = &[
        "co", "com", "org", "net", "gov", "edu", "ac", "gen", "web", "biz", "info", "k12", "bel", "av",
        "dr", "pol", "tsk", "name", "tv",
    ];
    let count = labels.len();
    let name = if count >= 3 && labels[count - 1].len() == 2 && SECOND_LEVEL.contains(&labels[count - 2]) {
        labels[count - 3]
    } else {
        labels[count - 2]
    };
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Usernames and URLs are less sensitive than passwords but still personal: wipe them when the
/// vault locks.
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
    #[serde(flatten)]
    pub extra: Extra,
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
    Url,
    Email,
    Phone,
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
mod site_name_tests {
    use super::site_name;

    #[test]
    fn names_sites() {
        assert_eq!(site_name("https://accounts.google.com/signin"), "Google");
        assert_eq!(site_name("https://www.example.co.uk/login"), "Example");
        assert_eq!(site_name("https://www.turkiye.gov.tr"), "Turkiye");
        assert_eq!(site_name("github.com"), "Github");
        assert_eq!(site_name("http://192.168.1.1:8080/"), "192.168.1.1");
        assert_eq!(site_name("localhost"), "localhost");
    }
}
