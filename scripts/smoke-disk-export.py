#!/usr/bin/env python3
"""Verify standalone disk exports on Linux x86-64 without starting a guest."""
import json
import subprocess
import sys
import tempfile
from pathlib import Path
import os

# No preferences file of the person running this decides what a new machine gets.
os.environ["BOXCRAFT_CONFIG_DIR"] = ""


def call(*args):
    return json.loads(subprocess.check_output(args, text=True))


def main(cli):
    with tempfile.TemporaryDirectory(prefix="boxcraft-export-") as tmp:
        root = Path(tmp)
        library = root / "library.json"
        cli = [cli, "--library", library]
        # Pinned, because a Mac's own architecture is Arm64 with UEFI, whose disks have no snapshots.
        definition = call(
            *cli, "create", "Export fixture", "--disk-gib", "1", "--architecture", "x86_64", "--firmware", "bios",
        )
        id_ = definition["id"]
        disk = Path(call(*cli, "disk", id_)["directory"]) / "disk.qcow2"
        call(*cli, "snapshot", id_, "create", "Before")
        subprocess.run(["qemu-io", "-f", "qcow2", "-c", "write -P 0x73 0 4096", disk], check=True)
        before = disk.read_bytes()
        inventory = library.read_bytes()

        for ext, driver in [("vdi", "vdi"), ("vhd", "vpc"), ("vmdk", "vmdk")]:
            destination = root / f"guest disk.{ext}"
            exported = call(*cli, "export-disk", id_, destination)
            assert (exported["format"], exported["image"]) == (ext, str(destination.resolve()))
            # The result says what a disk file leaves out: here the settings and the snapshot taken above.
            assert exported["carried"] and any("Snapshots" in line for line in exported["not_carried"])
            info = call("qemu-img", "info", "--output=json", "-f", driver, destination)
            assert info["format"] == driver and info["virtual-size"] == 1024 ** 3
            assert "backing-filename" not in info
            subprocess.run(
                ["qemu-img", "compare", "-q", "-f", "qcow2", "-F", driver, disk, destination],
                check=True,
            )
            # The current guest sectors are exported, not those in "Before".
            read = subprocess.check_output(
                ["qemu-io", "-f", driver, "-c", "read -P 0x73 0 4096", destination], text=True,
            )
            assert "read 4096/4096 bytes" in read and "verification failed" not in read.lower()
            original = destination.read_bytes()
            blocked = subprocess.run([*cli, "export-disk", id_, destination], capture_output=True)
            assert blocked.returncode != 0 and destination.read_bytes() == original

        outside = root / "outside.vhd"
        linked = root / "linked.vhd"
        linked.symlink_to(outside)
        for unsafe in [linked, disk.parent / "inside.vdi", root / 'quoted"filename.vmdk', root / "no.hdd"]:
            assert subprocess.run([*cli, "export-disk", id_, unsafe], capture_output=True).returncode != 0
        assert linked.is_symlink() and not outside.exists()
        assert not (disk.parent / "inside.vdi").exists()

        (disk.parent / "qemu.pid").write_text("9999999")
        ambiguous = root / "possibly-running.vdi"
        assert subprocess.run([*cli, "export-disk", id_, ambiguous], capture_output=True).returncode != 0
        assert not ambiguous.exists()
        assert not list(root.glob(".boxcraft-export-*"))
        assert library.read_bytes() == inventory and disk.read_bytes() == before
    print("VDI, VHD and VMDK contain the same current sectors; original storage and existing outputs were preserved.")


if __name__ == "__main__":
    main(str(Path(sys.argv[1]).resolve()))
