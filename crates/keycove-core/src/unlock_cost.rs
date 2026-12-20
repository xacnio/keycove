//! How costly guessing the master password is: the Argon2id levels every app offers, with the
//! words that describe them. The level lives in the vault's header, so every device derives with
//! it.

use keycove_crypto::KdfParams;
use keycove_i18n::{t, tr};

/// The levels offered, from the cheapest.
pub const LEVELS: [KdfParams; 3] = [KdfParams::RECOMMENDED, KdfParams::STRONG, KdfParams::MAX_COST];

/// The levels a phone may switch to: the costliest needs more memory than many phones can spare.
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

/// The level whose settings are `kdf`, if it is one of them.
pub fn level_of(kdf: KdfParams) -> Option<usize> {
    LEVELS.iter().position(|level| *level == kdf)
}

/// The settings in words: "128 MiB of memory, 3 passes".
pub fn describe(kdf: KdfParams) -> String {
    tr!("{memory} MiB of memory, {passes} passes", memory = kdf.memory_kib / 1024, passes = kdf.iterations)
}
