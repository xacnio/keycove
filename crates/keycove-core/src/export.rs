// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Plain CSV export readable by Keycove, Bitwarden, 1Password and browsers.
//! Built in a wiping buffer. Callers confirm the master password and warn before writing it.

use keycove_i18n::{t, tr};
use crate::model::{Card, Details, Identity, ItemKind};
use crate::encoding::SecretText;
use crate::{Result, SecretString, UnlockedVault};
use zeroize::Zeroizing;

/// `folder` is the first tag (what Bitwarden and the like read); `tags` holds them all, split by
/// `; ` (a tag may be a path, `Work/Servers`); `archived` is `1` for archived items.
const HEADER: &str = "type,name,url,username,password,totp,notes,favorite,folder,tags,archived\r\n";
const PASSWORD: usize = 4;

pub fn to_csv(vault: &UnlockedVault) -> Result<(Zeroizing<String>, usize)> {
    let mut out = SecretText::default();
    out.push_str(HEADER);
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
        let tags = overview.tags.join("; ");
        let cells: [&str; 11] = [
            kind,
            &overview.title,
            overview.urls.first().map(String::as_str).unwrap_or_default(),
            expose(&details.username),
            expose(&details.password),
            totp.as_deref().map(String::as_str).unwrap_or_default(),
            &notes,
            if overview.favorite { "1" } else { "" },
            overview.tags.first().map(String::as_str).unwrap_or_default(),
            &tags,
            if overview.archived() { "1" } else { "" },
        ];
        for (index, cell) in cells.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            // A password goes out as it is, or it stops working where it is imported.
            push_cell(&mut out, cell, index != PASSWORD);
        }
        out.push_str("\r\n");
        count += 1;
    }
    Ok((out.into_inner(), count))
}

fn expose(value: &Option<SecretString>) -> &str {
    value.as_ref().map(SecretString::expose).unwrap_or_default()
}

/// Notes plus whatever has no column of its own: card and identity fields, custom fields.
fn notes(kind: ItemKind, details: &Details) -> SecretText {
    let mut out = SecretText::default();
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
            _ if spec.style.multiline() && value.expose().contains('\n') => SecretString::new(&Zeroizing::new(format!("\n{}", value.expose()))),
            _ => value.try_clone(),
        });
        line(t(spec.label), &value);
    }
    for field in &details.fields {
        let value = Some(if field.value.expose().contains('\n') {
            SecretString::new(&Zeroizing::new(format!("\n{}", field.value.expose())))
        } else {
            field.value.try_clone()
        });
        line(&field.name, &value);
    }
    if !details.backup_codes.is_empty() {
        let mut codes = SecretText::default();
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

/// RFC 4180 quoting. What a spreadsheet would run as a formula gets a leading quote mark, also
/// after a `;`, tab or new line: some split a cell there.
fn push_cell(out: &mut SecretText, cell: &str, inside: bool) {
    const FORMULA: [char; 6] = ['=', '+', '-', '@', '\t', '\r'];
    let formula = cell.starts_with(FORMULA);
    let quote = formula || cell.contains([',', '"', '\n', '\r', ';', '\t']);
    if !quote {
        out.push_str(cell);
        return;
    }
    out.push('"');
    if formula {
        out.push('\'');
    }
    let mut split = false;
    let mut characters = cell.chars().peekable();
    while let Some(character) = characters.next() {
        // `- item` is a list in a note.
        let list = character == '-' && characters.peek() == Some(&' ');
        if inside && split && !list && matches!(character, '=' | '+' | '-' | '@') {
            out.push('\'');
        }
        if character == '"' {
            out.push('"');
        } else if character != ' ' {
            split = matches!(character, ';' | '\t' | '\n' | '\r');
        }
        out.push(character);
    }
    out.push('"');
}

/// `2026-12-19` for `ms` (Unix ms) at `offset_minutes` from UTC.
pub fn date_text(ms: i64, offset_minutes: i32) -> String {
    // Howard Hinnant's civil-from-days.
    let z = (ms + i64::from(offset_minutes) * 60_000).div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Localized: `Keycove-backup-2026-12-19.kcbackup`, `Keycove-yedek-…` in Turkish.
pub fn backup_file_name(now_ms: i64, offset_minutes: i32) -> String {
    tr!("Keycove-backup-{date}.kcbackup", date = date_text(now_ms, offset_minutes))
}

/// `Keycove-export-2026-12-19.csv`.
pub fn csv_file_name(now_ms: i64, offset_minutes: i32) -> String {
    tr!("Keycove-export-{date}.csv", date = date_text(now_ms, offset_minutes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import;

    #[test]
    fn names_files_by_the_local_day() {
        assert_eq!(date_text(0, 0), "1970-01-01");
        assert_eq!(date_text(951_868_740_000, 0), "2000-02-29");
        assert_eq!(date_text(1_797_292_800_000, 0), "2026-12-15");
        assert_eq!(date_text(1_797_292_800_000 - 1, 0), "2026-12-14");
        // 23:59 UTC is already the next day in Istanbul (UTC+3), still the same in New York.
        let late = 1_797_292_800_000 - 60_000;
        assert_eq!(date_text(late, 180), "2026-12-15");
        assert_eq!(date_text(late, -300), "2026-12-14");
        assert_eq!(backup_file_name(0, 0), "Keycove-backup-1970-01-01.kcbackup");
        assert_eq!(csv_file_name(0, 0), "Keycove-export-1970-01-01.csv");
    }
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
        login.tags = vec!["Work/Code".into(), "Home".into()];
        login.set_archived(true);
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

        let cell = |text: &str| {
            let mut out = SecretText::default();
            push_cell(&mut out, text, true);
            out.to_owned()
        };
        assert_eq!(cell("a;=cmd"), "\"a;'=cmd\"");
        assert_eq!(cell("a\n =cmd"), "\"a\n '=cmd\"");
        assert_eq!(cell("a\n- item\nb=c"), "\"a\n- item\nb=c\"");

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
        assert_eq!(overview.tags, ["Work/Code", "Home"]);
        assert!(overview.archived());
        assert_eq!(overview.urls, vec!["https://github.com/login".to_owned()]);
        assert_eq!(details.password.as_ref().unwrap().expose(), "p\"a,ss\nword");
        let totp = details.totp.as_ref().unwrap();
        assert_eq!(totp.secret.expose(), "JBSWY3DPEHPK3PXP");
        assert_eq!(totp.issuer.as_deref(), Some("GitHub"));
    }
}
