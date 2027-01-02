"""Collect the 180 precommitted Astra sessions once. See tool-protocol.md.

This is a paid action. Only the trusted adapter contacts the provider. Keep
the whole trial and the private operator log off the broker mounts. Never
grade from this process. Resume only after investigating a recorded halt.
"""

import argparse
import fcntl
import os
import re
import sys
from pathlib import Path

if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import astra_adapter as adapter
import isolate_broker as launcher
import tool_capture as broker
import tool_trial as trial

COUNT = 180
SUBDIRS = ("inputs", "audit", "staging", "receipts", "attempts", "outcomes")
# The broker deliberately exits nonzero for these completed model failures.
MODEL_STOPS = {"denied", "missing", "repair_limit", "repeated_diagnostic",
               "turn_limit", "token_limit"}


class Halt(Exception):
    """Only fixed public messages, never original errors, paths or prompt bytes."""


def require(condition, message="invalid batch evidence"):
    if not condition:
        raise Halt(message)


def durable(path, value):
    """Persist both an exclusive record and its directory entry before proceeding."""
    broker.frozen(path, value)
    with path.open("rb") as stream:
        os.fsync(stream.fileno())
    sync_directory(path.parent)


def sync_directory(path):
    fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def checked_log(path, digest, commitment):
    launcher.checked_path(path)
    require(path.stat().st_uid == os.geteuid() and not path.stat().st_mode & 0o077,
            "operator log must be private")
    require(broker.file_hash(path) == digest, "operator log digest mismatch")
    log = broker.load(path)
    require(log["isolation_verified"] is True and log["trial_sha256"] == commitment,
            "missing isolation attestation or trial mismatch")
    for name, module in (("batch", Path(__file__)), ("launcher", Path(launcher.__file__)),
                         ("adapter", Path(adapter.__file__))):
        launcher.checked_path(module)
        require(log[name + "_sha256"] == broker.file_hash(module), "reviewed script changed")


def prepare_state(path, run, pins):
    path.mkdir(mode=0o700)
    sync_directory(path.parent)
    for name in SUBDIRS:
        (path / name).mkdir(mode=0o700)
    for key in run["schedule"]:
        broker.frozen(path / "inputs" / (key + ".json"), trial.packet(run, key))
    durable(path / "pins.json", pins)


def evidence(path, key, packet, digest, sessions):
    """Bind one audit to its unique broker receipt without sending either to the model."""
    audit = path / "audit" / (key + ".jsonl")
    staged = path / "staging" / key / (key + ".json")
    launcher.checked_path(staged.parent, staging=True)
    require(list(staged.parent.iterdir()) == [staged])
    for item in (audit, staged):
        launcher.checked_path(item)
        info = item.stat()
        require(info.st_uid == os.geteuid() and not info.st_mode & 0o077 and info.st_nlink == 1)
    require(audit.stat().st_size <= 1 << 20)
    entries = [broker.decode(line) for line in audit.read_bytes().splitlines()]
    require(all(type(row) is dict for row in entries), "invalid audit record")
    receipt = broker.load(staged, 2 << 20)
    session = receipt["model_session"]
    broker.validate_adapter(session, digest)
    require(session not in sessions and receipt["isolation_log_sha256"] == digest
            and receipt["packet_sha256"] == broker.digest(packet)
            and receipt["protocol"] == broker.VERSION, "invalid or repeated session")
    sessions.add(session)
    require(len(entries) >= 2 and entries[0] == dict(
        model_session=session, isolation_log_sha256=digest, model=adapter.MODEL,
        effort=adapter.EFFORT, adapter_sha256=broker.file_hash(Path(adapter.__file__))),
        "audit header mismatch")
    stop = receipt["stop"]
    if stop == "finished":
        require(entries[-1] == {"finished": True}, "missing adapter completion")
    elif stop in MODEL_STOPS:
        require(entries[-1] == {"failure": "incomplete broker session"}, "unexpected adapter failure")
    else:
        require(stop in ("error", "timeout") and "failure" in entries[-1],
                "unrecognized session failure")
    events = receipt["events"]
    require(len(events) <= broker.LIMITS["turns"])
    require(len(entries) >= 2 + 3 * len(events), "incomplete turn audit")
    complete = stop == "finished" or stop in MODEL_STOPS
    if complete:
        require(events and len(entries) == 2 + 3 * len(events), "incomplete turn audit")
    used = dict(input_tokens=0, output_tokens=0)
    for i, event in enumerate(events, 1):
        turn = event["turn"]
        require(entries[3 * i - 2] == dict(
            turn=i, preflight=turn["input_tokens"],
            remaining_output=broker.LIMITS["output_tokens"] - used["output_tokens"]),
            "preflight audit mismatch")
        require(entries[3 * i - 1] == dict(turn=i, input_tokens=turn["input_tokens"],
                                          output_tokens=turn["output_tokens"]),
                "audit usage mismatch")
        for name in used:
            require(type(turn[name]) is int and turn[name] > 0, "invalid turn usage")
            used[name] += turn[name]
    if events:
        require(all(type(receipt[k]) is int and receipt[k] == n <= broker.LIMITS[k]
                    for k, n in used.items()), "session usage mismatch")
    else:
        require(all(receipt[k] is None for k in used), "unmetered session must have null usage")
    # A provider may charge for a rejected generation or a failed pipe write.
    # The adapter can log at most one extra preflight, usage and response ID.
    extra = entries[1 + 3 * len(events):-1]
    require(len(extra) <= 3, "unexpected audit trailer")
    if extra:
        n = extra[0]["preflight"]
        require(type(n) is int and n > 0 and extra[0] == dict(
            turn=len(events) + 1, preflight=n,
            remaining_output=broker.LIMITS["output_tokens"] - used["output_tokens"]))
    rejected_usage = None
    if len(extra) >= 2:
        rejected_usage = {k: extra[1][k] for k in used}
        require(extra[1] == dict(turn=len(events) + 1, **rejected_usage)
                and all(type(n) is int and n > 0 for n in rejected_usage.values()))
    for i, response in enumerate(entries[3:-1:3], 1):
        digest_id = response["response_sha256"]
        require(response.keys() == {"turn", "response_sha256"} and response["turn"] == i
                and re.fullmatch("[0-9a-f]{64}", digest_id)
                and digest_id not in sessions, "invalid or repeated response audit")
        sessions.add(digest_id)
    outcome = dict(stop=stop, audit_sha256=broker.file_hash(audit),
                   receipt_sha256=broker.file_hash(staged), rejected_usage=rejected_usage)
    return receipt, outcome


def marker(key, packet):
    return dict(key=key, packet_sha256=broker.digest(packet))


def resume_index(path, run, pins, sessions):
    """Only an intact, fully accounted prefix ending in a recorded halt is resumable."""
    launcher.checked_path(path, staging=True)
    for name in SUBDIRS:
        launcher.checked_path(path / name, staging=True)
    require(broker.load(path / "pins.json") == pins, "batch pins changed")
    keys = list(run["schedule"])
    require(set(p.name for p in (path / "inputs").iterdir()) == {key + ".json" for key in keys})
    count = len(list((path / "attempts").iterdir()))
    require(0 < count < COUNT, "no remaining resumable sessions")
    prefix = keys[:count]
    for name, suffix in (("attempts", ".json"), ("outcomes", ".json"), ("audit", ".jsonl"),
                         ("staging", ""), ("receipts", ".json")):
        require({p.name for p in (path / name).iterdir()} == {key + suffix for key in prefix},
                "unresolved attempt or inconsistent evidence; cannot resume")
    for key in prefix:
        packet = trial.packet(run, key)
        filename = key + ".json"
        require(broker.load(path / "attempts" / filename) == marker(key, packet))
        _, outcome = evidence(path, key, packet, pins["isolation_log_sha256"], sessions)
        require(broker.load(path / "outcomes" / filename) == outcome)
        require(broker.file_hash(path / "receipts" / filename) == outcome["receipt_sha256"])
    require(outcome["stop"] in ("error", "timeout"), "resume requires a recorded infrastructure halt")
    return count


def attempt(path, key, packet, cli, digest, sessions):
    filename = key + ".json"
    source = path / "inputs" / filename
    target = path / "staging" / key / filename
    audit = path / "audit" / (key + ".jsonl")
    launcher.checked_path(source)
    require(source.read_bytes() == broker.encode(packet) + b"\n", "session packet drift")
    require(broker.file_hash(cli) == packet["cli"]
            and broker.file_hash(launcher.BRIDGE) == packet["broker"], "build or broker drift")
    require(not any(os.path.lexists(p) for p in (target.parent, audit, path / "receipts" / filename)))
    command = [launcher.PYTHON, "-I", "-B", launcher.__file__, cli, source, target]
    durable(path / "attempts" / filename, marker(key, packet))
    rejected = False
    try:
        # collect launches a new isolated child with an empty environment.
        adapter.collect(command, digest, audit)
    except adapter.Rejected:
        rejected = True
    receipt, outcome = evidence(path, key, packet, digest, sessions)
    require(rejected == (outcome["stop"] != "finished"), "adapter result mismatch")
    durable(path / "receipts" / filename, receipt)
    require(broker.file_hash(path / "receipts" / filename) == outcome["receipt_sha256"])
    durable(path / "outcomes" / filename, outcome)
    require(outcome["stop"] not in ("error", "timeout"),
            "infrastructure halt recorded; review private evidence before --resume")


def require_unfrozen(root):
    require(not any(os.path.lexists(root / name) for name in ("frozen", "receipts.json")),
            "trial already frozen")


def collect(root, builds, commitment, log, digest, resume=False):
    launcher.checked_path(root, staging=True)
    with (root / "trial.json").open("rb") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        require_unfrozen(root)
        checked_log(log, digest, commitment)
        for cli in builds.values():
            launcher.checked_path(cli)
            launcher.checked_path(cli.with_name("geox-worker"))
            require(cli.name == "geox" and os.access(cli, os.X_OK), "invalid executable")
        launcher.checked_path(launcher.BRIDGE)
        require(os.access(launcher.BWRAP, os.X_OK), "bubblewrap unavailable")
        run = trial.verified(root, builds, commitment)
        require(run["kind"] == "held_out" and len(run["schedule"]) == COUNT
                and set(builds) == set(trial.ARMS)
                and run["fingerprint"]["model"] == dict(model=adapter.MODEL, reasoning=adapter.EFFORT),
                "requires the frozen 180-session held-out schedule")
        require(os.environ.get("OPENAI_API_KEY", "").strip(),
                "configure the adapter credential privately")
        path = root / "astra-batch"
        pins = dict(trial_sha256=commitment, isolation_log_sha256=digest)
        sessions = set()
        if resume:
            start = resume_index(path, run, pins, sessions)
        else:
            require(not os.path.lexists(path), "batch already exists; refusing to repeat sessions")
            prepare_state(path, run, pins)
            start = 0
        for key in list(run["schedule"])[start:]:
            checked_log(log, digest, commitment)
            arm = run["schedule"][key][2]
            require_unfrozen(root)
            attempt(path, key, trial.packet(run, key), builds[arm], digest, sessions)
        require_unfrozen(root)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("root", type=Path)
    for arm in trial.ARMS:
        parser.add_argument("--" + arm, type=Path, required=True)
    parser.add_argument("--trial-sha256", required=True)
    parser.add_argument("--isolation-log", type=Path, required=True)
    parser.add_argument("--isolation-log-sha256", required=True)
    parser.add_argument("--resume", action="store_true")
    args = parser.parse_args()
    os.umask(0o077)
    try:
        require(sys.platform == "linux" and sys.flags.isolated and sys.dont_write_bytecode
                and sys.executable == launcher.PYTHON and os.geteuid() != 0,
                "run as a non-root operator with /usr/bin/python3 -I -B")
        builds = {arm: getattr(args, arm).absolute() for arm in trial.ARMS}
        collect(args.root.absolute(), builds, args.trial_sha256, args.isolation_log.absolute(),
                args.isolation_log_sha256, args.resume)
    except Halt as exc:
        raise SystemExit(str(exc)) from None
    except (OSError, ValueError, IndexError, KeyError, TypeError, RuntimeError):
        raise SystemExit("batch halted; preserve evidence and inspect private inputs and audits") from None
    print("Schedule exhausted. Review failures and freeze the flat receipts before grading.")


if __name__ == "__main__":
    main()
