// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Keycove vault: items, encrypted storage, and tools such as TOTP and the password generator.

pub mod apps;
mod encoding;
mod error;
pub mod export;
pub mod files;
pub mod forms;
pub mod audit;
pub mod emails;
pub mod capture;
pub mod cards;
pub mod detail;
pub mod editor;
pub mod tint;
pub mod generator;
mod id;
pub mod import;
pub mod kinds;
pub mod linking;
pub mod listing;
pub mod local;
pub mod lock;
pub mod look;
pub mod matching;
pub mod model;
pub mod organize;
pub mod passkey;
pub mod profiles;
pub mod site_icons;
pub mod rollback;
pub mod sample;
pub mod settings;
pub mod strength;
pub mod throttle;
mod secret_string;
pub mod totp;
pub mod unlock_cost;
pub mod vault;

pub use error::{Error, Result};
pub use id::{ItemId, VaultId};
pub use model::{Details, ItemKind, Overview, SiteRow, group_by_site, site_of};
pub use secret_string::SecretString;
pub use vault::{Entry, UnlockedVault, Vault};

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}
