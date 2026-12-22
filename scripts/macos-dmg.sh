#!/usr/bin/env bash
# Packs a built Keycove.app into a dmg: macos-dmg.sh <Keycove.app> <out.dmg>
#
# With MACOS_CERTIFICATE_BASE64 (the Developer ID Application certificate and its key as a .p12) and
# MACOS_CERTIFICATE_PASSWORD it signs both, and with APPLE_API_KEY_BASE64 (an App Store Connect key, .p8),
# APPLE_API_KEY_ID and APPLE_API_ISSUER_ID Apple notarizes them. Without them the app stays signed ad hoc.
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
        echo "::error::MACOS_CERTIFICATE_BASE64 has no valid Developer ID Application certificate."; exit 1
    fi
    sign=(codesign --force --timestamp --options runtime --keychain "$keychain" --sign "$identity")
    "${sign[@]}" "$app/Contents/MacOS/keycove-host"
    "${sign[@]}" "$app"
else
    echo "::warning::No Developer ID certificate in the secrets: the Mac app is signed ad hoc."
fi
codesign --verify --strict --deep "$app"
# Without the hardened runtime other programs could load code into the app.
for binary in "$app" "$app/Contents/MacOS/keycove-host"; do
    if ! codesign -d --verbose=2 "$binary" 2>&1 | grep -q 'flags=.*runtime'; then
        echo "::error::$binary has no hardened runtime."; exit 1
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
            echo "::error::Apple didn't notarize the app."; exit 1
        fi
        xcrun stapler staple "$dmg"
    else
        echo "::warning::No APPLE_API_KEY_BASE64: the dmg is signed but not notarized, so macOS still warns."
    fi
fi
echo "Done: $dmg"
