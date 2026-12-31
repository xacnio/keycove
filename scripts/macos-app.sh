#!/usr/bin/env bash
# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
# Builds target/dist/Keycove.app (app, native messaging host). `debug` for a debug build, `universal` for
# Apple silicon and Intel together. The browser
# extension comes from the Chrome Web Store. KEYCOVE_SIGN_IDENTITY="Developer ID Application: …" signs
# for notarization; otherwise ad hoc. scripts/macos-dmg.sh packs it, and signs it in the release workflow.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

profile="${1:-release}"

# Team: KEYCOVE_TEAM_ID or DEVELOPMENT_TEAM from ios/Local.xcconfig. Without one there is no App Group
# or AutoFill extension (the browser extension still works). KEYCOVE_SIGN_LATER=1 builds the extension
# unsigned, for macos-dmg.sh to sign.
team="${KEYCOVE_TEAM_ID:-}"
if [ -z "$team" ] && [ -f ios/Local.xcconfig ]; then
    team="$(sed -n 's/^[[:space:]]*DEVELOPMENT_TEAM[[:space:]]*=[[:space:]]*\([A-Z0-9]*\).*/\1/p' ios/Local.xcconfig | head -1)"
fi
export KEYCOVE_TEAM_ID="$team"

features=()
# No working Metal compiler (Command Line Tools only, or Xcode 26+ before its Metal Toolchain download):
# GPUI compiles its shaders at startup instead.
if ! xcrun metal --version >/dev/null 2>&1; then features=(--features gpui/runtime_shaders); fi
if [ "$profile" = "universal" ]; then
    # Apple silicon and Intel in one app.
    profile="release"
    out="target/universal-apple-darwin/release"
    mkdir -p "$out"
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
        cargo build --release --target "$target" -p keycove -p keycove-host ${features[@]+"${features[@]}"}
    done
    for binary in keycove keycove-host; do
        lipo -create -output "$out/$binary" "target/aarch64-apple-darwin/release/$binary" "target/x86_64-apple-darwin/release/$binary"
    done
elif [ "$profile" = "release" ]; then
    cargo build --release -p keycove -p keycove-host ${features[@]+"${features[@]}"}
    out="target/release"
else
    cargo build -p keycove -p keycove-host ${features[@]+"${features[@]}"}
    out="target/debug"
fi

version="$(sed -n 's/^version = "\(.*\)"/\1/p' apps/desktop/Cargo.toml | head -1)"
app="target/dist/Keycove.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$out/keycove" "$out/keycove-host" "$app/Contents/MacOS/"

# Every icon size macOS asks for, from the 1024 px picture.
iconset="$(mktemp -d)/Keycove.iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
    sips -z $size $size apps/desktop/assets/macos/icon.png --out "$iconset/icon_${size}x${size}.png" >/dev/null
    sips -z $((size * 2)) $((size * 2)) apps/desktop/assets/macos/icon.png --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Keycove.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Keycove</string>
    <key>CFBundleDisplayName</key><string>Keycove</string>
    <key>CFBundleIdentifier</key><string>dev.xacnio.keycove.desktop</string>
    <key>CFBundleExecutable</key><string>keycove</string>
    <key>CFBundleIconFile</key><string>Keycove</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>${version}</string>
    <key>CFBundleVersion</key><string>${version}</string>
    <key>LSMinimumSystemVersion</key><string>13.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleLocalizations</key><array><string>en</string><string>tr</string></array>
    <key>CFBundleURLTypes</key>
    <array>
        <dict>
            <key>CFBundleURLName</key><string>dev.xacnio.keycove.icloud-sign-in</string>
            <key>CFBundleURLSchemes</key><array><string>cloudkit-icloud.dev.xacnio.keycove</string></array>
        </dict>
    </array>
</dict>
</plist>
PLIST

identity="${KEYCOVE_SIGN_IDENTITY:-}"
entitlements=()
if [ -n "$team" ] && [ -n "${KEYCOVE_SIGN_LATER:-}" ]; then
    # The release workflow: the extension is built here without the team's certificate or profiles, and
    # scripts/macos-dmg.sh signs it. Until then ad hoc, so that the app around it can be.
    xcodegen="${XCODEGEN:-xcodegen}"
    (cd macos && "$xcodegen" generate --quiet)
    xcodebuild -project macos/KeycoveMac.xcodeproj -scheme KeycoveAutofill -configuration Release \
        -destination "generic/platform=macOS" -derivedDataPath target/macos-dd \
        ARCHS="arm64 x86_64" ONLY_ACTIVE_ARCH=NO MARKETING_VERSION="$version" CURRENT_PROJECT_VERSION="$version" \
        DEVELOPMENT_TEAM="$team" CODE_SIGNING_ALLOWED=NO build -quiet
    mkdir -p "$app/Contents/PlugIns"
    cp -R target/macos-dd/Build/Products/Release/KeycoveAutofill.appex "$app/Contents/PlugIns/"
    codesign --force --options runtime --sign - "$app/Contents/PlugIns/KeycoveAutofill.appex"
elif [ -n "$team" ]; then
    # The AutoFill extension (macos/), signed by Xcode with the team's profile for its entitlements.
    xcodegen="${XCODEGEN:-$(command -v xcodegen || echo "$HOME/tools/xcodegen/bin/xcodegen")}"
    (cd macos && "$xcodegen" generate --quiet)
    configuration=$([ "$profile" = "release" ] && echo Release || echo Debug)
    # KeycoveShell is built only for the app's own provisioning profile (see macos/KeycoveShell/main.swift).
    for scheme in KeycoveAutofill KeycoveShell; do
        xcodebuild -project macos/KeycoveMac.xcodeproj -scheme "$scheme" -configuration "$configuration" \
            -derivedDataPath target/macos-dd -allowProvisioningUpdates -allowProvisioningDeviceRegistration \
            DEVELOPMENT_TEAM="$team" build -quiet
    done
    shell="target/macos-dd/Build/Products/$configuration/KeycoveShell.app"
    cp "$shell/Contents/embedded.provisionprofile" "$app/Contents/"
    # Gone again, so Launchpad and Spotlight don't show a second "Keycove".
    /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -u "$shell" 2>/dev/null || true
    rm -rf "$shell"
    mkdir -p "$app/Contents/PlugIns"
    cp -R "target/macos-dd/Build/Products/$configuration/KeycoveAutofill.appex" "$app/Contents/PlugIns/"
    # Defaults to the extension's certificate, by SHA-1: Xcode can leave several same-named certificates
    # and codesign refuses an ambiguous name.
    if [ -z "$identity" ]; then
        certs="$(mktemp -d)"
        (cd "$certs" && codesign -d --extract-certificates "$OLDPWD/$app/Contents/PlugIns/KeycoveAutofill.appex" 2>/dev/null)
        identity="$(openssl x509 -inform DER -in "$certs/codesign0" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g')"
        rm -rf "$certs"
    fi
    # Identity and AutoFill entitlement from the profile (System Settings lists the extension only if the
    # app has it too), plus the App Group holding the AutoFill socket.
    plist="$(mktemp -d)/Keycove.entitlements"
    bash scripts/macos-entitlements.sh app "$team" > "$plist"
    entitlements=(--entitlements "$plist")
else
    echo "No Apple developer team (ios/Local.xcconfig): building without the AutoFill extension." >&2
fi

# Inside out: the host first, then the app around it (the extension is already signed).
if [ -n "$identity" ]; then
    sign=(codesign --force --timestamp --options runtime --sign "$identity")
else
    # The hardened runtime here too: it keeps other programs from loading a library into the app.
    sign=(codesign --force --options runtime --sign -)
fi
"${sign[@]}" "$app/Contents/MacOS/keycove-host"
"${sign[@]}" ${entitlements[@]+"${entitlements[@]}"} "$app"
codesign --verify --strict "$app"
echo "Done: $app"
