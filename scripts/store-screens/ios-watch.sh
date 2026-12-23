#!/usr/bin/env bash
# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
#
# Raw App Store screenshots of the Apple Watch app, with made-up codes, in English and Turkish. macOS with
# Xcode, its watchOS platform, xcodegen and rustup.
#
#   scripts/store-screens/ios-watch.sh                                  # en and tr, every screen
#   LANGS=tr SCREENS="02-code 03-list" scripts/store-screens/ios-watch.sh
#
# Writes design/store/raw/ios-watch/<lang>/<screen>.png. Then, on any machine with the backgrounds:
# python scripts/store-screens/compose.py app-store-watch
#
# How: builds the KeycoveWatch scheme (Debug) for the simulator, installs it on a watch simulator and starts
# it once per screen with -KeycoveStoreDemo <lang> (ios/KeycoveWatch/StoreDemo.swift): fixed codes at a fixed
# moment, no Keychain, no iPhone. Only the clock is real: watchOS simulators have no status bar override.
#
# Other knobs (environment):
#   WATCH_SIM   simulator name or UDID (default: newest Series watch, 46 mm: 416 x 496)
#   WAIT        seconds each screen gets to settle (default 4)
#   RUST=1      rebuild the Rust vault (the watch app has none, but the Xcode project won't open without it)
set -euo pipefail

cd "$(dirname "$0")/../.."
ROOT="$(pwd)"

ALL_SCREENS="01-codes 02-code 03-list 04-code"
LANGS="${LANGS:-en tr}"
SCREENS="${SCREENS:-$ALL_SCREENS}"
WAIT="${WAIT:-4}"
BUNDLE_ID="dev.xacnio.keycove.watchkitapp"

DERIVED="$ROOT/ios/build/store-screens/WatchDerivedData"
OUT="$ROOT/design/store/raw/ios-watch"

say() { printf '\n==> %s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

[ "$(uname -s)" = "Darwin" ] || die "macOS only"
command -v xcodebuild >/dev/null || die "xcodebuild not found (install Xcode)"
command -v python3 >/dev/null || die "python3 not found (install the Xcode command line tools)"
command -v xcodegen >/dev/null || die "xcodegen not found: brew install xcodegen"

# Screen id -> what the demo opens (ids in ios/KeycoveWatch/StoreDemo.swift).
screen_arguments() {
  case "$1" in
    01-codes) ;;
    02-code) echo "-KeycoveOpen mail" ;;
    03-list) echo "-KeycoveScroll cloud" ;;
    04-code) echo "-KeycoveOpen cloud" ;;
    *) die "unknown screen: $1 (known: $ALL_SCREENS)" ;;
  esac
}

# Before the slow part: a typo must not cost a build.
for screen in $SCREENS; do screen_arguments "$screen" >/dev/null; done
for lang in $LANGS; do
  case "$lang" in en | tr) ;; *) die "unknown language: $lang (en or tr)" ;; esac
done

# --- Simulator --------------------------------------------------------------------------------------

# Prints "<udid> <name>": the wanted name or UDID, else the newest 46 mm Series watch.
pick_watch() {
  xcrun simctl list devices available -j | python3 -c '
import json, re, sys

wanted = sys.argv[1]
devices = []
for runtime, entries in json.load(sys.stdin)["devices"].items():
    if "watchOS" not in runtime:
        continue
    version = tuple(int(part) for part in re.findall(r"\d+", runtime.split("watchOS")[-1]))
    for entry in entries:
        series = re.search(r"Series (\d+)", entry["name"])
        devices.append((int(series.group(1)) if series else 0, version, entry["name"], entry["udid"]))
devices.sort(reverse=True)
if wanted:
    found = [d for d in devices if wanted in (d[2], d[3])]
else:
    # One size for every language; Series 10 and later at 46 mm are 416 x 496.
    found = [d for d in devices if d[0] >= 10 and "46" in d[2]]
if not found:
    sys.exit(1)
print(found[0][3], found[0][2])
' "${1:-}"
}

if ! picked="$(pick_watch "${WATCH_SIM:-}")"; then
  echo "Available simulators:" >&2
  xcrun simctl list devices available >&2
  die "no ${WATCH_SIM:-46 mm Series 10 or later} watch simulator: add one in Xcode (Window > Devices and Simulators), or set WATCH_SIM"
fi
UDID="${picked%% *}"
say "Watch: ${picked#* } ($UDID)"

# --- Build ------------------------------------------------------------------------------------------

if [ "${RUST:-0}" = "1" ] || [ ! -d ios/KeycoveCore/keycove_mobileFFI.xcframework ]; then
  say "Building the Rust vault (scripts/ios-rust.sh debug)"
  if [ "$(uname -m)" = "arm64" ]; then
    KEYCOVE_IOS_ARM64_SIM_ONLY=1 scripts/ios-rust.sh debug
  else
    scripts/ios-rust.sh debug
  fi
fi

say "Generating the Xcode project"
(cd ios && xcodegen generate --quiet)

say "Building the KeycoveWatch scheme (Debug)"
xcodebuild build \
  -project ios/Keycove.xcodeproj -scheme KeycoveWatch -configuration Debug \
  -destination "platform=watchOS Simulator,id=$UDID" \
  -derivedDataPath "$DERIVED" \
  CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO DEVELOPMENT_TEAM= \
  -quiet

APP="$DERIVED/Build/Products/Debug-watchsimulator/KeycoveWatch.app"
[ -d "$APP" ] || die "no app at $APP"

# --- Screenshots ------------------------------------------------------------------------------------

xcrun simctl boot "$UDID" >/dev/null 2>&1 || true
xcrun simctl bootstatus "$UDID" -b >/dev/null
xcrun simctl install "$UDID" "$APP"
trap 'xcrun simctl terminate "$UDID" "$BUNDLE_ID" >/dev/null 2>&1 || true' EXIT

# Launches one screen; the caller waits.
launch() {
  local lang="$1" screen="$2" region=en_US
  [ "$lang" = tr ] && region=tr_TR
  # shellcheck disable=SC2046  # the arguments are separate words
  xcrun simctl launch --terminate-running-process "$UDID" "$BUNDLE_ID" \
    -KeycoveStoreDemo "$lang" $(screen_arguments "$screen") \
    -AppleLanguages "($lang)" -AppleLocale "$region" >/dev/null
}

# The first launch after an install is slow, and may still show the watch face.
launch "${LANGS%% *}" 01-codes
sleep 8

for lang in $LANGS; do
  say "Screenshots: $lang"
  mkdir -p "$OUT/$lang"
  for screen in $SCREENS; do
    launch "$lang" "$screen"
    sleep "$WAIT"
    # Square corners: App Store Connect wants the whole rectangle.
    xcrun simctl io "$UDID" screenshot --type=png --mask=ignored "$OUT/$lang/$screen.png" >/dev/null 2>&1 \
      || die "could not take $lang/$screen"
  done
done

# --- Check ------------------------------------------------------------------------------------------

python3 - "$OUT" "$LANGS" "$SCREENS" <<'PY'
import hashlib, struct, sys
from pathlib import Path

out, langs, screens = Path(sys.argv[1]), sys.argv[2].split(), sys.argv[3].split()
# App Store Connect's Apple Watch sizes.
known = {(422, 514), (410, 502), (416, 496), (396, 484), (368, 448), (312, 390)}
problems, seen, sizes = [], {}, set()
print()
for lang in langs:
    for screen in screens:
        data = (out / lang / f"{screen}.png").read_bytes()
        size = struct.unpack(">II", data[16:24])
        sizes.add(size)
        print(f"  {lang}/{screen}.png: {size[0]}x{size[1]}")
        if size not in known:
            problems.append(f"{lang}/{screen}: App Store Connect takes no {size[0]}x{size[1]}")
        # Two equal images mean the app did not open, or not the asked screen.
        twin = seen.setdefault(hashlib.sha256(data).hexdigest(), f"{lang}/{screen}")
        if twin != f"{lang}/{screen}":
            problems.append(f"{lang}/{screen} is the same image as {twin}")
if len(sizes) > 1:
    problems.append("the images have different sizes")
for problem in problems:
    print(f"error: {problem}", file=sys.stderr)
sys.exit(1 if problems else 0)
PY

say "Done: $OUT (look at every image before using it)"
