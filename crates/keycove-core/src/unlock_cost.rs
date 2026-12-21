// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Argon2id cost levels offered by every app. The level is stored in the vault header.

use keycove_crypto::KdfParams;
use keycove_i18n::{t, tr};

/// Cheapest first.
pub const LEVELS: [KdfParams; 3] = [KdfParams::RECOMMENDED, KdfParams::STRONG, KdfParams::MAX_COST];

/// Levels a phone may pick: the costliest needs more memory than many phones have.
pub const PHONE_LEVELS: usize = 2;

pub fn name(level: usize) -> &'static str {
    match level {
        0 => t("Standard"),
        1 => t("Strong"),
        _ => t("Maximum"),
    }
}

pub fn about(level: usize) -> &'static str {
    match level {
        0 => t("128 MiB of memory for every guess — the default. Quick to unlock, and works on every phone."),
        1 => t("256 MiB a guess: twice the memory an attacker must buy to go fast. A little slower to unlock; older phones may run short of memory."),
        _ => t("512 MiB a guess: costly to attack in bulk. Many phones can’t spare this — pick it only if every device that unlocks this vault is a recent computer."),
    }
}

pub fn level_of(kdf: KdfParams) -> Option<usize> {
    LEVELS.iter().position(|level| *level == kdf)
}

/// The settings in words: "128 MiB of memory, 3 passes".
pub fn describe(kdf: KdfParams) -> String {
    tr!("{memory} MiB of memory, {passes} passes", memory = kdf.memory_kib / 1024, passes = kdf.iterations)
}
