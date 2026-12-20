//! Round 5: the never-save list in the vault, the sealed local prefs (folded tags) and the
//! generator options, saving with several pages or none, the watch bundle, tile colours and the
//! tags of chosen items, the tags' icons, and tags made without items.

use super::serial;
use crate::*;
use crate::organize::{bulk_apply, delete_tag, folded_tags, import_folded_tags, moved_tag_path, rename_tag, set_folded_tags, tags_of_items, toggle_folded_tag};

fn fresh_vault() -> std::path::PathBuf {
    lock();
    let dir = std::env::temp_dir().join(format!("keycove-mobile-round5-{}", ItemId::generate().unwrap()));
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
fn the_never_save_list_lives_in_the_vault() {
    let _serial = serial();
    let dir = fresh_vault();
    let id = login("Kick", "https://kick.com", "ada", "old", None);

    // The plain list the app kept moves in once; repeating it changes nothing.
    assert!(import_never_save(vec!["https://www.Kick.com/".into(), "bank.example".into()]).unwrap());
    assert!(!import_never_save(vec!["kick.com".into()]).unwrap());
    assert_eq!(never_save_list().unwrap(), ["bank.example", "kick.com"]);

    // A new login there: `never` with the site; an update is still offered.
    let offer = save_offer_on(vec!["https://kick.com/login".into()], None, None, "bob".into(), "pw".into()).unwrap();
    assert_eq!((offer.action.as_str(), offer.site.as_deref()), ("never", Some("kick.com")));
    let offer = save_offer_on(vec!["https://kick.com/login".into()], None, None, "ada".into(), "new".into()).unwrap();
    assert_eq!((offer.action.as_str(), offer.id.as_deref(), offer.existing_title.as_deref()), ("update", Some(id.as_str()), Some("Kick")));
    // The older call says `none`, still with the site.
    let old = save_offer(Some("kick.com".into()), None, None, "bob".into(), "pw".into(), vec![]).unwrap();
    assert_eq!((old.action.as_str(), old.site.as_deref()), ("none", Some("kick.com")));

    // The locked check compares the page's site, which works without the vault.
    lock();
    assert_eq!(never_save_site_of("https://id.kick.com/x".into()), "kick.com");
    assert_eq!(never_save_site_of("ID.Kick.com".into()), "kick.com");
    assert_eq!(never_save_site_of("".into()), "");

    done(dir);
}

#[test]
fn one_save_for_pages_frames_and_no_page() {
    let _serial = serial();
    let dir = fresh_vault();
    let id = login("Accounts", "https://accounts.example.com", "ada", "old", None);
    let pages = vec!["https://shop.test".into(), "https://accounts.example.com".into()];

    let saved = save_captured_on(pages.clone(), Some("com.android.chrome".into()), None, None, "ada".into(), "new".into(), None).unwrap();
    assert_eq!((saved.action.as_str(), saved.id.as_deref(), saved.title.as_str()), ("updated", Some(id.as_str()), "Accounts"));
    let again = save_captured_on(pages.clone(), None, None, None, "ada".into(), "new".into(), Some("a note".into())).unwrap();
    assert_eq!(again.action, "unchanged");
    let added = save_captured_on(pages, None, None, None, "bob".into(), "pw".into(), None).unwrap();
    assert_eq!((added.action.as_str(), added.title.as_str()), ("added", "Shop"));

    // No page, no app: a login with only a name, or "Enter a title.".
    let offer = save_offer_on(vec![], None, None, "x".into(), "pw".into()).unwrap();
    assert_eq!((offer.action.as_str(), offer.title.as_str()), ("add", ""));
    assert!(save_captured_on(vec![], None, None, None, "x".into(), "pw".into(), None).is_err());
    let named = save_captured_on(vec![" ".into()], None, None, Some("Router".into()), "admin".into(), "pw".into(), Some("hall".into())).unwrap();
    assert_eq!((named.action.as_str(), named.title.as_str()), ("added", "Router"));
    // An app with a page: the page decides (the package is the browser's).
    set_never_save_site("shop.test".into(), true).unwrap();
    let refused = save_captured_on(vec!["shop.test".into()], Some("com.android.chrome".into()), None, None, "carl".into(), "pw".into(), None).unwrap();
    assert_eq!((refused.action.as_str(), refused.id), ("refused", None));
    done(dir);
}

#[test]
fn folded_tags_are_sealed_per_profile_and_follow_renames() {
    let _serial = serial();
    let dir = fresh_vault();
    let id = login("A", "https://a.example", "a", "1", None);
    bulk_apply(vec![id.clone()], "add_tag".into(), Some("Work/Servers/Old".into())).unwrap();
    assert!(folded_tags().unwrap().is_empty());
    assert_eq!(import_folded_tags(vec!["work".into(), "Home".into()]).unwrap(), ["Home", "work"]);
    assert_eq!(toggle_folded_tag("Work/Servers".into()).unwrap(), ["Home", "work", "Work/Servers"]);
    // Sealed: the file names no tag.
    let file = std::fs::read(dir.join(keycove_core::local::FILE)).unwrap();
    assert!(!String::from_utf8_lossy(&file).contains("Servers"));

    rename_tag("Work".into(), "Job".into()).unwrap();
    assert_eq!(folded_tags().unwrap(), ["Home", "Job", "Job/Servers"]);
    assert_eq!(moved_tag_path("work/servers/old".into(), "Work".into(), "Job".into()).as_deref(), Some("Job/servers/old"));
    delete_tag("Job".into()).unwrap();
    assert_eq!(folded_tags().unwrap(), ["Home"]);
    assert_eq!(moved_tag_path("Job/x".into(), "Job".into(), String::new()), None);
    assert_eq!(set_folded_tags(vec!["b".into(), "B".into(), "a".into()]).unwrap(), ["a", "b"]);
    lock();
    assert!(matches!(folded_tags(), Err(KeycoveError::Locked)));
    done(dir);
}

#[test]
fn tag_icons_ride_the_tree_and_follow_renames() {
    use crate::organize::{set_tag_icon, shown_tags, tag_icon, tag_icon_ids, tag_tree};
    let _serial = serial();
    let dir = fresh_vault();
    let id = login("A", "https://a.example", "a", "1", None);
    bulk_apply(vec![id.clone()], "add_tag".into(), Some("Work/Servers".into())).unwrap();
    bulk_apply(vec![id], "add_tag".into(), Some("Home".into())).unwrap();
    let ids = tag_icon_ids();
    assert_eq!((ids.len(), ids[0].as_str(), ids[38].as_str()), (39, "tag", "archive"));

    set_tag_icon("WORK".into(), Some("work".into())).unwrap();
    set_tag_icon("work/servers".into(), Some("server".into())).unwrap();
    let icons = |nodes: Vec<crate::organize::TagNode>| nodes.into_iter().map(|node| (node.path, node.icon)).collect::<Vec<_>>();
    let some = |icon: &str| Some(icon.to_owned());
    let tree = tag_tree().unwrap();
    assert_eq!(icons(tree.clone()), [("Home".into(), None), ("Work".into(), some("work")), ("Work/Servers".into(), some("server"))]);
    assert_eq!(icons(home_counts().unwrap().tags), icons(tree.clone()));
    assert_eq!(icons(shown_tags(tree, vec!["work".into()])), [("Home".into(), None), ("Work".into(), some("work"))]);
    assert_eq!(tag_icon(" work ".into()), some("work"));

    rename_tag("Work".into(), "Job".into()).unwrap();
    assert_eq!(tag_icon("job/servers".into()), some("server"));
    assert_eq!(tag_icon("Work".into()), None);
    delete_tag("Job/Servers".into()).unwrap();
    assert_eq!(tag_icon("job/servers".into()), None);
    set_tag_icon("Job".into(), None).unwrap();
    assert!(tag_tree().unwrap().iter().all(|node| node.icon.is_none()));
    lock();
    assert!(matches!(set_tag_icon("Home".into(), Some("home".into())), Err(KeycoveError::Locked)));
    assert_eq!(tag_icon("Job".into()), None);
    done(dir);
}

#[test]
fn tag_colors_ride_the_tree_with_the_icons_and_follow_renames() {
    use crate::organize::{set_tag_color, set_tag_icon, shown_tags, tag_color, tag_colors, tag_tree};
    let _serial = serial();
    let dir = fresh_vault();
    let id = login("A", "https://a.example", "a", "1", None);
    bulk_apply(vec![id.clone()], "add_tag".into(), Some("Work/Servers".into())).unwrap();
    bulk_apply(vec![id], "add_tag".into(), Some("Home".into())).unwrap();
    let palette = tag_colors();
    assert_eq!(palette.len(), 10);
    assert_eq!(
        (palette[0].id.as_str(), palette[0].name.as_str(), palette[0].dark, palette[0].light),
        ("red", "Red", keycove_core::organize::TAG_COLORS[0].dark, keycove_core::organize::TAG_COLORS[0].light)
    );

    set_tag_icon("work".into(), Some("work".into())).unwrap();
    set_tag_color("WORK".into(), Some("blue".into())).unwrap();
    set_tag_color("work/servers".into(), Some("green".into())).unwrap();
    // An id not in the palette changes nothing.
    set_tag_color("home".into(), Some("chartreuse".into())).unwrap();
    let both = |nodes: Vec<crate::organize::TagNode>| nodes.into_iter().map(|node| (node.path, node.icon, node.color)).collect::<Vec<_>>();
    let some = |id: &str| Some(id.to_owned());
    let tree = tag_tree().unwrap();
    assert_eq!(both(tree.clone()), [
        ("Home".into(), None, None),
        ("Work".into(), some("work"), some("blue")),
        ("Work/Servers".into(), None, some("green"))
    ]);
    assert_eq!(both(home_counts().unwrap().tags), both(tree.clone()));
    assert_eq!(both(shown_tags(tree, vec!["work".into()])), [("Home".into(), None, None), ("Work".into(), some("work"), some("blue"))]);
    assert_eq!(tag_color(" work ".into()), some("blue"));

    rename_tag("Work".into(), "Job".into()).unwrap();
    assert_eq!((tag_color("job/servers".into()), tag_color("Work".into())), (some("green"), None));
    delete_tag("Job/Servers".into()).unwrap();
    assert_eq!(tag_color("job/servers".into()), None);
    set_tag_color("Job".into(), None).unwrap();
    assert!(tag_tree().unwrap().iter().all(|node| node.color.is_none()));
    lock();
    assert!(matches!(set_tag_color("Home".into(), Some("red".into())), Err(KeycoveError::Locked)));
    assert_eq!(tag_color("Job".into()), None);
    done(dir);
}

#[test]
fn tags_can_be_made_without_items() {
    use crate::organize::{create_tag, set_tag_icon, shown_tags, tag_tree};
    let _serial = serial();
    let dir = fresh_vault();
    let id = login("A", "https://a.example", "a", "1", None);
    bulk_apply(vec![id], "add_tag".into(), Some("Home".into())).unwrap();
    assert!(!create_tag("home".into()).unwrap(), "items carry it");
    assert!(!create_tag("  ".into()).unwrap());
    assert!(create_tag("Work/Servers".into()).unwrap());
    assert!(!create_tag("WORK".into()).unwrap(), "the tree shows it already");
    set_tag_icon("work/servers".into(), Some("server".into())).unwrap();
    let shown = |nodes: Vec<crate::organize::TagNode>| nodes.into_iter().map(|node| (node.path, node.count, node.icon)).collect::<Vec<_>>();
    let tree = tag_tree().unwrap();
    let expected = vec![("Home".to_owned(), 1, None), ("Work".to_owned(), 0, None), ("Work/Servers".to_owned(), 0, Some("server".to_owned()))];
    assert_eq!(shown(tree.clone()), expected);
    assert_eq!(shown(home_counts().unwrap().tags), expected);
    assert_eq!(shown(shown_tags(tree, vec!["work".into()])).len(), 2);
    assert_eq!(tags().unwrap(), ["Home", "Work/Servers"]);

    // Renaming or deleting it changes no item (0) but moves or deletes it.
    assert_eq!(rename_tag("Work".into(), "Job".into()).unwrap(), 0);
    assert_eq!(shown(tag_tree().unwrap())[2], ("Job/Servers".to_owned(), 0, Some("server".to_owned())));
    assert_eq!(delete_tag("job".into()).unwrap(), 0);
    assert_eq!(shown(tag_tree().unwrap()), [("Home".to_owned(), 1, None)]);
    lock();
    assert!(matches!(create_tag("Later".into()), Err(KeycoveError::Locked)));
    done(dir);
}

#[test]
fn tags_keep_a_custom_order_that_follows_renames() {
    use crate::organize::{move_in_order, set_tag_order, tag_order};
    let _serial = serial();
    let dir = fresh_vault();
    let a = login("A", "https://a.example", "a", "1", None);
    let b = login("B", "https://b.example", "b", "1", None);
    let c = login("C", "https://c.example", "c", "1", None);
    let elsewhere = login("D", "https://d.example", "d", "1", None);
    bulk_apply(vec![a.clone(), b.clone(), c.clone()], "add_tag".into(), Some("Work".into())).unwrap();
    let listed = |sort: &str| {
        let filter = ListFilter { category: "tag:Work".into(), query: String::new(), sort: sort.into(), card_filter: "all".into(), limit: None };
        list_items(filter).unwrap().into_iter().map(|item| item.id).collect::<Vec<_>>()
    };
    assert_eq!(tag_order("Work".into()), None);
    // No order yet: custom lists as `changed`.
    assert_eq!(listed("custom"), listed("changed"));

    // A drag in the A–Z list: C to the top, saved as the tag's order.
    let on_screen = listed("name");
    assert_eq!(on_screen, [a.clone(), b.clone(), c.clone()]);
    let moved = move_in_order(on_screen, vec![c.clone()], 0);
    assert_eq!(moved, [c.clone(), a.clone(), b.clone()]);
    set_tag_order("work".into(), [moved.clone(), vec![elsewhere.clone(), "not an id".into()]].concat()).unwrap();
    assert_eq!(tag_order("WORK".into()), Some(moved.clone()), "ids not in the tag left out");
    assert_eq!(listed("custom"), moved);
    // A new item in the tag comes after the placed ones.
    bulk_apply(vec![elsewhere.clone()], "add_tag".into(), Some("Work".into())).unwrap();
    assert_eq!(listed("custom"), [moved.clone(), vec![elsewhere.clone()]].concat());

    rename_tag("Work".into(), "Job".into()).unwrap();
    assert_eq!(tag_order("work".into()), None);
    assert_eq!(tag_order("job".into()), Some(moved));
    delete_tag("Job".into()).unwrap();
    assert_eq!(tag_order("job".into()), None);
    lock();
    assert!(matches!(set_tag_order("Job".into(), vec![a]), Err(KeycoveError::Locked)));
    assert_eq!(tag_order("Job".into()), None);
    done(dir);
}

#[test]
fn favorites_keep_a_custom_order_like_a_tag() {
    use crate::organize::{list_order, list_orderable, move_in_order, set_list_order, tag_order};
    let _serial = serial();
    let dir = fresh_vault();
    let a = login("A", "https://a.example", "a", "1", None);
    let b = login("B", "https://b.example", "b", "1", None);
    let c = login("C", "https://c.example", "c", "1", None);
    let plain = login("D", "https://d.example", "d", "1", None);
    bulk_apply(vec![a.clone(), b.clone(), c.clone()], "favorite".into(), None).unwrap();
    let listed = |sort: &str| {
        let filter = ListFilter { category: "fav".into(), query: String::new(), sort: sort.into(), card_filter: "all".into(), limit: None };
        list_items(filter).unwrap().into_iter().map(|item| item.id).collect::<Vec<_>>()
    };
    assert!(list_orderable("fav".into()) && list_orderable("favorites".into()) && list_orderable("tag:Work".into()));
    assert!(!list_orderable("all".into()) && !list_orderable("kind:login".into()) && !list_orderable("nonsense".into()));
    assert_eq!(list_order("fav".into()), None);
    assert_eq!(listed("custom"), listed("changed"));

    // A drag in the A–Z list: C to the top, saved as the Favorites order.
    let on_screen = listed("name");
    assert_eq!(on_screen, [a.clone(), b.clone(), c.clone()]);
    let moved = move_in_order(on_screen, vec![c.clone()], 0);
    set_list_order("favorites".into(), [moved.clone(), vec![plain.clone(), "not an id".into()]].concat()).unwrap();
    assert_eq!(list_order("fav".into()), Some(moved.clone()), "ids not favorite left out");
    assert_eq!(listed("custom"), moved);
    assert_eq!(tag_order("fav".into()), None, "not a tag's order");
    // A new favorite comes after the placed ones; one no longer favorite goes.
    set_favorite(plain.clone(), true).unwrap();
    assert_eq!(listed("custom"), [moved.clone(), vec![plain.clone()]].concat());
    set_favorite(a.clone(), false).unwrap();
    assert_eq!(list_order("fav".into()), Some(vec![c.clone(), b.clone()]));
    assert_eq!(listed("custom"), [c.clone(), b.clone(), plain.clone()]);
    // A list that can't have an order: nothing, no error.
    set_list_order("all".into(), vec![b.clone()]).unwrap();
    assert_eq!(list_order("all".into()), None);
    // No ids left takes it away.
    set_list_order("fav".into(), Vec::new()).unwrap();
    assert_eq!(list_order("fav".into()), None);
    lock();
    assert!(matches!(set_list_order("fav".into(), vec![b]), Err(KeycoveError::Locked)));
    assert_eq!(list_order("fav".into()), None);
    done(dir);
}

#[test]
fn generator_options_are_kept_per_profile() {
    let _serial = serial();
    let dir = fresh_vault();
    assert_eq!(generator_options().length, password_options().length);
    let mut options = password_options();
    options.length = 500;
    options.symbol_chars = "!-".into();
    let kept = set_generator_options(options).unwrap();
    assert_eq!(kept.length, 128);
    // Read back while locked too: they are no secret.
    lock();
    let read = generator_options();
    assert_eq!((read.length, read.symbol_chars.as_str()), (128, "!-"));
    done(dir);
}

#[test]
fn items_carry_their_tile_and_tags_of_chosen_items() {
    let _serial = serial();
    let dir = fresh_vault();
    let id = login("ıstanbul", "https://a.example", "a", "1", None);
    let item = items().unwrap().into_iter().find(|item| item.id == id).unwrap();
    assert_eq!(item.initial.as_deref(), Some("I"));
    assert_eq!(item.tile_color, keycove_core::tint::tile_color(keycove_core::ItemKind::Login, "ıstanbul"));
    assert_eq!(tile_color("card".into(), "x".into()), 0x2E9BFF);
    bulk_apply(vec![id.clone()], "add_tag".into(), Some("Old".into())).unwrap();
    bulk_apply(vec![id.clone()], "trash".into(), None).unwrap();
    assert_eq!(tags_of_items(vec![id, "nonsense".into()]).unwrap(), ["Old"]);
    done(dir);
}

#[test]
fn the_watch_bundle_comes_from_one_read() {
    let _serial = serial();
    let dir = fresh_vault();
    login("GitHub", "https://github.com", "ada", "pw", Some("otpauth://totp/GitHub:ada?secret=JBSWY3DPEHPK3PXP&issuer=GitHub"));
    let bundle = watch_bundle(Some(0x7262FF), 48, 48 * 1024, 80_000).unwrap();
    assert_eq!(bundle.codes.len(), 1);
    let code = &bundle.codes[0];
    assert_eq!((code.initial.as_str(), code.color), ("G", keycove_core::tint::tile_color(keycove_core::ItemKind::Login, "GitHub")));
    let wear: serde_json::Value = serde_json::from_str(&bundle.codes_json).unwrap();
    assert_eq!(wear[0]["initial"], "G");
    let apple: serde_json::Value = serde_json::from_str(&bundle.payload).unwrap();
    assert_eq!(apple["accent"], 0x7262FF);
    // No icons: one part all the same, carrying the accent.
    assert_eq!(bundle.parts.len(), 1);
    let part: serde_json::Value = serde_json::from_slice(&bundle.parts[0]).unwrap();
    assert_eq!((part["parts"].as_u64(), part["accent"].as_u64()), (Some(1), Some(0x7262FF)));
    // Another accent, another set.
    assert_ne!(watch_bundle(None, 48, 0, 0).unwrap().set, bundle.set);
    done(dir);
}

fn app_login(title: &str, url: Option<&str>, package: &str) -> String {
    save_login(LoginInput {
        id: None,
        title: title.into(),
        username: "ada".into(),
        password: "pw".into(),
        url: url.map(Into::into),
        package_name: Some(package.into()),
        app_name: None,
        notes: None,
        totp: None,
    })
    .unwrap()
}

fn icon_of(id: &str) -> Option<String> {
    items().unwrap().into_iter().find(|item| item.id == id).and_then(|item| item.icon)
}

#[test]
fn logins_of_an_app_take_its_icon() {
    let _serial = serial();
    let dir = fresh_vault();
    let bank = app_login("Bank", None, "com.bank");
    let bank_two = app_login("Bank 2", None, "com.bank");
    let with_site = app_login("Shop", Some("https://shop.example"), "com.shop");
    let ios = app_login("Notes", None, "placeholder");
    // A login saved on an iPhone: its app link is the bundle id.
    with_vault(|vault| {
        let id = parse_id(&ios)?;
        vault.edit_overview_quietly(id, |overview| {
            overview.apps[0].platform = Platform::Ios;
            overview.apps[0].id = "com.example.notes".into();
        })?;
        Ok(())
    })
    .unwrap();

    let refs = |list: Vec<AppRef>| list.into_iter().map(|app| (app.platform, app.app_id)).collect::<Vec<_>>();
    let pair = |platform: &str, id: &str| (platform.to_owned(), id.to_owned());
    // The login with a site waits for the site's icon instead.
    assert_eq!(refs(apps_missing_icons().unwrap()), [pair("android", "com.bank"), pair("ios", "com.example.notes")]);

    // A tiny two-colour PNG: shrunk like a site icon and given to both bank logins.
    let image = image::RgbaImage::from_fn(96, 96, |x, _| image::Rgba(if x < 48 { [200, 30, 30, 255] } else { [30, 30, 200, 255] }));
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(image).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    assert_eq!(give_app_icon("android".into(), "com.bank".into(), png.clone()).unwrap(), 2);
    let stored = icon_of(&bank).unwrap();
    assert_eq!(icon_of(&bank_two).as_deref(), Some(stored.as_str()));
    let back = keycove_drive::site_icon::thumbnail_of_stored(&stored, 1024).unwrap();
    let back = image::load_from_memory(&back).unwrap();
    assert_eq!((back.width(), back.height()), (64, 64));
    assert_eq!(icon_of(&with_site), None);
    // Once given, nothing is left to change; the iOS app is still waiting.
    assert_eq!(give_app_icon("android".into(), "com.bank".into(), png.clone()).unwrap(), 0);
    assert_eq!(refs(apps_missing_icons().unwrap()), [pair("ios", "com.example.notes")]);
    // The platform must match; junk and blank images change nothing; unknown platforms fail.
    assert_eq!(give_app_icon("android".into(), "com.example.notes".into(), png.clone()).unwrap(), 0);
    assert_eq!(give_app_icon("ios".into(), "com.example.notes".into(), b"junk".to_vec()).unwrap(), 0);
    assert!(give_app_icon("symbian".into(), "com.example.notes".into(), png.clone()).is_err());
    assert_eq!(give_app_icon("iOS".into(), "COM.EXAMPLE.NOTES".into(), png.clone()).unwrap(), 1);
    assert!(icon_of(&ios).is_some());
    assert!(apps_missing_icons().unwrap().is_empty());

    lock();
    assert!(matches!(give_app_icon("ios".into(), "x".into(), png), Err(KeycoveError::Locked)));
    assert!(matches!(apps_missing_icons(), Err(KeycoveError::Locked)));
    done(dir);
}
