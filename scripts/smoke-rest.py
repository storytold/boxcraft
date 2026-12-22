#!/usr/bin/env python3
"""Exercise the local REST API with real requests, optionally with a disposable KVM guest."""

import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import platform
import shutil
import socket
import stat
import subprocess
import tempfile
import time
from uuid import UUID

# No preferences file of the person running this decides what a new machine gets.
os.environ["BOXCRAFT_CONFIG_DIR"] = ""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("--skip-no-kvm", action="store_true", help="Run the checks without a guest, then skip only if KVM is absent.")
    args = parser.parse_args()
    cli = args.cli.resolve(strict=True)
    work = Path(tempfile.mkdtemp(prefix="boxcraft-rest-smoke-")).resolve(strict=True)
    library, token_file, log = work / "library.json", work / "token", work / "server.log"
    started = False
    machine = None

    def local(*command):
        done = subprocess.run([cli, "--library", library, *command], capture_output=True, text=True, timeout=30, check=True)
        return json.loads(done.stdout)

    @contextmanager
    def server(*flags, port=0):
        with open(log, "ab") as errors:
            process = subprocess.Popen([cli, "--library", library, "rest", "--port", str(port), "--token-file", token_file, *flags],
                                       stdout=subprocess.PIPE, stderr=errors, text=True)
        try:
            line = process.stdout.readline()
            assert line, "The server did not start"
            started_on = json.loads(line)
            assert started_on["token_file"] == str(token_file)
            host, _, bound = started_on["listening"].removeprefix("http://").partition(":")
            assert host == "127.0.0.1"
            token = token_file.read_text().strip()
            assert token not in line and len(token) == 64

            def call(method, path, body=None, *, auth=f"Bearer {token}", host=f"127.0.0.1:{bound}", extra=(), pace=None):
                lines = [f"{method} {path} HTTP/1.1", f"Host: {host}", *extra]
                if auth:
                    lines.append(f"Authorization: {auth}")
                payload = b"" if body is None else (body if isinstance(body, bytes) else json.dumps(body).encode())
                if body is not None:
                    lines += ["Content-Type: application/json", f"Content-Length: {len(payload)}"]
                request = ("\r\n".join(lines) + "\r\n\r\n").encode() + payload
                with socket.create_connection(("127.0.0.1", int(bound)), timeout=30) as connection:
                    try:
                        if pace:
                            # A client that sends one byte and then stalls.
                            connection.sendall(request[:1])
                        else:
                            connection.sendall(request)
                    except OSError:
                        pass  # The server may answer and close before a refused body is fully sent.
                    reply = b""
                    while chunk := connection.recv(65536):
                        reply += chunk
                head, _, text = reply.partition(b"\r\n\r\n")
                assert token.encode() not in reply
                return int(head.split()[1]), json.loads(text)

            call.port, call.pid, call.token = int(bound), process.pid, token
            yield call
        finally:
            process.terminate()
            process.wait(timeout=10)
            process.stdout.close()

    def wait_state(call, expected):
        state = None
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            status, reply = call("GET", f"/v1/machines/{machine}/state")
            assert status == 200, reply
            state = reply["state"]
            if state == expected:
                return
            time.sleep(0.2)
        raise AssertionError(f"Still {state!r}; expected {expected!r}")

    try:
        create = ("--architecture", "x86_64", "--firmware", "bios", "--memory-mib", "256", "--disk-gib", "1")
        machine = str(UUID(local("create", "REST fixture", *create)["id"]))
        other = str(UUID(local("create", "Hidden", *create)["id"]))
        off = {"action": "off", "confirm": True}

        with server() as call:
            if os.name == "posix":
                assert stat.S_IMODE(token_file.stat().st_mode) == 0o600
            # Every refusal below is a real request to the running server.
            assert call("GET", "/v1/machines", auth=None)[0] == 401
            assert call("GET", "/v1/machines", auth="Bearer " + "0" * 64)[0] == 401
            assert call("GET", "/v1/machines", auth=call.token)[0] == 401
            assert call("GET", "/v1/machines", host="attacker.example")[0] == 403
            assert call("GET", "/v1/machines", host=f"attacker.example:{call.port}")[0] == 403
            assert call("GET", "/v1/machines", extra=["Origin: http://localhost"])[0] == 403
            assert call("POST", f"/v1/machines/{machine}/power", off, extra=["Origin: https://attacker.example"])[0] == 403
            status, listed = call("GET", "/v1/machines", host=f"localhost:{call.port}")
            assert status == 200 and {row["id"] for row in listed["machines"]} == {machine, other}, listed
            assert call("GET", "/v1/host")[1]["os"]
            assert call("GET", f"/v1/machines/{machine}")[1]["config"]["name"] == "REST fixture"
            assert call("GET", f"/v1/machines/{machine}/state")[1]["state"] == "off"
            assert call("GET", f"/v1/machines/{machine}/activity")[0] == 409
            assert call("POST", f"/v1/machines/{machine}/start")[0] == 403
            assert call("POST", f"/v1/machines/{machine}/power", off)[0] == 403
            assert call("POST", f"/v1/machines/{machine}/power", b"x" * 100_000)[0] == 413
            assert call("GET", "/v1/machines/../../etc/passwd")[0] == 404
            assert call("GET", "/v1/screenshots")[0] == 404
            began = time.monotonic()
            assert call("GET", "/v1/machines", pace=True)[0] == 408
            assert 5 < time.monotonic() - began < 20
            assert call("GET", "/v1/machines")[0] == 200
            # A second server must not share or move off the taken port.
            second = subprocess.run([cli, "--library", library, "rest", "--port", str(call.port), "--token-file", token_file],
                                    capture_output=True, text=True, timeout=10)
            assert second.returncode != 0 and "127.0.0.1" in second.stderr and call.token not in second.stderr
            if platform.system() == "Linux":
                assert call.token.encode() not in Path(f"/proc/{call.pid}/cmdline").read_bytes()
                if shutil.which("ss"):
                    listeners = subprocess.run(["ss", "-Hltnp"], capture_output=True, text=True, check=True).stdout
                    ours = [row.split()[3] for row in listeners.splitlines() if f"pid={call.pid}," in row]
                    assert ours == [f"127.0.0.1:{call.port}"], listeners

        with server("--machine", machine, "--allow-write") as call:
            assert [row["id"] for row in call("GET", "/v1/machines")[1]["machines"]] == [machine]
            unknown = call("GET", "/v1/machines/00000000-0000-0000-0000-000000000000")
            assert unknown[0] == 404
            for method, tail, body in (("GET", "", None), ("GET", "/state", None), ("POST", "/start", None), ("POST", "/power", off)):
                assert call(method, f"/v1/machines/{other}{tail}", body) == unknown, tail
            assert call("POST", f"/v1/machines/{machine}/power", {"action": "off"})[0] == 400
            assert call("POST", f"/v1/machines/{machine}/power", {"action": "reset", "confirm": "yes"})[0] == 400
        print("REST token, Host, Origin, size, timeout, port, read-only, confirm and machine scope checks passed.", flush=True)

        kvm = Path("/dev/kvm")
        if platform.system() != "Linux" or platform.machine() != "x86_64" or not kvm.is_char_device():
            if args.skip_no_kvm:
                print("::warning::SKIPPED REST power actions on a guest: no Linux x86-64 KVM device.")
                return
            raise RuntimeError("Power actions require Linux x86-64 and /dev/kvm; only the checks without a guest ran.")
        assert os.access(kvm, os.R_OK | os.W_OK), "Runner account cannot access /dev/kvm"
        local("check")
        local("disk", machine)
        disk = library.with_name("library.json.machines") / machine / "disk.qcow2"
        assert disk.is_file() and disk.resolve(strict=True) == disk and disk.stat().st_nlink == 1
        fixture = Path(__file__).resolve().with_name("boot-disk-test.S")
        subprocess.run(["as", "--32", "--defsym", "BOXCRAFT_KEYS=1", fixture, "-o", "disk.o"], cwd=work, check=True, timeout=20)
        subprocess.run(["ld", "-m", "elf_i386", "--oformat", "binary", "-Ttext", "0x7c00", "disk.o", "-o", "disk.bin"],
                       cwd=work, check=True, timeout=20)
        subprocess.run(["qemu-io", "-f", "qcow2", "-c", "write -q -s disk.bin 0 512", "-c", "write -q -P 0xa5 512 512", disk],
                       cwd=work, check=True, timeout=20)

        with server("--allow-write") as call:
            started = True
            status, reply = call("POST", f"/v1/machines/{machine}/start")
            assert status == 200, reply
            wait_state(call, "running")
            assert call("POST", f"/v1/machines/{machine}/start")[0] == 409
            assert call("GET", f"/v1/machines/{machine}/activity")[1]["activity"]["memory_bytes"] == 256 * 1024 * 1024
            assert call("POST", f"/v1/machines/{machine}/power", {"action": "off"})[0] == 400
            assert call("POST", f"/v1/machines/{machine}/power", {"action": "pause"})[0] == 200
            wait_state(call, "paused")
        with server() as call:
            # The guest outlives the server, and a server without the grant cannot touch it.
            assert call("GET", f"/v1/machines/{machine}/state")[1]["state"] == "paused"
            assert call("POST", f"/v1/machines/{machine}/power", off)[0] == 403
            assert call("GET", f"/v1/machines/{machine}/state")[1]["state"] == "paused"
        with server("--machine", machine, "--allow-write") as call:
            assert call("POST", f"/v1/machines/{machine}/power", {"action": "resume"})[0] == 200
            wait_state(call, "running")
            assert call("POST", f"/v1/machines/{machine}/power", off)[0] == 200
            wait_state(call, "off")
            started = False
        assert token_file.read_text().strip() not in log.read_text()
        print("REST start, activity, pause, resume and confirmed power-off on a KVM guest passed.")
    finally:
        if started:
            subprocess.run([cli, "--library", library, "power", machine, "off", "--confirm"], timeout=20)
            deadline = time.monotonic() + 20
            while local("status", machine)["state"] != "off":
                if time.monotonic() > deadline:
                    raise RuntimeError(f"The guest is still running. Retaining {work}")
                time.sleep(0.2)
        shutil.rmtree(work)


if __name__ == "__main__":
    main()
