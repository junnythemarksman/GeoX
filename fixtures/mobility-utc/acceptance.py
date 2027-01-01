"""Check GeoX timestamp semantics against Python UTC and PyArrow text columns."""

import csv
from datetime import datetime, timedelta, timezone
import json
from pathlib import Path
import subprocess
import sys
import tempfile

import pyarrow as pa
import pyarrow.parquet as pq

import verify


ROOT = Path(__file__).resolve().parent
UTC = "Timestamp<UTC,ms>"
COUNTS = dict(input=5, filtered=0, invalid=0, processed=5, groups=3, output=3)


def cases(cli, project, kind):
    output = project / "out" / "result.json"
    source = project / "main.geox"
    manifest = (ROOT / "geox.toml").read_text().replace("csv", kind)
    data = project / f"events.{kind}"
    program = (ROOT / "main.geox").read_text()
    source.write_text(program)
    (project / "geox.toml").write_text(manifest)

    def invoke(command, error=None, limit=3):
        args = [cli, command, source.name, "--json"]
        if command == "preview":
            args.extend(["--limit", str(limit)])
        if command == "run":
            args.extend(["--output", "out/result.json"])
        result = subprocess.run(args, cwd=project, capture_output=True, timeout=20)
        assert result.returncode == (5 if error else 0), (args, result)
        report = json.loads(result.stdout)
        if error:
            assert report["diagnostics"][0]["code"] == error, report
            assert "preview" not in report and "run" not in report
        if error or command != "run":
            assert list(output.parent.iterdir()) == []
        return report

    def write(rows):
        if kind == "csv":
            with data.open("w", newline="") as f:
                writer = csv.writer(f)
                writer.writerow(["event_id", "timestamp", "lon", "lat"])
                writer.writerows(rows)
        else:
            ids, times, lon, lat = zip(*rows)
            pq.write_table(pa.table(dict(lat=lat, timestamp=times, event_id=ids, lon=lon)), data)

    assert not data.exists()
    invoke("check")
    plan = invoke("plan")["plan"]
    nodes = plan["ir"]["nodes"]
    assert nodes[0]["output"][1]["type"] == nodes[-1]["output"][0]["type"] == UTC
    assert nodes[1]["value"]["function"] == "utc_window"
    with (ROOT / "events.csv").open() as f:
        rows = [(r["event_id"], r["timestamp"], float(r["lon"]), float(r["lat"]))
                for r in csv.DictReader(f)]
    write(rows)
    expected = json.loads((ROOT / "expected.json").read_text())
    preview = invoke("preview")["preview"]
    assert preview["rows"] == expected and preview["counts"] == COUNTS
    report = invoke("run")
    assert report["run"]["counts"] == report["counts"] == COUNTS
    assert report["run"]["output"]["schema"] == nodes[-1]["output"]
    assert report["run"]["plan"]["semantic_hash"] == plan["semantic_hash"]
    assert json.loads(output.read_text()) == expected
    output.unlink()

    with (ROOT / "invalid.csv").open() as f:
        invalid = [(r["timestamp"], 45., "GX-SCHEMA-002") for r in csv.DictReader(f)]
    invalid += [(None, 45., "GX-SCHEMA-002"), (rows[0][1], 91., "GX-DATA-001")]
    for i, (stamp, lat, error) in enumerate(invalid):
        write(rows + [("late", stamp, 40., lat)])
        source.write_text(program if i % 2 == 0 else
                          "from events |> derive w = utc_window(timestamp, 1) "
                          "|> derive p = point(lon, lat) |> select event_id\n")
        invoke("preview", error, limit=1)
        invoke("run", error)

    stamps = ["1970-01-01T00:00:00Z", "1970-01-01T06:59:59.999Z",
              "1970-01-01T07:00:00Z", "1999-12-31T23:59:59.9Z",
              "2000-01-01T00:00:00.01Z", "2000-02-29T23:59:59.999Z",
              "2000-03-01T00:00:00Z", "9999-12-31T23:59:59.999Z"]
    write([(str(i), t, 40., 45.) for i, t in enumerate(reversed(stamps + [None]))])
    (project / "geox.toml").write_text(manifest.replace(UTC, UTC + "?"))
    source.write_text("""from events
|> filter is_present(timestamp)
|> derive w = utc_window(timestamp, hours: 3 + 4)
|> derive wide = utc_window(timestamp, 2562047788015)
|> summarize n = count() by timestamp, w, wide
|> sort timestamp, w, wide
""")
    epoch = datetime(1970, 1, 1, tzinfo=timezone.utc)
    width = timedelta(hours=7)

    def label(t):
        return t.isoformat(timespec="milliseconds").replace("+00:00", "Z")

    expected = [dict(timestamp=label(t), w=label(epoch + ((t - epoch) // width) * width),
                     wide=label(epoch), n=1) for t in map(verify.parse, stamps)]
    report = invoke("run")
    assert report["counts"]["filtered"] == 1
    assert json.loads(output.read_text()) == expected
    output.unlink()
    print(f"{kind} passed hourly groups, {len(invalid)} failures in run and preview, "
          f"and {len(stamps)} UTC reference instants")


if __name__ == "__main__":
    verify.main()
    for fmt in ["csv", "parquet"]:
        with tempfile.TemporaryDirectory() as root:
            (Path(root) / "out").mkdir()
            cases(Path(sys.argv[1]).resolve(), Path(root), fmt)
