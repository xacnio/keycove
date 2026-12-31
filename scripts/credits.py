#!/usr/bin/env python3
# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
"""Writes apps/desktop/assets/credits.json: every Rust package the desktop app and the browser host are built from,
with its license and a link, for Settings > About > Credits.

    python scripts/credits.py            rewrite the file
    python scripts/credits.py --check    exit 1 if the file is out of date (for CI)

The list is every package reachable from `keycove` and `keycove-host` through normal dependencies, for all
platforms (the Windows, macOS and Linux builds share one list). Keycove's own crates are left out. The curated
part of the page (fonts, card data, the interface toolkit) is written by hand in the app, not here.
"""
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "apps/desktop/assets/credits.json"
ROOTS = ("keycove", "keycove-host")


def metadata():
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked"], cwd=ROOT, capture_output=True, check=True, text=True, encoding="utf-8"
    )
    return json.loads(out.stdout)


def link(package):
    url = package.get("repository") or package.get("homepage") or f"https://crates.io/crates/{package['name']}"
    url = url.strip().rstrip("/")
    # A few old crates still name http://github.com; the site answers on https only.
    if url.startswith("http://github.com") or url.startswith("http://gitlab.com"):
        url = "https://" + url[len("http://"):]
    return url[:-4] if url.endswith(".git") else url


def build():
    data = metadata()
    packages = {p["id"]: p for p in data["packages"]}
    nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
    members = set(data["workspace_members"])
    roots = [p["id"] for p in data["packages"] if p["name"] in ROOTS and p["id"] in members]
    seen, stack = set(), list(roots)
    while stack:
        current = stack.pop()
        if current in seen:
            continue
        seen.add(current)
        for dep in nodes[current]["deps"]:
            # `kind` is null for a normal dependency ("build" and "dev" are not shipped).
            if any(kind["kind"] is None for kind in dep["dep_kinds"]):
                stack.append(dep["pkg"])
    byname = {}
    missing = []
    def version_key(package):
        return [int(x) if x.isdigit() else 0 for x in package["version"].replace("-", ".").split(".")]

    # Oldest first, so a crate's newest version decides the license and link.
    for package_id in sorted(seen, key=lambda i: (packages[i]["name"], version_key(packages[i]))):
        package = packages[package_id]
        # The workspace's own crates are Keycove itself; the vendored gpui is a third party.
        if package_id in members:
            continue
        license_ = package.get("license")
        if not license_:
            license_ = "See the project"
            missing.append(package["name"])
        entry = byname.setdefault(package["name"], {"name": package["name"], "versions": []})
        entry["license"], entry["url"] = license_, link(package)
        entry["versions"].append(package["version"])
    items = sorted(byname.values(), key=lambda e: e["name"].lower())
    for entry in items:
        entry["versions"] = sorted(set(entry["versions"]), key=lambda v: [int(x) if x.isdigit() else 0 for x in v.replace("-", ".").split(".")])
    return items, missing


def main():
    items, missing = build()
    text = json.dumps(
        {"_comment": "Written by scripts/credits.py. Do not edit by hand.", "packages": items}, ensure_ascii=False, indent=1
    ) + "\n"
    if "--check" in sys.argv:
        if not OUT.exists() or OUT.read_text(encoding="utf-8") != text:
            sys.exit("apps/desktop/assets/credits.json is out of date: run scripts/credits.py")
        return
    OUT.write_text(text, encoding="utf-8", newline="\n")
    print(f"{len(items)} packages -> {OUT.relative_to(ROOT)}")
    if missing:
        print("no license field:", ", ".join(sorted(missing)))


if __name__ == "__main__":
    main()
