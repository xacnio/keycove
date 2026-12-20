//! The editor, "save this login?", the password rules and the small shared rules, through the
//! phones' API: what used to be copied per app and is now the core's.

use super::serial;
use crate::*;
use crate::organize::{site_sorts, sort_site_items};
use keycove_core::model::{BackupCode, Card, Extra, Identity};

fn fresh_vault(name: &str) -> std::path::PathBuf {
    lock();
    let dir = std::env::temp_dir().join(format!("keycove-mobile-{name}-{}", ItemId::generate().unwrap()));
    start(dir.to_string_lossy().into_owned(), "en".into());
    create_vault(b"master password".to_vec()).unwrap();
    dir
}

fn done(dir: std::path::PathBuf) {
    lock();
    let _ = std::fs::remove_dir_all(dir);
}

fn s(text: &str) -> Option<SecretString> {
    Some(SecretString::new(text))
}

fn unknown() -> Extra {
    let mut extra = Extra::new();
    extra.insert("from_another_app".into(), serde_json::json!({ "kept": true }));
    extra
}

/// Adds an item as an import or a newer app would, with what the form doesn't show.
fn add(overview: Overview, details: &Details) -> String {
    with_vault(|vault| Ok(vault.add(overview, details)?.to_string())).unwrap()
}

fn stored(id: &str) -> (Overview, Details) {
    let id = parse_id(id).unwrap();
    with_vault(|vault| Ok((vault.entry(id).unwrap().overview.clone(), vault.details(id)?))).unwrap()
}

#[test]
fn saving_a_form_keeps_what_it_does_not_show() {
    let _serial = serial();
    let dir = fresh_vault("forms");

    // An identity with a birth date, an ID number and values of another app.
    let mut overview = Overview::new(ItemKind::Identity, "Me");
    overview.extra = unknown();
    let identity = Identity {
        full_name: s("Ayşe Yılmaz"),
        birth_date: s("1990-04-01"),
        national_id: s("12345678901"),
        extra: unknown(),
        ..Identity::default()
    };
    let id = add(overview, &Details { identity: Some(identity), extra: unknown(), ..Details::default() });
    let mut input = item_full(id.clone()).unwrap().input;
    assert_eq!((input.identity.birth_date.as_str(), input.identity.national_id.as_str()), ("1990-04-01", "12345678901"));
    input.identity.city = "İzmir".into();
    save_item(input).unwrap();
    let (overview, details) = stored(&id);
    let identity = details.identity.unwrap();
    assert_eq!(identity.birth_date.unwrap().expose(), "1990-04-01");
    assert_eq!(identity.national_id.unwrap().expose(), "12345678901");
    assert_eq!(identity.city.unwrap().expose(), "İzmir");
    assert_eq!(identity.extra, unknown());
    assert_eq!((&overview.extra, &details.extra), (&unknown(), &unknown()));

    // A card keeps its unknown values.
    let card = Card { number: s("4242424242424242"), expiry: s("12/30"), extra: unknown(), ..Card::default() };
    let id = add(Overview::new(ItemKind::Card, "Visa"), &Details { card: Some(card), ..Details::default() });
    save_item(item_full(id.clone()).unwrap().input).unwrap();
    assert_eq!(stored(&id).1.card.unwrap().extra, unknown());

    // A note keeps backup codes and their marks (a note's form has no place for them).
    let codes = vec![
        BackupCode { code: SecretString::new("1111-2222"), used_at: Some(5) },
        BackupCode { code: SecretString::new("3333-4444"), used_at: None },
    ];
    let id = add(Overview::new(ItemKind::Note, "Recovery"), &Details { notes: s("text"), backup_codes: codes, ..Details::default() });
    let mut input = item_full(id.clone()).unwrap().input;
    input.notes = "new text".into();
    save_item(input).unwrap();
    let details = stored(&id).1;
    assert_eq!(details.notes.unwrap().expose(), "new text");
    let kept: Vec<_> = details.backup_codes.iter().map(|code| (code.code.expose().to_owned(), code.used_at)).collect();
    assert_eq!(kept, [("1111-2222".to_owned(), Some(5)), ("3333-4444".to_owned(), None)]);

    // A login keeps unknown values and its password history; a new password joins the history.
    let mut overview = Overview::new(ItemKind::Login, "Site");
    overview.urls = vec!["https://example.com".into()];
    overview.extra = unknown();
    let id = add(overview, &Details { username: s("ann"), password: s("old one"), extra: unknown(), ..Details::default() });
    let mut input = item_full(id.clone()).unwrap().input;
    input.password = "new one".into();
    save_item(input).unwrap();
    let (overview, details) = stored(&id);
    assert_eq!((&overview.extra, &details.extra), (&unknown(), &unknown()));
    assert_eq!(details.password.unwrap().expose(), "new one");
    assert_eq!(details.password_history.last().unwrap().password.expose(), "old one");
    done(dir);
}

#[test]
fn the_form_helpers() {
    let _serial = serial();
    let dir = fresh_vault("form-helpers");
    let mut login = new_item("login".into()).unwrap();
    login.title = "Notes about it".into();
    login.username = "ann".into();
    login.urls = vec!["https://a.example.com, b.example.com".into()];
    login.tags = vec![" Work / Db ".into(), "work/db".into()];
    let tidy = tidy_item(login.clone()).unwrap();
    assert_eq!(tidy.urls, ["https://a.example.com", "b.example.com"]);
    assert_eq!(tidy.tags.len(), 1);

    let note = switch_item_kind(login.clone(), "note".into()).unwrap();
    assert_eq!((note.kind.as_str(), note.title.as_str(), note.username.as_str()), ("note", "Notes about it", ""));
    assert!(switch_item_kind(login, "nonsense".into()).is_err());

    let prefilled = new_item_for_site("example.com".into()).unwrap();
    assert_eq!(prefilled.kind, "login");
    assert_eq!(prefilled.urls, ["https://example.com"]);

    let mut card = new_item("card".into()).unwrap();
    card.title = "Visa".into();
    card.card.expiry = "13/99".into();
    assert_eq!(item_problem(card.clone()).unwrap().map(|problem| problem.key).as_deref(), Some("card.expiry"));
    card.card.expiry = "08/29".into();
    assert!(item_problem(card).unwrap().is_none());
    assert_eq!(check_custom_field("url".into(), "Website".into(), "a b".into()).as_deref(), Some("Website: a web address can’t contain spaces."));
    assert_eq!(check_custom_field("url".into(), "Website".into(), "a.b".into()), None);
    done(dir);
}

#[test]
fn using_an_item_does_not_change_it() {
    let _serial = serial();
    let dir = fresh_vault("record-use");
    let mut overview = Overview::new(ItemKind::Login, "Site");
    overview.updated_at = 1_000;
    let id = add(overview, &Details { password: s("pw"), ..Details::default() });
    let before = stored(&id).0.updated_at;
    record_use(id.clone()).unwrap();
    let (after, _) = stored(&id);
    assert_eq!(after.updated_at, before);
    assert!(after.used_at.is_some_and(|at| at > 0));
    credentials(id.clone(), true).unwrap();
    assert_eq!(stored(&id).0.updated_at, before);
    done(dir);
}

#[test]
fn save_this_login() {
    let _serial = serial();
    let dir = fresh_vault("capture");
    let page = || Some("https://accounts.example.com/login".to_owned());
    let offer = save_offer(page(), None, None, "Ann".into(), "first pass".into(), vec![]).unwrap();
    assert_eq!(offer.action, "add");
    assert_eq!(offer.site.as_deref(), Some("example.com"));
    assert!(offer.url.as_deref().is_some_and(|url| url.starts_with("https://")));
    assert_eq!(save_offer(page(), None, None, "Ann".into(), String::new(), vec![]).unwrap().action, "none");
    assert_eq!(save_offer(page(), None, None, "Ann".into(), "first pass".into(), vec!["EXAMPLE.com".into()]).unwrap().action, "none");

    let id = save_captured(page(), None, None, None, "Ann".into(), "first pass".into(), vec![]).unwrap().unwrap();
    // The same username in another case and with spaces is the same login.
    let same = save_offer(page(), None, None, " ann ".into(), "first pass".into(), vec![]).unwrap();
    assert_eq!((same.action.as_str(), same.id.as_deref()), ("same", Some(id.as_str())));
    let update = save_offer(page(), None, None, "ann".into(), "second pass".into(), vec!["example.com".into()]).unwrap();
    assert_eq!((update.action.as_str(), update.id.as_deref()), ("update", Some(id.as_str())));
    let title = stored(&id).0.title.clone();
    assert_eq!(save_captured(page(), None, None, Some("Other".into()), "ann".into(), "second pass".into(), vec![]).unwrap(), Some(id.clone()));
    let (overview, details) = stored(&id);
    assert_eq!(overview.title, title, "an update changes the password only");
    assert_eq!(details.password.unwrap().expose(), "second pass");
    assert_eq!(details.password_history.last().unwrap().password.expose(), "first pass");

    // In an app: called after it.
    let app = save_offer(None, Some("com.otherbank.mobile".into()), Some("My Bank".into()), "ann".into(), "pin pass".into(), vec![]).unwrap();
    assert_eq!((app.action.as_str(), app.title.as_str(), app.url.as_deref()), ("add", "My Bank", None));
    let app_id = save_captured(None, Some("com.otherbank.mobile".into()), Some("My Bank".into()), None, "ann".into(), "pin pass".into(), vec![]).unwrap().unwrap();
    assert!(stored(&app_id).0.apps.iter().any(|link| link.id == "com.otherbank.mobile"));
    done(dir);
}

#[test]
fn new_passwords_follow_the_rules() {
    let _serial = serial();
    let rules = new_password_rules();
    assert_eq!((rules.master_min_chars, rules.section_min_chars, rules.password_only_min_score), (10, 8, 2));
    let problem = |password: &str, confirm: &str, password_only| {
        check_new_master_password(password.into(), confirm.into(), password_only).map(|problem| problem.key)
    };
    assert_eq!(problem("short", "short", false).as_deref(), Some("too_short"));
    assert_eq!(problem("aaaaaaaaaaaa", "aaaaaaaaaaaa", true).as_deref(), Some("too_weak"));
    assert_eq!(problem("aaaaaaaaaaaa", "aaaaaaaaaaaa", false), None);
    assert_eq!(problem("correct horse battery staple", "correct horse", true).as_deref(), Some("mismatch"));
    assert_eq!(check_new_section_password(b"short".to_vec(), b"short".to_vec()).map(|problem| problem.key).as_deref(), Some("too_short"));

    lock();
    let dir = std::env::temp_dir().join(format!("keycove-mobile-rules-{}", ItemId::generate().unwrap()));
    start(dir.to_string_lossy().into_owned(), "en".into());
    assert!(matches!(create_vault(b"short".to_vec()), Err(KeycoveError::Failed(message)) if message.contains("10 characters")));
    assert!(create_vault_password_only(b"aaaaaaaaaaaa".to_vec()).is_err());
    assert!(!has_vault());
    let secret_key = create_vault(b"master password".to_vec()).unwrap();
    let short = change_master_password(b"master password".to_vec(), b"tiny".to_vec(), secret_key.clone());
    assert!(matches!(short, Err(KeycoveError::Failed(_))));
    change_master_password(b"master password".to_vec(), b"another master pw".to_vec(), secret_key.clone()).unwrap();
    lock();

    // A vault made before the rule, with a short password, still opens.
    lock();
    let old = std::env::temp_dir().join(format!("keycove-mobile-old-{}", ItemId::generate().unwrap()));
    std::fs::create_dir_all(&old).unwrap();
    let (vault, key) = Vault::create(&old.join(VAULT_FILE), &SecretBytes::from_slice(b"short")).unwrap();
    drop(vault);
    start(old.to_string_lossy().into_owned(), "en".into());
    unlock(b"short".to_vec(), key.to_display().to_string()).unwrap();
    assert!(is_unlocked());
    done(old);
    done(dir);
}

#[test]
fn the_small_shared_rules() {
    // Locking.
    let policy = LockPolicy { idle_minutes: 5, leave_seconds: 60, with_screen: false };
    assert!(!should_lock(policy, LockEvent::Idle { seconds: 299 }));
    assert!(should_lock(policy, LockEvent::Idle { seconds: 300 }));
    assert!(should_lock(policy, LockEvent::Left { seconds: 60 }));
    assert!(!should_lock(policy, LockEvent::ScreenOff));
    assert!(!should_lock(LockPolicy { leave_seconds: -1, ..policy }, LockEvent::Left { seconds: 1_000_000 }));
    assert_eq!(lock_on_leave_seconds_of(None, Some(false)), -1);
    assert_eq!(lock_on_leave_seconds_of(None, None), 60);
    assert!(section_lock_due(5, 300) && !section_lock_due(0, 1_000_000));
    let defaults = settings_defaults();
    assert_eq!((defaults.section_lock_minutes, defaults.section_lock_choices), (5, vec![0, 1, 5, 15, 60]));

    // Files.
    assert_eq!(file_kind("scan.PDF".into(), vec![]), "pdf");
    assert_eq!(file_kind("notes".into(), b"plain text\n".to_vec()), "text");
    assert_eq!(file_kind("blob".into(), vec![0, 1, 2]), "other");
    assert_eq!(picture_format("x.jpeg".into(), vec![]).as_deref(), Some("jpg"));
    let preview = file_preview_text("ğ".repeat(200_000).into_bytes());
    assert!(preview.cut && !preview.text.ends_with('\u{fffd}'));

    // The generator's meter.
    let rating = bits_rating(75.);
    assert_eq!((rating.level.as_str(), rating.score, rating.fraction), ("strong", 3, 0.75));
    assert_eq!(bits_rating(500.).fraction, 1.);

    // A site's logins sorted, and the audit's filters.
    let item = |title: &str, user: &str, used_at: i64, favorite: bool| {
        let mut overview = Overview::new(ItemKind::Login, title);
        overview.subtitle = user.into();
        overview.used_at = Some(used_at);
        overview.favorite = favorite;
        item_of(ItemId::generate().unwrap(), &overview)
    };
    let logins = vec![item("b", "zed", 5, false), item("A", "ann", 9, false), item("c", "bob", 0, true)];
    let titles = |sort: &str| -> Vec<String> { sort_site_items(logins.clone(), sort.into()).into_iter().map(|item| item.title).collect() };
    assert_eq!(titles("name"), ["A", "b", "c"]);
    assert_eq!(titles("username"), ["A", "c", "b"]);
    assert_eq!(titles("favorites"), ["c", "b", "A"]);
    assert_eq!(titles("nonsense"), ["b", "A", "c"]);
    assert_eq!(site_sorts(), ["name", "username", "recent", "favorites"]);
    assert_eq!(audit_filters()[4], "missing_2fa");
}
