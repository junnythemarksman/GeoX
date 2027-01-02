"""Exercise the trusted launcher with pipes and temporary cgroup files only."""

import os
from pathlib import Path
import shutil
import sys
import tempfile
import time
import unittest
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_trusted_launcher as probe

UNIT = "geox-aggregate-" + "b" * 32 + ".service"


def populate(group, pids):
    (group / "cgroup.procs").write_text(pids)
    (group / "cgroup.events").write_text(f"populated {int(bool(pids))}\n")


def account(group, amount):
    (group / "memory.peak").write_text(str(amount * 4096))
    (group / "cpu.stat").write_text(f"usage_usec {amount}\nnr_throttled 0\nthrottled_usec 0\n")
    (group / "pids.events").write_text("max 0\n")
    for name in ("memory.events", "memory.events.local"):
        (group / name).write_text("".join(f"{key} 0\n" for key in probe.aggregate.EVENTS))


def service_tree(parent):
    for name, pids in (("", ""), ("client", "10"), ("observer", "11"), ("workload", "12\n13")):
        group = parent / name
        group.mkdir()
        populate(group, pids)
    for group, limits in ((parent, probe.bounded.PARENT), (parent / "workload", probe.aggregate.WORKLOAD)):
        for key, value in limits.items():
            (group / key).write_text(value)
        account(group, 1)
    for key in ("cgroup.controllers", "cgroup.subtree_control"):
        (parent / key).write_text("cpu memory pids\n")


class ProtocolTests(unittest.TestCase):
    def test_fragmented_reply_uses_one_deadline(self):
        with patch.object(probe.time, "monotonic", side_effect=[7, 8, 10]), \
                patch.object(probe.select, "select", return_value=([5], [], [])) as select, \
                patch.object(probe.os, "read", side_effect=[b"re", b"ad", b"y\n"]) as read:
            with self.assertRaisesRegex(RuntimeError, "timeout"):
                probe.expect(5, probe.READY, 10)
        self.assertEqual([c.args[-1] for c in select.call_args_list], [3, 2])
        self.assertEqual(read.call_count, 2)

    def monitor(self, alter=None, replies=None, status=0):
        # Run the real tree, accounting and frame checks. The simulated peer
        # changes state and writes one response upon receiving each byte.
        self.sent = []
        reader, writer = os.pipe()
        with os.fdopen(reader, "rb", buffering=0) as source, os.fdopen(writer, "wb", buffering=0) as sink, \
                tempfile.TemporaryDirectory() as tmp:
            parent = Path(tmp) / UNIT
            service_tree(parent)
            process = Mock(stdout=source)
            process.wait.return_value = status
            messages = {b"G": b"exits 0 0\n", b"A": probe.RECEIPT, b"F": b""}
            messages.update(replies or {})

            def respond(fd, message):
                self.sent.append(message)
                if message == b"G":
                    populate(parent / "workload", "")
                    account(parent / "workload", 2)
                    account(parent, 3)
                if message == b"A":
                    for group in ("observer", "workload"):
                        (parent / group).rename(Path(tmp) / group)
                if alter:
                    alter(parent, message)
                sink.write(messages[message])
                if message == b"F" or message in (replies or {}):
                    sink.close()

            with patch.object(probe, "service_path", return_value=parent), \
                    patch.object(probe, "membership"), patch.object(probe, "namespace", return_value="mount"), \
                    patch.object(probe, "send", side_effect=respond), \
                    patch.object(probe.bounded, "confirm_removed") as removed:
                self.removed = removed
                return probe.monitor("positive", UNIT, "marker", process, time.monotonic() + 3, 10)

    def test_accept_exact_dialogue_only_after_successful_wait(self):
        report = self.monitor()
        self.assertTrue(report["service_removed"])
        self.assertEqual(self.sent, [b"G", b"A", b"F"])
        self.removed.assert_called_once()
        with self.assertRaisesRegex(RuntimeError, "service failed"):
            self.monitor(status=125)
        self.removed.assert_not_called()

    def test_incomplete_wrong_or_repeated_reply_blocks_progress(self):
        for stage, payload in ((b"G", b"exits 0 0"), (b"G", b"exits -9 -9\n"),
                               (b"G", probe.RECEIPT), (b"A", probe.READY),
                               (b"A", probe.RECEIPT[:-1]), (b"F", b"\0"), (b"F", probe.RECEIPT)):
            with self.subTest(stage=stage, payload=payload):
                with self.assertRaisesRegex(RuntimeError, "malformed|trailing"):
                    self.monitor(replies={stage: payload})
                self.assertEqual(self.sent[-1], stage)
                self.removed.assert_not_called()

    def test_surviving_workload_or_new_client_member_blocks_acknowledgment(self):
        for stage, name, pids in ((b"G", "workload", "12"), (b"G", "observer", "99"),
                                  (b"A", "client", "10\n99"), (b"A", "", "99")):
            def change(parent, message):
                if message == stage:
                    populate(parent / name, pids)

            with self.subTest(stage=stage, name=name):
                with self.assertRaisesRegex(RuntimeError, "membership|tree"):
                    self.monitor(change)
                self.assertEqual(self.sent[-1], stage)

    def test_identical_files_in_replaced_group_block_acknowledgment(self):
        for stage, name in ((b"G", "workload"), (b"G", "observer"), (b"A", "client"), (b"A", "")):
            def replace(parent, message):
                if message == stage:
                    old = (parent / name).rename(parent.parent / "old")
                    shutil.copytree(old, parent / name)

            with self.subTest(stage=stage, name=name):
                with self.assertRaisesRegex(RuntimeError, "replaced"):
                    self.monitor(replace)
                self.assertEqual(self.sent[-1], stage)

    def test_parent_counters_cannot_drop_during_teardown(self):
        for name in ("cpu.stat", "memory.peak"):
            def regress(parent, message):
                if message == b"A":
                    path = parent / name
                    path.write_text(path.read_text().replace("usage_usec 3", "usage_usec 2")
                                    if name == "cpu.stat" else "8192")

            with self.subTest(name=name):
                with self.assertRaises(RuntimeError):
                    self.monitor(regress)
                self.assertEqual(self.sent, [b"G", b"A"])


class OwnershipTests(unittest.TestCase):
    parent = probe.service_path(UNIT)
    properties = (f"ControlGroup=/{parent.relative_to(probe.bounded.ROOT)}\nDescription=marker\n"
                  "MainPID=10\nTransient=yes\nActiveState=active\n").encode()

    def test_require_complete_identity_and_canonical_pid(self):
        for raw in (self.properties[:-1], self.properties + b"MainPID=10\n",
                    self.properties.replace(b"PID=10", b"PID=+10"),
                    self.properties.replace(b"PID=10", b"PID=1_0")):
            with self.subTest(raw=raw), patch.object(probe.bounded, "capture", return_value=(0, raw)):
                with self.assertRaises((ValueError, RuntimeError)):
                    probe.main_pid(UNIT, "marker", self.parent)

    def test_never_stop_if_latest_query_reports_another_group(self):
        calls = []

        def manager(command, *args):
            calls.append(command)
            if "stop" in command:
                return 0, b""
            if "MainPID" in " ".join(command):
                return 0, self.properties
            return 0, b"Description=marker\nControlGroup=/other.service\n"

        with patch.object(probe.bounded, "capture", side_effect=manager), \
                patch.object(probe.bounded, "confirm_removed"):
            try:
                probe.stop_owned(UNIT, "marker", 10)
            except (ValueError, RuntimeError):
                pass
        for i, command in enumerate(calls):
            if "stop" in command:
                self.assertGreater(i, 0)
                self.assertIn("MainPID", " ".join(calls[i - 1]))
                self.assertIn("ControlGroup", " ".join(calls[i - 1]))


if __name__ == "__main__":
    unittest.main()
