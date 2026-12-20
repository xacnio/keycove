//! The certificates and keys in `testdata/` were made with openssl for these tests only.

use super::*;

const EC_CERT: &str = include_str!("../testdata/ec.crt");
const EC_KEY: &str = include_str!("../testdata/ec.key");
const EC_KEY_ENCRYPTED: &str = include_str!("../testdata/ec-encrypted.key");
const RSA_CERT: &str = include_str!("../testdata/rsa.crt");
const RSA_KEY: &str = include_str!("../testdata/rsa-pkcs1.key");
const ED_CERT: &str = include_str!("../testdata/ed.crt");
const ED_KEY: &str = include_str!("../testdata/ed.key");

#[test]
fn reads_names_dates_and_fingerprint() {
    let certs = read(EC_CERT).unwrap();
    assert_eq!(certs.len(), 1);
    let cert = &certs[0];
    assert_eq!(cert.subject, "keycove.test");
    assert_eq!(cert.issuer, "keycove.test");
    assert!(cert.self_signed);
    assert_eq!(cert.domains, ["keycove.test", "www.keycove.test", "192.0.2.10"]);
    assert_eq!(cert.key_type, "ECDSA P-256");
    assert_eq!(
        cert.fingerprint,
        "07:B2:D4:5B:33:16:16:1F:D4:1C:F9:94:68:86:88:10:18:EC:83:94:EE:25:CF:5C:46:66:E0:68:67:D3:E7:54"
    );
    assert!(cert.not_after - cert.not_before > 3600 * 24 * 3600);
    assert_eq!(cert.names(), ["keycove.test", "www.keycove.test", "192.0.2.10"]);

    assert_eq!(read(RSA_CERT).unwrap()[0].key_type, "RSA 2048");
    assert_eq!(read(ED_CERT).unwrap()[0].key_type, "Ed25519");
    assert_eq!(read(ED_CERT).unwrap()[0].names(), ["ed.keycove.test"]);
}

#[test]
fn reads_a_chain_with_text_around_it() {
    let text = format!("subject=CN = keycove.test\r\n{}\nissuer=…\n{}", EC_CERT.replace('\n', "\r\n"), RSA_CERT);
    let certs = read(&text).unwrap();
    assert_eq!(certs.len(), 2);
    assert_eq!(certs[1].subject, "rsa.keycove.test");
    assert_eq!(blocks(&text).len(), 2);
    assert_eq!(read("hello"), Err(CertError::NotACertificate));
    let broken = EC_CERT.replacen("MII", "XXX", 1);
    assert_eq!(read(&broken), Err(CertError::Damaged));
}

#[test]
fn checks_the_key_against_the_certificate() {
    let ec = &read(EC_CERT).unwrap()[0];
    let rsa = &read(RSA_CERT).unwrap()[0];
    let ed = &read(ED_CERT).unwrap()[0];
    assert_eq!(check_key(ec, EC_KEY, ""), KeyCheck::Matches);
    assert_eq!(check_key(rsa, RSA_KEY, ""), KeyCheck::Matches);
    assert_eq!(check_key(ed, ED_KEY, ""), KeyCheck::Matches);
    assert_eq!(check_key(ec, RSA_KEY, ""), KeyCheck::Mismatch);
    assert_eq!(check_key(rsa, ED_KEY, ""), KeyCheck::Mismatch);
    assert_eq!(check_key(ec, EC_KEY_ENCRYPTED, ""), KeyCheck::NeedsPassword);
    assert_eq!(check_key(ec, EC_KEY_ENCRYPTED, "yanlış"), KeyCheck::WrongPassword);
    assert_eq!(check_key(ec, EC_KEY_ENCRYPTED, "test-parola"), KeyCheck::Matches);
    assert_eq!(check_key(ec, EC_CERT, ""), KeyCheck::Unreadable);
    // Windows line endings, as pasted from a file saved on Windows.
    assert_eq!(check_key(ec, &EC_KEY.replace('\n', "\r\n"), ""), KeyCheck::Matches);
}

#[test]
fn validity_counts_days() {
    let day = 86_400;
    assert_eq!(validity(100, 100 + 90 * day, 50), Validity::NotYet);
    assert_eq!(validity(0, 90 * day, 0), Validity::Valid { days_left: 90 });
    assert_eq!(validity(0, 90 * day, 70 * day), Validity::Soon { days_left: 20 });
    assert_eq!(validity(0, 90 * day, 93 * day), Validity::Expired { days_ago: 3 });
}

#[test]
fn a_pasted_fullchain_is_split_and_the_key_checked() {
    let fullchain = format!("{EC_CERT}{RSA_CERT}");
    let read = prepare(&fullchain, "", EC_KEY, "").unwrap();
    assert_eq!(blocks(&read.leaf).len(), 1);
    assert_eq!(super::read(&read.chain).unwrap()[0].subject, "rsa.keycove.test");
    assert_eq!(read.title, "keycove.test");
    assert_eq!(read.subtitle, "keycove.test, www.keycove.test +1");
    // Pasting the same chain again into its own field does not double it.
    let again = prepare(&fullchain, &read.chain, EC_KEY, "").unwrap();
    assert_eq!(blocks(&again.chain).len(), 1);

    assert!(prepare(EC_CERT, "", RSA_KEY, "").unwrap_err().contains("different certificate"));
    assert!(prepare("", "", "", "").is_err());
    assert!(prepare(EC_CERT, "garbage", "", "").is_err());
}

#[test]
fn loads_pem_and_der_files() {
    assert_eq!(file_text(EC_CERT.as_bytes(), "pem", true).unwrap(), EC_CERT.trim());
    let (_, der) = der::pem::decode_vec(EC_CERT.replace('\r', "").trim().as_bytes()).unwrap();
    let pem = file_text(&der, "cer", true).unwrap();
    assert_eq!(super::read(&pem).unwrap()[0].subject, "keycove.test");
    assert!(file_text(&der, "der", false).is_err());
    assert!(file_text(b"x", "P12", true).is_err());
    assert_eq!(fullchain("A", ""), "A\n");
    assert_eq!(fullchain("A\n", "B"), "A\nB\n");
}

#[test]
fn validity_and_key_check_words() {
    assert_eq!(Validity::Valid { days_left: 40 }.label(), "Valid · 40 days left");
    assert_eq!(Validity::Soon { days_left: 0 }.label(), "Expires today");
    assert_eq!(Validity::Soon { days_left: 1 }.label(), "Expires in 1 day");
    assert_eq!(Validity::Expired { days_ago: 3 }.label(), "Expired 3 days ago");
    assert_eq!((Validity::Expired { days_ago: 3 }.key(), Validity::Expired { days_ago: 3 }.days()), ("expired", 3));
    assert_eq!((Validity::NotYet.key(), Validity::NotYet.label()), ("not_yet", "Not valid yet".to_owned()));
    assert_eq!(KeyCheck::WrongPassword.key(), KeyCheck::NeedsPassword.key());
    assert_eq!(KeyCheck::Mismatch.label(), "Key doesn’t match this certificate");
}
