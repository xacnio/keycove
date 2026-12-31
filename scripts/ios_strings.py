#!/usr/bin/env python3
# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
"""Turns the Android string resources into the iPhone app's string tables.

The two apps share their texts: `android/app/src/main/res/values*/strings*.xml` is the source, and this
writes `ios/Keycove/Resources/<lang>.lproj/Localizable.strings` (+ `Localizable.stringsdict` for plurals).
Keys keep their Android names, so the Swift side reads them with `L("unlock_keycove")`.

    python scripts/ios_strings.py

A key missing from a translation falls back to the English text.

`ios/Strings/values*/strings*.xml` (same format) is read after the Android files: texts that say
"fingerprint" or "screen turns off" are replaced here, and iPhone-only texts are added here.
"""
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RES = ROOT / "android/app/src/main/res"
IOS = ROOT / "ios/Strings"
OUT = ROOT / "ios/Keycove/Resources"

# Android folder -> iOS language code.
LANGUAGES = {"values": "en", "values-tr": "tr"}


def clean(text: str) -> str:
    """One Android string value as the person reads it."""
    text = text.strip()
    if len(text) >= 2 and text[0] == '"' and text[-1] == '"':
        text = text[1:-1]
    text = re.sub(r"\\u([0-9a-fA-F]{4})", lambda m: chr(int(m.group(1), 16)), text)
    text = text.replace("\\n", "\n").replace("\\'", "'").replace('\\"', '"').replace("\\@", "@").replace("\\?", "?")
    # Android's placeholders -> Foundation's: %1$s -> %1$@, %s -> %@ (numbers keep their letters).
    text = re.sub(r"%(\d+\$)?s", lambda m: "%" + (m.group(1) or "") + "@", text)
    return text


def inner(element: ET.Element) -> str:
    """The text of an element, with any markup (<b>, <xliff:g>) flattened."""
    return "".join(element.itertext())


def read(folder: Path):
    strings, plurals = {}, {}
    # The Android texts first, then the iPhone's own over them.
    for source in (RES / folder.name, IOS / folder.name):
        for path in sorted(source.glob("strings*.xml")):
            for node in ET.parse(path).getroot():
                name = node.get("name")
                if node.tag == "string":
                    strings[name] = clean(inner(node))
                elif node.tag == "plurals":
                    plurals[name] = {item.get("quantity"): clean(inner(item)) for item in node.findall("item")}
    return strings, plurals


def quote(text: str) -> str:
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n") + '"'


def xml_escape(text: str) -> str:
    return text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


def main() -> int:
    english_strings, english_plurals = read(RES / "values")
    for folder, code in LANGUAGES.items():
        strings, plurals = read(RES / folder)
        if code != "en":
            strings = {**english_strings, **strings}
            plurals = {**english_plurals, **plurals}
        target = OUT / f"{code}.lproj"
        target.mkdir(parents=True, exist_ok=True)
        lines = ["/* Written by scripts/ios_strings.py from the Android string resources. Do not edit. */", ""]
        lines += [f"{quote(name)} = {quote(value)};" for name, value in sorted(strings.items())]
        (target / "Localizable.strings").write_text("\n".join(lines) + "\n", encoding="utf-8")

        rows = [
            '<?xml version="1.0" encoding="UTF-8"?>',
            '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">',
            "<plist version=\"1.0\">",
            "<dict>",
        ]
        for name, forms in sorted(plurals.items()):
            rows += [
                f"  <key>{name}</key>",
                "  <dict>",
                "    <key>NSStringLocalizedFormatKey</key>",
                "    <string>%#@count@</string>",
                "    <key>count</key>",
                "    <dict>",
                "      <key>NSStringFormatSpecTypeKey</key>",
                "      <string>NSStringPluralRuleType</string>",
                "      <key>NSStringFormatValueTypeKey</key>",
                "      <string>d</string>",
            ]
            for quantity, text in forms.items():
                rows += [f"      <key>{quantity}</key>", f"      <string>{xml_escape(text)}</string>"]
            rows += ["    </dict>", "  </dict>"]
        rows += ["</dict>", "</plist>"]
        (target / "Localizable.stringsdict").write_text("\n".join(rows) + "\n", encoding="utf-8")
        print(f"{code}: {len(strings)} strings, {len(plurals)} plurals")
    return 0


if __name__ == "__main__":
    sys.exit(main())
