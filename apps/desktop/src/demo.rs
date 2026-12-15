//! Development only: a sample vault for looking at the interface without typing.
//! Compiled out of release builds; needs `KEYCOVE_DATA_DIR` so it never touches a real vault.

use keycove_core::model::{Card, Details, ItemKind, Overview};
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

fn login(vault: &mut UnlockedVault, title: &str, user: &str, url: &str, password: &str, totp: Option<&str>, favorite: bool) {
    let mut overview = Overview::new(ItemKind::Login, title);
    overview.subtitle = user.into();
    overview.urls = vec![url.into()];
    overview.favorite = favorite;
    overview.has_totp = totp.is_some();
    let details = Details {
        username: Some(SecretString::new(user)),
        password: Some(SecretString::new(password)),
        totp: totp.and_then(|secret| Totp::from_secret(secret).ok()),
        ..Default::default()
    };
    let _ = vault.add(overview, &details);
}

fn seed(vault: &mut UnlockedVault) {
    login(vault, "İŞKUR e-Şube", "alperen", "esube.iskur.gov.tr", "Kx9!mP2qLw", None, false);
    login(vault, "e-Devlet", "12345678901", "giris.turkiye.gov.tr", "short1", None, false);
    login(vault, "Riot Games", "alperen", "auth.riotgames.com", "R!ot-2026-secure#Pass", Some("JBSWY3DPEHPK3PXP"), true);
    login(vault, "Google", "alperen@example.com", "accounts.google.com", "g00gle-Very-Long-Passphrase!", Some("KRUGS4ZANFZSAYJAORSXG5A"), false);
    login(vault, "GitHub", "xacnio", "github.com", "gh_9f8e7d6c5b4a!", Some("GEZDGNBVGY3TQOJQGEZDGNBV"), true);
    login(vault, "AWS Console", "root", "signin.aws.amazon.com", "Aws#Root#Key#2026", Some("MFRGGZDFMZTWQ2LKNNWG23TP"), true);
    login(vault, "Apple ID", "alperen@icloud.com", "idmsa.apple.com", "Apple-Pass-42!", None, false);
    login(vault, "Cloudflare", "alperen@example.com", "dash.cloudflare.com", "cf_Token!2026xyz", Some("NBSWY3DPEB3W64TMMQQQ"), false);
    login(vault, "Discord", "alperen@example.com", "discord.com", "D1sc0rd!Strong#Pass", Some("OBQXG43XN5ZGIZLSMVZXG4Q"), true);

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
}
