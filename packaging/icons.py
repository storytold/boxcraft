#!/usr/bin/env python3
"""Regenerate the packaged icons from assets/boxcraft-icon.png, the icon the app shows.

Writes assets/app-icon/hicolor/<size>/apps/ai.storyteller.boxcraft.png for the Linux packages and
assets/app-icon/boxcraft.ico for the Windows installer. The outputs are committed, so packaging
never needs Pillow. The macOS .icns is made at packaging time from assets/boxcraft-icon-macos.png.

    python3 packaging/icons.py   # needs Pillow
"""
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "app-icon"
source = Image.open(ROOT / "assets" / "boxcraft-icon.png").convert("RGBA")
for size in (16, 24, 32, 48, 64, 128, 256, 512):
    target = OUT / "hicolor" / f"{size}x{size}" / "apps" / "ai.storyteller.boxcraft.png"
    target.parent.mkdir(parents=True, exist_ok=True)
    source.resize((size, size), Image.LANCZOS).save(target, optimize=True)
source.save(OUT / "boxcraft.ico", sizes=[(s, s) for s in (16, 20, 24, 32, 40, 48, 64, 128, 256)])
