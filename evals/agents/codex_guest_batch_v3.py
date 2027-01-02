"""Collect a frozen v3 trial using the signed-in, restricted Ubuntu guest.

Private trial material stays on the trusted evaluator. Only each broker's
projected feedback goes to the guest. This collector does not grade answers.
The model snapshot and complete native tool inventory cannot be verified;
receipts must not be described as independent security certification.
"""
import argparse
import fcntl
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import sys
import time

if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import codex_guest_public as transport
import isolate_broker_v3 as isolation
import tool_capture_v3 as broker
import tool_trial_v3 as trial

COUNT = 180
COMPLETED = {"finished", "denied", "missing", "repair_limit", "repeated_diagnostic", "turn_limit", "token_limit"}
FILES = ("codex_guest_launch_v3.sh", "codex_guest_worker_v3.py", "codex_guest_proxy.py",
         "codex_tool_inventory_probe.py")
DISABLED_FEATURES = ("shell_tool", "unified_exec", "apps", "computer_use", "browser_use",
                     "browser_use_external", "in_app_browser", "multi_agent", "multi_agent_v2",
                     "memories", "view_image", "image_generation")


class ToolRestrictionError(ValueError):
    pass


def durable(path, value):
    broker.frozen(path, value)
    with path.open("rb") as file:
        os.fsync(file.fileno())
    fd = os.open(path.parent, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def guest_pins(ssh, directory):
    guest_home = "/" + "/".join(directory.split("/")[1:3])
    executable = guest_home + "/.local/bin/codex"
    args = [*ssh, "sha256sum", "--", *(directory + "/" + name for name in FILES), executable]
    result = subprocess.run(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                            stderr=subprocess.DEVNULL, timeout=15, check=True)
    lines = result.stdout.decode("ascii").splitlines()
    if len(lines) != len(FILES) + 1:
        raise ValueError("guest pin check failed")
    pins = {}
    for line, name in zip(lines[:-1], FILES):
        digest, separator, path = line.partition("  ")
        if (not separator or path != directory + "/" + name or not re.fullmatch("[0-9a-f]{64}", digest)
                or digest != broker.file_hash(Path(__file__).with_name(name))):
            raise ValueError("guest script changed")
        pins[name] = digest
    digest, separator, path = lines[-1].partition("  ")
    if not separator or path != executable or not re.fullmatch("[0-9a-f]{64}", digest):
        raise ValueError("guest executable pin check failed")
    pins["codex_executable"] = digest
    return pins


def verify_tool_features(ssh, directory):
    guest_home = "/" + "/".join(directory.split("/")[1:3])
    command = [*ssh, guest_home + "/.local/bin/codex"]
    for name in DISABLED_FEATURES:
        command.extend(("--disable", name))
    command.extend(("features", "list"))
    result = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                            stderr=subprocess.DEVNULL, timeout=15, check=True)
    status = {}
    for line in result.stdout.decode("utf-8").splitlines():
        parts = line.split()
        if len(parts) >= 2 and parts[0] in DISABLED_FEATURES:
            if parts[0] in status:
                raise ToolRestrictionError("guest returned duplicate feature states")
            status[parts[0]] = parts[-1]
    # unified_exec is forced true by this CLI even with its disable switch;
    # the separate initial/resume tool-schema probe must independently show
    # that the combined configuration advertises no native tools.
    if (set(status) != set(DISABLED_FEATURES)
            or any(value != "false" for name, value in status.items() if name != "unified_exec")
            or status["unified_exec"] not in ("true", "false")):
        raise ToolRestrictionError("held-out collection blocked: guest CLI does not report all requested tool restrictions disabled")
    return status


def verify_tool_schemas(ssh, directory):
    guest_home = "/" + "/".join(directory.split("/")[1:3])
    result = subprocess.run([*ssh, "/usr/bin/python3", "-B", directory + "/codex_tool_inventory_probe.py",
                             guest_home + "/.local/bin/codex", directory],
                            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                            timeout=75, check=True)
    evidence = broker.decode(result.stdout)
    expected = dict(scope="fake_provider_initial_and_resume", initial_tools=[], resumed_tools=[])
    if evidence != expected:
        raise ToolRestrictionError("held-out collection blocked: model-visible tool schema is not empty")
    return evidence


def collect_one(root, key, packet, cli, log_digest, ssh, remote, existing_threads):
    state = root / "codex-v3-batch"
    filename = key + ".json"
    projected = state / "inputs" / filename
    target = state / "staging" / key / filename
    if projected.read_bytes() != broker.encode(packet) + b"\n":
        raise ValueError("packet changed")
    session = secrets.token_hex(16)
    durable(state / "attempts" / filename, dict(packet_sha256=broker.digest(packet), model_session=session))
    command = ["/usr/bin/python3", "-I", "-B", isolation.__file__, str(cli), str(projected), str(target),
               "--model-session", session, "--isolation-log-sha256", log_digest]
    guest_cmd = [*ssh, "bash", remote + "/codex_guest_launch_v3.sh"]
    end = time.monotonic() + broker.LIMITS["seconds"]
    isolated = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                env={}, bufsize=0, start_new_session=True)
    error, guest_status, thread_id = None, None, None
    observed = dict(input_tokens=0, output_tokens=0)
    try:
        guest = subprocess.Popen(guest_cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                 stderr=subprocess.DEVNULL, bufsize=0, start_new_session=True)
        try:
            for index in range(broker.LIMITS["turns"]):
                line = transport.read_line(isolated.stdout, end)
                if not line:
                    break
                feedback = broker.decode(line)
                if type(feedback) is not dict or (index == 0 and feedback != broker.prompt(packet)):
                    raise ValueError("invalid broker feedback")
                transport.write_line(guest.stdin, broker.encode(feedback) + b"\n", end, transport.LINE_LIMIT)
                reply = broker.decode(transport.read_line(guest.stdout, end))
                if (type(reply) is not dict or reply.keys() != {"thread", "action", *observed}
                        or type(reply["thread"]) is not str or not reply["thread"]
                        or (thread_id is not None and reply["thread"] != thread_id)):
                    raise ValueError("invalid guest envelope")
                if thread_id is None:
                    thread_id = reply["thread"]
                    if thread_id in existing_threads:
                        raise ValueError("reused Codex thread")
                    existing_threads.add(thread_id)
                action = reply["action"]
                if (type(action) is not dict or action.keys() != {"tool", "value"}
                        or any(type(value) is not str for value in action.values())
                        or any(type(reply[k]) is not int or reply[k] <= 0 for k in observed)):
                    raise ValueError("invalid model action or usage")
                for k in observed:
                    observed[k] += reply[k]
                # There is no cumulative input or output token threshold.
                envelope = {k: reply[k] for k in ("action", *observed)}
                transport.write_line(isolated.stdin, broker.encode(envelope) + b"\n", end, 32768)
                if action["tool"] in ("finish", "decide"):
                    break
            else:
                transport.read_line(isolated.stdout, end)
        except (OSError, ValueError, TypeError, KeyError, TimeoutError) as exc:
            error = str(exc) if isinstance(exc, (ValueError, TimeoutError)) else type(exc).__name__
        finally:
            guest_status = transport.close_process(guest)
    except OSError as exc:
        error = type(exc).__name__
    finally:
        broker_status = transport.close_process(isolated)
    receipt = None
    try:
        receipt = broker.load(target, 2 << 20)
        if (receipt["packet_sha256"] != broker.digest(packet) or receipt["protocol"] != broker.VERSION
                or receipt["model_session"] != session or receipt["isolation_log_sha256"] != log_digest):
            raise ValueError("invalid receipt")
    except (OSError, ValueError, KeyError, TypeError):
        error = error or "missing or invalid receipt"
        receipt = None
    if receipt is not None:
        durable(state / "receipts" / filename, receipt)
    status = receipt["stop"] if receipt else "error"
    if guest_status != 0 or (status == "finished" and broker_status != 0):
        error = error or "guest or broker process failed"
    outcome = dict(stop=status, failure=error, thread=thread_id, observed_usage=observed,
                   receipt_sha256=broker.file_hash(state / "receipts" / filename) if receipt else None)
    durable(state / "outcomes" / filename, outcome)
    if error or status not in COMPLETED:
        raise ValueError("infrastructure halt; preserve this attempt")


def run(root, builds, digest, guest, remote, resume, public_one=False, local_replacements=0):
    raise ToolRestrictionError("Historical live collection disabled: native-tool isolation was not established")
    isolation.checked_path(root, staging=True)
    for cli in builds.values():
        isolation.checked_path(cli)
        isolation.checked_path(cli.with_name("geox-worker"))
    if (not 0 <= local_replacements <= 30
            or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]*@[A-Za-z0-9][A-Za-z0-9_.-]*", guest)
            or not re.fullmatch(r"/home/[A-Za-z0-9_.-]+/\.geox-codex-public-[a-f0-9]{16}", remote)):
        raise ValueError("invalid guest address")
    ssh = ["/usr/bin/ssh", "-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=5", "-o", "ForwardAgent=no",
           "-o", "ClearAllForwardings=yes", "-o", "StrictHostKeyChecking=yes", guest]
    with (root / "trial.json").open("rb") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        run = trial.verified(root, builds, digest)
        expected_kind = "development" if public_one else "held_out"
        if run["kind"] != expected_kind or len(run["schedule"]) != COUNT:
            raise ValueError("unexpected trial kind or session count")
        if any(os.path.lexists(root / name) for name in ("frozen", "receipts.json")):
            raise ValueError("trial already frozen")
        pins = guest_pins(ssh, remote)
        # Feature flags are evidence, not a complete tool-inventory proof. A
        # reported enabled feature is a definite reason not to send a private
        # packet; public development can continue to investigate the client.
        if not public_one:
            feature_status = verify_tool_features(ssh, remote)
            tool_schemas = verify_tool_schemas(ssh, remote)
        else:
            feature_status, tool_schemas = None, None
        state = root / "codex-v3-batch"
        log = dict(trial_sha256=digest, guest_scripts=pins,
                   controller_sha256=broker.file_hash(Path(__file__)),
                   launcher_sha256=broker.file_hash(Path(isolation.__file__)),
                   transport_sha256=broker.file_hash(Path(transport.__file__)),
                   guest_network="namespace_with_restricted_proxy", guest_home_hidden=True,
                   model_requested="gpt-6.3-astra", effort="high", model_snapshot_verified=False,
                   effective_tool_inventory_verified=False, feature_status=feature_status,
                   fake_provider_tool_schemas=tool_schemas,
                   locally_generated_replacement_tasks=local_replacements,
                   replacement_generator_sha256=(broker.file_hash(Path(__file__).with_name("replace_exposed_cases.py"))
                                                 if local_replacements else None),
                   note="fake-provider and public behavior checks only; proxy shares service IPs; trusted guest and DNS")
        if not resume:
            state.mkdir(mode=0o700)
            for name in ("inputs", "attempts", "outcomes", "staging", "receipts"):
                (state / name).mkdir(mode=0o700)
            for key in run["schedule"]:
                broker.frozen(state / "inputs" / (key + ".json"), trial.packet(run, key))
            durable(state / "review.json", log)
        elif broker.load(state / "review.json") != log:
            raise ValueError("review evidence or scripts changed")
        log_digest = broker.file_hash(state / "review.json")
        threads = set()
        keys = list(run["schedule"])
        count = len(list((state / "attempts").iterdir()))
        prefix = keys[:count]
        if count > COUNT:
            raise ValueError("invalid attempt count")
        expected = {key + ".json" for key in prefix}
        for name in ("attempts", "outcomes", "receipts"):
            if {p.name for p in (state / name).iterdir()} != expected:
                raise ValueError("unresolved attempt; manual review required")
        if {p.name for p in (state / "staging").iterdir()} != set(prefix):
            raise ValueError("invalid staging prefix")
        if {p.name for p in (state / "inputs").iterdir()} != {key + ".json" for key in keys}:
            raise ValueError("input packets changed")
        for key in prefix:
            outcome = broker.load(state / "outcomes" / (key + ".json"))
            packet = trial.packet(run, key)
            marker = broker.load(state / "attempts" / (key + ".json"))
            if marker["packet_sha256"] != broker.digest(packet):
                raise ValueError("prior packet changed")
            if outcome["thread"]:
                if outcome["thread"] in threads:
                    raise ValueError("duplicate prior thread")
                threads.add(outcome["thread"])
            receipt_path = state / "receipts" / (key + ".json")
            if not outcome["receipt_sha256"] or broker.file_hash(receipt_path) != outcome["receipt_sha256"]:
                raise ValueError("prior receipt changed")
            receipt = broker.load(receipt_path, 2 << 20)
            if (receipt["packet_sha256"] != broker.digest(packet) or receipt["model_session"] != marker["model_session"]
                    or receipt["isolation_log_sha256"] != log_digest or receipt["stop"] != outcome["stop"]):
                raise ValueError("prior evidence mismatch")
        remaining = keys[count:count + 1] if public_one else keys[count:]
        for index, key in enumerate(remaining, count + 1):
            if guest_pins(ssh, remote) != pins:
                raise ValueError("guest script changed")
            arm = run["schedule"][key][2]
            collect_one(root, key, trial.packet(run, key), builds[arm], log_digest, ssh, remote, threads)
            print(f"Completed {index}/{COUNT} recorded sessions.", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("root", type=Path)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--trial-sha256", required=True)
    parser.add_argument("--guest", required=True)
    parser.add_argument("--guest-directory", required=True)
    parser.add_argument("--resume", action="store_true")
    parser.add_argument("--public-one", action="store_true", help="one development session only")
    parser.add_argument("--local-replacements", type=int, default=0,
                        help="number of locally generated replacement tasks in the trial")
    args = parser.parse_args()
    os.umask(0o077)
    if (sys.platform != "linux" or os.geteuid() == 0 or sys.executable != "/usr/bin/python3"
            or not sys.flags.isolated or not sys.dont_write_bytecode):
        raise SystemExit("run as non-root with /usr/bin/python3 -I -B")
    try:
        run(args.root.absolute(), {"baseline": args.baseline.resolve(), "candidate": args.candidate.resolve()},
            args.trial_sha256, args.guest, args.guest_directory, args.resume, args.public_one,
            args.local_replacements)
    except ToolRestrictionError as exc:
        raise SystemExit(str(exc)) from None
    except (OSError, ValueError, KeyError, TypeError, RuntimeError, subprocess.SubprocessError):
        raise SystemExit("collection halted; preserve private trial and review the attempt") from None


if __name__ == "__main__":
    main()
