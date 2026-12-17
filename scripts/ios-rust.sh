#!/usr/bin/env bash
# Builds the Rust vault for the iPhone app (run on a Mac with Xcode):
#
#   ios/KeycoveCore/Sources/KeycoveCore/keycove_mobile.swift   the Swift side of crates/keycove-mobile (UniFFI)
#   ios/KeycoveCore/keycove_mobileFFI.xcframework              the library for devices and the simulator
#
# Both belong to the local Swift package ios/KeycoveCore, which the app imports.
#
#   scripts/ios-rust.sh            release build (what to run before archiving)
#   scripts/ios-rust.sh debug      unoptimised (Argon2 is slow there: only for a quick compile check)
set -euo pipefail

cd "$(dirname "$0")/.."
profile="${1:-release}"
flag="--release"
[ "$profile" = "debug" ] && flag=""

package="ios/KeycoveCore"
sources="$package/Sources/KeycoveCore"
framework="$package/keycove_mobileFFI.xcframework"
work="target/ios-headers"

rm -rf "$framework" "$work" "$sources/keycove_mobile.swift"
mkdir -p "$work"

targets=(aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios)
rustup target add "${targets[@]}"

# The Swift file and header come from the library built for this Mac, as Android's do.
cargo build -p keycove-mobile --lib
cargo run -q -p keycove-mobile --bin uniffi-bindgen -- generate \
  --library target/debug/libkeycove_mobile.dylib --language swift --out-dir "$work" --no-format

mv "$work/keycove_mobile.swift" "$sources/keycove_mobile.swift"
mv "$work/keycove_mobileFFI.modulemap" "$work/module.modulemap"

for target in "${targets[@]}"; do
  IPHONEOS_DEPLOYMENT_TARGET=17.0 cargo build $flag -p keycove-mobile --lib --target "$target"
done

lib="target/%s/$profile/libkeycove_mobile.a"
sim="target/ios-headers/libkeycove_mobile_sim.a"
lipo -create "$(printf "$lib" aarch64-apple-ios-sim)" "$(printf "$lib" x86_64-apple-ios)" -output "$sim"

xcodebuild -create-xcframework \
  -library "$(printf "$lib" aarch64-apple-ios)" -headers "$work" \
  -library "$sim" -headers "$work" \
  -output "$framework"

echo "Done: $sources/keycove_mobile.swift and $framework"
