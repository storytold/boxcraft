#!/usr/bin/env python3
"""Check standalone sparse VMDK import against QEMU-generated disk fixtures."""
import json
import subprocess
import sys
import tempfile
from pathlib import Path
import os

# No preferences file of the person running this decides what a new machine gets.
os.environ["BOXCRAFT_CONFIG_DIR"] = ""

cli = Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory(prefix="boxcraft-vmdk-import-") as tmp:
    root = Path(tmp)
    library = root / "library.json"
    raw = root / "guest.raw"
    raw.write_bytes(bytes(range(256)) * 256 + bytes(64 * 1024))
    base = [cli, "--library", library, "import-disk"]
    flags = ["--architecture", "x86_64", "--firmware", "bios"]
    for layout in ("streamOptimized", "monolithicSparse"):
        source = root / f"guest-{layout}.vmdk"
        subprocess.run(["qemu-img", "convert", "-f", "raw", "-O", "vmdk", "-o", f"subformat={layout}", raw, source], check=True)
        original = source.read_bytes()
        result = json.loads(subprocess.check_output([*base, source, "--name", layout, *flags]))
        assert result["machine"]["config"]["name"] == layout
        assert result["machine"]["config"]["network"] == "disconnected"
        converted = root / "library.json.machines" / result["id"] / "disk.qcow2"
        subprocess.run(["qemu-img", "compare", "-q", "-f", "raw", "-F", "qcow2", raw, converted], check=True)
        assert source.read_bytes() == original

    split = root / "split.vmdk"
    subprocess.run(["qemu-img", "convert", "-f", "raw", "-O", "vmdk", "-o", "subformat=twoGbMaxExtentSparse", raw, split], check=True)
    assert len(list(root.glob("split*.vmdk"))) >= 2
    machines = root / "library.json.machines"
    before_library = library.read_bytes()
    before_ids = {entry.name for entry in machines.iterdir()}
    refused = subprocess.run([*base, split, "--name", "Refused split VMDK", *flags], capture_output=True, text=True)
    assert refused.returncode != 0 and "standalone sparse VMDK" in refused.stderr, refused.stderr
    assert library.read_bytes() == before_library
    assert {entry.name for entry in machines.iterdir()} == before_ids
print("Standalone streamOptimized and monolithicSparse VMDK copy verified; split disk refused")
