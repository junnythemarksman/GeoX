"""Public-only Codex request-size probe using a fake loopback model provider.

No account credentials or private cases are used. The local server records
synthetic request item sizes and tool-metadata names and returns a synthetic
streamed response. This does not establish real provider behavior.
"""
import http.server
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading

FEATURES = ("shell_tool", "unified_exec", "apps", "computer_use", "browser_use",
            "browser_use_external", "in_app_browser", "multi_agent", "multi_agent_v2",
            "memories", "view_image", "image_generation")


def names(value):
    result = []
    for entry in value:
        if type(entry) is not dict:
            raise ValueError("invalid tool definition")
        name = entry.get("name")
        if not name and type(entry.get("function")) is dict:
            name = entry["function"].get("name")
        result.append({"type": entry.get("type"), "name": name})
    return result


def nested_names(value):
    found = []
    if isinstance(value, dict):
        for key, item in value.items():
            if key == "name" and isinstance(item, str) and item.replace("_", "").isalnum() and len(item) <= 80:
                found.append(item)
            else:
                found.extend(nested_names(item))
    elif isinstance(value, list):
        for item in value:
            found.extend(nested_names(item))
    return found


def tool_shapes(value):
    result = []
    if isinstance(value, dict):
        name = value.get("name")
        if isinstance(name, str) and name.replace("_", "").isalnum() and len(name) <= 80:
            result.append({"name": name, "type": value.get("type"), "keys": sorted(value)})
        for item in value.values():
            result.extend(tool_shapes(item))
    elif isinstance(value, list):
        for item in value:
            result.extend(tool_shapes(item))
    return result


def main():
    if len(sys.argv) != 3:
        raise SystemExit("usage: codex_tool_inventory_probe.py /absolute/codex /absolute/private-work-dir")
    codex, parent = map(Path, sys.argv[1:])
    if not codex.is_absolute() or not parent.is_absolute() or not parent.is_dir():
        raise SystemExit("invalid paths")
    found, diagnostics, context = [], [], []

    class Handler(http.server.BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_POST(self):
            try:
                length = int(self.headers.get("Content-Length", "0"))
                if not 0 < length <= 8 * 1024 * 1024:
                    raise ValueError("bad request length")
                body = json.loads(self.rfile.read(length))
                diagnostics.append({"path": self.path.split("?", 1)[0], "keys": sorted(body) if type(body) is dict else []})
                items = body.get("input", [])
                if type(items) is not list:
                    raise ValueError("missing input list")
                context.append([{"role": item.get("role"), "type": item.get("type"),
                                 "bytes": len(json.dumps(item, ensure_ascii=False).encode()),
                                 "keys": sorted(item),
                                 "names": nested_names(item) if item.get("type") == "additional_tools" else [],
                                 "shapes": tool_shapes(item.get("tools")) if item.get("type") == "additional_tools" else []}
                                for item in items if type(item) is dict])
                tools = body.get("tools", [])
                if type(tools) is not list:
                    raise ValueError("missing tool inventory")
                found.append(names(tools))
            except (ValueError, TypeError, json.JSONDecodeError):
                found.append(None)
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Connection", "close")
            self.end_headers()
            item = {"id": "msg_mock", "type": "message", "role": "assistant", "status": "completed",
                    "content": [{"type": "output_text", "text": '{"tool":"finish","value":""}', "annotations": []}]}
            response = {"id": "resp_mock", "object": "response", "created_at": 1, "status": "completed",
                        "model": "gpt-6.3-astra", "output": [item], "error": None,
                        "usage": {"input_tokens": 10, "output_tokens": 1, "total_tokens": 11}}
            for event in ({"type": "response.output_item.done", "output_index": 0, "item": item},
                          {"type": "response.completed", "response": response}):
                self.wfile.write(("data: " + json.dumps(event) + "\n\n").encode())
            self.wfile.flush()

    with tempfile.TemporaryDirectory(prefix="inventory-", dir=parent) as tmp:
        root = Path(tmp)
        (root / "home").mkdir(mode=0o700)
        schema = {"type": "object", "additionalProperties": False, "required": ["tool", "value"],
                  "properties": {"tool": {"type": "string"}, "value": {"type": "string"}}}
        (root / "schema.json").write_text(json.dumps(schema), encoding="utf-8")
        with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            base = "http://127.0.0.1:" + str(server.server_port) + "/v1"
            flags = [str(codex), "exec", "-c", 'model_provider="probe"',
                     "-c", 'model_providers.probe.name="probe"',
                     "-c", 'model_providers.probe.base_url="' + base + '"',
                     "-c", 'model_providers.probe.env_key="GEOX_FAKE_KEY"',
                     "--model", "gpt-6.3-astra", "--effort", "high", "--sandbox", "read-only"]
            for feature in FEATURES:
                flags.extend(("--disable", feature))
            flags.extend(("--web-search", "disabled", "--ignore-user-config", "--skip-git-repo-check",
                          "-C", str(root), "--output-schema", str(root / "schema.json"), "--json"))
            env = {"HOME": str(root / "home"), "CODEX_HOME": str(root / "home"),
                   "GEOX_FAKE_KEY": "synthetic-not-a-real-key", "PATH": "/usr/bin:/bin",
                   "NO_PROXY": "127.0.0.1"}
            try:
                first = subprocess.run([*flags, "--no-subagents", "--no-read-memories", "-"],
                                       input=b"Public synthetic tool inventory probe.\n", stdout=subprocess.PIPE,
                                       stderr=subprocess.DEVNULL, env=env, timeout=25, check=True)
                events = [json.loads(line) for line in first.stdout.splitlines()]
                sessions = [event.get("thread_id") for event in events if event.get("type") == "thread.started"]
                if len(sessions) != 1 or not isinstance(sessions[0], str):
                    raise ValueError("no synthetic thread ID")
                for _ in range(1):
                    subprocess.run([*flags, "resume", sessions[0], "-"],
                                   input=b"Public synthetic resume probe.\n", stdout=subprocess.DEVNULL,
                                   stderr=subprocess.DEVNULL, env=env, timeout=25, check=True)
            finally:
                server.shutdown()
                thread.join(timeout=5)
    if len(found) != 2 or any(value is None for value in found):
        print(json.dumps({"diagnostics": diagnostics}))
        raise SystemExit("could not verify initial and resumed tool schemas")
    print(json.dumps({"scope": "synthetic_fake_provider",
                      "additional_tools": [item for item in context[0] if item["type"] == "additional_tools"],
                      "requests": [{"items": len(items), "bytes": sum(item["bytes"] for item in items),
                                    "roles": {role: sum(item["role"] == role for item in items)
                                              for role in ("developer", "user", "assistant")}}
                                   for items in context]}))


if __name__ == "__main__":
    main()
