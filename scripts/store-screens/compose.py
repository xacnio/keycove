# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
"""Store images: the raw app screenshots on the Codex backgrounds, with English or Turkish captions.

    pip install playwright pillow && python -m playwright install chromium
    python scripts/store-screens/compose.py

Reads design/store/raw/<source>/<lang>/<screen>.png (made by desktop.py, android.py, ios.sh) and
design/store/art/*.png, writes design/store/out/<store>/<lang>/<screen>.png at the store's size.
A source with no screenshots yet is skipped. Also writes the Google Play feature graphic and icon.
"""

import sys
import tempfile
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[2]
RAW = ROOT / "design" / "store" / "raw"
ART = ROOT / "design" / "store" / "art"
OUT = ROOT / "design" / "store" / "out"
FONTS = ROOT / "android" / "app" / "src" / "main" / "res" / "font"
LANGS = ["en", "tr"]

# Headline and one line under it, per screen.
CAPTIONS = {
    "en": {
        "01-vault": ("Every password,\none calm place", "Logins, cards, notes and 2FA codes, end-to-end encrypted."),
        "02-item": ("Sign in faster", "Copy a password or the live 2FA code in one tap."),
        "03-generator": ("Strong passwords,\nmade for you", "Pick the length and the characters. Keycove does the rest."),
        "04-codes": ("Your 2FA codes,\nbuilt in", "No separate authenticator app needed."),
        "05-check": ("Fix weak and\nreused passwords", "See what to change first. Your passwords never leave your device."),
        "06-cards": ("Cards at your\nfingertips", "Numbers, expiry dates and security codes, stored safely."),
        "07-lock": ("Only you hold\nthe key", "Your vault opens with your master password. Not even we can open it."),
    },
    "tr": {
        "01-vault": ("Tüm parolalarınız\ntek bir yerde", "Girişler, kartlar, notlar ve 2FA kodları uçtan uca şifreli."),
        "02-item": ("Daha hızlı giriş", "Parolayı ya da canlı 2FA kodunu tek dokunuşla kopyalayın."),
        "03-generator": ("Güçlü parolalar,\nsizin için", "Uzunluğu ve karakterleri seçin, gerisini Keycove halleder."),
        "04-codes": ("2FA kodlarınız\nda burada", "Ayrı bir doğrulayıcı uygulamaya gerek yok."),
        "05-check": ("Zayıf ve tekrarlanan\nparolaları düzeltin", "Önce neyi değiştireceğinizi görün. Parolalarınız cihazınızdan çıkmaz."),
        "06-cards": ("Kartlarınız\nhep yanınızda", "Numara, son kullanma tarihi ve güvenlik kodu güvenle saklanır."),
        "07-lock": ("Anahtar yalnızca\nsizde", "Kasanız ana parolanızla açılır. Biz bile açamayız."),
    },
}
TAGLINE = {
    "en": "Passwords and 2FA codes,\nend-to-end encrypted.",
    "tr": "Parolalar ve 2FA kodları,\nuçtan uca şifreli.",
}

# store folder: (raw source, width, height, layout, backgrounds)
TARGETS = {
    "app-store-iphone": ("ios-iphone", 1320, 2868, "phone", ["bg-phone.png", "bg-phone-2.png", "bg-phone-3.png"]),
    "app-store-ipad": ("ios-ipad", 2064, 2752, "tablet", ["bg-tablet.png"]),
    "google-play-phone": ("android", 1080, 1920, "phone", ["bg-phone.png", "bg-phone-2.png", "bg-phone-3.png"]),
    "microsoft-store": ("windows", 1920, 1080, "window", ["bg-landscape.png"]),
    "mac-app-store": ("macos", 2880, 1800, "window", ["bg-landscape.png"]),
}

LOGO = """<svg viewBox="0 0 512 512"><defs>
<clipPath id="tile"><rect width="512" height="512" rx="112"/></clipPath>
<linearGradient id="field" gradientUnits="userSpaceOnUse" x1="51" y1="52" x2="456" y2="490"><stop offset="0" stop-color="#20202D"/><stop offset="0.39" stop-color="#161621"/><stop offset="1" stop-color="#0D0D14"/></linearGradient>
<linearGradient id="current" gradientUnits="userSpaceOnUse" x1="10" y1="10" x2="54" y2="54"><stop offset="0" stop-color="#B4ACFF"/><stop offset="0.36" stop-color="#7262FF"/><stop offset="0.72" stop-color="#B462FF"/><stop offset="1" stop-color="#D7ACFF"/></linearGradient>
<linearGradient id="edge" gradientUnits="userSpaceOnUse" x1="23" y1="23" x2="485" y2="481"><stop offset="0" stop-color="#45405E"/><stop offset="0.54" stop-color="#282838"/><stop offset="1" stop-color="#1D1B29"/></linearGradient>
</defs><g clip-path="url(#tile)"><rect width="512" height="512" fill="url(#field)"/>
<rect x="3" y="3" width="506" height="506" rx="109" fill="none" stroke="url(#edge)" stroke-width="6"/>
<g transform="translate(32 32) scale(7)"><path d="M21 10H42V20H34L24 30V40H10V21Z M43 54H22V44H30L40 34V24H54V43Z" fill="url(#current)"/></g></g></svg>"""


def url(path: Path) -> str:
    return path.resolve().as_uri()


def head(width: int, height: int) -> str:
    return f"""<!DOCTYPE html><html><head><meta charset="utf-8"><style>
@font-face {{ font-family: Geist; font-weight: 400; src: url("{url(FONTS / 'geist_regular.ttf')}"); }}
@font-face {{ font-family: Geist; font-weight: 500; src: url("{url(FONTS / 'geist_medium.ttf')}"); }}
@font-face {{ font-family: Geist; font-weight: 600; src: url("{url(FONTS / 'geist_semibold.ttf')}"); }}
@font-face {{ font-family: Geist; font-weight: 700; src: url("{url(FONTS / 'geist_bold.ttf')}"); }}
* {{ margin: 0; box-sizing: border-box; }}
html, body {{ width: {width}px; height: {height}px; overflow: hidden; background: #0b0b10; }}
body {{ position: relative; font-family: Geist, sans-serif; color: #f2f1f7; }}
.bg {{ position: absolute; inset: 0; background-size: cover; background-position: center; }}
.caption {{ position: absolute; left: 0; right: 0; text-align: center; }}
h1 {{ font-weight: 700; letter-spacing: -0.02em; line-height: 1.08; white-space: pre-line; }}
p {{ color: #bdb9d6; font-weight: 400; line-height: 1.35; margin: 0 auto; }}
.shot {{ position: absolute; left: 50%; transform: translateX(-50%); overflow: hidden; }}
.shot img {{ display: block; width: 100%; }}
</style></head><body>"""


def screen_html(layout: str, width: int, height: int, background: Path, shot: Path, title: str, line: str) -> str:
    html = head(width, height) + f'<div class="bg" style="background-image:url(\'{url(background)}\')"></div>'
    if layout == "window":
        size, top, shot_width = height * 0.062, height * 0.07, 0.80
        caption = f'<h1 style="font-size:{size:.0f}px">{title.replace(chr(10), " ")}</h1>'
        caption += f'<p style="font-size:{size * 0.42:.0f}px;margin-top:{size * 0.32:.0f}px;max-width:{width * 0.6:.0f}px">{line}</p>'
        shot_top = height * 0.27
        style = (f"top:{shot_top:.0f}px;width:{width * shot_width:.0f}px;border-radius:{width * 0.008:.0f}px;"
                 "box-shadow:0 30px 120px rgba(0,0,0,.65),0 0 0 1px rgba(255,255,255,.10)")
    else:
        tablet = layout == "tablet"
        size = width * (0.062 if tablet else 0.082)
        top = height * (0.05 if tablet else 0.055)
        caption = f'<h1 style="font-size:{size:.0f}px">{title}</h1>'
        caption += f'<p style="font-size:{size * 0.44:.0f}px;margin-top:{size * 0.34:.0f}px;max-width:{width * 0.8:.0f}px">{line}</p>'
        shot_width = 0.80 if tablet else 0.76
        shot_top = height * (0.215 if tablet else 0.245)
        radius = width * shot_width * (0.045 if tablet else 0.11)
        bezel = width * (0.012 if tablet else 0.018)
        style = (f"top:{shot_top:.0f}px;width:{width * shot_width:.0f}px;border-radius:{radius:.0f}px;"
                 f"border:{bezel:.0f}px solid #15141d;box-shadow:0 0 0 2px rgba(255,255,255,.12),0 40px 140px rgba(0,0,0,.7)")
    html += f'<div class="caption" style="top:{top:.0f}px">{caption}</div>'
    html += f'<div class="shot" style="{style}"><img src="{url(shot)}"></div></body></html>'
    return html


def feature_html(lang: str) -> str:
    html = head(1024, 500) + f'<div class="bg" style="background-image:url(\'{url(ART / "feature-bg.png")}\')"></div>'
    tagline = TAGLINE[lang]
    html += f"""<div style="position:absolute;left:64px;top:0;bottom:0;display:flex;flex-direction:column;justify-content:center">
<div style="display:flex;align-items:center;gap:22px"><div style="width:96px;height:96px">{LOGO}</div>
<div style="font-size:64px;font-weight:600;letter-spacing:-0.02em">Keycove</div></div>
<p style="margin:26px 0 0;font-size:27px;color:#cfcbe6;white-space:pre-line">{tagline}</p></div></body></html>"""
    return html


def icon_html() -> str:
    # Google Play wants a full square; it rounds the corners itself.
    square = LOGO.replace('rx="112"', 'rx="0"').replace('stroke-width="6"', 'stroke-width="0"')
    return head(512, 512) + f'<div style="width:512px;height:512px">{square}</div></body></html>'


def render(page, html: str, out: Path, width: int, height: int, transparent: bool = False) -> None:
    out.parent.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.gettempdir()) / "keycove-store-compose.html"
    work.write_text(html, encoding="utf-8")
    page.set_viewport_size({"width": width, "height": height})
    page.goto(work.as_uri())
    page.evaluate("document.fonts.ready")
    page.wait_for_load_state("networkidle")
    page.screenshot(path=str(out), omit_background=transparent)


def main() -> None:
    made = 0
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(args=["--allow-file-access-from-files"])
        page = browser.new_page(device_scale_factor=1)
        for store, (source, width, height, layout, backgrounds) in TARGETS.items():
            for lang in LANGS:
                shots = [shot for shot in sorted((RAW / source / lang).glob("*.png")) if shot.stem in CAPTIONS[lang]]
                for stale in (OUT / store / lang).glob("*.png"):
                    stale.unlink()
                for index, shot in enumerate(shots):
                    title, line = CAPTIONS[lang][shot.stem]
                    background = ART / backgrounds[index % len(backgrounds)]
                    # Numbered in upload order: the desktop has no 02-item, so its 03 becomes 02.
                    out = OUT / store / lang / f"{index + 1:02d}{shot.stem[2:]}.png"
                    render(page, screen_html(layout, width, height, background, shot, title, line), out, width, height)
                    made += 1
            if not any(any((RAW / source / lang).glob("*.png")) for lang in LANGS):
                print(f"{store}: no screenshots in {RAW / source} yet, skipped")
        for lang in LANGS:
            render(page, feature_html(lang), OUT / "google-play" / lang / "feature-graphic.png", 1024, 500)
        render(page, icon_html(), OUT / "google-play" / "icon-512.png", 512, 512)
        browser.close()
    print(f"{made} screenshots, 2 feature graphics and the Play icon in {OUT}")


if __name__ == "__main__":
    sys.exit(main())
