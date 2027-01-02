"""Offline launcher checks. For the opt-in Linux test run in evals/agents:

    GEOX_TEST_BWRAP=1 /usr/bin/python3 -B -m unittest -v test_isolate_broker

Preserve the test result separately from receipts. Opting in requires
working user namespaces and bubblewrap. A skip is no isolation evidence.
"""

import os
import secrets
import socket
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import isolate_broker as launcher
import tool_capture as broker


@unittest.skipUnless(sys.platform == "linux", "Linux-only broker isolation")
class BrokerIsolationTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir="/tmp")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.cli = self.root / "geox"
        self.cli.write_bytes(b"synthetic")
        self.cli.chmod(0o700)
        self.key = "a" * 32
        self.packet = self.root / (self.key + ".json")
        self.staging = self.root / "staging"
        self.staging.mkdir(mode=0o700)
        self.output = self.staging / self.key / self.packet.name
        self.session = "b" * 32
        self.digest = "c" * 64
        self.args = [str(self.cli), str(self.packet), str(self.output),
                     "--model-session", self.session, "--isolation-log-sha256", self.digest]
        self.public = dict(protocol=broker.VERSION, session=self.key,
                           model=dict(model="gpt-6.3-astra", reasoning="high"),
                           task=dict(prompt="Synthetic", labels=["DENY"]),
                           cli=broker.file_hash(self.cli), broker=broker.file_hash(launcher.BRIDGE))

    def command(self, untrusted=None):
        # Model root-owned system ancestors even when a test container maps
        # host root to nobody. The live test runs the unmodified launcher.
        lstat = Path.lstat
        system = {*self.root.parents, *launcher.BRIDGE.parents}

        def metadata(path):
            info = lstat(path)
            if path == untrusted or path in system:
                owner = os.geteuid() + 1 if path == untrusted else 0
                return os.stat_result((*info[:4], owner, *info[5:]))
            return info

        with patch.object(Path, "lstat", metadata):
            return launcher.command(self.cli, self.packet, self.output, self.session, self.digest)

    def test_untrusted_owner(self):
        broker.frozen(self.packet, self.public)
        for path in (self.cli, self.packet, self.staging, self.root, launcher.BRIDGE.parent,
                     Path("/tmp"), Path("/")):
            with self.subTest(path=path), self.assertRaises(ValueError):
                self.command(untrusted=path)
            self.assertFalse(self.output.parent.exists())

    def test_minimal_mounts_and_fixed_invocation(self):
        broker.frozen(self.packet, self.public)
        cmd = self.command()
        self.assertEqual(cmd[0], "/usr/bin/bwrap")
        for flag in ("--die-with-parent", "--unshare-user", "--unshare-pid", "--unshare-net",
                     "--disable-userns", "--new-session", "--clearenv", "--unshare-ipc"):
            self.assertIn(flag, cmd)
        self.assertFalse({"--proc", "--dev", "--share-net", "--setenv"} & set(cmd))
        self.assertEqual(cmd[cmd.index("--tmpfs") + 1], "/tmp")
        self.assertEqual(cmd[cmd.index("--remount-ro") + 1], "/")
        sources = [(cmd[i+1], cmd[i+2]) for i, arg in enumerate(cmd) if arg == "--ro-bind"]
        self.assertEqual([(s, d) for s, d in sources if not s.startswith("/usr/")],
                         [(str(launcher.BRIDGE), "/bridge/tool_capture.py"),
                          (str(self.cli), "/bridge/geox"), (str(self.packet), "/bridge/packet.json")])
        self.assertEqual([cmd[i+1:i+3] for i, arg in enumerate(cmd) if arg == "--bind"],
                         [[str(self.output.parent), "/receipt"]])
        self.assertEqual(cmd[cmd.index("--")+1:],
                         ["/usr/bin/python3", "-I", "-B", "/bridge/tool_capture.py",
                          "/bridge/geox", "/bridge/packet.json", "/receipt/" + self.output.name,
                          *self.args[3:]])
        self.assertEqual(self.output.parent.stat().st_mode & 0o777, 0o700)
        self.assertFalse(any(self.output.parent.iterdir()))
        with self.assertRaises(FileExistsError):
            self.command()

    def test_exec_failure_has_no_fallback(self):
        broker.frozen(self.packet, self.public)
        cmd = self.command()
        with (patch.object(sys, "argv", ["launcher", *self.args]),
              patch.object(launcher, "command", return_value=cmd),
              patch.object(os, "geteuid", return_value=1000),
              patch.object(sys, "flags") as flags, patch.object(sys, "dont_write_bytecode", True),
              patch.object(sys, "executable", launcher.PYTHON), patch.object(os, "umask"),
              patch.object(os, "closerange") as close,
              patch.object(os, "execve", side_effect=OSError) as execute):
            flags.isolated = 1
            with self.assertRaisesRegex(SystemExit, "isolated broker unavailable"):
                launcher.main()
            close.assert_called_once()
            execute.assert_called_once()
            exe, _, env = execute.call_args.args
            self.assertEqual((exe, env), ("/usr/bin/bwrap", {}))
            self.assertFalse(self.output.exists())

    def test_packet_and_build_checks(self):
        for changes in (dict(cli="d"*64), dict(broker="d"*64), dict(session="e"*32),
                        dict(task={**self.public["task"], "decision": "DENY"}), dict(runs=[])):
            self.packet.write_bytes(broker.encode(dict(self.public, **changes)))
            with self.assertRaises(ValueError):
                self.command()
            self.assertFalse(self.output.parent.exists())

    def test_private_staging_and_links(self):
        broker.frozen(self.packet, self.public)
        self.staging.chmod(0o750)
        with self.assertRaises(ValueError):
            self.command()
        self.staging.chmod(0o700)
        self.output.parent.symlink_to(self.root)
        with self.assertRaises(FileExistsError):
            self.command()
        self.output.parent.unlink()
        original = self.cli.rename(self.root / "original")
        self.cli.symlink_to(original)
        with self.assertRaises(ValueError):
            self.command()
        self.assertFalse(self.output.parent.exists())

    @unittest.skipUnless(os.getenv("GEOX_TEST_BWRAP") == "1", "opt in on a supported host")
    def test_live_kernel_isolation(self):
        sentinel = self.root / "private-sentinel"
        sentinel.write_bytes(b"synthetic testing only")
        # Linux abstract UNIX socket names are local to a network namespace.
        # Bind the same random name on both sides. No connections or packets.
        address = b"\x00geox-test-" + secrets.token_hex(16).encode()
        listener = socket.socket(socket.AF_UNIX)
        self.addCleanup(listener.close)
        listener.bind(address)
        self.cli.write_text(f"""#!/usr/bin/python3 -I
import os, socket, sys
from pathlib import Path
assert sys.argv[1:] == ["--version", "--json"]
for path in ({str(sentinel)!r}, "/proc/self/comm"):
    try:
        Path(path).read_bytes()
    except FileNotFoundError:
        continue
    raise AssertionError("unexpected mount")
assert os.getppid() == 2
assert set(os.listdir("/bridge")) == {{"tool_capture.py", "geox", "packet.json"}}
assert set(os.listdir("/receipt")) == {{{self.output.name!r}}}
assert not Path("/proc").exists()
assert all(name == "lo" for _, name in socket.if_nameindex())
with socket.socket(socket.AF_UNIX) as local:
    local.bind({address!r})
print('{{"ok":true,"diagnostics":[]}}')
""")
        self.public.update(cli=broker.file_hash(self.cli), manifest="synthetic",
                           task=dict(prompt="Synthetic", dataset="x", schema={"x":"Bool"}, zones=False))
        broker.frozen(self.packet, self.public)
        lines = b"".join(broker.encode(dict(input_tokens=1, output_tokens=1,
                                           action=dict(tool=name, value=value))) + b"\n"
                         for name, value in (("version", ""), ("edit", "from x"), ("finish", "")))
        result = subprocess.run([launcher.PYTHON, "-I", "-B", launcher.__file__, *self.args],
                                input=lines, capture_output=True, env={}, start_new_session=True,
                                timeout=15)
        self.assertEqual(result.returncode, 0, result.stderr)
        trace = broker.load(self.output)
        self.assertEqual(trace["stop"], "finished")
        self.assertEqual(trace["isolation_log_sha256"], self.digest)
        self.assertEqual(trace["model_session"], self.session)
        self.assertNotIn(sentinel.read_bytes(), result.stdout)
