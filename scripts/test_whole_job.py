"""Fail-closed checks for the optional probe, without user services or mounts."""

import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_whole_job as probe


class SmokeProbe(unittest.TestCase):
    counts = dict(input=3, filtered=1, invalid=0, processed=2, groups=1, output=1)

    def test_preview_requires_complete_fixture_and_empty_output(self):
        with tempfile.TemporaryDirectory() as name, patch.object(probe, "WORK", Path(name)):
            out = probe.WORK / "out"
            out.mkdir()
            preview = dict(counts=self.counts, rows=json.loads(probe.RECORDS), returned=1,
                           partial=False, ordered=True, input_sampled=False,
                           requested_limit=1, effective_limit=1)

            def check(**changes):
                report = dict(ok=True, diagnostics=[], preview={**preview, **changes})
                result = subprocess.CompletedProcess([], 0, json.dumps(report), b"")
                probe.check_result("preview", result)

            check()
            for changes in [dict(rows=[]), dict(partial=True), dict(returned=True),
                            dict(effective_limit=2), dict(counts={**self.counts, "invalid": False})]:
                with self.subTest(changes=changes), self.assertRaises(RuntimeError):
                    check(**changes)
            (out / "result.json").touch()
            with self.assertRaises(RuntimeError):
                check()

    def test_run_requires_matching_counts_and_private_regular_file(self):
        with tempfile.TemporaryDirectory() as name, patch.object(probe, "WORK", Path(name)):
            output = probe.WORK / "out/result.json"
            output.parent.mkdir()
            output.write_bytes(probe.RECORDS)
            output.chmod(0o600)
            digest = "sha256:" + hashlib.sha256(probe.RECORDS).hexdigest()

            def check(counts=self.counts, checksum=digest):
                meta = dict(bytes=len(probe.RECORDS), hash=checksum)
                report = dict(ok=True, diagnostics=[], counts=counts,
                              run=dict(counts=self.counts, output=meta))
                probe.check_result("run", subprocess.CompletedProcess([], 0, json.dumps(report), b""))

            check()
            with self.assertRaises(RuntimeError):
                check(counts={**self.counts, "output": 0})
            with self.assertRaises(RuntimeError):
                check(checksum="incorrect")
            output.chmod(0o644)
            with self.assertRaises(RuntimeError):
                check()
            output.chmod(0o600)
            target = output.rename(probe.WORK / "target")
            output.symlink_to(target)
            with self.assertRaises(RuntimeError):
                check()

    def test_startup_failure_stops_without_fallback(self):
        with patch.object(probe.subprocess, "run", side_effect=subprocess.CalledProcessError(
                1, "systemd-run")) as run, patch.object(sys, "stderr"), self.assertRaises(
                    subprocess.CalledProcessError):
            probe.launch(Path("/cli"), Path("/lib"), "run")
        self.assertEqual(run.call_count, 2)
        launch = run.call_args_list[0].kwargs
        self.assertEqual(launch["timeout"], 60)
        self.assertEqual(launch["stdin"], subprocess.DEVNULL)
        self.assertEqual(launch["stderr"], subprocess.DEVNULL)
        self.assertEqual(launch["stdout"], subprocess.PIPE)
        self.assertIn("show", run.call_args.args[0])

    def test_client_failures_only_stop_our_service(self):
        for own, fault in [(True, KeyboardInterrupt()), (False, subprocess.TimeoutExpired("x", 60)),
                           (True, subprocess.CalledProcessError(1, "systemd-run")),
                           (True, subprocess.CalledProcessError(-9, "systemd-run")),
                           (False, subprocess.CalledProcessError(5, "systemd-run"))]:
            description = "GeoX smoke check random" if own else "unrelated"
            with patch.object(probe.secrets, "token_hex", return_value="random"), patch.object(
                    probe.subprocess, "run", side_effect=[
                        fault, subprocess.CompletedProcess([], 0, description), None]) as run, \
                    patch.object(sys, "stderr"), self.assertRaises(type(fault)):
                probe.launch(Path("/cli"), Path("/lib"), "run")
            self.assertEqual(run.call_count, 3 if own else 2)
            if own:
                self.assertEqual(run.call_args.args[0][-2:], ["stop", "geox-smoke-random.service"])

    def test_complete_service_reply_required(self):
        for case in probe.CASES:
            sample = dict(case=case, controls=probe.CONTROLS, cli_exit=5 if case == "full" else 0,
                          tmpfs_bytes=probe.CAPACITY, cpu_usec=0, memory_peak_bytes=1)
            self.assertEqual(probe.checked_sample(json.dumps(sample), case), sample)
            for key in sample:
                missing = sample.copy()
                del missing[key]
                with self.subTest(key=key), self.assertRaises(RuntimeError):
                    probe.checked_sample(json.dumps(missing), case)
            for key, values in {
                "extra": ["private"], "controls": [{}], "case": ["unexpected"],
                "cli_exit": [False, float(sample["cli_exit"]), 0 if case == "full" else 5],
                "tmpfs_bytes": [0, probe.CAPACITY + 1, float(probe.CAPACITY)],
                "cpu_usec": [-1, True, 0.0], "memory_peak_bytes": [-1, 0, True, 1.0],
            }.items():
                for value in values:
                    with self.subTest(key=key, value=value), self.assertRaises(RuntimeError):
                        probe.checked_sample(json.dumps({**sample, key: value}), case)
            with self.assertRaises(RuntimeError):
                probe.checked_sample('{"cpu_usec": 0, ' + json.dumps(sample)[1:], case)

    def test_partial_reply_never_printed(self):
        reply = json.dumps(dict(case="run", controls=probe.CONTROLS))
        with patch.object(probe.subprocess, "run", return_value=subprocess.CompletedProcess(
                [], 0, reply)), patch("builtins.print") as emit, self.assertRaises(RuntimeError):
            probe.launch(Path("/cli"), Path("/lib"), "run")
        emit.assert_not_called()

    def test_missing_or_ineffective_control(self):
        with tempfile.TemporaryDirectory() as name:
            group = Path(name)
            for key, value in probe.CONTROLS.items():
                (group / key).write_text(value + "\n")
            self.assertEqual(probe.read_controls(group), probe.CONTROLS)
            (group / "cpu.max").write_text("max 100000\n")
            with self.assertRaises(RuntimeError):
                probe.read_controls(group)
            (group / "cpu.max").unlink()
            with self.assertRaises(FileNotFoundError):
                probe.read_controls(group)

    def test_only_bounded_work_mount(self):
        mount = "2 1 0:3 / /work rw,nosuid - tmpfs tmpfs rw\n"
        probe.check_mount(mount, probe.CAPACITY)
        for invalid in ["", mount * 2, mount.replace("tmpfs", "ext4"),
                        mount.replace("rw,", "ro,"), mount.replace("/ /work", "/sub /work"),
                        mount + mount.replace("/work", "/work/out")]:
            with self.subTest(invalid=invalid), self.assertRaises(RuntimeError):
                probe.check_mount(invalid, probe.CAPACITY)
        for size in [0, probe.CAPACITY * 2]:
            with self.assertRaises(RuntimeError):
                probe.check_mount(mount, size)

    def test_unrelated_error_or_leftover_is_not_enospc_success(self):
        with tempfile.TemporaryDirectory() as name, patch.object(probe, "WORK", Path(name)):
            out = probe.WORK / "out"
            out.mkdir()
            diagnostic = dict(code="GX-RUN-006", message="no storage space")
            report = dict(ok=False, diagnostics=[diagnostic])

            def check():
                result = subprocess.CompletedProcess([], 5, json.dumps(report), b"")
                probe.check_result("full", result)

            check()
            duplicate = '{"ok": true, ' + json.dumps(report)[1:]
            with self.assertRaises(RuntimeError):
                probe.check_result("full", subprocess.CompletedProcess([], 5, duplicate, b""))
            for key in ("counts", "preview", "run", "rows"):
                report[key] = {}
                with self.subTest(key=key), self.assertRaises(RuntimeError):
                    check()
                del report[key]
            diagnostic["message"] = "permission denied"
            with self.assertRaises(RuntimeError):
                check()
            diagnostic["message"] = "no storage space"
            (out / "unexpected").touch()
            with self.assertRaises(RuntimeError):
                check()


if __name__ == "__main__":
    unittest.main()
