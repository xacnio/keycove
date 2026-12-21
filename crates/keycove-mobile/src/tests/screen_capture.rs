// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

use super::serial;
use crate::*;

const MINUTE: i64 = 60_000;

fn fresh_vault() -> std::path::PathBuf {
    lock();
    let dir = std::env::temp_dir().join(format!("keycove-mobile-capture-{}", ItemId::generate().unwrap()));
    start(dir.to_string_lossy().into_owned(), "en".into());
    create_vault(b"master password".to_vec()).unwrap();
    dir
}

fn done(dir: std::path::PathBuf) {
    lock();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn allowances_seal_open_and_are_voided() {
    let _serial = serial();
    let dir = fresh_vault();
    let until = keycove_core::now_ms() + 15 * MINUTE;
    let timed = seal_capture_allowance("timed".into(), Some(until)).unwrap();
    assert_eq!(
        open_capture_allowance(timed.clone()),
        Some(CaptureAllowance { mode: "timed".into(), until_ms: Some(until) })
    );
    // Sealing another voids it.
    let permanent = seal_capture_allowance("permanent".into(), None).unwrap();
    assert_eq!(open_capture_allowance(timed.clone()), None);
    let opened = open_capture_allowance(permanent.clone());
    assert_eq!(opened, Some(CaptureAllowance { mode: "permanent".into(), until_ms: None }));

    // Changed, made up or not one at all.
    for at in [0, 8, 9, 20, permanent.len() - 1] {
        let mut flipped = permanent.clone();
        flipped[at] ^= 0x01;
        assert_eq!(open_capture_allowance(flipped), None, "byte {at}");
    }
    assert_eq!(open_capture_allowance(vec![0; permanent.len()]), None);
    assert_eq!(open_capture_allowance(Vec::new()), None);

    // Locked: nothing opens, nothing is sealed; unlocked again it still opens.
    let key = vault_key().unwrap();
    lock();
    assert_eq!(open_capture_allowance(permanent.clone()), None);
    assert!(matches!(seal_capture_allowance("permanent".into(), None), Err(KeycoveError::Locked)));
    assert!(matches!(revoke_capture_allowances(), Err(KeycoveError::Locked)));
    unlock_with_key(key).unwrap();
    assert_eq!(open_capture_allowance(permanent.clone()), opened);

    // Turned back on: the stored permanent allowance no longer opens.
    revoke_capture_allowances().unwrap();
    assert_eq!(open_capture_allowance(permanent.clone()), None);

    // Bad requests.
    for (mode, until_ms) in [
        ("until_lock", None),
        ("", None),
        ("timed", None),
        ("timed", Some(keycove_core::now_ms() - 1)),
        ("timed", Some(keycove_core::now_ms() + 25 * 60 * MINUTE)),
    ] {
        assert!(matches!(seal_capture_allowance(mode.into(), until_ms), Err(KeycoveError::Failed(_))), "{mode}");
    }

    // Run out.
    let soon = seal_capture_allowance("timed".into(), Some(keycove_core::now_ms() + 300)).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(400));
    assert_eq!(open_capture_allowance(soon), None);

    // Another vault's.
    let other = fresh_vault();
    assert_eq!(open_capture_allowance(permanent), None);
    done(other);
    done(dir);
}
