// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

use super::serial;
use crate::*;

fn fresh_vault() -> std::path::PathBuf {
    lock();
    let dir = std::env::temp_dir().join(format!("keycove-mobile-excluded-{}", ItemId::generate().unwrap()));
    start(dir.to_string_lossy().into_owned(), "en".into());
    create_vault(b"master password".to_vec()).unwrap();
    dir
}

fn done(dir: std::path::PathBuf) {
    lock();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn excluded_apps_are_set_listed_and_removed() {
    let _serial = serial();
    let dir = fresh_vault();
    assert!(excluded_apps().unwrap().is_empty());
    assert!(set_excluded_app("Com.Example.Bank".into(), true, true, true).unwrap());
    assert!(!set_excluded_app("com.example.bank".into(), true, true, true).unwrap());
    assert!(set_excluded_app("com.chat".into(), false, true, false).unwrap());
    assert!(!set_excluded_app("not a package".into(), true, true, true).unwrap());
    let bank = ExcludedAppInfo { package: "com.example.bank".into(), save: true, bubble: true, fill: true };
    let chat = ExcludedAppInfo { package: "com.chat".into(), save: false, bubble: true, fill: false };
    assert_eq!(excluded_apps().unwrap(), [chat.clone(), bank]);

    // A new login in an app excluded from saving: nothing to ask; another app still asks.
    assert!(set_excluded_app("com.example.bank".into(), true, false, false).unwrap());
    let offer = save_offer_on(vec![], Some("com.example.bank".into()), Some("Bank".into()), "ada".into(), "pw".into()).unwrap();
    assert_eq!(offer.action, "none");
    let offer = save_offer_on(vec![], Some("com.chat".into()), Some("Chat".into()), "ada".into(), "pw".into()).unwrap();
    assert_eq!(offer.action, "add");

    // All three off removes it, as does remove.
    assert!(set_excluded_app("com.example.bank".into(), false, false, false).unwrap());
    assert_eq!(excluded_apps().unwrap(), [chat]);
    assert!(remove_excluded_app("COM.CHAT".into()).unwrap());
    assert!(!remove_excluded_app("com.chat".into()).unwrap());
    assert!(excluded_apps().unwrap().is_empty());
    lock();
    assert!(excluded_apps().is_err(), "locked");
    done(dir);
}
