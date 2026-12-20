//! The rules every app shares through here: the look's maths, hidden kinds, the generator's
//! limits, the settings' defaults, file names, code grouping, site grouping and the watch's codes.

use super::serial;
use crate::*;
use keycove_core::totp::{Algorithm, Totp};

#[test]
fn the_look_gives_each_phone_its_colours() {
    let dark = look_palette("indigo".into(), false);
    assert_eq!(dark.accent.rgb, 0x7262ff);
    assert_eq!((dark.accent.red, dark.accent.green, dark.accent.blue), (114. / 255., 98. / 255., 1.));
    assert_eq!(dark.accent_end.rgb, 0xb462ff);
    assert_eq!(dark.accent_text.rgb, 0xa399ff);
    assert_eq!(dark.glow.rgb, 0x100c31);
    assert_eq!(dark.container.rgb, 0x150d59);
    let light = look_palette("amber".into(), true);
    assert_eq!((light.accent_text.rgb, light.glow.rgb, light.container.rgb), (0xd38603, 0xf9e9cc, 0xf9ebd2));
    assert_eq!(look_palette("unknown".into(), false), dark);

    let clouds = look_clouds("violet".into(), "indigo".into());
    assert_eq!(clouds.len(), 4);
    assert!((clouds[0].radius - 540. / 1100.).abs() < 1e-12);
    assert_eq!((clouds[0].x, clouds[0].y, clouds[0].strength), (0.2, 0., 0.40));
    assert_eq!(clouds[1].color.rgb, 0xb462ff);
    assert!(look_clouds("plain".into(), "indigo".into()).is_empty());

    let choices = look_choices();
    assert_eq!(choices.accents.len(), 8);
    assert_eq!(choices.accents[0].id, "indigo");
    assert_eq!(choices.backdrops[0], "violet");
    assert_eq!(choices.photos, ["nebula", "ocean", "dusk", "aurora"]);
    assert_eq!((choices.default_dim, choices.max_picture), (50, 25 * 1024 * 1024));
    assert_eq!(look_photo_file("dusk".into(), true), "dusk-light.jpg");

    assert_eq!(look_wallpaper("photo:nebula".into()), LookWallpaper { kind: "photo".into(), name: "nebula".into(), id: "photo:nebula".into() });
    assert_eq!(look_wallpaper("custom:background-1.jpg".into()).kind, "custom");
    assert_eq!(look_wallpaper("custom:../x".into()).id, "violet");
    assert!(!is_plain_file_name("../x".into()));

    assert_eq!(look_veil(0, false, false), None);
    assert_eq!(look_veil(50, false, false), Some(LookVeil { shade: 0., top: 0.42, bottom: 0.58 }));
    assert_eq!(picture_extension(b"\0\0\0\x18ftypheic\0\0\0\0mif1heic".to_vec()).as_deref(), Some("heic"));
    assert_eq!(picture_extension(vec![0xff, 0xd8, 0xff, 0xe1]).as_deref(), Some("jpg"));
    assert_eq!(picture_extension(b"nope".to_vec()), None);

    let here = SyncLook {
        accent: "blue".into(),
        wallpaper: "custom:background-1.jpg".into(),
        changed_at: 1,
        picture_sha256: None,
        picture_blur: Some(20),
        picture_dim: Some(40),
        hidden_kinds: None,
        never_save: Some(vec!["bank.example".into()]),
    };
    let remote = SyncLook { accent: "rose".into(), wallpaper: "custom:background-2.jpg".into(), changed_at: 9, picture_blur: None, never_save: None, ..here.clone() };
    let taken = accept_remote_look(remote, here.clone(), false);
    assert_eq!((taken.accent.as_str(), taken.wallpaper.as_str(), taken.changed_at), ("indigo", "custom:background-1.jpg", 9));
    assert_eq!((taken.picture_blur, taken.never_save), (Some(20), here.never_save));
}

#[test]
fn hidden_kinds_agree_with_the_desktop() {
    assert!(technical_hidden(None));
    assert!(!technical_hidden(Some(Vec::new())));
    assert_eq!(default_hidden_kinds().len(), 7);
    assert!(kind_hidden(None, "ssh_key".into()));
    assert!(!kind_hidden(None, "login".into()));
    assert!(kind_hidden(Some(vec!["otp".into()]), "authenticator".into()));
    // The desktop's list with only servers hidden: the switch shows "on", servers stay hidden.
    let some = Some(vec!["server".into(), "fav".into()]);
    assert!(!technical_hidden(some.clone()));
    assert!(kind_hidden(some.clone(), "server".into()));
    assert!(!kind_hidden(some.clone(), "wifi".into()));
    let hidden = set_technical_hidden(some, true);
    assert!(technical_hidden(Some(hidden.clone())));
    assert_eq!(hidden[0], "fav");
    assert_eq!(set_technical_hidden(Some(hidden), false), ["fav"]);
}

#[test]
fn small_rules_are_the_cores() {
    assert_eq!(generator_limits(), GeneratorLimits { min: 4, max: 128, default_length: 20 });
    assert_eq!(clamp_password_length(200), 128);
    assert_eq!(clamp_password_length(2), 4);
    let odd = PasswordOptions {
        length: 999,
        lowercase: false,
        uppercase: false,
        digits: false,
        symbols: false,
        symbol_chars: String::new(),
        avoid_ambiguous: true,
    };
    let fixed = normalize_password_options(odd);
    assert_eq!(fixed.length, 128);
    assert!(fixed.lowercase && fixed.uppercase && fixed.digits && fixed.symbols && fixed.avoid_ambiguous);
    assert_eq!(fixed.symbol_chars, password_options().symbol_chars);

    let settings = settings_defaults();
    assert_eq!((settings.auto_lock_minutes, settings.clipboard_seconds, settings.reveal_seconds), (5, 30, 15));
    assert_eq!(settings.auto_lock_choices, [1, 5, 15, 60, 0]);
    assert_eq!(settings.clipboard_choices, [10, 30, 60, 90]);
    assert_eq!(settings.lock_on_leave_choices, [0, 30, 60, 300, -1]);

    assert_eq!(group_code("482913".into()), "482 913");
    assert_eq!(group_code("1234567890".into()), "123 456 7890");
    assert_eq!(size_text(48_128), "47,0 KB");
    assert_eq!(size_text(512), "512 B");
    assert_eq!(host_of("https://WWW.Example.com:8443/login".into()), "example.com");
    assert_eq!(host_of("".into()), "");
    assert_eq!(backup_file_name(0, 0), "Keycove-backup-1970-01-01.kcbackup");
    assert_eq!(csv_file_name(0, 0), "Keycove-export-1970-01-01.csv");
    assert_eq!(form_field_kind("Kullanıcı adı".into()), "username");
    assert_eq!(form_field_kind("verify_password".into()), "password");
    assert_eq!(form_field_kind("promo code".into()), "other");
    assert_eq!(autofill_hint_kind("smsOTPCode".into()).as_deref(), Some("code"));
    assert_eq!(autofill_hint_kind("postalAddress".into()).as_deref(), Some("other"));
    assert_eq!(autofill_hint_kind("xyz".into()), None);
    assert_eq!(sync_timing(), SyncTiming { settle_seconds: 4, every_seconds: 180, retry_seconds: 60 });
    assert_eq!(keycove_drive::xposed::PAUSE.as_millis(), 700);
    // Refused before anything goes out: no network here.
    assert!(breach_ranges(vec!["not hex".into()], None).is_err());
    assert!(breach_ranges(Vec::new(), None).unwrap().is_empty());
}

fn fresh_vault() -> std::path::PathBuf {
    lock();
    let dir = std::env::temp_dir().join(format!("keycove-mobile-shared-{}", ItemId::generate().unwrap()));
    start(dir.to_string_lossy().into_owned(), "en".into());
    create_vault(b"master password".to_vec()).unwrap();
    dir
}

fn login(title: &str, url: &str) -> String {
    save_login(LoginInput {
        id: None,
        title: title.into(),
        username: format!("{title}@example.com"),
        password: "pw".into(),
        url: Some(url.into()),
        package_name: None,
        app_name: None,
        notes: None,
        totp: None,
    })
    .unwrap()
}

#[test]
fn sites_group_as_each_app_shows_them() {
    let _serial = serial();
    let dir = fresh_vault();
    let first = login("Kick", "https://kick.com/login");
    let _github = login("GitHub", "https://github.com/login");
    let second = login("Kick", "https://id.kick.com/");
    set_site_order(vec![second.clone()]).unwrap();
    let mut listed = list_items(ListFilter { category: "all".into(), query: String::new(), sort: "name".into(), card_filter: "all".into(), limit: None }).unwrap();
    listed.sort_by(|a, b| a.title.cmp(&b.title));

    let desktop = group_by_site(listed.clone(), false);
    assert_eq!(desktop.len(), 2);
    assert_eq!((desktop[0].site.as_deref(), desktop[0].name.as_str()), (None, "GitHub"));
    let kick = &desktop[1];
    assert_eq!((kick.site.as_deref(), kick.name.as_str()), (Some("kick.com"), "Kick"));
    // In the order put in.
    assert_eq!(kick.items.iter().map(|item| item.id.clone()).collect::<Vec<_>>(), [second, first]);

    let phones = group_by_site(listed, true);
    assert_eq!((phones[0].site.as_deref(), phones[0].name.as_str()), (Some("github.com"), "GitHub"));
    lock();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_watch_gets_only_codes_it_reads_as_the_core_does() {
    let _serial = serial();
    let dir = fresh_vault();
    let mut good = Overview::new(ItemKind::Authenticator, "Good");
    good.has_totp = true;
    let mut odd = Overview::new(ItemKind::Authenticator, "Odd");
    odd.has_totp = true;
    let totp = |digits: u8| Totp {
        secret: SecretString::new("JBSWY3DPEHPK3PXP"),
        algorithm: Algorithm::Sha1,
        digits,
        period: 30,
        issuer: None,
        account: None,
    };
    with_vault(|vault| {
        vault.add(good, &Details { totp: Some(totp(6)), ..Details::default() })?;
        // Stored from an old import: four digits, which the watches used to read differently.
        vault.add(odd, &Details { totp: Some(totp(4)), ..Details::default() })?;
        Ok(())
    })
    .unwrap();
    let codes = watch_codes().unwrap();
    assert_eq!(codes.iter().map(|code| code.title.as_str()).collect::<Vec<_>>(), ["Good"]);
    lock();
    let _ = std::fs::remove_dir_all(dir);
}
