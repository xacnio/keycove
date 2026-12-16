//! Kaspersky Password Manager vault backups (`kpm_vault.edb`), opened with the Kaspersky main
//! password. Unlike Kaspersky's text export, the backup also holds authenticator (TOTP) secrets,
//! passkeys, cards, addresses and password history.
//!
//! The backup is a SQLite database. One table per kind of record (`Login`, `WebAccount`,
//! `TOTP`, `Passkey`…); every text value of a record is encrypted on its own. In
//! Kaspersky Password Manager 26.0:
//!
//! * key = PBKDF2-HMAC-SHA256(UTF-8 main password, `CryptoInfo.salt`, `CryptoInfo.rounds`, 32 bytes)
//!   (a few close variants are tried too, and the one whose HMAC
//!   opens a real value of the backup wins, see [`unlock`])
//! * key check: `CryptoInfo.magic` = AES-256-CBC(key, IV = first 16 bytes of `CryptoInfo.iv`,
//!   PKCS#7) of the text `{ DE1706E5 - 97E3 - 47D1 - 848D - B097056D57C2 }` followed by the key
//! * a value: base64 of IV (16) ‖ HMAC-SHA256(key, ciphertext) (32) ‖ AES-256-CBC(key, IV,
//!   PKCS#7) ciphertext; the plaintext is UTF-8. An empty column is an unset value.
//! * `EntityMetadataBase` says, per record, whether it is deleted and which columns are
//!   encrypted (`propertiesMetadata[].fields[isEncrypted]`), and when each one last changed.
//!
//! Each failure names its step, never a value: opening the file, the password check, decrypting
//! a value (with its table and column), or the layout of the file.

use super::{Format, Imported};
use crate::SecretString;
use crate::apps::{AppLink, Platform};
use crate::model::{Card, CustomField, Details, FieldKind, Identity, ItemKind, Overview, PastPassword, site_name};
use crate::totp::{Algorithm, Totp};
use aes::Aes256;
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockDecryptMut, KeyIvInit};
use hmac::{Hmac, KeyInit, Mac};
use keycove_crypto::SecretBytes;
use keycove_i18n::{t, tr};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use sha1::Sha1;
use sha2::{Sha256, Sha512};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use zeroize::{Zeroize, Zeroizing};

/// What the backup file is called by Kaspersky: `kpm_vault.edb`.
pub const EXTENSION: &str = "edb";

/// The text the key check holds before the key itself.
const KEY_CHECK_PREFIX: &[u8] = b"{ DE1706E5 - 97E3 - 47D1 - 848D - B097056D57C2 }";
const KEY_LEN: usize = 32;
const IV_LEN: usize = 16;
const TAG_LEN: usize = 32;
const BLOCK: usize = 16;
/// Kaspersky uses 1 500 to 600 000; anything far beyond is not a backup this code understands.
const MAX_ROUNDS: i64 = 10_000_000;
const NO_LINK: &str = "00000000-0000-0000-0000-000000000000";

/// Why a value could not be decrypted. Never carries the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldError {
    /// The column is not base64.
    Base64,
    /// Too short, or not IV ‖ HMAC ‖ whole AES blocks (another cipher mode, such as AES-GCM).
    Layout,
    /// The HMAC does not match: the value was changed, or it uses another key.
    Hmac,
    /// The HMAC matched but the padding did not.
    Padding,
    /// The plaintext is not UTF-8 text.
    Text,
}

#[derive(Debug)]
pub enum Error {
    /// Not a SQLite file, or one without Kaspersky's tables.
    NotAVault,
    /// The file could not be opened or read.
    Unreadable(String),
    /// A Kaspersky vault laid out in a way this importer does not know.
    Unsupported(String),
    /// Step 1, the password check: no key made from the main password opens the backup.
    /// `tried` keys were made (encodings and hashes), and the key check's padding opened
    /// with `opened` of them: a hint for the developer, never about the password itself.
    WrongPassword { tried: usize, opened: usize },
    /// Step 2, decrypting values: some values did not decrypt with the checked key. The first
    /// failure's table and column, and how many failed in all.
    Field {
        table: String,
        column: String,
        reason: FieldError,
        failed: usize,
    },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAVault => f.write_str(t("This isn’t a Kaspersky Password Manager vault backup.")),
            Self::Unreadable(reason) => f.write_str(&tr!("Couldn’t open the Kaspersky backup: {reason}", reason)),
            Self::Unsupported(what) => {
                f.write_str(&tr!("This Kaspersky backup uses a layout Keycove doesn’t know yet ({what}).", what))
            }
            Self::WrongPassword { tried, opened } => {
                let text = tr!("Wrong Kaspersky main password (step 1: password check, {opened}/{tried}).", opened, tried);
                f.write_str(&text)
            }
            Self::Field {
                table,
                column,
                reason,
                failed,
            } => {
                let reason = match reason {
                    FieldError::Base64 => t("not base64"),
                    FieldError::Layout => t("unknown cipher layout"),
                    FieldError::Hmac => t("integrity check failed"),
                    FieldError::Padding => t("bad padding"),
                    FieldError::Text => t("not UTF-8 text"),
                };
                let text = tr!("The password was right, but {failed} {failed|value|values} couldn’t be decrypted (step 2: values). First: {table}.{column}, {reason}.", failed, table, column, reason);
                f.write_str(&text)
            }
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::Unreadable(error.to_string())
    }
}

/// Whether the file is a Kaspersky vault backup: a SQLite database with its key check and
/// record tables. Reads nothing encrypted.
pub fn is_vault(path: &Path) -> bool {
    let mut header = [0u8; 16];
    let read = std::fs::File::open(path).and_then(|mut file| std::io::Read::read_exact(&mut file, &mut header));
    if read.is_err() || &header != b"SQLite format 3\0" {
        return false;
    }
    open(path).is_ok_and(|conn| has_table(&conn, "CryptoInfo") && has_table(&conn, "EntityMetadataBase"))
}

/// Reads the backup at `path` with the Kaspersky main password (UTF-8). The file is opened
/// read-only and never changed.
pub fn read(path: &Path, password: &[u8]) -> Result<Imported, Error> {
    let conn = open(path).map_err(|_| Error::NotAVault)?;
    if !has_table(&conn, "CryptoInfo") || !has_table(&conn, "EntityMetadataBase") {
        return Err(Error::NotAVault);
    }
    if has_table(&conn, "EntityCryptoInfo") {
        return Err(Error::Unsupported("EntityCryptoInfo".to_owned()));
    }
    let info = crypto_info(&conn)?;
    let key = unlock(&conn, password, &info)?;

    let mut reader = Reader {
        key: &key,
        meta: metadata(&conn)?,
        first_failure: None,
        failures: 0,
    };
    let tables = Tables::load(&conn)?;
    let imported = build(&mut reader, &tables);
    if let Some((table, column, reason)) = reader.first_failure.take() {
        return Err(Error::Field {
            table,
            column,
            reason,
            failed: reader.failures,
        });
    }
    Ok(imported)
}

// ---------------------------------------------------------------------------------------------
// Crypto

struct CryptoInfo {
    salt: Vec<u8>,
    /// The salt as stored, base64 text: one of the variants [`unlock`] tries.
    salt_text: String,
    rounds: u32,
    iv: Vec<u8>,
    magic: Vec<u8>,
}

fn crypto_info(conn: &Connection) -> Result<CryptoInfo, Error> {
    let mut statement = conn.prepare("SELECT salt, rounds, iv, magic FROM CryptoInfo")?;
    let mut rows = statement.query([])?;
    let row = rows
        .next()?
        .ok_or_else(|| Error::Unsupported("CryptoInfo is empty".to_owned()))?;
    let text = |index: usize, name: &str| -> Result<Vec<u8>, Error> {
        let value: String = row
            .get(index)
            .map_err(|_| Error::Unsupported(format!("CryptoInfo.{name} is not text")))?;
        STANDARD
            .decode(value.trim())
            .map_err(|_| Error::Unsupported(format!("CryptoInfo.{name} is not base64")))
    };
    let salt = text(0, "salt")?;
    let salt_text: String = row.get::<_, String>(0).map(|text| text.trim().to_owned()).unwrap_or_default();
    let rounds: i64 = row
        .get(1)
        .map_err(|_| Error::Unsupported("CryptoInfo.rounds is not a number".to_owned()))?;
    let iv = text(2, "iv")?;
    let magic = text(3, "magic")?;
    if rows.next()?.is_some() {
        return Err(Error::Unsupported("more than one CryptoInfo".to_owned()));
    }
    if salt.is_empty() {
        return Err(Error::Unsupported("empty salt".to_owned()));
    }
    if !(1..=MAX_ROUNDS).contains(&rounds) {
        return Err(Error::Unsupported(format!("{rounds} rounds")));
    }
    if iv.len() < IV_LEN {
        return Err(Error::Unsupported(format!("{}-byte IV", iv.len())));
    }
    if magic.is_empty() || magic.len() % BLOCK != 0 {
        return Err(Error::Unsupported(format!("{}-byte key check", magic.len())));
    }
    Ok(CryptoInfo {
        salt,
        salt_text,
        rounds: rounds as u32,
        iv,
        magic,
    })
}

/// PBKDF2-HMAC-SHA256 with a 32-byte output (one block), as Windows' `BCryptDeriveKeyPBKDF2`.
fn derive_key(password: &[u8], salt: &[u8], rounds: u32) -> Zeroizing<[u8; KEY_LEN]> {
    pbkdf2::<Hmac<Sha256>>(password, salt, rounds)
}

/// PBKDF2 with any HMAC, 32 bytes out (more than one block for SHA-1).
fn pbkdf2<M: Mac + KeyInit + Clone>(password: &[u8], salt: &[u8], rounds: u32) -> Zeroizing<[u8; KEY_LEN]> {
    let prf = <M as KeyInit>::new_from_slice(password).expect("HMAC takes any key length");
    let mut out = Zeroizing::new([0u8; KEY_LEN]);
    let mut filled = 0;
    let mut index = 1u32;
    while filled < KEY_LEN {
        let mut first = prf.clone();
        first.update(salt);
        first.update(&index.to_be_bytes());
        let mut block = Zeroizing::new(first.finalize().into_bytes().to_vec());
        let mut sum = block.clone();
        for _ in 1..rounds {
            let mut next = prf.clone();
            next.update(&block);
            block.copy_from_slice(&next.finalize().into_bytes());
            for (byte, mixed) in sum.iter_mut().zip(block.iter()) {
                *byte ^= mixed;
            }
        }
        let take = (KEY_LEN - filled).min(sum.len());
        out[filled..filled + take].copy_from_slice(&sum[..take]);
        filled += take;
        index += 1;
    }
    out
}

/// AES-256-CBC with PKCS#7. Windows takes the first 16 bytes of a longer IV, as Kaspersky's
/// 32-byte `CryptoInfo.iv`.
fn cbc_decrypt(key: &[u8; KEY_LEN], iv: &[u8], data: &[u8]) -> Option<SecretBytes> {
    if iv.len() < IV_LEN || data.is_empty() || data.len() % BLOCK != 0 {
        return None;
    }
    let mut buffer = SecretBytes::from_slice(data);
    let decryptor = cbc::Decryptor::<Aes256>::new_from_slices(key, &iv[..IV_LEN]).ok()?;
    let len = decryptor.decrypt_padded_mut::<Pkcs7>(buffer.expose_mut()).ok()?.len();
    Some(SecretBytes::from_slice(&buffer.expose()[..len]))
}

/// Finds the key that opens the backup.
///
/// PBKDF2-HMAC-SHA256 over the UTF-8 password and the decoded salt, giving the
/// key that encrypts every value. Close
/// variants are tried as well: the password as UTF-16LE (what .NET holds), the salt as its
/// base64 text, SHA-1 and SHA-512, and a value key carried inside the key check (`magic` ends
/// with 32 key bytes). A key is right when it opens the HMAC of a real value of this backup,
/// which random keys never do; a backup without any value falls back to the key check alone.
fn unlock(conn: &Connection, password: &[u8], info: &CryptoInfo) -> Result<Zeroizing<[u8; KEY_LEN]>, Error> {
    let sample = sample_value(conn);
    let utf16: Option<Zeroizing<Vec<u8>>> = std::str::from_utf8(password)
        .ok()
        .map(|text| Zeroizing::new(text.encode_utf16().flat_map(u16::to_le_bytes).collect()));
    let mut passwords: Vec<&[u8]> = vec![password];
    if let Some(utf16) = &utf16 {
        passwords.push(utf16);
    }
    let salts: [&[u8]; 2] = [&info.salt, info.salt_text.as_bytes()];
    type Derive = fn(&[u8], &[u8], u32) -> Zeroizing<[u8; KEY_LEN]>;
    let hashes: [Derive; 3] = [pbkdf2::<Hmac<Sha256>>, pbkdf2::<Hmac<Sha1>>, pbkdf2::<Hmac<Sha512>>];

    let (mut tried, mut opened) = (0, 0);
    for derive in hashes {
        for salt in salts {
            for password in &passwords {
                tried += 1;
                let key = derive(password, salt, info.rounds);
                let check = cbc_decrypt(&key, &info.iv, &info.magic);
                let mut candidates = vec![key.clone()];
                if let Some(plain) = &check {
                    opened += 1;
                    let plain = plain.expose();
                    if plain.len() >= KEY_LEN {
                        let mut carried = Zeroizing::new([0u8; KEY_LEN]);
                        carried.copy_from_slice(&plain[plain.len() - KEY_LEN..]);
                        candidates.push(carried);
                    }
                }
                match &sample {
                    Some(sample) => {
                        if let Some(found) = candidates.into_iter().find(|candidate| hmac_matches(candidate, sample)) {
                            return Ok(found);
                        }
                    }
                    // Nothing to test a key on: trust a key check that ends with the key.
                    None => {
                        if check.is_some_and(|plain| plain.expose().ends_with(&key[..])) {
                            return Ok(key);
                        }
                    }
                }
            }
        }
    }
    Err(Error::WrongPassword { tried, opened })
}

/// One encrypted value of the backup to test keys on, from the tables every backup has.
fn sample_value(conn: &Connection) -> Option<String> {
    const COLUMNS: [(&str, &str); 6] = [
        ("Login", "m_password"),
        ("Login", "m_login"),
        ("WebAccount", "m_name"),
        ("SecureMemo", "m_name"),
        ("TOTP", "m_name"),
        ("BankCard", "m_name"),
    ];
    COLUMNS.iter().filter(|(table, _)| has_table(conn, table)).find_map(|(table, column)| {
        let query = format!("SELECT \"{column}\" FROM \"{table}\" WHERE \"{column}\" <> '' LIMIT 1");
        conn.query_row(&query, [], |row| row.get::<_, String>(0)).ok()
    })
}

/// Whether `key` opens the HMAC of a value (IV ‖ HMAC ‖ ciphertext), without decrypting it.
fn hmac_matches(key: &[u8; KEY_LEN], encoded: &str) -> bool {
    let Ok(raw) = STANDARD.decode(encoded.trim()) else {
        return false;
    };
    if raw.len() < IV_LEN + TAG_LEN + BLOCK {
        return false;
    }
    let (tag, ciphertext) = raw[IV_LEN..].split_at(TAG_LEN);
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC takes any key length");
    mac.update(ciphertext);
    mac.verify_slice(tag).is_ok()
}

/// Opens one value: IV ‖ HMAC-SHA256(ciphertext) ‖ AES-256-CBC ciphertext, base64.
fn open_value(key: &[u8; KEY_LEN], encoded: &str) -> Result<SecretBytes, FieldError> {
    let raw = Zeroizing::new(STANDARD.decode(encoded.trim()).map_err(|_| FieldError::Base64)?);
    if raw.len() < IV_LEN + TAG_LEN + BLOCK || (raw.len() - IV_LEN - TAG_LEN) % BLOCK != 0 {
        return Err(FieldError::Layout);
    }
    let (iv, rest) = raw.split_at(IV_LEN);
    let (tag, ciphertext) = rest.split_at(TAG_LEN);
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC takes any key length");
    mac.update(ciphertext);
    mac.verify_slice(tag).map_err(|_| FieldError::Hmac)?;
    cbc_decrypt(key, iv, ciphertext).ok_or(FieldError::Padding)
}

// ---------------------------------------------------------------------------------------------
// Tables

fn open(path: &Path) -> rusqlite::Result<Connection> {
    // `immutable=1`: no lock, journal or WAL files are made next to the backup.
    let uri = url::Url::from_file_path(path)
        .map(|url| format!("{url}?mode=ro&immutable=1"))
        .unwrap_or_else(|()| path.to_string_lossy().into_owned());
    Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
}

fn has_table(conn: &Connection, name: &str) -> bool {
    conn.query_row("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1", [name], |_| Ok(()))
        .is_ok()
}

enum Cell {
    Text(String),
    Int(i64),
}

struct Row {
    id: String,
    cells: HashMap<String, Cell>,
}

impl Row {
    fn int(&self, column: &str) -> Option<i64> {
        match self.cells.get(column)? {
            Cell::Int(value) => Some(*value),
            Cell::Text(text) => text.trim().parse().ok(),
        }
    }

    /// A link to another record: its id, or `None` for the empty link.
    fn link(&self, column: &str) -> Option<&str> {
        match self.cells.get(column)? {
            Cell::Text(text) => Some(text.trim()).filter(|id| !id.is_empty() && *id != NO_LINK),
            Cell::Int(_) => None,
        }
    }
}

impl Drop for Row {
    fn drop(&mut self) {
        for cell in self.cells.values_mut() {
            if let Cell::Text(text) = cell {
                text.zeroize();
            }
        }
    }
}

fn rows(conn: &Connection, table: &str) -> Result<Vec<Row>, Error> {
    if !has_table(conn, table) {
        return Ok(Vec::new());
    }
    let mut statement = conn.prepare(&format!("SELECT * FROM \"{table}\""))?;
    let names: Vec<String> = statement.column_names().into_iter().map(str::to_owned).collect();
    let Some(id_column) = names.iter().position(|name| name == "id") else {
        return Err(Error::Unsupported(format!("{table} has no id")));
    };
    let mut out = Vec::new();
    let mut query = statement.query([])?;
    while let Some(row) = query.next()? {
        let mut cells = HashMap::new();
        for (index, name) in names.iter().enumerate() {
            let cell = match row.get_ref(index)? {
                ValueRef::Text(bytes) | ValueRef::Blob(bytes) => Cell::Text(String::from_utf8_lossy(bytes).into_owned()),
                ValueRef::Integer(value) => Cell::Int(value),
                ValueRef::Real(value) => Cell::Int(value as i64),
                ValueRef::Null => continue,
            };
            cells.insert(name.clone(), cell);
        }
        let id = match cells.get(&names[id_column]) {
            Some(Cell::Text(id)) => id.trim().to_owned(),
            _ => continue,
        };
        out.push(Row { id, cells });
    }
    Ok(out)
}

/// What `EntityMetadataBase` knows of a record.
#[derive(Default)]
struct Meta {
    deleted: bool,
    /// Columns stored as they are, not encrypted (icons, links).
    plain: HashSet<String>,
    /// The earliest and latest change of any of its values, ms since the Unix epoch.
    first_change: Option<i64>,
    last_change: Option<i64>,
}

fn metadata(conn: &Connection) -> Result<HashMap<String, Meta>, Error> {
    let mut statement = conn.prepare("SELECT id, propertiesMetadata, isDeleted FROM EntityMetadataBase")?;
    let mut query = statement.query([])?;
    let mut out = HashMap::new();
    while let Some(row) = query.next()? {
        let id: String = row.get(0)?;
        let properties: Option<String> = row.get(1).ok();
        let deleted: Option<i64> = row.get(2).ok();
        let mut meta = Meta {
            deleted: deleted.unwrap_or(0) != 0,
            ..Meta::default()
        };
        let parsed: Option<serde_json::Value> = properties.as_deref().and_then(|text| serde_json::from_str(text).ok());
        for property in parsed.as_ref().and_then(serde_json::Value::as_array).into_iter().flatten() {
            let Some(name) = property.get("name").and_then(serde_json::Value::as_str) else {
                continue;
            };
            for field in property.get("fields").and_then(serde_json::Value::as_array).into_iter().flatten() {
                let blob = field.get("data").and_then(|data| data.get("blob"));
                match field.get("name").and_then(serde_json::Value::as_str) {
                    Some("isEncrypted") if blob.and_then(serde_json::Value::as_bool) == Some(false) => {
                        meta.plain.insert(name.to_owned());
                    }
                    Some("dateModified") => {
                        if let Some(ms) = blob.and_then(serde_json::Value::as_i64).filter(|ms| *ms > 0) {
                            meta.first_change = Some(meta.first_change.map_or(ms, |first| first.min(ms)));
                            meta.last_change = Some(meta.last_change.map_or(ms, |last| last.max(ms)));
                        }
                    }
                    _ => {}
                }
            }
        }
        out.insert(id.trim().to_owned(), meta);
    }
    Ok(out)
}

struct Tables {
    web: Vec<Row>,
    app: Vec<Row>,
    simple: Vec<Row>,
    logins: Vec<Row>,
    totp: Vec<Row>,
    passkeys: Vec<Row>,
    cards: Vec<Row>,
    memos: Vec<Row>,
    addresses: Vec<Row>,
    files: usize,
}

impl Tables {
    fn load(conn: &Connection) -> Result<Self, Error> {
        let count = |table: &str| -> usize {
            if has_table(conn, table) {
                conn.query_row(&format!("SELECT count(*) FROM \"{table}\""), [], |row| row.get::<_, i64>(0))
                    .map_or(0, |count| count as usize)
            } else {
                0
            }
        };
        Ok(Self {
            web: rows(conn, "WebAccount")?,
            app: rows(conn, "AppAccount")?,
            simple: rows(conn, "SimpleAccount")?,
            logins: rows(conn, "Login")?,
            totp: rows(conn, "TOTP")?,
            passkeys: rows(conn, "Passkey")?,
            cards: rows(conn, "BankCard")?,
            memos: rows(conn, "SecureMemo")?,
            addresses: rows(conn, "Address")?,
            files: count("GenericFile") + count("Image"),
        })
    }
}

/// Decrypts values, remembering the first failure instead of stopping at it.
struct Reader<'a> {
    key: &'a [u8; KEY_LEN],
    meta: HashMap<String, Meta>,
    first_failure: Option<(String, String, FieldError)>,
    failures: usize,
}

impl Reader<'_> {
    fn deleted(&self, row: &Row) -> bool {
        self.meta.get(&row.id).is_some_and(|meta| meta.deleted)
    }

    fn fail(&mut self, table: &str, column: &str, reason: FieldError) {
        self.failures += 1;
        if self.first_failure.is_none() {
            self.first_failure = Some((table.to_owned(), column.to_owned(), reason));
        }
    }

    /// A value as bytes: decrypted when the record's metadata says it is encrypted (or has no
    /// metadata), as stored otherwise. `None` when unset.
    fn bytes(&mut self, table: &str, row: &Row, column: &str) -> Option<SecretBytes> {
        match row.cells.get(column)? {
            Cell::Text(text) if text.trim().is_empty() => None,
            Cell::Text(text) => {
                let plain = self.meta.get(&row.id).is_some_and(|meta| meta.plain.contains(column));
                if plain {
                    return Some(SecretBytes::from_slice(text.as_bytes()));
                }
                match open_value(self.key, text) {
                    Ok(bytes) => Some(bytes),
                    Err(reason) => {
                        self.fail(table, column, reason);
                        None
                    }
                }
            }
            Cell::Int(value) => Some(SecretBytes::from_slice(value.to_string().as_bytes())),
        }
    }

    /// A text value, trimmed; `None` when unset or empty.
    fn secret(&mut self, table: &str, row: &Row, column: &str) -> Option<SecretString> {
        let bytes = self.bytes(table, row, column)?;
        let Ok(text) = bytes.expose_str() else {
            self.fail(table, column, FieldError::Text);
            return None;
        };
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| SecretString::new(trimmed))
    }

    /// A text value for the overview (titles, addresses), which is kept as plain `String`.
    fn text(&mut self, table: &str, row: &Row, column: &str) -> Option<String> {
        self.secret(table, row, column).map(|text| text.expose().to_owned())
    }

    fn times(&self, ids: &[&str]) -> (Option<i64>, Option<i64>) {
        let metas = ids.iter().filter_map(|id| self.meta.get(*id));
        let (mut first, mut last) = (None::<i64>, None::<i64>);
        for meta in metas {
            if let Some(ms) = meta.first_change {
                first = Some(first.map_or(ms, |at| at.min(ms)));
            }
            if let Some(ms) = meta.last_change {
                last = Some(last.map_or(ms, |at| at.max(ms)));
            }
        }
        (first, last)
    }
}

// ---------------------------------------------------------------------------------------------
// Items

#[derive(Clone, Copy, PartialEq, Eq)]
enum AccountKind {
    Web,
    App,
    Simple,
}

struct Account {
    id: String,
    title: Option<String>,
    url: Option<String>,
    comment: Option<SecretString>,
    icon: Option<String>,
    favorite: bool,
    app: Option<AppLink>,
}

fn build(reader: &mut Reader, tables: &Tables) -> Imported {
    let mut items: Vec<(Overview, Details)> = Vec::new();
    let mut skipped = 0;

    let mut accounts: HashMap<String, Account> = HashMap::new();
    for (table, kind, rows) in [
        ("WebAccount", AccountKind::Web, &tables.web),
        ("AppAccount", AccountKind::App, &tables.app),
        ("SimpleAccount", AccountKind::Simple, &tables.simple),
    ] {
        for row in live(reader, rows) {
            let account = account(reader, table, kind, row);
            accounts.insert(row.id.clone(), account);
        }
    }

    // Logins, under their site or program.
    let mut login_items: HashMap<String, usize> = HashMap::new();
    let mut logins_of: HashMap<String, Vec<usize>> = HashMap::new();
    for row in live(reader, &tables.logins) {
        let account = row.link("m_account").and_then(|id| accounts.get(id));
        let item = login(reader, row, account);
        let index = items.len();
        items.push(item);
        login_items.insert(row.id.clone(), index);
        if let Some(account) = account {
            logins_of.entry(account.id.clone()).or_default().push(index);
        }
    }
    // Sites and programs with no login under them still carry an address and a comment.
    let mut lone: Vec<&Account> = accounts.values().filter(|account| !logins_of.contains_key(&account.id)).collect();
    lone.sort_by(|a, b| a.id.cmp(&b.id));
    for account in lone {
        if account.url.is_none() && account.comment.is_none() && account.app.is_none() {
            skipped += 1;
            continue;
        }
        let title = account_title(account, None);
        let mut overview = Overview::new(ItemKind::Login, title);
        let mut details = Details::default();
        dress(reader, &mut overview, account, &[&account.id]);
        details.notes = account.comment.as_ref().map(SecretString::try_clone);
        items.push((overview, details));
    }

    for row in live(reader, &tables.totp) {
        let (totp, mut extra) = authenticator(reader, row);
        let comment = reader.secret("TOTP", row, "m_comment");
        // Onto its login when Kaspersky linked one and that login has no code yet.
        let target = row.link("m_account").and_then(|id| {
            login_items
                .get(id)
                .copied()
                .or_else(|| logins_of.get(id).and_then(|logins| logins.first().copied()))
        });
        if let Some(index) = target
            && totp.is_some()
            && items[index].1.totp.is_none()
        {
            let (overview, details) = &mut items[index];
            overview.has_totp = true;
            details.totp = totp;
            if let Some(comment) = comment {
                append_note(details, comment.expose());
            }
            continue;
        }
        let name = reader.text("TOTP", row, "m_name");
        let title = name
            .or_else(|| totp.as_ref().and_then(|totp| totp.issuer.clone()))
            .or_else(|| totp.as_ref().and_then(|totp| totp.account.clone()))
            .unwrap_or_else(|| t("Authenticator").to_owned());
        let mut overview = Overview::new(ItemKind::Authenticator, title);
        overview.subtitle = totp.as_ref().and_then(|totp| totp.account.clone()).unwrap_or_default();
        overview.has_totp = totp.is_some();
        overview.favorite = row.int("m_isFavorite").unwrap_or(0) != 0;
        stamp(reader, &mut overview, &[&row.id]);
        let mut details = Details {
            totp,
            notes: comment,
            ..Details::default()
        };
        details.fields.append(&mut extra);
        items.push((overview, details));
    }

    for row in live(reader, &tables.passkeys) {
        items.push(passkey(reader, row));
    }
    for row in live(reader, &tables.cards) {
        items.push(card(reader, row));
    }
    for row in live(reader, &tables.memos) {
        let title = reader.text("SecureMemo", row, "m_name").unwrap_or_else(|| t("Note").to_owned());
        let mut overview = Overview::new(ItemKind::Note, title);
        overview.favorite = row.int("m_isFavorite").unwrap_or(0) != 0;
        stamp(reader, &mut overview, &[&row.id]);
        let details = Details {
            notes: reader.secret("SecureMemo", row, "m_content"),
            ..Details::default()
        };
        items.push((overview, details));
    }
    for row in live(reader, &tables.addresses) {
        items.push(address(reader, row));
    }

    Imported {
        format: Format::KasperskyVault,
        items,
        skipped,
        files: tables.files,
    }
}

/// The rows Kaspersky hasn't marked deleted.
fn live<'a>(reader: &Reader, rows: &'a [Row]) -> Vec<&'a Row> {
    rows.iter().filter(|row| !reader.deleted(row)).collect()
}

fn account(reader: &mut Reader, table: &str, kind: AccountKind, row: &Row) -> Account {
    let title = reader.text(table, row, "m_name");
    let url = (kind == AccountKind::Web).then(|| reader.text(table, row, "m_url")).flatten();
    let comment = (kind != AccountKind::Simple).then(|| reader.secret(table, row, "m_comment")).flatten();
    let icon = (kind == AccountKind::Web).then(|| png_icon(reader, table, row)).flatten();
    let app = (kind == AccountKind::App).then(|| app_link(reader, row, title.as_deref())).flatten();
    Account {
        id: row.id.clone(),
        title,
        url,
        comment,
        icon,
        favorite: row.int("m_isFavorite").unwrap_or(0) != 0,
        app,
    }
}

/// The site's icon when it is a PNG, as Keycove keeps icons. Other formats are left out.
fn png_icon(reader: &mut Reader, table: &str, row: &Row) -> Option<String> {
    // Only icons stored as they are: an icon is never worth failing the import over.
    if !reader.meta.get(&row.id).is_some_and(|meta| meta.plain.contains("m_icon")) {
        return None;
    }
    let stored = reader.bytes(table, row, "m_icon")?;
    let text = stored.expose_str().ok()?.trim();
    let bytes = STANDARD.decode(text).ok()?;
    bytes.starts_with(b"\x89PNG\r\n\x1a\n").then(|| text.to_owned())
}

fn app_link(reader: &mut Reader, row: &Row, name: Option<&str>) -> Option<AppLink> {
    let path = reader.text("AppAccount", row, "m_path")?;
    let os = reader.text("AppAccount", row, "m_osType").unwrap_or_default().to_lowercase();
    let platform = if os.contains("android") {
        Platform::Android
    } else if os.contains("ios") || os.contains("iphone") {
        Platform::Ios
    } else if os.contains("mac") || os.contains("osx") {
        Platform::Macos
    } else if os.contains("linux") {
        Platform::Linux
    } else {
        Platform::Windows
    };
    let id = match platform {
        Platform::Windows | Platform::Linux | Platform::Macos => {
            path.rsplit(['\\', '/']).next().unwrap_or(&path).trim().to_owned()
        }
        _ => path.trim().to_owned(),
    };
    (!id.is_empty()).then(|| AppLink {
        platform,
        id,
        title: String::new(),
        name: name.unwrap_or_default().to_owned(),
    })
}

fn account_title(account: &Account, username: Option<&str>) -> String {
    account
        .title
        .clone()
        .or_else(|| account.url.as_deref().map(site_name).filter(|name| !name.is_empty()))
        .or_else(|| account.app.as_ref().map(|app| app.display().to_owned()).filter(|name| !name.is_empty()))
        .or_else(|| username.map(str::to_owned))
        .unwrap_or_else(|| t("Untitled").to_owned())
}

/// The site or program's address, icon, app and favourite mark on an item.
fn dress(reader: &Reader, overview: &mut Overview, account: &Account, ids: &[&str]) {
    if let Some(url) = &account.url {
        overview.urls = vec![url.clone()];
    }
    if let Some(app) = &account.app {
        overview.apps = vec![app.clone()];
    }
    if let Some(icon) = &account.icon {
        overview.set_icon(Some(icon));
    }
    overview.favorite |= account.favorite;
    stamp(reader, overview, ids);
}

fn stamp(reader: &Reader, overview: &mut Overview, ids: &[&str]) {
    let (first, last) = reader.times(ids);
    if let Some(first) = first {
        overview.created_at = first;
    }
    if let Some(last) = last {
        overview.updated_at = last.max(overview.created_at);
    }
}

fn append_note(details: &mut Details, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    let joined = match details.notes.take() {
        Some(notes) => Zeroizing::new(format!("{}\n\n{text}", notes.expose())),
        None => Zeroizing::new(text.to_owned()),
    };
    details.notes = Some(SecretString::new(&joined));
}

fn login(reader: &mut Reader, row: &Row, account: Option<&Account>) -> (Overview, Details) {
    let username = reader.secret("Login", row, "m_login");
    let password = reader.secret("Login", row, "m_password");
    let label = reader.text("Login", row, "m_name");
    let comment = reader.secret("Login", row, "m_comment");
    let history = reader.secret("Login", row, "m_jsonHistory");

    let username_text = username.as_ref().map(|name| name.expose().to_owned());
    let mut title = match account {
        Some(account) => account_title(account, username_text.as_deref()),
        None => label
            .clone()
            .or_else(|| username_text.clone())
            .unwrap_or_else(|| t("Untitled").to_owned()),
    };
    if account.is_some()
        && let Some(label) = label.filter(|label| *label != title)
    {
        title = format!("{title} ({label})");
    }

    let mut overview = Overview::new(ItemKind::Login, title);
    let mut details = Details::default();
    match account {
        Some(account) => {
            dress(reader, &mut overview, account, &[&row.id, &account.id]);
            if let Some(comment) = &account.comment {
                append_note(&mut details, comment.expose());
            }
        }
        None => stamp(reader, &mut overview, &[&row.id]),
    }
    if let Some(comment) = comment {
        append_note(&mut details, comment.expose());
    }
    if let Some(name) = username_text {
        overview.subtitle = name;
    }
    details.username = username;
    details.password = password;
    if let Some(history) = history {
        match password_history(history.expose()) {
            Some(past) => details.password_history = past,
            None => details.fields.push(CustomField {
                name: t("Password history (Kaspersky)").to_owned(),
                value: history,
                kind: FieldKind::MultilineHidden,
            }),
        }
    }
    (overview, details)
}

/// Kaspersky keeps a login's old passwords as JSON. Its exact shape was not visible, so any
/// list of objects with a password-like text and an optional time is read; `None` when nothing
/// like that is there, so the caller keeps the JSON itself.
fn password_history(json: &str) -> Option<Vec<PastPassword>> {
    let value: Zeroizing<String> = Zeroizing::new(json.to_owned());
    let parsed: serde_json::Value = serde_json::from_str(&value).ok()?;
    let mut entries = Vec::new();
    collect_history(&parsed, &mut entries);
    if entries.is_empty() {
        return None;
    }
    entries.sort_by_key(|entry: &PastPassword| std::cmp::Reverse(entry.replaced_at));
    Some(entries)
}

fn collect_history(value: &serde_json::Value, out: &mut Vec<PastPassword>) {
    match value {
        serde_json::Value::Array(list) => list.iter().for_each(|item| collect_history(item, out)),
        serde_json::Value::Object(map) => {
            let password = map
                .iter()
                .find(|(key, value)| {
                    let key = key.to_lowercase();
                    value.is_string() && (key.contains("password") || key.contains("value") || key == "pwd")
                })
                .and_then(|(_, value)| value.as_str());
            if let Some(password) = password.filter(|password| !password.is_empty()) {
                let replaced_at = map
                    .iter()
                    .filter(|(key, _)| {
                        let key = key.to_lowercase();
                        key.contains("date") || key.contains("time") || key == "dt"
                    })
                    .find_map(|(_, value)| value.as_i64().or_else(|| value.as_str().and_then(|text| text.parse().ok())))
                    .map(to_unix_ms)
                    .unwrap_or(0);
                out.push(PastPassword {
                    password: SecretString::new(password),
                    replaced_at,
                });
            } else {
                map.values().for_each(|value| collect_history(value, out));
            }
        }
        _ => {}
    }
}

/// Seconds, milliseconds or Windows FILETIME (100 ns since 1601) to ms since the Unix epoch.
fn to_unix_ms(value: i64) -> i64 {
    const FILETIME_UNIX: i64 = 116_444_736_000_000_000;
    match value {
        v if v > 100_000_000_000_000_000 => (v - FILETIME_UNIX) / 10_000,
        v if v > 100_000_000_000 => v,
        v if v > 0 => v * 1000,
        _ => 0,
    }
}

fn authenticator(reader: &mut Reader, row: &Row) -> (Option<Totp>, Vec<CustomField>) {
    let issuer = reader.text("TOTP", row, "m_issuer");
    let account = reader.text("TOTP", row, "m_accountName");
    let algorithm = match reader.text("TOTP", row, "m_hashAlgorithm").map(|text| text.to_ascii_uppercase()) {
        // Kaspersky's own numbers: SHA1 = 0, SHA256 = 1, SHA512 = 2.
        Some(text) if text == "1" || text.contains("256") => Algorithm::Sha256,
        Some(text) if text == "2" || text.contains("512") => Algorithm::Sha512,
        _ => Algorithm::Sha1,
    };
    let digits = reader
        .text("TOTP", row, "m_digits")
        .and_then(|text| text.trim().parse::<u8>().ok())
        .filter(|digits| (6..=10).contains(digits))
        .unwrap_or(6);
    let period = reader
        .text("TOTP", row, "m_periodInSeconds")
        .and_then(|text| text.trim().parse::<u32>().ok())
        .filter(|period| (1..=3600).contains(period))
        .unwrap_or(30);
    let Some(secret) = reader.bytes("TOTP", row, "m_secretKey") else {
        return (None, Vec::new());
    };
    let totp = totp_secret(&secret).map(|mut totp| {
        totp.algorithm = algorithm;
        totp.digits = digits;
        totp.period = period;
        totp.issuer = issuer.filter(|issuer| !issuer.is_empty()).or(totp.issuer);
        totp.account = account.filter(|account| !account.is_empty()).or(totp.account);
        totp
    });
    match totp {
        Some(totp) => (Some(totp), Vec::new()),
        // Kept as it was, so nothing is lost when the secret is in a form not recognised here.
        None => (
            None,
            vec![CustomField {
                name: t("Secret key").to_owned(),
                value: SecretString::from_string(readable(&secret)),
                kind: FieldKind::Hidden,
            }],
        ),
    }
}

/// The secret as Kaspersky stored it: base32 text, an `otpauth://` link, or the raw key bytes.
fn totp_secret(secret: &SecretBytes) -> Option<Totp> {
    if let Ok(text) = secret.expose_str() {
        let text = text.trim();
        if text.starts_with("otpauth://") {
            return Totp::from_uri(text).ok();
        }
        if let Ok(totp) = Totp::from_secret(text) {
            return Some(totp);
        }
    }
    let encoded = Zeroizing::new(base32(secret.expose()));
    Totp::from_secret(&encoded).ok()
}

/// RFC 4648 base32 without padding.
fn base32(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut out = String::with_capacity(bytes.len().div_ceil(5) * 8);
    let mut buffer: u64 = 0;
    let mut bits = 0;
    for &byte in bytes {
        buffer = (buffer << 8) | u64::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[((buffer >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(ALPHABET[((buffer << (5 - bits)) & 31) as usize] as char);
    }
    buffer.zeroize();
    out
}

/// Text as it is; bytes that are not text as base64url.
fn readable(bytes: &SecretBytes) -> String {
    match bytes.expose_str() {
        Ok(text) if !text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) => text.trim().to_owned(),
        _ => URL_SAFE_NO_PAD.encode(bytes.expose()),
    }
}

fn passkey(reader: &mut Reader, row: &Row) -> (Overview, Details) {
    let table = "Passkey";
    let rp_id = reader.text(table, row, "m_rpId");
    let user_name = reader.text(table, row, "m_userName");
    let display_name = reader.text(table, row, "m_displayName");
    let title = reader
        .text(table, row, "m_name")
        .or_else(|| rp_id.clone())
        .unwrap_or_else(|| "Passkey".to_owned());
    let mut overview = Overview::new(ItemKind::Passkey, title);
    if let Some(rp_id) = &rp_id {
        overview.urls = vec![format!("https://{}", rp_id.trim_start_matches("https://"))];
    }
    overview.subtitle = user_name.clone().or_else(|| display_name.clone()).unwrap_or_default();
    overview.favorite = row.int("m_isFavorite").unwrap_or(0) != 0;
    stamp(reader, &mut overview, &[&row.id]);

    let mut details = Details {
        notes: reader.secret(table, row, "m_comment"),
        ..Details::default()
    };
    let mut push = |name: &str, value: Option<String>, kind: FieldKind| {
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            details.fields.push(CustomField {
                name: name.to_owned(),
                value: SecretString::from_string(value),
                kind,
            });
        }
    };
    push(t("Relying party"), rp_id, FieldKind::Text);
    push(t("Username"), user_name, FieldKind::Text);
    push(t("Display name"), display_name, FieldKind::Text);
    let raw = |reader: &mut Reader, column: &str| reader.bytes(table, row, column).map(|bytes| readable(&bytes));
    push(t("Credential ID"), raw(reader, "m_credentialId"), FieldKind::Text);
    push(t("User handle"), raw(reader, "m_userHandle"), FieldKind::Hidden);
    push(t("Private key"), raw(reader, "m_privateKey"), FieldKind::MultilineHidden);
    push(t("Algorithm (COSE)"), reader.text(table, row, "m_coseAlgorithmIdentifier"), FieldKind::Text);
    push(t("Credential type"), reader.text(table, row, "m_publicKeyCredentialType"), FieldKind::Text);
    push(t("Signature counter"), reader.text(table, row, "m_signatureCounter"), FieldKind::Text);
    if let Some(user) = details.fields.iter().find(|field| field.name == t("Username")) {
        details.username = Some(user.value.try_clone());
    }
    (overview, details)
}

fn card(reader: &mut Reader, row: &Row) -> (Overview, Details) {
    let table = "BankCard";
    let holder = reader.secret(table, row, "m_cardHolderName");
    let number = reader.secret(table, row, "m_cardNumber");
    let title = reader
        .text(table, row, "m_name")
        .or_else(|| reader.text(table, row, "m_issuingBank"))
        .unwrap_or_else(|| t("Card").to_owned());
    let mut overview = Overview::new(ItemKind::Card, title);
    let digits: String = number
        .as_ref()
        .map(|number| number.expose().chars().filter(char::is_ascii_digit).collect())
        .unwrap_or_default();
    let last4 = &digits[digits.len().saturating_sub(4)..];
    overview.subtitle = match (&holder, last4.is_empty()) {
        (Some(holder), false) => format!("{} · {last4}", holder.expose()),
        (Some(holder), true) => holder.expose().to_owned(),
        (None, false) => format!("•••• {last4}"),
        (None, true) => String::new(),
    };
    overview.favorite = row.int("m_isFavorite").unwrap_or(0) != 0;
    stamp(reader, &mut overview, &[&row.id]);

    let card = Card {
        holder,
        number,
        expiry: reader.secret(table, row, "m_expDate"),
        cvv: reader.secret(table, row, "m_validationCode"),
        pin: reader.secret(table, row, "m_pin"),
        ..Card::default()
    };
    let mut details = Details {
        card: Some(card),
        notes: reader.secret(table, row, "m_comment"),
        ..Details::default()
    };
    for (column, name, kind) in [
        ("m_cardType", t("Card type"), FieldKind::Text),
        ("m_issuingBank", t("Issuing bank"), FieldKind::Text),
        ("m_validFrom", t("Valid from"), FieldKind::Text),
        ("m_customerServicePhone", t("Customer service phone"), FieldKind::Phone),
        ("m_internationalServicePhone", t("International service phone"), FieldKind::Phone),
    ] {
        if let Some(value) = reader.secret(table, row, column) {
            details.fields.push(CustomField {
                name: name.to_owned(),
                value,
                kind,
            });
        }
    }
    (overview, details)
}

fn address(reader: &mut Reader, row: &Row) -> (Overview, Details) {
    let table = "Address";
    let names: Vec<String> = ["m_firstName", "m_middleName", "m_lastName"]
        .into_iter()
        .filter_map(|column| reader.text(table, row, column))
        .collect();
    let full_name = Zeroizing::new(names.join(" "));
    let email = reader.secret(table, row, "m_eMail").or_else(|| reader.secret(table, row, "m_defaultEMail"));
    let phone = reader
        .secret(table, row, "m_contactPhone")
        .or_else(|| reader.secret(table, row, "m_defaultContactPhone"));
    let title = reader
        .text(table, row, "m_name")
        .or_else(|| (!full_name.is_empty()).then(|| full_name.to_string()))
        .unwrap_or_else(|| t("Untitled").to_owned());
    let mut overview = Overview::new(ItemKind::Identity, title);
    overview.subtitle = email.as_ref().map(|email| email.expose().to_owned()).unwrap_or_default();
    overview.favorite = row.int("m_isFavorite").unwrap_or(0) != 0;
    stamp(reader, &mut overview, &[&row.id]);
    let identity = Identity {
        full_name: (!full_name.is_empty()).then(|| SecretString::new(&full_name)),
        email,
        phone,
        address: reader.secret(table, row, "m_address"),
        city: reader.secret(table, row, "m_city"),
        postal_code: reader.secret(table, row, "m_zip"),
        country: reader.secret(table, row, "m_country"),
        ..Identity::default()
    };
    let mut details = Details {
        identity: Some(identity),
        ..Details::default()
    };
    for (column, name) in [("m_state", t("State or province")), ("m_countryCode", t("Country code"))] {
        if let Some(value) = reader.secret(table, row, column) {
            details.fields.push(CustomField {
                name: name.to_owned(),
                value,
                kind: FieldKind::Text,
            });
        }
    }
    (overview, details)
}

// ---------------------------------------------------------------------------------------------
// Tests: a writer that follows the same reading of the format, so these prove the reader and
// writer agree with each other and with published test vectors, not that Kaspersky agrees.

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use cbc::cipher::BlockEncryptMut;

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap()).collect()
    }

    #[test]
    fn pbkdf2_matches_the_published_vectors() {
        // RFC 7914 §11 and the widely used PBKDF2-HMAC-SHA256 vectors.
        assert_eq!(&derive_key(b"password", b"salt", 1)[..], hex("120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b"));
        assert_eq!(&derive_key(b"password", b"salt", 2)[..], hex("ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43"));
        assert_eq!(&derive_key(b"password", b"salt", 4096)[..], hex("c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a"));
    }

    #[test]
    fn aes_cbc_matches_nist() {
        // NIST SP 800-38A F.2.6 (CBC-AES256.Decrypt), first block, without padding.
        let key: [u8; 32] = hex("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4").try_into().unwrap();
        let iv = hex("000102030405060708090a0b0c0d0e0f");
        let mut block = hex("f58c4c04d6e5f1ba779eabfb5f7bfbd6");
        let plain = cbc::Decryptor::<Aes256>::new_from_slices(&key, &iv)
            .unwrap()
            .decrypt_padded_mut::<cbc::cipher::block_padding::NoPadding>(&mut block)
            .unwrap()
            .to_vec();
        assert_eq!(plain, hex("6bc1bee22e409f96e93d7e117393172a"));
    }

    pub(crate) struct Writer {
        pub key: [u8; 32],
        counter: u8,
    }

    impl Writer {
        fn iv(&mut self) -> [u8; 16] {
            self.counter = self.counter.wrapping_add(1);
            [self.counter; 16]
        }

        pub fn cbc(key: &[u8; 32], iv: &[u8], plain: &[u8]) -> Vec<u8> {
            let mut buffer = plain.to_vec();
            buffer.resize(plain.len() + BLOCK, 0);
            let len = cbc::Encryptor::<Aes256>::new_from_slices(key, &iv[..16])
                .unwrap()
                .encrypt_padded_mut::<Pkcs7>(&mut buffer, plain.len())
                .unwrap()
                .len();
            buffer.truncate(len);
            buffer
        }

        pub fn seal(&mut self, plain: &[u8]) -> String {
            if plain.is_empty() {
                return String::new();
            }
            let iv = self.iv();
            let ciphertext = Self::cbc(&self.key, &iv, plain);
            let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(&self.key).unwrap();
            mac.update(&ciphertext);
            let mut out = iv.to_vec();
            out.extend_from_slice(&mac.finalize().into_bytes());
            out.extend_from_slice(&ciphertext);
            STANDARD.encode(out)
        }
    }

    /// Writes a small backup laid out like Kaspersky's, with `password`.
    pub(crate) fn write_vault(path: &Path, password: &str) {
        let salt = [7u8; 16];
        let rounds = 1500;
        let key = derive_key(password.as_bytes(), &salt, rounds);
        let mut writer = Writer { key: *key, counter: 0 };
        let check_iv = [9u8; 32];
        let mut check = KEY_CHECK_PREFIX.to_vec();
        check.extend_from_slice(&writer.key);
        let magic = Writer::cbc(&writer.key, &check_iv, &check);

        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "CREATE TABLE fields_metadata(entity_type_id TEXT, name TEXT, type INTEGER);
             CREATE TABLE CryptoInfo(id TEXT PRIMARY KEY, salt TEXT, rounds INTEGER, iv TEXT, magic TEXT);
             CREATE TABLE EntityMetadataBase(id TEXT PRIMARY KEY, propertiesMetadata TEXT, version INTEGER, isDeprecated INTEGER, hasDataContent INTEGER, isLicensed INTEGER, isDeleted INTEGER, isActive INTEGER, isSynchronized INTEGER, isSynchronizedType INTEGER);
             CREATE TABLE WebAccount(id TEXT PRIMARY KEY, m_guid TEXT, m_parentGroupGuid TEXT, m_defaultLogin TEXT, m_name TEXT, m_comment TEXT, m_icon TEXT, m_url TEXT, m_urlApplyType TEXT, m_isGeneratedName INTEGER, m_isAutoactivation INTEGER, m_isFavorite INTEGER);
             CREATE TABLE AppAccount(id TEXT PRIMARY KEY, m_guid TEXT, m_parentGroupGuid TEXT, m_defaultLogin TEXT, m_name TEXT, m_comment TEXT, m_icon TEXT, m_path TEXT, m_windowId TEXT, m_hardwareId TEXT, m_deviceName TEXT, m_osType TEXT, m_pathApplyType INTEGER, m_isGeneratedName INTEGER, m_isAutoactivation INTEGER, m_isFavorite INTEGER);
             CREATE TABLE SimpleAccount(id TEXT PRIMARY KEY, m_guid TEXT, m_parentGroupGuid TEXT, m_name TEXT, m_isGeneratedName INTEGER, m_isFavorite INTEGER);
             CREATE TABLE Login(id TEXT PRIMARY KEY, m_guid TEXT, m_account TEXT, m_name TEXT, m_login TEXT, m_password TEXT, m_comment TEXT, m_isChecking TEXT, m_passwordCreationDate TEXT, m_jsonHistory TEXT, m_compromiseDate TEXT, m_isNewCompromise TEXT, m_exprationDate INTEGER);
             CREATE TABLE TOTP(id TEXT PRIMARY KEY, m_guid TEXT, m_parentGroupGuid TEXT, m_account TEXT, m_name TEXT, m_accountName TEXT, m_issuer TEXT, m_creationDate TEXT, m_hashAlgorithm TEXT, m_secretKey TEXT, m_digits TEXT, m_comment TEXT, m_periodInSeconds TEXT, m_isGeneratedName INTEGER, m_isFavorite INTEGER);
             CREATE TABLE Passkey(id TEXT PRIMARY KEY, m_guid TEXT, m_parentGroupGuid TEXT, m_linkedLogin TEXT, m_name TEXT, m_rpId TEXT, m_userName TEXT, m_displayName TEXT, m_creationDate TEXT, m_lastUsedDate TEXT, m_icon TEXT, m_comment TEXT, m_publicKeyCredentialType TEXT, m_credentialId TEXT, m_privateKey TEXT, m_userHandle TEXT, m_signatureCounter TEXT, m_coseAlgorithmIdentifier TEXT, m_isGeneratedName INTEGER, m_isFavorite INTEGER);
             CREATE TABLE BankCard(id TEXT PRIMARY KEY, m_guid TEXT, m_parentGroupGuid TEXT, m_name TEXT, m_cardType TEXT, m_cardNumber TEXT, m_expDate TEXT, m_validationCode TEXT, m_pin TEXT, m_cardHolderName TEXT, m_issuingBank TEXT, m_validFrom TEXT, m_customerServicePhone TEXT, m_internationalServicePhone TEXT, m_colour TEXT, m_comment TEXT, m_isGeneratedName INTEGER, m_isDefault INTEGER, m_isFavorite INTEGER);
             CREATE TABLE SecureMemo(id TEXT PRIMARY KEY, m_guid TEXT, m_parentGroupGuid TEXT, m_name TEXT, m_content TEXT, m_isGeneratedName INTEGER, m_isFavorite INTEGER);
             CREATE TABLE Address(id TEXT PRIMARY KEY, m_guid TEXT, m_parentGroupGuid TEXT, m_name TEXT, m_firstName TEXT, m_lastName TEXT, m_middleName TEXT, m_state TEXT, m_city TEXT, m_country TEXT, m_zip TEXT, m_address TEXT, m_countryCode TEXT, m_contactPhone TEXT, m_defaultContactPhone TEXT, m_eMail TEXT, m_defaultEMail TEXT, m_isGeneratedName INTEGER, m_isDefault INTEGER, m_isFavorite INTEGER);
             CREATE TABLE GenericFile(id TEXT PRIMARY KEY, m_guid TEXT, m_name TEXT);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO CryptoInfo VALUES ('11111111-1111-1111-1111-111111111111', ?1, ?2, ?3, ?4)",
            rusqlite::params![STANDARD.encode(salt), rounds, STANDARD.encode(check_iv), STANDARD.encode(magic)],
        )
        .unwrap();

        let meta = |conn: &Connection, id: &str, plain: &[&str], deleted: bool, modified: i64| {
            let mut properties: Vec<serde_json::Value> = plain
                .iter()
                .map(|name| {
                    serde_json::json!({"name": name, "fields": [
                        {"name": "isEncrypted", "data": {"type": 2, "blob": false}},
                        {"name": "dateModified", "data": {"type": 1, "blob": modified}}]})
                })
                .collect();
            properties.push(serde_json::json!({"name": "m_name", "fields": [
                {"name": "isEncrypted", "data": {"type": 2, "blob": true}},
                {"name": "dateModified", "data": {"type": 1, "blob": modified + 1000}}]}));
            conn.execute(
                "INSERT INTO EntityMetadataBase VALUES (?1, ?2, 0, 0, 0, 1, ?3, 1, 0, 0)",
                rusqlite::params![id, serde_json::Value::Array(properties).to_string(), deleted as i64],
            )
            .unwrap();
        };

        let png = STANDARD.encode(b"\x89PNG\r\n\x1a\nrest-of-a-tiny-png");
        let web = "aaaaaaaa-0000-0000-0000-000000000001";
        meta(&conn, web, &["m_icon", "m_defaultLogin"], false, 1_700_000_000_000);
        conn.execute(
            "INSERT INTO WebAccount VALUES (?1, ?1, ?2, ?2, ?3, ?4, ?5, ?6, ?7, 0, 0, 1)",
            rusqlite::params![
                web,
                NO_LINK,
                writer.seal("GitHub".as_bytes()),
                writer.seal("site note".as_bytes()),
                png,
                writer.seal("https://github.com/login".as_bytes()),
                writer.seal(b"0"),
            ],
        )
        .unwrap();
        let app = "aaaaaaaa-0000-0000-0000-000000000002";
        meta(&conn, app, &[], false, 1_700_000_000_000);
        conn.execute(
            "INSERT INTO AppAccount VALUES (?1, ?1, ?2, ?2, ?3, '', '', ?4, '', ?5, ?6, ?7, 0, 0, 0, 0)",
            rusqlite::params![
                app,
                NO_LINK,
                writer.seal("Steam".as_bytes()),
                writer.seal(br"C:\Program Files (x86)\Steam\steam.exe"),
                writer.seal(b"hw"),
                writer.seal(b"PC"),
                writer.seal(b"Windows"),
            ],
        )
        .unwrap();

        let login = |conn: &Connection, writer: &mut Writer, id: &str, account: &str, user: &str, password: &str, history: &str, deleted: bool| {
            meta(conn, id, &["m_account"], deleted, 1_710_000_000_000);
            conn.execute(
                "INSERT INTO Login VALUES (?1, ?1, ?2, '', ?3, ?4, ?5, ?6, ?6, ?7, ?6, ?6, 0)",
                rusqlite::params![
                    id,
                    account,
                    writer.seal(user.as_bytes()),
                    writer.seal(password.as_bytes()),
                    writer.seal("login note ğüşıöç".as_bytes()),
                    writer.seal(b"0"),
                    writer.seal(history.as_bytes()),
                ],
            )
            .unwrap();
        };
        login(&conn, &mut writer, "bbbbbbbb-0000-0000-0000-000000000001", web, "xacnio", "p@ss: wörd", r#"[{"password":"old-1","date":1600000000000},{"password":"old-2","date":1650000000000}]"#, false);
        login(&conn, &mut writer, "bbbbbbbb-0000-0000-0000-000000000002", app, "gamer", "st3am", "", false);
        login(&conn, &mut writer, "bbbbbbbb-0000-0000-0000-000000000003", web, "gone", "deleted", "", true);

        let totp = |conn: &Connection, writer: &mut Writer, id: &str, account: &str, secret: &[u8], algorithm: &str| {
            meta(conn, id, &["m_account"], false, 1_720_000_000_000);
            conn.execute(
                "INSERT INTO TOTP VALUES (?1, ?1, ?2, ?3, ?4, ?5, ?6, '', ?7, ?8, ?9, '', ?10, 0, 0)",
                rusqlite::params![
                    id,
                    NO_LINK,
                    account,
                    writer.seal(b"Example 2FA"),
                    writer.seal(b"me@example.com"),
                    writer.seal(b"Example"),
                    writer.seal(algorithm.as_bytes()),
                    writer.seal(secret),
                    writer.seal(b"8"),
                    writer.seal(b"30"),
                ],
            )
            .unwrap();
        };
        // Standalone, the secret as base32 text.
        totp(&conn, &mut writer, "cccccccc-0000-0000-0000-000000000001", NO_LINK, b"JBSWY3DPEHPK3PXP", "1");
        // Linked to the Steam login, the secret as raw bytes.
        totp(&conn, &mut writer, "cccccccc-0000-0000-0000-000000000002", "bbbbbbbb-0000-0000-0000-000000000002", b"12345678901234567890", "0");

        let passkey = "dddddddd-0000-0000-0000-000000000001";
        meta(&conn, passkey, &["m_linkedLogin"], false, 1_730_000_000_000);
        conn.execute(
            "INSERT INTO Passkey VALUES (?1, ?1, ?2, ?2, '', ?3, ?4, ?5, '', '', '', '', ?6, ?7, ?8, ?9, ?10, ?11, 0, 0)",
            rusqlite::params![
                passkey,
                NO_LINK,
                writer.seal(b"example.com"),
                writer.seal(b"me@example.com"),
                writer.seal(b"Me"),
                writer.seal(b"public-key"),
                writer.seal(&[0xde, 0xad, 0xbe, 0xef, 0x00, 0x01]),
                writer.seal(b"MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQg"),
                writer.seal(&[0x01, 0x02, 0x03]),
                writer.seal(b"0"),
                writer.seal(b"-7"),
            ],
        )
        .unwrap();

        let card = "eeeeeeee-0000-0000-0000-000000000001";
        meta(&conn, card, &[], false, 1_700_000_000_000);
        conn.execute(
            "INSERT INTO BankCard VALUES (?1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, '', ?8, ?9, '', '', '', ?10, '', 0, 0, 0)",
            rusqlite::params![
                card,
                NO_LINK,
                writer.seal(b"Bank card"),
                writer.seal(b"Visa"),
                writer.seal(b"4111 1111 1111 1111"),
                writer.seal(b"12/30"),
                writer.seal(b"123"),
                writer.seal(b"JANE DOE"),
                writer.seal(b"Some Bank"),
                writer.seal(b"blue"),
            ],
        )
        .unwrap();
        let memo = "ffffffff-0000-0000-0000-000000000001";
        meta(&conn, memo, &[], false, 1_700_000_000_000);
        conn.execute(
            "INSERT INTO SecureMemo VALUES (?1, ?1, ?2, ?3, ?4, 0, 0)",
            rusqlite::params![memo, NO_LINK, writer.seal(b"Wi-Fi"), writer.seal("SSID: home\nkey: hunter2".as_bytes())],
        )
        .unwrap();
        let address = "99999999-0000-0000-0000-000000000001";
        meta(&conn, address, &[], false, 1_700_000_000_000);
        conn.execute(
            "INSERT INTO Address VALUES (?1, ?1, ?2, '', ?3, ?4, '', ?5, ?6, ?7, ?8, ?9, '', ?10, '', ?11, '', 0, 1, 0)",
            rusqlite::params![
                address,
                NO_LINK,
                writer.seal(b"Jane"),
                writer.seal(b"Doe"),
                writer.seal(b"Marmara"),
                writer.seal("İstanbul".as_bytes()),
                writer.seal("Türkiye".as_bytes()),
                writer.seal(b"34000"),
                writer.seal(b"Street 1"),
                writer.seal(b"+90 555 000 00 00"),
                writer.seal(b"jane@example.com"),
            ],
        )
        .unwrap();
        conn.execute("INSERT INTO GenericFile VALUES ('12121212-0000-0000-0000-000000000001', '', '')", []).unwrap();
    }

    fn sample() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("kpm_vault.edb");
        write_vault(&path, "correct horse ğüş");
        (dir, path)
    }

    fn field<'a>(details: &'a Details, name: &str) -> Option<&'a str> {
        details.fields.iter().find(|field| field.name == name).map(|field| field.value.expose())
    }

    #[test]
    fn recognises_the_backup() {
        let (dir, path) = sample();
        assert!(is_vault(&path));
        let text = dir.path().join("export.txt");
        std::fs::write(&text, "Website name: x\n---\n").unwrap();
        assert!(!is_vault(&text));
        assert!(matches!(read(&text, b"x"), Err(Error::NotAVault)));
    }

    #[test]
    fn reads_a_backup_written_the_same_way() {
        let (_dir, path) = sample();
        let imported = read(&path, "correct horse ğüş".as_bytes()).unwrap();
        assert_eq!(imported.format, Format::KasperskyVault);
        assert_eq!(imported.files, 1);
        let find = |kind: ItemKind, title: &str| {
            imported
                .items
                .iter()
                .find(|(overview, _)| overview.kind == kind && overview.title == title)
                .unwrap_or_else(|| panic!("no {kind:?} {title}"))
        };

        let (github, details) = find(ItemKind::Login, "GitHub");
        assert_eq!(github.urls, ["https://github.com/login"]);
        assert_eq!(github.subtitle, "xacnio");
        assert!(github.favorite);
        assert!(github.icon().is_some());
        assert_eq!(github.created_at, 1_700_000_000_000);
        assert_eq!(github.updated_at, 1_710_000_001_000);
        assert_eq!(details.password.as_ref().unwrap().expose(), "p@ss: wörd");
        assert_eq!(details.notes.as_ref().unwrap().expose(), "site note\n\nlogin note ğüşıöç");
        let history: Vec<_> = details.password_history.iter().map(|past| past.password.expose()).collect();
        assert_eq!(history, ["old-2", "old-1"]);
        assert_eq!(details.password_history[0].replaced_at, 1_650_000_000_000);
        assert!(!imported.items.iter().any(|(_, details)| details.password.as_ref().is_some_and(|p| p.expose() == "deleted")));

        let (steam, details) = find(ItemKind::Login, "Steam");
        assert_eq!(steam.apps.len(), 1);
        assert_eq!(steam.apps[0].id, "steam.exe");
        assert_eq!(steam.apps[0].platform, Platform::Windows);
        assert!(steam.has_totp);
        let totp = details.totp.as_ref().unwrap();
        assert_eq!(totp.secret.expose(), "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        assert_eq!(totp.algorithm, Algorithm::Sha1);
        assert_eq!(totp.digits, 8);
        // RFC 6238 appendix B, SHA-1, 8 digits, T = 59.
        assert_eq!(totp.code_at(59).unwrap().as_str(), "94287082");

        let (authenticator, details) = find(ItemKind::Authenticator, "Example 2FA");
        assert_eq!(authenticator.subtitle, "me@example.com");
        let totp = details.totp.as_ref().unwrap();
        assert_eq!(totp.secret.expose(), "JBSWY3DPEHPK3PXP");
        assert_eq!(totp.algorithm, Algorithm::Sha256);
        assert_eq!(totp.issuer.as_deref(), Some("Example"));

        let (passkey, details) = find(ItemKind::Passkey, "example.com");
        assert_eq!(passkey.urls, ["https://example.com"]);
        assert_eq!(passkey.subtitle, "me@example.com");
        assert_eq!(field(details, "Credential ID"), Some("3q2-7wAB"));
        assert_eq!(field(details, "Private key"), Some("MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQg"));
        assert_eq!(field(details, "Algorithm (COSE)"), Some("-7"));

        let (card, details) = find(ItemKind::Card, "Bank card");
        assert_eq!(card.subtitle, "JANE DOE · 1111");
        let inner = details.card.as_ref().unwrap();
        assert_eq!(inner.number.as_ref().unwrap().expose(), "4111 1111 1111 1111");
        assert_eq!(inner.cvv.as_ref().unwrap().expose(), "123");
        assert_eq!(field(details, "Issuing bank"), Some("Some Bank"));

        let (_, details) = find(ItemKind::Note, "Wi-Fi");
        assert_eq!(details.notes.as_ref().unwrap().expose(), "SSID: home\nkey: hunter2");

        let (identity, details) = find(ItemKind::Identity, "Jane Doe");
        assert_eq!(identity.subtitle, "jane@example.com");
        let inner = details.identity.as_ref().unwrap();
        assert_eq!(inner.city.as_ref().unwrap().expose(), "İstanbul");
        assert_eq!(field(details, "State or province"), Some("Marmara"));

        // GitHub, Steam, the authenticator, the passkey, the card, the note and the address.
        assert_eq!(imported.items.len(), 7);
    }

    #[test]
    fn tells_a_wrong_password() {
        let (_dir, path) = sample();
        assert!(matches!(read(&path, b"wrong"), Err(Error::WrongPassword { tried: 12, .. })));
        assert!(matches!(read(&path, b""), Err(Error::WrongPassword { .. })));
    }

    #[test]
    fn names_the_value_that_did_not_decrypt() {
        let (_dir, path) = sample();
        {
            let conn = Connection::open(&path).unwrap();
            // Flip a byte inside one password's ciphertext.
            let stored: String = conn
                .query_row("SELECT m_password FROM Login WHERE id = 'bbbbbbbb-0000-0000-0000-000000000002'", [], |row| row.get(0))
                .unwrap();
            let mut raw = STANDARD.decode(stored).unwrap();
            let last = raw.len() - 1;
            raw[last] ^= 1;
            conn.execute(
                "UPDATE Login SET m_password = ?1 WHERE id = 'bbbbbbbb-0000-0000-0000-000000000002'",
                [STANDARD.encode(raw)],
            )
            .unwrap();
        }
        match read(&path, "correct horse ğüş".as_bytes()) {
            Err(Error::Field { table, column, reason, failed }) => {
                assert_eq!((table.as_str(), column.as_str(), reason, failed), ("Login", "m_password", FieldError::Hmac, 1));
            }
            other => panic!("expected a value error, got {other:?}"),
        }
    }

    #[test]
    fn opens_values_sealed_with_a_key_carried_in_the_key_check() {
        let (_dir, path) = sample();
        {
            // Re-seal every value with another key and carry that key in the key check.
            let conn = Connection::open(&path).unwrap();
            let password_key = derive_key("correct horse ğüş".as_bytes(), &[7u8; 16], 1500);
            let data_key = [42u8; 32];
            let mut writer = Writer { key: data_key, counter: 100 };
            let mut check = KEY_CHECK_PREFIX.to_vec();
            check.extend_from_slice(&data_key);
            let magic = Writer::cbc(&password_key, &[9u8; 32], &check);
            conn.execute("UPDATE CryptoInfo SET magic = ?1", [STANDARD.encode(magic)]).unwrap();
            for table in ["Login", "WebAccount"] {
                let columns: Vec<String> = conn
                    .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
                    .unwrap()
                    .query_map([], |row| row.get(0))
                    .unwrap()
                    .map(Result::unwrap)
                    .collect();
                for column in columns {
                    let ids: Vec<(String, Option<String>)> = conn
                        .prepare(&format!("SELECT id, CAST({column} AS TEXT) FROM {table}"))
                        .unwrap()
                        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                        .unwrap()
                        .map(Result::unwrap)
                        .collect();
                    for (id, stored) in ids {
                        // Only the values sealed with the password's key.
                        let Some(stored) = stored.filter(|stored| hmac_matches(&password_key, stored)) else {
                            continue;
                        };
                        let raw = STANDARD.decode(stored).unwrap();
                        let plain = cbc_decrypt(&password_key, &raw[..16], &raw[48..]).unwrap();
                        let sealed = writer.seal(plain.expose());
                        conn.execute(&format!("UPDATE {table} SET {column} = ?1 WHERE id = ?2"), [sealed, id]).unwrap();
                    }
                }
            }
            // Leave only the re-sealed tables to read.
            conn.execute_batch("DELETE FROM TOTP; DELETE FROM Passkey; DELETE FROM BankCard; DELETE FROM SecureMemo; DELETE FROM Address; DELETE FROM AppAccount; DELETE FROM SimpleAccount;").unwrap();
        }
        let imported = read(&path, "correct horse ğüş".as_bytes()).expect("the carried key opens the values");
        assert!(!imported.items.is_empty());
    }

    #[test]
    fn leaves_the_file_untouched() {
        let (dir, path) = sample();
        let before = std::fs::read(&path).unwrap();
        read(&path, "correct horse ğüş".as_bytes()).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let names: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        assert_eq!(names.len(), 1, "no journal or lock files: {names:?}");
    }

    #[test]
    fn reads_history_times_in_any_unit() {
        assert_eq!(to_unix_ms(1_600_000_000), 1_600_000_000_000);
        assert_eq!(to_unix_ms(1_600_000_000_000), 1_600_000_000_000);
        assert_eq!(to_unix_ms(132_000_000_000_000_000), 1_555_526_400_000);
        assert!(password_history(r#"{"something":"else"}"#).is_none());
    }

    #[test]
    fn encodes_base32() {
        assert_eq!(base32(b"foobar"), "MZXW6YTBOI");
        assert_eq!(base32(b"12345678901234567890"), "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
    }
}
