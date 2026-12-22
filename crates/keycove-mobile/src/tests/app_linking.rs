// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! "Link on pick": a login filled into an app remembers the app.

use super::serial;
use crate::*;

#[test]
fn a_login_picked_for_an_app_is_linked_to_it_once() {
    let _serial = serial();
    lock();
    let dir = std::env::temp_dir().join(format!("keycove-mobile-link-{}", ItemId::generate().unwrap()));
    start(dir.to_string_lossy().into_owned(), "en".into());
    create_vault(b"master password".to_vec()).unwrap();

    let id = save_login(LoginInput {
        id: None,
        title: "Instagram".into(),
        username: "ada".into(),
        password: "secret".into(),
        url: Some("https://instagram.com".into()),
        package_name: None,
        app_name: None,
        notes: None,
        totp: None,
    })
    .unwrap();
    let note = with_vault(|vault| Ok(vault.add(Overview::new(ItemKind::Note, "Instagram"), &Details::default())?.to_string())).unwrap();
    let item = |id: &str| items().unwrap().into_iter().find(|item| item.id == id).unwrap();
    let before = item(&id).updated_at;

    assert!(link_app(id.clone(), "android".into(), "com.instagram.android".into(), "Instagram".into(), String::new()).unwrap());
    assert_eq!(item(&id).packages, ["com.instagram.android"]);
    assert_eq!(item(&id).updated_at, before, "quiet: last changed stays");
    let link = with_vault(|vault| Ok(vault.entry(parse_id(&id)?).unwrap().overview.apps.clone())).unwrap();
    assert_eq!(link[0].name, "Instagram");
    assert!(link[0].title.is_empty());
    // Now it matches by the link.
    let found = find_logins(None, Some("com.instagram.android".into())).unwrap();
    assert_eq!(found.first().map(|item| item.id.as_str()), Some(id.as_str()));

    // Already linked (any case, spaces), blank, not a login: nothing changes.
    assert!(!link_app(id.clone(), " Android ".into(), " COM.instagram.ANDROID ".into(), String::new(), String::new()).unwrap());
    assert!(!link_app(id.clone(), "android".into(), "  ".into(), "x".into(), String::new()).unwrap());
    assert!(!link_app(note.clone(), "android".into(), "com.instagram.android".into(), String::new(), String::new()).unwrap());
    assert_eq!(item(&id).packages, ["com.instagram.android"]);
    assert!(link_app(id.clone(), "symbian".into(), "com.x".into(), String::new(), String::new()).is_err());
    assert!(link_app("nope".into(), "android".into(), "com.x".into(), String::new(), String::new()).is_err());

    lock();
    assert!(matches!(link_app(id, "android".into(), "com.y".into(), String::new(), String::new()), Err(KeycoveError::Locked)));
    let _ = std::fs::remove_dir_all(dir);
}
