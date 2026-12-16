//! What each kind of item is called and drawn with, in one place for the sidebar, the list,
//! the detail view and the editor.

use keycove_core::model::ItemKind;

pub use keycove_core::kinds::{ADDABLE, TECHNICAL, glyph, hue, name, plural, short};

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
