#!/usr/bin/env python3
"""Drive `boxcraft-cli remote` against a fake pvesh node. No real node, SSH server or network is used.

A stand-in named `ssh` is put first on PATH. It refuses the BoxCraft provider subsystem, as a
host without BoxCraft does, and answers the few `pvesh` requests BoxCraft sends with JSON written
by hand from the published API field descriptions (version 9.3.1). This checks BoxCraft's side
only: the words it sends, the grants and what it makes of the answers. It says nothing about how
a real node behaves.

    smoke-node.py CLI             run the checks
    smoke-node.py --stub DIR      only write the stand-in to DIR/bin/ssh, for the offscreen walk:
                                  PATH="DIR/bin:$PATH" BOXCRAFT_FAKE_NODE=DIR cargo test ... walk_the_desktop
"""
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

# No preferences file of the person running this decides what a new machine gets.
os.environ["BOXCRAFT_CONFIG_DIR"] = ""

STUB = r'''#!/usr/bin/env python3
import json, os, re, sys
root = os.environ["BOXCRAFT_FAKE_NODE"]
args = sys.argv[1:]
with open(os.path.join(root, "calls.log"), "a") as log:
    log.write(json.dumps(args) + "\n")
if "--" not in args:
    sys.exit(255)
words = args[args.index("--") + 2:]
if os.path.exists(os.path.join(root, "unreachable")):
    sys.stderr.write("ssh: connect to host lab port 22: Connection refused\n")
    sys.exit(255)
if "-s" in args:
    sys.stderr.write("fake ssh: subsystem request failed\n")
    sys.exit(255)
# The far shell would split one joined line. Anything it could misread fails the check.
line = " ".join(words)
if not re.fullmatch(r"[A-Za-z0-9/ -]+", line):
    sys.stderr.write("fake ssh: unsafe remote command\n")
    sys.exit(97)
words = line.split()
if words[:1] != ["pvesh"] or words[3:] != ["--output-format", "json"] or words[1] not in ("get", "create"):
    sys.exit(127)
state_path = os.path.join(root, "state.json")
state = json.load(open(state_path))
if "garbage" in state:
    sys.stdout.write(state["garbage"])
    sys.exit(0)
verb, path = words[1], words[2]
node = state["nodes"][0]["node"]
def vm(number):
    found = [vm for vm in state["vms"] if vm["vmid"] == int(number)]
    if not found:
        sys.stderr.write("fake pvesh: no such VM\n")
        sys.exit(2)
    return found[0]
out = None
if verb == "get" and path == "/version":
    out = {"release": "9.3", "repoid": "0123456789abcdef", "version": "9.3.1"}
elif verb == "get" and path == "/nodes":
    out = state["nodes"]
elif verb == "get" and path == "/nodes/%s/qemu" % node:
    out = state["vms"]
else:
    match = re.fullmatch(r"/nodes/%s/qemu/(\d+)/status/([a-z]+)" % node, path)
    if not match:
        sys.exit(2)
    machine, action = vm(match.group(1)), match.group(2)
    if verb == "get" and action == "current":
        out = dict(machine, ha={"managed": 0})
    elif verb == "create":
        if action == "start":
            machine.update(status="running", qmpstatus="running")
        elif action in ("shutdown", "stop"):
            machine.update(status="stopped")
            machine.pop("qmpstatus", None)
        elif action == "suspend":
            machine.update(qmpstatus="paused")
        elif action == "resume":
            machine.update(qmpstatus="running")
        elif action != "reset":
            sys.exit(2)
        json.dump(state, open(state_path, "w"))
        out = "UPID:%s:00000000:00000000:00000000:qm%s:%s:root@pam:" % (node, action, machine["vmid"])
if out is None:
    sys.exit(2)
json.dump(out, sys.stdout)
'''

# Made up for this test: two ordinary VMs, one unnamed, a template and a locked one.
STATE = {
    "nodes": [{"node": "lab1", "status": "online", "maxcpu": 8, "maxmem": 33554432000}],
    "vms": [
        {"vmid": 100, "name": "web", "status": "running", "qmpstatus": "running", "cpus": 4, "maxmem": 4294967296},
        {"vmid": 101, "status": "stopped", "cpus": 1, "maxmem": 536870912},
        {"vmid": 103, "name": "in-backup", "status": "running", "qmpstatus": "running", "lock": "backup", "cpus": 2,
         "maxmem": 2147483648},
        {"vmid": 900, "name": "base-image", "status": "stopped", "template": 1, "cpus": 1, "maxmem": 1073741824},
    ],
}


def resolve_stub_dir(raw: str) -> Path:
    resolved = os.path.realpath(raw)
    resolved_path = Path(resolved)
    allowed = (os.path.realpath(os.getcwd()), os.path.realpath(tempfile.gettempdir()))
    for base in allowed:
        prefix = base if base.endswith(os.sep) else base + os.sep
        if (resolved == base or resolved.startswith(prefix)) and resolved_path.is_relative_to(base):
            return resolved_path
    sys.exit("--stub DIR must be inside the current working directory or system temp directory")


def write_stub(root: Path) -> None:
    base = root.resolve()
    bin_dir = (base / "bin").resolve()
    stub = (bin_dir / "ssh").resolve()
    state = (base / "state.json").resolve()
    if not (stub.is_relative_to(base) and state.is_relative_to(base)):
        raise ValueError("stub paths must stay within root")
    bin_dir.mkdir(parents=True, exist_ok=True)
    stub.write_text(STUB)
    stub.chmod(0o755)
    state.write_text(json.dumps(STATE))


def main(cli):
    with tempfile.TemporaryDirectory(prefix="boxcraft-node-") as tmp:
        root = Path(tmp)
        write_stub(root)
        env = dict(os.environ, PATH=f"{root / 'bin'}{os.pathsep}{os.environ['PATH']}", BOXCRAFT_FAKE_NODE=str(root))
        log = root / "calls.log"

        def run(*args):
            return subprocess.run([cli, "remote", "lab", *args], env=env, capture_output=True, text=True, timeout=60)

        def ok(*args):
            done = run(*args)
            assert done.returncode == 0, (args, done.stderr)
            return json.loads(done.stdout)

        def refused(*args, text):
            done = run(*args)
            assert done.returncode != 0 and text in done.stderr, (args, done.stdout, done.stderr)

        def sent():
            return [json.loads(line) for line in log.read_text().splitlines()] if log.exists() else []

        def creates():
            return [call for call in sent() if "create" in call]

        host = ok("host")
        assert host["kind"] == "pvesh" and host["node"] == "lab1" and host["version"]["version"] == "9.3.1", host
        assert host["operations"]["power"] is False and host["verified_against_real_node"] is False, host
        assert "containers" in host["not_offered"], host
        first, second = sent()[0], sent()[1]
        assert "-s" in first and first[-1] == "boxcraft-provider", "the BoxCraft provider is asked first"
        assert second[-6:] == ["lab", "pvesh", "get", "/version", "--output-format", "json"], second
        for option in ("-oBatchMode=yes", "-oStrictHostKeyChecking=yes", "-oForwardAgent=no"):
            assert all(option in call for call in sent()), option
        assert ok("--allow-power", "host")["operations"]["power"] is True

        machines = ok("list")
        assert [vm["id"] for vm in machines] == [100, 101, 103, 900], machines
        assert machines[0] == {"id": 100, "name": "web", "state": "running", "cpus": 4, "memory_mib": 4096,
                               "template": False, "lock": None}, machines[0]
        assert machines[1]["name"] is None and machines[1]["state"] == "off", machines[1]
        assert machines[2]["lock"] == "backup" and machines[3]["template"] is True, machines

        assert ok("status", "100")["state"] == "running"
        refused("status", "99", text="VM number")
        refused("status", "100;id", text="VM number")
        assert run("status", "555").returncode != 0, "a VM the node does not have"

        # Nothing that changes a VM leaves this computer without the allowance and, for
        # stop and reset, the confirmation.
        refused("power", "100", "shutdown", text="--allow-power")
        refused("start", "101", text="--allow-power")
        refused("--allow-power", "power", "100", "off", text="--confirm")
        refused("--allow-power", "power", "100", "reset", text="--confirm")
        refused("--allow-power", "status", "00000000-0000-0000-0000-000000000001", text="BoxCraft provider")
        assert creates() == [], creates()

        def power(*args, state):
            ok("--allow-power", *args)
            assert ok("status", args[1])["state"] == state, args

        power("power", "100", "pause", state="paused")
        power("power", "100", "resume", state="running")
        power("power", "100", "shutdown", state="off")
        power("start", "100", state="running")
        power("power", "100", "reset", "--confirm", state="running")
        power("power", "100", "off", "--confirm", state="off")
        paths = [call[call.index("create") + 1] for call in creates()]
        assert paths == [f"/nodes/lab1/qemu/100/status/{action}"
                         for action in ("suspend", "resume", "shutdown", "start", "reset", "stop")], paths

        state = root / "state.json"
        cluster = dict(STATE, nodes=STATE["nodes"] + [{"node": "lab2", "status": "online"}])
        state.write_text(json.dumps(cluster))
        refused("list", text="several nodes")
        for node in ("lab1;reboot", "$(reboot)", "../etc", "-oProxyCommand=x"):
            state.write_text(json.dumps(dict(STATE, nodes=[{"node": node}])))
            before = len(sent())
            refused("list", text="does not accept")
            assert not any(node in " ".join(call) for call in sent()[before:]), "a refused name is never sent back"
        for garbage in ("", "not json", "<html>", "[" * 100000, '{"version":"9.3.1"}' + "x" * (2 << 20)):
            state.write_text(json.dumps({"garbage": garbage}))
            refused("list", text="did not answer as a pvesh node")
        state.write_text(json.dumps(STATE))
        (root / "unreachable").touch()
        before = len(sent())
        refused("host", text="refused the SSH connection")
        assert len(sent()) == before + 1, "a host SSH cannot reach is not asked for pvesh"
        done = run("host")
        assert "Connection refused" not in done.stderr and "--diagnostics" in done.stderr, done.stderr
        assert "Connection refused" in run("--diagnostics", "host").stderr
    print("pvesh node smoke passed against a fake node (no real node was used)")


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--stub":
        write_stub(resolve_stub_dir(sys.argv[2]))
    elif len(sys.argv) == 2:
        main(sys.argv[1])
    else:
        sys.exit(__doc__)
