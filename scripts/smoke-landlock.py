#!/usr/bin/env python3
"""Live KVM verification of Linux QEMU seccomp + Landlock confinement.

Requires Linux x86-64 with /dev/kvm, qemu-system-x86_64, qemu-img and a Landlock-enabled kernel.
Usage: python3 scripts/smoke-landlock.py [path/to/boxcraft-cli]
"""
from __future__ import annotations

import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def run_cli(cli: str, env: dict[str, str], *args: str, stdin: str | None = None) -> dict:
    proc = subprocess.run([cli, *args], env=env, input=stdin, capture_output=True, text=True)
    if proc.returncode != 0:
        raise RuntimeError(f"CLI failed {args}: stdout={proc.stdout!r} stderr={proc.stderr!r}")
    return json.loads(proc.stdout)


def qmp_call(sock_path: Path, cmd: dict) -> dict:
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
        sock.settimeout(5)
        sock.connect(str(sock_path))
        stream = sock.makefile("rwb", buffering=0)
        greeting = json.loads(stream.readline())
        assert "QMP" in greeting, greeting
        stream.write(b'{"execute":"qmp_capabilities"}\n')
        caps = json.loads(stream.readline())
        assert "return" in caps, caps
        stream.write((json.dumps(cmd) + "\n").encode())
        while True:
            msg = json.loads(stream.readline())
            if "return" in msg or "error" in msg:
                return msg


def assert_denied(resp: dict, label: str) -> None:
    desc = resp.get("error", {}).get("desc", "")
    assert "error" in resp and "Permission denied" in desc, f"{label}: expected Permission denied, got {resp}"


def main() -> int:
    cli = sys.argv[1] if len(sys.argv) > 1 else shutil.which("boxcraft-cli") or "target/debug/boxcraft-cli"
    env = os.environ.copy()
    env["BOXCRAFT_CONFIG_DIR"] = ""

    host = run_cli(cli, env, "host")
    qemu = host.get("qemu") or {}
    assert qemu.get("seccomp_sandbox") is True, f"Expected seccomp_sandbox=true: {host}"
    assert qemu.get("landlock_sandbox") is True, f"Expected landlock_sandbox=true: {host}"

    with tempfile.TemporaryDirectory(prefix="boxcraft-smoke-landlock-") as tmp_str:
        tmp = Path(tmp_str)
        lib = tmp / "lab.json"
        secret_dir = tmp / "secret"
        ro_share = tmp / "ro-share"
        rw_share = tmp / "rw-share"
        for folder in (secret_dir, ro_share, rw_share):
            folder.mkdir()
        secret_file = secret_dir / "key.txt"
        secret_file.write_text("PRIVATE-KEY-MATERIAL\n")
        (ro_share / "readme.txt").write_text("shared-readonly\n")

        vm_a = run_cli(
            cli, env, "--library", str(lib), "create", "ConfinedA",
            "--cpus", "1", "--memory-mib", "256", "--disk-gib", "1", "--firmware", "bios",
        )["id"]
        vm_b = run_cli(
            cli, env, "--library", str(lib), "create", "SiblingB",
            "--cpus", "1", "--memory-mib", "256", "--disk-gib", "1", "--firmware", "bios",
        )["id"]
        run_cli(cli, env, "--library", str(lib), "disk", vm_a)
        run_cli(cli, env, "--library", str(lib), "disk", vm_b)
        run_cli(
            cli, env, "--library", str(lib), "share", vm_a,
            "--folder", f"docs={ro_share}", "--folder", f"work:rw={rw_share}",
        )

        dir_a = tmp / "lab.json.machines" / vm_a
        dir_b = tmp / "lab.json.machines" / vm_b
        started: list[str] = []
        try:
            run_cli(cli, env, "--library", str(lib), "start", vm_a)
            started.append(vm_a)
            pid = int((dir_a / "qemu.pid").read_text().strip())
            status_lines = Path(f"/proc/{pid}/status").read_text().splitlines()
            nnp = next(line for line in status_lines if line.startswith("NoNewPrivs:"))
            sec = next(line for line in status_lines if line.startswith("Seccomp:"))
            assert nnp.endswith("\t1"), nnp
            assert sec.endswith("\t2"), sec

            inside = dir_a / "inside.ppm"
            res_ok = qmp_call(dir_a / "commands", {"execute": "screendump", "arguments": {"filename": str(inside)}})
            assert "return" in res_ok and inside.is_file(), res_ok

            escape = secret_dir / "escape.ppm"
            assert_denied(
                qmp_call(dir_a / "commands", {"execute": "screendump", "arguments": {"filename": str(escape)}}),
                "write outside VM dir",
            )
            assert not escape.exists()

            assert_denied(
                qmp_call(
                    dir_a / "commands",
                    {
                        "execute": "blockdev-add",
                        "arguments": {
                            "driver": "file",
                            "node-name": "evil-sib",
                            "read-only": True,
                            "filename": str(dir_b / "disk.qcow2"),
                        },
                    },
                ),
                "read sibling VM disk",
            )
            assert_denied(
                qmp_call(
                    dir_a / "commands",
                    {
                        "execute": "blockdev-add",
                        "arguments": {
                            "driver": "file",
                            "node-name": "evil-key",
                            "read-only": True,
                            "filename": str(secret_file),
                        },
                    },
                ),
                "read secret file",
            )

            ro_read = qmp_call(
                dir_a / "commands",
                {
                    "execute": "blockdev-add",
                    "arguments": {
                        "driver": "file",
                        "node-name": "ro-ok",
                        "read-only": True,
                        "filename": str(ro_share / "readme.txt"),
                    },
                },
            )
            assert "return" in ro_read, ro_read
            assert_denied(
                qmp_call(
                    dir_a / "commands",
                    {"execute": "screendump", "arguments": {"filename": str(ro_share / "blocked.ppm")}},
                ),
                "write to read-only share",
            )
            rw_write = qmp_call(
                dir_a / "commands",
                {"execute": "screendump", "arguments": {"filename": str(rw_share / "allowed.ppm")}},
            )
            assert "return" in rw_write and (rw_share / "allowed.ppm").is_file(), rw_write

            run_cli(cli, env, "--library", str(lib), "power", vm_a, "off", "--confirm")
            started.remove(vm_a)
            time.sleep(0.5)
            print("smoke-landlock: PASS (BIOS KVM + seccomp + Landlock VM/sibling/share barriers verified)")
            return 0
        finally:
            for vid in list(started):
                try:
                    subprocess.run(
                        [cli, "--library", str(lib), "power", vid, "off", "--confirm"],
                        env=env,
                        capture_output=True,
                        timeout=10,
                    )
                except (OSError, subprocess.SubprocessError):
                    pass


if __name__ == "__main__":
    raise SystemExit(main())
