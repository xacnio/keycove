#!/usr/bin/env python3
# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
"""Finds the same English text translated differently in Keycove's two Turkish catalogs.

The desktop (and the Rust core) keeps its Turkish in `crates/keycove-i18n/src/tr/*.rs`, keyed by
the English text; the phones keep theirs in `android/app/src/main/res/values-tr/*.xml` (and the
iPhone's own additions in `ios/Strings/values-tr/*.xml`), keyed by ids whose English is in the
matching `values/` folder. Both are kept by hand. This pairs them up by their English and lists
every text the two translate differently, so one can be brought in line with the other.

    python scripts/check_strings.py            # the differences, grouped
    python scripts/check_strings.py --all      # also the pairs that agree

Placeholders (`{name}` in Rust; `%1$s`, `%d` in Android) are compared as one token, and curly and
straight quotes count as the same. Plurals are left out: Rust writes them inline
(`{count|item|items}`), Android as separate quantities.

Exit status: 0 when the catalogs agree (pairs in ALLOWED aside), 1 when something differs.
"""
import argparse
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RUST = ROOT / "crates/keycove-i18n/src/tr"
ANDROID = ROOT / "android/app/src/main/res"
IOS = ROOT / "ios/Strings"

# One Rust tuple entry: ("English", "Turkish"), possibly spanning lines.
ENTRY = re.compile(r'\(\s*"((?:[^"\\]|\\.)*)"\s*,\s*"((?:[^"\\]|\\.)*)"\s*,?\s*\)', re.S)


def rust_unescape(text: str) -> str:
    text = re.sub(r"\\u\{([0-9a-fA-F]+)\}", lambda m: chr(int(m.group(1), 16)), text)
    # A backslash at a line's end joins it to the next, dropping the leading space.
    text = re.sub(r"\\\n\s*", "", text)
    return text.replace("\\n", "\n").replace('\\"', '"').replace("\\'", "'").replace("\\\\", "\\")


def read_rust() -> dict:
    """English text -> (Turkish, file)."""
    table = {}
    for path in sorted(RUST.glob("*.rs")):
        for english, turkish in ENTRY.findall(path.read_text(encoding="utf-8")):
            table[rust_unescape(english)] = (rust_unescape(turkish), path.relative_to(ROOT).as_posix())
    return table


def android_clean(text: str) -> str:
    text = text.strip()
    if len(text) >= 2 and text[0] == '"' and text[-1] == '"':
        text = text[1:-1]
    text = re.sub(r"\\u([0-9a-fA-F]{4})", lambda m: chr(int(m.group(1), 16)), text)
    return text.replace("\\n", "\n").replace("\\'", "'").replace('\\"', '"').replace("\\@", "@").replace("\\?", "?")


def read_android(folder: str) -> dict:
    """Id -> (text, file), the Android files first and the iPhone's own over them."""
    table = {}
    for base in (ANDROID, IOS):
        for path in sorted((base / folder).glob("strings*.xml")):
            for node in ET.parse(path).getroot():
                if node.tag == "string" and node.get("translatable") != "false":
                    table[node.get("name")] = (android_clean("".join(node.itertext())), path.relative_to(ROOT).as_posix())
    return table


PLACEHOLDER = re.compile(r"\{[A-Za-z_][A-Za-z0-9_]*\}|%(?:\d+\$)?[-+ 0#]*\d*(?:\.\d+)?[sdf@]")


# Same English, different role, deliberately different Turkish: phone id -> (phone Turkish,
# desktop Turkish, why). Reported again once either Turkish changes.
ALLOWED = {
    "archive_action": ("Arşivle", "Arşiv", "phones: the action; desktop's \"Archive\" is the section, its action is \"Move to archive\" (Arşivle)"),
    "favorite": ("Favori", "Favorile", "phones: the star's label (a state); desktop: the menu action, next to \"Unfavorite\""),
    "home_recent": ("Son kullanılanlar", "Son kullanılan", "phones: a list heading; desktop's is the sort choice, like the phones' home_sort_used"),
    "edge_recent": ("Son kullanılanlar", "Son kullanılan", "phones: a list heading; desktop's is the sort choice, like the phones' home_sort_used"),
    "open": ("Aç", "Açık ağ", "phones: the verb; desktop's \"Open\" is the Wi-Fi security type"),
    "import_open": ("Aç", "Açık ağ", "phones: the verb; desktop's \"Open\" is the Wi-Fi security type"),
    "settings_sum_section_locked": ("Korumalı bölüm kilitli", "Korumalı bölüm kilitlendi", "phones: the state (desktop's is \"Protected section is locked\"); desktop's text is the lock toast"),
    "tools_section_locked_title": ("Korumalı bölüm kilitli", "Korumalı bölüm kilitlendi", "phones: the state (desktop's is \"Protected section is locked\"); desktop's text is the lock toast"),
}


def normal(text: str) -> str:
    """The text as compared: placeholders as one token, quotes straightened, spaces collapsed."""
    text = PLACEHOLDER.sub("{}", text)
    text = text.replace("’", "'").replace("‘", "'").replace("“", '"').replace("”", '"')
    return " ".join(text.split())


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--all", action="store_true", help="also list the texts both translate alike")
    args = parser.parse_args()
    # Turkish letters, whatever the console's code page.
    sys.stdout.reconfigure(encoding="utf-8")

    rust = read_rust()
    by_english = {}
    for english, (turkish, path) in rust.items():
        by_english.setdefault(normal(english), []).append((english, turkish, path))
    english_ids = read_android("values")
    turkish_ids = read_android("values-tr")

    differ, agree, allowed, missing = [], 0, 0, []
    for key, (english, english_file) in sorted(english_ids.items()):
        matches = by_english.get(normal(english))
        if not matches:
            continue
        phone = turkish_ids.get(key)
        if phone is None:
            missing.append((key, english))
            continue
        for _, desktop_turkish, rust_file in matches:
            if normal(desktop_turkish) == normal(phone[0]):
                agree += 1
                if args.all:
                    print(f"= {key}: {english!r} -> {phone[0]!r}")
            elif ALLOWED.get(key, (None, None))[:2] == (phone[0], desktop_turkish):
                allowed += 1
                if args.all:
                    print(f"~ {key}: {phone[0]!r} / {desktop_turkish!r} ({ALLOWED[key][2]})")
            else:
                differ.append((key, english, phone, desktop_turkish, rust_file))

    for key, english, (phone_turkish, phone_file), desktop_turkish, rust_file in differ:
        print(f"{key}  ({phone_file} / {rust_file})")
        print(f"  en:      {english!r}")
        print(f"  phones:  {phone_turkish!r}")
        print(f"  desktop: {desktop_turkish!r}")
        print()
    for key, english in missing:
        print(f"{key}: no Turkish on the phones for {english!r} (the desktop has one)")
    print(f"{len(differ) + agree + allowed} texts in both catalogs: {agree} alike, {allowed} allowed to differ, {len(differ)} different, {len(missing)} untranslated on the phones.")
    return 1 if differ else 0


if __name__ == "__main__":
    sys.exit(main())
