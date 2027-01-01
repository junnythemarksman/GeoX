"""Read exported geometries with PyArrow and GDAL/OGR. Requires osgeo bindings."""

import argparse
from copy import deepcopy
from pathlib import Path
import json
import struct
import tempfile

from osgeo import ogr
import pyarrow.parquet as pq

from vector import CRS84, INVALID, MERCATOR, Project, SCHEMA, digest, metadata


# Clockwise shell and counterclockwise hole deliberately need reversing.
PART = "((10 40,10 48,16 48,16 40,10 40),(11 41,12 41,12 43,11 43,11 41))"
OTHER = "((20 41,22 41,22 42,20 41))"


def round_trip(p, kind, projected):
    crs = "EPSG:3857" if projected else "OGC:CRS84"
    p.declare(f"{kind}<{crs}>")
    shape = ogr.CreateGeometryFromWkt(
        "POLYGON" + PART if kind == "Polygon" else f"MULTIPOLYGON({PART},{OTHER})"
    )
    geo = metadata(geometry_types=[kind], crs=MERCATOR if projected else CRS84)
    p.write([bytes(shape.ExportToWkb(order)) for order in [ogr.wkbXDR, ogr.wkbNDR]], geo)
    path = p.output / f"{p.checks}.parquet"
    report = p.invoke("run", "--output", str(path.relative_to(p.root)))["run"]
    assert report["versions"]["geos"].startswith("3.12.1")
    assert report["output"]["hash"] == digest(path.read_bytes())
    expected = dict(kind=kind, crs=crs, dimensions=2, edges="planar",
                    axes=["easting", "northing"] if projected else ["longitude", "latitude"],
                    unit="metre" if projected else "degree")
    for section in ["input", "output"]:
        assert report[section]["schema"][0]["geometry"] == expected
    table = pq.read_table(path)
    info = json.loads(table.schema.metadata[b"geo"])
    assert info == metadata(geometry_types=[kind], edges="planar",
                            **({"crs": MERCATOR} if projected else {}))
    assert table["name"].to_pylist() == ['東京 "0"', None]
    for wkb in table["geom"].to_pylist():
        actual = ogr.CreateGeometryFromWkb(wkb)
        assert actual.IsValid() and actual.GetGeometryType() == shape.GetGeometryType()
        assert actual.SymmetricDifference(shape).IsEmpty()
        assert actual.GetArea() == (46 if kind == "Polygon" else 47)

    p.input.write_bytes(path.read_bytes())
    if projected:
        p.publish("GX-RUN-006")
        assert len(p.publish(suffix="json")) == 2
    else:
        path = p.output / f"{p.checks}.geojson"
        features = p.publish()
        dataset = ogr.Open(str(path))
        assert dataset.GetLayer().GetFeatureCount() == 2
        for feature in dataset.GetLayer():
            assert feature.GetGeometryRef().SymmetricDifference(shape).IsEmpty()
        for feature in features:
            coords = feature["geometry"]["coordinates"]
            shell, hole = coords if kind == "Polygon" else coords[0]
            assert shell[1] == [16, 40] and hole[1] == [11, 43]
    p.write([], geo)
    assert p.publish(suffix="json") == []


def failures(p):
    p.declare("Polygon<OGC:CRS84>", "from pings |> filter is_present(name) |> select name")
    good = bytes(ogr.CreateGeometryFromWkt("POLYGON" + PART).ExportToWkb(ogr.wkbNDR))
    geo = metadata(geometry_types=["Polygon"])
    swapped = deepcopy(CRS84)
    swapped["coordinate_system"]["axis"].reverse()
    spoofed = deepcopy(CRS84)
    spoofed["coordinate_system"]["axis"][1]["unit"] = "metre"
    for bad in [metadata(geometry_types=["Point"]), metadata(geometry_types=["Polygon Z"]),
                *(metadata(geometry_types=["Polygon"], crs=c) for c in [swapped, spoofed, MERCATOR, None])]:
        p.write([good], bad)
        p.publish(SCHEMA, "json")
    for bad in [b"", good[:-1], good + b"!", b"\x02" + good[1:],
                *(struct.pack("<BI", 1, tag) + good[5:] for tag in [1, 6, 1003, 2003, 0x20000003]),
                *(struct.pack("<BII", 1, 3, count) for count in [0, 0xffffffff]),
                good[:9] + struct.pack("<I", 4097), good[:13] + struct.pack("<d", float("nan")) + good[21:],
                bytes(ogr.CreateGeometryFromWkt("POLYGON((0 0,1 1,0 1,1 0,0 0))").ExportToWkb())]:
        p.write([good, bad], geo)
        p.publish(INVALID, "json")
    p.write([good, None], geo)
    p.publish(SCHEMA, "json")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("geox", type=Path)
    args = parser.parse_args()
    ogr.UseExceptions()
    with tempfile.TemporaryDirectory() as root:
        project = Project(args.geox.resolve(), Path(root))
        for geometry in ("Polygon", "MultiPolygon"):
            for mercator in (True, False):
                round_trip(project, geometry, mercator)
        failures(project)
        print(f"Passed {project.checks} polygon interchange checks")
