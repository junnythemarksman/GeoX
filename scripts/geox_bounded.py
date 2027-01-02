"""Experimental trusted-local Linux runner. No provisioning or unbounded fallback.

Use /usr/bin/python3 -I -B scripts/geox_bounded.py --project /volume
--max-bytes BYTES --geox /trusted/geox --libduckdb /build/path/libduckdb.so
preview main.geox --limit 1  (or run main.geox --output out/result.json).

Requires a stable dedicated ext4 device with internal journal, trusted host,
user systemd with DelegateSubgroup, bwrap, scripts, project and matching binaries.
The installed trusted launcher places its manager scope and its service
under one limited slice. This module also supports its original
experimental observer-only entry. Capacity bounds
live space and CPUQuota limits bandwidth. Caller redirection, system logs,
initial scope setup and backing-store overhead are outside the job. This
script returns JSON. Installed callers can request text inside the service.
Final delivery has a separate five-second timeout for interruptible writes.
The single-threaded launcher needs an unused, unblocked real-time alarm.
Exit 125 means the supervisor could not confirm completion. A complete file
can survive a failure after linking and a partial report may have been sent.
Never assume a failed run can be retried.
No crash durability or hostile multi-user guarantee. Needs live validation.
"""

import argparse
import json
import os
from pathlib import Path
import re
import resource
import secrets
import select
import signal
import stat
import subprocess
import sys
import time
from types import SimpleNamespace

ROOT = Path("/sys/fs/cgroup")
LIMIT = 8 << 20
REPORT_SECONDS = 5
CONTROLLERS = {"cpu", "memory", "pids"}
PARENT = {"memory.max": str(512 << 20), "memory.swap.max": "0",
          "memory.oom.group": "0", "cpu.max": "100000 100000", "pids.max": "64"}
# Leave room for the observer to inspect the leaf after a group OOM.
WORKLOAD = {**PARENT, "memory.max": str(448 << 20), "memory.oom.group": "1", "pids.max": "56"}
CONTROL = ["/usr/bin/systemctl", "--user", "--no-ask-password"]


def require(ok):
    if not ok:
        raise ValueError("bounded job check failed")


def warn(message):
    # stderr may share a closed or full pipe with stdout. Never let a
    # secondary reporting error mask the incomplete status.
    try:
        if select.select([], [2], [], 0)[1]:
            os.write(2, (message + "\n").encode())
    except OSError:
        pass


def check_core():
    pattern = Path("/proc/sys/kernel/core_pattern").read_bytes().strip()
    require(pattern and not pattern.startswith((b"|", b"@")))


def group_path(name, unit):
    path = Path(name)
    require(path.anchor == "/" and str(path) == name and ".." not in path.parts
            and not re.search(r"[\x00\r\n]", name) and path.name == unit)
    return ROOT / name[1:]


def counters(path):
    lines = path.read_text().splitlines()
    values = {}
    for line in lines:
        key, value = line.split()
        require(key not in values and value.isascii() and value.isdigit())
        values[key] = int(value)
    return values


def user_service(unit):
    match = re.fullmatch(r"geox-(bounded|aggregate|job)-([0-9a-f]{32})\.service", unit)
    require(match)
    uid = os.getuid()
    app = ROOT / "user.slice" / f"user-{uid}.slice" / f"user@{uid}.service" / "app.slice"
    if match[1] == "job":
        return app / f"app-geox{match[2]}.slice" / unit
    return app / unit


def service_group(unit):
    require(unit.startswith(("geox-bounded-", "geox-job-")))
    return user_service(unit)


def check_limits(group, limits):
    for name, value in limits.items():
        require((group / name).read_text().strip() == value)


def sample(group):
    # Read all evidence while the group still exists, even on a failed job.
    return dict(peak=int((group / "memory.peak").read_text()),
                cpu=counters(group / "cpu.stat").get("usage_usec", -1),
                pids=counters(group / "pids.events").get("max"),
                memory=counters(group / "memory.events"),
                local=counters(group / "memory.events.local"))


def check_sample(values, fresh=False):
    require(values["peak"] >= (0 if fresh else 1) and values["cpu"] >= 0 and values["pids"] == 0)
    for events in (values["memory"], values["local"]):
        require(events.get("max", -1) >= 0)
        require(events.get("oom") == events.get("oom_kill") == events.get("oom_group_kill") == 0)


def verify_service(unit, observer=False):
    parent = service_group(unit)
    group = parent / ("observer" if observer else "workload")
    require(Path("/proc/self/cgroup").read_text() == f"0::/{group.relative_to(ROOT)}\n")
    members = (group / "cgroup.procs").read_text().splitlines()
    require(str(os.getpid()) in members and (not observer or len(members) == 1))
    require(not (parent / "cgroup.procs").read_text().strip())
    require(CONTROLLERS <= set((parent / "cgroup.controllers").read_text().split()))
    check_limits(parent, PARENT)
    check_sample(sample(parent))
    if not observer:
        check_limits(group, WORKLOAD)
        check_sample(sample(group))
    require(resource.getrlimit(resource.RLIMIT_CORE) == (0, 0))
    return "/" + str(parent.relative_to(ROOT))


def check_mounts(records, device, mode):
    found = set()
    required = {"/", "/work", "/sys/fs/cgroup", "/proc", "/dev/null"}
    for record in records.rstrip("\n").split("\n"):
        left, right = record.split(" - ", 1)
        fields, filesystem = left.split(" "), right.split(" ")
        require(len(fields) >= 6 and len(filesystem) == 3 and all(fields + filesystem))
        require(all(not re.search(r"\s", x) for x in fields + filesystem))
        require(re.fullmatch(r"[0-9]+ [0-9]+ [0-9]+:[0-9]+", " ".join(fields[:3])))
        require(all(re.fullmatch(r"(?:shared|master|propagate_from):[0-9]+|unbindable", x)
                    for x in fields[6:]))
        target = fields[4]
        require(fields[3].startswith("/") and target.startswith("/") and target not in found)
        found.add(target)
        flags = set(fields[5].split(","))
        require(not target.startswith(("/work/", "/sys/fs/cgroup/", "/dev/null/", "/proc/")))
        writable = target == "/dev/null" or (target == "/work" and mode == "run")
        require(flags & {"ro", "rw"} == ({"rw"} if writable else {"ro"}))
        if target == "/work":
            require(fields[2] == device and fields[3] == "/" and filesystem[0] == "ext4")
            require({"nodev", "nosuid"} <= flags)
        else:
            require(fields[2] != device)
        if target == "/sys/fs/cgroup":
            require(fields[3] == "/" and filesystem[0] == "cgroup2")
        if target == "/proc":
            require(fields[3] == "/" and filesystem[0] == "proc")
        if target == "/dev/null":
            # bwrap 0.9 remount-ro adds nodev. Allow only the null character
            # device for CLI and worker stdio, never writable storage here.
            require("nodev" not in flags and "nosuid" in flags)
            info = os.lstat("/dev/null")
            require(stat.S_ISCHR(info.st_mode) and info.st_rdev == os.makedev(1, 3))
    require(required <= found)


def workspace(expected, mode):
    info = os.stat(".")
    device = f"{os.major(info.st_dev)}:{os.minor(info.st_dev)}"
    require(Path.cwd() == Path("/work") and device == expected["device"]
            and info.st_ino == expected["inode"])
    vfs = os.statvfs(".")
    require(vfs.f_blocks * vfs.f_frsize == expected["filesystem_bytes"])
    require(bool(vfs.f_flag & os.ST_RDONLY) == (mode == "preview"))
    check_mounts(Path("/proc/self/mountinfo").read_text(), device, mode)


def read_pipe(fd, deadline, limit):
    """Read up to a hard byte cap, requiring EOF within the original deadline."""
    data = bytearray()
    while True:
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([fd], [], [], remaining)[0]:
            raise TimeoutError
        chunk = os.read(fd, min(65536, limit + 1 - len(data)))
        if not chunk:
            return bytes(data)
        data.extend(chunk)
        require(len(data) <= limit)


def capture(command, seconds, limit):
    # Drain only a bounded pipe. No terminal or caller's log file enters the job.
    deadline = time.monotonic() + seconds
    with subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                          stderr=subprocess.DEVNULL, close_fds=True) as child:
        try:
            data = read_pipe(child.stdout.fileno(), deadline, limit)
            return child.wait(timeout=max(0, deadline - time.monotonic())), data
        except BaseException:
            child.kill()
            raise


def check_report(mode, code, raw):
    # Parse the CLI envelope under the service limits. Reject ambiguous JSON
    # and result fields on failure before forwarding any bytes to the caller.
    def unique(pairs):
        fields = dict(pairs)
        require(len(fields) == len(pairs))
        return fields

    def invalid_constant(_value):
        raise ValueError("non-finite JSON constant")

    require(0 <= code <= 6 and raw.endswith(b"\n") and raw.count(b"\n") == 1)
    report = json.loads(raw.decode(), object_pairs_hook=unique, parse_constant=invalid_constant)
    require(isinstance(report, dict) and report.get("ok") is (code == 0)
            and type(report.get("schema_version")) is int and report["schema_version"] == 1)
    diagnostics = report.get("diagnostics")
    require(isinstance(diagnostics, list) and all(
        isinstance(item, dict) and item.get("severity") in ("warning", "error") for item in diagnostics))
    require(any(item["severity"] == "error" for item in diagnostics) == (code != 0))
    results = {"preview", "run", "rows", "counts"}.intersection(report)
    if code:
        require(not results)
    else:
        require(results == ({"run", "counts"} if mode == "run" else {"preview"}))
        require(isinstance(report.get(mode), dict) and isinstance(report[mode].get("counts"), dict))
        if mode == "run":
            require(json.dumps(report["counts"], sort_keys=True) ==
                    json.dumps(report["run"]["counts"], sort_keys=True))
        else:
            require(isinstance(report["preview"].get("rows"), list))
    return report


def text_report(args, report):
    """Render the validated CLI report before it leaves the service."""
    if not report["ok"]:
        lines = []
        for item in report["diagnostics"]:
            lines.append(f"{item['severity']}[{item['code']}]: {item['message']}")
            if span := item.get("span"):
                lines.append(f"  at {span['file']}, bytes {span['start']}..{span['end']}")
            if hint := item.get("hint"):
                lines.append(f"  hint: {hint}")
        return "\n".join(lines) + "\n"
    mode, source, _, value = args
    if mode == "preview":
        preview = report["preview"]
        label = "Partial" if preview["partial"] else "Complete"
        order = "sorted" if preview["ordered"] else "order unspecified"
        rows = json.dumps(preview["rows"], ensure_ascii=False, allow_nan=False, separators=(",", ":"))
        return (f"{label} preview, showing {preview['returned']} of {preview['counts']['output']} "
                f"output rows ({order}).\nFirst rows after full validation. No file written.\n{rows}\n")
    counts = report["counts"]
    return (f"The result of `{source}` is in `{value}`.\n"
            f"input rows: {counts['input']}\nfiltered: {counts['filtered']}\n"
            f"invalid: {counts['invalid']}\nprocessed: {counts['processed']}\n"
            f"groups: {counts['groups']}\noutput rows: {counts['output']}\n")


def check_arguments(report_format, args):
    require(report_format in ("json", "text") and len(args) == 4
            and (args[0], args[2]) in (("run", "--output"), ("preview", "--limit")))
    require(args[1] and not args[1].startswith(("/", "-")) and ".." not in Path(args[1]).parts)
    if args[0] == "run":
        require(args[3] and not args[3].startswith(("/", "-")) and ".." not in Path(args[3]).parts)
    else:
        require(re.fullmatch(r"[1-9][0-9]{0,19}", args[3]) and int(args[3]) < 2**64)


def inside(unit, identity, *args):
    check_arguments("json", args)
    require(stat.S_ISFIFO(os.fstat(1).st_mode))
    # The service can have a different signal mask from the launcher.
    check_report_timer()
    check_core()
    expected = json.loads(identity)
    workspace(expected, args[0])
    group = verify_service(unit)
    code, raw = capture(["/tools/geox", *args, "--json"], 40, LIMIT)
    check_report(args[0], code, raw)
    require(verify_service(unit) == group)
    workspace(expected, args[0])
    header = f"{group}\n{code} json {len(raw)}\n".encode()
    write_report(header + raw)


def service_command(unit, marker, role):
    require(role in ("observer", "client"))
    placement = []
    if unit.startswith("geox-job-"):
        require(role == "client")
        placement = ["--slice=" + service_group(unit).parent.name]
    return [
        "/usr/bin/systemd-run", "--user", "--service-type=exec", "--wait", "--pipe",
        "--quiet", "--collect", "--expand-environment=no", "--description=" + marker,
        "--unit=" + unit, *placement, "-p", "Delegate=cpu memory pids", "-p", "DelegateSubgroup=" + role,
        "-p", "MemoryMax=512M", "-p", "MemorySwapMax=0", "-p", "OOMPolicy=continue",
        "-p", "CPUQuota=100%", "-p", "CPUQuotaPeriodSec=100ms", "-p", "TasksMax=64",
        "-p", "RuntimeMaxSec=45s", "-p", "TimeoutStopSec=2s", "-p", "KillMode=control-group",
        "-p", "LimitCORE=0", "--", "/usr/bin/python3", "-I", "-B",
    ]


def command(options, unit, marker, expected, args):
    check_arguments(options.report_format, args)
    return [
        *service_command(unit, marker, "observer"), Path(__file__).resolve(),
        "--observer", unit, json.dumps(expected), options.project, str(options.max_bytes),
        options.geox, options.libduckdb, options.report_format, *args,
    ]


# A single-threaded helper joins the already limited leaf before exec. It
# inherits the service cap even during Python startup. No nested user service.
ENTER_LEAF = """
import os, sys
from pathlib import Path
leaf = Path(sys.argv[1])
(leaf / "cgroup.procs").write_text("0")
expected = "0::/" + str(leaf.relative_to("/sys/fs/cgroup"))
if Path("/proc/self/cgroup").read_text().splitlines() != [expected]:
    sys.exit(125)
os.execv("/usr/bin/bwrap", ["bwrap", *sys.argv[2:]])
"""


def workload_command(options, unit, expected, args):
    script = Path(__file__).resolve()
    cli = options.geox
    library = options.libduckdb
    bind = "--bind" if args[0] == "run" else "--ro-bind"
    return [
        "/usr/bin/python3", "-I", "-B", "-c", ENTER_LEAF, service_group(unit) / "workload",
        "--die-with-parent", "--unshare-user", "--unshare-pid", "--unshare-net",
        "--unshare-ipc", "--clearenv", "--ro-bind", "/usr", "/usr",
        "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64",
        "--ro-bind", ROOT, ROOT, "--ro-bind", cli, "/tools/geox",
        "--ro-bind", cli.with_name("geox-worker"), "/tools/geox-worker",
        "--ro-bind", library, library, "--ro-bind", script, "/bounded.py",
        "--proc", "/proc", "--remount-ro", "/proc",
        "--dev-bind", "/dev/null", "/dev/null",
        bind, options.project, "/work", "--remount-ro", "/", "--chdir", "/work",
        "--", "/usr/bin/python3", "-I", "-B", "/bounded.py", unit, json.dumps(expected), *args,
    ]


def confirm_removed(group):
    for _ in range(30):
        try:
            group.stat()
        except FileNotFoundError:
            # A hidden or inaccessible hierarchy cannot confirm teardown.
            (group.parent / "cgroup.events").stat()
            return
        time.sleep(0.1)
    raise RuntimeError("service group still present")


def stop(unit, marker):
    # Read the group while the transient unit is still loaded. A successful
    # stop alone cannot establish that the cgroup was removed.
    expected = user_service(unit)
    code, raw = capture([*CONTROL, "show", "--property=Description,ControlGroup", unit], 3, 8192)
    lines = raw.split(b"\n")
    descriptions = [line for line in lines if line.startswith(b"Description=")]
    require(code == 0 and lines[-1] == b"" and descriptions == [b"Description=" + marker.encode()])
    # Still stop our own unit if systemd cannot report its cgroup yet, but
    # leave shutdown unconfirmed in that case.
    code, _ = capture([*CONTROL, "stop", unit], 6, 1024)
    require(code == 0)
    groups = [line.removeprefix(b"ControlGroup=") for line in lines
              if line.startswith(b"ControlGroup=")]
    require(len(groups) == 1 and group_path(groups[0].decode(), unit) == expected)
    confirm_removed(expected)


def unpack(raw, unit, report_format="json"):
    require(raw.count(b"\n", 0, 4096) >= 2)
    name, header, data = raw.split(b"\n", 2)
    group = group_path(name.decode(), unit)
    require(group == service_group(unit))
    match = re.fullmatch(rb"([0-6]) (json|text) ([1-9][0-9]{0,7})", header)
    require(match and match[2].decode() == report_format)
    require(int(match[3]) == len(data) <= LIMIT and data.endswith(b"\n"))
    require(report_format == "text" or data.count(b"\n") == 1)
    return group, int(match[1]), data


def drain_leaf(leaf, kill_fd, *, completed=False):
    # The only descriptor used to kill descendants identifies the exclusive
    # leaf we created. A surviving member invalidates even a complete reply.
    def populated():
        value = counters(leaf / "cgroup.events").get("populated")
        require(value in (0, 1))
        return value

    survivors = populated()
    if survivors and completed:
        # Pipe EOF and waitpid can precede the kernel's last cgroup exit
        # update. Retain the leaf and its limits during a short grace period.
        # Never delay forced cleanup after a failed capture.
        deadline = time.monotonic() + 0.25
        while survivors and time.monotonic() < deadline:
            time.sleep(0.005)
            survivors = populated()
    if survivors:
        require(os.write(kill_fd, b"1") == 1)
        deadline = time.monotonic() + 1
        while populated():
            require(time.monotonic() < deadline)
            time.sleep(0.01)
    require(not (leaf / "cgroup.procs").read_text().strip())
    return survivors


def run_workload(unit, invocation, *, gate=None):
    parent = service_group(unit)
    verify_service(unit, observer=True)
    groups = {"observer"}
    if gate is not None:
        # The trusted launcher starts the observer as a direct child of
        # the service client. This is never selectable by a GeoX CLI argument.
        groups.add("client")
        require((parent / "client/cgroup.procs").read_text().split() == [str(os.getppid())])
    require(not (parent / "cgroup.subtree_control").read_text().strip()
            and {p.name for p in parent.iterdir() if p.is_dir()} == groups)
    (parent / "cgroup.subtree_control").write_text("+cpu +memory +pids")
    require(CONTROLLERS <= set((parent / "cgroup.subtree_control").read_text().split()))
    leaf = parent / "workload"
    leaf.mkdir()
    identity = leaf.stat()
    try:
        for name, value in WORKLOAD.items():
            (leaf / name).write_text(value)
        check_limits(leaf, WORKLOAD)
        initial = sample(leaf)
        check_sample(initial, fresh=True)
        require(counters(leaf / "cgroup.events").get("populated") == 0)
        kill_fd = os.open(leaf / "cgroup.kill", os.O_WRONLY | os.O_NOFOLLOW)
        try:
            if gate is not None:
                gate("ready")
            completed = False
            try:
                status, raw = capture(invocation, 42, LIMIT + 4096)
                require(status == 0)
                completed = True
            finally:
                survivors = drain_leaf(leaf, kill_fd, completed=completed)
                # Retain the leaf through the final read, including on OOM or
                # timeout. The parent alone cannot establish a leaf group kill.
                final, aggregate = sample(leaf), sample(parent)
                check_limits(leaf, WORKLOAD)
                check_limits(parent, PARENT)
                if gate is not None:
                    gate("drained")
                check_sample(final)
                check_sample(aggregate)
                require(not survivors and final["cpu"] > initial["cpu"]
                        and aggregate["peak"] >= final["peak"])
        finally:
            os.close(kill_fd)
    finally:
        # No recursive cleanup or writes to a different group on failure.
        require(os.path.samestat(identity, leaf.stat()))
        leaf.rmdir()
    verify_service(unit, observer=True)
    return raw


def check_install(options):
    for path in (options.geox, options.geox.with_name("geox-worker"), options.libduckdb):
        require(path.is_absolute() and path.resolve(strict=True) == path and path.is_file())
    require(options.libduckdb.parts[1] not in {"work", "tools", "proc", "sys", "dev", "bounded.py"})


def directory_identity(fd):
    # A directory can have the same inode in multiple mount namespaces
    # with different nested mounts or write permissions.
    info = os.fstat(fd)
    namespace = os.stat("/proc/self/ns/mnt")
    return [info.st_dev, info.st_ino, namespace.st_dev, namespace.st_ino]


def observe(unit, identity, project, max_bytes, geox, library, report_format, *args, gate=None):
    require(stat.S_ISFIFO(os.fstat(1).st_mode))
    check_report_timer()
    check_core()
    check_arguments(report_format, args)
    group = verify_service(unit, observer=True)
    options = SimpleNamespace(project=Path(project), max_bytes=int(max_bytes),
                              geox=Path(geox), libduckdb=Path(library))
    check_install(options)
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from volume_preflight import inspect_volume

    fd = os.open(options.project, os.O_PATH | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        actual = directory_identity(fd)
        require(identity == json.dumps(actual))
        volume = inspect_volume(fd, options.project, options.max_bytes)
        invocation = workload_command(options, unit, dict(volume, inode=actual[1]), args)
        raw = run_workload(unit, invocation, gate=gate)
        require(inspect_volume(fd, options.project, options.max_bytes) == volume)
    finally:
        os.close(fd)

    # The observer only accepts a complete JSON frame from this service.
    # Render inside the aggregate cap after the workload leaf is gone.
    _, code, data = unpack(raw, unit)
    report = check_report(args[0], code, data)
    if report_format == "text":
        data = text_report(args, report).encode()
    require(0 < len(data) <= LIMIT)
    require(verify_service(unit, observer=True) == group)
    header = f"{group}\n{code} {report_format} {len(data)}\n".encode()
    write_report(header + data)


def supervise(options, expected, args):
    unit = "geox-bounded-" + secrets.token_hex(16) + ".service"
    marker = "GeoX bounded " + secrets.token_hex(16)
    invocation = command(options, unit, marker, expected, args)
    try:
        status, raw = capture(invocation, 55, LIMIT + 4096)
        require(status == 0)
        group, code, data = unpack(raw, unit, options.report_format)
        confirm_removed(group)
        return code, data
    except BaseException:
        try:
            stop(unit, marker)
        except (ValueError, RuntimeError, OSError, subprocess.SubprocessError):
            # --collect may already have unloaded a failed transient unit.
            # Independently require disappearance from its known hierarchy.
            try:
                confirm_removed(service_group(unit))
            except (ValueError, RuntimeError, OSError):
                warn("Service shutdown unconfirmed for " + unit)
        raise


def launch(options):
    check_report_timer()
    check_core()
    check_install(options)
    require(options.project.is_absolute())
    # Pin only the caller's directory identity. The service manager may have
    # a different mount namespace. All volume inspection is inside the cap.
    fd = os.open(options.project, os.O_PATH | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        expected = directory_identity(fd)
        result = supervise(options, expected, arguments(options))
        info = os.lstat(options.project)
        require([info.st_dev, info.st_ino] == expected[:2] and directory_identity(fd) == expected)
        return result
    finally:
        os.close(fd)


def arguments(options):
    if options.mode == "run":
        require(options.output is not None and options.limit is None)
        args = ["run", options.source, "--output", options.output]
    else:
        require(options.mode == "preview" and options.output is None and options.limit is not None)
        args = ["preview", options.source, "--limit", str(options.limit)]
    check_arguments(options.report_format, args)
    return args


def interrupted(_signum, _frame):
    raise InterruptedError


def check_report_timer():
    # Detect an incompatible environment before starting a publishing job.
    # Neither exec nor a blocked SIGALRM guarantees an idle ITIMER_REAL.
    require(signal.SIGALRM not in signal.pthread_sigmask(signal.SIG_BLOCK, ()))
    require(signal.getitimer(signal.ITIMER_REAL) == (0, 0))
    require(signal.getsignal(signal.SIGALRM) in (signal.SIG_DFL, signal.SIG_IGN))


def write_report(data, fd=1):
    # A buffered write can be retried during interpreter shutdown after an
    # interruption or EPIPE, blocking again or changing exit 125 to 120.
    # Readiness alone does not bound a large blocking write. Keep one alarm
    # across all short writes and leave shared descriptor flags untouched.
    def expired(_signum, _frame):
        raise TimeoutError("report delivery timed out")

    check_report_timer()
    pending = memoryview(data)
    previous = signal.signal(signal.SIGALRM, expired)
    try:
        signal.setitimer(signal.ITIMER_REAL, REPORT_SECONDS)
        while pending:
            written = os.write(fd, pending)
            require(written > 0)
            pending = pending[written:]
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        signal.signal(signal.SIGALRM, previous)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.set_defaults(report_format="json")
    for name in ("project", "geox", "libduckdb"):
        parser.add_argument("--" + name, required=True, type=Path)
    parser.add_argument("--max-bytes", required=True, type=int)
    parser.add_argument("mode", choices=("preview", "run"))
    parser.add_argument("source")
    parser.add_argument("--output")
    parser.add_argument("--limit", type=int)
    options = parser.parse_args()
    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGHUP, interrupted)
    try:
        code, data = launch(options)
        write_report(data)
        return code
    except (KeyboardInterrupt, ValueError, RuntimeError, OSError, subprocess.SubprocessError):
        warn("Bounded job unavailable or incomplete. Check for a committed file.")
        return 125


if __name__ == "__main__":
    if __file__ == "/bounded.py":
        inside(*sys.argv[1:])
    elif sys.argv[1:2] == ["--observer"]:
        signal.signal(signal.SIGTERM, interrupted)
        signal.signal(signal.SIGHUP, interrupted)
        observe(*sys.argv[2:])
    else:
        sys.exit(main())
