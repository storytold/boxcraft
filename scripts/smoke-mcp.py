#!/usr/bin/env python3
"""Opt-in Linux x86-64 MCP test. Boot only an original fixture in a fresh private library."""

import base64
from contextlib import contextmanager
import io
import json
import os
from pathlib import Path
import select
import shutil
import subprocess
import tempfile
import time
from uuid import UUID

from PIL import Image

# No preferences file of the person running this decides what a new machine gets.
os.environ["BOXCRAFT_CONFIG_DIR"] = ""

REPO = Path(__file__).resolve().parents[1]


@contextmanager
def session(cli, *flags):
    # The server takes host files only inside these two folders, and does not start without them.
    media = Path(cli[-1]).parent / "media"
    media.mkdir(exist_ok=True)
    roots = ["--automation-read-root", media, "--automation-write-root", media]
    process = subprocess.Popen([*cli, "mcp", *roots, *flags], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    request_id = 0

    def rpc(method, **params):
        nonlocal request_id
        request_id += 1
        request = dict(jsonrpc="2.0", method=method, params=params, id=request_id)
        process.stdin.write(json.dumps(request) + "\n")
        process.stdin.flush()
        if not select.select([process.stdout], [], [], 20)[0]:
            raise TimeoutError(method)
        reply = json.loads(process.stdout.readline())
        assert reply["id"] == request_id and "error" not in reply, reply.get("error")
        return reply["result"]

    def tool(method, **args):
        result = rpc("tools/call", name=method, arguments=args)
        block = result["content"][0]
        if result.get("isError"):
            raise RuntimeError(block["text"])
        if block["type"] == "image":
            assert block["mimeType"] == "image/png"
            return Image.open(io.BytesIO(base64.b64decode(block["data"], validate=True))).convert("RGB")
        return json.loads(block["text"])

    try:
        info = rpc("initialize", protocolVersion="2025-06-18", capabilities={},
                   clientInfo={"name": "boxcraft-smoke", "version": "1"})
        assert info["serverInfo"]["name"] == "boxcraft"
        process.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
        yield tool, {item["name"] for item in rpc("tools/list")["tools"]}
    finally:
        process.stdin.close()
        try:
            assert process.wait(timeout=5) == 0
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
            raise
        finally:
            process.stdout.close()


def wait_for(description, check):
    deadline = time.monotonic() + 15
    last_error = None
    while time.monotonic() < deadline:
        try:
            if check():
                return
        except RuntimeError as error:
            last_error = error
        time.sleep(0.25)
    raise TimeoutError(description) from last_error


def fixture(work, machine, tool):
    # No host path is passed over MCP. Populate only the disposable image, offline.
    disk = work / "library.json.machines" / machine / "disk.qcow2"
    if disk.resolve(strict=True) != disk or not disk.is_file() or disk.stat().st_nlink != 1:
        raise RuntimeError("Unexpected test disk")
    subprocess.run(["as", "--32", "--defsym", "BOXCRAFT_KEYS=1", REPO / "scripts/boot-disk-test.S", "-o", "disk.o"], cwd=work, check=True)
    subprocess.run(["ld", "-m", "elf_i386", "--oformat", "binary", "-Ttext", "0x7c00", "disk.o", "-o", "disk.bin"],
                   cwd=work, check=True)
    image = ["qemu-io", "-f", "qcow2"]
    subprocess.run([*image, "-c", "write -q -s disk.bin 0 512", "-c", "write -q -P 0xa5 512 512", disk],
                   cwd=work, check=True)
    tool("snapshot", id=machine, action="create", name="Fixture")
    assert tool("list_snapshots", id=machine)["snapshots"] == ["Fixture"]
    subprocess.run([*image, "-c", "write -q -P 0x42 512 512", disk], cwd=work, check=True)
    tool("snapshot", id=machine, action="restore", name="Fixture", confirm=True)
    tool("snapshot", id=machine, action="delete", name="Fixture", confirm=True)
    assert tool("list_snapshots", id=machine)["snapshots"] == []


def banner(frame):
    # The fixture only draws the blue banner after checking the restored sector.
    red, green, blue = frame.getpixel((0, 0))
    return blue > 140 and green < 20 and red < 20


INPUT = {"send_key", "type_text", "click", "drag", "scroll"}
AGENT = {"guest_info", "guest_exec", "send_file", "fetch_file"}


def main():
    if not __debug__:
        raise RuntimeError("Run without -O so all checks execute")
    os.chdir(REPO)
    subprocess.run(["cargo", "build", "--locked", "-p", "boxcraft-cli", "-j4"], check=True)
    binary = Path(os.environ.get("CARGO_TARGET_DIR", "target")).resolve() / "debug/boxcraft-cli"
    subprocess.run([binary, "check"], check=True)
    work = Path(tempfile.mkdtemp(prefix="mcp-", dir="/tmp")).resolve()
    cli = [binary, "--library", work / "library.json"]
    active = False
    try:
        refused = subprocess.run([*cli, "mcp", "--allow-write"], stdin=subprocess.DEVNULL, capture_output=True, text=True)
        assert refused.returncode != 0 and not refused.stdout and "--automation-read-root" in refused.stderr
        with session(cli) as (tool, default):
            assert ({"create_machine", "screenshot", "power"} | INPUT).isdisjoint(default)
            assert tool("list_machines") == {"machines": []}
            assert tool("host_capabilities")["status"]["state"] == "available"
            assert tool("installer_catalog")["installers"]
            # A file outside the read root is refused by name, whether or not it exists.
            for outside in ("/etc/hostname", work / "absent.iso", work / "media" / ".." / "library.json"):
                try:
                    tool("plan_installer", iso=str(outside))
                except RuntimeError as error:
                    assert "outside the read roots" in str(error)
                else:
                    raise RuntimeError("A path outside the read root was planned")
        with session(cli, "--allow-write") as (tool, writes):
            assert "screenshot" not in writes
            assert {"start_live", "download_installer"} <= writes
            for name, args in (("start_live", dict(id=str(UUID(int=0)), iso="/etc/hostname")),
                               ("download_installer", dict(id="debian", directory=str(work)))):
                try:
                    tool(name, **args)
                except RuntimeError as error:
                    assert "outside the" in str(error)
                else:
                    raise RuntimeError(f"{name} took a path outside the roots")
            # A machine made, changed, explained and removed again, with confirm.
            spare = tool("create_machine", name="Spare", network="disconnected")
            assert tool("edit_machine", id=spare["id"], cpus=2, notes="smoke")["config"]["cpus"] == 2
            assert any(row["setting"] == "config.notes" and row["value"] == "smoke"
                       for row in tool("explain_settings", id=spare["id"])["settings"])
            assert tool("guest_tools", id=spare["id"])["packages"]
            assert tool("set_forwards", id=spare["id"], rules=["tcp:2222:22"])["forwards"]
            try:
                tool("remove_machine", id=spare["id"], confirm=False)
            except RuntimeError as error:
                assert "confirm" in str(error)
            else:
                raise RuntimeError("A machine was removed without confirm")
            assert tool("remove_machine", id=spare["id"], confirm=True)["removed"] == spare["id"]
            vm = tool("create_machine", name="Test", firmware="bios", memory_mib=256, disk_gib=1)
            machine = str(UUID(vm["id"]))
            tool("allocate_disk", id=machine)
            fixture(work, machine, tool)
            active = True
            tool("start_machine", id=machine)
            wait_for("running", lambda: tool("machine_status", id=machine)["state"] == "running")
            assert any("Start requested" in line for line in tool("machine_log", id=machine)["lines"])
            try:
                tool("resize_disk", id=machine, gib=2)
            except RuntimeError:
                pass
            else:
                raise RuntimeError("A running guest's disk was resized")
        with session(cli, "--allow-capture") as (tool, screens):
            assert screens == default | {"screenshot", "wait_for_display", "serial_log"}
            wait_for("restored guest banner", lambda: banner(tool("screenshot", id=machine)))
            # The fixture draws once and then waits for a key: its display settles and does not change again.
            still = tool("wait_for_display", id=machine, until="settle", timeout_seconds=20, quiet_ms=1000)
            assert still["reached"] and still["width"] > 0
            assert not tool("wait_for_display", id=machine, until="change", timeout_seconds=2)["reached"]
            try:
                tool("serial_log", id=machine)
            except RuntimeError as error:
                assert "serial" in str(error).lower()
            else:
                raise RuntimeError("A machine without a serial log returned one")
        with session(cli, "--allow-capture", "--allow-write") as (tool, both):
            assert both == writes | screens
            tool("power", id=machine, action="pause")
            wait_for("paused", lambda: tool("machine_status", id=machine)["state"] == "paused")
            sample = tool("machine_activity", id=machine)["activity"]
            assert sample["state"] == "paused" and sample["read_bytes"] > 0
            assert sample["memory_bytes"] == 256 * 1024 * 1024 and not sample["optical_media"]
            assert banner(tool("screenshot", id=machine))
            assert INPUT.isdisjoint(both) and AGENT.isdisjoint(both)
        with session(cli, "--allow-library-guest-agent") as (tool, agent):
            # The fixture runs no agent: the grant reaches the engine, which says so, and nothing else is offered.
            assert agent == default | AGENT
            for name, args in (("guest_info", {}), ("guest_exec", dict(command=["true"], as_agent_user=True))):
                try:
                    tool(name, id=machine, **args)
                except RuntimeError as error:
                    assert "disabled" not in str(error)
                else:
                    raise RuntimeError("A guest without an agent answered")
        with session(cli, "--machine", machine, "--allow-input") as (tool, keys):
            assert keys == default | INPUT
            try:
                tool("send_key", id=machine, key="f2")
            except RuntimeError as error:
                assert "running" in str(error)
            else:
                raise RuntimeError("Guest input was accepted during pause")
        with session(cli, "--machine", machine, "--allow-input", "--allow-capture", "--allow-write") as (tool, all_tools):
            assert all_tools == (both - {"create_machine", "clone_machine"}) | INPUT
            tool("power", id=machine, action="resume")
            wait_for("resumed", lambda: tool("machine_status", id=machine)["state"] == "running")
            assert tool("send_key", id=machine, key="f2")["sent"] == "f2"
            wait_for("green guest keyboard acknowledgement",
                     lambda: tool("screenshot", id=machine).getpixel((0, 0))[1] > 140)
            tool("power", id=machine, action="pause")
            wait_for("paused again", lambda: tool("machine_status", id=machine)["state"] == "paused")
        with session(cli, "--allow-library-input", "--allow-capture", "--allow-write") as (tool, library_input):
            # Input for the whole library keeps machine creation and reaches the machine by its ID.
            assert library_input == both | INPUT
            try:
                tool("send_key", id=machine, key="f2")
            except RuntimeError as error:
                assert "running" in str(error)
            else:
                raise RuntimeError("Guest input was accepted during pause")
            tool("power", id=machine, action="resume")
            wait_for("resumed again", lambda: tool("machine_status", id=machine)["state"] == "running")
            assert tool("send_key", id=machine, key="f2")["sent"] == "f2"
            tool("power", id=machine, action="off", confirm=True)
            wait_for("off", lambda: tool("machine_status", id=machine)["state"] == "off")
            active = False
        print("MCP roots, grants, snapshots, restored disk boot, guest PNG, pause, resume, F2 input and power-off passed.")
    finally:
        if active:
            subprocess.run([*cli, "power", machine, "off", "--confirm"], timeout=20)

            def stopped():
                status = subprocess.run([*cli, "status", machine], capture_output=True, timeout=20)
                return status.returncode == 0 and json.loads(status.stdout)["state"] == "off"

            wait_for(f"VM exit. Retaining {work}", stopped)
        shutil.rmtree(work)


if __name__ == "__main__":
    main()
