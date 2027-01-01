"""Recheck first-run previews or ordered open-data examples against a trusted Linux build."""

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
from typing import NamedTuple

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "fixtures/first-run"
EXAMPLES = ROOT / "examples"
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


class Example(NamedTuple):
    dataset: str
    expected: str
    total: int
    filtered: int
    groups: int


REAL_CASES = {
    "usgs-earthquakes/cells.geox": Example("earthquakes", "expected-cells.json", 133, 0, 80),
    "usgs-earthquakes/daily.geox": Example("earthquakes", "expected-daily.json", 133, 0, 30),
    "weather-real/main.geox": Example("weather", "expected.json", 504, 333, 15),
}


def dependencies(name, case):
    if isinstance(case, Example):
        local = ("geox.toml", case.dataset + ".csv", case.expected)
        return [name] + [str(Path(name).with_name(file)) for file in local]
    return ["main.geox", "geox.toml", name] + ([case[0]] if isinstance(case, tuple) else [])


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


def snapshot(directory, cases=CASES):
    names = {file for name, case in cases.items() for file in dependencies(name, case)}
    files = {}
    for name in sorted(names):
        path = directory / name
        if (directory.is_symlink() or path.parent.is_symlink() or path.is_symlink()
                or not path.is_file()):
            raise ValueError(f"expected a small regular fixture file for {name}")
        with path.open("rb") as source:
            files[name] = source.read(1024 * 1024 + 1)
        if len(files[name]) > 1024 * 1024:
            raise ValueError(f"expected a small regular fixture file for {name}")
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


def parse_json(data):
    def unique(pairs):
        fields = dict(pairs)
        if len(fields) != len(pairs):
            raise ValueError("duplicate JSON field")
        return fields

    return json.loads(data, object_pairs_hook=unique)


def encode(value):
    # JSON comparisons must distinguish true, 1 and 1.0.
    return json.dumps(value, sort_keys=True, allow_nan=False)


def invoke(cli, project, *args, rejection=None):
    proc = subprocess.run([cli, *args, "--json"], cwd=project, env={},
                          capture_output=True, timeout=30)
    report = parse_json(proc.stdout)
    if proc.stderr or type(report["schema_version"]) is not int or report["schema_version"] != 1:
        raise ValueError("unexpected CLI response")
    if rejection:
        if (proc.returncode != 5 or report["ok"] is not False
                or [error["code"] for error in report["diagnostics"]] != [rejection]
                or {"preview", "run", "counts", "rows"} & report.keys()):
            raise ValueError(f"expected {rejection} without results")
    elif proc.returncode != 0 or report["ok"] is not True or report["diagnostics"] != []:
        raise ValueError(f"expected successful {args[0]}")
    return report


def verify_preview(preview, rows, counts, limit, template):
    wanted = dict(version=2, sampling="output_prefix", requested_limit=limit,
                  effective_limit=min(limit, template["policy"]["max_output_rows"]),
                  rows=rows, counts=counts, returned=len(rows), ordered=True,
                  partial=False, input_sampled=False)
    actual = {key: preview[key] for key in wanted}
    if (encode(actual) != encode(wanted)
            or preview["policy"]["network"] is not False
            or preview["policy"]["write"] is not False):
        raise ValueError("preview rows, counts, ordering or policy differ")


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
        report = invoke(cli, project, "preview", "main.geox", "--limit", "2",
                        rejection=case if isinstance(case, str) else None)
    if isinstance(case, str):
        return
    expected, total = case
    rows = parse_json(files[expected])
    counts = dict(input=total, processed=total - 1, filtered=1, invalid=0,
                  groups=len(rows), output=len(rows))
    verify_preview(report["preview"], rows, counts, 2, template)


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def exercise_example(cli, files, name, case):
    source, manifest, data, expected = dependencies(name, case)
    template = tomllib.loads(files[manifest].decode())
    datasets = template["datasets"]
    binding = datasets[case.dataset]
    # Reject dynamic GEOS dependencies, including TOML-escaped type names.
    if (list(datasets) != [case.dataset] or binding["path"] != Path(data).name
            or binding["format"] != "csv" or template["policy"]["network"] is not False
            or b"spatial_join" in files[source] or not isinstance(binding["schema"], dict)
            or any(field not in ("Float64", "Int64", "String", "Timestamp<UTC,ms>")
                   for field in binding["schema"].values())):
        raise ValueError("outside the ordered CSV example profile")
    rows = parse_json(files[expected])
    if not isinstance(rows, list) or len(rows) != case.groups:
        raise ValueError("unexpected number of reference records")
    counts = dict(input=case.total, processed=case.total - case.filtered, filtered=case.filtered,
                  invalid=0, groups=case.groups, output=case.groups)
    with tempfile.TemporaryDirectory() as tmp:
        project = Path(tmp)
        for file in (source, manifest, data):
            (project / Path(file).name).write_bytes(files[file])
        out = project / "out"
        out.mkdir()
        query = Path(source).name
        report = invoke(cli, project, "preview", query, "--limit", str(case.groups))
        verify_preview(report["preview"], rows, counts, case.groups, template)
        if any(out.iterdir()):
            raise ValueError("preview wrote a file")
        args = ("run", query, "--output", "out/result.json")
        report = invoke(cli, project, *args)
        run = report["run"]
        output = out / "result.json"
        published = output.read_bytes()
        if (encode(parse_json(published)) != encode(rows)
                or encode(report["counts"]) != encode(counts)
                or encode(run["counts"]) != encode(counts)):
            raise ValueError("published rows or counts differ")
        if run["policy"]["network"] is not False or run["policy"]["granted"] is not True:
            raise ValueError("expected an offline grant")
        if (run["source_hash"] != digest(files[source]) or run["input"]["dataset"] != case.dataset
                or run["input"]["hash"] != digest(files[data])
                or run["output"]["hash"] != digest(published)):
            raise ValueError("source, input or output identity differs")
        before = output.stat()
        invoke(cli, project, *args, rejection="GX-RUN-006")
        after = output.stat()
        if (before.st_ino != after.st_ino or before.st_ctime_ns != after.st_ctime_ns
                or output.read_bytes() != published):
            raise ValueError("failed publication changed the existing result")


class Session:
    """Only the last round's passing cases can be skipped."""

    def __init__(self, cli, directory=None, *, cache=True, real=False):
        self.cli = cli
        self.directory = directory or (EXAMPLES if real else FIXTURES)
        self.real = real
        self.cache = cache
        self.passed = {}
        self.runner = identity(Path(__file__))

    def check(self):
        previous, self.passed = self.passed, {}
        if identity(Path(__file__)) != self.runner:
            raise ValueError("restart the session after editing the runner")
        cases = REAL_CASES if self.real else CASES
        files = snapshot(self.directory, cases)
        cli = resolve(self.cli)
        disabled = None
        common = {}
        if not self.cache:
            disabled = "disabled"
        elif not self.real and not can_select(files):
            disabled = "outside_first_run"
        else:
            try:
                common = build_inputs(cli)
            except (OSError, ValueError, subprocess.SubprocessError):
                disabled = "unknown_build"
        report = {}
        execute = exercise_example if self.real else exercise
        for identifier, case in cases.items():
            names = dependencies(identifier, case)
            inputs = {**common, "case": case, **{name: files[name] for name in names}}
            old = previous.get(identifier)
            if disabled:
                reasons = [disabled]
            elif old is None:
                reasons = ["no_previous_pass"]
            else:
                reasons = [name for name in inputs if inputs[name] != old.get(name)]
            result = {"ran": bool(reasons), "reasons": reasons, "ok": True}
            if reasons:
                try:
                    execute(cli, files, identifier, case)
                except (OSError, KeyError, TypeError, ValueError, RecursionError,
                        subprocess.SubprocessError) as error:
                    result.update(ok=False, error=str(error))
            if result["ok"] and not disabled:
                self.passed[identifier] = inputs
            report[identifier] = result
        return {"ok": all(case["ok"] for case in report.values()), "cases": report}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("geox", type=Path, help="built CLI beside its matching worker")
    parser.add_argument("--real", action="store_true", help="test ordered USGS and weather CSV programs")
    parser.add_argument("--watch", action="store_true", help="press Enter to repeat, EOF to exit")
    parser.add_argument("--no-cache", action="store_true", help="run all cases in every round")
    args = parser.parse_args()
    session = Session(args.geox, cache=not args.no_cache, real=args.real)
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
