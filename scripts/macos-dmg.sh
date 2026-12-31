#!/usr/bin/env bash
# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
# Packs a built Keycove.app into a dmg: macos-dmg.sh <Keycove.app> <out.dmg>
#
# With MACOS_CERTIFICATE_BASE64 (the Developer ID Application certificate and its key as a .p12) and
# MACOS_CERTIFICATE_PASSWORD it signs both, and with APPLE_API_KEY_BASE64 (an App Store Connect key, .p8),
# APPLE_API_KEY_ID and APPLE_API_ISSUER_ID Apple notarizes them. Without them the app stays signed ad hoc.
#
# An app with the AutoFill extension also needs the Developer ID provisioning profiles of both, as
# MACOS_APP_PROFILE_BASE64 and MACOS_AUTOFILL_PROFILE_BASE64: macOS ends an app that claims an
# entitlement no profile allows.
set -euo pipefail
app="$1"
dmg="$2"
work="$(mktemp -d)"
keychain="$work/signing.keychain-db"
cleanup() {
    security delete-keychain "$keychain" 2>/dev/null || true
    rm -rf "$work"
}
trap cleanup EXIT

fail() { echo "::error::$1"; exit 1; }

# profile <base64> <bundle id> <folder>: puts a checked profile into a bundle's Contents and sets `team`.
profile() {
    local file="$3/embedded.provisionprofile" plist="$work/profile.plist"
    [ -n "$1" ] || fail "The app has the AutoFill extension, but $2 has no provisioning profile in the secrets."
    printf '%s' "$1" | base64 -D > "$file"
    security cms -D -i "$file" > "$plist" 2>/dev/null || fail "The profile of $2 can't be read."
    team="$(plutil -extract TeamIdentifier.0 raw -o - "$plist")"
    local entitlements; entitlements="$(plutil -extract Entitlements xml1 -o - "$plist")"
    [ "$(plutil -extract ProvisionsAllDevices raw -o - "$plist" 2>/dev/null)" = true ] || fail "The profile of $2 isn't a Developer ID one."
    grep -q "<string>$team\.$2</string>" <<< "$entitlements" || fail "The profile isn't for $2."
    for needed in com.apple.developer.authentication-services.autofill-credential-provider group.dev.xacnio.keycove; do
        grep -q "$needed" <<< "$entitlements" || fail "The profile of $2 doesn't allow $needed: turn it on for the App ID, then make the profile again."
    done
    local at=0 certificate found=""
    while certificate="$(plutil -extract "DeveloperCertificates.$at" raw -o - "$plist" 2>/dev/null)"; do
        if [ "$(printf '%s' "$certificate" | base64 -D | shasum | cut -d' ' -f1 | tr a-f A-F)" = "$identity" ]; then found=1; fi
        at=$((at + 1))
    done
    [ -n "$found" ] || fail "The profile of $2 is for another certificate."
}

identity=""
if [ -n "${MACOS_CERTIFICATE_BASE64:-}" ]; then
    (umask 077; printf '%s' "$MACOS_CERTIFICATE_BASE64" | base64 -D > "$work/certificate.p12")
    # Only for this run: its password is never written down.
    password="$(openssl rand -hex 24)"
    security create-keychain -p "$password" "$keychain"
    security set-keychain-settings -lut 3600 "$keychain"
    security unlock-keychain -p "$password" "$keychain"
    security import "$work/certificate.p12" -k "$keychain" -P "${MACOS_CERTIFICATE_PASSWORD:-}" -T /usr/bin/codesign >/dev/null
    security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain" >/dev/null
    rm "$work/certificate.p12"
    # codesign looks for the chain in the search list.
    security list-keychains -d user -s "$keychain" $(security list-keychains -d user | tr -d '"')
    identity="$(security find-identity -v -p codesigning "$keychain" | sed -n 's/.*) \([0-9A-F]\{40\}\) "Developer ID Application:.*/\1/p' | head -1)"
    if [ -z "$identity" ]; then
        fail "MACOS_CERTIFICATE_BASE64 has no valid Developer ID Application certificate."
    fi
    sign=(codesign --force --timestamp --options runtime --keychain "$keychain" --sign "$identity")
    # Inside out.
    "${sign[@]}" "$app/Contents/MacOS/keycove-host"
    autofill="$app/Contents/PlugIns/KeycoveAutofill.appex"
    if [ -d "$autofill" ]; then
        profile "${MACOS_AUTOFILL_PROFILE_BASE64:-}" dev.xacnio.keycove.desktop.autofill "$autofill/Contents"
        bash "$(dirname "$0")/macos-entitlements.sh" autofill "$team" > "$work/autofill.entitlements"
        "${sign[@]}" --entitlements "$work/autofill.entitlements" "$autofill"
        profile "${MACOS_APP_PROFILE_BASE64:-}" dev.xacnio.keycove.desktop "$app/Contents"
        bash "$(dirname "$0")/macos-entitlements.sh" app "$team" > "$work/app.entitlements"
        "${sign[@]}" --entitlements "$work/app.entitlements" "$app"
    else
        "${sign[@]}" "$app"
    fi
else
    echo "::warning::No Developer ID certificate in the secrets: the Mac app is signed ad hoc."
fi
codesign --verify --strict --deep "$app"
# Without the hardened runtime other programs could load code into the app.
for binary in "$app" "$app/Contents/MacOS/keycove-host"; do
    # Not `codesign | grep -q`: grep leaves at the first match and pipefail then sees codesign fail.
    details="$(codesign -d --verbose=2 "$binary" 2>&1)"
    if ! grep -q 'flags=.*runtime' <<< "$details"; then
        fail "$binary has no hardened runtime."
    fi
done

folder="$work/dmg"
mkdir "$folder"
cp -R "$app" "$folder/"
ln -s /Applications "$folder/Applications"
hdiutil create -volname Keycove -srcfolder "$folder" -ov -format UDZO "$dmg"

if [ -n "$identity" ]; then
    codesign --force --timestamp --keychain "$keychain" --sign "$identity" "$dmg"
    if [ -n "${APPLE_API_KEY_BASE64:-}" ]; then
        (umask 077; printf '%s' "$APPLE_API_KEY_BASE64" | base64 -D > "$work/key.p8")
        xcrun notarytool submit "$dmg" --key "$work/key.p8" --key-id "$APPLE_API_KEY_ID" \
            --issuer "$APPLE_API_ISSUER_ID" --wait --timeout 30m | tee "$work/notary.txt"
        if ! grep -q 'status: Accepted' "$work/notary.txt"; then
            fail "Apple didn't notarize the app."
        fi
        xcrun stapler staple "$dmg"
    else
        echo "::warning::No APPLE_API_KEY_BASE64: the dmg is signed but not notarized, so macOS still warns."
    fi
fi
echo "Done: $dmg"
