#!/usr/bin/env bash
# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
# Prints the entitlements of a team-signed Mac build: macos-entitlements.sh <app|autofill> <team>
# The App Group holds the AutoFill socket. macOS lists the extension only if the app has the AutoFill
# entitlement too. Each needs a provisioning profile that allows it (Contents/embedded.provisionprofile).
set -euo pipefail
team="$2"
case "$1" in
    app) id="dev.xacnio.keycove.desktop"; sandbox="" ;;
    autofill) id="dev.xacnio.keycove.desktop.autofill"; sandbox="<key>com.apple.security.app-sandbox</key><true/>" ;;
    *) echo "unknown target: $1" >&2; exit 1 ;;
esac
cat <<ENTITLEMENTS
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>com.apple.application-identifier</key><string>${team}.${id}</string>
    <key>com.apple.developer.team-identifier</key><string>${team}</string>
    <key>com.apple.developer.authentication-services.autofill-credential-provider</key><true/>
    <key>com.apple.security.application-groups</key>
    <array><string>group.dev.xacnio.keycove</string></array>
    ${sandbox}
</dict>
</plist>
ENTITLEMENTS
