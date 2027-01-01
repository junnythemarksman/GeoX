"""Recheck first-run previews or open-data examples against a trusted Linux build."""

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
# The sandbox permits these two paths and the worker loads GEOS at runtime.
# Keep in sync with src/spatial.rs.
GEOS_C = Path("/lib/x86_64-linux-gnu/libgeos_c.so.1.18.1")
GEOS_CORE = Path("/lib/x86_64-linux-gnu/libgeos.so.3.12.1")
GEOS_VERSION = "3.12.1-CAPI-1.18.1"
# From the Natural Earth rings in examples/boundaries-real/prepare.py.
STATE_COORDINATES = "sha256:2557ec62014a394349f588b8bd5d5c2a4677b9c78fddf76432c5617a57881819"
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
    data: str
    expected: str
    total: int
    filtered: int
    groups: int
    ordered: bool = True
    zones: str | None = None
    geometry: str | None = None

    @property
    def geos(self):
        return bool(self.zones) or self.data.endswith(".parquet")


REAL_CASES = {
    "usgs-earthquakes/cells.geox": Example("earthquakes", "earthquakes.csv", "expected-cells.json", 133, 0, 80),
    "usgs-earthquakes/daily.geox": Example("earthquakes", "earthquakes.csv", "expected-daily.json", 133, 0, 30),
    "weather-real/main.geox": Example("weather", "weather.csv", "expected.json", 504, 333, 15),
}

SPATIAL_CASES = {
    "transit-real/main.geox": Example("stops", "glasgow.csv", "expected.json", 45, 31, 14,
                                     ordered=False, geometry="station"),
    "boundaries-real/main.geox": Example("states", "states.parquet", "expected.json", 6, 0, 6, ordered=False),
    "boundaries-real/map.geox": Example("states", "states.parquet", "expected.json", 6, 0, 6,
                                        ordered=False, geometry="shape"),
    "join-real/main.geox": Example("places", "places.csv", "expected.json", 82, 0, 3, zones="states.csv"),
    "join-real/pairs.geox": Example("places", "places.csv", "expected-pairs.json", 82, 0, 79, zones="states.csv"),
}


def dependencies(name, case):
    if isinstance(case, Example):
        local = ["geox.toml", case.data, case.expected]
        if case.zones:
            local.append(case.zones)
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


def linked_libraries(*binaries):
    """Re-resolve dynamic dependencies with the same empty environment as the CLI."""
    libraries = {LOADER}
    for binary in binaries:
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
    return libraries


def geos_inputs():
    libraries = linked_libraries(GEOS_C)
    # An unrelated dependency may be the target of a misdirected core link.
    if not any(path.name == GEOS_CORE.name and resolve(path) == resolve(GEOS_CORE)
               for path in libraries):
        raise ValueError("unresolved GEOS core")
    return tuple(map(identity, sorted(libraries | {GEOS_C, GEOS_CORE})))


def build_inputs(cli):
    worker = cli.with_name("geox-worker")
    for binary in (cli, worker):
        if not binary.is_file() or not os.access(binary, os.X_OK):
            raise ValueError("missing executable")
    libraries = linked_libraries(cli, worker)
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

    def invalid_number(value):
        raise ValueError(f"invalid JSON number {value}")

    return json.loads(data, object_pairs_hook=unique, parse_constant=invalid_number)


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


def records(rows, ordered):
    if not isinstance(rows, list) or not all(isinstance(row, dict) for row in rows):
        raise ValueError("expected a list of records")
    # Compare unordered results as multisets so duplicate rows still count.
    encoded = [encode(row) for row in rows]
    return encoded if ordered else sorted(encoded)


def verify_preview(preview, rows, counts, limit, template, ordered=True):
    wanted = dict(version=2, sampling="output_prefix", requested_limit=limit,
                  effective_limit=min(limit, template["policy"]["max_output_rows"]),
                  counts=counts, returned=len(rows), ordered=ordered,
                  partial=False, input_sampled=False)
    actual = {key: preview[key] for key in wanted}
    if (encode(actual) != encode(wanted)
            or records(preview["rows"], ordered) != records(rows, ordered)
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


def check_bindings(template, source, case):
    datasets = template["datasets"]
    expected = {case.dataset: case.data}
    if case.zones:
        expected["states"] = case.zones
    if (not isinstance(datasets, dict) or datasets.keys() != expected.keys()
            or template["policy"]["network"] is not False
            or (not case.zones and b"spatial_join" in source)):
        raise ValueError("unexpected datasets, join or network request")
    for dataset, filename in expected.items():
        binding = datasets[dataset]
        schema = binding["schema"]
        if (binding["path"] != filename or binding["format"] != Path(filename).suffix[1:]
                or not isinstance(schema, dict) or not schema):
            raise ValueError("unexpected dataset binding")
        if filename.endswith(".parquet"):
            if schema != {"state": "String", "shape": "MultiPolygon<OGC:CRS84>"}:
                raise ValueError("unexpected polygon schema")
        elif any(field not in ("Float64", "Int64", "String", "Timestamp<UTC,ms>")
                 for field in schema.values()):
            raise ValueError("unexpected CSV schema")


def verify_plan(check, plan, query, template, case):
    ir = plan["ir"]
    nodes = ir["nodes"]
    if (encode(ir["ir_version"]) != "5" or not isinstance(nodes, list) or not nodes
            or ir["root"] != nodes[-1]["id"] or check["file"] != query or plan["file"] != query
            or plan["requested_policy"]["network"] is not False
            or plan["requested_policy"]["granted"] is not False
            or not re.fullmatch("sha256:[0-9a-f]{64}", plan["semantic_hash"])):
        raise ValueError("unexpected plan version, identity or policy")

    def declared(dataset):
        schema = template["datasets"][dataset]["schema"]
        return [dict(name=name, type=ty, nullable=False) for name, ty in schema.items()]

    # These matrices admit only non-null fields. Compare lists to preserve
    # declaration order, even for columns the query does not use.
    scan = nodes[0]
    fields = [{key: field[key] for key in ("name", "type", "nullable")} for field in scan["output"]]
    if (check["dataset"] != case.dataset or scan["op"] != "scan" or scan["dataset"] != case.dataset
            or scan["format"] != Path(case.data).suffix[1:]
            or encode(fields) != encode(declared(case.dataset))):
        raise ValueError("scan schema differs from the manifest")
    joins = [node["zones_3857"] for node in nodes if node["op"] == "spatial_join"]
    expected = [dict(dataset="states", format="csv", schema=declared("states"))] if case.zones else []
    if encode(joins) != encode(expected):
        raise ValueError("join schema differs from the manifest")
    output = [dict(name=field["name"], type=field["type"]) for field in nodes[-1]["output"]]
    if encode(check["output"]) != encode(output):
        raise ValueError("checked output schema differs from the plan")
    return nodes


def verify_join(report, case, left, right):
    def snapshot_info(dataset, data, rows):
        return dict(dataset=dataset, format="csv", hash_basis="sealed_snapshot_after_copy",
                    hash=digest(data), bytes=len(data), rows=rows)

    expected = dict(left=snapshot_info(case.dataset, left, case.total),
                    right=snapshot_info("states", right, 3),
                    combined_bytes=len(left) + len(right))
    if encode(report["join_inputs"]) != encode(expected):
        raise ValueError("join input snapshots differ")


def map_reference(rows, preview):
    # Validate all coordinates independently before pairing them with the
    # reference areas. State keys allow the preview and file to differ in order.
    coords = {row["state"]: row["shape"]["coordinates"] for row in preview}
    if digest(encode(coords).encode()) != STATE_COORDINATES:
        raise ValueError("state coordinates differ from the reference")
    return [dict(shape=dict(type="MultiPolygon", coordinates=coords[row["state"]]), **row)
            for row in rows]


def geojson_features(rows, column):
    features = []
    for row in rows:
        properties = dict(row)
        geometry = properties.pop(column)
        if column == "station":
            geometry = dict(type="Point", coordinates=[geometry["lon"], geometry["lat"]])
        features.append(dict(type="Feature", geometry=geometry, properties=properties))
    return features


def exercise_example(cli, files, name, case):
    source, manifest, data, expected, *zones = dependencies(name, case)
    template = tomllib.loads(files[manifest].decode())
    check_bindings(template, files[source], case)
    rows = parse_json(files[expected])
    if not isinstance(rows, list) or len(rows) != case.groups:
        raise ValueError("unexpected number of reference records")
    counts = dict(input=case.total, processed=case.total - case.filtered, filtered=case.filtered,
                  invalid=0, groups=case.groups, output=case.groups)
    if zones:
        counts["join"] = dict(left=82, matched=79, unmatched=3, pairs=79, multi_match=0)
    with tempfile.TemporaryDirectory() as tmp:
        project = Path(tmp)
        for file in (source, manifest, data, *zones):
            (project / Path(file).name).write_bytes(files[file])
        out = project / "out"
        out.mkdir()
        query = Path(source).name
        check = invoke(cli, project, "check", query)["check"]
        plan = invoke(cli, project, "plan", query)["plan"]
        nodes = verify_plan(check, plan, query, template, case)
        report = invoke(cli, project, "preview", query, "--limit", str(case.groups))
        if case.geometry == "shape":
            rows = map_reference(rows, report["preview"]["rows"])
        verify_preview(report["preview"], rows, counts, case.groups, template, case.ordered)
        if zones:
            verify_join(report["preview"], case, files[data], files[zones[0]])
        if any(out.iterdir()):
            raise ValueError("preview wrote a file")
        for fmt in (("json", "geojson") if case.geometry else ("json",)):
            args = ("run", query, "--output", f"out/result.{fmt}")
            report = invoke(cli, project, *args)
            run = report["run"]
            output = project / args[-1]
            published = output.read_bytes()
            actual = parse_json(published)
            wanted = rows
            if fmt == "geojson":
                if actual["type"] != "FeatureCollection":
                    raise ValueError("expected a GeoJSON FeatureCollection")
                actual = actual["features"]
                wanted = geojson_features(rows, case.geometry)
            if (records(actual, case.ordered) != records(wanted, case.ordered)
                    or encode(report["counts"]) != encode(counts)
                    or encode(run["counts"]) != encode(counts)):
                raise ValueError("published rows or counts differ")
            if run["policy"]["network"] is not False or run["policy"]["granted"] is not True:
                raise ValueError("expected an offline grant")
            if (encode(run["input"]["schema"]) != encode(nodes[0]["output"])
                    or encode(run["output"]["schema"]) != encode(nodes[-1]["output"])):
                raise ValueError("published schema differs from the plan")
            if (encode(run["version"]) != "4" or encode(run["versions"]["ir"]) != "5"
                    or run["plan"]["operations"] != [node["op"] for node in nodes]
                    or run["plan"]["effects"] != plan["effects"]
                    or run["plan"]["semantic_hash"] != plan["semantic_hash"]
                    or run["source_hash"] != digest(files[source]) or run["input"]["dataset"] != case.dataset
                    or run["input"]["format"] != Path(data).suffix[1:]
                    or run["input"]["hash_basis"] != "sealed_snapshot_after_copy"
                    or encode(run["input"]["bytes"]) != encode(len(files[data]))
                    or run["output"]["format"] != fmt
                    or encode(run["output"]["bytes"]) != encode(len(published))
                    or run["input"]["hash"] != digest(files[data])
                    or run["output"]["hash"] != digest(published)):
                raise ValueError("plan, source, input or output identity differs")
            if case.geos and run["versions"]["geos"] != GEOS_VERSION:
                raise ValueError("unexpected GEOS version")
            if zones:
                verify_join(run, case, files[data], files[zones[0]])
            before = output.stat()
            invoke(cli, project, *args, rejection="GX-RUN-006")
            after = output.stat()
            if (before.st_ino != after.st_ino or before.st_ctime_ns != after.st_ctime_ns
                    or output.read_bytes() != published):
                raise ValueError("failed publication changed the existing result")


class Session:
    """Only the last round's passing cases can be skipped."""

    def __init__(self, cli, directory=None, *, cache=True, real=False, spatial=False):
        if real and spatial:
            raise ValueError("select only one example matrix")
        self.cli = cli
        self.directory = directory or (EXAMPLES if real or spatial else FIXTURES)
        self.cases = SPATIAL_CASES if spatial else REAL_CASES if real else CASES
        self.cache = cache
        self.passed = {}
        self.runner = identity(Path(__file__))

    def check(self):
        previous, self.passed = self.passed, {}
        if identity(Path(__file__)) != self.runner:
            raise ValueError("restart the session after editing the runner")
        files = snapshot(self.directory, self.cases)
        cli = resolve(self.cli)
        disabled = None
        common = {}
        geos = None
        if not self.cache:
            disabled = "disabled"
        elif self.cases is CASES and not can_select(files):
            disabled = "outside_first_run"
        else:
            try:
                common = build_inputs(cli)
            except (OSError, ValueError, subprocess.SubprocessError):
                disabled = "unknown_build"
        if self.cases is SPATIAL_CASES and not disabled:
            try:
                geos = geos_inputs()
            except (OSError, ValueError, subprocess.SubprocessError):
                # Only the join and polygon cases load GEOS.
                pass
        report = {}
        execute = exercise if self.cases is CASES else exercise_example
        for identifier, case in self.cases.items():
            names = dependencies(identifier, case)
            inputs = {**common, "case": case, **{name: files[name] for name in names}}
            bypass = disabled
            if not bypass and isinstance(case, Example) and case.geos:
                if geos is None:
                    bypass = "unknown_geos"
                else:
                    inputs["geos"] = geos
            old = previous.get(identifier)
            if bypass:
                reasons = [bypass]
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
            if result["ok"] and not bypass:
                self.passed[identifier] = inputs
            report[identifier] = result
        return {"ok": all(case["ok"] for case in report.values()), "cases": report}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("geox", type=Path, help="built CLI beside its matching worker")
    matrix = parser.add_mutually_exclusive_group()
    matrix.add_argument("--real", action="store_true", help="test ordered USGS and weather CSV programs")
    matrix.add_argument("--spatial", action="store_true", help="test transit, polygon and join programs")
    parser.add_argument("--watch", action="store_true", help="press Enter to repeat, EOF to exit")
    parser.add_argument("--no-cache", action="store_true", help="run all cases in every round")
    args = parser.parse_args()
    session = Session(args.geox, cache=not args.no_cache, real=args.real, spatial=args.spatial)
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
