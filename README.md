# Keycove

A local-first password manager and authenticator, written in Rust.

* Passwords, TOTP codes, passkeys, cards, identities, notes and files in one vault
* Free sync with no Keycove server: Google Drive (hidden app folder) or iCloud; directly with
  your own phone on your own network is planned
* Post-quantum: everything stored (the vault file and its synced copies) is sealed with 256-bit
  symmetric keys, which a quantum computer cannot meaningfully weaken; the desktop's connection to
  Google Drive uses the hybrid X25519 + ML-KEM-768 key exchange; the hybrid X-Wing KEM for pairing
  devices is written but not used by any feature yet
* Master password + Secret Key, so a stolen vault file cannot be brute-forced
* Desktop app in GPUI, browser extension through native messaging, mobile later

Security design: [docs/security.md](docs/security.md).

## Layout

| Crate | Purpose |
|---|---|
| `crates/keycove-crypto` | Key derivation, sealing, hybrid KEM, protected memory |
| `crates/keycove-core` | Item model, encrypted SQLite vault, TOTP, generator, import, audit, sync merge |
| `crates/keycove-bridge` | Browser bridge protocol and the secured named pipe |
| `crates/keycove-drive` | Sync providers behind one interface ([docs/sync.md](docs/sync.md)): Google Drive (OAuth with PKCE, hidden app folder) and iCloud (CloudKit Web Services) |
| `apps/desktop` | The Keycove desktop app (GPUI) |
| `apps/native-host` | `keycove-host`, the native messaging host the extension talks to |
| `extension` | Chromium extension (Manifest V3) |

## Development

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

Google Drive sync needs an OAuth client of type *Desktop app* with the `drive.appdata` scope.
Put it in `.env` at the repository root (ignored by git):

```
KEYCOVE_GOOGLE_CLIENT_ID=...apps.googleusercontent.com
KEYCOVE_GOOGLE_CLIENT_SECRET=...
```

iCloud sync on the desktop uses CloudKit Web Services with an API token of the
`iCloud.dev.xacnio.keycove` container whose sign-in callback is `http://localhost:53682/cloudkit`.
It goes in the same `.env`; the environment defaults to `production`:

```
KEYCOVE_CLOUDKIT_API_TOKEN=...
KEYCOVE_CLOUDKIT_ENV=development
```
