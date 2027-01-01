# M3 spatial alpha technical gate reassessment

## Current decision: accepted for the documented local profile

On 2027-01-01 the M3 technical gate is **accepted for trusted-local Linux
x86-64 use**, subject to the scope and limitations below. This decision covers
the implementation on top of revision `c45a760c1c6c2d561ec5fe164dfe8bc95587349a`
with the Rust-source aggregate SHA-256
`c24e4e553a4898e86c0a9548c9a456b20d0d23acea0dd244c431a56a5cafe8d3`.
The digest hashes each `.rs` file under `src` and `worker/src` in sorted path
order and then hashes that list. The reviewed changes were uncommitted at the
time of this decision. Later source, dependency, policy, schema or platform
changes require the affected checks again. This is not a public-release,
hostile multi-user security, license or packaging approval; those remain M4 work.

### Accepted capability scope

- Typed 2D Point, Polygon and MultiPolygon values for OGC:CRS84 and
  EPSG:3857, with explicit kind, CRS, axis, unit, dimensional and edge metadata;
  bounded forward/inverse point transforms and no implicit CRS change.
- Distinct projected and spherical point distances and polygon areas. The
  geographic area model uses a sphere and linearly interpolated lon/lat
  edges, not ellipsoidal or great-circle polygon edges. Projected area uses
  exact accumulation, while geographic area uses certified interval bounds.
  Accepted results are rounded once to binary64 under the documented model;
  under-normal or uncertifiable results fail closed. See the
  [numerical method and limits](numerical-area.md).
- The [GeoParquet and GeoJSON profile](../spec/vector.md), exact projected
  point-in-polygon joins over bounded zones, and the documented H3 hierarchy,
  boundary and cell-area domain.
- Strict UTC millisecond timestamps and fixed, half-open UTC windows. The
  [mobility fixture](../fixtures/mobility-utc/README.md) runs through GeoX on
  CSV and Parquet text inputs.

The profile rejects unsupported cases. In particular, GeoJSON input,
polygon reprojection, nullable/empty geometry, Z/M, unrecognized CRS
definitions, geographic polygons touching the poles or spanning 180° or more
longitude, ellipsoidal area and native Parquet timestamp fields are not
implemented. Polygon input and joins require trusted GEOS 3.12.1 at the
documented paths. Stable input files are required when a point-in-time
snapshot across two input files matters. The accepted decision does not extend
to untested platforms or remove those limits.

### Current verification

The four requested Astra medium agents implemented UTC mobility, polygon area,
geometry/interchange, and an independent adversarial review. On this WSL2
Linux x86-64 host with Rust 1.95.0, DuckDB 2.0.1, PROJ 9.4.0, GEOS 3.12.1,
Python 3.12.3 and PyArrow 23.0.0:

- Offline workspace tests passed: 14 library, 1 CLI, 241 integration,
  7 sandbox and 59 worker tests. Workspace Clippy with warnings denied,
  formatting and the first-run acceptance and benchmark harness passed.
- Polygon interchange passed 35 PyArrow/GDAL checks. The hardened polygon
  area implementation passed 74 CLI checks, including 130 narrow-strip
  reference cases, plus 98 exact projected and 99 high-precision spherical
  differential cases. A 4,096-pair geographic polygon with a tiny hole
  completed the dedicated stress fixture. Independent supplementary checks
  compared 5,216 projected cases to rational arithmetic and 1,128 spherical
  cases to high-precision arithmetic, including below-normal rejections.
  An exact spherical rounding tie is deliberately rejected when the interval
  cannot certify a result; computational limits can also reject valid inputs.
  These tests support the implementation; they do not prove its correctness.
- Before the current numerical hardening, polygon area passed 73 CLI checks
  including holes, winding, multiparts, invalid geometry, underflow, discarded
  results and 130 narrow-strip reference cases.
  The independent reviewer found and fixed a near-pole area precision issue;
  a supplementary 60-digit comparison of 545 rectangles observed at most
  4.45e-16 relative error. That one-off observation is not a global bound.
- A subsequent independent edge review found thin valid triangles where
  earlier area results had large relative errors and depended on ring rotation.
  That earlier implementation rejected severely cancelling ring and hole sums with
  `GX-RUN-001` using the documented heuristic; all tested rotations and
  windings fail consistently, including discarded outputs. A separate one-off
  84-triangle high-precision sweep observed maximum accepted relative errors
  of 2.38e-9 spherical and 4.25e-10 projected; this is not a global guarantee.
- A further five-agent test series found incorrect results from subnormal
  intermediate arithmetic, including cases where the final area was normal,
  and an exact-threshold decision that depended on hole order. That worker then
  rejects underflow-prone contributions and sums holes and polygon parts in a
  canonical order. Regression checks cover both models, rejected discarded
  results and normal-intermediate controls. An initial one-off sweep covered
  15,985 valid polygon samples; subsequent checks on the updated worker covered
  4,096 multipart variants and 8,192 near-threshold triangles. One accepted spherical triangle differed
  from high precision by 3.71e-8 relative. Of the 8,192 final near-threshold
  triangles, the largest observed relative differences were 6.78e-9 projected
  and 1.63e-8 spherical. A unit square with an extremely small redundant edge
  could be rejected, and inserting a collinear vertex could change an exact-threshold
  decision. That earlier heuristic did not provide an accuracy guarantee.
- UTC acceptance passed for both CSV and Parquet text, including eight
  reference instants and 20 rejection cases per format under both run and
  preview. Independent one-off checks compared 20,500 windows and, later,
  49,164 window results across CSV and Parquet to Python.
- The existing spatial reference, 4,132-point PROJ projection differential,
  95 vector checks, exact topology/join suite, 18 malformed protocol cases,
  sealed-copy tests, isolation-probe unit tests and Linux namespace fixture
  probe passed. Actual IR v4, preview v2 and run v4 reports from polygon,
  area, join and UTC cases validated with an independent JSON Schema library;
  schema tests reject absent or mismatched geometry metadata.

The repeatable commands are in the [spatial fixture guide](../fixtures/spatial-alpha/README.md),
[UTC fixture guide](../fixtures/mobility-utc/README.md),
[first-run guide](../fixtures/first-run/README.md) and
[worker guide](../worker/README.md). IR v4 changes plan hashes, and job
protocol v8 requires a matching CLI and worker.

## Earlier reassessment at revision `c45a760`

Date: 2027-01-01. Reviewed revision: `c45a760c1c6c2d561ec5fe164dfe8bc95587349a`.

**Decision at that revision: M3 remained open.** The tested, narrow spatial profile had
conformance evidence. The milestone was not signed off because general
geometry/CRS metadata, polygon area and broader vector interoperability
were incomplete, and UTC mobility was a proposal rather than executable
GeoX functionality. Passing that profile's tests did not approve those
missing capabilities or a public-release security review.

## Assessed scope

| Roadmap item | Reassessment |
| --- | --- |
| Geometry, CRS and transforms | Partial. GeoX has distinct CRS84 and EPSG:3857 point types and forward/inverse transforms. GeoParquet declarations are checked against a narrow profile. There is no general CRSMetadata representation or polygon-valued field. |
| Projected and geographic measurement | Partial. Projected and spherical point distances have distinct types. H3 supplies spherical cell area; general projected and geographic polygon area are absent. |
| Vector interoperability | Partial. GeoParquet reads and writes non-null 2D points; GeoJSON exports one geographic point. Polygon/multipolygon interchange and other geometry encodings are not supported. |
| Spatial predicates and joins | Implemented for exact projected point-in-polygon `within` and `covers` using bounded inline or CSV-backed zones. See the [join contract](../spec/spatial-join.md). |
| H3 hierarchy, boundary and area | Parent, boundary and cell area are implemented within the [documented measurement domain](../spec/spatial-alpha.md#h3-hierarchy-boundary-and-area). This does not imply child enumeration or polygon covers. |
| UTC spatial mobility | Not implemented. The [RFC](../spec/rfc-utc-mobility.md) and [fixture](../fixtures/mobility-utc/README.md) are reference proposals, not an executable GeoX workflow. |
| Unsupported cases | The current point, join and vector contracts describe their restrictions on polar, antimeridian, 3D and other cases. Unsupported input must continue to fail rather than silently acquire different semantics. |

## Evidence at the reviewed revision

The checks ran offline on Linux x86-64 under WSL2 (kernel
`6.18.58.1-microsoft-standard-WSL2`), Rust 1.95.0, DuckDB 2.0.1,
PROJ 9.4.0, GEOS 3.12.1, Python 3.12.3 and PyArrow 23.0.0. Three
independent reviewers examined CRS/interchange, topology/H3 and roadmap
coverage. These results apply to the tested profile and environment.

- The complete offline Rust workspace suite passed: 13 library, 1 CLI,
  238 integration, 6 sandbox and 46 worker tests. Workspace Clippy with
  warnings denied and `cargo fmt --all -- --check` also passed.
- The first-run acceptance suite, four benchmark harness tests, 18 malformed
  worker-protocol cases, sealed-copy checks, eight isolation-probe unit tests
  and the Linux namespace fixture probe passed. The production sandbox remains
  subject to the [documented limits](worker-lockdown.md#operating-system-isolation).
- The reference suite passed against local PROJ and GEOS; the sandboxed join
  suite passed its hand-labeled interior, edge, vertex, hole, overlap,
  duplicate, invalid topology, resource-limit and two-input checks. Its
  19-point/four-zone corpus expects 8 `within` and 19 `covers` pairs.
- The CLI projection differential matched PROJ on 4,132 points within
  1e-6 m and round-tripped within 1e-10 degrees. The vector suite passed
  95 GeoParquet/GeoJSON CLI checks, including failure and publication cases.
- Independent one-off supplementary probes checked 4,096 projected GeoParquet points
  against PROJ inverse results (maximum observed component error 2.85e-14°),
  plus mixed CRS columns, both WKB byte orders, corners and invalid metadata.
  A separate one-off H3/measurement sweep checked 23,783 observations and
  9,000 point pairs against H3 C 4.1.0 and PROJ on this host. The maximum
  observed H3 vertex error was 7.04e-13°, H3 relative area error 5.81e-8,
  spherical distance error 1.12e-8 m and projected distance error 7.46e-9 m.
  These are observed results, not global error guarantees. The committed H3
  reference vectors were also regenerated byte-for-byte from the C library.
- An independent static probe with absent data and an unavailable worker
  rejected UTC timestamp, polygon, multipolygon and EPSG:4326 point manifest
  types in both `check` and `plan`. The Python UTC reference fixture passed;
  it does not exercise a GeoX timestamp implementation.

The repeatable runners are documented in the [spatial fixture guide](../fixtures/spatial-alpha/README.md),
[first-run guide](../fixtures/first-run/README.md), [worker guide](../worker/README.md)
and [isolation probe](../spikes/worker-isolation/README.md). For the current
offline worker, set `GEOX_DUCKDB_LIB_DIR` to the pinned DuckDB 2.0.1 directory,
build CLI and worker from the same revision, and run those guides' commands.
Use a separate Cargo target directory for each concurrent test run.

## Work before the next M3 decision

1. Define and implement the required broader geometry and CRS metadata
   representation, with unambiguous axis, unit, dimensional and edge rules.
2. Define and implement appropriately distinct projected and geographic
   polygon-area semantics, then independently test validity, boundaries,
   units, unsupported coordinates and no-publication failures.
3. Extend vector interoperability to the chosen geometry scope and verify
   GeoParquet/GeoJSON metadata and round trips against independent readers.
4. Review the UTC RFC, implement typed parsing and fixed UTC windows, and
   run the mobility fixture through GeoX, including invalid input and boundary
   cases. Do not count the existing Python reference as implementation evidence.
5. Re-run the conformance and affected M1/M2 checks on the resulting revision,
   reconcile the roadmap, and record a new decision. Do not advance to M4 on
   this reassessment alone.
