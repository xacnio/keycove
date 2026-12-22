// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! 1Password `.1pux` exports (a ZIP with `export.data` JSON and `files/<documentId>__<name>`).
//! Every category is kept; unknown fields become custom fields. Trashed items are skipped.

use super::loose::Loose;
use super::{Format, Imported, ImportedFile, OpenError, card_subtitle, date_text, field, totp_from};
use crate::SecretString;
use crate::kinds;
use crate::model::{Card, CustomField, Details, FieldKind, Identity, ItemKind, Overview, PastPassword, site_name};
use crate::vault::files::{MAX_FILE_SIZE, file_subtitle};
use keycove_crypto::SecretBytes;
use keycove_i18n::{t, tr};
use std::collections::HashMap;
use std::io::{Cursor, Read};
use zeroize::Zeroizing;

/// Larger than this is not a real export.
const MAX_DATA: u64 = 128 * 1024 * 1024;
/// All attachments together. The rest count as left out.
pub(super) const MAX_ATTACHMENTS: usize = 512 * 1024 * 1024;

/// Offset 0: looking for the archive's start in a damaged file takes minutes.
fn archive(bytes: &[u8]) -> zip::result::ZipResult<zip::ZipArchive<Cursor<&[u8]>>> {
    let config = zip::read::Config { archive_offset: zip::read::ArchiveOffset::Known(0) };
    zip::ZipArchive::with_config(config, Cursor::new(bytes))
}

pub(super) fn is_export(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
        && archive(bytes).is_ok_and(|archive| archive.index_for_name("export.data").is_some())
}

fn failed(reason: impl std::fmt::Display) -> OpenError {
    OpenError::Failed(tr!("Couldn’t read the 1Password export: {reason}", reason))
}

pub(super) fn read(bytes: &[u8]) -> Result<Imported, OpenError> {
    let mut archive = archive(bytes).map_err(failed)?;
    let data = {
        let entry = archive.by_name("export.data").map_err(failed)?;
        let size = entry.size();
        if size > MAX_DATA {
            return Err(failed("export.data"));
        }
        // One buffer of the right size: a growing one leaves plaintext behind.
        let mut data = Zeroizing::new(Vec::with_capacity(size as usize + 64));
        entry.take(size + 1).read_to_end(&mut data).map_err(failed)?;
        if data.len() as u64 > size {
            return Err(failed("export.data"));
        }
        SecretBytes::from_slice(&data)
    };
    let doc = Loose::parse(data.expose()).ok_or_else(|| failed("export.data"))?;
    drop(data);

    // Attachments by their document id.
    let mut documents: HashMap<String, usize> = HashMap::new();
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index(index) else {
            continue;
        };
        if !entry.is_file() {
            continue;
        }
        let Ok(name) = entry.name() else {
            continue;
        };
        if let Some(rest) = name.strip_prefix("files/") {
            let id = rest.split("__").next().unwrap_or(rest).trim_end_matches('_');
            if !id.is_empty() {
                documents.insert(id.to_owned(), index);
            }
        }
    }

    let mut out = Imported {
        format: Format::OnePassword,
        items: Vec::new(),
        skipped: 0,
        files: 0,
        attachments: Vec::new(),
    };
    let mut room = MAX_ATTACHMENTS;
    for account in doc.list("accounts") {
        for vault in account.list("vaults") {
            for item in vault.list("items") {
                let state = item.text("state").unwrap_or("active");
                if matches!(state, "trashed" | "deleted") || item.get("trashed").is_some_and(Loose::truthy) {
                    out.skipped += 1;
                    continue;
                }
                let (mut overview, details, wanted) = read_item(item);
                if state == "archived" {
                    overview.set_archived(true);
                }
                let index = out.items.len();
                out.items.push((overview, details));
                for (id, name) in wanted {
                    // Each document once, so a small file can't name one over and over.
                    let bytes = document(&mut archive, documents.remove(&id)).filter(|bytes| bytes.len() <= room);
                    match bytes {
                        Some(bytes) => {
                            room -= bytes.len();
                            out.attachments.push(ImportedFile { item: index, name, bytes });
                        }
                        None => out.files += 1,
                    }
                }
            }
        }
    }
    // A document item shows its file's name and size, as Keycove's own do.
    for file in &out.attachments {
        let (overview, _) = &mut out.items[file.item];
        if overview.kind == ItemKind::Document && overview.subtitle.is_empty() {
            overview.subtitle = file_subtitle(&file.name, file.bytes.len() as u64);
        }
    }
    Ok(out)
}

/// `None` if missing, unreadable or too large.
fn document(archive: &mut zip::ZipArchive<Cursor<&[u8]>>, index: Option<usize>) -> Option<SecretBytes> {
    let entry = archive.by_index(index?).ok()?;
    if entry.size() > MAX_FILE_SIZE as u64 {
        return None;
    }
    let mut bytes = Zeroizing::new(Vec::new());
    entry.take(MAX_FILE_SIZE as u64 + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= MAX_FILE_SIZE).then(|| SecretBytes::from_slice(&bytes))
}

struct Field {
    id: String,
    title: String,
    kind: &'static str,
    value: Zeroizing<String>,
    used: bool,
}

/// Also returns the attachments it wants: (document id, file name).
fn read_item(item: &Loose) -> (Overview, Details, Vec<(String, String)>) {
    let overview_doc = item.get("overview").unwrap_or(&Loose::Null);
    let details_doc = item.get("details").unwrap_or(&Loose::Null);
    let category = item.text("categoryUuid").unwrap_or("");

    let mut overview = Overview::new(ItemKind::Other, overview_doc.text("title").unwrap_or_default());
    overview.urls = overview_doc.list("urls").iter().filter_map(|url| url.text("url")).map(str::to_owned).collect();
    if overview.urls.is_empty()
        && let Some(url) = overview_doc.text("url")
    {
        overview.urls.push(url.to_owned());
    }
    overview.tags = overview_doc.list("tags").iter().filter_map(Loose::str).map(str::to_owned).collect();
    overview.favorite = item.get("favIndex").and_then(Loose::int).unwrap_or(0) > 0;
    if let Some(created) = item.get("createdAt").and_then(Loose::int).filter(|at| *at > 0) {
        overview.created_at = created.saturating_mul(1000);
    }
    if let Some(updated) = item.get("updatedAt").and_then(Loose::int).filter(|at| *at > 0) {
        overview.updated_at = updated.saturating_mul(1000).max(overview.created_at);
    }

    let mut details = Details {
        notes: details_doc.secret("notesPlain"),
        password: details_doc.secret("password"),
        ..Details::default()
    };
    details.password_history = details_doc
        .list("passwordHistory")
        .iter()
        .filter_map(|past| {
            Some(PastPassword {
                password: past.secret("value")?,
                replaced_at: past.get("time").and_then(Loose::int).map_or(0, |at| at.saturating_mul(1000)),
            })
        })
        .collect();

    // The sign-in form's fields: the username and password, and any others it had.
    for login_field in details_doc.list("loginFields") {
        let Some(value) = login_field.text("value") else {
            continue;
        };
        match login_field.text("designation") {
            Some("username") if details.username.is_none() => details.username = Some(SecretString::new(value)),
            Some("password") if details.password.is_none() => details.password = Some(SecretString::new(value)),
            _ => {
                let kind = match login_field.text("fieldType").or_else(|| login_field.text("type")) {
                    Some("P") => FieldKind::Hidden,
                    Some("E") => FieldKind::Email,
                    Some("U") => FieldKind::Url,
                    Some("TEL") => FieldKind::Phone,
                    Some("A") => FieldKind::Multiline,
                    _ => FieldKind::Text,
                };
                let name = login_field.text("name").or_else(|| login_field.text("designation")).unwrap_or(t("Field"));
                details.fields.push(field(name, value, kind));
            }
        }
    }

    let mut wanted = Vec::new();
    if let Some(document) = details_doc.get("documentAttributes")
        && let Some(id) = document.text("documentId")
    {
        wanted.push((id.to_owned(), document.text("fileName").unwrap_or(t("File")).to_owned()));
    }

    let mut fields = Vec::new();
    let mut ssh: Option<(Zeroizing<String>, Option<String>)> = None;
    for section in details_doc.list("sections") {
        for entry in section.list("fields") {
            let Some((kind, value)) = entry.get("value").and_then(|value| value.entries().first()) else {
                continue;
            };
            let id = entry.text("id").unwrap_or_default().to_owned();
            let title = entry.text("title").map(str::to_owned).unwrap_or_else(|| id.clone());
            let text: Option<Zeroizing<String>> = match kind.as_str() {
                "file" => {
                    if let Some(document) = value.text("documentId") {
                        wanted.push((document.to_owned(), value.text("fileName").unwrap_or(t("File")).to_owned()));
                    }
                    None
                }
                "sshKey" => {
                    if let Some(private) = value.text("privateKey").or_else(|| value.str()) {
                        let public = value.get("metadata").and_then(|meta| meta.text("publicKey")).map(str::to_owned);
                        ssh = Some((Zeroizing::new(private.to_owned()), public));
                    }
                    None
                }
                // A link to another item, which means nothing outside 1Password.
                "reference" => None,
                "email" => value.text("email_address").map(|text| Zeroizing::new(text.to_owned())).or_else(|| value.scalar()),
                "address" => {
                    let lines: Vec<&str> = ["street", "city", "state", "zip", "country"].into_iter().filter_map(|key| value.text(key)).collect();
                    // Kept whole as a field; its parts are there for an identity to take.
                    if let Some(address) = value.is_map().then_some(value) {
                        fields.push(Field {
                            id: format!("{id}#street"),
                            title: title.clone(),
                            kind: "address-street",
                            value: Zeroizing::new(address.text("street").unwrap_or_default().to_owned()),
                            used: false,
                        });
                        for key in ["city", "state", "zip", "country"] {
                            if let Some(part) = address.text(key) {
                                fields.push(Field {
                                    id: format!("{id}#{key}"),
                                    title: title.clone(),
                                    kind: "address-part",
                                    value: Zeroizing::new(part.to_owned()),
                                    used: false,
                                });
                            }
                        }
                    }
                    (!lines.is_empty()).then(|| Zeroizing::new(lines.join("\n")))
                }
                "date" => value.int().map(|seconds| Zeroizing::new(date_text(seconds))),
                "monthYear" => value.int().filter(|stamp| *stamp > 100).map(|stamp| Zeroizing::new(format!("{:02}/{}", stamp % 100, stamp / 100))),
                _ => value.scalar(),
            };
            if let Some(text) = text.filter(|text| !text.trim().is_empty()) {
                let kind = match kind.as_str() {
                    "concealed" => "concealed",
                    "totp" => "totp",
                    "email" => "email",
                    "url" => "url",
                    "phone" => "phone",
                    "date" => "date",
                    "monthYear" => "monthYear",
                    "creditCardNumber" => "creditCardNumber",
                    "address" => "address",
                    _ => "string",
                };
                fields.push(Field { id, title, kind, value: text, used: false });
            }
        }
    }

    let mut take = |ids: &[&str]| -> Option<Zeroizing<String>> {
        let found = fields.iter_mut().find(|field| !field.used && ids.contains(&field.id.as_str()))?;
        found.used = true;
        Some(Zeroizing::new(found.value.trim().to_owned()))
    };
    let secret = |text: Option<Zeroizing<String>>| text.map(|text| SecretString::new(&text));

    match category {
        "001" | "005" => overview.kind = ItemKind::Login,
        "002" => {
            overview.kind = ItemKind::Card;
            let card = Card {
                holder: secret(take(&["cardholder"])),
                number: secret(take(&["ccnum"])),
                expiry: take(&["expiry"]).map(|text| SecretString::new(&short_year(&text))),
                cvv: secret(take(&["cvv"])),
                pin: secret(take(&["pin"])),
                brand: take(&["type"]).map(|text| text.to_string()),
                ..Card::default()
            };
            overview.subtitle = card_subtitle(card.holder.as_ref(), card.number.as_ref());
            details.card = Some(card);
        }
        "003" => overview.kind = ItemKind::Note,
        "004" => {
            overview.kind = ItemKind::Identity;
            let names: Vec<Zeroizing<String>> = [&["firstname"][..], &["initial"], &["lastname"]].into_iter().filter_map(&mut take).collect();
            let full_name = Zeroizing::new(names.iter().map(|name| name.as_str()).collect::<Vec<_>>().join(" "));
            let email = take(&["email"]);
            let identity = Identity {
                full_name: (!full_name.is_empty()).then(|| SecretString::new(&full_name)),
                email: secret(email.clone()),
                phone: secret(take(&["defphone", "cellphone", "homephone", "busphone"])),
                address: secret(take(&["address#street"])),
                city: secret(take(&["address#city"])),
                postal_code: secret(take(&["address#zip"])),
                country: secret(take(&["address#country"])),
                birth_date: secret(take(&["birthdate"])),
                ..Identity::default()
            };
            if let Some(state) = take(&["address#state"]) {
                details.fields.push(field(t("State or province"), &state, FieldKind::Text));
            }
            // The address was taken apart: its whole form is not needed as well.
            if identity.address.is_some() || identity.city.is_some() {
                take(&["address"]);
            }
            overview.subtitle = email.map(|email| email.to_string()).unwrap_or_default();
            if overview.title.is_empty() {
                overview.title = full_name.to_string();
            }
            details.identity = Some(identity);
        }
        "006" => overview.kind = ItemKind::Document,
        "100" => {
            overview.kind = ItemKind::License;
            for (ids, key) in [
                (&["reg_code"][..], "license_key"),
                (&["reg_name"], "licensed_to"),
                (&["reg_email"], "email"),
                (&["product_version"], "version"),
                (&["order_number"], "order"),
                (&["expiry_date"], "expires"),
            ] {
                if let Some(value) = take(ids) {
                    details.values.insert(key.to_owned(), SecretString::new(&value));
                }
            }
            if let Some(url) = take(&["download_link", "publisher_website", "website"]) {
                overview.urls.push(url.to_string());
            }
        }
        "102" | "110" => {
            overview.kind = ItemKind::Server;
            if let Some(protocol) = take(&["database_type"]) {
                let protocol = protocol.to_lowercase();
                let known = kinds::PROTOCOLS.iter().any(|(key, _)| *key == protocol);
                details.values.insert("protocol".to_owned(), SecretString::new(if known { &protocol } else { "other" }));
            }
            for (ids, key) in [(&["hostname", "url"][..], "host"), (&["port"], "port"), (&["database"], "database")] {
                if let Some(value) = take(ids) {
                    details.values.insert(key.to_owned(), SecretString::new(&value));
                }
            }
            details.username = details.username.take().or_else(|| secret(take(&["username", "admin_console_username"])));
            details.password = details.password.take().or_else(|| secret(take(&["password", "admin_console_password"])));
        }
        "109" => {
            overview.kind = ItemKind::Wifi;
            if let Some(ssid) = take(&["network_name"]) {
                details.values.insert("ssid".to_owned(), SecretString::new(&ssid));
            }
            details.password = details.password.take().or_else(|| secret(take(&["wireless_password"])));
        }
        "112" => {
            overview.kind = ItemKind::ApiKey;
            details.username = details.username.take().or_else(|| secret(take(&["username"])));
            details.password = details.password.take().or_else(|| secret(take(&["credential"])));
            if let Some(expires) = take(&["expires"]) {
                details.values.insert("expires".to_owned(), SecretString::new(&expires));
            }
            if let Some(host) = take(&["hostname"]) {
                overview.urls.push(host.to_string());
            }
        }
        "114" => overview.kind = ItemKind::SshKey,
        _ => overview.kind = ItemKind::Other,
    }

    if let Some((private, public)) = ssh {
        if overview.kind == ItemKind::SshKey {
            details.values.insert("private_key".to_owned(), SecretString::new(&private));
            if let Some(public) = public {
                details.values.insert("public_key".to_owned(), SecretString::from_string(public));
            }
        } else {
            details.fields.push(field(t("Private key"), &private, FieldKind::MultilineHidden));
        }
    }

    // One-time password setups: the first is the item's, the rest are kept as fields.
    for entry in fields.iter_mut().filter(|field| !field.used && field.kind == "totp") {
        if details.totp.is_none()
            && let Some(totp) = totp_from(&entry.value)
        {
            details.totp = Some(totp);
            entry.used = true;
        }
    }
    // An address's parts only serve identities; the whole address is the field.
    for entry in fields.iter().filter(|field| !field.used && !field.kind.starts_with("address-")) {
        let multiline = entry.value.contains('\n');
        let kind = match entry.kind {
            "concealed" | "totp" | "creditCardNumber" if multiline => FieldKind::MultilineHidden,
            "concealed" | "totp" | "creditCardNumber" => FieldKind::Hidden,
            "email" => FieldKind::Email,
            "url" => FieldKind::Url,
            "phone" => FieldKind::Phone,
            _ if multiline => FieldKind::Multiline,
            _ => FieldKind::Text,
        };
        let name = if entry.title.is_empty() { t("Field") } else { entry.title.as_str() };
        details.fields.push(CustomField {
            name: name.to_owned(),
            value: SecretString::new(entry.value.trim()),
            kind,
        });
    }

    overview.has_totp = details.totp.is_some();
    if overview.kind == ItemKind::Login {
        if let Some(username) = &details.username {
            overview.subtitle = username.expose().to_owned();
        }
        if overview.title.is_empty() {
            overview.title = overview.urls.first().map(|url| site_name(url)).unwrap_or_default();
        }
    }
    if overview.title.trim().is_empty() {
        overview.title = t("Untitled").to_owned();
    }
    (overview, details, wanted)
}

/// `04/2031` → `04/31`, as Keycove keeps a card's expiry.
fn short_year(text: &str) -> String {
    match text.split_once('/') {
        Some((month, year)) if year.len() == 4 && year.is_ascii() => format!("{month}/{}", &year[2..]),
        _ => text.to_owned(),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::io::Write;

    pub(crate) const DATA: &str = r#"{"accounts": [{"attrs": {"name": "Dummy"}, "vaults": [{"attrs": {"name": "Private"}, "items": [
      {"uuid": "a1", "favIndex": 1, "createdAt": 1700000000, "updatedAt": 1700000500, "state": "active", "categoryUuid": "001",
       "details": {"loginFields": [{"value": "octo", "name": "username", "fieldType": "T", "designation": "username"},
                                   {"value": "dummy-pass", "name": "password", "fieldType": "P", "designation": "password"}],
                   "notesPlain": "a note",
                   "sections": [{"title": "", "fields": [{"title": "one-time password", "id": "TOTP_1", "value": {"totp": "otpauth://totp/GitHub:octo?secret=JBSWY3DPEHPK3PXP&issuer=GitHub"}},
                                                          {"title": "recovery", "id": "r1", "value": {"concealed": "dummy-recovery"}},
                                                          {"title": "attached", "id": "f1", "value": {"file": {"fileName": "keys.txt", "documentId": "doc1", "decryptedSize": 5}}}]}],
                   "passwordHistory": [{"value": "old", "time": 1600000000}]},
       "overview": {"title": "GitHub", "urls": [{"label": "", "url": "https://github.com"}], "tags": ["dev"]}},
      {"uuid": "a2", "state": "archived", "categoryUuid": "002", "createdAt": 1700000000, "updatedAt": 1700000000,
       "details": {"sections": [{"fields": [{"title": "cardholder name", "id": "cardholder", "value": {"string": "Jo Doe"}},
                                            {"title": "number", "id": "ccnum", "value": {"creditCardNumber": "4111111111111111"}},
                                            {"title": "expiry date", "id": "expiry", "value": {"monthYear": 203104}},
                                            {"title": "verification number", "id": "cvv", "value": {"concealed": "123"}}]}]},
       "overview": {"title": "Visa"}},
      {"uuid": "a3", "state": "trashed", "categoryUuid": "003", "details": {"notesPlain": "gone"}, "overview": {"title": "Old"}},
      {"uuid": "a4", "categoryUuid": "006", "details": {"documentAttributes": {"fileName": "scan.pdf", "documentId": "doc2", "decryptedSize": 4}},
       "overview": {"title": "Scan"}},
      {"uuid": "a5", "categoryUuid": "114", "details": {"sections": [{"fields": [{"title": "private key", "id": "private_key",
        "value": {"sshKey": {"privateKey": "-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\n-----END OPENSSH PRIVATE KEY-----", "metadata": {"publicKey": "ssh-ed25519 AAAA"}}}}]}]},
       "overview": {"title": "Deploy key"}},
      {"uuid": "a6", "categoryUuid": "106", "details": {"sections": [{"fields": [{"title": "number", "id": "number", "value": {"string": "X123"}},
        {"title": "expiry date", "id": "expiry_date", "value": {"date": 1924992000}}]}]}, "overview": {"title": "Passport"}}
    ]}]}]}"#;

    pub(crate) fn write_1pux(path: &std::path::Path) {
        let file = std::fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("export.attributes", options).unwrap();
        zip.write_all(br#"{"version": 3, "description": "1Password Unencrypted Export", "createdAt": 1700000000}"#).unwrap();
        zip.start_file("export.data", options).unwrap();
        zip.write_all(DATA.as_bytes()).unwrap();
        zip.start_file("files/doc1__keys.txt", options).unwrap();
        zip.write_all(b"dummy").unwrap();
        zip.start_file("files/doc2__scan.pdf", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"%PDF").unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn reads_a_1pux_export() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("export.1pux");
        write_1pux(&path);
        let bytes = std::fs::read(&path).unwrap();
        assert!(is_export(&bytes));
        let imported = read(&bytes).unwrap();
        assert_eq!(imported.format, Format::OnePassword);
        assert_eq!(imported.skipped, 1);
        assert_eq!(imported.files, 0);
        let kinds: Vec<ItemKind> = imported.items.iter().map(|(overview, _)| overview.kind).collect();
        assert_eq!(kinds, [ItemKind::Login, ItemKind::Card, ItemKind::Document, ItemKind::SshKey, ItemKind::Other]);

        let (login, details) = &imported.items[0];
        assert_eq!(login.title, "GitHub");
        assert_eq!(login.subtitle, "octo");
        assert!(login.favorite && login.has_totp);
        assert_eq!(login.tags, ["dev"]);
        assert_eq!(login.created_at, 1_700_000_000_000);
        assert_eq!(details.password.as_ref().unwrap().expose(), "dummy-pass");
        assert_eq!(details.fields.len(), 1);
        assert_eq!(details.fields[0].kind, FieldKind::Hidden);
        assert_eq!(details.password_history.len(), 1);

        let (card, details) = &imported.items[1];
        assert!(card.archived() && card.tags.is_empty());
        assert_eq!(card.subtitle, "Jo Doe · 1111");
        let card = details.card.as_ref().unwrap();
        assert_eq!(card.expiry.as_ref().unwrap().expose(), "04/31");
        assert_eq!(card.cvv.as_ref().unwrap().expose(), "123");

        let (document, _) = &imported.items[2];
        assert!(document.subtitle.contains("scan.pdf") || !document.subtitle.is_empty());

        let (_, details) = &imported.items[3];
        assert_eq!(details.value("public_key"), "ssh-ed25519 AAAA");

        let (_, details) = &imported.items[4];
        assert_eq!(details.fields.len(), 2);
        assert_eq!(details.fields[1].value.expose(), "2031-01-01");

        let files: Vec<(usize, &str, &[u8])> =
            imported.attachments.iter().map(|file| (file.item, file.name.as_str(), file.bytes.expose())).collect();
        assert_eq!(files, [(0, "keys.txt", &b"dummy"[..]), (2, "scan.pdf", &b"%PDF"[..])]);
    }

    #[test]
    fn counts_missing_files() {
        let mut bytes = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(Cursor::new(&mut bytes));
            zip.start_file("export.data", zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(DATA.as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        let imported = read(&bytes).unwrap();
        assert_eq!(imported.files, 2);
        assert!(imported.attachments.is_empty());
        assert!(!is_export(b"PK\x03\x04 not really"));
    }
}
