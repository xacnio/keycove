//! Development only: a sample vault for looking at the interface without typing.
//! Compiled out of release builds; needs `KEYCOVE_DATA_DIR` so it never touches a real vault.

use keycove_core::model::{Card, CustomField, Details, FieldKind, ItemKind, Overview};
use keycove_core::totp::Totp;
use keycove_core::vault::{UnlockedVault, Vault};
use keycove_core::SecretString;
use keycove_crypto::{KdfParams, SecretBytes};

pub const PASSWORD: &str = "demo-password-123";

pub fn enabled() -> bool {
    std::env::var_os("KEYCOVE_DEMO").is_some() && std::env::var_os("KEYCOVE_DATA_DIR").is_some()
}

/// Demo runs are screenshots beside a real copy: no tray and no single-instance claim, unless
/// `KEYCOVE_DEMO_SHELL` asks to test exactly those.
pub fn isolated() -> bool {
    enabled() && std::env::var_os("KEYCOVE_DEMO_SHELL").is_none()
}

/// Off screen and never taking the foreground (or sending the input GPUI uses to take it).
pub fn quiet() -> bool {
    enabled() && std::env::var_os("KEYCOVE_OFFSCREEN").is_some()
}

/// Which screen to start on: `setup`, `lock`, or a vault page (`all`, `otp`, `generator`, `card`).
pub fn screen() -> String {
    std::env::var("KEYCOVE_DEMO").unwrap_or_default()
}

pub fn open() -> Option<UnlockedVault> {
    let path = crate::store::vault_path();
    let password = SecretBytes::from_slice(PASSWORD.as_bytes());
    if path.exists() {
        let key = crate::store::load_secret_key()?;
        return Vault::open(&path).ok()?.unlock(&password, &key).ok();
    }
    let (mut vault, key) = Vault::create_with(&path, &password, KdfParams::MINIMUM).ok()?;
    crate::store::save_secret_key(&key).ok()?;
    seed(&mut vault);
    Some(vault)
}

/// A made-up site icon for demo screens, drawn here (nothing is fetched): `dark` is a black mark
/// on a see-through background, `blue`, `blurple` and `quad` are coloured ones.
pub fn icon_named(name: &str) -> Option<String> {
    let image = image::RgbaImage::from_fn(64, 64, |x, y| {
        let (dx, dy) = (x as f32 - 31.5, y as f32 - 31.5);
        let inside = dx * dx + dy * dy < 28. * 28.;
        let pixel = match name {
            "dark" if inside && !(dx.abs() < 9. && dy > -14.) => [24, 23, 23, 255],
            "dark" => [0, 0, 0, 0],
            "blurple" if dx.abs() < 26. && dy.abs() < 20. && !(dy.abs() < 5. && (dx.abs() - 10.).abs() < 5.) => {
                [88, 101, 242, 255]
            }
            "blurple" => [0, 0, 0, 0],
            "quad" if inside && dx * dx + dy * dy > 14. * 14. => match (dx < 0., dy < 0.) {
                (true, true) => [234, 67, 53, 255],
                (false, true) => [251, 188, 5, 255],
                (true, false) => [52, 168, 83, 255],
                (false, false) => [66, 133, 244, 255],
            },
            "quad" => [0, 0, 0, 0],
            _ if y > 10 && y < 54 && (x as i32 - 32).abs() < (y as i32 - 8) / 2 + 4 => [0, 80, 215, 255],
            _ => [255, 255, 255, 255],
        };
        image::Rgba(pixel)
    });
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    crate::site_icon::normalize(&png)
}

/// The icon the browser would send with the demo's save offer.
pub fn icon() -> Option<String> {
    icon_named("blue")
}

fn login(vault: &mut UnlockedVault, title: &str, user: &str, url: &str, password: &str, totp: Option<&str>, favorite: bool) {
    noted_login(vault, title, user, url, password, totp, favorite, None);
}

#[allow(clippy::too_many_arguments)]
fn noted_login(
    vault: &mut UnlockedVault,
    title: &str,
    user: &str,
    url: &str,
    password: &str,
    totp: Option<&str>,
    favorite: bool,
    notes: Option<&str>,
) {
    let mut overview = Overview::new(ItemKind::Login, title);
    overview.subtitle = user.into();
    overview.urls = vec![url.into()];
    overview.favorite = favorite;
    overview.has_totp = totp.is_some();
    let details = Details {
        username: Some(SecretString::new(user)),
        password: Some(SecretString::new(password)),
        totp: totp.and_then(|secret| Totp::from_secret(secret).ok()),
        notes: notes.map(SecretString::new),
        ..Default::default()
    };
    let _ = vault.add(overview, &details);
}

fn seed(vault: &mut UnlockedVault) {
    // KEYCOVE_DEMO_BULK=n: n more made-up logins, to see how long lists behave.
    let bulk: usize = std::env::var("KEYCOVE_DEMO_BULK").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    for n in 0..bulk {
        login(vault, &format!("Site {n:04}"), &format!("user{n}"), &format!("site{n}.example.com"), "demo-password", None, n % 37 == 0);
    }
    login(vault, "İŞKUR e-Şube", "alperen", "esube.iskur.gov.tr", "Kx9!mP2qLw", None, false);
    login(vault, "e-Devlet", "12345678901", "giris.turkiye.gov.tr", "short1", None, false);
    login(vault, "Riot Games", "alperen", "auth.riotgames.com", "R!ot-2026-secure#Pass", Some("JBSWY3DPEHPK3PXP"), true);
    login(vault, "Google", "alperen@example.com", "accounts.google.com", "g00gle-Very-Long-Passphrase!", Some("KRUGS4ZANFZSAYJAORSXG5A"), false);
    login(vault, "GitHub", "xacnio", "github.com", "gh_9f8e7d6c5b4a!", Some("GEZDGNBVGY3TQOJQGEZDGNBV"), true);
    noted_login(
        vault,
        "AWS Console",
        "root",
        "signin.aws.amazon.com",
        "Aws#Root#Key#2026",
        Some("MFRGGZDFMZTWQ2LKNNWG23TP"),
        true,
        Some("Hesap ID: 4821-7730-1956\nAccess key: AKIAEXAMPLE7Q3Z\nKurtarma e-postası: ops@example.com"),
    );
    login(vault, "Apple ID", "alperen@icloud.com", "idmsa.apple.com", "Apple-Pass-42!", None, false);
    login(vault, "Cloudflare", "alperen@example.com", "dash.cloudflare.com", "cf_Token!2026xyz", Some("NBSWY3DPEB3W64TMMQQQ"), false);
    login(vault, "Discord", "alperen@example.com", "discord.com", "D1sc0rd!Strong#Pass", Some("OBQXG43XN5ZGIZLSMVZXG4Q"), true);
    // Discord is used in its desktop program and on the phone too.
    let discord = vault.entries().iter().find(|entry| entry.overview.title == "Discord").map(|entry| entry.id);
    if let Some(id) = discord {
        use keycove_core::apps::{AppLink, Platform};
        let link = |platform, id: &str| AppLink { platform, id: id.into(), title: String::new(), name: "Discord".into() };
        let _ = vault.edit_overview_quietly(id, |overview| {
            overview.apps = vec![link(Platform::Windows, "Discord.exe"), link(Platform::Android, "com.discord")];
        });
    }

    // Made-up numbers on real Turkish BINs, valid for the Luhn check only.
    for (title, number, expiry) in [
        ("Bonus Kart", "5570 2300 0000 0002", "08/29"),
        ("Axess", "4796 8000 0000 0003", "11/28"),
        ("Bankkart", "9792 8600 0000 0000", "03/30"),
        ("Eski Maximum", "4543 6000 0000 0003", "05/24"),
    ] {
        let mut card = Overview::new(ItemKind::Card, title);
        card.subtitle = format!("•••• {}", &number[number.len() - 4..]);
        crate::cards::stamp(&mut card.extra, &crate::cards::lookup(number));
        crate::cards::stamp_expiry(&mut card.extra, expiry);
        let _ = vault.add(
            card,
            &Details {
                card: Some(Card {
                    holder: Some(SecretString::new("ALPEREN CETIN")),
                    number: Some(SecretString::new(number)),
                    expiry: Some(SecretString::new(expiry)),
                    cvv: Some(SecretString::new("123")),
                    ..Default::default()
                }),
                ..Default::default()
            },
        );
    }
    // Codes kept apart from their logins, for linking.
    for (title, account, secret) in [("Apple", "alperen@icloud.com", "JBSWY3DPEHPK3PXQ"), ("Steam", "xacnio", "KRSXG5DSNFXGOIDB")] {
        let mut overview = Overview::new(ItemKind::Authenticator, title);
        overview.subtitle = account.into();
        overview.has_totp = true;
        let _ = vault.add(
            overview,
            &Details {
                totp: Totp::from_secret(secret).ok(),
                ..Default::default()
            },
        );
    }
    let note = Overview::new(ItemKind::Note, "Discord yedek kodları");
    let _ = vault.add(
        note,
        &Details {
            notes: Some(SecretString::new("1a2b-3c4d\n5e6f-7g8h\n9i0j-1k2l")),
            ..Default::default()
        },
    );
    let mut gym = Overview::new(ItemKind::Other, "Spor salonu");
    gym.subtitle = "alperen".into();
    let field = |name: &str, value: &str, kind| CustomField { name: name.into(), value: SecretString::new(value), kind };
    let _ = vault.add(
        gym,
        &Details {
            username: Some(SecretString::new("alperen")),
            password: Some(SecretString::new("Gym-Uye-2026")),
            fields: vec![
                field("Üye numarası", "UY-204811", FieldKind::Text),
                field("Dolap şifresi", "4096", FieldKind::Hidden),
                field("Şube", "https://example.com/sube/kadikoy", FieldKind::Url),
                field("Destek", "destek@example.com", FieldKind::Email),
                field("Resepsiyon", "+90 216 555 01 01", FieldKind::Phone),
                field("Adres", "Örnek Mah. Deneme Sok. No: 7\nKadıköy / İstanbul", FieldKind::Multiline),
                field("Kurtarma notu", "giriş kartı: 7731\nyedek kart: 7732", FieldKind::MultilineHidden),
            ],
            ..Default::default()
        },
    );
    // Two files on it: the membership contract and a photo of the card.
    let gym = vault.entries().iter().find(|entry| entry.overview.title == "Spor salonu").map(|entry| entry.id);
    if let Some(id) = gym {
        let _ = vault.attach(id, "Üyelik sözleşmesi.pdf", &vec![b'%'; 182_400]);
        let _ = vault.attach(id, "Üye kartı.jpg", &vec![0xff; 48_120]);
    }
    // The Files category: a photo and a document.
    use crate::vault_view::file_rows::add_file_item;
    let _ = add_file_item(vault, "Tapu fotoğrafı", "Tapu fotoğrafı.jpg", include_bytes!("../assets/backgrounds/aurora.jpg"), None);
    let _ = add_file_item(
        vault,
        "Kira sözleşmesi",
        "Kira sözleşmesi.pdf",
        &demo_pdf(),
        Some(SecretString::new("Noter onaylı, 2026")),
    );
    let _ = add_file_item(
        vault,
        "Modem notları",
        "Modem notları.txt",
        "Modem: ZTE H298A
Yönetim: http://192.0.2.1
Kullanıcı: admin

- 5 GHz kanal 36, 2.4 GHz kanal 6
- Misafir ağı kapalı
- Port yönlendirme: 8443 → NAS
".as_bytes(),
        None,
    );
    seed_technical(vault);
}

/// A small two-page PDF with a few lines of text on each page, built with its cross-reference
/// table so readers don't have to repair it.
pub(crate) fn demo_pdf() -> Vec<u8> {
    let pages: [&[&str]; 2] = [
        &["KIRA SOZLESMESI", "", "Kiraya veren: Ornek Emlak Ltd.", "Kiraci: Alperen", "Adres: Ornek Mah. 12. Sokak No: 4", "Aylik kira: 18.500 TL", "Baslangic: 1 Ocak 2026"],
        &["MADDE 2 - Depozito", "", "Depozito iki aylik kira bedelidir.", "Sozlesme sonunda hasar yoksa iade edilir.", "", "Imzalar: ____________    ____________"],
    ];
    let mut objects: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Kids [4 0 R 6 0 R] /Count 2 >>".into(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
    ];
    for (index, lines) in pages.iter().enumerate() {
        let mut stream = String::from("BT /F1 15 Tf 72 760 Td 22 TL
");
        for line in lines.iter() {
            stream.push_str(&format!("({line}) Tj T*
"));
        }
        stream.push_str("ET");
        let content = 5 + index * 2;
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {content} 0 R >>"));
        objects.push(format!("<< /Length {} >>
stream
{stream}
endstream", stream.len()));
    }
    let mut out = String::from("%PDF-1.4
");
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.push_str(&format!("{} 0 obj
{object}
endobj
", index + 1));
    }
    let xref = out.len();
    out.push_str(&format!("xref
0 {}
0000000000 65535 f 
", objects.len() + 1));
    for offset in offsets {
        out.push_str(&format!("{offset:010} 00000 n 
"));
    }
    out.push_str(&format!("trailer
<< /Size {} /Root 1 0 R >>
startxref
{xref}
%%EOF
", objects.len() + 1));
    out.into_bytes()
}

/// An item of the kinds kept as named values, made up: documentation addresses, the BIP39 test
/// phrase.
fn valued(
    vault: &mut UnlockedVault,
    kind: ItemKind,
    title: &str,
    subtitle: &str,
    username: Option<&str>,
    password: Option<&str>,
    values: &[(&str, &str)],
) {
    let mut overview = Overview::new(kind, title);
    overview.subtitle = subtitle.into();
    let details = Details {
        username: username.map(SecretString::new),
        password: password.map(SecretString::new),
        values: values.iter().map(|(key, value)| ((*key).to_owned(), SecretString::new(value))).collect(),
        ..Default::default()
    };
    let _ = vault.add(overview, &details);
}

fn seed_technical(vault: &mut UnlockedVault) {
    seed_certificates(vault);
    // A service account's shape with a made-up key.
    let json = r#"{
  "type": "service_account",
  "project_id": "keycove-demo",
  "private_key_id": "5f2c9a0e7b1d4c3a",
  "private_key": "-----BEGIN PRIVATE KEY-----\nDEMO-NOT-A-REAL-KEY\n-----END PRIVATE KEY-----\n",
  "client_email": "deploy@keycove-demo.iam.gserviceaccount.com",
  "client_id": "104857600000000000000"
}"#;
    valued(
        vault,
        ItemKind::ApiKey,
        "keycove-demo · Google Cloud",
        "deploy@keycove-demo.iam.gserviceaccount.com",
        Some("deploy@keycove-demo.iam.gserviceaccount.com"),
        None,
        &[("json", json)],
    );
    // Real keys, made for the demo vault only: a classic one and a post-quantum one.
    let keys = [
        (keycove_ssh::NewKey::Ed25519, "GitHub deploy anahtarı", "alperen@laptop"),
        (keycove_ssh::NewKey::PostQuantum, "Yedek sunucu (kuantum sonrası)", "alperen@backup"),
    ];
    for (kind, title, comment) in keys {
        let Ok((private_key, info)) = keycove_ssh::generate(kind, comment, None) else {
            continue;
        };
        let short: String = info.fingerprint.trim_start_matches("SHA256:").chars().take(12).collect();
        valued(
            vault,
            ItemKind::SshKey,
            title,
            &format!("{} · {short}…", info.kind),
            None,
            None,
            &[
                ("private_key", &private_key),
                ("public_key", &info.public_key),
                ("key_type", &info.kind),
                ("fingerprint", &info.fingerprint),
            ],
        );
    }
    valued(
        vault,
        ItemKind::Server,
        "Prod web sunucusu",
        "deploy@203.0.113.7:2222",
        Some("deploy"),
        Some("Srv!Deploy#2026"),
        &[("protocol", "ssh"), ("host", "203.0.113.7"), ("port", "2222")],
    );
    valued(
        vault,
        ItemKind::Server,
        "Müşteri veritabanı",
        "app@db.example.net",
        Some("app"),
        Some("Pg-App-Secret-42"),
        &[("protocol", "postgresql"), ("host", "db.example.net"), ("port", "5432"), ("database", "shop")],
    );
    valued(
        vault,
        ItemKind::Server,
        "Ofis bilgisayarı",
        "198.51.100.20",
        Some("alperen"),
        Some("Rdp#Office1"),
        &[("protocol", "rdp"), ("host", "198.51.100.20")],
    );
    valued(
        vault,
        ItemKind::Wallet,
        "Ledger · Bitcoin",
        "Bitcoin",
        None,
        Some("482913"),
        &[
            ("network", "Bitcoin"),
            ("seed", "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"),
            ("addresses", "bc1qexampleaddress0000000000000000000000\nbc1qexampleaddress1111111111111111111111"),
        ],
    );
    valued(
        vault,
        ItemKind::ApiKey,
        "OpenWeather API",
        "",
        None,
        Some("demo_4f9a8c7e6d5b4a3f2e1d0c9b8a7f6e5d"),
        &[("expires", "Süresiz")],
    );
    valued(
        vault,
        ItemKind::License,
        "Sublime Text",
        "Alperen Çetin",
        None,
        None,
        &[("license_key", "DEMO1-ABCDE-FGHIJ-KLMNO-PQRST"), ("licensed_to", "Alperen Çetin"), ("version", "4")],
    );
    valued(
        vault,
        ItemKind::Wifi,
        "Ev",
        "WPA / WPA2 / WPA3",
        None,
        Some("ev-wifi-2026!"),
        &[("ssid", "Ev_5G"), ("security", "wpa"), ("hidden", "no")],
    );
}

/// Two certificates made for the tests of `keycove-cert`: one with its key and years left, one
/// running out within the month. Only in debug builds, so no test key ships.
fn seed_certificates(vault: &mut UnlockedVault) {
    #[cfg(debug_assertions)]
    for (pem, key, title) in [
        (include_str!("../../../crates/keycove-cert/testdata/ec.crt"), include_str!("../../../crates/keycove-cert/testdata/ec.key"), "keycove.test"),
        (include_str!("../../../crates/keycove-cert/testdata/rsa.crt"), "", "rsa.keycove.test"),
    ] {
        let Ok(certs) = keycove_cert::read(pem) else {
            continue;
        };
        let mut overview = Overview::new(ItemKind::Certificate, title);
        overview.subtitle = certs[0].names().join(", ");
        crate::item_kinds::stamp_cert_expiry(&mut overview.extra, Some(certs[0].not_after));
        let mut values = vec![("certificate".to_owned(), SecretString::new(pem.replace('\r', "").trim()))];
        if !key.is_empty() {
            values.push(("private_key".to_owned(), SecretString::new(key.replace('\r', "").trim())));
        }
        let details = Details {
            values: values.into_iter().collect(),
            ..Default::default()
        };
        let _ = vault.add(overview, &details);
    }
    #[cfg(not(debug_assertions))]
    let _ = vault;
}
