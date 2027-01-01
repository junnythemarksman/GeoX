"""Check failure handling without starting a worker or creating namespaces."""

import contextlib
import io
import json
import os
import subprocess
import unittest
from unittest.mock import patch

import probe


class ProbeTests(unittest.TestCase):
    def invoke(self):
        with patch.object(probe.sys, "argv", ["probe.py", "worker", "library"]):
            with contextlib.redirect_stderr(io.StringIO()) as errors:
                return probe.main(), errors.getvalue()

    def test_unsupported_platform(self):
        with patch.object(probe.platform, "system", return_value="Other"):
            code, error = self.invoke()
        self.assertEqual(code, 2)
        self.assertIn("unavailable", error)

    def test_namespace_denied_never_falls_back(self):
        denied = subprocess.CompletedProcess([], 1, b"", b"Operation not permitted")
        with patch.object(probe, "launcher", return_value=["unshare"]):
            with patch.object(probe.subprocess, "run", return_value=denied) as run:
                code, error = self.invoke()
        self.assertEqual(code, 2)
        self.assertIn("Operation not permitted", error)
        run.assert_called_once()

    def test_timeout_closes_fixture_descriptor(self):
        def timeout(args, **options):
            self.assertEqual(options["env"], {})
            self.assertEqual(len(options["pass_fds"]), 1)
            self.fd = options["pass_fds"][0]
            os.fstat(self.fd)
            raise subprocess.TimeoutExpired(args, options["timeout"])

        with patch.object(probe, "launcher", return_value=["unshare"]):
            with patch.object(probe.subprocess, "run", side_effect=timeout) as run:
                code, error = self.invoke()
        self.assertEqual(code, 1)
        self.assertIn("timed out", error)
        run.assert_called_once()
        with self.assertRaises(OSError):
            os.fstat(self.fd)

    def test_shared_network_is_a_failure(self):
        shared = b"net:[42]\n===\n===\n===\n===\n"
        with patch.object(probe, "child", return_value=shared):
            with patch.object(probe.os, "readlink", return_value="net:[42]"):
                with self.assertRaisesRegex(RuntimeError, "not separated"):
                    probe.preflight([])

    def test_worker_failure_cannot_pass_a_positive_fixture(self):
        with patch.object(probe, "run_job", return_value={"Failed": {"failure": "Engine"}}):
            with self.assertRaisesRegex(RuntimeError, "unexpected result"):
                probe.exercise([])

    def test_unavailable_snapshot_never_runs_a_worker(self):
        with patch.object(probe.os, "memfd_create", side_effect=OSError, create=True):
            with patch.object(probe, "child") as child:
                with self.assertRaises(probe.Unavailable):
                    probe.run_job([], probe.FIXTURES / "pings.csv")
        child.assert_not_called()

    def test_worker_timeout_closes_both_descriptors(self):
        fixture = probe.FIXTURES / "pings.csv"

        def timeout(args, **options):
            self.descriptors = options["pass_fds"]
            mount_fd, snapshot_fd = self.descriptors
            self.assertNotEqual(mount_fd, snapshot_fd)
            self.assertGreater(snapshot_fd, 3)
            self.assertEqual(args[-3:], ["--", "/start", str(fixture)])
            request = json.loads(options["input"])
            self.assertEqual(request["version"], 6)
            self.assertEqual(request["input"], {
                "inherited_fd": 3, "snapshot_fd": snapshot_fd,
                "path": "/proc/self/fd/3", "format": "Csv",
            })
            raise subprocess.TimeoutExpired(args, options["timeout"])

        # A dummy fd keeps this test independent of memfd kernel support.
        with patch.object(probe.os, "memfd_create", return_value=os.open(os.devnull, os.O_RDWR),
                          create=True):
            with patch.object(probe.subprocess, "run", side_effect=timeout) as run:
                with self.assertRaises(subprocess.TimeoutExpired):
                    probe.run_job(["unshare"], fixture)
        run.assert_called_once()
        for fd in self.descriptors:
            with self.assertRaises(OSError):
                os.fstat(fd)

    def test_unsealed_copy_cannot_pass(self):
        fixture = probe.FIXTURES / "pings.csv"
        with patch.object(probe.os, "memfd_create", return_value=os.open(os.devnull, os.O_RDWR),
                          create=True):
            with patch.object(probe, "child", return_value=b'{"Done":{}}'):
                real = probe.fcntl.fcntl

                def unsealed(fd, command, *args):
                    if command == probe.fcntl.F_GET_SEALS:
                        return probe.F_SEAL_EXEC
                    return real(fd, command, *args)

                with patch.object(probe.fcntl, "fcntl", side_effect=unsealed):
                    with self.assertRaisesRegex(RuntimeError, "did not seal"):
                        probe.run_job([], fixture)


if __name__ == "__main__":
    unittest.main()
