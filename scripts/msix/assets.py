#!/usr/bin/env python3
# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
"""Draws scripts/msix/Assets from design/app-icons/violet.svg (needs playwright with chromium)."""

import base64
from pathlib import Path

from playwright.sync_api import sync_playwright

here = Path(__file__).resolve().parent
svg = base64.b64encode((here.parents[1] / "design/app-icons/violet.svg").read_bytes()).decode()

# name: (width, height, the icon's share of the height)
TILES = {
    "Square44x44Logo": (44, 44, 1.0),
    "Square71x71Logo": (71, 71, 0.7),
    "Square150x150Logo": (150, 150, 0.6),
    "Square310x310Logo": (310, 310, 0.5),
    "Wide310x150Logo": (310, 150, 0.6),
    "StoreLogo": (50, 50, 1.0),
}
jobs = []
for name, (width, height, share) in TILES.items():
    for scale in (100, 125, 150, 200, 400):
        size = (int(width * scale / 100 + 0.5), int(height * scale / 100 + 0.5))
        jobs.append((f"{name}.scale-{scale}.png", *size, share))
for side in (16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256):
    for form in ("", "_altform-unplated", "_altform-lightunplated"):
        jobs.append((f"Square44x44Logo.targetsize-{side}{form}.png", side, side, 1.0))

out = here / "Assets"
out.mkdir(exist_ok=True)
with sync_playwright() as p:
    browser = p.chromium.launch()
    page = browser.new_page()
    for file, width, height, share in jobs:
        icon = round(height * share)
        page.set_viewport_size({"width": width, "height": height})
        page.set_content(
            "<style>html,body{margin:0;background:transparent}img{position:absolute;"
            f"left:{(width - icon) // 2}px;top:{(height - icon) // 2}px;width:{icon}px;height:{icon}px}}</style>"
            f'<img src="data:image/svg+xml;base64,{svg}">'
        )
        page.wait_for_function("document.images[0].complete")
        page.screenshot(path=out / file, omit_background=True)
    browser.close()
print(len(jobs), "images")
