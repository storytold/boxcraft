#!/usr/bin/env python3
"""Synthetic unit tests for scripts/validate-host.py (no hypervisor required)."""
from __future__ import annotations

import importlib.util
from pathlib import Path
import sys
import unittest
from unittest import mock

SCRIPT = Path(__file__).resolve().parent / "validate-host.py"
SPEC = importlib.util.spec_from_file_location("validate_host", SCRIPT)
assert SPEC and SPEC.loader
validate_host = importlib.util.module_from_spec(SPEC)
sys.modules["validate_host"] = validate_host
SPEC.loader.exec_module(validate_host)


class ValidateHostTests(unittest.TestCase):
    def test_every_lane_points_to_an_existing_smoke_script(self) -> None:
        lanes = validate_host.build_lanes()
        names = [lane.name for lane in lanes]
        self.assertEqual(len(names), len(set(names)), "duplicate lane names")
        self.assertGreaterEqual(len(lanes), 10)
        cli, server = Path("/tmp/cli"), Path("/tmp/server")
        for lane in lanes:
            cmd = lane.command(cli, server, False)
            self.assertEqual(cmd[0], sys.executable)
            script = Path(cmd[1])
            self.assertTrue(script.is_file(), f"missing script for lane {lane.name}: {script}")

    def test_unsupported_platform_lane_is_honestly_skipped(self) -> None:
        landlock = next(lane for lane in validate_host.build_lanes() if lane.name == "landlock-confinement")
        result = validate_host.run_lane(landlock, Path("/tmp/cli"), Path("/tmp/srv"), "Darwin", False, 30)
        self.assertEqual(result.status, "skipped")
        self.assertIn("Darwin", result.detail)

    def test_missing_kvm_fails_unless_allow_no_kvm_is_explicitly_set(self) -> None:
        provider = next(lane for lane in validate_host.build_lanes() if lane.name == "provider-session")
        with mock.patch.object(validate_host, "_has_kvm", return_value=False), mock.patch.object(
            validate_host.shutil, "which", return_value="/usr/bin/qemu-img"
        ):
            failed = validate_host.run_lane(provider, Path("/tmp/cli"), Path("/tmp/srv"), "Linux", False, 30)
            self.assertEqual(failed.status, "failed")
            self.assertIn("/dev/kvm", failed.detail)

            skipped = validate_host.run_lane(provider, Path("/tmp/cli"), Path("/tmp/srv"), "Linux", True, 30)
            self.assertEqual(skipped.status, "skipped")
            self.assertIn("--allow-no-kvm", skipped.detail)

    def test_markdown_renderer_escapes_pipes_and_summarizes_counts(self) -> None:
        report = {
            "timestamp_utc": "2026-12-25T00:00:00Z",
            "commit": "abc1234",
            "os": "Linux",
            "arch": "x86_64",
            "release": "6.12.0",
            "host_probe": {
                "backend": "KVM",
                "status": "available",
                "qemu": {
                    "version": "QEMU 11.1",
                    "seccomp_sandbox": True,
                    "landlock_sandbox": True,
                },
            },
            "vm_check": {"status": "passed", "output": {}},
            "lanes": [
                {
                    "name": "provider-session",
                    "category": "boot-and-isolation",
                    "boots_guest": True,
                    "status": "passed",
                    "duration_secs": 1.25,
                    "detail": "ok | verified",
                }
            ],
            "summary": {"passed": 1, "failed": 0, "skipped": 0, "guest_boot_passed": 1},
        }
        md = validate_host.render_markdown(report)
        self.assertIn("`provider-session`", md)
        self.assertIn("ok / verified", md)
        self.assertIn("1 passed, 0 failed, 0 skipped (1 real-guest lanes passed)", md)


if __name__ == "__main__":
    unittest.main()
