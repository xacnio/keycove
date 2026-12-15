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
| `crates/keycove-core` | Item model, encrypted SQLite vault, TOTP, password generator |

## Development

```
cargo test
```
