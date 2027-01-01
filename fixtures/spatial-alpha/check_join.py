"""Exercise real sandboxed joins over hand-labelled EPSG:3857 point WKB."""

import csv
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

import pyarrow as pa
import pyarrow.parquet as pq

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
TOPOLOGY = json.loads((HERE / "topology.json").read_text())
CRS = json.loads((REPO / "worker/src/input/crs/epsg3857.json").read_text())
MANIFEST = """[project]
name = "join-test"
language = "0.1"

[datasets.points]
path = "points.parquet"
format = "parquet"

[datasets.points.schema]
name = "String"
p = "Point<EPSG:3857>"

[policy]
read_roots = ["points.parquet"]
write_roots = ["out"]
network = false
max_input_bytes = 1048576
max_output_rows = 100
timeout_ms = 10000
"""


def point_file(path, points):
    metadata = {
        "version": "1.1.0", "primary_column": "p", "columns": {
            "p": {"encoding": "WKB", "geometry_types": ["Point"], "crs": CRS}
        }
    }
    table = pa.table({
        "p": pa.array([struct.pack("<BI2d", 1, 1, *p["xy"]) for p in points], pa.binary()),
        "name": pa.array([p["id"] for p in points], pa.string()),
    })
    pq.write_table(table.replace_schema_metadata({"geo": json.dumps(metadata)}), path)


def program(predicate, zones, suffix="select name, zone"):
    pairs = ", ".join(f"{json.dumps(label)}, {json.dumps(json.dumps(geom))}"
                      for label, geom in zones)
    relation = f"zones_3857({pairs})"
    args = f"p, {relation}" if predicate == "within" else f"{relation}, p"
    return f"from points\n|> spatial_join zone = {predicate}({args})\n|> {suffix}\n"


def check(binary, root):
    out = root / "out"
    out.mkdir()
    target = out / "rows.json"
    manifest = root / "geox.toml"
    manifest.write_text(MANIFEST)
    source = root / "main.geox"
    data = root / "points.parquet"

    def invoke(command, status=0, code=None, limit=100):
        args = [binary, command, source.name, "--json"]
        if command == "run":
            args += ["--output", "out/rows.json"]
        if command == "preview":
            args += ["--limit", str(limit)]
        result = subprocess.run(args, cwd=root, capture_output=True, text=True, timeout=20)
        if result.returncode != status:
            raise AssertionError((command, result.returncode, result.stdout, result.stderr))
        assert not result.stderr, command
        response = json.loads(result.stdout)
        if command in ("preview", "run"):
            # Plans can include roots and inline labels. Execution metadata
            # includes dataset names and fingerprints, but excludes records.
            metadata = response.copy()
            if "preview" in metadata:
                metadata["preview"] = {k: v for k, v in metadata["preview"].items() if k != "rows"}
            encoded = json.dumps(metadata)
            for marker in ("private-point", "private-zone", "points.parquet", "districts.csv"):
                assert marker not in encoded, (command, marker)
        if code:
            assert code in {d["code"] for d in response["diagnostics"]}, response
            assert not {"preview", "counts", "run"} & response.keys()
            assert not list(out.iterdir())
        return response

    zones = list(TOPOLOGY["zones"].items())
    points = TOPOLOGY["points"]
    source.write_text(program("within", zones))
    invoke("check")
    plan = invoke("plan")["plan"]
    assert plan["ir"]["nodes"][1]["op"] == "spatial_join"
    point_file(data, points)
    for predicate in ["within", "covers"]:
        source.write_text(program(predicate, zones))
        current = invoke("plan")["plan"]
        assert (current["semantic_hash"] == plan["semantic_hash"]) == (predicate == "within")
        preview = invoke("preview", limit=1)["preview"]
        report = invoke("run")["run"]
        assert report["plan"]["semantic_hash"] == current["semantic_hash"]
        assert "geos" in report["versions"]
        assert preview["counts"] == report["counts"]
        assert report["counts"]["join"] == TOPOLOGY["counts"][predicate]
        assert preview["partial"] and preview["returned"] == 1
        actual = sorted((row["name"], row["zone"]) for row in json.loads(target.read_text()))
        expected = sorted((p["id"], label) for p in points for label in p[predicate])
        assert actual == expected, (predicate, actual, expected)
        target.unlink()

    # Equal labels and identical left rows both preserve row multiplicity.
    duplicate = [("A' --", TOPOLOGY["zones"]["A"][0])] * 2
    point_file(data, [points[0]] * 2)
    source.write_text(program("within", duplicate))
    preview = invoke("preview")["preview"]
    assert preview["rows"] == [{"name": "inside", "zone": "A' --"}] * 4
    assert preview["counts"]["join"] == dict(left=2, matched=2, unmatched=0, pairs=4, multi_match=2)
    manifest.write_text(MANIFEST.replace("max_output_rows = 100", "max_output_rows = 3"))
    invoke("preview", 6, "GX-RUN-003", limit=1)
    invoke("run", 6, "GX-RUN-003")
    manifest.write_text(MANIFEST)
    source.write_text(program("within", duplicate, "summarize n = count() by zone"))
    preview = invoke("preview")["preview"]
    assert preview["rows"] == [{"zone": "A' --", "n": 4}]
    assert preview["counts"]["groups"] == 1
    point_file(data, [])
    assert invoke("preview")["preview"]["counts"]["join"] == dict.fromkeys(TOPOLOGY["counts"]["within"], 0)

    # No output row is needed to trigger GEOS topology validation.
    shell = [[0, 0], [3, 0], [3, 3], [0, 3], [0, 0]]
    for invalid in [
        [[[0, 0], [2, 2], [0, 2], [2, 0], [0, 0]]],  # self-crossing
        [[[0, 0], [1, 1], [2, 2], [0, 0]]],  # collapsed
        [shell, [[5, 5], [6, 6], [6, 5], [5, 5]]],  # exterior hole
        [[shell], [shell]],  # overlapping parts
    ]:
        source.write_text(program("within", [("bad", invalid)]))
        invoke("preview", 5, "GX-RUN-001")
        invoke("run", 5, "GX-RUN-001")
    for invalid in ([], [[]], [[[0, 0], [1, 1], [1, 0]]],
                    [[[0, 0, 1], [1, 1, 1], [1, 0, 1], [0, 0, 1]]]):
        source.write_text(program("within", [("bad", invalid)]))
        invoke("check", 2, "GX-TYPE-003")
    # Bind absent datasets statically. Both path spellings stay out of IR.
    file_manifest = MANIFEST.replace("[policy]", """[datasets.districts]
path = "districts.csv"
format = "csv"
[datasets.districts.schema]
coordinates = "String"
label = "String"
[policy]""").replace('["points.parquet"]', '["points.parquet", "districts.csv"]')
    manifest.write_text(file_manifest)
    source.write_text("from points |> spatial_join zone = covers(zones_3857(districts), p) |> select name, zone")
    data.unlink()
    file_plan = invoke("plan")["plan"]
    node = file_plan["ir"]["nodes"][1]
    assert node["effects"] == ["dataset_read", "compute"]
    assert node["zones_3857"]["dataset"] == "districts"
    assert "districts.csv" not in json.dumps(file_plan["ir"])
    manifest.write_text(file_manifest.replace('coordinates = "String"', 'coordinates = "String?"'))
    invoke("check", 2, "GX-TYPE-003")
    manifest.write_text(file_manifest.replace('["points.parquet", "districts.csv"]', '["points.parquet"]'))
    invoke("check", 2, "GX-MANIFEST-009")
    manifest.write_text(file_manifest)
    # Mark both inputs so a leak from either worker is detectable even
    # when only a single joined row is displayed.
    points = [p | {"id": "private-point-" + p["id"]} for p in points]
    point_file(data, points)
    right = root / "districts.csv"
    with right.open("w", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["label", "coordinates"])
        writer.writerows(("private-zone-" + name, json.dumps(area)) for name, area in zones)
    total = data.stat().st_size + right.stat().st_size
    manifest.write_text(file_manifest.replace("1048576", str(total - 1)))
    for command in ["preview", "run"]:
        invoke(command, 6, "GX-POLICY-002")
    manifest.write_text(file_manifest.replace("1048576", str(total)))
    report = invoke("run")["run"]
    preview = invoke("preview", limit=1)["preview"]
    assert report["plan"]["semantic_hash"] == file_plan["semantic_hash"]
    assert report["counts"]["join"] == TOPOLOGY["counts"]["covers"]
    assert report["join_inputs"] == preview["join_inputs"]
    assert report["join_inputs"]["combined_bytes"] == total
    for key, path, rows in [("left", data, len(points)), ("right", right, len(zones))]:
        info = report["join_inputs"][key]
        assert info["rows"] == rows and info["bytes"] == path.stat().st_size
        assert info["hash"] == "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()
    expected = sorted((p["id"], "private-zone-" + label) for p in points for label in p["covers"])
    assert sorted((r["name"], r["zone"]) for r in json.loads(target.read_text())) == expected
    row, = preview["rows"]
    assert (row["name"], row["zone"]) in expected
    previous = target.read_bytes()
    invoke("run", 5)
    assert target.read_bytes() == previous
    target.unlink()
    manifest.write_text(file_manifest)
    for value, code in [
        ("label,label\nprivate-zone,1\n", "GX-SCHEMA-001"),
        ('label,coordinates\nprivate-zone,"[[[0,0],[1,1],[1,0],[0,1],[0,0]]]"\n', "GX-RUN-001"),
        ('label,coordinates\nprivate-zone,\n', "GX-RUN-001"),
        ('label,coordinates\n' + 'private-zone,"[[[0,0],[1,0],[1,1],[0,0]]]"\n' * 65, "GX-RUN-001"),
    ]:
        right.write_text(value)
        for command in ("preview", "run"):
            invoke(command, 5, code)
    print("Exact spatial joins, pair counts, topology rejection and limits passed.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="geox-join-") as project:
        check(Path(sys.argv[1]).resolve(), Path(project))
