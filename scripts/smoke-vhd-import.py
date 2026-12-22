#!/usr/bin/env python3
"""Verify fixed and dynamic VHD imports against QEMU's independent fixture writer."""
import json
import subprocess
import sys
import tempfile
from pathlib import Path
import os

# No preferences file of the person running this decides what a new machine gets.
os.environ["BOXCRAFT_CONFIG_DIR"] = ""

cli = Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory(prefix="boxcraft-vhd-import-") as tmp:
    root = Path(tmp)
    library = root / "library.json"
    raw = root / "guest.raw"
    raw.write_bytes(bytes(range(256)) * 4096 + bytes(4 * 1024 * 1024) + bytes(range(255, -1, -1)) * 4096)
    base = [cli, "--library", library, "import-disk"]
    flags = ["--architecture", "x86_64", "--firmware", "bios"]
    fixed = root / "fixed.vhd"
    dynamic = root / "dynamic.vhd"
    for image, variant in ((fixed, "fixed"), (dynamic, "dynamic")):
        subprocess.run(
            ["qemu-img", "convert", "-f", "raw", "-O", "vpc", "-o", f"subformat={variant},force_size=on", raw, image],
            check=True,
        )
    machines = root / "library.json.machines"

    def compare(source, expected):
        original = source.read_bytes()
        result = json.loads(subprocess.check_output([*base, source, *flags, "--name", source.stem]))
        assert result["machine"]["config"]["network"] == "disconnected"
        converted = machines / result["id"] / "disk.qcow2"
        subprocess.run(["qemu-img", "compare", "-q", "-f", "raw", "-F", "qcow2", expected, converted], check=True)
        assert source.read_bytes() == original
    compare(fixed, raw)
    compare(dynamic, raw)

    # QEMU writes a valid sparse disk. Poison one absent sector in an
    # allocated block; importing must use the bitmap, not read that data.
    dynamic_bytes = dynamic.read_bytes()
    header = int.from_bytes(dynamic_bytes[16:24], "big")
    table = int.from_bytes(dynamic_bytes[header + 16:header + 24], "big")
    block = int.from_bytes(dynamic_bytes[header + 32:header + 36], "big")
    bitmap_sectors = (block + 512 * 8 * 512 - 1) // (512 * 8 * 512)
    first_sector = int.from_bytes(dynamic_bytes[table:table + 4], "big")
    assert first_sector != 0xFFFFFFFF
    bitmap_offset = first_sector * 512
    data_offset = bitmap_offset + bitmap_sectors * 512
    poisoned = bytearray(dynamic_bytes)
    poisoned[bitmap_offset] &= 0x7F
    poisoned[data_offset:data_offset + 512] = bytes([0xA5]) * 512
    sparse_vhd = root / "poisoned-absent-sector.vhd"
    sparse_vhd.write_bytes(poisoned)
    sparse_raw = root / "expected-sparse.raw"
    sparse_raw.write_bytes(bytes(512) + raw.read_bytes()[512:])
    compare(sparse_vhd, sparse_raw)

    original = fixed.read_bytes()
    before_failure = library.read_bytes()
    before_dirs = sorted(machines.iterdir())
    bad_size = root / "mismatch.vhd"
    footer = bytearray(original[-512:])
    footer[48:56] = (len(original) - 1024).to_bytes(8, "big")
    footer[64:68] = bytes(4)
    footer[64:68] = ((~sum(footer)) & 0xFFFFFFFF).to_bytes(4, "big")
    bad_size.write_bytes(original[:-512] + footer)
    broken = root / "corrupt.vhd"
    broken.write_bytes(original[:-1] + bytes([original[-1] ^ 1]))
    invalid_dynamic = root / "invalid-dynamic.vhd"
    damaged = bytearray(dynamic_bytes)
    damaged[header:header + 1] = b"!"
    invalid_dynamic.write_bytes(damaged)
    aliased = root / "aliased-dynamic.vhd"
    alias = bytearray(dynamic_bytes)
    # A second logical block points at the first block's physical extent.
    alias[table + 4:table + 8] = dynamic_bytes[table:table + 4]
    aliased.write_bytes(alias)
    for source in (invalid_dynamic, aliased, bad_size, broken):
        failure = subprocess.run([*base, source, *flags, "--name", source.stem], capture_output=True)
        assert failure.returncode != 0 and b"Malformed or unsupported VHD disk" in failure.stderr, failure.stderr
        assert library.read_bytes() == before_failure
        assert sorted(machines.iterdir()) == before_dirs
print("Fixed and dynamic VHD copied without booting or changing the input")
