"""Check spatial edge cases offline in temporary copies of the open-data examples."""

import argparse
from collections import Counter
import csv
import json
import math
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile


EXAMPLES = Path(__file__).resolve().parents[1] / "examples"


def read_csv(path):
    with path.open(encoding="utf-8", newline="") as stream:
        return list(csv.reader(stream))


def write_csv(path, rows):
    with path.open("w", encoding="utf-8", newline="") as stream:
        csv.writer(stream, lineterminator="\n").writerows(rows)


def records(rows):
    return Counter(json.dumps(row, sort_keys=True, allow_nan=False) for row in rows)


class Project:
    def __init__(self, cli, root, name, *files):
        self.cli = cli
        self.work = root / name
        self.out = self.work / "out"
        self.out.mkdir(parents=True)
        for filename in ("geox.toml", "main.geox", *files):
            shutil.copyfile(EXAMPLES / name / filename, self.work / filename)

    def invoke(self, action, source, output="", *, error=None, status=5):
        args = ["--limit", "1"] if action == "preview" else ["--output", f"out/{output}"]
        result = subprocess.run([self.cli, action, source, *args, "--json"], cwd=self.work,
                                env={"GEOX_WORKER": str(self.cli.with_name("geox-worker"))},
                                stdout=subprocess.PIPE, timeout=30)
        report = json.loads(result.stdout)
        codes = [d["code"] for d in report["diagnostics"]]
        if (result.returncode != (status if error else 0) or report["ok"] is not (error is None)
                or codes != ([error] if error else [])
                or (error and {"counts", "run", "preview", "rows"} & report.keys())):
            raise AssertionError((self.work.name, result.args, error, result.returncode, report))
        return report

    def outputs(self):
        return {path.name: (path.stat().st_ino, path.read_bytes()) for path in self.out.iterdir()}

    def reject(self, source, code, status=5):
        before = self.outputs()
        self.invoke("preview", source, error=code, status=status)
        self.invoke("run", source, "failed.json", error=code, status=status)
        if self.outputs() != before:
            raise AssertionError(f"{source}: failure changed published files")

    def exercise(self, source, filename, counts, *, ordered=False):
        before = self.outputs()
        preview = self.invoke("preview", source)["preview"]
        if (self.outputs() != before or preview["partial"] is not True
                or preview["ordered"] is not ordered or preview["input_sampled"] is not False
                or preview["returned"] != 1 or len(preview["rows"]) != 1
                or preview["counts"] != counts):
            raise AssertionError((source, preview, counts))
        report = self.invoke("run", source, filename)
        run = report["run"]
        rows = json.loads((self.out / filename).read_bytes())
        if (report["counts"] != counts or run["counts"] != counts
                or len(rows) != counts["output"] or preview["rows"][0] not in rows
                or (ordered and preview["rows"] != rows[:1])):
            raise AssertionError((source, report, counts))
        if "join" in counts:
            inputs = run["join_inputs"]
            if (inputs != preview["join_inputs"] or inputs["left"]["rows"] != counts["input"]
                    or inputs["right"]["rows"] != 6):
                raise AssertionError((source, inputs))
        return rows


def joins(cli, root):
    case = Project(cli, root, "join-real", "pairs.geox", "places.csv", "states.csv",
                   "expected-pairs.json")
    places = case.work / "places.csv"
    states = case.work / "states.csv"
    points = read_csv(places)
    zones = read_csv(states)
    by_name = {row[0]: row for row in points}
    points += [by_name["Albany"], by_name["Astoria"], ["Origin", 0, 0]]
    # The origin lies on West's edge and East's vertex. All real places are far away.
    zones += [next(row for row in zones if row[0] == "Oregon"),
              ["West", "[[[-10,-10],[0,-10],[0,10],[-10,10],[-10,-10]]]"],
              ["East", "[[[0,0],[10,0],[10,10],[0,10],[0,0]]]"]]
    write_csv(places, points)
    write_csv(states, zones)
    source = (case.work / "pairs.geox").read_text()
    (case.work / "within.geox").write_text(source.replace(
        "covers(zones_3857(states), position)", "within(position, zones_3857(states))"))

    # Extend the bundled independent OGR pairs. Albany now occurs four times,
    # and both copies of Astoria remain unmatched.
    pairs = json.loads((case.work / "expected-pairs.json").read_bytes())
    pairs.append(dict(place="Albany", state="Oregon"))
    pairs += [row for row in pairs if row["state"] == "Oregon"]
    covered = pairs + [dict(place="Origin", state=zone) for zone in ("West", "East")]
    covers_counts = dict(left=85, matched=81, unmatched=4, multi_match=19, pairs=100)
    within_counts = dict(left=85, matched=80, unmatched=5, multi_match=18, pairs=98)
    for source, expected, join in [("within.geox", pairs, within_counts),
                                   ("pairs.geox", covered, covers_counts)]:
        counts = dict(input=85, filtered=0, invalid=0, processed=85, join=join,
                      groups=len(expected), output=len(expected))
        rows = case.exercise(source, source + ".json", counts, ordered=True)
        if records(rows) != records(expected):
            raise AssertionError(f"{source}: pair multiplicities differ from the reference")

    totals = Counter(row["state"] for row in covered)
    counts = dict(input=85, filtered=0, invalid=0, processed=85, join=covers_counts,
                  groups=len(totals), output=len(totals))
    rows = case.exercise("main.geox", "totals.json", counts, ordered=True)
    if records(rows) != records(dict(state=zone, place_count=n) for zone, n in totals.items()):
        raise AssertionError("state totals do not include every matched pair")

    # Exactly 100 pairs fit. One more exceeds the cap even at preview limit 1.
    write_csv(places, points + [by_name["Aberdeen"]])
    case.reject("pairs.geox", "GX-RUN-003", 6)
    write_csv(places, points)
    for ring in ["[[[0,0],[5,0],[5,5],[0,5]]]", "[[[0,0],[5,5],[0,5],[5,0],[0,0]]]"]:
        write_csv(states, zones + [["Invalid", ring]])
        case.reject("pairs.geox", "GX-RUN-001")


def boundaries(cli, root):
    case = Project(cli, root, "boundaries-real", "states.parquet", "expected.json")
    data = case.work / "states.parquet"
    manifest = case.work / "geox.toml"
    original = manifest.read_text()
    (case.work / "export.geox").write_text("from states\n|> select state, shape\n")
    manifest.write_text(original.replace("OGC:CRS84", "EPSG:3857"))
    case.reject("export.geox", "GX-SCHEMA-002")
    manifest.write_text(original)

    # GeoX emits uncompressed, little-endian WKB. Check the round trip before
    # changing a geometry, leaving the Parquet framing and metadata intact.
    case.invoke("run", "export.geox", "states.geoparquet")
    exported = (case.out / "states.geoparquet").read_bytes()
    data.write_bytes(exported)
    counts = dict(input=6, filtered=0, invalid=0, processed=6, groups=6, output=6)
    rows = case.exercise("main.geox", "areas.json", counts)
    if records(rows) != records(json.loads((case.work / "expected.json").read_bytes())):
        raise AssertionError("state areas changed after GeoParquet round trip")
    # Three one-part MultiPolygons containing one ring each. Change the last
    # one's type tag to MultiLineString, even though the filter excludes it.
    header = struct.pack("<BIIBII", 1, 6, 1, 1, 3, 1)
    if exported.count(header) != 3:
        raise AssertionError("unexpected single-part state geometry count")
    offset = exported.rindex(header) + 1
    data.write_bytes(exported[:offset] + b"\x05" + exported[offset + 1:])
    (case.work / "hidden.geox").write_text(
        'from states\n|> filter state == "Missing"\n|> select state\n')
    case.reject("hidden.geox", "GX-DATA-001")


def transit(cli, root):
    case = Project(cli, root, "transit-real", "glasgow.csv", "expected.json")
    data = case.work / "glasgow.csv"
    stops = read_csv(data)
    # A platform with invalid degrees is filtered before point construction.
    # A second station at the origin should be included with zero distance.
    origin = next(row for row in stops if row[0] == "9400ZZGLBUC")
    stops += [["Platform", "Filtered", "PLT", 181, 91],
              ["Same", "Same position", "MET", *origin[3:]]]
    write_csv(data, stops)
    counts = dict(input=47, filtered=32, invalid=0, processed=15, groups=15, output=15)
    rows = case.exercise("main.geox", "stations.json", counts)
    expected = json.loads((case.work / "expected.json").read_bytes())
    expected.append(dict(ATCOCode="Same", CommonName="Same position", distance_m=0.0,
                         station=dict(lon=float(origin[3]), lat=float(origin[4]))))
    remaining = {row["ATCOCode"]: row for row in expected}
    for row in rows:
        wanted = remaining.pop(row["ATCOCode"])
        if (not math.isclose(row.pop("distance_m"), wanted.pop("distance_m"), rel_tol=0, abs_tol=1e-6)
                or row != wanted):
            raise AssertionError(f"incorrect station result for {row['ATCOCode']}")

    (case.out / "existing.json").write_bytes(b"previous output\n")
    before = case.outputs()
    case.invoke("run", "main.geox", "existing.json", error="GX-RUN-006")
    if case.outputs() != before:
        raise AssertionError("run overwrote a previously published result")
    for lon, lat in [(181, 55), (-4, -91)]:
        write_csv(data, stops + [["Late", "Invalid", "MET", lon, lat]])
        case.reject("main.geox", "GX-DATA-001")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("geox", type=Path, help="GeoX CLI beside the matching geox-worker")
    cli = parser.parse_args().geox.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="geox-real-spatial-") as directory:
        for check in (joins, boundaries, transit):
            check(cli, Path(directory))
            print(f"Real-data {check.__name__} edge cases passed.", flush=True)


if __name__ == "__main__":
    main()
