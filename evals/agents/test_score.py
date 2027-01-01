import csv
import hashlib
import io
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import corpus
import controls
import score
import trial


def success(rows):
    n = len(rows)
    counts = dict(input=n, filtered=0, invalid=0, processed=n, groups=n, output=n)
    preview = dict(version=2, rows=rows, partial=False, ordered=True, sampling="output_prefix",
                   returned=n, counts=counts, input_sampled=False, requested_limit=100,
                   effective_limit=100, policy=dict(write=False, network=False, **score.LIMITS))
    return dict(schema_version=1, ok=True, diagnostics=[], preview=preview)


def failure(code, phase="input"):
    return dict(schema_version=1, ok=False,
                diagnostics=[dict(code=code, severity="error", phase=phase)])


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

    def test_split_coverage_and_repairs(self):
        capture = {key: [] for key in corpus.TASKS}
        capture["export"] = [dict(answer=s, **dict.fromkeys(score.METRICS)) for s in ("", "DENY")]
        report = score.score(None, capture, bytes(32))
        self.assertEqual(report["repairs"], 1)
        self.assertEqual(report["attempts"], 2)
        self.assertEqual(report["executable"]["missing"], 5)
        self.assertEqual(report["decisions"], dict(denominator=2, missing=1, attempts=2,
                         repairs=1, first_correct=0, final_correct=1, silent_wrong_attempts=0,
                         inconclusive_attempts=0))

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
        self.assertEqual(score.verdict(0, response, preview["rows"], False), "cli_error")

    def test_exact_rejection(self):
        error = failure("GX-DATA-001")
        self.assertEqual(score.verdict(5, error, None, False), "pass")
        self.assertEqual(score.verdict(2, error, None, False), "cli_error")
        self.assertEqual(score.verdict(5, error, [], False), "rejected")
        self.assertEqual(score.verdict(2, failure("GX-BIND-001", "bind"), [], False), "rejected")
        error["diagnostics"][0]["phase"] = "parse"
        self.assertEqual(score.verdict(5, error, None, False), "cli_error")

    def test_unexpected_diagnostics_are_inconclusive(self):
        for status, code in [(2, "GX-BIND-001"), (6, "GX-RUN-004"), (5, "GX-DATA-001")]:
            error = failure(code, "parse")
            self.assertEqual(score.verdict(status, error, [], False), "cli_error")
        warning = dict(code="GX-RUN-002", severity="warning", phase="run")
        for status, report in [(0, success([])), (5, failure("GX-DATA-001"))]:
            report["diagnostics"].append(warning)
            self.assertEqual(score.verdict(status, report, [], False), "cli_error")

    def test_broken_cli_reports_never_pass(self):
        good = success([])
        error = failure("GX-DATA-001")
        for malformed in [None, {}, dict(good, ok=False), dict(good, diagnostics=error["diagnostics"]),
                          dict(good, schema_version=True), dict(good, preview={}),
                          dict(good, run={}), dict(good, counts={})]:
            self.assertEqual(score.verdict(0, malformed, [], False), "cli_error")
        for changes in [dict(returned=True), dict(partial=True), dict(input_sampled=True),
                        dict(version=2.0), dict(effective_limit=1), dict(sampling="random"),
                        dict(counts={"output": 1}), dict(policy=dict(good["preview"]["policy"], write=True))]:
            malformed = dict(good, preview=dict(good["preview"], **changes))
            self.assertEqual(score.verdict(0, malformed, [], False), "cli_error")
        for malformed in [dict(error, preview={}), dict(error, ok=True), dict(error, diagnostics=[]),
                          dict(error, counts={}), dict(error, run={})]:
            self.assertEqual(score.verdict(5, malformed, None, False), "cli_error")

    def test_preview_policy_must_match_all_evaluator_limits(self):
        for field, value in score.LIMITS.items():
            response = success([])
            policy = response["preview"]["policy"]
            del policy[field]
            self.assertEqual(score.verdict(0, response, [], False), "cli_error")
            for bad in (value + 1, value - 1, float(value)):
                policy[field] = bad
                self.assertEqual(score.verdict(0, response, [], False), "cli_error")

    def test_join_multiplicity_and_inconsistent_counts(self):
        join = dict(left=1, matched=1, unmatched=0, multi_match=1, pairs=2)
        counts = dict(input=2, processed=1, filtered=1, invalid=0, groups=2, output=2, join=join)
        self.assertTrue(score.valid_counts(counts))
        for change in [dict(processed=True), dict(input=0), dict(filtered=-1), dict(invalid=1),
                       dict(groups=3), dict(join=dict(join, pairs=1)), dict(join=dict(join, left=2)),
                       dict(join=dict(join, pairs=65)), dict(join=dict(join, multi_match=0))]:
            self.assertFalse(score.valid_counts(dict(counts, **change)))

    def test_infrastructure_failure_withholds_correctness(self):
        capture = dict.fromkeys(corpus.TASKS, [])
        capture["lengths"] = [dict(answer="anything", **dict.fromkeys(score.METRICS))]
        for status, code, expected in [(3, "GX-RUN-002", "cli_error"),
                                       (5, "GX-RUN-001", "cli_error"),
                                       (6, "GX-RUN-004", "timeout")]:
            process = subprocess.CompletedProcess([], status, stdout=json.dumps(failure(code, "run")))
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

    def test_coordinate_signs_and_inclusive_endpoints_across_seeds(self):
        with tempfile.TemporaryDirectory() as tmp:
            for seed in (bytes(32), bytes(range(32)), bytes([255]) * 32):
                for key, x, y in (("regions", "east", "north"), ("strict", "x", "y")):
                    cases = corpus.prepare(Path(tmp), key, seed)
                    expected = next(cases)
                    with (Path(tmp) / "input.csv").open(newline="") as stream:
                        rows = [r for r in csv.DictReader(stream) if r[x] and r[y]]
                    points = {(float(r[x]), float(r[y])) for r in rows}
                    self.assertTrue({(0, 90), (0, -90), (-180, 0), (180, 0)} <= points)
                    signs = {(a > 0, b > 0) for a, b in points if a and b}
                    self.assertEqual(len(signs), 4)
                    if key == "regions":
                        self.assertEqual(sum(r["visits"] for r in expected), len(rows))
                    else:
                        self.assertEqual({r["seq"] for r in expected}, {int(r["seq"]) for r in rows})
                        self.assertEqual(list(cases), [None] * 4)

    def test_prepared_trial_scores_frozen_replies_and_refuses_drift(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "trial"
            trial.prepare(root)
            cli = Path(tmp) / "geox"
            cli.write_text("#!/bin/sh\necho '{\"versions\": {}}'\n")
            cli.chmod(0o700)
            cli.with_name("geox-worker").touch()
            capture = root / "replies.json"
            replies = json.loads(capture.read_bytes())
            replies["maps"] = [dict(answer="CLARIFY_CRS", **dict.fromkeys(score.METRICS))]
            capture.write_text(json.dumps(replies))
            command = [sys.executable, "-B", score.__file__, cli, "--trial", root]
            report = json.loads(subprocess.check_output(command))
            self.assertTrue(report["checked_prepared_trial"])
            self.assertEqual(report["corpus_version"], corpus.VERSION)
            self.assertEqual(report["cases_sha256"], (root / "cases.sha256").read_text().strip())
            self.assertEqual(report["capture_sha256"], score.digest(capture))
            self.assertEqual((report["final_correct"], report["missing"]), (1, 6))
            (root / "packets" / "maps.json").write_text("{}")
            drift = subprocess.run(command, capture_output=True)
            self.assertNotEqual(drift.returncode, 0)
            self.assertEqual(drift.stdout, b"")
            self.assertIn(b"prompt packet differs", drift.stderr)

    def test_rehearsal_checks_trial_and_never_reads_or_writes_replies(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "trial"
            trial.prepare(root)
            replies = root / "replies.json"
            replies.write_bytes(b"not a capture")
            cli = Path(tmp) / "geox"
            cli.touch()
            cli.with_name("geox-worker").touch()
            command = [score.__file__, str(cli), "--rehearse", str(root)]
            seed = (root / "seed").read_bytes()

            def evaluate(binary, key, answer, actual_seed):
                self.assertEqual(actual_seed, seed)
                self.assertIn(answer, controls.CONTROLS[key])
                if answer == controls.CONTROLS[key][-1]:
                    return ["pass"]
                return ["silent_wrong" if key == "regions" else "rejected"]

            with (patch.object(sys, "argv", command), patch("score.evaluate", evaluate),
                  patch("score.subprocess.check_output", return_value=b'{"versions":{}}'),
                  patch("sys.stdout", new_callable=io.StringIO) as output):
                score.main()
                report = json.loads(output.getvalue())
                self.assertEqual(report["kind"], "scripted_control")
                self.assertTrue(report["checked_prepared_trial"])
                self.assertNotIn("capture_sha256", report)
                self.assertEqual(replies.read_bytes(), b"not a capture")
                (root / "seed").write_bytes(bytes(x ^ 1 for x in seed))
                with self.assertRaisesRegex(ValueError, "differs from prepared trial"):
                    score.main()

    def test_prepared_trial_only_exposes_one_prompt_per_packet(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "trial"
            trial.prepare(root)
            self.assertEqual(len((root / "seed").read_bytes()), 32)
            self.assertEqual(json.loads((root / "replies.json").read_bytes()),
                             dict.fromkeys(corpus.TASKS, []))
            for key, task in corpus.TASKS.items():
                packet = json.loads((root / "packets" / f"{key}.json").read_bytes())
                self.assertEqual(packet, dict(instructions=corpus.PUBLIC["instructions"], task=task))
            with self.assertRaises(FileExistsError):
                trial.prepare(root)
            cases = trial.commitment((root / "seed").read_bytes())
            trial.verify(root, cases)
            with self.assertRaises(ValueError):
                trial.verify(root, "wrong digest")
            extra = root / "packets" / "stale.json"
            extra.write_text("{}")
            with self.assertRaisesRegex(ValueError, "packet list differs"):
                trial.verify(root, cases)
            extra.unlink()
            (root / "packets" / "lengths.json").write_text("{}")
            with self.assertRaises(ValueError):
                trial.verify(root, cases)

    def test_commitment_covers_expected_answers_and_inputs(self):
        seed = bytes(32)

        def fake_cases(project, key, seed):
            (project / "input.csv").write_bytes(data)
            yield expected

        with patch("corpus.prepare", fake_cases):
            data, expected = b"first", []
            original = trial.commitment(seed)
            data = b"second"
            self.assertNotEqual(original, trial.commitment(seed))
            data, expected = b"first", [{"changed": True}]
            self.assertNotEqual(original, trial.commitment(seed))
