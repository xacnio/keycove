//! Embeds Keycove's Google OAuth client from the workspace `.env` (or the environment).
//!
//! Google treats a desktop app's client secret as public; it only identifies the app. The
//! values never reach git because `.env` is ignored.

use std::{env, fs, path::Path};

const KEYS: [&str; 2] = ["KEYCOVE_GOOGLE_CLIENT_ID", "KEYCOVE_GOOGLE_CLIENT_SECRET"];

fn main() {
    let root = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../.env");
    println!("cargo:rerun-if-changed={}", root.display());
    let file = fs::read_to_string(&root).unwrap_or_default();
    for key in KEYS {
        println!("cargo:rerun-if-env-changed={key}");
        let value = env::var(key).ok().or_else(|| {
            file.lines()
                .filter(|line| !line.trim_start().starts_with('#'))
                .filter_map(|line| line.split_once('='))
                .find(|(name, _)| name.trim() == key)
                .map(|(_, value)| value.trim().trim_matches(['"', '\'']).to_owned())
        });
        println!("cargo:rustc-env={key}={}", value.unwrap_or_default());
    }
}
