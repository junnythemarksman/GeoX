#!/usr/bin/env bash
# Public v4 development session; the service proxy permits limited network access.
set -euo pipefail
umask 077
here=$(cd -- "$(dirname -- "$0")" && pwd -P)
codex=$(readlink -f "$HOME/.local/bin/codex")
auth="$HOME/.codex/auth.json"
[ -x "$codex" ]
[ -r "$auth" ]
[ -f "$here/codex_guest_worker_v4.py" ]
[ -f "$here/codex_guest_proxy.py" ]
work=$(mktemp -d "$HOME/.geox-codex-session.XXXXXXXX")
proxy_pid=
cleanup() {
  if [ -n "$proxy_pid" ]; then kill "$proxy_pid" 2>/dev/null || true; wait "$proxy_pid" 2>/dev/null || true; fi
  rm -rf -- "$work"
}
trap cleanup EXIT
printf '%s\n' synthetic > "$work/sentinel"
/usr/bin/python3 -I -B "$here/codex_guest_proxy.py" outside "$work/proxy.sock" >/dev/null 2>&1 &
proxy_pid=$!
for _ in {1..50}; do [ -S "$work/proxy.sock" ] && break; sleep 0.1; done
[ -S "$work/proxy.sock" ]
timeout -k 5s 600s bwrap --die-with-parent --new-session --unshare-all --clearenv \
  --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/lib /lib --symlink usr/lib64 /lib64 \
  --proc /proc --dev /dev --tmpfs /tmp --tmpfs /home --tmpfs /work \
  --dir /home/pilot --dir /home/pilot/.codex --dir /etc \
  --ro-bind "$(dirname "$codex")" /app --ro-bind "$auth" /home/pilot/.codex/auth.json \
  --ro-bind "$here/codex_guest_worker_v4.py" /work/worker.py \
  --ro-bind "$here/codex_guest_proxy.py" /work/proxy.py --ro-bind "$work/proxy.sock" /work/proxy.sock \
  --ro-bind /etc/ssl /etc/ssl --ro-bind /etc/resolv.conf /etc/resolv.conf \
  --ro-bind /etc/hosts /etc/hosts --ro-bind /etc/nsswitch.conf /etc/nsswitch.conf \
  --setenv HOME /home/pilot --setenv CODEX_HOME /home/pilot/.codex \
  --setenv PATH /usr/bin:/bin --setenv GEOX_PROBE_SENTINEL "$work/sentinel" \
  --setenv GEOX_PROBE_HOST_IP "${SSH_CONNECTION%% *}" \
  --setenv HTTPS_PROXY http://127.0.0.1:18736 --setenv https_proxy http://127.0.0.1:18736 \
  --setenv GEOX_PROBE_HOST_HOME "$HOME" --chdir /work \
  -- /usr/bin/python3 -I -B /work/worker.py
