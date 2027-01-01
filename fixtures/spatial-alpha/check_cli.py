"""Run only the forward CRS84 to EPSG:3857 slice through a supplied GeoX CLI."""

import json
from pathlib import Path
import subprocess
import tempfile

from verify import MAX_LAT, METRES, check_pair, require


PROGRAM = """from observations
|> derive geographic = point(lon: lon, lat: lat)
|> derive projected = web_mercator(geographic)
|> select label, geographic, projected
"""

MANIFEST = """[project]
name = "projection"
language = "0.1"

[datasets.observations]
path = "input.csv"
format = "csv"

[datasets.observations.schema]
label = "String"
lon = "Float64"
lat = "Float64"

[policy]
read_roots = ["input.csv"]
write_roots = ["out"]
network = false
max_input_bytes = 1048576
max_output_rows = 100
timeout_ms = 10000
"""


def exercise(binary, axis):
    with tempfile.TemporaryDirectory(prefix="geox-projection-") as tmp:
        root = Path(tmp)
        (root / "geox.toml").write_text(MANIFEST)
        source = root / "main.geox"
        data = root / "input.csv"
        output = root / "out" / "result.json"
        output.parent.mkdir()

        def invoke(command, status=0, error=None):
            args = [binary, command, source.name, "--json"]
            if command == "preview":
                args += ["--limit", "1" if error else "100"]
            if command == "run":
                args += ["--output", "out/result.json"]
            result = subprocess.run(args, cwd=root, text=True, capture_output=True, timeout=20)
            require(result.returncode == status, f"{command} exit {result.returncode} {result.stdout}")
            report = json.loads(result.stdout)
            require(report["ok"] == (status == 0), command)
            if error:
                require(error in {row["code"] for row in report["diagnostics"]}, f"{error} {report}")
                require(not {"run", "counts", "preview"} & report.keys(), f"partial result {error}")
            return report

        # Both static commands must work before the dataset exists.
        source.write_text(PROGRAM)
        invoke("check")
        plan = invoke("plan")["plan"]
        schema = plan["ir"]["nodes"][-1]["output"]
        require(plan["ir"]["ir_version"] == 5, "projected IR version")
        projection = plan["ir"]["nodes"][2]["value"]
        require(projection["function"] == "web_mercator", "projection operator")
        require(projection["args"][0]["runtime_latitude_range"]
                == {"min": -MAX_LAT, "max": MAX_LAT}, "runtime latitude bounds")
        require([field["type"] for field in schema]
                == ["String", "Point<OGC:CRS84>", "Point<EPSG:3857>"], "projected types")

        valid = "label,lon,lat\n" + "".join(
            f"{row['id']},{row['lon_lat'][0]},{row['lon_lat'][1]}\n" for row in axis["cases"]
        )
        data.write_text(valid)
        preview = invoke("preview")["preview"]
        result = invoke("run")["run"]
        require(result["output"]["schema"] == schema, "run schema")
        require(result["plan"]["semantic_hash"] == plan["semantic_hash"], "run plan")
        require(result["counts"] == preview["counts"], "counts")
        expected = {case["id"]: case for case in axis["cases"]}
        for rows in [preview["rows"], json.loads(output.read_text())]:
            # A scan has no guaranteed order. Do require every identifier exactly once.
            require(sorted(row["label"] for row in rows) == sorted(expected), "all coordinates")
            for row in rows:
                case = expected[row["label"]]
                lon, lat = case["lon_lat"]
                require(row["geographic"] == dict(lon=lon, lat=lat), f"geographic {case['id']}")
                value = row["projected"]
                require(set(value) == {"x", "y"}, f"projected {case['id']}")
                check_pair([value["x"], value["y"]], case["xy_m"], METRES, case["id"])

        # A late invalid point must still fail when the projection is discarded.
        output.unlink()
        source.write_text(PROGRAM.replace("label, geographic, projected", "label"))
        for row in axis["reject"]:
            if "lon_lat" not in row:
                continue
            lon, lat = row["lon_lat"]
            data.write_text(valid + f"private-invalid-label,{lon},{lat}\n")
            code = "GX-DATA-001" if abs(lon) > 180 or abs(lat) > 90 else "GX-DATA-002"
            for command in ("preview", "run"):
                report = invoke(command, 5, code)
                require("private-invalid-label" not in json.dumps(report), "raw row exposed")
                require(not list(output.parent.iterdir()), f"invalid publication {row['id']}")
        for expression, code in [
            ("web_mercator(point(0, 86))", "GX-TYPE-001"),
            ("h3(web_mercator(point(0, 0)), 2)", "GX-TYPE-003"),
            ("web_mercator(web_mercator(point(0, 0)))", "GX-TYPE-003"),
        ]:
            source.write_text(f"from observations\n|> derive wrong = {expression}\n")
            invoke("check", 2, code)
    print("GeoX forward projection checks passed.")
