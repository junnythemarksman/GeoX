r"""Optional paid OpenAI Responses API adapter for ONE GeoX tool protocol session.

Run on the trusted adapter host, after independent isolation and snapshot review.
Set OPENAI_API_KEY privately for this process only. API billing is separate from
ChatGPT. Both token counting and generation send this session's broker feedback
and earlier actions to OpenAI. Reconcile usage with the private audit, since the
broker receipt excludes rejected generations that may still incur charges.
The service model ID check cannot pin an immutable snapshot or prove isolation.

    python3 -I -B astra_adapter.py --audit /private/audit/KEY.jsonl \
      --isolation-log-sha256 DIGEST -- /absolute/isolated-launcher ... \
      python3 -I -B tool_capture.py CLI KEY.json RECEIPT

Supply a trusted launcher and broker command after --. The adapter appends the
session and isolation flags. The launcher must enforce filesystem, process and
network separation, including denying access to adapter memory and /proc.
Keep the private audit outside receipts. Never rerun a failed session. A failed
exchange closes stdin so the broker can preserve an inconclusive receipt.
"""

import argparse
import http.client
import io
import os
import secrets
import signal
import subprocess
import sys
import time
from pathlib import Path

if __name__ == "__main__":
    # Allow the trusted sibling import in Python isolated mode.
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import tool_capture as broker

MODEL = "gpt-6.3-astra"
EFFORT = "high"
ENDPOINT = "/v1/responses"
MIN_OUTPUT_TOKENS = 16  # Responses API minimum for max_output_tokens.
MAX_BYTES = 4 << 20
FORMAT = dict(type="json_schema", name="action", strict=True, schema=dict(
    type="object", additionalProperties=False, required=["tool", "value"],
    properties={k: {"type": "string"} for k in ("tool", "value")}))


class Rejected(Exception):
    """Static reasons only. Do not include provider errors, secrets or payloads."""


def post(key, path, body, deadline):
    remaining = deadline - time.monotonic()
    if remaining <= 0:
        raise TimeoutError
    # Fixed TLS origin. No SDK retries, redirects, proxies or ambient credentials.
    conn = http.client.HTTPSConnection("api.openai.com", timeout=remaining)
    try:
        conn.request("POST", path, broker.encode(body),
                     {"Authorization": "Bearer " + key, "Content-Type": "application/json"})
        reply = conn.getresponse()
        if reply.status != 200:
            raise Rejected(f"HTTP {reply.status}")
        raw = reply.read(MAX_BYTES + 1)
        if len(raw) > MAX_BYTES:
            raise Rejected("oversized API response")
        value = broker.decode(raw)
        if type(value) is not dict:
            raise Rejected("invalid API response")
        return value
    finally:
        conn.close()


def action_text(reply):
    if (reply.get("object") != "response" or reply.get("status") != "completed"
            or reply.get("error") is not None or reply.get("incomplete_details") is not None
            or reply.get("model") != MODEL or reply["reasoning"]["effort"] != EFFORT
            or reply.get("tools") != [] or reply.get("tool_choice") != "none"
            or reply.get("store") is not False):
        raise Rejected("unverified generation settings or incomplete response")
    output = reply["output"]
    if (type(output) is not list or not output
            or any(item["type"] != "reasoning" for item in output[:-1])):
        raise Rejected("unexpected output items")
    message = output[-1]
    if (message["type"] != "message" or message["role"] != "assistant"
            or message["status"] != "completed" or len(message["content"]) != 1
            or message["content"][0]["type"] != "output_text"):
        raise Rejected("expected one assistant message")
    text = message["content"][0]["text"]
    if type(text) is not str:
        raise Rejected("expected action text")
    action = broker.decode(text.encode())
    if (type(action) is not dict or action.keys() != {"tool", "value"}
            or any(type(s) is not str for s in action.values())):
        raise Rejected("invalid action")
    # The broker, not this parser, decides which actions are allowed.
    return text, action


def record(audit, **fields):
    audit.write(broker.encode(fields) + b"\n")
    audit.flush()


def exchange(reader, writer, key, audit, deadline):
    history, ids = [], set()
    terminal = False
    inputs, outputs = broker.LIMITS["input_tokens"], broker.LIMITS["output_tokens"]
    for turn in range(1, broker.LIMITS["turns"] + 2):
        line = reader.readline(MAX_BYTES + 1)
        if not line:
            if not history:
                raise Rejected("no broker prompt")
            return
        if turn > broker.LIMITS["turns"] or len(line) > MAX_BYTES or not line.endswith(b"\n"):
            raise Rejected("broker turn or line limit")
        if terminal:
            raise Rejected("unexpected feedback after terminal action")
        feedback = broker.decode(line)
        if type(feedback) is not dict:
            raise Rejected("unexpected broker feedback")
        if turn == 1:
            task = feedback.get("task")
            if (type(task) is not dict or task.keys() not in (
                    {"prompt", "labels"}, {"prompt", "dataset", "schema", "zones"})
                    or feedback != broker.prompt({"task": task})):
                raise Rejected("unexpected broker prompt")
            terminal = "labels" in task  # Decisions allow exactly one action.
        if not inputs or outputs < MIN_OUTPUT_TOKENS:
            raise Rejected("exhausted token budget")
        history.append(dict(role="user", content=broker.encode(feedback).decode()))
        body = dict(model=MODEL, input=history, tools=[], tool_choice="none",
                    reasoning=dict(effort=EFFORT), text=dict(format=FORMAT))
        count = post(key, ENDPOINT + "/input_tokens", body, deadline)
        expected = count.get("input_tokens")
        if (count.get("object") != "response.input_tokens"
                or type(expected) is not int or expected <= 0):
            raise Rejected("invalid token count")
        record(audit, turn=turn, preflight=expected, remaining_output=outputs)
        if expected > inputs:
            raise Rejected("insufficient input budget")
        reply = post(key, ENDPOINT, dict(body, store=False, max_output_tokens=outputs), deadline)
        usage = reply.get("usage")
        if type(usage) is not dict:
            raise Rejected("missing usage")
        used, generated = usage.get("input_tokens"), usage.get("output_tokens")
        total = usage.get("total_tokens")
        if any(type(n) is not int or n <= 0 for n in (used, generated, total)):
            raise Rejected("invalid token usage")
        record(audit, turn=turn, input_tokens=used, output_tokens=generated)
        if used != expected or generated > outputs or used + generated != total:
            raise Rejected("inconsistent token usage")
        response_id = reply.get("id")
        if type(response_id) is not str or not response_id or response_id in ids:
            raise Rejected("missing or repeated response ID")
        ids.add(response_id)
        text, action = action_text(reply)
        terminal = terminal or action["tool"] in {"decide", "finish"}
        envelope = broker.encode(dict(action=action, input_tokens=used, output_tokens=generated))
        if len(envelope) + 1 > 32768:
            raise Rejected("oversized action")
        inputs -= used
        outputs -= generated
        history.append(dict(role="assistant", content=text))
        record(audit, turn=turn, response_sha256=broker.digest(response_id))
        # Unbuffered writes keep cleanup from flushing a stalled pipe after timeout.
        pending = memoryview(envelope + b"\n")
        while pending:
            n = writer.write(pending)
            if not n:
                raise BrokenPipeError
            pending = pending[n:]


def collect(command, digest, audit_path):
    key = os.getenv("OPENAI_API_KEY", "")
    if not key.strip():
        raise Rejected("missing private OPENAI_API_KEY")
    if not command or not Path(command[0]).is_absolute():
        raise Rejected("expected absolute path to trusted isolation launcher")
    session = secrets.token_hex(16)
    broker.validate_adapter(session, digest)
    cmd = [*command, "--model-session", session, "--isolation-log-sha256", digest]
    with audit_path.open("xb") as audit:
        record(audit, model_session=session, isolation_log_sha256=digest,
               model=MODEL, effort=EFFORT, adapter_sha256=broker.file_hash(Path(__file__)))
        previous = signal.signal(signal.SIGALRM, broker.expired)
        try:
            proc = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, bufsize=0,
                                    stderr=subprocess.DEVNULL, env={}, close_fds=True,
                                    start_new_session=True)
            deadline = time.monotonic() + broker.LIMITS["seconds"]
            signal.alarm(broker.LIMITS["seconds"])
            try:
                with io.BufferedReader(proc.stdout) as reader:
                    exchange(reader, proc.stdin, key, audit, deadline)
                if proc.wait() != 0:
                    raise Rejected("incomplete broker session")
            finally:
                signal.alarm(0)
                proc.stdin.close()
                try:
                    proc.wait(timeout=5)  # Allow a failure receipt after EOF.
                except subprocess.TimeoutExpired:
                    os.killpg(proc.pid, signal.SIGKILL)
                    proc.wait(timeout=5)
        except Exception as exc:
            reason = str(exc) if isinstance(exc, Rejected) else type(exc).__name__
            record(audit, failure=reason)
            raise Rejected(reason) from None
        finally:
            signal.signal(signal.SIGALRM, previous)
        record(audit, finished=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--audit", type=Path, required=True)
    parser.add_argument("--isolation-log-sha256", required=True)
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    os.umask(0o077)
    try:
        collect(args.command[1:] if args.command[:1] == ["--"] else args.command,
                args.isolation_log_sha256, args.audit)
    except Rejected as exc:
        raise SystemExit(str(exc)) from None
    except (ValueError, OSError):
        raise SystemExit("invalid isolation digest or unavailable audit path") from None


if __name__ == "__main__":
    main()
