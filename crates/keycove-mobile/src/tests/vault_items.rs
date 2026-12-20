//! Saving and reading every kind, the trash, backup codes, the audit and the protected section,
//! on a vault of their own (one at a time: the vault is one per process).

use super::serial;
use crate::*;

const EC_CERT: &str = include_str!("../../../keycove-cert/testdata/ec.crt");
const EC_KEY: &str = include_str!("../../../keycove-cert/testdata/ec.key");
const RSA_CERT: &str = include_str!("../../../keycove-cert/testdata/rsa.crt");
const RSA_KEY: &str = include_str!("../../../keycove-cert/testdata/rsa-pkcs1.key");
const SEED: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

/// A new vault in a directory of its own, unlocked. Returns its directory and Secret Key.
fn fresh_vault() -> (std::path::PathBuf, String) {
    lock();
    let dir = std::env::temp_dir().join(format!("keycove-mobile-items-{}", ItemId::generate().unwrap()));
    start(dir.to_string_lossy().into_owned(), "en".into());
    let secret_key = create_vault(b"master password".to_vec()).unwrap();
    (dir, secret_key)
}

fn done(dir: std::path::PathBuf) {
    lock();
    let _ = std::fs::remove_dir_all(dir);
}

fn input(kind: &str) -> ItemInput {
    new_item(kind.into()).unwrap()
}

fn set(input: &mut ItemInput, key: &str, value: &str) {
    match input.values.iter_mut().find(|named| named.key == key) {
        Some(named) => named.value = value.into(),
        None => input.values.push(NamedValue { key: key.into(), value: value.into() }),
    }
}

fn value<'a>(full: &'a ItemFull, key: &str) -> Option<&'a str> {
    full.input.values.iter().find(|named| named.key == key).map(|named| named.value.as_str())
}

fn row<'a>(full: &'a ItemFull, key: &str) -> Option<&'a Field> {
    full.rows.iter().find(|row| row.key == key)
}

fn error_of(result: Result<String>) -> String {
    match result {
        Err(KeycoveError::Failed(message)) => message,
        other => panic!("expected a message, got {other:?}"),
    }
}

/// Saves, reads back, and checks that saving the form as read changes nothing it shows.
fn save_and_read(input: ItemInput) -> ItemFull {
    let id = save_item(input).unwrap();
    let full = item_full(id.clone()).unwrap();
    let again = save_item(full.input.clone()).unwrap();
    assert_eq!(again, id);
    let reread = item_full(id).unwrap();
    assert_eq!(format!("{:?}", reread.input), format!("{:?}", full.input), "{}", full.item.kind);
    assert_eq!(format!("{:?}", reread.rows), format!("{:?}", full.rows), "{}", full.item.kind);
    assert_eq!(reread.password_history.len(), full.password_history.len());
    assert_eq!(reread.revision, full.revision + 1);
    full
}

#[test]
fn every_kind_saves_and_reads_back() {
    let _serial = serial();
    let (dir, _) = fresh_vault();

    // Login: everything a login has.
    let mut login = input("login");
    login.username = "ada@example.com".into();
    login.password = "first-password".into();
    login.urls = vec!["https://accounts.example.com/login, example.org".into()];
    login.totp = "JBSWY3DPEHPK3PXP".into();
    login.backup_codes = "1. 1111 2222\n2. 3333 4444".into();
    login.notes = "a note".into();
    login.tags = vec!["work".into(), " Work ".into(), "home".into()];
    login.url_match = "host".into();
    login.autofill = false;
    login.apps = vec![AppLinkInput { platform: "android".into(), id: "com.example.app".into(), title: "ignored".into(), name: "Example".into() }];
    login.custom_fields = vec![
        CustomFieldInput { name: "PIN".into(), value: "1234".into(), kind: "hidden".into() },
        CustomFieldInput { name: String::new(), value: String::new(), kind: "text".into() },
    ];
    let full = save_and_read(login);
    assert_eq!(full.item.title, "Example");
    assert_eq!(full.item.subtitle, "ada@example.com");
    assert_eq!(full.item.urls, ["https://accounts.example.com/login", "example.org"]);
    assert_eq!(full.item.tags, ["work", "home"]);
    assert_eq!(full.item.packages, ["com.example.app"]);
    assert!(full.item.has_totp && !full.item.autofill);
    assert_eq!(full.input.url_match, "host");
    assert_eq!(full.input.apps[0].title, "");
    assert_eq!(full.input.custom_fields.len(), 1);
    assert_eq!(full.input.custom_fields[0].kind, "hidden");
    assert_eq!(full.backup_codes.len(), 2);
    assert_eq!(full.totp.as_ref().map(|totp| totp.code.len()), Some(6));
    assert!(full.input.totp.starts_with("otpauth://totp/"));
    assert!(full.password_strength.is_some());
    assert!(row(&full, "password").unwrap().hidden);
    assert!(row(&full, "field.0").unwrap().hidden);
    assert_eq!(row(&full, "notes").unwrap().group, 2);
    // A new password keeps the old one in the history; codes keep their marks.
    set_backup_code_used(full.item.id.clone(), 1, true).unwrap();
    let mut changed = item_full(full.item.id.clone()).unwrap().input;
    changed.password = "second-password".into();
    changed.backup_codes = "3333 4444\n5555 6666".into();
    save_item(changed).unwrap();
    let after = item_full(full.item.id.clone()).unwrap();
    assert_eq!(after.input.password, "second-password");
    assert_eq!(after.password_history.len(), 1);
    assert_eq!(after.password_history[0].password, "first-password");
    assert!(after.backup_codes[0].used_at.is_some() && after.backup_codes[1].used_at.is_none());
    // The bad ones are refused in words.
    let mut bad = input("login");
    bad.title = "x".into();
    bad.custom_fields = vec![CustomFieldInput { name: "Mail".into(), value: "nope".into(), kind: "email".into() }];
    assert!(error_of(save_item(bad)).starts_with("Mail:"));
    let mut bad = input("login");
    bad.title = "x".into();
    bad.totp = "not base32 !!".into();
    assert!(save_item(bad).is_err());
    assert_eq!(error_of(save_item(input("note"))), "Enter a title.");

    // Authenticator.
    let mut authenticator = input("authenticator");
    authenticator.title = "GitHub".into();
    authenticator.account = "ada".into();
    assert!(error_of(save_item(authenticator.clone())).contains("otpauth://"));
    authenticator.totp = "otpauth://totp/GitHub:ada?secret=JBSWY3DPEHPK3PXP&issuer=GitHub&digits=8".into();
    let full = save_and_read(authenticator);
    assert_eq!(full.item.subtitle, "ada");
    assert_eq!(full.input.account, "ada");
    assert_eq!(full.totp.as_ref().map(|totp| totp.digits), Some(8));

    // Card: named after its bank, corrected kind kept, checks on the expiry and code.
    let mut card = input("card");
    card.card.number = "4543600000000005".into();
    card.card.holder = "Ada Lovelace".into();
    card.card.expiry = "13/29".into();
    card.card.cvv = "123".into();
    assert!(error_of(save_item(card.clone())).contains("MM/YY"));
    card.card.expiry = "08/29".into();
    card.card.cvv = "12".into();
    assert!(error_of(save_item(card.clone())).contains("3 or 4"));
    card.card.cvv = "123".into();
    card.card.kind = Some("debit".into());
    let full = save_and_read(card);
    assert_eq!(full.item.title, "İş Bankası Maximum");
    assert_eq!(full.item.subtitle, "•••• 0005");
    assert_eq!(full.input.card.number, "4543 6000 0000 0005");
    assert_eq!(full.input.card.kind.as_deref(), Some("debit"));
    let summary = full.item.card.as_ref().unwrap();
    assert_eq!(summary.issuer.as_deref(), Some("İş Bankası"));
    assert_eq!(summary.kind.as_deref(), Some("debit"));
    assert_eq!(full.card.as_ref().unwrap().kind.as_deref(), Some("debit"));
    assert!(full.item.expiry.is_some());

    // Identity, with the values the desktop form has no field for.
    let mut identity = input("identity");
    identity.title = "Me".into();
    identity.identity.email = "ada@example.com".into();
    identity.identity.full_name = "Ada".into();
    identity.identity.birth_date = "1815-12-10".into();
    let full = save_and_read(identity);
    assert_eq!(full.item.subtitle, "ada@example.com");
    assert_eq!(full.input.identity.birth_date, "1815-12-10");

    // Note and other.
    let mut note = input("note");
    note.title = "Note".into();
    note.notes = "line 1\nline 2".into();
    assert_eq!(save_and_read(note).input.notes, "line 1\nline 2");
    let mut other = input("other");
    other.title = "Router".into();
    other.username = "admin".into();
    other.password = "pw".into();
    other.urls = vec!["192.168.1.1".into()];
    let full = save_and_read(other);
    assert_eq!((full.item.subtitle.as_str(), full.item.urls.len()), ("admin", 1));

    // Server: the port is checked, the database only kept for databases.
    let mut server = input("server");
    set(&mut server, "protocol", "mysql");
    set(&mut server, "host", "203.0.113.7");
    set(&mut server, "port", "abc");
    set(&mut server, "database", "shop");
    server.username = "root".into();
    server.password = "pw".into();
    assert!(error_of(save_item(server.clone())).contains("65535"));
    set(&mut server, "port", "3307");
    let full = save_and_read(server.clone());
    assert_eq!(full.item.title, "203.0.113.7");
    assert_eq!(full.item.subtitle, "root@203.0.113.7:3307");
    assert_eq!(value(&full, "database"), Some("shop"));
    assert_eq!(full.connection.as_deref(), Some("mysql -h 203.0.113.7 -P 3307 -u root -p shop"));
    assert!(row(&full, "connection").is_some());
    let mut ssh = full.input.clone();
    set(&mut ssh, "protocol", "ssh");
    let id = save_item(ssh).unwrap();
    let full = item_full(id).unwrap();
    assert_eq!(value(&full, "database"), None);
    assert_eq!(value(&full, "protocol"), Some("ssh"));
    assert_eq!(row(&full, "value.protocol").unwrap().display, "SSH");

    // SSH key: worked out from the private key; a wrong passphrase is refused.
    let made = generate_ssh_key("ed25519".into(), "laptop".into(), "words".into()).unwrap();
    let mut key = input("ssh_key");
    set(&mut key, "private_key", &made.private_key);
    key.password = "wrong".into();
    assert!(save_item(key.clone()).is_err());
    key.password = "words".into();
    let full = save_and_read(key);
    // Named after the key's comment when it can be read, as on desktop.
    assert!(["laptop", "SSH key"].contains(&full.item.title.as_str()), "{}", full.item.title);
    assert!(full.item.subtitle.starts_with("ED25519 · "), "{}", full.item.subtitle);
    assert_eq!(full.ssh.as_ref().unwrap().fingerprint, made.info.fingerprint);
    let base64 = |line: &str| line.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
    assert_eq!(value(&full, "public_key").map(base64), Some(base64(&made.info.public_key)));
    assert!(value(&full, "fingerprint").is_none(), "derived values are not part of the form");
    assert!(row(&full, "value.fingerprint").is_some());

    // Wallet.
    let mut wallet = input("wallet");
    set(&mut wallet, "network", "Bitcoin");
    set(&mut wallet, "seed", SEED);
    set(&mut wallet, "addresses", "bc1qaaa  \n\n bc1qbbb");
    let full = save_and_read(wallet);
    assert_eq!(full.item.title, "Bitcoin wallet");
    assert_eq!(full.seed.as_ref().unwrap().state, "valid");
    assert_eq!(value(&full, "addresses"), Some("bc1qaaa\n\n bc1qbbb"));
    assert_eq!(row(&full, "value.seed").unwrap().display, "12 words");
    assert!(full.password_strength.is_none());

    // API key from a Google JSON key.
    let mut api = input("api_key");
    set(&mut api, "json", "{not json");
    assert!(error_of(save_item(api.clone())).contains("JSON"));
    set(&mut api, "json", r#"{"type":"service_account","project_id":"demo","private_key_id":"0123abcd","client_email":"x@demo.iam.gserviceaccount.com"}"#);
    api.urls = vec!["https://console.cloud.google.com".into()];
    let full = save_and_read(api);
    // The service's address names it before the key file does, as on desktop.
    assert_eq!(full.item.title, "Google");
    let mut unnamed = full.input.clone();
    unnamed.id = None;
    unnamed.title = String::new();
    unnamed.urls.clear();
    assert_eq!(item_full(save_item(unnamed).unwrap()).unwrap().item.title, "demo · Google Cloud");
    assert_eq!(full.input.username, "x@demo.iam.gserviceaccount.com");
    assert_eq!(full.json_key.as_ref().unwrap().project, "demo");
    assert_eq!(full.item.urls.len(), 1);

    // Licence.
    let mut license = input("license");
    license.title = "Editor".into();
    set(&mut license, "license_key", "AAAA-BBBB");
    set(&mut license, "licensed_to", "Ada");
    assert_eq!(save_and_read(license).item.subtitle, "Ada");

    // Wi-Fi.
    let mut wifi = input("wifi");
    assert_eq!(value(&ItemFull { input: wifi.clone(), ..dummy() }, "security"), Some("wpa"));
    set(&mut wifi, "ssid", "Home");
    set(&mut wifi, "hidden", "yes");
    wifi.password = "p:w".into();
    wifi.urls = vec!["https://dropped.example".into()];
    let full = save_and_read(wifi);
    assert_eq!(full.item.title, "Home");
    assert_eq!(full.item.subtitle, "WPA / WPA2 / WPA3");
    assert!(full.item.urls.is_empty(), "Wi-Fi has no address field");
    assert_eq!(full.wifi_qr.as_deref(), Some(r"WIFI:T:WPA;S:Home;P:p\:w;H:true;;"));
    assert_eq!(row(&full, "wifi_qr").unwrap().style, "qr");

    // Certificate: a full chain pasted whole is split, the key checked.
    let mut certificate = input("certificate");
    set(&mut certificate, "certificate", &format!("{EC_CERT}{RSA_CERT}"));
    set(&mut certificate, "private_key", RSA_KEY);
    assert!(error_of(save_item(certificate.clone())).contains("different certificate"));
    set(&mut certificate, "private_key", EC_KEY);
    let full = save_and_read(certificate);
    assert_eq!(full.item.title, "keycove.test");
    assert!(full.item.cert_expires.is_some() && full.item.expiry.is_some());
    assert_eq!(keycove_cert::blocks(value(&full, "certificate").unwrap()).len(), 1);
    assert_eq!(full.certificate.as_ref().unwrap().chain, ["rsa.keycove.test"]);
    assert_eq!(full.certificate.as_ref().unwrap().key_check.as_deref(), Some("matches"));
    assert!(full.fullchain.as_ref().unwrap().contains("END CERTIFICATE-----\n-----BEGIN"));
    assert_eq!(row(&full, "value.certificate").unwrap().style, "pem");

    // Every kind's list entry is there, and the old login form still works on top.
    assert_eq!(items().unwrap().len(), 14);
    let id = save_login(LoginInput {
        id: None,
        title: String::new(),
        username: "u".into(),
        password: "p".into(),
        url: Some("site.example".into()),
        package_name: None,
        app_name: None,
        notes: None,
        totp: None,
    })
    .unwrap();
    assert_eq!(item_full(id).unwrap().input.urls, ["https://site.example"]);
    done(dir);
}

/// An empty result to borrow `value` with.
fn dummy() -> ItemFull {
    ItemFull {
        item: Item {
            id: String::new(),
            kind: String::new(),
            title: String::new(),
            subtitle: String::new(),
            urls: Vec::new(),
            packages: Vec::new(),
            favorite: false,
            has_totp: false,
            updated_at: 0,
            used_at: 0,
            created_at: 0,
            tags: Vec::new(),
            trashed: false,
            icon: None,
            hue: 0.,
            autofill: true,
            card: None,
            cert_expires: None,
            expiry: None,
            site: None,
            site_rank: None,
            archived: false,
            renew_every_days: None,
            tile_color: 0,
            initial: None,
        },
        revision: 0,
        input: new_item("note".into()).unwrap(),
        rows: Vec::new(),
        totp: None,
        backup_codes: Vec::new(),
        password_history: Vec::new(),
        password_strength: None,
        card: None,
        expiry: None,
        connection: None,
        ssh: None,
        certificate: None,
        fullchain: None,
        json_key: None,
        seed: None,
        wifi_qr: None,
        files: Vec::new(),
        renewal: None,
    }
}

#[test]
fn archive_tags_and_reminders() {
    let _serial = serial();
    let (dir, _) = fresh_vault();
    let mut login = input("login");
    login.title = "Site".into();
    login.username = "me".into();
    login.password = "hunter22-long-enough".into();
    login.urls = vec!["https://site.example".into()];
    login.tags = vec![" Work / Servers ".into()];
    login.renew_every_days = Some(90);
    let id = save_item(login).unwrap();
    let mut note = input("note");
    note.title = "Note".into();
    note.tags = vec!["Work".into()];
    let other = save_item(note).unwrap();

    let full = item_full(id.clone()).unwrap();
    assert_eq!(full.item.tags, ["Work/Servers"]);
    assert_eq!(full.input.renew_every_days, Some(90));
    let renewal = full.renewal.unwrap();
    assert_eq!((renewal.every_days, renewal.state.as_str()), (90, "later"));
    assert_eq!(crate::organize::renewals().unwrap().len(), 1);

    let tree = crate::organize::tag_tree().unwrap();
    assert_eq!(tree.iter().map(|node| (node.path.as_str(), node.count)).collect::<Vec<_>>(), [("Work", 2), ("Work/Servers", 1)]);
    assert!(crate::organize::has_tag(vec!["Work/Servers".into()], "work".into()));

    assert_eq!(find_logins(Some("site.example".into()), None).unwrap().len(), 1);
    assert_eq!(crate::organize::set_items_archived(vec![id.clone(), other.clone()], true).unwrap(), 2);
    assert!(find_logins(Some("site.example".into()), None).unwrap().is_empty());
    assert_eq!(crate::organize::archived_items().unwrap().len(), 2);
    assert!(items().unwrap().iter().all(|item| item.archived));
    assert!(crate::organize::tag_tree().unwrap().is_empty());
    assert!(crate::organize::renewals().unwrap().is_empty());
    crate::organize::set_items_archived(vec![id.clone()], false).unwrap();

    assert_eq!(crate::organize::rename_tag("Work".into(), "Job".into()).unwrap(), 2);
    assert_eq!(item_full(id.clone()).unwrap().item.tags, ["Job/Servers"]);
    crate::organize::add_tag_to_items(vec![id.clone()], "Home".into()).unwrap();
    crate::organize::remove_tag_from_items(vec![id.clone()], "job/servers".into()).unwrap();
    assert_eq!(item_full(id.clone()).unwrap().item.tags, ["Home"]);
    crate::organize::set_renewal(id.clone(), None).unwrap();
    assert!(item_full(id).unwrap().renewal.is_none());
    done(dir);
}

fn site_login(title: &str, url: &str, tags: &[&str]) -> String {
    site_login_matching(title, url, tags, "domain")
}

fn site_login_matching(title: &str, url: &str, tags: &[&str], url_match: &str) -> String {
    let mut login = input("login");
    login.url_match = url_match.into();
    login.title = title.into();
    login.username = "ali@example.com".into();
    login.password = "hunter22-long-enough".into();
    login.urls = vec![url.into()];
    login.tags = tags.iter().map(|tag| (*tag).to_owned()).collect();
    save_item(login).unwrap()
}

fn filter(category: &str, query: &str, sort: &str) -> ListFilter {
    ListFilter { category: category.into(), query: query.into(), sort: sort.into(), card_filter: "all".into(), limit: None }
}

fn titles(items: Vec<Item>) -> Vec<String> {
    items.into_iter().map(|item| item.title).collect()
}

#[test]
fn lists_counts_and_finds_logins_as_the_core_does() {
    let _serial = serial();
    let (dir, _) = fresh_vault();
    let github = site_login("GitHub", "https://github.com", &["Work/Code"]);
    let gist = site_login_matching("Gist", "https://gist.github.com/login", &[], "host");
    let _alice = site_login("Alice blog", "https://alice.github.io", &[]);
    let archived = site_login("Old GitHub", "https://github.com", &[]);
    crate::organize::set_items_archived(vec![archived], true).unwrap();
    note("İş notları", &["Work"]);

    // Every word, in any field; Turkish letters folded.
    assert_eq!(titles(list_items(filter("all", "github work", "name")).unwrap()), ["GitHub"]);
    assert_eq!(titles(list_items(filter("all", "is not", "name")).unwrap()), ["İş notları"]);
    assert_eq!(titles(list_items(filter("kind:login", "", "name")).unwrap()), ["Alice blog", "Gist", "GitHub"]);
    assert_eq!(titles(list_items(filter("tag:work", "", "name")).unwrap()), ["GitHub", "İş notları"]);
    assert_eq!(titles(list_items(filter("archive", "", "bogus")).unwrap()), ["Old GitHub"]);
    let limited = ListFilter { limit: Some(1), ..filter("login", "", "name") };
    assert_eq!(titles(list_items(limited).unwrap()), ["Alice blog"]);

    let counts = home_counts().unwrap();
    assert_eq!(counts.counts["all"], 4);
    assert_eq!(counts.counts["kind:login"], 3);
    assert_eq!(counts.counts["archive"], 1);
    assert_eq!(counts.counts["kind:wifi"], 0);
    assert_eq!(counts.everyday, ["kind:login", "kind:note"]);
    assert!(counts.technical.is_empty());
    assert_eq!(counts.tags.iter().map(|node| (node.path.as_str(), node.count)).collect::<Vec<_>>(), [("Work", 2), ("Work/Code", 1)]);
    let ids = filter_items(vec![github.clone(), gist.clone()], "gist".into()).unwrap();
    assert_eq!(ids, [gist]);

    // The narrowest address first; another tenant of github.io is another site.
    mark_used(github.clone()).unwrap();
    let found = find_logins(Some("https://gist.github.com/x".into()), None).unwrap();
    assert_eq!(titles(found), ["Gist", "GitHub"]);
    assert_eq!(titles(find_logins(Some("github.com".into()), None).unwrap()), ["GitHub"]);
    assert_eq!(titles(find_logins(Some("alice.github.io".into()), None).unwrap()), ["Alice blog"]);
    assert!(find_logins(Some("bob.github.io".into()), None).unwrap().is_empty());
    // Never an https login on an http page.
    assert!(find_logins(Some("http://github.com".into()), None).unwrap().is_empty());
    done(dir);
}

#[test]
fn files_stay_with_their_item() {
    let _serial = serial();
    let (dir, _) = fresh_vault();
    let mut input = input("document");
    input.title = "Kimlik".into();
    let id = save_item(input).unwrap();
    let file = attach_file(id.clone(), "kimlik.pdf".into(), b"%PDF-1.7".to_vec()).unwrap();
    assert_eq!((file.name.as_str(), file.size), ("kimlik.pdf", 8));
    // Saving the form keeps the file.
    let full = item_full(id.clone()).unwrap();
    assert_eq!(full.files.len(), 1);
    save_item(full.input).unwrap();
    assert_eq!(item_full(id.clone()).unwrap().files[0].id, file.id);
    assert_eq!(read_file(id.clone(), file.id.clone()).unwrap(), b"%PDF-1.7");
    assert!(attach_file(id.clone(), "big.bin".into(), vec![0; max_file_size() as usize + 1]).is_err());
    remove_file(id.clone(), file.id.clone()).unwrap();
    assert!(item_full(id.clone()).unwrap().files.is_empty());
    assert!(read_file(id, file.id).is_err());
    done(dir);
}

fn note(title: &str, tags: &[&str]) -> String {
    let mut input = new_item("note".into()).unwrap();
    input.title = title.into();
    input.tags = tags.iter().map(|tag| (*tag).to_owned()).collect();
    save_item(input).unwrap()
}

#[test]
fn trash_favorites_tags_and_backup_codes() {
    let _serial = serial();
    let (dir, _) = fresh_vault();
    let a = note("A", &["Work"]);
    let b = note("B", &["work", "home"]);
    let c = note("C", &[]);
    assert_eq!(tags().unwrap(), ["home", "Work"]);

    set_favorite(a.clone(), true).unwrap();
    assert!(item_full(a.clone()).unwrap().item.favorite);
    mark_used(a.clone()).unwrap();
    assert!(item_full(a.clone()).unwrap().item.used_at > 0);

    trash_item(a.clone()).unwrap();
    trash_item(b.clone()).unwrap();
    assert_eq!(items().unwrap().len(), 1);
    assert_eq!(trashed_items().unwrap().len(), 2);
    assert!(trashed_items().unwrap().iter().all(|item| item.trashed));
    assert!(tags().unwrap().is_empty());
    restore_item(a.clone()).unwrap();
    assert_eq!(items().unwrap().len(), 2);
    delete_item(c).unwrap();
    assert_eq!(items().unwrap().len(), 1);
    assert_eq!(empty_trash().unwrap(), 1);
    assert!(trashed_items().unwrap().is_empty());
    assert!(item_full(b).is_err());

    let mut login = new_item("login".into()).unwrap();
    login.title = "Site".into();
    login.backup_codes = "aaaa, bbbb; cccc".into();
    let id = save_item(login).unwrap();
    let marked = set_backup_code_used(id.clone(), 2, true).unwrap();
    assert!(marked.is_some());
    // Marking it again keeps the first time.
    assert_eq!(set_backup_code_used(id.clone(), 2, true).unwrap(), marked);
    let codes = item_full(id.clone()).unwrap().backup_codes;
    assert_eq!(codes.iter().map(|code| code.code.as_str()).collect::<Vec<_>>(), ["aaaa", "bbbb", "cccc"]);
    assert_eq!(codes[2].used_at, marked);
    assert_eq!(set_backup_code_used(id.clone(), 2, false).unwrap(), None);
    assert!(set_backup_code_used(id, 9, true).is_err());
    done(dir);
}

fn audit_login(title: &str, url: &str, password: &str) -> String {
    let mut input = new_item("login".into()).unwrap();
    input.title = title.into();
    input.urls = vec![url.into()];
    input.password = password.into();
    save_item(input).unwrap()
}

#[test]
fn audits_logins_and_folds_in_breaches() {
    let _serial = serial();
    let (dir, _) = fresh_vault();
    let weak = audit_login("Weak", "https://example.org", "galatasaray");
    let shared = [
        audit_login("A", "https://a.example", "kX9#mQ2$vL7!pR4w"),
        audit_login("B", "https://b.example", "kX9#mQ2$vL7!pR4w"),
    ];
    let github = audit_login("GitHub", "https://github.com/login", "Tz8!qW3#nM6$rB1@");
    let fine = audit_login("Fine", "https://fine.example", "Mx4#vT8!qL2$wR6@");

    let report = security_audit(None).unwrap();
    assert_eq!(report.checked, 5);
    assert!(!report.breach_checked);
    assert_eq!((report.weak, report.reused, report.missing_2fa, report.breached), (1, 2, 1, 0));
    let issue = |report: &AuditReport, id: &str| report.items.iter().find(|issue| issue.item.id == id).cloned();
    assert!(issue(&report, &weak).unwrap().weak.is_some());
    assert_eq!(issue(&report, &shared[0]).unwrap().reused_with, 1);
    assert!(issue(&report, &github).unwrap().missing_2fa);
    assert!(issue(&report, &fine).is_none());
    assert!(report.score < 100 && !report.score_label.is_empty());

    // The range API's answer for "galatasaray", with padding around it.
    let prefixes = breach_prefixes().unwrap();
    assert!(prefixes.iter().all(|prefix| prefix.len() == 5));
    let hex: String = sha1_hex("galatasaray");
    assert!(prefixes.contains(&hex[..5].to_owned()));
    let body = format!("0000000000000000000000000000000000A:0\r\n{}:4242\r\n", &hex[5..]);
    let report = security_audit(Some(vec![BreachRange { prefix: hex[..5].to_lowercase(), body }])).unwrap();
    assert!(report.breach_checked);
    assert_eq!(report.breached, 1);
    assert_eq!(issue(&report, &weak).unwrap().breached, Some(4242));
    done(dir);
}

/// The SHA-1 of a text in upper-case hex, as the range API lists it.
fn sha1_hex(text: &str) -> String {
    // Through the vault's own breach query: one login with this password.
    let mut input = new_item("login".into()).unwrap();
    input.title = "probe".into();
    input.password = text.into();
    let id = save_item(input).unwrap();
    let hex = with_vault(|vault| {
        let query = keycove_core::audit::breach_query(vault)?;
        let at = query.ids.iter().position(|known| known.to_string() == id).unwrap();
        Ok(query.hex(at).to_string())
    })
    .unwrap();
    delete_item(id).unwrap();
    hex
}

#[test]
fn the_protected_section_locks_technical_items() {
    let _serial = serial();
    let (dir, secret_key) = fresh_vault();
    let mut server = new_item("server".into()).unwrap();
    set(&mut server, "host", "203.0.113.7");
    let server_id = save_item(server.clone()).unwrap();
    note("Plain", &[]);
    assert_eq!(section_state().unwrap(), "off");

    let short = create_section(b"short".to_vec(), b"short".to_vec(), secret_key.clone());
    assert!(matches!(short, Err(KeycoveError::Failed(message)) if message.contains("8 characters")));
    let mismatch = create_section(b"section password".to_vec(), b"other password".to_vec(), secret_key.clone());
    assert!(matches!(mismatch, Err(KeycoveError::Failed(message)) if message.contains("match")));
    let master = create_section(b"master password".to_vec(), b"master password".to_vec(), secret_key.clone());
    assert!(matches!(master, Err(KeycoveError::Failed(message)) if message.contains("master password")));
    assert_eq!(create_section(b"section password".to_vec(), b"section password".to_vec(), secret_key.clone()).unwrap(), 1);
    assert_eq!(section_state().unwrap(), "open");
    let key = section_key().unwrap().unwrap();

    lock_section().unwrap();
    assert_eq!(section_state().unwrap(), "locked");
    assert_eq!(locked_count().unwrap(), 1);
    assert_eq!(items().unwrap().len(), 1);
    assert!(item_full(server_id.clone()).is_err());
    assert!(save_item(server.clone()).is_err(), "nothing goes in while it is locked");
    assert!(unlock_section(b"wrong password".to_vec(), secret_key.clone()).is_err());
    unlock_section(b"section password".to_vec(), secret_key.clone()).unwrap();
    assert_eq!(item_full(server_id.clone()).unwrap().item.title, "203.0.113.7");
    lock_section().unwrap();
    unlock_section_with_key(key).unwrap();
    assert_eq!(locked_count().unwrap(), 0);

    change_section_password(b"another section pw".to_vec(), b"another section pw".to_vec(), secret_key.clone()).unwrap();
    lock_section().unwrap();
    assert!(unlock_section(b"section password".to_vec(), secret_key.clone()).is_err());
    unlock_section(b"another section pw".to_vec(), secret_key).unwrap();
    assert_eq!(remove_section().unwrap(), 1);
    assert_eq!(section_state().unwrap(), "off");
    assert_eq!(items().unwrap().len(), 2);
    done(dir);
}

#[test]
fn a_sites_logins_come_in_the_order_put_in() {
    let _serial = serial();
    let (dir, _) = fresh_vault();
    let login = |user: &str| {
        save_login(LoginInput {
            id: None,
            title: "Kick".into(),
            username: user.into(),
            password: "pw".into(),
            url: Some("https://kick.com/login".into()),
            package_name: None,
            app_name: None,
            notes: None,
            totp: None,
        })
        .unwrap()
    };
    let (first, second, third) = (login("ann"), login("bob"), login("cem"));
    // Put in order (dragged here or on the desktop): cem, ann; bob never ranked, so last.
    set_site_order(vec![third.clone(), first.clone()]).unwrap();
    let found: Vec<String> = find_logins(Some("kick.com".into()), None).unwrap().into_iter().map(|item| item.id).collect();
    assert_eq!(found, [third.clone(), first, second]);
    let item = find_logins(Some("kick.com".into()), None).unwrap().into_iter().next().unwrap();
    assert_eq!((item.id, item.site_rank), (third, Some(0)));
    done(dir);
}

#[test]
fn renewal_notifications_count_and_name_nothing() {
    let _serial = serial();
    let (dir, _) = fresh_vault();
    let mut login = input("login");
    login.title = "My Bank".into();
    login.username = "me@bank.example".into();
    login.password = "hunter22-long-enough".into();
    login.renew_every_days = Some(30);
    save_item(login).unwrap();
    let mut note = input("note");
    note.title = "Secret plan".into();
    note.renew_every_days = Some(60);
    save_item(note).unwrap();

    let day = 86_400_000;
    let now = keycove_core::now_ms();
    let schedule = crate::organize::renewal_alerts(now, 180, 10).unwrap();
    assert_eq!(schedule.already_due, 0);
    assert_eq!(schedule.alerts.len(), 4, "each comes within the week, then falls due");
    let first = &schedule.alerts[0];
    assert!(first.at_ms > now + 22 * day && first.at_ms <= now + 24 * day);
    assert_eq!((first.due, first.soon), (0, 1));
    assert_eq!((first.title.as_str(), first.body.as_str()), ("Renewal reminder", "1 item is due for renewal within a week"));
    for alert in &schedule.alerts {
        for private in ["Bank", "bank", "Secret"] {
            assert!(!alert.title.contains(private) && !alert.body.contains(private));
        }
    }

    // A month and a half on, the login is late: no alert of its own, but counted in the note's.
    let later = crate::organize::renewal_alerts(now + 45 * day, 180, 10).unwrap();
    assert_eq!(later.already_due, 1);
    assert_eq!(later.alerts.len(), 2);
    assert_eq!(later.alerts[0].body, "1 item is due for renewal, 1 more within a week");
    assert_eq!(later.alerts[1].body, "2 items are due for renewal");

    let defaults = settings_defaults();
    assert!(defaults.renewal_notifications);
    assert!(defaults.renewal_hour_choices.contains(&defaults.renewal_hour));
    done(dir);
}
