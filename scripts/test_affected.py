"""Compare the first-run preview selector with independent clean executions."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import affected

ALL = set(affected.CASES)
CLI = None


class Affected(unittest.TestCase):
    def setUp(self):
        if CLI is None:
            self.skipTest("pass the matching built CLI to scripts/test_affected.py")
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.fixtures = self.root / "fixtures"
        shutil.copytree(affected.FIXTURES, self.fixtures)
        self.session = affected.Session(CLI, self.fixtures)

    def compare(self, selected, reason=None, failures=()):
        actual = self.session.check()
        clean = affected.Session(self.session.cli, self.fixtures, cache=False).check()
        for report in (actual, clean):
            self.assertEqual(set(report["cases"]), ALL)
            self.assertEqual(report["ok"], not failures, report)
            self.assertEqual({k for k, v in report["cases"].items() if not v["ok"]},
                             set(failures), report)
        self.assertEqual({k for k, v in actual["cases"].items() if v["ran"]}, selected)
        for name, case in actual["cases"].items():
            self.assertEqual(case.get("error"), clean["cases"][name].get("error"))
            self.assertEqual(case["reasons"], [reason] if name in selected else [], name)
            self.assertTrue(clean["cases"][name]["ran"])
            self.assertEqual(clean["cases"][name]["reasons"], ["disabled"])

    def test_data_expected_failure_retry_and_repair(self):
        self.compare(ALL, "no_previous_pass")
        self.compare(set())
        data = self.fixtures / "pings.csv"
        info = data.stat()
        original = data.read_bytes()
        data.write_bytes(original.replace(b"40,45", b"40,91"))
        os.utime(data, ns=(info.st_atime_ns, info.st_mtime_ns))
        self.compare({data.name}, data.name, {data.name})
        self.compare({data.name}, "no_previous_pass", {data.name})
        data.write_bytes(original)
        self.compare({data.name}, "no_previous_pass")
        expected = self.fixtures / "multi-cell.expected.json"
        expected.write_text("[]")
        multi = {"multi-cell.csv", "multi-cell.parquet"}
        self.compare(multi, expected.name, multi)

    def test_shared_source_schema_policy_and_missing_fixture(self):
        self.compare(ALL, "no_previous_pass")
        source = self.fixtures / "main.geox"
        source.write_bytes(b"# comment\n" + source.read_bytes())
        self.compare(ALL, source.name)
        manifest = self.fixtures / "geox.toml"
        original = manifest.read_bytes()
        manifest.write_bytes(original.replace(b"lon =", b"lng ="))
        self.compare(ALL, manifest.name, ALL)
        manifest.write_bytes(original)
        self.compare(ALL, "no_previous_pass")
        manifest.write_bytes(original.replace(b'read_roots = ["."]', b'read_roots = ["other"]'))
        self.compare(ALL, manifest.name, ALL)
        manifest.write_bytes(original)
        self.compare(ALL, "no_previous_pass")
        manifest.rename(self.root / manifest.name)
        manifest.symlink_to(self.root / manifest.name)
        with self.assertRaises(ValueError):
            self.session.check()
        manifest.unlink()
        with self.assertRaises(ValueError):
            self.session.check()
        (self.root / manifest.name).rename(manifest)
        self.compare(ALL, "no_previous_pass")

    def test_binary_modes_unresolved_libraries_and_changed_pins(self):
        self.session.cli = self.root / "geox"
        shutil.copy2(CLI, self.session.cli)
        worker = self.root / "geox-worker"
        shutil.copy2(CLI.with_name(worker.name), worker)
        self.compare(ALL, "no_previous_pass")
        worker.chmod(worker.stat().st_mode ^ 0o0001)
        self.compare(ALL, "worker")
        # Failure to identify the runtime always causes a clean run. The
        # failure also invalidates the previous selection for the next round.
        with patch.object(affected, "LOADER", self.root / "absent"):
            self.compare(ALL, "unknown_build")
        self.compare(ALL, "no_previous_pass")
        for name in ("Cargo.lock", "rust-toolchain.toml", "scripts/setup-duckdb.sh"):
            (self.root / name).parent.mkdir(exist_ok=True)
            shutil.copy2(affected.ROOT / name, self.root / name)
        with patch.object(affected, "ROOT", self.root):
            self.compare(ALL, "pins")
            lock = self.root / "Cargo.lock"
            lock.write_bytes(lock.read_bytes() + b"\n")
            self.compare(ALL, "pins")
            lock.unlink()
            lock.symlink_to(lock)
            self.compare(ALL, "unknown_build")
        self.compare(ALL, "no_previous_pass")

    def test_unsupported_and_malformed_manifest_repair(self):
        self.compare(ALL, "no_previous_pass")
        manifest = self.fixtures / "geox.toml"
        original = manifest.read_bytes()
        for field in (br"\u0050olygon<OGC:CRS84>", b"FutureType"):
            manifest.write_bytes(original.replace(b"Float64?", field))
            self.compare(ALL, "outside_first_run", ALL)
        manifest.write_bytes(b"nested = " + b"[" * 2000 + b"]" * 2000)
        self.compare(ALL, "outside_first_run", ALL)
        manifest.write_bytes(original)
        self.compare(ALL, "no_previous_pass")
        source = self.fixtures / "main.geox"
        source.write_bytes(b"# spatial_join\n" + source.read_bytes())
        self.compare(ALL, "outside_first_run")
        self.compare(ALL, "outside_first_run")
        shutil.copy2(affected.FIXTURES / source.name, source)
        self.compare(ALL, "no_previous_pass")

    def test_watch_cli_symlink_loop(self):
        loop = self.root / "geox"
        loop.symlink_to(loop)
        proc = subprocess.run([sys.executable, affected.__file__, loop, "--watch"],
                              capture_output=True, input=b"\n", timeout=10)
        self.assertEqual(proc.returncode, 1)
        self.assertEqual(proc.stderr, b"")
        first, second = map(json.loads, proc.stdout.splitlines())
        for report in (first, second):
            self.assertFalse(report["ok"])
            self.assertIn("error", report)

    def test_preview_report_contract(self):
        files = affected.snapshot(self.fixtures)
        real = subprocess.run([CLI, "preview", "main.geox", "--limit", "2", "--json"],
                              cwd=self.fixtures, env={}, capture_output=True, check=True, timeout=30)
        for key, value in (("schema_version", True), ("version", 1), ("sampling", "input"),
                           ("requested_limit", 1), ("effective_limit", 1), ("returned", True)):
            with self.subTest(key=key):
                report = json.loads(real.stdout)
                section = report if key == "schema_version" else report["preview"]
                section[key] = value
                broken = subprocess.CompletedProcess(real.args, 0, json.dumps(report), b"")
                with patch.object(subprocess, "run", return_value=broken):
                    with self.assertRaises(ValueError):
                        affected.exercise(CLI, files, "pings.csv", affected.CASES["pings.csv"])

    def test_watch_rounds_and_exit(self):
        proc = subprocess.run([sys.executable, affected.__file__, CLI, "--watch"],
                              capture_output=True, input=b"\n", timeout=60, check=True)
        first, second = map(json.loads, proc.stdout.splitlines())
        self.assertTrue(all(v["ran"] for v in first["cases"].values()))
        self.assertFalse(any(v["ran"] for v in second["cases"].values()))


if __name__ == "__main__":
    CLI = Path(sys.argv.pop(1)).resolve(strict=True)
    unittest.main()
