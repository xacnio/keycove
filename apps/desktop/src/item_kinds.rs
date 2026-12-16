//! What each kind of item is called and drawn with, in one place for the sidebar, the list,
//! the detail view and the editor.

use keycove_i18n::t;
use keycove_core::model::ItemKind;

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

/// The kinds the sidebar lists under "Technical".
pub const TECHNICAL: [ItemKind; 7] = [
    ItemKind::Server,
    ItemKind::SshKey,
    ItemKind::Certificate,
    ItemKind::Wallet,
    ItemKind::ApiKey,
    ItemKind::License,
    ItemKind::Wifi,
];

/// A name for the kind that stays the same, for settings: "ssh_key".
pub fn id(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Login => "login",
        ItemKind::Card => "card",
        ItemKind::Identity => "identity",
        ItemKind::Note => "note",
        ItemKind::Authenticator => "otp",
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

/// One item of the kind: "Server".
pub fn name(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Login => t("Login"),
        ItemKind::Card => t("Card"),
        ItemKind::Identity => t("Identity"),
        ItemKind::Note => t("Secure note"),
        ItemKind::Authenticator => t("Authenticator"),
        ItemKind::Passkey => "Passkey",
        ItemKind::Document => t("Document"),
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
        ItemKind::Document => t("Documents"),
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

/// The word the picker uses, short enough for a button.
pub fn short(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Note => t("Note"),
        ItemKind::Wallet => t("Wallet"),
        ItemKind::SshKey => t("SSH key"),
        ItemKind::Certificate => t("Certificate"),
        other => name(other),
    }
}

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

/// The tile's tint, so the kinds tell apart at a glance in a mixed list.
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

/// Where a certificate's end date is kept in its overview, for the list to flag it.
const CERT_EXPIRES_KEY: &str = "cert_expires";

pub fn stamp_cert_expiry(extra: &mut keycove_core::model::Extra, not_after: Option<i64>) {
    match not_after {
        Some(seconds) => {
            extra.insert(CERT_EXPIRES_KEY.to_owned(), serde_json::Value::from(seconds));
        }
        None => {
            extra.remove(CERT_EXPIRES_KEY);
        }
    }
}

/// How a certificate stamped by `stamp_cert_expiry` stands today.
pub fn cert_expiry(extra: &keycove_core::model::Extra) -> Option<crate::cards::Expiry> {
    let not_after = extra.get(CERT_EXPIRES_KEY)?.as_i64()?;
    let now = keycove_core::now_ms() / 1000;
    Some(match keycove_cert::validity(i64::MIN, not_after, now) {
        keycove_cert::Validity::Expired { .. } => crate::cards::Expiry::Expired,
        keycove_cert::Validity::Soon { .. } => crate::cards::Expiry::Soon,
        _ => crate::cards::Expiry::Valid,
    })
}
