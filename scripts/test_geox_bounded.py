"""Synthetic checks only. No systemd, mounts or GeoX execution."""
import fcntl
import json
import os
from pathlib import Path
import subprocess
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import geox_bounded as job

TABLE = """1 0 0:1 / / ro - tmpfs none rw
2 1 0:2 / /proc ro - proc none rw
3 1 0:3 / /sys/fs/cgroup ro - cgroup2 none rw
4 1 7:1 / /work rw,nodev,nosuid - ext4 /dev/loop1 rw
5 1 0:6 /null /dev/null rw,nosuid - devtmpfs none rw
"""
UNIT = "geox-bounded-test.service"
GROUP = "/user.slice/" + UNIT
PROPERTIES = f"Description=own\nControlGroup={GROUP}\n".encode()


class Bounded(unittest.TestCase):
    def setUp(self):
        self.opts = SimpleNamespace(geox=Path("/tools/geox"), libduckdb=Path("/external/lib.so"),
                                    project=Path("/volume"), max_bytes=4096, report_format="json",
                                    mode="run", source="main.geox", output="out/x", limit=None)

    def test_only_run_can_write(self):
        preview = TABLE.replace("rw,nodev", "ro,nodev")
        job.check_mounts(TABLE, "7:1", "run")
        job.check_mounts(preview, "7:1", "preview")
        with self.assertRaises(ValueError):
            job.check_mounts(TABLE, "7:1", "preview")
        for table in [preview, "", TABLE + TABLE, TABLE.replace("nodev", "dev"),
                      TABLE.replace("ext4", "tmpfs"), TABLE.replace("7:1", "7:2"),
                      TABLE.replace("/proc ro", "/proc rw"), TABLE.replace("/ /work", "/sub /work"),
                      TABLE + "5 1 0:5 / /tmp rw - tmpfs none rw",
                      TABLE + "5 1 0:5 / /work/in ro - ext4 /dev/x rw",
                      TABLE + "5 1 7:1 / /alias ro - ext4 /dev/x rw"]:
            with self.subTest(table=table), self.assertRaises(ValueError):
                job.check_mounts(table, "7:1", "run")

    def test_fake_device_and_control_mounts(self):
        for table in [
            TABLE.replace("/dev/null", "/dev/zero"),
            TABLE.replace("rw,nosuid", "rw,nosuid,nodev"),
            TABLE + "6 1 0:6 /null /dev/null rw,nosuid - devtmpfs none rw",
            TABLE + "6 1 0:6 / /dev/null/sub ro - tmpfs none rw",
            TABLE.replace("/ /sys/fs/cgroup", "/other /sys/fs/cgroup"),
            TABLE + "6 3 0:6 / /sys/fs/cgroup/x/memory.max ro - tmpfs none rw",
            TABLE + "6 2 0:6 / /proc/self/cgroup ro - tmpfs none rw",
            TABLE.replace("/ /sys/fs/cgroup", "/  /sys/fs/cgroup"),
            TABLE.replace("/sys/fs/cgroup ro", "/sys/fs/cgroup ro rw"),
            TABLE.replace("cgroup2 none rw", "cgroup2 none rw shifted"),
        ]:
            with self.subTest(table=table), self.assertRaises(ValueError):
                job.check_mounts(table, "7:1", "run")
        for kind, minor in [(job.stat.S_IFREG, 3), (job.stat.S_IFLNK, 3),
                            (job.stat.S_IFCHR, 5), (job.stat.S_IFBLK, 3)]:
            info = SimpleNamespace(st_mode=kind, st_rdev=job.os.makedev(1, minor))
            with patch.object(job.os, "lstat", return_value=info), self.assertRaises(ValueError):
                job.check_mounts(TABLE, "7:1", "run")

    def test_workspace_inode(self):
        with patch.object(job.os, "stat", return_value=SimpleNamespace(st_dev=1, st_ino=5)), \
                patch.object(Path, "cwd", return_value=Path("/work")), \
                patch.object(job.os, "statvfs") as vfs, self.assertRaises(ValueError):
            job.workspace(dict(device="0:1", inode=4), "run")
        vfs.assert_not_called()

    def test_no_piped_or_unknown_dumps(self):
        for pattern in [b"|/usr/lib/dump\n", b"\n", b"@socket"]:
            with patch.object(Path, "read_bytes", return_value=pattern), \
                    patch.object(job, "supervise") as run, self.assertRaises(ValueError):
                job.launch(self.opts)
            run.assert_not_called()
        with patch.object(Path, "read_bytes", side_effect=FileNotFoundError), \
                self.assertRaises(FileNotFoundError):
            job.check_core()

    def test_controls_and_events(self):
        files = {**job.CONTROLS, "cgroup.procs": str(job.os.getpid()),
                 "cgroup": "0::" + GROUP, "memory.events": "oom 0\noom_kill 0",
                 "cpu.stat": "usage_usec 123", "pids.events": "max 0", "memory.peak": "12"}
        with patch.object(Path, "read_text", lambda path: files[path.name]), \
                patch.object(job.resource, "getrlimit", return_value=(0, 0)):
            self.assertEqual(job.verify_service(UNIT), GROUP)
            for key, val in [("memory.max", "max"), ("cpu.max", "max 100000"),
                             ("pids.events", "max 1"), ("memory.events", "oom 0\noom_kill 1"),
                             ("cpu.stat", ""), ("cgroup.procs", "0"), ("cgroup", "0::/../" + UNIT),
                             ("cgroup", "0::/another.service"), ("memory.peak", "0")]:
                with patch.dict(files, {key: val}), self.assertRaises(ValueError):
                    job.verify_service(UNIT)

    def test_caps_and_timeout(self):
        cmd = [sys.executable, "-I", "-B", "-c"]
        self.assertEqual(job.capture(cmd + ["print('xyz')"], 3, 4), (0, b"xyz\n"))
        with self.assertRaises(ValueError):
            job.capture(cmd + ["print('xyz')"], 3, 3)
        with self.assertRaises(TimeoutError):
            job.capture(cmd + ["import time; time.sleep(5)"], 0.05, 4)

    def test_reply_frame(self):
        raw = GROUP.encode() + b"\n5 json 3\n{}\n"
        self.assertEqual(job.unpack(raw, UNIT), (job.ROOT / GROUP[1:], 5, b"{}\n"))
        for data in [raw[:-1], raw + b"extra", raw.replace(b"5 ", b"8 "), b"", raw.replace(b"{}", b"\n}"),
                     raw.replace(b"json", b"text"), raw.replace(b"json", b"other"),
                     raw.replace(b"/user.slice", b"//user.slice"), raw.replace(b"test", b"no"),
                     raw.replace(b"/user.slice", b"/user.slice/."), raw.replace(b"/user", b"/u\rser")]:
            with self.assertRaises(ValueError):
                job.unpack(data, UNIT)

    def service_reply(self, report, status=0):
        args = job.arguments(self.opts)
        cmd = job.command(self.opts, UNIT, "own", {}, args)
        self.assertEqual(cmd[-7:], [UNIT, "{}", self.opts.report_format, *args])
        raw = json.dumps(report).encode() + b"\n"
        with patch.object(job, "capture", return_value=(status, raw)) as cli, \
                patch.object(job.os, "fstat", return_value=SimpleNamespace(st_mode=job.stat.S_IFIFO)), \
                patch.object(job, "workspace"), patch.object(job, "check_core"), \
                patch.object(job, "verify_service", return_value=GROUP), \
                patch.object(job, "write_report") as output:
            try:
                job.inside(*cmd[-7:])
            except BaseException:
                output.assert_not_called()
                raise
        cli.assert_called_once_with(["/tools/geox", *args, "--json"], 40, job.LIMIT)
        output.assert_called_once()
        frame = output.call_args.args[0]
        # The management process should only forward bytes after checking
        # framing and teardown. It must never deserialize the reply.
        with patch.object(job.secrets, "token_hex", side_effect=["test", "marker"]), \
                patch.object(job, "capture", return_value=(0, frame)), \
                patch.object(job, "confirm_removed") as removed, \
                patch.object(json, "loads", side_effect=AssertionError):
            code, data = job.supervise(self.opts, {}, args)
        removed.assert_called_once_with(job.ROOT / GROUP[1:])
        self.assertEqual(code, status)
        return data

    def test_service_formats_run_preview_and_diagnostics(self):
        counts = dict(input=3, filtered=1, invalid=0, processed=2, groups=2, output=2)
        success = dict(schema_version=1, ok=True, diagnostics=[])
        run = dict(success, counts=counts, run=dict(counts=counts))
        preview = dict(success, preview=dict(counts=counts, partial=True, ordered=False,
                                            returned=1, rows=[dict(value="東京")]))
        diagnostic = dict(severity="error", code="GX-PARSE-001", message="Syntax error.",
                          span=dict(file="a", start=1, end=3), hint="Check the token.")
        error = dict(schema_version=1, ok=False, diagnostics=[diagnostic])
        self.assertEqual(self.service_reply(run), json.dumps(run).encode() + b"\n")
        self.opts.report_format = "text"
        self.assertEqual(self.service_reply(run),
                         b"The result of `main.geox` is in `out/x`.\ninput rows: 3\nfiltered: 1\n"
                         b"invalid: 0\nprocessed: 2\ngroups: 2\noutput rows: 2\n")
        self.opts.mode, self.opts.output, self.opts.limit = "preview", None, 1
        self.assertEqual(self.service_reply(preview),
                         ('Partial preview, showing 1 of 2 output rows (order unspecified).\n'
                          'First rows after full validation. No file written.\n[{"value":"東京"}]\n').encode())
        self.assertEqual(self.service_reply(error, 2),
                         b"error[GX-PARSE-001]: Syntax error.\n  at a, bytes 1..3\n  hint: Check the token.\n")
        self.opts.report_format = "json"
        for report, status in [(preview, 0), (error, 2)]:
            self.assertEqual(self.service_reply(report, status), json.dumps(report).encode() + b"\n")

    def test_invalid_or_oversized_text_never_falls_back(self):
        for self.opts.report_format in ("other", None):
            with patch.object(job, "capture") as start, self.assertRaises(ValueError):
                job.supervise(self.opts, {}, job.arguments(self.opts))
            start.assert_not_called()
        self.opts.report_format = "text"
        with self.assertRaises(ValueError):
            self.service_reply(dict(ok=True, run={}))
        counts = dict(input=3, filtered=1, invalid=0, processed=2, groups=2, output=2)
        self.opts.source = "x" * 1024
        with patch.object(job, "LIMIT", 512), self.assertRaises(ValueError):
            self.service_reply(dict(schema_version=1, ok=True, diagnostics=[],
                                    counts=counts, run=dict(counts=counts)))

    def test_cli_report_envelope(self):
        counts = dict(output=1)
        success = dict(schema_version=1, ok=True, diagnostics=[])
        run = dict(success, counts=counts, run=dict(counts=counts))
        preview = dict(success, preview=dict(counts=counts, rows=[dict(x=1)]))
        failure = dict(schema_version=1, ok=False, diagnostics=[dict(severity="error")])

        def encode(report):
            return json.dumps(report).encode() + b"\n"

        job.check_report("run", 0, encode(run))
        job.check_report("preview", 0, encode(preview))
        job.check_report("run", 5, encode(failure))
        for report in [preview, dict(run, schema_version=True), dict(run, diagnostics={}),
                       dict(run, diagnostics=failure["diagnostics"]), dict(run, ok=1),
                       dict(run, preview={}), dict(run, counts=dict(output=True)),
                       dict(run, extra=float("nan"))]:
            with self.subTest(report=report), self.assertRaises(ValueError):
                job.check_report("run", 0, encode(report))
        for key in ["preview", "rows", "counts", "run"]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                job.check_report("preview", 5, encode({**failure, key: []}))
        for raw in [encode(dict(failure, diagnostics=[])), encode(failure)[:-1],
                    encode(failure).replace(b'{', b'{"ok":true,', 1), encode(preview)]:
            with self.assertRaises(ValueError):
                job.check_report("preview", 5, raw)

    def test_stop_own_service_only(self):
        for result in [(1, PROPERTIES), (0, PROPERTIES.replace(b"own", b"another")),
                       (0, b"Description=other\n" + PROPERTIES), (0, PROPERTIES[:-1])]:
            with self.subTest(result=result), patch.object(job, "capture", return_value=result) as capture, \
                    self.assertRaises(ValueError):
                job.stop(UNIT, "own")
            self.assertEqual(capture.call_count, 1)

    def test_stop_checks_group_disappeared(self):
        group = job.ROOT / GROUP[1:]
        with patch.object(job, "capture", side_effect=[(0, PROPERTIES), (0, b"")]) as capture, \
                patch.object(Path, "stat", autospec=True, side_effect=[None, FileNotFoundError, None]) as stat, \
                patch.object(job.time, "sleep"):
            job.stop(UNIT, "own")
        self.assertEqual(capture.call_args_list[0].args[0],
                         [*job.CONTROL, "show", "--property=Description,ControlGroup", UNIT])
        self.assertEqual(capture.call_args.args[0], [*job.CONTROL, "stop", UNIT])
        self.assertEqual([call.args[0] for call in stat.call_args_list],
                         [group, group, group.parent / "cgroup.events"])

    def test_stop_without_valid_group_is_unconfirmed(self):
        for props in [b"Description=own\n", PROPERTIES + b"ControlGroup=/other\n",
                      PROPERTIES.replace(b"test", b"other"), PROPERTIES.replace(b"user.slice", b"..")]:
            with self.subTest(props=props), \
                    patch.object(job, "capture", side_effect=[(0, props), (0, b"")]) as capture, \
                    patch.object(job, "confirm_removed") as confirm, self.assertRaises(ValueError):
                job.stop(UNIT, "own")
            self.assertEqual(capture.call_args.args[0], [*job.CONTROL, "stop", UNIT])
            confirm.assert_not_called()

    def test_stop_failure_does_not_mask_job_fault(self):
        for stop_status, stat_error in [(1, None), (0, None), (0, FileNotFoundError), (0, PermissionError)]:
            props = PROPERTIES.replace(b"own", b"GeoX bounded marker")
            with self.subTest(stop=stop_status, stat=stat_error), \
                    patch.object(job.secrets, "token_hex", side_effect=["test", "marker"]), \
                    patch.object(job, "capture", side_effect=[TimeoutError, (0, props), (stop_status, b"")]), \
                    patch.object(Path, "stat", side_effect=stat_error), patch.object(job.time, "sleep"), \
                    patch.object(job, "command"), patch.object(job, "warn") as warning, \
                    self.assertRaises(TimeoutError):
                job.supervise(self.opts, {}, job.arguments(self.opts))
            warning.assert_called_once_with("Service shutdown unconfirmed for " + UNIT)

    def test_cleanup_after_fault_no_fallback(self):
        for fault in [TimeoutError(), KeyboardInterrupt(), (1, b""), (0, b"partial")]:
            with patch.object(job.secrets, "token_hex", side_effect=["test", "marker"]), \
                    patch.object(job, "capture", side_effect=[fault]) as capture, \
                    patch.object(job, "stop") as stop, \
                    self.assertRaises((TimeoutError, KeyboardInterrupt, ValueError)):
                job.supervise(self.opts, {}, job.arguments(self.opts))
            self.assertEqual(capture.call_count, 1)
            stop.assert_called_once_with(UNIT, "GeoX bounded marker")

    def test_job_must_be_removed(self):
        with patch.object(Path, "stat"), patch.object(job.time, "sleep"), \
                self.assertRaises(RuntimeError):
            job.confirm_removed(Path("/fake"))

    def test_report_short_writes(self):
        with patch.object(job.os, "write", side_effect=[2, 1]) as write:
            job.write_report(b"{}\n")
        self.assertEqual([call.args[0] for call in write.call_args_list], [1, 1])
        self.assertEqual([bytes(call.args[1]) for call in write.call_args_list], [b"{}\n", b"\n"])
        with patch.object(job.os, "write", return_value=3) as write:
            job.write_report(b"{}\n", fd=2)
        write.assert_called_once_with(2, b"{}\n")
        with patch.object(job.os, "write", return_value=0), self.assertRaises(ValueError):
            job.write_report(b"{}\n")

    def run_report(self, write, stderr, mode="normal", size=3):
        # Exercise interpreter shutdown without starting a service.
        code = """
import os
import signal
import sys
sys.path.insert(0, sys.argv.pop(1))
import geox_bounded as job
mode = sys.argv.pop(1)
size = int(sys.argv.pop(1))
job.REPORT_SECONDS = 0.05 if mode == "timeout" else 10
if mode == "occupied":
    signal.setitimer(signal.ITIMER_REAL, 60, 60)
if mode == "blocked":
    signal.pthread_sigmask(signal.SIG_BLOCK, [signal.SIGALRM])
previous = signal.getsignal(signal.SIGALRM)
def launch(options):
    assert options.report_format == "json"
    if mode == "interrupt":
        import threading
        threading.Timer(0.05, os.kill, args=(os.getpid(), signal.SIGTERM)).start()
    return 0, b'x' * (size - 1) + b'\\n'
job.launch = launch
result = job.main()
assert signal.getsignal(signal.SIGALRM) == previous
remaining, interval = signal.getitimer(signal.ITIMER_REAL)
if mode == "occupied":
    assert 0 < remaining <= 60 and interval == 60
else:
    assert remaining == interval == 0
if mode == "blocked":
    assert signal.SIGALRM in signal.pthread_sigmask(signal.SIG_BLOCK, [])
sys.exit(result)
"""
        cmd = [sys.executable, "-I", "-B", "-c", code, str(Path(job.__file__).parent), mode, str(size),
               "--geox", "/test", "--project", "/volume", "--libduckdb", "/test",
               "--max-bytes", "1024", "preview", "main.geox", "--limit", "1"]
        return subprocess.run(cmd, stdout=write, stderr=stderr, timeout=5)

    def test_broken_report_pipe_preserves_incomplete_exit(self):
        read, write = os.pipe()
        os.close(read)
        try:
            for stderr in [subprocess.PIPE, subprocess.STDOUT]:
                result = self.run_report(write, stderr)
                self.assertEqual(result.returncode, 125, result.stderr)
                if stderr == subprocess.PIPE:
                    self.assertIn(b"Check for a committed file", result.stderr)
                    self.assertNotIn(b"Exception ignored", result.stderr)
        finally:
            os.close(write)

    def test_full_report_pipe_exits_without_drain(self):
        read, write = os.pipe()
        try:
            size = fcntl.fcntl(write, fcntl.F_GETPIPE_SZ)
            flags = fcntl.fcntl(write, fcntl.F_GETFL)
            self.assertEqual(os.write(write, b"x" * size), size)
            for mode in ["interrupt", "timeout"]:
                with self.subTest(mode=mode):
                    result = self.run_report(write, subprocess.STDOUT, mode)
                    self.assertEqual(result.returncode, 125)
                    self.assertEqual(fcntl.fcntl(write, fcntl.F_GETFL), flags)
        finally:
            os.close(read)
            os.close(write)

    def test_timeout_after_partial_report(self):
        read, write = os.pipe()
        try:
            size = fcntl.fcntl(write, fcntl.F_GETPIPE_SZ)
            try:
                result = self.run_report(write, subprocess.PIPE, "timeout", size + 1)
            finally:
                os.close(write)
            self.assertEqual(result.returncode, 125, result.stderr)
            self.assertIn(b"Check for a committed file", result.stderr)
            self.assertEqual(os.read(read, size + 1), b"x" * size)
        finally:
            os.close(read)

    def test_unavailable_alarm_is_preserved(self):
        for mode in ["occupied", "blocked"]:
            with self.subTest(mode=mode):
                result = self.run_report(subprocess.PIPE, subprocess.PIPE, mode)
                self.assertEqual(result.returncode, 125, result.stderr)
                self.assertFalse(result.stdout)
        with patch.object(job.signal, "getitimer", return_value=(10, 0)), \
                patch.object(job, "check_core") as core, self.assertRaises(ValueError):
            job.launch(self.opts)
        core.assert_not_called()

    def test_service_alarm_checked_before_publication(self):
        for mask, timer in [({job.signal.SIGALRM}, (0, 0)), (set(), (10, 0))]:
            with self.subTest(mask=mask, timer=timer), \
                    patch.object(job.signal, "pthread_sigmask", return_value=mask), \
                    patch.object(job.signal, "getitimer", return_value=timer), \
                    patch.object(job.os, "fstat", return_value=SimpleNamespace(st_mode=job.stat.S_IFIFO)), \
                    patch.object(job, "check_core"), patch.object(job, "workspace"), \
                    patch.object(job, "verify_service", return_value=GROUP), \
                    patch.object(job, "capture") as cli, self.assertRaises(ValueError):
                job.inside(UNIT, "{}", "json", *job.arguments(self.opts))
            cli.assert_not_called()

    def test_arguments_and_namespace(self):
        for mode in ("run", "preview"):
            if mode == "preview":
                self.opts.mode, self.opts.output, self.opts.limit = mode, None, 1
            args = job.arguments(self.opts)
            cmd = job.command(self.opts, UNIT, "own", {}, args)
            self.assertEqual(cmd[cmd.index("/work") - 2],
                             "--bind" if mode == "run" else "--ro-bind")
            self.assertEqual(cmd.count("/dev/null"), 2)
            self.assertIn("LimitCORE=0", cmd)
            self.assertIn("KillMode=control-group", cmd)
            self.assertIn("--expand-environment=no", cmd)
            self.assertEqual(cmd[-4:], args)
        for source in ("/absolute", "../main", "--json"):
            self.opts.source = source
            with self.assertRaises(ValueError):
                job.arguments(self.opts)


if __name__ == "__main__":
    unittest.main()
