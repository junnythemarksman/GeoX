"""Rebuild the GeoParquet sample and independent area reference from Natural Earth."""

import argparse
import hashlib
import json
from pathlib import Path

import mpmath as mp
from osgeo import ogr
import pyarrow as pa
import pyarrow.parquet as pq


SHA256 = "61f79e6705e62a55d6bcf698394295a589af5e24a4b2684c6519dd35c1300bf6"
STATES = {"US-CT", "US-MA", "US-ME", "US-NH", "US-RI", "US-VT"}


def ring_area(ring):
    # Integrate sin(latitude) d(longitude) using a cosine difference per edge.
    points = [(mp.radians(x), mp.radians(y)) for x, y in ring.GetPoints()]
    total = 0
    for (x, y), (u, v) in zip(points, points[1:]):
        mean = mp.sin(y) if y == v else (mp.cos(y) - mp.cos(v)) / (v - y)
        total += (u - x) * mean
    return abs(total) * mp.mpf("6371008.8") ** 2


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    if hashlib.sha256(args.archive.read_bytes()).hexdigest() != SHA256:
        parser.error("expected the Natural Earth 5.1.1 archive listed in README.md")

    ogr.UseExceptions()
    mp.mp.dps = 60
    source = ogr.Open(f"/vsizip/{args.archive.resolve()}")
    layer = source.GetLayer()
    crs = layer.GetSpatialRef()
    if (not crs or crs.GetAuthorityCode(None) != "4326"
            or crs.GetDataAxisToSRSAxisMapping() != [2, 1]):
        raise ValueError("expected longitude then latitude in WGS 84 degrees")
    rows, reference = [], []
    coordinates = {}
    for feature in layer:
        if feature.iso_3166_2 not in STATES:
            continue
        shape = ogr.ForceToMultiPolygon(feature.GetGeometryRef().Clone())
        # These twelve source shells are clockwise and have no holes.
        # Reverse them for the independent GeoJSON comparison.
        coordinates[feature.name] = [[part.GetGeometryRef(0).GetPoints()[::-1]] for part in shape]
        rows.append({"state": feature.name, "shape": bytes(shape.ExportToIsoWkb(ogr.wkbNDR))})
        area = sum(ring_area(ring) * (1 if i == 0 else -1)
                   for part in shape for i, ring in enumerate(part))
        reference.append({"state": feature.name, "area_m2": float(area)})
    if len(rows) != len(STATES) or len(coordinates) != len(STATES):
        raise ValueError("expected six New England states")

    geo = {"version": "1.1.0", "primary_column": "shape",
           "columns": {"shape": {"encoding": "WKB", "geometry_types": ["MultiPolygon"]}}}
    table = pa.Table.from_pylist(rows).replace_schema_metadata({b"geo": json.dumps(geo).encode()})
    reference.sort(key=lambda row: row["area_m2"], reverse=True)
    args.destination.mkdir()
    pq.write_table(table, args.destination / "states.parquet", write_statistics=["state"])
    (args.destination / "expected.json").write_text(json.dumps(reference, indent=2) + "\n")
    print("GeoJSON coordinates SHA-256",
          hashlib.sha256(json.dumps(coordinates, sort_keys=True).encode()).hexdigest())


if __name__ == "__main__":
    main()
