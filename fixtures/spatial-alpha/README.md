# Spatial alpha conformance cases

Run from the repository root with Python 3.10 or newer. The default checks
and their unit tests use only the standard library and synthetic local data.

```sh
python3 -B fixtures/spatial-alpha/verify.py
python3 -B -m unittest discover -s fixtures/spatial-alpha -v
```

To exercise **only the forward projection in GeoX**, build the
[CLI and worker together](../../README.md#run-the-example) and specify the CLI.

```sh
python3 -B fixtures/spatial-alpha/verify.py --geox target/debug/geox
```

This creates a temporary CSV project. It checks the program and inspects
the typed IR before the data file exists, then compares preview and run
results with labelled coordinates. It checks the original geographic
points, projected metres, runtime bounds, output schema, counts and plan
identity. Late invalid rows must fail even with a one-row preview or when
the projection is discarded. Static type errors are checked separately.
See the [projection contract](../../spec/spatial-alpha.md#forward-projection).

For optional comparisons against independently installed libraries, run

```sh
python3 -B fixtures/spatial-alpha/verify.py --system
```

The options can be combined. This uses local PROJ
[`cs2cs`](https://proj.org/en/stable/apps/cs2cs.html) with network access
disabled and the GEOS C library through Python `ctypes`. A missing tool
prints `SKIP` for that comparison. A discrepancy fails the check. These
reference checks are independent of GeoX. GeoX's separate join implementation
requires the GEOS runtime described in the [join contract](../../spec/spatial-join.md).

## Reading the cases

* [axis.json](axis.json) contains asymmetric pairs, deliberately swapped
  axes, negative coordinates, an origin and both map corners. Forward
  expectations were computed using PROJ 9.4.0 with OGC:CRS84 as the
  source and EPSG:3857 as the destination. The standard-library check
  independently evaluates the equations. It compares each component
  within 1e−6 m forward and 1e−10 degree inverse. Limits are inclusive.
  The rounded positive maxima are 20037508.342789244 m east and
  20037508.342789248 m north. The final binary64 step differs because
  the latitude bound is given in decimal degrees. Out-of-domain inputs
  follow GeoX policy even when a library accepts a wider domain.
* [topology.json](topology.json) is hand-labelled. Each zone contains
  polygon parts. Each part contains a shell followed by zero or more hole
  rings. Observations use integer metre coordinates. The standard-library
  check uses exact integer segment tests and ray crossings on these rings.
  The optional GEOS check validates the shapes and evaluates both predicates
  over all 19 × 4 point-zone pairs. Sorted zone labels ease comparison
  without imposing execution order.
* [unsupported.json](unsupported.json) gives normalized metadata and
  rejection cases. The string identifiers stand for already resolved
  definitions. Real GeoParquet metadata requires the specified PROJJSON
  representation for an explicit CRS. The cases exercise interpretation
  after decoding. The rejection labels are local to the fixtures.

| Predicate | Left rows | Matched | Unmatched | Multiple matches | Pairs |
| --- | ---: | ---: | ---: | ---: | ---: |
| within | 19 | 7 | 12 | 1 | 8 |
| covers | 19 | 14 | 5 | 4 | 19 |

The `verify.py` reference calculations do not by themselves test GeoX's
inverse projection, point reader or join. Run the separate end-to-end checks
after building the CLI and worker:

```sh
python3 -B fixtures/spatial-alpha/random_projection.py target/debug/geox
python3 -B fixtures/spatial-alpha/vector.py target/debug/geox
python3 -B fixtures/spatial-alpha/check_join.py target/debug/geox
python3 -B fixtures/spatial-alpha/check_polygons.py target/debug/geox
```

The first requires PROJ's `cs2cs`. The other checks require PyArrow; the join
and polygon checks also require the supported GEOS runtime. Polygon interchange
checks additionally require GDAL/OGR Python bindings. The simple reference ring checks
cover this corpus and cannot validate arbitrary geometry or file encodings.

## H3 reference vectors

With the [worker build dependencies](../../worker/README.md) available, run
`cargo test --locked -p geox-worker -- h3`. The tests compile GeoX programs,
exercise DuckDB and check the embedded JSON results against
[h3-reference.json](h3-reference.json). This needs no C H3 installation.

The eighteen cases cover the first-run coordinates at levels 2 and 15,
pentagons with five and ten vertices, an antimeridian crossing, both poles,
both longitude endpoints and all four hemispheric quadrants at level 2,
level 15 cells near both latitude limits and a point whose
logical parent differs from its directly indexed coarser cell. Cell IDs,
ring length and closure must match exactly. Each vertex component must
agree within 1e−10 degree. The relative tolerance for cell area is 1e−7.
Tests also require `GX-DATA-003` for unsupported measurements near both
poles, including a dropped result and a limited preview. See the
[measurement domain](../../spec/spatial-alpha.md#h3-hierarchy-boundary-and-area).

The [generator](h3-reference.c) uses the H3 C 4.1.0 sources distributed
with `h3ron-h3-sys` 0.17.0, independently of the worker's h3o. To repeat
the calculation with that C library and its headers on the compiler
search path, run these commands from the repository root.

```sh
work=$(mktemp -d)
cc fixtures/spatial-alpha/h3-reference.c -lh3 -lm -o "$work/h3-reference"
"$work/h3-reference" > "$work/h3-reference.json"
diff -u fixtures/spatial-alpha/h3-reference.json "$work/h3-reference.json"
```

Inspect any floating-point differences using the tolerances above.

## Polygon area

Run `python3 -B fixtures/spatial-alpha/check_area.py target/debug/geox` with
PyArrow, mpmath and the supported GEOS runtime. The fixture builds 2D WKB independently,
checks the typed plan and compares CLI results to hand-calculated planar areas
and numerical integration of horizontal strips on a sphere. Relative tolerance
is 1e−12 for this corpus. Cases include sloping sides, reversed rings, holes,
multiple parts and tiny parcels far from the origin. Malformed and invalid
polygons, unsupported geographic extents and unknown CRSs must fail without
publishing, including when a later operation discards the area.

Run `python3 -B fixtures/spatial-alpha/differential_area.py target/debug/geox`
for deterministic randomized CLI comparisons with Python `Fraction` for the
projected plane and 400-digit mpmath for the spherical model. The checks
compare the final binary64 values, including previously rejected slivers and
normal areas with subnormal coordinate differences. mpmath is a test-only
reference and not a GeoX runtime dependency.

`python3 -B fixtures/spatial-alpha/stress_area.py target/debug/geox` checks
the maximum 4,096-pair geographic polygon with a tiny hole under the fixture
timeout. Its elapsed time is an observation, not a performance guarantee.
