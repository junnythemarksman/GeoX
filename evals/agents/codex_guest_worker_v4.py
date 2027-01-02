"""Codex v4 public-development worker inside a restricted guest namespace."""
import errno
import ipaddress
import json
import os
import select
import signal
import socket
import subprocess
import sys
import time
from pathlib import Path

MAX_BYTES = 1024 * 1024
SCHEMA = {"type": "object", "additionalProperties": False, "required": ["tool", "value"],
          "properties": {"tool": {"type": "string"}, "value": {"type": "string"}}}


def decode(raw):
    def unique(pairs):
        result = dict(pairs)
        if len(result) != len(pairs):
            raise ValueError("duplicate JSON key")
        return result
    result = json.loads(raw, object_pairs_hook=unique, parse_constant=lambda _: (_ for _ in ()).throw(ValueError()))
    return result


def parse_events(lines):
    threads, messages, usages, phase = [], [], [], 0
    for raw in lines:
        event = decode(raw)
        if type(event) is not dict:
            raise ValueError("invalid event")
        kind = event.get("type")
        if kind == "thread.started":
            if phase != 0:
                raise ValueError("unexpected event order")
            phase = 1
            threads.append(event.get("thread_id"))
        elif kind == "turn.started":
            if phase != 1:
                raise ValueError("unexpected event order")
            phase = 2
        elif kind == "turn.completed":
            if phase != 2:
                raise ValueError("unexpected event order")
            phase = 3
            usages.append(event.get("usage"))
        elif kind == "item.completed":
            if phase != 2:
                raise ValueError("unexpected event order")
            item = event.get("item")
            if type(item) is not dict:
                raise ValueError("invalid item")
            if item.get("type") == "agent_message" and item.get("phase") in (None, "final_answer"):
                messages.append(item.get("text"))
            elif item.get("type") != "reasoning":
                raise ValueError("unexpected item")
        else:
            # This includes item.started and item.updated, so a native tool
            # start is rejected even if it never reports completion.
            raise ValueError("unexpected event")
    if phase != 3 or len(threads) != 1 or type(threads[0]) is not str or not threads[0] or len(messages) != 1 or len(usages) != 1:
        raise ValueError("incomplete response")
    action = decode(messages[0])
    usage = usages[0]
    if (type(action) is not dict or action.keys() != {"tool", "value"}
            or any(type(v) is not str for v in action.values()) or type(usage) is not dict):
        raise ValueError("invalid action or usage")
    counts = {key: usage.get(key) for key in ("input_tokens", "output_tokens")}
    if any(type(n) is not int or n <= 0 for n in counts.values()):
        raise ValueError("invalid usage")
    return threads[0], action, counts


def command():
    flags = ["/app/codex", "exec", "--model", "gpt-6.3-astra", "--effort", "high",
             "--sandbox", "read-only", "--disable", "shell_tool", "--disable", "unified_exec",
             "--disable", "apps", "--disable", "computer_use", "--disable", "browser_use",
             "--disable", "browser_use_external", "--disable", "in_app_browser",
             "--disable", "multi_agent", "--disable", "multi_agent_v2", "--disable", "memories",
             "--disable", "view_image", "--disable", "image_generation",
             "--web-search", "disabled", "--ignore-user-config",
             "--skip-git-repo-check", "--output-schema", "/work/action-schema.json", "--json"]
    return flags + ["--no-subagents", "--no-read-memories", "--ephemeral", "-"]


def request(history):
    prompt = ("This is a synthetic GeoX evaluation task. The session allows at most "
              "24 turns and no cumulative token threshold. Use only the broker actions "
              "in the supplied feedback. Do not use native tools or access files. Return one "
              "JSON action. The complete prior public conversation follows:\n" +
              json.dumps(history, ensure_ascii=False, separators=(",", ":")))
    if len(prompt.encode("utf-8")) > 512 * 1024:
        raise ValueError("public conversation exceeds limit")
    with subprocess.Popen(command(), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.DEVNULL, start_new_session=True) as child:
        try:
            pending = memoryview(prompt.encode())
            deadline = time.monotonic() + 120
            os.set_blocking(child.stdin.fileno(), False)
            while pending:
                remaining = deadline - time.monotonic()
                if remaining <= 0 or not select.select([], [child.stdin], [], remaining)[1]:
                    raise TimeoutError("client write deadline")
                try:
                    written = os.write(child.stdin.fileno(), pending)
                except BlockingIOError:
                    continue
                if written <= 0:
                    raise BrokenPipeError
                pending = pending[written:]
            child.stdin.close()
            data = bytearray()
            while True:
                remaining = deadline - time.monotonic()
                if remaining <= 0 or not select.select([child.stdout], [], [], remaining)[0]:
                    raise TimeoutError("client deadline")
                chunk = os.read(child.stdout.fileno(), min(65536, MAX_BYTES + 1 - len(data)))
                if not chunk:
                    break
                data.extend(chunk)
                if len(data) > MAX_BYTES:
                    raise ValueError("oversized response")
            if child.wait(timeout=max(0, deadline - time.monotonic())):
                raise ValueError("client failed")
            actual, action, counts = parse_events(data.splitlines())
            return actual, action, counts
        except BaseException:
            if child.poll() is None:
                os.killpg(child.pid, signal.SIGKILL)
            child.wait(timeout=5)
            raise


def main():
    sentinel = os.environ["GEOX_PROBE_SENTINEL"]
    home = os.environ["GEOX_PROBE_HOST_HOME"]
    if any(os.path.lexists(p) for p in (sentinel, home, "/proc/1/root" + sentinel)):
        raise ValueError("guest isolation sentinel visible")
    if any(name != "lo" for _, name in socket.if_nameindex()):
        raise ValueError("unexpected network interface")
    host_ip = ipaddress.ip_address(os.environ["GEOX_PROBE_HOST_IP"])
    tests = [(socket.AF_INET, "1.1.1.1", 443),
             (socket.AF_INET6, "2606:4700:4700::1111", 443),
             (socket.AF_INET if host_ip.version == 4 else socket.AF_INET6, str(host_ip), 22)]
    for family, address, port in tests:
        with socket.socket(family) as direct:
            direct.settimeout(1)
            if direct.connect_ex((address, port)) not in (errno.ENETUNREACH, errno.EHOSTUNREACH):
                raise ValueError("unexpected direct network route")
    bridge = subprocess.Popen(["/usr/bin/python3", "-I", "-B", "/work/proxy.py", "bridge", "/work/proxy.sock"],
                              stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        started = time.monotonic() + 5
        while True:
            if bridge.poll() is not None or time.monotonic() >= started:
                raise ValueError("proxy bridge unavailable")
            try:
                with socket.create_connection(("127.0.0.1", 18736), timeout=0.2):
                    break
            except OSError:
                time.sleep(0.05)
        for target in ("example.com:443", "127.0.0.1:22"):
            with socket.create_connection(("127.0.0.1", 18736), timeout=5) as probe:
                probe.sendall(f"CONNECT {target} HTTP/1.1\r\n\r\n".encode())
                if not probe.recv(256).startswith(b"HTTP/1.1 403 "):
                    raise ValueError("proxy accepted forbidden target")
        serve()
    finally:
        bridge.terminate()
        try:
            bridge.wait(timeout=5)
        except subprocess.TimeoutExpired:
            bridge.kill()
            bridge.wait(timeout=5)


def serve():
    Path("/work/action-schema.json").write_text(json.dumps(SCHEMA), encoding="utf-8")
    history, threads = [], set()
    for _ in range(24):
        line = sys.stdin.buffer.readline(MAX_BYTES + 1)
        if not line:
            return
        if len(line) > MAX_BYTES or not line.endswith(b"\n"):
            raise ValueError("oversized or truncated feedback")
        feedback = decode(line)
        if type(feedback) is not dict:
            raise ValueError("invalid feedback")
        history.append({"feedback": feedback})
        thread, action, usage = request(history)
        if thread in threads:
            raise ValueError("thread reused")
        threads.add(thread)
        history.append({"action": action})
        print(json.dumps(dict(thread=thread, action=action, **usage), separators=(",", ":")), flush=True)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError):
        raise SystemExit("public guest worker failed") from None
