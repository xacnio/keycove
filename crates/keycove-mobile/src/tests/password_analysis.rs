//! The "Try a password" checker through the phones' API: findings, crack times, reuse.

use super::serial;
use crate::*;

#[test]
fn analysis_explains_the_rating() {
    let analysis = password_analysis("Galatasaray1905!".into());
    let rating = password_rating("Galatasaray1905!".into());
    assert_eq!((analysis.rating.level.as_str(), analysis.rating.bits), (rating.level.as_str(), rating.bits));
    assert_eq!(analysis.rating.crack_time, rating.crack_time);
    assert_eq!(analysis.crack_offline_fast, rating.crack_time);
    assert_eq!(
        analysis.findings,
        [
            "Contains a common word: guessing tools try these first.",
            "Contains a year: years are among the first things tried.",
            "A capital letter only at the start is predictable: add capitals elsewhere too.",
            "Digits or symbols only at the end are predictable: spread them through it.",
        ]
    );

    let weak = password_analysis("aaaaaaa".into());
    assert!(weak.findings.contains(&"Shorter than 12 characters.".to_owned()));
    assert_eq!((weak.crack_online.as_str(), weak.crack_offline_fast.as_str()), ("1 minute", "instantly"));

    let strong = password_analysis("v7#Lq9!xT2@mR5$kW8^zP3&n".into());
    assert!(strong.findings.is_empty());
    assert_eq!(strong.crack_offline_fast, "centuries");
    assert_eq!(strong.crack_online, "centuries");

    assert!(password_analysis(String::new()).findings.is_empty());
}

#[test]
fn the_generator_says_its_crack_time() {
    let mut options = password_options();
    assert_eq!(options_rating(options.clone()).crack_time, "centuries");
    options.length = 4;
    options.uppercase = false;
    options.symbols = false;
    options.lowercase = false;
    // Four digits: 2^12.3 guesses, gone at once even online.
    assert_eq!(options_rating(options).crack_time, "instantly");
    assert_eq!(bits_rating(40.).crack_time, "54 seconds");
}

#[test]
fn reuse_counts_the_vaults_logins() {
    let _serial = serial();
    lock();
    // Locked (or not started): nothing to compare with.
    assert_eq!(password_use_count("shared pass".into()), 0);
    let dir = std::env::temp_dir().join(format!("keycove-mobile-reuse-{}", ItemId::generate().unwrap()));
    start(dir.to_string_lossy().into_owned(), "en".into());
    create_vault(b"master password".to_vec()).unwrap();
    let add = |title: &str, password: &str| {
        let details = Details { password: Some(SecretString::new(password)), ..Details::default() };
        with_vault(|vault| Ok(vault.add(Overview::new(ItemKind::Login, title), &details)?.to_string())).unwrap()
    };
    add("A", "shared pass");
    let b = add("B", "shared pass");
    add("C", "another one");
    assert_eq!(password_use_count("shared pass".into()), 2);
    assert_eq!(password_use_count("another one".into()), 1);
    assert_eq!(password_use_count("Shared pass".into()), 0);
    trash_item(b).unwrap();
    assert_eq!(password_use_count("shared pass".into()), 1);
    lock();
    assert_eq!(password_use_count("shared pass".into()), 0);
    let _ = std::fs::remove_dir_all(dir);
}
