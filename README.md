<p align="center">
  <img src="design/app-icons/violet.svg" width="128" alt="Keycove logo">
</p>

<h1 align="center">Keycove</h1>

<p align="center">
  A local-first password manager and authenticator.<br>
  No account, no Keycove server: your vault lives on your devices and syncs through storage you already have.
</p>

<p align="center">
  <a href="LICENSE.md"><img alt="Core: GPL-3.0-or-later, apps: PolyForm Strict" src="https://img.shields.io/badge/license-GPL%20core%20%C2%B7%20source--available%20apps-7262FF"></a>
  <img alt="Platforms" src="https://img.shields.io/badge/platforms-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux%20%C2%B7%20Android%20%C2%B7%20iOS-20202D">
  <img alt="Core: Rust" src="https://img.shields.io/badge/core-Rust-B4ACFF">
</p>

> [!WARNING]
> **Early software.** The design below has not had an outside security review yet. Keep an export of
> your vault somewhere safe while that is the case. Keycove is built with the help of AI tools; see
> [Disclaimer](#disclaimer).

## Download

Each platform has its own releases (`desktop-v…`, `android-v…`, `extension-v…`, and `ios-v…` with notes only: the app comes from the App Store); the apps downloaded here update themselves.

| Platform | Download |
|---|---|
| **Windows** 10 and 11 | Installer or portable zip, x64 and Arm64: the newest [desktop release](https://github.com/xacnio/keycove/releases/latest) |
| **macOS** 13 or later | One dmg for Apple silicon and Intel: the newest [desktop release](https://github.com/xacnio/keycove/releases/latest) |
| **Linux** | .deb, .rpm and .tar.gz, x86_64 and aarch64: the newest [desktop release](https://github.com/xacnio/keycove/releases/latest) |
| **Android** 8 or later | Apks for phones (arm64-v8a), Chromebooks (x86_64) and Wear OS: the newest [android release](https://github.com/xacnio/keycove/releases?q=android-v&expanded=true) |
| **iPhone, iPad** and Apple Watch | [App Store](https://apps.apple.com/us/app/keycove/id6848908166) |
| **Firefox** | [Firefox Add-ons](https://addons.mozilla.org/firefox/addon/keycove/) (needs the desktop app) |
| **Chrome, Edge, Brave, Opera** and other Chromium browsers | [Chrome Web Store](https://chromewebstore.google.com/detail/gipdfhcecibdpdohkjchbhdhjnpcdppn) (needs the desktop app) |

[keycove.xacnio.dev](https://keycove.xacnio.dev/#download) links the right file for your system directly.

<p>
  <a href="https://apps.apple.com/us/app/keycove/id6848908166"><img src="design/badges/app-store.svg" height="40" alt="Download on the App Store"></a>
  &nbsp;
  <img src="design/badges/microsoft-store.svg" height="40" alt="Get it from Microsoft (coming soon)">
  &nbsp;
  <img src="design/badges/google-play.png" height="40" alt="Get it on Google Play (coming soon)">
</p>

The iPhone, iPad and Apple Watch app is on the App Store. The Microsoft Store and Google Play are coming soon.
Every file is in [Releases](https://github.com/xacnio/keycove/releases), with `SHA256SUMS.txt`.

* The builds are not code-signed yet (updates carry Keycove's own signature, checked before they install). On
  Windows, SmartScreen may say "Windows protected your PC": choose *More info* › *Run anyway*. On macOS, if it
  says the app is damaged, run `xattr -cr /Applications/Keycove.app`.
* Linux: `sudo apt install ./keycove-*-linux-amd64.deb` or `sudo dnf install ./keycove-*-linux-x86_64.rpm`.
  The packages add the launcher and unlocking with your system password (polkit); the tar.gz runs as is.

### Requirements

| | Oldest supported |
|---|---|
| **Windows** | Windows 10, x64 or Arm64 |
| **macOS** | macOS 13 Ventura, Apple silicon or Intel |
| **Linux** | x86_64 or aarch64 with glibc 2.35 (Ubuntu 22.04, Debian 12, Fedora 36) and a Vulkan driver |
| **Android** | Android 8.0 on a 64-bit device; passkeys need Android 14. Watches: Wear OS 3 |
| **iPhone and iPad** | iOS and iPadOS 15; widgets need 16, passkeys 17. Apple Watch: watchOS 9 |
| **Browser extension** | Chrome 116 or another Chromium browser, with the desktop app installed |

## Contents

- [Download](#download) · [Requirements](#requirements)
- [Why Keycove](#why-keycove)
- [Platforms](#platforms)
- [Security](#security)
  - [Threat model](#threat-model)
  - [Keys and encryption](#keys-and-encryption)
  - [Sync without a server](#sync-without-a-server)
  - [Unlocking with biometrics](#unlocking-with-biometrics)
  - [Desktop](#desktop)
  - [Browser extension](#browser-extension)
  - [Android](#android)
  - [iPhone and iPad](#iphone-and-ipad)
  - [Watches](#watches)
  - [Network requests](#network-requests)
  - [Post-quantum: what is and is not](#post-quantum-what-is-and-is-not)
  - [What stays readable](#what-stays-readable)
  - [Known limits](#known-limits)
- [Project layout](#project-layout)
- [Building](#building)
- [Support](#support) · [Contributing](#contributing) · [Disclaimer](#disclaimer) · [License](#license) · [Trademark](#trademark)

## Why Keycove

* **Nothing to sign up for.** There is no Keycove account and no Keycove server that could be breached,
  sold or shut down. A vault syncs through Google Drive (a hidden app folder) or iCloud, and that storage
  only ever holds sealed files.
* **Master password + Secret Key.** A stolen vault file cannot be brute-forced: opening it also needs a
  128-bit Secret Key that never leaves your devices.
* **One vault for everything.** Passwords, two-factor (TOTP) codes, passkeys, cards, identities, SSH keys,
  certificates, servers, Wi-Fi, notes and files.
* **A second lock for technical secrets.** SSH keys, API keys, servers, wallets and similar items can sit
  in a protected section with its own password.
* **Everywhere, with the same rules.** One Rust core decides matching, sync and encryption for every app,
  so a login offered first on the desktop is offered first on the phone.
* **Free, with security that stays free.** No analytics, no telemetry, no ads. Paid extras may come
  later, but encryption, locking and unlocking and every protection of your vault will always be free.

## Platforms

| Platform | Highlights |
|---|---|
| **Windows** | Full vault, quick window on a global shortcut, auto-type, Windows Hello, SSH agent, browser extension host |
| **macOS, Linux** | The same desktop app; Touch ID and the Mac AutoFill extension on macOS. Less tested than Windows |
| **Android** | Autofill, passwords and passkeys through Credential Manager, a Quick Settings tile, share to Keycove, Wear OS codes |
| **iPhone and iPad** | AutoFill for passwords, passkeys, codes and any text field, Share extension, widgets, Apple Watch codes |
| **Chromium browsers** | Extension that fills from the desktop app (Chrome, Edge, Brave, Opera, Vivaldi, Yandex, Arc and others) |

Imports: Bitwarden (JSON, encrypted JSON, CSV), 1Password (`.1pux`), KeePass (KDBX), Kaspersky Password
Manager, `otpauth://` lists, Chrome and other CSV exports, and Credential Exchange from other apps on iOS 26.

## Security

Keycove's job is to keep secrets readable by you and nobody else, including the companies that store your
synced files. This section explains how, platform by platform, and where the limits are.

### Threat model

| Who | Can | Must not be able to |
|---|---|---|
| **Your cloud storage** (Google, Apple, or anyone holding the synced files) | Read, copy, delete, reorder and replay every synced file | Read any item, its title or its site; guess your master password offline without the Secret Key; make a device accept forged or older data |
| **A thief with your powered-off laptop or phone** | Read the disk | Open the vault without the master password (and Secret Key) |
| **A malicious web page** | Run scripts, imitate another site, embed other URLs | Get a login saved for another site |
| **A malicious app on your phone** | Claim to be a browser or another app | Get a login that is not tied to it, or read Keycove's storage |
| **Other programs while the vault is locked** | Read files, the clipboard, crash dumps | Find a secret in any of them |
| **Other programs while the vault is unlocked** | Everything you can do | *Out of scope:* no password manager can fully stop malware running as you. Keycove narrows what is exposed |

### Keys and encryption

```mermaid
flowchart TD
    P["Master password"] -->|"NFKD normalised"| A["Argon2id<br/>128 MiB · 3 passes · 4 lanes"]
    S["Secret Key<br/>128 bit · never synced"] --> HS["HKDF-SHA-512"]
    A --> H["HKDF-SHA-512"]
    HS --> H
    H --> AUK["Account Unlock Key"]
    AUK -->|wraps| VK["Vault Key<br/>random 256 bit"]
    VK -->|wraps| IK["Item Key<br/>random 256 bit, one per item"]
    VK -->|seals| OV["Overview<br/>title, site, tags"]
    IK -->|seals| DT["Details<br/>username, password, TOTP, notes"]
    IK -->|seals| FL["Attached files"]
    SP["Section password"] --> SAUK["Argon2id + Secret Key → HKDF"]
    SAUK -->|wraps| SK["Section Key<br/>random 256 bit"]
    SK -->|"wraps again"| IK
```

* **Two secrets.** The Account Unlock Key needs both the master password and the Secret Key, so a copied
  vault file alone cannot be attacked by guessing passwords: that would also mean guessing 2¹²⁸ Secret Keys.
  The Secret Key is shown at setup as an Emergency Kit (`K1-XXXX-…`, Crockford base32 with a checksum)
  and again in Settings after the master password. You may choose a password-only vault instead; it then
  needs a master password rated at least *fair*, and Argon2id is its only defence against guessing.
* **Argon2id** defaults to 128 MiB, 3 passes, 4 lanes; Strong (256 MiB, 4 passes) and Maximum (512 MiB,
  6 passes) are available. The cost lives in the vault header, and every header read is checked against a
  floor (64 MiB, 2 passes) and a cap (4 GiB, 64 passes), so a tampered header can neither weaken the next
  re-wrap nor exhaust memory. Changing the password never goes below the defaults.
* **Sealing.** Everything is encrypted with XChaCha20-Poly1305 (256-bit keys, random 192-bit nonces):
  `version | suite | nonce | ciphertext | tag`. Each seal binds a *context* into its associated data,
  for example `details | vault id | item id | revision`. A sealed value moved to another item, revision,
  vault or purpose fails to open, so rows cannot be swapped or rolled back inside a vault.
* **Decrypt only what is used.** Unlocking opens the overviews (titles, sites, tags) for search. A
  password, TOTP secret or card number is decrypted only when it is shown, copied or filled.
* **Secrets in memory.** Secrets live in their own page-aligned buffers, locked into RAM where the OS
  allows (`VirtualLock`/`mlock`), wiped on drop, never cloned implicitly and printed as `[REDACTED]`. On
  Windows keys are additionally encrypted in memory with `CryptProtectMemory` between uses. Locking drops
  the Vault Key, the Section Key and every decrypted value.
* **The protected section** holds technical items (servers, SSH keys, API keys, wallets, licenses, Wi-Fi,
  certificates, passkeys). It has its own random key, wrapped by a key from its own password (plus the
  Secret Key). Its items' keys are wrapped by both the Vault Key and the Section Key, and their real
  overview is sealed by the Section Key: the master password alone shows only a locked stub. An item
  moving in gets a new key and its files are sealed again, so an older copy of the vault can't open
  what it holds from then on. The section relocks on its own after five minutes without use
  (configurable), also when the app was suspended meanwhile. Its password must differ from the master
  password. Its names never reach system lists such as AutoFill suggestions or Spotlight.
* **The vault file** is SQLite with `secure_delete` on. After every change Keycove seals a record of
  all items and deletions with the Vault Key, under a sequence number that only grows. Each device
  remembers the last sequence it saw (the desktop in two places, so putting its whole data folder back
  doesn't hide it), so an older copy of the file put back in place is reported, and
  so is a file whose rows were edited or mixed with an older copy's: without the Vault Key nobody can
  make a record that fits.
* **No recovery backdoor.** Without the master password and the Secret Key (or a device that is still
  signed in) a vault cannot be opened, by you or by anyone else.

Implementations come from reviewed crates (RustCrypto, dalek); Keycove combines them and implements no
primitive itself.

### Sync without a server

```mermaid
flowchart LR
    subgraph Laptop
        V1[("Vault")]
    end
    subgraph Phone
        V2[("Vault")]
    end
    subgraph Cloud["Google Drive app folder · iCloud private database"]
        S1["kc-‹vault›-‹laptop›.kcsnap<br/>sealed snapshot"]
        S2["kc-‹vault›-‹phone›.kcsnap<br/>sealed snapshot"]
        B["kc-‹vault›-blob-‹sha256›.kcblob<br/>sealed attachment"]
        L["look: sealed · label: masked name"]
    end
    V1 -->|"writes only its own"| S1
    V2 -->|"writes only its own"| S2
    V1 & V2 <--> B
    S2 -->|"open · check counter · merge"| V1
    S1 -->|"open · check counter · merge"| V2
```

* **The cloud is a mailbox.** Each device uploads one snapshot of the whole vault, sealed by the Vault
  Key, and reads the others'. Attachments travel as separate blobs, still sealed by their item's key and
  named by the SHA-256 of the sealed bytes, so a name says nothing about the file.
* **Tamper and replay proof.** A snapshot's header, vault id, device id and counter are all bound into its seal.
  Each device counts its snapshots, and the others refuse a counter lower than the highest they have seen from
  it, so the cloud cannot roll a device back to an older vault. A device that joins has seen none yet: it can't
  tell an old copy from the newest, so it shows the date of the last change for you to check. Every incoming row
  is opened and checked before anything is written, and the merge is one transaction.
* **Merging** is last writer wins per item, so every device converges whatever order it merges in. A
  deletion wins unless the item was edited after it.
* **Password changes** on one device reach the others as a new header, which is accepted only if it opens
  with the Vault Key the device already holds.
* **Sizes are blurred.** Snapshots are padded to size buckets, so their size reveals only a coarse range
  of the item count.
* **Google Drive** uses the `drive.appdata` scope: Keycove cannot see your other files, and its own are
  hidden in Drive; no other permission is asked for. Sign-in goes through the system browser with PKCE
  and a `state` check; the refresh token is sealed with the device's key (below). **iCloud** uses your
  private CloudKit database; iPhones and iPads stop syncing when the device changes to another iCloud
  account. Its web sign-in (desktop, Android) comes straight back to the app through
  Apple's `cloudkit-icloud.dev.xacnio.keycove://` link, with no web page in between. The link counts only
  while a sign-in started in Keycove waits for it, only once, and only with a token CloudKit accepts. On
  Windows and Linux the copy the browser starts passes it on over a channel only your account can open
  and only Keycove's own executable may use. Apple can't carry a state of Keycove's, so two more checks
  stand in for it: a link for a different iCloud account arriving just after a sign-in stops that
  session, and signing in again to a different account than the vault last synced with asks first.
* **A new device** downloads a snapshot and opens it with the master password and the Secret Key. Neither
  is ever uploaded; the snapshot alone is useless.

### Unlocking with biometrics

```mermaid
flowchart LR
    VK["Vault Key<br/>(after a password unlock)"] --> W["Windows Hello<br/>key derived from a Hello signature,<br/>session bound to this sign-in"]
    VK --> AN["Android Keystore<br/>RSA-2048 key, per-use biometric,<br/>invalidated by a new fingerprint"]
    VK --> IO["iOS Keychain<br/>this device only, biometryCurrentSet,<br/>invalidated by a new face or finger"]
    VK --> MAC["macOS data protection keychain<br/>opened by Touch ID itself,<br/>invalidated by a new finger"]
    VK --> LX["Linux<br/>memory of the running app only,<br/>used after polkit's answer"]
```

Biometrics never replace the master password; they hold a device-bound copy of the Vault Key that the
password unlock made. Turning them on takes the master password. Adding a fingerprint or face on Android,
iOS and macOS destroys that copy; after the next password unlock Keycove says so and asks before it
accepts the new one. On macOS the system itself checks the finger before it releases the key (a build
without a signing team falls back to the login keychain behind a Touch ID prompt). On Windows and macOS
the copy lasts until you sign out or restart, on Linux until Keycove quits; then the password is needed
again.

### Desktop

* **Device-only files** (the Secret Key, the sync sign-in, Windows Hello files, the rollback mark) are
  sealed with a random 256-bit key of the device. On Windows that key is wrapped by an RSA-2048 key inside
  the TPM, so the files are useless on another computer; without a TPM, DPAPI is used. On macOS the key
  lives in the login keychain, on Linux in the desktop keyring. Without a keyring Linux keeps nothing:
  the Secret Key is typed at each unlock and sync signs in again.
* **Process hardening.** No crash dumps anywhere. On Windows: excluded from Windows Error Reporting, a
  process DACL that denies other programs of the same user access to Keycove's memory, DLLs loaded only
  from System32 and the app folder, and AppInit DLLs, global hooks, legacy IMEs and remote images
  blocked. On macOS release builds no debugger can attach.
* **Clipboard.** Copied secrets are cleared after 30 seconds (configurable) if still on the clipboard,
  and when the vault locks. On Windows they carry the flags that keep them out of clipboard history,
  cloud clipboard and clipboard monitors; on macOS they are marked concealed and transient, and on Linux
  they carry `x-kde-passwordManagerHint: secret` (X11, and Wayland with wl-copy 2.3 or newer), which
  clipboard managers honour.
* **Renewing keys.** Settings › Credentials › Renew keys builds the vault again under a new Vault Key,
  new item, file and section keys and a new Secret Key, with the same passwords, and shows the new
  Emergency Kit. The old vault's copies leave the synced account; other devices sign in again with the
  new Secret Key. Backups made before still open with the old keys.
* **Screen capture (Windows, macOS).** Every Keycove window is excluded from screenshots and screen sharing.
  Turning that off needs the password or Hello, lasts 15 minutes, an hour, until lock or always, and is
  stored as a record authenticated with a key from the Vault Key, so editing a settings file cannot turn
  it off.
* **Master password field.** Typed straight into protected memory, never into a regular text field; copy
  and cut are disabled and the input method never gets the text back.
* **Locking.** After 5 minutes idle (configurable), when the screen locks, on sleep, or with Ctrl+L. Closing
  the window keeps Keycove in the tray so the extension keeps working; quitting locks first. Wrong master
  passwords are throttled wherever Keycove asks for one (unlock screen, browser, quick window, protected
  section, forms inside the vault): 3 tries,
  then a wait that starts at 30 seconds and doubles up to 15 minutes. The count is kept in a file sealed
  with the device key, so restarting the app doesn't start over.
* **Quick window and auto-type.** A global shortcut opens a small window ranked for the app in front.
  A window's title proves nothing, so a login that matches only by title shows its full address and needs
  a second confirmation.
  Auto-type (Windows) types only on an explicit Ctrl+Enter, only into the window that was in front, checks
  before *every character* that this window is still in front and no modifier key is held, and refuses
  full-screen games and elevated windows. Characters are sent as Unicode, independent of keyboard layout.
* **SSH agent** (off by default). Serves keys only while the vault and the protected section are open,
  supports listing and signing and nothing else, and asks before signing, showing the calling program,
  the key and the purpose (SSH login or a `git` signature). "Allow for 10 minutes" covers only the same
  program, key, purpose and server; a forwarded agent is asked every time. Ed25519, RSA (SHA-2 only) and the
  post-quantum hybrid `ssh-mldsa44-ed25519` are supported.

### Browser extension

```mermaid
sequenceDiagram
    participant Page as Web page
    participant CS as Content script
    participant SW as Extension worker
    participant Host as keycove-host
    participant App as Keycove app
    Page->>CS: sign-in form appears
    CS->>SW: "logins here?"
    Note over SW: uses the frame's own URL,<br/>never one the page claims
    SW->>Host: request + pairing token
    Host->>App: per-user named pipe,<br/>each side checks the other's executable
    Note over App: token hash matches? vault unlocked?<br/>login fits this site?
    App-->>Host: only logins for this site
    Host-->>SW: answer
    SW-->>CS: fill visible fields on the same site
```

* **The app decides.** The extension holds no vault and no keys. The desktop app answers every request
  and only for the page's own site; the extension worker uses the sending frame's real URL, so a page can
  never name another site. A URL hidden inside another URL (`https://evil.example/?u=https://bank.com`)
  counts as `evil.example`.
* **Only browsers.** The app looks at the program that started the host. It knows Chrome, Edge, Brave, Firefox,
  Opera and Vivaldi (and Yandex Browser on Windows, Arc on macOS) by their signature, on Linux by being installed
  where only an administrator can write. Another Chromium or Firefox build is recognized by its files. Any other
  program is refused, and on Windows also one that names a browser as its parent, since the messages must come from
  that browser. This doesn't stop malware that takes over the browser itself.
* **Pairing.** You approve each browser once, in Keycove's small window by the clock. For a known browser
  the app shows its name and who signed it. For another one it shows the program's path and a warning, and a
  code to compare with the extension's. The extension then holds a random 256-bit token; the app keeps only
  its SHA-256, in a list sealed with the device key, so a program can't pair itself by editing a file. The
  token works only from the browser it was given to.
* **The channel.** A named pipe per Windows user (`\\.\pipe\keycove-bridge-<SID>`) whose ACL admits only
  that user and SYSTEM, rejects remote clients and cannot be squatted. The app accepts only its own
  `keycove-host`, and the host only its own app. On macOS and Linux, a 0600 socket in a 0700 folder with
  peer user and executable checks.
* **Matching.** Sites are told apart by the [Public Suffix List](https://publicsuffix.org), built in, so
  `alice.github.io` and `bob.github.io`, or `a.co.uk` and `b.co.uk`, are different sites. A login saved for
  `https://` (or with no scheme, outside the local network) is never offered on an `http://` page, and one saved
  with a port (`localhost:3000`, `192.168.1.1:8080`) only on that port. Each login can be limited to its whole
  site, its host or an exact address.
* **Codes without an address** (an authenticator titled "GitHub") are offered on pages named like them.
  The first time, Keycove's own window shows the page's full address and asks. If you agree, the code is
  tied to that address, so a look-alike site (`github.evil`) no longer gets it.
* **Inside the page.** Keycove's button and menu live in a closed shadow root that page scripts cannot
  read, act only on real user events (a page cannot fake a click to fill or to trigger a save) and fill
  only visible fields. A click counts only while nothing covers the menu. Firefox can't tell, so there the
  menu fills only after you opened it with the keyboard shortcut. Sandboxed frames get nothing.
* **The toolbar popup** tells the frames of the tab which login you chose, never its password: each frame
  asks for itself and the app checks that frame's own address.
* **Filling on page load** is off by default (Settings › Browser extension). Turned on, it fills the
  first login for the site, unless that login has it turned off, only in the top frame or same-origin
  frames, only into empty, plainly visible fields, never on sign-up or password-change forms and never
  for TOTP codes.
* **Saving** is always confirmed in Keycove's own window. Two-step sign-ins remember the username only in
  the browser's session memory, per tab, for five minutes.
* **Passkeys** are served only to the system AutoFill on macOS, where the OS has already checked the site.
  Touch ID or the Mac's password comes first, unless the site asks for no check.
  That AutoFill extension needs no pairing, so it may only list, fill, unlock and use passkeys; saving,
  copying and the rest need a paired browser. The sites and usernames macOS shows as suggestions are
  removed when the vault locks.

### Android

```mermaid
flowchart TD
    R["Autofill request<br/>app package · web domain"] --> X{"App excluded?<br/>(keyed hint)"}
    X -->|yes| N["No suggestions"]
    X -->|no| U{"Vault unlocked?"}
    U -->|no| H{"Any login here?<br/>(keyed hint)"}
    H -->|no| SO["Save offer only:<br/>no 'Unlock Keycove' on every form"]
    H -->|maybe| UL["'Unlock Keycove'<br/>→ unlock → ranked list"]
    U -->|yes| M["Shared matching rules"]
    M --> DS["Up to 12 suggestions + search"]
```

* **Matching apps and sites.** For web pages the page decides, not the browser. For apps, a login you
  linked to the app wins, then a login whose site matches a word of the app's package name. Such a guess
  asks the first time, because any app can choose its name. Agreeing, or picking a login yourself, links it
  to the app and its signing certificate, so the next fill is exact.
* **Browsers** are recognised by their signing certificate, not by what an app says about itself. Only the
  page of the focused field is filled, never fields of another frame.
* **No pointless save prompts.** When Android hands Keycove a submitted login, the shared capture rules
  compare it with the saved ones first:

  ```mermaid
  flowchart LR
      S["Login submitted"] --> L{"Unlocked?"}
      L -->|yes| C{"Compare with saved logins"}
      C -->|"same user and password"| Q["Ask nothing"]
      C -->|"same user, new password"| UP["Offer update"]
      C -->|"new login"| NS{"Never-save site<br/>or excluded app?"}
      NS -->|yes| Q
      NS -->|no| ADD["Offer to add"]
      L -->|no| HN{"Never-save or excluded?<br/>(keyed hint)"}
      HN -->|yes| Q
      HN -->|no| UNL["Unlock, then the same checks"]
  ```

  Two-step sign-ins (username on one screen, password on the next) are held together, so they produce
  one save, not two.
* **Keyed hints work while locked without leaking.** To answer "is there a login here?" or "is this site
  never-save?" before the vault opens, Keycove keeps HMAC-SHA-256 tags of sites and apps, made with
  Android Keystore keys that cannot leave the device. A copy of the app's preferences shows how many tags
  there are, but cannot be tested against guesses of which sites or apps they stand for. They hold no
  usernames, passwords or hashes of them.
* **Credential Manager (Android 14+).** Passwords and passkeys appear in Android's own sign-in sheet. A
  request from a browser is trusted for a web origin only if the browser's package *and signing
  certificate* are on Google's list of privileged browsers, bundled with the app; otherwise the calling
  app's identity is used. Passkeys from apps are bound to the app's signing key (`android:apk-key-hash`).
* **Accessibility fallback** (optional, for apps where Autofill doesn't appear). Shown only after a
  disclosure. It reads form fields and, in known browsers, the address bar; it never reads password
  fields, ignores the home screen and system UI, and fills only after you pick a login and only if the
  page is still the same.
* **Keys.** A Keystore AES-256-GCM key seals the Secret Key and the sync sign-in on the device. Biometric
  unlock uses a separate Keystore RSA-2048 key that needs a strong biometric for every use and is
  invalidated when a new fingerprint is enrolled. The protected section has its own biometric key.
* **Screen.** Keycove's windows are secure (`FLAG_SECURE`): no screenshots, recordings or Recents thumbnails.
  Touches that arrive through another app's overlay are ignored. Allowing captures needs biometrics or the
  password, can be time-limited, and is stored as a record authenticated with a key from the Vault Key.
* **Clipboard.** Copies are marked sensitive (hidden in clipboard previews) and cleared after 30 seconds,
  also if Keycove was closed meanwhile. Optionally Keycove pushes blank entries to flush keyboards that keep
  their own clipboard history (Samsung).
* **Locking.** After 5 minutes idle, 60 seconds after leaving the app, and when the screen turns off
  (all configurable). Android backups are disabled for Keycove.

### iPhone and iPad

* **Keychain.** The Secret Key is stored *this device only*. The biometric copy of the Vault Key is stored
  *this device only* with `biometryCurrentSet`, so it disappears if a new face or finger is added.
* **AutoFill extension.** Runs in its own process and unlocks on its own with the password or Face ID /
  Touch ID. To fill a username and then a password without asking twice, it keeps the Vault Key in the
  Keychain for 60 seconds after an unlock, then forgets it; the time comes from the device's uptime, so
  setting the clock back doesn't extend it. A passkey asks again within that minute, unless the site asks
  for no check.
* **What iOS learns.** To suggest logins above the keyboard, Keycove gives iOS only sites, usernames,
  passkey ids and record ids, never passwords, codes or private keys. AutoFill › Text inserts a chosen
  field directly into the app, without the clipboard.
* **Clipboard.** Copies are local only (never sent to your other devices through Universal Clipboard) and
  expire after 30 seconds.
* **Privacy cover.** The app switcher shows a cover with the Keycove logo, also while the screen is being
  recorded or mirrored. It lies above every sheet and alert.
* **Locking.** Like Android; the rules are kept per profile.
* **Spotlight** (optional) indexes only titles and site names, never usernames, passwords or notes.
* **Share extension and widgets.** The Share extension unlocks on its own and only adds what was shared;
  widgets only open places inside Keycove and hold no vault data.
* **Credential Exchange (iOS 26).** Importing from another password manager goes through Apple's
  framework, waits for the vault to be unlocked and shows a preview first.

### Watches

The phone sends the watch what it needs to show two-factor codes offline: each code's TOTP secret,
algorithm and title. Passwords, passkeys, the Vault Key and codes of the protected section are never sent.
On the way an Apple Watch's codes are sealed to a key that watch made; Wear OS encrypts its messages in
transit. The watch stores them encrypted (Wear OS: Android
Keystore AES-256-GCM; Apple Watch: Keychain, this device only, and only on a watch with a passcode), so
codes keep working while the phone is locked. Turning the watch off in Keycove deletes them.

### Network requests

Keycove talks only to the sync provider you chose, plus these, each only when you use it:

* **Breached passwords** (button): Have I Been Pwned's range API with the first 5 hex characters of each
  password's SHA-1 and response padding. The match happens on your device.
* **Breached email addresses** (button, after a confirmation): XposedOrNot receives the email address
  itself. No service offers an anonymous email lookup, so Keycove says so before sending anything.
* **Site icons** (off by default on the desktop): fetched from each site itself over HTTPS, never through a
  third-party icon service, and stored inside the sealed vault. The browser extension takes icons from the
  browser's own cache with no request at all.

* **Updates** (copies from GitHub; can be turned off): once a day a small file from `keycove.xacnio.dev`,
  with no identifier. An update downloads from GitHub Releases when you ask, and installs only if the
  release key's signature fits its version, kind, size and SHA-256. Store copies leave updates to the store.

There is no telemetry or analytics, and nothing reports a crash by itself. **Report a problem** (Settings ›
About) writes an email you can read before you send it: the app and system version and the errors of the last
14 days, from a log that stays on the device. The log ([`keycove-log`](crates/keycove-log/src/lib.rs)) holds
event names and error codes only, never an error's text, which could name a site, a file or an account.

### Post-quantum: what is and is not

| Where | Algorithm | Status |
|---|---|---|
| Everything stored or uploaded | XChaCha20-Poly1305, 256-bit keys | ✅ A quantum computer only halves the effective key length (Grover); 128-bit security remains |
| Desktop connections (Google Drive, iCloud, breach checks, icons) | TLS with hybrid X25519 + ML-KEM-768 offered first | ✅ Used when the server supports it (Google does) |
| Phone connections | TLS with X25519 | ❌ Classical for now |
| SSH keys | `ssh-mldsa44-ed25519` (ML-DSA-44 + Ed25519) | ✅ Optional key type |
| Device-to-device pairing | X-Wing (ML-KEM-768 + X25519) | 🔜 Built, not used yet (direct device sync is planned) |
| Passkeys | ES256, set by WebAuthn | ❌ Classical, as websites require |

### What stays readable

Some things are left readable on purpose because a device needs them before it has any key:

* **In the vault file:** the header (Argon2id parameters, salt, the wrapped Vault Key), how many items
  there are, their ids and revision numbers, deletion times, and whether a protected section exists.
  Never titles, sites, usernames or secrets.
* **In the cloud:** file names show the vault id, how many devices sync it and how many attachments there
  are; attachment sizes are not padded. A small label file holds the profile's colour and a masked name
  (`Personal` → `P••••••l`) so a new device can tell vaults apart.

### Known limits

* **No outside review yet.** It is a release requirement.
* **Malware running as you while the vault is unlocked** is out of scope, as for every password manager.
  The unlock throttle, too, only slows someone at the screen: a program running as you can copy the
  vault file and the device's Secret Key and guess offline, where Argon2id is the defence.
* **Filling on page load**, if you turn it on, needs no click, so a script running on the right site
  (for example through an XSS bug on that site) can receive the login.
* **Changing the master password re-wraps the same Vault Key.** Renew the keys (desktop) when a key or
  the Secret Key may have leaked; a stolen key still opens copies made before.
* **System unlock on Linux** needs the master password once after every start of Keycove: no keyring
  there can tie a key to one program. The Touch ID key binding and the Linux clipboard hint have not been
  tried on real hardware yet.
* **Changing the protected section's password** re-wraps the same Section Key; renewing the keys replaces it.
* **Rollback detection warns**; it doesn't refuse to open the file.
* **Watches** hold copies of TOTP secrets so that codes work offline.

Found a vulnerability? Please report it privately: see [SECURITY.md](SECURITY.md).

## Project layout

The vault engine is one Rust code base shared by every app:

| Path | Purpose |
|---|---|
| `crates/keycove-crypto` | Key derivation, sealing, hybrid KEM, protected memory |
| `crates/keycove-core` | Item model, encrypted SQLite vault, matching, TOTP, generator, import, audit, sync merge |
| `crates/keycove-sync` | The sync engine: snapshots, blobs, the shared look |
| `crates/keycove-drive` | Sync providers (Google Drive, iCloud), breach checks, site icons |
| `crates/keycove-mobile` | The engine's API for the phone apps, through [UniFFI](https://github.com/mozilla/uniffi-rs) |
| `crates/keycove-bridge` | Browser bridge protocol and the secured named pipe |
| `crates/keycove-ssh`, `keycove-cert`, `keycove-pdf` | SSH keys and agent, certificates, PDF preview |
| `crates/keycove-log` | The problem log behind "Report a problem" |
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

A release folder (app and native host side by side) and `target/dist/Keycove-windows-x64.zip`
(`-Arch arm64` for Windows on Arm), then the setup from that folder with
[Inno Setup](https://jrsoftware.org/isinfo.php) 6.6 or later:

```
powershell -File scripts/package.ps1
powershell -File scripts/windows-installer.ps1
```

The setup's pictures are rendered from `apps/desktop/installer/art/art.html` by `scripts/installer_art.py`.

On macOS, `Keycove.app` with the native host inside it (signed ad hoc, or with
`KEYCOVE_SIGN_IDENTITY="Developer ID Application: …"`; `universal` for Apple silicon and Intel together):

```
scripts/macos-app.sh
```

On Linux, the tar.gz, .deb and .rpm for this machine's architecture (needs `dpkg-dev` and `rpm`):

```
scripts/linux-package.sh
```

The [release workflow](.github/workflows/release.yml) builds all of them, and the Android apks, on GitHub
Actions.

The app tells the Chromium browsers and Firefox where its host is when it starts. On macOS and Linux it also finds
other Chromium browsers by their profile folders.

With an Apple developer team (`DEVELOPMENT_TEAM` in `ios/Local.xcconfig`, shared with the iPhone app)
the script also builds the AutoFill extension in `macos/` and puts it in the app. Turn it on in System
Settings › General › AutoFill & Passwords. The release workflow signs both with a Developer ID certificate
and provisioning profiles from its secrets.

### Android

Android Studio's SDK, NDK `27.0.12077973` and [`cargo-ndk`](https://github.com/bbqsrc/cargo-ndk)
(`cargo install cargo-ndk`, `rustup target add aarch64-linux-android x86_64-linux-android`). Gradle
builds the Rust engine and its Kotlin bindings itself:

```
cd android
./gradlew :app:assembleGithubDebug
```

The phone app has two flavors: `github` updates itself from the GitHub releases, `play` (for Google Play)
has no updater and no install permission. The version is in `android/version.properties`.
`-PskipCargo` skips the Rust step when nothing under `crates/` changed. Release builds are debug-signed
unless `KEYCOVE_ANDROID_KEYSTORE` names a keystore, with `KEYCOVE_ANDROID_KEYSTORE_PASSWORD`,
`KEYCOVE_ANDROID_KEY_ALIAS` and `KEYCOVE_ANDROID_KEY_PASSWORD`; the phone and Wear OS apps use the same key.

### iPhone, iPad and Apple Watch

On a Mac with Xcode and XcodeGen: see [ios/README.md](ios/README.md).

### Sync credentials

A build without them works fully offline; only the sync providers say they are not set up.

Google Drive sync needs an OAuth client of type *Desktop app* with the `drive.appdata` scope. Put it in
`.env` at the repository root (ignored by git):

```
KEYCOVE_GOOGLE_CLIENT_ID=...apps.googleusercontent.com
KEYCOVE_GOOGLE_CLIENT_SECRET=...
```

iCloud sync on the desktop and Android uses CloudKit Web Services with an API token of the app's CloudKit
container whose URL Redirect is the custom scheme `cloudkit-icloud.dev.xacnio.keycove://cloudkit`. It goes in
the same `.env`; the
environment defaults to `production`:

```
KEYCOVE_CLOUDKIT_API_TOKEN=...
KEYCOVE_CLOUDKIT_ENV=development
```

Only the builds that use them carry them: the Google client only the desktop app (the phones sign in to
Google through the system), the CloudKit token the desktop app and Android (iOS uses CloudKit directly).
They are stored shuffled and masked with a per-build key, so `strings` finds nothing; this is obfuscation,
not secrecy.

If you publish your own build, use your own OAuth client, CloudKit container, bundle ids and package
name, and a name other than Keycove (see [Trademark](#trademark)).

## Support

Keycove is free and has no server to pay for, but it takes a lot of time to build. If it is useful to
you, you can support it through [GitHub Sponsors](https://github.com/sponsors/xacnio).

## Contributing

Issues and pull requests are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) first; security
issues go through [SECURITY.md](SECURITY.md).

## Disclaimer

### Built with AI

Keycove is designed and maintained by one developer, with AI coding assistants. AI tools helped write
much of the code, the tests and the documentation, and were used to review the code for security
problems. The developer decides what goes in, reviews it and tests it on real devices.

AI review is not a security audit. AI tools miss bugs and can be confidently wrong, and so can a single
developer. No independent human expert has audited Keycove yet. Until that happens, treat its security
as unproven, however carefully the design above is described. Reports through
[SECURITY.md](SECURITY.md) are very welcome.

### No warranty

Keycove is provided "as is", without warranty of any kind, express or implied, including fitness for a
particular purpose. To the extent the law allows, the developer is not liable for any loss or damage
from using it, including lost or leaked passwords, lost access to accounts, or data loss from a bug,
a failed sync or an update.

* **Keep a backup.** Export your vault regularly and keep the export somewhere safe and offline.
* **Don't lose your master password or Secret Key.** Keycove has no recovery: nobody, including the
  developer, can open a vault without them.
* **Keep your recovery codes.** Store the two-factor recovery codes of your important accounts somewhere
  other than Keycove too.
* The full terms are in the [Terms of Use](https://keycove.xacnio.dev/terms/) and the licenses in
  [LICENSE.md](LICENSE.md).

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

Neither license covers the name. "Keycove" and the Keycove logo identify the official apps; see
[TRADEMARK.md](TRADEMARK.md) for what you may and may not do with them in a fork.

Other product names, such as Kaspersky, Bitwarden, 1Password and KeePass, belong to their owners. They are used only
to say what Keycove works with. Keycove is not affiliated with, endorsed by or sponsored by them.
