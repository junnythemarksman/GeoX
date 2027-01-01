"""Test a trusted GeoX worker in a private Linux mount and network namespace."""

import argparse
import hashlib
import json
import os
import platform
from pathlib import Path
import subprocess
import sys

FIXTURES = Path(__file__).resolve().parents[2] / "fixtures" / "first-run"
DUCKDB_SHA256 = "8c21ed8e6016bda56658332f00cc3c36c9fe37950a18ce5fd25d963d848e2b8b"
LIB = "/lib/x86_64-linux-gnu"
LIBRARIES = ["/lib64/ld-linux-x86-64.so.2"] + [
    f"{LIB}/{name}" for name in (
        "libgcc_s.so.1", "libstdc++.so.6", "libc.so.6", "libm.so.6",
        "libdl.so.2", "libpthread.so.0",
    )
]


class Unavailable(Exception):
    """This machine cannot run the experiment."""


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def launcher(worker, library):
    if sys.version_info < (3, 11):
        raise Unavailable("requires Python 3.11 or later")
    if (platform.system(), platform.machine()) != ("Linux", "x86_64"):
        raise Unavailable("requires Linux x86-64")
    for executable in [worker, "/usr/bin/unshare", "/usr/bin/bwrap",
                       "/usr/bin/dash", "/usr/bin/readlink", "/usr/bin/cat"]:
        if not Path(executable).is_file() or not os.access(executable, os.X_OK):
            raise Unavailable(f"missing executable {executable}")
    for path in [library, *LIBRARIES]:
        if not Path(path).is_file():
            raise Unavailable(f"missing library {path}")
    if digest(library) != DUCKDB_SHA256:
        raise Unavailable("libduckdb.so differs from the pinned Linux x86-64 build")

    # Create the network namespace first. Leave loopback down. bwrap's own
    # --unshare-net tries to configure it, which some environments prohibit.
    args = [
        "/usr/bin/unshare", "--user", "--map-root-user", "--net", "--",
        "/usr/bin/bwrap", "--unshare-user", "--unshare-pid", "--unshare-ipc",
        "--unshare-uts", "--cap-drop", "ALL", "--new-session", "--die-with-parent",
        "--clearenv", "--chdir", "/", "--proc", "/proc", "--remount-ro", "/proc",
        "--ro-bind", worker, "/worker", "--ro-bind", library, f"{LIB}/libduckdb.so",
    ]
    for path in LIBRARIES:
        args.extend(["--ro-bind", path, path])
    return args


def child(base, fixture, command, data=b"", *, preflight=False):
    with fixture.open("rb") as source:
        fd = source.fileno()
        args = [*base, "--ro-bind-fd", str(fd), "/input", "--remount-ro", "/", "--", *command]
        result = subprocess.run(args, input=data, capture_output=True, timeout=10,
                                env={}, pass_fds=(fd,))
    if result.returncode:
        reason = result.stderr[:400].decode(errors="replace").strip()
        error = Unavailable if preflight else RuntimeError
        raise error(f"{fixture.name}: child exited {result.returncode}, stderr {reason!r}")
    return result.stdout


def preflight(base):
    # Inspect a separate child. None of these inspection tools goes into the
    # worker's filesystem. Every child uses the same namespace options.
    args = base.copy()
    for tool in ["dash", "readlink", "cat"]:
        args.extend(["--ro-bind", f"/usr/bin/{tool}", f"/{tool}"])
    inspect = """
        /readlink /proc/self/ns/net
        for file in /proc/net/dev /proc/net/route /proc/self/status /proc/self/mountinfo
        do
            echo ===
            /cat "$file"
        done
    """
    output = child(args, FIXTURES / "pings.csv", ["/dash", "-ec", inspect], preflight=True)
    net, devices, routes, status, mounts = output.decode().split("===\n")
    if not net.startswith("net:[") or net.strip() == os.readlink("/proc/self/ns/net"):
        raise RuntimeError("network namespace was not separated")
    interfaces = [line.split(":")[0].strip() for line in devices.splitlines()[2:]]
    if interfaces != ["lo"] or any(not row.startswith("Iface") for row in routes.splitlines()):
        raise RuntimeError("expected only loopback and no IPv4 routes")
    caps = next((line for line in status.splitlines() if line.startswith("CapEff:")), "")
    if not caps or int(caps.split()[1], 16):
        raise RuntimeError("expected zero effective capabilities")
    options = {fields[4]: fields[5].split(",") for fields in map(str.split, mounts.splitlines())}
    for path in ["/", "/input", "/proc", "/worker", f"{LIB}/libduckdb.so", *LIBRARIES]:
        if "ro" not in options.get(path, ()):
            raise RuntimeError(f"{path} is missing or writable")


def job(fixture, path):
    # Fixed synthetic job, independent of the compiler. Never accept SQL from
    # the command line. Input columns are bound by name by the real worker.
    groups = (
        "SELECT geox_h3(geox_degrees(c2, 90), geox_degrees(c1, 180), "
        "CAST($1 AS INTEGER)) AS cell, count(*) AS events FROM input "
        "WHERE c1 IS NOT NULL AND c2 IS NOT NULL GROUP BY cell"
    )
    return {
        "version": 4,
        "input": {"path": path, "format": "Csv" if fixture.suffix == ".csv" else "Parquet"},
        "query": {
            "input_columns": [{"name": n, "ty": "Float64"} for n in ["lon", "lat"]],
            "sql": f"SELECT printf('%x', cell), events FROM ({groups}) ORDER BY cell",
            "parameters": [{"Int64": 2}],
            "processed_sql": "SELECT count(*) FROM input WHERE c1 IS NOT NULL AND c2 IS NOT NULL",
            "groups_sql": f"SELECT count(*) FROM ({groups})",
            "output": [{"name": n, "json": False} for n in ["cell", "events"]],
        },
        "max_input_bytes": fixture.stat().st_size, "max_rows": 1,
        "preview_limit": None, "memory_limit_bytes": 1 << 30,
    }


def exercise(base):
    for name, expected in [
        ("reordered.csv", None), ("pings.parquet", None),
        ("duplicate-header.csv", "DuplicateHeader"), ("invalid-coordinate.csv", "Coordinate"),
        ("pings.csv", "Engine"),
    ]:
        fixture = FIXTURES / name
        # The last job deliberately names the host path instead of /input.
        path = str(fixture) if expected == "Engine" else "/input"
        data = json.dumps(job(fixture, path)).encode()
        response = json.loads(child(base, fixture, ["/worker"], data))
        if not isinstance(response, dict):
            raise RuntimeError(f"{name}: malformed worker reply")
        if expected:
            failure = response.get("Failed", {})
            if not isinstance(failure, dict) or failure.get("failure") != expected:
                raise RuntimeError(f"{name}: expected {expected} failure")
            if expected == "Engine" and "(os error 2)" not in failure.get("message", ""):
                raise RuntimeError(f"{name}: expected the host path to be absent")
            continue
        result = response.get("Done", {})
        if (not isinstance(result, dict) or result.get("rows") != [["822d57fffffffff", 2]]
                or [result.get(k) for k in ("input_rows", "processed_rows", "groups", "output_rows")]
                != [3, 2, 1, 1]
                or not isinstance(result.get("provenance"), dict)
                or result["provenance"].get("input_hash") != "sha256:" + digest(fixture)):
            raise RuntimeError(f"{name}: unexpected result, counts or input digest")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("worker", type=Path, help="trusted geox-worker executable")
    parser.add_argument("library", type=Path, help="pinned libduckdb.so")
    args = parser.parse_args()
    try:
        base = launcher(args.worker.resolve(), args.library.resolve())
        preflight(base)
        exercise(base)
    except Unavailable as error:
        print(f"Probe unavailable: {error}", file=sys.stderr)
        return 2
    except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
        print(f"Probe failed: {error}", file=sys.stderr)
        return 1
    print("Linux fixture probe passed. Normal GeoX execution is unchanged.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
