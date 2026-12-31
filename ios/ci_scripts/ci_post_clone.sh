#!/bin/sh
# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
# Xcode Cloud post-clone: generate the Xcode project (XcodeGen) and build the Rust vault.
# Secret env vars (App Store Connect › Xcode Cloud):
#   GOOGLE_IOS_CLIENT_ID_PREFIX (Google sign-in)
# The iOS build embeds neither the desktop Google client nor the CloudKit Web Services token: it signs
# in to Google with its own client and uses CloudKit directly.
set -eu
cd "$CI_PRIMARY_REPOSITORY_PATH"

# Started by an ios-v<version> tag (the release workflow's iOS release): the app's version must match it.
if [ -n "${CI_TAG:-}" ]; then
  version="$(sed -n 's/^ *MARKETING_VERSION: *"\([0-9.]*\)".*/\1/p' ios/project.yml | head -1)"
  if [ "$CI_TAG" != "ios-v$version" ]; then
    echo "error: tag $CI_TAG but ios/project.yml's MARKETING_VERSION is $version" >&2
    exit 1
  fi
fi

cat > ios/Local.xcconfig <<CONF
DEVELOPMENT_TEAM = ${KEYCOVE_TEAM:-C87M82R7J9}
GOOGLE_IOS_CLIENT_ID_PREFIX = ${GOOGLE_IOS_CLIENT_ID_PREFIX:-}
CONF

if ! command -v cargo >/dev/null 2>&1; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --no-modify-path
fi
export PATH="$HOME/.cargo/bin:$PATH"

command -v xcodegen >/dev/null 2>&1 || brew install xcodegen

# Xcode Cloud machines are Apple silicon: no Intel simulator slice.
KEYCOVE_IOS_ARM64_SIM_ONLY=1 scripts/ios-rust.sh release

cd ios
xcodegen generate
