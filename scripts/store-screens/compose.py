# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
"""Store images: the raw app screenshots on background art, with English or Turkish captions.

    pip install playwright pillow && python -m playwright install chromium
    python scripts/store-screens/compose.py [folder ...]    only these folders of out/; all without one

Reads design/store/raw/<source>/<lang>/<screen>.png (made by desktop.py, android.py, ios.sh, ios-watch.sh) and
design/store/art/*.png, writes design/store/out/<store>/<lang>/<screen>.png at the store's size.
A source with no screenshots yet is skipped. Also writes the Google Play feature graphic and icon,
and the watch sets, for Wear OS and Apple Watch: plain screenshots (Play allows no frame, text or
transparency on them) and the watch on a phone-sized image; for Play also on a feature graphic.
"""

import os
import sys
import tempfile
from pathlib import Path

from PIL import Image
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

# On the App Store search image.
SEARCH = {
    "en": "Passwords,\n2FA codes\nand passkeys",
    "tr": "Parolalar,\n2FA kodları\nve passkey'ler",
}

# store folder: (raw source, width, height, layout, backgrounds)
TARGETS = {
    "app-store-iphone": ("ios-iphone", 1320, 2868, "phone", ["bg-phone.png", "bg-phone-2.png", "bg-phone-3.png"]),
    # The slot App Store Connect shows first: "iPhone with Dynamic Island (medium display)".
    "app-store-iphone-medium": ("ios-iphone", 1206, 2622, "phone", ["bg-phone.png", "bg-phone-2.png", "bg-phone-3.png"]),
    "app-store-ipad": ("ios-ipad", 2064, 2752, "tablet", ["bg-tablet.png"]),
    "google-play-phone": ("android", 1080, 1920, "phone", ["bg-phone.png", "bg-phone-2.png", "bg-phone-3.png"]),
    "microsoft-store": ("windows", 1920, 1080, "window", ["bg-landscape.png"]),
    "mac-app-store": ("macos", 2880, 1800, "window", ["bg-landscape.png"]),
}

# The watch's image among the phone screenshots, by raw source.
WATCH = {
    "wear": {
        "en": ("2FA codes\non your wrist", "On Wear OS, even with your phone locked."),
        "tr": ("2FA kodlarınız\nbileğinizde", "Wear OS saatinizde, telefonunuz kilitliyken bile."),
    },
    "ios-watch": {
        "en": ("2FA codes\non your wrist", "On Apple Watch, even with your iPhone locked."),
        "tr": ("2FA kodlarınız\nbileğinizde", "Apple Watch'ta, iPhone'unuz kilitliyken bile."),
    },
}

# Watch source: (folder for its plain screenshots, phone folders of TARGETS that also get its image)
WATCH_TARGETS = {
    "wear": ("google-play-wear", ["google-play-phone"]),
    "ios-watch": ("app-store-watch", ["app-store-iphone", "app-store-iphone-medium"]),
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


def island(source: str) -> str:
    """The Dynamic Island: simulator screenshots leave its place empty. 126 x 37 pt, 14 pt down, on a 440 pt screen."""
    if source != "ios-iphone":
        return ""
    return ('<div style="position:absolute;left:35.7%;width:28.6%;top:0;padding-top:3.2%">'
            '<div style="background:#000;border-radius:999px;aspect-ratio:126/37"></div></div>')


def screen_html(source: str, layout: str, width: int, height: int, background: Path, shot: Path, title: str, line: str) -> str:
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
    html += f'<div class="shot" style="{style}"><img src="{url(shot)}">{island(source)}</div></body></html>'
    return html


def feature_html(lang: str) -> str:
    html = head(1024, 500) + f'<div class="bg" style="background-image:url(\'{url(ART / "feature-bg.png")}\')"></div>'
    tagline = TAGLINE[lang]
    html += f"""<div style="position:absolute;left:64px;top:0;bottom:0;display:flex;flex-direction:column;justify-content:center">
<div style="display:flex;align-items:center;gap:22px"><div style="width:96px;height:96px">{LOGO}</div>
<div style="font-size:64px;font-weight:600;letter-spacing:-0.02em">Keycove</div></div>
<p style="margin:26px 0 0;font-size:27px;color:#cfcbe6;white-space:pre-line">{tagline}</p></div></body></html>"""
    return html


def watch(shot: Path, size: int, style: str) -> str:
    """A plain watch with the screenshot as its screen: round, `size` px across, for a square one, else a
    rounded rectangle, `size` px wide."""
    with Image.open(shot) as image:
        shape = image.height / image.width
    outer, middle, inner = ("50%",) * 3 if shape == 1 else (f"{size * part:.0f}px" for part in (.27, .25, .21))
    height = size * (.88 * shape + .12)
    edge = size * .06
    strap = "position:absolute;left:19%;width:62%;height:62%;background:linear-gradient(90deg,#0e0e15,#262534 22%,#2b2a3a 50%,#262534 78%,#0e0e15)"
    return f"""<div style="position:absolute;width:{size}px;height:{height:.0f}px;{style}">
<div style="{strap};bottom:78%;-webkit-mask-image:linear-gradient(transparent,#000 70%)"></div><div style="{strap};top:78%;height:120%"></div>
<div style="position:absolute;left:97.5%;top:43%;width:5%;height:14%;border-radius:0 30% 30% 0;background:linear-gradient(#5b5870,#2a2937 45%,#15141d)"></div>
<div style="position:absolute;inset:0;border-radius:{outer};background:linear-gradient(145deg,#6d6a86,#2a2937 38%,#15141d 70%,#3d3b50);box-shadow:0 {size * .05:.0f}px {size * .16:.0f}px rgba(0,0,0,.7)"></div>
<div style="position:absolute;inset:{size * .022:.0f}px;border-radius:{middle};background:#000"></div>
<div style="position:absolute;inset:{edge:.0f}px;border-radius:{inner};overflow:hidden;background:#000"><img src="{url(shot)}" style="display:block;width:100%"></div></div>"""


def watch_screen_html(source: str, lang: str, width: int, height: int) -> str:
    title, line = WATCH[source][lang]
    size = width * 0.082
    html = head(width, height) + f'<div class="bg" style="background-image:url(\'{url(ART / "bg-phone-2.png")}\')"></div>'
    html += watch(RAW / source / lang / "02-code.png", round(width * 0.74), f"left:{width * 0.13:.0f}px;top:{height * 0.42:.0f}px")
    html += f'<div class="caption" style="top:{height * 0.055:.0f}px"><h1 style="font-size:{size:.0f}px">{title}</h1>'
    html += f'<p style="font-size:{size * 0.44:.0f}px;margin-top:{size * 0.34:.0f}px;max-width:{width * 0.84:.0f}px">{line}</p></div></body></html>'
    return html


def watch_feature_html(lang: str) -> str:
    return feature_html(lang).replace("</body>", watch(RAW / "wear" / lang / "02-code.png", 350, "left:610px;top:75px") + "</body>")


# Apple's optional creative assets: (width, height, safe area width, height). The App Store crops the
# rest per device, so logo and words stay inside the safe area.
CREATIVES = {"header": (3840, 1646, 1646, 661), "search": (3840, 2560, 2168, 1030),
             # One image for both places ("Use header asset in search results").
             "universal": (5244, 2950, 1402, 962)}


def device(shot: Path, style: str, width: int) -> str:
    return (f'<div style="position:absolute;width:{width}px;border-radius:{width * 0.13:.0f}px;overflow:hidden;'
            f'border:{width * 0.024:.0f}px solid #15141d;box-shadow:0 0 0 3px rgba(255,255,255,.14),0 60px 180px rgba(0,0,0,.75);{style}">'
            f'<img src="{url(shot)}" style="display:block;width:100%">{island("ios-iphone")}</div>')


def creative_html(kind: str, lang: str) -> str:
    width, height, safe_width, safe_height = CREATIVES[kind]
    shots = RAW / "ios-iphone" / lang
    html = head(width, height) + f'<div class="bg" style="background-image:url(\'{url(ART / "bg-landscape.png")}\')"></div>'
    safe = (f'<div style="position:absolute;left:{(width - safe_width) // 2}px;top:{(height - safe_height) // 2}px;'
            f'width:{safe_width}px;height:{safe_height}px;display:flex;flex-direction:column;justify-content:center;')
    if kind == "universal":
        html += device(shots / "04-codes.png", "left:640px;top:760px;transform:rotate(-8deg)", 960)
        html += device(shots / "01-vault.png", "right:640px;top:760px;transform:rotate(8deg)", 960)
        html += safe + f'align-items:center;text-align:center"><div style="width:360px;height:360px">{LOGO}</div>'
        html += f'<h1 style="font-size:176px;margin-top:72px">{CAPTIONS[lang]["07-lock"][0]}</h1></div>'
    elif kind == "header":
        html += device(shots / "04-codes.png", "left:190px;top:270px;transform:rotate(-8deg)", 720)
        html += device(shots / "01-vault.png", "right:190px;top:270px;transform:rotate(8deg)", 720)
        html += safe + f'align-items:center;text-align:center"><div style="width:250px;height:250px">{LOGO}</div>'
        html += f'<h1 style="font-size:150px;margin-top:56px">{CAPTIONS[lang]["07-lock"][0]}</h1></div>'
    else:
        html += device(shots / "01-vault.png", "left:2130px;top:420px", 860)
        html += safe + f'align-items:flex-start"><div style="width:230px;height:230px">{LOGO}</div>'
        html += f'<h1 style="font-size:150px;margin-top:64px">{SEARCH[lang]}</h1></div>'
    return html + "</body></html>"


def icon_html() -> str:
    # Google Play wants a full square; it rounds the corners itself.
    square = LOGO.replace('rx="112"', 'rx="0"').replace('stroke-width="6"', 'stroke-width="0"')
    return head(512, 512) + f'<div style="width:512px;height:512px">{square}</div></body></html>'


def render(page, html: str, out: Path, width: int, height: int, transparent: bool = False) -> None:
    out.parent.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.gettempdir()) / f"keycove-store-compose-{os.getpid()}.html"
    work.write_text(html, encoding="utf-8")
    page.set_viewport_size({"width": width, "height": height})
    page.goto(work.as_uri())
    page.evaluate("document.fonts.ready")
    page.wait_for_load_state("networkidle")
    page.screenshot(path=str(out), omit_background=transparent)


def main() -> None:
    made = 0
    only = sys.argv[1:]
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(args=["--allow-file-access-from-files"])
        page = browser.new_page(device_scale_factor=1)
        for store, (source, width, height, layout, backgrounds) in TARGETS.items():
            if only and store not in only:
                continue
            for lang in LANGS:
                shots = [shot for shot in sorted((RAW / source / lang).glob("*.png")) if shot.stem in CAPTIONS[lang]]
                for stale in (OUT / store / lang).glob("*.png"):
                    stale.unlink()
                for index, shot in enumerate(shots):
                    title, line = CAPTIONS[lang][shot.stem]
                    background = ART / backgrounds[index % len(backgrounds)]
                    # Numbered in upload order: the desktop has no 02-item, so its 03 becomes 02.
                    out = OUT / store / lang / f"{index + 1:02d}{shot.stem[2:]}.png"
                    render(page, screen_html(source, layout, width, height, background, shot, title, line), out, width, height)
                    made += 1
            if not any(any((RAW / source / lang).glob("*.png")) for lang in LANGS):
                print(f"{store}: no screenshots in {RAW / source} yet, skipped")
        if not only or "google-play" in only:
            for lang in LANGS:
                render(page, feature_html(lang), OUT / "google-play" / lang / "feature-graphic.png", 1024, 500)
            render(page, icon_html(), OUT / "google-play" / "icon-512.png", 512, 512)
        for source, (plain, phones) in WATCH_TARGETS.items():
            if only and not {plain, *phones} & set(only):
                continue
            for lang in LANGS:
                shots = sorted((RAW / source / lang).glob("*.png"))
                for shot in shots:
                    out = OUT / plain / lang / shot.name
                    out.parent.mkdir(parents=True, exist_ok=True)
                    Image.open(shot).convert("RGB").save(out)
                    made += 1
                if not (RAW / source / lang / "02-code.png").exists():
                    continue
                for phone in phones:
                    _, width, height, *_ = TARGETS[phone]
                    render(page, watch_screen_html(source, lang, width, height), OUT / phone / lang / "08-watch.png", width, height)
                    made += 1
            if not any((RAW / source).glob("*/*.png")):
                print(f"{plain}: no screenshots in {RAW / source} yet, skipped")
        if not only or {"google-play", "google-play-wear"} & set(only):
            for lang in LANGS:
                if (RAW / "wear" / lang / "02-code.png").exists():
                    render(page, watch_feature_html(lang), OUT / "google-play" / lang / "feature-graphic-watch.png", 1024, 500)
        if not only or "app-store-creative" in only:
            for lang in LANGS:
                if not (RAW / "ios-iphone" / lang / "01-vault.png").exists():
                    continue
                for kind, (width, height, *_) in CREATIVES.items():
                    render(page, creative_html(kind, lang), OUT / "app-store-creative" / lang / f"{kind}.png", width, height)
        browser.close()
    print(f"{made} screenshots and the graphics in {OUT}")


if __name__ == "__main__":
    sys.exit(main())
