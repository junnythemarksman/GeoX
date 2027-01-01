#!/usr/bin/env python3
"""Differentially check GeoX projection against local PROJ over edge and random points.

Usage: python3 -B fixtures/spatial-alpha/random_projection.py /path/to/geox
Requires cs2cs on PATH. No network or persistent project files are used.
"""

import json
import math
import os
from pathlib import Path
import random
import shutil
import subprocess
import sys
import tempfile

MAX_LAT = 85.0511287798066
TOLERANCE_M = 1e-6
MANIFEST = '''[project]
name = "projection-differential"
language = "0.1"
[datasets.points]
path = "points.csv"
format = "csv"
[datasets.points.schema]
id = "Int64"
lon = "Float64"
lat = "Float64"
[policy]
read_roots = ["points.csv"]
write_roots = ["out"]
network = false
max_input_bytes = 1048576
max_output_rows = 5000
timeout_ms = 30000
'''
PROGRAM = '''from points
|> derive location = point(lon, lat)
|> derive projected = web_mercator(location)
|> derive roundtrip = inverse_web_mercator(projected)
|> select id, projected, roundtrip
'''


def main():
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    binary = Path(sys.argv[1]).resolve(strict=True)
    reference = shutil.which("cs2cs")
    if not reference:
        raise SystemExit("cs2cs is required for this differential check")
    rng = random.Random(20270101)
    latitude_edges = [-MAX_LAT, math.nextafter(-MAX_LAT, 0), -0.0, 0.0,
                      math.nextafter(MAX_LAT, 0), MAX_LAT]
    longitude_edges = [-180.0, math.nextafter(-180.0, 0), -0.0, 0.0,
                       math.nextafter(180.0, 0), 180.0]
    points = [(x, y) for x in longitude_edges for y in latitude_edges]
    points += [(rng.uniform(-180, 180), rng.uniform(-MAX_LAT, MAX_LAT))
               for _ in range(4096)]
    # Explicit CRS84 fixes longitude/latitude order. No network grids are used.
    coords = "".join(f"{x!r} {y!r}\n" for x, y in points)
    proc = subprocess.run([reference, "-f", "%.15f", "OGC:CRS84", "EPSG:3857"],
                          input=coords, capture_output=True, text=True, check=True,
                          timeout=30, env=dict(os.environ, PROJ_NETWORK="OFF"))
    expected = [tuple(map(float, line.split()[:2])) for line in proc.stdout.splitlines()]
    if len(expected) != len(points):
        raise AssertionError("PROJ did not return exactly one point per input")
    with tempfile.TemporaryDirectory(prefix="geox-proj-differential-") as tmp:
        root = Path(tmp)
        (root / "geox.toml").write_text(MANIFEST, encoding="utf-8")
        (root / "main.geox").write_text(PROGRAM, encoding="utf-8")
        (root / "points.csv").write_text(
            "id,lon,lat\n" + "".join(f"{i},{x!r},{y!r}\n"
                                     for i, (x, y) in enumerate(points)),
            encoding="utf-8",
        )
        (root / "out").mkdir()
        proc = subprocess.run([str(binary), "run", "main.geox", "--json", "--output",
                               "out/result.json"], cwd=root, capture_output=True,
                              text=True, timeout=45)
        if proc.returncode:
            raise AssertionError(f"GeoX returned {proc.returncode}: {proc.stdout} {proc.stderr}")
        rows = json.loads((root / "out" / "result.json").read_text(encoding="utf-8"))
        if sorted(row["id"] for row in rows) != list(range(len(points))):
            raise AssertionError("GeoX did not return each input exactly once")
        largest = 0.0
        for row in rows:
            result = row["projected"]
            for value, ref in zip((result["x"], result["y"]), expected[row["id"]], strict=True):
                delta = abs(value - ref)
                if not math.isfinite(value) or delta > TOLERANCE_M:
                    raise AssertionError(f"projection mismatch at {points[row['id']]}: {value} vs {ref}")
                largest = max(largest, delta)
            geographic = row["roundtrip"]
            for value, ref in zip((geographic["lon"], geographic["lat"]), points[row["id"]], strict=True):
                if not math.isfinite(value) or abs(value - ref) > 1e-10:
                    raise AssertionError(f"inverse mismatch at {points[row['id']]}: {value} vs {ref}")
    print(f"{len(points)} GeoX projections match PROJ within {TOLERANCE_M} m and round-trip; "
          f"largest component difference {largest:.12g} m")


if __name__ == "__main__":
    main()
