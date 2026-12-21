// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Made-up vault contents for store screenshots, in English or Turkish. Every app seeds the same
//! items, so the screenshots of all platforms tell one story. Nothing here is a real account: the
//! people, addresses and numbers are invented, the card numbers match no bank and the
//! hosts in `example.com` and `203.0.113.0/24` are reserved for documentation.

use crate::model::{Card, Details, Identity, ItemKind, Overview};
use crate::totp::Totp;
use crate::vault::UnlockedVault;
use crate::{ItemId, SecretString};

/// Master password of every sample vault.
pub const PASSWORD: &str = "keycove-store-demo";

struct Words {
    name: &'static str,
    email: &'static str,
    phone: &'static str,
    address: &'static str,
    city: &'static str,
    postal_code: &'static str,
    country: &'static str,
    personal: &'static str,
    work: &'static str,
    everyday_card: &'static str,
    travel_card: &'static str,
    troy_card: &'static str,
    identity: &'static str,
    home_wifi: &'static str,
    wifi_name: &'static str,
    server: &'static str,
    note: &'static str,
    note_body: &'static str,
    old_forum: &'static str,
    recipes: &'static str,
}

const EN: Words = Words {
    name: "Alex Sample",
    email: "alex.sample@example.com",
    phone: "+1 555 0142",
    address: "221 Harbor Lane",
    city: "Portland",
    postal_code: "97205",
    country: "United States",
    personal: "Personal",
    work: "Work",
    everyday_card: "Everyday Visa",
    travel_card: "Travel Mastercard",
    troy_card: "TROY debit",
    identity: "Home address",
    home_wifi: "Home Wi-Fi",
    wifi_name: "Sample-Home",
    server: "Web server",
    note: "Passport renewal",
    note_body: "Passport no: X1234567\nExpires: 14 March 2031\nAppointment: bring two photos and the old passport.",
    old_forum: "Old forum account",
    recipes: "Recipe site",
};

const TR: Words = Words {
    name: "Deniz Örnek",
    email: "deniz.ornek@example.com",
    phone: "+90 555 014 42 42",
    address: "Liman Sok. No: 22",
    city: "İzmir",
    postal_code: "35210",
    country: "Türkiye",
    personal: "Kişisel",
    work: "İş",
    everyday_card: "Günlük Visa",
    travel_card: "Seyahat Mastercard",
    troy_card: "TROY banka kartı",
    identity: "Ev adresi",
    home_wifi: "Ev Wi-Fi'ı",
    wifi_name: "Ornek-Ev",
    server: "Web sunucusu",
    note: "Pasaport yenileme",
    note_body: "Pasaport no: U12345678\nSon geçerlilik: 14 Mart 2031\nRandevu: iki fotoğraf ve eski pasaportu götür.",
    old_forum: "Eski forum hesabı",
    recipes: "Tarif sitesi",
};

struct Login<'a> {
    title: &'a str,
    user: &'a str,
    url: &'a str,
    password: &'a str,
    totp: Option<&'a str>,
    favorite: bool,
    tag: &'a str,
}

fn add_login(vault: &mut UnlockedVault, login: Login) -> Option<ItemId> {
    let mut overview = Overview::new(ItemKind::Login, login.title);
    overview.subtitle = login.user.into();
    overview.urls = vec![login.url.into()];
    overview.favorite = login.favorite;
    overview.has_totp = login.totp.is_some();
    overview.tags = vec![login.tag.into()];
    let details = Details {
        username: Some(SecretString::new(login.user)),
        password: Some(SecretString::new(login.password)),
        totp: login.totp.and_then(|secret| Totp::from_secret(secret).ok()),
        ..Default::default()
    };
    vault.add(overview, &details).ok()
}

fn add_values(vault: &mut UnlockedVault, kind: ItemKind, title: &str, subtitle: &str, values: &[(&str, &str)], tag: &str) -> Option<ItemId> {
    let mut overview = Overview::new(kind, title);
    overview.subtitle = subtitle.into();
    overview.tags = vec![tag.into()];
    let details = Details {
        values: values.iter().map(|(key, value)| ((*key).to_owned(), SecretString::new(*value))).collect(),
        ..Default::default()
    };
    vault.add(overview, &details).ok()
}

/// Fills a new, empty vault. `language` is `en` or `tr`; anything else gets English.
pub fn seed(vault: &mut UnlockedVault, language: &str) {
    let words = if language == "tr" { &TR } else { &EN };
    let user = words.email;
    // "Sample" and "Örnek" mark the persona as made up; GitHub user names can't contain dots.
    let handle = if language == "tr" { "deniz.ornek" } else { "alex.sample" };
    let (personal, work) = (words.personal, words.work);
    // In the order "Recently used" should show them.
    let mut order = Vec::new();

    let logins = [
        ("GitHub", handle, "github.com", "gh-Tidal-Lantern-42!", Some("GEZDGNBVGY3TQOJQGEZDGNBV"), true, work),
        ("Google", user, "accounts.google.com", "Quiet-Harbor-Maple-19", Some("KRUGS4ZANFZSAYJAORSXG5A"), true, personal),
        ("Microsoft", user, "login.live.com", "m$-Copper-Fjord-77", None, false, work),
        ("Apple ID", user, "account.apple.com", "Orchard#Silver#2031", Some("JBSWY3DPEHPK3PXQ"), false, personal),
        ("Amazon", user, "amazon.com", "Parcel-Velvet-Comet-8", None, false, personal),
        ("Netflix", user, "netflix.com", "Popcorn-Atlas-Drift-5", None, false, personal),
        ("Spotify", handle, "spotify.com", "Vinyl!Meadow!Echo!3", None, false, personal),
        ("Discord", user, "discord.com", "D1sc-Lunar-Pebble#61", Some("OBQXG43XN5ZGIZLSMVZXG4Q"), true, personal),
        ("Dropbox", user, "dropbox.com", "Box-Granite-Willow-24", None, false, work),
        ("LinkedIn", user, "linkedin.com", "Linked-Cedar-Prism-90", None, false, work),
        ("Steam", handle, "store.steampowered.com", "Steam-Ember-Quartz-13", Some("KRSXG5DSNFXGOIDB"), false, personal),
        ("Slack", user, "slack.com", "Thread-Orbit-Sage-56", None, false, work),
    ];
    for (title, user, url, password, totp, favorite, tag) in logins {
        order.push(add_login(vault, Login { title, user, url, password, totp, favorite, tag }));
    }
    if language == "tr" {
        order.insert(1, add_login(vault, Login { title: "e-Devlet", user: "12345678950", url: "giris.turkiye.gov.tr", password: "Kale-Mavi-Rota-2031", totp: None, favorite: true, tag: personal }));
        order.insert(6, add_login(vault, Login { title: "Trendyol", user, url: "trendyol.com", password: "Sepet-Turuncu-Yol-8", totp: None, favorite: false, tag: personal }));
    }
    // Weak and reused on purpose, for the password check.
    let weak = [(words.old_forum, handle, "forum.example.org"), (words.recipes, user, "recipes.example.net")];
    let weak: Vec<_> = weak
        .into_iter()
        .map(|(title, user, url)| add_login(vault, Login { title, user, url, password: "sunshine1", totp: None, favorite: false, tag: personal }))
        .collect();

    // Every network, so no brand stands out. They pass the Luhn check, in ranges with no bank in
    // the card data, so no real bank's name shows (JCB's range names only JCB itself).
    let mut cards = vec![
        (words.everyday_card, "4458 6200 0000 0004", "08/29", personal),
        (words.travel_card, "2223 0031 2200 3222", "11/28", personal),
        (words.troy_card, "9792 0100 0000 0002", "04/30", personal),
        ("American Express", "3405 940000 00001", "02/29", work),
        ("Discover", "6011 1200 0000 0000", "09/28", personal),
        ("Diners Club", "3607 260000 0001", "06/30", work),
        ("JCB", "3540 0000 0000 0001", "12/29", personal),
        ("UnionPay", "6200 9600 0000 0000", "03/31", personal),
        ("Maestro", "5004 4900 0000 0008", "07/28", personal),
    ];
    if language == "tr" {
        // TROY first: the Turkish screenshots open on it.
        cards.swap(0, 2);
    }
    for (title, number, expiry, tag) in cards {
        let mut card = Overview::new(ItemKind::Card, title);
        card.subtitle = format!("•••• {}", &number[number.len() - 4..]);
        card.tags = vec![tag.into()];
        crate::cards::stamp(&mut card.extra, &crate::cards::lookup(number));
        crate::cards::stamp_expiry(&mut card.extra, expiry);
        let holder = words.name.to_uppercase();
        let added = vault.add(
            card,
            &Details {
                card: Some(Card {
                    holder: Some(SecretString::new(&holder)),
                    number: Some(SecretString::new(number)),
                    expiry: Some(SecretString::new(expiry)),
                    cvv: Some(SecretString::new("123")),
                    ..Default::default()
                }),
                ..Default::default()
            },
        );
        order.push(added.ok());
    }

    let mut identity = Overview::new(ItemKind::Identity, words.identity);
    identity.subtitle = words.name.into();
    identity.tags = vec![personal.into()];
    let added = vault.add(
        identity,
        &Details {
            identity: Some(Identity {
                full_name: Some(SecretString::new(words.name)),
                email: Some(SecretString::new(words.email)),
                phone: Some(SecretString::new(words.phone)),
                address: Some(SecretString::new(words.address)),
                city: Some(SecretString::new(words.city)),
                postal_code: Some(SecretString::new(words.postal_code)),
                country: Some(SecretString::new(words.country)),
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    order.push(added.ok());

    let mut note = Overview::new(ItemKind::Note, words.note);
    note.tags = vec![personal.into()];
    order.push(vault.add(note, &Details { notes: Some(SecretString::new(words.note_body)), ..Default::default() }).ok());

    let mut code = Overview::new(ItemKind::Authenticator, "AWS");
    code.subtitle = format!("{handle}@aws");
    code.has_totp = true;
    code.tags = vec![work.into()];
    order.insert(4, vault.add(code, &Details { totp: Totp::from_secret("MFRGGZDFMZTWQ2LKNNWG23TP").ok(), ..Default::default() }).ok());

    order.push(add_values(
        vault,
        ItemKind::Wifi,
        words.home_wifi,
        words.wifi_name,
        &[("ssid", words.wifi_name), ("password", "Lantern-Pine-4821"), ("security", "wpa"), ("hidden", "no")],
        personal,
    ));
    order.push(add_values(
        vault,
        ItemKind::Server,
        words.server,
        "deploy@203.0.113.7",
        &[("protocol", "ssh"), ("host", "203.0.113.7"), ("port", "22"), ("username", "deploy"), ("password", "Rack-Signal-Nimbus-71")],
        work,
    ));
    order.push(add_values(
        vault,
        ItemKind::ApiKey,
        "Stripe (test)",
        "pk_test_51Kc…",
        &[("username", "pk_test_51KcSAMPLEonlyNOTreal"), ("password", "sk_test_51KcSAMPLEonlyNOTreal"), ("url", "https://dashboard.stripe.com")],
        work,
    ));
    order.extend(weak);

    // One item every 40 minutes back from now, so the newest-first list starts with the list above.
    let now = crate::now_ms();
    for (index, id) in order.into_iter().flatten().enumerate() {
        let _ = vault.edit_overview_quietly(id, |overview| overview.used_at = Some(now - index as i64 * 40 * 60 * 1000));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::Vault;
    use keycove_crypto::{KdfParams, SecretBytes};

    #[test]
    fn seeds_both_languages() {
        for language in ["en", "tr"] {
            let dir = tempfile::tempdir().unwrap();
            let password = SecretBytes::from_slice(PASSWORD.as_bytes());
            let (mut vault, _) = Vault::create_with(&dir.path().join("vault.kcv"), &password, KdfParams::MINIMUM).unwrap();
            seed(&mut vault, language);
            let count = vault.entries().len();
            assert!(count >= 20, "{language}: {count} items");
            assert!(vault.entries().iter().any(|entry| entry.overview.kind == ItemKind::Card));
        }
        for number in [
            "4458 6200 0000 0004",
            "2223 0031 2200 3222",
            "9792 0100 0000 0002",
            "3405 940000 00001",
            "6011 1200 0000 0000",
            "3607 260000 0001",
            "6200 9600 0000 0000",
            "5004 4900 0000 0008",
        ] {
            assert_eq!(crate::cards::lookup(number).issuer, None, "{number}");
        }
    }
}
