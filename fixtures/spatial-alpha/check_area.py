"""Check both polygon area models through the CLI using independent references."""

import argparse
from fractions import Fraction
import math
import mpmath as mp
from pathlib import Path
import random
import struct
import sys
import tempfile

from vector import INVALID, MERCATOR, Project, SCHEMA, metadata

mp.mp.dps = 400


def polygon(*rings):
    data = struct.pack("<BII", 1, 3, len(rings))
    for ring in rings:
        data += struct.pack("<I", len(ring))
        data += b"".join(struct.pack("<dd", *xy) for xy in ring)
    return data


def multi(*parts):
    return struct.pack("<BII", 1, 6, len(parts)) + b"".join(parts)


def rectangle(x, y, w, h):
    return [(x, y), (x+w, y), (x+w, y+h), (x, y+h), (x, y)]


def reference(rings, geographic):
    """Independent exact dyadic / high-precision linear-edge reference."""
    areas = []
    for ring in rings:
        terms = []
        for (x, y), (u, v) in zip(ring, ring[1:]):
            if geographic:
                midpoint = (mp.mpf(y) + mp.mpf(v)) * mp.pi / 360
                half = (mp.mpf(v) - mp.mpf(y)) * mp.pi / 360
                sinc = mp.sin(half) / half if half else mp.mpf(1)
                terms.append((mp.mpf(u) - mp.mpf(x)) * mp.sin(midpoint) * sinc)
            else:
                terms.append(Fraction.from_float(float(x)) * Fraction.from_float(float(v))
                             - Fraction.from_float(float(u)) * Fraction.from_float(float(y)))
        area = abs(sum(terms))
        areas.append(area if not areas else -area)
    total = sum(areas)
    if geographic:
        total *= (mp.mpf(31855044) / 5)**2 * mp.pi / 180
    else:
        total /= 2
    return float(total)


def surface(width, low, high):
    # Independent horizontal strips on the sphere. Width in degrees as a
    # function of latitude. Composite Simpson integration, 2048 intervals.
    steps = 2048
    delta = (high - low) / steps

    def strip(i):
        lat = low + i * delta
        weight = 1 if i in (0, steps) else 4 if i % 2 else 2
        return weight * math.radians(width(lat)) * math.cos(math.radians(lat))

    return 6371008.8**2 * math.radians(delta) / 3 * math.fsum(map(strip, range(steps + 1)))


def narrow_parcels(project, geo):
    rng = random.Random(20270101)
    step = math.ulp(90.)
    strips = [(90. - 2 * step, step), (-90. + step, step)]
    strips.extend((rng.uniform(-89., 89.), 2.**rng.randint(-38, -10)) for _ in range(128))
    polygons, expected = [], []
    for low, height in strips:
        width = 2.**rng.randint(-24, 0)
        polygons.append(polygon(rectangle(0, low, width, height)))
        # Independent midpoint quadrature in colatitude. Relative integration
        # error is at most radians(height)^2 / 24, below 1.3e-11 here.
        high = low + height
        colat = math.radians(90. - abs(low)) - math.copysign(math.radians(high - low) / 2, low)
        expected.append(6371008.8**2 * math.radians(width) * math.radians(high - low)
                        * math.sin(colat))
    project.write(polygons, geo)
    observed = sorted(row["a"] for row in project.publish(suffix="json"))
    for actual, ref in zip(observed, sorted(expected), strict=True):
        assert math.isclose(actual, ref, rel_tol=2e-11), (actual, ref)


def orientations(vertices):
    for order in (vertices, vertices[::-1]):
        for i in range(len(order)):
            yield order[i:] + order[:i+1]


def verify(project, geographic):
    crs = "OGC:CRS84" if geographic else "EPSG:3857"
    operation = "spherical_area" if geographic else "planar_area"
    result = "SphericalArea<m²>" if geographic else "ProjectedArea<m²>"
    geo = metadata(geometry_types=["Polygon"], **({} if geographic else {"crs": MERCATOR}))
    program = f"from pings |> derive a = {operation}(geom) |> select a"
    project.declare(f"Polygon<{crs}>", program)
    output = project.invoke("plan")["plan"]["ir"]["nodes"][-1]["output"]
    assert [field["type"] for field in output] == [result]

    shell = rectangle(15, 40, 8, 10)
    hole = rectangle(16, 42, 2, 4)
    triangle = [(30, 40), (40, 40), (30, 55), (30, 40)]
    shape = polygon(shell, hole)
    other = polygon(triangle)
    project.write([shape, polygon(shell[::-1], hole[::-1]), polygon(shell, hole[::-1]), other], geo)
    net, extra = 72, 75
    if geographic:
        net = surface(lambda _: 8, 40, 50) - surface(lambda _: 2, 42, 46)
        extra = surface(lambda lat: (55 - lat) * 2 / 3, 40, 55)
    observed = sorted(row["a"] for row in project.publish(suffix="json"))
    for actual, expected in zip(observed, sorted([net]*3 + [extra]), strict=True):
        assert math.isclose(actual, expected, rel_tol=1e-12), (actual, expected)

    origin = 70 if geographic else 20_000_000
    side = 2**-20
    project.write([polygon(rectangle(origin, origin, side, side))], geo)
    tiny = surface(lambda _: side, origin, origin + side) if geographic else side**2
    assert math.isclose(project.publish(suffix="json")[0]["a"], tiny, rel_tol=1e-12)
    # The same irregular parcel, including every starting vertex and winding,
    # must produce exactly the same binary64 value.
    parcel = [(origin, origin), (origin + side, origin + side / 3),
              (origin + side / 4, origin + side), (origin, origin + side / 2)]
    project.write([polygon(r) for r in orientations(parcel)], geo)
    values = [row["a"] for row in project.publish(suffix="json")]
    assert len(values) == 8 and len(set(values)) == 1 and values[0] > 0
    if geographic:
        narrow_parcels(project, geo)

    project.declare(f"MultiPolygon<{crs}>", program)
    parts = metadata(geometry_types=["MultiPolygon"], **({} if geographic else {"crs": MERCATOR}))
    project.write([multi(shape, other)], parts)
    assert math.isclose(project.publish(suffix="json")[0]["a"], net + extra, rel_tol=1e-12)
    project.write([multi(shape, shape)], parts)
    project.publish(INVALID, "json")

    project.declare(f"Polygon<{crs}>", program)
    bad = [
        polygon([(0, 0), (2, 2), (0, 2), (2, 0), (0, 0)]),
        polygon([(0, 0), (1, 1), (2, 2), (0, 0)]),
        polygon(shell[:-1]), polygon(shell, triangle), polygon(), shape[:-1],
        struct.pack("<BI", 1, 1003) + shape[5:],
    ]
    if geographic:
        bad.extend([polygon(rectangle(179, 0, -358, 1)),
                    polygon(rectangle(0, 89, 1, 1)), polygon(rectangle(0, -90, 1, 1))])
    else:
        bad.append(polygon(rectangle(20_037_508, 0, 1, 1)))
    for invalid in bad:
        project.write([shape, invalid], geo)
        project.publish(INVALID, "json")
    project.declare(f"Polygon<{crs}>", program + " |> filter false")
    project.invoke("preview", "--limit", "1", error=INVALID)
    project.declare(f"Polygon<{crs}>", f"from pings |> derive a = {operation}(geom) |> select name")
    project.publish(INVALID, "json")
    # A GEOS-valid rectangle with an area below the binary64 range must
    # fail even when the result column is dropped.
    project.write([shape, polygon(rectangle(0, 0, 1e-180, 1e-180))], geo)
    project.publish("GX-RUN-001", "json")

    # Subnormal coordinates are supported when their exact final area is
    # normal. Exact or certified calculations need not reject intermediates.
    tiny = ([(2e-322, 1.0), (179.0, 1.05e-320), (1e-319, 89.0)]
            if geographic else [(1e-162, 7e-162), (1.01e-161, 1e-161)])
    for width, height in tiny:
        ring = rectangle(0, 0, width, height)
        expected = reference([ring], geographic)
        project.write([shape, polygon(ring)], geo)
        if expected < sys.float_info.min:
            project.publish("GX-RUN-001", "json")
            project.invoke("preview", "--limit", "1", error="GX-RUN-001")
        else:
            assert len(project.publish(suffix="json")) == 2  # result discarded
            project.declare(f"Polygon<{crs}>", program)
            assert project.publish(suffix="json")[1]["a"] == expected
            project.declare(f"Polygon<{crs}>", f"from pings |> derive a = {operation}(geom) |> select name")
    # A redundant subnormal-length edge must not alter the square's area.
    subdivided = [(0, 0), (1, 0), (1, 1), (1e-310, 1), (0, 1), (0, 0)]
    project.write([polygon(subdivided)], geo)
    project.declare(f"Polygon<{crs}>", program)
    assert project.publish(suffix="json")[0]["a"] == reference([subdivided], geographic)
    if geographic:
        project.write([polygon(rectangle(0, 0, 1e-305, 89.0))], geo)
        expected = surface(lambda _: 1e-305, 0., 89.)
    else:
        project.write([polygon(rectangle(0, 0, 1e-150, 1e-150))], geo)
        expected = 1e-300
    assert math.isclose(project.publish(suffix="json")[0]["a"], expected, rel_tol=1e-12)
    # These valid triangles have a one-ulp vertical side. Integrating their
    # two long edges in binary64 used to publish large relative errors.
    x, y = (1., 89.) if geographic else (1e7, 1e7)
    sliver = [(0., 0.), (x, y), (x, math.nextafter(y, math.inf))]
    for ring in orientations(sliver):
        project.write([shape, polygon(ring)], geo)
        rows = project.publish(suffix="json")
        assert rows[1]["a"] == reference([ring], geographic)
    project.declare(f"Polygon<{crs}>", f"from pings |> derive a = {operation}(geom) |> select name")
    project.invoke("preview", "--limit", "1")
    assert len(project.publish(suffix="json")) == 2
    project.declare(f"Polygon<{crs}>", program)
    # Near-cancelling holes are subtracted before the final rounding.
    inset = 2.**-32
    outer = rectangle(0, 0, 1, 1)
    inner = rectangle(inset, inset, 1 - 2*inset, 1 - 2*inset)
    project.write([polygon(outer, inner)], geo)
    assert project.publish(suffix="json")[0]["a"] == reference([outer, inner], geographic)
    if not geographic:
        # These equivalent polygons used to cross the cancellation threshold
        # depending only on the order of their holes.
        inset = 2**-27
        shell = rectangle(0, 0, 1, 1)
        large_hole = rectangle(inset, inset, 1-2*inset, 1-2*inset-2**-53)
        small_hole = rectangle(2**-30, 2**-30, 2**-29, 3*2**-24-2**-48)
        for holes in [(large_hole, small_hole), (small_hole, large_hole)]:
            project.write([polygon(shell, *holes)], geo)
            assert project.publish(suffix="json")[0]["a"] == reference([shell, *holes], False)
    else:
        # Exactly halfway between binary64 values: directed intervals cannot
        # certify a single rounding at the bounded precision, so fail closed.
        tie = [(0., 0.), (53.1005859375, 60.), (106.201171875, 0.), (0., 0.)]
        project.write([polygon(tie)], geo)
        project.publish("GX-RUN-001", "json")
    project.write([shape], metadata(geometry_types=["Polygon"], crs=None))
    project.publish(SCHEMA, "json")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("geox", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        project = Project(args.geox.resolve(), Path(directory))
        verify(project, geographic=True)
        verify(project, geographic=False)
        print(f"Passed {project.checks} polygon area checks")
