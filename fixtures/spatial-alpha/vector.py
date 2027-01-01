"""Test the production sandbox on PyArrow GeoParquet files. See spec/vector.md."""

import argparse
import hashlib
import json
import math
from pathlib import Path
import stat
import struct
import subprocess
import tempfile

import pyarrow as pa
import pyarrow.parquet as pq

HERE = Path(__file__).resolve().parent
CRS = HERE.parents[1] / "worker/src/input/crs"
GEOGRAPHIC = "Point<OGC:CRS84>"
PROJECTED = "Point<EPSG:3857>"
AXIS = json.loads((HERE / "axis.json").read_text())
MERCATOR = json.loads((CRS / "epsg3857.json").read_text())
CRS84 = json.loads((CRS / "crs84.json").read_text())
SCHEMA = "GX-SCHEMA-002"
INVALID = "GX-DATA-001"


def point(x, y, little=True):
    return struct.pack(("<" if little else ">") + "BIdd", little, 1, x, y)


def metadata(**values):
    spec = {"encoding": "WKB", "geometry_types": ["Point"], **values}
    return {"version": "1.1.0", "primary_column": "geom", "columns": {"geom": spec}}


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


class Project:
    def __init__(self, geox, root):
        self.geox = geox
        self.root = root
        self.input = root / "pings.parquet"
        self.output = root / "out"
        self.output.mkdir()
        self.checks = 0

    def declare(self, ty=GEOGRAPHIC, program="from pings", fmt="parquet"):
        template = (HERE.parent / "first-run/geox.toml").read_text()
        manifest = template.replace("pings.csv", self.input.name).replace('"csv"', f'"{fmt}"')
        manifest = manifest.replace('lon = "Float64?"', f'geom = "{ty}"')
        manifest = manifest.replace('lat = "Float64?"', 'name = "String?"')
        (self.root / "geox.toml").write_text(manifest)
        (self.root / "main.geox").write_text(program + "\n")

    def write(self, points, geo, dtype=pa.binary()):
        # Reverse the physical order and include an undeclared scalar.
        names = [None if i % 2 else f'東京 "{i}"' for i in range(len(points))]
        table = pa.table({"unused": names, "name": pa.array(names, pa.string()),
                          "geom": pa.array(points, type=dtype)})
        if geo is not None:
            encoded = geo if isinstance(geo, bytes) else json.dumps(geo).encode()
            table = table.replace_schema_metadata({b"geo": encoded})
        pq.write_table(table, self.input, row_group_size=1, compression="NONE")

    def invoke(self, command, *args, error=None):
        self.checks += 1
        proc = subprocess.run(
            [self.geox, command, "main.geox", *args, "--json"],
            cwd=self.root, capture_output=True, timeout=20, umask=0,
        )
        assert not proc.stderr, (self.checks, command)
        report = json.loads(proc.stdout)
        status = 2 if error == "GX-MANIFEST-006" else 5 if error else 0
        if proc.returncode != status or (error and report["diagnostics"][0]["code"] != error):
            raise AssertionError((self.checks, command, args, error, report))
        if error:
            assert not {"run", "preview", "counts"} & report.keys()
        elif command == "run":
            # A restrictive inherited umask could mask accidental public
            # creation modes. Exercise the real writer for every format.
            path = self.root / args[args.index("--output") + 1]
            assert stat.S_IMODE(path.stat().st_mode) == 0o600, path.suffix
        return report

    def publish(self, error=None, suffix="geojson"):
        output = self.output / f"{self.checks}.{suffix}"
        report = self.invoke("run", "--output", str(output.relative_to(self.root)), error=error)
        if error:
            assert not output.exists()
            return
        payload = output.read_bytes()
        assert payload.endswith(b"\n")
        run = report["run"]
        if run["input"]["schema"][0]["type"] in (GEOGRAPHIC, PROJECTED):
            assert "geos" not in run["versions"]
        assert run["output"]["format"] == suffix.lower()
        for key, data in [("input", self.input.read_bytes()), ("output", payload)]:
            assert run[key]["hash"] == digest(data)
            assert run[key]["bytes"] == len(data)
        document = json.loads(payload)
        if suffix != "json":
            assert document["type"] == "FeatureCollection"
            assert run["counts"]["output"] == len(document["features"])
            return document["features"]
        return document


def successes(p):
    p.declare(program="from pings |> derive cell = h3(geom, 2)")
    p.invoke("check")
    plan = p.invoke("plan")["plan"]
    assert plan["ir"]["nodes"][0]["output"][0]["type"] == GEOGRAPHIC
    for geo in (metadata(), metadata(crs=CRS84, edges="planar", bbox=[40, 45, 40, 45])):
        p.write([point(40, 45), point(40, 45, False)], geo)
        features = p.publish(suffix="GeoJSON")
        assert features == [
            {"type": "Feature", "geometry": {"type": "Point", "coordinates": [40, 45]},
             "properties": {"name": name, "cell": "822d57fffffffff"}}
            for name in ['東京 "0"', None]
        ]
    p.write([], metadata())
    assert p.publish() == []
    p.declare(PROJECTED, "from pings |> derive pos = inverse_web_mercator(geom) |> select pos")
    p.write([point(*r["xy_m"], i % 2 == 0) for i, r in enumerate(AXIS["cases"])],
            metadata(crs=MERCATOR))
    observed = sorted(tuple(f["geometry"]["coordinates"]) for f in p.publish())
    expected = sorted(row["lon_lat"] for row in AXIS["cases"])
    for actual, target in zip(observed, expected, strict=True):
        assert max(abs(a - b) for a, b in zip(actual, target)) <= 1e-10
    p.declare(PROJECTED)
    p.publish("GX-RUN-006")
    p.declare()
    p.write([point(-180, -90), point(180, 90)], metadata())
    result = p.publish(suffix="json")
    assert {tuple(row["geom"][a] for a in ("lon", "lat")) for row in result} == {
        (-180, -90), (180, 90)
    }


def bad_metadata(p):
    p.declare()
    swapped = json.loads(json.dumps(CRS84))
    swapped["coordinate_system"]["axis"].reverse()
    malicious = json.dumps(metadata()).replace('"encoding"', '"crs":null,"encoding"')
    malicious = malicious.replace('"geometry_types"', '"crs":' + json.dumps(CRS84) + ',"geometry_types"')
    for geo in [
        None, {}, b"{", b"\xff", b" " * 1048577, malicious.encode(),
        metadata() | {"version": "1.0.0"}, metadata() | {"primary_column": "GEOM"},
        metadata(crs=None), metadata(crs="OGC:CRS84"), metadata(crs=CRS84["id"]),
        metadata(crs=swapped), metadata(crs=MERCATOR), metadata(epoch=2024.5),
        metadata(edges="spherical"), metadata(encoding="point"), metadata(bbox=[0] * 6),
        metadata(geometry_types=["Point Z"]), metadata(geometry_types=["Point", "Polygon"]),
        metadata(geometry_types=[]), metadata(dimensions=3),
    ]:
        p.write([point(40, 45)], geo)
        p.publish(SCHEMA)
    p.write([point(40, 45)], metadata(), pa.binary(21))
    p.publish(SCHEMA)
    p.declare(PROJECTED)
    bad_units = json.loads(json.dumps(MERCATOR))
    bad_units["coordinate_system"]["axis"][0]["unit"] = "foot"
    bad_param = json.loads(json.dumps(MERCATOR))
    bad_param["conversion"]["parameters"][0]["value"] = 1
    for geo in [metadata(), metadata(crs=bad_units), metadata(crs=bad_param)]:
        p.write([point(40, 45)], geo)
        p.publish(SCHEMA, "json")


def bad_data(p):
    # A filtered and discarded point must still be validated before the scan.
    for ty, geo in [(GEOGRAPHIC, metadata()), (PROJECTED, metadata(crs=MERCATOR))]:
        p.declare(ty, "from pings |> filter is_present(name) |> select name")
        invalid = [point(math.nan, math.nan), point(math.inf, 0), point(0, -math.inf)]
        if ty == PROJECTED:
            invalid.extend(point(*r["xy_m"]) for r in AXIS["reject"] if "xy_m" in r)
        else:
            invalid.extend([point(181, 0), point(0, 91), b"", point(1, 2) + b"x",
                            b"\x02" + point(1, 2)[1:], b"\x01\x02" + point(1, 2)[2:]])
        for value in [None, *invalid]:
            p.write([point(0, 0), value], geo)
            reason = SCHEMA if value is None else INVALID
            report = p.invoke("preview", "--limit", "1", error=reason)
            if reason == INVALID:
                diagnostic = report["diagnostics"][0]
                assert "WKB" in diagnostic["message"]
                expected = diagnostic["expected"]
                assert expected["bytes"] == 21 and expected["encoding"] == "WKB"
                column, = expected["columns"]
                assert column["name"] == "geom" and column["type"] == ty
                bounds = (20037508.342789244, 20037508.342789248) if ty == PROJECTED else (180, 90)
                assert column["units"] == ("metres" if ty == PROJECTED else "degrees")
                for axis, bound in zip(("x", "y"), bounds):
                    assert column[axis] == {"min": -bound, "max": bound}
            p.publish(reason, "json")

    # A valid projected input cannot change the constructor's geographic bounds.
    p.declare(PROJECTED, "from pings |> derive lon = 181 |> derive derived = point(lon, 0)")
    p.write([point(3000, 2000)], metadata(crs=MERCATOR))
    report = p.invoke("preview", "--limit", "1", error=INVALID)
    diagnostic = report["diagnostics"][0]
    assert "WKB" not in diagnostic["message"]
    assert diagnostic["expected"] == {
        "lon": {"min": -180, "max": 180}, "lat": {"min": -90, "max": 90},
    }
    p.publish(INVALID, "json")


def bad_output(p):
    p.write([point(40, 45)], metadata())
    for program in [
        "from pings |> select name", "from pings |> derive more = geom",
        "from pings |> derive other = web_mercator(geom)",
        "from pings |> derive ring = h3_boundary(h3(geom, 2))",
    ]:
        p.declare(program=program)
        p.publish("GX-RUN-006")
    p.declare(fmt="csv")
    p.invoke("check", error="GX-MANIFEST-006")
    p.declare(GEOGRAPHIC + "?")
    p.invoke("check", error="GX-MANIFEST-006")


def geoparquet_output(p):
    # More than one definition-level run, partial final byte, nulls of all
    # scalar types, and empty output. Read independently and through DuckDB.
    for ty, geo, suffix, count in [
        (GEOGRAPHIC, metadata(), "parquet", 523),
        (PROJECTED, metadata(crs=MERCATOR), "geoparquet", 7),
        (GEOGRAPHIC, metadata(), "parquet", 0),
    ]:
        p.declare(ty)
        manifest = p.root / "geox.toml"
        manifest.write_text(manifest.read_text().replace(
            "[policy]", 'number = "Int64?"\nactive = "Bool?"\nv = "Float64?"\n[policy]'
        ))
        pair = (-180, 90) if ty == GEOGRAPHIC else (20037508.342789244, -20037508.342789248)
        points = [point(*pair)] * count
        arrays = {"geom": pa.array(points, pa.binary())}
        for key, typ, values in [
            ("name", pa.string(), ["", None, "東京\x00quote\""]),
            ("number", pa.int64(), [-(1 << 63), None, (1 << 63) - 1]),
            ("active", pa.bool_(), [True, False, None]),
            ("v", pa.float64(), [1.7976931348623157e308, -5e-324, None]),
        ]:
            arrays[key] = pa.array((values * count)[:count], typ)
        table = pa.table(arrays).replace_schema_metadata({"geo": json.dumps(geo)})
        pq.write_table(table, p.input)
        path = p.output / f"points-{count}.{suffix}"
        args = ["--output", str(path.relative_to(p.root))]
        run = p.invoke("run", *args)["run"]
        data = path.read_bytes()
        assert data[:4] == data[-4:] == b"PAR1"
        assert run["output"]["format"] == "geoparquet"
        assert run["output"]["bytes"] == len(data)
        assert run["output"]["hash"] == digest(data)
        assert pq.ParquetFile(path).num_row_groups == int(count > 0)
        readback = pq.read_table(path)
        assert not readback.schema.field("geom").nullable
        assert json.loads(readback.schema.metadata[b"geo"]) == metadata(
            **geo["columns"]["geom"], edges="planar")
        assert readback.to_pydict() == table.to_pydict()
        p.invoke("run", *args, error="GX-RUN-006")
        assert path.read_bytes() == data
        p.input.write_bytes(data)
        result = p.publish(suffix="json")
        assert len(result) == count
        for r, src in zip(result, table.to_pylist(), strict=True):
            axes = ("lon", "lat") if ty == GEOGRAPHIC else ("x", "y")
            coords = dict(zip(axes, pair))
            assert r == src | {"geom": coords}
        if count:
            before = set(p.output.iterdir())
            for value in [math.nan, math.inf, -math.inf]:
                invalid = table.set_column(4, "v", pa.array([value] * count))
                pq.write_table(invalid, p.input)
                p.publish("GX-RUN-001", suffix)
            assert set(p.output.iterdir()) == before
    p.declare(program="from pings |> select name")
    p.publish("GX-RUN-006", "parquet")
    p.declare(program="from pings |> derive boundary = h3_boundary(h3(geom, 2))")
    p.publish("GX-RUN-006", "geoparquet")
    p.declare(program="from pings |> derive projected = web_mercator(geom)")
    p.publish("GX-RUN-006", "parquet")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("geox", type=Path)
    binary = parser.parse_args().geox.resolve(strict=True)
    with tempfile.TemporaryDirectory() as folder:
        project = Project(binary, Path(folder))
        successes(project)
        bad_metadata(project)
        bad_data(project)
        bad_output(project)
        geoparquet_output(project)
        print(f"Passed {project.checks} GeoParquet and GeoJSON CLI checks.")
