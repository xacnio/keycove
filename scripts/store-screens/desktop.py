# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
"""Store screenshots of the desktop app (Windows and macOS), with the sample vault.

Needs a debug build (the demo mode only exists there):

    cargo build -p keycove
    python scripts/store-screens/desktop.py              # en and tr, every screen

Each screen starts its own keycove process with a throwaway data folder (KEYCOVE_DATA_DIR), so no
real vault, setting or keychain item is touched. Output: design/store/raw/<windows|macos>/<lang>/<screen>.png

Windows: the window opens off screen and is never focused; PrintWindow copies only that window.
macOS: the window opens on screen (macOS keeps windows on screen); `screencapture -l` copies only
that window, without its shadow. Grant the terminal Screen Recording permission once.
Needs Pillow on Windows (pip install pillow).
"""

import argparse
import os
import platform
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
# Screen id -> the demo page (KEYCOVE_DEMO) that shows it. The desktop shows the list and the
# selected item side by side, so 01-vault is also the item screen (GitHub, with its 2FA code).
SCREENS = {
    "01-vault": "item",
    "03-generator": "generator",
    "04-codes": "otp",
    "05-check": "audit",
    "06-cards": "card",
    "07-lock": "lock",
}
IS_MAC = platform.system() == "Darwin"


def binary() -> Path:
    name = "keycove.exe" if os.name == "nt" else "keycove"
    path = ROOT / "target" / "debug" / name
    if not path.exists():
        sys.exit(f"{path} is missing: run `cargo build -p keycove` first")
    return path


# --- Windows -------------------------------------------------------------------------------------

def windows_capture(pid: int, out: Path, timeout: float) -> bool:
    import ctypes
    from ctypes import wintypes
    from PIL import Image

    user32, gdi32 = ctypes.windll.user32, ctypes.windll.gdi32
    user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))  # per-monitor v2: real pixels

    def find() -> int:
        found = []

        @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        def each(hwnd, _):
            owner = wintypes.DWORD()
            user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
            if owner.value == pid and user32.IsWindowVisible(hwnd):
                title = ctypes.create_unicode_buffer(256)
                user32.GetWindowTextW(hwnd, title, 256)
                if title.value == "Keycove":
                    found.append(hwnd)
            return True

        user32.EnumWindows(each, 0)
        return found[0] if found else 0

    deadline = time.time() + timeout
    hwnd = 0
    while time.time() < deadline and not hwnd:
        hwnd = find()
        time.sleep(0.3)
    if not hwnd:
        return False
    time.sleep(4)  # first frames, fonts, icons and the list animation

    rect = wintypes.RECT()
    user32.GetClientRect(hwnd, ctypes.byref(rect))
    width, height = rect.right, rect.bottom
    window_dc = user32.GetDC(hwnd)
    memory_dc = gdi32.CreateCompatibleDC(window_dc)
    bitmap = gdi32.CreateCompatibleBitmap(window_dc, width, height)
    gdi32.SelectObject(memory_dc, bitmap)
    # PW_CLIENTONLY | PW_RENDERFULLCONTENT: the GPU-drawn client area, without the frame.
    ok = user32.PrintWindow(hwnd, memory_dc, 1 | 2)

    class Header(ctypes.Structure):
        _fields_ = [
            ("size", wintypes.DWORD), ("width", wintypes.LONG), ("height", wintypes.LONG),
            ("planes", wintypes.WORD), ("bits", wintypes.WORD), ("compression", wintypes.DWORD),
            ("image_size", wintypes.DWORD), ("x_ppm", wintypes.LONG), ("y_ppm", wintypes.LONG),
            ("used", wintypes.DWORD), ("important", wintypes.DWORD),
        ]

    header = Header(ctypes.sizeof(Header), width, -height, 1, 32, 0, 0, 0, 0, 0, 0)
    buffer = ctypes.create_string_buffer(width * height * 4)
    gdi32.GetDIBits(memory_dc, bitmap, 0, height, buffer, ctypes.byref(header), 0)
    gdi32.DeleteObject(bitmap)
    gdi32.DeleteDC(memory_dc)
    user32.ReleaseDC(hwnd, window_dc)
    if not ok:
        return False
    image = Image.frombuffer("RGBA", (width, height), buffer.raw, "raw", "BGRA", 0, 1).convert("RGB")
    image.save(out)
    return True


# --- macOS ---------------------------------------------------------------------------------------

MAC_WINDOW_ID = r"""
import CoreGraphics
let pid = Int32(CommandLine.arguments[1])!
let list = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as! [[String: Any]]
for window in list where (window[kCGWindowOwnerPID as String] as? Int32) == pid
    && (window[kCGWindowLayer as String] as? Int) == 0
    && (window[kCGWindowName as String] as? String) == "Keycove" {
    print(window[kCGWindowNumber as String] as! Int); break
}
"""


def mac_capture(pid: int, out: Path, timeout: float) -> bool:
    script = Path(tempfile.gettempdir()) / "keycove-window-id.swift"
    script.write_text(MAC_WINDOW_ID)
    deadline = time.time() + timeout
    window = ""
    while time.time() < deadline and not window:
        window = subprocess.run(["swift", str(script), str(pid)], capture_output=True, text=True).stdout.strip()
        time.sleep(0.5)
    if not window:
        return False
    time.sleep(4)
    return subprocess.run(["screencapture", "-x", "-o", "-l", window, str(out)]).returncode == 0


# --- Main ----------------------------------------------------------------------------------------

def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--langs", default="en,tr")
    parser.add_argument("--screens", default="all", help="comma-separated ids, e.g. 01-vault,03-generator")
    parser.add_argument("--size", default="1280x800", help="window size in logical pixels")
    parser.add_argument("--scale", default="1", help="text scale (KEYCOVE_SCALE)")
    args = parser.parse_args()

    exe = binary()
    screens = list(SCREENS) if args.screens == "all" else args.screens.split(",")
    target = "macos" if IS_MAC else "windows"
    failed = []
    for lang in args.langs.split(","):
        out_dir = ROOT / "design" / "store" / "raw" / target / lang
        out_dir.mkdir(parents=True, exist_ok=True)
        data = Path(tempfile.mkdtemp(prefix=f"keycove-store-{lang}-"))
        try:
            for screen in screens:
                env = dict(os.environ)
                env.update(
                    KEYCOVE_DATA_DIR=str(data),
                    KEYCOVE_DEMO=SCREENS[screen],
                    KEYCOVE_DEMO_SAMPLE=lang,
                    KEYCOVE_DEMO_SIZE=args.size,
                    KEYCOVE_SCALE=args.scale,
                )
                if not IS_MAC:
                    env["KEYCOVE_OFFSCREEN"] = "1"
                process = subprocess.Popen([str(exe)], env=env)
                out = out_dir / f"{screen}.png"
                try:
                    capture = mac_capture if IS_MAC else windows_capture
                    ok = capture(process.pid, out, timeout=60)
                finally:
                    process.kill()
                    process.wait()
                print(f"{lang} {screen}: {'ok' if ok else 'FAILED'}")
                if not ok:
                    failed.append(f"{lang}/{screen}")
        finally:
            shutil.rmtree(data, ignore_errors=True)
    if failed:
        sys.exit("failed: " + ", ".join(failed))


if __name__ == "__main__":
    main()
