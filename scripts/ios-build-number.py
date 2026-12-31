#!/usr/bin/env python3
# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
"""Prints the build number for a build made on this machine, so that it sorts right next to Xcode Cloud's.

Xcode Cloud numbers its builds with a counter (..0005, ..0006). App Store Connect compares build numbers
part by part, so a local build is numbered after the newest one that exists, with a dotted suffix:

    newest build 202612190005    -> 202612190005.1   (above ..0005, below Xcode Cloud's next ..0006)
    newest build 202612190005.1  -> 202612190005.2
    newest build 202612190006    -> 202612190006.1

The two never produce the same number, and neither one ever sorts below a build that came before it.

    ios-build-number.py [--version 1.0]            asks App Store Connect (needs the API key below)
    ios-build-number.py --builds 5 6 6.1           uses these numbers instead (to try the rule out)

The key stays on this machine and is never printed:
    KEYCOVE_ASC_KEY_ID, KEYCOVE_ASC_ISSUER_ID, KEYCOVE_ASC_KEY_PATH   (the .p8 file)
    KEYCOVE_ASC_APP_ID      default 6848908166 (Keycove)
Only the Python standard library and the `openssl` command are used.
"""
import argparse
import base64
import json
import os
import subprocess
import sys
import time
import urllib.parse
import urllib.request

APP_ID = "6848908166"


def parse(number):
    return tuple(int(part) for part in str(number).split("."))


def next_number(existing):
    """The number for a local build, given every build number App Store Connect already has."""
    seen = [parse(n) for n in existing if str(n).strip()]
    if not seen:
        return "1"
    base = max(s[0] for s in seen)
    suffixes = [s[1] for s in seen if s[0] == base and len(s) > 1]
    return f"{base}.{max(suffixes, default=0) + 1}"


def b64(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def der_to_raw(der):
    """An ECDSA signature from openssl (DER) as the 64 raw bytes a JWT wants."""
    pos = 2 + (der[1] & 0x7F if der[1] & 0x80 else 0)
    out = b""
    for _ in range(2):
        length = der[pos + 1]
        value = der[pos + 2 : pos + 2 + length].lstrip(b"\x00")
        out += value.rjust(32, b"\x00")
        pos += 2 + length
    return out


def token(key_id, issuer, key_path):
    header = b64(json.dumps({"alg": "ES256", "kid": key_id, "typ": "JWT"}).encode())
    claims = b64(json.dumps({"iss": issuer, "iat": int(time.time()), "exp": int(time.time()) + 600, "aud": "appstoreconnect-v1"}).encode())
    signing = f"{header}.{claims}".encode()
    der = subprocess.run(["openssl", "dgst", "-sha256", "-sign", key_path], input=signing, capture_output=True, check=True).stdout
    return f"{header}.{claims}.{b64(der_to_raw(der))}"


def from_store(version):
    try:
        key_id, issuer, key_path = (os.environ[k] for k in ("KEYCOVE_ASC_KEY_ID", "KEYCOVE_ASC_ISSUER_ID", "KEYCOVE_ASC_KEY_PATH"))
    except KeyError as missing:
        sys.exit(f"set {missing.args[0]} (see the top of this file)")
    app = os.environ.get("KEYCOVE_ASC_APP_ID", APP_ID)
    jwt = token(key_id, issuer, os.path.expanduser(key_path))
    query = {"filter[app]": app, "fields[builds]": "version", "limit": "200"}
    if version:
        query["filter[preReleaseVersion.version]"] = version
    url = "https://api.appstoreconnect.apple.com/v1/builds?" + urllib.parse.urlencode(query)
    numbers = []
    while url:
        request = urllib.request.Request(url, headers={"Authorization": f"Bearer {jwt}"})
        with urllib.request.urlopen(request, timeout=30) as reply:
            page = json.load(reply)
        numbers += [item["attributes"]["version"] for item in page["data"]]
        url = page.get("links", {}).get("next")
    return numbers


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--version", default="1.0", help="the app version (the build numbers are per version)")
    ap.add_argument("--builds", nargs="*", help="build numbers to use instead of asking App Store Connect")
    args = ap.parse_args()
    print(next_number(args.builds if args.builds is not None else from_store(args.version)))


if __name__ == "__main__":
    main()
