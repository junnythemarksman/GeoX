"""Only synthetic public packets, a mock model adapter and local receipts."""

import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import astra_batch as batch
import tool_capture as broker
import tool_trial as trial


class BatchTests(unittest.TestCase):
    def patch(self, obj, attr, *args, **kwargs):
        change = patch.object(obj, attr, *args, **kwargs)
        self.addCleanup(change.stop)
        return change.start()

    def setUp(self):
        self.patch(os, "environ", {"OPENAI_API_KEY": "fictional-token"})
        self.patch(batch.adapter.http.client, "HTTPSConnection", side_effect=AssertionError)
        self.patch(batch.adapter, "collect", side_effect=self.launch)
        self.patch(batch.launcher, "BWRAP", "/usr/bin/python3")
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        home = Path(tmp.name).resolve()
        self.root = home / "trial"
        self.state = self.root / "astra-batch"
        self.builds = {}
        for arm in trial.ARMS:
            folder = home / arm
            folder.mkdir(mode=0o700)
            self.builds[arm] = folder / "geox"
            for name in ("geox", "geox-worker"):
                (folder / name).write_bytes(arm.encode())
                (folder / name).chmod(0o700)
        self.commitment = trial.prepare(self.root, self.builds)
        self.run = trial.verified(self.root, self.builds, self.commitment)
        # The on-disk suite is always public. Exercise the paid branch with an
        # in-memory mock of the verified trial kind only, never a private suite.
        verify = trial.verified

        def verified(*args):
            return dict(verify(*args), kind="held_out")

        self.patch(trial, "verified", side_effect=verified)
        # Model root-owned system directories on hosts with mapped container IDs.
        system = {*home.parents, *batch.launcher.BRIDGE.parents}
        original = Path.lstat

        def metadata(path):
            info = original(path)
            return os.stat_result((*info[:4], 0, *info[5:])) if path in system else info

        self.patch(Path, "lstat", metadata)
        self.log = home / "operator.json"
        broker.frozen(self.log, dict(trial_sha256=self.commitment, isolation_verified=True,
            adapter_sha256=broker.file_hash(Path(batch.adapter.__file__)),
            launcher_sha256=broker.file_hash(Path(batch.launcher.__file__)),
            batch_sha256=broker.file_hash(Path(batch.__file__))))
        self.digest = broker.file_hash(self.log)
        self.keys = list(self.run["schedule"])
        self.calls = []
        self.before_receipt = lambda: None
        self.failures = {}
        self.bad_audit = False

    def collect(self, resume=False):
        batch.collect(self.root, self.builds, self.commitment, self.log, self.digest, resume)

    def launch(self, command, digest, audit):
        python, isolated, bytecode, launcher, cli, source, target = command
        self.assertEqual([python, isolated, bytecode, launcher],
                         [batch.launcher.PYTHON, "-I", "-B", batch.launcher.__file__])
        key = source.stem
        self.assertEqual(key, self.keys[len(self.calls)])
        self.calls.append(key)
        self.assertEqual(digest, self.digest)
        self.assertEqual(cli, self.builds[self.run["schedule"][key][2]])
        self.assertNotIn("fictional-token", str(command))
        self.assertTrue((self.state / "attempts" / source.name).is_file())
        packet = broker.load(source)
        self.assertEqual(packet, trial.packet(self.run, key))
        self.assertFalse({"runs", "control", "decision"} & packet["task"].keys())
        self.before_receipt()
        status = self.failures.get(len(self.calls), "finished")
        if status == "denied":
            calls = [("run", "")]
        elif status == "error":
            calls = []
        elif "labels" in packet["task"]:
            calls = [("decide", "DENY")]
        else:
            calls = [("edit", "from fake"), ("finish", "")]
        turns = iter(dict(action=dict(tool=k, value=v), input_tokens=1, output_tokens=1)
                     for k, v in calls)
        trace = broker.session(cli, packet, lambda _: next(turns, None))
        self.assertEqual(trace["stop"], status)
        trace.update(model_session=key, isolation_log_sha256=digest)
        target.parent.mkdir(mode=0o700)
        broker.frozen(target, trace)
        with audit.open("xb") as stream:
            batch.adapter.record(stream, model_session=key, isolation_log_sha256=digest,
                                 model=batch.adapter.MODEL, effort=batch.adapter.EFFORT,
                                 adapter_sha256=broker.file_hash(Path(batch.adapter.__file__)))
            for i in range(1, len(calls) + 1):
                batch.adapter.record(stream, turn=i, preflight=1,
                                     remaining_output=broker.LIMITS["output_tokens"] - i + 1)
                batch.adapter.record(stream, turn=i, input_tokens=1, output_tokens=2 if self.bad_audit else 1)
                batch.adapter.record(stream, turn=i, response_sha256=broker.digest([key, i]))
            if status == "finished":
                batch.adapter.record(stream, finished=True)
            else:
                if status == "error":
                    batch.adapter.record(stream, turn=1, preflight=7,
                                         remaining_output=broker.LIMITS["output_tokens"])
                    batch.adapter.record(stream, turn=1, input_tokens=7, output_tokens=13)
                reason = "HTTP 503" if status == "error" else "incomplete broker session"
                batch.adapter.record(stream, failure=reason)
        audit.chmod(0o600)
        if status != "finished":
            raise batch.adapter.Rejected(reason)

    def test_full_schedule_continues_denied_stops_no_grading_or_retry(self):
        self.failures[3] = "denied"
        with patch.object(trial, "grade", side_effect=AssertionError):
            self.collect()
        self.assertEqual(self.calls, self.keys)
        self.assertEqual(len(set(self.calls)), 180)
        for name in batch.SUBDIRS:
            folder = self.state / name
            self.assertEqual(folder.stat().st_mode & 0o777, 0o700)
            self.assertEqual(len(list(folder.iterdir())), 180)
        self.assertFalse((self.root / "frozen").exists())
        for resume in (False, True):
            with self.assertRaises(batch.Halt):
                self.collect(resume)
        digest = trial.freeze(self.root, self.run, self.state / "receipts")
        traces = trial.replay(self.root, self.run, self.builds, digest)
        self.assertEqual(traces[self.keys[2]]["stop"], "denied")
        self.assertEqual(len(traces), 180)

    def test_recorded_failure_resumes_only_unattempted(self):
        self.failures[2] = "error"
        with self.assertRaisesRegex(batch.Halt, "infrastructure"):
            self.collect()
        self.assertEqual(self.calls, self.keys[:2])
        failed = self.state / "receipts" / (self.keys[1] + ".json")
        before = failed.read_bytes()
        outcome = broker.load(self.state / "outcomes" / failed.name)
        self.assertEqual(outcome["rejected_usage"], {"input_tokens": 7, "output_tokens": 13})
        self.assertIsNone(broker.load(failed)["input_tokens"])
        with self.assertRaisesRegex(batch.Halt, "already exists"):
            self.collect()
        self.collect(resume=True)
        self.assertEqual(self.calls, self.keys)
        self.assertEqual(before, failed.read_bytes())
        self.assertEqual(broker.load(failed)["stop"], "error")

    def test_incomplete_attempt_prevents_resume(self):
        self.before_receipt = lambda: self.fail("simulated crash before receipt")
        with self.assertRaisesRegex(AssertionError, "simulated crash"):
            self.collect()
        with self.assertRaisesRegex(batch.Halt, "unresolved"):
            self.collect(resume=True)
        self.assertEqual(self.calls, self.keys[:1])

    def test_no_collection_with_missing_key_bad_log_build_or_frozen_trial(self):
        for value in ("", "   "):
            with patch.object(os, "environ", {"OPENAI_API_KEY": value}), self.assertRaises(batch.Halt):
                self.collect()
        with patch.object(self, "digest", "a" * 64), self.assertRaisesRegex(batch.Halt, "digest"):
            self.collect()
        with patch.object(self, "commitment", "c" * 64), self.assertRaisesRegex(batch.Halt, "trial"):
            self.collect()
        self.builds["baseline"].write_text("modified")
        with self.assertRaisesRegex(ValueError, "revision changed"):
            self.collect()
        (self.root / "frozen").mkdir()
        with self.assertRaisesRegex(batch.Halt, "already frozen"):
            self.collect()
        self.assertFalse(self.state.exists())
        self.assertFalse(self.calls)

    def test_locks_prevent_concurrent_batch_and_partial_freeze(self):
        def overlap():
            with self.assertRaises(BlockingIOError):
                self.collect(resume=True)
            with self.assertRaises(BlockingIOError):
                trial.freeze(self.root, self.run, self.state / "receipts")

        self.before_receipt = overlap
        self.failures[1] = "error"
        with self.assertRaisesRegex(batch.Halt, "infrastructure"):
            self.collect()
        self.assertFalse((self.root / "frozen").exists())
        trial.freeze(self.root, self.run, self.state / "receipts")
        with self.assertRaisesRegex(batch.Halt, "already frozen"):
            self.collect(resume=True)

    def test_bad_audit_stops_before_next_call(self):
        self.bad_audit = True
        with self.assertRaisesRegex(batch.Halt, "audit usage"):
            self.collect()
        self.assertEqual(len(self.calls), 1)
        self.assertFalse(any((self.state / "receipts").iterdir()))

    def test_interrupted_turn_requires_response_hash(self):
        self.failures[2] = "error"
        with self.assertRaisesRegex(batch.Halt, "infrastructure"):
            self.collect()
        key = self.keys[0]
        staged = self.state / "staging" / key / (key + ".json")
        audit = self.state / "audit" / (key + ".jsonl")
        lines = audit.read_bytes().splitlines(keepends=True)
        failure = b'{"failure":"TimeoutError"}\n'
        staged.chmod(0o600)
        for stop in ("error", "timeout"):
            staged.write_bytes(broker.encode(dict(broker.load(staged), stop=stop)))
            audit.write_bytes(b"".join(lines[:-1]) + failure)
            batch.evidence(self.state, key, trial.packet(self.run, key), self.digest, set())
            # Keep the last preflight and usage but omit the accepted response ID.
            audit.write_bytes(b"".join(lines[:-2]) + failure)
            with self.assertRaisesRegex(batch.Halt, "incomplete turn audit"):
                batch.evidence(self.state, key, trial.packet(self.run, key), self.digest, set())

    def test_midrun_changed_packet_never_reaches_model(self):
        def change():
            packet = self.state / "inputs" / (self.keys[1] + ".json")
            packet.chmod(0o600)
            packet.write_text("{}")

        self.before_receipt = change
        with self.assertRaisesRegex(batch.Halt, "packet drift"):
            self.collect()
        self.assertEqual(self.calls, self.keys[:1])
