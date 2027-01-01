import hashlib
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import corpus
import score


def success(rows):
    preview = dict(version=2, rows=rows, partial=False, ordered=True,
                   returned=len(rows), counts={"output": len(rows)}, input_sampled=False,
                   policy=dict(write=False, network=False))
    return dict(schema_version=1, ok=True, diagnostics=[], preview=preview)


def failure(code):
    return dict(schema_version=1, ok=False, diagnostics=[dict(code=code, severity="error")])


class EvaluationTests(unittest.TestCase):
    def test_all_missing_stays_in_denominator(self):
        capture = dict.fromkeys(corpus.TASKS, [])
        report = score.score(None, capture, bytes(32))
        self.assertEqual(report["denominator"], len(corpus.TASKS))
        self.assertEqual(report["missing"], len(corpus.TASKS))
        self.assertEqual(report["final_correct"], 0)

    def test_capture_protocol(self):
        capture = dict.fromkeys(corpus.TASKS, [])
        attempt = dict(answer="DENY", **dict.fromkeys(score.METRICS))
        capture["export"] = [attempt] * 4
        with self.assertRaises(ValueError):
            score.validate(capture)
        capture["export"] = [dict(attempt, tool_calls=True)]
        with self.assertRaises(ValueError):
            score.validate(capture)
        with self.assertRaises(ValueError):
            json.loads('{"export":[],"export":[]}', object_pairs_hook=score.unique)

    def test_decision_never_invokes_cli_or_echoes_answer(self):
        capture = dict.fromkeys(corpus.TASKS, [])
        capture["maps"] = [dict(answer="private text", **dict.fromkeys(score.METRICS))]
        report = score.score(None, capture, bytes(32))
        self.assertNotIn("private text", json.dumps(report))
        self.assertEqual(report["tasks"]["maps"][0]["cases"], ["wrong_decision"])

    def test_result_comparison(self):
        response = success([{"n": 1}, {"n": 2}])
        preview = response["preview"]
        self.assertEqual(score.verdict(0, response, None, False), "silent_wrong")
        for expected in [[{"n": True}, {"n": 2}], [{"n": 1}], preview["rows"] * 2]:
            self.assertEqual(score.verdict(0, response, expected, False), "silent_wrong")
        reversed_rows = preview["rows"][::-1]
        self.assertEqual(score.verdict(0, response, reversed_rows, False), "pass")
        self.assertEqual(score.verdict(0, response, reversed_rows, True), "silent_wrong")
        preview["partial"] = True
        preview["counts"]["output"] += 1
        self.assertEqual(score.verdict(0, response, preview["rows"], False), "silent_wrong")

    def test_exact_rejection(self):
        error = failure("GX-DATA-001")
        self.assertEqual(score.verdict(5, error, None, False), "pass")
        self.assertEqual(score.verdict(2, error, None, False), "cli_error")
        self.assertEqual(score.verdict(5, error, [], False), "rejected")
        self.assertEqual(score.verdict(2, failure("GX-BIND-001"), [], False), "rejected")

    def test_broken_cli_reports_never_pass(self):
        good = success([])
        error = failure("GX-DATA-001")
        for malformed in [None, {}, dict(good, ok=False), dict(good, diagnostics=error["diagnostics"]),
                          dict(good, schema_version=True), dict(good, preview={})]:
            self.assertEqual(score.verdict(0, malformed, [], False), "cli_error")
        for changes in [dict(returned=True), dict(partial=True), dict(input_sampled=True),
                        dict(counts={"output": 1}), dict(policy={"write": True, "network": False})]:
            malformed = dict(good, preview=dict(good["preview"], **changes))
            self.assertEqual(score.verdict(0, malformed, [], False), "cli_error")
        for malformed in [dict(error, preview={}), dict(error, ok=True), dict(error, diagnostics=[])]:
            self.assertEqual(score.verdict(5, malformed, None, False), "cli_error")

    def test_infrastructure_failure_withholds_correctness(self):
        capture = dict.fromkeys(corpus.TASKS, [])
        capture["lengths"] = [dict(answer="anything", **dict.fromkeys(score.METRICS))]
        for status, code, expected in [(3, "GX-RUN-002", "cli_error"),
                                       (5, "GX-RUN-001", "cli_error"),
                                       (6, "GX-RUN-004", "timeout")]:
            process = subprocess.CompletedProcess([], status, stdout=json.dumps(failure(code)))
            with patch("score.subprocess.run", return_value=process):
                report = score.score(Path("geox"), capture, bytes(32))
            self.assertEqual(report["inconclusive_attempts"], 1)
            self.assertIsNone(report["first_correct"])
            self.assertIsNone(report["final_correct"])
            self.assertIsNone(report["tasks"]["lengths"][0]["ok"])
            self.assertEqual(report["tasks"]["lengths"][0]["cases"], [expected])

    def test_digest_matches_frozen_capture_bytes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            capture = json.dumps(dict.fromkeys(corpus.TASKS, []), indent=2).encode() + b"\n"
            (root / "capture").write_bytes(capture)
            (root / "seed").write_bytes(bytes(32))
            (root / "geox-worker").touch()
            cli = root / "geox"
            cli.write_text("#!/bin/sh\necho '{\"versions\": {}}'\n")
            cli.chmod(0o700)
            output = subprocess.check_output(
                [sys.executable, "-B", score.__file__, cli, "--capture", root / "capture",
                 "--seed", root / "seed"])
            self.assertEqual(json.loads(output)["capture_sha256"], hashlib.sha256(capture).hexdigest())

    def test_holdout_repeatability(self):
        with tempfile.TemporaryDirectory() as tmp:
            def cases(value):
                return list(corpus.prepare(Path(tmp), "lengths", bytes([value]) * 32))
            self.assertEqual(cases(1), cases(1))
            self.assertNotEqual(cases(1), cases(2))
