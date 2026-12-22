#!/usr/bin/env python3
# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
"""Writes the update manifest and the notes of one platform's release, for .github/workflows/release.yml.

    release-manifest.py <desktop|android|extension|ios> <version> <tag> <files-dir> <notes-out>

<files-dir>/<platform>-update.json (desktop and android; the Chrome Web Store updates the extension)
lists the files the apps update from, with their size, SHA-256 and, for the desktop, Ed25519 signatures made with KEYCOVE_UPDATE_KEY (the base64 of the 32-byte private
key; the app holds the public half): "release_signature" covers the version, the file's kind, size and
hash (statement() here and in apps/desktop/src/update.rs), so an old release can't pass for a new one;
"signature" covers the bytes only, for desktop 1.1.0 and older. The site's build (scripts/pages-build.mjs) adds the notes and
serves it as https://keycove.xacnio.dev/updates/<platform>.json once the release is published.

The files are renamed with the version (Keycove-1.2.0-windows-x64-setup.exe) before they are listed.

<notes-out> is the release's body: the notes, between markers the site reads, then the downloads.
The notes are the platform's feat/fix/perf commits since its previous tag; edit them in the draft.
"""

import base64
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

REPO = os.environ.get("GITHUB_REPOSITORY", "xacnio/keycove")

# Where each platform's code lives, for its notes.
PATHS = {
    "desktop": ["apps", "crates", "vendor", ":(exclude)crates/keycove-mobile"],
    "android": ["android", "crates"],
    "extension": ["extension"],
    "ios": ["ios", "crates", "scripts/ios-rust.sh"],
}
NAMES = {
    "desktop": "Keycove for desktop",
    "android": "Keycove for Android",
    "extension": "the Keycove browser extension",
    "ios": "Keycove for iPhone and iPad",
}
# The App Store page, once the app is there; until then iOS releases say it's coming.
APP_STORE = ""

# Update keys the desktop app asks for: <os>-<arch>-<kind>.
DESKTOP_FILES = [
    (r"Keycove-windows-x64-setup\.exe", "windows-x86_64-setup", "Windows (x64) setup"),
    (r"Keycove-windows-arm64-setup\.exe", "windows-aarch64-setup", "Windows (Arm) setup"),
    (r"Keycove-windows-x64\.zip", "windows-x86_64-zip", "Windows (x64) portable"),
    (r"Keycove-windows-arm64\.zip", "windows-aarch64-zip", "Windows (Arm) portable"),
    (r"keycove-linux-amd64\.deb", "linux-x86_64-deb", "Linux (x86_64) .deb"),
    (r"keycove-linux-arm64\.deb", "linux-aarch64-deb", "Linux (Arm) .deb"),
    (r"keycove-linux-x86_64\.rpm", "linux-x86_64-rpm", "Linux (x86_64) .rpm"),
    (r"keycove-linux-aarch64\.rpm", "linux-aarch64-rpm", "Linux (Arm) .rpm"),
    (r"keycove-linux-x86_64\.tar\.gz", "linux-x86_64-tar", "Linux (x86_64) archive"),
    (r"keycove-linux-aarch64\.tar\.gz", "linux-aarch64-tar", "Linux (Arm) archive"),
    (r"Keycove-macos-universal\.dmg", "macos-universal-dmg", "macOS"),
]
ANDROID_FILES = [
    (r"Keycove-android-arm64-v8a\.apk", "arm64-v8a", "Android (arm64-v8a: almost every phone)"),
    (r"Keycove-android-x86_64\.apk", "x86_64", "Android (x86_64: Chromebooks and emulators)"),
    (r"Keycove-wear-os\.apk", "wear", "Wear OS watch"),
]
EXTENSION_FILES = [(r"keycove-extension-.*\.zip", "zip", "Chrome, Edge, Brave (unpacked)")]

# The oldest systems each release runs on, under "Requirements" in its body (and in README.md's Download).
REQUIREMENTS = {
    "desktop": [
        "**Windows** 10 or 11, x64 or Arm64",
        "**macOS** 13 Ventura or later, Apple silicon or Intel",
        "**Linux** x86_64 or aarch64 with glibc 2.35 or later (Ubuntu 22.04, Debian 12, Fedora 36 and newer)"
        " and a Vulkan driver",
    ],
    "android": [
        "**Android** 8.0 or later on a 64-bit device; passkeys need Android 14",
        "**Wear OS** 3 or later",
    ],
    "extension": [
        "Chrome 116 or later, or another Chromium browser (Edge, Brave, Vivaldi, Arc)",
        "The Keycove desktop app, which the extension fills from",
        "The zip is for loading unpacked and doesn't update itself;"
        " the [Chrome Web Store](https://chromewebstore.google.com/detail/gipdfhcecibdpdohkjchbhdhjnpcdppn) does",
    ],
    "ios": [
        "**iOS and iPadOS** 15 or later; widgets need 16, passkeys 17",
        "**watchOS** 9 or later for the Apple Watch codes",
    ],
}


def versioned(name: str, version: str) -> str:
    """Keycove-windows-x64-setup.exe → Keycove-1.2.0-windows-x64-setup.exe, as the release names it.
    The site's build (scripts/pages-build.mjs) maps its unversioned links back the same way."""
    if version in name:
        return name
    product, rest = name.split("-", 1)
    return f"{product}-{version}-{rest}"


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for chunk in iter(lambda: file.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def signer():
    key = os.environ.get("KEYCOVE_UPDATE_KEY", "").strip()
    if not key:
        sys.exit("KEYCOVE_UPDATE_KEY is not set: the desktop updates must be signed.")
    seed = base64.b64decode(key, validate=True)
    if len(seed) != 32:
        sys.exit("KEYCOVE_UPDATE_KEY is not a 32-byte key.")
    # openssl rather than a PyPI package: nothing downloaded for this job sees the key. PKCS#8 for Ed25519.
    pem = base64.b64encode(bytes.fromhex("302e020100300506032b657004220420") + seed).decode()

    def sign(data: bytes) -> str:
        with tempfile.TemporaryDirectory() as folder:
            private, message = Path(folder, "key.pem"), Path(folder, "message")
            private.touch(mode=0o600)
            private.write_text(f"-----BEGIN PRIVATE KEY-----\n{pem}\n-----END PRIVATE KEY-----\n", encoding="ascii")
            message.write_bytes(data)
            command = ["openssl", "pkeyutl", "-sign", "-rawin", "-inkey", str(private), "-in", str(message)]
            signature = subprocess.run(command, capture_output=True, check=True).stdout
        if len(signature) != 64:
            sys.exit("openssl made no Ed25519 signature.")
        return base64.b64encode(signature).decode()

    return sign


def statement(version: str, key: str, entry: dict) -> bytes:
    return f"keycove-desktop-update-v1\n{version}\n{key}\n{entry['size']}\n{entry['sha256']}\n".encode()


def version_code(version: str) -> int:
    """android/version.properties' versionName as the app's versionCode (android/app/build.gradle.kts)."""
    major, minor, patch = (int(part) for part in version.split("."))
    return major * 1_000_000 + minor * 10_000 + patch * 100 + 90


def git(*args: str) -> str:
    return subprocess.run(["git", *args], capture_output=True, text=True, check=True).stdout.strip()


def notes(platform: str, tag: str) -> str:
    tags = [t for t in git("tag", "--list", f"{platform}-v*", "--sort=-v:refname").splitlines() if t != tag]
    if not tags:
        return f"The first release of {NAMES[platform]}."
    log = git("log", "--no-merges", "--pretty=format:%s", f"{tags[0]}..HEAD", "--", *PATHS[platform])
    lines = []
    for subject in log.splitlines():
        match = re.match(r"^(feat|fix|perf)(?:\(([^)]*)\))?!?:\s*(.+)$", subject)
        # Shared code (crates) carries other apps' commits: their scope keeps them out.
        if match and match.group(2) in PATHS and match.group(2) != platform:
            continue
        if match:
            text = match.group(3)
            lines.append(f"- {text[0].upper()}{text[1:]}")
    return "\n".join(dict.fromkeys(lines)) or "- Fixes and improvements."


def main() -> None:
    platform, version, tag, folder, notes_out = sys.argv[1:6]
    folder = Path(folder)
    if platform == "ios":
        Path(notes_out).write_text("\n".join(body(platform, tag, ios_download())) + "\n", encoding="utf-8")
        return
    table = {"desktop": DESKTOP_FILES, "android": ANDROID_FILES, "extension": EXTENSION_FILES}[platform]
    sign = signer() if platform == "desktop" else None

    files, rows = {}, []
    for path in sorted(folder.iterdir()):
        for pattern, key, label in table:
            if re.fullmatch(pattern, path.name):
                path = path.rename(path.with_name(versioned(path.name, version)))
                url = f"https://github.com/{REPO}/releases/download/{tag}/{path.name}"
                entry = {"name": path.name, "url": url, "size": path.stat().st_size, "sha256": sha256(path)}
                if sign:
                    entry["signature"] = sign(path.read_bytes())
                    entry["release_signature"] = sign(statement(version, key, entry))
                files[key] = entry
                rows.append((label, path.name, url))
    if not files:
        sys.exit(f"no {platform} files in {folder}")

    # The apps' update manifests; the extension has none, the Chrome Web Store updates it.
    manifest = {"version": version, "tag": tag}
    if platform == "desktop":
        manifest["platforms"] = files
    elif platform == "android":
        if "arm64-v8a" not in files:
            sys.exit("no arm64-v8a apk")
        manifest["versionCode"] = version_code(version)
        manifest["apks"] = {abi: files[abi] for abi in ("arm64-v8a", "x86_64") if abi in files}
        if "wear" in files:
            manifest["wear"] = files["wear"]
    if platform in ("desktop", "android"):
        (folder / f"{platform}-update.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")

    downloads = [
        "### Downloads",
        "",
        "| | File |",
        "|---|---|",
        *(f"| {label} | [{name}]({url}) |" for label, name, url in rows),
        "",
        "SHA-256 checksums are in `SHA256SUMS.txt`.",
    ]
    Path(notes_out).write_text("\n".join(body(platform, tag, downloads)) + "\n", encoding="utf-8")


def ios_download() -> list[str]:
    """iOS releases have no files: the App Store has the app."""
    if APP_STORE:
        return ["### Download", "", f"[Download on the App Store]({APP_STORE}), on iPhone, iPad and Apple Watch."]
    return ["### Download", "", "Coming soon to the App Store, for iPhone, iPad and Apple Watch."]


def body(platform: str, tag: str, downloads: list[str]) -> list[str]:
    """The release's body: the notes between the markers the site reads, the requirements, the downloads."""
    return [
        "### What's new",
        "",
        "<!-- notes -->",
        notes(platform, tag),
        "<!-- /notes -->",
        "",
        "### Requirements",
        "",
        *(f"- {line}" for line in REQUIREMENTS[platform]),
        "",
        *downloads,
    ]


if __name__ == "__main__":
    main()
