"""Experimental trusted-local Linux runner. No provisioning or unbounded fallback.

Use /usr/bin/python3 -I -B scripts/geox_bounded.py --project /volume
--max-bytes BYTES --geox /trusted/geox --libduckdb /build/path/libduckdb.so
preview main.geox --limit 1  (or run main.geox --output out/result.json).

Requires a stable dedicated ext4 device with internal journal, trusted host,
user systemd, bwrap, scripts, project and matching binaries. Capacity bounds
live space and CPUQuota limits bandwidth. Caller redirection, system logs,
management clients and backing-store overhead are outside the job. This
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

ROOT = Path("/sys/fs/cgroup")
LIMIT = 8 << 20
REPORT_SECONDS = 5
CONTROLS = {"memory.max": str(512 << 20), "memory.swap.max": "0",
            "memory.oom.group": "1", "cpu.max": "100000 100000", "pids.max": "64"}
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


def verify_service(unit):
    entry = Path("/proc/self/cgroup").read_text().rstrip("\n")
    require(entry.startswith("0::/"))
    group = group_path(entry[3:], unit)
    require(str(os.getpid()) in (group / "cgroup.procs").read_text().splitlines())
    for name, value in CONTROLS.items():
        require((group / name).read_text().strip() == value)
    memory = counters(group / "memory.events")
    require(memory.get("oom") == memory.get("oom_kill") == 0)
    require(counters(group / "pids.events").get("max") == 0)
    require(counters(group / "cpu.stat").get("usage_usec", -1) >= 0)
    require(int((group / "memory.peak").read_text()) > 0)
    require(resource.getrlimit(resource.RLIMIT_CORE) == (0, 0))
    return entry[3:]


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


def capture(command, seconds, limit):
    # Drain only a bounded pipe. No terminal or caller's log file enters the job.
    deadline = time.monotonic() + seconds
    with subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                          stderr=subprocess.DEVNULL, close_fds=True) as child:
        try:
            data = bytearray()
            while True:
                remaining = deadline - time.monotonic()
                if remaining <= 0 or not select.select([child.stdout], [], [], remaining)[0]:
                    raise TimeoutError
                chunk = os.read(child.stdout.fileno(), min(65536, limit + 1 - len(data)))
                if not chunk:
                    break
                data.extend(chunk)
                require(len(data) <= limit)
            return child.wait(timeout=max(0, deadline - time.monotonic())), bytes(data)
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


def inside(unit, identity, report_format, *args):
    require(report_format in ("json", "text") and len(args) == 4
            and (args[0], args[2]) in (("run", "--output"), ("preview", "--limit")))
    require(stat.S_ISFIFO(os.fstat(1).st_mode))
    # The service can have a different signal mask from the launcher.
    check_report_timer()
    check_core()
    expected = json.loads(identity)
    workspace(expected, args[0])
    group = verify_service(unit)
    code, raw = capture(["/tools/geox", *args, "--json"], 40, LIMIT)
    report = check_report(args[0], code, raw)
    if report_format == "text":
        raw = text_report(args, report).encode()
    require(0 < len(raw) <= LIMIT)
    require(verify_service(unit) == group)
    workspace(expected, args[0])
    header = f"{group}\n{code} {report_format} {len(raw)}\n".encode()
    write_report(header + raw)


def command(options, unit, marker, expected, args):
    script = Path(__file__).resolve()
    cli = options.geox
    library = options.libduckdb
    require(getattr(options, "report_format", None) in ("json", "text"))
    bind = "--bind" if args[0] == "run" else "--ro-bind"
    return [
        "/usr/bin/systemd-run", "--user", "--service-type=exec", "--wait", "--pipe",
        "--quiet", "--collect", "--expand-environment=no", "--description=" + marker,
        "--unit=" + unit, "-p", "MemoryMax=512M", "-p", "MemorySwapMax=0",
        "-p", "OOMPolicy=kill", "-p", "CPUQuota=100%", "-p", "CPUQuotaPeriodSec=100ms",
        "-p", "TasksMax=64", "-p", "RuntimeMaxSec=45s", "-p", "TimeoutStopSec=2s",
        "-p", "KillMode=control-group", "-p", "LimitCORE=0", "--", "/usr/bin/bwrap",
        "--die-with-parent", "--unshare-user", "--unshare-pid", "--unshare-net",
        "--unshare-ipc", "--clearenv", "--ro-bind", "/usr", "/usr",
        "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64",
        "--ro-bind", ROOT, ROOT, "--ro-bind", cli, "/tools/geox",
        "--ro-bind", cli.with_name("geox-worker"), "/tools/geox-worker",
        "--ro-bind", library, library, "--ro-bind", script, "/bounded.py",
        "--proc", "/proc", "--remount-ro", "/proc",
        "--dev-bind", "/dev/null", "/dev/null",
        bind, options.project, "/work", "--remount-ro", "/", "--chdir", "/work",
        "--", "/usr/bin/python3", "-I", "-B", "/bounded.py", unit, json.dumps(expected),
        options.report_format, *args,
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
    require(len(groups) == 1)
    confirm_removed(group_path(groups[0].decode(), unit))


def unpack(raw, unit, report_format="json"):
    name, header, data = raw.split(b"\n", 2)
    group = group_path(name.decode(), unit)
    match = re.fullmatch(rb"([0-6]) (json|text) ([1-9][0-9]{0,7})", header)
    require(match and match[2].decode() == report_format)
    require(int(match[3]) == len(data) <= LIMIT and data.endswith(b"\n"))
    require(report_format == "text" or data.count(b"\n") == 1)
    return group, int(match[1]), data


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
            warn("Service shutdown unconfirmed for " + unit)
        raise


def launch(options):
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from volume_preflight import inspect_volume

    check_report_timer()
    check_core()
    for path in (options.geox, options.geox.with_name("geox-worker"), options.libduckdb):
        require(path.is_absolute() and path.resolve(strict=True) == path and path.is_file())
    require(options.libduckdb.parts[1] not in {"work", "tools", "proc", "sys", "dev", "bounded.py"})
    fd = os.open(options.project, os.O_PATH | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        expected = inspect_volume(fd, options.project, options.max_bytes)
        expected["inode"] = os.fstat(fd).st_ino
        result = supervise(options, expected, arguments(options))
        require(inspect_volume(fd, options.project, options.max_bytes) ==
                {k: v for k, v in expected.items() if k != "inode"})
        return result
    finally:
        os.close(fd)


def arguments(options):
    for path in (options.source, options.output):
        if path is not None:
            require(path and not path.startswith(("/", "-")) and ".." not in Path(path).parts)
    if options.mode == "run":
        require(options.output is not None and options.limit is None)
        return ["run", options.source, "--output", options.output]
    require(options.output is None and options.limit is not None and 0 < options.limit < 2**64)
    return ["preview", options.source, "--limit", str(options.limit)]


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
    else:
        sys.exit(main())
