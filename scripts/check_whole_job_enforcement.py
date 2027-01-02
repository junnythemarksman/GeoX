"""Opt-in synthetic cgroup v2 enforcement checks for Ubuntu 24.04 user systemd.

Run with --live on a disposable host with spare memory. Deliberately triggers
one limited service OOM and terminates synthetic processes. No GeoX binaries,
project data, storage quotas or production launcher are exercised.
The memory test uses busctl to create a fresh user slice to retain kernel
counters after its only service disappears. It requires memory.events
propagation, the oom_group_kill counter and a retained slice until cleanup.
"""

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
from typing import NamedTuple

ROOT = Path("/sys/fs/cgroup")
CASES = ("cpu", "memory", "timeout", "stop")
LIMITS = {"memory.max": str(96 << 20), "memory.swap.max": "0",
          "memory.oom.group": "1", "cpu.max": "20000 100000", "pids.max": "8"}
CONTROL = ["/usr/bin/systemctl", "--user", "--no-ask-password"]
OOM_EVENTS = ("max", "oom", "oom_kill", "oom_group_kill")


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


def command(case, unit, marker, slice_name=None):
    runtime = 3 if case == "timeout" else 12
    return [
        "/usr/bin/systemd-run", "--user", "--wait", "--pipe", "--collect", "--expand-environment=no",
        *(["--slice=" + slice_name] if slice_name else []),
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


def check_mount(records):
    matches = [fields for fields in map(str.split, records.splitlines()) if fields[4:5] == [str(ROOT)]]
    require(len(matches) == 1, "missing or stacked cgroup mount")
    fields = matches[0]
    require(len(fields) >= 10 and fields[3] == "/" and fields[-4:-2] == ["-", "cgroup2"]
            and "memory_localevents" not in fields[5].split(",") + fields[-1].split(","),
            "hierarchical memory events required")


class Slice(NamedTuple):
    name: str
    marker: str
    group: Path
    invocation: str
    device: int
    inode: int


def inspect_slice(name, marker):
    require(re.fullmatch(r"geoxoom[0-9a-f]{32}\.slice", name), "unexpected slice name")
    fields = "ControlGroup,Description,Id,Transient,ActiveState,InvocationID,StopWhenUnneeded"
    result = subprocess.run([*CONTROL, "show", "--property=" + fields, name],
                            capture_output=True, text=True, check=True, timeout=3)
    lines = result.stdout.splitlines()
    props = dict(line.split("=", 1) for line in lines)
    require(len(lines) == len(props) and set(props) == set(fields.split(",")), "invalid slice properties")
    path = Path(props["ControlGroup"])
    require(path.anchor == "/" and ".." not in path.parts and path.name == name
            and props["Id"] == name and props["Description"] == marker and props["Transient"] == "yes"
            and props["ActiveState"] == "active" and props["StopWhenUnneeded"] == "no"
            and re.fullmatch(r"[0-9a-f]{32}", props["InvocationID"]),
            "unconfirmed temporary slice")
    group = ROOT / path.relative_to("/")
    info = group.stat()
    return Slice(name, marker, group, props["InvocationID"], info.st_dev, info.st_ino)


def create_slice(name):
    # StartTransientUnit rejects existing units. Implicit creation through
    # systemd-run --slice alone could reuse someone else's empty slice.
    marker = "GeoX memory probe " + secrets.token_hex(16)
    subprocess.run([
        "/usr/bin/busctl", "--user", "call", "org.freedesktop.systemd1", "/org/freedesktop/systemd1",
        "org.freedesktop.systemd1.Manager", "StartTransientUnit", "ssa(sv)a(sa(sv))", name, "fail",
        "2", "Description", "s", marker, "MemoryAccounting", "b", "true", "0",
    ], capture_output=True, check=True, timeout=3)
    return inspect_slice(name, marker)


def require_empty(group):
    require(counters((group / "cgroup.events").read_text()).get("populated") == 0
            and not any(entry.is_dir() for entry in group.iterdir()), "slice is not empty")


def stop_slice(owned):
    # A systemd stop on a populated slice would also stop its dependents.
    require(inspect_slice(owned.name, owned.marker) == owned, "slice replaced")
    require_empty(owned.group)
    subprocess.run([*CONTROL, "stop", owned.name], capture_output=True, check=True, timeout=5)
    confirm_removed(owned.group)


def slice_events(group):
    local = counters((group / "memory.events.local").read_text())
    total = counters((group / "memory.events").read_text())
    require(all(local.get(k) == 0 and k in total for k in OOM_EVENTS),
            "missing counters or local slice pressure")
    return {k: total[k] for k in OOM_EVENTS}


def start_memory(group, owned):
    require(inspect_slice(owned.name, owned.marker) == owned, "slice replaced")
    parent = owned.group
    require(parent == group.parent and {p for p in parent.iterdir() if p.is_dir()} == {group}
            and not any(p.is_dir() for p in group.iterdir()), "unexpected slice membership")
    require((parent / "memory.max").read_text().strip() == "max"
            and (parent / "memory.oom.group").read_text().strip() == "0", "unexpected slice limit")
    require(not any(slice_events(parent).values()) and not any(slice_events(group).values()),
            "nonzero initial memory events")
    return parent.stat()


def finish_memory(parent, identity):
    # The service's files may already give ENODEV. The kernel increments
    # hierarchical counters directly on the parent at each event.
    require(os.path.samestat(parent.stat(), identity), "slice replaced")
    require_empty(parent)
    delta = slice_events(parent)
    require(min(delta.values()) > 0, "missing hierarchical group OOM evidence")
    return delta


def confirm_removed(group):
    for _ in range(30):
        try:
            group.stat()
        except FileNotFoundError:
            return
        time.sleep(0.1)
    raise RuntimeError("service cgroup remains")


def launch(case):
    token = secrets.token_hex(16)
    unit = f"geox-enforcement-{token}.service"
    marker = "GeoX enforcement " + secrets.token_hex(16)
    if case != "memory":
        return launch_service(case, unit, marker)
    check_mount(Path("/proc/self/mountinfo").read_text())
    name = f"geoxoom{token}.slice"
    owned = None
    try:
        owned = create_slice(name)
        require_empty(owned.group)
        report = launch_service(case, unit, marker, owned)
    except BaseException:
        if owned is None:
            print(f"Could not confirm ownership of {name}", file=sys.stderr)
            raise
        try:
            stop_slice(owned)
        except (RuntimeError, OSError, subprocess.SubprocessError, KeyError, ValueError):
            print(f"Could not confirm removal of {name}", file=sys.stderr)
        raise
    stop_slice(owned)
    return dict(report, slice_removed=True)


def launch_service(case, unit, marker, owned=None):
    report = dict(case=case, controls=LIMITS)
    started = time.monotonic()
    with subprocess.Popen(command(case, unit, marker, owned.name if owned else None), stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0,
                          env=dict(os.environ, LC_ALL="C", SYSTEMD_COLORS="0")) as client:
        try:
            parent, child = map(int, line(client.stdout))
            group = group_of(parent, unit)
            require(group_of(child, unit) == group, "child escaped service")
            verify(group, {parent, child})
            if case == "memory":
                identity = start_memory(group, owned)
            elif case == "cpu":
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
            if case == "memory":
                report["memory_events_slice"] = finish_memory(group.parent, identity)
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


def parse_args(argv):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    modes = parser.add_mutually_exclusive_group(required=True)
    modes.add_argument("--live", action="store_true")
    modes.add_argument("--inside", nargs=2, help=argparse.SUPPRESS)
    return parser.parse_args(argv)


if __name__ == "__main__":
    args = parse_args(sys.argv[1:])
    if args.inside:
        job, name = args.inside
        require(job in CASES and name.startswith("geox-enforcement-"), "unknown service")
        workload(job, name)
    else:
        signal.signal(signal.SIGTERM, interrupted)
        signal.signal(signal.SIGHUP, interrupted)
        for job in CASES:
            try:
                print(json.dumps(launch(job), sort_keys=True), flush=True)
            except (RuntimeError, OSError, subprocess.SubprocessError, ValueError, KeyError) as err:
                sys.exit(f"{job} check failed ({err})")
