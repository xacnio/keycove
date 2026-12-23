# Keycove for iPhone and iPad

SwiftUI app over the same Rust vault as the desktop and Android apps (`crates/keycove-mobile`, through UniFFI).
It is written to be built on a Mac with Xcode 15.4 or newer; nothing here builds on Windows or Linux.

## Layout

| Folder | What |
|---|---|
| `KeycoveCore/` | Local Swift package: the UniFFI Swift file and the Rust static library (written by `scripts/ios-rust.sh`, not in git). The app calls the vault by module name: `KeycoveCore.items()`. |
| `Shared/` | Compiled into the app **and** the AutoFill extension: paths and App Group, Keychain keys, Face ID / Touch ID unlock, string lookup `L("key")`. |
| `Keycove/App` | `KeycoveApp` (lock on leaving the app, privacy cover) and `RootView` (setup / lock / vault). |
| `Keycove/Core` | `Session` (vault state, idle lock), `Look` (accent, backdrop, pictures, look sync), `Router`, `AppIcons`. |
| `Keycove/UI` | Theme, backdrop, shared components, then `Setup`, `Home`, `Item`, `Tools`, `Settings`. |
| `Keycove/Sync` | Google Drive sync (same files as desktop and Android) and the AutoFill identity list. |
| `KeycoveAutofill/` | The AutoFill Credential Provider extension (Settings › Passwords › AutoFill). |
| `KeycoveShare/` | The "Add to Keycove" Share extension: save a login from Safari or any app that shares a link or text. |
| `Strings/` | iOS-only texts, laid over the Android ones. |

## Building

The app runs on iPhone and iPad (iOS 15 or newer). On a regular-width screen (iPad, full screen or split view) it shows a sidebar (the home screen) and a detail column; `Router.open` fills the detail column, `Router.push` stacks on it.

Before iOS 17 a few things are simpler (`Shared/Compat.swift`, `Keycove/UI/CompatViews.swift`): AutoFill fills passwords but no passkeys, and on iOS 15 sheets open at full height and the iPad shows the phone's layout (the split view needs iOS 16).

1. Once: `brew install xcodegen`, Xcode 15.4 or newer with its command line tools, and `rustup` (the script adds the iOS targets).
2. `scripts/ios-rust.sh` — builds the Rust vault for device and simulator into `ios/KeycoveCore`. `scripts/ios-rust.sh debug`
   compiles faster (app code unoptimised; Argon2 and the other dependencies stay optimised). `KEYCOVE_IOS_ARM64_SIM_ONLY=1`
   skips the Intel simulator slice. Re-run it when anything under `crates/` changes.
3. `python scripts/ios_strings.py` — turns the Android string resources (`android/app/src/main/res/values*`) and `ios/Strings`
   into `Localizable.strings`. The texts are shared with Android; the keys are Android's names. Re-run when they change and
   commit the result (CI fails when the committed tables differ).
4. `cp Local.xcconfig.example Local.xcconfig` and fill it in (it is ignored by git):
   `DEVELOPMENT_TEAM` (your Apple team id) and, for Drive sync, `GOOGLE_IOS_CLIENT_ID_PREFIX`. Both are read through
   `Config.xcconfig`; do not put them in `project.yml`, a setting made there would win over the xcconfig.
5. `cd ios && xcodegen generate` — writes `Keycove.xcodeproj` from `project.yml`.
6. Open the project and run the `Keycove` scheme. On a device, all three targets (the app, `KeycoveAutofill` and `KeycoveShare`) need your team; the
   App Group `group.dev.xacnio.keycove`, Keychain Sharing and AutoFill Credential Provider capabilities are in their entitlements.
   Change the bundle ids (`dev.xacnio.keycove`, `dev.xacnio.keycove.autofill`, `dev.xacnio.keycove.tests`) and the group in
   `project.yml` and `Shared/Paths.swift` if you use another team's identifiers. The simulator runs without them: the code falls back
   to the app's own folder.

Google Drive sync needs an OAuth client of type **iOS** (bundle id `dev.xacnio.keycove`) with the `drive.appdata` scope; its id
without `.apps.googleusercontent.com` is `GOOGLE_IOS_CLIENT_ID_PREFIX`.

## Tests

`KeycoveTests` runs inside the app on the simulator (`@testable import Keycove`) and uses the real Rust vault in a temporary folder
(create, lock and unlock, items, trash, backup and join), plus the look, the item helpers and the string tables:

```
cd ios
xcodebuild test -project Keycove.xcodeproj -scheme Keycove   -destination 'platform=iOS Simulator,name=iPhone 16'   CODE_SIGNING_ALLOWED=NO DEVELOPMENT_TEAM=
```

(or Product › Test in Xcode). Each vault test derives keys, about a second each.

## App Store screenshots

`scripts/store-screens/ios.sh` (on a Mac, Xcode 16+) takes the raw screenshots for iPhone 6.9" (iPhone 17 Pro Max) and
iPad 13" (newest iPad Pro 13-inch) in English and Turkish, into `design/store/raw/ios-iphone/<lang>/` and
`design/store/raw/ios-ipad/<lang>/`. It builds the Rust vault if needed, generates the project, overrides the status bar
(9:41, full battery) and runs the `KeycoveScreenshots` scheme: the UI test `KeycoveUITests/StoreScreenshots` launches
the Debug app once per screen (`01-vault`, `02-item`, `03-generator`, `04-codes`, `05-check`, `06-cards`, `07-lock`).
`LANGS=tr`, `DEVICES=iphone`, `SCREENS="02-item 05-check"`, `IPHONE_SIM` / `IPAD_SIM` narrow it down.

The screens come from a debug-only store demo (`Shared/StoreDemo.swift`, `Keycove/App/StoreDemoMode.swift`): started with
`-KeycoveStoreDemo en|tr -KeycoveStoreScreen <id>`, the app uses its own folder (`Caches/store-demo/<lang>`), settings
suite and Keychain service, wipes them, creates the sample vault (`createSampleVault`, master password
`keycove-store-demo`), skips onboarding, Face ID, site icons, sync, AutoFill and Spotlight updates, and opens the screen.
Release builds don't contain it. The `Keycove` scheme (and so CI and Xcode Cloud) never builds the UI test target.

### Apple Watch

`bash scripts/store-screens/ios-watch.sh` (on a Mac with Xcode's watchOS platform) takes the watch app's screenshots, 416 × 496
on the newest 46 mm Series simulator, into `design/store/raw/ios-watch/<lang>/`: `01-codes`, `02-code`, `03-list`, `04-code`.
`LANGS`, `SCREENS`, `WATCH_SIM` and `WAIT` narrow or tune it. No UI test: the Debug app is started once per screen with
`-KeycoveStoreDemo en|tr` and `-KeycoveOpen <id>` or `-KeycoveScroll <id>` (`KeycoveWatch/StoreDemo.swift`), shows made-up codes at a
fixed moment and leaves the Keychain and the iPhone alone. `compose.py app-store-watch` makes the store images from them.

## CI

`.github/workflows/ios.yml` runs on a macOS runner for pull requests and pushes that touch `ios/`, `crates/`, the iOS scripts or the
Android strings: it builds the Rust vault, checks that the string tables are up to date, generates the project, builds without signing
and runs the tests. It can also be started by hand (workflow_dispatch).

## Build numbers (Xcode Cloud and local archives)

Xcode Cloud numbers its builds with a counter (`202612190005`, `…0006`). An archive made by hand must not collide with
those or sort below them, so it takes the newest number App Store Connect has and adds a dotted suffix: `202612190005.1`,
`.2`, … (Apple compares the parts one by one, so this sits between `…0005` and `…0006`). Pass the result to the archive:

```sh
CURRENT_PROJECT_VERSION=$(KEYCOVE_ASC_KEY_ID=… KEYCOVE_ASC_ISSUER_ID=… KEYCOVE_ASC_KEY_PATH=… scripts/ios-build-number.py)
xcodebuild archive … CURRENT_PROJECT_VERSION=$CURRENT_PROJECT_VERSION
```

The app, the watch app and both extensions share the one number. Set Xcode Cloud's next build number once in App Store Connect
(Xcode Cloud › Settings) above every number already uploaded.

## App icons

`scripts/icongen` (`cargo run --release` in that folder) writes `Keycove/Resources/Assets.xcassets`: the primary icon `AppIcon`
(Violet) and the alternates `AppIcon-<id>` listed in `project.yml`, plus the picker's `Preview-<id>` pictures.

## Save password (iOS 26.2+)

From iOS 26.2 the system can offer a new password (sign-up, password change) to the AutoFill provider the person chose. Keycove
handles it in the extension: `KeycoveAutofill/SavePasswordSupport.swift` unlocks (Face ID / Touch ID or the master password), shows a
prefilled form, and adds the login, or updates the password of the login that already has that site and username.

- **Needs the Xcode 26.2 SDK.** The code is wrapped in `#if KEYCOVE_SAVE_PASSWORD_API`. `Config.xcconfig` turns that condition on
  by itself when the build SDK is 26.2 or later (`KEYCOVE_SAVE_PASSWORD_API_MODE = auto`); with an older SDK the code is simply
  left out. Force it with `KEYCOVE_SAVE_PASSWORD_API_MODE = on` / `off` in `Local.xcconfig`.
- **The API names are unverified.** They (`ASSavePasswordRequest`, `prepareInterface(for:)`,
  `performWithoutUserInteractionIfPossible(savePasswordRequest:)`, `completeSavePasswordRequest(completionHandler:)`, the
  `.userInteractionRequired` error and the `SupportsSavePasswordCredentials` Info.plist key under
  `ASCredentialProviderExtensionCapabilities`) were taken from another password manager's implementation, not from Apple's docs.
  Check them on the first Xcode 26.2 build and fix the few lines that differ, or set the mode to `off` meanwhile. The Info.plist key
  is declared whatever the SDK; an older iOS ignores it.
- **Runtime switch.** Settings → AutoFill → "Offer to save new passwords" (App Group default `autofill_save_enabled`, on by default).
  Off: the extension declines every save request.
- The request without an interface only works if the vault is already open in the extension's process (it normally is not, since the
  extension locks after every request), so the system is told to show the interface (`.userInteractionRequired`).
- The extension does not refresh the system's list of logins (`AutofillIdentities` runs in the app); a login saved here appears in
  the system suggestions after the app next opens.

## Notes

- The vault key for Face ID / Touch ID is a Keychain item with `.biometryCurrentSet`; adding it needs no prompt, so it is sealed
  only when the vault is made or right after the master password (`Biometric.passwordGiven`), and it disappears when the enrolled
  faces or fingers change; Keycove then asks after the next master-password unlock whether to accept the new ones.
- What goes to the watch is sealed to a key the watch makes and keeps (`Shared/WatchSeal.swift`); the iPhone can't open it again.
- The privacy cover has a window of its own (`App/PrivacyShield.swift`), above sheets and alerts.
- Nothing from the vault is written to the pasteboard without an expiry (30 s, this device only).
