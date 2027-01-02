"""Opt-in Ubuntu 24.04 synthetic smoke check. Needs user systemd and bubblewrap.

Pass the trusted geox binary (beside geox-worker) and the verified libduckdb.so
at its build-time path. Each service includes the probe and CLI. Counters are
read before service teardown. Outputs exist only inside a disposable tmpfs.
This does not test OOM, CPU throttling, cleanup after forced stops or a
production launcher. CPU limits are rates and storage limits cover live space.
"""

import argparse
import errno
import hashlib
import json
import os
from pathlib import Path
import secrets
import signal
import stat
import subprocess
import sys


CAPACITY = 8 << 20
WORK = Path("/work")
CASES = ("preview", "run", "full")
CONTROLS = {"memory.max": str(512 << 20), "memory.swap.max": "0",
            "memory.oom.group": "1", "cpu.max": "100000 100000", "pids.max": "64"}
INPUTS = ("main.geox", "geox.toml", "pings.csv")
RECORDS = b'[{"cell":"822d57fffffffff","events":2}]\n'


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def read_controls(group):
    actual = {key: (group / key).read_text().strip() for key in CONTROLS}
    require(actual == CONTROLS, "unexpected cgroup limits")
    return actual


def check_mount(mountinfo, size):
    # A free-space reading or a directory on the host's /tmp is insufficient.
    work = []
    for line in mountinfo.splitlines():
        left, right = line.split(" - ", 1)
        fields = left.split()
        if fields[4] == "/work":
            work.append((fields[3], right.split()[0], "rw" in fields[5].split(",")))
        require(not fields[4].startswith("/work/"), "nested work mount")
    require(work == [("/", "tmpfs", True)] and size == CAPACITY, "expected private 8 MiB tmpfs")


def fill():
    # Exhaust blocks across files. No individual file reaches the mount limit.
    vfs = os.statvfs(WORK)
    remaining = vfs.f_bavail * vfs.f_frsize
    require(CAPACITY // 2 < remaining <= CAPACITY, "unexpected available space")
    for index, length in enumerate((CAPACITY // 2, remaining - CAPACITY // 2)):
        with (WORK / f"reserve-{index}").open("xb") as stream:
            os.posix_fallocate(stream.fileno(), 0, length)
    require(os.statvfs(WORK).f_bavail == 0, "work mount still has space")
    with (WORK / "probe").open("xb") as stream:
        try:
            os.write(stream.fileno(), b"x")
        except OSError as error:
            if error.errno == errno.ENOSPC:
                return
            raise
    raise RuntimeError("missing ENOSPC")


def unique_fields(pairs):
    obj = dict(pairs)
    require(len(obj) == len(pairs), "duplicate JSON field")
    return obj


def matches(actual, expected):
    # JSON integers must not compare equal to booleans or floats.
    return json.dumps(actual, sort_keys=True) == json.dumps(expected, sort_keys=True)


def check_result(case, result):
    require(not result.stderr, "unexpected CLI stderr")
    report = json.loads(result.stdout, object_pairs_hook=unique_fields)
    output = WORK / "out/result.json"
    require(not output.parent.is_symlink(), "unexpected output link")
    files = list(output.parent.iterdir())
    require(files == ([output] if case == "run" else []), "unexpected output directory")
    if case == "full":
        require(result.returncode == 5 and report["ok"] is False and
                [d["code"] for d in report["diagnostics"]] == ["GX-RUN-006"] and
                "no storage space" in report["diagnostics"][0]["message"] and
                not {"run", "preview", "counts", "rows"}.intersection(report),
                "expected handled storage failure")
        return
    counts = dict(input=3, filtered=1, invalid=0, processed=2, groups=1, output=1)
    require(result.returncode == 0 and report["ok"] is True and report["diagnostics"] == []
            and matches(report[case]["counts"], counts), "unexpected first-run result")
    if case == "preview":
        expected = dict(rows=json.loads(RECORDS), returned=1, partial=False, ordered=True,
                        requested_limit=1, effective_limit=1, input_sampled=False)
        require("run" not in report and matches(
            {key: report["preview"].get(key) for key in expected}, expected), "incorrect preview")
    else:
        meta = report["run"]["output"]
        mode = output.lstat().st_mode
        require("preview" not in report and matches(report.get("counts"), counts)
                and stat.S_ISREG(mode) and stat.S_IMODE(mode) == 0o600
                and output.read_bytes() == RECORDS and matches(meta["bytes"], len(RECORDS))
                and meta["hash"] == "sha256:" + hashlib.sha256(RECORDS).hexdigest(),
                "incorrect publication")


def inside(case, unit):
    membership = Path("/proc/self/cgroup").read_text().strip()
    require(case in CASES and membership.startswith("0::/") and membership.endswith("/" + unit),
            "expected fresh service")
    group = Path("/sys/fs/cgroup") / membership.removeprefix("0::/")
    controls = read_controls(group)
    vfs = os.statvfs(WORK)
    check_mount(Path("/proc/self/mountinfo").read_text(), vfs.f_blocks * vfs.f_frsize)
    require(Path.cwd() == WORK and not any(WORK.iterdir()), "expected empty workspace")
    for name in INPUTS:
        (WORK / name).write_bytes((Path("/fixture") / name).read_bytes())
    (WORK / "out").mkdir()
    if case == "full":
        fill()
    args = ["preview", "main.geox", "--limit", "1"] if case == "preview" else [
        "run", "main.geox", "--output", "out/result.json"]
    result = subprocess.run(["/tools/geox", *args, "--json"], capture_output=True, timeout=20)
    check_result(case, result)
    read_controls(group)
    cpu = dict(line.split() for line in (group / "cpu.stat").read_text().splitlines())
    print(json.dumps(dict(case=case, controls=controls, tmpfs_bytes=CAPACITY,
                          cli_exit=result.returncode, cpu_usec=int(cpu["usage_usec"]),
                          memory_peak_bytes=int((group / "memory.peak").read_text()))))


def stop_own_service(unit, marker):
    # Killing the local systemd-run client does not stop the service. Never
    # target a unit that we cannot identify. RuntimeMaxSec remains in effect.
    control = ["/usr/bin/systemctl", "--user", "--no-ask-password"]
    try:
        description = subprocess.run([*control, "show", "--property=Description", "--value", unit],
                                     capture_output=True, text=True, timeout=3, check=True)
        if description.stdout.strip() == marker:
            subprocess.run([*control, "stop", unit], stdin=subprocess.DEVNULL,
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=6, check=True)
            return
    except (OSError, subprocess.SubprocessError):
        pass
    print(f"Could not confirm shutdown of {unit}", file=sys.stderr)


def checked_sample(raw, case):
    sample = json.loads(raw, object_pairs_hook=unique_fields)
    expected = dict(case=case, controls=CONTROLS, tmpfs_bytes=CAPACITY,
                    cli_exit=5 if case == "full" else 0)
    require(case in CASES and isinstance(sample, dict)
            and sample.keys() == expected.keys() | {"cpu_usec", "memory_peak_bytes"}
            and all(type(sample[key]) is type(value) and sample[key] == value
                    for key, value in expected.items()), "invalid service reply")
    cpu, peak = sample["cpu_usec"], sample["memory_peak_bytes"]
    require(type(cpu) is int and cpu >= 0 and type(peak) is int and peak > 0,
            "invalid service counters")
    return dict(expected, cpu_usec=cpu, memory_peak_bytes=peak)


def launch(cli, library, case):
    probe = Path(__file__).resolve()
    fixture = probe.parents[1] / "fixtures/first-run"
    unit = f"geox-smoke-{secrets.token_hex(16)}.service"
    marker = "GeoX smoke check " + secrets.token_hex(16)
    command = [
        "/usr/bin/systemd-run", "--user", "--service-type=exec", "--wait", "--pipe",
        "--quiet", "--collect", "--expand-environment=no", "--description=" + marker,
        "--unit=" + unit, "-p", "MemoryMax=512M", "-p", "MemorySwapMax=0",
        "-p", "OOMPolicy=kill", "-p", "CPUQuota=100%", "-p", "CPUQuotaPeriodSec=100ms",
        "-p", "TasksMax=64", "-p", "RuntimeMaxSec=45s", "-p", "TimeoutStopSec=2s",
        "-p", "KillMode=control-group", "--", "/usr/bin/bwrap", "--die-with-parent",
        "--unshare-user", "--unshare-pid", "--unshare-net", "--unshare-ipc", "--clearenv",
        "--ro-bind", "/usr", "/usr", "--symlink", "usr/lib", "/lib",
        "--symlink", "usr/lib64", "/lib64", "--ro-bind", "/sys/fs/cgroup", "/sys/fs/cgroup",
        "--ro-bind", cli, "/tools/geox", "--ro-bind", cli.with_name("geox-worker"),
        "/tools/geox-worker", "--ro-bind", library, library, "--ro-bind", probe, "/probe.py",
    ]
    for name in INPUTS:
        command.extend(["--ro-bind", fixture / name, "/fixture/" + name])
    command.extend(["--proc", "/proc", "--dev", "/dev", "--remount-ro", "/dev",
                    "--size", str(CAPACITY), "--tmpfs", WORK, "--remount-ro", "/",
                    "--chdir", WORK, "--", "/usr/bin/python3", "-I", "-B", "/probe.py", case, unit])
    try:
        # --pipe forwards all three streams into the disposable service.
        result = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                stderr=subprocess.DEVNULL, timeout=60, check=True)
    except (subprocess.SubprocessError, KeyboardInterrupt, InterruptedError):
        stop_own_service(unit, marker)
        raise
    sample = checked_sample(result.stdout, case)
    print(json.dumps(sample, sort_keys=True), flush=True)


def interrupted(_signal, _frame):
    raise InterruptedError


if __name__ == "__main__":
    if __file__ == "/probe.py":
        inside(*sys.argv[1:])
    else:
        signal.signal(signal.SIGTERM, interrupted)
        parser = argparse.ArgumentParser(description=__doc__)
        parser.add_argument("geox", type=Path)
        parser.add_argument("libduckdb", type=Path)
        options = parser.parse_args()
        for job in CASES:
            try:
                launch(options.geox.resolve(strict=True), options.libduckdb.resolve(strict=True), job)
            except (OSError, RuntimeError, subprocess.SubprocessError, ValueError, KeyError) as failure:
                sys.exit(f"{job} check failed ({type(failure).__name__})")
