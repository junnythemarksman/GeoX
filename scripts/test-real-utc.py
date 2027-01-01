"""Exercise UTC and H3 edge cases on temporary copies of two open-data examples."""

import argparse
from collections import Counter
import csv
from datetime import datetime
import json
from pathlib import Path
import shutil
import subprocess
import tempfile


EXAMPLES = Path(__file__).resolve().parents[1] / "examples"
# H3 C 4.1.0 references for the three Open-Meteo centers (longitude, latitude).
WEATHER_CELLS = {
    (137.00, 35.25): "842e605ffffffff",
    (135.50, 34.75): "842e611ffffffff",
    (139.75, 35.75): "842f5a3ffffffff",
}


def equal(actual, expected, label):
    # A floating-point or boolean count should fail even when Python equates it to an int.
    if json.dumps(actual, sort_keys=True) != json.dumps(expected, sort_keys=True):
        raise ValueError(f"{label}: expected {expected}, got {actual}")


class Project:
    def __init__(self, cli, root, name, dataset, parquet):
        self.cli = cli
        self.work = root / name
        self.out = self.work / "out"
        self.out.mkdir(parents=True)
        example = EXAMPLES / name
        for source in example.glob("*.geox"):
            shutil.copyfile(source, self.work / source.name)
        manifest = (example / "geox.toml").read_text()
        if parquet:
            manifest = manifest.replace(f"{dataset}.csv", f"{dataset}.parquet")
            manifest = manifest.replace('format = "csv"', 'format = "parquet"')
        (self.work / "geox.toml").write_text(manifest)
        with (example / f"{dataset}.csv").open(newline="", encoding="utf-8") as stream:
            self.rows = list(csv.DictReader(stream))
        self.data = self.work / (dataset + (".parquet" if parquet else ".csv"))

    def write(self, rows):
        if self.data.suffix == ".csv":
            with self.data.open("w", newline="", encoding="utf-8") as stream:
                writer = csv.DictWriter(stream, fieldnames=self.rows[0].keys())
                writer.writeheader()
                writer.writerows(rows)
            return

        import pyarrow as pa
        import pyarrow.parquet as pq

        # Reverse physical columns and put appended records in a separate row group.
        casts = dict(longitude=float, latitude=float, mag=float, temperature_tenths_c=int)
        columns = {
            name: [None if row[name] is None else casts.get(name, str)(row[name]) for row in rows]
            for name in reversed(self.rows[0])
        }
        pq.write_table(pa.table(columns), self.data, row_group_size=len(self.rows))

    def invoke(self, query, command, error=None):
        args = ["--limit", "3"] if command == "preview" else ["--output", "out/result.json"]
        label = f"{self.work.name} {command} {query}"
        proc = subprocess.run([self.cli, command, query, *args, "--json"], cwd=self.work,
                              env={"GEOX_WORKER": str(self.cli.with_name("geox-worker"))},
                              stdout=subprocess.PIPE, timeout=30)
        report = json.loads(proc.stdout)
        equal(proc.returncode, 5 if error else 0, f"{label} {report['diagnostics']}")
        equal(report["ok"], error is None, label)
        equal([d["code"] for d in report["diagnostics"]], [error] if error else [], label)
        if error and {"counts", "preview", "run", "rows"} & report.keys():
            raise ValueError(f"{label}: failure exposed a result")
        return report

    def accept(self, query, rows, expected, filtered=0):
        self.write(rows)
        counts = dict(input=len(rows), invalid=0, filtered=filtered, processed=len(rows) - filtered,
                      groups=len(expected), output=len(expected))
        preview = self.invoke(query, "preview")["preview"]
        wanted = dict(ordered=True, input_sampled=False, partial=len(expected) > 3,
                      rows=expected[:3], returned=len(expected[:3]), counts=counts)
        equal({key: preview[key] for key in wanted}, wanted, query)
        if any(self.out.iterdir()):
            raise ValueError(f"{query}: preview wrote a file")
        report = self.invoke(query, "run")
        equal(report["counts"], counts, query)
        equal(report["run"]["counts"], counts, query)
        output = self.out / "result.json"
        equal(json.loads(output.read_bytes()), expected, query)
        output.unlink()

    def reject(self, query, last, code="GX-SCHEMA-002"):
        self.write([*self.rows, last])
        for command in ("preview", "run"):
            self.invoke(query, command, code)
            if any(self.out.iterdir()):
                raise ValueError(f"{query}: failed {command} wrote a file")


def instant(row):
    # %f accepts one or two digits even on Python 3.10.
    fmt = "%Y-%m-%dT%H:%M:%S.%fZ" if "." in row["time"] else "%Y-%m-%dT%H:%M:%SZ"
    return datetime.strptime(row["time"], fmt)


def day(row):
    return instant(row).date().isoformat() + "T00:00:00.000Z"


def earthquakes(project):
    first = project.rows[0]
    # Keep one exact duplicate and vary only the time of further copies.
    stamps = ["2024-01-15T23:59:59.999Z", "2024-01-16T00:00:00Z",
              "2024-02-29T23:59:59.1Z", "2024-02-29T23:59:59.10Z",
              "2024-02-29T23:59:59.100Z", "2024-03-01T00:00:00Z"]
    rows = [*project.rows, first, *(dict(first, time=t) for t in stamps)]
    days = Counter(map(day, rows))
    project.accept("daily.geox", rows, [dict(day=d, events=n) for d, n in sorted(days.items())])

    # Daily aggregation alone cannot distinguish right-padding from left-padding.
    (project.work / "precision.geox").write_text(
        "from earthquakes\n|> summarize events = count() by time\n|> sort time\n"
    )
    times = Counter(instant(row).isoformat(timespec="milliseconds") + "Z"
                    for row in rows)
    project.accept("precision.geox", rows, [dict(time=t, events=n) for t, n in sorted(times.items())])

    cells = json.loads((EXAMPLES / "usgs-earthquakes/expected-cells.json").read_bytes())
    # The first epicentre maps to this resolution-2 cell in H3 C 4.1.0.
    next(row for row in cells if row["cell"] == "822e77fffffffff")["events"] += len(stamps) + 1
    project.accept("cells.geox", rows, cells)
    project.reject("cells.geox", dict(first, time=None))  # Declared, unused column
    project.reject("daily.geox", dict(first, time="2024-02-29T23:59:59.1234Z"))
    project.reject("daily.geox", dict(first, time="2024-02-30T00:00:00Z"))
    project.reject("cells.geox", dict(first, latitude="NaN"), "GX-DATA-001")


def weather(project):
    cool = dict(project.rows[0], temperature_tenths_c="299")
    hot = dict(cool, temperature_tenths_c="300")
    rows = [*project.rows, hot, hot, dict(cool, longitude="181"),
            dict(hot, time="2024-07-01T23:59:59.999Z"), dict(hot, time="2024-07-02T00:00:00Z")]
    counts = Counter((day(row), WEATHER_CELLS[float(row["longitude"]), float(row["latitude"])])
                     for row in rows if int(row["temperature_tenths_c"]) >= 300)
    expected = [dict(day=d, cell=c, hot_samples=n) for (d, c), n in sorted(counts.items())]
    project.accept("main.geox", rows, expected, len(rows) - sum(counts.values()))

    # A prior result must survive even when all input is valid.
    previous = project.out / "result.json"
    previous.write_bytes(b"previous result\n")
    project.invoke("main.geox", "run", "GX-RUN-006")
    if previous.read_bytes() != b"previous result\n":
        raise ValueError("GeoX modified an existing output")
    previous.unlink()

    below = [row for row in project.rows if int(row["temperature_tenths_c"]) < 300]
    project.accept("main.geox", below, [], len(below))

    # Schema checks precede the temperature filter. Coordinate validation follows it.
    project.reject("main.geox", dict(cool, latitude=None))
    project.reject("main.geox", dict(cool, time="2024-07-01T09:00:00+09:00"))
    project.reject("main.geox", dict(hot, temperature_tenths_c=None))
    project.reject("main.geox", dict(hot, longitude="181"), "GX-DATA-001")
    if project.data.suffix == ".csv":
        project.reject("main.geox", dict(hot, temperature_tenths_c="299.9"))
        project.reject("main.geox", dict(hot, temperature_tenths_c="9223372036854775808"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("geox", type=Path, help="GeoX executable beside its matching geox-worker")
    parser.add_argument("--parquet", action="store_true", help="use Parquet inputs (requires PyArrow)")
    args = parser.parse_args()
    cli = args.geox.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="geox-utc-") as root:
        earthquakes(Project(cli, Path(root), "usgs-earthquakes", "earthquakes", args.parquet))
        weather(Project(cli, Path(root), "weather-real", "weather", args.parquet))
    print(f"USGS and weather UTC edge cases passed ({'Parquet' if args.parquet else 'CSV'}).")


if __name__ == "__main__":
    main()
