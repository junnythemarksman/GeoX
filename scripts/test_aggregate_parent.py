"""Offline synthetic aggregate proof tests. No cgroups or pressure workloads."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_aggregate_parent as probe

UNIT = "geox-aggregate-" + "a" * 32 + ".service"


def reading(cpu, peak, events):
    return dict(cpu_usec=cpu, memory_peak_bytes=peak,
                memory_events_local=dict(zip(probe.EVENTS, events, strict=True)))


def reply(case="positive"):
    killed = case == "group-oom"
    return dict(case=case, child_exits=[-9, -9] if killed else [0, 0],
                parent_before=reading(100, 8 << 20, [0] * 4),
                parent=reading(300, 40 << 20, [0] * 4),
                workload_before=reading(1, 1024, [0] * 4),
                workload=reading(190, 32 << 20, [4, 1, 3, 1] if killed else [0] * 4),
                workload_empty=True, parent_limits=probe.PARENT.copy(),
                workload_limits=probe.WORKLOAD.copy())


def frame(report):
    return (probe.json.dumps(report) + "\n").encode()


class AggregateTests(unittest.TestCase):
    def test_requires_explicit_opt_in(self):
        for args in ([], ["--li"], ["--observer", "positive", "../outside"]):
            result = subprocess.run([sys.executable, "-I", "-B", probe.__file__, *args],
                                    capture_output=True, timeout=5)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(result.stdout)

    def test_fresh_unit_and_observer_subgroup(self):
        for name in ("a.service", UNIT + "/observer", "../" + UNIT, UNIT + "\n"):
            with self.assertRaises(RuntimeError):
                probe.service_path(name)
        command = probe.command("positive", UNIT, "marker")
        for arg in ("Delegate=cpu memory pids", "DelegateSubgroup=observer", "OOMPolicy=continue",
                    "MemoryMax=512M", "MemorySwapMax=0", "TasksMax=64", "CPUQuota=100%",
                    "KillMode=control-group", "RuntimeMaxSec=15s", "--unit=" + UNIT):
            self.assertIn(arg, command)
        self.assertEqual(command[-3:], ["--observer", "positive", UNIT])

    def test_exact_membership(self):
        observer = probe.service_path(UNIT) / "observer"
        good = f"0::/{observer.relative_to(probe.ROOT)}\n"
        with patch.object(Path, "read_text", return_value=good):
            probe.membership("self", observer)
        for record in (good.rstrip(), good + good, good.replace("observer", "workload")):
            with patch.object(Path, "read_text", return_value=record), self.assertRaises(RuntimeError):
                probe.membership(12, observer)

    def test_population_can_lag_reaping_only_with_empty_membership(self):
        leaf = Path("/fake/workload")
        for values in ([0], [1, 1, 0]):
            with self.subTest(values=values), patch.object(probe.time, "sleep") as sleep, \
                    patch.object(probe.time, "monotonic", return_value=0), \
                    patch.object(probe, "members", return_value=set()) as members, \
                    patch.object(probe, "counters", side_effect=[dict(populated=v) for v in values]):
                probe.wait_for_empty_workload(leaf)
                self.assertEqual(sleep.call_count, len(values) - 1)
                self.assertEqual(members.call_count, len(values))

    def test_population_deadline_rejects_late_clear(self):
        with patch.object(probe.time, "monotonic", side_effect=[0, 0, 0.25]), \
                patch.object(probe.time, "sleep") as sleep, \
                patch.object(probe, "members", return_value=set()), \
                patch.object(probe, "counters", side_effect=[dict(populated=1), dict(populated=0)]), \
                self.assertRaisesRegex(RuntimeError, "still populated"):
            probe.wait_for_empty_workload(Path("/fake/workload"))
        sleep.assert_called_once()

    def test_visible_survivor_fails_without_further_waiting(self):
        for pids in ([{123}], [set(), {123}]):
            with self.subTest(pids=pids), patch.object(probe.time, "sleep") as sleep, \
                    patch.object(probe, "members", side_effect=pids), \
                    patch.object(probe, "counters", return_value=dict(populated=1)), \
                    self.assertRaisesRegex(RuntimeError, "still has members"):
                probe.wait_for_empty_workload(Path("/fake/workload"))
            self.assertEqual(sleep.call_count, len(pids) - 1)

    def test_invalid_population_fails_without_waiting(self):
        for data in ({}, {"populated": 2}):
            with self.subTest(data=data), patch.object(probe.time, "sleep") as sleep, \
                    patch.object(probe, "members", return_value=set()), \
                    patch.object(probe, "counters", return_value=data), \
                    self.assertRaisesRegex(RuntimeError, "invalid workload population"):
                probe.wait_for_empty_workload(Path("/fake/workload"))
            sleep.assert_not_called()

    def test_no_writes_outside_fresh_verified_parent(self):
        for problem in ("unrelated", "occupied", "other-child", "controllers", "limits", "subtree"):
            with self.subTest(problem=problem), tempfile.TemporaryDirectory() as tmp, \
                    patch.object(probe, "service_path", return_value=Path(tmp)), \
                    patch.object(probe, "membership"), patch.object(probe, "run_children") as run:
                parent = Path(tmp)
                observer = parent / "observer"
                observer.mkdir()
                pid = "1" if problem == "unrelated" else str(probe.os.getpid())
                (observer / "cgroup.procs").write_text(pid)
                (parent / "cgroup.procs").write_text("1" if problem == "occupied" else "")
                if problem == "other-child":
                    (parent / "workload").mkdir()
                (parent / "cgroup.controllers").write_text(
                    "cpu memory" if problem == "controllers" else "cpu memory pids")
                control = parent / "cgroup.subtree_control"
                original = "memory" if problem == "subtree" else ""
                control.write_text(original)
                for key, value in probe.PARENT.items():
                    (parent / key).write_text(value)
                if problem == "limits":
                    (parent / "cpu.max").write_text("max 100000")
                with self.assertRaises(RuntimeError):
                    probe.observe("group-oom", UNIT)
                run.assert_not_called()
                self.assertEqual(control.read_text(), original)
                self.assertEqual((parent / "workload").exists(), problem == "other-child")

    def test_missing_or_changed_control(self):
        with tempfile.TemporaryDirectory() as tmp:
            leaf = Path(tmp)
            for key, value in probe.WORKLOAD.items():
                (leaf / key).write_text(value)
            probe.controls(leaf, probe.WORKLOAD)
            for key, value in probe.WORKLOAD.items():
                (leaf / key).write_text("max")
                with self.assertRaises(RuntimeError):
                    probe.controls(leaf, probe.WORKLOAD)
                (leaf / key).unlink()
                with self.assertRaises(FileNotFoundError):
                    probe.controls(leaf, probe.WORKLOAD)
                (leaf / key).write_text(value)

    def test_missing_group_counter_or_task_limit_is_inconclusive(self):
        with tempfile.TemporaryDirectory() as tmp:
            group = Path(tmp)
            (group / "memory.peak").write_text("0")
            (group / "cpu.stat").write_text("usage_usec 1")
            (group / "pids.events").write_text("max 0")
            events = group / "memory.events.local"
            events.write_text("max 0\noom 0\noom_kill 0")
            with self.assertRaises(KeyError):
                probe.snapshot(group)
            events.write_text(events.read_text() + "\noom_group_kill 0")
            self.assertEqual(probe.snapshot(group), reading(1, 0, [0] * 4))
            (group / "pids.events").write_text("max 1")
            with self.assertRaises(RuntimeError):
                probe.snapshot(group)

    def test_positive_requires_cpu_memory_and_clean_exit(self):
        before = reading(1, 0, [0] * 4)
        after = reading(2, 12, [0] * 4)
        probe.check_result("positive", [0, 0], before, after)
        for final in [before, dict(after, memory_peak_bytes=0), dict(after, cpu_usec=1),
                      reading(2, 12, [1, 0, 0, 0])]:
            with self.assertRaises(RuntimeError):
                probe.check_result("positive", [0, 0], before, final)
        with self.assertRaises(RuntimeError):
            probe.check_result("positive", [-9, 0], before, after)

    def test_group_oom_needs_both_kills_and_all_local_deltas(self):
        before = reading(1, 0, [0] * 4)
        after = reading(2, 32 << 20, [4, 1, 3, 1])
        probe.check_result("group-oom", [-9, -9], before, after)
        for key in probe.EVENTS:
            with patch.dict(after["memory_events_local"], {key: 0}), self.assertRaises(RuntimeError):
                probe.check_result("group-oom", [-9, -9], before, after)
            with patch.dict(before["memory_events_local"], {key: 1}), self.assertRaises(RuntimeError):
                probe.check_result("group-oom", [-9, -9], before, after)
        for codes in ([-9], [-9, 0], [0, -9], [-15, -15]):
            with self.assertRaises(RuntimeError):
                probe.check_result("group-oom", codes, before, after)

    def test_observer_reply_requires_one_complete_unique_record(self):
        for case in probe.CASES:
            record = reply(case)
            raw = frame(record)
            self.assertEqual(probe.parse_reply(case, raw), record)
            for bad in [raw[:-1], raw * 2, b" " * 4096 + raw, b"[]\n",
                        raw.replace(b'{"case"', b'{"case":null,"case"', 1),
                        raw.replace(b'"oom": ', b'"oom":0,"oom": ', 1)]:
                with self.subTest(case=case, bad=bad[:100]), self.assertRaises(RuntimeError):
                    probe.parse_reply(case, bad)

    def test_observer_reply_requires_exact_fields_at_each_level(self):
        report = reply()
        objects = [report, report["parent_limits"], report["workload_limits"]]
        for name in ("parent_before", "parent", "workload_before", "workload"):
            objects.extend([report[name], report[name]["memory_events_local"]])
        for obj in objects:
            with patch.dict(obj, {"extra": 1}), self.assertRaises(RuntimeError):
                probe.parse_reply("positive", frame(report))
            for key in list(obj):
                with patch.dict(obj, {}), self.subTest(key=key), self.assertRaises(RuntimeError):
                    del obj[key]
                    probe.parse_reply("positive", frame(report))

    def test_observer_reply_checks_types_and_readings(self):
        report = reply()
        for obj, key, bad in [
            (report, "workload_empty", 1), (report, "case", "group-oom"),
            (report, "child_exits", [False, 0]), (report, "child_exits", [0, 0.0]),
            (report, "child_exits", [0]), (report, "child_exits", [0, -9]),
            (report["parent_limits"], "memory.max", "max"),
            (report["workload_limits"], "memory.oom.group", 1),
            (report["parent_before"], "cpu_usec", 300),
            (report["parent"], "cpu_usec", 189), (report["parent"], "memory_peak_bytes", 1),
            (report["parent_before"], "memory_peak_bytes", 41 << 20),
            (report["workload_before"], "cpu_usec", True),
            (report["workload"], "cpu_usec", 1), (report["workload"], "memory_peak_bytes", 1),
            (report["workload"], "memory_events_local", None),
            (report["workload"]["memory_events_local"], "max", 1),
            (report["parent_before"]["memory_events_local"], "oom", 1),
            (report["parent"]["memory_events_local"], "oom_group_kill", False),
            (report["parent"]["memory_events_local"], "oom_kill", 1),
        ]:
            with self.subTest(key=key, bad=bad), patch.dict(obj, {key: bad}), \
                    self.assertRaises(RuntimeError):
                probe.parse_reply("positive", frame(report))

    def test_outer_probe_rechecks_oom_evidence(self):
        report = reply("group-oom")
        for key in probe.EVENTS:
            for bad in (0, -1, True, 1.0, 2**64, "1"):
                with self.subTest(key=key, bad=bad), \
                        patch.dict(report["workload"]["memory_events_local"], {key: bad}), \
                        self.assertRaises(RuntimeError):
                    probe.parse_reply("group-oom", frame(report))
            with patch.dict(report["workload_before"]["memory_events_local"], {key: 1}), \
                    self.assertRaises(RuntimeError):
                probe.parse_reply("group-oom", frame(report))
        for exits in ([-9.0, -9], [-9, 0], [0, 0]):
            with self.assertRaises(RuntimeError):
                probe.parse_reply("group-oom", frame(dict(report, child_exits=exits)))

    def test_no_success_on_missing_observations(self):
        partial = dict(case="group-oom", workload_empty=True, parent_limits=probe.PARENT,
                       workload_limits=probe.WORKLOAD)
        with patch.object(subprocess, "run") as run, patch.object(probe, "stop") as stop, \
                patch.object(probe, "confirm_removed") as removed:
            run.return_value.stdout = frame(partial)
            with self.assertRaisesRegex(RuntimeError, "observer reply"):
                probe.launch("group-oom")
            stop.assert_called_once()
            removed.assert_not_called()

    def test_failure_cleanup_uses_own_marker_and_preserves_original_error(self):
        with patch.object(probe.secrets, "token_hex", side_effect=["a" * 32, "marker"]), \
                patch.object(subprocess, "run", side_effect=TimeoutError("original")), \
                patch.object(probe, "stop", side_effect=RuntimeError("gone")) as stop, \
                patch.object(probe, "confirm_removed") as removed, \
                self.assertRaisesRegex(TimeoutError, "original"):
            probe.launch("positive")
        stop.assert_called_once_with(UNIT, "GeoX aggregate marker")
        removed.assert_called_once_with(probe.service_path(UNIT))

    def test_no_success_until_service_removed(self):
        with patch.object(subprocess, "run") as run, patch.object(probe, "stop") as stop, \
                patch.object(probe, "confirm_removed", side_effect=RuntimeError("remains")):
            run.return_value.stdout = frame(reply())
            with self.assertRaisesRegex(RuntimeError, "remains"):
                probe.launch("positive")
            stop.assert_called_once()


if __name__ == "__main__":
    unittest.main()
