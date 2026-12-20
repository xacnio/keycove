# keycove-mobile API (Kotlin)

The UniFFI surface the Android app uses. All names below are the Kotlin ones (camelCase, `u32` → `UInt`,
`u8` → `UByte`, `u16` → `UShort`, `i64` → `Long`). Every function marked **throws** raises
`KeycoveException` (`WrongCredentials`, `Locked`, `Failed(message)`); `Failed` messages are already translated
for the language passed to `start`. Calls that derive a key (`unlock`, `createVault`, `unlockSection`,
`createSection`, `changeSectionPassword`, `joinFromBackup`) can take up to about a second on a phone: run them off the main thread.
Everything is in-process and blocking; there is no network in this crate.

Kind keys: `login card identity note authenticator passkey document server ssh_key wallet api_key license
wifi certificate other`. `passkey` and `document` are never addable; the other 13 are (`kinds()` order).

## Vault and session

| Function | Notes |
|---|---|
| `start(dataDir, language)` | Once per process. |
| `hasVault()`, `isUnlocked()`, `vaultId()` | |
| `createVault(password: ByteArray): String` **throws** | Returns the Secret Key text to show once. |
| `normalizeSecretKey(text): String?` | |
| `joinFromBackup(backup, password, secretKey)` **throws**, `isBackup(bytes)` | |
| `unlock(password, secretKey)` **throws**, `unlockWithKey(key)` **throws**, `vaultKey(): ByteArray` **throws** | `vaultKey` is what biometrics stores. |
| `lock()`, `deleteVault()` **throws** | `lock` also locks the protected section. |
| `exportBackup()`, `mergeBackup(bytes): MergeSummary`, `deviceId()`, `syncFingerprint()`, `snapshotVaultId(bytes)`, `sealShared(label, plain)`, `openShared(label, sealed)` | Sync/backup, unchanged. |

## Listing

| Function | Notes |
|---|---|
| `items(): List<Item>` **throws** | Live items, sorted by title. Items of a locked protected section are left out. |
| `trashedItems(): List<Item>` **throws** | The trash. |
| `tags(): List<String>` **throws** | Every tag in use and every tag made with `createTag`, sorted case-insensitively. |
| `findLogins(webDomain?, packageName?)` **throws** | Autofill matching, unchanged. |

**`Item`**: `id, kind, title, subtitle, urls, packages, favorite, hasTotp, updatedAt, usedAt, createdAt` (ms),
`tags, trashed, icon: String?` (site icon key), `hue: Float` (0–1, monogram color),
`autofill: Boolean` (false = "Autofill off" for logins), `card: CardSummary?`, `certExpires: Long?` (seconds),
`expiry: String?` (`valid` / `soon` / `expired`, for cards and certificates).

**`CardSummary`**: `issuer?` (bank), `network?` (`visa`, `mastercard`, `amex`, `troy`, `maestro`, …),
`kind?` (`credit` / `debit` / `prepaid` / `charge`), `virtualCard?`, `colors: CardColors`.

**`CardColors`**: `base, top, bottom` as `0xRRGGBB` (`UInt`). Draw the card as a vertical gradient `top → bottom`;
`base` is the flat color for small chips.

Monogram tile (desktop): background gradient `hsl(hue, .55, .30) → hsl(hue, .50, .19)`, letter
`hsl(hue, .90, .80)`. Network marks: Mastercard circles `#EB001B` / `#F79E1B`, Maestro `#EB001B` / `#00A2E5`,
Amex badge background `#1F72CD`.

## Kinds and the editor

| Function | Notes |
|---|---|
| `kinds(): List<KindInfo>` | All 15 kinds; `addable` marks the 13 for the "New item" menu. |
| `kindInfo(kind): KindInfo?` | |
| `newItem(kind): ItemInput` **throws** | An empty form with choices preset (protocol `ssh`, Wi-Fi `wpa`/`no`, URL match `domain`, autofill on). |
| `fieldKinds(): List<FieldKindInfo>`, `checkFieldValue(kind, value): String?` | Custom fields: the "add a field" menu, and the error for a bad URL/email/phone. |
| `platforms(): List<PlatformInfo>` | App links: `windows macos linux android ios`, with `idLabel`/`idExample` hints. |
| `defaultPort(protocol): UShort?` | Port placeholder for the server form. |

**`KindInfo`**: `kind, name, plural, short, glyph` (desktop icon name: User, Card, Identity, Note, Clock,
Passkey, File, Server, Terminal, Wallet, Code, License, Wifi, Certificate, Tag), `hue`, `addable`, `technical`
(lives in the protected section), `hasValues` (stores `ItemInput.values`), `fields: List<EditorField>` in
on-screen order, and the flags `usesUsername usesPassword usesUrls usesTotp requiresTotp usesBackupCodes usesCard
usesIdentity usesAccount usesUrlMatch usesAutofill usesApps usesCustomFields usesNotes`.

**`EditorField`**: `key` (where the value goes, below), `label`, `hint` (placeholder), `style` (`text`, `mono`,
`secret`, `block`, `secret_block`, `choice`), `hidden` (mask with an eye toggle), `multiline`, `mono`,
`options: List<ChoiceOption{key,label}>` (choices), `generate` (show the password generator button),
`loadsFile` (show "Load from file"), `protocols` (only show for these server protocols; empty = always),
`input` (live filter for `cardInputOk`: `card_number`, `card_expiry`, `card_cvv`, `card_pin`, `card_holder`).

Field `key` → `ItemInput`: `title`, `username`, `password`, `url` (→ `urls`, one per line/row), `totp`,
`backup_codes`, `notes`, `account`, `card.holder|number|expiry|cvv|pin`, `identity.<name>`, otherwise
`value.<key>` → an entry in `values` (`NamedValue(key, value)`).

### Per-kind field order (from the desktop editor)

* **Login**: Title · Username or email · Password (Generate) · Website(s) · Authenticator · Backup codes · Notes.
  Under the website: **browser matching** (`urlMatch` `domain` / `host` / `url`, buttons "Domain" / "Subdomain" /
  "Exact URL") with the explanation under it ("Suggest on {domain} and all its subdomains.", "Suggest only on
  {host}.", "Suggest only on pages that start with this address."), the **Autofill** toggle, and the **apps** list (`apps`).
* **Card**: Card number first (the picture preview above it updates live from `cardInfo`), Cardholder, Expiry
  (`tidyCardExpiry` adds the slash as they type), Security code, PIN, then Title. Under the number: the
  card-type buttons from `cardKinds()` plus a Virtual toggle (stored only when they differ from the lookup),
  `CardInfo.warning` when the Luhn check fails, and when the title is empty, fill it with
  `suggestedTitle` and show "Filled in from the card number. You can change it."
* **Identity**: Title · Full name · Email · Phone · Address · City · Postal code · Country · Notes
  (`IdentityInput` also has `birthDate`, `nationalId`).
* **Authenticator**: Title · Account · Authenticator (**required**) · Backup codes · Notes.
* **Secure note**, **Other** (Other adds username/password/website): Title · … · Notes.
* **Server**: Protocol (choice) · Server · Port (placeholder `defaultPort(protocol)`) · Username · Password ·
  Database (only for `mysql postgresql mongodb redis mssql`, see `EditorField.protocols`) · Notes.
* **SSH key**: Private key (load from file) · Passphrase · Public key (derived on save) · Notes. While the
  private key is empty show "Generate Ed25519 key" / "Generate post-quantum key" → `generateSshKey`.
* **Crypto wallet**: Network · Recovery phrase (check with `checkRecoveryPhrase` as they type) · Extra passphrase ·
  Wallet password / PIN · Addresses · Private key · Notes.
* **API key**: Key ID · Secret key · Service URL · Valid until · JSON key file (load from file;
  `readJsonKey` shows what it is) · Notes.
* **License**: License key · Licensed to · Email · Version · Order number · Valid until · Product website · Notes.
* **Wi-Fi**: Network name · Password · Security (choice) · Visibility (choice) · Notes.
* **SSL certificate**: Certificate (load from file; a fullchain is split on save) · Private key (load from file) ·
  Key password · Chain · Notes. Show `certificateInfo(...)` under it while editing.

Every kind with `usesCustomFields` shows the custom fields **before** Notes, and a tags editor.

### Saving and reading

| Function | Notes |
|---|---|
| `saveItem(input: ItemInput): String` **throws** | Adds (`id == null`) or updates; returns the id. Does what the desktop save does: subtitles, derived values (SSH public key/type/fingerprint, certificate expiry and names, card brand/bank), titles from the site/SSID/key/certificate when empty, password history, TOTP parsing. Validation errors come back as `Failed` with the translated text to show. |
| `itemFull(id): ItemFull` **throws** | Everything about one item, secrets included. `Failed("Protected section locked")` for a technical item while the section is locked. Feed `input` straight back to `saveItem` to edit. |
| `itemDetail(id)`, `credentials(id, markUsed)`, `totpCode(id)`, `saveLogin(LoginInput)` | Unchanged. `itemDetail.fields` now uses the rows below. |

**`ItemInput`**: `id?, kind, title, username, password, urls, totp, backupCodes` (one per line), `notes, account,
card: CardInput{holder,number,expiry,cvv,pin,kind?,virtualCard?}, identity: IdentityInput, values:
List<NamedValue>, customFields: List<CustomFieldInput{name,value,kind}>, tags, urlMatch, autofill,
apps: List<AppLinkInput{platform,id,title,name}>, favorite`.

**`ItemFull`**: `item, revision` (version count; goes up on every save), `input`, `rows: List<Field>`, `totp: TotpInfo?`
(`uri, secret, issuer?, account?, algorithm, digits, period, code, remaining`), `backupCodes:
List<BackupCodeInfo{index, code, usedAt?}>`, `passwordHistory: List<PastPasswordInfo{password, replacedAt}>`
(newest first), `passwordStrength: UByte?` (0–4), `card: CardInfo?`, `expiry?`, `connection: String?`
(e.g. `ssh root@host -p 2222`), `ssh: SshKeyInfo?`, `certificate: CertificateInfo?`, `fullchain: String?`
(certificate + chain, for "Copy fullchain.pem"), `jsonKey: JsonKeyInfo?`, `seed: SeedCheckInfo?`, `wifiQr: String?`.

**`Field`** (detail rows, desktop order): `key, label, value` (what to copy), `display` (what to show, e.g. a
choice label, "24 words", a shortened long key), `hidden` (mask until revealed), `style`, `mono`, `copyable`,
`group` (1 = the item's values, 2 = websites and notes; draw a gap between groups).
Styles: `text`, `password` (masked), `url` (open in browser), `email`, `phone`, `multiline`, `mono`,
`secret_block` (masked multi-line, show `display` while hidden), `lines` (one value per line, e.g. domains,
wallet addresses), `choice`, `pem` (certificate; show `display` and copy `value`), `qr` (draw `value` as a QR code).
Row keys: `username`, `password`, `card.*`, `identity.*`, `value.<key>`, `field.<n>`, `url.<n>`, `notes`,
plus `connection`, `value.fingerprint`, `cert.names|issuer|validity|fingerprint|status`, `json_key`, `wifi_qr`.

Revision line as on desktop, under the title: `"{time} · {count} versions"` (relative `updatedAt`, `revision`), plus
"· Autofill off" for a login with `autofill == false`.

## Trash, favorites, backup codes

| Function | Notes |
|---|---|
| `trashItem(id)`, `restoreItem(id)`, `deleteItem(id)` **throws** | `deleteItem` is permanent: confirm first. |
| `emptyTrash(): UInt` **throws** | Returns how many were deleted. |
| `setFavorite(id, favorite)`, `markUsed(id)` **throws** | |
| `setBackupCodeUsed(id, index: UInt, used): Long?` **throws** | Returns the new `usedAt` (null when unmarked). Show used codes struck through. |

## Tools

| Function | Notes |
|---|---|
| `cardInfo(number, title): CardInfo` | `network, issuer, product, kind, kindLabel, business, virtualCard, productLine, suggestedTitle?, formatted` (grouped), `masked` (`•••• 1234`), `complete, luhnValid, warning?, colors`. |
| `cardColors(issuer?, title): CardColors`, `cardKinds()`, `cardInputOk(field, text)`, `tidyCardExpiry(text, growing): String?` | |
| `wifiQrText(ssid, password, security, hidden)` | The `WIFI:` payload. |
| `connectionCommand(protocol, host, port?, username, database): String?` | |
| `certificateInfo(certificate, chain, privateKey, password): CertificateInfo` | `error?, subject, issuer, names, notBefore, notAfter` (s), `fingerprint, serial, selfSigned, keyType, validity` (`valid soon expired not_yet`), `days, validityLabel, keyCheck?` (`matches mismatch needs_password unreadable`), `keyCheckLabel?, chain` (subjects). |
| `keyFileText(bytes, extension, certificate: Boolean): String` **throws** | Turns a picked file (PEM, DER, CRT, JSON, OpenSSH) into the text for a "load from file" field. Max 1 MB. |
| `inspectSshKey(privateKey, passphrase): SshKeyInfo` **throws** | `keyType, fingerprint, publicKey, comment, encrypted, unreadable`. |
| `generateSshKey(kind, comment, passphrase): NewSshKey` **throws** | `kind`: `ed25519` or `post_quantum`. Returns `privateKey` and its `info`. |
| `checkRecoveryPhrase(phrase): SeedCheckInfo` | `state` (`valid not_english word_count unknown_word checksum`), `words`, `unknownWord?` (index to underline), `message?`. |
| `readJsonKey(text): JsonKeyInfo?` **throws** | `kind, account, project, keyId, fileName`. |

### Password generator

`passwordOptions()` gives the defaults; `symbolPresets()` / `allSymbols()` fill the symbol picker;
`generatePasswordWith(options)` **throws** (length is clamped to 4–128; the desktop's slider offers 8–64); `optionsRating(options)` rates the
settings and `passwordRating(password)` rates typed text: `Rating{level` (`very_weak weak fair strong
very_strong`), `score` (0–4), `label`, `bits`, `fraction` (0–1 for the meter), `crackTime` (the time a leaked
database with a fast hash takes, in words: "3 hours", "centuries"; for "Cracked in: …")}. The old
`generatePassword(length, digits, symbols)` and `passwordStrength(password)` still work.

The "Try a password" checker:

| Function | Notes |
|---|---|
| `passwordAnalysis(password): PasswordAnalysis` | Offline and quick (debounce it as they type). `rating` (as `passwordRating`), `findings` (localized lines saying why it is weak, most important first, at most 4; empty for a strong random password), `crackOnline` (10 guesses/s), `crackOfflineSlow` (slow hash, 10^4/s), `crackOfflineFast` (fast hash, 10^10/s): times in words. |
| `passwordUseCount(password): UInt` | Logins in the vault with this password (the trash aside). 0 while locked. Opens every login: off the main thread. |
| `passwordBreachCount(password): ULong` **throws** | Times seen in known breaches (0: not found), from Have I Been Pwned's range API: only the first 5 hex digits of the SHA-1 leave the phone. Network: off the main thread, and only when the person taps "Check breaches", never as they type. |

## Security audit

1. `breachPrefixes(): List<String>` **throws**: the 5-character SHA-1 prefixes of the vault's passwords.
2. Kotlin fetches each with `GET https://api.pwnedpasswords.com/range/<prefix>` and the header
   `Add-Padding: true` (k-anonymity: no password or full hash ever leaves the phone). Only do this when the
   person asks for the breach check.
3. `securityAudit(breaches: List<BreachRange{prefix, body}>?): AuditReport` **throws**. Pass `null` to skip the
   breach check. Matching is done in Rust.

**`AuditReport`**: `checked, score` (0–100), `scoreLabel, scoreLevel` (`excellent good needs_improvement
at_risk`), counts `weak reused old missing2fa breached`, `breachChecked`, `items: List<AuditIssue{item, weak:
UByte?, reusedWith: UInt, oldDays: Long?, missing2fa, breached: ULong?}>`. Tiles/filters as on desktop: Weak,
Reused, Old (over a year), Missing 2FA (the site supports it), Breached.

## Protected section

Technical kinds (`KindInfo.technical`: server, SSH key, wallet, API key, license, Wi-Fi, certificate) can live in a
second, separately locked section.

| Function | Notes |
|---|---|
| `sectionState(): String` **throws** | `off`, `locked`, `open`. |
| `lockedCount(): UInt` **throws** | Items hidden while locked (show "N items locked"). |
| `unlockSection(password, secretKeyText)` **throws** | Needs the Secret Key; slow. `WrongCredentials` on a bad password. |
| `sectionKey(): ByteArray?`, `unlockSectionWithKey(key)` **throws** | For fingerprint unlock: store `sectionKey()` behind biometrics after an unlock. A stale key gives a `Failed` that tells them to unlock with the password and turn fingerprint on again. |
| `lockSection()` **throws** | Auto-lock timing is up to the app. |
| `createSection(password, confirm, secretKeyText): UInt` **throws** | Moves existing technical items in; returns how many. Password ≥ 8 characters, must match `confirm`, must differ from the master password. |
| `changeSectionPassword(password, confirm, secretKeyText)` **throws** | Same rules; section must be open. Forget any stored section key afterwards. |
| `removeSection(): UInt` **throws** | Moves the items back to the main vault; section must be open. |

## Screen capture allowance

Turning screenshot / screen recording protection off is an allowance only the unlocked vault seals and opens
(`keycove_core::vault::screen_capture`), bound to this vault and this phone. Keep the sealed bytes in app-private
storage (base64 in preferences / `UserDefaults`). Before unlock, and whenever they are missing or don't open, the
protection is on. Only the allowance sealed last opens. "Until the vault locks" is never sealed: keep it in memory
after `revokeCaptureAllowances()`.

| Function | Notes |
|---|---|
| `sealCaptureAllowance(mode, untilMs: Long?): ByteArray` **throws** | `mode` `timed` (with `untilMs`, after now and within 24 h) or `permanent`. Voids every earlier allowance. Re-authenticate the person first. `Locked`; `Failed` for another mode or a time out of range. |
| `openCaptureAllowance(sealed): CaptureAllowance?` | `CaptureAllowance{mode: "timed"\|"permanent", untilMs: Long?}`; `null` (protection on) when locked, run out, voided, forged or from another vault or device. Re-check on unlock, on every activity/window and when `untilMs` passes. |
| `revokeCaptureAllowances()` **throws** | Turning protection back on, or choosing "until lock": voids every allowance sealed so far; delete the stored bytes too. |

## Misc

`siteName(url)`, `siteDomain(url)` (unchanged).
