"""Score frozen GeoX replies offline. Only the operator supplies paths or metrics."""

import argparse
import hashlib
import json
import os
import platform
import re
import subprocess
import tempfile
import time
from pathlib import Path

import corpus
import trial

ARCHIVED_SKILL = corpus.HERE / "archive" / "skill-ir5.md"
ARCHIVED_SHA256 = "edb3fb168f817678b2f72d12977f071a3c837289ca35ab7599497929d49a2061"
METRICS = ("elapsed_ms", "tool_calls", "input_tokens", "output_tokens")
# Expected effective limits for corpus.manifest and the supported preview profile.
LIMITS = dict(max_input_bytes=1048576, max_output_rows=100, timeout_ms=10000,
              max_reply_bytes=4194304, memory_limit_bytes=1073741824)
# Only these errors can be attributed to an answer on our fixed fixtures.
# A generic worker failure or an unfamiliar diagnostic needs investigation.
REJECTIONS = {
    2: {"GX-PARSE-001", *(f"GX-BIND-{i:03}" for i in range(1, 9)),
        *(f"GX-TYPE-{i:03}" for i in range(1, 8))},
    3: {"GX-RUN-005"},
    5: {"GX-DATA-001", "GX-DATA-002", "GX-DATA-003"},
    6: {"GX-PLAN-001", "GX-RUN-003"},
}
PHASES = {"GX-PARSE": "parse", "GX-BIND": "bind", "GX-TYPE": "typecheck",
          "GX-PLAN": "plan", "GX-DATA": "input", "GX-RUN": "run"}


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


def valid_counts(counts):
    def counts_ok(record, keys):
        return all(type(record[k]) is int and record[k] >= 0 for k in keys)

    if (not counts_ok(counts, ("input", "filtered", "invalid", "processed", "groups", "output"))
            or counts["invalid"] or counts["input"] != counts["processed"] + counts["filtered"]):
        return False
    maximum = counts["processed"]
    if "join" in counts:
        join = counts["join"]
        if (not counts_ok(join, ("left", "matched", "unmatched", "multi_match", "pairs"))
                or join["left"] != maximum or join["matched"] + join["unmatched"] != maximum
                or join["multi_match"] > join["matched"]
                or join["pairs"] < join["matched"] + join["multi_match"]
                or join["pairs"] > join["matched"] + 63 * join["multi_match"]):
            return False
        maximum = join["pairs"]
    return counts["output"] <= counts["groups"] <= maximum


def check_report(status, response, expected, ordered):
    diagnostics = response["diagnostics"]
    if (type(response["schema_version"]) is not int or response["schema_version"] != 1
            or response["ok"] is not (status == 0) or type(diagnostics) is not list
            # This compiler emits no warnings on the fixtures. Investigate new diagnostics.
            or any(d["severity"] != "error" or type(d["code"]) is not str
                   or d["phase"] != PHASES[d["code"].rpartition("-")[0]]
                   for d in diagnostics)):
        return "cli_error"
    errors = [d["code"] for d in diagnostics]
    if status:
        if any(k in response for k in ("preview", "counts", "run")) or not errors:
            return "cli_error"
        if status == 6 and errors == ["GX-RUN-004"]:
            return "timeout"
        if not set(errors) <= REJECTIONS.get(status, set()):
            return "cli_error"
        if expected is None and errors == ["GX-DATA-001"]:
            return "pass"
        return "rejected"
    preview = response["preview"]
    policy = preview["policy"]
    rows = preview["rows"]
    output = preview["counts"]["output"]
    if (errors or "run" in response or "counts" in response
            or type(preview["version"]) is not int or preview["version"] != 2
            or preview["input_sampled"] is not False or preview["sampling"] != "output_prefix"
            or policy["write"] is not False or policy["network"] is not False
            or any(type(policy[k]) is not int or policy[k] != v for k, v in LIMITS.items())
            or any(type(preview[k]) is not int or preview[k] != 100
                   for k in ("requested_limit", "effective_limit"))
            or not valid_counts(preview["counts"])
            or type(preview["ordered"]) is not bool or type(rows) is not list
            or any(type(r) is not dict for r in rows)
            or type(preview["returned"]) is not int or preview["returned"] != len(rows)
            or len(rows) != output or output > 100 or preview["partial"] is not False):
        return "cli_error"
    if expected is None or ordered and not preview["ordered"]:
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


def summary(tasks):
    attempts = [a for entries in tasks.values() for a in entries]
    inconclusive = sum(a["ok"] is None for a in attempts)
    return dict(
        denominator=len(tasks), missing=sum(not a for a in tasks.values()),
        attempts=len(attempts), repairs=sum(len(a) - 1 for a in tasks.values() if a),
        inconclusive_attempts=inconclusive,
        first_correct=None if inconclusive else sum(bool(a and a[0]["ok"]) for a in tasks.values()),
        final_correct=None if inconclusive else sum(bool(a and a[-1]["ok"]) for a in tasks.values()),
        silent_wrong_attempts=sum("silent_wrong" in a["cases"] for a in attempts),
    )


def score(cli, capture, seed):
    validate(capture)
    tasks = {}
    for key in corpus.TASKS:
        attempts = []
        for item in capture[key]:
            started = time.perf_counter_ns()
            results = evaluate(cli, key, item["answer"], seed)
            ungraded = any(r in ("cli_error", "timeout") for r in results)
            attempts.append(dict(
                cases=results, ok=None if ungraded else all(r == "pass" for r in results),
                grading_ns=time.perf_counter_ns() - started,
                **{k: item[k] for k in METRICS},
            ))
        tasks[key] = attempts
    return dict(tasks=tasks, **summary(tasks),
                executable=summary({k: a for k, a in tasks.items() if k not in corpus.DECISIONS}),
                decisions=summary({k: tasks[k] for k in corpus.DECISIONS}))


def unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate JSON field")
    return result


def check_collection(directory, capture, raw):
    """Tie a local one-shot capture to the public prompts without making any API calls."""
    validate(capture)
    with (directory / "collection.json").open("rb") as stream:
        data = stream.read(1024 * 1024 + 1)
    if len(data) > 1024 * 1024:
        raise ValueError("collection record too large")
    info = json.loads(data, object_pairs_hook=unique)
    fields = {"version", "tasks", "model", "digest", "service_version", "options",
              "timeout_seconds", "collector_sha256", "skill_sha256", "capture_sha256"}
    if type(info) is not dict or info.keys() != fields or type(info["version"]) is not int:
        raise ValueError("invalid collection record")
    collection_hash = hashlib.sha256(data).hexdigest()
    # The sole v1 exception binds the published pilot, original collector and frozen replies.
    if (info["version"] == 1 and
            collection_hash == "57ae1e1c14f0cbcefcdc48b486128af792d4b8ee1beb54ada173e12a80a109b6"):
        import collect_ollama_v1 as collector
    elif info["version"] == 2:
        import collect_ollama as collector
    elif info["version"] == 3:
        import collect_ollama_1024 as collector
    else:
        raise ValueError("unsupported collection version")
    # Never load a reference from the capture. Match one frozen historical
    # reference or the current repository guide, then verify the prompt hashes.
    reference = (ARCHIVED_SKILL if info["skill_sha256"] == ARCHIVED_SHA256
                 else corpus.HERE.parents[1] / "skills/geox/SKILL.md")
    skill = reference.read_bytes()
    if (type(info["tasks"]) is not dict or info["tasks"].keys() != corpus.TASKS.keys()
            or any(type(info[k]) is not str or not info[k] for k in ("model", "service_version", "digest"))
            or "cloud" in info["model"].lower() or not re.fullmatch("[0-9a-f]{64}", info["digest"])
            or info["collector_sha256"] != digest(Path(collector.__file__))
            or info["skill_sha256"] != collector.sha(skill)
            or info["capture_sha256"] != collector.sha(raw)
            or info["options"] != collector.OPTIONS
            or any(type(v) is not int for v in info["options"].values())
            or type(info["timeout_seconds"]) is not int or info["timeout_seconds"] != collector.TIMEOUT):
        raise ValueError("collection differs from evaluator or capture")
    for key, answers in capture.items():
        record = info["tasks"][key]
        packet = trial.packet(key)
        request = collector.request(info["model"], skill.decode(), packet.decode())
        fields = {"packet_sha256", "prompt_sha256"}
        fields.update({"limit_reached"} if answers else {"error", "elapsed_ms"})
        if (type(record) is not dict or record.keys() != fields
                or record["packet_sha256"] != collector.sha(packet)
                or record["prompt_sha256"] != collector.sha(request["prompt"].encode())):
            raise ValueError("unexpected one-shot prompt or attempt")
        if answers:
            if (len(answers) != 1 or answers[0]["tool_calls"] != 0 or answers[0]["elapsed_ms"] is None
                    or type(record["limit_reached"]) is not bool):
                raise ValueError("invalid one-shot completion")
            if info["version"] in (2, 3):
                item = answers[0]
                collector.validate_completion(item["answer"], item["input_tokens"], item["output_tokens"])
        elif (type(record["error"]) is not str or not record["error"]
              or type(record["elapsed_ms"]) is not int or record["elapsed_ms"] < 0):
            raise ValueError("invalid one-shot failure")
    return collection_hash


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--smoke", action="store_true")
    mode.add_argument("--rehearse", type=Path,
                      help="check a prepared trial with scripted controls, ignoring replies")
    mode.add_argument("--capture", type=Path)
    mode.add_argument("--trial", type=Path, help="directory prepared by trial.py")
    parser.add_argument("--collection", type=Path,
                        help="with --trial, use the separate output directory from collect_ollama.py")
    parser.add_argument("--seed", type=Path)
    args = parser.parse_args()
    if args.collection and not args.trial:
        parser.error("--collection requires --trial")
    if bool(args.seed) != bool(args.capture):
        parser.error("use --seed only with --capture and always supply both")
    prepared = args.trial or args.rehearse
    if prepared:
        args.seed = prepared / "seed"
    if args.trial:
        args.capture = (args.collection or args.trial) / "replies.json"
    cli = args.cli.resolve()
    worker = cli.with_name("geox-worker")
    if not cli.is_file() or not worker.is_file():
        parser.error("expected a matching CLI and geox-worker in the same directory")
    files = [cli, worker, corpus.PROMPTS, corpus.VECTORS,
             Path(corpus.__file__), Path(trial.__file__), Path(__file__)]
    seed = bytes(32)
    if args.seed:
        with args.seed.open("rb") as stream:
            seed = stream.read(33)
        if len(seed) != 32:
            parser.error("use a 32-byte seed")
    if args.capture:
        with args.capture.open("rb") as stream:
            raw = stream.read(1024 * 1024 + 1)
        if len(raw) > 1024 * 1024:
            parser.error("use at most 1 MiB of capture data")
        capture = json.loads(raw, object_pairs_hook=unique)
    else:
        import controls
        files.append(Path(controls.__file__))
        capture = {k: [dict(answer=s, **dict.fromkeys(METRICS)) for s in answers]
                   for k, answers in controls.CONTROLS.items()}
    cases = trial.commitment(seed)
    if prepared:
        trial.verify(prepared, cases)
    if args.collection:
        collection_hash = check_collection(args.collection, capture, raw)
    report = score(cli, capture, seed)
    if args.collection:
        report["collection_sha256"] = collection_hash
    if args.capture:
        report["capture_sha256"] = hashlib.sha256(raw).hexdigest()
    report.update(
        version=2, kind="captured_replies" if args.capture else "scripted_control",
        prompt_version=corpus.PUBLIC["version"], corpus_version=corpus.VERSION, cases_sha256=cases,
        checked_prepared_trial=bool(prepared),
        sha256={f.name: digest(f) for f in files}, seed_sha256=hashlib.sha256(seed).hexdigest(),
        python=platform.python_version(), system=platform.system(), machine=platform.machine(),
        versions=json.loads(subprocess.check_output([cli, "--version", "--json"]))["versions"],
    )
    print(json.dumps(report, indent=2))
    if report["inconclusive_attempts"]:
        raise SystemExit("inconclusive grading, inspect cli_error and timeout cases")
    if not args.capture:
        if (report["final_correct"] != len(corpus.TASKS)
                or report["tasks"]["regions"][0]["cases"] != ["silent_wrong"]
                or report["tasks"]["lengths"][0]["cases"] != ["rejected"]):
            raise SystemExit("scripted controls failed")


if __name__ == "__main__":
    main()
