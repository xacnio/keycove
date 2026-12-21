# Licenses

Copyright © 2026 Alperen Çetin (xacnio). Keycove is under two licenses, by folder:

| Part | Folders | License |
|---|---|---|
| **The Keycove core**: the Rust libraries for the vault, encryption, sync, import and the bridge the apps share | `crates/` | [GNU General Public License v3.0 or later](LICENSES/GPL-3.0-or-later.txt) |
| **The apps and everything else**: desktop, Android, Wear OS, iPhone, iPad, Apple Watch, the Mac AutoFill extension, the browser extension, the native messaging host, the website, scripts, artwork and documents | everything outside `crates/` and `vendor/` | [PolyForm Strict License 1.0.0](LICENSES/PolyForm-Strict-1.0.0.md) |
| **Third-party code** | `vendor/`, and the dependencies in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) | Each project's own license |

Each source file names its license in its `SPDX-License-Identifier` line.

## What this means

* **The core is free software.** You may use, study, change and share the crates in `crates/` under the
  GPL, including in your own GPL-licensed apps.
* **The apps are source-available, not open source.** You may read their code, and build and run it for
  personal, noncommercial use, for example to check that the published apps match this code or to
  research their security. You may not publish, distribute or sell them, changed or not, or make new
  works from their code. See the PolyForm Strict License for the exact terms.
* **The name and logo** are not licensed by either: see [TRADEMARK.md](TRADEMARK.md).

For any other use, write to keycove@xacnio.dev.
