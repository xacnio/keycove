# Keycove

A local-first password manager and authenticator, written in Rust.

* Passwords, TOTP codes, passkeys, cards, identities, notes and files in one vault
* Free sync with no Keycove server: Google Drive (hidden app folder) or directly with your own
  phone on your own network
* Post-quantum: hybrid X25519 + ML-KEM-768 wherever devices exchange keys, 256-bit symmetric
  encryption everywhere else
* Master password + Secret Key, so a stolen vault file cannot be brute-forced
* Desktop app in GPUI, browser extension through native messaging, mobile later

Security design: [docs/security.md](docs/security.md).

## Layout

| Crate | Purpose |
|---|---|
| `crates/keycove-crypto` | Key derivation, sealing, hybrid KEM, protected memory |
| `crates/keycove-core` | Item model, encrypted SQLite vault, TOTP, generator, import, audit, sync merge |
| `crates/keycove-bridge` | Browser bridge protocol and the secured named pipe |
| `crates/keycove-drive` | Google Drive transport: OAuth (PKCE) and the hidden app folder |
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

Google Drive sync needs an OAuth client of type *Desktop app* with the `drive.appdata` scope.
Put it in `.env` at the repository root (ignored by git):

```
KEYCOVE_GOOGLE_CLIENT_ID=...apps.googleusercontent.com
KEYCOVE_GOOGLE_CLIENT_SECRET=...
```
