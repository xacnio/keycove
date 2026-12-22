#!/usr/bin/env python3
# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
"""Raw Google Play screenshots of the Android app, with the sample vault, in each language.

Builds nothing. First build and install the DEBUG app (only debug builds carry the demo link):

    cd android
    ./gradlew :app:assembleGithubDebug -q
    adb -s <serial> install -r app/build/outputs/apk/github/debug/app-github-debug.apk

Then, from the repo root:

    python scripts/store-screens/android.py --serial emulator-5554
    python scripts/store-screens/android.py --serial emulator-5554 --langs tr --screens 02-item,05-check

For each language and screen it opens `keycove-demo://store?lang=<lang>&screen=<screen>` (a fresh
process each time; the app wipes and recreates its own demo folder, never the real vault) and saves
`adb exec-out screencap -p` to design/store/raw/android/<lang>/<screen>.png. The status bar is put
in SystemUI demo mode (9:41, full battery, full Wi-Fi, no notifications) and restored at the end.
Use an emulator or a test device: the app's demo data replaces nothing, but demo mode and the
force-stops do touch the device. Python 3 standard library only.
"""

from __future__ import annotations

import argparse
import shlex
import subprocess
import sys
import time
from pathlib import Path

SCREENS = ["01-vault", "02-item", "03-generator", "04-codes", "05-check", "06-cards", "07-lock"]
LANGS = ["en", "tr"]
ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "design" / "store" / "raw" / "android"


def adb(serial: str, *args: str, capture: bool = False) -> bytes:
    result = subprocess.run(["adb", "-s", serial, *args], check=True, stdout=subprocess.PIPE if capture else subprocess.DEVNULL)
    return result.stdout if capture else b""


def shell(serial: str, *words: str) -> None:
    # One quoted string: the device shell would otherwise split the link at `&`.
    adb(serial, "shell", " ".join(shlex.quote(word) for word in words))


def demo(serial: str, command: str, **extras: str) -> None:
    words = ["am", "broadcast", "-a", "com.android.systemui.demo", "-e", "command", command]
    for key, value in extras.items():
        words += ["-e", key, value]
    shell(serial, *words)


def clean_status_bar(serial: str) -> None:
    shell(serial, "settings", "put", "global", "sysui_demo_allowed", "1")
    demo(serial, "enter")
    demo(serial, "clock", hhmm="0941")
    demo(serial, "battery", level="100", plugged="false", powersave="false")
    demo(serial, "network", wifi="show", level="4", fully="true")
    demo(serial, "network", mobile="show", datatype="none", level="4", fully="true")
    demo(serial, "network", airplane="hide")
    demo(serial, "notifications", visible="false")
    demo(serial, "status", volume="hide", bluetooth="hide", location="hide", alarm="hide", sync="hide", mute="hide", speakerphone="hide")


def pick(value: str, known: list[str], what: str) -> list[str]:
    if value == "all":
        return list(known)
    chosen = [part.strip() for part in value.split(",") if part.strip()]
    unknown = [part for part in chosen if part not in known]
    if unknown:
        sys.exit(f"unknown {what}: {', '.join(unknown)} (known: {', '.join(known)})")
    return chosen


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--serial", required=True, help="adb serial of the emulator or test device (adb devices)")
    parser.add_argument("--langs", default=",".join(LANGS), help="comma-separated: en,tr (default both)")
    parser.add_argument("--screens", default="all", help="comma-separated screen ids or 'all': " + ",".join(SCREENS))
    parser.add_argument("--package", default="dev.xacnio.keycove", help="application id of the installed debug app")
    parser.add_argument("--wait", type=float, default=4.0, help="seconds to let each screen settle (default 4)")
    parser.add_argument("--out", type=Path, default=OUT, help=f"output folder (default {OUT.relative_to(ROOT)})")
    args = parser.parse_args()

    langs = pick(args.langs, LANGS, "language")
    screens = pick(args.screens, SCREENS, "screen")

    clean_status_bar(args.serial)
    try:
        for lang in langs:
            folder = args.out / lang
            folder.mkdir(parents=True, exist_ok=True)
            for screen in screens:
                link = f"keycove-demo://store?lang={lang}&screen={screen}"
                # -S: force-stop first, so every shot starts from a fresh process and demo folder.
                shell(args.serial, "am", "start", "-S", "-W", "-a", "android.intent.action.VIEW", "-d", link, args.package)
                time.sleep(args.wait)
                png = adb(args.serial, "exec-out", "screencap", "-p", capture=True)
                if not png.startswith(b"\x89PNG"):
                    sys.exit(f"{lang}/{screen}: screencap did not return a PNG")
                target = folder / f"{screen}.png"
                target.write_bytes(png)
                print(f"{lang}/{screen} -> {target.relative_to(ROOT) if target.is_relative_to(ROOT) else target}")
    finally:
        # The demo stays on in the app's process until it ends.
        shell(args.serial, "am", "force-stop", args.package)
        demo(args.serial, "exit")


if __name__ == "__main__":
    main()
