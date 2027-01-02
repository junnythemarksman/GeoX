"""Connect one public GeoX task to a confined Codex guest; not a held-out adapter."""
import argparse
import json
import os
from pathlib import Path
import re
import secrets
import select
import signal
import subprocess
import sys
import time

if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import corpus
import isolate_broker
import tool_capture as broker
import tool_cases
import tool_trial
from codex_public_pilot import TASKS

TURNS = 10
INPUT_LIMIT = 500000  # Checked after each response; last call can exceed it.
OUTPUT_LIMIT = 16000
DEADLINE = 600
LINE_LIMIT = 1024 * 1024
PLACEHOLDER = "0" * 64  # Not an isolation attestation; public development only.
ORIGINAL_LIMITS = b'LIMITS = dict(turns=24, input_tokens=100000, output_tokens=16000, seconds=600, repairs=2)'
PUBLIC_LIMITS = dict(turns=TURNS, input_tokens=INPUT_LIMIT, output_tokens=OUTPUT_LIMIT, seconds=DEADLINE, repairs=2)
PUBLIC_TASKS = {**TASKS, "deny": 26, "authorization": 27}


def public_broker(output):
    """Derive a public-only broker; leave the pinned benchmark broker unchanged."""
    original = Path(broker.__file__).read_bytes()
    if original.count(ORIGINAL_LIMITS) != 1:
        raise ValueError("benchmark broker limit declaration changed")
    replacement = ("LIMITS = " + repr(PUBLIC_LIMITS)).encode()
    path = output / "public_tool_capture.py"
    with path.open("xb") as stream:
        stream.write(original.replace(ORIGINAL_LIMITS, replacement))
    path.chmod(0o400)
    return path


def read_line(stream, deadline):
    data = bytearray()
    while len(data) <= LINE_LIMIT:
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([stream], [], [], remaining)[0]:
            raise TimeoutError("transport timeout")
        b = os.read(stream.fileno(), 1)
        if not b:
            if data:
                raise ValueError("truncated transport line")
            return b""
        data += b
        if len(data) > LINE_LIMIT:
            raise ValueError("oversized transport line")
        if b == b"\n":
            return bytes(data)
    raise ValueError("oversized transport line")


def write_line(stream, data, deadline, limit):
    if len(data) > limit:
        raise ValueError("oversized outbound line")
    fd = stream.fileno()
    os.set_blocking(fd, False)
    pending = memoryview(data)
    while pending:
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([], [fd], [], remaining)[1]:
            raise TimeoutError("transport write timeout")
        try:
            count = os.write(fd, pending)
        except BlockingIOError:
            continue
        if count <= 0:
            raise BrokenPipeError
        pending = pending[count:]


def close_process(child):
    if child.stdin:
        try:
            child.stdin.close()
        except OSError:
            pass
    try:
        child.wait(timeout=5)
    except subprocess.TimeoutExpired:
        os.killpg(child.pid, signal.SIGKILL)
        child.wait(timeout=5)
    return child.returncode


def verify_guest_files(guest_cmd, remote_dir):
    names = ("codex_guest_launch.sh", "codex_guest_worker.py", "codex_guest_proxy.py")
    command = [*guest_cmd, "sha256sum", "--", *(remote_dir + "/" + n for n in names)]
    result = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                            stderr=subprocess.DEVNULL, timeout=15, check=True)
    lines = result.stdout.decode("ascii").splitlines()
    if len(lines) != len(names):
        raise ValueError("unexpected guest file checksums")
    pins = {}
    for line, name in zip(lines, names):
        digest, separator, path = line.partition("  ")
        if (not separator or path != remote_dir + "/" + name or not re.fullmatch("[0-9a-f]{64}", digest)
                or digest != broker.file_hash(Path(__file__).with_name(name))):
            raise ValueError("guest script differs from reviewed local file")
        pins[name] = digest
    return pins


def run(cli, output, guest, remote_dir, task_name):
    raise ValueError("Historical live collection disabled: native-tool isolation was not established")
    if (not cli.is_absolute() or not cli.is_file() or not cli.with_name("geox-worker").is_file()
            or not output.is_absolute() or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]*@[A-Za-z0-9][A-Za-z0-9_.-]*", guest)
            or not re.fullmatch(r"/home/[A-Za-z0-9_.-]+/\.geox-codex-public-[a-f0-9]{16}", remote_dir)):
        raise ValueError("invalid public pilot arguments")
    output.mkdir(mode=0o700)
    staging = output / "staging"
    staging.mkdir(mode=0o700)
    public_bridge = public_broker(output)
    task = tool_cases.development()[PUBLIC_TASKS[task_name]]
    key, session = secrets.token_hex(16), secrets.token_hex(16)
    packet = dict(protocol=broker.VERSION, session=key,
                  model={"model": "gpt-6.3-astra", "reasoning": "high"},
                  cli=broker.file_hash(cli), broker=broker.file_hash(public_bridge),
                  task=dict(prompt=task["prompt"]))
    if "decision" in task:
        packet["task"]["labels"] = list(tool_cases.LABELS)
    else:
        packet["task"].update({k: task[k] for k in ("dataset", "schema", "zones")})
        packet["manifest"] = corpus.manifest(task)
    packet_file = output / (key + ".json")
    broker.frozen(packet_file, packet)
    receipt = staging / key / (key + ".json")
    # Use the existing mount policy and checks with the derived public-only
    # bridge. No changes are made to the frozen held-out broker.
    old_bridge = isolate_broker.BRIDGE
    isolate_broker.BRIDGE = public_bridge
    try:
        broker_cmd = isolate_broker.command(cli, packet_file, receipt, session, PLACEHOLDER)
    finally:
        isolate_broker.BRIDGE = old_bridge
    ssh_cmd = ["/usr/bin/ssh", "-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=5",
               "-o", "ForwardAgent=no", "-o", "ClearAllForwardings=yes",
               "-o", "StrictHostKeyChecking=yes", guest]
    guest_pins = verify_guest_files(ssh_cmd, remote_dir)
    guest_cmd = [*ssh_cmd, "bash", remote_dir + "/codex_guest_launch.sh"]
    deadline = time.monotonic() + DEADLINE
    threads, totals, failure = [], dict(input_tokens=0, output_tokens=0), None
    isolated = subprocess.Popen(broker_cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                env={}, bufsize=0, start_new_session=True)
    guest_status = None
    try:
        guest_proc = subprocess.Popen(guest_cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                      stderr=subprocess.DEVNULL, bufsize=0, start_new_session=True)
        try:
            for index in range(TURNS):
                line = read_line(isolated.stdout, deadline)
                if not line:
                    break
                feedback = broker.decode(line)
                expected_prompt = broker.prompt(packet)
                expected_prompt["limits"] = PUBLIC_LIMITS
                if type(feedback) is not dict or (index == 0 and feedback != expected_prompt):
                    raise ValueError("invalid broker feedback")
                write_line(guest_proc.stdin, broker.encode(feedback) + b"\n", deadline, LINE_LIMIT)
                reply = broker.decode(read_line(guest_proc.stdout, deadline))
                if (type(reply) is not dict or reply.keys() != {"thread", "action", *totals}
                        or type(reply["thread"]) is not str or not reply["thread"]
                        or (threads and reply["thread"] != threads[0])):
                    raise ValueError("invalid guest response")
                action = reply["action"]
                if (type(action) is not dict or action.keys() != {"tool", "value"}
                        or any(type(value) is not str for value in action.values())):
                    raise ValueError("invalid action")
                if any(type(reply[k]) is not int or reply[k] <= 0 for k in totals):
                    raise ValueError("invalid usage")
                threads.append(reply["thread"])
                for k in totals:
                    totals[k] += reply[k]
                if totals["input_tokens"] > INPUT_LIMIT or totals["output_tokens"] > OUTPUT_LIMIT:
                    raise ValueError("public pilot token budget exceeded")
                write_line(isolated.stdin, broker.encode({k: reply[k] for k in ("action", *totals)}) + b"\n",
                           deadline, 32768)
                if action["tool"] in ("finish", "decide"):
                    break
            else:
                # Drain the last broker response before closing the pipe so a
                # large feedback message cannot block receipt creation.
                if read_line(isolated.stdout, deadline):
                    failure = "public pilot turn limit reached"
        except (OSError, ValueError, KeyError, TypeError, TimeoutError) as exc:
            failure = str(exc) if isinstance(exc, (ValueError, TimeoutError)) else type(exc).__name__
        finally:
            guest_status = close_process(guest_proc)
    except OSError as exc:
        failure = failure or type(exc).__name__
    finally:
        broker_status = close_process(isolated)
    trace, result = None, None
    if receipt.is_file():
        try:
            trace = broker.load(receipt)
            if (type(trace) is not dict or trace.get("packet_sha256") != broker.digest(packet)
                    or trace.get("model_session") != session
                    or trace.get("isolation_log_sha256") != PLACEHOLDER
                    or type(trace.get("stop")) is not str):
                raise ValueError("invalid receipt")
            result = tool_trial.grade_session(cli, task, 0, trace)
        except (OSError, ValueError, KeyError, TypeError, RecursionError):
            trace, result = None, None
            failure = failure or "invalid or incomplete broker receipt"
    if failure is None and (guest_status != 0 or broker_status != 0 or trace is None):
        failure = "guest, broker, or receipt did not complete successfully"
    report = dict(kind="public_guest_development_only", task=task_name, failure=failure,
                  guest_network="namespace_with_restricted_proxy", isolation_verified=False, model_verified=False,
                  receipt_isolation_digest="public_placeholder_not_attestation", threads=threads,
                  public_broker_sha256=broker.file_hash(public_bridge),
                  guest_script_sha256=guest_pins,
                  observed_usage=totals, limits=dict(turns=TURNS, input_tokens=INPUT_LIMIT,
                                                      output_tokens=OUTPUT_LIMIT, seconds=DEADLINE),
                  trace=trace, result=result)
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
    parser.add_argument("--task", choices=tuple(PUBLIC_TASKS), default="lengths")
    args = parser.parse_args()
    os.umask(0o077)
    if (sys.platform != "linux" or os.geteuid() == 0 or sys.executable != "/usr/bin/python3"
            or not sys.flags.isolated or not sys.dont_write_bytecode):
        raise SystemExit("public guest pilot requires non-root /usr/bin/python3 -I -B on Linux")
    report = run(args.cli, args.output, args.guest, args.guest_directory, args.task)
    result = report["result"]
    print(json.dumps(dict(kind=report["kind"], failure=report["failure"],
                          stop=report["trace"]["stop"] if report["trace"] else "missing",
                          final=result["final"] if result else None,
                          tool_calls=result["tool_calls"] if result else None,
                          turns=len(report["threads"]), usage=report["observed_usage"])))
    if report["failure"] is not None or report["trace"] is None or report["trace"]["stop"] != "finished":
        raise SystemExit(1)


if __name__ == "__main__":
    main()
