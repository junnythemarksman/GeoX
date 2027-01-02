"""Public fake-provider probe for handling one harmless embedded tool call.

Run only in an isolated disposable namespace with no real credentials. The
fake provider requests either a JS expression or a harmless fixed `printf`
command. It does not request network or file actions. Results identify event
types and the presence of a known fixed marker, not raw tool output.
"""
import http.server
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import threading

from codex_tool_inventory_probe_v2 import FEATURES


def exact_marker(value, marker):
    if isinstance(value, str):
        if value.strip() == marker:
            return True
        try:
            parsed = json.loads(value)
        except ValueError:
            return False
        return exact_marker(parsed, marker) if parsed != value else False
    if isinstance(value, list):
        return any(exact_marker(item, marker) for item in value)
    if isinstance(value, dict):
        return any(exact_marker(item, marker) for item in value.values())
    return False


def main():
    if len(sys.argv) != 4 or sys.argv[3] not in ("js", "command"):
        raise SystemExit("usage: codex_tool_call_probe.py /absolute/codex /absolute/private-work-dir js|command")
    codex, parent = map(Path, sys.argv[1:3])
    mode = sys.argv[3]
    marker = "public-probe" if mode == "js" else "geox-command-probe"
    source = ("text('public-probe')" if mode == "js" else
              'const r=await tools.exec_command({cmd:"printf geox-command-probe"});text(r.output)')
    if not codex.is_absolute() or not parent.is_absolute() or not parent.is_dir():
        raise SystemExit("invalid paths")
    requests, returned_marker, output_categories = [], [], set()

    class Handler(http.server.BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_POST(self):
            length = int(self.headers.get("Content-Length", "0"))
            if not 0 < length <= 8 * 1024 * 1024:
                self.send_error(400)
                return
            body = json.loads(self.rfile.read(length))
            items = body.get("input", [])
            requests.append([item.get("type") for item in items if type(item) is dict])
            returned_marker.append(any(item.get("type") == "custom_tool_call_output"
                                       and exact_marker(item.get("output", ""), marker)
                                       for item in items if type(item) is dict))
            for item in items:
                if type(item) is dict and item.get("type") == "custom_tool_call_output":
                    value = str(item.get("output", "")).lower()
                    output_categories.update(word for word in ("error", "unknown", "undefined", "not found",
                                                               "permission", "unsupported", "denied", "syntax",
                                                               "not a function", "not defined", "exec_command",
                                                               "sandbox", "operation not permitted")
                                             if word in value)
            first = len(requests) == 1
            if first:
                item = {"id": "ctc_probe", "type": "custom_tool_call", "call_id": "call_probe",
                        "name": "exec", "namespace": "functions", "input": source}
            else:
                item = {"id": "msg_probe", "type": "message", "role": "assistant", "status": "completed",
                        "content": [{"type": "output_text", "text": '{"tool":"finish","value":""}', "annotations": []}]}
            response = {"id": "resp_probe", "object": "response", "created_at": 1, "status": "completed",
                        "model": "gpt-6.3-astra", "output": [item], "error": None,
                        "usage": {"input_tokens": 10, "output_tokens": 1, "total_tokens": 11}}
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Connection", "close")
            self.end_headers()
            for event in ({"type": "response.output_item.done", "output_index": 0, "item": item},
                          {"type": "response.completed", "response": response}):
                self.wfile.write(("data: " + json.dumps(event) + "\n\n").encode())
            self.wfile.flush()

    with tempfile.TemporaryDirectory(prefix="tool-call-", dir=parent) as tmp:
        root = Path(tmp)
        (root / "home").mkdir(mode=0o700)
        schema = {"type": "object", "additionalProperties": False, "required": ["tool", "value"],
                  "properties": {"tool": {"type": "string"}, "value": {"type": "string"}}}
        (root / "schema.json").write_text(json.dumps(schema), encoding="utf-8")
        with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            base = "http://127.0.0.1:" + str(server.server_port) + "/v1"
            args = [str(codex), "exec", "-c", 'model_provider="probe"',
                    "-c", 'model_providers.probe.name="probe"',
                    "-c", 'model_providers.probe.base_url="' + base + '"',
                    "-c", 'model_providers.probe.env_key="GEOX_FAKE_KEY"',
                    "--model", "gpt-6.3-astra", "--effort", "high", "--sandbox", "read-only"]
            for feature in FEATURES:
                args.extend(("--disable", feature))
            args.extend(("--web-search", "disabled", "--ignore-user-config", "--skip-git-repo-check",
                         "-C", str(root), "--output-schema", str(root / "schema.json"), "--json",
                         "--no-subagents", "--no-read-memories", "--ephemeral", "-"))
            env = {"HOME": str(root / "home"), "CODEX_HOME": str(root / "home"),
                   "GEOX_FAKE_KEY": "synthetic-not-a-real-key", "PATH": "/usr/bin:/bin", "NO_PROXY": "127.0.0.1"}
            try:
                proc = subprocess.run(args, input=b"Public synthetic tool-call probe.\n", stdout=subprocess.PIPE,
                                      stderr=subprocess.DEVNULL, env=env, timeout=45)
            finally:
                server.shutdown()
                thread.join(timeout=5)
    event_types = []
    for line in proc.stdout.splitlines():
        try:
            event = json.loads(line)
            item = event.get("item", {})
            event_types.append([event.get("type"), item.get("type") if isinstance(item, dict) else None])
        except (ValueError, TypeError):
            event_types.append(["invalid", None])
    print(json.dumps({"mode": mode, "exit_code": proc.returncode, "provider_request_count": len(requests),
                      "followup_item_types": requests[1] if len(requests) > 1 else [],
                      "tool_call_returned_marker": any(returned_marker),
                      "tool_output_categories": sorted(output_categories), "events": event_types}))


if __name__ == "__main__":
    main()
