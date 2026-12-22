// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::model::Attachment;
use serde_json::json;

fn s(text: &str) -> Option<SecretString> {
    Some(SecretString::new(text))
}

/// Saves the form unchanged but for `edit`.
fn edit(overview: &Overview, details: &Details, change: impl FnOnce(&mut ItemForm)) -> (Overview, Details) {
    let mut form = form_of(overview, details);
    change(&mut form);
    build(&form, Some((overview, details))).unwrap()
}

fn unknown(extra: &mut crate::model::Extra) {
    extra.insert("from_newer_keycove".into(), json!({"kept": [1, 2]}));
}

#[test]
fn an_imported_identity_keeps_what_the_form_does_not_show() {
    let mut overview = Overview::new(ItemKind::Identity, "Me");
    unknown(&mut overview.extra);
    let mut identity = Identity {
        full_name: s("Ada Lovelace"),
        email: s("ada@example.com"),
        birth_date: s("1815-12-10"),
        national_id: s("12345678901"),
        ..Identity::default()
    };
    unknown(&mut identity.extra);
    let mut details = Details { identity: Some(identity), notes: s("old notes"), ..Details::default() };
    unknown(&mut details.extra);
    details.files.push(Attachment { id: "0".repeat(32), name: "scan.pdf".into(), size: 3, added_at: 1 });

    // A form without birth date or ID number fields changes the e-mail.
    let (after, kept) = edit(&overview, &details, |form| form.identity.email = " ada@lovelace.org ".into());
    let identity = kept.identity.as_ref().unwrap();
    assert_eq!(identity.email.as_ref().unwrap().expose(), "ada@lovelace.org");
    assert_eq!(identity.birth_date.as_ref().unwrap().expose(), "1815-12-10");
    assert_eq!(identity.national_id.as_ref().unwrap().expose(), "12345678901");
    assert_eq!(identity.extra, details.identity.as_ref().unwrap().extra);
    assert_eq!(kept.extra, details.extra);
    assert_eq!(kept.files, details.files);
    assert_eq!(after.extra["from_newer_keycove"], json!({"kept": [1, 2]}));
    assert_eq!(after.subtitle, "ada@lovelace.org");
    assert_eq!(after.created_at, overview.created_at);
}

#[test]
fn a_card_keeps_its_extra_and_unknown_values() {
    let overview = Overview::new(ItemKind::Card, "Bonus");
    let mut card = Card { number: s("4111 1111 1111 1111"), expiry: s("08/29"), cvv: s("123"), ..Card::default() };
    unknown(&mut card.extra);
    // Values and a username the card form has no field for (from an import).
    let mut details = Details { card: Some(card), username: s("imported"), ..Details::default() };
    details.values.insert("loyalty".into(), SecretString::new("A-17"));
    let (after, kept) = edit(&overview, &details, |form| form.card.holder = "ADA LOVELACE".into());
    let card = kept.card.as_ref().unwrap();
    assert_eq!(card.extra, details.card.as_ref().unwrap().extra);
    assert_eq!(card.holder.as_ref().unwrap().expose(), "ADA LOVELACE");
    assert_eq!(card.number.as_ref().unwrap().expose(), "4111 1111 1111 1111");
    assert_eq!(kept.value("loyalty"), "A-17");
    assert_eq!(kept.username.as_ref().unwrap().expose(), "imported");
    assert_eq!(after.subtitle, "•••• 1111");
}

#[test]
fn a_secure_note_keeps_its_backup_codes_and_login_values() {
    let overview = Overview::new(ItemKind::Note, "Recovery");
    let details = Details {
        notes: s("keep me"),
        username: s("someone"),
        password: s("hunter22"),
        backup_codes: BackupCode::parse("1111\n2222", &[]),
        ..Details::default()
    };
    let mut details = details;
    details.backup_codes[0].used_at = Some(42);
    let (_, kept) = edit(&overview, &details, |form| form.notes = "changed".into());
    assert_eq!(kept.notes.as_ref().unwrap().expose(), "changed");
    assert_eq!(kept.backup_codes, details.backup_codes);
    assert_eq!(kept.username, details.username);
    assert_eq!(kept.password, details.password);
    assert!(kept.password_history.is_empty());
}

#[test]
fn a_login_keeps_unknown_extra_and_its_totp_as_it_was() {
    let mut overview = Overview::new(ItemKind::Login, "Kick");
    overview.urls = vec!["https://kick.com".into()];
    unknown(&mut overview.extra);
    overview.set_icon(Some("iVBOR"));
    let mut details = Details {
        username: s("ada"),
        password: s("first password"),
        totp: Some(Totp::from_secret("JBSWY3DPEHPK3PXP").unwrap()),
        ..Details::default()
    };
    unknown(&mut details.extra);
    let (after, kept) = edit(&overview, &details, |form| form.notes = "n".into());
    assert_eq!(after.extra, overview.extra, "icon and unknown data stay");
    assert_eq!(kept.extra, details.extra);
    // The link shows the title as the issuer; saved unchanged, the TOTP keeps having none.
    assert_eq!(kept.totp, details.totp);
    assert!(after.has_totp);
    assert_eq!(kept.password, details.password);
    assert!(kept.password_history.is_empty());

    // A new password goes to the end of the history; a new site drops the old icon.
    let (after, kept) = edit(&overview, &details, |form| {
        form.password = "second password".into();
        form.urls = vec!["https://other.example".into()];
    });
    assert_eq!(kept.password.as_ref().unwrap().expose(), "second password");
    assert_eq!(kept.password_history.last().unwrap().password.expose(), "first password");
    assert_eq!(after.icon(), None);
}

#[test]
fn technical_values_the_kind_owns_are_replaced_and_others_kept() {
    let overview = Overview::new(ItemKind::Wifi, "Home");
    let mut details = Details { password: s("wifi pass"), ..Details::default() };
    details.values.insert("ssid".into(), SecretString::new("Home"));
    details.values.insert("security".into(), SecretString::new("wpa"));
    details.values.insert("band".into(), SecretString::new("5 GHz"));
    let (after, kept) = edit(&overview, &details, |form| {
        form.values.insert("hidden".into(), "yes".into());
    });
    assert_eq!(kept.value("band"), "5 GHz");
    assert_eq!(kept.value("hidden"), "yes");
    assert_eq!(kept.value("ssid"), "Home");
    assert_eq!(after.subtitle, "WPA / WPA2 / WPA3");

    let (_, kept) = edit(&overview, &details, |form| {
        form.values.remove("ssid");
    });
    assert_eq!(kept.value("ssid"), "", "an emptied value goes");
}

#[test]
fn new_items_and_their_errors() {
    let mut form = ItemForm::new(ItemKind::Login);
    assert_eq!(build(&form, None).unwrap_err().key, "title");
    form.urls = vec!["https://accounts.google.com/x, https://mail.google.com".into()];
    form.username = "  ada  ".into();
    let (overview, details) = build(&form, None).unwrap();
    assert_eq!(overview.title, "Google");
    assert_eq!(overview.urls.len(), 2);
    assert_eq!(overview.subtitle, "ada");
    assert_eq!(details.username.as_ref().unwrap().expose(), "ada");

    let mut authenticator = ItemForm::new(ItemKind::Authenticator);
    authenticator.title = "Bank".into();
    assert_eq!(build(&authenticator, None).unwrap_err().key, "totp");
    authenticator.totp = "not base32 !".into();
    assert_eq!(build(&authenticator, None).unwrap_err().key, "totp");

    let mut server = ItemForm::new(ItemKind::Server);
    server.values.insert("host".into(), "db.example.com".into());
    server.values.insert("port".into(), "99999".into());
    assert_eq!(build(&server, None).unwrap_err().key, "value.port");
    server.values.insert("port".into(), "2222".into());
    let (overview, _) = build(&server, None).unwrap();
    assert_eq!(overview.title, "db.example.com");

    let mut card = ItemForm::new(ItemKind::Card);
    card.card.number = "4111111111111111".into();
    card.card.expiry = "13/29".into();
    assert_eq!(build(&card, None).unwrap_err().key, "card.expiry");

    let mut note = ItemForm::new(ItemKind::Note);
    note.title = "x".into();
    note.custom_fields.push(FieldForm { name: String::new(), value: "nope".into(), kind: FieldKind::Email });
    let error = build(&note, None).unwrap_err();
    assert_eq!(error.key, "field.0");
    assert_eq!(error.message, check_field(FieldKind::Email, "", "nope").unwrap());
}

#[test]
fn an_existing_item_keeps_its_kind() {
    let overview = Overview::new(ItemKind::Note, "n");
    let details = Details::default();
    let mut form = form_of(&overview, &details);
    form.kind = ItemKind::Login;
    let (after, _) = build(&form, Some((&overview, &details))).unwrap();
    assert_eq!(after.kind, ItemKind::Note);
}

#[test]
fn switching_kind_keeps_what_both_have() {
    let mut form = ItemForm::new(ItemKind::Login);
    form.title = "t".into();
    form.username = "u".into();
    form.password = "p".into();
    form.urls = vec!["https://a.com".into()];
    form.totp = "JBSWY3DPEHPK3PXP".into();
    form.tags = vec!["Work".into()];
    let server = switch_kind(&form, ItemKind::Server);
    assert_eq!((server.title.as_str(), server.username.as_str(), server.password.as_str()), ("t", "u", "p"));
    assert!(server.urls.is_empty() && server.totp.is_empty());
    assert_eq!(server.value("protocol"), "ssh");
    assert_eq!(server.tags, ["Work"]);
    let note = switch_kind(&form, ItemKind::Note);
    assert!(note.username.is_empty() && note.password.is_empty());
}

#[test]
fn another_account_for_a_site() {
    let mut a = Overview::new(ItemKind::Login, "Kick");
    a.urls = vec!["https://id.kick.com/login".into()];
    let b = Overview::new(ItemKind::Login, "kick");
    let form = prefill_for_site("kick.com", [&b, &a]);
    assert_eq!(form.title, "kick");
    assert_eq!(form.urls, ["https://id.kick.com/login"]);
    assert_eq!(prefill_for_site("x.com", []).urls, ["https://x.com"]);
}

#[test]
fn tidy_is_what_saving_keeps() {
    let mut form = ItemForm::new(ItemKind::Card);
    form.urls = vec![" https://a.com\nhttps://b.com ".into(), "  ".into()];
    form.tags = vec![" Work / Servers ".into(), "work/servers".into(), "".into()];
    form.card.number = "4111 1111-1111 1111٣".into();
    form.custom_fields = vec![FieldForm { name: " ".into(), value: "\n".into(), kind: FieldKind::Text }];
    tidy(&mut form);
    assert_eq!(form.urls, ["https://a.com", "https://b.com"]);
    assert_eq!(form.tags, ["Work/Servers"]);
    assert_eq!(form.card.number, "4111111111111111");
    assert!(form.custom_fields.is_empty());
}

#[test]
fn identities_show_birth_date_and_id_number() {
    assert!(uses(ItemKind::Identity, Part::BirthDate));
    assert!(uses(ItemKind::Identity, Part::NationalId));
    assert_eq!(Part::NationalId.key(), "identity.national_id");
    assert!(!editable(ItemKind::Passkey) && editable(ItemKind::Login));
}

#[test]
fn a_comma_in_a_path_makes_no_second_site() {
    assert_eq!(split_urls(&["a.com, b.com,c.com  d.com"]), ["a.com", "b.com", "c.com", "d.com"]);
    assert_eq!(split_urls(&["https://a.com/x,https://evil.com/"]), ["https://a.com/x%2Chttps://evil.com/"]);
    assert_eq!(split_urls(&["https://a.com/x, https://b.com/y"]), ["https://a.com/x", "https://b.com/y"]);
    let stored = ["https://a.com/x,https://evil.com", "https://a.com/x evil.com"];
    let line = join_urls(&stored);
    assert_eq!(line, "https://a.com/x%2Chttps://evil.com, https://a.com/x%20evil.com");
    assert_eq!(join_urls(&split_urls(&[line.as_str()])), line);
}
