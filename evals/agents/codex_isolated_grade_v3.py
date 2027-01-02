"""Replay frozen v3 broker traces in the original isolation before grading.

The v3 evaluator's direct replay can differ from collection when a CLI
diagnostic depends on the broker sandbox. This wrapper keeps the frozen
evaluator and receipts unchanged and replays each trace in that sandbox.
No model is contacted. All inputs and outputs remain on the evaluator.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import isolate_broker_v3 as isolation
import tool_capture_v3 as broker
import tool_trial_v3 as trial


def replay(root, run, builds, receipt_digest, work):
    manifest = root / "receipts.json"
    if broker.file_hash(manifest) != receipt_digest:
        raise ValueError("receipt commitment mismatch")
    hashes = broker.load(manifest)
    if set(hashes) != set(run["schedule"]):
        raise ValueError("invalid receipt manifest")
    work.mkdir(mode=0o700)
    isolation.checked_path(work, staging=True)
    results = {}
    for key, (_, _, arm) in run["schedule"].items():
        if hashes[key] is None:
            results[key] = None
            continue
        frozen = root / "frozen" / (key + ".json")
        if broker.file_hash(frozen) != hashes[key]:
            raise ValueError("frozen receipt changed")
        saved = broker.load(frozen, 2 << 20)
        packet = root / "packets" / (key + ".json")
        target = work / key / (key + ".json")
        command = ["/usr/bin/python3", "-I", "-B", str(Path(isolation.__file__).resolve()),
                   str(builds[arm]), str(packet), str(target), "--model-session", saved["model_session"],
                   "--isolation-log-sha256", saved["isolation_log_sha256"]]
        inputs = b"".join(broker.encode(event["turn"]) + b"\n" for event in saved["events"])
        subprocess.run(command, input=inputs, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                       env={}, timeout=broker.LIMITS["seconds"] + 10, check=False)
        actual = broker.load(target, 2 << 20)
        elapsed = saved["elapsed_ms"]
        if type(elapsed) is not int or elapsed < 0:
            raise ValueError("invalid capture time")
        actual["elapsed_ms"] = elapsed
        if saved["stop"] in ("error", "timeout"):
            actual["stop"] = saved["stop"]
        elif elapsed > broker.LIMITS["seconds"] * 1000:
            raise ValueError("capture exceeded time limit")
        if json.dumps(actual, sort_keys=True) != json.dumps(saved, sort_keys=True):
            raise ValueError("sandboxed broker trace mismatch")
        results[key] = saved
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("root", type=Path)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--trial-sha256", required=True)
    parser.add_argument("--receipts-sha256", required=True)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    os.umask(0o077)
    if (sys.platform != "linux" or os.geteuid() == 0 or sys.executable != "/usr/bin/python3"
            or not sys.flags.isolated or not sys.dont_write_bytecode):
        raise SystemExit("run as non-root with /usr/bin/python3 -I -B")
    try:
        root = args.root.resolve()
        builds = {arm: getattr(args, arm).resolve() for arm in trial.ARMS}
        run = trial.verified(root, builds, args.trial_sha256)
        traces = replay(root, run, builds, args.receipts_sha256, args.work.absolute())
        if args.report:
            report = trial.grade(run, builds, traces)
            report.update(trial_sha256=args.trial_sha256, receipts_sha256=args.receipts_sha256,
                          replay="sandboxed_broker", replay_tool_sha256=broker.file_hash(Path(__file__)))
            with args.report.open("x", encoding="utf-8") as output:
                json.dump(report, output, indent=2)
                output.write("\n")
            if any(stats["missing"] or stats["inconclusive"]
                   for arm in report["arms"].values() for stats in (arm["executable"], arm["decisions"])):
                raise SystemExit("replay passed; report contains missing or inconclusive sessions")
        print("Sandboxed replay passed for all available receipts.")
    except (OSError, ValueError, KeyError, TypeError, RuntimeError, subprocess.SubprocessError):
        raise SystemExit("sandboxed replay failed; preserve frozen evidence") from None


if __name__ == "__main__":
    main()
