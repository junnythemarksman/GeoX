"""Build the Pacific coast extracts and an independent OGR reference join."""

import argparse
import csv
import hashlib
import json
from collections import Counter
from pathlib import Path

from osgeo import ogr, osr

PLACES = "2963ee08f7743f13f37d5243acd77a2f7a510e26a36c7e04b920f1b381f2b251"
STATES = "61f79e6705e62a55d6bcf698394295a589af5e24a4b2684c6519dd35c1300bf6"


def features(path, digest):
    if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
        raise ValueError(f"Unexpected archive SHA-256 for {path}")
    source = ogr.Open(f"/vsizip/{path.resolve()}")
    layer = source.GetLayer()
    crs = layer.GetSpatialRef()
    if (crs is None or crs.GetAuthorityCode(None) != "4326"
            or crs.GetDataAxisToSRSAxisMapping() != [2, 1]):
        raise ValueError(f"Expected WGS 84 longitude, latitude in {path}")
    yield from layer


def projected(feature, target):
    shape = feature.GetGeometryRef().Clone()
    shape.TransformTo(target)
    return shape


def write_csv(path, header, rows):
    with path.open("w", encoding="utf-8", newline="") as file:
        writer = csv.writer(file, lineterminator="\n")
        writer.writerow(header)
        writer.writerows(sorted(rows))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("places", type=Path)
    parser.add_argument("states", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()

    ogr.UseExceptions()
    osr.UseExceptions()
    target = osr.SpatialReference()
    target.ImportFromEPSG(3857)
    zones = {}
    rows = []
    for feature in features(args.states, STATES):
        if feature.iso_3166_2 in {"US-CA", "US-OR", "US-WA"}:
            zone = projected(feature, target)
            if zone.IsEmpty() or not zone.IsValid():
                raise ValueError(f"Invalid projected outline for {feature.name}")
            zones[feature.name] = zone
            coordinates = json.loads(zone.ExportToJson())["coordinates"]
            rows.append((feature.name, json.dumps(coordinates, separators=(",", ":"))))
    if len(rows) != 3 or set(zones) != {"California", "Oregon", "Washington"}:
        raise ValueError("Expected one outline for each Pacific Coast state")

    points, pairs, unmatched = [], [], []
    for feature in features(args.places, PLACES):
        if feature.adm0_a3 != "USA" or feature.adm1name not in zones:
            continue
        points.append((feature.name, *feature.GetGeometryRef().GetPoint_2D()))
        point = projected(feature, target)
        # For a point, intersection includes polygon boundaries just like covers.
        matches = [state for state, zone in zones.items() if zone.Intersects(point)]
        if not matches:
            unmatched.append(feature.name)
        for state in matches:
            if not point.Within(zones[state]):
                raise ValueError(f"Unexpected boundary match for {feature.name}")
            pairs.append({"place": feature.name, "state": state})

    counts = Counter(pair["state"] for pair in pairs)
    groups = [{"state": name, "place_count": counts[name]} for name in sorted(counts)]
    root = args.destination
    root.mkdir()
    write_csv(root / "places.csv", ["place", "lon", "lat"], points)
    write_csv(root / "states.csv", ["label", "coordinates"], rows)
    pairs.sort(key=lambda pair: (pair["place"], pair["state"]))
    for path, data in [("expected.json", groups), ("expected-pairs.json", pairs)]:
        (root / path).write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
    print("Unmatched places", sorted(unmatched))


if __name__ == "__main__":
    main()
