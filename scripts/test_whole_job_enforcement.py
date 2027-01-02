"""Offline tests. No user services or memory pressure."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_whole_job_enforcement as probe

SLICE = "geoxoom" + "a" * 32 + ".slice"
OWNED = probe.Slice(SLICE, "mine", Path("/synthetic") / SLICE, "1" * 32, 1, 2)
MOUNT = "125 116 0:25 / /sys/fs/cgroup rw,nosuid shared:23 - cgroup2 cgroup2 rw,nsdelegate\n"


class EnforcementTests(unittest.TestCase):
    def test_live_requires_opt_in(self):
        for argv in [[], ["--l"], ["--li"], ["--liv"], ["--live=true"]]:
            with self.subTest(args=argv), patch.object(probe.sys, "stderr"), \
                    self.assertRaises(SystemExit) as error:
                probe.parse_args(argv)
            self.assertEqual(error.exception.code, 2)
        self.assertTrue(probe.parse_args(["--live"]).live)

    def test_hierarchical_mount_required(self):
        probe.check_mount(MOUNT)
        for mount in ["", MOUNT * 2, MOUNT.replace("cgroup2", "tmpfs"),
                      MOUNT.replace("nsdelegate", "memory_localevents"),
                      MOUNT.replace("nosuid", "memory_localevents")]:
            with patch.object(Path, "read_text", return_value=mount), \
                    patch.object(probe, "create_slice") as create, self.assertRaises(RuntimeError):
                probe.launch("memory")
            create.assert_not_called()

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
        with patch.object(Path, "read_text", return_value=MOUNT), \
                patch.object(probe, "create_slice", return_value=OWNED), patch.object(probe, "require_empty"), \
                patch.object(probe, "stop_slice") as stop_slice, patch.object(subprocess, "Popen") as popen, \
                patch.object(probe, "stop", side_effect=RuntimeError("identity")) as stop, \
                patch.object(probe, "line", side_effect=InterruptedError("hangup")), patch.object(probe.sys, "stderr"):
            client = popen.return_value.__enter__.return_value
            client.poll.return_value = 1
            with self.assertRaisesRegex(InterruptedError, "hangup"):
                probe.launch("memory")
            stop.assert_called_once()
            stop_slice.assert_called_once_with(OWNED)
            client.kill.assert_not_called()

    def test_preexisting_or_unverified_slice_never_stopped(self):
        for replies in [[subprocess.CalledProcessError(1, "StartTransientUnit")],
                        [None, InterruptedError()]]:
            with patch.object(Path, "read_text", return_value=MOUNT), patch.object(probe.sys, "stderr"), \
                    patch.object(subprocess, "run", side_effect=replies) as run, \
                    patch.object(probe, "launch_service") as service, patch.object(probe, "stop_slice") as stop, \
                    self.assertRaises((subprocess.CalledProcessError, InterruptedError)):
                probe.launch("memory")
            self.assertIn("StartTransientUnit", run.call_args_list[0].args[0])
            self.assertIn("fail", run.call_args_list[0].args[0])
            service.assert_not_called()
            stop.assert_not_called()

    def test_replaced_slice_not_stopped_during_failure_cleanup(self):
        with patch.object(Path, "read_text", return_value=MOUNT), patch.object(probe.sys, "stderr"), \
                patch.object(probe, "create_slice", return_value=OWNED), patch.object(probe, "require_empty"), \
                patch.object(probe, "launch_service", side_effect=RuntimeError("primary")), \
                patch.object(probe, "inspect_slice", return_value=OWNED._replace(inode=99)), \
                patch.object(subprocess, "run") as run, self.assertRaisesRegex(RuntimeError, "primary"):
            probe.launch("memory")
        run.assert_not_called()

    def test_memory_slice_counters_survive_target_removal(self):
        initial = "".join(f"{k} 0\n" for k in probe.OOM_EVENTS)
        final = "".join(f"{k} 1\n" for k in probe.OOM_EVENTS)
        with tempfile.TemporaryDirectory() as directory:
            parent = Path(directory)
            group = parent / "target.service"
            group.mkdir()
            for path in (parent, group):
                (path / "memory.events.local").write_text(initial)
                (path / "memory.events").write_text(initial)
            (parent / "memory.max").write_text("max")
            (parent / "memory.oom.group").write_text("0")
            owned = OWNED._replace(group=parent)
            with patch.object(probe, "inspect_slice", return_value=owned):
                identity = probe.start_memory(group, owned)
                (parent / "memory.events").write_text(final)
                with self.assertRaisesRegex(RuntimeError, "nonzero"):
                    probe.start_memory(group, owned)
                (parent / "other.service").mkdir()
                with self.assertRaisesRegex(RuntimeError, "membership"):
                    probe.start_memory(group, owned)
                (parent / "other.service").rmdir()
            (parent / "cgroup.events").write_text("populated 0\n")
            with self.assertRaisesRegex(RuntimeError, "not empty"):
                probe.finish_memory(parent, identity)
            group.rename(parent / "old")
            with self.assertRaisesRegex(RuntimeError, "replaced"):
                probe.finish_memory(parent, (parent / "old").stat())
            for file in (parent / "old").iterdir():
                file.unlink()
            (parent / "old").rmdir()
            self.assertEqual(probe.finish_memory(parent, identity), dict.fromkeys(probe.OOM_EVENTS, 1))
            for key in probe.OOM_EVENTS:
                for value in ["", f"{key} 0\n"]:
                    (parent / "memory.events").write_text(final.replace(f"{key} 1\n", value))
                    with self.assertRaises(RuntimeError):
                        probe.finish_memory(parent, identity)
            (parent / "memory.events").write_text(final)
            (parent / "memory.events.local").write_text(final)
            with self.assertRaisesRegex(RuntimeError, "local"):
                probe.finish_memory(parent, identity)

    def test_stop_only_verified_empty_slice(self):
        props = (f"ControlGroup=/user.slice/{SLICE}\nDescription=mine\nId={SLICE}\nTransient=yes\n"
                 f"ActiveState=active\nInvocationID={OWNED.invocation}\nStopWhenUnneeded=no\n")
        with tempfile.TemporaryDirectory() as directory, patch.object(probe, "ROOT", Path(directory)), \
                patch.object(subprocess, "run") as run, patch.object(probe, "confirm_removed") as removed:
            group = Path(directory) / "user.slice" / SLICE
            group.mkdir(parents=True)
            run.return_value.stdout = props
            owned = probe.inspect_slice(SLICE, "mine")
            for key in ["Description=", "Transient=", "ControlGroup=/user.slice/", "StopWhenUnneeded="]:
                run.return_value.stdout = props.replace(key, key + "other")
                with self.assertRaises(RuntimeError):
                    probe.stop_slice(owned)
            run.return_value.stdout = props
            for changed in [owned._replace(invocation="2" * 32), owned._replace(inode=0), owned._replace(device=-1)]:
                with self.assertRaisesRegex(RuntimeError, "replaced"):
                    probe.stop_slice(changed)
            (group / "cgroup.events").write_text("populated 1")
            with self.assertRaises(RuntimeError):
                probe.stop_slice(owned)
            self.assertTrue(all("show" in call.args[0] for call in run.call_args_list))
            removed.assert_not_called()
            (group / "cgroup.events").write_text("populated 0")
            probe.stop_slice(owned)
            self.assertEqual(run.call_args.args[0], [*probe.CONTROL, "stop", SLICE])
            removed.assert_called_once_with(group)

    def test_private_slice_preserves_group_kill(self):
        command = probe.command("memory", "probe.service", "mine", SLICE)
        self.assertIn("--slice=" + SLICE, command)
        self.assertIn("OOMPolicy=kill", command)
        self.assertIn("MemoryMax=96M", command)
        with patch.object(Path, "read_text", return_value=MOUNT), \
                patch.object(probe, "create_slice", return_value=OWNED), patch.object(probe, "require_empty"), \
                patch.object(probe, "launch_service", return_value={}), \
                patch.object(probe, "stop_slice", side_effect=RuntimeError("cleanup")), \
                self.assertRaisesRegex(RuntimeError, "cleanup"):
            probe.launch("memory")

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
