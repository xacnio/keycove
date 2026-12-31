# Third-party notices

Keycove is built on the open-source projects below. Each is used under the license shown; the full
license text is in each project's repository. The phone apps show the same list in Settings › About ›
Open-source licenses, from [`android/app/src/main/assets/open_source.json`](android/app/src/main/assets/open_source.json).

## Vault engine (Rust, in the Android and iPhone apps)

| Project | Crates | License |
| --- | --- | --- |
| [UniFFI](https://github.com/mozilla/uniffi-rs) | uniffi | MPL-2.0 |
| [rusqlite](https://github.com/rusqlite/rusqlite) | rusqlite, libsqlite3-sys | MIT |
| [SQLite](https://sqlite.org/copyright.html) | sqlite3 (bundled) | Public domain |
| [Serde](https://github.com/serde-rs/serde) | serde | MIT OR Apache-2.0 |
| [serde_json](https://github.com/serde-rs/json) | serde_json | MIT OR Apache-2.0 |
| [RustCrypto password hashes](https://github.com/RustCrypto/password-hashes) | argon2 | MIT OR Apache-2.0 |
| [RustCrypto AEADs](https://github.com/RustCrypto/AEADs) | chacha20poly1305 | MIT OR Apache-2.0 |
| [RustCrypto KEMs](https://github.com/RustCrypto/KEMs) | x-wing, ml-kem | MIT OR Apache-2.0 |
| [RustCrypto hashes](https://github.com/RustCrypto/hashes) | sha1, sha2 | MIT OR Apache-2.0 |
| [RustCrypto MACs](https://github.com/RustCrypto/MACs) | hmac | MIT OR Apache-2.0 |
| [RustCrypto KDFs](https://github.com/RustCrypto/KDFs) | hkdf | MIT OR Apache-2.0 |
| [RustCrypto block ciphers](https://github.com/RustCrypto/block-ciphers) | aes, twofish | MIT OR Apache-2.0 |
| [RustCrypto stream ciphers](https://github.com/RustCrypto/stream-ciphers) | chacha20, salsa20 | MIT OR Apache-2.0 |
| [RustCrypto block modes](https://github.com/RustCrypto/block-modes) | cbc | MIT OR Apache-2.0 |
| [RustCrypto signatures](https://github.com/RustCrypto/signatures) | ml-dsa | MIT OR Apache-2.0 |
| [RustCrypto RSA](https://github.com/RustCrypto/RSA) | rsa | MIT OR Apache-2.0 |
| [RustCrypto elliptic curves](https://github.com/RustCrypto/elliptic-curves) | p256, p384 | MIT OR Apache-2.0 |
| [RustCrypto SSH](https://github.com/RustCrypto/SSH) | ssh-key, ssh-encoding | MIT OR Apache-2.0 |
| [RustCrypto formats](https://github.com/RustCrypto/formats) | der, spki, pkcs8, sec1, x509-cert, base64ct | MIT OR Apache-2.0 |
| [RustCrypto traits](https://github.com/RustCrypto/traits) | signature | MIT OR Apache-2.0 |
| [RustCrypto utils](https://github.com/RustCrypto/utils) | zeroize | MIT OR Apache-2.0 |
| [curve25519-dalek](https://github.com/dalek-cryptography/curve25519-dalek) | ed25519-dalek, curve25519-dalek | BSD-3-Clause |
| [subtle](https://github.com/dalek-cryptography/subtle) | subtle | BSD-3-Clause |
| [getrandom](https://github.com/rust-random/getrandom) | getrandom | MIT OR Apache-2.0 |
| [rust-url](https://github.com/servo/rust-url) | url | MIT OR Apache-2.0 |
| [psl](https://github.com/addr-rs/psl) | psl, psl-types | MIT OR Apache-2.0 |
| [Public Suffix List](https://publicsuffix.org) | data compiled into psl | MPL-2.0 |
| [rust-base64](https://github.com/marshallpierce/rust-base64) | base64 | MIT OR Apache-2.0 |
| [flate2](https://github.com/rust-lang/flate2-rs) | flate2 | MIT OR Apache-2.0 |
| [miniz_oxide](https://github.com/Frommi/miniz_oxide) | miniz_oxide | MIT OR Zlib OR Apache-2.0 |
| [zip2](https://github.com/zip-rs/zip2) | zip | MIT |
| [keepass-rs](https://github.com/sseemayer/keepass-rs) | keepass | MIT |
| [rust-argon2](https://github.com/sru-systems/rust-argon2) | rust-argon2 | MIT OR Apache-2.0 |
| [quick-xml](https://github.com/tafia/quick-xml) | quick-xml | MIT |
| [chrono](https://github.com/chronotope/chrono) | chrono | MIT OR Apache-2.0 |
| [uuid](https://github.com/uuid-rs/uuid) | uuid | Apache-2.0 OR MIT |
| [secrecy](https://github.com/iqlusioninc/crates/tree/main/secrecy) | secrecy | Apache-2.0 OR MIT |
| [rust-bip39](https://github.com/rust-bitcoin/rust-bip39) | bip39 | CC0-1.0 |
| [region](https://github.com/darfink/region-rs) | region | MIT |
| [unicode-normalization](https://github.com/unicode-rs/unicode-normalization) | unicode-normalization | (MIT OR Apache-2.0) AND Unicode-3.0 |
| [hayro](https://github.com/LaurenzV/hayro) | hayro | MIT OR Apache-2.0 |
| [sys-locale](https://github.com/1Password/sys-locale) | sys-locale | MIT OR Apache-2.0 |
| [image-rs](https://github.com/image-rs/image) | image, gif, image-webp | MIT OR Apache-2.0 |

## Android app

| Project | Libraries | License |
| --- | --- | --- |
| [Kotlin](https://github.com/JetBrains/kotlin) | kotlin-stdlib | Apache-2.0 |
| [AndroidX and Jetpack Compose](https://github.com/androidx/androidx) | compose, material3, core, activity, fragment, lifecycle, biometric, autofill | Apache-2.0 |
| [Material Design Icons](https://github.com/google/material-design-icons) | material-icons-extended | Apache-2.0 |
| [Java Native Access](https://github.com/java-native-access/jna) | jna | Apache-2.0 OR LGPL-2.1 |
| [ZXing](https://github.com/zxing/zxing) | zxing core | Apache-2.0 |

## Desktop app and browser host (Rust)

The vault engine above, plus the projects below. `cargo metadata` lists every crate in the build with
its license; all of them are under permissive or weak-copyleft licenses compatible with the GPL.

| Project | Crates | License |
| --- | --- | --- |
| [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui) (vendored in `vendor/gpui`, with changes) | gpui | Apache-2.0 |
| [GPUI Component](https://github.com/longbridge/gpui-component) (vendored in `vendor/gpui-component`, with changes) | gpui-component | Apache-2.0 |
| [xattr](https://github.com/Stebalien/xattr) (vendored in `vendor/xattr`) | xattr | MIT OR Apache-2.0 |
| [windows-rs](https://github.com/microsoft/windows-rs) | windows | MIT OR Apache-2.0 |
| [tray-icon](https://github.com/tauri-apps/tray-icon) | tray-icon | MIT OR Apache-2.0 |
| [rustls](https://github.com/rustls/rustls) | rustls | Apache-2.0 OR ISC OR MIT |
| [AWS-LC](https://github.com/aws/aws-lc-rs) | aws-lc-rs, aws-lc-sys | ISC AND Apache-2.0 (and others, see the project) |
| [webpki-roots](https://github.com/rustls/webpki-roots) | webpki-roots | CDLA-Permissive-2.0 |
| [ureq](https://github.com/algesten/ureq) | ureq | MIT OR Apache-2.0 |
| [qrcode-rust](https://github.com/kennytm/qrcode-rust) | qrcode | MIT OR Apache-2.0 |
| [include_dir](https://github.com/Michael-F-Bryan/include_dir) | include_dir | MIT |
| [dirs](https://github.com/dirs-dev/dirs-rs) | dirs | MIT OR Apache-2.0 |
| [futures-rs](https://github.com/rust-lang/futures-rs) | futures | MIT OR Apache-2.0 |
| [security-framework](https://github.com/kornelski/rust-security-framework) (macOS) | security-framework | MIT OR Apache-2.0 |
| [secret-service](https://github.com/hwchen/secret-service-rs), [zbus](https://github.com/dbus2/zbus), [ksni](https://github.com/iovxw/ksni), [x11rb](https://github.com/psychon/x11rb) (Linux) | secret-service, zbus, ksni, x11rb | MIT OR Apache-2.0, MIT, Unlicense |
| [embed-resource](https://github.com/nabijaczleweli/rust-embed-resource) (build) | embed-resource | MIT |

## Fonts

- **Geist and Geist Mono** by Vercel — <https://github.com/vercel/geist-font>
  Licensed under the [SIL Open Font License 1.1](https://openfontlicense.org).

## Icons

- **Lucide** — <https://lucide.dev>, with icons from **Feather** by Cole Bemis — <https://feathericons.com>
  Some icons in `apps/desktop/assets/icons` and on the website are from Lucide or based on it. Licensed under the
  ISC License, the Feather icons under the MIT License: the full text is in
  [`apps/desktop/assets/icons/LICENSE-LUCIDE.txt`](apps/desktop/assets/icons/LICENSE-LUCIDE.txt).

## Trusted browser list (`android/app/src/main/res/raw/privileged_browsers.json`)

A copy of the list Google publishes for passkey providers at
<https://www.gstatic.com/gpm-passkeys-privileged-apps/apps.json>.

## Card data (`crates/keycove-core/data/cards.bin`)

`cards.bin` is built by `scripts/build_card_data.py` from the sources below. Keycove reads it on the
device to show a card's bank and network; card numbers are never sent anywhere.

- **binlist-data** by Techbuddie Solutions — <https://github.com/Techbuddie-Solutions/binlist-data>
  Licensed under the [Creative Commons Attribution 4.0 International License](https://creativecommons.org/licenses/by/4.0/).
  It merges two CC BY 4.0 sources:
  - **binlist-data** by Ian Nuttall — <https://github.com/iannuttall/binlist-data>
  - **bin-list-data** by Venelin Kochev — <https://github.com/venelinkochev/bin-list-data>

  Changes: issuer names were normalised, overlapping ranges were flattened, and only the issuer,
  card program, network, card type and business/virtual flags were kept.

- **turkey-binlist-json** by mamuk0 — <https://github.com/mamuk0/turkey-binlist-json>
  Licensed under the Apache License, Version 2.0 (<https://www.apache.org/licenses/LICENSE-2.0>).
  Changes: bank names were mapped to their common Turkish names and merged with the data above,
  taking precedence for Turkish ranges.

The data is provided as is; a bank or program shown for a card number may be wrong or out of date.
