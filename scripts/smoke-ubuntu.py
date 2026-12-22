#!/usr/bin/env python3
"""Opt-in Ubuntu Server amd64 guided install on a disposable Linux KVM guest."""

import argparse
import json
import os
from pathlib import Path
import secrets
import shutil
import socket
import struct
import subprocess
import tempfile
import time
from uuid import UUID

from PIL import Image

# No preferences file of the person running this decides what a new machine gets.
os.environ["BOXCRAFT_CONFIG_DIR"] = ""

REPO = Path(__file__).resolve().parents[1]
USER = "fixture"
HOST = "vmlab" * 3


class Guest:
    def __init__(self, binary):
        self.work = Path(tempfile.mkdtemp(prefix="bc-", dir="/var/tmp")).resolve()
        self.cli = [binary, "--library", self.work / "lib"]
        self.password = secrets.token_hex(14)
        self.machine = None

    def call(self, *args, password=False):
        reply = subprocess.run(
            [*self.cli, *args], text=True, stdout=subprocess.PIPE,
            input=self.password + "\n" if password else None, check=True, timeout=900 if password else 20,
        )
        return json.loads(reply.stdout)

    def status(self):
        return self.call("status", self.machine)

    def wait_off(self, seconds):
        deadline = time.monotonic() + seconds
        last = None
        while time.monotonic() < deadline:
            try:
                status = self.status()
                if status["state"] == "off":
                    return status
                if status["state"] != "running":
                    raise RuntimeError(f"Unexpected guest state {status['state']}")
                if status["install"] != last:
                    last = status["install"]
                    print(last, flush=True)
            except subprocess.CalledProcessError:
                pass  # QEMU can exit between the PID check and a monitor request.
            time.sleep(2)
        raise TimeoutError("Guest did not shut down")

    def install(self, iso):
        vm = self.call("create", "Guided test", "--guest", "Ubuntu Server", "--architecture", "x86_64",
                       "--firmware", "bios", "--network", "disconnected", "--cpus", "2",
                       "--memory-mib", "4096", "--disk-gib", "20")
        self.machine = str(UUID(vm["id"]))
        self.directory = self.work / "lib.machines" / self.machine
        self.call("install", self.machine, iso, "--user", USER, "--hostname", HOST, "--password-stdin", password=True)
        pid = int((self.directory / "qemu.pid").read_text())
        args = Path(f"/proc/{pid}/cmdline").read_bytes().decode().split("\0")
        if self.machine not in args or args[args.index("-nic") + 1] != "none" or self.password in str(args):
            raise RuntimeError("Unexpected installer process configuration")
        seed = next(Path(arg.split("file=", 1)[1]) for arg in args if arg.endswith("/seed.iso"))
        status = self.wait_off(2400)
        logs = (self.directory / "install.log").read_bytes().splitlines()
        if b"BOXCRAFT_INSTALLED" not in logs or not (status["install"] or "").startswith("Setup finished"):
            raise RuntimeError("Missing installer success marker or status")
        if seed.parent.exists() or any(self.work.rglob("seed.iso")):
            raise RuntimeError("Seed media was retained after shutdown")
        print("Installer marker and status verified. No seed remains.", flush=True)

    def line(self, text):
        """Synthetic keystrokes only to this test's own private display."""
        display = self.directory / "display"
        if display.resolve(strict=True) != display or not display.is_socket():
            raise RuntimeError("Unexpected fixture display")
        with socket.socket(socket.AF_UNIX) as client:
            client.settimeout(5)
            client.connect(str(display))

            def read(count):
                data = client.recv(count, socket.MSG_WAITALL)
                if len(data) != count:
                    raise RuntimeError("Short display handshake")
                return data

            for expected, response in [(b"RFB 003.008\n", b"RFB 003.008\n"), (b"\1\1", b"\1"), (bytes(4), b"\1")]:
                if read(len(expected)) != expected:
                    raise RuntimeError("Unexpected fixture display handshake")
                client.sendall(response)
            size = int.from_bytes(read(24)[-4:], "big")
            if size > 4096:
                raise RuntimeError("Unexpected display label")
            read(size)
            for key in [*map(ord, text), 0xff0d]:
                for down in (1, 0):
                    client.sendall(struct.pack(">BBHI", 4, down, 0, key))
                    time.sleep(0.035)

    def wait_screen(self, label, check, seconds=30):
        frame = self.work / "frame.png"
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            try:
                self.call("capture", self.machine, frame)
                with Image.open(frame) as image:
                    result = check(image.convert("RGB"))
                if result:
                    return result
            except subprocess.CalledProcessError:
                if self.status()["state"] != "running":
                    raise RuntimeError("VM stopped before " + label) from None
            finally:
                frame.unlink(missing_ok=True)
            time.sleep(2 if seconds > 60 else 0.5)
        raise TimeoutError("Did not see " + label)

    def boot(self, marker, first):
        print("Starting from disk and waiting for the login prompt", flush=True)
        start = self.call("start", self.machine)
        runtime = json.loads((self.directory / "runtime.json").read_text())
        if start["boot"] != "disk" or runtime["guided"] or runtime["optical"] or runtime["network"]:
            raise RuntimeError("Expected disconnected disk boot without installation media")
        width, letters = self.wait_screen("fixture login", login, 480)
        self.line(USER)
        self.wait_screen("password prompt", lambda frame: password_prompt(frame, width, letters))
        self.line(self.password)
        self.wait_screen("user shell", lambda frame: shell_prompt(frame, width, letters), 90)

        # Only a shell with UID 1000 can print the bar. On the second boot it
        # must also find the file created on the first boot. All keys are unshifted.
        action = "touch" if first else "test -f"
        color = 42 if first else 44
        self.line(f"if test `id -u` = 1000; then if {action} {marker}; then "
                  f"printf '\\033[{color}m                                \\033[m\\n'; fi; fi")
        self.wait_screen("non-root marker proof", lambda frame: bar(frame, first, width))
        print("Signed in as UID 1000 and " + ("wrote the marker." if first else "found the marker."), flush=True)
        self.call("power", self.machine, "shutdown")
        self.wait_off(120)

    def cleanup(self):
        if self.machine and (self.directory / "qemu.pid").exists():
            try:
                self.call("power", self.machine, "off", "--confirm")
                self.wait_off(30)
            except Exception:
                print(f"Cannot confirm VM exit. Retaining {self.work}", flush=True)
                raise
        shutil.rmtree(self.work)


def lines(frame):
    """Find rows of ink without depending on a particular guest resolution or font file."""
    ink = frame.convert("L").point(lambda value: 255 if value > 50 else 0)
    top = 0
    for y, used in enumerate(ink.getprojection()[1] + [0]):
        if not used:
            if y - top >= 6:
                yield ink.crop((0, top, ink.width, y))
            top = y + 1


def cells(line, width, start, count):
    result = []
    for x in range(start, start + count):
        cell = line.crop((x * width, 0, (x + 1) * width, line.height))
        box = cell.getbbox()
        result.append(cell.crop(box).tobytes() if box else b"")
    return result


def login(frame):
    # Only the login prompt starts with three copies of our five-letter host
    # label. Learn the font from that line so the test needs no OCR packages.
    for line in lines(frame):
        for width in (8, 9, 10, 12, 16):
            block = 5 * width
            if line.crop((0, 0, block, line.height)) != line.crop((block, 0, 2 * block, line.height)):
                continue
            letters = cells(line, width, 0, len(HOST) + 7)
            if (all(letters[:5]) and len(set(letters[:5])) == 5 and letters[:5] == letters[10:15]
                    and not letters[15] and all(letters[16:22])):
                return width, letters


def password_prompt(frame, width, letters):
    # Match 'a', 'o' and ':' learned from "vmlab... login:" and the adjacent
    # identical 's' shapes in "Password:" before sending a one-time password.
    for line in lines(frame):
        chars = cells(line, width, 0, 9)
        if (chars[1] == letters[3] and chars[5] == letters[17] and chars[8] == letters[21]
                and chars[2] == chars[3] and all(chars)):
            return True


def shell_prompt(frame, width, letters):
    return any(cells(line, width, len(USER) + 1, len(HOST)) == letters[:len(HOST)] for line in lines(frame))


def bar(frame, first, width):
    # A wide, solid horizontal band distinguishes the proof from colored text.
    for y in range(0, frame.height - 3, 3):
        red, green, blue = frame.getpixel((width, y))
        # Ubuntu's console palette uses mixed RGB values even for ANSI green.
        target, other = (green, blue) if first else (blue, green)
        if target > max(red, other) + 30 and frame.crop((width, y, 31 * width, y + 3)).getcolors(1):
            return True
    return False


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path, help="Ubuntu Server amd64 installer that has a guided recipe")
    iso = parser.parse_args().iso.resolve(strict=True)
    os.chdir(REPO)
    subprocess.run(["cargo", "build", "--locked", "-j4", "-p", "boxcraft-cli"], check=True)
    binary = Path(os.environ.get("CARGO_TARGET_DIR", "target")).resolve() / "debug/boxcraft-cli"
    subprocess.run([binary, "check"], check=True)
    guest = Guest(binary)
    try:
        guest.install(iso)
        marker = "marker" + secrets.token_hex(8)
        guest.boot(marker, True)
        guest.boot(marker, False)
    finally:
        guest.cleanup()
    print("Ubuntu Server guided installation and persistent login passed.")


if __name__ == "__main__":
    main()
