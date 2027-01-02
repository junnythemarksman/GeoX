"""Synthetic checks for the delegated-parent preflight. No cgroups are modified."""

import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import cgroup_preflight as probe


class Preflight(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.parent = Path(temp.name)
        files = {
            "cgroup.controllers": "cpuset cpu io memory pids",
            "cgroup.subtree_control": "cpu memory pids",
            "cgroup.procs": "123456",
            "cgroup.threads": "123456",
            "cgroup.type": "domain",
            "cgroup.max.depth": "1",
            "cgroup.max.descendants": "max",
            "cpu.max": "max 100000",
            "memory.max": "1073741824",
            "memory.swap.max": "0",
            "pids.max": "128",
        }
        for name, value in files.items():
            (self.parent / name).write_text(value + "\n")

    def check_parent(self):
        with patch.object(probe, "is_cgroup2", return_value=True):
            result = probe.preflight(self.parent)
        self.assertEqual(result["enforcement"], "unverified")
        self.assertEqual(result["storage_quota"], "unverified")
        self.assertNotIn("123456", json.dumps(result))
        self.assertEqual(result["preflight"], "blocked" if result["issues"] else "plausible")
        return result

    def test_matching_names_on_ordinary_filesystem_do_not_suffice(self):
        cli = subprocess.run([sys.executable, "-B", probe.__file__, self.parent],
                             capture_output=True, check=False)
        self.assertEqual(cli.returncode, 1, cli.stderr)
        result = json.loads(cli.stdout)
        self.assertEqual(result["issues"], {"filesystem": "cgroup2_not_identified"})
        self.assertEqual(result["parent_readbacks"], {})

    def test_mountinfo_matches_device_and_type(self):
        records = (b"12 1 0:25 / /sys/fs/cgroup rw - tmpfs tmpfs rw\n"
                   b"13 1 0:250 / /different ro shared:3 - cgroup2 cgroup rw\n")
        with patch("builtins.open", return_value=io.BytesIO(records)):
            self.assertFalse(probe.is_cgroup2(os.makedev(0, 25)))
        with patch("builtins.open", return_value=io.BytesIO(records)):
            self.assertTrue(probe.is_cgroup2(os.makedev(0, 250)))

    def test_plausible_parent_is_unchanged_and_limits_remain_unverified(self):
        snapshot = {p.name: p.read_bytes() for p in self.parent.iterdir()}
        result = self.check_parent()
        self.assertEqual(result["issues"], {})
        self.assertEqual(result["parent_readbacks"]["cpu.max"], "max 100000")
        self.assertEqual(result["parent_readbacks"]["memory.swap.max"], "0")
        self.assertEqual({p.name: p.read_bytes() for p in self.parent.iterdir()}, snapshot)
        (self.parent / "cpu.max").write_text("20000 100000\n")
        result = self.check_parent()
        self.assertEqual(result["issues"], {})
        self.assertEqual(result["parent_readbacks"]["cpu.max"], "20000 100000")

    def test_read_only_mount_and_write_access_are_separate(self):
        with patch.object(os, "fstatvfs") as mount:
            mount.return_value.f_flag = os.ST_RDONLY
            self.assertEqual(self.check_parent()["issues"], {"mount": "read_only"})
        with patch.object(os, "access", side_effect=lambda path, *a, **kw: path != "cgroup.procs"):
            self.assertEqual(self.check_parent()["issues"], {"cgroup.procs": "no_write_access"})

    def test_missing_unreadable_and_malformed_are_distinct(self):
        (self.parent / "memory.max").unlink()
        (self.parent / "memory.swap.max").unlink()
        (self.parent / "memory.swap.max").symlink_to("cgroup.max.depth")
        (self.parent / "pids.max").write_text("-1\n")
        real_open = os.open

        def deny_cpu(name, flags, **kwargs):
            if name == "cpu.max":
                raise PermissionError
            return real_open(name, flags, **kwargs)

        with patch.object(os, "open", side_effect=deny_cpu):
            self.assertEqual(self.check_parent()["issues"], {
                "cpu.max": "unreadable", "memory.max": "missing",
                "memory.swap.max": "malformed", "pids.max": "malformed"})

    def test_controllers_must_be_available_and_enabled(self):
        (self.parent / "cgroup.controllers").write_text("cpu memory\n")
        (self.parent / "cgroup.subtree_control").write_text("\n")
        self.assertEqual(self.check_parent()["issues"], {
            "cgroup.controllers": {"missing_controllers": ["pids"]},
            "cgroup.subtree_control": {"missing_controllers": ["cpu", "memory", "pids"]}})

    def test_subtree_write_failure_survives_missing_controllers(self):
        (self.parent / "cgroup.subtree_control").write_text("memory pids\n")
        with patch.object(os, "access", side_effect=lambda name, *a, **kw: name != "cgroup.subtree_control"):
            self.assertEqual(self.check_parent()["issues"], {
                "cgroup.subtree_control.write_access": "no_write_access",
                "cgroup.subtree_control": {"missing_controllers": ["cpu"]}})

    def test_bad_readbacks_are_rejected(self):
        for name, invalid in [
            ("cpu.max", [b"max", b"1000 0", b"0 1000", b"max max", b"1\n2", b"10 20 30"]),
            ("memory.max", [b"1_000", b"+1", b"18446744073709551616", b"9" * 4097]),
            ("cgroup.controllers", [b"cpu cpu", b"+cpu", b"cpu\xff", b"cpu\npids"]),
        ]:
            for raw in invalid:
                with self.subTest(name=name, raw=raw[:30]), self.assertRaises(ValueError):
                    probe.parse(name, raw)

    def test_unsuitable_domain_and_zero_capacity(self):
        (self.parent / "cgroup.type").write_text("domain threaded\n")
        (self.parent / "cgroup.max.depth").write_text("0\n")
        (self.parent / "pids.max").write_text("0\n")
        self.assertEqual(self.check_parent()["issues"], {
            "cgroup.type": "requires_domain", "cgroup.max.depth": "zero_capacity",
            "pids.max": "zero_capacity"})


if __name__ == "__main__":
    unittest.main()
