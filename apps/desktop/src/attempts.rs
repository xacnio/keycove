// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Waits after wrong passwords (`keycove_core::throttle`), for every place that asks for one: the
//! unlock screen, the browser, the quick window and the forms inside the open vault. Kept per
//! profile in a file sealed with the device key, so restarting the app doesn't start over.

use crate::store;
use keycove_core::throttle::{Throttle, message};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAGIC: &[u8] = b"KCUA1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    Master,
    Section,
}

/// The count while the app runs, for a file that was deleted or couldn't be sealed.
static RUNNING: Mutex<Option<HashMap<PathBuf, Throttle>>> = Mutex::new(None);

fn running<T>(work: impl FnOnce(&mut HashMap<PathBuf, Throttle>) -> T) -> T {
    let mut running = RUNNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    work(running.get_or_insert_default())
}

fn path(asked: Asked) -> PathBuf {
    store::profile_dir().join(match asked {
        Asked::Master => "unlock-attempts.sealed",
        Asked::Section => "section-attempts.sealed",
    })
}

fn read(path: &Path) -> Throttle {
    let saved = match std::fs::read(path) {
        Ok(sealed) => crate::platform::unprotect(&sealed)
            .ok()
            .and_then(|plain| plain.expose().strip_prefix(MAGIC).map(Throttle::decode))
            .unwrap_or(Throttle::USED_UP),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Throttle::NONE,
        Err(_) => Throttle::USED_UP,
    };
    saved.stricter(running(|running| running.get(path).copied().unwrap_or_default()))
}

/// The message to show while a wait is on.
pub fn blocked(asked: Asked) -> Option<String> {
    read(&path(asked)).wait(keycove_core::now_ms()).map(message)
}

pub fn failed(asked: Asked) {
    let path = path(asked);
    let mut throttle = read(&path);
    throttle.failed(keycove_core::now_ms());
    let mut plain = MAGIC.to_vec();
    plain.extend_from_slice(&throttle.encode());
    if let Ok(sealed) = crate::platform::protect(&plain) {
        let _ = store::write_private(&path, &sealed);
    }
    running(|running| running.insert(path, throttle));
}

pub fn succeeded(asked: Asked) {
    let path = path(asked);
    let _ = std::fs::remove_file(&path);
    running(|running| running.remove(&path));
}
