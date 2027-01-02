"""Opt-in synthetic cgroup v2 enforcement checks for Ubuntu 24.04 user systemd.

Run with --live on a disposable host with spare memory. Deliberately triggers
one limited service OOM and terminates synthetic processes. No GeoX binaries,
project data, storage quotas or production launcher are exercised.
"""

import argparse
import json
import os
from pathlib import Path
import secrets
import select
import signal
import subprocess
import sys
import time

ROOT = Path("/sys/fs/cgroup")
CASES = ("cpu", "memory", "timeout", "stop")
LIMITS = {"memory.max": str(96 << 20), "memory.swap.max": "0",
          "memory.oom.group": "1", "cpu.max": "20000 100000", "pids.max": "8"}
CONTROL = ["/usr/bin/systemctl", "--user", "--no-ask-password"]


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def counters(text):
    rows = [line.split() for line in text.splitlines()]
    values = {name: int(value) for name, value in rows}
    require(len(values) == len(rows) and min(values.values()) >= 0, "invalid counters")
    return values


def group_of(pid, unit):
    entry = Path(f"/proc/{pid}/cgroup").read_text().strip()
    path = Path(entry.removeprefix("0::/"))
    require(entry.startswith("0::/") and "\n" not in entry and not path.is_absolute()
            and ".." not in path.parts and path.name == unit, "unexpected membership")
    return ROOT / path


def verify(group, pids):
    actual = {name: (group / name).read_text().strip() for name in LIMITS}
    require(actual == LIMITS, "unexpected cgroup controls")
    require(len(pids) == 2 and set(map(int, (group / "cgroup.procs").read_text().split()))
            == pids, "expected parent and child in fresh service")


def workload(case, unit):
    # The observer releases the child only after checking both processes.
    group = group_of("self", unit)
    signal.alarm(20)
    if case == "timeout":
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
    child = os.fork()
    if child:
        os._exit(os.waitstatus_to_exitcode(os.waitpid(child, 0)[1]))
    signal.alarm(20)
    verify(group, {os.getpid(), os.getppid()})
    print(os.getppid(), os.getpid(), flush=True)
    require(sys.stdin.buffer.read(1) == b"G", "missing observer")
    if case == "memory":
        # Finite even if the memory controller fails.
        blocks = [bytearray(4 << 20) for _ in range(32)]
        raise RuntimeError(f"allocation unexpectedly completed ({len(blocks)} blocks)")
    if case == "cpu":
        end = time.monotonic() + 2
        while time.monotonic() < end:
            pass
        print("done", flush=True)
    signal.pause()


def stop(unit, marker):
    result = subprocess.run([*CONTROL, "show", "--property=Description", "--value", unit],
                            capture_output=True, text=True, check=True, timeout=3)
    require(result.stdout.strip() == marker, "unconfirmed service identity")
    subprocess.run([*CONTROL, "stop", unit], capture_output=True, check=True, timeout=5)


def command(case, unit, marker):
    runtime = 3 if case == "timeout" else 12
    return [
        "/usr/bin/systemd-run", "--user", "--wait", "--pipe", "--collect", "--expand-environment=no",
        "--service-type=exec", "--unit=" + unit, "--description=" + marker,
        "-p", "MemoryMax=96M", "-p", "MemorySwapMax=0", "-p", "OOMPolicy=kill",
        "-p", "TasksMax=8", "-p", "CPUQuota=20%", "-p", "CPUQuotaPeriodSec=100ms",
        "-p", f"RuntimeMaxSec={runtime}s", "-p", "TimeoutStopSec=1s",
        "-p", "KillMode=control-group", "--", "/usr/bin/python3", "-I", "-B",
        str(Path(__file__).resolve()), "--inside", case, unit,
    ]


def line(stream):
    require(select.select([stream], [], [], 5)[0], "missing service reply")
    reply = stream.readline(128)
    require(reply.endswith(b"\n"), "incomplete service reply")
    return reply.split()


def check_exit(case, code, stderr):
    expected = {"memory": b"oom-kill", "timeout": b"timeout"}.get(case, b"success")
    results = [s for s in stderr.splitlines() if s.startswith(b"Finished with result:")]
    expected_code = 0 if expected == b"success" else 1
    require(results == [b"Finished with result: " + expected] and code == expected_code,
            f"unexpected systemd result {results!r} (exit {code})")
    status = b"TERM" if expected == b"success" else b"KILL"
    exits = [s for s in stderr.splitlines() if s.startswith(b"Main processes terminated with:")]
    require(exits == [b"Main processes terminated with: code=killed/status=" + status],
            "unexpected group termination")
    return expected.decode()


def throttle(before, after):
    delta = {key: after[key] - before[key]
             for key in ("nr_throttled", "throttled_usec", "usage_usec")}
    require(min(delta.values()) > 0, "CPU throttling unconfirmed")
    return delta


def observe_memory(group, stream):
    # The cgroup can disappear immediately after the kill. Missing evidence
    # fails the probe even if systemd observed an OOM victim in this unit.
    with (group / "memory.events.local").open() as events:
        watcher = select.poll()
        watcher.register(events, select.POLLPRI)
        before = counters(events.read())
        stream.write(b"G")
        deadline = time.monotonic() + 6
        while time.monotonic() < deadline:
            if not watcher.poll(1000):
                continue
            events.seek(0)
            after = counters(events.read())
            delta = {k: after[k] - before[k] for k in ("max", "oom", "oom_kill")}
            if min(delta.values()) > 0:
                return delta
    raise RuntimeError("missing local OOM evidence")


def confirm_removed(group):
    for _ in range(30):
        try:
            group.stat()
        except FileNotFoundError:
            return
        time.sleep(0.1)
    raise RuntimeError("service cgroup remains")


def launch(case):
    unit = f"geox-enforcement-{secrets.token_hex(16)}.service"
    marker = "GeoX enforcement " + secrets.token_hex(16)
    report = dict(case=case, controls=LIMITS)
    started = time.monotonic()
    with subprocess.Popen(command(case, unit, marker), stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0,
                          env=dict(os.environ, LC_ALL="C", SYSTEMD_COLORS="0")) as client:
        try:
            parent, child = map(int, line(client.stdout))
            group = group_of(parent, unit)
            require(group_of(child, unit) == group, "child escaped service")
            verify(group, {parent, child})
            if case == "memory":
                report["memory_events_local"] = observe_memory(group, client.stdin)
            else:
                before = counters((group / "cpu.stat").read_text())
                client.stdin.write(b"G")
            if case == "cpu":
                require(line(client.stdout) == [b"done"], "missing CPU probe")
                report["cpu"] = throttle(before, counters((group / "cpu.stat").read_text()))
                verify(group, {parent, child})
            if case in ("stop", "cpu"):
                stop(unit, marker)
            stdout, stderr = client.communicate(timeout=16)
            require(not stdout, "unexpected probe output")
            report["result"] = check_exit(case, client.returncode, stderr)
            elapsed = time.monotonic() - started
            if case == "timeout":
                require(3 <= elapsed <= 8, "unexpected timeout duration")
            report["elapsed_seconds"] = round(elapsed, 3)
            confirm_removed(group)
            return dict(report, cgroup_removed=True)
        except BaseException:
            # The local client can exit while its service remains active.
            # Every failure before verified removal needs independent cleanup.
            try:
                stop(unit, marker)
            except (RuntimeError, OSError, subprocess.SubprocessError):
                print(f"Could not confirm shutdown of {unit}", file=sys.stderr)
            try:
                if client.poll() is None:
                    client.kill()
            except OSError:
                print("Could not terminate systemd-run client", file=sys.stderr)
            raise


def interrupted(_signal, _frame):
    raise InterruptedError


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group(required=True)
    modes.add_argument("--live", action="store_true")
    modes.add_argument("--inside", nargs=2, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.inside:
        job, name = args.inside
        require(job in CASES and name.startswith("geox-enforcement-"), "unknown service")
        workload(job, name)
    else:
        signal.signal(signal.SIGTERM, interrupted)
        for job in CASES:
            try:
                print(json.dumps(launch(job), sort_keys=True), flush=True)
            except (RuntimeError, OSError, subprocess.SubprocessError, ValueError, KeyError) as err:
                sys.exit(f"{job} check failed ({err})")
