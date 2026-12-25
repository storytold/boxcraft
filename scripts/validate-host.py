#!/usr/bin/env python3
"""Reproducible disposable physical-host hardware validation runner for BoxCraft.

Probes the local host's actual hypervisor, GPU/3D, and confinement capabilities (never inferring
readiness from OS alone), runs every applicable disposable real-guest and storage smoke lane in
isolated temporary libraries, and emits a structured JSON and/or Markdown report.

Usage:
    python3 scripts/validate-host.py target/debug/boxcraft-cli target/debug/boxcraft-server
    python3 scripts/validate-host.py --list
"""
from __future__ import annotations

import argparse
from dataclasses import asdict, dataclass
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import time
from typing import Callable

SCRIPTS_DIR = Path(__file__).resolve().parent


@dataclass
class LaneResult:
    name: str
    category: str
    boots_guest: bool
    status: str  # "passed" | "failed" | "skipped"
    duration_secs: float
    detail: str


@dataclass
class LaneSpec:
    name: str
    category: str
    boots_guest: bool
    platforms: tuple[str, ...]  # ("Linux", "Darwin", "Windows")
    requires_kvm_on_linux: bool
    requires_qemu_img: bool
    command: Callable[[Path, Path, bool], list[str]]


def _env_isolated() -> dict[str, str]:
    env = os.environ.copy()
    # Keep user preferences and host library config out of disposable validation runs.
    env["BOXCRAFT_CONFIG_DIR"] = ""
    return env


def _git_head() -> str:
    try:
        out = subprocess.run(
            ["git", "rev-parse", "--short", "HEAD"],
            cwd=SCRIPTS_DIR.parent,
            capture_output=True,
            text=True,
            timeout=10,
            check=True,
        )
        return out.stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return "unknown"


def _probe_json(cli: Path, args: list[str], timeout: int = 30) -> tuple[bool, dict | str]:
    try:
        done = subprocess.run(
            [str(cli), *args],
            env=_env_isolated(),
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )
    except (OSError, subprocess.SubprocessError) as exc:
        return False, str(exc)
    if done.returncode != 0:
        msg = (done.stderr or done.stdout).strip()
        return False, msg or f"exit status {done.returncode}"
    try:
        return True, json.loads(done.stdout)
    except json.JSONDecodeError as exc:
        return False, f"invalid JSON ({exc}): {done.stdout.strip()[:240]}"


def _script_cmd(script: str, *args: str) -> list[str]:
    return [sys.executable, str(SCRIPTS_DIR / script), *args]


def build_lanes() -> list[LaneSpec]:
    return [
        LaneSpec(
            name="provider-session",
            category="boot-and-isolation",
            boots_guest=True,
            platforms=("Linux", "Darwin"),
            requires_kvm_on_linux=True,
            requires_qemu_img=True,
            command=lambda cli, srv, skip_kvm: _script_cmd(
                "smoke-provider.py",
                str(cli),
                str(srv),
                *(["--skip-no-kvm"] if skip_kvm else []),
            ),
        ),
        LaneSpec(
            name="landlock-confinement",
            category="boot-and-isolation",
            boots_guest=True,
            platforms=("Linux",),
            requires_kvm_on_linux=True,
            requires_qemu_img=True,
            command=lambda cli, _srv, skip_kvm: _script_cmd(
                "smoke-landlock.py",
                str(cli),
                *(["--skip-no-kvm"] if skip_kvm else []),
            ),
        ),
        LaneSpec(
            name="network-isolation",
            category="networking",
            boots_guest=True,
            platforms=("Linux", "Darwin"),
            requires_kvm_on_linux=True,
            requires_qemu_img=True,
            command=lambda cli, _srv, skip_kvm: _script_cmd(
                "smoke-network-isolation.py",
                str(cli),
                *(["--skip-no-kvm"] if skip_kvm else []),
            ),
        ),
        LaneSpec(
            name="multidisk-snapshots",
            category="storage-and-snapshots",
            boots_guest=True,
            platforms=("Linux", "Darwin"),
            requires_kvm_on_linux=True,
            requires_qemu_img=True,
            command=lambda cli, _srv, _skip: _script_cmd("smoke-multidisk-snapshots.py", str(cli)),
        ),
        LaneSpec(
            name="disposable-overlays",
            category="storage-and-snapshots",
            boots_guest=True,
            platforms=("Linux", "Darwin"),
            requires_kvm_on_linux=True,
            requires_qemu_img=True,
            command=lambda cli, _srv, skip_kvm: _script_cmd(
                "smoke-disposable.py",
                str(cli),
                *(["--skip-no-kvm"] if skip_kvm else []),
            ),
        ),
        LaneSpec(
            name="remote-console",
            category="remote",
            boots_guest=True,
            platforms=("Linux", "Darwin"),
            requires_kvm_on_linux=True,
            requires_qemu_img=True,
            command=lambda cli, srv, skip_kvm: _script_cmd(
                "smoke-remote-console.py",
                str(cli),
                str(srv),
                *(["--skip-no-kvm"] if skip_kvm else []),
            ),
        ),
        LaneSpec(
            name="rest-api",
            category="remote",
            boots_guest=True,
            platforms=("Linux",),
            requires_kvm_on_linux=True,
            requires_qemu_img=True,
            command=lambda cli, _srv, skip_kvm: _script_cmd(
                "smoke-rest.py",
                str(cli),
                *(["--skip-no-kvm"] if skip_kvm else []),
            ),
        ),
        LaneSpec(
            name="vbox-snapshots",
            category="migration",
            boots_guest=True,
            platforms=("Linux", "Darwin"),
            requires_kvm_on_linux=False,
            requires_qemu_img=True,
            command=lambda cli, _srv, _skip: _script_cmd("smoke-vbox-snapshots.py", str(cli)),
        ),
        LaneSpec(
            name="appliance-import",
            category="migration",
            boots_guest=False,
            platforms=("Linux", "Darwin"),
            requires_kvm_on_linux=False,
            requires_qemu_img=True,
            command=lambda cli, _srv, _skip: _script_cmd("smoke-appliance.py", str(cli)),
        ),
        LaneSpec(
            name="ova-export",
            category="migration",
            boots_guest=False,
            platforms=("Linux", "Darwin"),
            requires_kvm_on_linux=False,
            requires_qemu_img=True,
            command=lambda cli, _srv, _skip: _script_cmd("smoke-ova-export.py", str(cli)),
        ),
        LaneSpec(
            name="disk-export",
            category="migration",
            boots_guest=False,
            platforms=("Linux", "Darwin"),
            requires_kvm_on_linux=False,
            requires_qemu_img=True,
            command=lambda cli, _srv, _skip: _script_cmd("smoke-disk-export.py", str(cli)),
        ),
        LaneSpec(
            name="vmware-import",
            category="migration",
            boots_guest=False,
            platforms=("Linux", "Darwin"),
            requires_kvm_on_linux=False,
            requires_qemu_img=True,
            command=lambda cli, _srv, _skip: _script_cmd("smoke-vmware-import.py", str(cli)),
        ),
        LaneSpec(
            name="node-provider",
            category="remote",
            boots_guest=False,
            platforms=("Linux", "Darwin"),
            requires_kvm_on_linux=False,
            requires_qemu_img=False,
            command=lambda cli, _srv, _skip: _script_cmd("smoke-node.py", str(cli)),
        ),
    ]


def _has_kvm() -> bool:
    kvm = Path("/dev/kvm")
    try:
        return kvm.is_char_device() and os.access(kvm, os.R_OK | os.W_OK)
    except OSError:
        return False


def run_lane(
    spec: LaneSpec,
    cli: Path,
    server: Path,
    system: str,
    allow_no_kvm: bool,
    timeout: int,
) -> LaneResult:
    if system not in spec.platforms:
        return LaneResult(
            name=spec.name,
            category=spec.category,
            boots_guest=spec.boots_guest,
            status="skipped",
            duration_secs=0.0,
            detail=f"lane targets {', '.join(spec.platforms)} (host is {system})",
        )
    if spec.requires_qemu_img and shutil.which("qemu-img") is None:
        return LaneResult(
            name=spec.name,
            category=spec.category,
            boots_guest=spec.boots_guest,
            status="skipped",
            duration_secs=0.0,
            detail="qemu-img is not installed on PATH",
        )
    if system == "Linux" and spec.requires_kvm_on_linux and not _has_kvm():
        if allow_no_kvm:
            return LaneResult(
                name=spec.name,
                category=spec.category,
                boots_guest=spec.boots_guest,
                status="skipped",
                duration_secs=0.0,
                detail="/dev/kvm is absent or inaccessible (--allow-no-kvm)",
            )
        return LaneResult(
            name=spec.name,
            category=spec.category,
            boots_guest=spec.boots_guest,
            status="failed",
            duration_secs=0.0,
            detail="/dev/kvm is absent or inaccessible (re-run with --allow-no-kvm only on virtualized runners)",
        )

    cmd = spec.command(cli, server, allow_no_kvm)
    started = time.monotonic()
    try:
        done = subprocess.run(
            cmd,
            env=_env_isolated(),
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )
    except subprocess.TimeoutExpired:
        return LaneResult(
            name=spec.name,
            category=spec.category,
            boots_guest=spec.boots_guest,
            status="failed",
            duration_secs=round(time.monotonic() - started, 2),
            detail=f"timed out after {timeout}s",
        )
    except OSError as exc:
        return LaneResult(
            name=spec.name,
            category=spec.category,
            boots_guest=spec.boots_guest,
            status="failed",
            duration_secs=round(time.monotonic() - started, 2),
            detail=str(exc),
        )

    elapsed = round(time.monotonic() - started, 2)
    combined = "\n".join(part.strip() for part in (done.stdout, done.stderr) if part.strip())
    tail = combined.splitlines()[-1] if combined else "ok"
    if done.returncode == 0:
        return LaneResult(
            name=spec.name,
            category=spec.category,
            boots_guest=spec.boots_guest,
            status="passed",
            duration_secs=elapsed,
            detail=tail[:200],
        )
    return LaneResult(
        name=spec.name,
        category=spec.category,
        boots_guest=spec.boots_guest,
        status="failed",
        duration_secs=elapsed,
        detail=f"exit {done.returncode}: {tail[:240]}",
    )


def render_markdown(report: dict) -> str:
    host = report["host_probe"] if isinstance(report["host_probe"], dict) else {}
    qemu = host.get("qemu") if isinstance(host.get("qemu"), dict) else {}
    lines = [
        f"## Hardware validation run ({report['timestamp_utc']})",
        "",
        f"- **Host:** `{report['os']}` / `{report['arch']}` (kernel `{report['release']}`)",
        f"- **Commit:** `{report['commit']}`",
        f"- **Backend:** `{host.get('backend', 'unknown')}` (`{host.get('status', 'unknown')}`)",
        f"- **QEMU:** `{qemu.get('version', 'not found')}` (seccomp: `{qemu.get('seccomp_sandbox')}`, landlock: `{qemu.get('landlock_sandbox')}`)",
        f"- **Empty VM check (`boxcraft-cli check`):** `{report['vm_check']['status']}`",
        "",
        "| Lane | Category | Boots guest | Status | Duration (s) | Detail |",
        "| --- | --- | --- | --- | ---: | --- |",
    ]
    for lane in report["lanes"]:
        detail = str(lane["detail"]).replace("|", "/").replace("\n", " ")
        lines.append(
            f"| `{lane['name']}` | {lane['category']} | {'yes' if lane['boots_guest'] else 'no'} "
            f"| **{lane['status']}** | {lane['duration_secs']:.2f} | {detail} |"
        )
    summary = report["summary"]
    lines.extend(
        [
            "",
            f"**Summary:** {summary['passed']} passed, {summary['failed']} failed, {summary['skipped']} skipped "
            f"({summary['guest_boot_passed']} real-guest lanes passed).",
        ]
    )
    return "\n".join(lines) + "\n"


def main(argv: list[str] | None = None) -> int:
    lanes = build_lanes()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", nargs="?", type=Path, help="Path to boxcraft-cli binary")
    parser.add_argument("server", nargs="?", type=Path, help="Path to boxcraft-server binary")
    parser.add_argument("--list", action="store_true", help="List available validation lanes and exit")
    parser.add_argument("--lane", action="append", default=[], help="Run only the named lane (repeatable)")
    parser.add_argument(
        "--allow-no-kvm",
        action="store_true",
        help="Mark KVM-dependent lanes as skipped rather than failed when /dev/kvm is absent",
    )
    parser.add_argument("--timeout", type=int, default=300, help="Per-lane timeout in seconds (default: 300)")
    parser.add_argument("--json-out", type=Path, help="Write structured JSON report to this path")
    parser.add_argument("--markdown-out", type=Path, help="Write Markdown table report to this path")
    args = parser.parse_args(argv)

    if args.list:
        for spec in lanes:
            kind = "real-guest" if spec.boots_guest else "storage/api"
            print(f"{spec.name:24s} [{spec.category:21s}] ({kind}) platforms={','.join(spec.platforms)}")
        return 0

    if not args.cli or not args.server:
        parser.error("Provide paths to boxcraft-cli and boxcraft-server (or pass --list).")
    cli = args.cli.resolve(strict=True)
    server = args.server.resolve(strict=True)
    if not cli.is_file() or not server.is_file():
        raise SystemExit("Both cli and server arguments must point to executable files.")

    selected = lanes
    if args.lane:
        wanted = set(args.lane)
        known = {spec.name for spec in lanes}
        unknown = sorted(wanted - known)
        if unknown:
            raise SystemExit(f"Unknown lane(s): {', '.join(unknown)}")
        selected = [spec for spec in lanes if spec.name in wanted]

    system = platform.system()
    host_ok, host_probe = _probe_json(cli, ["host"])
    check_ok, check_data = _probe_json(cli, ["check"])
    gpu_ok, gpu_data = _probe_json(cli, ["gpu-readiness"])
    readiness_3d_ok, readiness_3d = (
        _probe_json(cli, ["3d-readiness"])
        if system == "Linux"
        else (True, {"skipped": f"3d-readiness is Linux-only (host is {system})"})
    )

    results: list[LaneResult] = []
    for spec in selected:
        res = run_lane(spec, cli, server, system, args.allow_no_kvm, args.timeout)
        results.append(res)
        print(f"[{res.status.upper():7s}] {res.name:24s} ({res.duration_secs:5.2f}s) {res.detail}", flush=True)

    passed = sum(1 for r in results if r.status == "passed")
    failed = sum(1 for r in results if r.status == "failed")
    skipped = sum(1 for r in results if r.status == "skipped")
    guest_boot_passed = sum(1 for r in results if r.status == "passed" and r.boots_guest)

    report = {
        "schema_version": 1,
        "timestamp_utc": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "commit": _git_head(),
        "os": system,
        "arch": platform.machine(),
        "release": platform.release(),
        "host_probe_ok": host_ok,
        "host_probe": host_probe,
        "vm_check": {"status": "passed" if check_ok else "failed", "output": check_data},
        "gpu_readiness": {"ok": gpu_ok, "output": gpu_data},
        "readiness_3d": {"ok": readiness_3d_ok, "output": readiness_3d},
        "lanes": [asdict(r) for r in results],
        "summary": {
            "passed": passed,
            "failed": failed,
            "skipped": skipped,
            "guest_boot_passed": guest_boot_passed,
        },
    }

    md = render_markdown(report)
    if args.json_out:
        args.json_out.parent.mkdir(parents=True, exist_ok=True)
        args.json_out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    if args.markdown_out:
        args.markdown_out.parent.mkdir(parents=True, exist_ok=True)
        args.markdown_out.write_text(md, encoding="utf-8")

    print()
    print(md, end="")
    return 0 if (host_ok and failed == 0) else 1


if __name__ == "__main__":
    raise SystemExit(main())
