"""Offline trusted integration checks using real pipes and a simulated service."""

import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import geox_trusted as manager
from geox_trusted import bounded
import volume_preflight

UNIT = "geox-bounded-" + "a" * 32 + ".service"
PREVIEW = ["preview", "main.geox", "--limit", "1", "--json"]
RUN = ["run", "main.geox", "--output", "out/result.json"]
COUNTS = dict(input=1, filtered=0, invalid=0, processed=1, groups=1, output=1)
REPORT = dict(schema_version=1, ok=True, diagnostics=[])


def populate(group, pid=None):
    (group / "cgroup.procs").write_text("" if pid is None else str(pid))
    (group / "cgroup.events").write_text(f"populated {int(pid is not None)}")


def account(group, amount):
    (group / "memory.peak").write_text(str(amount * 4096))
    (group / "cpu.stat").write_text(f"usage_usec {amount}\nnr_throttled 0\nthrottled_usec 0")
    (group / "pids.events").write_text("max 0")
    for name in ("memory.events", "memory.events.local"):
        (group / name).write_text("max 0\noom 0\noom_kill 0\noom_group_kill 0")


def peer(tmp, argv):
    """Run the real fork, admission, observer, framing and ack logic offline."""
    bounded.ROOT = Path(tmp)
    parent = bounded.service_group(UNIT)
    parent.mkdir(parents=True)
    (parent / "client").mkdir()
    populate(parent)
    populate(parent / "client", os.getpid())
    account(parent, 1)
    for key, value in bounded.PARENT.items():
        (parent / key).write_text(value)
    (parent / "cgroup.controllers").write_text("cpu memory pids")
    (parent / "cgroup.subtree_control").write_text("")
    for path in ("libexec/geox/geox", "libexec/geox/geox-worker", "lib/libduckdb.so"):
        file = Path(tmp) / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.touch()

    def clear(group):
        for file in group.iterdir():
            file.unlink()

    leaf = parent / "workload"
    write_text = Path.write_text
    rmdir = Path.rmdir

    def write_control(path, value):
        if path == parent / "observer/cgroup.procs" and value == "0":
            populate(parent / "observer", os.getpid())
            return 1
        if path == parent / "cgroup.subtree_control":
            value = value.replace("+", "")
        if path == leaf / "memory.max":
            populate(leaf)
            account(leaf, 0)
            (leaf / "cgroup.kill").touch()
        return write_text(path, value)

    def remove_group(path):
        if path == leaf:
            clear(path)
        return rmdir(path)

    def capture(command, seconds, limit):
        if (seconds != 42 or limit != manager.MAX_FRAME or "/tools/geox" not in command
                or "--unshare-net" not in command or "--remount-ro" not in command):
            raise ValueError
        account(leaf, 2)
        account(parent, 4)
        if argv[0] == "preview":
            report = dict(REPORT, preview=dict(counts=COUNTS, rows=[{"count": 1}]))
        else:
            report = dict(REPORT, counts=COUNTS, run=dict(counts=COUNTS))
        raw = json.dumps(report).encode() + b"\n"
        group = "/" + str(parent.relative_to(bounded.ROOT))
        return 0, f"{group}\n0 json {len(raw)}\n".encode() + raw

    def volume(fd, project, limit):
        if project != Path(tmp) or limit != 1 << 30:
            raise ValueError
        return {}

    with patch.object(manager.resource, "getrlimit", return_value=(0, 0)), \
            patch.object(bounded, "check_core"), patch.object(manager, "membership"), \
            patch.object(manager, "wait_for_empty_workload", side_effect=clear), \
            patch.object(bounded, "verify_service", return_value="/" + str(parent.relative_to(bounded.ROOT))), \
            patch.object(volume_preflight, "inspect_volume", side_effect=volume), \
            patch.object(Path, "write_text", write_control), patch.object(Path, "rmdir", remove_group), \
            patch.object(bounded, "capture", side_effect=capture):
        fd = os.open(tmp, os.O_DIRECTORY)
        try:
            identity = json.dumps(bounded.directory_identity(fd))
        finally:
            os.close(fd)
        manager.client(UNIT, identity, tmp, tmp, argv)


class Integration(unittest.TestCase):
    def exchange(self, argv, alter=None, *, removal_error=None):
        with tempfile.TemporaryDirectory() as tmp, patch.object(bounded, "ROOT", Path(tmp)), \
                patch.object(manager, "membership"), patch.object(bounded, "confirm_removed") as removed, \
                subprocess.Popen([sys.executable, "-I", "-B", __file__, "--peer", tmp, *argv],
                                 stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                 stderr=subprocess.DEVNULL, bufsize=0) as process:
            self.removed = removed
            removed.side_effect = removal_error
            deadline = time.monotonic() + 4
            parent = bounded.service_group(UNIT)
            original = manager.send

            def send(fd, message):
                if alter:
                    alter(parent, message)
                original(fd, message)

            try:
                manager.expect(process.stdout.fileno(), manager.frame(UNIT, "ready"), deadline)
                with patch.object(manager, "send", side_effect=send):
                    return manager.monitor(process, deadline, UNIT, process.pid, manager.report_format(argv))
            finally:
                process.stdin.close()
                process.wait(timeout=3)

    def test_real_client_and_observer_pipes(self):
        code, raw = self.exchange(PREVIEW)
        self.assertEqual(code, 0)
        self.assertEqual(json.loads(raw)["preview"]["rows"], [{"count": 1}])
        self.removed.assert_called_once()
        code, raw = self.exchange(RUN)
        self.assertEqual(code, 0)
        self.assertIn(b"out/result.json", raw)
        self.removed.assert_called_once()

    def test_usage_returns_only_after_client_checks_and_teardown(self):
        def client_only(parent, message):
            self.assertEqual(message, manager.frame(UNIT, "ack usage"))
            self.assertEqual({p.name for p in parent.iterdir() if p.is_dir()}, {"client"})
        code, raw = self.exchange(["--json", *RUN, "--client"], client_only)
        self.assertEqual(code, 2)
        self.assertEqual(json.loads(raw)["diagnostics"][0]["code"], "GX-CLI-001")
        bounded.check_report("run", 2, raw)
        self.removed.assert_called_once()
        code, raw = self.exchange(["preview", "a", "--limit", "0"], client_only)
        self.assertEqual(code, 2)
        self.assertTrue(raw.startswith(b"error[GX-CLI-001]"))
        self.assertIn(b"--limit", raw)
        self.removed.assert_called_once()
        with self.assertRaisesRegex(RuntimeError, "still present"):
            self.exchange(["run"], client_only, removal_error=RuntimeError("still present"))

    def test_usage_rejects_wrong_identity_status_framing_and_size(self):
        group = "/" + str(bounded.service_group(UNIT).relative_to(bounded.ROOT))
        valid = f"{group}\n2 text 4\nbad\n".encode()
        for bad in (valid.replace(b"2 text", b"0 text"), valid.replace(b"2 text", b"2 json"),
                    valid.replace(UNIT.encode(), b"other.service"), valid[:-1], valid + b"extra",
                    valid.replace(b"bad", b"a\nb"), b"x" * (manager.MAX_USAGE + 1)):
            process = Mock()
            process.wait.return_value = 0
            with tempfile.TemporaryFile() as stream, patch.object(bounded, "confirm_removed") as removed:
                stream.write(bad)
                stream.seek(0)
                process.stdout = stream
                with self.assertRaises(ValueError):
                    manager.receive_report(process, time.monotonic() + 2, UNIT, "text", usage=True)
                removed.assert_not_called()

    def test_unconfirmed_admission_cannot_emit_diagnostic(self):
        with patch.object(manager, "main_pid", side_effect=RuntimeError("missing unit")), \
                patch.object(manager, "expect"), patch.object(manager, "monitor") as monitor, \
                patch.object(bounded, "capture") as stop, patch.object(bounded, "check_core"), \
                patch.object(bounded, "confirm_removed"), patch.object(subprocess, "Popen"), \
                patch.object(manager.resource, "setrlimit"), patch.object(signal, "signal"), \
                patch.object(bounded, "write_report") as report, self.assertRaisesRegex(RuntimeError, "missing unit"):
            manager.main(["--live", "/prefix", "--", "run", "--json"])
        stop.assert_not_called()
        monitor.assert_not_called()
        report.assert_not_called()

    def test_replaced_or_inconsistent_client_blocks_release(self):
        for path, value in (("client/cgroup.procs", "99"), ("workload/cgroup.events", "populated 1"),
                            ("memory.swap.max", "1"), ("workload/memory.oom.group", "0"),
                            ("observer/cgroup.procs", "99"), ("cgroup.procs", "123")):
            def alter(parent, message):
                if message == manager.frame(UNIT, "ack ready"):
                    (parent / path).write_text(value)
            with self.subTest(path=path), self.assertRaises((ValueError, RuntimeError)):
                self.exchange(PREVIEW, alter)
            self.removed.assert_not_called()

    def test_teardown_rejects_lost_counters_and_new_oom(self):
        for path, value in (("memory.peak", "1"), ("cpu.stat", "usage_usec 2\nnr_throttled 0\nthrottled_usec 0"),
                            ("memory.events.local", "max 1\noom 1\noom_kill 1\noom_group_kill 1")):
            def alter(parent, message):
                if message == manager.frame(UNIT, "ack drained"):
                    (parent / path).write_text(value)
            with self.subTest(path=path), self.assertRaises((ValueError, RuntimeError)):
                self.exchange(PREVIEW, alter)
            self.removed.assert_not_called()

    def test_arguments_cannot_change_caps_or_dispatch(self):
        with patch.object(bounded, "check_install"):
            options, args = manager.job(Path("/prefix"), PREVIEW)
            self.assertEqual(options.geox, Path("/prefix/libexec/geox/geox"))
            self.assertEqual(args, PREVIEW[:-1])
            for argv in (["--client", *RUN], ["help"], [*RUN, "--max-bytes", "123"],
                         ["preview", "main.geox", "--limit", "0"], ["run", "m", "--output", "../out"]):
                with self.assertRaises((ValueError, manager.entry.UsageError)):
                    manager.job(Path("/prefix"), argv)
            with self.assertRaises(ValueError):
                manager.job(Path("relative"), PREVIEW)

    def test_control_protocol_rejects_malformed_receipt(self):
        for bad in (b"", manager.frame(UNIT, "complete"), manager.frame("other", "drained"),
                    manager.frame(UNIT, "drained")[:-1], b"x" * 200):
            reader, writer = os.pipe()
            with os.fdopen(reader, "rb"), os.fdopen(writer, "wb") as output:
                os.write(writer, bad)
                output.close()
                with self.assertRaises(RuntimeError):
                    manager.expect(reader, manager.frame(UNIT, "drained"), time.monotonic() + 1)

    def test_blocked_or_oversized_report(self):
        reader, writer = os.pipe()
        with os.fdopen(reader, "rb"), os.fdopen(writer, "wb"):
            os.write(writer, b"short")
            with self.assertRaises(TimeoutError):
                bounded.read_pipe(reader, time.monotonic() + .02, 10)
            os.write(writer, b"oversized")
            with self.assertRaises(ValueError):
                bounded.read_pipe(reader, time.monotonic() + 1, 5)

    def test_interrupted_final_delivery_cannot_repeat_publication(self):
        with patch.object(manager, "launch", return_value=(0, b"published\n")) as launch, \
                patch.object(bounded, "write_report", side_effect=InterruptedError) as send, \
                patch.object(manager.resource, "setrlimit") as disable, \
                patch.object(signal, "signal") as install, self.assertRaises(InterruptedError):
            manager.main(["--live", "/prefix", "--", *RUN])
        install.assert_any_call(signal.SIGINT, bounded.interrupted)
        install.assert_any_call(signal.SIGTERM, bounded.interrupted)
        disable.assert_called_once_with(manager.resource.RLIMIT_CORE, (0, 0))
        launch.assert_called_once_with("/prefix", RUN)
        send.assert_called_once_with(b"published\n", fd=1)

    def test_signal_and_timeout_stop_only_owned_service(self):
        for pid in (10, 11, ValueError()):
            for failure in (TimeoutError(), InterruptedError(), KeyboardInterrupt()):
                with patch.object(manager, "main_pid", side_effect=[10, pid]), \
                        patch.object(manager, "expect"), patch.object(manager, "monitor", side_effect=failure), \
                        patch.object(bounded, "capture", return_value=(0, b"")) as stop, \
                        patch.object(bounded, "confirm_removed") as removed, \
                        patch.object(subprocess, "Popen") as popen:
                    process = popen.return_value.__enter__.return_value
                    process.poll.return_value = None
                    with self.assertRaises(type(failure)):
                        manager.supervise([], "/project", "/prefix", PREVIEW)
                    process.kill.assert_called_once()
                    removed.assert_called_once()
                    invocation = popen.call_args.args[0]
                    for flag in ("DelegateSubgroup=client", "MemoryMax=512M", "TasksMax=64",
                                 "RuntimeMaxSec=45s", "TimeoutStopSec=2s", "KillMode=control-group"):
                        self.assertIn(flag, invocation)
                    if pid == 10:
                        self.assertEqual(stop.call_args.args[0][-2], "stop")
                    else:
                        stop.assert_not_called()

    def test_no_fallback_when_volume_or_exit_uncertain(self):
        with patch.object(bounded, "check_core"), patch.object(manager, "supervise", side_effect=OSError), \
                patch.object(bounded, "launch") as fallback, patch.object(bounded, "write_report") as send, \
                patch.object(signal, "signal"), patch.object(manager.resource, "setrlimit"), \
                self.assertRaises(OSError):
            manager.main(["--live", "/prefix", "--", *RUN])
        send.assert_not_called()
        fallback.assert_not_called()


if __name__ == "__main__":
    if sys.argv[1:2] == ["--peer"]:
        peer(sys.argv[2], sys.argv[3:])
    else:
        unittest.main()
