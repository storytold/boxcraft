#!/usr/bin/env python3
"""Exercise native settings and disk copy with synthetic, not Oracle-exported, fixtures."""
import json
import subprocess
import sys
import tempfile
from pathlib import Path
import os

# No preferences file of the person running this decides what a new machine gets.
os.environ["BOXCRAFT_CONFIG_DIR"] = ""

cli = Path(sys.argv[1]).resolve()
layout = Path(__file__).with_name("fixtures").joinpath("virtualbox-single-disk.vbox").read_bytes()
with tempfile.TemporaryDirectory(prefix="boxcraft-vbox-") as tmp:
    root = Path(tmp)
    library = root / "library.json"
    raw, source, vbox = (root / "baseline.raw", root / "Old Disk.vdi", root / "Guest.vbox")
    raw.write_bytes(bytes(range(256)) * 256 + bytes(64 * 1024))
    subprocess.run(["qemu-img", "convert", "-f", "raw", "-O", "vdi", raw, source], check=True)
    original = source.read_bytes()
    vbox.write_bytes(layout)
    call = [cli, "--library", library, "import-virtualbox"]
    options = ["--architecture", "x86_64", "--trust-source"]
    result = json.loads(subprocess.check_output([*call, vbox, *options]))
    machine = result["machine"]
    config = machine["config"]
    for key, expected in [("name", "Legacy VM"), ("cpus", 3), ("memory_mib", 3072),
                          ("firmware", "uefi"), ("architecture", "x86_64"), ("network", "disconnected")]:
        assert config[key] == expected, (key, config[key], expected)
    assert not machine.get("forwards")
    dirs = root / "library.json.machines"
    target = dirs / result["id"] / "disk.qcow2"
    assert (target.parent / "vars.fd").stat().st_size > 0
    subprocess.run(["qemu-img", "compare", "-q", "-f", "raw", "-F", "qcow2", raw, target], check=True)
    before = library.read_bytes()
    for bad_name, bad_xml, reason in [
        ("path", layout.replace(b"Old Disk.vdi", b"../Old Disk.vdi"), b"nearby filename"),
        ("uuid", layout.replace(b'<Image uuid="{e416031d', b'<Image uuid="{f416031d'), b"locally registered disk"),
        ("snapshot", layout.replace(b"<Machine ", b'<Machine stateFile="saved.sav" '), b"flatten snapshots"),
        ("link", layout.replace(b"Old Disk.vdi", b"Symlink.vdi"), None),
        ("hardlink", layout.replace(b"Old Disk.vdi", b"Hardlink.vdi"), b"without links"),
    ]:
        bad = root / "Bad.vbox"
        bad.write_bytes(bad_xml)
        if bad_name == "link":
            (root / "Symlink.vdi").symlink_to(source)
        if bad_name == "hardlink":
            (root / "Hardlink.vdi").hardlink_to(source)
        denied = subprocess.run([*call, bad, "--name", f"Refused {bad_name}", *options], capture_output=True)
        assert denied.returncode != 0 and (reason is None or reason in denied.stderr), denied.stderr
        assert library.read_bytes() == before and {entry.name for entry in dirs.iterdir()} == {result["id"]}
    assert source.read_bytes() == original and vbox.read_bytes() == layout
print("VirtualBox settings preserved and disk copy matched; unsafe media rejected without side effects")
