"""Exercise a maximum-size spherical polygon with an almost-zero hole."""

import argparse
import math
from pathlib import Path
import tempfile
import time

from check_area import polygon
from vector import Project, metadata


def main(binary):
    # 4,091 shell pairs including closure plus five hole pairs = 4,096.
    count = 4090
    shell = [(89. * math.cos(2 * math.pi * i / count),
              89. * math.sin(2 * math.pi * i / count)) for i in range(count)]
    shell.append(shell[0])
    hole = [(0., 0.), (1., 0.), (1., 1e-318), (0., 1e-318), (0., 0.)]
    with tempfile.TemporaryDirectory(prefix="geox-area-stress-") as tmp:
        p = Project(binary, Path(tmp))
        p.declare("Polygon<OGC:CRS84>", "from pings |> derive a = spherical_area(geom) |> select a")
        p.write([polygon(shell), polygon(shell, hole)], metadata(geometry_types=["Polygon"]))
        started = time.monotonic()
        values = [row["a"] for row in p.publish(suffix="json")]
        elapsed = time.monotonic() - started
        assert len(values) == 2 and values[0] == values[1] and values[0] > 0, values
    print(f"Maximum-size spherical polygon and tiny hole passed in {elapsed:.3f} s")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("geox", type=Path)
    args = parser.parse_args()
    main(args.geox.resolve(strict=True))
