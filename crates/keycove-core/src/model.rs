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
