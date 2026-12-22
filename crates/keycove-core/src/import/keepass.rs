// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! KeePass KDBX 3.1 and 4.x via the `keepass` crate. Databases needing a key file or YubiKey
//! fail as a wrong password. The Recycle Bin is skipped; the group path becomes a tag.

use super::{Format, Imported, ImportedFile, OpenError, field, totp_from};
use crate::SecretString;
use crate::model::{CustomField, Details, FieldKind, ItemKind, Overview, PastPassword, site_name};
use crate::totp::{Algorithm, Totp};
use crate::vault::files::MAX_FILE_SIZE;
use base64::Engine;
use keepass::db::{GroupRef, fields};
use keepass::{Database, DatabaseKey};
use keycove_crypto::SecretBytes;
use keycove_i18n::{t, tr};
use zeroize::Zeroizing;

/// KDBX's signature: 0x9AA2D903 then 0xB54BFB67 (KeePass 2), little-endian.
const MAGIC: [u8; 8] = [0x03, 0xd9, 0xa2, 0x9a, 0x67, 0xfb, 0x4b, 0xb5];

pub(super) fn is_kdbx(bytes: &[u8]) -> bool {
    bytes.starts_with(&MAGIC)
}

/// KDF cost limits. The file sets its own cost and runs in full before a wrong password shows,
/// so a crafted one could exhaust memory or CPU. KeePass/KeePassXC defaults sit far below.
pub(super) const MAX_ARGON2_MEMORY: u64 = if cfg!(any(target_os = "android", target_os = "ios")) { 256 } else { 512 } * 1024 * 1024;
/// Memory times passes: 8 GB is 512 MB done 16 times, 64 MB done 128 times.
const MAX_ARGON2_WORK: u128 = 8 * 1024 * 1024 * 1024;
const MAX_ARGON2_PARALLELISM: u64 = 64;
const MAX_AES_ROUNDS: u64 = 300_000_000;

const UUID_AES_KDF: [u8; 16] = [0xc9, 0xd9, 0xf3, 0x9a, 0x62, 0x8a, 0x44, 0x60, 0xbf, 0x74, 0x0d, 0x08, 0xc1, 0x8a, 0x4f, 0xea];
const UUID_AES_KDF_KDBX3: [u8; 16] = [0x7c, 0x02, 0xbb, 0x82, 0x79, 0xa7, 0x4a, 0xc0, 0x92, 0x7d, 0x11, 0x4a, 0x00, 0x64, 0x82, 0x38];

/// KDF cost, read from the unencrypted header.
#[derive(Debug, PartialEq, Eq)]
enum Kdf {
    Aes { rounds: u64 },
    Argon2 { memory: u64, iterations: u64, parallelism: u64 },
    /// Damaged header, or one that names its cost twice.
    Unknown,
}

fn kdf_of(bytes: &[u8]) -> Kdf {
    let Some(rest) = bytes.get(MAGIC.len()..) else { return Kdf::Unknown };
    let Some((version, mut rest)) = rest.split_first_chunk::<4>() else { return Kdf::Unknown };
    let major = u32::from_le_bytes(*version) >> 16;
    // KDBX 3 sizes its header fields in 2 bytes, KDBX 4 in 4.
    let wide = major >= 4;
    let mut found = None;
    loop {
        let Some((&id, after)) = rest.split_first() else { return Kdf::Unknown };
        let (size, after) = if wide {
            let Some((size, after)) = after.split_first_chunk::<4>() else { return Kdf::Unknown };
            (u32::from_le_bytes(*size) as usize, after)
        } else {
            let Some((size, after)) = after.split_first_chunk::<2>() else { return Kdf::Unknown };
            (u16::from_le_bytes(*size) as usize, after)
        };
        let Some(data) = after.get(..size) else { return Kdf::Unknown };
        rest = &after[size..];
        match (id, wide) {
            (0, _) => return found.unwrap_or(Kdf::Unknown),
            // The reader takes the last one: a second would hide the cost checked here.
            (6, false) | (11, true) if found.is_some() => return Kdf::Unknown,
            // KDBX 3: AES-KDF's rounds.
            (6, false) => {
                found = Some(data.try_into().map_or(Kdf::Unknown, |rounds| Kdf::Aes { rounds: u64::from_le_bytes(rounds) }));
            }
            // KDBX 4: the KDF's parameters.
            (11, true) => found = Some(kdf_parameters(data)),
            _ => {}
        }
    }
}

/// KDBX 4's KDF parameters: a "variant dictionary" (version, then type, key, value entries).
fn kdf_parameters(data: &[u8]) -> Kdf {
    let mut uuid = None;
    let (mut rounds, mut memory, mut iterations, mut parallelism) = (None, None, None, None);
    let mut rest = data.get(2..).unwrap_or_default();
    while let Some((&kind, after)) = rest.split_first() {
        if kind == 0 {
            break;
        }
        let Some((key_len, after)) = after.split_first_chunk::<4>() else { return Kdf::Unknown };
        let Some(key) = after.get(..u32::from_le_bytes(*key_len) as usize) else { return Kdf::Unknown };
        let after = &after[key.len()..];
        let Some((value_len, after)) = after.split_first_chunk::<4>() else { return Kdf::Unknown };
        let Some(value) = after.get(..u32::from_le_bytes(*value_len) as usize) else { return Kdf::Unknown };
        rest = &after[value.len()..];
        let number = match value.len() {
            4 => Some(u64::from(u32::from_le_bytes(value.try_into().unwrap_or_default()))),
            8 => Some(u64::from_le_bytes(value.try_into().unwrap_or_default())),
            _ => None,
        };
        let again = match key {
            b"$UUID" => uuid.replace(value).is_some(),
            b"R" => number.is_none() || std::mem::replace(&mut rounds, number).is_some(),
            b"M" => number.is_none() || std::mem::replace(&mut memory, number).is_some(),
            b"I" => number.is_none() || std::mem::replace(&mut iterations, number).is_some(),
            b"P" => number.is_none() || std::mem::replace(&mut parallelism, number).is_some(),
            _ => false,
        };
        if again {
            return Kdf::Unknown;
        }
    }
    match uuid {
        Some(id) if id == UUID_AES_KDF || id == UUID_AES_KDF_KDBX3 => rounds.map_or(Kdf::Unknown, |rounds| Kdf::Aes { rounds }),
        // Argon2d and Argon2id.
        Some(_) => match (memory, iterations) {
            (Some(memory), Some(iterations)) => Kdf::Argon2 { memory, iterations, parallelism: parallelism.unwrap_or(1) },
            _ => Kdf::Unknown,
        },
        None => Kdf::Unknown,
    }
}

/// Runs before the password prompt, so nobody types one for a file that can't be opened.
pub(super) fn check_cost(bytes: &[u8]) -> Result<(), OpenError> {
    let too_much = match kdf_of(bytes) {
        Kdf::Aes { rounds } if rounds > MAX_AES_ROUNDS => Some(format!("AES-KDF · {rounds}")),
        Kdf::Argon2 { memory, iterations, parallelism }
            if memory > MAX_ARGON2_MEMORY
                || u128::from(memory) * u128::from(iterations) > MAX_ARGON2_WORK
                || parallelism > MAX_ARGON2_PARALLELISM =>
        {
            Some(format!("Argon2 · {} MB × {iterations} · {parallelism}", memory / (1024 * 1024)))
        }
        Kdf::Unknown => {
            return Err(OpenError::Failed(tr!("Couldn’t open the KeePass database: {reason}", reason = "KDF")));
        }
        _ => None,
    };
    match too_much {
        Some(detail) => Err(OpenError::Failed(tr!(
            "This KeePass database is set to an unlock cost too high to open safely here ({detail}). Lower it in KeePass under Database settings › Security, save, and try again.",
            detail
        ))),
        None => Ok(()),
    }
}

pub(super) fn read(bytes: &[u8], password: &[u8]) -> Result<Imported, OpenError> {
    // The library reads nested groups recursively: a big stack for a deep file.
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn_scoped(scope, || read_here(bytes, password))
            .map_err(|error| OpenError::Failed(error.to_string()))?
            .join()
            .unwrap_or_else(|_| Err(OpenError::Failed(tr!("Couldn’t open the KeePass database: {reason}", reason = "XML"))))
    })
}

fn read_here(bytes: &[u8], password: &[u8]) -> Result<Imported, OpenError> {
    let password = std::str::from_utf8(password).map_err(|_| OpenError::WrongPassword)?;
    let db = Database::parse(bytes, DatabaseKey::new().with_password(password)).map_err(|error| match error {
        keepass::db::DatabaseOpenError::Key(_) => OpenError::WrongPassword,
        // KDBX 3.1 has no key check before the payload: a wrong key shows as bad padding.
        keepass::db::DatabaseOpenError::Cryptography(_) => OpenError::WrongPassword,
        other => OpenError::Failed(tr!("Couldn’t open the KeePass database: {reason}", reason = other)),
    })?;
    let mut out = Imported {
        format: Format::Keepass,
        items: Vec::new(),
        skipped: 0,
        files: 0,
        attachments: Vec::new(),
    };
    let recycle_bin = db.recycle_bin().map(|group| group.id());
    let mut room = super::onepassword::MAX_ATTACHMENTS;
    walk(db.root(), &[], recycle_bin, 0, &mut room, &mut out);
    Ok(out)
}

/// Deeper groups are left out.
const MAX_DEPTH: usize = 100;

fn walk(
    group: GroupRef<'_>,
    path: &[String],
    recycle_bin: Option<keepass::db::GroupId>,
    depth: usize,
    room: &mut usize,
    out: &mut Imported,
) {
    if Some(group.id()) == recycle_bin {
        return;
    }
    if depth > MAX_DEPTH {
        out.skipped += group.entries().count().max(1);
        return;
    }
    let mut here = path.to_vec();
    if depth > 0 && !group.name.trim().is_empty() {
        here.push(group.name.trim().to_owned());
    }
    let mut entries: Vec<_> = group.entries().collect();
    entries.sort_by_key(|entry| entry.get_title().unwrap_or_default().to_lowercase());
    for entry in entries {
        let Some((overview, details)) = read_entry(&entry, &here) else {
            out.skipped += 1;
            continue;
        };
        let index = out.items.len();
        out.items.push((overview, details));
        let mut files: Vec<_> = entry.attachments_named().collect();
        files.sort_by(|a, b| a.0.cmp(b.0));
        for (name, attachment) in files {
            let data = attachment.data.get();
            if data.len() > MAX_FILE_SIZE.min(*room) {
                out.files += 1;
                continue;
            }
            *room -= data.len();
            out.attachments.push(ImportedFile {
                item: index,
                name: name.to_owned(),
                bytes: SecretBytes::from_slice(data),
            });
        }
    }
    let mut groups: Vec<_> = group.groups().collect();
    groups.sort_by_key(|group| group.name.to_lowercase());
    for child in groups {
        walk(child, &here, recycle_bin, depth + 1, room, out);
    }
}

/// Fields read into their own places, never kept as custom fields as well.
const CONSUMED: &[&str] = &[
    fields::TITLE,
    fields::USERNAME,
    fields::PASSWORD,
    fields::URL,
    fields::NOTES,
    fields::OTP,
    "TOTP Seed",
    "TOTP Settings",
    "TimeOtp-Secret",
    "TimeOtp-Secret-Hex",
    "TimeOtp-Secret-Base32",
    "TimeOtp-Secret-Base64",
    "TimeOtp-Length",
    "TimeOtp-Period",
    "TimeOtp-Algorithm",
];

fn read_entry(entry: &keepass::db::Entry, path: &[String]) -> Option<(Overview, Details)> {
    let text = |key: &str| entry.get(key).map(str::trim).filter(|value| !value.is_empty());
    let username = text(fields::USERNAME);
    let password = text(fields::PASSWORD);
    let notes = text(fields::NOTES);
    let mut urls: Vec<String> = text(fields::URL).map(str::to_owned).into_iter().collect();
    let mut keys: Vec<&String> = entry.fields.keys().collect();
    keys.sort();
    for key in &keys {
        if key.starts_with("KP2A_URL")
            && let Some(url) = text(key)
        {
            urls.push(url.to_owned());
        }
    }
    let totp = totp_of(entry);

    let mut details = Details {
        username: username.map(SecretString::new),
        password: password.map(SecretString::new),
        notes: notes.map(SecretString::new),
        ..Details::default()
    };
    for key in keys {
        if CONSUMED.contains(&key.as_str()) || key.starts_with("KP2A_URL") {
            continue;
        }
        let Some(value) = entry.fields.get(key.as_str()) else {
            continue;
        };
        let shown = value.get().trim();
        if shown.is_empty() {
            continue;
        }
        let multiline = shown.contains('\n');
        let kind = match (value.is_protected(), multiline) {
            (true, true) => FieldKind::MultilineHidden,
            (true, false) => FieldKind::Hidden,
            (false, true) => FieldKind::Multiline,
            (false, false) => FieldKind::Text,
        };
        details.fields.push(CustomField {
            name: key.clone(),
            value: SecretString::new(shown),
            kind,
        });
    }
    if let (None, Some(seed)) = (&totp, text("TOTP Seed").or_else(|| text(fields::OTP))) {
        // Setups Keycove can't generate (Steam) are kept as a field.
        details.fields.push(field(t("Secret key"), seed, FieldKind::Hidden));
    }

    let nothing = username.is_none() && password.is_none() && urls.is_empty() && totp.is_none();
    if nothing && notes.is_none() && details.fields.is_empty() {
        return None;
    }
    let kind = match (nothing, notes.is_some(), totp.is_some()) {
        (true, true, _) => ItemKind::Note,
        _ if username.is_none() && password.is_none() && urls.is_empty() && totp.is_some() => ItemKind::Authenticator,
        _ => ItemKind::Login,
    };
    let title = text(fields::TITLE)
        .map(str::to_owned)
        .or_else(|| urls.first().map(|url| site_name(url)).filter(|name| !name.is_empty()))
        .or_else(|| username.map(str::to_owned))
        .unwrap_or_else(|| (if kind == ItemKind::Note { t("Note") } else { t("Untitled") }).to_owned());
    let mut overview = Overview::new(kind, title);
    overview.subtitle = username.unwrap_or_default().to_owned();
    overview.urls = urls;
    overview.tags = entry.tags.iter().map(|tag| tag.trim()).filter(|tag| !tag.is_empty()).map(str::to_owned).collect();
    if !path.is_empty() {
        overview.tags.push(path.join("/"));
    }
    if let Some(created) = entry.times.creation {
        overview.created_at = created.and_utc().timestamp_millis();
    }
    if let Some(updated) = entry.times.last_modification {
        overview.updated_at = updated.and_utc().timestamp_millis().max(overview.created_at);
    }
    overview.has_totp = totp.is_some();
    details.totp = totp;

    // Earlier passwords, from the entry's history (newest first), without repeats.
    if let Some(history) = &entry.history {
        let mut seen: Vec<Zeroizing<String>> = password.map(|password| Zeroizing::new(password.to_owned())).into_iter().collect();
        let mut past: Vec<PastPassword> = Vec::new();
        for version in history.get_entries() {
            let Some(old) = version.get(fields::PASSWORD).map(str::trim).filter(|old| !old.is_empty()) else {
                continue;
            };
            if seen.iter().any(|known| known.as_str() == old) {
                continue;
            }
            seen.push(Zeroizing::new(old.to_owned()));
            past.push(PastPassword {
                password: SecretString::new(old),
                replaced_at: version.times.last_modification.map_or(0, |at| at.and_utc().timestamp_millis()),
            });
        }
        past.sort_by_key(|entry| std::cmp::Reverse(entry.replaced_at));
        details.password_history = past;
    }
    Some((overview, details))
}

/// From `otp`, `TimeOtp-Secret-*` (KeePass 2.47+) or KeePassXC's old `TOTP Seed`.
fn totp_of(entry: &keepass::db::Entry) -> Option<Totp> {
    let text = |key: &str| entry.get(key).map(str::trim).filter(|value| !value.is_empty());
    if let Some(totp) = text(fields::OTP).and_then(totp_from) {
        return Some(totp);
    }
    // KeePass 2.47 and later.
    let secret = if let Some(base32) = text("TimeOtp-Secret-Base32") {
        Some(Zeroizing::new(base32.to_owned()))
    } else {
        let raw: Option<Zeroizing<Vec<u8>>> = if let Some(hex) = text("TimeOtp-Secret-Hex") {
            let hex: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
            (hex.is_ascii() && hex.len().is_multiple_of(2))
                .then(|| (0..hex.len()).step_by(2).map(|at| u8::from_str_radix(&hex[at..at + 2], 16).ok()).collect::<Option<Vec<u8>>>())
                .flatten()
                .map(Zeroizing::new)
        } else if let Some(encoded) = text("TimeOtp-Secret-Base64") {
            base64::engine::general_purpose::STANDARD.decode(encoded).ok().map(Zeroizing::new)
        } else {
            text("TimeOtp-Secret").map(|utf8| Zeroizing::new(utf8.as_bytes().to_vec()))
        };
        raw.map(|raw| Zeroizing::new(super::kaspersky_vault::base32(&raw)))
    };
    if let Some(secret) = secret {
        let mut totp = Totp::from_secret(&secret).ok()?;
        if let Some(digits) = text("TimeOtp-Length").and_then(|digits| digits.parse::<u8>().ok()).filter(|digits| (6..=10).contains(digits)) {
            totp.digits = digits;
        }
        if let Some(period) = text("TimeOtp-Period").and_then(|period| period.parse::<u32>().ok()).filter(|period| (1..=3600).contains(period)) {
            totp.period = period;
        }
        totp.algorithm = match text("TimeOtp-Algorithm").unwrap_or_default().to_ascii_uppercase().as_str() {
            "HMAC-SHA-256" => Algorithm::Sha256,
            "HMAC-SHA-512" => Algorithm::Sha512,
            _ => Algorithm::Sha1,
        };
        return Some(totp);
    }
    // KeePassXC before 2.6: `TOTP Seed`, and `TOTP Settings` as `period;digits`.
    let mut totp = text("TOTP Seed").and_then(totp_from)?;
    if let Some((period, digits)) = text("TOTP Settings").and_then(|settings| settings.split_once(';')) {
        // `S` (Steam) codes are letters, which Keycove doesn't make.
        if digits.trim() == "S" {
            return None;
        }
        if let Ok(period) = period.trim().parse::<u32>()
            && (1..=3600).contains(&period)
        {
            totp.period = period;
        }
        if let Ok(digits) = digits.trim().parse::<u8>()
            && (6..=10).contains(&digits)
        {
            totp.digits = digits;
        }
    }
    Some(totp)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use keepass::db::Value;

    pub(crate) const PASSWORD: &str = "dummy-keepass-password";

    /// A KDBX 4 header with only these KDF parameters.
    fn kdbx4_header(entries: &[(u8, &[u8], Vec<u8>)]) -> Vec<u8> {
        let mut dict = 0x0100u16.to_le_bytes().to_vec();
        for (kind, key, value) in entries {
            dict.push(*kind);
            dict.extend_from_slice(&(key.len() as u32).to_le_bytes());
            dict.extend_from_slice(key);
            dict.extend_from_slice(&(value.len() as u32).to_le_bytes());
            dict.extend_from_slice(value);
        }
        dict.push(0);
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&0x0004_0001u32.to_le_bytes());
        out.push(11);
        out.extend_from_slice(&(dict.len() as u32).to_le_bytes());
        out.extend_from_slice(&dict);
        out.push(0);
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&[0x0d, 0x0a, 0x0d, 0x0a]);
        out
    }

    fn argon2(memory: u64, iterations: u64) -> Vec<u8> {
        let argon2d = [0xef, 0x63, 0x6d, 0xdf, 0x8c, 0x29, 0x44, 0x4b, 0x91, 0xf7, 0xa9, 0xa4, 0x03, 0xe3, 0x0a, 0x0c];
        kdbx4_header(&[
            (0x42, b"$UUID", argon2d.to_vec()),
            (0x05, b"M", memory.to_le_bytes().to_vec()),
            (0x05, b"I", iterations.to_le_bytes().to_vec()),
            (0x04, b"P", 2u32.to_le_bytes().to_vec()),
        ])
    }

    #[test]
    fn reads_the_kdf_cost_from_the_header() {
        assert_eq!(kdf_of(&argon2(64 << 20, 10)), Kdf::Argon2 { memory: 64 << 20, iterations: 10, parallelism: 2 });
        assert_eq!(kdf_of(&write_kdbx3(PASSWORD, "<KeePassFile/>")), Kdf::Aes { rounds: 1000 });
        let aes = kdbx4_header(&[(0x42, b"$UUID", UUID_AES_KDF.to_vec()), (0x05, b"R", 6_000_000u64.to_le_bytes().to_vec())]);
        assert_eq!(kdf_of(&aes), Kdf::Aes { rounds: 6_000_000 });
        assert!(matches!(kdf_of(&write_kdbx()), Kdf::Argon2 { .. }));
        assert_eq!(kdf_of(&MAGIC), Kdf::Unknown);
    }

    #[test]
    fn refuses_a_database_too_costly_to_open() {
        assert!(check_cost(&write_kdbx()).is_ok());
        assert!(check_cost(&argon2(64 << 20, 100)).is_ok());
        assert!(check_cost(&argon2(1 << 30, 1)).is_err());
        assert!(check_cost(&argon2(256 << 20, 64)).is_err());
        assert!(check_cost(&argon2(1 << 20, u64::MAX)).is_err());
        let aes = kdbx4_header(&[(0x42, b"$UUID", UUID_AES_KDF.to_vec()), (0x05, b"R", u64::MAX.to_le_bytes().to_vec())]);
        assert!(check_cost(&aes).is_err());
        // Refused before any password is asked.
        let bytes = SecretBytes::from_slice(&argon2(4 << 30, 1));
        assert!(matches!(super::super::read_bytes(&bytes, None), Err(OpenError::Failed(_))));
    }

    /// A small KDBX 4 database written by the `keepass` crate.
    pub(crate) fn write_kdbx() -> Vec<u8> {
        let mut db = Database::new();
        let mut root = db.root_mut();
        root.add_entry().edit(|entry| {
            entry.set_unprotected(fields::TITLE, "GitHub");
            entry.set_unprotected(fields::USERNAME, "octo");
            entry.set_protected(fields::PASSWORD, "dummy-pass");
            entry.set_unprotected(fields::URL, "https://github.com");
            entry.set_unprotected(fields::NOTES, "a note");
            entry.set_protected(fields::OTP, "otpauth://totp/GitHub:octo?secret=JBSWY3DPEHPK3PXP&issuer=GitHub");
            entry.set_protected("Recovery", "dummy-recovery");
            entry.set_unprotected("Plain", "shown");
            entry.set_unprotected("KP2A_URL_1", "https://gist.github.com");
            entry.add_attachment("keys.txt", Value::protected(b"dummy".to_vec()));
        });
        root.add_group().edit(|group| group.name = "Banking".into()).add_entry().edit(|entry| {
            entry.set_unprotected(fields::TITLE, "Bank");
            entry.set_unprotected(fields::USERNAME, "me");
            entry.set_protected(fields::PASSWORD, "dummy-bank");
            entry.set_protected("TimeOtp-Secret-Base32", "JBSWY3DPEHPK3PXP");
            entry.set_unprotected("TimeOtp-Algorithm", "HMAC-SHA-256");
        });
        root.add_entry().edit(|entry| {
            entry.set_unprotected(fields::TITLE, "Wi-Fi");
            entry.set_unprotected(fields::NOTES, "dummy wifi note");
        });
        root.add_entry();
        let bin = root.add_group().edit(|group| group.name = "Recycle Bin".into()).id();
        db.meta.recyclebin_uuid = Some(bin.uuid());
        db.group_mut(bin).unwrap().add_entry().edit(|entry| {
            entry.set_unprotected(fields::TITLE, "Deleted");
            entry.set_protected(fields::PASSWORD, "gone");
        });
        let mut out = Vec::new();
        db.save(&mut out, DatabaseKey::new().with_password(PASSWORD)).unwrap();
        out
    }

    #[test]
    fn reads_a_kdbx4_database() {
        let bytes = write_kdbx();
        assert!(is_kdbx(&bytes));
        assert!(matches!(read(&bytes, b"wrong"), Err(OpenError::WrongPassword)));
        let imported = read(&bytes, PASSWORD.as_bytes()).unwrap();
        assert_eq!(imported.format, Format::Keepass);
        assert_eq!(imported.skipped, 1);
        let titles: Vec<&str> = imported.items.iter().map(|(overview, _)| overview.title.as_str()).collect();
        assert_eq!(titles, ["GitHub", "Wi-Fi", "Bank"]);

        let (github, details) = &imported.items[0];
        assert_eq!(github.urls, ["https://github.com", "https://gist.github.com"]);
        assert!(github.has_totp);
        assert_eq!(details.password.as_ref().unwrap().expose(), "dummy-pass");
        let names: Vec<(&str, FieldKind)> = details.fields.iter().map(|field| (field.name.as_str(), field.kind)).collect();
        assert_eq!(names, [("Plain", FieldKind::Text), ("Recovery", FieldKind::Hidden)]);

        let (note, _) = &imported.items[1];
        assert_eq!(note.kind, ItemKind::Note);

        let (bank, details) = &imported.items[2];
        assert_eq!(bank.tags, ["Banking"]);
        assert_eq!(details.totp.as_ref().unwrap().algorithm, Algorithm::Sha256);

        assert_eq!(imported.attachments.len(), 1);
        assert_eq!(imported.attachments[0].item, 0);
        assert_eq!(imported.attachments[0].bytes.expose(), b"dummy");
    }

    /// Hand-written KDBX 3.1 (AES-KDF, AES-256-CBC, hashed blocks): files the crate didn't write.
    pub(crate) fn write_kdbx3(password: &str, xml: &str) -> Vec<u8> {
        use aes::cipher::{BlockEncrypt, BlockEncryptMut, KeyInit, KeyIvInit, block_padding::Pkcs7, generic_array::GenericArray};
        use sha2::{Digest, Sha256};
        let (master_seed, transform_seed, iv, stream_key, start) = ([1u8; 32], [2u8; 32], [3u8; 16], [4u8; 32], [5u8; 32]);
        let rounds: u64 = 1000;
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&0x0003_0001u32.to_le_bytes());
        let mut header = |id: u8, data: &[u8]| {
            out.push(id);
            out.extend_from_slice(&(data.len() as u16).to_le_bytes());
            out.extend_from_slice(data);
        };
        let aes_uuid = [0x31, 0xc1, 0xf2, 0xe6, 0xbf, 0x71, 0x43, 0x50, 0xbe, 0x58, 0x05, 0x21, 0x6a, 0xfc, 0x5a, 0xff];
        header(2, &aes_uuid);
        header(3, &0u32.to_le_bytes());
        header(4, &master_seed);
        header(5, &transform_seed);
        header(6, &rounds.to_le_bytes());
        header(7, &iv);
        header(8, &stream_key);
        header(9, &start);
        header(10, &2u32.to_le_bytes());
        header(0, &[0x0d, 0x0a, 0x0d, 0x0a]);

        // Composite key: SHA-256 of the SHA-256 of the password; then AES-KDF.
        let mut key: [u8; 32] = Sha256::digest(Sha256::digest(password.as_bytes())).into();
        let cipher = aes::Aes256::new(GenericArray::from_slice(&transform_seed));
        for _ in 0..rounds {
            for half in key.as_chunks_mut::<16>().0 {
                cipher.encrypt_block(GenericArray::from_mut_slice(&mut half[..]));
            }
        }
        let transformed = Sha256::digest(key);
        let mut master = Sha256::new();
        master.update(master_seed);
        master.update(transformed);
        let master_key = master.finalize();

        let mut payload = start.to_vec();
        payload.extend_from_slice(&0u32.to_le_bytes());
        payload.extend_from_slice(&Sha256::digest(xml.as_bytes()));
        payload.extend_from_slice(&(xml.len() as u32).to_le_bytes());
        payload.extend_from_slice(xml.as_bytes());
        payload.extend_from_slice(&1u32.to_le_bytes());
        payload.extend_from_slice(&[0u8; 32]);
        payload.extend_from_slice(&0u32.to_le_bytes());
        let len = payload.len();
        payload.resize(len + 16, 0);
        let sealed = cbc::Encryptor::<aes::Aes256>::new_from_slices(&master_key, &iv)
            .unwrap()
            .encrypt_padded_mut::<Pkcs7>(&mut payload, len)
            .unwrap()
            .to_vec();
        out.extend_from_slice(&sealed);
        out
    }

    #[test]
    fn reads_a_kdbx3_database() {
        let xml = r#"<?xml version="1.0" encoding="utf-8" standalone="yes"?>
<KeePassFile><Meta><Generator>Keycove test</Generator><RecycleBinEnabled>True</RecycleBinEnabled><RecycleBinUUID>AAAAAAAAAAAAAAAAAAAAAg==</RecycleBinUUID></Meta>
<Root><Group><UUID>AAAAAAAAAAAAAAAAAAAAAQ==</UUID><Name>Database</Name>
<Entry><UUID>AAAAAAAAAAAAAAAAAAAAEA==</UUID>
<String><Key>Title</Key><Value>Mail</Value></String>
<String><Key>UserName</Key><Value>me@example.com</Value></String>
<String><Key>Password</Key><Value>dummy-mail</Value></String>
<String><Key>URL</Key><Value>https://mail.example.com</Value></String>
<String><Key>TOTP Seed</Key><Value>JBSWY3DPEHPK3PXP</Value></String>
<String><Key>TOTP Settings</Key><Value>60;8</Value></String>
</Entry>
<Group><UUID>AAAAAAAAAAAAAAAAAAAAAg==</UUID><Name>Recycle Bin</Name>
<Entry><UUID>AAAAAAAAAAAAAAAAAAAAEQ==</UUID><String><Key>Title</Key><Value>Old</Value></String><String><Key>Password</Key><Value>x</Value></String></Entry>
</Group></Group></Root></KeePassFile>"#;
        let bytes = write_kdbx3("dummy-v3", xml);
        assert!(is_kdbx(&bytes));
        assert!(matches!(read(&bytes, b"nope"), Err(OpenError::WrongPassword)));
        let imported = read(&bytes, b"dummy-v3").unwrap();
        assert_eq!(imported.items.len(), 1);
        let (mail, details) = &imported.items[0];
        assert_eq!(mail.title, "Mail");
        assert_eq!(mail.subtitle, "me@example.com");
        let totp = details.totp.as_ref().unwrap();
        assert_eq!((totp.period, totp.digits), (60, 8));
        assert!(details.fields.is_empty());
    }

    #[test]
    fn knows_the_signature() {
        assert!(!is_kdbx(b"\x03\xd9\xa2\x9a\x65\xfb\x4b\xb5")); // KeePass 1.x
        assert!(!is_kdbx(b"SQLite format 3\0"));
    }
}
