"""Offline checks of the synthetic trusted launcher. No services or pressure."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import Mock, call, patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_trusted_launcher as probe

UNIT = "geox-aggregate-" + "a" * 32 + ".service"


def sample(peak=0, cpu=0, killed=False):
    def group(local):
        return {"memory.peak": peak, "cpu.stat": {"usage_usec": cpu},
                "memory.events": dict.fromkeys(probe.aggregate.EVENTS, int(killed)),
                "memory.events.local": dict.fromkeys(probe.aggregate.EVENTS, int(local))}
    return dict(parent=group(False), workload=group(killed))


class LauncherTests(unittest.TestCase):
    def test_explicit_opt_in_only(self):
        for args in ([], ["--li"], ["--client", "positive", UNIT, probe.namespace()],
                     ["--live", "--client", "positive", "../outside", probe.namespace()]):
            result = subprocess.run([sys.executable, "-I", "-B", probe.__file__, *args],
                                    capture_output=True, timeout=5)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(result.stdout)

    def test_client_starts_under_service_limits(self):
        command = probe.command("positive", UNIT, "marker")
        self.assertEqual(command[-5:], ["--live", "--client", "positive", UNIT, probe.namespace()])
        for field in ("DelegateSubgroup=client", "Delegate=cpu memory pids", "MemoryMax=512M",
                      "MemorySwapMax=0", "TasksMax=64", "CPUQuota=100%", "CPUQuotaPeriodSec=100ms",
                      "RuntimeMaxSec=15s", "TimeoutStopSec=2s", "KillMode=control-group",
                      "LimitCORE=0", "OOMPolicy=continue", "--unit=" + UNIT):
            self.assertIn(field, command)

    def test_exact_protocol_including_eof_and_deadline(self):
        for payload in (b"ready\n", b"ready\nmore", b"ready", b"wrong\n", b""):
            reader, writer = os.pipe()
            with os.fdopen(reader, "rb"), os.fdopen(writer, "wb") as output:
                deadline = time.monotonic() + 1
                with self.assertRaisesRegex(RuntimeError, "timeout"):
                    probe.expect(reader, probe.READY, 0)
                os.write(writer, payload)
                output.close()
                if payload.startswith(probe.READY):
                    probe.expect(reader, probe.READY, deadline)
                    if payload == probe.READY:
                        probe.expect(reader, b"", deadline)
                    else:
                        with self.assertRaisesRegex(RuntimeError, "trailing"):
                            probe.expect(reader, b"", deadline)
                else:
                    with self.assertRaisesRegex(RuntimeError, "malformed"):
                        probe.expect(reader, probe.READY, deadline)

    def test_no_stop_without_strict_unit_identity(self):
        group = probe.service_path(UNIT)
        text = (f"ControlGroup=/{group.relative_to(probe.bounded.ROOT)}\nDescription=marker\n"
                "MainPID=10\nTransient=yes\nActiveState=active\n")
        for old, new in (("ControlGroup=/", "ControlGroup=/other/"), ("marker", "other"),
                         ("yes", "no"), ("active", "inactive"), ("PID=10", "PID=11"),
                         ("PID=10", "PID=010"), ("PID=10", "PID=１０"), ("\n", "\r\n")):
            reply = (0, text.replace(old, new).encode())
            with patch.object(probe.bounded, "capture", return_value=reply) as capture, \
                    self.assertRaises((ValueError, RuntimeError)):
                probe.stop_owned(UNIT, "marker", 10)
            capture.assert_called_once()
            self.assertIn("show", capture.call_args.args[0])
        with patch.object(probe.bounded, "capture", side_effect=[(0, text.encode()), (0, b"")]) as capture, \
                patch.object(probe.bounded, "confirm_removed") as removed:
            probe.stop_owned(UNIT, "marker", 10)
            self.assertEqual(capture.call_args.args[0], [*probe.bounded.CONTROL, "stop", UNIT])
            removed.assert_called_once_with(group)
        with patch.object(probe.bounded, "capture", side_effect=[(0, text.encode()), (1, b"")]), \
                patch.object(probe.bounded, "confirm_removed") as removed, \
                self.assertRaisesRegex(RuntimeError, "stop failed"):
            probe.stop_owned(UNIT, "marker", 10)
        removed.assert_not_called()

    def test_wrong_namespace_or_nonfresh_parent_precedes_writes(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(probe, "service_path", return_value=Path(tmp)), \
                patch.object(probe.resource, "getrlimit", return_value=(0, 0)), \
                patch.object(probe, "check_tree") as check:
            control = Path(tmp) / "cgroup.subtree_control"
            control.write_text("cpu")
            with self.assertRaisesRegex(RuntimeError, "namespace"):
                probe.run_client("positive", UNIT, "wrong")
            check.assert_not_called()
            with self.assertRaisesRegex(RuntimeError, "already"):
                probe.run_client("positive", UNIT, probe.namespace())
            self.assertEqual(control.read_text(), "cpu")

    def test_every_role_requires_exact_membership_controls_and_namespace(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(probe, "membership") as membership, \
                patch.object(probe, "namespace", return_value="mount") as namespace:
            parent = Path(tmp)
            for name, pids in (("", ""), ("client", "11"), ("observer", "12"), ("workload", "13 14")):
                group = parent / name
                group.mkdir(exist_ok=True)
                (group / "cgroup.procs").write_text(pids)
                (group / "cgroup.events").write_text("populated 1")
            for group, limits in [(parent, probe.bounded.PARENT), (parent / "workload", probe.aggregate.WORKLOAD)]:
                for key, value in limits.items():
                    (group / key).write_text(value)
            for name in ("cgroup.controllers", "cgroup.subtree_control"):
                (parent / name).write_text("cpu memory pids")

            def check():
                probe.check_tree(parent, 11, 12, [13, 14])

            check()
            self.assertEqual({c.args[0] for c in membership.call_args_list}, {11, 12, 13, 14})
            for path in ("client/cgroup.procs", "observer/cgroup.procs", "workload/cgroup.procs",
                         "cgroup.procs", "workload/cgroup.events", "cpu.max", "memory.swap.max",
                         "workload/memory.oom.group", "cgroup.controllers", "cgroup.subtree_control"):
                file = parent / path
                original = file.read_text()
                file.write_text("100")
                with self.subTest(path=path), self.assertRaises((RuntimeError, ValueError)):
                    check()
                file.write_text(original)
            namespace.side_effect = lambda pid=None: "other" if pid == 14 else "mount"
            with self.assertRaisesRegex(RuntimeError, "namespace"):
                check()
            (parent / "extra").mkdir()
            with self.assertRaisesRegex(RuntimeError, "tree"):
                check()

    def test_reading_needs_all_controls_and_no_task_exhaustion(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)
            for name in ("memory.events", "memory.events.local"):
                (path / name).write_text("max 0\noom 0\noom_kill 0\noom_group_kill 0")
            (path / "cpu.stat").write_text("usage_usec 1\nnr_throttled 0\nthrottled_usec 0")
            (path / "memory.peak").write_text("10")
            (path / "pids.events").write_text("max 0")
            self.assertEqual(probe.reading(path)["memory.peak"], 10)
            for name in ("memory.events", "memory.events.local", "cpu.stat", "pids.events"):
                file = path / name
                original = file.read_text()
                file.write_text("max 1")
                with self.assertRaises(RuntimeError):
                    probe.reading(path)
                file.write_text(original)

    def test_oom_requires_both_exits_and_consistent_deltas(self):
        before, after = sample(), sample(32 << 20, 1000, True)
        probe.validate("group-oom", [-9, -9], before, after)
        for role in ("workload", "parent"):
            for key in ("memory.events", "memory.events.local"):
                for value in (0, 2):
                    if role == "parent" and key.endswith("local") and value == 0:
                        continue
                    with patch.dict(after[role][key], {"oom_kill": value}), self.assertRaises(RuntimeError):
                        probe.validate("group-oom", [-9, -9], before, after)
        for exits in ([0, 0], [-9, 0], [-15, -15]):
            with self.assertRaises(RuntimeError):
                probe.validate("group-oom", exits, before, after)
        for bad in (sample(10, 0), sample(0, 10), after):
            with self.assertRaises(RuntimeError):
                probe.validate("positive", [0, 0], before, bad)

    def test_manager_gates_release_and_teardown(self):
        for case in probe.CASES:
            after = sample(100, 10, case == "group-oom")
            with self.subTest(case=case), tempfile.TemporaryDirectory() as tmp, \
                    patch.object(probe, "service_path", return_value=Path(tmp)), \
                    patch.object(probe, "members", side_effect=[{11}, {12, 13}]), \
                    patch.object(probe, "check_tree") as tree, patch.object(probe, "send") as send, \
                    patch.object(probe, "expect") as expect, patch.object(probe, "stop_owned") as stop, \
                    patch.object(probe, "snapshot", side_effect=[sample(), after]), \
                    patch.object(probe, "reading", return_value=after["parent"]), \
                    patch.object(probe.bounded, "confirm_removed") as removed:
                for name in ("client", "observer", "workload"):
                    (Path(tmp) / name).mkdir()
                process = Mock()
                process.wait.return_value = 0
                report = probe.monitor(case, UNIT, "marker", process, time.monotonic() + 2, 10)
                self.assertTrue(report["service_removed"])
                removed.assert_called_once_with(Path(tmp))
                self.assertEqual(expect.call_args.args[1], b"")
                if case == "cancel":
                    stop.assert_called_once_with(UNIT, "marker", 10)
                    send.assert_not_called()
                    self.assertTrue(report["stopped_before_release"])
                else:
                    stop.assert_not_called()
                    self.assertEqual(tree.call_count, 3)
                    self.assertEqual([item.args[1] for item in send.call_args_list], [b"G", b"A", b"F"])
                    self.assertEqual(report["exits"], probe.EXITS[case])

    def test_timeout_cleanup_never_masks_failure_or_assumes_removal(self):
        with patch.object(probe.secrets, "token_hex", side_effect=["a" * 32, "marker"]), \
                patch.object(subprocess, "Popen") as popen, \
                patch.object(probe, "expect"), patch.object(probe, "main_pid", return_value=10), \
                patch.object(probe, "monitor", side_effect=TimeoutError("missing reply")), \
                patch.object(probe, "stop_owned", side_effect=RuntimeError("wrong identity")) as stop, \
                patch.object(probe.bounded, "confirm_removed", side_effect=RuntimeError("remains")), \
                patch.object(probe.bounded, "warn") as warn:
            process = popen.return_value.__enter__.return_value
            process.poll.return_value = None
            process.kill.side_effect = OSError("already gone")
            with self.assertRaisesRegex(TimeoutError, "missing reply"):
                probe.launch("positive")
            self.assertEqual(stop.call_args, call(UNIT, "GeoX launcher marker", 10))
            process.kill.assert_called_once()
            self.assertEqual(warn.call_count, 2)


if __name__ == "__main__":
    unittest.main()
