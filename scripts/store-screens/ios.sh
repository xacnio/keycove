#!/usr/bin/env bash
# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
#
# Raw App Store screenshots of the iPhone/iPad app, with the sample vault, in English and Turkish. macOS
# with Xcode 16 or newer (for `xcresulttool export attachments`), xcodegen and rustup.
#
#   scripts/store-screens/ios.sh                       # both devices, en and tr, every screen
#   LANGS=tr SCREENS="02-item 05-check" scripts/store-screens/ios.sh
#   DEVICES=iphone scripts/store-screens/ios.sh        # iphone, ipad or "iphone ipad"
#
# Writes design/store/raw/ios-iphone/<lang>/<screen>.png and design/store/raw/ios-ipad/<lang>/<screen>.png.
#
# How: builds the Rust vault (only when the Swift binding lacks createSampleVault, or RUST=1), generates
# the Xcode project, builds the KeycoveScreenshots scheme once (Debug: the store demo exists only there),
# then runs its UI test (ios/KeycoveUITests/StoreScreenshots.swift) per device and language. The test
# starts the app with -KeycoveStoreDemo <lang> -KeycoveStoreScreen <id>: the app wipes and fills a demo
# folder of its own (Caches/store-demo), never the real vault, settings or Keychain items. Screenshots
# come back as test attachments, exported with xcresulttool.
#
# Other knobs (environment):
#   IPHONE_SIM / IPAD_SIM   simulator name or UDID (default: iPhone 17 Pro Max / newest iPad Pro 13-inch)
#   SIGNED=1                sign with your team from ios/Local.xcconfig (default: unsigned, as in CI)
#   RUST=1                  rebuild the Rust vault even if the binding looks current
set -euo pipefail

cd "$(dirname "$0")/../.."
ROOT="$(pwd)"

ALL_SCREENS="01-vault 02-item 03-generator 04-codes 05-check 06-cards 07-lock"
LANGS="${LANGS:-en tr}"
SCREENS="${SCREENS:-$ALL_SCREENS}"
DEVICES="${DEVICES:-iphone ipad}"

WORK="$ROOT/ios/build/store-screens"
DERIVED="$WORK/DerivedData"
OUT="$ROOT/design/store/raw"

say() { printf '\n==> %s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

[ "$(uname -s)" = "Darwin" ] || die "macOS only"
command -v xcodebuild >/dev/null || die "xcodebuild not found (install Xcode)"
command -v python3 >/dev/null || die "python3 not found (install the Xcode command line tools)"
command -v xcodegen >/dev/null || die "xcodegen not found: brew install xcodegen"

# Screen id -> test method in StoreScreenshots.
test_name() {
  case "$1" in
    01-vault) echo test01Vault ;;
    02-item) echo test02Item ;;
    03-generator) echo test03Generator ;;
    04-codes) echo test04Codes ;;
    05-check) echo test05Check ;;
    06-cards) echo test06Cards ;;
    07-lock) echo test07Lock ;;
    *) die "unknown screen: $1 (known: $ALL_SCREENS)" ;;
  esac
}

ONLY=()
for screen in $SCREENS; do
  ONLY+=("-only-testing:KeycoveUITests/StoreScreenshots/$(test_name "$screen")")
done

# --- Rust vault -------------------------------------------------------------------------------------

BINDING="ios/KeycoveCore/Sources/KeycoveCore/keycove_mobile.swift"
if [ "${RUST:-0}" = "1" ] || [ ! -d ios/KeycoveCore/keycove_mobileFFI.xcframework ] \
  || ! grep -q "func createSampleVault" "$BINDING" 2>/dev/null; then
  say "Building the Rust vault (scripts/ios-rust.sh debug)"
  if [ "$(uname -m)" = "arm64" ]; then
    KEYCOVE_IOS_ARM64_SIM_ONLY=1 scripts/ios-rust.sh debug
  else
    scripts/ios-rust.sh debug
  fi
fi
grep -q "func createSampleVault" "$BINDING" || die "$BINDING has no createSampleVault: run RUST=1 $0"

# --- Xcode project ----------------------------------------------------------------------------------

say "Generating the Xcode project"
(cd ios && xcodegen generate --quiet)

# --- Simulators -------------------------------------------------------------------------------------

# Prints the UDID of the simulator to use: $2 (a name or UDID) if given, else by preference list.
pick_simulator() {
  xcrun simctl list devices available -j | python3 -c '
import json, re, sys

kind, wanted = sys.argv[1], sys.argv[2]
devices = []
for runtime, entries in json.load(sys.stdin)["devices"].items():
    if "iOS" not in runtime:
        continue
    version = tuple(int(part) for part in re.findall(r"\d+", runtime.split("iOS")[-1]))
    for entry in entries:
        devices.append((version, entry["name"], entry["udid"]))
# Newest runtime first.
devices.sort(key=lambda device: device[0], reverse=True)

def first(test):
    for version, name, udid in devices:
        if test(name):
            return udid
    return None

def number(name):
    found = re.findall(r"\d+", name)
    return int(found[0]) if found else 0

def newest(pattern):
    named = sorted({name for _, name, _ in devices if re.search(pattern, name)}, key=lambda n: (number(n), n), reverse=True)
    return first(lambda name: name == named[0]) if named else None

if wanted:
    udid = first(lambda name: name == wanted) or next((u for _, _, u in devices if u == wanted), None)
elif kind == "iphone":
    # 6.9-inch: 1320 x 2868.
    udid = (first(lambda name: name == "iPhone 17 Pro Max")
            or newest(r"^iPhone \d+ Pro Max$")
            or newest(r"^iPhone \d+ Plus$"))
else:
    # 13-inch: 2064 x 2752.
    udid = (first(lambda name: name == "iPad Pro 13-inch (M5)")
            or newest(r"^iPad Pro 13-inch \(M\d+\)")
            or newest(r"^iPad Air 13-inch")
            or newest(r"^iPad Pro \(12\.9-inch\)"))
if not udid:
    sys.exit(1)
print(udid)
' "$1" "${2:-}"
}

declare -a DEVICE_IDS=()
for device in $DEVICES; do
  case "$device" in
    iphone) wanted="${IPHONE_SIM:-}"; knob=IPHONE_SIM ;;
    ipad) wanted="${IPAD_SIM:-}"; knob=IPAD_SIM ;;
    *) die "unknown device: $device (iphone or ipad)" ;;
  esac
  if ! udid="$(pick_simulator "$device" "$wanted")"; then
    echo "Available simulators:" >&2
    xcrun simctl list devices available >&2
    die "no $device simulator found${wanted:+ named $wanted} (set $knob, or add one in Xcode)"
  fi
  name="$(xcrun simctl list devices -j | python3 -c '
import json, sys
for entries in json.load(sys.stdin)["devices"].values():
    for entry in entries:
        if entry["udid"] == sys.argv[1]:
            print(entry["name"])
' "$udid")"
  echo "$device: $name ($udid)"
  DEVICE_IDS+=("$device:$udid")
done

clear_status_bars() {
  for pair in "${DEVICE_IDS[@]}"; do
    xcrun simctl status_bar "${pair#*:}" clear >/dev/null 2>&1 || true
  done
}
trap clear_status_bars EXIT

for pair in "${DEVICE_IDS[@]}"; do
  udid="${pair#*:}"
  xcrun simctl boot "$udid" >/dev/null 2>&1 || true
  xcrun simctl bootstatus "$udid" -b >/dev/null
  xcrun simctl status_bar "$udid" override --time 9:41 --batteryState charged --batteryLevel 100 \
    --wifiBars 3 --cellularBars 4 \
    || echo "warning: could not override the status bar of $udid" >&2
done

# --- Build once -------------------------------------------------------------------------------------

SIGNING=()
if [ "${SIGNED:-0}" != "1" ]; then
  # As the GitHub workflow: the simulator runs the app without a team (the demo needs no App Group or
  # Keychain group).
  SIGNING=(CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO DEVELOPMENT_TEAM=)
fi

first_udid="${DEVICE_IDS[0]#*:}"
say "Building the KeycoveScreenshots scheme (Debug)"
xcodebuild build-for-testing \
  -project ios/Keycove.xcodeproj -scheme KeycoveScreenshots -configuration Debug \
  -destination "platform=iOS Simulator,id=$first_udid" \
  -derivedDataPath "$DERIVED" \
  ${SIGNING[@]+"${SIGNING[@]}"} \
  -quiet

# --- Run and export ---------------------------------------------------------------------------------

failures=0
for pair in "${DEVICE_IDS[@]}"; do
  device="${pair%%:*}"
  udid="${pair#*:}"
  for lang in $LANGS; do
    case "$lang" in
      en) region=US ;;
      tr) region=TR ;;
      *) die "unknown language: $lang (en or tr)" ;;
    esac
    bundle="$WORK/results/$device-$lang.xcresult"
    exported="$WORK/attachments/$device-$lang"
    rm -rf "$bundle" "$exported"
    mkdir -p "$(dirname "$bundle")" "$exported"

    say "Screenshots: $device, $lang"
    # TEST_RUNNER_ variables reach the test process without the prefix.
    if ! TEST_RUNNER_KEYCOVE_STORE_LANG="$lang" xcodebuild test-without-building \
      -project ios/Keycove.xcodeproj -scheme KeycoveScreenshots -configuration Debug \
      -destination "platform=iOS Simulator,id=$udid" \
      -derivedDataPath "$DERIVED" \
      -testLanguage "$lang" -testRegion "$region" \
      -resultBundlePath "$bundle" \
      "${ONLY[@]}" \
      ${SIGNING[@]+"${SIGNING[@]}"} \
      -quiet; then
      echo "warning: some screens failed on $device/$lang; exporting what was captured" >&2
      failures=$((failures + 1))
    fi
    [ -d "$bundle" ] || die "no result bundle at $bundle"

    xcrun xcresulttool export attachments --path "$bundle" --output-path "$exported" \
      || die "xcresulttool export attachments failed (needs Xcode 16 or newer)"

    target="$OUT/ios-$device/$lang"
    mkdir -p "$target"
    # manifest.json: one entry per test, each with its attachments' exported file names. The attachment
    # name (the screen id) leads `suggestedHumanReadableName` ("02-item_0_<uuid>.png"); the test name
    # is the fallback.
    python3 - "$exported" "$target" <<'PY'
import json, os, re, shutil, sys

exported, target = sys.argv[1], sys.argv[2]
screens = ["01-vault", "02-item", "03-generator", "04-codes", "05-check", "06-cards", "07-lock"]
by_test = {re.sub(r"[^a-z0-9]", "", "test" + s.replace("-", "")): s for s in screens}
with open(os.path.join(exported, "manifest.json")) as handle:
    manifest = json.load(handle)
saved = 0
for test in manifest:
    test_id = test.get("testIdentifier", "")
    method = re.sub(r"[^a-z0-9]", "", test_id.split("/")[-1].lower())
    for attachment in test.get("attachments", []):
        source = os.path.join(exported, attachment["exportedFileName"])
        human = attachment.get("suggestedHumanReadableName", "")
        screen = next((s for s in screens if human.startswith(s)), None) or by_test.get(method)
        if not screen or not source.lower().endswith(".png"):
            continue
        shutil.copyfile(source, os.path.join(target, screen + ".png"))
        print(f"  {screen}.png  ({human or test_id})")
        saved += 1
if saved == 0:
    sys.exit("no screenshots found in " + exported)
PY
    # Pixel sizes, to check against App Store Connect (6.9": 1320x2868, 13": 2064x2752).
    for file in "$target"/*.png; do
      size="$(sips -g pixelWidth -g pixelHeight "$file" 2>/dev/null | awk '/pixel/ {print $2}' | paste -sd x -)"
      echo "  $(basename "$file"): $size"
    done
  done
done

say "Done: $OUT/ios-iphone and $OUT/ios-ipad"
if [ "$failures" -gt 0 ]; then
  echo "warning: $failures run(s) had failing screens; check the images" >&2
  exit 1
fi
