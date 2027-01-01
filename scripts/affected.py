"""Recheck the eight first-run preview cases against a trusted Linux build."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "fixtures/first-run"
LOADER = Path("/lib64/ld-linux-x86-64.so.2")
# Each case uses main.geox, geox.toml and exactly one synthetic input.
# Expected rows and input counts, or the required rejection diagnostic.
CASES = {
    "pings.csv": ("expected.json", 3),
    "reordered.csv": ("expected.json", 3),
    "pings.parquet": ("expected.json", 3),
    "multi-cell.csv": ("multi-cell.expected.json", 4),
    "multi-cell.parquet": ("multi-cell.expected.json", 4),
    "duplicate-header.csv": "GX-SCHEMA-001",
    "invalid-coordinate.csv": "GX-DATA-001",
    "invalid-coordinate.parquet": "GX-DATA-001",
}


def resolve(path):
    try:
        return path.resolve(strict=True)
    except RuntimeError as error:  # Path.resolve reports symlink loops this way before 3.13.
        raise ValueError(str(error)) from error


def identity(path):
    resolved = resolve(path)
    if not resolved.is_file():
        raise ValueError("expected a regular build dependency")
    with resolved.open("rb") as source:
        digest = hashlib.file_digest(source, "sha256").digest()
    return path, resolved, resolved.stat().st_mode, digest


def build_inputs(cli):
    """Re-resolve the empty-environment dynamic dependencies of both binaries."""
    worker = cli.with_name("geox-worker")
    libraries = {LOADER}
    for binary in (cli, worker):
        if not binary.is_file() or not os.access(binary, os.X_OK):
            raise ValueError("missing executable")
        result = subprocess.run([LOADER, "--list", binary], cwd="/", env={},
                                capture_output=True, text=True, timeout=10, check=True)
        if result.stderr or not result.stdout:
            raise ValueError("unrecognized loader report")
        for line in result.stdout.splitlines():
            match = re.fullmatch(r"\s*(?:\S+ => )?(/.+|linux-vdso\.so\.1) \(0x[0-9a-f]+\)", line)
            if not match:
                raise ValueError("unresolved library")
            if match[1] != "linux-vdso.so.1":
                libraries.add(Path(match[1]))
    if not any(path.name == "libduckdb.so" for path in libraries):
        raise ValueError("unresolved DuckDB")
    return {
        "runner": identity(Path(__file__)),
        "pins": tuple(identity(ROOT / name) for name in
                      ("Cargo.lock", "rust-toolchain.toml", "scripts/setup-duckdb.sh")),
        "cli": identity(cli),
        "worker": identity(worker),
        "libraries": tuple(map(identity, sorted(libraries))),
    }


def snapshot(directory):
    names = {"main.geox", "geox.toml", *CASES}
    names.update(case[0] for case in CASES.values() if isinstance(case, tuple))
    files = {}
    for name in sorted(names):
        path = directory / name
        if path.is_symlink() or not path.is_file() or path.stat().st_size > 1024 * 1024:
            raise ValueError(f"expected a small regular fixture file for {name}")
        files[name] = path.read_bytes()
    return files


def can_select(files):
    # Other input types and joins may load libraries outside the loader report.
    # TOML escapes make a byte search for polygon declarations insufficient.
    if b"spatial_join" in files["main.geox"]:
        return False
    try:
        datasets = tomllib.loads(files["geox.toml"].decode())["datasets"]
        schema = datasets["pings"]["schema"]
        return (list(datasets) == ["pings"] and isinstance(schema, dict) and bool(schema)
                and all(field in ("Float64", "Float64?") for field in schema.values()))
    except (KeyError, TypeError, ValueError, RecursionError):
        return False


def exercise(cli, files, dataset, case):
    # No shared output, ambient worker override or access to other cases.
    manifest = files["geox.toml"].replace(b'path = "pings.csv"', f'path = "{dataset}"'.encode())
    fmt = Path(dataset).suffix[1:]
    manifest = manifest.replace(b'format = "csv"', f'format = "{fmt}"'.encode())
    template = tomllib.loads(manifest.decode())
    datasets = template["datasets"]
    if (list(datasets) != ["pings"] or datasets["pings"]["path"] != dataset
            or datasets["pings"]["format"] != fmt):
        raise ValueError("unexpected first-run dataset binding")
    with tempfile.TemporaryDirectory() as tmp:
        project = Path(tmp)
        (project / "geox.toml").write_bytes(manifest)
        for name in ("main.geox", dataset):
            (project / name).write_bytes(files[name])
        proc = subprocess.run([cli, "preview", "main.geox", "--limit", "2", "--json"],
                              cwd=project, env={}, capture_output=True, timeout=30)
    report = json.loads(proc.stdout)
    if proc.stderr or type(report["schema_version"]) is not int or report["schema_version"] != 1:
        raise ValueError("unexpected CLI response")
    if isinstance(case, str):
        if (proc.returncode != 5 or report["ok"] is not False
                or [error["code"] for error in report["diagnostics"]] != [case]
                or {"preview", "run", "counts"} & report.keys()):
            raise ValueError(f"expected {case} without results")
        return
    if proc.returncode != 0 or report["ok"] is not True or report["diagnostics"] != []:
        raise ValueError("expected successful preview")
    expected, total = case
    rows = json.loads(files[expected])
    counts = dict(input=total, processed=total - 1, filtered=1, invalid=0,
                  groups=len(rows), output=len(rows))
    preview = report["preview"]
    # JSON comparisons must distinguish true, 1 and 1.0.
    wanted = dict(version=2, sampling="output_prefix", requested_limit=2,
                  effective_limit=min(2, template["policy"]["max_output_rows"]),
                  rows=rows, counts=counts, returned=len(rows), ordered=True,
                  partial=False, input_sampled=False)
    actual = {key: preview[key] for key in wanted}
    if (json.dumps(actual, sort_keys=True) != json.dumps(wanted, sort_keys=True)
            or preview["policy"]["network"] is not False
            or preview["policy"]["write"] is not False):
        raise ValueError("preview rows, counts, ordering or policy differ")


class Session:
    """Only the last round's passing cases can be skipped."""

    def __init__(self, cli, directory=FIXTURES, *, cache=True):
        self.cli = cli
        self.directory = directory
        self.cache = cache
        self.passed = {}
        self.runner = identity(Path(__file__))

    def check(self):
        previous, self.passed = self.passed, {}
        if identity(Path(__file__)) != self.runner:
            raise ValueError("restart the session after editing the runner")
        files = snapshot(self.directory)
        cli = resolve(self.cli)
        disabled = None
        common = {}
        if not self.cache:
            disabled = "disabled"
        elif not can_select(files):
            disabled = "outside_first_run"
        else:
            try:
                common = build_inputs(cli)
            except (OSError, ValueError, subprocess.SubprocessError):
                disabled = "unknown_build"
        report = {}
        for dataset, case in CASES.items():
            names = ["main.geox", "geox.toml", dataset]
            if isinstance(case, tuple):
                names.append(case[0])
            inputs = {**common, "case": case, **{name: files[name] for name in names}}
            old = previous.get(dataset)
            if disabled:
                reasons = [disabled]
            elif old is None:
                reasons = ["no_previous_pass"]
            else:
                reasons = [name for name in inputs if inputs[name] != old.get(name)]
            result = {"ran": bool(reasons), "reasons": reasons, "ok": True}
            if reasons:
                try:
                    exercise(cli, files, dataset, case)
                except (OSError, KeyError, TypeError, ValueError, RecursionError,
                        subprocess.SubprocessError) as error:
                    result.update(ok=False, error=str(error))
            if result["ok"] and not disabled:
                self.passed[dataset] = inputs
            report[dataset] = result
        return {"ok": all(case["ok"] for case in report.values()), "cases": report}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("geox", type=Path, help="built CLI beside its matching worker")
    parser.add_argument("--watch", action="store_true", help="press Enter to repeat, EOF to exit")
    parser.add_argument("--no-cache", action="store_true", help="run all cases in every round")
    args = parser.parse_args()
    session = Session(args.geox, cache=not args.no_cache)
    while True:
        try:
            report = session.check()
        except (OSError, ValueError) as error:
            report = {"ok": False, "error": str(error)}
        print(json.dumps(report), flush=True)
        if not args.watch or not sys.stdin.readline():
            return int(not report["ok"])


if __name__ == "__main__":
    sys.exit(main())
