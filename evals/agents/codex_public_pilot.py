"""Run one PUBLIC GeoX practice task using signed-in Codex, without an API key.

This exploratory pilot is not a held-out trial. Codex runs on the local host;
read-only sandboxing and disabled tools do not prove that private evaluator
material is inaccessible. Each turn starts a fresh ephemeral Codex thread
with the previous public feedback and actions explicitly replayed. It uses
the account's normal Codex allowance. No API-key transport is used.

The broker may run static checks. After collection, the evaluator may preview
only the chosen public synthetic fixtures. This script never accepts a private
packet or an arbitrary task. Never use it to claim independent isolation.
"""

import argparse
import json
import os
from pathlib import Path
import select
import signal
import subprocess
import sys
import time

if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import corpus
import tool_capture as broker
import tool_cases
import tool_trial

MODEL = "gpt-6.3-astra"
TASKS = {"regions": 0, "strict": 4, "lengths": 8, "blocks": 12, "zones": 16}
LIMITS = dict(turns=6, input_tokens=80000, output_tokens=5000, seconds=600, repairs=2)
MAX_RESPONSE = 1024 * 1024
CALL_SECONDS = 120
ACTION_SCHEMA = {
    "type": "object", "additionalProperties": False, "required": ["tool", "value"],
    "properties": {"tool": {"type": "string"}, "value": {"type": "string"}},
}


class PilotError(ValueError):
    pass


def command(codex, workspace, schema):
    return [str(codex), "exec", "--model", MODEL, "--effort", "high", "--sandbox", "read-only",
            "--disable", "shell_tool", "--disable", "unified_exec", "--disable", "apps",
            "--disable", "computer_use", "--disable", "browser_use", "--disable", "in_app_browser",
            "--no-subagents", "--web-search", "disabled", "--no-read-memories", "--ignore-user-config",
            "--ephemeral", "--skip-git-repo-check", "-C", str(workspace), "--output-schema", str(schema),
            "--json", "-"]


def read_events(proc, deadline):
    data = bytearray()
    fd = proc.stdout.fileno()
    while True:
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([fd], [], [], remaining)[0]:
            raise PilotError("Codex response timed out")
        chunk = os.read(fd, min(65536, MAX_RESPONSE + 1 - len(data)))
        if not chunk:
            break
        data.extend(chunk)
        if len(data) > MAX_RESPONSE:
            raise PilotError("Codex response exceeded the limit")
    if proc.wait(timeout=max(0, deadline - time.monotonic())) != 0:
        raise PilotError("Codex request failed")
    return data.splitlines()


def parse_events(lines):
    threads, finals, usage = [], [], []
    for raw in lines:
        event = broker.decode(raw)
        if type(event) is not dict:
            raise PilotError("invalid Codex event")
        kind = event.get("type")
        if kind == "thread.started":
            threads.append(event.get("thread_id"))
        elif kind == "turn.completed":
            usage.append(event.get("usage"))
        elif kind == "item.completed":
            item = event.get("item")
            if type(item) is not dict:
                raise PilotError("invalid Codex item")
            if item.get("type") == "agent_message" and item.get("phase") in (None, "final_answer"):
                finals.append(item.get("text"))
            elif item.get("type") != "reasoning":
                raise PilotError("unexpected Codex tool or output item")
        elif kind not in ("turn.started",):
            raise PilotError("unexpected Codex event")
    if (len(threads) != 1 or not isinstance(threads[0], str) or not threads[0]
            or len(finals) != 1 or not isinstance(finals[0], str) or len(usage) != 1
            or type(usage[0]) is not dict):
        raise PilotError("incomplete Codex response")
    action = broker.decode(finals[0].encode())
    if (type(action) is not dict or action.keys() != {"tool", "value"}
            or any(type(value) is not str for value in action.values())):
        raise PilotError("invalid Codex action")
    counts = {key: usage[0].get(key) for key in ("input_tokens", "output_tokens")}
    if any(type(value) is not int or value <= 0 for value in counts.values()):
        raise PilotError("missing Codex usage")
    return threads[0], action, counts


def codex_turn(codex, workspace, schema, history, deadline):
    prompt = ("You are participating in a public synthetic GeoX development pilot. "
              "Return only the requested JSON action. Do not use native tools or read files. "
              "The following is the complete public task and previous broker conversation:\n" +
              json.dumps(history, ensure_ascii=False, separators=(",", ":")) + "\n")
    if len(prompt.encode()) > 256 * 1024:
        raise PilotError("public conversation exceeds limit")
    with subprocess.Popen(command(codex, workspace, schema), stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, start_new_session=True) as proc:
        try:
            proc.stdin.write(prompt.encode())
            proc.stdin.close()
            return parse_events(read_events(proc, min(deadline, time.monotonic() + CALL_SECONDS)))
        except BaseException:
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGKILL)
            proc.wait(timeout=5)
            raise


def run(cli, codex, root, task_name):
    raise PilotError("Historical live collection disabled: native-tool isolation was not established")
    if not cli.is_absolute() or not cli.is_file() or not cli.with_name("geox-worker").is_file():
        raise PilotError("expected matching absolute CLI and worker paths")
    if not codex.is_absolute() or not codex.is_file() or not os.access(codex, os.X_OK):
        raise PilotError("expected an absolute Codex executable")
    root.mkdir(mode=0o700)
    workspace = root / "workspace"
    workspace.mkdir(mode=0o700)
    schema = workspace / "action-schema.json"
    schema.write_text(json.dumps(ACTION_SCHEMA), encoding="utf-8")
    task = tool_cases.development()[TASKS[task_name]]
    packet = dict(protocol=broker.VERSION, cli=broker.file_hash(cli),
                  broker=broker.file_hash(Path(broker.__file__)),
                  task={key: task[key] for key in ("prompt", "dataset", "schema", "zones")},
                  manifest=corpus.manifest(task))
    old_limits = broker.LIMITS
    broker.LIMITS = LIMITS
    history, threads, failures = [], [], []
    deadline = time.monotonic() + LIMITS["seconds"]

    def exchange(feedback):
        history.append(dict(feedback=feedback))
        try:
            thread, action, usage = codex_turn(codex, workspace, schema, history, deadline)
        except (PilotError, OSError, subprocess.SubprocessError) as exc:
            failures.append(str(exc) if isinstance(exc, PilotError) else type(exc).__name__)
            raise
        if thread in threads:
            raise PilotError("Codex thread was reused")
        threads.append(thread)
        history.append(dict(action=action))
        return dict(action=action, **usage)

    try:
        trace = broker.session(cli, packet, exchange)
    finally:
        broker.LIMITS = old_limits
    # Grade only the public synthetic fixtures; no feedback returns to Codex.
    result = tool_trial.grade_session(cli, task, 0, trace)
    report = dict(kind="public_development_only", model_requested=MODEL,
                  model_verified=False, isolation="not_verified", task=task_name,
                  cli_sha256=broker.file_hash(cli), worker_sha256=broker.file_hash(cli.with_name("geox-worker")),
                  tool_capture_sha256=broker.file_hash(Path(broker.__file__)),
                  codex_threads=threads, pilot_errors=failures, limits=LIMITS, trace=trace, result=result)
    with (root / "report.json").open("x", encoding="utf-8") as stream:
        json.dump(report, stream, indent=2)
        stream.write("\n")
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--public-development", action="store_true", required=True)
    parser.add_argument("--cli", type=Path, required=True)
    parser.add_argument("--codex", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--task", choices=tuple(TASKS), default="lengths")
    args = parser.parse_args()
    os.umask(0o077)
    try:
        result = run(args.cli, args.codex, args.output, args.task)
    except (OSError, ValueError, KeyError, TypeError, RuntimeError, subprocess.SubprocessError) as exc:
        raise SystemExit(f"Public pilot failed: {type(exc).__name__}") from None
    print(json.dumps(dict(kind=result["kind"], task=result["task"], stop=result["trace"]["stop"],
                          attempts=len(result["trace"]["answers"]),
                          first_correct=result["result"]["first"], final_correct=result["result"]["final"],
                          tool_calls=result["result"]["tool_calls"],
                          input_tokens=result["trace"]["input_tokens"],
                          output_tokens=result["trace"]["output_tokens"])))


if __name__ == "__main__":
    main()
