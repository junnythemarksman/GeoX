"""Compare persistent and explicit-replay Codex transports on one PUBLIC task.

This is a development experiment, not a held-out or independent comparison.
Both modes use the same v4 broker and synthetic task. Replay starts a fresh
thread per turn and sends all prior public broker feedback and actions, but
does not retain private model reasoning or other hidden provider context.
"""
import argparse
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
import corpus
import isolate_broker_v4 as isolation
import tool_capture_v4 as broker
import tool_cases
import tool_trial_v4 as trial
from codex_public_pilot import TASKS

PLACEHOLDER = "0" * 64  # Public development only; not an isolation attestation.
MODES = {"persistent": ("codex_guest_launch_v3.sh", "codex_guest_worker_v3.py"),
         "replay": ("codex_guest_launch_v4.sh", "codex_guest_worker_v4.py")}


def pins(ssh, directory, mode):
    names = (*MODES[mode], "codex_guest_proxy.py")
    home = "/" + "/".join(directory.split("/")[1:3])
    paths = [*(directory + "/" + name for name in names), home + "/.local/bin/codex"]
    result = subprocess.run([*ssh, "sha256sum", "--", *paths], stdin=subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=15, check=True)
    lines = result.stdout.decode("ascii").splitlines()
    if len(lines) != len(paths):
        raise ValueError("guest pin check failed")
    output = {}
    for index, (line, path) in enumerate(zip(lines, paths)):
        digest, separator, actual = line.partition("  ")
        if not separator or actual != path or not re.fullmatch("[0-9a-f]{64}", digest):
            raise ValueError("invalid guest hash")
        if index < len(names) and digest != broker.file_hash(Path(__file__).with_name(names[index])):
            raise ValueError("guest script differs from local source")
        output[names[index] if index < len(names) else "codex_executable"] = digest
    return output


def run(cli, output, guest, directory, task_name, mode):
    raise ValueError("Historical live collection disabled: native-tool isolation was not established")
    if (not cli.is_absolute() or not cli.is_file() or not cli.with_name("geox-worker").is_file()
            or not output.is_absolute() or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]*@[A-Za-z0-9][A-Za-z0-9_.-]*", guest)
            or not re.fullmatch(r"/home/[A-Za-z0-9_.-]+/\.geox-codex-public-[a-f0-9]{16}", directory)):
        raise ValueError("invalid public experiment arguments")
    output.mkdir(mode=0o700)
    staging = output / "staging"
    staging.mkdir(mode=0o700)
    task = tool_cases.development()[TASKS[task_name]]
    key, model_session = secrets.token_hex(16), secrets.token_hex(16)
    packet = dict(protocol=broker.VERSION, session=key,
                  model={"model": "gpt-6.3-astra", "reasoning": "high"},
                  cli=broker.file_hash(cli), broker=broker.file_hash(Path(broker.__file__)),
                  task={name: task[name] for name in ("prompt", "dataset", "schema", "zones")},
                  manifest=corpus.manifest(task))
    packet_path = output / (key + ".json")
    broker.frozen(packet_path, packet)
    receipt = staging / key / (key + ".json")
    ssh = ["/usr/bin/ssh", "-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=5", "-o", "ForwardAgent=no",
           "-o", "ClearAllForwardings=yes", "-o", "StrictHostKeyChecking=yes", guest]
    guest_pins = pins(ssh, directory, mode)
    broker_cmd = ["/usr/bin/python3", "-I", "-B", str(Path(isolation.__file__).resolve()), str(cli),
                  str(packet_path), str(receipt), "--model-session", model_session,
                  "--isolation-log-sha256", PLACEHOLDER]
    guest_cmd = [*ssh, "bash", directory + "/" + MODES[mode][0]]
    deadline = time.monotonic() + broker.LIMITS["seconds"]
    threads, failure, guest_status = [], None, None
    usage = dict(input_tokens=0, output_tokens=0)
    isolated = subprocess.Popen(broker_cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                stderr=subprocess.DEVNULL, env={}, bufsize=0, start_new_session=True)
    try:
        guest_proc = subprocess.Popen(guest_cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                      stderr=subprocess.DEVNULL, bufsize=0, start_new_session=True)
        try:
            for index in range(broker.LIMITS["turns"]):
                line = transport.read_line(isolated.stdout, deadline)
                if not line:
                    break
                feedback = broker.decode(line)
                if type(feedback) is not dict or (index == 0 and feedback != broker.prompt(packet)):
                    raise ValueError("invalid broker feedback")
                transport.write_line(guest_proc.stdin, broker.encode(feedback) + b"\n", deadline, transport.LINE_LIMIT)
                response = broker.decode(transport.read_line(guest_proc.stdout, deadline))
                if (type(response) is not dict or response.keys() != {"thread", "action", *usage}
                        or type(response["thread"]) is not str or not response["thread"]):
                    raise ValueError("invalid guest response")
                thread = response["thread"]
                if threads and ((mode == "persistent" and thread != threads[0])
                                or (mode == "replay" and thread in threads)):
                    raise ValueError("unexpected thread identity")
                action = response["action"]
                if (type(action) is not dict or action.keys() != {"tool", "value"}
                        or any(type(v) is not str for v in action.values())
                        or any(type(response[k]) is not int or response[k] <= 0 for k in usage)):
                    raise ValueError("invalid action or usage")
                threads.append(thread)
                for name in usage:
                    usage[name] += response[name]
                turn = {name: response[name] for name in ("action", *usage)}
                transport.write_line(isolated.stdin, broker.encode(turn) + b"\n", deadline, 32768)
                if action["tool"] in ("finish", "decide"):
                    break
            else:
                if transport.read_line(isolated.stdout, deadline):
                    failure = "turn limit reached"
        except (OSError, ValueError, TypeError, KeyError, TimeoutError) as exc:
            failure = str(exc) if isinstance(exc, (ValueError, TimeoutError)) else type(exc).__name__
        finally:
            guest_status = transport.close_process(guest_proc)
    except OSError as exc:
        failure = failure or type(exc).__name__
    finally:
        broker_status = transport.close_process(isolated)
    saved, result = None, None
    try:
        saved = broker.load(receipt, 2 << 20)
        if (saved["protocol"] != broker.VERSION or saved["packet_sha256"] != broker.digest(packet)
                or saved["model_session"] != model_session or saved["isolation_log_sha256"] != PLACEHOLDER):
            raise ValueError("invalid public receipt")
        result = trial.grade_session(cli, task, 0, saved)
    except (OSError, ValueError, KeyError, TypeError, RecursionError):
        saved, result = None, None
        failure = failure or "missing or invalid receipt"
    if failure is None and (guest_status != 0 or broker_status != 0):
        failure = "guest or broker did not complete successfully"
    report = dict(kind="public_transport_development", mode=mode, task=task_name,
                  isolation_verified=False, model_verified=False, guest_pins=guest_pins,
                  cli_sha256=broker.file_hash(cli), broker_sha256=broker.file_hash(Path(broker.__file__)),
                  worker_sha256=broker.file_hash(cli.with_name("geox-worker")), threads=threads,
                  observed_usage=usage, failure=failure, trace=saved, result=result)
    with (output / "report.json").open("x", encoding="utf-8") as stream:
        json.dump(report, stream, indent=2)
        stream.write("\n")
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--public-development", action="store_true", required=True)
    parser.add_argument("--cli", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--guest", required=True)
    parser.add_argument("--guest-directory", required=True)
    parser.add_argument("--task", choices=tuple(TASKS), default="lengths")
    parser.add_argument("--mode", choices=tuple(MODES), required=True)
    args = parser.parse_args()
    os.umask(0o077)
    if (sys.platform != "linux" or os.geteuid() == 0 or sys.executable != "/usr/bin/python3"
            or not sys.flags.isolated or not sys.dont_write_bytecode):
        raise SystemExit("run as non-root with /usr/bin/python3 -I -B")
    try:
        report = run(args.cli, args.output, args.guest, args.guest_directory, args.task, args.mode)
    except (OSError, ValueError, KeyError, TypeError, RuntimeError, subprocess.SubprocessError):
        raise SystemExit("public transport experiment failed; preserve evidence") from None
    result = report["result"]
    print(json.dumps(dict(kind=report["kind"], mode=report["mode"], failure=report["failure"],
                          stop=report["trace"]["stop"] if report["trace"] else "missing",
                          first=result["first"] if result else None, final=result["final"] if result else None,
                          tool_calls=result["tool_calls"] if result else None,
                          turns=len(report["threads"]), usage=report["observed_usage"])))
    if report["failure"] is not None or report["trace"] is None or report["trace"]["stop"] != "finished":
        raise SystemExit(1)


if __name__ == "__main__":
    main()
