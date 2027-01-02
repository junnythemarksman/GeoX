"""Synthetic checks only. No systemd, mounts or GeoX execution."""
from pathlib import Path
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


class Bounded(unittest.TestCase):
    def setUp(self):
        self.opts = SimpleNamespace(geox=Path("/tools/geox"), libduckdb=Path("/external/lib.so"),
                                    project=Path("/volume"), max_bytes=4096,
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
        raw = GROUP.encode() + b"\n5 3\n{}\n"
        self.assertEqual(job.unpack(raw, UNIT), (job.ROOT / GROUP[1:], 5, b"{}\n"))
        for data in [raw[:-1], raw + b"extra", raw.replace(b"5 ", b"8 "), b"",
                     raw.replace(b"/user.slice", b"//user.slice"), raw.replace(b"test", b"no")]:
            with self.assertRaises(ValueError):
                job.unpack(data, UNIT)

    def test_stop_own_service_only(self):
        for marker in [b"own\n", b"another\n"]:
            with patch.object(job, "capture", side_effect=[(0, marker), (0, b"")]) as capture:
                if marker == b"own\n":
                    job.stop(UNIT, "own")
                    self.assertEqual(capture.call_args.args[0], [*job.CONTROL, "stop", UNIT])
                else:
                    with self.assertRaises(ValueError):
                        job.stop(UNIT, "own")
                    self.assertEqual(capture.call_count, 1)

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
