#!/usr/bin/env python3
"""Regenerate the packaged stable and nightly icons from the masters in assets/.

Writes assets/app-icon/hicolor/<size>/apps/ai.storyteller.boxcraft.png for the Linux packages and
assets/app-icon/boxcraft.ico for the Windows installer from assets/boxcraft-icon.png. Also writes
the nightly packaged icons (assets/app-icon/boxcraft-nightly.png, boxcraft-nightly.ico and
boxcraft-nightly.icns) from assets/boxcraft-icon-nightly.png and
assets/boxcraft-icon-nightly-macos.png, kept outside hicolor/ so stable Linux packages do not copy
them. The outputs are committed, so packaging never needs Pillow. The stable macOS .icns is made at
packaging time from assets/boxcraft-icon-macos.png.

    python3 packaging/icons.py   # needs Pillow
"""
import io
from pathlib import Path
import struct

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "app-icon"
ICO_SIZES = [(s, s) for s in (16, 20, 24, 32, 40, 48, 64, 128, 256)]
ICNS_SLOTS = (
    (b"icp4", 16),
    (b"icp5", 32),
    (b"ic11", 32),
    (b"icp6", 64),
    (b"ic12", 64),
    (b"ic07", 128),
    (b"ic08", 256),
    (b"ic13", 256),
    (b"ic09", 512),
    (b"ic14", 512),
    (b"ic10", 1024),
)


def write_icns(source: Image.Image, target: Path) -> None:
    body = bytearray()
    for kind, size in ICNS_SLOTS:
        buf = io.BytesIO()
        frame = source if source.size == (size, size) else source.resize((size, size), Image.LANCZOS)
        frame.save(buf, format="PNG", optimize=True)
        png = buf.getvalue()
        body.extend(kind + struct.pack(">I", len(png) + 8) + png)
    target.write_bytes(b"icns" + struct.pack(">I", len(body) + 8) + bytes(body))


source = Image.open(ROOT / "assets" / "boxcraft-icon.png").convert("RGBA")
for size in (16, 24, 32, 48, 64, 128, 256, 512):
    target = OUT / "hicolor" / f"{size}x{size}" / "apps" / "ai.storyteller.boxcraft.png"
    target.parent.mkdir(parents=True, exist_ok=True)
    source.resize((size, size), Image.LANCZOS).save(target, optimize=True)
source.save(OUT / "boxcraft.ico", sizes=ICO_SIZES)

nightly = Image.open(ROOT / "assets" / "boxcraft-icon-nightly.png").convert("RGBA")
nightly.resize((256, 256), Image.LANCZOS).save(OUT / "boxcraft-nightly.png", optimize=True)
nightly.save(OUT / "boxcraft-nightly.ico", sizes=ICO_SIZES)

nightly_macos = Image.open(ROOT / "assets" / "boxcraft-icon-nightly-macos.png").convert("RGBA")
write_icns(nightly_macos, OUT / "boxcraft-nightly.icns")
