#!/usr/bin/env python3
# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
"""Builds the Chrome Web Store upload, `target/dist/keycove-extension-<version>.zip`.

The store gives the item an ID from its own key, so the manifest's `key` is left out of the zip.
After the first upload, `--store-key` takes the item's public key (Developer Dashboard > Package >
View public key) and writes it into `extension/manifest.json` and `extension/id.txt`. Unpacked
builds and the desktop app's native host then use the store's ID. Rebuild the app afterwards.
"""

import argparse
import base64
import hashlib
import json
import re
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXTENSION = ROOT / "extension"
SKIPPED = {"id.txt", "gecko-id.txt", "key.pem", ".DS_Store", "Thumbs.db"}


def extension_id(public_key: str) -> str:
    digest = hashlib.sha256(base64.b64decode(public_key)).hexdigest()[:32]
    return "".join(chr(ord("a") + int(digit, 16)) for digit in digest)


def read_manifest() -> tuple[str, dict]:
    text = (EXTENSION / "manifest.json").read_text(encoding="utf-8")
    return text, json.loads(text)


def set_store_key(key: str) -> None:
    key = "".join(line.strip() for line in key.splitlines() if "PUBLIC KEY" not in line)
    new_id = extension_id(key)
    text, manifest = read_manifest()
    if "key" not in manifest:
        sys.exit("extension/manifest.json has no key field to replace")
    text = text.replace(json.dumps(manifest["key"]), json.dumps(key), 1)
    (EXTENSION / "manifest.json").write_text(text, encoding="utf-8", newline="\n")
    (EXTENSION / "id.txt").write_text(new_id, encoding="utf-8", newline="")
    print(f"extension ID is now {new_id}; rebuild Keycove and pair the browser again")


def package() -> Path:
    _, manifest = read_manifest()
    stated = (EXTENSION / "id.txt").read_text(encoding="utf-8").strip()
    if extension_id(manifest["key"]) != stated:
        sys.exit("extension/id.txt doesn't match the manifest key")
    version = manifest["version"]
    if not re.fullmatch(r"\d+(\.\d+){0,3}", version):
        sys.exit(f"invalid version {version}")
    upload = {k: v for k, v in manifest.items() if k != "key"}

    out = ROOT / "target" / "dist" / f"keycove-extension-{version}.zip"
    out.parent.mkdir(parents=True, exist_ok=True)
    files = sorted(
        path
        for path in EXTENSION.rglob("*")
        if path.is_file() and path.name not in SKIPPED and path.suffix != ".pem" and path.name != "manifest.json"
    )
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("manifest.json", json.dumps(upload, ensure_ascii=False, indent=2) + "\n")
        for path in files:
            archive.write(path, path.relative_to(EXTENSION).as_posix())
        # The extension is source-available under PolyForm Strict (LICENSE.md).
        archive.write(ROOT / "LICENSES" / "PolyForm-Strict-1.0.0.md", "LICENSE.md")
    print(f"{out.relative_to(ROOT)} ({len(files) + 2} files, ID {stated})")
    return out


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--store-key", metavar="KEY", help="the store item's public key, base64")
    args = parser.parse_args()
    if args.store_key:
        set_store_key(args.store_key)
    package()


if __name__ == "__main__":
    main()
