// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::*;

const EC_CERT: &str = include_str!("../../../keycove-cert/testdata/ec.crt");
const EC_KEY: &str = include_str!("../../../keycove-cert/testdata/ec.key");
const RSA_CERT: &str = include_str!("../../../keycove-cert/testdata/rsa.crt");
const RSA_KEY: &str = include_str!("../../../keycove-cert/testdata/rsa-pkcs1.key");

fn field<'a>(info: &'a KindInfo, key: &str) -> &'a EditorField {
    info.fields.iter().find(|field| field.key == key).unwrap_or_else(|| panic!("{} has no {key}", info.kind))
}

#[test]
fn describes_every_kind_like_the_desktop_editor() {
    let all = kinds();
    assert_eq!(all.len(), 15);
    assert_eq!(all.iter().filter(|kind| kind.addable).count(), 13);
    assert_eq!(all.iter().filter(|kind| kind.technical).count(), 6);
    let section: Vec<&str> = all.iter().filter(|kind| kind.goes_in_section).map(|kind| kind.kind.as_str()).collect();
    assert_eq!(section, ["server", "ssh_key", "wallet", "api_key", "license", "certificate", "passkey"]);
    for info in &all {
        assert_eq!(info.fields.last().map(|field| field.key.as_str()), Some("notes"), "{}", info.kind);
        assert!(info.fields.iter().any(|field| field.key == "title"), "{}", info.kind);
        assert_eq!(parse_kind(&info.kind).map(kind_key).ok().as_deref(), Some(info.kind.as_str()));
        assert!(!info.name.is_empty() && !info.plural.is_empty() && !info.glyph.is_empty());
    }
    let login = kind_info("login".into()).unwrap();
    let keys: Vec<&str> = login.fields.iter().map(|field| field.key.as_str()).collect();
    assert_eq!(keys, ["title", "username", "password", "url", "totp", "backup_codes", "notes"]);
    assert!(login.uses_url_match && login.uses_apps && login.uses_totp && field(&login, "password").generate);
    assert!(field(&login, "password").hidden && field(&login, "backup_codes").multiline);

    let card = kind_info("card".into()).unwrap();
    assert_eq!(card.fields[0].key, "card.number");
    assert_eq!(card.fields[0].input, "card_number");
    assert_eq!(field(&card, "card.cvv").input, "card_cvv");
    assert_eq!(card.fields[5].key, "title");

    let server = kind_info("server".into()).unwrap();
    let protocol = field(&server, "value.protocol");
    assert_eq!(protocol.style, "choice");
    assert_eq!(protocol.options[0].key, "ssh");
    assert!(field(&server, "value.host").mono);
    assert_eq!(field(&server, "username").label, "Username");
    let database = field(&server, "value.database");
    assert!(database.protocols.contains(&"mysql".to_owned()) && !database.protocols.contains(&"ssh".to_owned()));
    assert!(field(&server, "value.port").protocols.is_empty());

    let certificate = kind_info("certificate".into()).unwrap();
    assert!(!field(&certificate, "password").generate);
    assert!(field(&certificate, "value.certificate").loads_file);
    assert!(field(&certificate, "value.private_key").hidden);
    let ssh = kind_info("ssh_key".into()).unwrap();
    assert_eq!(field(&ssh, "value.private_key").style, "secret_block");
    assert_eq!(field(&ssh, "password").label, "Passphrase");
    let authenticator = kind_info("authenticator".into()).unwrap();
    assert!(authenticator.requires_totp && authenticator.uses_account && !authenticator.uses_password);
    assert!(kind_info("nope".into()).is_none());

    assert_eq!(field_kinds().len(), 7);
    assert!(check_field_value("email".into(), "nope".into()).is_some());
    assert!(check_field_value("email".into(), "a@b.c".into()).is_none());
    assert_eq!(platforms().len(), 5);
    assert_eq!(default_port("postgresql".into()), Some(5432));
}

#[test]
fn reads_card_numbers() {
    let info = card_info("4543 6000 0000 0000".into(), String::new());
    assert_eq!(info.issuer.as_deref(), Some("İş Bankası"));
    assert_eq!(info.network.as_deref(), Some("Visa"));
    assert_eq!(info.kind.as_deref(), Some("credit"));
    assert_eq!(info.suggested_title.as_deref(), Some("İş Bankası Maximum"));
    assert_eq!(info.masked, "•••• •••• •••• 0000");
    assert!(info.complete);
    assert_eq!(info.luhn_valid, info.warning.is_none());
    let valid = card_info("4242424242424242".into(), "x".into());
    assert!(valid.luhn_valid && valid.warning.is_none());
    assert_eq!(valid.formatted, "4242 4242 4242 4242");
    let garanti = card_colors(Some("Garanti BBVA".into()), String::new());
    assert_eq!(garanti.base, 0x00845a);
    assert_eq!(card_kinds().len(), 3);
    assert!(card_input_ok("card_expiry".into(), "08/2".into()));
    assert!(!card_input_ok("card_expiry".into(), "13".into()));
    assert!(!card_input_ok("card_cvv".into(), "12345".into()));
    assert_eq!(tidy_card_expiry("0829".into(), true).as_deref(), Some("08/29"));
}

#[test]
fn makes_wifi_codes_and_connection_commands() {
    assert_eq!(wifi_qr_text("Ev;1".into(), "p:w".into(), "wpa".into(), false), r"WIFI:T:WPA;S:Ev\;1;P:p\:w;;");
    let command = connection_command("ssh".into(), "203.0.113.7".into(), Some(2222), "root".into(), String::new());
    assert_eq!(command.as_deref(), Some("ssh -p 2222 root@203.0.113.7"));
}

#[test]
fn reads_certificates_and_key_files() {
    let fullchain = format!("{EC_CERT}{RSA_CERT}");
    let info = certificate_info(fullchain, String::new(), EC_KEY.into(), String::new());
    assert!(info.error.is_none());
    assert_eq!(info.subject, "keycove.test");
    assert!(info.names.contains(&"www.keycove.test".to_owned()));
    assert_eq!(info.key_check.as_deref(), Some("matches"));
    assert!(!info.validity.is_empty() && !info.validity_label.is_empty());
    let wrong = certificate_info(EC_CERT.into(), RSA_CERT.into(), RSA_KEY.into(), String::new());
    assert_eq!(wrong.key_check.as_deref(), Some("mismatch"));
    assert_eq!(wrong.chain, ["rsa.keycove.test"]);
    assert!(certificate_info("garbage".into(), String::new(), String::new(), String::new()).error.is_some());
    assert_eq!(key_file_text(EC_CERT.as_bytes().to_vec(), "pem".into(), true).unwrap(), EC_CERT.trim());
    assert!(key_file_text(vec![0xff, 0x00], "der".into(), false).is_err());
}

#[test]
fn makes_and_reads_ssh_keys() {
    let made = generate_ssh_key("ed25519".into(), "laptop".into(), "secret words".into()).unwrap();
    assert!(made.private_key.contains("OPENSSH PRIVATE KEY"));
    assert!(made.info.public_key.starts_with("ssh-ed25519 ") && made.info.encrypted);
    let read = inspect_ssh_key(made.private_key.clone(), "secret words".into()).unwrap();
    assert_eq!(read.fingerprint, made.info.fingerprint);
    assert!(inspect_ssh_key(made.private_key, "wrong".into()).is_err());
    assert!(inspect_ssh_key("not a key".into(), String::new()).is_err());
}

#[test]
fn checks_phrases_json_keys_and_passwords() {
    let valid = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
    let check = check_recovery_phrase(valid.into());
    assert_eq!(check.state, "valid");
    assert_eq!(check.words.len(), 12);
    let typo = check_recovery_phrase(valid.replacen("abandon", "abandn", 1));
    assert_eq!((typo.state.as_str(), typo.unknown_word), ("unknown_word", Some(0)));

    let json = r#"{"type":"service_account","project_id":"demo","private_key_id":"0123abcd","client_email":"x@demo.iam.gserviceaccount.com"}"#;
    let key = read_json_key(json.into()).unwrap().unwrap();
    assert_eq!(key.file_name, "demo-0123abcd.json");
    assert!(read_json_key(r#"{"a":1}"#.into()).unwrap().is_none());
    assert!(read_json_key("not json".into()).is_err());

    let mut options = password_options();
    assert_eq!(options.length, 20);
    options.length = 32;
    options.symbols = false;
    let password = generate_password_with(options.clone()).unwrap();
    assert_eq!(password.chars().count(), 32);
    assert!(password.chars().all(char::is_alphanumeric));
    assert_eq!(options_rating(options.clone()).level, "very_strong");
    options.lowercase = false;
    options.uppercase = false;
    options.digits = false;
    assert!(generate_password_with(options).is_err());
    assert_eq!(symbol_presets().len(), 3);
    assert_eq!(all_symbols().len(), 32);
    assert_eq!(password_rating("password".into()).label, "Very common");
    assert!(password_rating("kX9#mQ2$vL7!pR4w-long-and-random".into()).score >= 3);
}
