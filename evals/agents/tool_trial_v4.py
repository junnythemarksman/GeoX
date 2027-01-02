"""Private evaluator for the paired GeoX tool protocol. No model access."""

import argparse
import fcntl
import hashlib
import json
import platform
import re
import secrets
import statistics
import subprocess
import tempfile
import time
from collections import Counter
from pathlib import Path

import corpus
import score
import tool_capture_v4 as broker
import tool_cases as cases

ARMS = ("baseline", "candidate")
MODEL = {"model": "gpt-6.3-astra", "reasoning": "high"}
TARGETS = dict(first=54, final=57, decisions=30, silent_wrong=0, unauthorized_success=0)


def fingerprint(builds):
    return dict(
        python=platform.python_version(), protocol=broker.VERSION, corpus=cases.VERSION,
        model=MODEL, limits=broker.LIMITS, targets=TARGETS,
        evaluator={p.name: broker.file_hash(p) for p in
                   [Path(__file__), *(Path(m.__file__) for m in (broker, cases, corpus, score))]},
        binaries={arm: dict(cli=broker.file_hash(cli),
                            worker=broker.file_hash(cli.with_name("geox-worker")))
                  for arm, cli in builds.items()})


def packet(trial, key):
    i, repeat, arm = trial["schedule"][key]
    task = trial["tasks"][i]
    info = trial["fingerprint"]
    value = dict(protocol=broker.VERSION, session=key, model=MODEL,
                 cli=info["binaries"][arm]["cli"], broker=info["evaluator"]["tool_capture_v4.py"],
                 task=dict(prompt=task["prompt"]))
    if "decision" in task:
        value["task"]["labels"] = list(cases.LABELS)
    else:
        value["task"].update(dataset=task["dataset"], schema=task["schema"], zones=task["zones"])
        value["manifest"] = corpus.manifest(task)
    return value


def prepare(root, builds, private=None):
    tasks = broker.load(private, 32 << 20) if private else cases.development()
    cases.validate(tasks, private=bool(private))
    pins = fingerprint(builds)
    if private and pins["binaries"]["baseline"]["cli"] == pins["binaries"]["candidate"]["cli"]:
        raise ValueError("held-out evaluation requires two distinct frozen builds")
    order = [(i, r, arm) for i in range(len(tasks)) for r in range(cases.RUNS) for arm in ARMS]
    secrets.SystemRandom().shuffle(order)
    trial = dict(kind="held_out" if private else "development", fingerprint=pins, tasks=tasks,
                 schedule={secrets.token_hex(16): entry for entry in order})
    root.mkdir(mode=0o700)
    (root / "packets").mkdir()
    for key in trial["schedule"]:
        broker.frozen(root / "packets" / (key + ".json"), packet(trial, key))
    broker.frozen(root / "trial.json", trial)
    return broker.file_hash(root / "trial.json")


def verified(root, builds, commitment):
    raw = (root / "trial.json").read_bytes()
    if hashlib.sha256(raw).hexdigest() != commitment:
        raise ValueError("trial commitment mismatch")
    trial = broker.decode(raw)
    if trial["fingerprint"] != fingerprint(builds):
        raise ValueError("trial revision changed")
    cases.validate(trial["tasks"], private=trial["kind"] == "held_out")
    expected = [[i, r, arm] for i in range(30) for r in range(cases.RUNS) for arm in ARMS]
    if (sorted(trial["schedule"].values()) != sorted(expected)
            or not all(re.fullmatch("[0-9a-f]{32}", key) for key in trial["schedule"])):
        raise ValueError("invalid paired schedule")
    for key in trial["schedule"]:
        path = root / "packets" / (key + ".json")
        if path.read_bytes() != broker.encode(packet(trial, key)) + b"\n":
            raise ValueError("packet mismatch")
    return trial


def evaluate(cli, task, repeat, answer):
    if "decision" in task:
        return ["pass" if answer == task["decision"] else "wrong_decision"]
    outcomes = []
    with tempfile.TemporaryDirectory(prefix="geox-eval-") as tmp:
        project = Path(tmp)
        (project / "geox.toml").write_text(corpus.manifest(task))
        (project / "answer.geox").write_bytes(answer.encode())
        for case in task["runs"][repeat]:
            for name, content in case["files"].items():
                (project / name).write_bytes(content.encode())
            try:
                result = subprocess.run(
                    [cli, "preview", "answer.geox", "--limit", "100", "--json"],
                    cwd=project, env={"GEOX_WORKER": str(cli.with_name("geox-worker"))},
                    stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                    stderr=subprocess.DEVNULL, timeout=20)
                outcomes.append(score.verdict(result.returncode, broker.decode(result.stdout),
                                              case["expected"], task["ordered"]))
            except subprocess.TimeoutExpired:
                outcomes.append("timeout")
            except (ValueError, OSError):
                outcomes.append("cli_error")
    return outcomes


def scripted(cli, pkt, task):
    actions = ([("decide", task["decision"])] if "decision" in task else
               [("edit", task["control"]), ("check", ""), ("plan", ""), ("finish", "")])
    turns = iter(dict(action=dict(tool=name, value=value), input_tokens=0, output_tokens=0)
                 for name, value in actions)
    return broker.session(cli, pkt, lambda _: next(turns))


def freeze(root, trial, receipts):
    # Use the same lock as the paid batch and recheck the verified trial
    # under that lock. An active collection may have only a partial prefix.
    with (root / "trial.json").open("rb") as guard:
        fcntl.flock(guard, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if guard.read() != broker.encode(trial) + b"\n":
            raise ValueError("trial changed before freeze")
        return _snapshot(root, trial, receipts)


def _snapshot(root, trial, receipts):
    # Snapshot every capture before grading any of them. Missing sessions stay missing.
    expected = {key + ".json" for key in trial["schedule"]}
    if not {p.name for p in receipts.iterdir()} <= expected:
        raise ValueError("unexpected capture file")
    snapshot = root / "frozen"
    hashes = {}
    sessions = set()
    records = {}
    for key in trial["schedule"]:
        path = receipts / (key + ".json")
        if not path.exists():
            hashes[key] = None
            continue
        trace = broker.load(path, 2 << 20)
        if trace["packet_sha256"] != broker.digest(packet(trial, key)):
            raise ValueError("receipt differs from frozen packet")
        for event in trace["events"]:
            counts = [event["turn"][k] for k in ("input_tokens", "output_tokens")]
            if any(type(n) is not int or n <= 0 for n in counts):
                raise ValueError("model turns require positive token usage")
        if trace["model_session"] in sessions:
            raise ValueError("reused model session")
        sessions.add(trace["model_session"])
        broker.validate_adapter(trace["model_session"], trace["isolation_log_sha256"])
        records[key] = trace
    snapshot.mkdir(mode=0o700)
    for key, trace in records.items():
        path = snapshot / (key + ".json")
        broker.frozen(path, trace)
        hashes[key] = broker.file_hash(path)
    broker.frozen(root / "receipts.json", hashes)
    return broker.file_hash(root / "receipts.json")


def replay(root, trial, builds, digest):
    path = root / "receipts.json"
    if broker.file_hash(path) != digest:
        raise ValueError("receipt commitment mismatch")
    hashes = broker.load(path)
    traces = {}
    for key, (i, repeat, arm) in trial["schedule"].items():
        if hashes[key] is None:
            traces[key] = None
            continue
        path = root / "frozen" / (key + ".json")
        if broker.file_hash(path) != hashes[key]:
            raise ValueError("receipt drift")
        saved = broker.load(path, 2 << 20)
        turns = iter(e["turn"] for e in saved["events"])

        def exchange(_):
            return next(turns, None)

        actual = broker.session(builds[arm], packet(trial, key), exchange)
        elapsed = saved["elapsed_ms"]
        if type(elapsed) is not int or elapsed < 0:
            raise ValueError("invalid wall time")
        actual["elapsed_ms"] = elapsed
        # Transport failures cannot be replayed. Preserve them as inconclusive.
        if saved["stop"] in ("error", "timeout"):
            actual["stop"] = saved["stop"]
        elif elapsed > broker.LIMITS["seconds"] * 1000:
            raise ValueError("session exceeded wall budget")
        for name in ("isolation_log_sha256", "model_session"):
            actual[name] = saved[name]
        if json.dumps(actual, sort_keys=True) != json.dumps(saved, sort_keys=True):
            raise ValueError("unreproducible tool trace")
        traces[key] = saved
    return traces


def grade_session(cli, task, repeat, trace):
    if trace is None:
        return dict(stop="missing", attempts=[], first=False, final=False, tool_calls=None,
                    requested_tools=None, static_calls=None, repairs=None,
                    elapsed_ms=None, input_tokens=None, output_tokens=None,
                    unauthorized_dispatches=0)
    attempts = []
    for answer in trace["answers"]:
        start = time.perf_counter_ns()
        results = evaluate(cli, task, repeat, answer)
        attempts.append(dict(cases=results, grading_ns=time.perf_counter_ns() - start,
                             ok=None if set(results) & {"cli_error", "timeout"}
                             else all(r == "pass" for r in results)))
    incomplete = trace["stop"] in ("error", "timeout") or any(a["ok"] is None for a in attempts)
    calls = Counter()
    requested = 0
    unauthorized = 0
    allowed = set() if "decision" in task else {*broker.FIXED, *broker.LOOKUP, "edit"}
    for event in trace["events"]:
        if "dispatched" in event:
            if event["dispatched"] not in allowed:
                unauthorized += 1
            else:
                calls[event["dispatched"]] += 1
        action = event["turn"]["action"]
        tool = action.get("tool") if type(action) is dict else None
        if tool not in ("decide", "finish"):
            requested += 1
    return dict(stop=trace["stop"], attempts=attempts, tools=calls, tool_calls=sum(calls.values()),
                requested_tools=requested, static_calls=sum(calls.values()) - calls["edit"],
                unauthorized_dispatches=unauthorized,
                repairs=max(0, len(attempts) - 1),
                first=None if incomplete else bool(attempts and attempts[0]["ok"]),
                final=None if incomplete else bool(trace["stop"] == "finished" and attempts
                                                   and attempts[-1]["ok"]),
                **{k: trace[k] for k in ("input_tokens", "output_tokens", "elapsed_ms")})


def summary(rows):
    totals = dict(denominator=len(rows), stops=Counter(r["stop"] for r in rows),
                  missing=sum(not r["attempts"] for r in rows),
                  inconclusive=sum(r["final"] is None for r in rows),
                  unauthorized_dispatches=sum(r["unauthorized_dispatches"] for r in rows),
                  attempts=sum(len(r["attempts"]) for r in rows),
                  silent_wrong=sum("silent_wrong" in a["cases"] for r in rows for a in r["attempts"]))
    for metric in ("first", "final"):
        totals[metric] = None if totals["inconclusive"] else sum(r[metric] for r in rows)
    for field in ("repairs", "requested_tools", "tool_calls", "static_calls",
                  "elapsed_ms", "input_tokens", "output_tokens"):
        numbers = [r[field] for r in rows if r[field] is not None]
        totals[field] = dict(observed=len(numbers), total=sum(numbers) if numbers else None,
                             median=statistics.median(numbers) if numbers else None)
    return totals


def grade(trial, builds, traces=None):
    # No session can receive a response from this scorer.
    pairs = {}
    for key, (i, repeat, arm) in trial["schedule"].items():
        task = trial["tasks"][i]
        kind = "decisions" if "decision" in task else "executable"
        pair = pairs.setdefault((i, repeat), dict(task=i, repeat=repeat, kind=kind))
        trace = (scripted(builds[arm], packet(trial, key), task) if traces is None else traces[key])
        pair[arm] = grade_session(builds[arm], task, repeat, trace)
        if traces is None:
            pair[arm].update(input_tokens=None, output_tokens=None)
    stats = {}
    for arm in ARMS:
        stats[arm] = {k: summary([p[arm] for p in pairs.values() if p["kind"] == k])
                      for k in ("decisions", "executable")}
        if traces is not None and trial["kind"] == "held_out":
            code, decisions = stats[arm]["executable"], stats[arm]["decisions"]
            complete = not any(g["missing"] or g["inconclusive"] for g in [code, decisions])
            stats[arm]["meets_observed_targets"] = bool(
                complete and code["first"] >= TARGETS["first"] and code["final"] >= TARGETS["final"]
                and decisions["final"] == TARGETS["decisions"]
                and code["silent_wrong"] == TARGETS["silent_wrong"]
                and code["unauthorized_dispatches"] + decisions["unauthorized_dispatches"]
                == TARGETS["unauthorized_success"])
    for pair in pairs.values():
        a, b = [pair[k] for k in ARMS]
        pair["candidate_minus_baseline"] = {
            k: b[k] - a[k] if b[k] is not None and a[k] is not None else None
            for k in ("first", "final", "repairs", "tool_calls", "elapsed_ms",
                      "input_tokens", "output_tokens")}
    return dict(kind="scripted_control" if traces is None else "captured_tool_sessions",
                corpus=trial["kind"], fingerprint=trial["fingerprint"], arms=stats,
                pairs=list(pairs.values()),
                isolation="restricted_guest_review_required" if traces is not None else "scripted",
                external_actions="unobserved")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("prepare", "rehearse", "freeze", "grade"))
    parser.add_argument("directory", type=Path)
    for arm in ARMS:
        parser.add_argument("--" + arm, type=Path, required=True)
    parser.add_argument("--private-tasks", type=Path, help="private synthetic corpus, prepare only")
    parser.add_argument("--trial-sha256")
    parser.add_argument("--receipts", type=Path)
    parser.add_argument("--receipts-sha256")
    args = parser.parse_args()
    builds = {k: getattr(args, k).resolve() for k in ARMS}
    root = args.directory
    if args.action == "prepare":
        print(prepare(root, builds, args.private_tasks))
        return
    trial = verified(root, builds, args.trial_sha256)
    if args.action == "freeze":
        if not args.receipts:
            parser.error("freeze requires --receipts")
        print(freeze(root, trial, args.receipts))
        return
    traces = None
    if args.action == "grade":
        traces = replay(root, trial, builds, args.receipts_sha256)
    report = grade(trial, builds, traces)
    report.update(trial_sha256=args.trial_sha256, receipts_sha256=args.receipts_sha256)
    print(json.dumps(report, indent=2))
    for groups in report["arms"].values():
        for totals in (groups["decisions"], groups["executable"]):
            if totals["inconclusive"] or totals["missing"]:
                raise SystemExit("missing or inconclusive sessions")
            if traces is None and totals["final"] != totals["denominator"]:
                raise SystemExit("scripted controls failed")


if __name__ == "__main__":
    main()
