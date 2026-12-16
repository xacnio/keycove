//! What each kind of item is called and drawn with, in one place for the sidebar, the list,
//! the detail view and the editor.

use keycove_core::model::ItemKind;

/// Every kind a person can add, in the order the "new item" picker shows them.
pub const ADDABLE: [ItemKind; 11] = [
    ItemKind::Login,
    ItemKind::Authenticator,
    ItemKind::Card,
    ItemKind::Identity,
    ItemKind::Note,
    ItemKind::Server,
    ItemKind::SshKey,
    ItemKind::Wallet,
    ItemKind::ApiKey,
    ItemKind::License,
    ItemKind::Wifi,
];

/// The kinds the sidebar lists under "Teknik".
pub const TECHNICAL: [ItemKind; 6] =
    [ItemKind::Server, ItemKind::SshKey, ItemKind::Wallet, ItemKind::ApiKey, ItemKind::License, ItemKind::Wifi];

/// One item of the kind: "Sunucu".
pub fn name(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Login => "Giriş",
        ItemKind::Card => "Kart",
        ItemKind::Identity => "Kimlik",
        ItemKind::Note => "Güvenli not",
        ItemKind::Authenticator => "Doğrulayıcı",
        ItemKind::Passkey => "Passkey",
        ItemKind::Document => "Belge",
        ItemKind::Server => "Sunucu",
        ItemKind::SshKey => "SSH anahtarı",
        ItemKind::Wallet => "Kripto cüzdan",
        ItemKind::ApiKey => "API anahtarı",
        ItemKind::License => "Lisans",
        ItemKind::Wifi => "Wi-Fi",
    }
}

/// The kind's list: "Sunucular".
pub fn plural(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Login => "Girişler",
        ItemKind::Card => "Kartlar",
        ItemKind::Identity => "Kimlikler",
        ItemKind::Note => "Notlar",
        ItemKind::Authenticator => "Doğrulayıcı",
        ItemKind::Passkey => "Passkey",
        ItemKind::Document => "Belgeler",
        ItemKind::Server => "Sunucular",
        ItemKind::SshKey => "SSH anahtarları",
        ItemKind::Wallet => "Kripto cüzdanlar",
        ItemKind::ApiKey => "API anahtarları",
        ItemKind::License => "Lisanslar",
        ItemKind::Wifi => "Wi-Fi ağları",
    }
}

/// The word the picker uses, short enough for a button.
pub fn short(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Note => "Not",
        ItemKind::Wallet => "Cüzdan",
        ItemKind::SshKey => "SSH anahtarı",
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
        _ => 0.7,
    }
}
