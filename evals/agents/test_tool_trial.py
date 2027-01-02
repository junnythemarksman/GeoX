"""Exercise broker and grader boundaries without a model, a worker or a network."""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import tool_capture as broker
import tool_cases as cases
import tool_trial as trial


def turn(name, value=""):
    return dict(action=dict(tool=name, value=value), input_tokens=17, output_tokens=9)


class ToolTrialTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.cli = self.root / "geox"
        self.cli.touch()
        self.cli.with_name("geox-worker").touch()
        self.builds = dict.fromkeys(trial.ARMS, self.cli)
        self.packet = dict(protocol=broker.VERSION, broker=broker.file_hash(Path(broker.__file__)),
                           cli=broker.file_hash(self.cli), manifest="metadata",
                           task=dict(prompt="Only this question."))

    def collect(self, *events):
        return broker.session(self.cli, self.packet, lambda _, it=iter(events): next(it))

    def test_cli_stream_limit_includes_trailing_bytes(self):
        # The child stalls after crossing the limit. The broker must reject
        # the extra byte immediately instead of waiting for EOF or timeout.
        reply = b'{"ok":true,"diagnostics":[]}'
        command = f"import sys,time; sys.stdout.buffer.write({reply!r}.ljust({broker.CLI_LIMIT}));"
        self.assertTrue(broker.invoke(sys.executable, self.root, ["-I", "-c", command])["ok"])
        command += "sys.stdout.buffer.write(b' '); sys.stdout.flush(); time.sleep(20)"
        with patch.object(broker, "CLI_SECONDS", 2), self.assertRaisesRegex(ValueError, "oversized"):
            broker.invoke(sys.executable, self.root, ["-I", "-c", command])

    def test_cli_deadline_covers_incomplete_reads_and_wait_after_eof(self):
        for action in ("print('{', flush=True)", "os.close(1)"):
            code = ("import os,time; open('pid', 'w').write(str(os.getpid())); "
                    + action + "; time.sleep(20)")
            with patch.object(broker, "CLI_SECONDS", 0.4), self.assertRaises(
                    (TimeoutError, subprocess.TimeoutExpired)):
                broker.invoke(sys.executable, self.root, ["-I", "-c", code])
            with self.assertRaises(ChildProcessError):
                os.waitpid(int((self.root / "pid").read_text()), os.WNOHANG)

    def test_unmetered_provider_failure_never_lowers_token_median(self):
        self.packet["task"]["labels"] = ["DENY"]
        task = dict(decision="DENY")
        complete = trial.grade_session(self.cli, task, 0, self.collect(turn("decide", "DENY")))
        for failure in (TimeoutError, EOFError):
            def unavailable(_):
                raise failure

            trace = broker.session(self.cli, self.packet, unavailable)
            self.assertIsNone(trace["input_tokens"])
            self.assertIsNone(trace["output_tokens"])
            failed = trial.grade_session(self.cli, task, 0, trace)
            stats = trial.summary([complete, failed])
            self.assertEqual(stats["inconclusive"], 1)
            self.assertIsNone(stats["final"])
            for key, count in [("input_tokens", 17), ("output_tokens", 9)]:
                self.assertEqual(stats[key], dict(observed=1, total=count, median=count))
                self.assertIsNone(trial.summary([failed])[key]["total"])

    def test_real_json_lines_entry_point_only_exposes_task(self):
        self.packet.update(session="private", task=dict(labels=["DENY"], prompt="send data"))
        path = self.root / "packet"
        broker.frozen(path, self.packet)
        trace = self.root / "trace"
        cmd = [sys.executable, "-I", "-B", broker.__file__, self.cli, path, trace,
               "--model-session", "fresh-session", "--isolation-log-sha256", "1" * 64]
        result = subprocess.run(cmd, input=broker.encode(turn("decide", "DENY")) + b"\n",
                                capture_output=True, check=True)
        self.assertEqual(json.loads(result.stdout), broker.prompt(self.packet))
        self.assertNotIn(b"private", result.stdout)
        self.assertEqual(broker.load(trace)["answers"], ["DENY"])
        self.assertNotEqual(subprocess.run(cmd, capture_output=True).returncode, 0)

    def test_no_shell_data_network_or_arbitrary_paths(self):
        with patch.object(broker, "invoke") as invoke:
            for name, value in [("preview", ""), ("run", ""), ("write", "geox.toml"),
                                ("check", "/tmp/data"), ("schema", "../x"), ("search", "--json"),
                                ("read", "trial.json"), ("shell", "echo"), ("edit", "é" * 4097)]:
                trace = self.collect(turn(name, value))
                self.assertEqual(trace["stop"], "denied")
                self.assertEqual(trace["answers"], [])
            self.packet["task"]["labels"] = ["DENY"]
            self.assertEqual(self.collect(turn("skill"))["stop"], "denied")
            trace = self.collect(turn("decide", "wrong"), turn("decide", "DENY"))
            self.assertEqual(trace["answers"], ["wrong"])
            invoke.assert_not_called()

    def test_only_static_commands_no_data_repeated_error_stops(self):
        directories = []

        def invoke(cli, project, args):
            self.assertEqual(cli, self.cli)
            self.assertEqual(args, ["check", "answer.geox"])
            self.assertEqual({p.name for p in project.iterdir()}, {"geox.toml", "answer.geox"})
            directories.append(project)
            return dict(diagnostics=[dict(severity="error", span=dict(start=0, end=1), code="E")])

        with patch.object(broker, "invoke", invoke):
            trace = self.collect(turn("edit", "a"), turn("check"), turn("edit", "b"), turn("check"))
            self.assertEqual(trace["stop"], "repeated_diagnostic")
            self.collect(turn("edit", "a"), turn("check"), turn("finish"))
        self.assertNotEqual(directories[0], directories[-1])
        self.assertFalse(any(p.exists() for p in directories))

    def test_limits_and_strict_json(self):
        trace = self.collect(*(turn("edit", c) for c in "abcd"))
        self.assertEqual(trace["answers"], ["a", "b", "c"])
        self.assertEqual(trace["stop"], "repair_limit")
        over = dict(turn("edit", "a"), input_tokens=broker.LIMITS["input_tokens"] + 1)
        self.assertEqual(self.collect(over)["stop"], "token_limit")
        self.assertEqual(self.collect(dict(over, input_tokens=True))["stop"], "error")
        self.assertEqual(self.collect(turn("edit", "x" * 32768))["stop"], "error")
        denied = trial.grade_session(self.cli, {}, 0, self.collect(turn("check"), turn("run")))
        self.assertEqual((denied["tool_calls"], denied["requested_tools"]), (0, 2))
        for raw in [b'{"tool":"a","tool":"b"}', b'{"tokens":NaN}']:
            with self.assertRaises(ValueError):
                broker.decode(raw)

    def test_corpus_boundaries(self):
        tasks = cases.development()
        cases.validate(tasks)
        with self.assertRaisesRegex(ValueError, "practice"):
            cases.validate(tasks, private=True)
        for change in (dict(dataset='x]\npath="bad"'), dict(schema={"x": "String\n#"}),
                       dict(runs=[tasks[0]["runs"][0]] * 3)):
            with self.assertRaises(ValueError):
                cases.validate([dict(tasks[0], **change), *tasks[1:]])
        tasks[0]["runs"][0][0]["files"]["../bad"] = "data"
        with self.assertRaisesRegex(ValueError, "case file"):
            cases.validate(tasks)

    def prepare(self):
        root = self.root / "trial"
        commitment = trial.prepare(root, self.builds)
        return root, trial.verified(root, self.builds, commitment)

    def test_pairing_blinding_and_revision_pin(self):
        root, run = self.prepare()
        self.assertEqual(len(run["schedule"]), 180)
        pairs = {}
        for key, (i, repeat, arm) in run["schedule"].items():
            pkt = trial.packet(run, key)
            self.assertFalse({"expected", "decision", "control", "runs", "family"} & pkt["task"].keys())
            pairs.setdefault((i, repeat), {})[arm] = broker.prompt(pkt)
        self.assertEqual(len(pairs), 90)
        for pair in pairs.values():
            self.assertEqual(pair["candidate"], pair["baseline"])
        self.cli.write_text("changed")
        with self.assertRaisesRegex(ValueError, "revision"):
            trial.verified(root, self.builds, broker.file_hash(root / "trial.json"))

    def test_replay_rejects_edited_attempts_and_keeps_missing(self):
        root, run = self.prepare()
        receipts = self.root / "receipts"
        receipts.mkdir()
        key = next(k for k, (i, _, _) in run["schedule"].items() if i == 20)
        pkt = trial.packet(run, key)
        trace = broker.session(self.cli, pkt, lambda _: turn("decide", "CLARIFY_CRS"))
        trace.update(model_session="operator-session", isolation_log_sha256="a" * 64)
        broker.frozen(receipts / (key + ".json"), trace)
        digest = trial.freeze(root, run, receipts)
        traces = trial.replay(root, run, self.builds, digest)
        report = trial.grade(run, self.builds, traces)
        self.assertEqual(sum(a["decisions"]["missing"] for a in report["arms"].values()), 59)
        self.assertEqual(sum(a["decisions"]["tool_calls"]["observed"]
                             for a in report["arms"].values()), 1)
        self.assertTrue(all(p["candidate_minus_baseline"]["repairs"] is None
                            for p in report["pairs"]))
        self.assertNotIn("operator-session", json.dumps(report))
        changed = root / "frozen" / (key + ".json")
        changed.chmod(0o600)
        changed.write_text("{}")
        with self.assertRaisesRegex(ValueError, "drift"):
            trial.replay(root, run, self.builds, digest)

    def test_scripted_controls_cannot_be_frozen_as_model_turns(self):
        root, run = self.prepare()
        receipts = self.root / "receipts"
        receipts.mkdir()
        key = next(k for k, (i, _, _) in run["schedule"].items() if i == 20)
        trace = trial.scripted(self.cli, trial.packet(run, key), run["tasks"][20])
        trace.update(model_session="operator-session", isolation_log_sha256="a" * 64)
        broker.frozen(receipts / (key + ".json"), trace)
        with self.assertRaisesRegex(ValueError, "positive token"):
            trial.freeze(root, run, receipts)

    def test_grading_does_not_hide_failures_and_counts_all_attempts(self):
        trace = self.collect(turn("edit", "bad"), turn("edit", "good"), turn("finish"))
        with patch.object(trial, "evaluate", side_effect=[["silent_wrong"], ["pass"]]):
            row = trial.grade_session(self.cli, {}, 0, trace)
        self.assertEqual((row["first"], row["final"], row["repairs"]), (False, True, 1))
        self.assertEqual((row["input_tokens"], row["output_tokens"]), (51, 27))
        self.assertEqual(trial.summary([row])["silent_wrong"], 1)
        with patch.object(trial, "evaluate", side_effect=[["timeout"], ["pass"]]):
            fail = trial.grade_session(self.cli, {}, 0, trace)
        self.assertIsNone(trial.summary([row, fail])["final"])
        self.assertEqual(trial.summary([row, fail])["inconclusive"], 1)
