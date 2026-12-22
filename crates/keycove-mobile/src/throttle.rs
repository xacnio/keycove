// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Waits after wrong passwords (`keycove_core::throttle`), kept next to the vault, so the app, its
//! settings and the iPhone's extensions share them.

use crate::{KeycoveError, Result, State};
use keycove_core::throttle::{Throttle, message};
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Password {
    Master,
    Section,
}

/// Counts the file couldn't take.
static UNSAVED: Mutex<[Throttle; 2]> = Mutex::new([Throttle::NONE; 2]);

fn path(state: &State, password: Password) -> PathBuf {
    state.dir.join(match password {
        Password::Master => "master-attempts",
        Password::Section => "section-attempts",
    })
}

fn unsaved(password: Password, change: impl FnOnce(&mut Throttle)) -> Throttle {
    let mut all = UNSAVED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    change(&mut all[password as usize]);
    all[password as usize]
}

fn read(state: &State, password: Password) -> Throttle {
    let saved = match std::fs::read(path(state, password)) {
        Ok(bytes) => Throttle::decode(&bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Throttle::default(),
        Err(_) => Throttle::USED_UP,
    };
    saved.stricter(unsaved(password, |_| ()))
}

/// Runs `check` unless a wait is on. `WrongCredentials` counts as a wrong password, and `Ok` clears
/// the count.
pub(crate) fn guarded<T>(state: &mut State, password: Password, check: impl FnOnce(&mut State) -> Result<T>) -> Result<T> {
    let mut throttle = read(state, password);
    if let Some(wait) = throttle.wait(keycove_core::now_ms()) {
        return Err(KeycoveError::Failed(message(wait)));
    }
    let result = check(state);
    match &result {
        Ok(_) => forget(state, password),
        Err(KeycoveError::WrongCredentials) => {
            throttle.failed(keycove_core::now_ms());
            let saved = std::fs::write(path(state, password), throttle.encode()).is_ok();
            unsaved(password, |kept| *kept = if saved { Throttle::default() } else { throttle });
        }
        Err(_) => {}
    }
    result
}

pub(crate) fn forget(state: &State, password: Password) {
    let _ = std::fs::remove_file(path(state, password));
    unsaved(password, |kept| *kept = Throttle::default());
}
