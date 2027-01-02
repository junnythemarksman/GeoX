"""Check v3 evidence consistency without revealing private tasks or answers.

This is an internal integrity review, not independent authorship, model
identity verification, or proof that no external action occurred.
"""
import argparse
from collections import Counter
import json
from pathlib import Path
import sys

if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import codex_guest_batch_v3 as batch
import codex_guest_public as transport
import isolate_broker_v3 as isolation
import tool_capture_v3 as broker
import tool_trial_v3 as trial


def review(root, prior, builds, trial_digest, receipts_digest, report_path, replacement_generator=None,
           historical_sources=None):
    if replacement_generator is None:
        replacement_generator = Path('.geox-private/agent-holdout/codex-v3-replacement-generator.py')
    if historical_sources is None:
        historical_sources = Path('.geox-private/agent-holdout/codex-v3-collection-sources')
    run = trial.verified(root, builds, trial_digest)
    manifest = root / "receipts.json"
    if broker.file_hash(manifest) != receipts_digest:
        raise ValueError("receipt commitment mismatch")
    hashes = broker.load(manifest)
    keys = list(run["schedule"])
    if len(keys) != 180 or set(hashes) != set(keys) or any(hashes[key] is None for key in keys):
        raise ValueError("incomplete receipt set")
    state = root / "codex-v3-batch"
    for name in ("inputs", "attempts", "outcomes", "receipts"):
        if {path.name for path in (state / name).iterdir()} != {key + ".json" for key in keys}:
            raise ValueError("invalid batch evidence set")
    log = broker.load(state / "review.json")
    log_digest = broker.file_hash(state / "review.json")
    if (log["trial_sha256"] != trial_digest or log["controller_sha256"] != broker.file_hash(historical_sources / "codex_guest_batch_v3.py")
            or log["launcher_sha256"] != broker.file_hash(Path(isolation.__file__))
            or log["transport_sha256"] != broker.file_hash(historical_sources / "codex_guest_public.py")
            or log["locally_generated_replacement_tasks"] != 2
            or log["replacement_generator_sha256"] != broker.file_hash(replacement_generator)):
        raise ValueError("reviewed components differ")
    for name in batch.FILES:
        if log["guest_scripts"][name] != broker.file_hash(Path(__file__).with_name(name)):
            raise ValueError("guest script differs")
    expected_schema = {"scope": "fake_provider_initial_and_resume", "initial_tools": [], "resumed_tools": []}
    if log["fake_provider_tool_schemas"] != expected_schema:
        raise ValueError("tool schema evidence differs")
    sessions, threads, stops = set(), set(), Counter()
    for key in keys:
        filename = key + ".json"
        packet = trial.packet(run, key)
        if (state / "inputs" / filename).read_bytes() != broker.encode(packet) + b"\n":
            raise ValueError("projected packet changed")
        receipt = root / "frozen" / filename
        if broker.file_hash(receipt) != hashes[key] or broker.file_hash(state / "receipts" / filename) != hashes[key]:
            raise ValueError("receipt changed")
        saved = broker.load(receipt, 2 << 20)
        marker = broker.load(state / "attempts" / filename)
        outcome = broker.load(state / "outcomes" / filename)
        if (saved["packet_sha256"] != broker.digest(packet) or marker["packet_sha256"] != saved["packet_sha256"]
                or saved["model_session"] != marker["model_session"] or saved["isolation_log_sha256"] != log_digest
                or outcome["receipt_sha256"] != hashes[key] or outcome["stop"] != saved["stop"]
                or outcome["failure"] is not None):
            raise ValueError("session evidence differs")
        session, thread = saved["model_session"], outcome["thread"]
        if not session or not thread or session in sessions or thread in threads:
            raise ValueError("duplicate session or thread")
        sessions.add(session)
        threads.add(thread)
        for name in ("input_tokens", "output_tokens"):
            if outcome["observed_usage"][name] != saved[name]:
                raise ValueError("usage accounting differs")
        stops[saved["stop"]] += 1
    old = json.loads((prior / "trial.json").read_bytes())
    attempts = list((prior / "codex-v2-batch" / "attempts").glob("*.json"))
    exposed = {old["schedule"][path.stem][0] for path in attempts}
    changed = {index for index, (a, b) in enumerate(zip(old["tasks"], run["tasks"])) if a != b}
    if len(attempts) != 2 or len(exposed) != 2 or changed != exposed or len(run["tasks"]) != 30:
        raise ValueError("replacement provenance differs")
    report = json.loads(report_path.read_bytes())
    if (report["trial_sha256"] != trial_digest or report["receipts_sha256"] != receipts_digest
            or report["replay"] != "sandboxed_broker"
            or report["replay_tool_sha256"] != broker.file_hash(Path(__file__).with_name("codex_isolated_grade_v3.py"))):
        raise ValueError("grading report differs")
    return {"sessions": len(sessions), "distinct_threads": len(threads), "stops": dict(stops),
            "unchanged_original_tasks": 28, "locally_generated_replacements": 2,
            "original_top_level_tools_field_empty": True,
            "original_probe_checked_embedded_tool_metadata": False,
            "unified_exec_reported": log["feature_status"]["unified_exec"],
            "immutable_model_snapshot_verified": log["model_snapshot_verified"],
            "effective_tool_inventory_verified": log["effective_tool_inventory_verified"],
            "external_actions_fully_observed": False, "report_sha256": broker.file_hash(report_path)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--prior", type=Path, required=True)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--trial-sha256", required=True)
    parser.add_argument("--receipts-sha256", required=True)
    parser.add_argument("--report", type=Path, required=True)
    parser.add_argument("--replacement-generator", type=Path,
                        default=Path('.geox-private/agent-holdout/codex-v3-replacement-generator.py'))
    parser.add_argument("--historical-sources", type=Path,
                        default=Path('.geox-private/agent-holdout/codex-v3-collection-sources'))
    args = parser.parse_args()
    try:
        result = review(args.root.resolve(), args.prior.resolve(),
                        {"baseline": args.baseline.resolve(), "candidate": args.candidate.resolve()},
                        args.trial_sha256, args.receipts_sha256, args.report.resolve(),
                        args.replacement_generator.resolve(), args.historical_sources.resolve())
    except (OSError, ValueError, KeyError, TypeError, RuntimeError):
        raise SystemExit("v3 evidence review failed; preserve private records") from None
    print(json.dumps(result, sort_keys=True))


if __name__ == "__main__":
    main()
