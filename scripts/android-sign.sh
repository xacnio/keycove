#!/usr/bin/env bash
# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
# Signs the apks and bundles in <in> with the release key into <out>: android-sign.sh <in> <out>
#
# KEYSTORE_BASE64, STORE_PASSWORD, KEY_ALIAS, KEY_PASSWORD: the release key, as the release workflow has it.
# Apart from the build, so no Gradle plugin or crate runs where the key is.
set -euo pipefail
in="$1"
out="$2"
if [ -z "${KEYSTORE_BASE64:-}" ]; then
    echo "::error::No ANDROID_KEYSTORE_BASE64: a release must be signed with the release key."; exit 1
fi
export STORE_PASSWORD KEY_PASSWORD
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
(umask 077; printf '%s' "$KEYSTORE_BASE64" | base64 -d > "$work/release.jks")
tools="$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)"
mkdir -p "$out"

fingerprint="$(keytool -list -v -keystore "$work/release.jks" -storepass:env STORE_PASSWORD -alias "$KEY_ALIAS" |
    sed -n 's/^[[:space:]]*SHA256: //p' | head -1 | tr -d ':' | tr 'A-F' 'a-f')"
[ -n "$fingerprint" ] || { echo "::error::No key named by ANDROID_KEY_ALIAS."; exit 1; }

# No `| grep -q` on a tool's output: grep leaves at the first match, the tool then fails on the closed
# pipe, and pipefail takes that for a wrong signature.
while IFS= read -r -d '' file; do
    signed="$out/$(basename "$file")"
    case "$file" in
        *.apk)
            "$tools/apksigner" sign --ks "$work/release.jks" --ks-pass env:STORE_PASSWORD --ks-key-alias "$KEY_ALIAS" \
                --key-pass env:KEY_PASSWORD --out "$signed" "$file"
            "$tools/zipalign" -c -P 16 4 "$signed"
            certificates="$("$tools/apksigner" verify --print-certs "$signed")"
            grep -q "SHA-256 digest: $fingerprint" <<< "$certificates" ||
                { echo "::error::$signed isn't signed with the release key."; exit 1; }
            rm -f "$signed.idsig"
            ;;
        *.aab)
            cp "$file" "$signed"
            # The build's debug signature goes: a bundle may have one signer.
            zip -q -d "$signed" 'META-INF/*.SF' 'META-INF/*.RSA' 'META-INF/*.DSA' 'META-INF/*.EC' 'META-INF/MANIFEST.MF' || [ $? -eq 12 ]
            jarsigner -keystore "$work/release.jks" -storepass:env STORE_PASSWORD -keypass:env KEY_PASSWORD \
                -digestalg SHA-256 "$signed" "$KEY_ALIAS" >/dev/null
            certificates="$(keytool -printcert -jarfile "$signed" | tr -d ':')"
            grep -qi "sha256 $fingerprint" <<< "$certificates" ||
                { echo "::error::$signed isn't signed with the release key."; exit 1; }
            ;;
    esac
    echo "Signed: $signed"
done < <(find "$in" -type f \( -name '*.apk' -o -name '*.aab' \) -print0)
[ -n "$(ls "$out")" ] || { echo "::error::Nothing to sign in $in."; exit 1; }
