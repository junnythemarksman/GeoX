"""Exercise a synthetic installation without Rust, mounts or live services."""

import fcntl
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

SCRIPTS = Path(__file__).resolve().parent
# Keep real supervisor argument checks, file checks, status and report handling.
# Replace host preflights and the systemd boundary in this temporary copy.
STUB = """
bounded.check_core = lambda: None

def start_manager(prefix, argv):
    return main(["--manager", "test", prefix, "--", *argv])

def launch(unit, prefix, argv):
    project = Path.cwd()
    Path("request.json").write_text(json.dumps([prefix, *argv]))
    try:
        options, args = job(Path(prefix), argv)
    except entry.UsageError as error:
        return 2, (entry.usage_message(str(error), report_format(argv) == "json") + "\\n").encode()
    Path("job.json").write_text(json.dumps(dict(args=args, project=str(project),
        report_format=options.report_format,
        max_bytes=entry.MAX_DEVICE_BYTES, geox=str(options.geox), libduckdb=str(options.libduckdb))))
    if options.source == "timeout":
        raise TimeoutError
    if options.source == "interrupted":
        raise KeyboardInterrupt
    code, data = int(Path("status").read_text()), Path("reply").read_bytes()
    if options.report_format == "json":
        bounded.check_report(options.mode, code, data)
    # After the simulated service returns, all report bytes are opaque.
    def unexpected_parse(*args, **kwargs):
        raise AssertionError("The launcher parsed a service result")
    json.loads = unexpected_parse
    return code, data
"""


class Entrypoint(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name).resolve()
        self.prefix = root / "GeoX install"
        self.private = self.prefix / "libexec/geox"
        self.private.mkdir(parents=True)
        self.cli = self.prefix / "bin/geox"
        self.cli.parent.mkdir()
        self.cli.symlink_to("../libexec/geox/geox_preview_entry.py")
        entry = self.private / "geox_preview_entry.py"
        shutil.copy(SCRIPTS / entry.name, entry)
        self.engine = self.private / "geox"
        self.engine.write_text("""#!/usr/bin/python3 -I
import json, sys
from pathlib import Path
Path("engine.json").write_text(json.dumps(sys.argv[1:]))
print("static result")
sys.exit(3)
""")
        self.engine.chmod(0o700)
        self.library = self.prefix / "lib/libduckdb.so"
        self.library.parent.mkdir()
        self.library.touch()
        self.worker = self.private / "geox-worker"
        self.worker.touch()
        self.supervisor = self.private / "geox_bounded.py"
        shutil.copy(SCRIPTS / self.supervisor.name, self.supervisor)
        self.manager = self.private / "geox_trusted.py"
        self.manager.write_text((SCRIPTS / self.manager.name).read_text() + STUB)
        self.helpers = [self.private / name for name in ("check_aggregate_parent.py", "check_trusted_launcher.py")]
        for helper in self.helpers:
            shutil.copy(SCRIPTS / helper.name, helper)
        self.preflight = self.private / "volume_preflight.py"
        self.preflight.write_text("def inspect_volume(fd, project, size): return {}\n")

        self.project = root / "test project"
        self.project.mkdir()
        self.job = self.project / "job.json"
        self.request = self.project / "request.json"
        self.direct = self.project / "engine.json"
        self.reply = self.project / "reply"
        self.status = self.project / "status"
        self.status.write_text("0")
        self.report(preview=dict(counts={}, rows=[]))
        self.sentinel = self.project / "bypassed"
        payload = 'from pathlib import Path\nPath("bypassed").touch()\nraise SystemExit(99)\n'
        for name in ["geox_bounded.py", "volume_preflight.py", "sitecustomize.py", "json.py",
                     "geox_trusted.py", "geox_preview_entry.py", *[p.name for p in self.helpers]]:
            (self.project / name).write_text(payload)
        for name in ["geox", "geox-worker", "python3"]:
            path = self.project / name
            path.write_text("#!/bin/sh\ntouch bypassed\nexit 99\n")
            path.chmod(0o700)
        self.env = dict(PATH=f"{self.project}:/usr/bin:/bin", LANG="C.UTF-8",
                        PYTHONPATH=str(self.project), GEOX_WORKER=str(self.project / "geox-worker"),
                        GEOX_DUCKDB_LIB_DIR=str(self.project), GEOX_UNBOUNDED="1")

    def report(self, **fields):
        report = dict(schema_version=1, ok=True, diagnostics=[])
        report.update(fields)
        self.reply.write_text(json.dumps(report) + "\n")

    def invoke(self, *args, status=0, static=False):
        result = subprocess.run([self.cli, *args], cwd=self.project, env=self.env,
                                timeout=5, capture_output=True)
        self.assertEqual(result.returncode, status, result)
        self.assertFalse(self.sentinel.exists())
        self.assertEqual(self.direct.exists(), static)
        self.assertFalse((self.private / "__pycache__").exists())
        return result

    def test_only_static_commands_exec_engine_unchanged(self):
        self.supervisor.unlink()
        for command in ["--help", "-h", "--version", "-V", "agent", "docs", "fmt", "check", "plan", "schema"]:
            with self.subTest(command=command):
                args = ["--json", command, "--", "run", "--json"]
                result = self.invoke(*args, status=3, static=True)
                self.assertEqual(result.stdout, b"static result\n")
                self.assertEqual(json.loads(self.direct.read_bytes()), args)
                self.direct.unlink()
        self.assertFalse(self.job.exists())
        self.assertFalse(self.request.exists())

    def test_json_locations_and_option_order(self):
        for args in [
            ["--json", "preview", "file name", "--limit", "003"],
            ["preview", "--json", "--limit", "3", "file name"],
            ["preview", "--limit", "--json", "3", "--json", "--", "file name"],
            ["preview", "file name", "--limit", "3", "--json", "--"],
        ]:
            with self.subTest(args=args):
                self.assertEqual(self.invoke(*args).stdout, self.reply.read_bytes())
                self.assertEqual(json.loads(self.request.read_bytes()), [str(self.prefix), *args])
                self.assertEqual(json.loads(self.job.read_bytes()), dict(
                    args=["preview", "file name", "--limit", "3"], project=str(self.project),
                    report_format="json", max_bytes=1 << 30, geox=str(self.engine),
                    libduckdb=str(self.library)))
                self.job.unlink()

    def test_run_delimiter_preserves_literal_dash_names(self):
        self.report(counts={}, run=dict(counts={}))
        for source in ["--json", "--output", "--", "-example"]:
            with self.subTest(source=source):
                self.invoke("run", "--output", "out/$name", "--json", "--", source)
                self.assertEqual(json.loads(self.job.read_bytes())["args"],
                                 ["run", "./" + source, "--output", "out/$name"])

    def test_usage_errors_never_execute_the_workload(self):
        for args in [
            [], ["--", "run"], ["doctor"], ["--unbounded", "run"], ["run"],
            ["run", "a", "--output", ""], ["run", "--output", "--", "a"],
            ["run", "a", "--output", "file", "--output", "other"],
            ["run", "/absolute", "--output", "file"], ["run", "a", "--output", "../out"],
            ["run", "a", "--output", "/tmp/file"], ["run", "a", "--output", "file", "--geox", "bad"],
            ["run", "--project", "bad", "a", "--output", "file"],
            ["preview", "--limit", "3", "--", "sub/../a"], ["preview", "--limit", "1", b"\xff"],
            ["preview", "--limit", "2", "--", "a", "--json"], ["preview", "a", "--", "--limit", "3"],
            ["preview", "a", "--limit", "3", "--max-bytes", "1000000000000"],
            ["preview", "a", "--limit", "3", "--libduckdb", "bad"],
            *[["preview", "a", "--limit", limit] for limit in
              ["", "0", "-1", "+1", "３", "1_0", str(2**64)]],
        ]:
            with self.subTest(args=args):
                result = self.invoke("--json", *args, status=2)
                report = json.loads(result.stdout)
                self.assertIs(report["ok"], False)
                self.assertEqual(report["diagnostics"][0]["code"], "GX-CLI-001")
                self.assertFalse(self.job.exists())
        result = self.invoke("preview", "a", "--limit", "0", status=2)
        self.assertEqual(json.loads(self.request.read_bytes()), [str(self.prefix), "preview", "a", "--limit", "0"])
        self.assertFalse(result.stdout)
        self.assertIn(b"--limit", result.stderr)

    def test_missing_or_linked_components_never_use_environment(self):
        for path in [self.supervisor, self.manager, *self.helpers, self.preflight,
                     self.worker, self.engine, self.library]:
            with self.subTest(path=path):
                saved = path.with_suffix(".saved")
                path.rename(saved)
                for linked in (False, True):
                    if linked:
                        path.symlink_to(self.project / "geox")
                    result = self.invoke("run", "a", "--output", "file", "--json", status=125)
                    self.assertFalse(result.stdout)
                    self.assertTrue(result.stderr)
                    self.assertFalse(self.job.exists())
                path.unlink()
                saved.rename(path)
        self.supervisor.write_text("# Incomplete installation\n")
        self.invoke("run", "a", "--output", "file", "--json", status=125)
        self.assertFalse(self.job.exists())

    def test_launch_errors_with_broken_or_full_pipes(self):
        self.supervisor.unlink()
        for full in (False, True):
            read, write = os.pipe()
            try:
                if full:
                    capacity = fcntl.fcntl(write, fcntl.F_GETPIPE_SZ)
                    self.assertEqual(os.write(write, b"x" * capacity), capacity)
                else:
                    os.close(read)
                for args, status in [
                    (["--json", "unknown"], 2), ([], 2),
                    (["run", "--json"], 125), (["preview"], 125),
                    (["run", "a", "--output", "out/result", "--json"], 125),
                ]:
                    with self.subTest(full=full, args=args):
                        result = subprocess.run([self.cli, *args], cwd=self.project, env=self.env,
                                                stdout=write, stderr=write, timeout=2)
                        self.assertEqual(result.returncode, status)
                        self.assertTrue(os.get_blocking(write))
            finally:
                os.close(write)
                if full:
                    os.close(read)
        self.assertFalse(self.job.exists())
        self.assertFalse(self.direct.exists())

    def test_bounded_failure_never_retries_directly(self):
        for name in ["timeout", "interrupted"]:
            result = self.invoke("run", name, "--output", "file", "--json", status=125)
            self.assertFalse(result.stdout)
            self.assertIn(b"Check for a committed file", result.stderr)
            self.assertTrue(self.job.exists())
            self.job.unlink()

    def test_partial_report_returns_incomplete_status(self):
        read, write = os.pipe2(os.O_NONBLOCK)
        try:
            capacity = fcntl.fcntl(write, fcntl.F_GETPIPE_SZ)
            self.report(preview=dict(counts={}, rows=[{"label": "x" * capacity}]))
            result = subprocess.run([self.cli, "preview", "a", "--limit", "1", "--json"],
                                    cwd=self.project, env=self.env, timeout=2,
                                    stdout=write, stderr=subprocess.PIPE)
            self.assertEqual(result.returncode, 125, result)
            self.assertIn(b"Check for a committed file", result.stderr)
            partial = os.read(read, capacity)
            self.assertTrue(partial and self.reply.read_bytes().startswith(partial))
            self.assertNotIn(b"\n", partial)
            self.assertFalse(self.direct.exists())
        finally:
            os.close(write)
            os.close(read)

    def test_status_and_diagnostics(self):
        diagnostic = dict(code="GX-PARSE-001", severity="error", message="Syntax error.",
                          span=dict(file="a", start=1, end=3), hint="Check the token.")
        self.report(ok=False, diagnostics=[diagnostic])
        for status in range(1, 7):
            self.status.write_text(str(status))
            result = self.invoke("preview", "a", "--limit", "1", "--json", status=status)
            self.assertEqual(result.stdout, self.reply.read_bytes())
            self.assertFalse(result.stderr)
        self.reply.write_bytes(b"error[GX-PARSE-001]: Syntax error.\n  at a, bytes 1..3\n")
        result = self.invoke("preview", "a", "--limit", "1", status=6)
        self.assertEqual(json.loads(self.job.read_bytes())["report_format"], "text")
        self.assertFalse(result.stdout)
        self.assertEqual(result.stderr, self.reply.read_bytes())

    def test_text_preview_and_run(self):
        for args, rendered in [
            (["preview", "--limit", "1", "--", "--json"], 'Partial preview\n[{"value":"東京"}]\n'),
            (["run", "a", "--output", "out/file"], "The result of `a` is in `out/file`.\n"),
        ]:
            with self.subTest(args=args):
                self.reply.write_bytes(rendered.encode())
                result = self.invoke(*args)
                self.assertEqual(json.loads(self.job.read_bytes())["report_format"], "text")
                self.assertEqual(result.stdout, self.reply.read_bytes())
                self.assertFalse(result.stderr)


if __name__ == "__main__":
    unittest.main()
