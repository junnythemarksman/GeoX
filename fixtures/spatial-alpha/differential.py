"""Optional cross-checks against independently installed local GIS libraries."""

import ctypes as c
from ctypes.util import find_library
import os
import shutil
import subprocess

from verify import check_pair, DEGREES, METRES, require


def proj(executable, axis):
    # Explicit CRS84 makes input lon,lat. Accept no network grids.
    env = dict(os.environ, PROJ_NETWORK="OFF")
    for inverse in [False, True]:
        src, dst = axis["source"], axis["target"]
        source, target, tolerance = "lon_lat", "xy_m", METRES
        if inverse:
            src, dst = dst, src
            source, target, tolerance = target, source, DEGREES
        points = "".join(f"{x} {y}\n" for x, y in (row[source] for row in axis["cases"]))
        lines = subprocess.run(
            [executable, "-f", "%.14f", src, dst], text=True, input=points, env=env,
            capture_output=True, timeout=10, check=True,
        ).stdout.splitlines()
        for row, line in zip(axis["cases"], lines, strict=True):
            pair = list(map(float, line.split()[:2]))
            check_pair(pair, row[target], tolerance, f"PROJ {row['id']}")


def wkt(parts):
    def ring_text(ring):
        return "(" + ",".join(f"{x} {y}" for x, y in ring) + ")"

    polygons = ["(" + ",".join(map(ring_text, part)) + ")" for part in parts]
    if len(polygons) == 1:
        return "POLYGON " + polygons[0]
    return "MULTIPOLYGON (" + ",".join(polygons) + ")"


def geos(lib, data):
    # Explicit signatures are essential for handles on 64-bit platforms.
    ptr = c.c_void_p

    def bind(name, result, *args):
        function = getattr(lib, name)
        function.restype, function.argtypes = result, args
        return function

    init = bind("GEOS_init_r", ptr)
    finish = bind("GEOS_finish_r", None, ptr)
    create = bind("GEOSWKTReader_create_r", ptr, ptr)
    read = bind("GEOSWKTReader_read_r", ptr, ptr, ptr, c.c_char_p)
    close = bind("GEOSWKTReader_destroy_r", None, ptr, ptr)
    destroy = bind("GEOSGeom_destroy_r", None, ptr, ptr)
    valid = bind("GEOSisValid_r", c.c_byte, ptr, ptr)
    within = bind("GEOSWithin_r", c.c_byte, ptr, ptr, ptr)
    covers = bind("GEOSCovers_r", c.c_byte, ptr, ptr, ptr)
    context = init()
    require(context, "GEOS context")
    geometries = []
    reader = None
    try:
        reader = create(context)
        require(reader, "GEOS reader")

        def geom(text):
            result = read(context, reader, text.encode("ascii"))
            require(result, f"GEOS parse {text}")
            geometries.append(result)
            require(valid(context, result) == 1, f"GEOS validity {text}")
            return result

        zones = {name: geom(wkt(parts)) for name, parts in data["zones"].items()}
        for row in data["points"]:
            x, y = row["xy"]
            point = geom(f"POINT ({x} {y})")
            for name, zone in zones.items():
                require(within(context, point, zone) == (name in row["within"]),
                        f"GEOS within {row['id']} {name}")
                require(covers(context, zone, point) == (name in row["covers"]),
                        f"GEOS covers {row['id']} {name}")
    finally:
        for geometry in geometries:
            destroy(context, geometry)
        if reader:
            close(context, reader)
        finish(context)


def compare(axis, zones):
    executable = shutil.which("cs2cs")
    if executable:
        proj(executable, axis)
        print("PROJ forward and inverse reference checks passed.")
    else:
        print("SKIP PROJ comparison (cs2cs unavailable).")
    library = find_library("geos_c")
    if not library:
        print("SKIP GEOS comparison (libgeos_c unavailable).")
        return
    try:
        lib = c.CDLL(library)
    except OSError:
        print("SKIP GEOS comparison (libgeos_c could not load).")
        return
    geos(lib, zones)
    print("GEOS validity, within and covers reference checks passed.")
