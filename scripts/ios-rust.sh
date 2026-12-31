#!/usr/bin/env bash
# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
# Builds the Rust vault into the Swift package ios/KeycoveCore (UniFFI bindings + xcframework). Mac only.
#   scripts/ios-rust.sh          release build (before archiving)
#   scripts/ios-rust.sh debug    unoptimised app code; dependencies like Argon2 stay optimised
# KEYCOVE_IOS_ARM64_SIM_ONLY=1 skips the Intel simulator slice; KEYCOVE_IOS_INTEL_SIM_ONLY=1 the Apple
# silicon one (an Intel Mac runs only the Intel simulator).
set -euo pipefail

cd "$(dirname "$0")/.."
profile="${1:-release}"
case "$profile" in
  release) flag="--release" ;;
  debug) flag="" ;;
  *) echo "usage: $0 [release|debug]" >&2; exit 2 ;;
esac

package="ios/KeycoveCore"
sources="$package/Sources/KeycoveCore"
framework="$package/keycove_mobileFFI.xcframework"
headers="target/ios-headers"
simdir="target/ios-sim"

rm -rf "$framework" "$headers" "$simdir" "$sources/keycove_mobile.swift"
mkdir -p "$headers" "$simdir"

device=aarch64-apple-ios
sim_targets=(aarch64-apple-ios-sim)
[ "${KEYCOVE_IOS_ARM64_SIM_ONLY:-0}" = "1" ] || sim_targets+=(x86_64-apple-ios)
[ "${KEYCOVE_IOS_INTEL_SIM_ONLY:-0}" = "1" ] && sim_targets=(x86_64-apple-ios)
rustup target add "$device" "${sim_targets[@]}"

# The Swift file and the header come from the library built for this Mac, as Android's Kotlin does.
cargo build -p keycove-mobile --lib
cargo run -q -p keycove-mobile --bin uniffi-bindgen -- generate \
  --library target/debug/libkeycove_mobile.dylib --language swift --out-dir "$headers" --no-format

mv "$headers/keycove_mobile.swift" "$sources/keycove_mobile.swift"
# The xcframework wants the module map under this name, next to the header.
mv "$headers/keycove_mobileFFI.modulemap" "$headers/module.modulemap"

# Only the static library is needed on iOS (the crate also builds a cdylib for Android).
for target in "$device" "${sim_targets[@]}"; do
  IPHONEOS_DEPLOYMENT_TARGET=15.0 cargo rustc -p keycove-mobile --lib --crate-type staticlib $flag --target "$target"
done

lib() { echo "target/$1/$profile/libkeycove_mobile.a"; }

# One simulator library for every Mac architecture asked for.
if [ "${#sim_targets[@]}" -gt 1 ]; then
  lipo -create $(for target in "${sim_targets[@]}"; do lib "$target"; done) -output "$simdir/libkeycove_mobile.a"
else
  cp "$(lib "${sim_targets[0]}")" "$simdir/libkeycove_mobile.a"
fi

xcodebuild -create-xcframework \
  -library "$(lib "$device")" -headers "$headers" \
  -library "$simdir/libkeycove_mobile.a" -headers "$headers" \
  -output "$framework"

echo "Done: $sources/keycove_mobile.swift and $framework"
