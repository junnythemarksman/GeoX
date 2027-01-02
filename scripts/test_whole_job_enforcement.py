"""Offline tests. No user services or memory pressure."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import MagicMock, patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_whole_job_enforcement as probe


class EnforcementTests(unittest.TestCase):
    def test_live_requires_opt_in(self):
        result = subprocess.run(["/usr/bin/python3", "-I", "-B", probe.__file__],
                                capture_output=True)
        self.assertEqual(result.returncode, 2)

    def test_controls_and_membership(self):
        with tempfile.TemporaryDirectory() as directory:
            group = Path(directory)
            for key, value in probe.LIMITS.items():
                (group / key).write_text(value)
            (group / "cgroup.procs").write_text("12\n34\n")
            probe.verify(group, {12, 34})
            with self.assertRaises(RuntimeError):
                probe.verify(group, {12, 56})
            (group / "memory.max").write_text("max")
            with self.assertRaises(RuntimeError):
                probe.verify(group, {12, 34})

    def test_throttle_requires_all_deltas(self):
        before = dict(nr_throttled=1, usage_usec=10, throttled_usec=2)
        after = {k: v+1 for k, v in before.items()}
        self.assertEqual(probe.throttle(before, after)["nr_throttled"], 1)
        for key in before:
            with self.assertRaises(RuntimeError):
                probe.throttle(before, {**after, key: before[key]})

    def test_stop_only_own_unit(self):
        with patch.object(subprocess, "run") as run:
            run.return_value.stdout = "another service"
            with self.assertRaises(RuntimeError):
                probe.stop("probe.service", "mine")
            run.assert_called_once()
            run.return_value.stdout = "mine\n"
            probe.stop("probe.service", "mine")
            self.assertEqual(run.call_args.args[0][-2:], ["stop", "probe.service"])

    def test_cleanup_requires_disappearance(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(probe.time, "sleep"):
            with self.assertRaises(RuntimeError):
                probe.confirm_removed(Path(directory))
        probe.confirm_removed(Path(directory))

    def test_failed_probe_attempts_cleanup_despite_client_exit(self):
        with patch.object(subprocess, "Popen") as popen, patch.object(
                probe, "stop", side_effect=RuntimeError("identity")) as stop, patch.object(
                probe, "line", side_effect=RuntimeError("original")), patch.object(probe.sys, "stderr"):
            client = popen.return_value.__enter__.return_value
            client.poll.return_value = 1
            with self.assertRaisesRegex(RuntimeError, "original"):
                probe.launch("memory")
            stop.assert_called_once()
            client.kill.assert_not_called()

    def test_memory_requires_local_oom_and_kill_deltas(self):
        group = MagicMock()
        events = (group / "memory.events.local").open.return_value.__enter__.return_value
        initial = "max 1\noom 1\noom_kill 1"
        final = "max 2\noom 2\noom_kill 2"
        with patch.object(probe.select, "poll") as poll:
            poll.return_value.poll.return_value = [1]
            events.read.side_effect = [initial, final]
            self.assertEqual(probe.observe_memory(group, MagicMock()),
                             {"max": 1, "oom": 1, "oom_kill": 1})
            for key in ("max", "oom", "oom_kill"):
                events.read.side_effect = [initial, final.replace(key + " 2", key + " 1")]
                poll.return_value.poll.side_effect = [[1]]
                with patch.object(probe.time, "monotonic", side_effect=[0, 1, 7]), self.assertRaisesRegex(
                        RuntimeError, "missing local"):
                    probe.observe_memory(group, MagicMock())

    def test_service_results(self):
        for case, code, result, status in [
            ("memory", 1, "oom-kill", "KILL"), ("timeout", 1, "timeout", "KILL"),
            ("stop", 0, "success", "TERM"), ("cpu", 0, "success", "TERM"),
        ]:
            reply = (f"Finished with result: {result}\n"
                     f"Main processes terminated with: code=killed/status={status}\n").encode()
            self.assertEqual(probe.check_exit(case, code, reply), result)
            for bad in (b"", reply * 2, reply.replace(status.encode(), b"ABRT"),
                        reply.replace(result.encode(), b"unexpected")):
                with self.assertRaises(RuntimeError):
                    probe.check_exit(case, code, bad)
            with self.assertRaises(RuntimeError):
                probe.check_exit(case, -9, reply)


if __name__ == "__main__":
    unittest.main()
