// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

use super::serial;
use crate::*;

fn fresh_vault() -> (std::path::PathBuf, String) {
    lock();
    let dir = std::env::temp_dir().join(format!("keycove-mobile-generator-{}", ItemId::generate().unwrap()));
    start(dir.to_string_lossy().into_owned(), "en".into());
    let key = create_vault(b"master password".to_vec()).unwrap();
    (dir, key)
}

fn done(dir: std::path::PathBuf) {
    lock();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_history_keeps_copied_passwords_until_turned_off() {
    let _serial = serial();
    let (dir, key) = fresh_vault();
    let defaults = settings_defaults();
    assert_eq!(defaults.generator_history_hours, 24);
    assert_eq!(defaults.generator_history_choices, [1, 24, 168, 720, 0]);
    assert_eq!(generator_history_hours(), 24);
    assert!(generator_history().unwrap().is_empty());

    assert!(remember_generated("first".into()).unwrap());
    assert!(remember_generated("second".into()).unwrap());
    // Repeating the newest only bumps its time.
    assert!(remember_generated("second".into()).unwrap());
    assert!(!remember_generated(String::new()).unwrap());
    let listed = generator_history().unwrap();
    assert_eq!(listed.iter().map(|entry| entry.password.as_str()).collect::<Vec<_>>(), ["second", "first"]);
    assert!(listed[0].at_ms >= listed[1].at_ms && listed[0].id.len() == 32);

    assert!(forget_generated(listed[1].id.clone()).unwrap());
    assert!(!forget_generated(listed[1].id.clone()).unwrap());
    assert_eq!(generator_history().unwrap().len(), 1);

    // Kept across a lock.
    lock();
    assert!(generator_history().is_err());
    assert_eq!(generator_history_hours(), 24);
    unlock(b"master password".to_vec(), key).unwrap();
    assert_eq!(generator_history().unwrap().len(), 1);

    // Unknown values snap to the default; off clears and records nothing.
    assert!(set_generator_history_hours(168).unwrap());
    assert_eq!(generator_history_hours(), 168);
    assert!(set_generator_history_hours(5).unwrap());
    assert_eq!(generator_history_hours(), 24);
    assert!(set_generator_history_hours(0).unwrap());
    assert!(generator_history().unwrap().is_empty());
    assert!(!remember_generated("third".into()).unwrap());
    assert!(set_generator_history_hours(1).unwrap());
    assert!(remember_generated("fourth".into()).unwrap());
    assert!(clear_generated().unwrap());
    assert!(!clear_generated().unwrap());
    assert!(generator_history().unwrap().is_empty());
    done(dir);
}

#[test]
fn templates_save_apply_and_match() {
    let _serial = serial();
    let (dir, _) = fresh_vault();
    let options = |length: u32, symbols: &str| PasswordOptions { length, symbol_chars: symbols.into(), ..password_options() };

    let bank = save_generator_template(" Bank ".into(), options(16, "-_")).unwrap();
    let pin = save_generator_template("pin".into(), PasswordOptions { lowercase: false, uppercase: false, symbols: false, ..options(6, "") }).unwrap();
    assert!(save_generator_template("  ".into(), options(16, "")).is_err());
    // Same name in any case overwrites.
    assert_eq!(save_generator_template("BANK".into(), options(18, "_-")).unwrap(), bank);
    let listed = generator_templates().unwrap();
    assert_eq!(listed.iter().map(|template| template.name.as_str()).collect::<Vec<_>>(), ["BANK", "pin"]);
    assert_eq!((listed[0].options.length, listed[0].options.symbol_chars.as_str()), (18, "-_"));

    // Matches when the options yield the same passwords, symbols in any order.
    assert_eq!(generator_template_matching(options(18, "_-")), Some(bank.clone()));
    assert_eq!(generator_template_matching(options(19, "_-")), None);
    assert_eq!(
        generator_template_matching(PasswordOptions { lowercase: false, uppercase: false, symbols: false, ..options(6, "!") }),
        Some(pin.clone())
    );

    assert!(rename_generator_template(bank.clone(), "Shop".into()).is_ok_and(|changed| changed));
    assert!(rename_generator_template(bank.clone(), "PIN".into()).is_err());
    assert!(delete_generator_template(pin.clone()).unwrap());
    assert!(!delete_generator_template(pin).unwrap());
    assert_eq!(generator_templates().unwrap().len(), 1);
    lock();
    assert!(generator_templates().is_err());
    assert_eq!(generator_template_matching(options(18, "-_")), None);
    done(dir);
}
