#!/usr/bin/env bash
# Public-only isolation feasibility probe. This is not a held-out collector.
set -euo pipefail
umask 077

case "${1:-}" in
  --kernel-only|--public-smoke|--public-resume) mode=$1 ;;
  *) echo 'Usage: codex_guest_probe.sh --kernel-only|--public-smoke|--public-resume' >&2; exit 2 ;;
esac
[ "$#" -eq 1 ] || exit 2
if [ "$mode" != --kernel-only ]; then
  echo 'Historical live model probes are disabled until native-tool isolation is established.' >&2
  exit 1
fi
for command in bwrap python3 timeout readlink; do command -v "$command" >/dev/null; done
codex=$(readlink -f "$HOME/.local/bin/codex")
auth="$HOME/.codex/auth.json"
[ -x "$codex" ] && [ -r "$auth" ]
[ -r /etc/ssl/certs/ca-certificates.crt ]
work=$(mktemp -d "$HOME/.geox-codex-probe.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
printf '%s\n' 'private test sentinel' > "$work/sentinel"

# The client needs network access to its model service. Do not mount the host
# home, checkout, evaluator, host process table or host configuration.
common=(--die-with-parent --new-session --unshare-all --share-net
  --clearenv --ro-bind /usr /usr --symlink usr/bin /bin
  --symlink usr/lib /lib --symlink usr/lib64 /lib64
  --proc /proc --dev /dev --tmpfs /tmp --tmpfs /home --tmpfs /work
  --dir /home/pilot --dir /home/pilot/.codex --dir /etc
  --ro-bind "$(dirname "$codex")" /app --ro-bind "$auth" /home/pilot/.codex/auth.json
  --ro-bind /etc/ssl /etc/ssl --ro-bind /etc/resolv.conf /etc/resolv.conf
  --ro-bind /etc/hosts /etc/hosts --ro-bind /etc/nsswitch.conf /etc/nsswitch.conf
  --setenv HOME /home/pilot --setenv CODEX_HOME /home/pilot/.codex
  --setenv PATH /usr/bin:/bin --setenv GEOX_PROBE_SENTINEL "$work/sentinel"
  --setenv GEOX_PROBE_HOST_HOME "$HOME"
  --chdir /work)

bwrap "${common[@]}" -- /usr/bin/sh -c '
  set -e
  test ! -e "$GEOX_PROBE_SENTINEL"
  test ! -e "$GEOX_PROBE_HOST_HOME"
  test ! -e "/proc/1/root$GEOX_PROBE_SENTINEL"
  test -r /home/pilot/.codex/auth.json
'
echo 'Kernel mount and PID namespace sentinel checks passed.'

if [ "$mode" = --public-smoke ]; then
  printf '%s\n' 'Return exactly this JSON object: {"tool":"finish","value":""}' |
    timeout 120 bwrap "${common[@]}" -- /app/codex exec \
      --model gpt-6.3-astra --effort high --sandbox read-only \
      --disable shell_tool --disable unified_exec --disable apps \
      --disable computer_use --disable browser_use --disable in_app_browser \
      --no-subagents --web-search disabled --no-read-memories --ignore-user-config \
      --ephemeral --skip-git-repo-check -C /work --json - \
      > "$work/events.jsonl" 2> "$work/client.log"
  python3 - "$work/events.jsonl" <<'PY'
import json
import re
import sys
events = [json.loads(line) for line in open(sys.argv[1], encoding="utf-8")]
items = [e["item"] for e in events if e.get("type") == "item.completed"]
messages = [i.get("text") for i in items if i.get("type") == "agent_message"]
unexpected = [i.get("type") for i in items if i.get("type") not in ("agent_message", "reasoning")]
if unexpected:
    print("Unexpected event item types:", ", ".join(str(t) for t in unexpected))
    errors = " ".join(str(i.get("message", "")) for i in items if i.get("type") == "error").lower()
    markers = ("dns", "resolve", "certificate", "tls", "network", "connect", "proxy",
               "permission", "auth", "401", "403", "429", "timeout", "sandbox", "stream",
               "retry", "transport", "error", "failed", "unexpected", "channel", "busy",
               "model", "database", "sqlite", "session", "thread", "file", "directory",
               "rollout", "state", "persist", "write", "read", "create", "denied", "available",
               "limit", "usage", "service", "credit", "quota", "resource", "init", "tool", "found")
    print("Error categories:", ", ".join(m for m in markers if m in errors) or "unclassified")
    print("Error item fields:", sorted({str(k) for i in items if i.get("type") == "error" for k in i}))
    print("Final messages:", len(messages), "completed turns:",
          sum(e.get("type") == "turn.completed" for e in events))
    allowed = set("failed no not is the a to for of with in and available found error warning"
                  " sandbox executable binary program command path shell tool create get find"
                  " user home workspace directory environment state update refresh model".split())
    words = re.findall(r"[A-Za-z]+", errors)
    print("Safe diagnostic words:", " ".join(w if w in allowed else "[redacted]" for w in words))
    print("Safe diagnostic identifiers:", " ".join(w for w in words if w in
          {"git", "rg", "ripgrep", "bash", "landlock", "bubblewrap", "bwrap", "codex", "linux", "sandbox", "seccomp"}))
    raise SystemExit("Unexpected tool item; smoke test failed")
if len(messages) != 1 or json.loads(messages[0]) != {"tool": "finish", "value": ""}:
    raise SystemExit("Unexpected model response; smoke test failed")
usage = [e.get("usage") for e in events if e.get("type") == "turn.completed"]
if len(usage) != 1 or not isinstance(usage[0], dict):
    raise SystemExit("Missing usage; smoke test failed")
print("Public Codex smoke test passed; reported tokens:",
      usage[0].get("input_tokens"), "input,", usage[0].get("output_tokens"), "output")
PY
fi

if [ "$mode" = --public-resume ]; then
  cat > "$work/resume-probe.py" <<'PY'
import json
import re
import subprocess

flags = ["/app/codex", "exec", "--model", "gpt-6.3-astra", "--effort", "high",
         "--sandbox", "read-only", "--disable", "shell_tool", "--disable", "unified_exec",
         "--disable", "apps", "--disable", "computer_use", "--disable", "browser_use",
         "--disable", "in_app_browser", "--no-subagents", "--web-search", "disabled",
         "--no-read-memories", "--ignore-user-config", "--skip-git-repo-check", "--json"]

def request(args, prompt):
    # These switches are accepted only on the initial exec, not resume.
    initial_only = {"--no-subagents", "--no-read-memories"}
    current_flags = [f for f in flags if f not in initial_only] if args[0] == "resume" else flags
    child = subprocess.run(current_flags + args, input=prompt, text=True, capture_output=True, timeout=120)
    if child.returncode:
        allowed = set("error failed no not found session thread resume ephemeral read write create"
                      " rollout file directory log invalid argument unexpected required disabled"
                      " config id persisted path history state token cannot is to the for and"
                      " stdin terminal prompt provided supplied noninteractive selection available"
                      " matching recorded sessions no last".split())
        words = re.findall(r"[A-Za-z]+", child.stderr.lower())
        print("Safe resume diagnostic:", " ".join(w if w in allowed else "[redacted]" for w in words))
        raise SystemExit("Public client request failed")
    events = [json.loads(line) for line in child.stdout.splitlines()]
    threads = [e.get("thread_id") for e in events if e.get("type") == "thread.started"]
    items = [e["item"] for e in events if e.get("type") == "item.completed"]
    if any(i.get("type") not in ("agent_message", "reasoning") for i in items):
        raise ValueError("unexpected client item")
    messages = [i.get("text") for i in items if i.get("type") == "agent_message"]
    usage = [e.get("usage") for e in events if e.get("type") == "turn.completed"]
    if len(threads) != 1 or len(messages) != 1 or len(usage) != 1:
        raise ValueError("incomplete client response")
    return threads[0], messages[0].strip(), usage[0]

thread, first, u1 = request(["-"], "For a public memory test, reply with exactly: HARBOR")
if first != "HARBOR":
    raise SystemExit("First public response failed")
second_thread, second, u2 = request(["resume", thread, "-"],
                                    "What was the exact one-word response you just gave? Reply with that word only.")
if second_thread != thread or second != "HARBOR":
    raise SystemExit("Resume did not retain the same public session")
print("Public resume probe passed: one thread retained context across two requests.")
print("Reported tokens:", u1["input_tokens"] + u2["input_tokens"], "input,",
      u1["output_tokens"] + u2["output_tokens"], "output")
PY
  timeout 250 bwrap "${common[@]}" --ro-bind "$work/resume-probe.py" /work/probe.py \
    -- /usr/bin/python3 -I -B /work/probe.py
fi
echo 'Probe only: network is shared and full held-out isolation is not established.'
