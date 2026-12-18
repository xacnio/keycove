//! What each kind of item is called and drawn with, in one place for the sidebar, the list,
//! the detail view and the editor.

use keycove_core::model::ItemKind;

pub use keycove_core::kinds::{ADDABLE, TECHNICAL, glyph, name, plural};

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

/// What the kind is for, in a few words, under its name in the new item grid.
pub fn blurb(kind: ItemKind) -> &'static str {
    use keycove_i18n::t;
    match kind {
        ItemKind::Login => t("A website or app account"),
        ItemKind::Authenticator => t("2FA codes for an account"),
        ItemKind::Card => t("Credit or debit card"),
        ItemKind::Identity => t("Name, address and ID numbers"),
        ItemKind::Note => t("Private text"),
        ItemKind::Other => t("Anything with a username and password"),
        ItemKind::Server => t("Address, port and sign-in"),
        ItemKind::SshKey => t("A key pair for SSH"),
        ItemKind::Wallet => t("Recovery phrase and keys"),
        ItemKind::ApiKey => t("A service’s access token"),
        ItemKind::License => t("A software license key"),
        ItemKind::Wifi => t("Network name and password"),
        ItemKind::Certificate => t("Certificate and private key"),
        ItemKind::Passkey | ItemKind::Document => "",
    }
}

pub use keycove_core::kinds::stamp_cert_expiry;

/// How a certificate stamped by `stamp_cert_expiry` stands today.
pub fn cert_expiry(extra: &keycove_core::model::Extra) -> Option<crate::cards::Expiry> {
    let not_after = keycove_core::kinds::stamped_cert_expiry(extra)?;
    let now = keycove_core::now_ms() / 1000;
    Some(match keycove_cert::validity(i64::MIN, not_after, now) {
        keycove_cert::Validity::Expired { .. } => crate::cards::Expiry::Expired,
        keycove_cert::Validity::Soon { .. } => crate::cards::Expiry::Soon,
        _ => crate::cards::Expiry::Valid,
    })
}
