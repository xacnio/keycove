use super::*;
use keycove_core::apps::AppLink;

mod app_linking;
mod cloud_sync;
mod excluded_apps;
mod generator_prefs;
mod kinds_and_tools;
mod passkeys;
mod password_analysis;
mod round4;
mod round5;
mod screen_capture;
mod shared_forms;
mod shared_rules;
mod vault_items;

fn login(title: &str, urls: &[&str], packages: &[&str]) -> Overview {
    let mut overview = Overview::new(ItemKind::Login, title);
    overview.urls = urls.iter().map(|url| (*url).to_owned()).collect();
    overview.apps = packages
        .iter()
        .map(|package| AppLink {
            platform: Platform::Android,
            id: (*package).to_owned(),
            title: String::new(),
            name: String::new(),
        })
        .collect();
    overview
}

#[test]
fn matches_sites_and_apps() {
    use keycove_core::matching::{Reason, fit};
    let reason = |overview: &Overview, page: Option<&str>, app: Option<&str>| {
        fit(overview, &matching::target(page, app)).map(|fit| fit.reason)
    };
    let instagram = login("Instagram", &["https://www.instagram.com/accounts/login"], &[]);
    assert_eq!(reason(&instagram, Some("instagram.com"), Some("com.android.chrome")), Some(Reason::Page));
    assert_eq!(reason(&instagram, Some("m.instagram.com"), None), Some(Reason::Page));
    assert_eq!(reason(&instagram, Some("notinstagram.com"), None), None);
    // An https login is never offered on an http page.
    assert_eq!(reason(&instagram, Some("http://www.instagram.com/"), None), None);
    // In the app, by the site's name in its package.
    assert_eq!(reason(&instagram, None, Some("com.instagram.android")), Some(Reason::AppName));
    assert_eq!(reason(&instagram, None, Some("com.whatsapp")), None);
    assert_eq!(reason(&instagram, Some("  "), Some(" ")), None);

    let bank = login("Banka", &[], &["com.example.bank"]);
    assert_eq!(reason(&bank, None, Some("com.example.bank")), Some(Reason::App));
    assert_eq!(reason(&bank, None, Some("com.example.other")), None);

    // A title alone, as a whole package word.
    let discord = login("Discord", &[], &[]);
    assert_eq!(reason(&discord, None, Some("com.discord")), Some(Reason::Title));
    assert_eq!(reason(&discord, None, Some("com.discordia.game")), None);
}

#[test]
fn card_helpers_agree_with_the_core() {
    assert_eq!(card_expiry_state("01/2000".into()).as_deref(), Some("expired"));
    assert_eq!(card_expiry_state("12 99".into()).as_deref(), Some("valid"));
    assert_eq!(card_expiry_state("13/29".into()), None);
    assert_eq!(card_network_name("amex".into()), "American Express");
    assert_eq!(card_network_name("MIR".into()), "Mir");
    assert_eq!(card_network_name("newcard".into()), "Newcard");
    assert_eq!(card_network_key("American Express".into()).as_deref(), Some("amex"));
    assert_eq!(card_network_key("Bonus".into()), None);
    assert_eq!(printed_card_number("4242424242424242".into(), "4242 4242 4242 4242".into(), false), "•••• •••• •••• 4242");
    let info = card_info("3782 822463 10005".into(), String::new());
    assert_eq!((info.network.as_deref(), info.network_key.as_deref()), (Some("American Express"), Some("amex")));
    assert_eq!(info.masked, "•••• •••••• •0005");
}

#[test]
fn categories_and_sorts_are_read_from_the_apps_keys() {
    assert_eq!(normalize_category("favorites".into()), "fav");
    assert_eq!(normalize_category("login".into()), "kind:login");
    assert_eq!(normalize_category("tag: Work / Db ".into()), "tag:Work/Db");
    assert_eq!(normalize_category("nonsense".into()), "all");
    let order = category_order();
    assert_eq!(order.everyday[..3], ["kind:login", "otp", "kind:passkey"]);
    assert_eq!(order.technical.first().map(String::as_str), Some("kind:server"));
    assert!(query_matches("is ali".into(), vec!["İş Bankası".into(), "ali@example.com".into()]));
    assert!(!query_matches("is veli".into(), vec!["İş Bankası".into(), "ali@example.com".into()]));
}

#[test]
fn ids_round_trip() {
    let id = ItemId::generate().unwrap();
    assert_eq!(parse_id(&id.to_string()).unwrap(), id);
    assert!(parse_id("zz").is_err());
    assert!(parse_id(&"g".repeat(32)).is_err());
}

/// The vault is one per process: the tests that use it take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The whole flow on one vault.
#[test]
fn create_fill_backup_and_join() {
    let _serial = serial();
    lock();
    let dir = std::env::temp_dir().join(format!("keycove-mobile-test-{}", ItemId::generate().unwrap()));
    start(dir.to_string_lossy().into_owned(), "en".into());
    assert!(!has_vault());
    let secret_key = create_vault(b"correct horse".to_vec()).unwrap();
    assert!(has_vault() && is_unlocked());
    assert_eq!(normalize_secret_key(secret_key.to_lowercase()).as_deref(), Some(secret_key.as_str()));

    let id = save_login(LoginInput {
        id: None,
        title: String::new(),
        username: "ada@example.com".into(),
        password: "first-password".into(),
        url: Some("accounts.example.com".into()),
        package_name: Some("com.example.app".into()),
        app_name: Some("Example".into()),
        notes: None,
        totp: Some("JBSWY3DPEHPK3PXP".into()),
    })
    .unwrap();
    let listed = items().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].title, "Example");
    assert_eq!(listed[0].urls, ["https://accounts.example.com"]);
    assert_eq!(listed[0].packages, ["com.example.app"]);
    assert!(listed[0].has_totp);

    assert_eq!(find_logins(Some("login.example.com".into()), None).unwrap().len(), 1);
    assert_eq!(find_logins(None, Some("com.example.app".into())).unwrap().len(), 1);
    assert!(find_logins(Some("example.org".into()), None).unwrap().is_empty());

    let filled = credentials(id.clone(), true).unwrap();
    assert_eq!(filled.username, "ada@example.com");
    assert_eq!(filled.password, "first-password");
    assert_eq!(filled.totp.map(|code| code.len()), Some(6));
    let code = totp_code(id.clone()).unwrap().unwrap();
    assert!(code.remaining >= 1 && code.remaining <= 30);

    // Changing the password keeps the old one in the history.
    save_login(LoginInput {
        id: Some(id.clone()),
        title: "Example".into(),
        username: "ada@example.com".into(),
        password: "second-password".into(),
        url: None,
        package_name: None,
        app_name: None,
        notes: Some("note".into()),
        totp: None,
    })
    .unwrap();
    let detail = item_detail(id.clone()).unwrap();
    assert_eq!(detail.password, "second-password");
    assert_eq!(detail.notes, "note");
    assert!(detail.fields.iter().any(|field| field.key == "password" && field.hidden));

    let backup = export_backup().unwrap();
    assert!(is_backup(backup.clone()));
    let vault_key = vault_key().unwrap();

    lock();
    assert!(!is_unlocked());
    assert!(matches!(items(), Err(KeycoveError::Locked)));
    assert!(matches!(unlock(b"wrong".to_vec(), secret_key.clone()), Err(KeycoveError::WrongCredentials)));
    unlock(b"correct horse".to_vec(), secret_key.clone()).unwrap();
    lock();
    unlock_with_key(vault_key).unwrap();
    assert_eq!(items().unwrap().len(), 1);

    // Another phone joins from the backup.
    delete_vault().unwrap();
    assert!(!has_vault());
    join_from_backup(backup, b"correct horse".to_vec(), secret_key).unwrap();
    assert_eq!(item_detail(id.clone()).unwrap().password, "second-password");

    trash_item(id).unwrap();
    assert!(items().unwrap().is_empty());
    lock();
    let _ = std::fs::remove_dir_all(dir);
}

/// Another vault from Drive takes this one's place only once its credentials opened it.
#[test]
fn replaces_the_vault_with_another() {
    let _serial = serial();
    lock();
    let dir = std::env::temp_dir().join(format!("keycove-mobile-test-{}", ItemId::generate().unwrap()));
    start(dir.to_string_lossy().into_owned(), "en".into());
    let theirs_key = create_vault(b"their password".to_vec()).unwrap();
    let theirs_id = vault_id().unwrap();
    save_login(LoginInput {
        id: None,
        title: "Theirs".into(),
        username: "a".into(),
        password: "b".into(),
        url: None,
        package_name: None,
        app_name: None,
        notes: None,
        totp: None,
    })
    .unwrap();
    let snapshot = export_backup().unwrap();
    delete_vault().unwrap();

    let ours_key = create_vault(b"our password".to_vec()).unwrap();
    assert!(check_master_password(b"our password".to_vec(), ours_key.clone()).unwrap());
    assert!(!check_master_password(b"nope".to_vec(), ours_key).unwrap());
    assert!(stage_vault_replacement(snapshot.clone(), b"wrong".to_vec(), theirs_key.clone()).is_err());
    assert!(matches!(finish_vault_replacement(), Err(KeycoveError::Failed(_))));
    assert!(items().unwrap().is_empty());

    stage_vault_replacement(snapshot, b"their password".to_vec(), theirs_key.clone()).unwrap();
    finish_vault_replacement().unwrap();
    assert_eq!(vault_id(), Some(theirs_id));
    assert_eq!(items().unwrap()[0].title, "Theirs");
    lock();
    unlock(b"their password".to_vec(), theirs_key).unwrap();
    lock();
    let _ = std::fs::remove_dir_all(dir);
}

/// A vault file put back to an older copy is noticed once at the next unlock; the mark then follows it.
#[test]
fn an_older_copy_of_the_vault_is_noticed_once() {
    let _serial = serial();
    lock();
    let dir = std::env::temp_dir().join(format!("keycove-mobile-test-{}", ItemId::generate().unwrap()));
    start(dir.to_string_lossy().into_owned(), "en".into());
    create_vault_password_only(b"correct horse battery staple".to_vec()).unwrap();
    let add = |title: &str| {
        save_login(LoginInput {
            id: None,
            title: title.into(),
            username: "ada".into(),
            password: "pw".into(),
            url: None,
            package_name: None,
            app_name: None,
            notes: None,
            totp: None,
        })
        .unwrap();
    };
    add("One");
    lock();
    let path = dir.join(VAULT_FILE);
    let old = std::fs::read(&path).unwrap();
    unlock_password_only(b"correct horse battery staple".to_vec()).unwrap();
    assert_eq!(take_rollback_notice(), None);
    add("Two");
    add("Three");
    lock();

    std::fs::write(&path, &old).unwrap();
    unlock_password_only(b"correct horse battery staple".to_vec()).unwrap();
    // Unlocked elsewhere (an iOS extension) and locked again: the app still hears of it.
    lock();
    unlock_password_only(b"correct horse battery staple".to_vec()).unwrap();
    let notice = take_rollback_notice().expect("an older copy");
    assert!(notice.now < notice.was);
    assert_eq!(take_rollback_notice(), None);
    lock();
    // Kept on purpose: it isn't noticed again.
    unlock_password_only(b"correct horse battery staple".to_vec()).unwrap();
    assert_eq!(take_rollback_notice(), None);

    delete_vault().unwrap();
    assert!(!dir.join("vault.mark").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
