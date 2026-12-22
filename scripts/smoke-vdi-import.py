#!/usr/bin/env python3
"""Compare fixed and dynamic VDI copies from an independent fixture writer."""
import json
import subprocess
import sys
import tempfile
from pathlib import Path
import os

# No preferences file of the person running this decides what a new machine gets.
os.environ["BOXCRAFT_CONFIG_DIR"] = ""

cli = Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory(prefix="boxcraft-vdi-import-") as tmp:
    root = Path(tmp)
    library = root / "library.json"
    raw = root / "guest.raw"
    raw.write_bytes(bytes(range(256)) * 4096 + bytes(1024 * 1024))
    base = [cli, "--library", library, "import-disk"]
    flags = ["--architecture", "x86_64", "--firmware", "bios"]
    for option in ("off", "on"):
        source = root / f"guest-{option}.vdi"
        subprocess.run(["qemu-img", "convert", "-f", "raw", "-O", "vdi", "-o", f"static={option}", raw, source], check=True)
        original = source.read_bytes()
        name = f"VDI fixture {option}"
        result = json.loads(subprocess.check_output([*base, source, "--name", name, *flags]))
        assert result["machine"]["config"]["name"] == name
        assert result["machine"]["config"]["network"] == "disconnected"
        assert result["machine"]["disk"]["gib"] == 1
        converted = root / "library.json.machines" / result["id"] / "disk.qcow2"
        subprocess.run(["qemu-img", "compare", "-q", "-f", "raw", "-F", "qcow2", raw, converted], check=True)
        assert source.read_bytes() == original
        before_failure = library.read_bytes()
        linked = root / "linked.vdi"
        linked.write_bytes(original[:424] + b"\x01" + original[425:])
        machines = root / "library.json.machines"
        before_ids = {entry.name for entry in machines.iterdir()}
        refused = subprocess.run([*base, linked, "--name", "Refused linked VDI", *flags], capture_output=True, text=True)
        assert refused.returncode != 0 and "without snapshots" in refused.stderr, refused.stderr
        assert library.read_bytes() == before_failure
        assert {entry.name for entry in machines.iterdir()} == before_ids
print("Dynamic and fixed VirtualBox VDI copied without booting or changing the input")
