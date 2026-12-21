# Keycove

A local-first password manager and authenticator. No account, no Keycove server: your vault lives
on your devices and syncs through a cloud storage you already have.

> **Status: early.** The security design ([docs/security.md](docs/security.md)) has not had an
> outside review yet. Keep an export of your vault somewhere safe while that is the case.

## Why Keycove

* **Nothing to sign up for.** There is no Keycove account and no Keycove server that could be
  breached, sold or shut down. A vault syncs through Google Drive (a hidden app folder) or iCloud;
  the storage only ever sees sealed files ([docs/sync.md](docs/sync.md)).
* **Master password + Secret Key.** A stolen vault file cannot be brute-forced: the key that opens it
  also needs a 128-bit Secret Key that never leaves your devices.
* **Post-quantum where it counts.** Everything stored is sealed with 256-bit symmetric keys; the
  desktop's connection to Google Drive uses the hybrid X25519 + ML-KEM-768 key exchange.
* **Everything in one vault.** Passwords, two-factor (TOTP) codes, passkeys, cards, identities,
  SSH keys, certificates, Wi-Fi, notes and files.
* **Free.** Every feature, on every platform.

## Platforms

| Platform | What it does |
|---|---|
| **Windows** (desktop app) | Full vault, quick window with a global shortcut, auto-type, Windows Hello unlock, SSH agent, browser extension host |
| **macOS, Linux** (desktop app) | The same app; Touch ID and the Mac AutoFill extension on macOS. Less tested than Windows |
| **Android** | Autofill, passkeys and passwords through Credential Manager, a Quick Settings tile, share to Keycove, Wear OS codes |
| **iPhone and iPad** | AutoFill (passwords, passkeys, codes, text), widgets, Share extension, Apple Watch codes |
| **Chromium browsers** | Extension that fills from the desktop app over native messaging |

Imports: Bitwarden (JSON, encrypted JSON, CSV), 1Password (`.1pux`), KeePass (KDBX), Kaspersky Password
Manager, `otpauth://` lists, Chrome and other CSV exports, and Credential Exchange from other apps on iOS 26.

## How it fits together

The vault engine is one Rust code base shared by every app:

| Crate | Purpose |
|---|---|
| `crates/keycove-crypto` | Key derivation, sealing, hybrid KEM, protected memory |
| `crates/keycove-core` | Item model, encrypted SQLite vault, TOTP, generator, import, audit, sync merge |
| `crates/keycove-sync` | The sync engine: snapshots, blobs, the shared look |
| `crates/keycove-drive` | Sync providers behind one interface: Google Drive (OAuth with PKCE) and iCloud (CloudKit Web Services), the breach check |
| `crates/keycove-mobile` | The engine's API for the phone apps, through [UniFFI](https://github.com/mozilla/uniffi-rs) |
| `crates/keycove-bridge` | Browser bridge protocol and the secured named pipe |
| `crates/keycove-ssh`, `keycove-cert`, `keycove-pdf` | SSH keys and agent, certificates, PDF export |
| `crates/keycove-i18n` | The desktop's texts (English, Turkish) |
| `apps/desktop` | The desktop app ([GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui)) |
| `apps/native-host` | `keycove-host`, the native messaging host the extension talks to |
| `android/` | Android app (Kotlin, Jetpack Compose) and the Wear OS app |
| `ios/` | iPhone, iPad and Apple Watch apps (SwiftUI); see [ios/README.md](ios/README.md) |
| `macos/` | The Mac AutoFill extension |
| `extension/` | Chromium extension (Manifest V3) |

## Building

You need a recent stable Rust toolchain.

### Desktop

```
cargo test
cargo run -p keycove
```

A release folder (app, native host and extension side by side) and a zip:

```
powershell -File scripts/package.ps1
```

On macOS, `Keycove.app` with the native host inside it (signed ad hoc, or with
`KEYCOVE_SIGN_IDENTITY="Developer ID Application: …"`):

```
scripts/macos-app.sh
```

The app tells Chrome, Edge, Brave, Chromium, Vivaldi and Arc where its host is when it starts.

With an Apple developer team (`DEVELOPMENT_TEAM` in `ios/Local.xcconfig`, shared with the iPhone
app, and Xcode signed in to that account) the script also builds the AutoFill extension in `macos/`
and puts it in the app. Turn it on in System Settings › General › AutoFill & Passwords: Safari and
other apps then offer Keycove's logins. The extension keeps no vault of its own; it asks the
running Keycove app over a socket in the App Group folder the two share.

Touch ID (Settings › Security) works like Windows Hello: after the master password has opened the
vault once since the Mac started, Touch ID or an Apple Watch opens it. The secret behind it is kept
in the login keychain for Keycove alone. A debug build started with
`open --env KEYCOVE_TOUCH_ID_PASSWORD=1 target/dist/Keycove.app` offers it on Macs without a sensor,
asking for the login password instead.

### Android

Android Studio's SDK, NDK `27.0.12077973` and [`cargo-ndk`](https://github.com/bbqsrc/cargo-ndk)
(`cargo install cargo-ndk`, `rustup target add aarch64-linux-android x86_64-linux-android`). Gradle
builds the Rust engine and its Kotlin bindings itself:

```
cd android
./gradlew :app:assembleDebug
```

`-PskipCargo` skips the Rust step when nothing under `crates/` changed.

### iPhone, iPad and Apple Watch

On a Mac with Xcode and XcodeGen: see [ios/README.md](ios/README.md).

### Sync credentials

A build without them works fully offline; only the sync providers say they are not set up.

Google Drive sync needs an OAuth client of type *Desktop app* with the `drive.appdata` scope.
Put it in `.env` at the repository root (ignored by git):

```
KEYCOVE_GOOGLE_CLIENT_ID=...apps.googleusercontent.com
KEYCOVE_GOOGLE_CLIENT_SECRET=...
```

iCloud sync on the desktop and Android uses CloudKit Web Services with an API token of the app's
CloudKit container whose sign-in callback is `http://localhost:53682/cloudkit`. It goes in the same
`.env`; the environment defaults to `production`:

```
KEYCOVE_CLOUDKIT_API_TOKEN=...
KEYCOVE_CLOUDKIT_ENV=development
```

If you publish your own build, use your own OAuth client, CloudKit container, bundle ids and
package name, and a name other than Keycove (see [Trademark](#trademark)).

## Support

Keycove is free and has no server to pay for, but it takes a lot of time to build. If it is useful
to you, you can support it through [GitHub Sponsors](https://github.com/sponsors/xacnio) or
[Buy Me a Coffee](https://buymeacoffee.com/xacnio).

## Security

Found a vulnerability? Please report it privately: see [SECURITY.md](SECURITY.md).
The design, the threat model and what is out of scope are in [docs/security.md](docs/security.md).

## Contributing

Issues and pull requests are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) first.

## License

Copyright © 2026 Alperen Çetin (xacnio).

Keycove is under two licenses, by folder (details in [LICENSE.md](LICENSE.md)):

* **The core** (`crates/`), the Rust libraries for the vault, encryption, sync and import that every app
  shares, is free software under the [GNU General Public License](LICENSES/GPL-3.0-or-later.txt), version 3
  or (at your option) any later version.
* **The apps and everything else** (desktop, Android, iOS, the extensions, the website, scripts and
  artwork) are source-available under the [PolyForm Strict License 1.0.0](LICENSES/PolyForm-Strict-1.0.0.md):
  you may read the code and build it for personal, noncommercial use, such as checking or researching the
  official apps, but not publish, distribute, sell or change it.

Third-party code
and data it uses are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## Trademark

Neither license covers the name. "Keycove" and the Keycove logo identify the official apps;
see [TRADEMARK.md](TRADEMARK.md) for what you may and may not do with them in a fork.
