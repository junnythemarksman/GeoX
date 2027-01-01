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
tools are independent references and add no GeoX runtime dependency.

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

Inverse projection, geometry metadata, polygon validity and spatial joins
are **future reference targets only**. The simple ring checks cover this
corpus. They cannot validate arbitrary geometry or real file encodings.
Passing the reference suite alone says nothing about GeoX implementation
of those operations.
