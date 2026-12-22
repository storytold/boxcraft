#!/usr/bin/env python3
"""Round-trip a cold exported OVA or loose OVF and compare current disk sectors."""
import json
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
from xml.etree import ElementTree
import os

# No preferences file of the person running this decides what a new machine gets.
os.environ["BOXCRAFT_CONFIG_DIR"] = ""

OVF = "{http://schemas.dmtf.org/ovf/envelope/1}"
RASD = "{http://schemas.dmtf.org/wbem/wscim/1/cim-schema/2/CIM_ResourceAllocationSettingData}"
VBOX = "{http://www.virtualbox.org/ovf/machine}"


def main(cli, loose):
    name = "Export & round trip"
    with tempfile.TemporaryDirectory(prefix="boxcraft-ova-export-") as tmp:
        # Resolved, because a Mac's temporary folder is behind a link and the CLI reports real paths.
        root = Path(tmp).resolve()
        library = root / "source.json"
        base = [cli, "--library", str(library)]
        raw = root / "source.raw"
        raw.write_bytes(bytes(4096))
        ovf = root / "source.ovf"
        ovf.write_text("""<Envelope xmlns="http://schemas.dmtf.org/ovf/envelope/1"
             xmlns:o="http://schemas.dmtf.org/ovf/envelope/1">
  <References><File o:id="file1" o:href="source.raw" o:size="4096"/></References>
  <DiskSection><Disk o:diskId="disk1" o:fileRef="file1" o:format="raw" o:capacity="4096"/></DiskSection>
  <VirtualSystem o:id="vm"><Name>Source</Name></VirtualSystem>
</Envelope>""", encoding="utf-8")
        result = json.loads(subprocess.check_output([
            *base, "import-appliance", ovf, "--name", name, "--architecture", "x86_64",
            "--firmware", "bios", "--trust-source",
        ], text=True))
        machine_id = result["id"]
        config = result["machine"]["config"]
        source = root / "source.json.machines" / machine_id / "disk.qcow2"
        subprocess.run(["qemu-io", "-f", "qcow2", "-c", "write -P 0x31 0 64k", source], check=True)
        subprocess.run(["qemu-img", "snapshot", "-c", "before", source], check=True)
        subprocess.run(["qemu-io", "-f", "qcow2", "-c", "write -P 0x6a 0 64k", source], check=True)
        before = library.read_bytes()
        disk_before = source.read_bytes()

        destination = root / ("machine-files" if loose else "machine.ova")
        command = [*base, "export-appliance", machine_id, destination]
        if loose:
            command.append("--loose-ovf")
        exported = json.loads(subprocess.check_output(command, text=True))
        assert exported["format"] == ("ovf" if loose else "ova")
        assert Path(exported["appliance"]) == destination
        assert destination.stat().st_mode & 0o077 == 0
        if loose:
            assert {member.name for member in destination.iterdir()} == {"appliance.ovf", "disk.vmdk"}
            import_path = destination / "appliance.ovf"
            image = destination / "disk.vmdk"
            assert all(member.stat().st_mode & 0o077 == 0 for member in (import_path, image))
            descriptor = ElementTree.fromstring(import_path.read_bytes())
            original = {member.name: member.read_bytes() for member in destination.iterdir()}
        else:
            import_path = destination
            with tarfile.open(destination, "r:") as bundle:
                assert bundle.getnames() == ["appliance.ovf", "disk.vmdk"]
                assert all(member.isfile() for member in bundle)
                descriptor = ElementTree.fromstring(bundle.extractfile("appliance.ovf").read())
                image = root / "compressed.vmdk"
                image.write_bytes(bundle.extractfile("disk.vmdk").read())
            original = destination.read_bytes()
        disk_file = descriptor.find(OVF + "References/" + OVF + "File")
        assert disk_file.get(OVF + "href") == "disk.vmdk"
        assert int(disk_file.get(OVF + "size")) == image.stat().st_size
        machine = descriptor.find(OVF + "VirtualSystem")
        assert machine.findtext(OVF + "Name") == name
        assert machine.findtext(OVF + "OperatingSystemSection/" + VBOX + "OSType") == "Other_64"
        items = machine.find(OVF + "VirtualHardwareSection").findall(OVF + "Item")
        quantities = {
            item.findtext(RASD + "ResourceType"): item.findtext(RASD + "VirtualQuantity")
            for item in items
        }
        assert quantities["3"] == str(config["cpus"])
        assert quantities["4"] == str(config["memory_mib"])
        assert "10" not in quantities
        subprocess.run(["qemu-img", "compare", "-q", "-f", "qcow2", "-F", "vmdk", source, image], check=True)

        reimported = json.loads(subprocess.check_output([
            cli, "--library", str(root / "target.json"), "import-appliance", import_path,
            "--architecture", "x86_64", "--firmware", "bios", "--trust-source",
        ], text=True))
        new_id = reimported["id"]
        round_trip = root / "target.json.machines" / new_id / "disk.qcow2"
        subprocess.run(["qemu-img", "compare", "-q", "-f", "qcow2", "-F", "qcow2", source, round_trip], check=True)
        assert json.loads(subprocess.check_output(
            ["qemu-img", "info", "--output=json", "-f", "qcow2", round_trip], text=True,
        )).get("snapshots", []) == []

        refused = subprocess.run(command, capture_output=True, text=True)
        assert refused.returncode != 0
        if loose:
            assert {member.name: member.read_bytes() for member in destination.iterdir()} == original
            for existing in (root / "existing-file", root / "existing-directory", root / "existing-symlink"):
                if existing.name.endswith("file"):
                    existing.write_bytes(b"do not replace")
                elif existing.name.endswith("directory"):
                    existing.mkdir()
                else:
                    existing.symlink_to(root / "missing-target")
                refused = subprocess.run(
                    [*base, "export-appliance", machine_id, existing, "--loose-ovf"], capture_output=True,
                )
                assert refused.returncode != 0
            assert (root / "existing-file").read_bytes() == b"do not replace"
            assert not list((root / "existing-directory").iterdir())
            assert (root / "existing-symlink").readlink() == root / "missing-target"
            assert not list(root.glob(".boxcraft-export-*"))
        else:
            assert destination.read_bytes() == original
        assert library.read_bytes() == before and source.read_bytes() == disk_before
    print(f"{'Loose OVF' if loose else 'OVA'} preserved current disk sectors and hardware, reimported, and refused overwrite.")


if __name__ == "__main__":
    main(str(Path(sys.argv[1]).resolve()), sys.argv[2:] == ["--loose-ovf"])

