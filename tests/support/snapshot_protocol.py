"""Exercise a trusted GeoX worker's descriptor protocol on temporary Linux fixtures.

Run python3 -B tests/support/snapshot_protocol.py target/debug/geox-worker.
This is a direct protocol test with fixed synthetic jobs. The CLI's production
launcher and OS restrictions are tested separately by tests/sandbox.rs.
"""

import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
from contextlib import ExitStack

MFD_NOEXEC_SEAL = 0x08
F_SEAL_EXEC = 0x20
CONTENT_SEALS = (
    fcntl.F_SEAL_WRITE | fcntl.F_SEAL_SHRINK | fcntl.F_SEAL_GROW | fcntl.F_SEAL_SEAL
)


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def run_job(worker, src, copy, fields, size, version=8):
    job = {
        "version": version,
        "input": fields,
        "query": {
            "input_columns": [{"name": "n", "ty": "Int64"}],
            "sql": "SELECT sum(c1)::BIGINT FROM input",
            "parameters": [],
            "processed_sql": "SELECT count(*) FROM input",
            "groups_sql": "SELECT 1::BIGINT",
            "output": [{"name": "total", "json": False}],
        },
        "max_input_bytes": size,
        "max_rows": 1,
        "preview_limit": None,
        "memory_limit_bytes": 1 << 30,
    }
    proc = subprocess.run(
        [worker], input=json.dumps(job), text=True, pass_fds=(src, copy),
        env={}, capture_output=True, timeout=10, check=True,
    )
    return json.loads(proc.stdout)


def descriptors(src, copy):
    return {
        "inherited_fd": src, "snapshot_fd": copy,
        "path": f"/proc/self/fd/{src}", "format": "Csv",
    }


def rejection_cases(worker, path, src):
    # Descriptor 9999 is deliberately absent from pass_fds.
    invalid = [
        ("missing source", {"inherited_fd": None}),
        ("missing copy", {"snapshot_fd": None}),
        ("same descriptor", {"snapshot_fd": src}),
        ("duplicate descriptor", {}),
        ("closed source", {"inherited_fd": 9999, "path": "/proc/self/fd/9999"}),
        ("closed copy", {"snapshot_fd": 9999}),
        ("negative source", {"inherited_fd": -1, "path": "/proc/self/fd/-1"}),
        ("negative copy", {"snapshot_fd": -1}),
        ("stdin", {"inherited_fd": 0, "path": "/proc/self/fd/0"}),
        ("stdout", {"snapshot_fd": 1}),
        ("host filename", {"path": str(path)}),
        ("wrong JSON type", {"snapshot_fd": "bad"}),
        ("out of range", {"snapshot_fd": 1 << 32}),
        ("old version", {}),
        ("nonempty copy", {}),
        ("ordinary file", {}),
        ("already sealed", {}),
        ("undersized limit", {}),
    ]
    original = path.read_bytes()
    for name, changes in invalid:
        with ExitStack() as stack:
            if name == "duplicate descriptor":
                copy = os.dup(src)
            elif name == "ordinary file":
                copy = os.open(path, os.O_RDONLY)
            else:
                copy = os.memfd_create("test", os.MFD_ALLOW_SEALING | MFD_NOEXEC_SEAL)
            stack.callback(os.close, copy)
            if name == "nonempty copy":
                os.write(copy, b"existing data")
            if name == "already sealed":
                fcntl.fcntl(copy, fcntl.F_ADD_SEALS, CONTENT_SEALS)
            # A duplicate O_PATH handle has metadata access only.
            before = os.fstat(copy).st_size
            fields = descriptors(src, copy) | changes
            if name.startswith("missing"):
                fields = {k: v for k, v in fields.items() if v is not None}
            reply = run_job(
                worker, src, copy, fields,
                len(original) - int(name == "undersized limit"),
                version=7 if name == "old version" else 8,
            )
            failed = reply.get("Failed", {}).get("failure")
            if name == "undersized limit":
                require(failed == {"InputSize": {"bytes": len(original)}}, name)
            else:
                require(failed == "Engine", name)
            require("Done" not in reply, name)
            require(path.read_bytes() == original, f"{name} changed the source")
            require(os.fstat(copy).st_size == before, f"{name} changed the copy size")
            if name == "nonempty copy":
                require(os.pread(copy, before, 0) == b"existing data", name)
    return len(invalid)


def sealed_copy(worker, path, src, copy):
    original = b"n\n" + b"1\n" * 100_000
    path.write_bytes(original)
    reply = run_job(worker, src, copy, descriptors(src, copy), len(original))
    result = reply["Done"]
    # Make the change after the reply so the test has no scheduling dependency.
    path.write_bytes(original.replace(b"1", b"2"))
    saved = os.pread(copy, len(original) + 1, 0)
    require(saved == original, "snapshot differs from the source at copy time")
    require(result["rows"] == [[100_000]], "wrong aggregate")
    require(result["provenance"]["input_bytes"] == len(saved), "wrong size")
    digest = "sha256:" + hashlib.sha256(saved).hexdigest()
    require(result["provenance"]["input_hash"] == digest, "wrong digest")
    seals = fcntl.fcntl(copy, fcntl.F_GET_SEALS)
    require(seals == F_SEAL_EXEC | CONTENT_SEALS, "missing seals")
    for action in (
        lambda: os.ftruncate(copy, 0),
        lambda: os.ftruncate(copy, len(original) + 1),
        lambda: os.pwrite(copy, b"9", 2),
    ):
        try:
            action()
        except PermissionError:
            continue
        raise AssertionError("the sealed copy was mutable")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("worker", type=Path)
    worker = parser.parse_args().worker.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp, ExitStack() as stack:
        path = Path(tmp) / "numbers.csv"
        path.write_bytes(b"n\n3\n2\n")
        src = os.open(path, os.O_PATH)
        stack.callback(os.close, src)
        count = rejection_cases(worker, path, src)
        copy = os.memfd_create("test", os.MFD_ALLOW_SEALING | MFD_NOEXEC_SEAL)
        stack.callback(os.close, copy)
        sealed_copy(worker, path, src, copy)
    print(f"Passed {count} protocol rejections and the sealed-copy checks.")


if __name__ == "__main__":
    main()
