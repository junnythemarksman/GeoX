"""Collect one raw completion per public GeoX packet using a trusted local Ollama."""

import argparse
import hashlib
import http.client
import json
import re
import time
from contextlib import closing
from pathlib import Path


OPTIONS = dict(seed=42, temperature=0, num_ctx=4096, num_predict=1024)
TIMEOUT = 180


def sha(data):
    return hashlib.sha256(data).hexdigest()


def unique(pairs):
    fields = dict(pairs)
    if len(fields) != len(pairs):
        raise ValueError("duplicate JSON field")
    return fields


def invalid_number(value):
    raise ValueError("nonstandard JSON number")


def api(path, payload=None):
    # Loopback only. No proxy discovery, redirects, model pulls or tool callbacks.
    with closing(http.client.HTTPConnection("127.0.0.1", 11434, timeout=TIMEOUT)) as conn:
        if payload is None:
            conn.request("GET", path)
        else:
            conn.request("POST", path, json.dumps(payload), {"Content-Type": "application/json"})
        response = conn.getresponse()
        if response.status != 200:
            raise ValueError("unexpected local service status")
        expected = response.length
        data = response.read(1024 * 1024 + 1)
        if len(data) > 1024 * 1024 or expected is not None and len(data) != expected:
            raise ValueError("oversized or truncated local service reply")
        obj = json.loads(data.decode(), object_pairs_hook=unique, parse_constant=invalid_number)
        if type(obj) is not dict:
            raise ValueError("expected a JSON object")
        return obj


def local_digest(model):
    for tag in api("/api/tags")["models"]:
        if (tag["name"] == model and "cloud" not in model.lower()
                and not tag.get("remote_model") and not tag.get("remote_host")
                and tag["details"]["format"] == "gguf"
                and re.fullmatch("[0-9a-f]{64}", tag["digest"])):
            return tag["digest"]
    raise ValueError("expected an installed local GGUF model with its exact tag")


def request(model, skill, packet):
    task = json.loads(packet, object_pairs_hook=unique)
    if type(task) is not dict or set(task) != {"instructions", "task"}:
        raise ValueError("expected a single public task packet")
    prompt = f"### Offline GeoX reference\n{skill}\n### Task\n{packet}\n### Answer\n"
    return dict(model=model, prompt=prompt, raw=True, stream=False, options=OPTIONS)


def validate_completion(answer, input_tokens, output_tokens):
    # Leave room for all seven answers, even with six-byte JSON escapes, in 1 MiB.
    if type(answer) is not str or len(answer.encode()) > 24000:
        raise ValueError("invalid completion")
    for n, limit in ((input_tokens, OPTIONS["num_ctx"]), (output_tokens, OPTIONS["num_predict"])):
        if n is not None and (type(n) is not int or not 0 <= n <= limit):
            raise ValueError("invalid token count")


def attempt(reply, model, elapsed):
    if (reply["model"] != model or reply["done"] is not True or "error" in reply
            or reply.get("done_reason", "stop") not in ("stop", "length")):
        raise ValueError("invalid completion")
    counts = [reply.get(k) for k in ("prompt_eval_count", "eval_count")]
    validate_completion(reply["response"], *counts)
    return dict(answer=reply["response"], elapsed_ms=elapsed, tool_calls=0,
                input_tokens=counts[0], output_tokens=counts[1])


def collect(packets, skill_path, output, model):
    # This standalone collector needs no evaluator modules, case seed or fixtures.
    skill = skill_path.read_bytes()
    tasks = {}
    for path in sorted(packets.iterdir()):
        if (not re.fullmatch("[a-z]+[.]json", path.name) or path.is_symlink()
                or not path.is_file()):
            raise ValueError("expected only public task packets")
        packet = path.read_bytes()
        tasks[path.stem] = (sha(packet), request(model, skill.decode(), packet.decode()))
    if not tasks:
        raise ValueError("empty packet directory")

    info = dict(version=3, model=model, digest=local_digest(model),
                service_version=api("/api/version")["version"], options=OPTIONS,
                timeout_seconds=TIMEOUT, skill_sha256=sha(skill),
                collector_sha256=sha(Path(__file__).read_bytes()), tasks={})
    if type(info["service_version"]) is not str or not info["service_version"]:
        raise ValueError("invalid service version")
    output.mkdir(mode=0o700)
    replies = {key: [] for key in tasks}
    failed = False
    for key, (packet_hash, payload) in tasks.items():
        record = dict(packet_sha256=packet_hash, prompt_sha256=sha(payload["prompt"].encode()))
        info["tasks"][key] = record
        started = time.monotonic_ns()
        try:
            reply = api("/api/generate", payload)
            elapsed = (time.monotonic_ns() - started) // 1_000_000
            replies[key].append(attempt(reply, model, elapsed))
            record["limit_reached"] = reply.get("done_reason") == "length"
        except (OSError, http.client.HTTPException, ValueError, KeyError, TypeError,
                RecursionError) as exc:
            failed = True
            record.update(error=type(exc).__name__,
                          elapsed_ms=(time.monotonic_ns() - started) // 1_000_000)
    raw = (json.dumps(replies, indent=2) + "\n").encode()
    (output / "replies.json").write_bytes(raw)
    info["capture_sha256"] = sha(raw)
    (output / "collection.json").write_text(json.dumps(info, indent=2) + "\n")
    if failed:
        raise SystemExit("incomplete collection, retain missing tasks and inspect collection.json")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("packets", type=Path)
    parser.add_argument("skill", type=Path, help="matching public SKILL.md")
    parser.add_argument("output", type=Path, help="new private capture directory")
    parser.add_argument("--model", required=True, help="exact installed local tag including version")
    args = parser.parse_args()
    collect(args.packets, args.skill, args.output, args.model)
