"""Exercise the bundled open-data examples offline with a built GeoX pair."""

import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


EXAMPLES = Path(__file__).resolve().parents[1] / "examples"


def parse_json(data, label):
    def unique_fields(pairs):
        fields = {}
        for name, value in pairs:
            if name in fields:
                raise ValueError(f"duplicate JSON field {name!r}")
            fields[name] = value
        return fields

    def invalid_number(value):
        raise ValueError(f"invalid JSON number {value}")

    try:
        return json.loads(data, object_pairs_hook=unique_fields, parse_constant=invalid_number)
    except ValueError as error:
        raise ValueError(f"{label}: {error}") from error


def read_json(path):
    return parse_json(path.read_bytes(), path)


def project(root, name, *files):
    print(f"Testing {name}", flush=True)
    work = root / name
    (work / "out").mkdir(parents=True)
    for filename in ("geox.toml", *files):
        source = EXAMPLES / name / filename
        if source.is_symlink() or not source.is_file():
            raise ValueError(f"expected a regular file at {source}")
        shutil.copyfile(source, work / filename)
        # Check references even when the example uses its own JSON reader.
        if filename.endswith(".json"):
            read_json(work / filename)
    return work


def reference(work, *args):
    # Use the copied example's modules, independent of PYTHONPATH and PYTHONSAFEPATH.
    subprocess.run([sys.executable, "-B", *args], cwd=work, env={}, check=True, timeout=30)


def digest(path):
    return "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()


def snapshot(path, expected):
    if digest(path) != "sha256:" + expected:
        raise ValueError(f"{path.name} differs from the pinned snapshot")


def encode(value):
    # Python otherwise compares JSON true, 1 and 1.0 as equal.
    return json.dumps(value, sort_keys=True, allow_nan=False)


def records(rows, ordered=False):
    if not isinstance(rows, list) or not all(isinstance(row, dict) for row in rows):
        raise ValueError("expected a list of records")
    encoded = [encode(row) for row in rows]
    return encoded if ordered else sorted(encoded)


def geojson_rows(collection):
    if collection["type"] != "FeatureCollection":
        raise ValueError("expected a FeatureCollection")
    rows = []
    for feature in collection["features"]:
        if feature["type"] != "Feature":
            raise ValueError("expected a Feature")
        geometry = feature["geometry"]
        if geometry["type"] == "Point":
            lon, lat = geometry["coordinates"]
            rows.append(dict(station={"lon": lon, "lat": lat}, **feature["properties"]))
        elif geometry["type"] == "MultiPolygon":
            rows.append(dict(shape=geometry, **feature["properties"]))
        else:
            raise ValueError("unexpected geometry")
    return rows


def exercise(cli, work, source, data, outputs, *, inputs, filtered, groups, ordered=False, zones=None):
    def invoke(*args):
        label = f"{work.name} geox {' '.join(args)}"
        result = subprocess.run([cli, *args, "--json"], cwd=work, stdout=subprocess.PIPE,
                                env={"GEOX_WORKER": str(cli.with_name("geox-worker"))}, timeout=30)
        report = parse_json(result.stdout, f"{label} (exit {result.returncode})")
        if result.returncode or report["ok"] is not True or report["diagnostics"]:
            raise ValueError(f"{label} (exit {result.returncode}): {report['diagnostics']}")
        return report

    counts = dict(input=inputs, filtered=filtered, invalid=0, processed=inputs - filtered,
                  groups=groups, output=groups)
    if zones:
        counts["join"] = dict(left=82, matched=79, unmatched=3, pairs=79, multi_match=0)
    if invoke("fmt", "--check", source)["fmt"]["changed"] is not False:
        raise ValueError(f"{source}: expected formatted source")
    check = invoke("check", source)["check"]
    plan = invoke("plan", source)["plan"]
    if plan["requested_policy"]["network"] is not False:
        raise ValueError(f"{source}: example must not request network access")
    preview = invoke("preview", source, "--limit", str(groups))["preview"]
    wanted = dict(ordered=ordered, partial=False, returned=groups, counts=counts,
                  requested_limit=groups, effective_limit=groups, input_sampled=False)
    actual = {key: preview[key] for key in wanted}
    if encode(actual) != encode(wanted):
        raise ValueError(f"{source}: expected preview {wanted}, got {actual}")
    if preview["policy"]["network"] is not False or preview["policy"]["write"] is not False:
        raise ValueError(f"{source}: expected offline read-only preview")

    for filename in outputs:
        path = work / "out" / filename
        report = invoke("run", source, "--output", f"out/{filename}")
        run = report["run"]
        if run["policy"]["network"] is not False:
            raise ValueError(f"{filename}: expected offline run")
        for section in (run, report):
            if encode(section["counts"]) != encode(counts):
                raise ValueError(f"{filename}: expected {counts}, got {section['counts']}")
        if (run["input"]["dataset"] != check["dataset"]
                or run["input"]["bytes"] != (work / data).stat().st_size
                or run["output"]["bytes"] != path.stat().st_size
                or run["output"]["format"] != path.suffix[1:]):
            raise ValueError(f"{filename}: input dataset, file size or output format mismatch")
        if (run["plan"]["semantic_hash"] != plan["semantic_hash"]
                or run["source_hash"] != digest(work / source)
                or run["input"]["hash"] != digest(work / data)
                or run["output"]["hash"] != digest(path)):
            raise ValueError(f"{filename}: plan, source, input or output hash mismatch")
        if zones:
            for info in (preview["join_inputs"], run["join_inputs"]):
                if info["left"]["hash"] != digest(work / data) or info["right"]["hash"] != digest(work / zones):
                    raise ValueError(f"{filename}: join input hash mismatch")
        rows = read_json(path)
        if path.suffix == ".geojson":
            rows = geojson_rows(rows)
        if len(rows) != groups or records(rows, ordered) != records(preview["rows"], ordered):
            raise ValueError(f"{filename}: results disagree with the full preview")


def verify(cli, root):
    work = project(root, "boundaries-real", "main.geox", "map.geox", "states.parquet", "expected.json")
    snapshot(work / "states.parquet", "6734b082c8a78501f87ecd117948fcc29702f2bd2160c99d1f1c0e515ed28d9c")
    exercise(cli, work, "main.geox", "states.parquet", ["result.json"], inputs=6, filtered=0, groups=6)
    exercise(cli, work, "map.geox", "states.parquet", ["states.geojson"], inputs=6, filtered=0, groups=6)
    expected = records(read_json(work / "expected.json"))
    actual = read_json(work / "out/result.json")
    features = read_json(work / "out/states.geojson")["features"]
    if records(actual) != expected or records([f["properties"] for f in features]) != expected:
        raise ValueError("state areas differ from the reference")
    coordinates = {f["properties"]["state"]: f["geometry"]["coordinates"] for f in features}
    # prepare.py computed this reference from the original Natural Earth rings.
    checksum = hashlib.sha256(json.dumps(coordinates, sort_keys=True).encode()).hexdigest()
    if checksum != "2557ec62014a394349f588b8bd5d5c2a4677b9c78fddf76432c5617a57881819":
        raise ValueError("GeoJSON coordinates differ from the reference")

    work = project(root, "join-real", "main.geox", "pairs.geox", "places.csv", "states.csv",
                   "expected.json", "expected-pairs.json", "verify.py")
    for source, filename, groups in [("main.geox", "result.json", 3), ("pairs.geox", "pairs.json", 79)]:
        exercise(cli, work, source, "places.csv", [filename], inputs=82, filtered=0,
                 groups=groups, ordered=True, zones="states.csv")
    reference(work, "verify.py")

    work = project(root, "transit-real", "main.geox", "glasgow.csv", "expected.json", "verify.py")
    exercise(cli, work, "main.geox", "glasgow.csv", ["result.json", "stations.geojson"],
             inputs=45, filtered=31, groups=14)
    reference(work, "verify.py")

    work = project(root, "usgs-earthquakes", "cells.geox", "daily.geox", "earthquakes.csv",
                   "expected-cells.json", "expected-daily.json", "verify.py")
    for name, groups in [("cells", 80), ("daily", 30)]:
        exercise(cli, work, f"{name}.geox", "earthquakes.csv", [f"{name}.json"],
                 inputs=133, filtered=0, groups=groups, ordered=True)
    reference(work, "verify.py", "out")

    work = project(root, "weather-real", "main.geox", "open-meteo.json", "weather.csv",
                   "expected.json", "prepare.py", "test_prepare.py")
    snapshot(work / "open-meteo.json", "659a6357d68ec30ab8556aab82bb7b9ff556ba0b2f7b0bd11063695541c163c1")
    snapshot(work / "weather.csv", "c969933f10f53a4c77deec1cbace9c4096cb641fdf36007d0bf7d3d8326e6d07")
    reference(work, "-m", "unittest", "test_prepare")
    exercise(cli, work, "main.geox", "weather.csv", ["result.json"],
             inputs=504, filtered=333, groups=15, ordered=True)
    actual = read_json(work / "out/result.json")
    expected = read_json(work / "expected.json")
    if records(actual, ordered=True) != records(expected, ordered=True):
        raise ValueError("weather counts differ from the reference")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("geox", type=Path, help="GeoX executable beside its matching geox-worker")
    cli = parser.parse_args().geox.resolve(strict=True)
    if not cli.with_name("geox-worker").is_file():
        parser.error(f"expected geox-worker beside {cli}")
    with tempfile.TemporaryDirectory(prefix="geox-examples-") as directory:
        verify(cli, Path(directory))
    print("All five open-data examples passed.")


if __name__ == "__main__":
    main()
