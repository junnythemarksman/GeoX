"""Check GeoX results against the pinned catalog and independent references."""

import argparse
from collections import Counter
import csv
import ctypes
from datetime import datetime, timezone
import hashlib
import json
import math
from pathlib import Path

ROOT = Path(__file__).resolve().parent
CATALOG_HASH = "65fda7200835b3621b003a6c179d9c7367e28acf8aa44c9649d0785187f54e5d"


class LatLng(ctypes.Structure):
    _fields_ = [("lat", ctypes.c_double), ("lng", ctypes.c_double)]


def read_json(path):
    with path.open(encoding="utf-8") as stream:
        records = json.load(stream)
    # Python treats True and 1.0 as equal to the integer 1.
    if not isinstance(records, list) or any(
        not isinstance(record, dict) or type(record.get("events")) is not int
        for record in records
    ):
        raise ValueError(f"{path} must contain a list of records with integer event counts")
    return records


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="directory holding cells.json and daily.json")
    parser.add_argument("--h3-lib", type=Path, help="optional independent H3 C shared library")
    args = parser.parse_args()

    data = (ROOT / "earthquakes.csv").read_bytes()
    if hashlib.sha256(data).hexdigest() != CATALOG_HASH:
        raise ValueError("catalog differs from the pinned snapshot")
    with (ROOT / "earthquakes.csv").open(newline="", encoding="utf-8") as stream:
        rows = list(csv.DictReader(stream))
    if len(rows) != 133 or len({row["id"] for row in rows}) != len(rows):
        raise ValueError("unexpected record count or duplicate event ID")

    days = Counter()
    for row in rows:
        when = datetime.fromisoformat(row["time"].replace("Z", "+00:00"))
        lat, lon, magnitude = float(row["latitude"]), float(row["longitude"]), float(row["mag"])
        if (when.utcoffset() != timezone.utc.utcoffset(when)
                or not datetime(2024, 1, 1, tzinfo=timezone.utc) <= when < datetime(2024, 2, 1, tzinfo=timezone.utc)
                or not (-90 <= lat <= 90 and -180 <= lon <= 180)
                or not math.isfinite(magnitude) or magnitude < 5
                or row["type"] != "earthquake"
                or any(row[key] != "us" for key in ("net", "locationSource", "magSource"))):
            raise ValueError("catalog row does not meet the documented query")
        day = when.replace(hour=0, minute=0, second=0, microsecond=0)
        days[day.isoformat(timespec="milliseconds").replace("+00:00", "Z")] += 1

    cells = read_json(args.output / "cells.json")
    daily = read_json(args.output / "daily.json")
    if cells != read_json(ROOT / "expected-cells.json") or daily != read_json(ROOT / "expected-daily.json"):
        raise ValueError("GeoX output differs from the recorded snapshot")
    if daily != [{"day": day, "events": count} for day, count in sorted(days.items())]:
        raise ValueError("UTC daily counts differ from Python's calendar")
    if sum(row["events"] for row in cells) != len(rows):
        raise ValueError("H3 totals do not reconcile with input rows")
    print(f"{len(rows)} events reconcile and {len(days)} UTC days match Python")

    if args.h3_lib:
        h3 = ctypes.CDLL(str(args.h3_lib.resolve(strict=True)))
        h3.latLngToCell.argtypes = [ctypes.POINTER(LatLng), ctypes.c_int, ctypes.POINTER(ctypes.c_uint64)]
        h3.latLngToCell.restype = ctypes.c_uint32
        counts = Counter()
        for row in rows:
            point = LatLng(math.radians(float(row["latitude"])), math.radians(float(row["longitude"])))
            cell = ctypes.c_uint64()
            if h3.latLngToCell(ctypes.byref(point), 2, ctypes.byref(cell)) != 0:
                raise ValueError("H3 C reference rejected a coordinate")
            counts[f"{cell.value:x}"] += 1
        if cells != [{"cell": cell, "events": count} for cell, count in sorted(counts.items())]:
            raise ValueError("GeoX H3 counts differ from H3 C")
        print(f"All {len(counts)} cell counts match the independent H3 C library")
    else:
        print("H3 C comparison skipped; supply --h3-lib for the independent check")


if __name__ == "__main__":
    main()
