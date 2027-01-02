"""Experimental trusted-local Linux runner. No provisioning or unbounded fallback.

Use /usr/bin/python3 -I -B scripts/geox_bounded.py --project /volume
--max-bytes BYTES --geox /trusted/geox --libduckdb /build/path/libduckdb.so
preview main.geox --limit 1  (or run main.geox --output out/result.json).

Requires a stable dedicated ext4 device with internal journal, trusted host,
user systemd, bwrap, scripts, project and matching binaries. Capacity bounds
live space and CPUQuota limits bandwidth. Caller redirection, system logs,
management clients and backing-store overhead are outside the job. JSON only.
Exit 125 means the supervisor could not confirm completion. A complete file
can survive a failure after linking. Never assume a failed run can be retried.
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
CONTROLS = {"memory.max": str(512 << 20), "memory.swap.max": "0",
            "memory.oom.group": "1", "cpu.max": "100000 100000", "pids.max": "64"}
CONTROL = ["/usr/bin/systemctl", "--user", "--no-ask-password"]


def require(ok):
    if not ok:
        raise ValueError("bounded job check failed")


def check_core():
    pattern = Path("/proc/sys/kernel/core_pattern").read_bytes().strip()
    require(pattern and not pattern.startswith((b"|", b"@")))


def group_path(name, unit):
    require(name.startswith("/") and not name.startswith("//") and "\n" not in name
            and ".." not in Path(name).parts and Path(name).name == unit)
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


def inside(unit, identity, *args):
    require(stat.S_ISFIFO(os.fstat(1).st_mode))
    check_core()
    expected = json.loads(identity)
    workspace(expected, args[0])
    group = verify_service(unit)
    code, raw = capture(["/tools/geox", *args, "--json"], 40, LIMIT)
    require(0 <= code <= 6 and raw.endswith(b"\n") and raw.count(b"\n") == 1)
    report = json.loads(raw)
    require(isinstance(report, dict) and report.get("ok") is (code == 0))
    require(code != 0 or isinstance(report.get(args[0]), dict))
    require(verify_service(unit) == group)
    workspace(expected, args[0])
    header = f"{group}\n{code} {len(raw)}\n".encode()
    sys.stdout.buffer.write(header + raw)


def command(options, unit, marker, expected, args):
    script = Path(__file__).resolve()
    cli = options.geox
    library = options.libduckdb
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
    code, raw = capture([*CONTROL, "show", "--property=Description", "--value", unit], 3, 1024)
    require(code == 0 and raw == marker.encode() + b"\n")
    code, _ = capture([*CONTROL, "stop", unit], 6, 1024)
    require(code == 0)


def unpack(raw, unit):
    name, header, data = raw.split(b"\n", 2)
    group = group_path(name.decode(), unit)
    require(re.fullmatch(rb"[0-6] [1-9][0-9]{0,7}", header))
    require(int(header[2:]) == len(data) <= LIMIT and data.endswith(b"\n"))
    return group, int(header[:1]), data


def supervise(options, expected, args):
    unit = "geox-bounded-" + secrets.token_hex(16) + ".service"
    marker = "GeoX bounded " + secrets.token_hex(16)
    invocation = command(options, unit, marker, expected, args)
    try:
        status, raw = capture(invocation, 55, LIMIT + 4096)
        require(status == 0)
        group, code, data = unpack(raw, unit)
        confirm_removed(group)
        return code, data
    except BaseException:
        try:
            stop(unit, marker)
        except (ValueError, OSError, subprocess.SubprocessError):
            print("Service shutdown unconfirmed for", unit, file=sys.stderr)
        raise


def launch(options):
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from volume_preflight import inspect_volume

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


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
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
        sys.stdout.buffer.write(data)
        sys.stdout.buffer.flush()
        return code
    except (KeyboardInterrupt, ValueError, RuntimeError, OSError, subprocess.SubprocessError):
        print("Bounded job unavailable or incomplete. Check for a committed file.", file=sys.stderr)
        return 125


if __name__ == "__main__":
    if __file__ == "/bounded.py":
        inside(*sys.argv[1:])
    else:
        sys.exit(main())
