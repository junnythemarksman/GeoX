"""Synthetic checks only. No systemd, mounts or GeoX execution."""
import fcntl
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import geox_bounded as job
import volume_preflight

TABLE = """1 0 0:1 / / ro - tmpfs none rw
2 1 0:2 / /proc ro - proc none rw
3 1 0:3 / /sys/fs/cgroup ro - cgroup2 none rw
4 1 7:1 / /work rw,nodev,nosuid - ext4 /dev/loop1 rw
5 1 0:6 /null /dev/null rw,nosuid - devtmpfs none rw
"""
TOKEN = "a" * 32
UNIT = f"geox-bounded-{TOKEN}.service"
GROUP = "/" + str(job.service_group(UNIT).relative_to(job.ROOT))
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
        events = "max 0\noom 0\noom_kill 0\noom_group_kill 0"
        parent = job.service_group(UNIT)
        files = {Path("/proc/self/cgroup"): f"0::{GROUP}/workload\n",
                 parent / "cgroup.controllers": "cpu memory pids", parent / "cgroup.procs": "",
                 parent / "observer/cgroup.procs": str(os.getpid()),
                 parent / "workload/cgroup.procs": str(os.getpid())}
        for group, limits in [(parent, job.PARENT), (parent / "workload", job.WORKLOAD)]:
            data = {**limits, "memory.events": events, "memory.events.local": events,
                    "cpu.stat": "usage_usec 123", "pids.events": "max 0", "memory.peak": "12"}
            files.update({group / key: value for key, value in data.items()})
        with patch.object(Path, "read_text", lambda path: files[path]), \
                patch.object(job.resource, "getrlimit", return_value=(0, 0)):
            self.assertEqual(job.verify_service(UNIT), GROUP)
            with self.assertRaises(ValueError):
                job.verify_service(UNIT, observer=True)
            with patch.dict(files, {Path("/proc/self/cgroup"): f"0::{GROUP}/observer\n"}):
                self.assertEqual(job.verify_service(UNIT, observer=True), GROUP)
                with self.assertRaises(ValueError):
                    job.verify_service(UNIT)
            for key, val in [("memory.max", "max"), ("cpu.max", "max 100000"),
                             ("pids.events", "max 1"), ("memory.events", "oom 0\noom_kill 1"),
                             ("cpu.stat", ""), ("memory.peak", "0"), ("memory.oom.group", "2"),
                             ("memory.events.local", events.replace("oom_group_kill 0", "oom_group_kill 1"))]:
                for group in [parent, parent / "workload"]:
                    with patch.dict(files, {group / key: val}), self.assertRaises(ValueError):
                        job.verify_service(UNIT)
            for key, val in [(parent / "cgroup.procs", "3"), (parent / "cgroup.controllers", "cpu"),
                             (parent / "workload/cgroup.procs", "0"),
                             (Path("/proc/self/cgroup"), f"0::/unrelated/{UNIT}/workload\n")]:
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
                     raw.replace(b"/user.slice", b"//user.slice"), raw.replace(TOKEN.encode(), b"no"),
                     raw.replace(b"app.slice", b"other.slice"), raw.replace(b"/user", b"/" + b"x" * 4096),
                     raw.replace(b"/user.slice", b"/user.slice/."), raw.replace(b"/user", b"/u\rser")]:
            with self.assertRaises(ValueError):
                job.unpack(data, UNIT)

    def observer_reply(self, frame, *, actual=None, volumes=None):
        identity = [2, 3, 4, 5]
        cmd = job.command(self.opts, UNIT, "own", identity, job.arguments(self.opts))
        with patch.object(job.os, "fstat", return_value=SimpleNamespace(st_mode=job.stat.S_IFIFO)), \
                patch.object(job, "directory_identity", return_value=actual or identity), \
                patch.object(job, "check_core"), patch.object(job, "check_install"), \
                patch.object(job, "verify_service", return_value=GROUP), \
                patch.object(job.os, "open", return_value=999), patch.object(job.os, "close") as close, \
                patch.object(volume_preflight, "inspect_volume", side_effect=volumes or [{}, {}]) as inspect, \
                patch.object(job, "run_workload", return_value=frame) as workload, \
                patch.object(job, "write_report") as output:
            try:
                job.observe(*cmd[cmd.index("--observer") + 1:])
            except BaseException:
                output.assert_not_called()
                if actual is not None:
                    inspect.assert_not_called()
                    workload.assert_not_called()
                raise
        close.assert_called_once_with(999)
        self.assertEqual(inspect.call_count, 2)
        workload.assert_called_once()
        output.assert_called_once()
        return output.call_args.args[0]

    def service_reply(self, report, status=0):
        args = job.arguments(self.opts)
        cmd = job.workload_command(self.opts, UNIT, {}, args)
        self.assertEqual(cmd[-6:], [UNIT, "{}", *args])
        raw = json.dumps(report).encode() + b"\n"
        with patch.object(job, "capture", return_value=(status, raw)) as cli, \
                patch.object(job.os, "fstat", return_value=SimpleNamespace(st_mode=job.stat.S_IFIFO)), \
                patch.object(job, "workspace"), patch.object(job, "check_core"), \
                patch.object(job, "verify_service", return_value=GROUP), \
                patch.object(job, "write_report") as output:
            try:
                job.inside(*cmd[-6:])
            except BaseException:
                output.assert_not_called()
                raise
        cli.assert_called_once_with(["/tools/geox", *args, "--json"], 40, job.LIMIT)
        output.assert_called_once()
        frame = self.observer_reply(output.call_args.args[0])
        # The management process should only forward bytes after checking
        # framing and teardown. It must never deserialize the reply.
        with patch.object(job.secrets, "token_hex", side_effect=[TOKEN, "marker"]), \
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

    def test_observer_rejects_changed_mount_namespace_or_identity_before_work(self):
        for index in range(4):
            changed = [2, 3, 4, 5]
            changed[index] += 10
            with self.subTest(index=index), self.assertRaises(ValueError):
                self.observer_reply(b"", actual=changed)

    def test_observer_rejects_missing_volume_and_bad_frames(self):
        valid = json.dumps(dict(schema_version=1, ok=True, diagnostics=[], counts={},
                                run=dict(counts={}))).encode() + b"\n"
        frame = GROUP.encode() + f"\n0 json {len(valid)}\n".encode() + valid
        for raw in (frame[:-1], frame + b"more", frame.replace(b"0 json", b"1 json"),
                    frame.replace(b"json", b"text"), frame.replace(b"true", b"null"),
                    GROUP.encode() + b"\n0 json 3\n{}\n"):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                self.observer_reply(raw)
        for volumes in [[OSError("missing")], [{}, OSError("lost")], [{}, dict(device="other")]]:
            with self.subTest(volumes=volumes), self.assertRaises((OSError, ValueError)):
                self.observer_reply(frame, volumes=volumes)

    def test_workload_retained_and_checked_on_failure(self):
        # A real private temporary directory models the cgroup tree. Only
        # the virtual controller files and process execution are simulated.
        events = dict(max=0, oom=0, oom_kill=0, oom_group_kill=0)
        fresh = dict(peak=0, cpu=0, pids=0, memory=events, local=events)
        success = dict(fresh, peak=100, cpu=20)
        parent_stats = dict(success, peak=123, cpu=25)
        for issue in ("none", "late_exit", "survivor", "timeout", "failed", "oom", "pids",
                      "zero_cpu", "lost_peak"):
            with self.subTest(issue=issue), tempfile.TemporaryDirectory() as directory:
                parent = Path(directory)
                (parent / "observer").mkdir()
                leaf = parent / "workload"
                final = success.copy()
                if issue == "oom":
                    final["local"] = dict(events, oom_group_kill=1)
                if issue == "pids":
                    final["pids"] = 1
                if issue == "zero_cpu":
                    final["cpu"] = 0
                if issue == "lost_peak":
                    final["peak"] = 0
                samples = iter([fresh, final, parent_stats])
                files = {parent / "cgroup.subtree_control": "", leaf / "cgroup.procs": ""}

                def write(path, value):
                    files[path] = value.replace("+", "")

                def sample(group):
                    self.assertTrue(leaf.exists())
                    return next(samples)

                delayed = issue in ("late_exit", "survivor", "timeout", "failed")
                polls = [dict(populated=0), dict(populated=int(delayed)), dict(populated=0)]
                clock = [0, 0.26, 0.27] if issue == "survivor" else [0, 0.01]
                with patch.object(job, "service_group", return_value=parent), \
                        patch.object(job, "verify_service"), \
                        patch.object(job.time, "monotonic", side_effect=clock), \
                        patch.object(job.time, "sleep") as sleep, \
                        patch.object(Path, "read_text", lambda p: files[p]), \
                        patch.object(Path, "write_text", write), \
                        patch.object(job, "sample", side_effect=sample) as reads, \
                        patch.object(job, "counters", side_effect=polls), \
                        patch.object(job.os, "open", return_value=91) as opened, \
                        patch.object(job.os, "write", return_value=1) as kill, \
                        patch.object(job.os, "close") as closed, \
                        patch.object(job, "capture", return_value=(0, b"reply")) as capture:
                    files.update({parent / key: value for key, value in job.PARENT.items()})
                    if issue == "timeout":
                        capture.side_effect = TimeoutError()
                    if issue == "failed":
                        capture.return_value = (1, b"")
                    if issue in ("none", "late_exit"):
                        self.assertEqual(job.run_workload(UNIT, ["fake"]), b"reply")
                    else:
                        with self.assertRaises((TimeoutError, ValueError)):
                            job.run_workload(UNIT, ["fake"])
                    opened.assert_called_once_with(leaf / "cgroup.kill", os.O_WRONLY | os.O_NOFOLLOW)
                    closed.assert_called_once_with(91)
                    self.assertEqual([c.args[0] for c in reads.call_args_list], [leaf, leaf, parent])
                    if issue in ("survivor", "timeout", "failed"):
                        kill.assert_called_once_with(91, b"1")
                    else:
                        kill.assert_not_called()
                    if issue == "late_exit":
                        sleep.assert_called_once()
                    else:
                        sleep.assert_not_called()
                    self.assertFalse(leaf.exists())

    def test_only_a_fresh_delegation_is_usable(self):
        with tempfile.TemporaryDirectory() as directory:
            parent = Path(directory)
            (parent / "observer").mkdir()
            (parent / "workload").mkdir()
            (parent / "cgroup.subtree_control").write_text("")
            with patch.object(job, "service_group", return_value=parent), \
                    patch.object(job, "verify_service"), patch.object(job, "capture") as capture, \
                    self.assertRaises(ValueError):
                job.run_workload(UNIT, ["fake"])
            capture.assert_not_called()
            self.assertTrue((parent / "workload").is_dir())
            self.assertEqual((parent / "cgroup.subtree_control").read_text(), "")

    def test_leaf_cleanup_deadline_and_missing_population(self):
        for values in ({}, {"populated": 1}, {"populated": 2}):
            with self.subTest(values=values), patch.object(job, "counters", return_value=values), \
                    patch.object(job.os, "write", return_value=1) as kill, \
                    patch.object(job.time, "monotonic", side_effect=[0, 2]), self.assertRaises(ValueError):
                job.drain_leaf(Path("/fake"), 91)
            self.assertEqual(kill.call_count, int(values.get("populated") == 1))

    def test_leaf_grace_still_demands_empty_membership_and_termination_evidence(self):
        for data, procs in [([1, 1, 0], "123\n"), ([1, 1, None], "")]:
            with self.subTest(data=data), \
                    patch.object(job, "counters", side_effect=[dict(populated=v) for v in data]), \
                    patch.object(job.os, "write") as kill, patch.object(Path, "read_text", return_value=procs), \
                    patch.object(job.time, "sleep"), self.assertRaises(ValueError):
                job.drain_leaf(Path("/fake"), 91, completed=True)
            kill.assert_not_called()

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
                      PROPERTIES.replace(TOKEN.encode(), b"other"), PROPERTIES.replace(b"user.slice", b"..")]:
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
                    patch.object(job.secrets, "token_hex", side_effect=[TOKEN, "marker"]), \
                    patch.object(job, "capture", side_effect=[TimeoutError, (0, props), (stop_status, b"")]), \
                    patch.object(Path, "stat", side_effect=stat_error), patch.object(job.time, "sleep"), \
                    patch.object(job, "command"), patch.object(job, "warn") as warning, \
                    self.assertRaises(TimeoutError):
                job.supervise(self.opts, {}, job.arguments(self.opts))
            warning.assert_called_once_with("Service shutdown unconfirmed for " + UNIT)

    def test_cleanup_after_fault_no_fallback(self):
        for fault in [TimeoutError(), KeyboardInterrupt(), (1, b""), (0, b"partial")]:
            with patch.object(job.secrets, "token_hex", side_effect=[TOKEN, "marker"]), \
                    patch.object(job, "capture", side_effect=[fault]) as capture, \
                    patch.object(job, "stop") as stop, \
                    self.assertRaises((TimeoutError, KeyboardInterrupt, ValueError)):
                job.supervise(self.opts, {}, job.arguments(self.opts))
            self.assertEqual(capture.call_count, 1)
            stop.assert_called_once_with(UNIT, "GeoX bounded marker")

    def test_collected_failed_service_is_confirmed_without_misleading_warning(self):
        with patch.object(job.secrets, "token_hex", side_effect=[TOKEN, "marker"]), \
                patch.object(job, "capture", return_value=(1, b"")) as capture, \
                patch.object(job, "stop", side_effect=ValueError("unloaded")) as stop, \
                patch.object(job, "confirm_removed") as removed, patch.object(job, "warn") as warning, \
                self.assertRaises(ValueError):
            job.supervise(self.opts, {}, job.arguments(self.opts))
        capture.assert_called_once()
        stop.assert_called_once_with(UNIT, "GeoX bounded marker")
        removed.assert_called_once_with(job.service_group(UNIT))
        warning.assert_not_called()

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
                job.inside(UNIT, "{}", *job.arguments(self.opts))
            cli.assert_not_called()

    def test_arguments_and_namespace(self):
        for mode in ("run", "preview"):
            if mode == "preview":
                self.opts.mode, self.opts.output, self.opts.limit = mode, None, 1
            args = job.arguments(self.opts)
            cmd = job.command(self.opts, UNIT, "own", {}, args)
            work = job.workload_command(self.opts, UNIT, {}, args)
            self.assertEqual(work[work.index("/work") - 2],
                             "--bind" if mode == "run" else "--ro-bind")
            self.assertEqual(work.count("/dev/null"), 2)
            self.assertEqual(work[5], job.service_group(UNIT) / "workload")
            self.assertNotIn("/usr/bin/systemd-run", work)
            self.assertIn("Delegate=cpu memory pids", cmd)
            self.assertIn("DelegateSubgroup=observer", cmd)
            self.assertIn("OOMPolicy=continue", cmd)
            self.assertIn("RuntimeMaxSec=45s", cmd)
            self.assertIn("MemoryMax=512M", cmd)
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
