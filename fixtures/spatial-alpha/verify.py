"""Check the M3 reference cases. Core checks use only the Python standard library."""

import argparse
import json
import math
from pathlib import Path

HERE = Path(__file__).resolve().parent
RADIUS = 6_378_137
MAX_LAT = 85.0511287798066
MAX_X = 20_037_508.342789244
MAX_Y = 20_037_508.342789248
PROJECTED = "EPSG:3857"
GEOGRAPHIC = "OGC:CRS84"
METRES = 1e-6
DEGREES = 1e-10


def load(name):
    return json.loads((HERE / f"{name}.json").read_text(encoding="utf-8"))


def require(condition, case):
    if not condition:
        raise ValueError(f"failed conformance case {case}")


def check_pair(actual, expected, tolerance, case):
    require(len(actual) == len(expected) == 2, case)
    for value, target in zip(actual, expected):
        require(type(value) in (int, float) and math.isfinite(value)
                and abs(value - target) <= tolerance, f"{case} {actual} vs {expected}")


def transform(pair, inverse=False):
    """Reference math, including a future inverse operation for round-trip checks."""
    a, b = pair
    x_limit, y_limit = (MAX_X, MAX_Y) if inverse else (180, MAX_LAT)
    if not (abs(a) <= x_limit and abs(b) <= y_limit):
        raise ValueError("out of domain")
    if inverse:
        return a / MAX_X * 180, math.degrees(math.atan(math.sinh(b / RADIUS)))
    return RADIUS * math.radians(a), RADIUS * math.asinh(math.tan(math.radians(b)))


def axes(data):
    require((data["source"], data["target"]) == (GEOGRAPHIC, PROJECTED), "axis contract")
    for row in data["cases"]:
        check_pair(transform(row["lon_lat"]), row["xy_m"], METRES, row["id"])
        check_pair(transform(row["xy_m"], True), row["lon_lat"], DEGREES, row["id"])
    for row in data["reject"]:
        inverse = "xy_m" in row
        try:
            transform(row["xy_m" if inverse else "lon_lat"], inverse)
        except ValueError as error:
            if str(error) == "out of domain":
                continue
            raise
        raise ValueError(f"accepted {row['id']}")


def cross(a, b, p):
    return (b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1])


def on_segment(a, b, p):
    return cross(a, b, p) == 0 and all(
        min(lo, hi) <= value <= max(lo, hi) for lo, hi, value in zip(a, b, p)
    )


def intersects(a, b, c, d):
    if (on_segment(a, b, c) or on_segment(a, b, d)
            or on_segment(c, d, a) or on_segment(c, d, b)):
        return True
    return cross(a, b, c) * cross(a, b, d) < 0 and cross(c, d, a) * cross(c, d, b) < 0


def valid_ring(ring):
    """Check the simple integer rings in this corpus. No general geometry repair."""
    if len(ring) < 4 or ring[0] != ring[-1]:
        return False
    if any(len(pt) != 2 or any(type(v) is not int for v in pt) for pt in ring):
        return False
    if len(set(map(tuple, ring[:-1]))) != len(ring) - 1:
        return False
    segments = list(zip(ring, ring[1:]))
    if not sum(cross((0, 0), a, b) for a, b in segments):
        return False
    for i, (a, b) in enumerate(segments):
        for j, (c, d) in enumerate(segments[:i]):
            if i == j + 1 or (i == len(segments) - 1 and j == 0):
                continue
            if intersects(a, b, c, d):
                return False
    return True


def location(point, ring):
    """Return -1 outside, 0 on the boundary or 1 inside. Exact integer arithmetic."""
    inside = False
    for a, b in zip(ring, ring[1:]):
        if on_segment(a, b, point):
            return 0
        # Count a vertex only on the upper-going side of a horizontal ray.
        if (a[1] > point[1]) != (b[1] > point[1]):
            if (cross(a, b, point) > 0) == (b[1] > a[1]):
                inside = not inside
    return 1 if inside else -1


def classify(point, parts):
    for shell, *holes in parts:
        outer = location(point, shell)
        if outer == 0:
            return 0
        if outer == 1:
            return -max((location(point, ring) for ring in holes), default=-1)
    return -1


def topology(data):
    require(data["space"] == {"crs": PROJECTED, "axes": ["east", "north"],
                              "units": "m", "dimensions": 2, "edges": "planar"}, "space")
    for name, parts in data["zones"].items():
        require(parts and all(part and all(map(valid_ring, part)) for part in parts), name)
    points = data["points"]
    require(len(set(row["id"] for row in points)) == len(points), "point identifiers")
    for row in points:
        require(len(row["xy"]) == 2 and all(type(v) is int for v in row["xy"]), row["id"])
        positions = {name: classify(row["xy"], parts) for name, parts in data["zones"].items()}
        for predicate, minimum in [("within", 1), ("covers", 0)]:
            matches = sorted(name for name, value in positions.items() if value >= minimum)
            require(matches == row[predicate], f"{row['id']} {predicate} {matches}")
    for predicate in ["within", "covers"]:
        matches = [len(row[predicate]) for row in points]
        unmatched = matches.count(0)
        counts = dict(left=len(points), matched=len(points) - unmatched, unmatched=unmatched,
                      pairs=sum(matches), multi_match=sum(n > 1 for n in matches))
        require(counts == data["counts"][predicate], f"{predicate} {counts}")


def metadata(row):
    """Input is normalized metadata, not a PROJJSON or Parquet reader."""
    crs = row.get("crs", GEOGRAPHIC if row["source"] == "geoparquet-1.1" else None)
    if crs is None:
        return "unknown_crs"
    if crs not in (GEOGRAPHIC, PROJECTED):
        return "unsupported_crs"
    if "epoch" in row:
        return "unsupported_epoch"
    if row.get("dimensions", 2) != 2:
        return "unsupported_dimensions"
    if row.get("edges", "planar") != "planar":
        return "unsupported_edges"
    return crs


def predicate_rejection(row):
    if row.get("point_crs", PROJECTED) != row.get("zone_crs", PROJECTED):
        return "crs_mismatch"
    if row.get("point_crs", PROJECTED) != PROJECTED:
        return "projected_required"
    if row.get("axes", ["east", "north"]) != ["east", "north"]:
        return "axis_mismatch"
    if row.get("units", "m") != "m":
        return "unit_mismatch"
    if "point" in row and row["point"] is None:
        return "null_geometry"
    if "ring" in row:
        if not row["ring"]:
            return "empty_geometry"
        if not valid_ring(row["ring"]):
            return "invalid_ring"
    return None


def contracts(data):
    for row in data["metadata"]:
        require(metadata(row) == row.get("expected", row.get("reject")), row["id"])
    for row in data["predicate"]:
        require(predicate_rejection(row) == row["reject"], row["id"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--system", action="store_true", help="compare with local PROJ and GEOS")
    parser.add_argument("--geox", type=Path, help="test a built CLI and worker for web_mercator")
    options = parser.parse_args()
    axis, zones = load("axis"), load("topology")
    axes(axis)
    topology(zones)
    contracts(load("unsupported"))
    print("Reference cases passed. Separate scripts test GeoX inverse, topology and metadata.")
    if options.system:
        from differential import compare
        compare(axis, zones)
    if options.geox:
        from check_cli import exercise
        exercise(options.geox.resolve(strict=True), axis)


if __name__ == "__main__":
    main()
