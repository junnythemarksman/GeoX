"""Check failure handling without starting a worker or creating namespaces."""

import contextlib
import io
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
        with patch.object(probe, "child", return_value=b'{"Failed":{"failure":"Engine"}}'):
            with self.assertRaisesRegex(RuntimeError, "unexpected result"):
                probe.exercise([])


if __name__ == "__main__":
    unittest.main()
