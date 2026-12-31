"""Run trusted first-run data through a fixed DuckDB + Spatial + h3o query."""

import csv
import ctypes
import json
import os
from pathlib import Path

import duckdb

HERE = Path(__file__).resolve().parent
FIXTURES = HERE.parents[1] / "fixtures" / "first-run"
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", HERE / "target"))


def check(label, actual, expected):
    if actual != expected:
        raise RuntimeError(f"{label}: expected {expected}, got {actual}")


def probe(db):
    check("Python binding", duckdb.__version__, "1.4.3")
    check("DuckDB", db.execute("PRAGMA version").fetchone()[:2], ("v1.4.3", "d1dc88f950"))
    check("platform", db.execute("PRAGMA platform").fetchone(), ("linux_amd64",))
    db.execute("LOAD spatial")
    version = db.execute("""
        SELECT extension_version FROM duckdb_extensions()
        WHERE extension_name = 'spatial' AND loaded
    """).fetchone()
    check("Spatial", version, ("2f2668d",))
    db.execute("LOAD parquet")

    index = ctypes.CDLL(str(TARGET / "debug/libgeox_h3_probe.so")).geox_cell_r2
    index.argtypes = (ctypes.c_double, ctypes.c_double)
    index.restype = ctypes.c_uint64

    def cell_r2(lat, lon):
        value = index(lat, lon)
        if not value:
            raise ValueError("invalid coordinate")
        return format(value, "x")

    db.create_function("cell_r2", cell_r2, ["DOUBLE", "DOUBLE"], "VARCHAR")
    cells = db.execute("""
        SELECT cell_r2(ST_Y(p), ST_X(p)), cell_r2(ST_X(p), ST_Y(p))
        FROM (SELECT ST_Point(40, 45) AS p)
    """).fetchone()
    check("axis order", cells, ("822d57fffffffff", "822c07fffffffff"))


def run_fixture(db, name):
    path = FIXTURES / name
    if path.suffix == ".csv":
        # DuckDB would silently rename a duplicate column.
        with path.open(newline="") as source:
            if sorted(next(csv.reader(source))) != ["lat", "lon"]:
                raise ValueError("invalid header")
        scan = "read_csv(?, header=true, types={'lon':'DOUBLE', 'lat':'DOUBLE'})"
    else:
        scan = "read_parquet(?)"
    db.execute(f"CREATE OR REPLACE TEMP TABLE pings AS SELECT lon, lat FROM {scan}", [str(path)])
    total, filtered = db.execute("""
        SELECT count(*), count(*) FILTER (WHERE lon IS NULL OR lat IS NULL) FROM pings
    """).fetchone()
    rows = db.execute("""
        WITH points AS (
            SELECT ST_Point(lon, lat) AS p FROM pings
            WHERE lon IS NOT NULL AND lat IS NOT NULL
        )
        SELECT cell_r2(ST_Y(p), ST_X(p)) AS cell, count(*) AS events
        FROM points GROUP BY cell ORDER BY cell
    """).fetchall()
    return total, filtered, [dict(cell=cell, events=count) for cell, count in rows]


def main():
    config = {"autoinstall_known_extensions": False, "autoload_known_extensions": False}
    with duckdb.connect(":memory:", config=config) as db:
        probe(db)
        for name in ("pings.csv", "reordered.csv", "pings.parquet", "multi-cell.csv"):
            total, filtered, rows = run_fixture(db, name)
            expected = "multi-cell.expected.json" if name == "multi-cell.csv" else "expected.json"
            check(name, rows, json.loads((FIXTURES / expected).read_text()))
            check(name, filtered, 1)
            check(name, total, filtered + sum(row["events"] for row in rows))
            print(f"{name} ({total} input, {filtered} filtered) {json.dumps(rows)}")
        for name, reason in [
            ("duplicate-header.csv", "invalid header"),
            ("invalid-coordinate.csv", "invalid coordinate"),
        ]:
            try:
                run_fixture(db, name)
            except (ValueError, duckdb.InvalidInputException) as error:
                if reason not in str(error):
                    raise
                print(f"{name} rejected ({reason})")
            else:
                raise RuntimeError(f"{name} should have failed")


if __name__ == "__main__":
    main()
