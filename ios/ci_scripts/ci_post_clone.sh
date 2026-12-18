#!/bin/sh
# Xcode Cloud runs this after cloning, before it opens the project. The Xcode project is not in git (XcodeGen writes
# it from project.yml) and the Rust vault is built here, so both have to happen first.
#
# Secrets come from the workflow's environment variables (set them as "Secret" in App Store Connect › Xcode Cloud):
#   KEYCOVE_GOOGLE_CLIENT_ID, KEYCOVE_GOOGLE_CLIENT_SECRET, KEYCOVE_CLOUDKIT_API_TOKEN  read by keycove-drive's build.rs
#   GOOGLE_IOS_CLIENT_ID_PREFIX                                                          Google sign-in on iOS
#   KEYCOVE_CLOUDKIT_ENV (optional, default production)
set -eu
cd "$CI_PRIMARY_REPOSITORY_PATH"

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
