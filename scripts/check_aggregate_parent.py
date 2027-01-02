"""Experimental Linux cgroup v2 proof for a rootless systemd 255 user manager.

Run with --live only on a disposable host with spare memory. Two fresh
services exercise a shared resource cap over an observer and two synthetic
processes. The second deliberately triggers a 32 MiB workload group OOM.
All controller writes are confined to that service's delegated subtree.
The caller and systemd clients are outside. No GeoX execution, storage
enforcement, production launcher or release verification is demonstrated.
"""

import argparse
import json
import os
from pathlib import Path
import re
import secrets
import signal
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from geox_bounded import confirm_removed, counters, interrupted, stop

ROOT = Path("/sys/fs/cgroup")
CASES = ("positive", "group-oom")
CONTROLLERS = {"cpu", "memory", "pids"}
PARENT = {"memory.max": str(512 << 20), "memory.swap.max": "0", "memory.oom.group": "0",
          "cpu.max": "100000 100000", "pids.max": "64"}
WORKLOAD = {**PARENT, "memory.max": str(32 << 20), "memory.oom.group": "1", "pids.max": "8"}
EVENTS = ("max", "oom", "oom_kill", "oom_group_kill")


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def service_path(unit):
    require(re.fullmatch(r"geox-aggregate-[0-9a-f]{32}\.service", unit), "unexpected unit")
    uid = os.getuid()
    return ROOT / "user.slice" / f"user-{uid}.slice" / f"user@{uid}.service" / "app.slice" / unit


def membership(pid, group):
    expected = f"0::/{group.relative_to(ROOT)}\n"
    require(Path(f"/proc/{pid}/cgroup").read_text() == expected, "unexpected process membership")


def members(group):
    return {int(pid) for pid in (group / "cgroup.procs").read_text().split()}


def wait_for_empty_workload(leaf):
    # Reaping both children can precede the last cgroup exit update. Allow
    # only the accounting to catch up, never a visible process to exit.
    deadline = time.monotonic() + 0.25
    while time.monotonic() < deadline:
        require(not members(leaf), "workload still has members")
        populated = counters(leaf / "cgroup.events").get("populated")
        require(populated in (0, 1), "invalid workload population")
        if populated == 0:
            return
        time.sleep(0.005)
    raise RuntimeError("workload still populated")


def controls(group, expected):
    for key, value in expected.items():
        require((group / key).read_text().strip() == value, f"unexpected {group.name}/{key}")


def check_parent(parent):
    observer = parent / "observer"
    membership("self", observer)
    require(members(observer) == {os.getpid()} and not members(parent), "unexpected observer")
    controls(parent, PARENT)
    require(CONTROLLERS <= set((parent / "cgroup.controllers").read_text().split()),
            "missing delegation")


def snapshot(group):
    local = counters(group / "memory.events.local")
    cpu = counters(group / "cpu.stat")
    peak = int((group / "memory.peak").read_text())
    # Charges made before the children moved can remain on the observer.
    require(peak >= 0 and counters(group / "pids.events")["max"] == 0, "bad peak or task limit")
    return dict(memory_peak_bytes=peak, cpu_usec=cpu["usage_usec"],
                memory_events_local={key: local[key] for key in EVENTS})


def check_result(case, codes, before, after):
    require(isinstance(codes, list) and len(codes) == 2 and all(type(code) is int for code in codes),
            "invalid child exits")
    require(after["memory_peak_bytes"] > 0, "no workload memory observed")
    require(after["cpu_usec"] > before["cpu_usec"], "no CPU use observed")
    old, new = before["memory_events_local"], after["memory_events_local"]
    require(all(old[k] == 0 for k in EVENTS), "expected fresh workload")
    if case == "positive":
        require(codes == [0, 0] and old == new, "unexpected positive result")
    else:
        require(case == "group-oom" and codes == [-signal.SIGKILL] * 2
                and all(new[k] > 0 for k in EVENTS), "missing workload group OOM evidence")


def check_reading(data):
    require(isinstance(data, dict) and data.keys() == {"cpu_usec", "memory_peak_bytes",
                                                       "memory_events_local"}, "invalid reading")
    events = data["memory_events_local"]
    require(isinstance(events, dict) and events.keys() == set(EVENTS), "invalid memory events")
    require(all(type(v) is int and 0 <= v < 2**64
                for v in (data["cpu_usec"], data["memory_peak_bytes"], *events.values())),
            "invalid counter")


def check_observations(case, codes, before, after, parent_before, parent):
    for reading in (before, after, parent_before, parent):
        check_reading(reading)
    check_result(case, codes, before, after)
    for total, leaf in ((parent_before, before), (parent, after)):
        require(not any(total["memory_events_local"].values()), "unexpected parent events")
        require(total["memory_peak_bytes"] >= leaf["memory_peak_bytes"]
                and total["cpu_usec"] >= leaf["cpu_usec"], "inconsistent parent accounting")
    require(parent["cpu_usec"] > parent_before["cpu_usec"]
            and parent["memory_peak_bytes"] >= parent_before["memory_peak_bytes"]
            and after["memory_peak_bytes"] >= before["memory_peak_bytes"], "invalid deltas")


def parse_reply(case, raw):
    def unique(pairs):
        fields = dict(pairs)
        require(len(fields) == len(pairs), "duplicate observer field")
        return fields

    require(0 < len(raw) <= 4096 and raw.endswith(b"\n") and raw.count(b"\n") == 1,
            "invalid observer frame")
    report = json.loads(raw.decode(), object_pairs_hook=unique)
    fields = {"case", "child_exits", "parent", "parent_before", "workload", "workload_before",
              "parent_limits", "workload_limits", "workload_empty"}
    require(isinstance(report, dict) and report.keys() == fields and report["case"] == case
            and report["workload_empty"] is True and report["parent_limits"] == PARENT
            and report["workload_limits"] == WORKLOAD, "unexpected observer reply")
    check_observations(case, report["child_exits"], report["workload_before"], report["workload"],
                       report["parent_before"], report["parent"])
    return report


# Move only this child in the delegated tree. Do no probe work until the
# observer has independently checked both memberships and the live controls.
CHILD = """
import os, sys, time
with open(sys.argv[1], "w") as target:
    target.write("0")
if os.read(0, 1) != b"G":
    sys.exit(2)
if sys.argv[2] == "positive":
    data = bytearray(2 << 20)
    end = time.process_time() + 0.1
    while time.process_time() < end:
        pass
    sys.exit(0)
if sys.argv[3] == "0":
    blocks = [bytearray(1 << 20) for _ in range(48)]
else:
    time.sleep(4)
sys.exit(3)
"""


def run_children(case, parent, leaf):
    children = []
    try:
        for role in ("0", "1"):
            children.append(subprocess.Popen(
                ["/usr/bin/python3", "-I", "-B", "-c", CHILD, leaf / "cgroup.procs", case, role],
                stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, bufsize=0))
        pids = {child.pid for child in children}
        deadline = time.monotonic() + 3
        while members(leaf) != pids:
            require(time.monotonic() < deadline and all(c.poll() is None for c in children),
                    "children failed to enter workload")
            time.sleep(0.01)
        for pid in pids:
            membership(pid, leaf)
        check_parent(parent)
        controls(leaf, WORKLOAD)
        before = snapshot(leaf)
        parent_before = snapshot(parent)
        require(not any(before["memory_events_local"].values()), "workload already under pressure")
        # Release the passive peer first. Both must die on a group OOM.
        for child in reversed(children):
            require(child.stdin.write(b"G") == 1, "child release failed")
        codes = [child.wait(timeout=6) for child in children]
        wait_for_empty_workload(leaf)
        controls(leaf, WORKLOAD)
        check_parent(parent)
        after, total = snapshot(leaf), snapshot(parent)
        check_observations(case, codes, before, after, parent_before, total)
        return dict(case=case, child_exits=codes, parent=total, workload=after,
                    parent_before=parent_before, workload_before=before,
                    parent_limits=PARENT, workload_limits=WORKLOAD, workload_empty=True)
    finally:
        for child in children:
            child.stdin.close()
            if child.poll() is None:
                child.kill()
            child.wait(timeout=2)


def observe(case, unit):
    require(case in CASES, "unknown case")
    parent = service_path(unit)
    check_parent(parent)
    require(not (parent / "cgroup.subtree_control").read_text().strip()
            and {p.name for p in parent.iterdir() if p.is_dir()} == {"observer"},
            "expected a fresh delegated subtree")
    (parent / "cgroup.subtree_control").write_text("+cpu +memory +pids")
    require(CONTROLLERS <= set((parent / "cgroup.subtree_control").read_text().split()),
            "subtree controllers unavailable")
    leaf = parent / "workload"
    leaf.mkdir()
    try:
        for key, value in WORKLOAD.items():
            (leaf / key).write_text(value)
        controls(leaf, WORKLOAD)
        return run_children(case, parent, leaf)
    finally:
        # Never recurse or remove an existing group. The service manager
        # handles the service and its remaining descendants on failure.
        leaf.rmdir()


def command(case, unit, marker):
    return [
        "/usr/bin/systemd-run", "--user", "--service-type=exec", "--quiet", "--pipe",
        "--wait", "--collect", "--expand-environment=no", "--unit=" + unit,
        "--description=" + marker, "-p", "Delegate=cpu memory pids", "-p", "DelegateSubgroup=observer",
        "-p", "MemoryMax=512M", "-p", "MemorySwapMax=0", "-p", "OOMPolicy=continue",
        "-p", "CPUQuota=100%", "-p", "CPUQuotaPeriodSec=100ms", "-p", "TasksMax=64",
        "-p", "RuntimeMaxSec=15s", "-p", "TimeoutStopSec=2s", "-p", "KillMode=control-group",
        "-p", "LimitCORE=0", "--", "/usr/bin/python3", "-I", "-B", str(Path(__file__).resolve()),
        "--observer", case, unit,
    ]


def launch(case):
    unit = f"geox-aggregate-{secrets.token_hex(16)}.service"
    marker = "GeoX aggregate " + secrets.token_hex(16)
    parent = service_path(unit)
    try:
        result = subprocess.run(command(case, unit, marker), stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, timeout=22, check=True)
        report = parse_reply(case, result.stdout)
        confirm_removed(parent)
        return dict(report, service_removed=True, experimental=True)
    except BaseException:
        try:
            stop(unit, marker)
        except (OSError, RuntimeError, ValueError, subprocess.SubprocessError):
            # --collect may already have unloaded a failed service.
            try:
                confirm_removed(parent)
            except (OSError, RuntimeError):
                print("Service shutdown unconfirmed for", unit, file=sys.stderr)
        raise


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--live", action="store_true")
    mode.add_argument("--observer", nargs=2, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.observer:
        print(json.dumps(observe(*args.observer)), flush=True)
        return
    signal.signal(signal.SIGHUP, interrupted)
    signal.signal(signal.SIGTERM, interrupted)
    for case in CASES:
        print(json.dumps(launch(case), sort_keys=True), flush=True)


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError, ValueError, KeyError, subprocess.SubprocessError) as error:
        sys.exit(f"Aggregate proof failed ({error})")
