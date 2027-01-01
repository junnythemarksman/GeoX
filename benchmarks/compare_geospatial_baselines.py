"""One process per private weather project. Only run with trusted local libraries."""

from collections import Counter
import csv
import ctypes as c
from datetime import datetime
from functools import lru_cache
import json
import math
from pathlib import Path
import re
import sys

HEADER = "city,longitude,latitude,time,temperature_tenths_c"
UTC = r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-5][0-9]:[0-5][0-9](\.[0-9]{1,3})?Z"


NUMBER = r"[+-]?([0-9]+([.][0-9]*)?|[.][0-9]+)([eE][+-]?[0-9]+)?"
SPECIAL = r"(?i)[+-]?(nan|inf|infinity)"
numeric = re.compile(NUMBER).fullmatch
special = re.compile(SPECIAL).fullmatch


def coordinate(text):
    value = float(text)
    if not (numeric(text) and math.isfinite(value) or special(text)):
        raise ValueError
    return value


class LatLng(c.Structure):
    _fields_ = [("lat", c.c_double), ("lng", c.c_double)]


class InvalidPoint(ValueError):
    pass


def h3_index(path):
    index = c.CDLL(path).latLngToCell
    index.argtypes = [c.POINTER(LatLng), c.c_int, c.POINTER(c.c_uint64)]
    index.restype = c.c_uint32

    @lru_cache(maxsize=4096)
    def cell(lon, lat):
        if not (-180 <= lon <= 180 and -90 <= lat <= 90):
            raise InvalidPoint
        point = LatLng(math.radians(lat), math.radians(lon))
        result = c.c_uint64()
        if index(c.byref(point), 4, c.byref(result)):
            raise RuntimeError("H3 failed")
        return format(result.value, "x")

    return cell


def streaming(groups, cell):
    valid_time = re.compile(UTC).fullmatch
    integer = re.compile(r"[+-]?[0-9]+").fullmatch
    count = 0
    with open("weather.csv", encoding="utf-8", newline="") as source:
        reader = csv.reader(source, strict=True)
        if next(reader) != HEADER.split(","):
            raise ValueError
        for city, x, y, instant, temperature in reader:
            count += 1
            lon, lat = coordinate(x), coordinate(y)
            if (not city or not integer(temperature) or not valid_time(instant)
                    or datetime.fromisoformat(instant).year < 1970):
                raise ValueError
            tenths = int(temperature)
            if not -(2**63) <= tenths < 2**63:
                raise ValueError
            if tenths >= 300:
                groups[instant[:10], cell(lon, lat)] += 1
    return count


# COPY reduces the C interface to one fixed statement and no result bindings.
# Keep the filtered count in a single extra group with no coordinates.
SQL = f"""
SET threads=1;
SET memory_limit='1073741824B';
SET temp_directory='';
SET autoinstall_known_extensions=false;
SET autoload_known_extensions=false;
COPY (
    WITH source AS (
        SELECT * FROM read_csv('weather.csv', header=true, auto_detect=false,
            columns={{'city':'VARCHAR','longitude':'VARCHAR','latitude':'VARCHAR',
                     'time':'VARCHAR','temperature_tenths_c':'VARCHAR'}})
    ), checked AS (
        SELECT longitude::DOUBLE AS x, latitude::DOUBLE AS y, "time",
            CASE WHEN city IS NOT NULL
                AND ((regexp_full_match(longitude, '{NUMBER}') AND isfinite(longitude::DOUBLE))
                     OR regexp_full_match(longitude, '{SPECIAL}'))
                AND ((regexp_full_match(latitude, '{NUMBER}') AND isfinite(latitude::DOUBLE))
                     OR regexp_full_match(latitude, '{SPECIAL}'))
                AND regexp_full_match("time", '{UTC}')
                AND substr("time", 1, 4) >= '1970'
                AND substr("time", 12, 2) < '24'
                AND try_cast("time" AS TIMESTAMP) IS NOT NULL
                AND regexp_full_match(temperature_tenths_c, '[+-]?[0-9]+')
                AND try_cast(temperature_tenths_c AS BIGINT) IS NOT NULL
            THEN temperature_tenths_c::BIGINT >= 300 ELSE error('schema') END AS hot
        FROM source
    )
    SELECT CASE WHEN hot THEN left("time", 10) END AS utc_date,
           CASE WHEN hot THEN x END AS lon,
           CASE WHEN hot THEN y END AS lat, count(*)
    FROM checked GROUP BY ALL
) TO 'partial.csv' (FORMAT CSV, HEADER false);
"""


def duckdb(groups, cell, path):
    lib = c.CDLL(path)
    lib.duckdb_library_version.restype = c.c_char_p
    if lib.duckdb_library_version() != b"v2.0.1":
        raise RuntimeError("expected DuckDB v2.0.1")
    handle = c.c_void_p
    lib.duckdb_open.argtypes = [c.c_char_p, c.POINTER(handle)]
    lib.duckdb_connect.argtypes = [handle, c.POINTER(handle)]
    lib.duckdb_query.argtypes = [handle, c.c_char_p, handle]
    for release in (lib.duckdb_disconnect, lib.duckdb_close):
        release.argtypes = [c.POINTER(handle)]
        release.restype = None
    database, connection = handle(), handle()
    if lib.duckdb_open(None, c.byref(database)):
        raise RuntimeError("open failed")
    try:
        if lib.duckdb_connect(database, c.byref(connection)):
            raise RuntimeError("connect failed")
        try:
            with open("weather.csv", encoding="utf-8") as source:
                if source.readline().rstrip("\n") != HEADER:
                    raise ValueError
            if lib.duckdb_query(connection, SQL.encode(), None):
                raise ValueError
        finally:
            lib.duckdb_disconnect(c.byref(connection))
    finally:
        lib.duckdb_close(c.byref(database))
    count = 0
    with open("partial.csv", newline="") as partial:
        for day, lon, lat, n in csv.reader(partial):
            count += int(n)
            if day:
                groups[day, cell(float(lon), float(lat))] += int(n)
    return count


def main(engine, h3, library):
    cell = h3_index(h3)
    groups = Counter()
    try:
        count = streaming(groups, cell) if engine == "python" else duckdb(groups, cell, library)
    except InvalidPoint:
        print(json.dumps({"error": "point"}))
        return 5
    except ValueError:
        print(json.dumps({"error": "input_or_query"}))
        return 5
    rows = [dict(day=day + "T00:00:00.000Z", cell=index, hot_samples=n)
            for (day, index), n in sorted(groups.items())]
    with Path("out/result.json").open("x") as output:
        json.dump(rows, output, separators=(",", ":"))
    processed = groups.total()
    print(json.dumps(dict(input=count, filtered=count - processed, invalid=0,
                          processed=processed, groups=len(groups), output=len(rows))))
    return 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
