#!/usr/bin/env python3
"""Exercise cold VMware machine import with hand-written settings and QEMU-made disks, not VMware-written files."""
import json
import subprocess
import sys
import tempfile
from pathlib import Path
import os

# No preferences file of the person running this decides what a new machine gets.
os.environ["BOXCRAFT_CONFIG_DIR"] = ""

cli = Path(sys.argv[1]).resolve()
layout = Path(__file__).with_name("fixtures").joinpath("vmware-single-disk.vmx").read_bytes()
DISK = b"Lab Disk.vmdk"


def convert(raw, target, subformat):
    options = ["-o", f"subformat={subformat}"]
    subprocess.run(["qemu-img", "convert", "-f", "raw", "-O", "vmdk", *options, raw, target], check=True)


with tempfile.TemporaryDirectory(prefix="boxcraft-vmware-") as tmp:
    root = Path(tmp)
    library = root / "library.json"
    dirs = root / "library.json.machines"
    raw = root / "baseline.raw"
    raw.write_bytes(bytes(range(256)) * 256 + bytes(64 * 1024))
    call = [cli, "--library", library, "import-vmware"]
    options = ["--architecture", "x86_64", "--trust-source"]
    imported = set()
    for subformat, firmware in (("monolithicSparse", "bios"), ("streamOptimized", "uefi")):
        folder = root / subformat
        folder.mkdir()
        source, vmx = folder / DISK.decode(), folder / "Guest.vmx"
        convert(raw, source, subformat)
        original = source.read_bytes()
        settings = layout if firmware == "uefi" else layout.replace(b'firmware = "efi"\n', b"")
        vmx.write_bytes(settings)
        # The second import overrides the stored name, which must be unique in a library.
        rename = ["--name", "Renamed"] if imported else []
        result = json.loads(subprocess.check_output([*call, vmx, *rename, *options]))
        machine = result["machine"]
        config = machine["config"]
        for key, expected in [("name", "Renamed" if rename else 'Lab "VM" #1'), ("cpus", 2), ("memory_mib", 2048),
                              ("firmware", firmware), ("architecture", "x86_64"), ("network", "disconnected")]:
            assert config[key] == expected, (key, config[key], expected)
        assert not machine.get("forwards")
        target = dirs / result["id"] / "disk.qcow2"
        assert firmware == "bios" or (target.parent / "vars.fd").stat().st_size > 0
        subprocess.run(["qemu-img", "compare", "-q", "-f", "raw", "-F", "qcow2", raw, target], check=True)
        assert source.read_bytes() == original and vmx.read_bytes() == settings
        imported.add(result["id"])

    folder = root / "refused"
    folder.mkdir()
    good = folder / "Good.vmdk"
    convert(raw, good, "monolithicSparse")
    for subformat in ("twoGbMaxExtentSparse", "monolithicFlat", "twoGbMaxExtentFlat"):
        convert(raw, folder / f"{subformat}.vmdk", subformat)
    child = ["-o", "backing_file=Good.vmdk,backing_fmt=vmdk,subformat=monolithicSparse"]
    subprocess.run(["qemu-img", "create", "-q", "-f", "vmdk", *child, "Child.vmdk"], check=True, cwd=folder)
    (folder / "Symlink.vmdk").symlink_to(good)
    (folder / "Hardlink.vmdk").hardlink_to(good)
    (folder / "Locked.vmdk").write_bytes(good.read_bytes())
    (folder / "Locked.vmdk.lck").mkdir()
    (folder / "Raw.vmdk").write_bytes(raw.read_bytes())
    kept = {entry.name: entry.read_bytes() for entry in folder.iterdir() if entry.is_file() and not entry.is_symlink()}
    before = library.read_bytes()
    extra = b'memsize = "2048"\n'

    def disk(name):
        return layout.replace(DISK, name)

    for case, text, reason in [
        ("split", disk(b"twoGbMaxExtentSparse.vmdk"), b"split into multiple files"),
        ("flat", disk(b"monolithicFlat.vmdk"), b"preallocated"),
        ("split flat", disk(b"twoGbMaxExtentFlat.vmdk"), b"preallocated"),
        ("flat extent", disk(b"monolithicFlat-flat.vmdk"), b"Unsupported VMware disk layout"),
        ("raw bytes", disk(b"Raw.vmdk"), b"Unsupported VMware disk layout"),
        ("snapshot", disk(b"Child.vmdk"), b"parent disk"),
        ("path", disk(b"../monolithicSparse/Lab Disk.vmdk"), b"nearby filename"),
        ("missing", disk(b"Absent.vmdk"), None),
        ("link", disk(b"Symlink.vmdk"), None),
        ("hardlink", disk(b"Hardlink.vmdk"), b"without links"),
        ("locked", disk(b"Locked.vmdk"), b".lck"),
        ("suspended", disk(b"Good.vmdk").replace(extra, extra + b'checkpoint.vmState = "Guest.vmss"\n'), b"suspended"),
        ("encrypted", disk(b"Good.vmdk").replace(extra, extra + b'encryption.keySafe = "vmware:key/list/x"\n'), b"Encrypted"),
        ("two disks", disk(b"Good.vmdk").replace(extra, extra + b'sata0:0.present = "TRUE"\nsata0:0.fileName = "Good.vmdk"\n'), b"exactly one"),
        ("physical", disk(b"Good.vmdk").replace(extra, extra + b'scsi0:0.deviceType = "rawDisk"\n'), b"Raw and physical"),
    ]:
        bad = folder / "Bad.vmx"
        bad.write_bytes(text)
        denied = subprocess.run([*call, bad, "--name", f"Refused {case}", *options], capture_output=True)
        assert denied.returncode != 0 and (reason is None or reason in denied.stderr), (case, denied.stderr)
        assert library.read_bytes() == before and {entry.name for entry in dirs.iterdir()} == imported, case
    untrusted = subprocess.run([*call, root / "monolithicSparse" / "Guest.vmx", "--architecture", "x86_64"], capture_output=True)
    assert untrusted.returncode != 0 and library.read_bytes() == before
    for name, data in kept.items():
        assert name == "Bad.vmx" or (folder / name).read_bytes() == data, name
print("VMware settings preserved and single-file sparse disks matched; split, flat, parent-backed, "
      "suspended, encrypted, multi-disk, physical, locked and linked inputs refused without side effects")
