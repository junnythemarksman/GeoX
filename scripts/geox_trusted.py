"""Trusted-local manager for the installed GeoX run and preview commands.

From a stable, dedicated project volume, use a matching private installation:
  /usr/bin/python3 -I -B /checkout/scripts/geox_trusted.py --live /prefix -- preview main.geox --limit 1 --json

Use scripts/install-linux.py from this checkout and verify the prefix's
SHA256SUMS before use. This path trusts the matching installed engine,
worker and DuckDB. A transient user slice covers the manager and relay,
its systemd clients, admission client, observer, sandbox and engine. Initial
dispatch and scope setup, the OS service manager and caller redirections
are outside. No provisioning or fallback. Exit 125
means completion is uncertain. Check the destination before retrying a run.
"""

import json
import os
from pathlib import Path
import resource
import secrets
import signal
import stat
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import geox_bounded as bounded
import geox_preview_entry as entry
from check_aggregate_parent import members, membership, wait_for_empty_workload
from check_trusted_launcher import expect, main_pid, namespace, reading, send
from geox_bounded import require

MAX_FRAME = bounded.LIMIT + 4096
MAX_USAGE = 4096


def manager_scope(unit):
    require(unit.startswith("geox-job-"))
    service = bounded.service_group(unit)
    return service.with_name(service.stem + ".scope")


def scope_command(unit):
    # Create both units in one transaction. No project arguments, data or
    # environment strings go to busctl. StopWhenUnneeded retires the slice
    # once both the manager scope and the execution service disappear.
    scope = manager_scope(unit)
    # Request the same controls on the scope so systemd enables all three
    # controllers below the slice even before the service exists.
    limits = [
        "MemoryMax", "t", bounded.PARENT["memory.max"], "MemorySwapMax", "t", "0",
        "CPUQuotaPerSecUSec", "t", "1000000", "CPUQuotaPeriodUSec", "t", "100000",
        "TasksMax", "t", bounded.PARENT["pids.max"],
    ]
    return [
        "/usr/bin/busctl", "--user", "--timeout=3", "call", "org.freedesktop.systemd1",
        "/org/freedesktop/systemd1", "org.freedesktop.systemd1.Manager", "StartTransientUnit",
        "ssa(sv)a(sa(sv))", scope.name, "fail", "10", "PIDs", "au", "1", str(os.getpid()),
        "Slice", "s", scope.parent.name, "RuntimeMaxUSec", "t", "75000000",
        "TimeoutStopUSec", "t", "2000000", "KillMode", "s", "control-group",
        *limits, "1", scope.parent.name, "6", *limits, "StopWhenUnneeded", "b", "true",
    ]


def check_scope(unit, runner=None):
    scope = manager_scope(unit)
    envelope = scope.parent
    groups = {scope}
    pids = {os.getpid()}
    if runner is not None:
        groups.add(bounded.service_group(unit))
        require(runner > 0 and runner != os.getpid())
        pids.add(runner)
    require(not members(envelope) and {p for p in envelope.iterdir() if p.is_dir()} == groups)
    require(not any(p.is_dir() for p in scope.iterdir()) and members(scope) == pids)
    for pid in pids:
        membership(pid, scope)
    bounded.check_limits(scope, bounded.PARENT)
    bounded.check_limits(envelope, bounded.PARENT)
    require(bounded.CONTROLLERS <= set((envelope / "cgroup.subtree_control").read_text().split()))


def start_manager(prefix, argv):
    unit = "geox-job-" + secrets.token_hex(16) + ".service"
    scope = manager_scope(unit)
    status, _ = bounded.capture(scope_command(unit), 4, 256)
    require(status == 0)
    # The reply acknowledges a queued job. Wait for actual process placement.
    deadline = time.monotonic() + 3
    expected = f"0::/{scope.relative_to(bounded.ROOT)}\n"
    while Path("/proc/self/cgroup").read_text() != expected:
        require(time.monotonic() < deadline)
        time.sleep(.01)
    check_scope(unit)
    # A migration alone leaves the old interpreter's pages charged to the
    # caller. Replace it before opening the project or submitting any job.
    os.execv("/usr/bin/python3", ["/usr/bin/python3", "-I", "-B", str(Path(__file__).resolve()),
                                 "--manager", unit, prefix, "--", *argv])
    raise RuntimeError("manager exec returned")


def report_format(argv):
    end = argv.index("--") if "--" in argv else len(argv)
    return "json" if "--json" in argv[:end] else "text"


def job(prefix, argv):
    # Run only in the contained client. No dispatch to static commands or an
    # installed entry point that would start a second, independent service.
    require(prefix.is_absolute() and all(os.fsencode(a) == a.encode() for a in argv))
    end = argv.index("--") if "--" in argv else len(argv)
    words = [arg for arg in argv[:end] if arg != "--json"]
    require(words and words[0] in ("preview", "run"))
    options = entry.parse_job(words[0], words[1:], argv[end + 1:])
    options.report_format = report_format(argv)
    options.geox = prefix / "libexec/geox/geox"
    options.libduckdb = prefix / "lib/libduckdb.so"
    bounded.check_install(options)
    return options, bounded.arguments(options)


def check_tree(parent, client, observer=None):
    roles = {"client": client}
    if observer is not None:
        roles.update(observer=observer, workload=None)
        require(bounded.CONTROLLERS <= set((parent / "cgroup.subtree_control").read_text().split()))
        bounded.check_limits(parent / "workload", bounded.WORKLOAD)
    require(not members(parent) and {p.name for p in parent.iterdir() if p.is_dir()} == roles.keys())
    require(bounded.CONTROLLERS <= set((parent / "cgroup.controllers").read_text().split()))
    bounded.check_limits(parent, bounded.PARENT)
    for name, pid in roles.items():
        group = parent / name
        require(not any(p.is_dir() for p in group.iterdir()))
        require(members(group) == (set() if pid is None else {pid}))
        require(bounded.counters(group / "cgroup.events").get("populated") == int(pid is not None))
        if pid is not None:
            require(pid > 0 and namespace(pid) == namespace())
            membership(pid, group)


def frame(unit, phase):
    return f"{unit} {phase}\n".encode()


def usage_reply(unit, fmt, error):
    # The contained client can refuse malformed input without an observer
    # or workload. Keep the service live for the manager's ownership checks.
    parent = bounded.service_group(unit)
    group = "/" + str(parent.relative_to(bounded.ROOT))
    data = (entry.usage_message(str(error), fmt == "json") + "\n").encode()
    if fmt == "json":
        bounded.check_report("run", 2, data)
    reply = f"{group}\n2 {fmt} {len(data)}\n".encode() + data
    require(len(reply) <= MAX_USAGE and data.count(b"\n") == 1)
    send(1, frame(unit, "ready") + frame(unit, "usage"))
    expect(0, frame(unit, "ack usage"), time.monotonic() + 5)
    bounded.write_report(reply)


def observer_process(parent, unit, identity, project, options, args, reader, writer):
    # This fork inherits the service limits. The workload receives its own
    # pipes via bounded.capture and cannot write to the manager's control pipe.
    os.close(reader)
    control = os.dup(1)
    os.dup2(writer, 1)
    os.close(writer)
    (parent / "observer/cgroup.procs").write_text("0")

    def gate(phase):
        check_tree(parent, os.getppid(), os.getpid())
        send(control, frame(unit, phase))
        expect(0, frame(unit, "ack " + phase), time.monotonic() + 5)

    bounded.observe(unit, identity, project, str(entry.MAX_DEVICE_BYTES), options.geox,
                    options.libduckdb, options.report_format, *args, gate=gate)


def client(unit, identity, project, prefix, argv):
    parent = bounded.service_group(unit)
    require(all(stat.S_ISFIFO(os.fstat(fd).st_mode) for fd in (0, 1)))
    require(resource.getrlimit(resource.RLIMIT_CORE) == (0, 0))
    bounded.check_report_timer()
    bounded.check_core()
    check_tree(parent, os.getpid())
    require(not (parent / "cgroup.subtree_control").read_text().strip())
    try:
        options, args = job(Path(prefix), argv)
    except entry.UsageError as error:
        return usage_reply(unit, report_format(argv), error)
    fd = os.open(project, os.O_DIRECTORY | os.O_NOFOLLOW | os.O_PATH)
    try:
        require(json.dumps(bounded.directory_identity(fd)) == identity)
        observer = parent / "observer"
        observer.mkdir()
        original = observer.stat()
        reader, writer = os.pipe()
        pid = os.fork()
        if pid == 0:
            try:
                observer_process(parent, unit, identity, project, options, args, reader, writer)
            except BaseException:
                os._exit(125)
            os._exit(0)
        os.close(writer)
        with os.fdopen(reader, "rb", buffering=0):
            raw = bounded.read_pipe(reader, time.monotonic() + 45, MAX_FRAME)
        require(os.waitpid(pid, 0) == (pid, 0))
        wait_for_empty_workload(observer)
        require(os.path.samestat(original, observer.stat()))
        observer.rmdir()
        check_tree(parent, os.getpid())
        bounded.check_sample(bounded.sample(parent))
        require(json.dumps(bounded.directory_identity(fd)) == identity)
        _, code, data = bounded.unpack(raw, unit, options.report_format)
        if options.report_format == "json":
            bounded.check_report(options.mode, code, data)
        send(1, frame(unit, "complete"))
        expect(0, frame(unit, "ack complete"), time.monotonic() + 5)
        bounded.write_report(raw)
    finally:
        os.close(fd)


def accounting(group, previous=None, *, active=False):
    values = reading(group)
    for name in ("memory.events", "memory.events.local"):
        require(all(values[name][key] == 0 for key in ("oom", "oom_kill", "oom_group_kill")))
    if previous is not None:
        require(values["memory.peak"] >= previous["memory.peak"] and values["memory.peak"] > 0)
        for name in ("cpu.stat", "memory.events", "memory.events.local"):
            require(all(values[name][key] >= old for key, old in previous[name].items()))
        if active:
            require(values["cpu.stat"]["usage_usec"] > previous["cpu.stat"]["usage_usec"])
    return values


def receive_report(process, deadline, unit, fmt, *, usage=False):
    limit = MAX_USAGE if usage else MAX_FRAME
    raw = bounded.read_pipe(process.stdout.fileno(), deadline, limit)
    require(process.wait(timeout=max(0, deadline - time.monotonic())) == 0)
    group, code, data = bounded.unpack(raw, unit, fmt)
    if usage:
        require(code == 2 and data.count(b"\n") == 1)
    bounded.confirm_removed(group)
    return code, data


def monitor(process, deadline, unit, pid, fmt):
    parent = bounded.service_group(unit)
    check_scope(unit, process.pid)
    leaf = parent / "workload"
    reader, writer = process.stdout.fileno(), process.stdin.fileno()
    if {p.name for p in parent.iterdir() if p.is_dir()} == {"client"}:
        expect(reader, frame(unit, "usage"), deadline)
        check_tree(parent, pid)
        require(not (parent / "cgroup.subtree_control").read_text().strip())
        bounded.check_sample(bounded.sample(parent))
        accounting(parent)
        send(writer, frame(unit, "ack usage"))
        return receive_report(process, deadline, unit, fmt, usage=True)
    observer, = members(parent / "observer")
    check_tree(parent, pid, observer)
    identities = {group: group.stat() for group in (parent, parent / "client", parent / "observer", leaf)}
    before = {group: accounting(group) for group in (parent, leaf)}
    send(writer, frame(unit, "ack ready"))
    expect(reader, frame(unit, "drained"), deadline)
    check_scope(unit, process.pid)
    check_tree(parent, pid, observer)
    require(all(os.path.samestat(old, group.stat()) for group, old in identities.items()))
    workload = accounting(leaf, before[leaf], active=True)
    total = accounting(parent, before[parent], active=True)
    require(total["memory.peak"] >= workload["memory.peak"]
            and total["cpu.stat"]["usage_usec"] >= workload["cpu.stat"]["usage_usec"])
    send(writer, frame(unit, "ack drained"))
    expect(reader, frame(unit, "complete"), deadline)
    check_tree(parent, pid)
    require(all(os.path.samestat(identities[group], group.stat()) for group in (parent, parent / "client")))
    accounting(parent, total)
    send(writer, frame(unit, "ack complete"))
    return receive_report(process, deadline, unit, fmt)


def supervise(unit, identity, project, prefix, argv):
    marker = "GeoX trusted " + secrets.token_hex(16)
    parent = bounded.service_group(unit)
    command = [*bounded.service_command(unit, marker, "client"), Path(__file__).resolve(),
               "--client", unit, json.dumps(identity), project, prefix, *argv]
    deadline = time.monotonic() + 55
    pid = None
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.DEVNULL, bufsize=0) as process:
        try:
            expect(process.stdout.fileno(), frame(unit, "ready"), deadline)
            pid = main_pid(unit, marker, parent)
            return monitor(process, deadline, unit, pid, report_format(argv))
        except BaseException:
            try:
                active = main_pid(unit, marker, parent)
                require(pid is None or active == pid)
                code, _ = bounded.capture([*bounded.CONTROL, "stop", unit], 6, 1024)
                require(code == 0)
                bounded.confirm_removed(parent)
            except (OSError, ValueError, KeyError, RuntimeError, subprocess.SubprocessError):
                try:
                    bounded.confirm_removed(parent)
                except (OSError, ValueError, RuntimeError):
                    bounded.warn("Service shutdown unconfirmed for " + unit)
            finally:
                try:
                    if process.poll() is None:
                        process.kill()
                except OSError:
                    bounded.warn("Could not terminate systemd-run for " + unit)
            raise


def launch(unit, prefix, argv):
    bounded.check_report_timer()
    bounded.check_core()
    check_scope(unit)
    scope = manager_scope(unit)
    identities = {path: path.stat() for path in (scope, scope.parent)}
    before = accounting(scope.parent)
    project = Path.cwd()
    fd = os.open(".", os.O_DIRECTORY | os.O_NOFOLLOW | os.O_PATH)
    try:
        identity = bounded.directory_identity(fd)
        result = supervise(unit, identity, project, prefix, argv)
        check_scope(unit)
        require(all(os.path.samestat(old, path.stat()) for path, old in identities.items()))
        accounting(scope.parent, before, active=True)
        info = os.lstat(project)
        require([info.st_dev, info.st_ino] == identity[:2] and bounded.directory_identity(fd) == identity)
        return result
    finally:
        os.close(fd)


def main(argv):
    signal.signal(signal.SIGHUP, bounded.interrupted)
    signal.signal(signal.SIGTERM, bounded.interrupted)
    signal.signal(signal.SIGINT, bounded.interrupted)
    if argv[:1] == ["--client"] and len(argv) >= 6:
        client(*argv[1:5], argv[5:])
        return 0
    # Only the installed entry dispatches --live. The internal re-exec must
    # independently verify the exact scope and limits before touching data.
    if len(argv) >= 4 and argv[0] == "--live" and argv[2] == "--" and Path(argv[1]).is_absolute():
        resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
        bounded.check_report_timer()
        bounded.check_core()
        return start_manager(argv[1], argv[3:])
    if len(argv) < 5 or argv[0] != "--manager" or argv[3] != "--" or not Path(argv[2]).is_absolute():
        bounded.warn(__doc__)
        return 2
    require(resource.getrlimit(resource.RLIMIT_CORE) == (0, 0))
    code, data = launch(argv[1], argv[2], argv[4:])
    bounded.write_report(data, fd=2 if code and report_format(argv[4:]) == "text" else 1)
    return code


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except (KeyboardInterrupt, OSError, KeyError, ValueError, RuntimeError, entry.UsageError,
            subprocess.SubprocessError):
        bounded.warn("Bounded job unavailable or incomplete. Check for a committed file.")
        sys.exit(125)
