"""Opt-in synthetic launcher for a trusted Linux user systemd 255 manager.

Use --live only on a disposable host with spare memory. The client starts in
a new delegated service and supervises an observer and two synthetic tasks.
One case forces a group OOM inside a 32 MiB workload. All cgroup writes stay
within the new service. The trusted launcher, systemd and management commands
remain outside. This does not run GeoX, access a project or enforce disk space.
"""

import argparse
import json
import os
from pathlib import Path
import resource
import secrets
import select
import signal
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_aggregate_parent as aggregate
import geox_bounded as bounded
from check_aggregate_parent import members, membership, require, service_path

CASES = ("positive", "group-oom", "cancel")
EXITS = {"positive": [0, 0], "group-oom": [-signal.SIGKILL] * 2}
READY = b"ready\n"
RECEIPT = b"client complete\n"


def namespace(pid="self"):
    info = os.stat(f"/proc/{pid}/ns/mnt")
    return f"{info.st_dev}:{info.st_ino}"


def command(case, unit, marker):
    require(case in CASES, "unknown case")
    service_path(unit)
    return [
        "/usr/bin/systemd-run", "--user", "--service-type=exec", "--quiet", "--pipe", "--wait",
        "--collect", "--expand-environment=no", "--unit=" + unit, "--description=" + marker,
        "-p", "Delegate=cpu memory pids", "-p", "DelegateSubgroup=client",
        "-p", "MemoryMax=512M", "-p", "MemorySwapMax=0", "-p", "OOMPolicy=continue",
        "-p", "CPUQuota=100%", "-p", "CPUQuotaPeriodSec=100ms", "-p", "TasksMax=64",
        "-p", "RuntimeMaxSec=15s", "-p", "TimeoutStopSec=2s", "-p", "KillMode=control-group",
        "-p", "LimitCORE=0", "--", "/usr/bin/python3", "-I", "-B", str(Path(__file__).resolve()),
        "--live", "--client", case, unit, namespace(),
    ]


def check_tree(parent, client, observer=None, children=()):
    """Check the complete tree from either side of the service boundary."""
    expected = {"client": {client}}
    if observer is not None:
        expected.update(observer={observer}, workload=set(children))
    require(not members(parent) and {p.name for p in parent.iterdir() if p.is_dir()} == expected.keys(),
            "unexpected service tree")
    bounded.check_limits(parent, bounded.PARENT)
    require(bounded.CONTROLLERS <= set((parent / "cgroup.controllers").read_text().split()),
            "missing controllers")
    if observer is not None:
        require(bounded.CONTROLLERS <= set((parent / "cgroup.subtree_control").read_text().split()),
                "incomplete delegation")
        bounded.check_limits(parent / "workload", aggregate.WORKLOAD)
    for name, pids in expected.items():
        group = parent / name
        require(members(group) == pids and not any(p.is_dir() for p in group.iterdir()),
                f"unexpected {name} membership")
        require(bounded.counters(group / "cgroup.events").get("populated") == int(bool(pids)),
                f"unexpected {name} population")
        for pid in pids:
            membership(pid, group)
            require(namespace(pid) == namespace(), "different mount namespace")


def reading(group):
    result = {key: bounded.counters(group / key) for key in
              ("memory.events", "memory.events.local", "cpu.stat", "pids.events")}
    result["memory.peak"] = int((group / "memory.peak").read_text())
    require(result["pids.events"].get("max") == 0 and result["memory.peak"] >= 0
            and {"usage_usec", "nr_throttled", "throttled_usec"} <= result["cpu.stat"].keys(),
            "incomplete accounting or task exhaustion")
    for key in ("memory.events", "memory.events.local"):
        require(set(aggregate.EVENTS) <= result[key].keys(), "missing memory counters")
    return result


def snapshot(parent):
    return {"workload": reading(parent / "workload"), "parent": reading(parent)}


def check_events(sample, case):
    for role in ("parent", "workload"):
        for key in ("memory.events", "memory.events.local"):
            expect_oom = case == "group-oom" and (role == "workload" or key == "memory.events")
            for name in aggregate.EVENTS:
                value = sample[role][key][name]
                require(value > 0 if expect_oom else value == 0, f"unexpected {role} {key} {name}")
    for name in aggregate.EVENTS:
        require(sample["parent"]["memory.events"][name]
                == sample["workload"]["memory.events"][name]
                == sample["workload"]["memory.events.local"][name],
                "inconsistent workload memory events")


def validate(case, codes, before, after):
    require(codes == EXITS[case], "unexpected workload exits")
    check_events(before, "positive")
    check_events(after, case)
    for role in ("parent", "workload"):
        old, new = before[role], after[role]
        require(new["cpu.stat"]["usage_usec"] > old["cpu.stat"]["usage_usec"]
                and new["memory.peak"] >= old["memory.peak"] and new["memory.peak"] > 0,
                "missing resource deltas")
    for sample in (before, after):
        total, leaf = sample["parent"], sample["workload"]
        require(total["memory.peak"] >= leaf["memory.peak"]
                and total["cpu.stat"]["usage_usec"] >= leaf["cpu.stat"]["usage_usec"],
                "inconsistent aggregate accounting")


def send(fd, data):
    require(os.write(fd, data) == len(data), "short control write")


def expect(fd, data, deadline):
    # All protocol messages are fixed byte strings. Also check EOF explicitly
    # before accepting a result. A partial frame must not reset the deadline.
    while True:
        left = deadline - time.monotonic()
        require(left > 0 and select.select([fd], [], [], left)[0], "control timeout")
        chunk = os.read(fd, max(1, len(data)))
        if not data:
            require(not chunk, "trailing reply")
            return
        require(chunk and data.startswith(chunk), "missing or malformed reply")
        data = data[len(chunk):]
        if not data:
            return


def result_frame(codes):
    return f"exits {codes[0]} {codes[1]}\n".encode()


def observe(case, parent):
    leaf = parent / "workload"
    (parent / "observer" / "cgroup.procs").write_text("0")
    check_tree(parent, os.getppid(), os.getpid())
    children = []
    try:
        for role in ("0", "1"):
            children.append(subprocess.Popen(
                ["/usr/bin/python3", "-I", "-B", "-c", aggregate.CHILD, leaf / "cgroup.procs",
                 case, role], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, bufsize=0))
        pids = {c.pid for c in children}
        deadline = time.monotonic() + 3
        while members(leaf) != pids:
            require(time.monotonic() < deadline and all(c.poll() is None for c in children),
                    "workload failed to enter leaf")
            time.sleep(0.01)
        check_tree(parent, os.getppid(), os.getpid(), pids)
        before = snapshot(parent)
        check_events(before, "positive")
        send(1, READY)
        expect(0, b"G", time.monotonic() + 6)
        require(case in EXITS, "cancellation must not release workload")
        for child in reversed(children):
            send(child.stdin.fileno(), b"G")
        codes = [c.wait(timeout=6) for c in children]
        aggregate.wait_for_empty_workload(leaf)
        check_tree(parent, os.getppid(), os.getpid())
        validate(case, codes, before, snapshot(parent))
        send(1, result_frame(codes))
        # Keep the empty workload available for the independent manager read.
        expect(0, b"A", time.monotonic() + 4)
    finally:
        for child in children:
            child.stdin.close()
            if child.poll() is None:
                child.kill()
            child.wait(timeout=1)


def run_client(case, unit, mount):
    require(case in CASES and namespace() == mount, "wrong case or mount namespace")
    parent = service_path(unit)
    check_tree(parent, os.getpid())
    require(resource.getrlimit(resource.RLIMIT_CORE) == (0, 0), "unexpected core limit")
    control = parent / "cgroup.subtree_control"
    require(not control.read_text().strip(), "subtree already configured")
    control.write_text("+cpu +memory +pids")
    observer, workload = parent / "observer", parent / "workload"
    observer.mkdir()
    workload.mkdir()
    for name, value in aggregate.WORKLOAD.items():
        (workload / name).write_text(value)
    bounded.check_limits(workload, aggregate.WORKLOAD)
    # The observer and task interpreters also start under the service limit.
    # On failure systemd tears down only this service and its descendants.
    pid = os.fork()
    if not pid:
        try:
            observe(case, parent)
        except BaseException:
            os._exit(125)
        os._exit(0)
    require(os.waitpid(pid, 0) == (pid, 0), "observer failed")
    aggregate.wait_for_empty_workload(observer)
    observer.rmdir()
    workload.rmdir()
    check_tree(parent, os.getpid())
    send(1, RECEIPT)
    expect(0, b"F", time.monotonic() + 3)


def main_pid(unit, marker, parent):
    code, raw = bounded.capture([*bounded.CONTROL, "show", "--property=MainPID,Description,"
                                 "ControlGroup,Transient,ActiveState", unit], 3, 4096)
    require(code == 0 and raw.endswith(b"\n"), "incomplete transient service identity")
    fields = raw[:-1].decode("ascii").split("\n")
    info = dict(line.split("=", 1) for line in fields)
    pid = info.pop("MainPID", "")
    require(len(fields) == 5 and pid.isdigit() and not pid.startswith("0") and int(pid) < 2**31
            and info == {
        "Description": marker, "ControlGroup": "/" + str(parent.relative_to(bounded.ROOT)),
        "Transient": "yes", "ActiveState": "active"}, "unconfirmed transient service")
    return int(pid)


def stop_owned(unit, marker, client=None):
    # Never stop a unit that failed our identity check. If the service is
    # already gone, the failure path separately checks the expected cgroup.
    parent = service_path(unit)
    pid = main_pid(unit, marker, parent)
    require(client is None or pid == client, "client replaced")
    code, _ = bounded.capture([*bounded.CONTROL, "stop", unit], 6, 1024)
    require(code == 0, "service stop failed")
    bounded.confirm_removed(parent)


def monitor(case, unit, marker, process, deadline, client):
    parent = service_path(unit)
    reader, writer = process.stdout.fileno(), process.stdin.fileno()
    observer, = members(parent / "observer")
    children = members(parent / "workload")
    require(len(children) == 2, "missing workload")
    check_tree(parent, client, observer, children)
    identities = {p: p.stat() for p in (parent, parent / "client", parent / "observer",
                                       parent / "workload")}
    before = snapshot(parent)
    check_events(before, "positive")
    report = dict(case=case, unit=unit, client=client, observer=observer, workload=sorted(children),
                  before=before, parent_limits=bounded.PARENT, workload_limits=aggregate.WORKLOAD)
    if case == "cancel":
        stop_owned(unit, marker, client)
        report["stopped_before_release"] = True
    else:
        send(writer, b"G")
        expect(reader, result_frame(EXITS[case]), deadline)
        check_tree(parent, client, observer)
        require(all(os.path.samestat(info, p.stat()) for p, info in identities.items()),
                "service groups replaced")
        after = snapshot(parent)
        validate(case, EXITS[case], before, after)
        report.update(after=after, exits=EXITS[case], workload_empty=True)
        send(writer, b"A")
        expect(reader, RECEIPT, deadline)
        check_tree(parent, client)
        require(all(os.path.samestat(identities[p], p.stat()) for p in (parent, parent / "client")),
                "client group replaced")
        final = reading(parent)
        require(final["memory.peak"] >= after["parent"]["memory.peak"]
                and final["cpu.stat"]["usage_usec"] >= after["parent"]["cpu.stat"]["usage_usec"],
                "parent counters declined during teardown")
        check_events(dict(parent=final, workload=after["workload"]), case)
        report["client_only_parent"] = final
        send(writer, b"F")
    expect(reader, b"", deadline)
    require(process.wait(timeout=max(0, deadline - time.monotonic())) == 0, "service failed")
    bounded.confirm_removed(parent)
    return dict(report, service_removed=True, experimental=True)


def launch(case):
    unit = f"geox-aggregate-{secrets.token_hex(16)}.service"
    marker = "GeoX launcher " + secrets.token_hex(16)
    deadline = time.monotonic() + 20
    client = None
    with subprocess.Popen(command(case, unit, marker), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.DEVNULL, bufsize=0) as process:
        try:
            expect(process.stdout.fileno(), READY, deadline)
            client = main_pid(unit, marker, service_path(unit))
            return monitor(case, unit, marker, process, deadline, client)
        except BaseException:
            try:
                stop_owned(unit, marker, client)
            except (OSError, ValueError, KeyError, RuntimeError, subprocess.SubprocessError):
                try:
                    bounded.confirm_removed(service_path(unit))
                except (OSError, ValueError, RuntimeError):
                    bounded.warn("Service shutdown unconfirmed for " + unit)
            finally:
                try:
                    if process.poll() is None:
                        process.kill()
                except OSError:
                    bounded.warn("Could not terminate systemd-run for " + unit)
            raise


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--live", required=True, action="store_true")
    parser.add_argument("--client", nargs=3, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.client:
        run_client(*args.client)
        return
    signal.signal(signal.SIGTERM, bounded.interrupted)
    signal.signal(signal.SIGHUP, bounded.interrupted)
    for case in CASES:
        bounded.write_report((json.dumps(launch(case), sort_keys=True) + "\n").encode())


if __name__ == "__main__":
    try:
        main()
    except (KeyboardInterrupt, ValueError, KeyError, OSError, RuntimeError, subprocess.SubprocessError) as err:
        bounded.warn(f"Trusted launcher check incomplete ({err})")
        sys.exit(125)
