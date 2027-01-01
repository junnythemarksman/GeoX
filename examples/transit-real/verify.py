"""Verify the Glasgow Subway outputs offline using only the standard library."""

import csv
import hashlib
import json
import math
from pathlib import Path

ROOT = Path(__file__).resolve().parent
SNAPSHOT = "56648087f51003f0ca127c437c5458ba900d22da2c3ee1f5273993c0e772f703"


def haversine(origin, station):
    lat1, lat2 = map(math.radians, (origin["lat"], station["lat"]))
    dlon = math.radians(station["lon"] - origin["lon"])
    h = (math.sin((lat2 - lat1) / 2) ** 2
         + math.cos(lat1) * math.cos(lat2) * math.sin(dlon / 2) ** 2)
    return 2 * 6_371_008.8 * math.asin(math.sqrt(h))


def unique_fields(pairs):
    fields = dict(pairs)
    if len(fields) != len(pairs):
        raise ValueError("duplicate JSON field")
    return fields


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique_fields)


def station_rows(collection):
    if collection["type"] != "FeatureCollection":
        raise ValueError("expected a GeoJSON FeatureCollection")
    for feature in collection["features"]:
        geometry = feature["geometry"]
        if feature["type"] != "Feature" or geometry["type"] != "Point":
            raise ValueError("expected a GeoJSON point feature")
        lon, lat = geometry["coordinates"]
        yield dict(station={"lon": lon, "lat": lat}, **feature["properties"])


def verify(rows, stops, origin):
    remaining = stops.copy()
    for row in rows:
        code = row["ATCOCode"]
        if code not in remaining:
            raise ValueError(f"unexpected or duplicate station {code}")
        name, point = remaining.pop(code)
        distance = row["distance_m"]
        if row != dict(ATCOCode=code, CommonName=name, station=point, distance_m=distance):
            raise ValueError(f"incorrect fields, name or point for {code}")
        if not math.isclose(distance, haversine(origin, point), rel_tol=0, abs_tol=1e-6):
            raise ValueError(f"incorrect distance for {code}")
    if remaining:
        raise ValueError(f"missing stations {sorted(remaining)}")


def main():
    snapshot = ROOT / "glasgow.csv"
    if hashlib.sha256(snapshot.read_bytes()).hexdigest() != SNAPSHOT:
        raise ValueError("glasgow.csv differs from the pinned snapshot")
    with snapshot.open(encoding="utf-8", newline="") as stream:
        stops = {}
        for row in csv.DictReader(stream):
            if row["StopType"] == "MET":
                point = dict(lon=float(row["Longitude"]), lat=float(row["Latitude"]))
                stops[row["ATCOCode"]] = row["CommonName"], point
    _, origin = stops.pop("9400ZZGLBUC")
    actual = read_json(ROOT / "out/result.json")
    verify(actual, stops, origin)
    verify(read_json(ROOT / "expected.json"), stops, origin)
    verify(station_rows(read_json(ROOT / "out/stations.geojson")), stops, origin)
    nearest = min(actual, key=lambda r: r["distance_m"])
    print(f"Verified {len(actual)} stations. "
          f"Nearest is {nearest['CommonName']} at {nearest['distance_m']:.0f} m.")


if __name__ == "__main__":
    main()
