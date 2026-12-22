#!/usr/bin/env python3
"""Exercise guarded raw and stream-optimized VMDK OVF/OVA import on Linux x86-64, without booting a guest."""
import io
import json
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path
import os

# No preferences file of the person running this decides what a new machine gets.
os.environ["BOXCRAFT_CONFIG_DIR"] = ""


def main(cli):
    flags = ["--architecture", "x86_64", "--firmware", "bios", "--trust-source"]
    descriptor = b"""
    <Envelope xmlns="http://schemas.dmtf.org/ovf/envelope/1"
              xmlns:o="http://schemas.dmtf.org/ovf/envelope/1">
      <References><File o:id="f" o:href="disk.raw" o:size="4096"/></References>
      <DiskSection><Disk o:diskId="d" o:fileRef="f" o:format="raw" o:capacity="4096"/></DiskSection>
      <VirtualSystem o:id="vm"><Name>Appliance smoke</Name></VirtualSystem>
    </Envelope>
    """
    raw = bytes(range(256)) * 16
    with tempfile.TemporaryDirectory(prefix="boxcraft-appliance-") as tmp:
        root = Path(tmp)
        library = root / "library.json"
        ovf = root / "machine.ovf"
        ova = root / "machine.ova"
        disk = root / "disk.raw"
        ovf.write_bytes(descriptor)
        disk.write_bytes(raw)
        def archive(path, desc_path, image_path):
            with tarfile.open(path, "w", format=tarfile.USTAR_FORMAT) as tar:
                for child in (desc_path, image_path):
                    contents = child.read_bytes()
                    member = tarfile.TarInfo(child.name)
                    member.size = len(contents)
                    tar.addfile(member, io.BytesIO(contents))
        archive(ova, ovf, disk)
        baseline = root / "vmdk-baseline.raw"
        baseline.write_bytes(raw + bytes(131072 - len(raw)))
        compressed = root / "Test VM-disk001.vmdk"
        subprocess.run(
            ["qemu-img", "convert", "-f", "raw", "-O", "vmdk", "-o", "subformat=streamOptimized", baseline, compressed],
            check=True,
        )
        vmdk_ovf = root / "stream.ovf"
        vmdk_ova = root / "stream.ova"
        vmdk_ovf.write_bytes(
            descriptor.replace(b'disk.raw', compressed.name.encode())
            .replace(b'o:size="4096"', f'o:size="{compressed.stat().st_size}"'.encode())
            .replace(b'o:capacity="4096"', b'o:capacity="131072"')
            .replace(b'o:format="raw"', b'o:format="http://www.vmware.com/interfaces/specifications/vmdk.html#streamOptimized"')
        )
        archive(vmdk_ova, vmdk_ovf, compressed)
        sources = {p: p.read_bytes() for p in (ovf, ova, disk, vmdk_ovf, vmdk_ova, compressed)}
        base = [cli, "--library", str(library)]
        ids = set()
        for source, expected, name in [
            (ovf, disk, "raw OVF"), (ova, disk, "raw OVA"),
            (vmdk_ovf, baseline, "VMDK OVF"), (vmdk_ova, baseline, "VMDK OVA"),
        ]:
            result = json.loads(subprocess.check_output(
                [*base, "import-appliance", str(source), "--name", name, *flags],
                text=True,
            ))
            machine = result["machine"]
            assert machine["config"]["network"] == "disconnected"
            assert machine["disk"]["gib"] == 1
            assert not machine.get("forwards")
            ids.add(result["id"])
            qcow = root / "library.json.machines" / result["id"] / "disk.qcow2"
            subprocess.run(["qemu-img", "compare", "-q", "-f", "raw", "-F", "qcow2", expected, qcow], check=True)
        assert len(ids) == 4
        assert all(path.read_bytes() == content for path, content in sources.items())
        before = library.read_bytes()
        redirected = root / "linked.raw"
        redirected.symlink_to(disk)
        invalid = root / "bad.ovf"
        invalid.write_bytes(descriptor.replace(b"disk.raw", b"linked.raw"))
        failure = subprocess.run(
            [*base, "import-appliance", str(invalid), *flags],
            capture_output=True, text=True,
        )
        assert failure.returncode != 0 and library.read_bytes() == before
        assert {p.name for p in (root / "library.json.machines").iterdir()} == ids
    print("Raw and stream-optimized VMDK OVF/OVA imported without booting or modifying source media.")


if __name__ == "__main__":
    main(str(Path(sys.argv[1]).resolve()))
