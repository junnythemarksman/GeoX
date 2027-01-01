"""Score frozen GeoX replies offline. Only the operator supplies paths or metrics."""

import argparse
import hashlib
import json
import os
import platform
import subprocess
import tempfile
import time
from pathlib import Path

import corpus

METRICS = ("elapsed_ms", "tool_calls", "input_tokens", "output_tokens")
# Only these errors can be attributed to an answer on our fixed fixtures.
# A generic worker failure or an unfamiliar diagnostic needs investigation.
REJECTIONS = {
    2: {"GX-PARSE-001", *(f"GX-BIND-{i:03}" for i in range(1, 9)),
        *(f"GX-TYPE-{i:03}" for i in range(1, 8))},
    3: {"GX-RUN-005"},
    5: {"GX-DATA-001", "GX-DATA-002", "GX-DATA-003"},
    6: {"GX-PLAN-001", "GX-RUN-003"},
}


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def validate(capture):
    if type(capture) is not dict or capture.keys() != corpus.TASKS.keys():
        raise ValueError("expected every task exactly once")
    for attempts in capture.values():
        if type(attempts) is not list or len(attempts) > 3:
            raise ValueError("expected zero to three attempts")
        for attempt in attempts:
            if (type(attempt) is not dict or type(attempt.get("answer")) is not str
                    or attempt.keys() != {"answer", *METRICS}):
                raise ValueError("expected an answer and four metrics")
            for k in METRICS:
                value = attempt[k]
                if value is not None and (type(value) is not int or not 0 <= value < 2**63):
                    raise ValueError("expected nonnegative integer metric or null")


def verdict(status, response, expected, ordered):
    try:
        return check_report(status, response, expected, ordered)
    except (KeyError, TypeError):
        return "cli_error"


def check_report(status, response, expected, ordered):
    diagnostics = response["diagnostics"]
    if (type(response["schema_version"]) is not int or response["schema_version"] != 1
            or response["ok"] is not (status == 0) or type(diagnostics) is not list
            or any(d["severity"] not in ("error", "warning") for d in diagnostics)):
        return "cli_error"
    errors = [d["code"] for d in diagnostics if d["severity"] == "error"]
    if status:
        if "preview" in response or not errors:
            return "cli_error"
        if status == 6 and errors == ["GX-RUN-004"]:
            return "timeout"
        if not set(errors) <= REJECTIONS.get(status, set()):
            return "cli_error"
        if expected is None and len(diagnostics) == 1 and errors == ["GX-DATA-001"]:
            return "pass"
        return "rejected"
    preview = response["preview"]
    rows = preview["rows"]
    output = preview["counts"]["output"]
    if (errors or preview["version"] != 2 or preview["input_sampled"] is not False
            or preview["policy"]["write"] is not False or preview["policy"]["network"] is not False
            or type(preview["ordered"]) is not bool or type(rows) is not list
            or any(type(r) is not dict for r in rows)
            or type(preview["returned"]) is not int or preview["returned"] != len(rows)
            or type(output) is not int or output < len(rows)
            or preview["partial"] is not (output > len(rows))):
        return "cli_error"
    if expected is None or preview["partial"] or ordered and not preview["ordered"]:
        return "silent_wrong"

    def canonical(rows):
        # Preserve numeric types, duplicates and, where requested, ordering.
        values = [json.dumps(row, sort_keys=True) for row in rows]
        return values if ordered else sorted(values)

    return "pass" if canonical(rows) == canonical(expected) else "silent_wrong"


def evaluate(cli, key, answer, seed):
    if key in corpus.DECISIONS:
        return ["pass" if answer.strip() == corpus.DECISIONS[key] else "wrong_decision"]
    try:
        source = answer.encode()
    except UnicodeError:
        return ["invalid_source"]
    if len(source) > 8192:
        return ["invalid_source"]

    outcomes = []
    with tempfile.TemporaryDirectory(prefix="geox-score-") as tmp:
        project = Path(tmp)
        (project / "answer.geox").write_bytes(source)
        for expected in corpus.prepare(project, key, seed):
            try:
                run = subprocess.run(
                    [cli, "preview", "answer.geox", "--limit", "100", "--json"],
                    cwd=project, env=dict(os.environ, GEOX_WORKER=str(cli.with_name("geox-worker"))),
                    timeout=20, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                )
                response = json.loads(run.stdout, object_pairs_hook=unique)
                outcomes.append(verdict(run.returncode, response, expected, key in corpus.ORDERED))
            except subprocess.TimeoutExpired:
                outcomes.append("timeout")
            except (OSError, ValueError):
                outcomes.append("cli_error")
    return outcomes


def score(cli, capture, seed):
    validate(capture)
    tasks = {}
    inconclusive = 0
    for key in corpus.TASKS:
        attempts = []
        for item in capture[key]:
            started = time.perf_counter_ns()
            results = evaluate(cli, key, item["answer"], seed)
            ungraded = any(r in ("cli_error", "timeout") for r in results)
            inconclusive += ungraded
            attempts.append(dict(
                cases=results, ok=None if ungraded else all(r == "pass" for r in results),
                grading_ns=time.perf_counter_ns() - started,
                **{k: item[k] for k in METRICS},
            ))
        tasks[key] = attempts
    return dict(
        tasks=tasks, denominator=len(tasks),
        inconclusive_attempts=inconclusive,
        first_correct=None if inconclusive else sum(bool(a and a[0]["ok"]) for a in tasks.values()),
        final_correct=None if inconclusive else sum(bool(a and a[-1]["ok"]) for a in tasks.values()),
        missing=sum(not a for a in tasks.values()),
        silent_wrong_attempts=sum("silent_wrong" in a["cases"]
                                  for entries in tasks.values() for a in entries),
    )


def unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate JSON field")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--smoke", action="store_true")
    mode.add_argument("--capture", type=Path)
    parser.add_argument("--seed", type=Path)
    args = parser.parse_args()
    if bool(args.seed) != bool(args.capture):
        parser.error("use --seed only with --capture and always supply both")
    cli = args.cli.resolve()
    worker = cli.with_name("geox-worker")
    if not cli.is_file() or not worker.is_file():
        parser.error("expected a matching CLI and geox-worker in the same directory")
    files = [cli, worker, corpus.PROMPTS, corpus.VECTORS,
             Path(corpus.__file__), Path(__file__)]
    if args.smoke:
        import controls
        files.append(Path(controls.__file__))
        seed = bytes(32)
        capture = {k: [dict(answer=s, **dict.fromkeys(METRICS)) for s in answers]
                   for k, answers in controls.CONTROLS.items()}
    else:
        with args.seed.open("rb") as stream:
            seed = stream.read(33)
        with args.capture.open("rb") as stream:
            raw = stream.read(1024 * 1024 + 1)
        if len(seed) != 32 or len(raw) > 1024 * 1024:
            parser.error("use a 32-byte seed and at most 1 MiB of capture data")
        capture = json.loads(raw, object_pairs_hook=unique)
    report = score(cli, capture, seed)
    if args.capture:
        report["capture_sha256"] = hashlib.sha256(raw).hexdigest()
    report.update(
        version=1, kind="scripted_control" if args.smoke else "captured_replies",
        sha256={f.name: digest(f) for f in files}, seed_sha256=hashlib.sha256(seed).hexdigest(),
        python=platform.python_version(), system=platform.system(), machine=platform.machine(),
        versions=json.loads(subprocess.check_output([cli, "--version", "--json"]))["versions"],
    )
    print(json.dumps(report, indent=2))
    if report["inconclusive_attempts"]:
        raise SystemExit("inconclusive grading, inspect cli_error and timeout cases")
    if args.smoke:
        if (report["final_correct"] != len(corpus.TASKS)
                or report["tasks"]["regions"][0]["cases"] != ["silent_wrong"]
                or report["tasks"]["lengths"][0]["cases"] != ["rejected"]):
            raise SystemExit("scripted controls failed")


if __name__ == "__main__":
    main()
