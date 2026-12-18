//! Passkeys made, listed and signed with through the FFI, and the one-time codes AutoFill offers.

use super::serial;
use crate::*;
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use p256::pkcs8::DecodePublicKey;
use sha2::{Digest, Sha256};

fn fresh_vault() -> std::path::PathBuf {
    lock();
    let dir = std::env::temp_dir().join(format!("keycove-mobile-passkeys-{}", ItemId::generate().unwrap()));
    start(dir.to_string_lossy().into_owned(), "en".into());
    create_vault(b"master password".to_vec()).unwrap();
    dir
}

fn done(dir: std::path::PathBuf) {
    lock();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn creates_lists_and_signs_in_with_a_passkey() {
    let _serial = serial();
    let dir = fresh_vault();
    let hash = Sha256::digest(b"{\"type\":\"webauthn.create\"}").to_vec();

    assert!(passkey_create("github.com".into(), "ada".into(), "Ada".into(), b"user-1".to_vec(), vec![0; 5]).is_err());
    assert!(passkey_create("not a host".into(), "ada".into(), "Ada".into(), b"user-1".to_vec(), hash.clone()).is_err());
    let made = passkey_create("https://GitHub.com/".into(), " ada ".into(), "Ada".into(), b"user-1".to_vec(), hash).unwrap();
    assert_eq!(made.rp_id, "github.com");
    assert_eq!(made.algorithm, -7);
    assert_eq!(made.credential_id.len(), 16);
    // rpIdHash, then UP|UV|BE|BS|AT.
    assert_eq!(&made.authenticator_data[..32], Sha256::digest(b"github.com").as_slice());
    assert_eq!(made.authenticator_data[32], 0x5d);
    // The attestation object carries the same authenticator data.
    assert!(made.attestation_object.windows(made.authenticator_data.len()).any(|window| window == made.authenticator_data));

    let listed = items().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].kind, "passkey");
    assert_eq!(listed[0].title, site_name("https://github.com".into()));

    let found = passkeys_for(Some("github.com".into())).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, made.id);
    assert_eq!(found[0].user_name, "ada");
    assert_eq!(found[0].display_name, "Ada");
    assert_eq!(found[0].credential_id, made.credential_id);
    assert_eq!(found[0].user_handle, b"user-1");
    assert!(passkeys_for(Some("gitlab.com".into())).unwrap().is_empty());
    // Another host of the same site is another relying party.
    assert!(passkeys_for(Some("gist.github.com".into())).unwrap().is_empty());
    assert_eq!(passkeys_for(None).unwrap().len(), 1);

    assert!(passkey_exists("github.com".into(), vec![b"other".to_vec(), made.credential_id.clone()]).unwrap());
    assert!(!passkey_exists("github.com".into(), vec![b"other".to_vec()]).unwrap());
    assert!(!passkey_exists("gitlab.com".into(), vec![made.credential_id.clone()]).unwrap());

    // Signing in, by item id and by credential id: the signature checks with the registered key.
    let key = VerifyingKey::from_public_key_der(&made.public_key_der).unwrap();
    let client_hash = Sha256::digest(b"{\"type\":\"webauthn.get\"}").to_vec();
    for (id, credential) in [(Some(made.id.clone()), None), (None, Some(made.credential_id.clone()))] {
        let signed = passkey_assert(id, credential, "github.com".into(), client_hash.clone()).unwrap();
        assert_eq!(signed.id, made.id);
        assert_eq!(signed.user_handle, b"user-1");
        assert_eq!(signed.credential_id, made.credential_id);
        assert_eq!(signed.authenticator_data.len(), 37);
        assert_eq!(signed.authenticator_data[32], 0x1d);
        let mut message = signed.authenticator_data.clone();
        message.extend_from_slice(&client_hash);
        key.verify(&message, &Signature::from_der(&signed.signature).unwrap()).unwrap();
    }
    // Not for another site, not with a wrong hash, not without saying which.
    assert!(passkey_assert(Some(made.id.clone()), None, "evil.example".into(), client_hash.clone()).is_err());
    assert!(passkey_assert(Some(made.id.clone()), None, "github.com".into(), vec![1, 2, 3]).is_err());
    assert!(passkey_assert(None, None, "github.com".into(), client_hash.clone()).is_err());
    assert!(passkey_assert(None, Some(b"unknown".to_vec()), "github.com".into(), client_hash.clone()).is_err());

    // A trashed passkey is no longer offered.
    trash_item(made.id.clone()).unwrap();
    assert!(passkeys_for(None).unwrap().is_empty());
    assert!(passkey_assert(Some(made.id), None, "github.com".into(), client_hash).is_err());

    lock();
    assert!(matches!(passkeys_for(None), Err(KeycoveError::Locked)));
    done(dir);
}

#[test]
fn finds_one_time_codes_for_a_site() {
    let _serial = serial();
    let dir = fresh_vault();
    let login = save_login(LoginInput {
        id: None,
        title: "Example".into(),
        username: "ada".into(),
        password: "pw".into(),
        url: Some("example.com".into()),
        package_name: None,
        app_name: None,
        notes: None,
        totp: Some("JBSWY3DPEHPK3PXP".into()),
    })
    .unwrap();
    // A login without a code is not offered.
    save_login(LoginInput {
        id: None,
        title: "Example 2".into(),
        username: "bob".into(),
        password: "pw".into(),
        url: Some("example.com".into()),
        package_name: None,
        app_name: None,
        notes: None,
        totp: None,
    })
    .unwrap();
    // An authenticator with only the issuer as its title.
    let mut authenticator = new_item("authenticator".into()).unwrap();
    authenticator.title = "GitHub".into();
    authenticator.totp = "JBSWY3DPEHPK3PXP".into();
    let authenticator = save_item(authenticator).unwrap();

    let found = find_one_time_codes(Some("login.example.com".into()), None).unwrap();
    assert_eq!(found.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), [login.as_str()]);
    let found = find_one_time_codes(Some("github.com".into()), None).unwrap();
    assert_eq!(found.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), [authenticator.as_str()]);
    let found = find_one_time_codes(None, Some("com.github.android".into())).unwrap();
    assert_eq!(found.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), [authenticator.as_str()]);
    assert!(find_one_time_codes(Some("example.org".into()), None).unwrap().is_empty());
    assert_eq!(find_one_time_codes(None, None).unwrap().len(), 2);

    let code = fill_one_time_code(login.clone()).unwrap().unwrap();
    assert_eq!(code.len(), 6);
    assert!(code.chars().all(|c| c.is_ascii_digit()));
    done(dir);
}
