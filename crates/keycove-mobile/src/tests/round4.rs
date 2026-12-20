//! The rules the apps used to keep themselves, now asked of the core: sharing a login, the
//! never-save list, bulk actions, the tag and card lists, AutoFill's identities and pages, the
//! watch's payloads, profile setup, shredding, the email run's memory and the audit's ignore list.

use super::serial;
use crate::*;
use crate::emails::{email_remaining, email_results};
use crate::matching::{autofill_identities, find_logins_on, find_one_time_codes_on, login_place_keys, page_from_address, place_keys_of, AutofillIdentity};
use crate::organize::{bulk_apply, shown_tags, tag_tree};
use crate::profiles::{active_profile, add_profile, begin_profile_setup, cancel_profile_setup, profile_setup_back, profiles, switch_profile};

fn fresh_vault() -> std::path::PathBuf {
    lock();
    let dir = std::env::temp_dir().join(format!("keycove-mobile-round4-{}", ItemId::generate().unwrap()));
    start(dir.to_string_lossy().into_owned(), "en".into());
    create_vault(b"master password".to_vec()).unwrap();
    dir
}

fn done(dir: std::path::PathBuf) {
    lock();
    let _ = std::fs::remove_dir_all(dir);
}

fn login(title: &str, url: &str, username: &str, password: &str, totp: Option<&str>) -> String {
    save_login(LoginInput {
        id: None,
        title: title.into(),
        username: username.into(),
        password: password.into(),
        url: Some(url.into()),
        package_name: None,
        app_name: None,
        notes: None,
        totp: totp.map(Into::into),
    })
    .unwrap()
}

#[test]
fn shares_a_login_with_a_note_and_keeps_the_never_save_list() {
    let _serial = serial();
    let dir = fresh_vault();

    let id = save_shared(Some("https://github.com/login".into()), Some("My GitHub".into()), "ada".into(), "first".into(), Some("from Safari".into()), vec![])
        .unwrap()
        .unwrap();
    let detail = item_detail(id.clone()).unwrap();
    assert_eq!(detail.item.title, "My GitHub");
    assert_eq!(detail.notes, "from Safari");

    // The same login again with a new password: the note goes after the old one.
    let again = save_shared(Some("github.com".into()), None, "ada".into(), "second".into(), Some("changed".into()), vec![]).unwrap();
    assert_eq!(again.as_deref(), Some(id.as_str()));
    let detail = item_detail(id.clone()).unwrap();
    assert_eq!(detail.item.title, "My GitHub");
    assert_eq!(detail.notes, "from Safari\n\nchanged");

    // A site on the list saves nothing.
    assert_eq!(save_shared(Some("https://gitlab.com".into()), None, "ada".into(), "pw".into(), None, vec!["gitlab.com".into()]).unwrap(), None);

    let list = set_never_save(vec![], "https://Login.Example.co.uk/path".into(), true);
    assert_eq!(list, ["example.co.uk"]);
    assert_eq!(set_never_save(list.clone(), "example.co.uk".into(), true), list);
    assert!(never_saves(list.clone(), "https://accounts.example.co.uk".into()));
    assert!(!never_saves(list.clone(), "https://example.com".into()));
    // An old raw entry still counts.
    assert!(never_saves(vec!["https://www.Example.com/".into()], "example.com".into()));
    assert!(set_never_save(list, "www.example.co.uk".into(), false).is_empty());
    done(dir);
}

#[test]
fn bulk_actions_count_only_what_changed_and_the_lists_follow() {
    let _serial = serial();
    let dir = fresh_vault();
    let a = login("Alpha", "alpha.com", "ada", "pw-a", None);
    let b = login("Beta", "beta.com", "ada", "pw-b", None);

    assert_eq!(bulk_apply(vec![a.clone(), b.clone()], "favorite".into(), None).unwrap(), 2);
    assert_eq!(bulk_apply(vec![a.clone(), b.clone()], "favorite".into(), None).unwrap(), 0);
    assert_eq!(bulk_apply(vec![a.clone()], "add_tag".into(), Some(" Work/Mail ".into())).unwrap(), 1);
    assert_eq!(bulk_apply(vec![b.clone()], "add_tag".into(), Some("work/mail".into())).unwrap(), 1);
    assert!(bulk_apply(vec![a.clone()], "add_tag".into(), Some("  ".into())).is_err());
    assert!(bulk_apply(vec![a.clone()], "explode".into(), None).is_err());
    // Tags are listed once in any case.
    assert_eq!(tags().unwrap().len(), 1);

    let tree = tag_tree().unwrap();
    assert_eq!(tree.len(), 2);
    let folded = shown_tags(tree.clone(), vec![tree[0].path.to_uppercase()]);
    assert_eq!(folded.iter().map(|node| node.depth).collect::<Vec<_>>(), [0]);
    assert_eq!(shown_tags(tree.clone(), vec![]).len(), tree.len());

    assert_eq!(bulk_apply(vec![a.clone()], "trash".into(), None).unwrap(), 1);
    trash_items(vec![a.clone()]).unwrap();
    assert_eq!(empty_trash().unwrap(), 1);
    assert_eq!(items().unwrap().len(), 1);
    done(dir);
}

#[test]
fn autofill_gets_its_pages_and_identities_from_the_core() {
    let _serial = serial();
    let dir = fresh_vault();
    assert_eq!(page_from_address("HTTPS://GitHub.com:443/login?x=1".into()).as_deref(), Some("https://github.com"));
    assert_eq!(page_from_address(" github.com/login ".into()).as_deref(), Some("github.com"));
    assert_eq!(page_from_address("hello world".into()), None);
    assert_eq!(page_from_address("localhost".into()), None);

    let github = login("GitHub", "https://github.com", "ada", "pw", Some("JBSWY3DPEHPK3PXP"));
    login("Local", "ftp://files.example.com", "ada", "pw", None);

    // The frame's page or the top page: whichever fits best.
    let found = find_logins_on(vec!["https://ads.example.net".into(), "https://github.com".into()], None).unwrap();
    assert_eq!(found.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), [github.as_str()]);
    assert_eq!(find_one_time_codes_on(vec!["https://github.com".into()], None).unwrap().len(), 1);
    assert!(find_logins_on(vec![], None).unwrap().is_empty());

    let identities = autofill_identities().unwrap();
    assert_eq!(
        identities,
        [
            AutofillIdentity::Code { site: "github.com".into(), label: "GitHub (ada)".into(), record: github.clone() },
            AutofillIdentity::Password { site: "github.com".into(), user: "ada".into(), record: github.clone() },
        ]
    );
    lock();
    assert!(matches!(autofill_identities(), Err(KeycoveError::Locked)));
    done(dir);
}

#[test]
fn place_keys_tell_a_locked_phone_where_logins_are() {
    let _serial = serial();
    let dir = fresh_vault();
    let github = login("GitHub", "https://gist.github.com/login", "ada", "pw", Some("JBSWY3DPEHPK3PXP"));
    let bank = save_login(LoginInput {
        id: None,
        title: "Banka".into(),
        username: "ada".into(),
        password: "pw".into(),
        url: None,
        package_name: Some("com.example.bank".into()),
        app_name: None,
        notes: None,
        totp: None,
    })
    .unwrap();
    let keys = login_place_keys().unwrap();
    assert!(keys.windows(2).all(|pair| pair[0] < pair[1]), "{keys:?}");
    for key in ["site:github.com", "word:github", "app:com.example.bank", "word:banka"] {
        assert!(keys.iter().any(|have| have == key), "{key} in {keys:?}");
    }
    let shares = |pages: Vec<String>, app: Option<&str>| {
        let target = place_keys_of(pages, app.map(Into::into));
        target.iter().any(|key| keys.contains(key))
    };
    let requests: [(Vec<String>, Option<&str>); 6] = [
        (vec!["https://github.com".into()], None),
        (vec!["mail.github.com".into(), "https://ads.example.net".into()], Some("com.android.chrome")),
        (vec![], Some("com.example.bank")),
        (vec![], Some("com.github.android")),
        (vec!["https://gitlab.com".into()], None),
        (vec![" ".into()], Some("com.whatsapp")),
    ];
    for (pages, app) in requests {
        let found = !find_logins_on(pages.clone(), app.map(Into::into)).unwrap().is_empty()
            || !find_one_time_codes_on(pages.clone(), app.map(Into::into)).unwrap().is_empty();
        if found {
            assert!(shares(pages.clone(), app), "{pages:?} {app:?}");
        }
    }
    assert!(!shares(vec!["https://gitlab.com".into()], None));
    assert!(!shares(vec![], Some("com.whatsapp")));
    // The browser's package doesn't count with a page; the app's does without one.
    assert_eq!(place_keys_of(vec![" github.com ".into()], Some("com.android.chrome".into())), ["name:github", "site:github.com"]);
    assert!(place_keys_of(vec![], Some("com.example.bank".into())).contains(&"app:com.example.bank".to_owned()));

    // Trashed, it is nowhere.
    trash_items(vec![github, bank]).unwrap();
    assert!(login_place_keys().unwrap().is_empty());
    lock();
    assert!(matches!(login_place_keys(), Err(KeycoveError::Locked)));
    assert!(!place_keys_of(vec!["github.com".into()], None).is_empty());
    done(dir);
}

#[test]
fn the_watch_payloads_keep_the_link_and_add_the_parsed_code() {
    let _serial = serial();
    let dir = fresh_vault();
    login("GitHub", "https://github.com", "ada", "pw", Some("otpauth://totp/GitHub:ada?secret=JBSWY3DPEHPK3PXP&digits=8&period=60&algorithm=SHA256"));

    let codes = watch_codes().unwrap();
    assert_eq!(codes.len(), 1);
    assert_eq!((codes[0].secret.as_str(), codes[0].algorithm.as_str(), codes[0].digits, codes[0].period), ("JBSWY3DPEHPK3PXP", "SHA256", 8, 60));

    let wear: serde_json::Value = serde_json::from_str(&watch_codes_json().unwrap()).unwrap();
    let first = &wear.as_array().unwrap()[0];
    assert!(first["uri"].as_str().unwrap().starts_with("otpauth://totp/"));
    assert_eq!(first["digits"], 8);
    assert_eq!(first["period"], 60);
    assert_eq!(first["algorithm"], "SHA256");

    let phone: serde_json::Value = serde_json::from_str(&watch_payload(Some(0xFF7262FF)).unwrap()).unwrap();
    assert_eq!(phone["accent"], 0x7262FF);
    assert_eq!(phone["codes"][0]["uri"], first["uri"]);
    let plain: serde_json::Value = serde_json::from_str(&watch_payload(None).unwrap()).unwrap();
    assert!(plain.get("accent").is_none());
    done(dir);
}

#[test]
fn cards_are_grouped_by_bank_and_titles_get_an_initial() {
    let _serial = serial();
    let dir = fresh_vault();
    let mut card = new_item("card".into()).unwrap();
    card.title = "Everyday".into();
    card.card.number = "4111111111111111".into();
    save_item(card).unwrap();
    let base = items().unwrap().into_iter().find(|item| item.kind == "card").unwrap();
    let with = |issuer: Option<&str>, title: &str| {
        let mut item = base.clone();
        item.title = title.into();
        item.card.as_mut().unwrap().issuer = issuer.map(Into::into);
        item
    };
    let groups = group_cards(vec![with(Some("zeta "), "1"), with(None, "2"), with(Some("Alpha"), "3"), with(Some("ZETA"), "4")]);
    let names: Vec<_> = groups.iter().map(|group| group.name.as_str()).collect();
    assert_eq!(names, ["Alpha", "zeta", ""]);
    assert_eq!(groups[1].items.iter().map(|item| item.title.as_str()).collect::<Vec<_>>(), ["1", "4"]);

    assert_eq!(initial("  github".into()).as_deref(), Some("G"));
    assert_eq!(initial("ıstanbul".into()).as_deref(), Some("I"));
    assert_eq!(initial("2fa".into()).as_deref(), Some("2"));
    assert_eq!(initial("--".into()), None);
    done(dir);
}

#[test]
fn a_profile_setup_can_be_left_for_where_it_came_from() {
    let root = std::env::temp_dir().join(format!("keycove-mobile-setup-{}", ItemId::generate().unwrap()));
    let root_text = root.to_string_lossy().into_owned();
    let first = active_profile(root_text.clone());
    assert!(profile_setup_back(root_text.clone()).is_none());

    let work = add_profile(root_text.clone(), "Work".into()).unwrap();
    begin_profile_setup(root_text.clone(), work.id.clone()).unwrap();
    switch_profile(root_text.clone(), work.id.clone()).unwrap();
    assert_eq!(profile_setup_back(root_text.clone()).map(|profile| profile.id), Some(first.id.clone()));

    let cancelled = cancel_profile_setup(root_text.clone(), false).unwrap();
    assert_eq!(cancelled.open.id, first.id);
    assert_eq!(cancelled.removed.as_deref(), Some(work.id.as_str()));
    assert_eq!(profiles(root_text.clone()).len(), 1);

    // A profile that got a vault stays.
    let home = add_profile(root_text.clone(), "Home".into()).unwrap();
    begin_profile_setup(root_text.clone(), home.id.clone()).unwrap();
    switch_profile(root_text.clone(), home.id.clone()).unwrap();
    let cancelled = cancel_profile_setup(root_text.clone(), true).unwrap();
    assert_eq!((cancelled.open.id, cancelled.removed), (first.id, None));
    assert_eq!(profiles(root_text).len(), 2);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn shreds_a_file_and_remembers_the_email_and_audit_answers() {
    let _serial = serial();
    let dir = fresh_vault();
    let file = dir.join("export.csv");
    std::fs::write(&file, b"secret,values").unwrap();
    shred_file(file.to_string_lossy().into_owned()).unwrap();
    assert!(!file.exists());
    shred_file(file.to_string_lossy().into_owned()).unwrap();

    // Nothing asked yet: every address is still to check.
    assert!(email_results().is_empty());
    assert_eq!(email_remaining(vec!["a@example.com".into(), "b@example.com".into()]).len(), 2);

    let weak = login("Weak", "weak.com", "ada", "password", None);
    let report = security_audit(None).unwrap();
    assert!(report.items.iter().any(|issue| issue.item.id == weak && issue.weak_since.is_some()));
    assert!(report.ignored.is_empty());
    set_audit_ignored(weak.clone(), true).unwrap();
    set_audit_ignored(weak.clone(), true).unwrap();
    let report = security_audit(None).unwrap();
    assert!(report.items.iter().all(|issue| issue.item.id != weak));
    assert_eq!(report.ignored.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), [weak.as_str()]);
    set_audit_ignored(weak.clone(), false).unwrap();
    assert!(security_audit(None).unwrap().ignored.is_empty());

    assert_eq!(site_icon_look("not an icon".into()), "inset");
    assert_eq!(watch_icon("not an icon".into(), 48), None);
    done(dir);
}
