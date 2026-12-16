//! Leaving with your data: a plain CSV that Keycove, Bitwarden, 1Password and browsers can read.
//!
//! The text is built in a wiping buffer. Writing it to disk is the caller's choice, after the
//! user confirmed the master password and was told the file is unprotected.

use keycove_i18n::t;
use crate::model::{Card, Details, Identity, ItemKind};
use crate::{Result, SecretString, UnlockedVault};
use zeroize::Zeroizing;

const HEADER: &str = "type,name,url,username,password,totp,notes,favorite\r\n";

/// Every item not in the trash, one row each.
pub fn to_csv(vault: &UnlockedVault) -> Result<(Zeroizing<String>, usize)> {
    let mut out = Zeroizing::new(String::from(HEADER));
    let mut count = 0;
    let mut entries: Vec<_> = vault.entries().iter().filter(|entry| !entry.overview.trashed).collect();
    entries.sort_by_key(|entry| entry.overview.title.to_lowercase());
    for entry in entries {
        let details = vault.details(entry.id)?;
        let overview = &entry.overview;
        let kind = match overview.kind {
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
        };
        let totp = details.totp.as_ref().map(|totp| totp.to_uri());
        let notes = notes(overview.kind, &details);
        let cells: [&str; 8] = [
            kind,
            &overview.title,
            overview.urls.first().map(String::as_str).unwrap_or_default(),
            expose(&details.username),
            expose(&details.password),
            totp.as_deref().map(String::as_str).unwrap_or_default(),
            &notes,
            if overview.favorite { "1" } else { "" },
        ];
        for (index, cell) in cells.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            push_cell(&mut out, cell);
        }
        out.push_str("\r\n");
        count += 1;
    }
    Ok((out, count))
}

fn expose(value: &Option<SecretString>) -> &str {
    value.as_ref().map(SecretString::expose).unwrap_or_default()
}

/// Notes plus whatever has no column of its own: card and identity fields, custom fields.
fn notes(kind: ItemKind, details: &Details) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::new());
    let mut line = |label: &str, value: &Option<SecretString>| {
        if let Some(value) = value.as_ref().filter(|value| !value.is_empty()) {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(label);
            out.push_str(": ");
            out.push_str(value.expose());
        }
    };
    if let Some(Card {
        holder,
        number,
        expiry,
        cvv,
        pin,
        ..
    }) = &details.card
    {
        line(t("Cardholder"), holder);
        line(t("Card number"), number);
        line(t("Expiration"), expiry);
        line("CVV", cvv);
        line("PIN", pin);
    }
    if let Some(Identity {
        full_name,
        email,
        phone,
        address,
        city,
        postal_code,
        country,
        birth_date,
        national_id,
        ..
    }) = &details.identity
    {
        line(t("Full name"), full_name);
        line(t("Email"), email);
        line(t("Phone"), phone);
        line(t("Address"), address);
        line(t("City"), city);
        line(t("Postal code"), postal_code);
        line(t("Country"), country);
        line(t("Date of birth"), birth_date);
        line(t("ID number"), national_id);
    }
    for spec in crate::kinds::specs(kind) {
        let value = details.values.get(spec.key).map(|value| match spec.style {
            crate::kinds::Style::Choice(_) => SecretString::new(crate::kinds::choice_label(spec, value.expose())),
            _ if spec.style.multiline() && value.expose().contains('\n') => SecretString::new(&format!("\n{}", value.expose())),
            _ => value.try_clone(),
        });
        line(t(spec.label), &value);
    }
    for field in &details.fields {
        let value = Some(if field.value.expose().contains('\n') {
            SecretString::new(&format!("\n{}", field.value.expose()))
        } else {
            field.value.try_clone()
        });
        line(&field.name, &value);
    }
    if !details.backup_codes.is_empty() {
        let mut codes = Zeroizing::new(String::new());
        for code in &details.backup_codes {
            codes.push('\n');
            codes.push_str(code.code.expose());
            if code.used_at.is_some() {
                codes.push_str(t(" (used)"));
            }
        }
        line(t("2FA backup codes"), &Some(SecretString::new(&codes)));
    }
    if let Some(notes) = details.notes.as_ref().filter(|notes| !notes.is_empty()) {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(notes.expose());
    }
    out
}

/// RFC 4180 quoting. Cells that a spreadsheet would run as a formula get a leading quote mark.
fn push_cell(out: &mut String, cell: &str) {
    let formula = cell.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let quote = formula || cell.contains([',', '"', '\n', '\r']);
    if !quote {
        out.push_str(cell);
        return;
    }
    out.push('"');
    if formula {
        out.push('\'');
    }
    for character in cell.chars() {
        if character == '"' {
            out.push('"');
        }
        out.push(character);
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import;
    use crate::model::Overview;
    use crate::totp::Totp;
    use crate::vault::Vault;
    use keycove_crypto::{KdfParams, SecretBytes};

    #[test]
    fn round_trips_through_the_importer() {
        let dir = tempfile::tempdir().unwrap();
        let (mut vault, _) = Vault::create_with(
            &dir.path().join("v.kcvault"),
            &SecretBytes::from_slice(b"pw"),
            KdfParams::MINIMUM,
        )
        .unwrap();
        let mut login = Overview::new(ItemKind::Login, "GitHub, Inc.");
        login.urls = vec!["https://github.com/login".into()];
        login.favorite = true;
        vault
            .add(
                login,
                &Details {
                    username: Some(SecretString::new("xacnio")),
                    password: Some(SecretString::new("p\"a,ss\nword")),
                    totp: Some(Totp::from_uri("otpauth://totp/GitHub:xacnio?secret=JBSWY3DPEHPK3PXP&issuer=GitHub").unwrap()),
                    notes: Some(SecretString::new("=cmd")),
                    ..Default::default()
                },
            )
            .unwrap();
        vault
            .add(
                Overview::new(ItemKind::Card, "Visa"),
                &Details {
                    card: Some(Card {
                        number: Some(SecretString::new("4242424242424242")),
                        cvv: Some(SecretString::new("123")),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            )
            .unwrap();
        let mut trashed = Overview::new(ItemKind::Note, "Old");
        trashed.trashed = true;
        vault.add(trashed, &Details::default()).unwrap();

        let (csv, count) = to_csv(&vault).unwrap();
        assert_eq!(count, 2);
        assert!(csv.contains("\"'=cmd\""), "formula cells are defused");
        assert!(csv.contains("Card number: 4242424242424242"));

        let imported = import::parse(&csv).unwrap();
        assert_eq!(imported.items.len(), 2);
        let (overview, details) = imported
            .items
            .iter()
            .find(|(overview, _)| overview.title == "GitHub, Inc.")
            .unwrap();
        assert!(overview.favorite);
        assert_eq!(overview.urls, vec!["https://github.com/login".to_owned()]);
        assert_eq!(details.password.as_ref().unwrap().expose(), "p\"a,ss\nword");
        let totp = details.totp.as_ref().unwrap();
        assert_eq!(totp.secret.expose(), "JBSWY3DPEHPK3PXP");
        assert_eq!(totp.issuer.as_deref(), Some("GitHub"));
    }
}
