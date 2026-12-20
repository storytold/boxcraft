"""Drive real, disposable guests on the private X server from capture-screenshots.sh."""

import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time

from PIL import Image, ImageChops, ImageGrab
from Xlib import X, XK, display
from Xlib.ext import xtest

TARGET = Path("target").resolve()
CACHE = TARGET / "screenshot-media"
SIZE = (1000, 700)


class Desktop:
    """All positions refer to the 1000 x 700 BoxCraft window at 1x scale."""

    def __init__(self, server, app, work, output):
        self.server = server
        self.app = app
        self.work = work
        self.output = output

    def frame(self):
        if self.app.poll() is not None:
            raise RuntimeError("BoxCraft closed during capture")
        return ImageGrab.grab(xdisplay="")

    def wait(self, state, ready, timeout=45):
        print(f"Waiting for {state}", flush=True)
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            time.sleep(0.2)
            frame = self.frame()
            if ready(frame):
                return
        frame.save(TARGET / "capture-failure.png")
        raise TimeoutError(f"Missing {state}. Inspect target/capture-failure.png")

    def move(self, x, y):
        xtest.fake_input(self.server, X.MotionNotify, x=x, y=y)
        self.server.sync()
        time.sleep(0.1)

    def click(self, x, y):
        self.move(x, y)
        for action in (X.ButtonPress, X.ButtonRelease):
            xtest.fake_input(self.server, action, 1)
            self.server.sync()
            time.sleep(0.15)

    def key(self, *names):
        codes = [self.server.keysym_to_keycode(XK.string_to_keysym(n)) for n in names]
        if not all(codes):
            raise ValueError(names)
        for action, keys in ((X.KeyPress, codes), (X.KeyRelease, reversed(codes))):
            for code in keys:
                xtest.fake_input(self.server, action, code)
                self.server.sync()
                time.sleep(0.08)

    def save(self, name):
        time.sleep(0.6)
        self.frame().save(self.output / f"{name}.png")

    def guest_png(self, name, size):
        self.key("Control_L", "Alt_L")
        self.click(344, 62)  # Screenshot
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            for source in (self.work / "Screenshots").glob("BoxCraft-*.png"):
                try:
                    with Image.open(source) as image:
                        image.load()
                        if image.size != size or image.convert("L").getextrema()[1] < 100:
                            raise RuntimeError(f"Unexpected {name} framebuffer {image.size}")
                except OSError:  # The app may still be writing the PNG.
                    continue
                shutil.copyfile(source, self.output / f"{name}.png")
                return
            time.sleep(0.2)
        raise TimeoutError(f"No guest screenshot for {name}")

    def boot(self, guest):
        def focus(_frame):
            for window in self.server.screen().root.query_tree().children:
                if window.get_wm_name() == "BoxCraft" and window.get_attributes().map_state == X.IsViewable:
                    window.set_input_focus(X.RevertToParent, X.CurrentTime)
                    self.server.sync()
                    return True
            return False

        self.wait("BoxCraft window", focus, 15)
        time.sleep(0.5)
        self.click(196, 60)  # Download ISO
        self.wait("catalog search field", lambda f: f.getpixel((929, 190))[0] > 54 and not blue(f, 749, 54))
        self.move(984, 525)
        time.sleep(3)  # The loading line shifts every row until the bundled list is ready.
        if guest == "debian":
            self.save("catalog")
        self.click(710, 192)  # Filter so Verify is always on the first row.
        # Newer Ubuntu Server releases also match "server". The screenshots use the 24.04.5 recipe.
        for letter in ("server 24.04.5" if guest == "ubuntu-server" else guest):
            self.key({" ": "space", ".": "period"}.get(letter, letter))
        time.sleep(1)  # The filtered list settles a frame after the last key.
        self.click(911, 311)  # Launch on the first matching row
        self.move(984, 525)
        self.wait("verified setup", lambda f: blue(f, 304, 554), 300 if guest == "ubuntu-server" else 120)
        if guest == "debian":
            self.save("guided-setup")
        if guest == "ubuntu-server":
            # Stop at review. Use a fresh inventory and never enter credentials.
            self.click(376, 560)  # Create and Install…
            self.wait("Ubuntu Server account review", lambda f: blue(f, 305, 182) and blue(f, 352, 560))
            self.move(984, 525)
            self.save("ubuntu-setup")
            return
        self.click(564, 560)  # Create and Preview
        self.wait("guest boot menu", lambda f: blue(f, 176, 147))
        time.sleep(0.6)
        self.click(490, 307)
        self.key("Down")
        self.key("Up")
        self.move(978, 390)
        self.save("guest-" + guest)
        self.key("Return")

    def debian(self):
        self.wait("graphical installer", lambda f: f.getpixel((460, 286))[0] > 235)
        self.click(247, 411)
        self.move(342, 410)
        self.key("Control_L", "Alt_L")
        self.click(67, 62)
        self.wait("paused frame", lambda f: blue(f, 437, 373))
        self.move(984, 478)
        self.save("paused")
        self.click(500, 371)
        self.wait("resumed installer", lambda f: f.getpixel((460, 286))[0] > 235)
        self.guest_png("debian-installer", (1280, 800))
        self.click(74, 25)
        self.wait("live preview", lambda f: f.getpixel((840, 230))[0] > 230)
        self.move(984, 525)
        self.save("manager")
        self.click(785, 59)  # Show console

    def freedos(self):
        # Green RAM drive status at the bottom of the pinned LiveCD's shell.
        def shell_ready(frame):
            red, green, _ = frame.crop((0, 579, 255, 614)).split()
            return ImageChops.subtract(green, red).getextrema()[1] > 130

        self.wait("FreeDOS shell", shell_ready)
        for command in ("cls", "ver", "dir"):
            for letter in command:
                self.key(letter)
            self.key("Return")
        time.sleep(0.7)
        self.guest_png("freedos-shell", (720, 400))

    def stop(self):
        self.click(873, 64)
        # The warning and the Cancel button change width with the theme and font.
        # Locate the destructive action on the confirmation row.
        def confirm(frame):
            row = frame.crop((0, 52, 990, 75))
            red, _, blue_channel = row.split()
            area = ImageChops.subtract(red, blue_channel).point(lambda value: 255 if value > 55 else 0).getbbox()
            if not area or area[2] - area[0] < 55:
                return False
            self.click((area[0] + area[2]) // 2, 63)
            return True

        self.wait("Power off now", confirm, 8)
        self.wait("powered-off manager", lambda f: blue(f, 739, 54))


def blue(frame, x, y):
    red, _, blue_value = frame.getpixel((x, y))
    return blue_value > red + 45 and blue_value > 75


def capture(bin_dir, ubuntu=False):
    if not Path(os.environ.get("XAUTHORITY", "")).parent.name.startswith("xvfb-run."):
        raise RuntimeError("Run scripts/capture-screenshots.sh under xvfb-run")
    server = display.Display()
    screen = server.screen()
    if (screen.width_in_pixels, screen.height_in_pixels) != SIZE:
        raise RuntimeError("Unexpected X display dimensions")
    cli = bin_dir / "boxcraft-cli"
    catalog = json.loads(subprocess.check_output([cli, "catalog"]))
    with tempfile.TemporaryDirectory(dir=TARGET) as scratch:
        root = Path(scratch)
        output = root / "images"
        output.mkdir()
        guests = ["debian", "freedos"]
        if ubuntu:
            guests.append("ubuntu-server")
        for guest in guests:
            item = next(entry for entry in catalog if entry["id"] == guest)
            source = CACHE / item["filename"]
            if not source.is_file() or source.is_symlink():
                raise FileNotFoundError(f"Missing {source}. Run with --download")
            work = root / guest
            work.mkdir()
            (work / "Media").mkdir()
            os.link(source, work / "Media" / source.name)
            # Leave the detected machine name available for the setup action.
            names = ["Debian" if guest == "ubuntu-server" else "Ubuntu Server", "Windows 11"]
            if guest != "freedos":
                names.append("FreeDOS")
            for name in names:
                subprocess.run([cli, "--library", "gui.json", "create", name, "--guest", name],
                               cwd=work, check=True, stdout=subprocess.DEVNULL)
            env = dict(os.environ, HOME=str(work), XDG_CONFIG_HOME=str(work / "config"),
                       XDG_DATA_HOME=str(work / "data"), XDG_CACHE_HOME=str(work / "cache"))
            app = subprocess.Popen([bin_dir / "boxcraft", "--library", "gui.json"],
                                   env=env, cwd=work, start_new_session=True)
            try:
                ui = Desktop(server, app, work, output)
                ui.boot(guest)
                if guest == "ubuntu-server":
                    if (work / "gui.json.machines").exists():
                        raise RuntimeError("Unexpected disk allocation during setup review")
                    continue
                if guest == "debian":
                    ui.debian()
                else:
                    ui.freedos()
                ui.stop()
            finally:
                # Include our QEMU child on timeout or interruption.
                try:
                    os.killpg(app.pid, signal.SIGTERM)
                except ProcessLookupError:
                    pass
                app.wait(timeout=10)
        result = TARGET / ("screenshots-" + root.name.removeprefix("tmp"))
        output.rename(result)
        print(f"Review the {len(list(result.glob('*.png')))} PNGs in {result.relative_to(TARGET.parent)} before copying them to docs/")


if __name__ == "__main__":
    capture(Path(sys.argv[1]), "--ubuntu" in sys.argv[2:])
