//! Reads exports of other password managers into Keycove items.
//!
//! Supported:
//! * Kaspersky Password Manager "export to text file" (sections of `Key: value` records split
//!   by `---`), with English and Turkish labels. Unknown labels are kept as custom fields.
//! * CSV from browsers and password managers (Chrome, Edge, Firefox, Bitwarden, 1Password,
//!   Proton Pass, KeePass, Kaspersky web), matched by column names.
//! * Plain lists of `otpauth://` links (Aegis, 2FAS and most authenticator exports).
//! * Kaspersky Password Manager encrypted vault backups (`.edb`), opened with the main password:
//!   see [`kaspersky_vault`]. Unlike the text export they carry authenticator keys and passkeys.
//!
//! The export is plaintext, so the caller should hold it in protected memory and delete the
//! file afterwards. Parsing copies values straight into [`SecretString`]s; scratch strings are
//! wiped when dropped.

use keycove_i18n::t;
use crate::model::{CustomField, Details, FieldKind, ItemKind, Overview, site_name};
use crate::totp::Totp;
use crate::SecretString;
use zeroize::Zeroizing;

pub mod kaspersky_vault;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    KasperskyText,
    Csv,
    OtpAuthList,
    KasperskyVault,
}

pub struct Imported {
    pub format: Format,
    pub items: Vec<(Overview, Details)>,
    /// Records that held nothing worth keeping, or could not be read.
    pub skipped: usize,
    /// Files and pictures the source held that couldn't be imported (too large, unreadable).
    pub files: usize,
    /// The files to seal into their items once the items are added.
    pub attachments: Vec<ImportedFile>,
}

/// A file of an imported item.
pub struct ImportedFile {
    /// Its item's index in [`Imported::items`].
    pub item: usize,
    pub name: String,
    pub bytes: keycove_crypto::SecretBytes,
}

impl std::fmt::Debug for Imported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Imported")
            .field("format", &self.format)
            .field("items", &self.items.len())
            .field("skipped", &self.skipped)
            .field("files", &self.files)
            .field("attachments", &self.attachments.len())
            .finish()
    }
}

/// Recognises the export and reads it. `None` when the format is not recognised.
pub fn parse(data: &str) -> Option<Imported> {
    let data = data.strip_prefix('\u{feff}').unwrap_or(data);
    if looks_like_otpauth_list(data) {
        return Some(otpauth_list(data));
    }
    if looks_like_key_value(data) {
        return Some(kaspersky_text(data));
    }
    csv(data)
}

// ---------------------------------------------------------------------------------------------
// Kaspersky text

#[derive(Clone, Copy, PartialEq, Eq)]
enum Label {
    Title,
    Url,
    Account,
    Username,
    Password,
    Comment,
    Text,
    Other,
}

fn label(key: &str) -> Label {
    let key = key.trim().to_lowercase();
    match key.as_str() {
        "website name" | "application" | "account name" | "name" | "web sitesi adı" | "web sitesinin adı"
        | "site adı" | "uygulama" | "uygulama adı" | "hesap adı" | "ad" | "adı" | "isim" => Label::Title,
        "website url" | "website address" | "link" | "url" | "web sitesi url'si" | "web sitesi url"
        | "web sitesi adresi" | "bağlantı" | "adres" => Label::Url,
        "login name" | "account label" | "oturum açma adı" | "giriş adı" | "hesap etiketi" | "etiket" => {
            Label::Account
        }
        "login" | "username" | "user name" | "kullanıcı adı" | "oturum açma" | "giriş" | "kullanıcı" => {
            Label::Username
        }
        "password" | "parola" | "şifre" => Label::Password,
        "comment" | "comments" | "yorum" | "açıklama" => Label::Comment,
        "text" | "metin" | "not metni" => Label::Text,
        _ => Label::Other,
    }
}

const SECTION_HEADERS: &[&str] = &[
    "websites",
    "applications",
    "other accounts",
    "notes",
    "web siteleri",
    "uygulamalar",
    "diğer hesaplar",
    "notlar",
];

fn is_section_header(line: &str) -> bool {
    let line = line.trim().to_lowercase();
    SECTION_HEADERS.contains(&line.as_str())
}

fn is_separator(line: &str) -> bool {
    line.trim_end() == "---"
}

/// `Key: value`, with a short key that has no URL or sentence in it.
fn split_key_value(line: &str) -> Option<(&str, &str)> {
    let colon = line.find(':')?;
    let key = &line[..colon];
    if key.is_empty() || key.chars().count() > 40 || key.contains("//") {
        return None;
    }
    let value = &line[colon + 1..];
    if !value.is_empty() && !value.starts_with(' ') {
        return None;
    }
    Some((key, value.strip_prefix(' ').unwrap_or(value)))
}

fn looks_like_key_value(data: &str) -> bool {
    let mut separators = 0;
    let mut pairs = 0;
    let mut headers = 0;
    for line in data.lines().take(400) {
        if is_separator(line) {
            separators += 1;
        } else if is_section_header(line) {
            headers += 1;
        } else if split_key_value(line).is_some() {
            pairs += 1;
        }
    }
    separators >= 1 && pairs >= 2 && (headers >= 1 || pairs >= separators * 2)
}

struct Record {
    fields: Vec<(String, Label, Zeroizing<String>)>,
}

impl Record {
    fn get(&self, wanted: Label) -> Option<&str> {
        self.fields
            .iter()
            .find(|(_, label, value)| *label == wanted && !value.trim().is_empty())
            .map(|(_, _, value)| value.trim())
    }
}

fn kaspersky_records(data: &str) -> Vec<Record> {
    let mut records = Vec::new();
    let mut current = Record { fields: Vec::new() };
    // Comments and note text run to the end of the record, whatever they contain.
    let mut in_free_text = false;
    let flush = |current: &mut Record, records: &mut Vec<Record>| {
        if !current.fields.is_empty() {
            records.push(std::mem::replace(current, Record { fields: Vec::new() }));
        }
    };
    for line in data.lines() {
        if is_separator(line) {
            flush(&mut current, &mut records);
            in_free_text = false;
            continue;
        }
        if !in_free_text && current.fields.is_empty() && (line.trim().is_empty() || is_section_header(line)) {
            continue;
        }
        if in_free_text {
            if let Some((_, _, value)) = current.fields.last_mut() {
                value.push('\n');
                value.push_str(line);
            }
            continue;
        }
        match split_key_value(line) {
            Some((key, value)) => {
                let label = label(key);
                in_free_text = matches!(label, Label::Comment | Label::Text);
                current
                    .fields
                    .push((key.trim().to_owned(), label, Zeroizing::new(value.to_owned())));
            }
            None => {
                if line.trim().is_empty() {
                    continue;
                }
                if let Some((_, _, value)) = current.fields.last_mut() {
                    value.push('\n');
                    value.push_str(line);
                }
            }
        }
    }
    flush(&mut current, &mut records);
    records
}

fn kaspersky_text(data: &str) -> Imported {
    let mut items = Vec::new();
    let mut skipped = 0;
    for record in kaspersky_records(data) {
        match kaspersky_item(&record) {
            Some(item) => items.push(item),
            None => skipped += 1,
        }
    }
    Imported {
        format: Format::KasperskyText,
        items,
        skipped,
        files: 0,
        attachments: Vec::new(),
    }
}

fn kaspersky_item(record: &Record) -> Option<(Overview, Details)> {
    let username = record.get(Label::Username);
    let password = record.get(Label::Password);
    let url = record.get(Label::Url);
    let text = record.get(Label::Text);
    let comment = record.get(Label::Comment);
    let others: Vec<&(String, Label, Zeroizing<String>)> = record
        .fields
        .iter()
        .filter(|(_, label, value)| *label == Label::Other && !value.trim().is_empty())
        .collect();

    let is_note = username.is_none() && password.is_none() && url.is_none() && text.is_some();
    if !is_note && username.is_none() && password.is_none() && url.is_none() && comment.is_none() && others.is_empty() {
        return None;
    }

    let mut details = Details::default();
    let mut notes: Vec<&str> = Vec::new();
    if let Some(text) = text {
        notes.push(text);
    }
    if let Some(comment) = comment {
        notes.push(comment);
    }
    if !notes.is_empty() {
        details.notes = Some(SecretString::from_string(notes.join("\n\n")));
    }
    for (name, _, value) in others {
        details.fields.push(CustomField {
            name: name.clone(),
            value: SecretString::new(value.trim()),
            kind: FieldKind::Text,
        });
    }

    if is_note {
        let title = record.get(Label::Title).unwrap_or(t("Note"));
        return Some((Overview::new(ItemKind::Note, title), details));
    }

    let mut title = record
        .get(Label::Title)
        .map(str::to_owned)
        .or_else(|| url.map(site_name).filter(|name| !name.is_empty()))
        .or_else(|| username.map(str::to_owned))
        .unwrap_or_else(|| t("Untitled").to_owned());
    if let Some(account) = record.get(Label::Account)
        && account != title
    {
        title = format!("{title} ({account})");
    }
    let mut overview = Overview::new(ItemKind::Login, title);
    if let Some(url) = url {
        overview.urls = vec![url.to_owned()];
    }
    if let Some(username) = username {
        overview.subtitle = username.to_owned();
        details.username = Some(SecretString::new(username));
    }
    if let Some(password) = password {
        details.password = Some(SecretString::new(password));
    }
    Some((overview, details))
}

// ---------------------------------------------------------------------------------------------
// CSV

#[derive(Default)]
struct Columns {
    title: Option<usize>,
    url: Option<usize>,
    username: Option<usize>,
    password: Option<usize>,
    totp: Option<usize>,
    notes: Option<usize>,
    folder: Option<usize>,
    favorite: Option<usize>,
    kind: Option<usize>,
}

fn columns(header: &[Zeroizing<String>]) -> Columns {
    let mut columns = Columns::default();
    for (index, name) in header.iter().enumerate() {
        let name = name.trim().to_lowercase();
        let slot = match name.as_str() {
            "name" | "title" | "account" | "item name" | "site name" | "ad" | "başlık" => &mut columns.title,
            "url" | "uri" | "login_uri" | "website" | "login url" | "web site" | "web sitesi" | "urls" => {
                &mut columns.url
            }
            "username" | "login_username" | "login" | "user" | "user name" | "email" | "e-mail"
            | "kullanıcı adı" => &mut columns.username,
            "password" | "login_password" | "pass" | "parola" | "şifre" => &mut columns.password,
            "totp" | "login_totp" | "otpauth" | "otp" | "one-time password" | "2fa" => &mut columns.totp,
            "note" | "notes" | "comment" | "comments" | "extra" | "not" | "notlar" => &mut columns.notes,
            "folder" | "group" | "category" | "vault" | "klasör" => &mut columns.folder,
            "favorite" | "fav" | "favourite" => &mut columns.favorite,
            "type" => &mut columns.kind,
            _ => continue,
        };
        if slot.is_none() {
            *slot = Some(index);
        }
    }
    columns
}

fn csv(data: &str) -> Option<Imported> {
    let first_line = data.lines().next()?;
    let delimiter = [',', ';', '\t']
        .into_iter()
        .max_by_key(|delimiter| first_line.matches(*delimiter).count())?;
    let mut rows = csv_rows(data, delimiter).into_iter();
    let header = rows.next()?;
    let columns = columns(&header);
    if columns.password.is_none() && columns.totp.is_none() && columns.notes.is_none() {
        return None;
    }
    if columns.url.is_none() && columns.username.is_none() && columns.title.is_none() {
        return None;
    }
    let mut items = Vec::new();
    let mut skipped = 0;
    for row in rows {
        if row.iter().all(|cell| cell.trim().is_empty()) {
            continue;
        }
        match csv_item(&columns, &row) {
            Some(item) => items.push(item),
            None => skipped += 1,
        }
    }
    Some(Imported {
        format: Format::Csv,
        items,
        skipped,
        files: 0,
        attachments: Vec::new(),
    })
}

fn csv_item(columns: &Columns, row: &[Zeroizing<String>]) -> Option<(Overview, Details)> {
    let cell = |column: Option<usize>| {
        column
            .and_then(|index| row.get(index))
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
    };
    let url = cell(columns.url);
    let username = cell(columns.username);
    let password = cell(columns.password);
    let notes = cell(columns.notes);
    let totp = cell(columns.totp).and_then(|value| {
        if value.starts_with("otpauth://") {
            Totp::from_uri(value).ok()
        } else {
            Totp::from_secret(value).ok()
        }
    });
    let is_note = cell(columns.kind).is_some_and(|kind| kind.eq_ignore_ascii_case("note"))
        || (url.is_none() && username.is_none() && password.is_none() && totp.is_none() && notes.is_some());
    if url.is_none() && username.is_none() && password.is_none() && totp.is_none() && notes.is_none() {
        return None;
    }

    let title = cell(columns.title)
        .map(str::to_owned)
        .or_else(|| url.map(site_name).filter(|name| !name.is_empty()))
        .or_else(|| username.map(str::to_owned))
        .unwrap_or_else(|| if is_note { t("Note") } else { t("Untitled") }.to_owned());
    let mut overview = Overview::new(if is_note { ItemKind::Note } else { ItemKind::Login }, title);
    let mut details = Details::default();
    if let Some(notes) = notes {
        details.notes = Some(SecretString::new(notes));
    }
    if let Some(folder) = cell(columns.folder) {
        overview.tags = vec![folder.to_owned()];
    }
    overview.favorite = cell(columns.favorite).is_some_and(|value| matches!(value, "1" | "true" | "TRUE" | "yes"));
    if !is_note {
        if let Some(url) = url {
            overview.urls = url
                .split([',', '\n'])
                .map(str::trim)
                .filter(|url| !url.is_empty())
                .map(str::to_owned)
                .collect();
        }
        if let Some(username) = username {
            overview.subtitle = username.to_owned();
            details.username = Some(SecretString::new(username));
        }
        if let Some(password) = password {
            details.password = Some(SecretString::new(password));
        }
        overview.has_totp = totp.is_some();
        details.totp = totp;
    }
    Some((overview, details))
}

/// RFC 4180: quoted cells may hold delimiters, line breaks and doubled quotes.
fn csv_rows(data: &str, delimiter: char) -> Vec<Vec<Zeroizing<String>>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = Zeroizing::new(String::new());
    let mut quoted = false;
    let mut chars = data.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    quoted = false;
                }
            } else {
                cell.push(ch);
            }
            continue;
        }
        match ch {
            '"' if cell.is_empty() => quoted = true,
            '\r' => {}
            '\n' => {
                row.push(std::mem::replace(&mut cell, Zeroizing::new(String::new())));
                rows.push(std::mem::take(&mut row));
            }
            ch if ch == delimiter => row.push(std::mem::replace(&mut cell, Zeroizing::new(String::new()))),
            ch => cell.push(ch),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

// ---------------------------------------------------------------------------------------------
// otpauth lists

fn looks_like_otpauth_list(data: &str) -> bool {
    data.lines().filter(|line| !line.trim().is_empty()).take(5).any(|line| line.trim().starts_with("otpauth://"))
}

fn otpauth_list(data: &str) -> Imported {
    let mut items = Vec::new();
    let mut skipped = 0;
    for line in data.lines().map(str::trim).filter(|line| line.starts_with("otpauth://")) {
        let Ok(totp) = Totp::from_uri(line) else {
            skipped += 1;
            continue;
        };
        let title = totp
            .issuer
            .clone()
            .filter(|issuer| !issuer.is_empty())
            .or_else(|| totp.account.clone())
            .unwrap_or_else(|| t("Authenticator").to_owned());
        let mut overview = Overview::new(ItemKind::Authenticator, title);
        overview.subtitle = totp.account.clone().unwrap_or_default();
        overview.has_totp = true;
        let details = Details {
            totp: Some(totp),
            ..Details::default()
        };
        items.push((overview, details));
    }
    Imported {
        format: Format::OtpAuthList,
        items,
        skipped,
        files: 0,
        attachments: Vec::new(),
    }
}

/// Items already in the vault with the same kind, first URL host, username and title are
/// probably the same account. Returns, for each imported item, whether it looks like a copy.
pub fn mark_duplicates(existing: &[(Overview, Option<String>)], imported: &[(Overview, Details)]) -> Vec<bool> {
    let key = |overview: &Overview, username: Option<&str>| {
        (
            overview.kind,
            overview.title.to_lowercase(),
            overview.urls.first().map(|url| host(url).to_owned()).unwrap_or_default(),
            username.unwrap_or_default().to_lowercase(),
        )
    };
    let known: std::collections::HashSet<_> =
        existing.iter().map(|(overview, username)| key(overview, username.as_deref())).collect();
    imported
        .iter()
        .map(|(overview, details)| {
            known.contains(&key(overview, details.username.as_ref().map(SecretString::expose)))
        })
        .collect()
}

fn host(url: &str) -> &str {
    url.split("://")
        .last()
        .unwrap_or(url)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KASPERSKY: &str = "Websites\n\nWebsite name: GitHub\nWebsite URL: https://github.com/login\nLogin name: \nLogin: xacnio\nPassword: p@ss: word\nComment: first line\nURL: not a field\n\n---\n\nWebsite name: Google\nWebsite URL: https://accounts.google.com/\nLogin name: Work\nLogin: me@example.com\nPassword: g00gle\nComment: \n\n---\n\nApplications\n\nApplication: Steam\nLogin: gamer\nPassword: st3am\nComment: \n\n---\n\nNotes\n\nName: Wi-Fi\nText: SSID: home\npassword: hunter2\n\n---\n";

    #[test]
    fn reads_kaspersky_text() {
        let imported = parse(KASPERSKY).unwrap();
        assert_eq!(imported.format, Format::KasperskyText);
        assert_eq!(imported.items.len(), 4);
        assert_eq!(imported.skipped, 0);

        let (github, details) = &imported.items[0];
        assert_eq!(github.kind, ItemKind::Login);
        assert_eq!(github.title, "GitHub");
        assert_eq!(github.urls, ["https://github.com/login"]);
        assert_eq!(github.subtitle, "xacnio");
        assert_eq!(details.password.as_ref().unwrap().expose(), "p@ss: word");
        assert_eq!(details.notes.as_ref().unwrap().expose(), "first line\nURL: not a field");

        let (google, _) = &imported.items[1];
        assert_eq!(google.title, "Google (Work)");

        let (steam, details) = &imported.items[2];
        assert_eq!(steam.title, "Steam");
        assert!(steam.urls.is_empty());
        assert_eq!(details.username.as_ref().unwrap().expose(), "gamer");

        let (note, details) = &imported.items[3];
        assert_eq!(note.kind, ItemKind::Note);
        assert_eq!(note.title, "Wi-Fi");
        assert_eq!(details.notes.as_ref().unwrap().expose(), "SSID: home\npassword: hunter2");
    }

    #[test]
    fn reads_turkish_labels_and_crlf() {
        let data = "Web siteleri\r\n\r\nWeb sitesi adı: e-Devlet\r\nWeb sitesi URL'si: https://www.turkiye.gov.tr\r\nKullanıcı adı: 12345678901\r\nParola: gizli\r\nYorum: \r\n\r\n---\r\n";
        let imported = parse(data).unwrap();
        assert_eq!(imported.items.len(), 1);
        let (item, details) = &imported.items[0];
        assert_eq!(item.title, "e-Devlet");
        assert_eq!(details.password.as_ref().unwrap().expose(), "gizli");
        assert!(details.notes.is_none());
    }

    #[test]
    fn keeps_unknown_labels() {
        let data = "Website name: Bank\nLogin: me\nPassword: x\nCustomer number: 42\n---\nWebsite name: Shop\nLogin: me\nPassword: y\n---\n";
        let imported = parse(data).unwrap();
        let (_, details) = &imported.items[0];
        assert_eq!(details.fields.len(), 1);
        assert_eq!(details.fields[0].name, "Customer number");
        assert_eq!(details.fields[0].value.expose(), "42");
    }

    #[test]
    fn reads_chrome_csv() {
        let data = "name,url,username,password,note\ngithub.com,https://github.com/,xacnio,\"pa,ss\"\"word\",\"two\nlines\"\n,https://www.example.co.uk/login,me,pw,\n";
        let imported = parse(data).unwrap();
        assert_eq!(imported.format, Format::Csv);
        assert_eq!(imported.items.len(), 2);
        let (github, details) = &imported.items[0];
        assert_eq!(github.title, "github.com");
        assert_eq!(details.password.as_ref().unwrap().expose(), "pa,ss\"word");
        assert_eq!(details.notes.as_ref().unwrap().expose(), "two\nlines");
        let (example, _) = &imported.items[1];
        assert_eq!(example.title, "Example");
    }

    #[test]
    fn reads_bitwarden_csv_with_totp_and_notes() {
        let data = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\nWork,1,login,AWS,,,0,https://aws.amazon.com,root,secret,JBSWY3DPEHPK3PXP\n,,note,Recovery,codes here,,0,,,,\n";
        let imported = parse(data).unwrap();
        assert_eq!(imported.items.len(), 2);
        let (aws, details) = &imported.items[0];
        assert!(aws.favorite);
        assert!(aws.has_totp);
        assert_eq!(aws.tags, ["Work"]);
        assert!(details.totp.is_some());
        let (note, _) = &imported.items[1];
        assert_eq!(note.kind, ItemKind::Note);
    }

    #[test]
    fn reads_otpauth_list() {
        let data = "otpauth://totp/GitHub:xacnio?secret=JBSWY3DPEHPK3PXP&issuer=GitHub\notpauth://totp/broken?secret=\n";
        let imported = parse(data).unwrap();
        assert_eq!(imported.format, Format::OtpAuthList);
        assert_eq!(imported.items.len(), 1);
        assert_eq!(imported.skipped, 1);
        assert_eq!(imported.items[0].0.title, "GitHub");
        assert_eq!(imported.items[0].0.subtitle, "xacnio");
    }

    #[test]
    fn rejects_unknown_text() {
        assert!(parse("hello world\nnothing here").is_none());
        assert!(parse("a,b,c\n1,2,3\n").is_none());
    }

    #[test]
    fn finds_duplicates() {
        let imported = parse(KASPERSKY).unwrap();
        let mut github = Overview::new(ItemKind::Login, "GitHub");
        github.urls = vec!["https://github.com/".to_owned()];
        let existing = vec![(github, Some("xacnio".to_owned()))];
        let marks = mark_duplicates(&existing, &imported.items);
        assert_eq!(marks, [true, false, false, false]);
    }
}
