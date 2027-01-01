"""Compare sandboxed GeoX areas to independent exact/high-precision references."""

import argparse
import math
from pathlib import Path
import random
import tempfile

from check_area import polygon, rectangle, reference
from vector import MERCATOR, Project, metadata


def cases(geographic):
    rng = random.Random(20270101)
    result = []
    for i in range(96):
        if geographic:
            x, y = rng.uniform(-80, 80), rng.uniform(-70, 70)
            width, height = rng.uniform(0.01, 1), rng.uniform(0.01, 1)
        else:
            x, y = rng.uniform(-1e7, 1e7), rng.uniform(-1e7, 1e7)
            width, height = rng.uniform(1, 1000), rng.uniform(1, 1000)
        shell = rectangle(x, y, width, height)
        if i % 3 == 0:
            hole = rectangle(x + width / 4, y + height / 4, width / 2, height / 2)
            result.append([shell, hole])
        elif i % 3 == 1:
            result.append([[(x, y), (x + width, y), (x + width, y + height), (x, y)]])
        else:
            result.append([shell])
    if geographic:
        result += [[rectangle(0, 0, 179., 1.05e-320)],
                   [rectangle(0, 0, 1e-319, 89.)],
                   [[(0., 0.), (1., 89.), (1., math.nextafter(89., math.inf)), (0., 0.)]]]
    else:
        result += [[[(0., 0.), (1e7, 1e7), (1e7, math.nextafter(1e7, math.inf)), (0., 0.)]],
                   [[(0., 0.), (1e7, 1e7), (1e7, 10000000.298023235), (0., 0.)]]]
    return result


def check(binary, geographic):
    crs = "OGC:CRS84" if geographic else "EPSG:3857"
    operation = "spherical_area" if geographic else "planar_area"
    source = f"from pings |> derive result = {operation}(geom) |> select result"
    geo = metadata(geometry_types=["Polygon"], **({} if geographic else {"crs": MERCATOR}))
    shapes = cases(geographic)
    expected = sorted(reference(rings, geographic) for rings in shapes)
    with tempfile.TemporaryDirectory(prefix="geox-area-reference-") as tmp:
        p = Project(binary, Path(tmp))
        p.declare(f"Polygon<{crs}>", source)
        p.write([polygon(*rings) for rings in shapes], geo)
        actual = sorted(row["result"] for row in p.publish(suffix="json"))
    if actual != expected:
        for a, e in zip(actual, expected, strict=True):
            if a != e:
                raise AssertionError(f"{operation}: {a!r} != {e!r}")
        raise AssertionError(f"{operation}: different result counts")
    print(f"{operation}: {len(expected)} CLI results match the independent rounded reference")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("geox", type=Path)
    args = parser.parse_args()
    binary = args.geox.resolve(strict=True)
    check(binary, False)
    check(binary, True)
