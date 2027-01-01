"""Run with python3 -B benchmarks/test_first_run.py /path/to/geox."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import first_run

CLI = Path("target/debug/geox")


def snapshot():
    return {
        p.name: (p.stat().st_mtime_ns, first_run.digest(p))
        for p in first_run.FIXTURES.iterdir() if p.is_file()
    }


class BenchmarkTests(unittest.TestCase):
    def test_real_samples_leave_the_checkout_unchanged(self):
        before = snapshot()
        report = first_run.benchmark(CLI, 2)
        self.assertEqual(snapshot(), before)
        self.assertTrue(report["ok"], report)
        self.assertEqual((report["passed"], report["failed"], report["unattempted"]), (2, 0, 0))
        first, second = report["samples"]
        for key in ("counts", "plan_hash", "output_hash", "versions"):
            self.assertEqual(first[key], second[key])
        for sample in report["samples"]:
            self.assertEqual(set(sample["wall_ns"]), {
                "version", "skill", "search", "example", "format", "check", "plan", "preview", "run",
            })
            self.assertGreaterEqual(sample["total_ns"], sum(sample["wall_ns"].values()))

    def test_missing_executable_fails_before_samples(self):
        with tempfile.TemporaryDirectory() as root:
            report = first_run.benchmark(Path(root) / "missing", 2)
        self.assertFalse(report["ok"])
        self.assertEqual(report["unattempted"], 2)
        self.assertIn("setup_error", report)
        self.assertNotIn(root, json.dumps(report))

    def test_failed_command_exits_nonzero_and_redacts_output(self):
        with tempfile.TemporaryDirectory() as root:
            cli = Path(root) / "geox"
            cli.write_text("#!/bin/sh\necho private-stdout\necho private-stderr >&2\nexit 3\n")
            cli.chmod(0o700)
            cli.with_name("geox-worker").touch()
            result = subprocess.run(
                [sys.executable, "-B", first_run.__file__, cli], capture_output=True, text=True,
            )
        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stderr, "")
        self.assertNotIn("private-", result.stdout)
        self.assertNotIn(root, result.stdout)
        report = json.loads(result.stdout)
        self.assertEqual((report["passed"], report["failed"], report["unattempted"]), (0, 1, 4))
        sample, = report["samples"]
        self.assertEqual((sample["stage"], sample["exit_code"]), ("version", 3))
        self.assertGreater(sample["wall_ns"]["version"], 0)

    def test_corrupt_success_responses_are_failures(self):
        real_run = subprocess.run

        def corrupt(argv, **kwargs):
            result = real_run(argv, **kwargs)
            if argv[1] == command:
                report = json.loads(result.stdout)
                if command == "agent":
                    report["skill"]["markdown"] = "private text"
                elif command == "preview":
                    report["preview"]["rows"] = []
                elif problem == "counts_mismatch":
                    report["counts"]["input"] = 9
                elif problem == "records_mismatch":
                    (kwargs["cwd"] / "out/result.json").write_text("[]")
                else:
                    report["run"]["output"]["hash"] = "private text"
                result.stdout = json.dumps(report).encode()
            return result

        for command, problem in [
            ("agent", "skill_mismatch"), ("preview", "preview_mismatch"),
            ("run", "counts_mismatch"), ("run", "records_mismatch"),
            ("run", "invalid_report_or_provenance"),
        ]:
            with self.subTest(problem=problem), patch.object(subprocess, "run", corrupt):
                report = first_run.benchmark(CLI, 1)
                self.assertFalse(report["ok"])
                self.assertEqual(report["samples"][0]["error"], problem)
                self.assertNotIn("private text", json.dumps(report))


if __name__ == "__main__":
    if len(sys.argv) > 1:
        CLI = Path(sys.argv.pop(1))
    unittest.main()
