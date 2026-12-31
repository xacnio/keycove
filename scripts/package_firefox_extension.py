#!/usr/bin/env python3
# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
"""Builds the Firefox Add-ons (AMO) upload, `target/dist/keycove-firefox-<version>.zip`.

Same source as the Chrome build (`extension/`); only the manifest differs: an event page instead
of a service worker, the Gecko ID from `extension/gecko-id.txt` (the desktop app's native host
names it too), and no Chrome-only fields (`key`, `minimum_chrome_version`, `use_dynamic_url`,
the `favicon` permission). `--unpacked` also writes the tree to `target/dist/keycove-firefox/` for
about:debugging > This Firefox > Load Temporary Add-on.
"""

import argparse
import json
import re
import shutil
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXTENSION = ROOT / "extension"
SKIPPED = {"id.txt", "gecko-id.txt", "key.pem", "manifest.json", ".DS_Store", "Thumbs.db"}
# storage.session, scripting and host access granted at install all predate it;
# data_collection_permissions needs 140; AMO checks it against Android, which has it from 142.
MIN_FIREFOX = "142.0"


def firefox_manifest() -> dict:
    manifest = json.loads((EXTENSION / "manifest.json").read_text(encoding="utf-8"))
    gecko_id = (EXTENSION / "gecko-id.txt").read_text(encoding="utf-8").strip()
    if not re.fullmatch(r"\d+(\.\d+){0,3}", manifest["version"]):
        sys.exit(f"invalid version {manifest['version']}")
    for field in ("key", "minimum_chrome_version"):
        manifest.pop(field, None)
    manifest["permissions"] = [p for p in manifest["permissions"] if p != "favicon"]
    # Firefox's own addresses for extension files already are random.
    for entry in manifest["web_accessible_resources"]:
        entry.pop("use_dynamic_url", None)
    background = manifest.pop("background")
    manifest["background"] = {"scripts": [background["service_worker"]], "type": background.get("type", "classic")}
    manifest["browser_specific_settings"] = {
        "gecko": {
            "id": gecko_id,
            "strict_min_version": MIN_FIREFOX,
            # Nothing leaves the computer: the extension only talks to the local app.
            "data_collection_permissions": {"required": ["none"]},
        },
        # No gecko_android: Android Firefox has no native messaging, and the key makes AMO list the
        # add-on for Android with no way to untick it.
    }
    return manifest


def sources() -> list[Path]:
    return sorted(
        path
        for path in EXTENSION.rglob("*")
        if path.is_file() and path.name not in SKIPPED and path.suffix != ".pem"
    )


def package(unpacked: bool) -> Path:
    manifest = firefox_manifest()
    manifest_text = json.dumps(manifest, ensure_ascii=False, indent=2) + "\n"
    license_file = ROOT / "LICENSES" / "PolyForm-Strict-1.0.0.md"
    dist = ROOT / "target" / "dist"
    out = dist / f"keycove-firefox-{manifest['version']}.zip"
    dist.mkdir(parents=True, exist_ok=True)
    files = sources()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("manifest.json", manifest_text)
        for path in files:
            archive.write(path, path.relative_to(EXTENSION).as_posix())
        # The extension is source-available under PolyForm Strict (LICENSE.md).
        archive.write(license_file, "LICENSE.md")
    print(f"{out.relative_to(ROOT)} ({len(files) + 2} files, ID {manifest['browser_specific_settings']['gecko']['id']})")
    if unpacked:
        tree = dist / "keycove-firefox"
        shutil.rmtree(tree, ignore_errors=True)
        for path in files:
            target = tree / path.relative_to(EXTENSION)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(path, target)
        (tree / "manifest.json").write_text(manifest_text, encoding="utf-8", newline="\n")
        print(f"{tree.relative_to(ROOT)}/ (load its manifest.json in about:debugging)")
    return out


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--unpacked", action="store_true", help="also write an unpacked copy")
    package(parser.parse_args().unpacked)


if __name__ == "__main__":
    main()
