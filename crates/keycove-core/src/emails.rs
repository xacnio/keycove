// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Every email address in the vault with the items that use it, for the "Email addresses" page.

use crate::id::ItemId;
use crate::kinds;
use crate::model::{Details, FieldKind};
use crate::vault::UnlockedVault;
use crate::Result;
use keycove_i18n::t;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailUse {
    pub item: ItemId,
    /// The value holding it: "Username", "Email", a field's name.
    pub place: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailAddress {
    /// Trimmed and lowercased, so two spellings are one address.
    pub address: String,
    /// In vault order; an item once per place.
    pub uses: Vec<EmailUse>,
}

/// Loose on purpose: one `@`, a dotted domain, no spaces. Only decides what is listed.
pub fn is_email(text: &str) -> bool {
    let text = text.trim();
    if text.len() > 254 || text.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains("..")
        && !domain.contains([',', ';', '<', '>', '(', ')', '[', ']', '"', '\'', '/', '\\'])
}

pub fn normalize(text: &str) -> String {
    text.trim().to_lowercase()
}

/// Most used first, then alphabetical; trash and locked items excluded. Opens every item: run off the main thread.
pub fn collect(vault: &UnlockedVault) -> Result<Vec<EmailAddress>> {
    let mut list: Vec<EmailAddress> = Vec::new();
    for entry in vault.entries() {
        if entry.overview.trashed || entry.locked {
            continue;
        }
        let details = vault.details(entry.id)?;
        for (place, value) in places(&details, entry.overview.kind) {
            if !is_email(&value) {
                continue;
            }
            let address = normalize(&value);
            let used = EmailUse { item: entry.id, place };
            match list.iter_mut().find(|known| known.address == address) {
                Some(known) => {
                    if !known.uses.contains(&used) {
                        known.uses.push(used);
                    }
                }
                None => list.push(EmailAddress { address, uses: vec![used] }),
            }
        }
    }
    list.sort_by(|a, b| b.uses.len().cmp(&a.uses.len()).then_with(|| a.address.cmp(&b.address)));
    Ok(list)
}

fn places(details: &Details, kind: crate::model::ItemKind) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(username) = &details.username {
        out.push((t("Username").to_owned(), username.expose().to_owned()));
    }
    if let Some(email) = details.identity.as_ref().and_then(|identity| identity.email.as_ref()) {
        out.push((t("Email").to_owned(), email.expose().to_owned()));
    }
    for field in &details.fields {
        // Hidden fields are secrets: addresses in them are not listed.
        if matches!(field.kind, FieldKind::Hidden | FieldKind::MultilineHidden) {
            continue;
        }
        let name = if field.name.trim().is_empty() { t("Email").to_owned() } else { field.name.clone() };
        out.push((name, field.value.expose().to_owned()));
    }
    let specs = kinds::specs(kind);
    for (key, value) in &details.values {
        // Hidden or unknown values are secrets too.
        let Some(spec) = specs.iter().find(|spec| spec.key == key && !spec.style.hidden()) else {
            continue;
        };
        out.push((t(spec.label).to_owned(), value.expose().to_owned()));
    }
    out
}

/// A breach as XposedOrNot describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Breach {
    pub name: String,
    pub domain: String,
    /// As the service gives it ("2015"); empty when unknown.
    pub year: String,
    /// "Email addresses", "Passwords", …
    pub data: Vec<String>,
    /// Accounts affected; 0 when unknown.
    pub records: u64,
    /// `plaintext`, `easytocrack`, `hardtocrack`, `unknown`.
    pub password_risk: String,
}

impl Breach {
    pub fn exposes_passwords(&self) -> bool {
        matches!(self.password_risk.as_str(), "plaintext" | "easytocrack")
    }
}

/// Parses XposedOrNot breach analytics (`/v1/breach-analytics?email=…`), newest first.
/// `ExposedBreaches: null` means no breaches. `None` for an invalid answer.
pub fn parse_breaches(json: &str) -> Option<Vec<Breach>> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let object = value.as_object()?;
    // An error answer ({"Error": "Not found"}) also means the address is in no breach.
    if object.contains_key("Error") && !object.contains_key("ExposedBreaches") {
        return Some(Vec::new());
    }
    let details = match object.get("ExposedBreaches") {
        Some(serde_json::Value::Null) => return Some(Vec::new()),
        Some(exposed) => exposed.get("breaches_details")?.as_array()?,
        None => return None,
    };
    let text = |item: &serde_json::Value, key: &str| match item.get(key) {
        Some(serde_json::Value::String(text)) => text.trim().to_owned(),
        Some(serde_json::Value::Number(number)) => number.to_string(),
        _ => String::new(),
    };
    let mut breaches: Vec<Breach> = details
        .iter()
        .filter_map(|item| {
            let name = text(item, "breach");
            (!name.is_empty()).then(|| Breach {
                domain: text(item, "domain"),
                year: text(item, "xposed_date"),
                data: text(item, "xposed_data")
                    .split(';')
                    .map(str::trim)
                    .filter(|part| !part.is_empty())
                    .map(str::to_owned)
                    .collect(),
                records: match item.get("xposed_records") {
                    Some(serde_json::Value::Number(number)) => number.as_u64().unwrap_or(0),
                    Some(serde_json::Value::String(text)) => text.trim().parse().unwrap_or(0),
                    _ => 0,
                },
                password_risk: text(item, "password_risk").to_lowercase(),
                name,
            })
        })
        .collect();
    breaches.sort_by(|a, b| b.year.cmp(&a.year).then_with(|| a.name.cmp(&b.name)));
    Some(breaches)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_breach_analytics() {
        let found = r#"{"BreachMetrics": {}, "BreachesSummary": {"site": "SweClockers;Old"},
            "ExposedBreaches": {"breaches_details": [
              {"breach": "Old", "domain": "old.example", "xposed_date": "2009", "xposed_data": "Email addresses",
               "xposed_records": "12", "password_risk": "unknown"},
              {"breach": "SweClockers", "details": "…", "domain": "sweclockers.com", "industry": "Electronics",
               "password_risk": "hardtocrack", "xposed_data": "Usernames;Email addresses;Passwords",
               "xposed_date": "2015", "xposed_records": 254967}]},
            "ExposedPastes": null, "PasteMetrics": null, "PastesSummary": {"cnt": 0, "domain": "", "tmpstmp": ""}}"#;
        let breaches = parse_breaches(found).unwrap();
        assert_eq!(breaches.len(), 2);
        assert_eq!(breaches[0].name, "SweClockers");
        assert_eq!(breaches[0].year, "2015");
        assert_eq!(breaches[0].data, ["Usernames", "Email addresses", "Passwords"]);
        assert_eq!(breaches[0].records, 254_967);
        assert!(!breaches[0].exposes_passwords());
        assert_eq!(breaches[1].records, 12);

        let unknown = r#"{"BreachMetrics": null, "BreachesSummary": {"site": ""}, "ExposedBreaches": null,
            "ExposedPastes": null, "PasteMetrics": null, "PastesSummary": {"cnt": 0, "domain": "", "tmpstmp": ""}}"#;
        assert_eq!(parse_breaches(unknown), Some(Vec::new()));
        assert_eq!(parse_breaches(r#"{"Error":"Not found","email":null}"#), Some(Vec::new()));
        assert_eq!(parse_breaches("<html>"), None);
        assert_eq!(parse_breaches(r#"{"message": "slow down"}"#), None);
    }

    #[test]
    fn collects_every_address_once() {
        use crate::model::{CustomField, Identity, ItemKind, Overview};
        use crate::vault::Vault;
        use crate::SecretString;
        use keycove_crypto::{KdfParams, SecretBytes};

        let dir = tempfile::tempdir().unwrap();
        let (mut vault, _) =
            Vault::create_with(&dir.path().join("v"), &SecretBytes::from_slice(b"pw"), KdfParams::MINIMUM).unwrap();
        let login = |title: &str, user: &str| {
            (
                Overview::new(ItemKind::Login, title),
                Details { username: Some(SecretString::new(user)), ..Default::default() },
            )
        };
        let ids = vault
            .add_many(vec![
                login("GitHub", "Jane@Example.com"),
                login("Steam", "janedoe"),
                login("Shop", "jane@example.com "),
                (
                    Overview::new(ItemKind::Identity, "Home"),
                    Details {
                        identity: Some(Identity { email: Some(SecretString::new("jane@example.com")), ..Default::default() }),
                        fields: vec![
                            CustomField { name: "Work".into(), value: SecretString::new("jane@work.example"), kind: FieldKind::Email },
                            CustomField { name: "Recovery".into(), value: SecretString::new("secret@hidden.example"), kind: FieldKind::Hidden },
                        ],
                        ..Default::default()
                    },
                ),
            ])
            .unwrap();
        let list = collect(&vault).unwrap();
        let addresses: Vec<&str> = list.iter().map(|known| known.address.as_str()).collect();
        assert_eq!(addresses, ["jane@example.com", "jane@work.example"]);
        let items: Vec<ItemId> = list[0].uses.iter().map(|used| used.item).collect();
        assert_eq!(items, [ids[0], ids[2], ids[3]]);
        assert_eq!(list[1].uses[0].place, "Work");
    }

    #[test]
    fn tells_addresses() {
        for good in ["a@b.co", " Jane.Doe+tag@Example.com ", "x@sub.domain.org"] {
            assert!(is_email(good), "{good}");
        }
        for bad in ["", "jane", "@example.com", "jane@", "jane@example", "jane@@example.com", "a b@c.de", "jane@.com", "jane@com.", "a@b..c"] {
            assert!(!is_email(bad), "{bad}");
        }
        assert_eq!(normalize(" Jane@Example.COM "), "jane@example.com");
    }
}
